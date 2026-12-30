//! The tools a task's model may call: `read`, `list`, `grep`, `fetch`, `search` and `git` always; `write`, `edit`
//! and `shell` in a write task. Every path is held inside the task's folder, environment files
//! stay closed, and every output is bounded and says how to get the rest.
//!
//! The file tools run in this process and rely on those path checks. `shell` and `git` start
//! programs, so they exist only where there is a fence (fence.rs).

use crate::{fence::Fence, fetch, git, model::Spec, search, stop::Stop};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncReadExt};

/// Where and how one turn's tools run.
#[derive(Debug, Clone)]
pub struct Context {
    /// The task's folder; nothing outside it is read or written.
    pub dir: PathBuf,
    pub write: bool,
    /// A private folder for the turn: a fenced command's HOME and temp.
    pub scratch: PathBuf,
    pub stop: Stop,
}

/// What a call gave back. `failed` means the tool could not do what was asked; a command that
/// ran and exited non-zero did not fail.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub text: String,
    pub failed: bool,
    pub changed: bool,
}

pub struct Tool {
    pub spec: Spec,
    /// Calls to it may run together with other read-only calls.
    pub readonly: bool,
}

const READ: usize = 64 * 1024;
const LINES: usize = 2000;
const OUTPUT: usize = 32 * 1024;
const LISTED: usize = 500;
const MATCHES: usize = 200;
const FILES: usize = 20_000;
const PATTERNS: &str = "A pattern without a slash matches file names anywhere, like *.ts; with a slash it matches paths, like src/**/*.ts.";

fn spec(name: &str, description: String, properties: Value, required: &[&str]) -> Spec {
    Spec {
        name: name.into(),
        description,
        input: json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false}),
    }
}

/// The tools of a turn. `shell` and `git` are left out where there is no fence.
pub fn tools(write: bool) -> Vec<Tool> {
    let fenced = Fence::find().is_ok();
    let mut all = vec![
        Tool {
            readonly: true,
            spec: spec(
                "read",
                format!(
                    "Read a text file, up to {LINES} lines or 64 KiB from an optional 1-based line. It prints with line numbers, as N<tab>text, for citing lines, and says where to continue when more remain."
                ),
                json!({"path": {"type": "string", "description": "File path, relative to the working directory"}, "line": {"type": "integer", "description": "1-based line to start from"}}),
                &["path"],
            ),
        },
        Tool {
            readonly: true,
            spec: spec(
                "list",
                format!(
                    "List a directory's entries, directories with a trailing slash; or with pattern, every file below it that matches. {PATTERNS} Omit path for the working directory. Paths are relative to the working directory, as read takes them."
                ),
                json!({"path": {"type": "string", "description": "Directory path, relative to the working directory"}, "pattern": {"type": "string", "description": "Glob of files to find recursively"}}),
                &[],
            ),
        },
        Tool {
            readonly: true,
            spec: spec(
                "grep",
                format!(
                    "Search file contents with a regular expression (no lookaround or backreferences), recursively from path (default: the working directory): the quickest way to find where something is defined or used. (?i) ignores case. It prints matching lines as path:line:text, at most {MATCHES}; several narrow searches beat one broad one. {PATTERNS}"
                ),
                json!({"pattern": {"type": "string", "description": "Regular expression"}, "path": {"type": "string", "description": "File or directory to search"}, "glob": {"type": "string", "description": "Only files matching this pattern"}, "limit": {"type": "integer", "description": format!("Maximum matches to return (1–{MATCHES})")}}),
                &["pattern"],
            ),
        },
    ];
    all.push(Tool {
        readonly: true,
        spec: fetch::spec(),
    });
    all.push(Tool {
        readonly: true,
        spec: search::spec(),
    });
    if fenced {
        all.push(Tool {
            readonly: true,
            spec: git::spec(),
        });
    }
    if write {
        all.push(Tool {
            readonly: false,
            spec: spec(
                "write",
                "Create or replace a file with the given content, creating parent directories.".into(),
                json!({"path": {"type": "string"}, "content": {"type": "string"}}),
                &["path", "content"],
            ),
        });
        all.push(Tool {
            readonly: false,
            spec: spec(
                "edit",
                "Replace one exact occurrence of old with new in a file. Fails unless old occurs exactly once. Copy old from the file itself, without read's line numbers.".into(),
                json!({"path": {"type": "string"}, "old": {"type": "string"}, "new": {"type": "string"}}),
                &["path", "old", "new"],
            ),
        });
        if fenced {
            all.push(Tool {
                readonly: false,
                spec: spec(
                    "shell",
                    "Run a shell command in the working directory, with no input and no network: for building, testing and running things. It prints the exit status, then the output. To look at files, read, list and grep are faster. Long output keeps its start and end. Default timeout 120 seconds, at most 600.".into(),
                    json!({"command": {"type": "string"}, "timeout": {"type": "integer", "description": "Seconds before the command is stopped"}}),
                    &["command"],
                ),
            });
        }
    }
    all
}

