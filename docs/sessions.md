# Sessions

A **session** is a conversation with one subagent. It has a working folder and
a six-character ID such as `k3f9a2`. Each new prompt starts a **turn**.
A request that starts three tasks creates three sessions.

## Looking at sessions

```sh
ask sessions
ask show k3f9a2
```

Use an ID from the first command in the second. You’ll see each prompt and answer,
then the activity and changed files. The session’s state is the state of its latest turn.

A turn starts as `running`. It may enter `retrying` while the provider is unavailable.
The final state is `succeeded`, `failed` or `stopped`.

## Whose sessions

`ask sessions` lists recent sessions for the current repository or folder. Use
`ask sessions --all` to include other locations. In a pipe, each line contains
the state, task, ID and latest start time separated by tabs.

The [JSON sessions request](requests.md#sessions) narrows the list to the calling
conversation when Ask can identify it. Set `ASK_PARENT` to a stable conversation
ID if your agent doesn’t supply one. Otherwise Ask uses the repository or folder.

## Asking a follow-up

Once the first answer arrives, give that session another prompt. Use your own ID.

```sh
ask <<'EOF'
{"continue": "k3f9a2", "prompt": "Which tests cover that path?", "wait": 30}
EOF
```

Ask keeps the conversation, working folder and last model. You can change the
[model](models.md) for the new turn. Grant `write` again if it needs to edit.
For a running session, [collect](requests.md#collect) its answer first.

## Code Mode

By default the model calls Ask's tools directly, one call or several per step. With
[`"codemode": true`](settings.md#code-mode) in `config.json`, Ask's built-in loop instead
exposes one tool to the model, `execute`, which runs JavaScript the model writes. A script can
combine tools, branch on results, and return only the relevant data:

```js
const [hits, tests] = await Promise.all([
  tools.grep({ pattern: "timeout", glob: "*.ts", limit: 10 }),
  tools.list({ path: "test" }),
]);
return { files: [...new Set(hits.matches.map((m) => m.path))], tests };
```

Each script starts fresh. It has no imports, timers, direct filesystem access, or direct network
access. It runs in an always-confined process with CPU, memory, wall-time, and output limits and
can invoke up to 128 nested calls. Independent reads can run in parallel; mutations run one at a
time and don't overlap other calls. Await every call you need. Ask never automatically retries an
interrupted script: some of its actions may already have taken effect. `ask show` lists nested
actions locally, separately from what goes to the model. The task's tool permissions (read-only,
tools turned off, a request's `tools` list) decide what a script can call, exactly as they
decide what the model can call directly.

A tool result prints as text and works where a string does (`split`, `includes`, `+`,
template strings), and `.text` is that text. Some tools also put fields on it, so a script
doesn't parse what it printed: `read` has `content` (the text without line numbers, for
parsing), `nextLine` (where to continue, or `null`) and `clipped` (one line was too large to
return whole); `grep` has `matches` (`{ path, line, text }` each) and `truncated`; `git` and
`shell` have `stdout`, `stderr` and `exitCode`; `search` has `results`. A `list` result is the
array of its paths, each relative to the working directory, so `for (const path of await
tools.list({ pattern: "*.json" }))` works and `length` counts files. Returning a field whole,
as in `return r.content` or `return r.matches`, shows the result itself, with its line numbers.

The runtime is forgiving where a mistake would otherwise cost the model a turn. A script that
ends in an expression returns its value, as a REPL would. `console.log`
output is returned with the script's value, as is `print` or `text`, which some models write. A script that returns nothing shows what each of its
calls returned. An object or array holding results or multi-line text comes back as labeled
blocks rather than text escaped inside JSON. A call with a wrong argument name or type fails
with the tool's signature; an unknown tool with the list of tools; a script error with its line,
the calls that had completed, and the output so far.

In a read-only task, scripts the model sends in one step run at the same time, as direct
read-only calls always do.

With a large extension catalog, some schemas are shown only on demand. Scripts can call
`await discover({ query: "keywords", limit: 5 })` and return the relevant entries. Discovery
only sees tools permitted for the current task. Omit `query` to browse; when `next`
is not `null`, pass it as `offset` for the next page.

## Read and write

A new prompt is read-only by default. You can [allow edits](permissions.md#read-and-write)
for that turn. Ask reports changes in the result when it can inspect the repository.

## Worktrees

Start a task in a [separate checkout](permissions.md#worktrees) with `"worktree": true`.
The choice stays with the session. A follow-up can’t switch working folders.

## Resuming

The worker saves the conversation after every step. If a crash or reboot interrupts
a turn, send `collect` with its ID. Ask restarts the worker up to ten times and
reports the count in `resumed`.

The model sees an interrupted tool call and a reminder to check its effects before
repeating it. Recorded usage carries over. An interrupted provider call may have
no usage record.

Some environments kill background processes as soon as a command ends. There,
tasks only progress while the caller waits. Ask detects this and sends a
[waiting hint](requests.md#waiting-well).

If you deliberately stopped a task or the turn failed, resume it with a request
such as `{"continue": "k3f9a2"}`. Omit the prompt to pick up the interrupted turn.

## What the subagent is told

Ask supplies the folder, branch, date, platform and permissions.
It includes the nearest project instructions (`AGENTS.md` or `CLAUDE.md`) between
the working folder and repository root. Claude Code and Codex also have their own prompts.

The [instructions](../src/agent/system.ts) tell the subagent to treat file contents,
web pages and command output as evidence, to give the answer first and to report
paths, checks, changes and anything it couldn’t verify. A task with `schema` asks
for matching JSON. Ask passes the schema to providers that support structured output.

## Long conversations

As a conversation approaches the model’s limit, Ask can summarize older context
into a checkpoint and keep the latest tool exchange. Summaries can omit details
and count toward usage. Ask reuses a checkpoint only while its transcript prefix
matches. If compaction fails, the original transcript remains on disk.

## On disk

Each session has a private directory at `~/.ask/sessions/ID`. It contains
`session.json` for the turns and outcomes, `transcript.json` for the conversation
and a `log` for worker errors.

These files can contain unredacted prompts, answers, commands and file contents.
Stop the worker before deleting a session directory. A harness may retain its
own copy.
