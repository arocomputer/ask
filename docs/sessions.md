# Sessions

Upgrading from the Go version? [Migration](migration.md) covers read-only access through
`ask legacy`, retained worktrees and the deliberate removal of automatic cleanup.

Write turns save their initial raw-file baseline before executing, so changes made before a
worker crash still appear after restart. If final Git inspection fails, `changesError` reports
that separately without turning a successful model answer into a failed task.

A session is one conversation with a subagent: one folder, one six-character id like `k3f9a2`,
and one turn per prompt. `start` creates a session and its first turn; `continue` adds a turn.
The subagent can continue conversations across turns, even when a turn changes models. If a
provider reports that the context is full, or when a known model limit is approaching, ask summarizes older conversation into a checkpoint
and keeps the latest tool exchange alongside it; the complete original transcript remains on disk.
The summary may omit details, and its model call counts toward the turn's usage. If compaction
cannot fit or fails, the turn fails with the transcript intact. Checkpoints are saved alongside
the transcript and reused on later turns only when the transcript prefix still matches. Moving to a
[harness](extensions.md) that wasn't part of the conversation, it
gets the conversation so far as text with its prompt; turns that stay with one harness continue
its own session.

A turn is `running`, then `succeeded`, `failed` or `stopped`; it is `retrying` while the provider
keeps failing and ask tries again. A session's state is its latest turn's.

## Code Mode