/// Runs one of [`tools`]. An unknown name or a tool the turn may not use is a failed output.
pub async fn run(name: &str, input: &Value, ctx: &Context) -> Output {
    let changes = matches!(name, "write" | "edit" | "shell");
    let result = if changes && !ctx.write {
        Err(format!("{name} is not available in a read-only task"))
    } else {
        match name {
            "shell" => shell(input, ctx).await,
            "git" => git::run(input, ctx).await,
            "fetch" => fetch::run(input).await,
            "search" => search::run(input).await,
            "read" | "list" | "grep" | "write" | "edit" => {
                let (name, input, dir, stop) = (name.to_string(), input.clone(), ctx.dir.clone(), ctx.stop.clone());
                let work = move || match name.as_str() {
                    "read" => read(&dir, &input),
                    "list" => list(&dir, &input),
                    "grep" => grep(&dir, &input, &stop),
                    "write" => write(&dir, &input),
                    _ => edit(&dir, &input),
                };
                tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| Err(format!("{e}")))
            }
            _ => Err(format!("there is no tool called {name}")),
        }
    };
    match result {
        Ok(text) => Output {
            text,
            failed: false,
            changed: changes,
        },
        Err(text) => Output {
            text,
            failed: true,
            changed: false,
        },
    }
}

/// A call in a few words, for a step: `read src/a.rs`, `shell cargo test`.
pub fn summary(input: &Value) -> String {
    let field = |key: &str| input.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
    let text = if let Some(args) = input.get("args").and_then(Value::as_array) {
        args.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")
    } else if let Some(pattern) = field("pattern") {
        match field("path") {
            Some(path) => format!("{pattern} in {path}"),
            None => pattern.to_string(),
        }
    } else {
        field("command")
            .or(field("path"))
            .or(field("url"))
            .or(field("query"))
            .map(str::to_string)
            .unwrap_or_else(|| match input {
                Value::Object(map) if map.is_empty() => String::new(),
                other => other.to_string(),
            })
    };
    clip(text.lines().next().unwrap_or(""), 120)
}

fn clip(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

fn number(input: &Value, key: &str) -> Option<u64> {
    input
        .get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| n as u64)
}

/// Environment files hold a project's real secrets, so `read` refuses them and `grep` and `git`
/// leave them out; their examples stay readable.
pub fn secret(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let env = name == ".env" || name.strip_prefix(".env.").is_some_and(|rest| !rest.is_empty());
    env && ![".example", ".sample", ".template", ".dist", ".defaults"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// The real path of `path` under `dir`, with symlinks resolved in the part that exists. A path
/// that leaves `dir` is refused.
pub fn resolve(dir: &Path, path: &str) -> Result<PathBuf, String> {
    let root = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut full = PathBuf::new();
    for part in dir.join(if path.is_empty() { "." } else { path }).components() {
        match part {
            Component::ParentDir => {
                full.pop();
            }
            Component::CurDir => {}
            other => full.push(other),
        }
    }
    let (mut probe, mut rest) = (full.clone(), PathBuf::new());
    let real = loop {
        match probe.canonicalize() {
            Ok(real) => break if rest.as_os_str().is_empty() { real } else { real.join(&rest) },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = probe.file_name().map(PathBuf::from) else {
                    break full.clone();
                };
                rest = if rest.as_os_str().is_empty() { name } else { name.join(&rest) };
                probe.pop();
            }
            Err(e) => return Err(format!("{path}: {e}")),
        }
    };
    if real.starts_with(&root) {
        Ok(real)
    } else {
        Err(format!("{path} is outside the working directory"))
    }
}

fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().into_owned()
}

