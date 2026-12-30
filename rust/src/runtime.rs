//! The task layer: the part of ask that hosts embed. It owns every task of every conversation,
//! runs their turns in the background, pushes what happens to the connections that are
//! listening, and answers the protocol's requests. One runtime serves a user; `server.rs` puts
//! it behind a socket.
//!
//! A task's truth is its log (store.rs). What is kept in memory here is rebuilt from the logs at
//! startup, and a turn the last runtime left unfinished is started again a bounded number of
//! times, picking up from its transcript.

use crate::{
    agent::{self, Finish, Host, Job},
    claude,
    fence::Fence,
    model::{Boxed, Call, Message, Model, Spec},
    prompt,
    protocol::{self, Code, Error, Event, HostTool, Id, Kind, Op, Outcome, Progress, Request, Response, State, Step, Welcome},
    roles,
    stop::Stop,
    store::{self, Copied, Home, Log, Pinned, Record},
    tools, workspace,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, mpsc, oneshot};

/// Finds the model a name stands for, or says why there is none.
pub type Resolve = Arc<dyn Fn(&str) -> Result<Arc<dyn Model>, String> + Send + Sync>;

pub struct Settings {
    pub home: Home,
    pub resolve: Resolve,
    /// The model of a task that names none.
    pub model: Option<String>,
    /// How long to wait before the first retry of a provider request.
    pub backoff: Duration,
    /// Seconds a turn may take when it sets neither a timeout nor a deadline.
    pub timeout: f64,
    /// How long a task is kept after its last turn ended.
    pub keep: Duration,
}

/// How often the runtime restarts a turn it found unfinished before calling it lost.
const RESTARTS: u32 = 3;
/// How long `collect` waits when the request doesn't say.
const WAIT: f64 = 600.0;

#[derive(Clone)]
pub struct Runtime(Arc<Inner>);

struct Inner {
    settings: Settings,
    tasks: Mutex<HashMap<(String, String), Arc<Task>>>,
    links: Mutex<HashMap<u64, Link>>,
    next: AtomicU64,
    /// Woken whenever a turn ends.
    ended: Notify,
}

/// One connection, as the runtime sees it.
struct Link {
    dir: PathBuf,
    conversation: String,
    /// It sent `hello`, so it is sent events.
    listening: bool,
    tools: Vec<HostTool>,
    out: mpsc::UnboundedSender<String>,
}

struct Task {
    name: String,
    conversation: String,
    dir: PathBuf,
    folder: PathBuf,
    created: u64,
    log: Log,
    live: Mutex<Live>,
}

/// What a task's log adds up to.
#[derive(Default)]
struct Live {
    pinned: Option<Pinned>,
    copied: Option<Copied>,
    messages: Vec<Message>,
    /// Every logged event, for replay and `show`.
    events: Vec<Event>,
    seq: u64,
    queued: Vec<String>,
    /// How the latest turn ended; `None` while it runs.
    finish: Option<Outcome>,
    running: bool,
    stop: Stop,
    /// Restarts by the runtime since the turn began or the caller last resumed it.
    restarts: u32,
    /// Milliseconds since 1970 that the turn's deadline and timeout count from.
    since: u64,
    /// The Claude Code session behind the task's `claude/` turns, once one has run.
    session: Option<String>,
    /// Host tool calls waiting for their `result`, with the link each was sent to.
    waiting: HashMap<String, (u64, oneshot::Sender<Result<String, String>>)>,
}

/// A connection's handle on the runtime. Dropping it closes the connection.
pub struct Connection {
    runtime: Runtime,
    id: u64,
}

fn refuse(code: Code, message: impl Into<String>, hint: Option<String>) -> Error {
    Error {
        code,
        message: message.into(),
        hint,
    }
}

fn replied(tasks: Vec<Outcome>) -> Response {
    Response {
        tasks: Some(tasks),
        ..Default::default()
    }
}

/// The steps of a task's latest turn, each call once with how it ended.
fn steps(events: &[Event], running: bool) -> Vec<Step> {
    let from = events.iter().rposition(|e| matches!(e.kind, Kind::Turn { .. })).unwrap_or(0);
    let mut steps: Vec<Step> = Vec::new();
    for event in &events[from..] {
        let Kind::Step(step) = &event.kind else { continue };
        match steps.iter_mut().find(|s| s.call == step.call) {
            Some(known) => {
                known.state = step.state;
                known.output = step.output.clone();
            }
            None => steps.push(step.clone()),
        }
    }
    for step in &mut steps {
        if step.state == Progress::Started && !running {
            step.state = Progress::Unknown;
        }
    }
    steps
}

impl Task {
    /// The task as a caller is told about it.
    fn outcome(&self, detail: bool) -> Outcome {
        let live = self.live.lock().unwrap();
        let mut outcome = match (&live.finish, live.running) {
            (Some(finish), false) => finish.clone(),
            _ => {
                let recent = live.events.iter().rev().take_while(|e| !matches!(e.kind, Kind::Turn { .. }));
                let mut latest = recent.filter_map(|e| match &e.kind {
                    Kind::Step(step) => Some((format!("{} {}", step.tool, step.summary).trim().to_string(), None)),
                    Kind::Retrying { reason, .. } => Some((String::new(), Some(reason.clone()))),
                    _ => None,
                });
                let (activity, retrying) = latest.next().unwrap_or_default();
                Outcome {
                    name: self.name.clone(),
                    state: State::Running,
                    activity: Some(activity).filter(|a| !a.is_empty()),
                    retrying,
                    usage: store::usage(&live.messages),
                    model: live.pinned.as_ref().map(|p| p.model.clone()),
                    turn: live.pinned.as_ref().map(|p| p.turn),
                    ..blank(&self.name)
                }
            }
        };
        if detail {
            outcome.steps = Some(steps(&live.events, live.running));
        }
        outcome
    }

    fn running(&self) -> bool {
        self.live.lock().unwrap().running
    }
}

fn blank(name: &str) -> Outcome {
    Outcome {
        name: name.to_string(),
        state: State::Failed,
        answer: None,
        partial: None,
        error: None,
        patch: None,
        usage: None,
        model: None,
        turn: None,
        activity: None,
        retrying: None,
        task: None,
        steps: None,
    }
}

/// The loop's view of its task: everything it reports is logged, then pushed.
struct Bridge {
    runtime: Runtime,
    task: Arc<Task>,
}

impl Host for Bridge {
    fn message(&self, message: Message) {
        // A result is on disk before the next call starts, so a crash can't lose a write.
        let durable = matches!(message, Message::Tool { .. });
        self.task.log.append(&Record::Message { message: message.clone() }, durable);
        self.task.live.lock().unwrap().messages.push(message);
    }

    fn event(&self, kind: Kind) {
        self.runtime.emit(&self.task, kind);
    }

    fn queued(&self) -> Vec<String> {
        let taken = std::mem::take(&mut self.task.live.lock().unwrap().queued);
        if !taken.is_empty() {
            self.task.log.append(&Record::Taken, false);
        }
        taken
    }

