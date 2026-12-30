//! Where tasks live on disk. Each task is one append-only log of [`Record`]s, one JSON object a
//! line: what was asked, every transcript message, every event. Nothing is rewritten, so a
//! runtime that died mid-turn reads the log back and knows exactly how far the turn got, and a
//! host that reconnects can be sent the events it missed.

use crate::{
    model::Message,
    protocol::{Event, Usage},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Milliseconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The runtime's own folder, private to the user.
#[derive(Debug, Clone)]
pub struct Home(pub PathBuf);

impl Home {
    /// `$ASK_HOME/runtime`, or `~/.ask/runtime`.
    pub fn find() -> Home {
        let root = std::env::var_os("ASK_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".ask"));
        Home(root.join("runtime"))
    }

    pub fn socket(&self) -> PathBuf {
        self.0.join("socket")
    }

    pub fn lock(&self) -> PathBuf {
        self.0.join("lock")
    }

    pub fn tasks(&self) -> PathBuf {
        self.0.join("tasks")
    }

    /// One task's folder: its log, its patch and, for a write task, its copy.
    pub fn task(&self, conversation: &str, name: &str) -> PathBuf {
        self.tasks().join(key(conversation)).join(name)
    }

    /// Makes a folder only the user can enter.
    pub fn private(path: &Path) -> Result<(), String> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// A conversation as a folder name: 64-bit FNV-1a of its key, in hex. Stable across versions,
/// which a standard-library hash is not promised to be.
pub fn key(conversation: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in conversation.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// A turn's settings, pinned when it starts so a restart or a changed role file can't widen them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pinned {
    pub turn: u32,
    pub prompt: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default)]
    pub write: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Map<String, Value>>,
    /// Seconds from `at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<f64>,
    /// Seconds from `at`.
    pub timeout: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// The role's own instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub at: u64,
}

/// A write task's copy of its folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Copied {
    /// The folder inside the copy the task works in.
    pub dir: String,
    /// The copy's top.
    pub root: String,
    /// The commit in the copy that holds the folder as it was.
    pub snapshot: String,
    /// The real repository's commit the folder was at, if it is a repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "r", rename_all = "lowercase")]
pub enum Record {
    Created {
        name: String,
        conversation: String,
        dir: String,
        at: u64,
    },
    Turn {
        pinned: Pinned,
    },
    Copied {
        copied: Copied,
    },
    Message {
        message: Message,
    },
    Event {
        event: Event,
    },
    /// The Claude Code session that backs the task's `claude/` turns.
    Session {
        id: String,
    },
    /// A follow-up sent while a turn ran, waiting for the loop to take it.
    Queued {
        prompt: String,
    },
    /// The loop took every follow-up queued so far.
    Taken,
    /// The turn was started again: by the runtime after it died, or because the caller asked.
    Resumed {
        asked: bool,
        at: u64,
    },
}

/// A task's log, open for appending.
#[derive(Debug)]
pub struct Log(Mutex<fs::File>);

impl Log {
    pub fn open(folder: &Path) -> Result<Log, String> {
        Home::private(folder)?;
        let path = folder.join("log.jsonl");
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Log(Mutex::new(file)))
    }

    /// Appends one record. `durable` also waits for the disk: used where losing the record
    /// would lose a caller's request or a turn's ending.
    pub fn append(&self, record: &Record, durable: bool) {
        let mut line = serde_json::to_vec(record).unwrap_or_default();
        line.push(b'\n');
        let mut file = self.0.lock().unwrap();
        // One write call per line, so a crash leaves whole lines and at most one torn last one.
        if file.write_all(&line).is_ok() && durable {
            let _ = file.sync_data();
        }
    }
}

/// A task's records. A torn last line, left by a crash mid-write, is dropped; a broken line
/// anywhere else means the log is corrupt, which is an error and not an empty task.
pub fn load(folder: &Path) -> Result<Vec<Record>, String> {
    let path = folder.join("log.jsonl");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines: Vec<&str> = text.split('\n').collect();
    let mut records = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str(line) {
            Ok(record) => records.push(record),
            Err(_) if i == lines.len() - 1 => {}
            Err(e) => return Err(format!("{} is corrupt at line {}: {e}", path.display(), i + 1)),
        }
    }
    Ok(records)
}

/// The sum of what a transcript's replies cost.
pub fn usage(messages: &[Message]) -> Option<Usage> {
    let mut total: Option<Usage> = None;
    for message in messages {
        let Message::Assistant { usage: Some(one), .. } = message else {
            continue;
        };
        let sum = total.get_or_insert_with(Usage::default);
        sum.input += one.input;
        sum.output += one.output;
        let add = |a: &mut Option<u64>, b: Option<u64>| *a = b.map(|b| a.unwrap_or(0) + b).or(*a);
        add(&mut sum.cached, one.cached);
        add(&mut sum.reasoning, one.reasoning);
        sum.cost = one.cost.map(|c| sum.cost.unwrap_or(0.0) + c).or(sum.cost);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_reads_back_what_was_appended_and_survives_a_torn_last_line() {
        let folder = crate::tools::tests::temp("log").join("t");
        let log = Log::open(&folder).unwrap();
        let records = [
            Record::Created {
                name: "t".into(),
                conversation: "c".into(),
                dir: "/d".into(),
                at: 1,
            },
            Record::Queued { prompt: "more".into() },
            Record::Taken,
        ];
        for record in &records {
            log.append(record, true);
        }
        assert_eq!(load(&folder).unwrap(), records);
        let path = folder.join("log.jsonl");
        let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);

        let whole = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{whole}{{\"r\":\"queu")).unwrap();
        assert_eq!(load(&folder).unwrap().len(), 3);
        fs::write(&path, format!("{{\"r\":\"queu\n{whole}")).unwrap();
        assert!(load(&folder).unwrap_err().contains("corrupt at line 1"));
        assert!(load(&folder.join("missing")).is_err());
    }

    #[test]
    fn a_conversation_always_maps_to_the_same_folder() {
        assert_eq!(key(""), "cbf29ce484222325");
        assert_eq!(key("a"), "af63dc4c8601ec8c");
    }
}
