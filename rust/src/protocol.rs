//! The protocol's messages: what a caller sends ([`Request`]), what the runtime answers
//! ([`Response`]) and what it pushes on a connection ([`Event`]). Each is one JSON object on one
//! line. `rework/protocol.md` explains them and `rework/protocol.json` is the same contract as a
//! JSON Schema; a test here keeps the examples in that page parsing.
//!
//! Read a request with [`Request::parse`], which reports a mistake as the [`Error`] to send back.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The protocol version a `hello` names. Adding a field doesn't change it.
pub const VERSION: u32 = 1;

/// The longest `wait`, `deadline` or `timeout`, in seconds.
pub const LONGEST: f64 = 2_000_000.0;

/// What a caller uses to match a response to its request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Id {
    Number(i64),
    Text(String),
}

/// One request: exactly one operation, an optional `id` and, where the operation waits, `wait`.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: Option<Id>,
    /// Seconds to wait for a task to finish before answering.
    pub wait: Option<f64>,
    pub op: Op,
}

/// The operations. The key that names one in JSON is its name here in lower case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Hello(Hello),
    Start(Vec<Task>),
    Send(Send),
    Resume(String),
    Stop(Vec<String>),
    Collect(Vec<String>),
    Show(String),
    List(List),
    Roles(Empty),
    Events(Replay),
    Result(ToolResult),
}

const OPS: &str = "hello, start, send, resume, stop, collect, show, list, roles, events, result";

/// The first line of a connection: who the host is, whose tasks these are, and which tools the
/// host will run when a task calls them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub protocol: u32,
    pub client: Client,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<HostTool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Client {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// A tool the host runs under its own permissions. `input` is a JSON Schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostTool {
    pub name: String,
    pub description: String,
    pub input: Map<String, Value>,
}

/// The settings of one turn, shared by a new task and a follow-up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The task may edit and run commands, in a copy; its result carries a patch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write: Option<bool>,
    /// A JSON Schema the answer must match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Map<String, Value>>,
    /// Seconds after which the model is told to answer with what it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<f64>,
    /// Seconds after which the turn fails, restarts included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    /// The tools the model may call. `None` allows all that are otherwise permitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
}

/// A task to start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub prompt: String,
    /// The caller's name for it, unique in a conversation. Starting a name already used returns
    /// that task and starts nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(flatten)]
    pub turn: Turn,
}

/// A follow-up to a task: a new turn if it has finished, read at the next step if it is running.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Send {
    pub to: String,
    pub prompt: String,
    #[serde(flatten)]
    pub turn: Turn,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// Every conversation's tasks, not only this one's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// Asks for the events a connection missed: for each task, those after the `seq` given.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub after: Map<String, Value>,
}

/// The host's answer to a `tool` event: exactly one of `output` and `error`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolResult {
    pub call: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    Invalid,
    UnknownTask,
    Busy,
    UnknownModel,
    Auth,
    Limit,
    Provider,
    Schema,
    Timeout,
    Lost,
    Tool,
    Internal,
}

/// Why a request or a task failed. `hint` says what to do about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Error {
    pub code: Code,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Error {
    pub fn invalid(message: impl Into<String>) -> Self {
        Error {
            code: Code::Invalid,
            message: message.into(),
            hint: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Succeeded,
    Failed,
    Stopped,
}

/// Tokens a task has used, summed over its turns.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changed {
    pub path: String,
    pub change: Change,
}

/// What a write task changed: a file for `git apply`, the commit it was cut from, and the files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub path: String,
    /// Absent when the folder is not a repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub files: Vec<Changed>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Progress {
    Started,
    Done,
    Failed,
    /// The start was recorded and no end: check what happened before doing it again.
    Unknown,
}

/// A tool call ask ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub call: String,
    pub tool: String,
    pub summary: String,
    pub state: Progress,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

/// A task as reported to a caller. Check `state` before using `answer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub name: String,
    pub state: State,
    /// Text, or the value the task's schema asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Value>,
    /// The answer was given at the deadline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<Patch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrying: Option<String>,
    /// The first line of the first prompt, with `list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<Step>>,
}

/// A named bundle of settings for a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Role {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write: Option<bool>,
    /// The file it was read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    pub protocol: u32,
    /// The runtime's own version.
    pub version: String,
}

/// The answer to one request. It holds `tasks`, `error`, `hello`, `roles` or `ok`; `tasks` may
/// come with an `error` when only some of a batch started.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<Outcome>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hello: Option<Welcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<Role>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
}

/// Something that happened to a task, pushed on a connection. `seq` counts up per task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub task: String,
    pub seq: u64,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Kind {
    /// A turn began. Logged, so the events after it have a `seq` to follow.
    Turn {
        turn: u32,
    },
    /// A tool call ask ran: `started`, then `done` or `failed` with the same `call`.
    Step(Step),
    Text {
        delta: String,
    },
    Reasoning {
        delta: String,
    },
    /// Ask wants the host to run one of its tools. The host answers with a `result` request.
    Tool {
        call: String,
        name: String,
        input: Value,
    },
    Retrying {
        reason: String,
        attempt: u32,
    },
    /// The turn ended.
    Done {
        result: Box<Outcome>,
    },
}

