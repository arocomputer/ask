//! Ask's own loop: one turn of a task against a [`Model`]. It sends the conversation, runs the
//! tools the model calls, and repeats until the model answers, the caller stops it or its time
//! runs out. Everything it learns goes to its [`Host`] as it happens, so a turn cut off at any
//! point can be picked up from the transcript.

use crate::{
    model::{Boxed, Call, Delta, Fault, Message, Model, Prompt, Spec},
    protocol::{Code, Error, Kind, Progress, State, Step},
    schema, tools,
};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::time::Instant;

/// One turn's settings, fixed when it starts.
pub struct Job {
    pub model: Arc<dyn Model>,
    /// The model's name as the provider knows it.
    pub name: String,
    pub effort: Option<String>,
    pub system: String,
    pub context: tools::Context,
    /// The tools the model may call, by name. `None` allows all the turn otherwise has.
    pub allowed: Option<Vec<String>>,
    /// Tools the host runs.
    pub hosted: Vec<Spec>,
    pub schema: Option<Value>,
    /// When the model is told to answer with what it has.
    pub deadline: Option<Instant>,
    /// When the turn fails.
    pub timeout: Instant,
    /// How long to wait before the first retry of a provider request; it doubles each time.
    pub backoff: Duration,
}

/// What the loop reports to, and asks, while it runs.
pub trait Host: Send + Sync {
    /// Appends to the transcript. Called as each message is known, results one by one.
    fn message(&self, message: Message);
    fn event(&self, kind: Kind);
    /// Follow-ups sent since the last call, to add before the next request.
    fn queued(&self) -> Vec<String>;
    /// Runs a host tool.
    fn call<'a>(&'a self, call: &'a Call) -> Boxed<'a, Result<String, String>>;
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Finish {
    pub state: State,
    pub answer: Option<Value>,
    /// The answer was given at the deadline.
    pub partial: bool,
    pub error: Option<Error>,
}

impl Finish {
    fn failed(code: Code, message: impl Into<String>, hint: Option<&str>) -> Self {
        let error = Error {
            code,
            message: message.into(),
            hint: hint.map(String::from),
        };
        Finish {
            state: State::Failed,
            answer: None,
            partial: false,
            error: Some(error),
        }
    }
}

const RETRIES: u32 = 5;
const DEADLINE: &str = "The deadline for this task has passed. Answer now with what you have found so far, and say what is unfinished. You have no more tool calls.";
pub const INTERRUPTED: &str = "interrupted: this call was cut off and its outcome is unknown. Check what happened before repeating it.";

/// Gives every call the last assistant message left open a result saying its outcome is
/// unknown, so a turn that was cut off never silently repeats a write or a command.
fn mend(messages: &mut Vec<Message>, host: &dyn Host) {
    let Some(at) = messages.iter().rposition(|m| matches!(m, Message::Assistant { .. })) else {
        return;
    };
    let Message::Assistant { calls, .. } = &messages[at] else { return };
    let open: Vec<Call> = calls
        .iter()
        .filter(|c| {
            !messages[at..]
                .iter()
                .any(|m| matches!(m, Message::Tool { call, .. } if *call == c.id))
        })
        .cloned()
        .collect();
    for call in open {
        let message = Message::Tool {
            call: call.id,
            name: call.name,
            text: INTERRUPTED.into(),
            failed: true,
        };
        host.message(message.clone());
        messages.push(message);
    }
}

/// Runs a turn over `messages`, the task's transcript so far ending with what the caller asked.
pub async fn run(job: &Job, mut messages: Vec<Message>, host: &dyn Host) -> Finish {
    tokio::select! {
        finish = turn(job, &mut messages, host) => finish,
        _ = job.context.stop.wait() => Finish { state: State::Stopped, answer: None, partial: false, error: None },
        _ = tokio::time::sleep_until(job.timeout) => Finish::failed(Code::Timeout, "the turn ran out of time", Some("resume it to go on from where it stopped, or set a deadline so it answers with what it has")),
    }
}

async fn turn(job: &Job, messages: &mut Vec<Message>, host: &dyn Host) -> Finish {
    mend(messages, host);
    let allowed = |name: &str| job.allowed.as_ref().is_none_or(|list| list.iter().any(|n| n == name));
    let own: Vec<tools::Tool> = tools::tools(job.context.write)
        .into_iter()
        .filter(|t| allowed(&t.spec.name))
        .collect();
    let specs: Vec<Spec> = own
        .iter()
        .map(|t| t.spec.clone())
        .chain(job.hosted.iter().filter(|s| allowed(&s.name)).cloned())
        .collect();
    let push = |messages: &mut Vec<Message>, message: Message| {
        host.message(message.clone());
        messages.push(message);
    };
    let (mut told, mut mismatches) = (false, 0);
    // The last result of each distinct call, and how often it came back the same.
    let mut repeats: HashMap<String, (String, u32)> = HashMap::new();
    loop {
        for text in host.queued() {
            push(messages, Message::User { text });
        }
        if !told && job.deadline.is_some_and(|at| Instant::now() >= at) {
            told = true;
            push(messages, Message::Note { text: DEADLINE.into() });
        }
        let prompt = Prompt {
            model: &job.name,
            system: &job.system,
            messages,
            tools: if told { &[] } else { &specs },
            effort: job.effort.as_deref(),
            schema: job.schema.as_ref(),
        };
        let mut reply = match ask(job, prompt, host).await {
            Ok(reply) => reply,
            Err(finish) => return finish,
        };
        if told {
            reply.calls.clear();
        }
        let calls = reply.calls.clone();
        push(
            messages,
            Message::Assistant {
                text: reply.text.clone(),
                reasoning: reply.reasoning,
                calls: reply.calls,
                usage: Some(reply.usage),
            },
        );
        if calls.is_empty() {
            if reply.text.trim().is_empty() {
                return Finish::failed(
                    Code::Provider,
                    "the model ended its turn without an answer",
                    Some("resume it, or send a follow-up asking for the answer"),
                );
            }
            let answer = match &job.schema {
                None => Ok(Value::String(reply.text)),
                Some(wanted) => schema::parse(&reply.text).and_then(|value| schema::check(wanted, &value).map(|()| value)),
            };
            match answer {
                Ok(answer) => {
                    return Finish {
                        state: State::Succeeded,
                        answer: Some(answer),
                        partial: told,
                        error: None,
                    };
                }
                Err(why) if mismatches < 2 => {
                    mismatches += 1;
                    push(
                        messages,
                        Message::Note {
                            text: format!(
                                "Your answer doesn't match the required schema: {why}. Reply with only the JSON that matches it."
                            ),
                        },
                    );
                }
                Err(why) => return Finish::failed(Code::Schema, format!("the answer never matched the schema: {why}"), None),
            }
            continue;
        }
        for call in &calls {
            host.event(step(call, Progress::Started, None));
        }
        // Calls run together only when nothing in the step can write.
        let together = calls.len() > 1 && calls.iter().all(|c| own.iter().any(|t| t.spec.name == c.name && t.readonly));
        let mut outputs = Vec::new();
        if together {
            let running: Vec<_> = calls
                .iter()
                .map(|call| {
                    let (call, context) = (call.clone(), job.context.clone());
                    tokio::spawn(async move { tools::run(&call.name, &call.input, &context).await })
                })
                .collect();
            for handle in running {
                outputs.push(handle.await.unwrap_or_else(|e| tools::Output {
                    text: e.to_string(),
                    failed: true,
                    changed: false,
                }));
            }
        }
        for (i, call) in calls.iter().enumerate() {
            let mut output = if together {
                outputs[i].clone()
            } else if own.iter().any(|t| t.spec.name == call.name) {
                tools::run(&call.name, &call.input, &job.context).await
            } else if job.hosted.iter().any(|s| s.name == call.name && allowed(&s.name)) {
                match host.call(call).await {
                    Ok(text) => tools::Output {
                        text,
                        failed: false,
                        changed: true,
                    },
                    Err(text) => tools::Output {
                        text,
                        failed: true,
                        changed: false,
                    },
                }
            } else {
                let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
                tools::Output {
                    text: format!("there is no tool called {}; the tools are {}", call.name, names.join(", ")),
                    failed: true,
                    changed: false,
                }
            };
            let seen = repeats.entry(format!("{} {}", call.name, call.input)).or_default();
            *seen = if seen.0 == output.text {
                (output.text.clone(), seen.1 + 1)
            } else {
                (output.text.clone(), 1)
            };
            if seen.1 >= 3 {
                output.text +=
                    "\n[this call has now given the same result three times; change the arguments, or answer with what you have]";
            }
            host.event(step(
                call,
                if output.failed { Progress::Failed } else { Progress::Done },
                Some(&output.text),
            ));
            push(
                messages,
                Message::Tool {
                    call: call.id.clone(),
                    name: call.name.clone(),
                    text: output.text,
                    failed: output.failed,
                },
            );
        }
    }
}

fn step(call: &Call, state: Progress, output: Option<&str>) -> Kind {
    let clipped = output.map(|text| match text.char_indices().nth(2000) {
        Some((at, _)) => Value::String(format!("{}…", &text[..at])),
        None => Value::String(text.to_string()),
    });
    Kind::Step(Step {
        call: call.id.clone(),
        tool: call.name.clone(),
        summary: tools::summary(&call.input),
        state,
        input: matches!(state, Progress::Started).then(|| call.input.clone()),
        output: clipped,
    })
}

/// One reply, asked for again after a failure that may pass.
async fn ask(job: &Job, prompt: Prompt<'_>, host: &dyn Host) -> Result<crate::model::Reply, Finish> {
    let mut wait = job.backoff;
    let deltas = |delta: Delta| {
        host.event(match delta {
            Delta::Text(delta) => Kind::Text { delta },
            Delta::Reasoning(delta) => Kind::Reasoning { delta },
        })
    };
    for attempt in 1.. {
        match job.model.reply(prompt, &deltas).await {
            Ok(reply) => return Ok(reply),
            Err(failure) if failure.retry && attempt < RETRIES => {
                host.event(Kind::Retrying {
                    reason: failure.message,
                    attempt,
                });
                tokio::time::sleep(wait).await;
                wait *= 2;
            }
            Err(failure) => {
                let (code, hint) = match failure.fault {
                    Fault::Auth => (Code::Auth, Some("sign in to the provider or set its key, then resume")),
                    Fault::Limit => (Code::Limit, Some("wait, then resume; or send the task to another model")),
                    Fault::Provider => (Code::Provider, None),
                };
                return Err(Finish::failed(code, failure.message, hint));
            }
        }
    }
    unreachable!("the loop above returns")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        model::{Asked, Broken, Line, Script},
        stop::Stop,
        tools::tests::{context, temp},
    };
    use serde_json::json;
    use std::sync::Mutex;