/// One regular file's bytes. A hard-linked file is refused, since another name could be an
/// environment file; `shared` lets an installed package's through, which stores hard-link.
fn contents(path: &Path, shared: bool) -> Result<Vec<u8>, String> {
    let name = path.to_string_lossy();
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| format!("{name}: {e}"))?;
    let info = file.metadata().map_err(|e| format!("{name}: {e}"))?;
    let package = shared && (name.contains("/node_modules/") || name.contains("/site-packages/"));
    if !info.is_file() || (info.nlink() != 1 && !package) {
        return Err(format!("{name}: only regular files without hard-link aliases can be read"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
    Ok(bytes)
}

fn binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8192)].contains(&0)
}

fn read(dir: &Path, input: &Value) -> Result<String, String> {
    let given = text(input, "path");
    let path = resolve(dir, given)?;
    if secret(&path.to_string_lossy()) {
        return Err(format!(
            "{given} is an environment file, which holds secrets, so read doesn't open it; its example, like .env.example, is fine"
        ));
    }
    let bytes = contents(&path, true)?;
    if binary(&bytes) {
        return Ok(format!("{given} is a binary file of {} bytes", bytes.len()));
    }
    let whole = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = whole.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let start = number(input, "line").unwrap_or(1).max(1) as usize;
    if start > lines.len().max(1) {
        return Err(format!("{given} has only {} lines", lines.len()));
    }
    let (mut out, mut n) = (String::new(), start);
    while n <= lines.len() && n < start + LINES {
        let line = format!("{n}\t{}\n", clip(lines[n - 1], 2000));
        if out.len() + line.len() > READ && n > start {
            break;
        }
        out += &line;
        n += 1;
    }
    if n <= lines.len() {
        out += &format!("[{} more lines; continue from line {n}]", lines.len() - n + 1);
    }
    Ok(if out.is_empty() { "(empty file)".into() } else { out })
}

/// Files below `base`, relative to it: Git's tracked and unignored ones in a repository,
/// otherwise a walk that skips `.git` and `node_modules`.
fn files(base: &Path) -> Vec<String> {
    let listed = std::process::Command::new("git")
        .args(["-c", "core.fsmonitor=false", "ls-files", "-co", "--exclude-standard", "-z"])
        .current_dir(base)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    if let Ok(out) = listed
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter(|s| !s.is_empty())
            .take(FILES)
            .map(str::to_string)
            .collect();
    }
    fn walk(base: &Path, rel: &str, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(base.join(rel)) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if out.len() >= FILES || name == ".git" || name == "node_modules" {
                continue;
            }
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => walk(base, &path, out),
                Ok(kind) if kind.is_file() => out.push(path),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(base, "", &mut out);
    out
}

/// A test for a glob: `*`, `?`, `**` and `{a,b}`. Without a slash it tests file names.
fn matcher(glob: &str) -> Result<impl Fn(&str) -> bool, String> {
    let (mut re, mut depth) = (String::from("^"), 0);
    let chars: Vec<char> = glob.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' if chars.get(i + 1) == Some(&'*') => {
                i += 1;
                if chars.get(i + 1) == Some(&'/') {
                    i += 1;
                    re += "(?:.*/)?";
                } else {
                    re += ".*";
                }
            }
            '*' => re += "[^/]*",
            '?' => re += "[^/]",
            '{' => {
                depth += 1;
                re += "(?:";
            }
            '}' if depth > 0 => {
                depth -= 1;
                re += ")";
            }
            ',' if depth > 0 => re += "|",
            c => re += &regex::escape(&c.to_string()),
        }
        i += 1;
    }
    let test = Regex::new(&format!("{re}$")).map_err(|_| format!("{glob} is not a pattern"))?;
    let paths = glob.contains('/');
    Ok(move |path: &str| test.is_match(if paths { path } else { path.rsplit('/').next().unwrap_or(path) }))
}

