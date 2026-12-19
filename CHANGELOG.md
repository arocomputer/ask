# ask releases

<!--
Each release is a `## vX.Y.Z · YYYY-MM-DD` section, newest first; changes land under
`## Unreleased` until `scripts/release/release.sh` names the release. Inside a section:

- the first line is the release's title, a few words;
- an optional paragraph after it says what the release is about;
- `### New`, `### Improved` and `### Fixed` list its changes, one bullet each, in that order,
  leaving out any heading with nothing under it.

The section becomes the GitHub release's notes, and aro.computer/ask/changelog shows it with
each heading's colour, so keep to this shape.
-->

## Unreleased

## v0.1.1 · 2026-12-19

Code Mode, faster reads and a tighter sandbox

### New

- Add Code Mode, off by default. With `"codemode": true` in `config.json`, Ask's own loop
  gives the model one tool, `execute`, and the model writes JavaScript over the tools instead of
  calling them one at a time: it can combine reads, edits, commands and extension tools in a
  confined evaluator and send back only what matters. Tool permissions apply as before.
  `ask show` lists what each script did and marks an interrupted action as uncertain; Ask never
  replays a script on restart. In our tests it took fewer turns and tokens than direct
  tools on every model tried, and one model reviewed diffs less thoroughly in it.
- Add a per-task `tools` allowlist for Ask's own loop.

### Improved

- Ask no longer reads sessions or settings from the Go version. `ask legacy` is gone, and `max_cost`, `worktree`,
  `worktrees` and `branches` in `config.json` are ignored instead of stopping tasks. Old files in `~/.ask/agent` are left alone.
- `read`, `list` and `grep` share one confined process per turn, so after the first each takes under a millisecond
  instead of about 85. Edits no longer search `node_modules` first, which more than halves their time in a large project.
- Code Mode is forgiving of how models write JavaScript. Every tool result reads as text and
  also carries fields like `matches`, `content`, `stdout` and `exitCode`; a `list` result is
  the array of its paths; `console.log`, `print` and `text` output is returned; a script that
  ends in an expression returns its value, and one that returns nothing shows what its calls
  returned; a field returned whole, like `r.content`, shows the result with its line numbers;
  returned text comes back as labeled blocks instead of escaped JSON; and errors name the line,
  the tool's signature or the available tools, and the calls that had already completed. Large
  tool catalogs are paged through `discover`, and likely diff reviews get a short recipe.
- Better tools, with or without Code Mode. `grep` takes `(?i)`, searches for the text of a
  pattern that is not a regular expression instead of failing, takes a `limit`, and when it
  finds nothing says how many files it searched and what a narrower search left out. `list`
  gives paths from the working directory, so each can go straight to `read`. A call with an unknown or mistyped argument fails with the tool's signature
  instead of being half-understood, and digits sent as a string count as a number. Arguments a
  model cut off or left markup on are repaired before they run and before they are replayed to
  the provider, and a call with an empty or malformed tool name is replayed under a name the
  provider accepts. A model that repeats a read-only call and gets the same result is told
  so instead of shown it again, and six in a row end the turn rather than run to the step
  limit. The `git` tool also runs `grep`, `ls-files`, `ls-tree`, `rev-parse`, `rev-list`,
  `merge-base` and `cat-file`, and `branch` and `tag` to list; it still runs nothing that
  changes the repository or starts a program.
- The subagent briefing says a whole-directory search that finds nothing is the answer, so
  subagents asked about something that isn't there stop looking sooner, and it puts the
  caller's requested format ahead of its own answer layout, so an answer asked for as JSON only
  comes back without the evidence section.
- Tools in extensions no longer get `models.large`, which nothing used. `models.small` is unchanged.
- Shorten the Ask skill and install it in OpenCode as well as Claude Code and Codex.
  `ask install skill --prefer-ask` disables native delegation in their user settings;
  `ask remove skill` undoes Ask's changes without enabling a previously disabled tool.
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