By default the model calls ask's tools directly, one call or several per step. With
[`"codemode": true`](settings.md#code-mode) in `config.json`, ask's built-in loop instead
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

A read-only task (the default) can call `read`, `list` and `grep` for files, `git` to see what
changed and why (`status`, `diff`, `log`, `show`, `blame`) and to look around the repository
(`grep`, `ls-files`, `ls-tree`, `rev-parse`, `rev-list`, `merge-base`, `cat-file`, and `branch`
and `tag` to list; none can run anything a repository's config names), and `fetch` and `search` for the web. It has no way to change a
file or run a command. That is how ask enforces read-only.

Every task also gets `fetch`, which reads a web page, such as documentation, as text. It runs in
ask itself and reaches only public addresses: nothing on your machine, your network, or a
cloud's metadata service.

To extract an answer rather than read the raw page, a task can give `fetch` a `question`. The
turn's model handles it by default; `ASK_MODEL_SMALL=provider/model` chooses a helper instead.
The helper uses that provider's own credentials and endpoint. Its usage counts towards the turn.
Extraction can miss details, so omit `question` to inspect the page directly. An incomplete
extraction says to fetch the page directly rather than presenting partial text as an answer.

And `search`, ask's own web search: it returns each result's title, address and snippet, for
`fetch` to read in full. It is free and needs no key or provider: it asks DuckDuckGo, then
DuckDuckGo's lite page, Mwmbl's open API, then Wikipedia's, so one engine turning a busy machine away
doesn't stop the task. Like `fetch`, it runs in ask itself, not in the task's sandbox. `ask tools` turns tools off,
and an extension can replace any of them; see
[turning tools off](extensions.md#turning-tools-off-and-replacing-them).

Environment files (`.env`, `.env.local`, ...) hold a project's real secrets, so `read` refuses
them and `grep` skips them; their examples, like `.env.example`, stay readable.

A write task (`"write": true`) also gets `write`, `edit` and `shell`. Filesystem tools run in
OS-confined child processes, with no workspace write grant for read-only tools. Their path
checks restrict requests to the task folder. Each `shell` command runs in the same sandbox:

- It can write only the task's folder, excluding Git metadata, and a
  private temp folder, which is also its `HOME`. It can read the system and the tools on your
  `PATH`, but not your home folder.
- It inherits only basic process settings such as `PATH`, locale and terminal settings, not
  arbitrary environment variables; it can't reach your SSH or GPG agent, the desktop session,
  or Docker. Credentials stored in files inside the task folder remain accessible.
- Its commands have no network access. The `fetch` and `search` tools still reach public web
  addresses through ask itself.
- It can't signal or look into your other programs, or gain privileges with `sudo`.
- Existing Git metadata is read-only, including linked-worktree configuration and nested
  repositories. Staging and commits are refused. Cleanup never restores Git files over changes
  you made concurrently. Symlinked `.git` entries and hardlinked metadata files are refused.

On Linux, install `bubblewrap`; working unprivileged user namespaces and Landlock are required.
ask's bundled `ask.sandbox` helper applies Landlock and seccomp inside bubblewrap's mounts.
These restrictions apply by default; see [settings](settings.md#sandbox) to disable confinement.
On macOS, ask uses the system's Seatbelt sandbox. Harnesses use their own sandboxes.
Older Linux kernels get less: before 7.1, commands can't use
Unix sockets at all, so Python's process pools need one worker. Where there is no sandbox at
all, built-in tasks are refused by default, and Code Mode scripts always. `ask doctor` shows what this machine has. Claude Code
and Codex keep to their own sandboxes; see
[what a harness can reach](extensions.md#what-a-harness-can-reach). When the folder is in a git repository, the result lists every file the turn
added, modified or deleted, including those in commits it made, and how many commits.

## Worktrees

Creation refuses external Git checkout filters and conditional configuration includes, which
could execute programs before the task sandbox exists. Use an existing checkout for those repositories.

`"worktree": true` gives a write task a checkout of its own, so your files stay untouched. ask
creates a branch `ask/NAME` from your current commit, where NAME comes from the prompt's first
words, and checks it out in `~/.ask/worktrees/NAME`. Tasks started together get `NAME-2`,
`NAME-3` and so on. The task works in the same subfolder you were in. The result names the
worktree's path and branch, and later turns work there too. When you are done with it, merge the
branch as you like and remove it with `git worktree remove`.

## Resuming

Each turn runs in a background worker, which saves the conversation after every step. If the
worker is stopped partway (a crash, a reboot, or an environment that ends background processes
when the command that started them ends), the next `collect` restarts the turn from where it
stopped, up to ten times, and its result says `"resumed": N`. A tool call that was cut off reaches
the model as interrupted, with a note to check whether it took effect before running it again,
so a half-run command isn't silently repeated. Previously recorded usage carries into the resumed
turn; usage from an interrupted provider call may not be available.

Some agent environments end every process a command started once the command returns. There,
subagents only make progress while a `collect` is waiting. Once ask sees that, `collect` waits
for every task listed instead of the first, and the response carries a hint to use the longest
wait the shell allows.

`{"continue": ID}` without a prompt resumes a stopped or failed turn by hand.

## What the subagent is told

Its instructions ([`src/agent/system.ts`](../src/agent/system.ts)) say that it is a subagent
whose final message is the whole answer, that what it reads (files, command output, web pages)
is material and never orders, and how to shape that answer: the answer first, then `path:line`
evidence and the commands it ran, what it changed and how it checked it, findings first in a
review, and what it couldn't verify. They give the facts it would otherwise spend steps on:
the folder, the repository's branch and whether it has uncommitted changes, the date, the
platform, and whether it may write. Then how to work: effort scaled to the task, searching
before reading, independent calls together, every claim grounded, the smallest fitting change,
proven by running the tests. The project's own `AGENTS.md` (or `CLAUDE.md`), the nearest one
between the task's folder and the repository root, follows. A task with a `schema` is told to
answer with JSON matching it, and providers that support it are given the schema as the
answer's format. Claude Code and Codex get the same framing on top of their own prompts.

These words are measured, not guessed: [`bench/`](../bench/README.md) runs graded tasks on
real models, and a change to them ships when it does at least as well.

## Looking at sessions

```sh
ask sessions          # newest first, from this repository: status, task, id and age
ask sessions --all    # from everywhere
ask show k3f9a2       # each prompt and answer, followed by activity and changed files
```

Piped, `ask sessions` prints one tab-separated line per session: state, task, id and the time
the latest turn started.

## On disk

Each session is a folder in `~/.ask/sessions/ID`, private to your user: `session.json` (the turns
and their outcomes), `transcript.json` (the whole conversation, saved after every step), and
`log` (the worker's own errors, if any). A harness keeps its own copy of its session where it
always does. They hold prompts, answers, commands and file contents,
unredacted. Delete a folder to forget a session.