fn list(dir: &Path, input: &Value) -> Result<String, String> {
    let (path, root, pattern) = (resolve(dir, text(input, "path"))?, resolve(dir, "")?, text(input, "pattern"));
    let mut paths: Vec<String> = if pattern.is_empty() {
        let entries = fs::read_dir(&path).map_err(|e| format!("{}: {e}", text(input, "path")))?;
        entries
            .flatten()
            .filter(|e| e.file_name() != ".git")
            .map(|e| shown(&root, &e.path()) + if e.file_type().is_ok_and(|k| k.is_dir()) { "/" } else { "" })
            .collect()
    } else {
        let matches = matcher(pattern)?;
        files(&path)
            .into_iter()
            .filter(|f| matches(f))
            .map(|f| shown(&root, &path.join(f)))
            .collect()
    };
    paths.sort();
    if paths.is_empty() {
        return Ok(if pattern.is_empty() { "(empty)" } else { "(no matches)" }.into());
    }
    let more = paths.len().saturating_sub(LISTED);
    paths.truncate(LISTED);
    if more > 0 {
        paths.push(format!("[{more} more; narrow the path or pattern]"));
    }
    Ok(paths.join("\n"))
}

fn grep(dir: &Path, input: &Value, stop: &Stop) -> Result<String, String> {
    let pattern = text(input, "pattern");
    if pattern.is_empty() {
        return Err("pattern is required".into());
    }
    let (re, note) = match Regex::new(pattern) {
        Ok(re) => (re, String::new()),
        // Usually a parenthesis whose backslash a string literal swallowed, or a glob: search
        // for the text itself and say so, rather than spend a step on the error.
        Err(_) => {
            let parts: Vec<String> = pattern.split('|').filter(|p| !p.is_empty()).map(regex::escape).collect();
            let what = if parts.len() > 1 { "each |-separated part" } else { "it" };
            (
                Regex::new(&parts.join("|")).map_err(|e| e.to_string())?,
                format!("\n[the pattern is not a valid regular expression, so {what} was searched for as plain text]"),
            )
        }
    };
    let (path, root, glob) = (resolve(dir, text(input, "path"))?, resolve(dir, "")?, text(input, "glob"));
    let single = path.is_file();
    let base = if single {
        path.parent().unwrap_or(&root).to_path_buf()
    } else {
        path.clone()
    };
    let mut names = if single {
        vec![path.file_name().unwrap_or_default().to_string_lossy().into_owned()]
    } else {
        files(&path)
    };
    names.sort();
    if !glob.is_empty() {
        let matches = matcher(glob)?;
        names.retain(|n| matches(n));
    }
    let limit = (number(input, "limit").unwrap_or(MATCHES as u64) as usize).clamp(1, MATCHES);
    let (mut found, mut searched, mut cut) = (Vec::new(), 0, false);
    'files: for name in names {
        if stop.is_set() {
            return Err("stopped".into());
        }
        let Ok(full) = resolve(dir, &base.join(&name).to_string_lossy()) else {
            continue;
        };
        if secret(&name) || secret(&full.to_string_lossy()) {
            continue;
        }
        let Ok(bytes) = contents(&full, true) else { continue };
        if bytes.len() > 2 * 1024 * 1024 || binary(&bytes) {
            continue;
        }
        searched += 1;
        let from = shown(&root, &base.join(&name));
        for (i, line) in String::from_utf8_lossy(&bytes).split('\n').enumerate() {
            if !re.is_match(line) {
                continue;
            }
            if found.len() == limit {
                cut = true;
                break 'files;
            }
            found.push(format!("{from}:{}:{}", i + 1, clip(line, 300)));
        }
    }
    let under = shown(&root, &path);
    let body = if !found.is_empty() {
        found.join("\n")
            + if cut {
                "\n[more matches not shown; narrow the pattern or path]"
            } else {
                ""
            }
    } else if single {
        format!("(no matches in {under})")
    } else {
        // How much was searched, so that nothing found in the whole folder can be taken as an answer.
        let count = format!("{searched} file{}", if searched == 1 { "" } else { "s" });
        if under.is_empty() && glob.is_empty() {
            format!("(no matches in the {count} of the working directory)")
        } else {
            let place = if under.is_empty() {
                String::new()
            } else {
                format!(" under {under}")
            };
            let kind = if glob.is_empty() {
                String::new()
            } else {
                format!(" matching {glob}")
            };
            format!("(no matches in {count}{place}{kind}; the rest of the working directory was not searched)")
        }
    };
    Ok(body + &note)
}