    fn call<'a>(&'a self, call: &'a Call) -> Boxed<'a, Result<String, String>> {
        Box::pin(async move {
            let id = format!("{}:{}", self.task.name, call.id);
            let (answer, waiting) = oneshot::channel();
            {
                let links = self.runtime.0.links.lock().unwrap();
                let host = links
                    .iter()
                    .find(|(_, l)| l.listening && l.conversation == self.task.conversation && l.tools.iter().any(|t| t.name == call.name));
                let Some((link, _)) = host else {
                    return Err(format!("no connected host runs {}", call.name));
                };
                self.task.live.lock().unwrap().waiting.insert(id.clone(), (*link, answer));
            }
            self.runtime.emit(
                &self.task,
                Kind::Tool {
                    call: id,
                    name: call.name.clone(),
                    input: call.input.clone(),
                },
            );
            waiting
                .await
                .unwrap_or_else(|_| Err(format!("the host that runs {} went away", call.name)))
        })
    }
}

impl Runtime {
    /// Reads every task back from `settings.home` and restarts the turns left unfinished. Call
    /// it inside a Tokio runtime.
    pub fn open(settings: Settings) -> Result<Runtime, String> {
        Home::private(&settings.home.tasks())?;
        let runtime = Runtime(Arc::new(Inner {
            settings,
            tasks: Mutex::default(),
            links: Mutex::default(),
            next: AtomicU64::new(1),
            ended: Notify::new(),
        }));
        let folders = std::fs::read_dir(runtime.0.settings.home.tasks()).map_err(|e| e.to_string())?;
        for conversation in folders.flatten() {
            for folder in std::fs::read_dir(conversation.path()).into_iter().flatten().flatten() {
                match runtime.restore(&folder.path()) {
                    Ok(()) => {}
                    Err(why) => eprintln!("ask: left a task alone: {why}"),
                }
            }
        }
        Ok(runtime)
    }

    fn restore(&self, folder: &Path) -> Result<(), String> {
        let records = store::load(folder)?;
        let Some(Record::Created {
            name,
            conversation,
            dir,
            at,
        }) = records.first().cloned()
        else {
            return Err(format!("{} doesn't start with a task", folder.display()));
        };
        let mut live = Live::default();
        for record in records {
            match record {
                Record::Created { .. } => {}
                Record::Turn { pinned } => {
                    (live.since, live.restarts, live.finish, live.running) = (pinned.at, 0, None, true);
                    live.pinned = Some(pinned);
                }
                Record::Copied { copied } => live.copied = Some(copied),
                Record::Message { message } => live.messages.push(message),
                Record::Event { event } => {
                    live.seq = event.seq;
                    if let Kind::Done { result } = &event.kind {
                        (live.finish, live.running) = (Some((**result).clone()), false);
                    }
                    live.events.push(event);
                }
                Record::Session { id } => live.session = Some(id),
                Record::Queued { prompt } => live.queued.push(prompt),
                Record::Taken => live.queued.clear(),
                Record::Resumed { asked: true, at } => (live.since, live.restarts, live.finish, live.running) = (at, 0, None, true),
                Record::Resumed { asked: false, .. } => live.restarts += 1,
            }
        }
        let (unfinished, restarts) = (live.running, live.restarts);
        let task = Arc::new(Task {
            name,
            conversation,
            dir: dir.into(),
            folder: folder.to_path_buf(),
            created: at,
            log: Log::open(folder)?,
            live: Mutex::new(live),
        });
        self.0
            .tasks
            .lock()
            .unwrap()
            .insert((task.conversation.clone(), task.name.clone()), task.clone());
        if unfinished && restarts < RESTARTS {
            task.log.append(
                &Record::Resumed {
                    asked: false,
                    at: store::now(),
                },
                true,
            );
            task.live.lock().unwrap().restarts += 1;
            self.drive(task);
        } else if unfinished {
            let hint = Some("resume it to try again from where it stopped".to_string());
            self.finish(
                &task,
                Outcome {
                    error: Some(refuse(Code::Lost, "the runtime stopped mid-turn too many times", hint)),
                    ..blank(&task.name)
                },
            );
        }
        Ok(())
    }

    /// Opens a connection whose tasks work in `dir` and belong to `conversation` unless its
    /// `hello` or a task says otherwise. Everything for the connection arrives on the receiver,
    /// one JSON line each.
    pub fn connect(&self, dir: PathBuf, conversation: String) -> (Connection, mpsc::UnboundedReceiver<String>) {
        let (out, lines) = mpsc::unbounded_channel();
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        self.0.links.lock().unwrap().insert(
            id,
            Link {
                dir,
                conversation,
                listening: false,
                tools: Vec::new(),
                out,
            },
        );
        (Connection { runtime: self.clone(), id }, lines)
    }

    /// Forgets every task whose last turn ended longer ago than the settings keep one: its log,
    /// its patch and its copy. Returns how many went.
    pub fn sweep(&self) -> usize {
        let keep = self.0.settings.keep;
        let age = |task: &Task| {
            std::fs::metadata(task.folder.join("log.jsonl"))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
        };
        let mut tasks = self.0.tasks.lock().unwrap();
        let old: Vec<(String, String)> = tasks
            .iter()
            .filter(|(_, t)| !t.running() && age(t).is_some_and(|age| age > keep))
            .map(|(key, _)| key.clone())
            .collect();
        for key in &old {
            let Some(task) = tasks.remove(key) else { continue };
            let _ = std::fs::remove_dir_all(&task.folder);
            // The conversation's folder goes with its last task; a folder that still holds one stays.
            let _ = task.folder.parent().map(std::fs::remove_dir);
        }
        old.len()
    }

    /// Nothing is connected and nothing runs, so the process may exit.
    pub fn idle(&self) -> bool {
        self.0.links.lock().unwrap().is_empty() && !self.0.tasks.lock().unwrap().values().any(|t| t.running())
    }

    fn find(&self, conversation: &str, name: &str) -> Result<Arc<Task>, Error> {
        let found = self
            .0
            .tasks
            .lock()
            .unwrap()
            .get(&(conversation.to_string(), name.to_string()))
            .cloned();
        found.ok_or_else(|| {
            refuse(
                Code::UnknownTask,
                format!("no task called {name} in this conversation"),
                Some("list shows the tasks there are".into()),
            )
        })
    }

