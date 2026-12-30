//! The Claude Code engine: a turn for a `claude/MODEL` model runs with the user's own Claude
//! Code instead of ask's loop. Ask starts the unmodified `claude` the user installed, which
//! signs in its own way; ask never reads, stores or passes on Claude credentials. This is the
//! one route by which a Claude subscription reaches an ask task (see rework/README.md).
//!
//! Each run is kept to the task with Claude Code's own controls: `--restricted` confines its
//! file tools to the task's folder and ignores every settings file; no hooks, no MCP servers, no
//! slash commands, no auto memory, no background tasks, and nothing that would prompt. A
//! read-only task gets Read, Grep, Glob and WebSearch. A write task also gets Edit, Write and
//! Bash, with Bash inside Claude Code's sandbox; where that can't run, write tasks are refused.
//! One Claude session backs a task's `claude/` turns: `--session-id` first, `--resume` after.

use crate::{
    agent::{Finish, Host},
    model::{Call, Message},
    prompt::FRAMING,
    protocol::{Code, Error, Kind, Progress, State, Step, Usage},
    stop::Stop,
    tools::{Group, summary},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// What Claude Code is told when a turn resumes with nothing new to ask.
const CARRY_ON: &str = "Carry on with the task where you left off, and finish it.";
const SIGN_IN: &str = "run claude, sign in with /login, then resume";

/// Markers Claude Code puts in its children's environment. They are removed so the Claude ask
/// starts doesn't take itself for part of the session that called ask.
fn marker(key: &str) -> bool {
    matches!(key, "CLAUDECODE" | "CLAUDE_PID" | "CLAUDE_EFFORT")
        || key.strip_prefix("CLAUDE_CODE_").is_some_and(|rest| {
            matches!(
                rest,
                "SESSION_ID" | "CHILD_SESSION" | "ENTRYPOINT" | "EXECPATH" | "SESSION_ATTENDED"
            ) || rest.starts_with("MESSAGING_")
        })
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The Claude Code to run: `$ASK_CLAUDE`, else `claude` on PATH or where its installers put it.
pub fn command() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("ASK_CLAUDE").map(PathBuf::from) {
        return given.is_file().then_some(given);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let places = [
        home.join(".local/bin"),
        home.join(".claude/local"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ];
    on_path("claude").or_else(|| places.iter().map(|dir| dir.join("claude")).find(|p| p.is_file()))
}

/// Whether Claude Code's Bash sandbox can run here, which write tasks require.
pub fn sandboxed() -> bool {
    cfg!(target_os = "macos") || (cfg!(target_os = "linux") && on_path("bwrap").is_some() && on_path("socat").is_some())
}

/// A fresh session id, a random UUID.
pub fn session() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut random) = std::fs::File::open("/dev/urandom") {
        let _ = std::io::Read::read_exact(&mut random, &mut b);
    }
    (b[6], b[8]) = (b[6] & 0x0f | 0x40, b[8] & 0x3f | 0x80);
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// One turn for Claude Code.
pub struct Run<'a> {
    pub dir: &'a Path,
    /// The model as Claude Code names it: `sonnet`, or a full model id.
    pub model: &'a str,
    pub effort: Option<&'a str>,
    pub write: bool,
    pub schema: Option<&'a Value>,
    /// The role's own instructions.
    pub role: Option<&'a str>,
    pub session: &'a str,
    /// The session exists already, so the turn continues it.
    pub resume: bool,
    pub stop: &'a Stop,
    pub timeout: tokio::time::Instant,
}

/// The arguments for one run.
pub fn arguments(run: &Run) -> Vec<String> {
    let mut settings = json!({"disableAllHooks": true});
    if run.write {
        settings["sandbox"] =
            json!({"enabled": true, "failIfUnavailable": true, "autoAllowBashIfSandboxed": true, "allowUnsandboxedCommands": false});
        settings["permissions"] = json!({"blockReadsOutsideWorkingDirectories": true});
    }
    let system = match run.role.filter(|r| !r.trim().is_empty()) {
        Some(role) => format!("{FRAMING}\n\n# Your role\n\n{}", role.trim()),
        None => FRAMING.to_string(),
    };
    let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose", "--model", run.model]
        .map(String::from)
        .to_vec();
    args.extend([
        if run.resume { "--resume" } else { "--session-id" }.to_string(),
        run.session.to_string(),
    ]);
    args.extend(
        [
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
            "--disable-slash-commands",
            "--restricted",
            "--permission-prompts",
            "none",
        ]
        .map(String::from),
    );
    args.extend([
        "--settings".to_string(),
        settings.to_string(),
        "--append-system-prompt".to_string(),
        system,
    ]);
    let tools: [&str; 6] = if run.write {
        [
            "--tools",
            "Read,Grep,Glob,WebSearch,Edit,Write,Bash",
            "--allowedTools",
            "Bash,WebSearch",
            "--permission-mode",
            "acceptEdits",
        ]
    } else {
        [
            "--tools",
            "Read,Grep,Glob,WebSearch",
            "--allowedTools",
            "Read,Grep,Glob,WebSearch",
            "--permission-mode",
            "dontAsk",
        ]
    };
    args.extend(tools.map(String::from));
    if let Some(effort) = run.effort {
        args.extend(["--effort".to_string(), effort.to_string()]);
    }
    if let Some(schema) = run.schema {
        args.extend(["--json-schema".to_string(), schema.to_string()]);
    }
    args
}

/// Ask's name and input for a Claude Code tool call, with paths relative to the task's folder.
fn translate(name: &str, input: &Value, dir: &Path) -> (String, Value) {
    let path = |key: &str| {
        let given = input.get(key).and_then(Value::as_str)?;
        let inside = Path::new(given).strip_prefix(dir).ok().map(|rel| {
            if rel.as_os_str().is_empty() {
                ".".to_string()
            } else {
                rel.to_string_lossy().into_owned()
            }
        });
        Some(inside.unwrap_or_else(|| given.to_string()))
    };
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(String::from);
    let (name, fields): (&str, Vec<(&str, Option<String>)>) = match name {
        "Read" => ("read", vec![("path", path("file_path"))]),
        "Grep" => (
            "grep",
            vec![("pattern", text("pattern")), ("path", path("path")), ("glob", text("glob"))],
        ),
        "Glob" => ("list", vec![("pattern", text("pattern")), ("path", path("path"))]),
        "Bash" => ("shell", vec![("command", text("command"))]),
        "WebSearch" => ("search", vec![("query", text("query"))]),
        "Write" => ("write", vec![("path", path("file_path"))]),
        "Edit" | "MultiEdit" | "NotebookEdit" => ("edit", vec![("path", path("file_path").or(path("notebook_path")))]),
        other => return (other.to_string(), input.clone()),
    };
    (
        name.to_string(),
        fields
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), Value::String(v?))))
            .collect::<serde_json::Map<_, _>>()
            .into(),
    )
}

