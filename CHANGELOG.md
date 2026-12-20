# ask releases

<!--
Each release is a `## vX.Y.Z · YYYY-MM-DD` section, newest first; changes land under
`## Unreleased` until the release's pull request names the version. Inside a section:

- the first line is the release's title, a few words;
- an optional paragraph after it says what the release is about;
- `### New`, `### Improved` and `### Fixed` list its changes, one bullet each, in that order,
  leaving out any heading with nothing under it;
- a bullet is one sentence where it can be. It has at most one link, at its end, and only when
  the reader needs the page to act. Link each page once per release;
- put in backticks only what the reader types or looks up, such as a command or a setting;
- start a change that breaks someone's setup with `**Breaking:**`, exactly so.

The section becomes the GitHub release's notes, and aro.computer/ask/changelog shows it once
it's released; Unreleased stays here. The page folds Improved and Fixed behind their counts but
always shows breaking changes, and it rejects any other shape.
-->

## Unreleased

Code Mode, faster reads and a tighter sandbox

### New

- Code Mode, off by default. Set `"codemode": true` in `config.json` and the model writes one
  script over Ask's tools instead of calling them one at a time. In our tests it took fewer turns
  and tokens on every model tried, though one model reviewed diffs less thoroughly.
- A per-task `tools` list, to choose which tools Ask's own loop may use.

### Improved

- `read`, `list` and `grep` take under a millisecond after the first call in a turn, down from about 85.
- Edits take less than half the time in a large project.
- `grep` takes `(?i)` and a `limit`, and says what it searched when it finds nothing. `list` gives
  paths that go straight to `read`.
- The `git` tool also runs `grep`, `ls-files`, `ls-tree`, `rev-parse`, `rev-list`, `merge-base`
  and `cat-file`, and lists branches and tags. It still can't change anything.
- A mistyped tool call fails with the right signature, and one the model cut off is repaired
  when possible.
- A model stuck repeating the same call is told so, then stopped after six in a row.
- Subagents stop sooner when what they're looking for isn't there, and follow the answer format
  you ask for, such as JSON only.
- `ask install skill` supports OpenCode as well as Claude Code and Codex. Add `--prefer-ask` to
  turn off their built-in subagents; `ask remove skill` undoes Ask's changes.
- Ask no longer reads anything from the Go version. `ask legacy` is gone, and `max_cost`,
  `worktree`, `worktrees` and `branches` in `config.json` are ignored. Your old files in
  `~/.ask/agent` stay where they are.
- Extension tools no longer get `models.large`, which nothing used.
- Streaming and ChatGPT sign-in now run on [Ai](https://aro.computer/ai), Aro's model client. Your settings and accounts stay in Ask.
- Ask is now under the Apache License 2.0. Releases up to v0.1.0 stay under MIT.

### Fixed

- A changed model catalog can't redirect your API keys. Ask sends a key only to the provider's known
  address, one you set as `base_url`, or your own computer. If you use a provider that
  `ask settings` doesn't offer, [add its address](docs/settings.md#where-keys-go) once.
- On Linux, confined commands can't read other programs' shared memory or your keyring.
- Stopping a Claude Code or Codex task ends it even when it ignores the request.
- A follow-up sent the moment a task finishes no longer fails with "still running".
- Write tasks work in a repository cloned from a local folder.
- `read` and `grep` open packages installed by Bun, pnpm and uv.
- The `git` tool's `diff` and `blame` no longer show environment files or files outside the task's folder.
- Ask stops before running tools from a broken stream, and reports refusals and incomplete token
  counts clearly.
- A Codex task keeps its answer after an error it recovered from, and no longer wrongly says
  you're signed out.
- A failed summary of a long conversation isn't retried, and paid for, on every step.
- Continuing a stopped or failed task no longer gives a false warning, and later turns show the right steps.
- A task timeout too long for a timer is refused instead of ending the task at once.
- `fetch` reads pages with malformed character codes.
- `ask settings` links to the right Fireworks AI key page.

## v0.1.0 · 2026-12-17

The first release

ask hands work to subagents for the coding agent you already use. Your agent sends one JSON
request; ask runs the tasks on any model you choose, read-only or with write access, and returns
their answers.

### New

- Hand work to ask as one JSON request on stdin, with one JSON response on stdout: `start` many
  tasks at once, optionally returning when the first finishes, then `collect`, `continue`,
  `stop` and `show`. `ask -h requests` and `docs/requests.md` describe every request.
- Run every task on ask's own agent loop, talking to the model directly over OpenAI's Responses
  API, chat completions or Anthropic's Messages API. Models are named `provider/model`.
- Read-only tasks get `read`, `list` and `grep`; write tasks also get `write`, `edit` and
  `shell`, confined to their folder and without provider keys in their environment. Every task
  gets read-only `git`, `fetch` for public web pages and `search`, a free web search with no key.
- Give a task its own git worktree and branch with `"worktree": true`. ask lists every file a
  write task changed, including in commits it made.
- Make a session one conversation: `continue` adds a turn with everything before it, or resumes
  a stopped or failed one from where it left off.
- Run a write task's commands in a sandbox that writes only the task's folder, can't read your
  home folder and gets no secrets from the environment. Linux installs bring their own
  bubblewrap; macOS uses the system sandbox. Set `"sandbox": false` to turn it off.
- Run tasks with your own Claude Code (`claude/MODEL`) or Codex (`codex/MODEL`), kept to the
  task: no hooks, MCP servers, settings files or API keys.
- Sign in with ChatGPT in `ask settings` to use a Plus or Pro plan instead of an API key, from
  another device or over SSH too.
- `ask settings` adds providers with a checked key, custom OpenAI-compatible endpoints, your
  models and the default; `ask doctor` checks everything a task needs.
- When a conversation outgrows the model's context, older turns are summarized into a
  checkpoint, keeping the original transcript and the latest tool exchange.
- Retry a failing provider within a time budget, honoring its `Retry-After`.
- Install extensions that add a harness or tools with `ask install PATH|URL`, and teach Claude
  Code, Codex and OpenCode to use ask with `ask install skill`.
- Install with the installer, Homebrew, or `npm install -g @arocomputer/ask` on Node 24 or newer.
