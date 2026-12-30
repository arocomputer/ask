//! The runtime as a process: it listens on a Unix socket in ask's home folder, one per user,
//! started on demand by whichever `ask` needs it first and gone again once nothing is connected
//! and nothing runs. Also the client side: connecting, and starting the process when it isn't
//! there.
//!
//! A connection opens with one line the public protocol doesn't have, written by the `ask`
//! command itself: `{"dir", "conversation"}`, saying where the caller stands. After it, every
//! line is the protocol.

use crate::{
    runtime::{Runtime, Settings},
    store::Home,
};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
};

/// Where a caller stands: the first line of a connection.
#[derive(Debug, Serialize, Deserialize)]
pub struct Standing {
    pub dir: PathBuf,
    pub conversation: String,
}

/// Serves until the runtime has been idle for `idle`. Returns at once, without error, if
/// another runtime already serves this home.
pub async fn serve(settings: Settings, idle: Duration) -> Result<(), String> {
    let home = settings.home.clone();
    Home::private(&home.0)?;
    // The lock says who the runtime is; the socket file can outlive a process that was killed.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.lock())
        .map_err(|e| e.to_string())?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let _ = std::fs::remove_file(home.socket());
    let listener = UnixListener::bind(home.socket()).map_err(|e| format!("{}: {e}", home.socket().display()))?;
    let runtime = Runtime::open(settings)?;
    runtime.sweep();
    let (mut quiet, mut swept) = (tokio::time::Instant::now(), tokio::time::Instant::now());
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    tokio::spawn(connection(runtime.clone(), stream));
                }
                quiet = tokio::time::Instant::now();
            }
            _ = tokio::time::sleep(Duration::from_millis(200).min(idle)) => {
                if swept.elapsed() >= Duration::from_secs(3600) {
                    runtime.sweep();
                    swept = tokio::time::Instant::now();
                }
                if !runtime.idle() {
                    quiet = tokio::time::Instant::now();
                } else if quiet.elapsed() >= idle {
                    let _ = std::fs::remove_file(home.socket());
                    return Ok(());
                }
            }
        }
    }
}

async fn connection(runtime: Runtime, stream: UnixStream) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let Ok(Some(first)) = lines.next_line().await else { return };
    let Ok(standing) = serde_json::from_str::<Standing>(&first) else {
        return;
    };
    let (handle, mut out) = runtime.connect(standing.dir, standing.conversation);
    let handle = Arc::new(handle);
    let writer = tokio::spawn(async move {
        while let Some(mut line) = out.recv().await {
            line.push('\n');
            if write.write_all(line.as_bytes()).await.is_err() {
                break;
            }
        }
    });
    // Requests take effect in the order they were sent: a `start` never overtakes the `hello`
    // before it. Only one that waits for tasks is answered on its own, so it doesn't hold up
    // the next.
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let waits = serde_json::from_str::<serde_json::Value>(&line)
            .is_ok_and(|v| ["wait", "collect", "stop"].iter().any(|key| v.get(key).is_some()));
        if waits {
            let handle = handle.clone();
            tokio::spawn(async move { handle.handle(&line).await });
        } else {
            handle.handle(&line).await;
        }
    }
    // The caller hung up. Requests still waiting keep the handle a moment longer; once the
    // last lets go, the connection is closed and the writer ends.
    drop(handle);
    let _ = writer.await;
}

/// Connects to the runtime of `home`, starting it from this same executable if it isn't
/// running, and says where the caller stands.
pub async fn connect(home: &Home, standing: &Standing) -> Result<UnixStream, String> {
    let mut started = false;
    for _ in 0..100 {
        if let Ok(mut stream) = UnixStream::connect(home.socket()).await {
            let mut first = serde_json::to_string(standing).unwrap_or_default();
            first.push('\n');
            stream.write_all(first.as_bytes()).await.map_err(|e| e.to_string())?;
            return Ok(stream);
        }
        if !started {
            started = true;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut daemon = std::process::Command::new(exe);
            daemon
                .arg("daemon")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            // Its own session, so it outlives the command and the terminal that started it.
            std::os::unix::process::CommandExt::process_group(&mut daemon, 0);
            daemon.spawn().map_err(|e| format!("cannot start the ask runtime: {e}"))?;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(format!("the ask runtime did not come up at {}", home.socket().display()))
}

/// The conversation of a caller that names none: the repository it stands in, or the folder.
pub fn conversation(dir: &Path) -> String {
    let top = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-toplevel"])
        .stderr(Stdio::null())
        .output();
    let top = top
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    format!("dir:{}", top.unwrap_or_else(|| dir.to_string_lossy().into_owned()))
}