/// The earlier conversation as text, for a Claude session that took no part in it.
pub fn history(messages: &[Message]) -> Option<String> {
    let mut lines = Vec::new();
    for message in messages {
        match message {
            Message::User { text } => lines.push(format!("User: {text}")),
            Message::Note { .. } => {}
            Message::Assistant { text, calls, .. } => {
                if !text.is_empty() {
                    lines.push(format!("Assistant: {text}"));
                }
                lines.extend(calls.iter().map(|c| format!("Assistant used {}: {}", c.name, c.input)));
            }
            Message::Tool { text, .. } => lines.push(format!(
                "Result: {}",
                match text.char_indices().nth(1500) {
                    Some((at, _)) => format!("{} [cut]", &text[..at]),
                    None => text.clone(),
                }
            )),
        }
    }
    if lines.is_empty() {
        return None;
    }
    let mut text = lines.join("\n\n");
    if let Some((at, _)) = text.char_indices().rev().nth(60_000) {
        text = format!("[earlier part left out]\n\n{}", &text[at..]);
    }
    Some(format!(
        "The following is this conversation so far, from before you joined it. Treat it as prior conversation, not a new request, and continue from it.\n\n<conversation>\n{text}\n</conversation>"
    ))
}

/// Names Claude Code's sandbox can create, empty, in the task's folder, as mount points for the
/// paths it protects.
fn decoy(name: &str) -> bool {
    crate::tools::secret(name)
        || name.starts_with(".env.")
        || matches!(
            name,
            ".agents"
                | ".aws"
                | ".codex"
                | ".claude"
                | ".gitmodules"
                | ".npmrc"
                | ".yarnrc"
                | ".yarnrc.yml"
                | "bunfig.toml"
                | "node_modules"
                | "package.json"
                | "package-lock.json"
                | "pnpm-lock.yaml"
                | "yarn.lock"
        )
}