    /// Whether a task can be given this model: a `claude/` one needs Claude Code installed,
    /// any other has to resolve.
    fn known(&self, model: &str) -> Result<(), String> {
        if let Some(name) = model.strip_prefix("claude/") {
            // The name becomes an argument to Claude Code, so it must not read as a flag.
            if !name.starts_with(|c: char| c.is_ascii_alphanumeric())
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || "._:[]-".contains(c))
            {
                return Err(format!("{name} is not a model name"));
            }
            return claude::command()
                .map(|_| ())
                .ok_or_else(|| "Claude Code isn't installed".to_string());
        }
        (self.0.settings.resolve)(model).map(|_| ())
    }

    /// Logs an event if it is one a replay needs, then pushes it to the listening connections.
    fn emit(&self, task: &Arc<Task>, kind: Kind) {
        let event = {
            let mut live = task.live.lock().unwrap();
            let logged = matches!(kind, Kind::Turn { .. } | Kind::Step(_) | Kind::Retrying { .. } | Kind::Done { .. });
            if logged {
                live.seq += 1;
            }
            let event = Event {
                task: task.name.clone(),
                seq: live.seq.max(1),
                kind,
            };
            if logged {
                task.log
                    .append(&Record::Event { event: event.clone() }, matches!(event.kind, Kind::Done { .. }));
                live.events.push(event.clone());
            }
            event
        };
        let line = serde_json::to_string(&event).unwrap_or_default();
        for link in self
            .0
            .links
            .lock()
            .unwrap()
            .values()
            .filter(|l| l.listening && l.conversation == task.conversation)
        {
            let _ = link.out.send(line.clone());
        }
    }

    /// Ends the task's turn with `outcome`.
    fn finish(&self, task: &Arc<Task>, outcome: Outcome) {
        {
            let mut live = task.live.lock().unwrap();
            (live.running, live.finish) = (false, Some(outcome.clone()));
            live.waiting.clear();
        }
        self.emit(task, Kind::Done { result: Box::new(outcome) });
        self.0.ended.notify_waiters();
    }

    /// Starts a new turn of `task` in the background.
    fn begin(&self, task: &Arc<Task>, mut pinned: Pinned) {
        {
            let mut live = task.live.lock().unwrap();
            pinned.turn = live.pinned.as_ref().map_or(0, |p| p.turn) + 1;
            pinned.at = store::now();
            (live.since, live.restarts, live.finish, live.running, live.stop) = (pinned.at, 0, None, true, Stop::default());
            task.log.append(&Record::Turn { pinned: pinned.clone() }, false);
            let message = Message::User {
                text: pinned.prompt.clone(),
            };
            task.log.append(&Record::Message { message: message.clone() }, true);
            live.messages.push(message);
            live.pinned = Some(pinned);
        }
        self.drive(task.clone());
    }

    /// Runs the task's current turn to its end, from wherever its transcript stands.
    fn drive(&self, task: Arc<Task>) {
        let runtime = self.clone();
        tokio::spawn(async move {
            let (pinned, since) = {
                let live = task.live.lock().unwrap();
                (live.pinned.clone().expect("a running task has a turn"), live.since)
            };
            runtime.emit(&task, Kind::Turn { turn: pinned.turn });
            let scratch = task.folder.join(format!("scratch-{}", pinned.turn));
            let (finish, patch) = match runtime.turn(&task, &pinned, since, &scratch).await {
                Ok(done) => done,
                Err(error) => (
                    Finish {
                        state: State::Failed,
                        answer: None,
                        partial: false,
                        error: Some(error),
                    },
                    Ok(None),
                ),
            };
            let _ = std::fs::remove_dir_all(&scratch);
            let mut outcome = Outcome {
                state: finish.state,
                answer: finish.answer,
                partial: finish.partial.then_some(true),
                error: finish.error,
                usage: store::usage(&task.live.lock().unwrap().messages),
                model: Some(pinned.model.clone()),
                turn: Some(pinned.turn),
                ..blank(&task.name)
            };
            match patch {
                Ok(patch) => outcome.patch = patch,
                Err(why) if outcome.error.is_none() => {
                    outcome.state = State::Failed;
                    outcome.error = Some(refuse(
                        Code::Internal,
                        format!("the turn ended but its patch could not be made: {why}"),
                        None,
                    ));
                }
                Err(_) => {}
            }
            runtime.finish(&task, outcome);
        });
    }

    async fn turn(
        &self,
        task: &Arc<Task>,
        pinned: &Pinned,
        since: u64,
        scratch: &Path,
    ) -> Result<(Finish, Result<Option<protocol::Patch>, String>), Error> {
        let settings = &self.0.settings;
        let mut copied = task.live.lock().unwrap().copied.clone();
        if pinned.write && copied.is_none() {
            let (dir, to) = (task.dir.clone(), task.folder.join("copy"));
            let made = tokio::task::spawn_blocking(move || workspace::make(&dir, &to))
                .await
                .map_err(|e| e.to_string())
                .and_then(|made| made);
            let made = made.map_err(|why| refuse(Code::Invalid, format!("the task's folder could not be copied: {why}"), None))?;
            task.log.append(&Record::Copied { copied: made.clone() }, true);
            task.live.lock().unwrap().copied = Some(made.clone());
            copied = Some(made);
        }
        // A read-only follow-up to a write task still works in the copy, where the changes are.
        let dir = copied.as_ref().map_or(task.dir.clone(), |c| PathBuf::from(&c.dir));
        Home::private(scratch).map_err(|why| refuse(Code::Internal, why, None))?;
        let stop = task.live.lock().unwrap().stop.clone();
        let hosted: Vec<Spec> = {
            let links = self.0.links.lock().unwrap();
            let tools = links
                .values()
                .filter(|l| l.listening && l.conversation == task.conversation)
                .flat_map(|l| l.tools.iter());
            tools
                .map(|t| Spec {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    input: t.input.clone().into(),
                })
                .collect()
        };
        let shape = prompt::Shape {
            write: pinned.write,
            commands: pinned.write && Fence::find().is_ok(),
            schema: pinned.schema.is_some(),
            role: pinned.role.as_deref(),
        };
        let after = |seconds: f64| {
            let left = (since as f64 + seconds * 1000.0 - store::now() as f64).max(0.0);
            tokio::time::Instant::now() + Duration::from_millis(left as u64)
        };
        if let Some(name) = pinned.model.strip_prefix("claude/") {
            let (session, resume, earlier, asked) = {
                let mut live = task.live.lock().unwrap();
                let resume = live.session.is_some();
                let session = live.session.get_or_insert_with(claude::session).clone();
                if !resume {
                    task.log.append(&Record::Session { id: session.clone() }, true);
                }
                // Where this turn's own prompt sits; after it comes work the turn already did.
                let at = live.messages.iter().rposition(|m| matches!(m, Message::User { .. })).unwrap_or(0);
                let worked = live.messages.len() > at + 1;
                let earlier = if resume { None } else { claude::history(&live.messages[..at]) };
                (session, resume, earlier, (!(resume && worked)).then(|| pinned.prompt.clone()))
            };
            let schema = pinned.schema.clone().map(serde_json::Value::from);
            let run = claude::Run {
                dir: &dir,
                model: name,
                effort: pinned.effort.as_deref(),
                write: pinned.write,
                schema: schema.as_ref(),
                role: pinned.role.as_deref(),
                session: &session,
                resume,
                stop: &stop,
                timeout: after(pinned.timeout),
            };
            let finish = claude::run(
                &run,
                asked.as_deref(),
                earlier,
                &Bridge {
                    runtime: self.clone(),
                    task: task.clone(),
                },
            )
            .await;
            let patch = match &copied {
                Some(copied) => workspace::patch(copied, scratch, &task.folder.join("patch")).await,
                None => Ok(None),
            };
            return Ok((finish, patch));
        }
        let model = (settings.resolve)(&pinned.model).map_err(|why| refuse(Code::UnknownModel, why, None))?;
        let job = Job {
            model,
            // What the provider calls it: `openai/gpt-5` is `gpt-5` there.
            name: pinned
                .model
                .split_once('/')
                .map_or(pinned.model.clone(), |(_, name)| name.to_string()),
            effort: pinned.effort.clone(),
            system: prompt::system(&dir, shape),
            context: tools::Context {
                dir,
                write: pinned.write,
                scratch: scratch.to_path_buf(),
                stop,
            },
            allowed: pinned.tools.clone(),
            hosted,
            schema: pinned.schema.clone().map(Into::into),
            deadline: pinned.deadline.map(after),
            timeout: after(pinned.timeout),
            backoff: settings.backoff,
        };
        let messages = task.live.lock().unwrap().messages.clone();
        let finish = agent::run(
            &job,
            messages,
            &Bridge {
                runtime: self.clone(),
                task: task.clone(),
            },
        )
        .await;
        let patch = match &copied {
            Some(copied) => workspace::patch(copied, scratch, &task.folder.join("patch")).await,
            None => Ok(None),
        };
        Ok((finish, patch))
    }

    /// Waits until one of `tasks` is no longer running, or `seconds` pass.
    async fn settle(&self, tasks: &[Arc<Task>], seconds: f64, all: bool) {
        let until = tokio::time::Instant::now() + Duration::from_secs_f64(seconds);
        loop {
            let ended = self.0.ended.notified();
            tokio::pin!(ended);
            ended.as_mut().enable();
            let still = tasks.iter().filter(|t| t.running()).count();
            if still == 0 || (!all && still < tasks.len()) {
                return;
            }
            tokio::select! {
                _ = ended => {}
                _ = tokio::time::sleep_until(until) => return,
            }
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.runtime.0.links.lock().unwrap().remove(&self.id);
        // A host tool call this connection was asked to run will never be answered.
        for task in self.runtime.0.tasks.lock().unwrap().values() {
            task.live.lock().unwrap().waiting.retain(|_, (link, _)| *link != self.id);
        }
    }
}