/// Whether `name` can name a task: lower-case letters, digits and hyphens, 63 at most, not
/// starting with a hyphen.
pub fn named(name: &str) -> bool {
    let ok = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    let bytes = name.as_bytes();
    !bytes.is_empty() && bytes.len() <= 63 && ok(bytes[0]) && bytes.iter().all(|&c| ok(c) || c == b'-')
}

fn seconds(value: f64, what: &str) -> Result<(), Error> {
    if value.is_finite() && (0.0..=LONGEST).contains(&value) {
        return Ok(());
    }
    Err(Error::invalid(format!("{what} is a number of seconds, {LONGEST} at most")))
}

fn name(value: &str, what: &str) -> Result<(), Error> {
    if named(value) {
        return Ok(());
    }
    Err(Error {
        hint: Some("a name is lower-case letters, digits and hyphens, such as auth-review".into()),
        ..Error::invalid(format!("{what} is not a task name: {value}"))
    })
}

const TURN: [&str; 7] = ["model", "effort", "write", "schema", "deadline", "timeout", "tools"];

/// Refuses a field a task or follow-up doesn't have. Serde can't: `Turn` is flattened into both,
/// and a flattened struct lets unknown fields through.
fn only(value: &Value, own: &[&str], what: &str) -> Result<(), Error> {
    let Some(map) = value.as_object() else { return Ok(()) };
    match map.keys().find(|k| !own.contains(&k.as_str()) && !TURN.contains(&k.as_str())) {
        None => Ok(()),
        Some(key) => Err(Error {
            hint: Some(format!("it takes {}, {}", own.join(", "), TURN.join(", "))),
            ..Error::invalid(format!("{what} has unknown key {key}"))
        }),
    }
}

fn turn(turn: &Turn, what: &str) -> Result<(), Error> {
    if let Some(v) = turn.deadline {
        seconds(v, &format!("{what}.deadline"))?;
    }
    if let Some(v) = turn.timeout {
        seconds(v, &format!("{what}.timeout"))?;
    }
    Ok(())
}

