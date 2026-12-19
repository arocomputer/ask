# JSON requests

Send one JSON object to `ask` on standard input. Read one JSON response from
standard output. Each request has exactly one operation. Try
[your first request](first.md) for a complete example, or run `ask -h requests`
to check your installed version.

## start

Start independent tasks together. Each task creates a [session](sessions.md)
and returns an ID you can use in later requests.

```json
{
  "start": [
    {"prompt": "Find the price lookup"},
    {"prompt": "Check how saved carts load prices"}
  ],
  "wait": 30
}
```

Without `wait`, Ask returns as soon as the tasks start. With `wait`, it reports
all tasks when one finishes or the wait expires. `wait` belongs to the request.
`timeout` belongs to an individual task.

| Field | Meaning |
| --- | --- |
| `prompt` | What to do (required) |
| `model` | A `provider/model` name. Omit it to use the default in `config.json`. |
| `write` | Set to `true` to allow edits and commands. Tasks default to read-only. |
| `worktree` | Set to `true` for an independent checkout on an `ask/NAME` branch. This also enables writes. |
| `dir` | Working folder. Defaults to the current directory. |
| `effort` | Reasoning effort such as `low`, `medium` or `high` |
| `schema` | A JSON Schema for the answer |
| `timeout` | Positive number of seconds per turn, at most 2000000. Defaults to the configured timeout or 900 seconds. |
| `tools` | Optional list of tool names allowed in this task. `[]` allows none; omitted uses all otherwise permitted tools. Built-in Ask models only. |

For example, `{"prompt":"Fix the typo","write":true,"tools":["read","edit"]}` allows reading and
editing, not shell or web tools. This list can only narrow access: tools turned off in settings
stay off, and a read-only task still cannot edit. Unknown or unavailable names do not grant anything.
The list limits which tools can be called, not what an allowed tool can do. For example, an
allowed shell command can still read files under the shell sandbox's policy.

Ask validates the whole batch before launching it. A validation error starts
nothing. If a launch fails partway through, the response includes `error` and
`tasks`. Collect the returned IDs before deciding what to retry.

## collect

```json
{"collect": ["k3f9a2", "p0q8zz"], "wait": 100}
```

Blocks until at least one of the sessions has finished, or `wait` passes (default 600), then
reports them all. Finished sessions stay finished, so collect the rest again. It also restarts
interrupted workers (see [Sessions](sessions.md#resuming)).

## continue

```json
{"continue": "k3f9a2", "prompt": "Now add a test for the expired-token case", "write": true, "wait": 100}
```

Send a new prompt to a finished session. It keeps the folder, worktree, conversation
and last model. You can change models, even across [harnesses](agents.md). The new
turn accepts task fields except `dir` and `worktree`. Include `"write": true` again
if the new turn needs to edit.

If the last turn had a `tools` allowlist, a follow-up inherits it unless it supplies a replacement.
A session with an allowlist cannot switch to an external harness; start a separate task instead.
Narrowing a follow-up's allowlist doesn't erase tool results already in the conversation.

Omit the prompt to resume a stopped or failed turn with its original settings.
Only `wait` can accompany `continue` in that case. Collect a running session first.

## stop

```json
{"stop": ["k3f9a2"]}
```

Stops sessions. A stopped session can be continued or resumed.

## show

```json
{"show": "k3f9a2"}
```

Inspect the latest turn. Its `steps` list shows every tool call it made, like `read src/auth.ts:40` or
`shell npm test`, and any that failed. In Code Mode the steps are what each script did; one
recorded as started but never finished is marked `outcome unknown`, so check what happened
before retrying it.

## sessions

```json
{"sessions": {}}
```

Returns up to 50 sessions, newest first. Each `task` is the first line of the initial
prompt. Ask scopes the list to [your conversation](sessions.md#whose-sessions)
when possible, otherwise to the repository or folder. Use `{"sessions": {"all": true}}`
to include all locations.

## Responses

A successful request returns a `tasks` array. Check each task’s own state before using its answer.

```json
{"tasks": [{"id": "k3f9a2", "state": "succeeded", "answer": "..."}]}
```

| Field | When |
| --- | --- |
| `id` | Every task. Use this session ID for later operations. |
| `state` | Every task. One of `running`, `retrying`, `succeeded`, `failed` or `stopped`. |
| `answer` | The subagent finished successfully. |
| `error` | A task failed. Read its `message` and any recovery `hint`. |
| `changes` | A write task changed files. Each entry has a `path` and `change` (added, modified or deleted). |
| `commits` | The number of commits if a task made any. |
| `changesError` | Git inspection failed. The list may be incomplete even on success. |
| `reverted` | Paths restored by older versions. New built-in turns protect Git metadata during execution. |
| `worktree` | The `path` and `branch` of a separate checkout. |
| `activity` | The latest step while running or retrying. |
| `retrying` | Why Ask is retrying a provider request. |
| `resumed` | How many times Ask restarted an interrupted worker. |
| `steps` | Every step of the latest turn with `show`. |
| `task` | The first line of the initial prompt with `sessions`. |

A response may also carry a `hint`, when the caller should wait differently (see
[Sessions](sessions.md#resuming)).

When Ask can’t carry out a request, the CLI exits with status 2. Check `error.hint` before trying again.

```json
{"error": {"message": "start[0] has unknown key modle", "hint": "it takes prompt, model, write, worktree, dir, effort, schema, timeout"}}
```

## Waiting well

Choose a `wait` shorter than your shell tool’s time limit. If the shell allows
120 seconds, try 100. Include it in `start` to get the first answer in the
same call. Send `collect` with the remaining IDs until each task has finished.

Some environments stop background workers when a command ends. If Ask detects
this, it waits for all the listed tasks or the deadline and returns a `hint`.
See [Resuming](sessions.md#resuming).

## From code

The npm package takes the same requests and returns the same responses.

```ts
import { handle, home } from "@arocomputer/ask"

const r = await handle(home(), { start: [{ prompt: "Where is the retry logic?" }], wait: 100 })
```

Tasks run in the same background workers as from the command line, so they outlive the calling
process.