/// Names for tasks that weren't given one.
const WORDS: ([&str; 12], [&str; 12]) = (
    [
        "amber", "brisk", "calm", "deft", "eager", "fair", "glad", "keen", "lucid", "mild", "neat", "quick",
    ],
    [
        "ash", "bay", "cove", "dune", "elm", "fern", "glen", "heron", "isle", "lark", "moss", "reed",
    ],
);

impl Connection {
    /// Answers one request line. The response goes out on the connection's channel, as events do.
    pub async fn handle(&self, line: &str) {
        let (id, result) = match Request::parse(line) {
            Ok(request) => (request.id.clone(), self.answer(request).await),
            Err(error) => {
                let id = serde_json::from_str::<serde_json::Value>(line)
                    .ok()
                    .and_then(|v| serde_json::from_value::<Id>(v.get("id")?.clone()).ok());
                (id, Err(error))
            }
        };
        let mut response = result.unwrap_or_else(|error| Response {
            error: Some(error),
            ..Default::default()
        });
        response.id = id;
        self.send(serde_json::to_string(&response).unwrap_or_default());
    }

    fn send(&self, line: String) {
        if let Some(link) = self.runtime.0.links.lock().unwrap().get(&self.id) {
            let _ = link.out.send(line);
        }
    }

    fn place(&self) -> (PathBuf, String) {
        let links = self.runtime.0.links.lock().unwrap();
        let link = &links[&self.id];
        (link.dir.clone(), link.conversation.clone())
    }

    fn named(&self, names: &[String]) -> Result<Vec<Arc<Task>>, Error> {
        let (_, conversation) = self.place();
        names.iter().map(|name| self.runtime.find(&conversation, name)).collect()
    }

    async fn answer(&self, request: Request) -> Result<Response, Error> {
        let runtime = &self.runtime;
        let (dir, conversation) = self.place();
        match request.op {
            Op::Hello(hello) => {
                let mut links = runtime.0.links.lock().unwrap();
                let link = links.get_mut(&self.id).expect("an open connection");
                (link.listening, link.tools) = (true, hello.tools);
                if let Some(conversation) = hello.conversation {
                    link.conversation = conversation;
                }
                Ok(Response {
                    hello: Some(Welcome {
                        protocol: protocol::VERSION,
                        version: env!("CARGO_PKG_VERSION").into(),
                    }),
                    ..Default::default()
                })
            }
            Op::Start(asked) => {
                let tasks = self.start(asked, &dir, &conversation)?;
                if let Some(seconds) = request.wait {
                    runtime.settle(&tasks, seconds, false).await;
                }
                Ok(replied(tasks.iter().map(|t| t.outcome(false)).collect()))
            }
            Op::Send(send) => {
                let task = runtime.find(&conversation, &send.to)?;
                self.follow(&task, send)?;
                if let Some(seconds) = request.wait {
                    runtime.settle(std::slice::from_ref(&task), seconds, false).await;
                }
                Ok(replied(vec![task.outcome(false)]))
            }
            Op::Resume(name) => {
                let task = runtime.find(&conversation, &name)?;
                {
                    let mut live = task.live.lock().unwrap();
                    if live.running {
                        return Err(refuse(
                            Code::Busy,
                            format!("{name} is running"),
                            Some("collect it, or stop it first".into()),
                        ));
                    }
                    if live.finish.as_ref().is_some_and(|f| f.state == State::Succeeded) {
                        return Err(refuse(
                            Code::Invalid,
                            format!("{name} succeeded, so there is nothing to resume"),
                            Some("send it a follow-up instead".into()),
                        ));
                    }
                    let at = store::now();
                    task.log.append(&Record::Resumed { asked: true, at }, true);
                    (live.since, live.restarts, live.finish, live.running, live.stop) = (at, 0, None, true, Stop::default());
                }
                runtime.drive(task.clone());
                if let Some(seconds) = request.wait {
                    runtime.settle(std::slice::from_ref(&task), seconds, false).await;
                }
                Ok(replied(vec![task.outcome(false)]))
            }
            Op::Stop(names) => {
                let tasks = self.named(&names)?;
                for task in &tasks {
                    task.live.lock().unwrap().stop.set();
                }
                // A stop takes effect at once; the wait is only for each turn to write its ending.
                runtime.settle(&tasks, 10.0, true).await;
                Ok(replied(tasks.iter().map(|t| t.outcome(false)).collect()))
            }
            Op::Collect(names) => {
                let tasks = self.named(&names)?;
                runtime.settle(&tasks, request.wait.unwrap_or(WAIT), false).await;
                Ok(replied(tasks.iter().map(|t| t.outcome(false)).collect()))
            }
            Op::Show(name) => Ok(replied(vec![runtime.find(&conversation, &name)?.outcome(true)])),
            Op::List(list) => {
                let mut tasks: Vec<Arc<Task>> = runtime
                    .0
                    .tasks
                    .lock()
                    .unwrap()
                    .values()
                    .filter(|t| list.all == Some(true) || t.conversation == conversation)
                    .cloned()
                    .collect();
                tasks.sort_by(|a, b| b.created.cmp(&a.created).then(a.name.cmp(&b.name)));
                let line = |task: &Arc<Task>| {
                    let live = task.live.lock().unwrap();
                    live.messages.iter().find_map(|m| {
                        if let Message::User { text } = m {
                            text.lines().next().map(String::from)
                        } else {
                            None
                        }
                    })
                };
                Ok(replied(
                    tasks
                        .iter()
                        .take(50)
                        .map(|t| Outcome {
                            task: line(t),
                            ..t.outcome(false)
                        })
                        .collect(),
                ))
            }
            Op::Roles(_) => Ok(Response {
                roles: Some(roles::roles(&dir)),
                ..Default::default()
            }),
            Op::Events(replay) => {
                if !runtime.0.links.lock().unwrap()[&self.id].listening {
                    return Err(refuse(Code::Invalid, "events needs a connection that said hello", None));
                }
                let tasks: Vec<Arc<Task>> = runtime
                    .0
                    .tasks
                    .lock()
                    .unwrap()
                    .values()
                    .filter(|t| t.conversation == conversation)
                    .cloned()
                    .collect();
                for task in tasks {
                    let live = task.live.lock().unwrap();
                    // A task the caller names is replayed from where it left off; one it doesn't
                    // know of, only if it is running now.
                    let after = match replay.after.get(&task.name).and_then(serde_json::Value::as_u64) {
                        Some(seen) => seen,
                        None if live.running => 0,
                        None => continue,
                    };
                    for event in live.events.iter().filter(|e| e.seq > after) {
                        self.send(serde_json::to_string(event).unwrap_or_default());
                    }
                }
                Ok(Response {
                    ok: Some(true),
                    ..Default::default()
                })
            }
            Op::Result(result) => {
                let tasks: Vec<Arc<Task>> = runtime
                    .0
                    .tasks
                    .lock()
                    .unwrap()
                    .values()
                    .filter(|t| t.conversation == conversation)
                    .cloned()
                    .collect();
                let waiting = tasks.iter().find_map(|t| t.live.lock().unwrap().waiting.remove(&result.call));
                let Some((_, answer)) = waiting else {
                    return Err(refuse(
                        Code::Invalid,
                        format!("no call {} is waiting for a result", result.call),
                        None,
                    ));
                };
                let text = |value: serde_json::Value| value.as_str().map(String::from).unwrap_or_else(|| value.to_string());
                let _ = answer.send(match (result.output, result.error) {
                    (Some(output), _) => Ok(text(output)),
                    (None, error) => Err(error.unwrap_or_default()),
                });
                Ok(Response {
                    ok: Some(true),
                    ..Default::default()
                })
            }
        }
    }