    /// A host that keeps what it is told and answers one host tool, `lookup`.
    #[derive(Default)]
    pub(crate) struct Recorder {
        pub messages: Mutex<Vec<Message>>,
        pub events: Mutex<Vec<Kind>>,
        pub queue: Mutex<Vec<String>>,
    }

    impl Host for Recorder {
        fn message(&self, message: Message) {
            self.messages.lock().unwrap().push(message);
        }
        fn event(&self, kind: Kind) {
            self.events.lock().unwrap().push(kind);
        }
        fn queued(&self) -> Vec<String> {
            std::mem::take(&mut self.queue.lock().unwrap())
        }
        fn call<'a>(&'a self, call: &'a Call) -> Boxed<'a, Result<String, String>> {
            Box::pin(async move {
                if call.name == "lookup" {
                    Ok(format!("looked up {}", call.input["key"]))
                } else {
                    Err("no such host tool".into())
                }
            })
        }
    }

    pub(crate) fn calls(list: &[(&str, Value)]) -> Line {
        Line {
            calls: list
                .iter()
                .map(|(name, input)| Asked {
                    name: name.to_string(),
                    input: input.clone(),
                })
                .collect(),
            ..Default::default()
        }
    }

    pub(crate) fn says(text: &str) -> Line {
        Line {
            text: text.into(),
            ..Default::default()
        }
    }