impl Request {
    /// Reads one line. An `Err` is the error to answer with.
    pub fn parse(line: &str) -> Result<Request, Error> {
        let example = || Some(r#"{"start": [{"prompt": "..."}]}"#.to_string());
        let mut map: Map<String, Value> = serde_json::from_str(line).map_err(|_| Error {
            hint: example(),
            ..Error::invalid("a request is one JSON object")
        })?;
        let id = match map.remove("id") {
            None => None,
            Some(v) => Some(serde_json::from_value(v).map_err(|_| Error::invalid("id is a string or a whole number"))?),
        };
        let wait = match map.remove("wait") {
            None => None,
            Some(v) => {
                let n = v.as_f64().unwrap_or(f64::NAN);
                seconds(n, "wait")?;
                Some(n)
            }
        };
        if map.len() != 1 {
            return Err(Error {
                hint: example(),
                ..Error::invalid(format!("a request holds exactly one of {OPS}"))
            });
        }
        let key = map.keys().next().cloned().unwrap_or_default();
        match (key.as_str(), &map[&key]) {
            ("start", Value::Array(tasks)) => {
                for (i, t) in tasks.iter().enumerate() {
                    only(t, &["prompt", "name", "role", "dir"], &format!("start[{i}]"))?;
                }
            }
            ("send", value) => only(value, &["to", "prompt"], "send")?,
            _ => {}
        }
        let op: Op = serde_json::from_value(Value::Object(map)).map_err(|e| {
            let text = e.to_string();
            if text.starts_with("unknown variant") {
                Error {
                    hint: Some(format!("the operations are {OPS}")),
                    ..Error::invalid(format!("unknown operation {key}"))
                }
            } else {
                Error::invalid(format!("{key}: {text}"))
            }
        })?;
        let waits = matches!(op, Op::Start(_) | Op::Send(_) | Op::Resume(_) | Op::Collect(_));
        if wait.is_some() && !waits {
            return Err(Error::invalid(format!("{key} takes no wait")));
        }
        match &op {
            Op::Hello(h) if h.protocol != VERSION => {
                return Err(Error::invalid(format!("this ask speaks protocol {VERSION}, not {}", h.protocol)));
            }
            Op::Start(tasks) => {
                if tasks.is_empty() {
                    return Err(Error::invalid("start needs at least one task"));
                }
                for (i, t) in tasks.iter().enumerate() {
                    if t.prompt.trim().is_empty() {
                        return Err(Error::invalid(format!("start[{i}] needs a prompt")));
                    }
                    if let Some(n) = &t.name {
                        name(n, &format!("start[{i}].name"))?;
                    }
                    turn(&t.turn, &format!("start[{i}]"))?;
                }
            }
            Op::Send(s) => {
                name(&s.to, "send.to")?;
                if s.prompt.trim().is_empty() {
                    return Err(Error::invalid("send needs a prompt"));
                }
                turn(&s.turn, "send")?;
            }
            Op::Resume(n) | Op::Show(n) => name(n, &key)?,
            Op::Stop(names) | Op::Collect(names) => {
                if names.is_empty() {
                    return Err(Error::invalid(format!("{key} needs at least one task name")));
                }
                for n in names {
                    name(n, &key)?;
                }
            }
            Op::Events(r) => {
                for (task, seq) in &r.after {
                    name(task, "events.after")?;
                    if !seq.is_u64() {
                        return Err(Error::invalid(format!("events.after.{task} is the last seq seen")));
                    }
                }
            }
            Op::Result(r) if r.output.is_some() == r.error.is_some() => {
                return Err(Error::invalid("result holds exactly one of output and error"));
            }
            _ => {}
        }
        Ok(Request { id, wait, op })
    }

    /// The request as the JSON object a caller would send.
    pub fn to_value(&self) -> Value {
        let mut value = serde_json::to_value(&self.op).unwrap_or_default();
        if let Some(map) = value.as_object_mut() {
            if let Some(id) = &self.id {
                map.insert("id".into(), serde_json::to_value(id).unwrap_or_default());
            }
            if let Some(wait) = self.wait {
                map.insert("wait".into(), wait.into());
            }
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(line: &str) -> String {
        Request::parse(line).expect_err(line).message
    }

    #[test]
    fn the_examples_in_the_protocol_page_are_messages() {
        let page = include_str!("../../rework/protocol.md");
        let block = page
            .split("```json\n")
            .nth(1)
            .and_then(|b| b.split("```").next())
            .expect("an example block");
        let mut seen = (0, 0, 0);
        for line in block.lines() {
            let value: Value = serde_json::from_str(line).expect(line);
            // Read as what it is, written back, it must be the same object: nothing dropped or added.
            let back = if value.get("event").is_some() {
                seen.0 += 1;
                serde_json::to_value(serde_json::from_value::<Event>(value.clone()).expect(line)).unwrap()
            } else if value.get("tasks").is_some() {
                seen.1 += 1;
                serde_json::to_value(serde_json::from_value::<Response>(value.clone()).expect(line)).unwrap()
            } else {
                seen.2 += 1;
                Request::parse(line).expect(line).to_value()
            };
            assert_eq!(back, value);
        }
        assert_eq!(seen, (3, 1, 1));
    }

    #[test]
    fn a_request_holds_exactly_one_operation() {
        assert!(refused(r#"{"start": [{"prompt": "x"}], "stop": ["a"]}"#).starts_with("a request holds exactly one of"));
        assert!(refused(r#"{"id": 1}"#).starts_with("a request holds exactly one of"));
        assert_eq!(refused(r#"{"strat": []}"#), "unknown operation strat");
        assert_eq!(refused("[]"), "a request is one JSON object");
    }

    #[test]
    fn a_misspelled_field_is_refused_not_ignored() {
        assert_eq!(
            refused(r#"{"start": [{"prompt": "x", "modle": "y"}]}"#),
            "start[0] has unknown key modle"
        );
        assert_eq!(
            refused(r#"{"send": {"to": "a", "prompt": "x", "dedline": 5}}"#),
            "send has unknown key dedline"
        );
        assert!(Request::parse(r#"{"list": {"al": true}}"#).is_err());
    }

    #[test]
    fn seconds_are_finite_and_bounded() {
        for wait in ["-1", "1e999", "2000001", "\"30\""] {
            let line = format!(r#"{{"collect": ["a"], "wait": {wait}}}"#);
            assert!(Request::parse(&line).is_err(), "{line}");
        }
        assert!(refused(r#"{"start": [{"prompt": "x", "deadline": -5}]}"#).starts_with("start[0].deadline"));
        assert_eq!(refused(r#"{"show": "a", "wait": 5}"#), "show takes no wait");
        assert_eq!(Request::parse(r#"{"collect": ["a"], "wait": 30}"#).unwrap().wait, Some(30.0));
    }

    #[test]
    fn a_task_name_is_lower_case_letters_digits_and_hyphens() {
        assert!(named("auth-review") && named("k3f9a2"));
        for bad in ["", "-a", "Auth", "a b", "a/b", &"a".repeat(64)] {
            assert!(!named(bad), "{bad}");
        }
        assert!(refused(r#"{"start": [{"prompt": "x", "name": "../x"}]}"#).starts_with("start[0].name"));
        assert!(refused(r#"{"stop": ["A"]}"#).starts_with("stop is not a task name"));
    }

    #[test]
    fn a_tool_result_is_an_output_or_an_error() {
        assert!(Request::parse(r#"{"result": {"call": "c1", "output": null}}"#).is_err());
        assert!(Request::parse(r#"{"result": {"call": "c1", "output": 1, "error": "x"}}"#).is_err());
        assert!(Request::parse(r#"{"result": {"call": "c1", "error": "denied"}}"#).is_ok());
    }

    #[test]
    fn an_error_code_is_written_in_snake_case() {
        let e = Error {
            code: Code::UnknownTask,
            message: "no task port".into(),
            hint: None,
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"code":"unknown_task","message":"no task port"}"#
        );
    }
}