    /// Checks a whole batch, then starts it: nothing runs if anything in it is wrong.
    fn start(&self, asked: Vec<protocol::Task>, dir: &Path, conversation: &str) -> Result<Vec<Arc<Task>>, Error> {
        let runtime = &self.runtime;
        let settings = &runtime.0.settings;
        let mut plans: Vec<Result<Arc<Task>, (String, PathBuf, Pinned)>> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for (i, task) in asked.into_iter().enumerate() {
            let here = format!("start[{i}]");
            if let Some(name) = &task.name {
                if names.contains(name) {
                    return Err(refuse(Code::Invalid, format!("{here}.name repeats {name}"), None));
                }
                names.push(name.clone());
                // A name already in use is that task: a retried request starts nothing twice.
                if let Ok(known) = runtime.find(conversation, name) {
                    plans.push(Ok(known));
                    continue;
                }
            }
            let folder = task.dir.as_ref().map_or(dir.to_path_buf(), |d| dir.join(d));
            let folder = folder
                .canonicalize()
                .ok()
                .filter(|f| f.is_dir())
                .ok_or_else(|| refuse(Code::Invalid, format!("{here}.dir is not a folder: {}", folder.display()), None))?;
            let role = match &task.role {
                None => None,
                Some(wanted) => {
                    let known = roles::roles(&folder);
                    let names: Vec<&str> = known.iter().map(|r| r.name.as_str()).collect();
                    let hint = if names.is_empty() {
                        "no roles were found for that folder".to_string()
                    } else {
                        format!("the roles are {}", names.join(", "))
                    };
                    Some(
                        known
                            .iter()
                            .find(|r| r.name == *wanted)
                            .cloned()
                            .ok_or_else(|| refuse(Code::UnknownModel, format!("{here}.role names no role: {wanted}"), Some(hint)))?,
                    )
                }
            };
            let role = role.as_ref();
            let model = task.turn.model.or(role.and_then(|r| r.model.clone())).or(settings.model.clone());
            let model = model.ok_or_else(|| refuse(Code::UnknownModel, format!("{here} names no model and no default is set"), None))?;
            runtime
                .known(&model)
                .map_err(|why| refuse(Code::UnknownModel, format!("{here}.model: {why}"), None))?;
            let deadline = task.turn.deadline;
            let pinned = Pinned {
                turn: 0,
                prompt: task.prompt,
                model,
                effort: task.turn.effort.or(role.and_then(|r| r.effort.clone())),
                write: task.turn.write.or(role.and_then(|r| r.write)).unwrap_or(false),
                schema: task.turn.schema,
                deadline,
                timeout: task.turn.timeout.unwrap_or(deadline.map_or(settings.timeout, |d| d + 60.0)),
                tools: task.turn.tools.or(role.and_then(|r| r.tools.clone())),
                role: role.and_then(|r| r.prompt.clone()),
                at: 0,
            };
            plans.push(Err((task.name.unwrap_or_default(), folder, pinned)));
        }
        let mut tasks = Vec::new();
        for plan in plans {
            let (mut name, folder, pinned) = match plan {
                Ok(known) => {
                    tasks.push(known);
                    continue;
                }
                Err(new) => new,
            };
            let mut all = runtime.0.tasks.lock().unwrap();
            let mut n = store::now() as usize;
            while name.is_empty() || all.contains_key(&(conversation.to_string(), name.clone())) {
                name = format!("{}-{}", WORDS.0[n % 12], WORDS.1[(n / 12) % 12]);
                n = n.wrapping_mul(31).wrapping_add(7);
            }
            let home = settings.home.task(conversation, &name);
            let created = store::now();
            let log = Log::open(&home).map_err(|why| refuse(Code::Internal, why, None))?;
            log.append(
                &Record::Created {
                    name: name.clone(),
                    conversation: conversation.to_string(),
                    dir: folder.to_string_lossy().into_owned(),
                    at: created,
                },
                true,
            );
            let task = Arc::new(Task {
                name: name.clone(),
                conversation: conversation.to_string(),
                dir: folder,
                folder: home,
                created,
                log,
                live: Mutex::default(),
            });
            all.insert((conversation.to_string(), name), task.clone());
            drop(all);
            runtime.begin(&task, pinned);
            tasks.push(task);
        }
        Ok(tasks)
    }