    fn job(script: Vec<Line>, dir: &std::path::Path) -> (Job, Arc<Script>) {
        let script = Arc::new(Script::new(script));
        let job = Job {
            model: script.clone(),
            name: "m".into(),
            effort: None,
            system: "s".into(),
            context: context(dir, false),
            allowed: None,
            hosted: vec![],
            schema: None,
            deadline: None,
            timeout: Instant::now() + Duration::from_secs(60),
            backoff: Duration::from_millis(1),
        };
        (job, script)
    }

    fn asked(text: &str) -> Vec<Message> {
        vec![Message::User { text: text.into() }]
    }

    #[tokio::test]
    async fn runs_the_calls_and_returns_the_answer() {
        let dir = temp("loop");
        std::fs::write(dir.join("a.txt"), "port 7341\n").unwrap();
        let (job, script) = job(
            vec![
                calls(&[("read", json!({"path": "a.txt"})), ("grep", json!({"pattern": "port"}))]),
                says("7341"),
            ],
            &dir,
        );
        let host = Recorder::default();
        let finish = run(&job, asked("which port?"), &host).await;
        assert_eq!((finish.state, finish.answer), (State::Succeeded, Some(json!("7341"))));
        let messages = host.messages.lock().unwrap();
        assert!(matches!(&messages[1], Message::Tool { text, failed: false, .. } if text == "1\tport 7341\n"));
        assert!(matches!(&messages[2], Message::Tool { text, .. } if text == "a.txt:1:port 7341"));
        // The second request carried both results, and each step was started and then done.
        assert_eq!(script.seen()[1].messages.len(), 4);
        let states: Vec<Progress> = host
            .events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|k| if let Kind::Step(s) = k { Some(s.state) } else { None })
            .collect();
        assert_eq!(states, [Progress::Started, Progress::Started, Progress::Done, Progress::Done]);
    }

    #[tokio::test]
    async fn at_the_deadline_the_model_answers_with_what_it_has() {
        let dir = temp("deadline");
        let mut line = calls(&[("write", json!({"path": "x", "content": "y"}))]);
        line.text = "so far: nothing".into();
        let (mut job, script) = job(vec![line], &dir);
        job.deadline = Some(Instant::now());
        let host = Recorder::default();
        let finish = run(&job, asked("look around"), &host).await;
        assert_eq!(
            (finish.state, finish.partial, finish.answer),
            (State::Succeeded, true, Some(json!("so far: nothing")))
        );
        // Told once, offered no tools, and the call it made anyway was dropped, not run.
        let seen = script.seen();
        assert!(
            seen[0].tools.is_empty() && matches!(seen[0].messages.last(), Some(Message::Note { text }) if text.starts_with("The deadline"))
        );
        assert!(matches!(host.messages.lock().unwrap().last(), Some(Message::Assistant { calls, .. }) if calls.is_empty()));
    }
    #[tokio::test]
    async fn an_answer_is_checked_against_the_schema_and_asked_for_again() {
        let dir = temp("schema");
        let (mut job, script) = job(
            vec![says("the port is 7341"), says("{\"port\": \"7341\"}"), says("{\"port\": 7341}")],
            &dir,
        );
        job.schema = Some(json!({"type": "object", "required": ["port"], "properties": {"port": {"type": "integer"}}}));
        let finish = run(&job, asked("port?"), &Recorder::default()).await;
        assert_eq!(finish.answer, Some(json!({"port": 7341})));
        assert!(
            matches!(script.seen()[2].messages.last(), Some(Message::Note { text }) if text.contains("the answer.port must be integer, not string"))
        );

        let (mut job, _) = job_again(&dir);
        job.schema = Some(json!({"type": "object"}));
        let finish = run(&job, asked("port?"), &Recorder::default()).await;
        assert_eq!(finish.error.map(|e| e.code), Some(Code::Schema));
    }

    fn job_again(dir: &std::path::Path) -> (Job, Arc<Script>) {
        job(vec![says("no"), says("no"), says("no")], dir)
    }

    #[tokio::test]
    async fn a_failure_that_may_pass_is_retried_and_one_that_wont_ends_the_turn() {
        let dir = temp("retry");
        let broken = |fault, retry| Line {
            error: Some(Broken {
                fault,
                message: "overloaded".into(),
                retry,
            }),
            ..Default::default()
        };
        let (job, _) = job(vec![broken(Fault::Provider, true), broken(Fault::Limit, true), says("ok")], &dir);
        let host = Recorder::default();
        assert_eq!(run(&job, asked("x"), &host).await.state, State::Succeeded);
        let attempts: Vec<u32> = host
            .events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|k| {
                if let Kind::Retrying { attempt, .. } = k {
                    Some(*attempt)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(attempts, [1, 2]);

        let (job, script) = self::job(vec![broken(Fault::Auth, false), says("never")], &dir);
        let finish = run(&job, asked("x"), &Recorder::default()).await;
        assert_eq!(finish.error.map(|e| e.code), Some(Code::Auth));
        assert_eq!(script.seen().len(), 1);
    }

    #[tokio::test]
    async fn a_call_left_open_is_marked_unknown_and_never_repeated() {
        let dir = temp("mend");
        let (job, script) = job(vec![says("checked")], &dir);
        let cut = vec![
            Message::User { text: "fix it".into() },
            Message::Assistant {
                text: String::new(),
                reasoning: None,
                calls: vec![Call {
                    id: "c1".into(),
                    name: "shell".into(),
                    input: json!({"command": "rm -rf build"}),
                }],
                usage: None,
            },
        ];
        let host = Recorder::default();
        run(&job, cut, &host).await;
        assert!(
            matches!(&script.seen()[0].messages[2], Message::Tool { call, text, failed: true, .. } if call == "c1" && text == INTERRUPTED)
        );
        assert_eq!(host.messages.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_follow_up_a_host_tool_and_a_stop_reach_a_running_turn() {
        let dir = temp("host");
        let (mut job, script) = job(
            vec![
                calls(&[("lookup", json!({"key": "a"})), ("nope", json!({}))]),
                Line {
                    delay: 60_000,
                    ..says("late")
                },
            ],
            &dir,
        );
        job.hosted = vec![Spec {
            name: "lookup".into(),
            description: "d".into(),
            input: json!({}),
        }];
        let host = Recorder::default();
        host.queue.lock().unwrap().push("also check b".into());
        let stop: Stop = job.context.stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stop.set();
        });
        let finish = run(&job, asked("x"), &host).await;
        assert_eq!(finish.state, State::Stopped);
        let seen = script.seen();
        assert!(matches!(&seen[0].messages[1], Message::User { text } if text == "also check b"));
        assert!(seen[0].tools.contains(&"lookup".to_string()));
        assert!(matches!(&seen[1].messages[3], Message::Tool { text, failed: false, .. } if text == "looked up \"a\""));
        assert!(
            matches!(&seen[1].messages[4], Message::Tool { text, failed: true, .. } if text.starts_with("there is no tool called nope"))
        );
    }

    #[tokio::test]
    async fn a_turn_past_its_timeout_fails_with_timeout() {
        let dir = temp("timeout");
        let (mut job, _) = job(
            vec![Line {
                delay: 60_000,
                ..says("late")
            }],
            &dir,
        );
        job.timeout = Instant::now() + Duration::from_millis(50);
        assert_eq!(
            run(&job, asked("x"), &Recorder::default()).await.error.map(|e| e.code),
            Some(Code::Timeout)
        );
    }
}
