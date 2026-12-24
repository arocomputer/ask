# The protocol

Draft 2, 2026-12-24, as the Rust runtime in `rust/` implements it. The schema is [protocol.json](protocol.json); this page explains it. Both
prototypes ([provider.ts](provider.ts), [mod.js](mod.js)) had to poll and guess, and what they
missed is what this adds: a held-open connection, pushed events, usage, names.

## Shape

Every message is one JSON object on one line.

- **Connected:** `ask serve` reads requests on standard input and writes responses and events on
  standard output, for as long as the host keeps it open. A plugin starts it once.
- **One-shot:** `ask` reads one request, writes one response and exits. Same objects, no events.

Both are thin clients of the one runtime process, so a task started one way can be collected the
other way.

A request holds exactly one operation, as today, plus an optional `id`. The response repeats the
`id`. An event has `event` and never an `id`.

```json
{"id": 1, "start": [{"name": "port", "prompt": "Which port does the dev server use?"}]}
{"id": 1, "tasks": [{"name": "port", "state": "running"}]}
{"event": "turn", "task": "port", "seq": 1, "turn": 1}
{"event": "step", "task": "port", "seq": 2, "call": "c1", "tool": "grep", "summary": "port in src", "state": "done"}
{"event": "done", "task": "port", "seq": 3, "result": {"name": "port", "state": "succeeded", "answer": "7341, src/config.ts:1", "usage": {"input": 4210, "output": 96}}}
```

## Requests

| Operation | Value | What it does |
| --- | --- | --- |
| `hello` | `{protocol, client, conversation?, tools?}` | First line of a connection. Names the host, the conversation its tasks belong to, and the tools the host will run. |
| `start` | list of tasks | Starts them and returns at once. |
| `send` | `{to, prompt, …}` | A follow-up. To a finished task it starts a new turn; to a running one it is read at the next step. Replaces `continue`. |
| `resume` | task name | Restarts a stopped or failed turn with its settings. The runtime never does this by itself for a caller. |
| `stop` | list of names | Stops them. Partial work and the transcript are kept. |
| `collect` | list of names | Waits until one finishes or `wait` seconds pass, then reports all. For callers that can't hold a connection. |
| `show` | task name | The task with every step of its latest turn. |
| `list` | `{all?}` | Tasks of this conversation, newest first. |
| `roles` | `{}` | The roles found for this folder. |
| `events` | `{after?}` | Replays events the connection missed, by task and `seq`. |
| `result` | `{call, output}` or `{call, error}` | The host's answer to a `tool` event. |

`wait` (finite seconds) may accompany `start`, `send`, `resume` and `collect`.

### A task

| Field | Meaning |
| --- | --- |
| `prompt` | What to do. Required. |
| `name` | What the caller calls it, such as `auth-review`. Unique in a conversation. A second `start` with a name already used returns the first task and starts nothing, so a retried request can't run twice. Omitted, the runtime makes one up. |
| `role` | A named bundle of model, prompt, tools and write permission. Other fields override it. |
| `model`, `effort` | As today. |
| `write` | The task may edit and run commands, in a copy. Its result carries a patch. |
| `dir` | Working folder. |
| `schema` | JSON Schema for the answer. The runtime checks it and asks the model again on a mismatch. |
| `deadline` | Seconds. When it passes the model is told to answer now with what it has; the result is marked `partial`. |
| `timeout` | Seconds for the whole turn, restarts included. After it the turn fails with `timeout`. Defaults to the deadline plus a minute, or 900. |
| `tools` | Allowlist, as today. May name host tools from `hello`. |

Gone from today: `worktree` (every write task is isolated now) and ids like `k3f9a2`.

## Results

| Field | When |
| --- | --- |
| `name` | Always. |
| `state` | Always: `running`, `succeeded`, `failed` or `stopped`. Retrying is a kind of running; see `retrying`. |
| `answer` | Succeeded. A string, or the value the schema asked for. |
| `partial` | The answer was given at the deadline. |
| `error` | Failed: `{code, message, hint?}`. |
| `patch` | A write task changed something: `{path, base, files}`. `path` is a file for `git apply`, `base` the commit the folder was at (absent outside a repository), `files` each path and how it changed. The patch is against the folder as it was, uncommitted work included. |
| `usage` | Always once a turn has run: `{input, output, cached?, reasoning?, cost?}`, summed over the task. |
| `model` | The model that ran, resolved. |
| `turn` | Which turn of the task this is, from 1. |
| `activity` | Running: the latest step. |
| `retrying` | Running: why a provider request is being tried again. |
| `steps` | With `show`. |

A request that can't be carried out returns `{"id", "error": {code, message, hint?}}`.

### Error codes

| Code | Meaning | Try again? |
| --- | --- | --- |
| `invalid` | The request is malformed. | No |
| `unknown_task` | No task of that name in this conversation. | No |
| `busy` | The task is running and the operation needs it finished. | Later |
| `unknown_model` | No such model, or no such role. | No |
| `auth` | Missing or refused credentials. | After signing in |
| `limit` | Rate limit or quota, after the runtime's own retries. | Later |
| `provider` | The provider failed, after retries. | Yes |
| `schema` | The model never produced an answer matching the schema. | Yes |
| `timeout` | The turn passed its timeout. | With `resume` |
| `lost` | The runtime died mid-turn and gave up restarting it. | With `resume` |
| `tool` | A host tool never answered, or the connection that owned it closed. | Yes |
| `internal` | A bug in ask. | No |

## Events

Sent on a connection for the tasks of its conversation. Each has `task` and a `seq` that counts
up per task, so a host that reconnects asks for `events` after the last one it saw.

| Event | Fields | Meaning |
| --- | --- | --- |
| `turn` | `turn` | A turn began, or began again after a resume. |
| `step` | `call`, `tool`, `summary`, `state` (`started`, `done`, `failed`), `input?`, `output?` | A tool call ask ran. `started` then one of the others, same `call`. |
| `text` | `delta` | Answer text as it streams. |
| `reasoning` | `delta` | Reasoning text, where the model gives it. |
| `tool` | `call`, `name`, `input` | Ask wants the host to run one of the tools from `hello`. Answer with a `result` request. |
| `retrying` | `reason`, `attempt` | A provider request is being tried again. |
| `done` | `result` | The turn ended. `result` is the task as `collect` would report it. |

`turn`, `step`, `retrying` and `done` are logged and each takes the next `seq`. `text`, `reasoning`
and `tool` are not: they carry the `seq` of the logged event before them, and a replay leaves
them out.

## Host tools

In `hello`, the host lists tools it will run: `{name, description, input}` with `input` a JSON
Schema. A task may then call them. The host runs each under its own permissions and answers. This
is how a task edits through OpenCode's edit tool, and how extra tools reach ask without an
extension loader. There are no permission questions in the protocol: a host tool is the host's
to allow, and ask's own tools work in a copy.

If the connection closes, calls waiting on it fail with `tool` and the task goes on.

## Roles

A role is `{name, description, model?, effort?, prompt?, tools?, write?}`. The runtime reads
them from the files people already have, nearest folder first: ask's own `roles/`,
`.claude/agents/*.md`, and OpenCode's `agents`. A model name another host wrote is mapped
through the profile, or the role falls back to the default model and says so.

## Open

- Whether `patch` should also be applied by the runtime on request (`apply`). Left out until a
  host needs it; `git apply` on the path works.
- Images and files in a prompt.
- Whether a host may pass a token source in `hello` (decision 4 says yes; no shape yet).
- A version bump rule. `protocol` is 1; adding a field doesn't change it.