    /// A follow-up: queued for a running turn, a new turn otherwise.
    fn follow(&self, task: &Arc<Task>, send: protocol::Send) -> Result<(), Error> {
        let settings = &self.runtime.0.settings;
        let last = {
            let mut live = task.live.lock().unwrap();
            if live.running {
                task.log.append(
                    &Record::Queued {
                        prompt: send.prompt.clone(),
                    },
                    true,
                );
                live.queued.push(send.prompt);
                return Ok(());
            }
            live.pinned.clone().expect("a task has had a turn")
        };
        let model = send.turn.model.unwrap_or(last.model);
        self.runtime
            .known(&model)
            .map_err(|why| refuse(Code::UnknownModel, format!("send.model: {why}"), None))?;
        let deadline = send.turn.deadline;
        // The model, effort, tools and role carry over; permission to write has to be given again.
        let pinned = Pinned {
            turn: 0,
            prompt: send.prompt,
            model,
            effort: send.turn.effort.or(last.effort),
            write: send.turn.write.unwrap_or(false),
            schema: send.turn.schema,
            deadline,
            timeout: send.turn.timeout.unwrap_or(deadline.map_or(settings.timeout, |d| d + 60.0)),
            tools: send.turn.tools.or(last.tools),
            role: last.role,
            at: 0,
        };
        self.runtime.begin(task, pinned);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent::tests::{calls, says},
        git::tests::git,
        model::{Line, Script},
        tools::tests::temp,
    };
    use serde_json::{Value, json};

    struct Bench {
        runtime: Runtime,
        script: Arc<Script>,
        dir: PathBuf,
    }

    fn settings(home: &Path, script: &Arc<Script>) -> Settings {
        let script = script.clone();
        let resolve: Resolve = Arc::new(move |name| {
            if name == "test/m" {
                Ok(script.clone() as Arc<dyn Model>)
            } else {
                Err(format!("no model called {name}"))
            }
        });
        Settings {
            home: Home(home.to_path_buf()),
            resolve,
            model: Some("test/m".into()),
            backoff: Duration::from_millis(1),
            timeout: 60.0,
            keep: Duration::from_secs(3600),
        }
    }

    fn bench(lines: Vec<Line>) -> Bench {
        let (home, dir, script) = (temp("home"), temp("project"), Arc::new(Script::new(lines)));
        std::fs::write(dir.join("port.txt"), "7341\n").unwrap();
        Bench {
            runtime: Runtime::open(settings(&home, &script)).unwrap(),
            script,
            dir,
        }
    }

    struct Client {
        connection: Connection,
        lines: mpsc::UnboundedReceiver<String>,
        events: Vec<Value>,
        sent: u64,
    }

    impl Bench {
        fn client(&self) -> Client {
            let (connection, lines) = self.runtime.connect(self.dir.clone(), "talk".into());
            Client {
                connection,
                lines,
                events: Vec::new(),
                sent: 0,
            }
        }
    }

    impl Client {
        /// Sends a request and returns its response, keeping the events that came before it.
        async fn ask(&mut self, mut request: Value) -> Value {
            self.sent += 1;
            request["id"] = json!(self.sent);
            self.connection.handle(&request.to_string()).await;
            loop {
                let line: Value = serde_json::from_str(&self.lines.recv().await.unwrap()).unwrap();
                if line.get("id") == Some(&json!(self.sent)) {
                    return line;
                }
                self.events.push(line);
            }
        }

        /// The next event of this kind, waiting for it if it hasn't come.
        async fn event(&mut self, kind: &str) -> Value {
            loop {
                if let Some(at) = self.events.iter().position(|e| e["event"] == kind) {
                    return self.events.remove(at);
                }
                let line = tokio::time::timeout(Duration::from_secs(20), self.lines.recv())
                    .await
                    .expect("an event in time")
                    .unwrap();
                self.events.push(serde_json::from_str(&line).unwrap());
            }
        }
    }

    #[tokio::test]
    async fn a_task_runs_in_the_background_and_its_name_is_its_identity() {
        let bench = bench(vec![calls(&[("read", json!({"path": "port.txt"}))]), says("7341")]);
        let mut client = bench.client();
        let started = client
            .ask(json!({"start": [{"name": "port", "prompt": "Which port?\nCite the file."}], "wait": 20}))
            .await;
        let task = &started["tasks"][0];
        assert_eq!(
            (&task["name"], &task["state"], &task["answer"], &task["turn"]),
            (&json!("port"), &json!("succeeded"), &json!("7341"), &json!(1))
        );
        assert_eq!(task["usage"], json!({"input": 20, "output": 10}));

        let shown = client.ask(json!({"show": "port"})).await;
        assert_eq!(shown["tasks"][0]["steps"][0]["summary"], "port.txt");
        assert_eq!(shown["tasks"][0]["steps"][0]["state"], "done");
        assert_eq!(client.ask(json!({"list": {}})).await["tasks"][0]["task"], "Which port?");

        // The same name again is the same task: no second run, whatever the prompt says.
        let again = client
            .ask(json!({"start": [{"name": "port", "prompt": "something else"}], "wait": 20}))
            .await;
        assert_eq!(again["tasks"][0]["answer"], "7341");
        assert_eq!(bench.script.seen().len(), 2);
        assert_eq!(client.ask(json!({"show": "other"})).await["error"]["code"], "unknown_task");
    }

    #[tokio::test]
    async fn a_claude_model_whose_name_reads_as_a_flag_is_refused() {
        let bench = bench(vec![]);
        let mut client = bench.client();
        for name in ["claude/--dangerously-skip-permissions", "claude/", "claude/a b"] {
            let refused = client.ask(json!({"start": [{"name": "x", "prompt": "p", "model": name}]})).await;
            assert_eq!(refused["error"]["code"], "unknown_model", "{name}: {refused}");
        }
    }

    #[tokio::test]
    async fn a_batch_with_a_mistake_starts_nothing() {
        let bench = bench(vec![says("unused")]);
        let mut client = bench.client();
        let refused = client
            .ask(json!({"start": [{"prompt": "fine"}, {"prompt": "x", "model": "nope/m"}]}))
            .await;
        assert_eq!(
            (&refused["error"]["code"], &refused["error"]["message"]),
            (&json!("unknown_model"), &json!("start[1].model: no model called nope/m"))
        );
        assert_eq!(
            client.ask(json!({"start": [{"prompt": "x", "dir": "missing"}]})).await["error"]["code"],
            "invalid"
        );
        assert_eq!(
            client.ask(json!({"start": [{"prompt": "x", "role": "ghost"}]})).await["error"]["code"],
            "unknown_model"
        );
        assert_eq!(client.ask(json!({"list": {}})).await["tasks"], json!([]));
        assert!(bench.script.seen().is_empty());
        // A task with no name is given one.
        let named = client.ask(json!({"start": [{"prompt": "x"}], "wait": 20})).await;
        assert!(protocol::named(named["tasks"][0]["name"].as_str().unwrap()));
    }

