//! The one interface between ask and a model: [`Model`] takes a conversation and gives back the
//! next assistant message. The loop in `agent.rs` knows nothing else about providers. The real
//! implementation will be a thin adapter over the `aroai` crate; until then [`Script`] replays
//! written replies, which is also what the tests run on.

use crate::protocol::Usage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Mutex, time::Duration};

/// One entry of a task's transcript. The transcript is only ever appended to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    /// What the caller asked, first or as a follow-up.
    User { text: String },
    /// Something the runtime tells the model (the deadline passed, the answer didn't match the
    /// schema). Kept apart from `User` so it is never mistaken for the caller's words.
    Note { text: String },
    Assistant {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        calls: Vec<Call>,
        /// What the reply cost. A task's usage is the sum over its transcript.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    /// The result of one call.
    Tool {
        call: String,
        name: String,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
    },
}

/// A tool call the model asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// A tool as the model is shown it. `input` is a JSON Schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub name: String,
    pub description: String,
    pub input: Value,
}

/// Everything a model needs for one reply.
#[derive(Debug, Clone, Copy)]
pub struct Prompt<'a> {
    pub model: &'a str,
    pub system: &'a str,
    pub messages: &'a [Message],
    pub tools: &'a [Spec],
    pub effort: Option<&'a str>,
    /// A JSON Schema the final answer must match, for providers that can enforce one.
    pub schema: Option<&'a Value>,
}

/// Text as it streams, before the reply is whole.
#[derive(Debug, Clone, PartialEq)]
pub enum Delta {
    Text(String),
    Reasoning(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub reasoning: Option<String>,
    pub calls: Vec<Call>,
    pub usage: Usage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    Auth,
    Limit,
    Provider,
}

/// Why a model gave no reply. `retry` says whether asking again can help.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub fault: Fault,
    pub message: String,
    pub retry: bool,
}

pub type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Model: Send + Sync {
    /// The next assistant message. `deltas` is called with text as it arrives; the returned
    /// reply holds all of it again.
    fn reply<'a>(&'a self, prompt: Prompt<'a>, deltas: &'a (dyn Fn(Delta) + Send + Sync)) -> Boxed<'a, Result<Reply, Failure>>;
}

/// One written reply of a [`Script`]: text, calls, or an error to fail with.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub reasoning: Option<String>,
    #[serde(default)]
    pub calls: Vec<Asked>,
    #[serde(default)]
    pub usage: Option<Usage>,
    #[serde(default)]
    pub error: Option<Broken>,
    /// Milliseconds to take over the reply.
    #[serde(default)]
    pub delay: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    pub name: String,
    #[serde(default)]
    pub input: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Broken {
    pub fault: Fault,
    pub message: String,
    #[serde(default)]
    pub retry: bool,
}

/// A model that replays written replies in order and keeps every prompt it was sent.
#[derive(Debug, Default)]
pub struct Script {
    lines: Mutex<std::collections::VecDeque<Line>>,
    seen: Mutex<Vec<Seen>>,
    calls: std::sync::atomic::AtomicU64,
}

/// A prompt a [`Script`] was sent, for a test to look at.
#[derive(Debug, Clone)]
pub struct Seen {
    pub system: String,
    pub messages: Vec<Message>,
    pub tools: Vec<String>,
}

impl Script {
    pub fn new(lines: Vec<Line>) -> Self {
        Script {
            lines: Mutex::new(lines.into()),
            ..Default::default()
        }
    }

    /// Reads a script: a JSON array of replies such as `[{"text": "done"}]`.
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str::<Vec<Line>>(json)
            .map(Script::new)
            .map_err(|e| format!("not a script: {e}"))
    }

    /// Replies that only say `text`.
    pub fn says(texts: &[&str]) -> Self {
        Script::new(
            texts
                .iter()
                .map(|t| Line {
                    text: t.to_string(),
                    ..Default::default()
                })
                .collect(),
        )
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

impl Model for Script {
    fn reply<'a>(&'a self, prompt: Prompt<'a>, deltas: &'a (dyn Fn(Delta) + Send + Sync)) -> Boxed<'a, Result<Reply, Failure>> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                system: prompt.system.to_string(),
                messages: prompt.messages.to_vec(),
                tools: prompt.tools.iter().map(|t| t.name.clone()).collect(),
            });
            let line = self.lines.lock().unwrap().pop_front();
            let Some(line) = line else {
                return Err(Failure {
                    fault: Fault::Provider,
                    message: "the script has no more replies".into(),
                    retry: false,
                });
            };
            if line.delay > 0 {
                tokio::time::sleep(Duration::from_millis(line.delay)).await;
            }
            if let Some(e) = line.error {
                return Err(Failure {
                    fault: e.fault,
                    message: e.message,
                    retry: e.retry,
                });
            }
            if let Some(r) = &line.reasoning {
                deltas(Delta::Reasoning(r.clone()));
            }
            if !line.text.is_empty() {
                deltas(Delta::Text(line.text.clone()));
            }
            let calls = line
                .calls
                .into_iter()
                .map(|c| {
                    let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    Call {
                        id: format!("c{n}"),
                        name: c.name,
                        input: c.input,
                    }
                })
                .collect();
            let usage = line.usage.unwrap_or(Usage {
                input: 10,
                output: 5,
                ..Default::default()
            });
            Ok(Reply {
                text: line.text,
                reasoning: line.reasoning,
                calls,
                usage,
            })
        })
    }
}
