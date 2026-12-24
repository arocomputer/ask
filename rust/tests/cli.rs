//! The built `ask` command against a real runtime process, on a model that replays a script.

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ask-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn ask(home: &Path, dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ask"));
    cmd.current_dir(dir)
        .env("ASK_HOME", home)
        .env("ASK_IDLE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    cmd
}

fn once(home: &Path, dir: &Path, request: Value) -> (Value, Option<i32>) {
    let mut child = ask(home, dir).spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(serde_json::to_string_pretty(&request).unwrap().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stdout))),
        out.status.code(),
    )
}

#[test]
fn one_request_in_one_response_out_and_the_runtime_leaves_when_idle() {
    let (home, dir) = (temp("home"), temp("project"));
    std::fs::write(dir.join("port.txt"), "7341\n").unwrap();
    let script = dir.join("script.json");
    std::fs::write(
        &script,
        json!([{"calls": [{"name": "read", "input": {"path": "port.txt"}}]}, {"text": "7341, port.txt:1"}]).to_string(),
    )
    .unwrap();
    let model = format!("script/{}", script.display());

    let (started, code) = once(
        &home,
        &dir,
        json!({"start": [{"name": "port", "prompt": "Which port?", "model": model}], "wait": 20}),
    );
    assert_eq!(
        (&started["tasks"][0]["answer"], code),
        (&json!("7341, port.txt:1"), Some(0)),
        "{started}"
    );
    // A second command reaches the same runtime, or a new one that read the task back.
    let (shown, _) = once(&home, &dir, json!({"show": "port"}));
    assert_eq!(shown["tasks"][0]["steps"][0]["tool"], "read");
    let (refused, code) = once(&home, &dir, json!({"start": [{"prompt": "x", "model": "openai/gpt-5"}]}));
    assert_eq!((&refused["error"]["code"], code), (&json!("unknown_model"), Some(2)));
    let (refused, code) = once(&home, &dir, json!({"strat": []}));
    assert_eq!((&refused["error"]["message"], code), (&json!("unknown operation strat"), Some(2)));

    let socket = home.join("runtime/socket");
    assert!(socket.exists());
    for _ in 0..100 {
        if !socket.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(!socket.exists(), "the runtime should exit when idle");
    // And it comes back on demand, with the task still there.
    let (listed, _) = once(&home, &dir, json!({"list": {}}));
    assert_eq!(listed["tasks"][0]["name"], "port");
}

#[test]
fn serve_holds_a_connection_and_pushes_events() {
    let (home, dir) = (temp("serve-home"), temp("serve-project"));
    let script = dir.join("script.json");
    std::fs::write(
        &script,
        json!([{"calls": [{"name": "list", "input": {}}]}, {"text": "one file"}]).to_string(),
    )
    .unwrap();
    let mut child = ask(&home, &dir).arg("serve").spawn().unwrap();
    let mut requests = child.stdin.take().unwrap();
    let mut replies = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut next = || -> Value { serde_json::from_str(&replies.next().unwrap().unwrap()).unwrap() };

    // Both lines at once: the start must not overtake the hello, or its events are never sent.
    let hello = json!({"id": 1, "hello": {"protocol": 1, "client": {"name": "test"}}});
    let start = json!({"id": 2, "start": [{"name": "look", "prompt": "What is here?", "model": format!("script/{}", script.display())}]});
    write!(requests, "{hello}\n{start}\n").unwrap();
    assert_eq!(next()["hello"]["protocol"], 1);
    let mut seen = Vec::new();
    loop {
        let line = next();
        let kind = line["event"].as_str().unwrap_or("response").to_string();
        seen.push(kind.clone());
        if kind == "done" {
            assert_eq!(line["result"]["answer"], "one file");
            break;
        }
    }
    assert_eq!(seen, ["response", "turn", "step", "step", "text", "done"]);
    drop(requests);
    assert!(child.wait().unwrap().success());
}