/// A path a write may land on. Git's own folder is closed: what is in it runs when Git does.
fn writable(dir: &Path, given: &str) -> Result<PathBuf, String> {
    let path = resolve(dir, given)?;
    if path.components().any(|c| c.as_os_str() == ".git") {
        return Err(format!("{given} is inside .git, which a task doesn't change"));
    }
    Ok(path)
}

fn write(dir: &Path, input: &Value) -> Result<String, String> {
    let given = text(input, "path");
    let path = writable(dir, given)?;
    let Some(content) = input.get("content").and_then(Value::as_str) else {
        return Err("content is required".into());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{given}: {e}"))?;
    }
    fs::write(&path, content).map_err(|e| format!("{given}: {e}"))?;
    Ok(format!("wrote {given}"))
}

fn edit(dir: &Path, input: &Value) -> Result<String, String> {
    let (given, old) = (text(input, "path"), text(input, "old"));
    let path = writable(dir, given)?;
    if old.is_empty() {
        return Err("old must not be empty".into());
    }
    let before = String::from_utf8(contents(&path, false)?).map_err(|_| format!("{given} is not text"))?;
    match before.matches(old).count() {
        0 => Err(format!("old text not found in {given}; read the file again and copy it exactly")),
        1 => {
            fs::write(&path, before.replacen(old, text(input, "new"), 1)).map_err(|e| format!("{given}: {e}"))?;
            Ok(format!("edited {given}"))
        }
        n => Err(format!("old text occurs {n} times in {given}; include more context")),
    }
}

/// Keeps the start and end of a stream, dropping the middle once it outgrows its limit.
#[derive(Default)]
struct Kept {
    head: Vec<u8>,
    tail: Vec<u8>,
    total: usize,
}

