# ask releases

<!--
Each release is a `## vX.Y.Z · YYYY-MM-DD` section, newest first; changes land under
`## Unreleased` until `.github/release/release.sh` names the release. Inside a section:

- the first line is the release's title, a few words;
- an optional paragraph after it says what the release is about;
- `### New`, `### Improved` and `### Fixed` list its changes, one bullet each, in that order,
  leaving out any heading with nothing under it.

The section becomes the GitHub release's notes, and aro.computer/ask/changelog shows it with
each heading's colour, so keep to this shape.
-->

## Unreleased

Shared model clients

### Improved

- Ask no longer reads sessions or settings from the Go version. `ask legacy` is gone, and `max_cost`, `worktree`,
  `worktrees` and `branches` in `config.json` are ignored instead of stopping tasks. Old files in `~/.ask/agent` are left alone.
- `read`, `list` and `grep` share one confined process per turn, so after the first each takes under a millisecond
  instead of about 85. Edits no longer search `node_modules` first, which more than halves their time in a large project.
- Ask uses Aro AI for streamed requests and ChatGPT sign-in. Existing settings and accounts stay in Ask.
- Ask is licensed under the Apache License 2.0, as Ai and Diffuse are. Releases up to v0.1.0 stay under MIT.

### Fixed

- On Linux, confined commands can no longer read other programs' shared memory or your login session's kernel keyring.
- Ask stops before running tools on broken streams or duplicate call IDs. It reports refusals and pauses separately and flags incomplete token counts in `ask show`.
- Stopping a Claude Code or Codex task now ends it even when it ignores the request to stop.
- `read` and `grep` open installed packages whose files are hard links, as Bun, pnpm and uv make them.
- Write tasks work in a repository cloned from a local folder.
- A Codex task keeps its answer after an error Codex recovered from, and an error that only mentions a login no longer says you're signed out.
- When summarizing a long conversation early fails, Ask no longer pays to retry it on every step.
- Resuming a stopped or failed task yourself no longer warns that your environment stops subagents.
- A turn that ended before saving anything keeps its prompt, so later turns show the right steps.
- A task timeout too long for a timer is refused instead of ending the task at once.
- `fetch` reads pages with malformed character codes.
- The `git` tool's `diff` and `blame` no longer print environment files or files outside the task's folder.
- `ask settings` links to Fireworks AI's API key page at its new address.
- A follow-up sent the moment a task finishes no longer fails with "still running".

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