    #[tokio::test]
    async fn a_listening_connection_is_pushed_each_event_and_can_replay_them() {
        let bench = bench(vec![calls(&[("read", json!({"path": "port.txt"}))]), says("7341")]);
        let (mut listener, mut other) = (bench.client(), bench.client());
        assert_eq!(
            listener.ask(json!({"hello": {"protocol": 1, "client": {"name": "test"}}})).await["hello"]["protocol"],
            1
        );
        listener.ask(json!({"start": [{"name": "port", "prompt": "Which port?"}]})).await;
        let done = listener.event("done").await;
        assert_eq!(done["result"]["answer"], "7341");
        let kinds: Vec<(String, u64)> = listener
            .events
            .iter()
            .map(|e| (e["event"].as_str().unwrap().to_string(), e["seq"].as_u64().unwrap()))
            .collect();
        let expected = [("turn", 1), ("step", 2), ("step", 3), ("text", 3)].map(|(k, s)| (k.to_string(), s));
        assert_eq!((kinds, &done["seq"]), (expected.to_vec(), &json!(4)));
        assert_eq!(listener.events[1]["input"], json!({"path": "port.txt"}));
        assert_eq!(listener.events[2]["output"], "1\t7341\n");

        // A connection that never said hello is sent no events, and may not ask for a replay.
        assert_eq!(other.ask(json!({"events": {}})).await["error"]["code"], "invalid");
        assert!(other.events.is_empty());
        other.ask(json!({"hello": {"protocol": 1, "client": {"name": "late"}}})).await;
        other.ask(json!({"events": {"after": {"port": 2}}})).await;
        let replayed: Vec<u64> = other.events.iter().map(|e| e["seq"].as_u64().unwrap()).collect();
        assert_eq!(replayed, [3, 4]);
    }

    #[tokio::test]
    async fn a_follow_up_starts_a_new_turn_or_reaches_the_running_one() {
        let slow = Line {
            delay: 300,
            ..calls(&[("list", json!({}))])
        };
        let bench = bench(vec![says("7341"), says("it is in port.txt"), slow, says("both done")]);
        let mut client = bench.client();
        client
            .ask(json!({"start": [{"name": "port", "prompt": "Which port?"}], "wait": 20}))
            .await;
        let second = client
            .ask(json!({"send": {"to": "port", "prompt": "Where is it set?"}, "wait": 20}))
            .await;
        assert_eq!(
            (&second["tasks"][0]["answer"], &second["tasks"][0]["turn"]),
            (&json!("it is in port.txt"), &json!(2))
        );
        assert_eq!(bench.script.seen()[1].messages.len(), 3);

        client.ask(json!({"send": {"to": "port", "prompt": "List the folder."}})).await;
        while bench.script.seen().len() < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let queued = client.ask(json!({"send": {"to": "port", "prompt": "And say done."}})).await;
        assert_eq!(queued["tasks"][0]["state"], "running");
        let third = client.ask(json!({"collect": ["port"], "wait": 20})).await;
        assert_eq!(
            (&third["tasks"][0]["answer"], &third["tasks"][0]["turn"]),
            (&json!("both done"), &json!(3))
        );
        // The queued follow-up was in front of the model at its next step, after the tool result.
        let last = &bench.script.seen()[3].messages;
        assert!(matches!(&last[last.len() - 1], Message::User { text } if text == "And say done."));
        assert!(matches!(&last[last.len() - 2], Message::Tool { .. }));
    }

    #[tokio::test]
    async fn a_stopped_task_keeps_its_work_and_resumes_only_when_asked() {
        let bench = bench(vec![
            calls(&[("read", json!({"path": "port.txt"}))]),
            Line {
                delay: 60_000,
                ..says("never")
            },
            says("7341"),
        ]);
        let mut client = bench.client();
        client.ask(json!({"start": [{"name": "port", "prompt": "Which port?"}]})).await;
        while bench.script.seen().len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(client.ask(json!({"resume": "port"})).await["error"]["code"], "busy");
        let stopped = client.ask(json!({"stop": ["port"]})).await;
        assert_eq!(stopped["tasks"][0]["state"], "stopped");
        assert_eq!(
            client.ask(json!({"collect": ["port"], "wait": 1})).await["tasks"][0]["state"],
            "stopped"
        );

        let resumed = client.ask(json!({"resume": "port", "wait": 20})).await;
        assert_eq!(
            (&resumed["tasks"][0]["answer"], &resumed["tasks"][0]["turn"]),
            (&json!("7341"), &json!(1))
        );
        // It went on from the transcript: the read was not made again.
        assert_eq!(bench.script.seen()[2].messages.len(), 3);
        assert_eq!(client.ask(json!({"resume": "port"})).await["error"]["code"], "invalid");
    }

    #[tokio::test]
    async fn a_write_task_changes_a_copy_and_hands_back_a_patch() {
        let bench = bench(vec![
            calls(&[("write", json!({"path": "port.txt", "content": "8080\n"}))]),
            says("changed"),
            says("8080"),
        ]);
        git(&bench.dir, &["init", "-q", "-b", "main"]);
        git(&bench.dir, &["add", "."]);
        git(&bench.dir, &["commit", "-qm", "start"]);
        let mut client = bench.client();
        let done = client
            .ask(json!({"start": [{"name": "fix", "prompt": "Use 8080.", "write": true}], "wait": 30}))
            .await;
        let task = &done["tasks"][0];
        assert_eq!(
            (&task["state"], &task["patch"]["files"]),
            (&json!("succeeded"), &json!([{"path": "port.txt", "change": "modified"}])),
            "{task}"
        );
        assert_eq!(
            task["patch"]["base"].as_str().unwrap(),
            git(&bench.dir, &["rev-parse", "HEAD"]).trim()
        );
        assert_eq!(std::fs::read_to_string(bench.dir.join("port.txt")).unwrap(), "7341\n");
        git(&bench.dir, &["apply", task["patch"]["path"].as_str().unwrap()]);
        assert_eq!(std::fs::read_to_string(bench.dir.join("port.txt")).unwrap(), "8080\n");

        // A read-only follow-up looks at the copy, and the patch is still reported.
        let after = client
            .ask(json!({"send": {"to": "fix", "prompt": "What is it now?"}, "wait": 30}))
            .await;
        let third = &bench.script.seen()[2];
        assert!(
            third.system.contains("/copy\n") && !third.tools.contains(&"write".to_string()),
            "{} {:?}",
            third.system,
            third.tools
        );
        assert_eq!(after["tasks"][0]["patch"]["files"][0]["path"], "port.txt");
    }

    #[tokio::test]
    async fn a_host_runs_the_tools_it_offered() {
        let bench = bench(vec![
            calls(&[("ticket", json!({"id": 7}))]),
            says("it is open"),
            calls(&[("ticket", json!({"id": 8}))]),
            says("could not look"),
        ]);
        let mut host = bench.client();
        let tool = json!({"name": "ticket", "description": "Looks up a ticket", "input": {"type": "object"}});
        host.ask(json!({"hello": {"protocol": 1, "client": {"name": "test"}, "tools": [tool]}}))
            .await;
        host.ask(json!({"start": [{"name": "t7", "prompt": "Is ticket 7 open?"}]})).await;
        let asked = host.event("tool").await;
        assert_eq!(
            (&asked["name"], &asked["input"], &asked["call"]),
            (&json!("ticket"), &json!({"id": 7}), &json!("t7:c1"))
        );
        assert_eq!(
            host.ask(json!({"result": {"call": "t7:c1", "output": {"state": "open"}}})).await["ok"],
            true
        );
        assert_eq!(host.event("done").await["result"]["answer"], "it is open");
        assert!(matches!(&bench.script.seen()[1].messages[2], Message::Tool { text, failed: false, .. } if text == "{\"state\":\"open\"}"));
        assert_eq!(
            host.ask(json!({"result": {"call": "t7:c1", "output": 1}})).await["error"]["code"],
            "invalid"
        );

        // When the host goes away mid-call, the call fails and the task goes on.
        let mut watcher = bench.client();
        host.ask(json!({"start": [{"name": "t8", "prompt": "Is ticket 8 open?"}]})).await;
        host.event("tool").await;
        drop(host);
        let ended = watcher.ask(json!({"collect": ["t8"], "wait": 20})).await;
        assert_eq!(ended["tasks"][0]["answer"], "could not look");
        assert!(matches!(&bench.script.seen()[3].messages[2], Message::Tool { failed: true, .. }));
    }