impl Kept {
    fn add(&mut self, mut bytes: &[u8]) {
        self.total += bytes.len();
        let room = (OUTPUT / 4).saturating_sub(self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        bytes = &bytes[room..];
        self.tail.extend_from_slice(bytes);
        if self.tail.len() > OUTPUT {
            self.tail.drain(..self.tail.len() - OUTPUT);
        }
    }

    /// The stream within `limit` bytes: whole, or its start and its end.
    fn text(&self, limit: usize) -> String {
        let whole = self.total == self.head.len() + self.tail.len();
        if whole && self.total <= limit {
            return String::from_utf8_lossy(&[&self.head[..], &self.tail[..]].concat()).into_owned();
        }
        let all = [&self.head[..], &self.tail[..]].concat();
        let start = &all[..(limit / 4).min(all.len())];
        let end = &all[all.len().saturating_sub(limit - start.len()).max(start.len())..];
        format!(
            "{}\n[{} bytes cut]\n{}",
            String::from_utf8_lossy(start),
            self.total - start.len() - end.len(),
            String::from_utf8_lossy(end)
        )
    }
}

async fn keep(mut from: impl AsyncRead + Unpin) -> Kept {
    let (mut kept, mut buffer) = (Kept::default(), vec![0; 16 * 1024]);
    while let Ok(n) = from.read(&mut buffer).await {
        if n == 0 {
            break;
        }
        kept.add(&buffer[..n]);
    }
    kept
}

/// A command's whole process group, killed when this is dropped so nothing it started lives on.
pub(crate) struct Group(pub(crate) i32);

impl Group {
    fn signal(&self, signal: i32) {
        if self.0 > 0 {
            unsafe { libc::kill(-self.0, signal) };
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.signal(libc::SIGKILL);
    }
}

/// How a bounded command ended.
pub(crate) struct Ran {
    /// Why ask ended it, when it did.
    pub ended: Option<String>,
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Runs a command with no input to its end, a time limit or a stop, whichever is first, and
/// leaves none of its processes behind.
pub(crate) async fn bounded(mut cmd: tokio::process::Command, seconds: u64, stop: &Stop, limit: usize) -> Result<Ran, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("cannot start the command: {e}"))?;
    let group = Group(child.id().map_or(0, |id| id as i32));
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let work = async {
        let (out, err) = tokio::join!(keep(out.unwrap()), keep(err.unwrap()));
        (out, err, child.wait().await)
    };
    tokio::pin!(work);
    let ended = tokio::select! {
        done = &mut work => return Ok(ran(None, done, limit)),
        _ = tokio::time::sleep(Duration::from_secs(seconds)) => format!("timed out after {seconds} seconds"),
        _ = stop.wait() => "stopped".to_string(),
    };
    group.signal(libc::SIGTERM);
    let done = match tokio::time::timeout(Duration::from_secs(2), &mut work).await {
        Ok(done) => done,
        Err(_) => {
            group.signal(libc::SIGKILL);
            work.await
        }
    };
    Ok(ran(Some(ended), done, limit))
}

fn ran(ended: Option<String>, (out, err, status): (Kept, Kept, std::io::Result<std::process::ExitStatus>), limit: usize) -> Ran {
    Ran {
        ended,
        code: status.ok().and_then(|s| s.code()),
        out: out.text(limit),
        err: err.text(limit / 2),
    }
}

async fn shell(input: &Value, ctx: &Context) -> Result<String, String> {
    let command = text(input, "command");
    if command.trim().is_empty() {
        return Err("command is required".into());
    }
    let fence = Fence::find()?;
    let seconds = number(input, "timeout").unwrap_or(120).clamp(1, 600);
    let cmd = fence.command(
        &ctx.dir,
        &ctx.scratch,
        ctx.write,
        &git::metadata(&ctx.dir),
        &["/bin/sh", "-c", command],
    );
    let ran = bounded(cmd, seconds, &ctx.stop, OUTPUT).await?;
    let mut out = match (&ran.ended, ran.code) {
        (Some(why), _) => format!("{why}\n"),
        (None, Some(code)) => format!("exit {code}\n"),
        (None, None) => "killed by a signal\n".to_string(),
    };
    out += &ran.out;
    if !ran.out.is_empty() && !ran.out.ends_with('\n') {
        out.push('\n');
    }
    if !ran.err.is_empty() {
        out += &format!("stderr:\n{}", ran.err);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh folder under the system's temp folder.
    pub(crate) fn temp(tag: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ask-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    /// Whether the tests that need the fence can run. With ASK_REQUIRE_FENCE set, as in CI, a
    /// missing fence fails the test instead of skipping it.
    pub(crate) fn fenced() -> bool {
        match Fence::find() {
            Ok(_) => true,
            Err(why) => {
                assert!(std::env::var_os("ASK_REQUIRE_FENCE").is_none(), "{why}");
                eprintln!("no fence here ({why}); skipped");
                false
            }
        }
    }

    pub(crate) fn context(dir: &Path, write: bool) -> Context {
        let scratch = temp("scratch");
        Context {
            dir: dir.to_path_buf(),
            write,
            scratch,
            stop: Stop::default(),
        }
    }

    async fn call(ctx: &Context, name: &str, input: Value) -> Output {
        run(name, &input, ctx).await
    }

    #[tokio::test]
    async fn read_numbers_lines_and_says_where_to_continue() {
        let dir = temp("read");
        fs::write(dir.join("a.txt"), (1..=2500).map(|n| format!("line {n}\n")).collect::<String>()).unwrap();
        let ctx = context(&dir, false);
        let first = call(&ctx, "read", json!({"path": "a.txt"})).await.text;
        assert!(
            first.starts_with("1\tline 1\n") && first.ends_with("[500 more lines; continue from line 2001]"),
            "{}",
            &first[first.len() - 80..]
        );
        let rest = call(&ctx, "read", json!({"path": "a.txt", "line": 2500})).await.text;
        assert_eq!(rest, "2500\tline 2500\n");
        assert!(call(&ctx, "read", json!({"path": "a.txt", "line": 2501})).await.failed);
    }

    #[tokio::test]
    async fn environment_files_and_paths_outside_the_folder_stay_closed() {
        let dir = temp("closed");
        fs::write(dir.join(".env"), "TOKEN=hunter2\n").unwrap();
        fs::write(dir.join(".env.example"), "TOKEN=\n").unwrap();
        fs::write(dir.join("a.txt"), "TOKEN here\n").unwrap();
        std::os::unix::fs::symlink(dir.join(".env"), dir.join("alias")).unwrap();
        std::os::unix::fs::symlink("/etc", dir.join("etc")).unwrap();
        let ctx = context(&dir, false);
        for path in [".env", "alias", "../x", "/etc/passwd", "etc/passwd"] {
            let out = call(&ctx, "read", json!({"path": path})).await;
            assert!(out.failed, "{path}: {}", out.text);
        }
        assert!(!call(&ctx, "read", json!({"path": ".env.example"})).await.failed);
        let found = call(&ctx, "grep", json!({"pattern": "TOKEN"})).await.text;
        assert!(
            found.contains("a.txt:1:") && found.contains(".env.example:1:") && !found.contains("hunter2"),
            "{found}"
        );
    }

    #[tokio::test]
    async fn grep_takes_flags_and_falls_back_to_plain_text() {
        let dir = temp("grep");
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.rs"), "fn Port() {}\nlet x = call(1);\n").unwrap();
        let ctx = context(&dir, false);
        assert_eq!(
            call(&ctx, "grep", json!({"pattern": "(?i)port"})).await.text,
            "src/a.rs:1:fn Port() {}"
        );
        let plain = call(&ctx, "grep", json!({"pattern": "call("})).await.text;
        assert!(
            plain.starts_with("src/a.rs:2:") && plain.contains("searched for as plain text"),
            "{plain}"
        );
        assert_eq!(
            call(&ctx, "grep", json!({"pattern": "absent"})).await.text,
            "(no matches in the 1 file of the working directory)"
        );
        assert_eq!(call(&ctx, "list", json!({"pattern": "*.rs"})).await.text, "src/a.rs");
        assert_eq!(call(&ctx, "list", json!({})).await.text, "src/");
    }

    #[tokio::test]
    async fn edit_replaces_exactly_one_occurrence_and_only_in_a_write_task() {
        let dir = temp("edit");
        fs::write(dir.join("a.txt"), "one two one\n").unwrap();
        let ctx = context(&dir, true);
        assert!(
            call(&ctx, "edit", json!({"path": "a.txt", "old": "one", "new": "x"}))
                .await
                .text
                .contains("occurs 2 times")
        );
        let done = call(&ctx, "edit", json!({"path": "a.txt", "old": "two", "new": "2"})).await;
        assert!(done.changed && !done.failed);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one 2 one\n");
        assert!(
            call(&ctx, "write", json!({"path": ".git/hooks/pre-commit", "content": "x"}))
                .await
                .failed
        );
        assert!(call(&ctx, "write", json!({"path": "../b.txt", "content": "x"})).await.failed);
        let readonly = context(&dir, false);
        assert!(call(&readonly, "write", json!({"path": "b.txt", "content": "x"})).await.failed);
        assert!(!dir.join("b.txt").exists());
    }

    #[tokio::test]
    async fn shell_reports_the_exit_and_a_time_limit_ends_the_whole_group() {
        if !fenced() {
            return;
        }
        let dir = temp("shell");
        let ctx = context(&dir, true);
        let out = call(&ctx, "shell", json!({"command": "echo hi; echo no >&2; exit 3"})).await.text;
        assert_eq!(out, "exit 3\nhi\nstderr:\nno\n");
        let began = std::time::Instant::now();
        let out = call(
            &ctx,
            "shell",
            json!({"command": "(sleep 30; echo late > late.txt) & sleep 30", "timeout": 1}),
        )
        .await
        .text;
        assert!(out.starts_with("timed out after 1 seconds"), "{out}");
        assert!(began.elapsed() < Duration::from_secs(10));
        let long = call(&ctx, "shell", json!({"command": "seq 1 100000"})).await.text;
        assert!(long.len() < OUTPUT + 200 && long.contains("bytes cut]") && long.ends_with("100000\n"));
    }
}
