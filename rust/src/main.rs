//! The `ask` command, a thin client of the runtime:
//!
//!   ask            reads one JSON request on standard input, prints one response
//!   ask serve      holds a connection open: requests in, responses and events out
//!   ask daemon     runs the runtime in the foreground (what the other two start)

use ask::{
    model::{Model, Script},
    runtime::{Resolve, Settings},
    server::{self, Standing},
    store::Home,
};
use std::{process::ExitCode, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const HELP: &str = "ask: hand tasks to subagents

  ask < request.json    one JSON request in, one JSON response out
  ask serve             a held-open connection: a request per line in, responses and events out
  ask daemon            run the runtime in the foreground

A request holds one of hello, start, send, resume, stop, collect, show, list, roles, events, result.
  {\"start\": [{\"name\": \"port\", \"prompt\": \"Which port does the dev server use?\"}], \"wait\": 60}
";

/// The models this build can reach. Providers arrive with the `aroai` crate; until then a
/// model is a script of written replies, `script/FILE`, read afresh for every turn.
fn models() -> Resolve {
    Arc::new(|name| match name.strip_prefix("script/") {
        Some(file) => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            Ok(Arc::new(Script::parse(&text)?) as Arc<dyn Model>)
        }
        None => Err(format!(
            "this build reaches no provider yet, so {name} can't run; script/FILE replays written replies"
        )),
    })
}

fn seconds(variable: &str, default: f64) -> f64 {
    std::env::var(variable)
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v: &f64| v.is_finite() && *v >= 0.0)
        .unwrap_or(default)
}

fn fail(message: String) -> ExitCode {
    let error = ask::protocol::Error {
        code: ask::protocol::Code::Internal,
        message,
        hint: None,
    };
    println!("{}", serde_json::json!({ "error": error }));
    ExitCode::from(2)
}

#[tokio::main]
async fn main() -> ExitCode {
    let home = Home::find();
    let command = std::env::args().nth(1);
    match command.as_deref() {
        Some("daemon") => {
            let settings = Settings {
                home,
                resolve: models(),
                model: std::env::var("ASK_MODEL").ok(),
                backoff: Duration::from_secs(1),
                timeout: seconds("ASK_TIMEOUT", 900.0),
                keep: Duration::from_secs_f64(seconds("ASK_KEEP", 30.0) * 86_400.0),
            };
            match server::serve(settings, Duration::from_secs_f64(seconds("ASK_IDLE", 60.0))).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(why) => {
                    eprintln!("ask: {why}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("-h" | "--help" | "help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("ask {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        None | Some("serve") => {
            let dir = match std::env::current_dir() {
                Ok(dir) => dir,
                Err(e) => return fail(format!("no current folder: {e}")),
            };
            let standing = Standing {
                conversation: server::conversation(&dir),
                dir,
            };
            let stream = match server::connect(&home, &standing).await {
                Ok(stream) => stream,
                Err(why) => return fail(why),
            };
            let (read, mut write) = stream.into_split();
            let mut replies = BufReader::new(read).lines();
            if command.is_none() {
                let mut request = String::new();
                if tokio::io::stdin().read_to_string(&mut request).await.is_err() {
                    return fail("the request is not text".into());
                }
                // A request is one line to the runtime, however it was laid out.
                let line = match serde_json::from_str::<serde_json::Value>(&request) {
                    Ok(value) => value.to_string(),
                    Err(_) => request.replace('\n', " "),
                };
                if write.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                    return fail("the ask runtime hung up".into());
                }
                return match replies.next_line().await {
                    Ok(Some(reply)) => {
                        println!("{reply}");
                        let refused = serde_json::from_str::<serde_json::Value>(&reply)
                            .is_ok_and(|v| v.get("error").is_some() && v.get("tasks").is_none());
                        if refused { ExitCode::from(2) } else { ExitCode::SUCCESS }
                    }
                    _ => fail("the ask runtime hung up".into()),
                };
            }
            let up = tokio::spawn(async move {
                let mut requests = BufReader::new(tokio::io::stdin()).lines();
                while let Ok(Some(line)) = requests.next_line().await {
                    if write.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
            let mut out = tokio::io::stdout();
            loop {
                tokio::select! {
                    reply = replies.next_line() => match reply {
                        Ok(Some(reply)) => {
                            if out.write_all(format!("{reply}\n").as_bytes()).await.is_err() || out.flush().await.is_err() {
                                break;
                            }
                        }
                        _ => break,
                    },
                    // The host closed its side: give answers on their way a moment, then go.
                    _ = async { tokio::time::sleep(Duration::from_millis(300)).await }, if up.is_finished() => break,
                }
            }
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("ask: no command called {other}\n\n{HELP}");
            ExitCode::from(2)
        }
    }
}