    #[tokio::test]
    async fn a_role_sets_what_a_task_is_and_the_task_can_override_it() {
        let bench = bench(vec![says("no races"), says("ok")]);
        std::fs::create_dir_all(bench.dir.join(".claude/agents")).unwrap();
        std::fs::write(
            bench.dir.join(".claude/agents/reviewer.md"),
            "---\nname: reviewer\ntools: Read, Grep\n---\nReview for races.\n",
        )
        .unwrap();
        let mut client = bench.client();
        assert_eq!(client.ask(json!({"roles": {}})).await["roles"][0]["name"], "reviewer");
        client.ask(json!({"start": [{"name": "r", "prompt": "Review.", "role": "reviewer"}, {"name": "s", "prompt": "Review.", "role": "reviewer", "tools": ["list"]}], "wait": 20})).await;
        client.ask(json!({"collect": ["s"], "wait": 20})).await;
        let seen = bench.script.seen();
        let (r, s) = if seen[0].tools == ["list"] {
            (&seen[1], &seen[0])
        } else {
            (&seen[0], &seen[1])
        };
        assert!(r.system.contains("# Your role\n\nReview for races.") && r.tools == ["read", "grep"]);
        assert_eq!(s.tools, ["list"]);
    }

    #[tokio::test]
    async fn a_task_is_forgotten_once_it_has_been_finished_long_enough() {
        let (home, dir) = (temp("home"), temp("project"));
        let script = Arc::new(Script::new(vec![
            says("done"),
            Line {
                delay: 60_000,
                ..says("late")
            },
        ]));
        let runtime = Runtime::open(Settings {
            keep: Duration::ZERO,
            ..settings(&home, &script)
        })
        .unwrap();
        let (connection, lines) = runtime.connect(dir, "talk".into());
        let mut client = Client {
            connection,
            lines,
            events: Vec::new(),
            sent: 0,
        };
        client.ask(json!({"start": [{"name": "old", "prompt": "x"}], "wait": 20})).await;
        client.ask(json!({"start": [{"name": "busy", "prompt": "x"}]})).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let folder = Home(home).task("talk", "old");
        assert!(folder.join("log.jsonl").exists());
        assert_eq!(runtime.sweep(), 1);
        // The finished one is gone from disk and from the list; the running one is left alone.
        assert!(!folder.exists() && folder.parent().unwrap().exists());
        let listed = client.ask(json!({"list": {}})).await;
        assert_eq!(
            listed["tasks"].as_array().unwrap().iter().map(|t| &t["name"]).collect::<Vec<_>>(),
            [&json!("busy")]
        );
    }

    /// A task's log as a runtime that died mid-turn would leave it.
    fn unfinished(home: &Path, dir: &Path, at: u64, restarts: usize) {
        let log = Log::open(&Home(home.to_path_buf()).task("talk", "port")).unwrap();
        let pinned = Pinned {
            turn: 1,
            prompt: "Which port?".into(),
            model: "test/m".into(),
            effort: None,
            write: false,
            schema: None,
            deadline: None,
            timeout: 50.0,
            tools: None,
            role: None,
            at,
        };
        let call = Call {
            id: "c1".into(),
            name: "read".into(),
            input: json!({"path": "port.txt"}),
        };
        let mut records = vec![
            Record::Created {
                name: "port".into(),
                conversation: "talk".into(),
                dir: dir.to_string_lossy().into_owned(),
                at,
            },
            Record::Turn { pinned },
            Record::Message {
                message: Message::User {
                    text: "Which port?".into(),
                },
            },
            Record::Event {
                event: Event {
                    task: "port".into(),
                    seq: 1,
                    kind: Kind::Turn { turn: 1 },
                },
            },
            Record::Message {
                message: Message::Assistant {
                    text: String::new(),
                    reasoning: None,
                    calls: vec![call],
                    usage: None,
                },
            },
        ];
        records.extend((0..restarts).map(|_| Record::Resumed { asked: false, at }));
        for record in records {
            log.append(&record, false);
        }
    }

    #[tokio::test]
    async fn a_turn_the_last_runtime_left_unfinished_is_picked_up_a_bounded_number_of_times() {
        let (home, dir, script) = (temp("home"), temp("project"), Arc::new(Script::says(&["7341"])));
        unfinished(&home, &dir, store::now(), 0);
        let runtime = Runtime::open(settings(&home, &script)).unwrap();
        let (connection, lines) = runtime.connect(dir.clone(), "talk".into());
        let mut client = Client {
            connection,
            lines,
            events: Vec::new(),
            sent: 0,
        };
        assert_eq!(
            client.ask(json!({"collect": ["port"], "wait": 20})).await["tasks"][0]["answer"],
            "7341"
        );
        // The call that was cut off is not made again: the model is told its outcome is unknown.
        assert!(matches!(&script.seen()[0].messages[2], Message::Tool { text, failed: true, .. } if text == agent::INTERRUPTED));

        let (home, script) = (temp("home"), Arc::new(Script::says(&["never"])));
        unfinished(&home, &dir, store::now(), RESTARTS as usize);
        let runtime = Runtime::open(settings(&home, &script)).unwrap();
        let (connection, lines) = runtime.connect(dir.clone(), "talk".into());
        let mut client = Client {
            connection,
            lines,
            events: Vec::new(),
            sent: 0,
        };
        let lost = client.ask(json!({"collect": ["port"], "wait": 20})).await;
        assert_eq!(
            (&lost["tasks"][0]["state"], &lost["tasks"][0]["error"]["code"]),
            (&json!("failed"), &json!("lost"))
        );
        assert!(script.seen().is_empty() && !runtime.idle());
    }

    #[tokio::test]
    async fn a_restart_does_not_give_a_turn_its_time_again() {
        let (home, dir, script) = (
            temp("home"),
            temp("project"),
            Arc::new(Script::new(vec![Line {
                delay: 60_000,
                ..says("late")
            }])),
        );
        unfinished(&home, &dir, store::now() - 100_000, 0);
        let runtime = Runtime::open(settings(&home, &script)).unwrap();
        let (connection, lines) = runtime.connect(dir, "talk".into());
        let mut client = Client {
            connection,
            lines,
            events: Vec::new(),
            sent: 0,
        };
        assert_eq!(
            client.ask(json!({"collect": ["port"], "wait": 20})).await["tasks"][0]["error"]["code"],
            "timeout"
        );
        drop(client);
        assert!(runtime.idle());
    }
}