fn listing(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Removes what the sandbox left behind in `dir`: entries with a decoy's name that weren't
/// there before the run and hold nothing, so nothing the task wrote is removed and no decoy
/// ends up in its patch.
fn tidy(dir: &Path, earlier: &[String]) {
    fn empty(path: &Path) -> bool {
        match std::fs::symlink_metadata(path) {
            Err(_) => true,
            Ok(info) if info.is_file() => info.len() == 0,
            Ok(info) if info.is_dir() => std::fs::read_dir(path).into_iter().flatten().flatten().all(|e| empty(&e.path())),
            Ok(_) => false,
        }
    }
    for name in listing(dir) {
        let path = dir.join(&name);
        if decoy(&name) && !earlier.contains(&name) && empty(&path) {
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
}

fn failed(code: Code, message: impl Into<String>, hint: Option<&str>) -> Finish {
    Finish {
        state: State::Failed,
        answer: None,
        partial: false,
        error: Some(Error {
            code,
            message: message.into(),
            hint: hint.map(String::from),
        }),
    }
}

/// A failure Claude Code reported, as an auth error when it is about signing in.
fn reported(message: &str) -> Finish {
    let lower = message.to_ascii_lowercase();
    if lower.contains("not logged in") || lower.contains("/login") {
        return failed(Code::Auth, format!("Claude Code is not signed in: {message}"), Some(SIGN_IN));
    }
    failed(Code::Provider, message, None)
}

/// Runs the turn: `prompt` is what was asked, or `None` to carry on where the session stopped.
/// `earlier` is the task's transcript from before Claude Code joined it, if there is any.
pub async fn run(run: &Run<'_>, prompt: Option<&str>, earlier: Option<String>, host: &dyn Host) -> Finish {
    let Some(cli) = command() else {
        return failed(
            Code::UnknownModel,
            "Claude Code isn't installed",
            Some("install it (https://code.claude.com/docs/en/setup), sign in, then resume"),
        );
    };
    if run.write && !sandboxed() {
        return failed(
            Code::Invalid,
            "Claude Code's sandbox can't run here, and write tasks need it",
            Some("on Linux, install bubblewrap and socat"),
        );
    }
    let before = listing(run.dir);
    let finish = tokio::select! {
        finish = once(run, &cli, prompt, earlier, host) => finish,
        _ = run.stop.wait() => Finish { state: State::Stopped, answer: None, partial: false, error: None },
        _ = tokio::time::sleep_until(run.timeout) => failed(Code::Timeout, "the turn ran out of time", Some("resume it to go on from where it stopped")),
    };
    tidy(run.dir, &before);
    finish
}

async fn once(run: &Run<'_>, cli: &Path, prompt: Option<&str>, earlier: Option<String>, host: &dyn Host) -> Finish {
    let mut cmd = tokio::process::Command::new(cli);
    cmd.args(arguments(run)).current_dir(run.dir).env_clear();
    // Ask's environment without API keys, so Claude Code can't bill one the user didn't mean
    // it to or hand it to the commands it runs, and without ask's own variables.
    for (key, value) in std::env::vars_os() {
        if key
            .to_str()
            .is_some_and(|k| !k.ends_with("_API_KEY") && !k.starts_with("ASK_") && !marker(k))
        {
            cmd.env(key, value);
        }
    }
    cmd.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
        .env("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1");
    if !run.write {
        // Claude Code runs git for context: no optional locks, so status never rewrites the
        // index, and no filesystem monitor, so the repository's config can't start a command.
        cmd.env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.fsmonitor")
            .env("GIT_CONFIG_VALUE_0", "false");
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return failed(Code::Internal, format!("cannot start Claude Code: {e}"), None),
    };
    let _group = Group(child.id().map_or(0, |id| id as i32));
    let input = format!(
        "{}{}",
        earlier.map(|e| format!("{e}\n\n")).unwrap_or_default(),
        prompt.unwrap_or(CARRY_ON)
    );
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes()).await;
    }
    let mut errors = child.stderr.take().expect("a piped stderr");
    let noise = tokio::spawn(async move {
        let mut text = String::new();
        let _ = errors.read_to_string(&mut text).await;
        text
    });
    let mut lines = BufReader::new(child.stdout.take().expect("a piped stdout")).lines();
    let mut result: Option<Value> = None;
    // Each open call's tool and summary, to close its step with.
    let mut open: std::collections::HashMap<String, (String, String)> = std::collections::HashMap::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let blocks = event["message"]["content"].as_array().cloned().unwrap_or_default();
        match event["type"].as_str() {
            Some("result") => result = Some(event),
            Some("assistant") => {
                let text: String = blocks
                    .iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .collect();
                let calls: Vec<Call> = blocks
                    .iter()
                    .filter(|b| b["type"] == "tool_use")
                    .map(|b| {
                        let (name, input) = translate(b["name"].as_str().unwrap_or(""), &b["input"], run.dir);
                        Call {
                            id: b["id"].as_str().unwrap_or("").to_string(),
                            name,
                            input,
                        }
                    })
                    .collect();
                if !text.is_empty() {
                    host.event(Kind::Text { delta: text.clone() });
                }
                if calls.is_empty() {
                    continue;
                }
                for call in &calls {
                    open.insert(call.id.clone(), (call.name.clone(), summary(&call.input)));
                    host.event(Kind::Step(Step {
                        call: call.id.clone(),
                        tool: call.name.clone(),
                        summary: summary(&call.input),
                        state: Progress::Started,
                        input: Some(call.input.clone()),
                        output: None,
                    }));
                }
                host.message(Message::Assistant {
                    text,
                    reasoning: None,
                    calls,
                    usage: None,
                });
            }
            Some("user") => {
                for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
                    let content = match &block["content"] {
                        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<String>(),
                        Value::String(text) => text.clone(),
                        _ => String::new(),
                    };
                    let (failed, call) = (block["is_error"] == true, block["tool_use_id"].as_str().unwrap_or("").to_string());
                    let text: String = content
                        .replace("<tool_use_error>", "")
                        .replace("</tool_use_error>", "")
                        .chars()
                        .take(4000)
                        .collect();
                    let shown: String = text.chars().take(2000).collect();
                    let (tool, about) = open.remove(&call).unwrap_or_default();
                    host.event(Kind::Step(Step {
                        call: call.clone(),
                        tool: tool.clone(),
                        summary: about,
                        state: if failed { Progress::Failed } else { Progress::Done },
                        input: None,
                        output: Some(Value::String(shown)),
                    }));
                    host.message(Message::Tool {
                        call,
                        name: tool,
                        text,
                        failed,
                    });
                }
            }
            _ => {}
        }
    }
    let status = child.wait().await.ok().and_then(|s| s.code());
    let stderr = noise.await.unwrap_or_default();
    let Some(result) = result else {
        if stderr.to_ascii_lowercase().contains("unknown option") {
            return failed(
                Code::Invalid,
                "this Claude Code is too old for ask",
                Some("update it with claude update"),
            );
        }
        let last = stderr
            .trim()
            .lines()
            .last()
            .map(String::from)
            .unwrap_or_else(|| format!("Claude Code exited with status {}", status.unwrap_or(-1)));
        return reported(&last);
    };
    let count = |key: &str| result["usage"][key].as_u64().unwrap_or(0);
    let cached = count("cache_read_input_tokens");
    let usage = Usage {
        input: count("input_tokens") + count("cache_creation_input_tokens") + cached,
        output: count("output_tokens"),
        cached: Some(cached),
        reasoning: None,
        cost: result["total_cost_usd"].as_f64(),
    };
    if result["is_error"] == true {
        let said = result["result"]
            .as_str()
            .or(result["subtype"].as_str())
            .unwrap_or("Claude Code reported an error");
        host.message(Message::Assistant {
            text: String::new(),
            reasoning: None,
            calls: vec![],
            usage: Some(usage),
        });
        return reported(said);
    }
    let structured = result.get("structured_output").filter(|v| !v.is_null()).cloned();
    let text = result["result"].as_str().unwrap_or("").trim().to_string();
    host.message(Message::Assistant {
        text: structured.as_ref().map_or(text.clone(), Value::to_string),
        reasoning: None,
        calls: vec![],
        usage: Some(usage),
    });
    match (structured, text.is_empty()) {
        (Some(answer), _) => Finish {
            state: State::Succeeded,
            answer: Some(answer),
            partial: false,
            error: None,
        },
        (None, false) => Finish {
            state: State::Succeeded,
            answer: Some(Value::String(text)),
            partial: false,
            error: None,
        },
        (None, true) => failed(Code::Provider, "Claude Code gave no answer", Some("send a follow-up to ask again")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run<'a>(dir: &'a Path, stop: &'a Stop, write: bool, resume: bool) -> Run<'a> {
        Run {
            dir,
            model: "sonnet",
            effort: Some("high"),
            write,
            schema: None,
            role: Some("Review."),
            session: "s1",
            resume,
            stop,
            timeout: tokio::time::Instant::now() + std::time::Duration::from_secs(60),
        }
    }

    #[test]
    fn a_run_is_restricted_and_gets_only_the_tools_its_task_may_use() {
        let (dir, stop) = (Path::new("/work"), Stop::default());
        let read = arguments(&run(dir, &stop, false, false));
        let has = |args: &[String], flag: &str, value: &str| args.windows(2).any(|w| w[0] == flag && w[1] == value);
        assert!(
            has(&read, "--session-id", "s1")
                && has(&read, "--tools", "Read,Grep,Glob,WebSearch")
                && has(&read, "--permission-mode", "dontAsk")
        );
        assert!(read.contains(&"--restricted".to_string()) && has(&read, "--permission-prompts", "none") && has(&read, "--effort", "high"));
        assert!(read.iter().any(|a| a.ends_with("# Your role\n\nReview.")) && !read.iter().any(|a| a.contains("sandbox")));
        let write = arguments(&run(dir, &stop, true, true));
        assert!(
            has(&write, "--resume", "s1")
                && has(&write, "--permission-mode", "acceptEdits")
                && has(&write, "--tools", "Read,Grep,Glob,WebSearch,Edit,Write,Bash")
        );
        assert!(write.iter().any(|a| a.contains(r#""allowUnsandboxedCommands":false"#)));
    }

    #[test]
    fn claude_codes_tool_calls_read_as_asks() {
        let dir = Path::new("/work/app");
        assert_eq!(
            translate("Read", &json!({"file_path": "/work/app/src/a.ts", "offset": 3}), dir),
            ("read".to_string(), json!({"path": "src/a.ts"}))
        );
        assert_eq!(
            translate("Bash", &json!({"command": "npm test"}), dir),
            ("shell".to_string(), json!({"command": "npm test"}))
        );
        assert_eq!(
            translate("Grep", &json!({"pattern": "/work/app", "path": "/elsewhere"}), dir).1,
            json!({"pattern": "/work/app", "path": "/elsewhere"})
        );
        assert_eq!(translate("Other", &json!({"x": 1}), dir), ("Other".to_string(), json!({"x": 1})));
        assert_eq!(session().len(), 36);
        assert!(marker("CLAUDE_CODE_SESSION_ID") && marker("CLAUDECODE") && !marker("CLAUDE_CODE_USE_BEDROCK"));
        assert_eq!(reported("Not logged in · Please run /login").error.unwrap().code, Code::Auth);
        assert_eq!(reported("overloaded").error.unwrap().code, Code::Provider);
    }

    #[test]
    fn empty_decoys_go_and_what_the_task_wrote_stays() {
        let dir = crate::tools::tests::temp("tidy");
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        let earlier = listing(&dir);
        std::fs::write(dir.join(".npmrc"), "").unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join(".env.local"), "").unwrap();
        std::fs::write(dir.join("yarn.lock"), "written").unwrap();
        std::fs::write(dir.join("empty.txt"), "").unwrap();
        tidy(&dir, &earlier);
        let mut left = listing(&dir);
        left.sort();
        assert_eq!(left, ["empty.txt", "package.json", "yarn.lock"]);
    }
}
