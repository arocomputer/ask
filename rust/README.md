# The Rust runtime

Ask rebuilt as a small runtime that hosts embed. The plan and the reasons are in
[`rework/`](../rework/README.md); the protocol is [`rework/protocol.md`](../rework/protocol.md).

```sh
../x rust                  # format check, clippy and the tests, as CI runs them
cargo test                 # the fenced tests skip where there is no bubblewrap or Landlock
cargo build --release      # target/release/ask
```

It reaches no model provider yet. A model is a script of written replies, or `claude/MODEL`,
which runs the task on your own installed Claude Code:

```sh
echo '[{"calls": [{"name": "list", "input": {}}]}, {"text": "done"}]' > /tmp/script.json
echo '{"start": [{"name": "look", "prompt": "What is here?", "model": "script//tmp/script.json"}], "wait": 30}' \
  | ASK_HOME=/tmp/ask-home target/release/ask
```

`ASK_HOME` keeps it apart from an installed ask; its files go in `$ASK_HOME/runtime`.
`ask serve` holds a connection open and is sent events. `ASK_IDLE` is how many seconds the
runtime stays up with nothing to do (60), `ASK_TIMEOUT` a turn's default time (900) and
`ASK_MODEL` the model of a task that names none. A task is forgotten, with its log, patch and copy,
`ASK_KEEP` days after its last turn ended (30).

## Layout

| File | What it is |
| --- | --- |
| `protocol.rs` | The messages and request checks |
| `runtime.rs` | The task layer: every request, background turns, pushed events |
| `server.rs`, `main.rs` | The per-user process on a Unix socket, and the `ask` command |
| `store.rs` | A task's append-only log |
| `agent.rs` | The loop: one turn against a model |
| `model.rs` | The one interface to a model, and the scripted model |
| `tools.rs`, `git.rs`, `fetch.rs`, `search.rs` | The tools a model may call |
| `claude.rs` | The Claude Code engine, for `claude/MODEL` tasks |
| `fence.rs` | The fence around commands: Linux, and macOS not yet run on a Mac |
| `workspace.rs` | A write task's copy and its patch |
| `roles.rs`, `prompt.rs`, `schema.rs`, `stop.rs` | Roles, the system prompt, the answer check, the stop flag |

`build.rs` compiles `../native/sandbox.c` into the fence helper when a C compiler is there.