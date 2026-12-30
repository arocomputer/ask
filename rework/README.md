# Rework

Working notes for rebuilding ask. Started 2026-12-24 from an audit of this checkout at `aa71d7b`.
Nothing here is built yet. The per-area audit reports, with `path:line` evidence for every claim
below, sit next to this file.

## Decisions so far

- **Goal.** Other programs embed ask as their subagent runtime: OpenCode, Claude Code and Codex
  run their subagents on it, and so reach models outside their own ecosystem.
- **Thin core.** The runtime takes a task, runs the loop on any model, streams events and returns
  a result. Everything specific to a host lives in that host's plugin.
- **Rust** for the core, with `ai` rebuilt in Rust first. SDKs in other languages start as thin
  clients that speak the protocol to the binary.
- **One loop, not a harness per model.** What differs per model family (edit tool shape, prompt
  wording, argument repair) becomes a profile.
- **Two ways in.** The one-shot command stays and gets redesigned. A connected mode is added: the
  host starts ask once and messages flow both ways (progress, permission questions, answers).
- **The name stays "ask"** (owner, 2026-12-24). The bare `ask` crate on crates.io belongs to
  `omega-tree` ("Filip" on GitHub): a terminal prompt library, last published 2019-12-12 at 0.0.11,
  source at gitlab.com/flo-labs/rust/ask-rs. The owner wants to ask for it.
- **The crate is `aroask`**, reserved on crates.io on 2026-12-24 as 0.0.0 under `fschrhunt`, with the
  library target named `ask` so code writes `use ask::…`. It follows `aroai`. `aro-ask` is still free.
- **"Plugin" is the word**, one per host. MCP is wiring inside a plugin where a host needs it.
- **Named subagents.** A name per task in place of ids like `k3f9a2`, and named roles (model,
  prompt, tools, write permission). Idea: read the agent files people already have
  (`.claude/agents/*.md`, OpenCode's `agents` config) and run them on any model.

## Leaning, not decided

- **Workspace in, patch out.** A write task works in a disposable copy with its own `.git` and
  hands back a patch, in place of being fenced inside the real checkout. Three backends: the host
  runs the tools (embedded), a local copy behind a thin fence, a remote machine (service).
- **The service is a model gateway**: one account that reaches every model, with ask as its
  first client. The loop stays on the user's machine.
- **Code Mode out of the core**, as an optional module or supplied by the host plugin.
- **In OpenCode, ask is a provider**, not a replacement for the `subagent` tool. See [hosts.md](hosts.md).
- **Background first, results pushed**, with follow-ups to a running task. All three hosts work this way.

## Positioning, name and size (2026-12-24)

**Positioning, from the owner.** The first aim is a better subagent runtime than each host's
own; reaching other vendors' models comes second. A host that wants to keep its models in its
own ecosystem must be able to.

What that asks of the design:
- Two layers. The task layer (background runs, pushed results, follow-ups, names, roles,
  isolation, recovery) is the product. The loop that talks to a model is one engine under it.
- The host can lend its model access: its API key, or a call back into the host to make the
  model request. OpenCode's plugin API has a text-generation call that may be enough; not tried.
- People on a Claude or ChatGPT subscription can only keep their models by running the vendor's
  own CLI as the engine. So the Claude Code and Codex wrappers matter again, as engines under
  the task layer, not as something to drop.

**Name.** Decided: it stays "ask". The shortlist that was considered, checked only against crates.io and npm:

| Name | Why | Clash found |
| --- | --- | --- |
| Tandem | A harness word (horses harnessed in line) that also means working together | A dormant cryptography crate; nothing in agent tooling |
| Kin | Three letters like ask; subagents are the parent's kin | An unreleased RPC crate |
| Scion | An offshoot or descendant | A dormant game library |
| Ask | Already known; reads poorly as "runs on Ask" and can't be searched | Many |

Ruled out because something in agent tooling already uses them: Deputy (an AI coding assistant
crate), Rein and Reins (agent tools), Retinue (Claude Code bundles), Crew, Swarm, Hands, Rig.
Every short word is taken as a bare crate name, so the crate carries the `aro` prefix either way.

**Size.** Measured here on x86-64 Linux:

| Thing | Size |
| --- | --- |
| OpenCode 2.6.7 binary | 259 MB |
| Codex 0.179.0 binary | 299 MB |
| Claude Code 2.1.354 binary | 311 MB |
| ask today, compiled with Bun | 86 MB |
| A Rust program with an async runtime, an HTTPS client and JSON, stripped | 2.6 MB (1.3 MB gzipped) |
| The same built for size | 2.1 MB (1.0 MB gzipped) |

The test program is the floor, not ask. Estimate for the real core: 4 to 6 MB, about 1 MB more
with a JavaScript engine for Code Mode. That is roughly 2% of any of the three hosts. Linked into
Codex as a Rust library it would add less, since Codex already carries the same runtime and
HTTP libraries.
## Decisions taken 2026-12-24

The owner asked for the open choices to be made. These stand unless the owner changes them.

- The eight answers below are adopted as written.
- **One runtime process per user**, started on demand and exiting when idle. This replaces the
  "no daemon" rule, in exchange for deleting the locks, claim folders and `ps` checks.
- **Write tasks work in a copy and return a patch.** Editing the real checkout in place goes.
- **Code Mode is not in the first Rust version.** It returns as an optional module if a host asks.
- **Order of work:** the OpenCode prototype, the Claude Code prototype, the protocol schema, the
  first phases of the Rust `ai` library (`aroai`), then the runtime.

### Subscriptions: what the vendors allow

Read from their published terms on 2026-12-24.

- **Claude.** Anthropic does not let third-party developers offer Claude.ai sign-in or route
  requests through plan credentials, and forbids collecting or storing those tokens. It does
  allow an end user to sign in to the unmodified Claude Code with their own subscription. So a
  Claude subscription reaches ask only by ask running the user's own installed Claude Code,
  unmodified, never touching its tokens. Shipping Claude Code inside a product needs Anthropic's
  Commercial Terms; ask doesn't ship it. Source: code.claude.com/docs/en/legal-and-compliance.
- **ChatGPT.** OpenAI runs a "Sign in with ChatGPT" program that lets a registered open-source
  client use a person's plan for Responses API requests. Ask already uses it. So a ChatGPT plan
  works in ask's own loop and needs no Codex wrapper. It is a preview with limits. Source:
  developers.openai.com/siwc.
- **Consequences.** Keep the Claude Code wrapper as the one vendor engine. Drop the Codex
  wrapper. A hosted service can carry neither kind of subscription; it bills by API usage only.

### What ask must show in OpenCode

OpenCode already runs background subagents on any model, so the prototype has to show things
its own subagents don't do: a write task that returns a patch from an isolated copy, an answer
checked against a schema, a deadline that makes the model answer with what it has, and the same
roles working unchanged in Claude Code and Codex.
### OpenCode prototype: it works

Run 2026-12-24 against OpenCode 2.6.7. The plugin was about 110 lines (since rewritten, see "The Rust runtime"):
it registers a provider `ask` and supplies the model object, which hands each prompt to the
installed `ask` command and polls `show` for steps.

    opencode run --standalone --archived --format json -m ask/default \
      'Which port does the dev server use? Cite the file.'

What OpenCode recorded in its own session, with no change to OpenCode:

- Each of ask's steps as a completed tool call under ask's own tool name (`grep`, `list`,
  `read`), marked as executed by the provider. An unknown tool name is accepted.
- Ask's answer as the assistant's text, then a normal end of step.

This settles open question 1. Still to look at:

- How the terminal and desktop draw those tool rows; only the event stream was checked.
- Token counts read zero, because `show` returns no usage. The protocol must report usage.
- Steps arrive in bursts, because the plugin polls. Pushed events fix that.
- The same model as a child session through OpenCode's `subagent` tool. It should behave the
  same, since a child is an ordinary session.
- OpenCode offered its own tools in the request and the plugin ignored them. Asking the host to
  run a tool means returning a tool call that isn't marked as executed.

One thing seen on the way: the installed ask (0.4.0-dev) failed a `grep` for `(?i)port` with
"bad regular expression", though the tests say `(?i)` is supported. Not looked into.
### Claude Code prototype: it works

Run 2026-12-24 against the installed Claude Code. The mod was about 75 lines (since rewritten),
loaded with `claude --plugin-dir`. It answers the native `Agent` call from a `tool.call` hook, so
Claude asks for a subagent the way it always does and ask runs it.

- **Foreground.** The hook returns a `completed` result and Claude Code hands it to the model
  inside its usual subagent frame. Claude Code checks the result's shape strictly: every `usage`
  field must be there, down to `server_tool_use`, `service_tier` and `cache_creation`.
- **Background.** The hook returns `async_launched` (with `agentId`, `description`, `prompt`,
  `outputFile`) and Claude Code tells the model the agent is running. Claude Code never learns
  that it finished, so the mod sends the answer itself with `$.prompt.submit`, which starts a
  new turn once the session is idle. Checked with a session held open: the answer arrived and
  the model reported it.

This settles the Claude Code route: a mod on the native `Agent` call, no separate tool needed.
Still to look at:

- The agent panel. These runs were headless, so whether an ask task shows as a row is unknown.
  A forged `agentId` is not in Claude Code's own list, so `SendMessage` to it will fail; the mod
  must answer `SendMessage` too, for follow-ups.
- A mod may run a process for 30 seconds at most, so the prototype collects in 20-second waits.
  The real plugin holds one connection open with `$.process.open` instead.
- The pushed answer reads as a prompt from the mod, not as Claude Code's own task notification.
  It worked, but the wording is ours to get right.
- My user settings hide the `Agent` tool and point at the ask skill. The runs used
  `--setting-sources project,local` to get the stock tool back.

Both hosts now agree on what the protocol needs: start that returns at once, one held-open
connection that pushes steps and the finish, usage on every result, and stop.
## The Rust runtime (2026-12-24)

Everything that doesn't need a model provider is built, in [`rust/`](../rust/README.md): 42 tests,
clippy clean, a 4.0 MB stripped binary. A model is the one missing piece, and it sits behind
one trait (`rust/src/model.rs`). Until `aroai` exists, a model is a script of written replies,
`script/FILE`, which is also what the tests run on.

| Part | File | What it does |
| --- | --- | --- |
| Protocol | `protocol.rs` | The messages, and request checks that answer with a hint |
| Task layer | `runtime.rs` | Background turns, names, pushed events, follow-ups, stop, resume, replay, host tools, restart of unfinished turns |
| Process | `server.rs`, `main.rs` | One runtime per user on a Unix socket, started on demand, gone when idle; `ask` and `ask serve` are thin clients |
| Log | `store.rs` | One append-only log per task; nothing is rewritten |
| Loop | `agent.rs` | Calls, retries, the deadline, the schema check, interrupted calls marked unknown |
| Tools | `tools.rs`, `git.rs`, `fetch.rs`, `search.rs` | `read`, `list`, `grep`, `write`, `edit`, `shell`, read-only `git`, `fetch` and search, ported with their limits |
| Fence | `fence.rs` | bubblewrap and `ask.sandbox` on Linux, Seatbelt on macOS (not yet run on a Mac); no unfenced mode |
| Engine | `claude.rs` | A `claude/MODEL` task runs on the user's own Claude Code instead of ask's loop |
| Copy | `workspace.rs` | A write task's copy of its folder, and the patch out of it |
| Roles | `roles.rs` | Ask's own, `.claude/agents` and `.opencode/agents` |

Both prototypes now run on it over `ask serve`, with scripted models:

- **OpenCode** ([provider.ts](provider.ts)): steps arrive as they happen with their real input
  and output, text streams, and token counts are right. Ran 8 times in a row.
- **Claude Code** ([mod.js](mod.js)): one connection held with `$.process.open`. A foreground
  `Agent` call, a `SendMessage` to that agent as a follow-up, and a background call whose
  result came back as a new turn, all answered by ask.

Running them found one protocol bug, now fixed and tested: the server answered each request on
its own task, so a `start` could overtake the `hello` before it and its events were never sent.

### How a write task works

Decided while building; this settles "workspace in, patch out".

- In a repository the copy is `git clone --shared`, checked out at a snapshot commit of the
  folder as it is, uncommitted and untracked files included. The snapshot is made through a
  throwaway index, so the real index and working tree are untouched. It leaves one unreferenced
  commit in the real repository's object store.
- Ignored files are not in the copy: no `node_modules`, no `.env`. A task that needs
  dependencies has to install them, and commands have no network.
- Outside a repository the folder is copied file by file, up to 20,000 files.
- The patch is `git diff --binary` of the copy against the snapshot. The caller applies it with
  `git apply`. Ask doesn't apply it.
- `write` and `edit` refuse paths inside `.git`. Ask's own Git calls in the copy run behind the
  fence, because a task with a shell could have changed the copy's Git settings.
- A follow-up works in the same copy. A copy goes when its task is forgotten.

### Not built, and why

- **Model providers, sign-in, the catalog.** They are `aroai`.
- **Compaction, the step limit, the model profile.** They need context sizes from the catalog.
- **A run on a Mac.** The macOS fence is ported and its profile unit-tested, but it has never
  run on macOS. Its CI job reports without failing the workflow until it has passed once.
- **Question-focused `fetch`.** It needed a helper model; `fetch` returns the page.

### Added 2026-12-29

- **`fetch` and search** (`fetch.rs`, `search.rs`). Same rules as before: resolve once, every
  address public, connect to the checked address, check each redirect. Both ran against the real
  web once. They add `reqwest` with rustls; the stripped binary went from 4.0 MB to 9.3 MB.
- **The Claude Code engine** (`claude.rs`). `"model": "claude/haiku"` runs the task on the
  installed Claude Code, restricted as before. One Claude session backs a task; a follow-up
  resumes it. A write task runs in ask's copy, inside Claude Code's own sandbox, and returns a
  patch like any other. Ran for real: a read-only task and a write task.
- **The macOS fence.** A Seatbelt profile from the same read and write lists as Linux. It has no
  protected-path rules, because a task only ever writes its copy.
- **The Codex plugin** ([codex/](codex/)): one tool, `task`. A call starts a named task and
  waits; naming the task again is a follow-up. It runs `ask` once per request, so it holds no
  connection. Ran with Codex 0.179.0: start and follow-up both answered. Codex refuses a
  plugin's tool in `codex exec` unless the tool is approved in config
  (`default_tools_approval_mode = "approve"`). The plugin manifest itself was not installed;
  the tool was loaded through config.
- **Retention and CI.** Tasks are forgotten after `ASK_KEEP` days; `./x check` and CI run the
  Rust checks.

### Differences from the TypeScript version worth knowing

- File tools run inside the runtime process and rely on path checks. The TypeScript version ran
  them in confined child processes as a second layer.
- `grep` uses Rust's regular expressions: no lookaround, no backreferences.
- Text streamed before a failed provider request is sent again on the retry.
- `stop` waits up to 10 seconds for the turn to write its ending.
- Submodules and Git LFS in a copy are untested. A snapshot can run the user's own Git filters.
## Open questions, answered

Written 2026-12-24 after reading how the three hosts build subagents ([hosts.md](hosts.md)),
and adopted the same day.

1. **Can ask's steps show inside OpenCode's child-session view?** Yes, if ask is registered as a
   provider instead of overriding the `subagent` tool. OpenCode then runs its own subagent system
   and ask is the "model" of the child session. One thing to try first: how a tool call ask has
   already executed is drawn.
2. **Claude Code: tool call, or a relay subagent?** Neither by default. Try a mod that answers
   the native `Agent` call first; if that draws well, it is the native route. Fall back to a
   plugin with a tool. Drop the relay subagent: it pays a Claude turn for a label.
3. **Who confines shell commands?** Whoever runs the tool. Where the host offers its own shell
   and edit tools, ask asks the host to run them and the host's permissions apply. Otherwise ask
   runs them in a copy behind its own fence. So the Linux and macOS enforcement stays, as an
   optional module without the Git metadata half.
4. **Who owns ChatGPT sign-in?** The runtime stores and refreshes the token, because one refresh
   across processes is the hard part. The sign-in screen is the front end's. A host may pass its
   own token source instead.
5. **Does `collect` still restart a lost worker?** No. One runtime process per user starts on
   demand, owns every turn and exits when idle. At startup it resumes unfinished turns with a
   bounded number of attempts. A caller who wants a stopped turn resumed says so with its own
   verb. This breaks today's "no daemon" rule and is the owner's call.
6. **Are transcripts saved when embedded?** Yes, privately, because follow-ups and crash recovery
   need them. Add a retention period so they don't pile up.
7. **Do extensions merge into host plugins?** Yes. No in-process extension loader in the Rust
   core. Extra tools arrive over the connection from the host. The Claude Code and Codex wrappers
   become separate adapters or go.
8. **A caller key for `start`?** Yes, and it is the task name. A second `start` with the same
   name from the same conversation returns the first task. One field gives naming, addressing
   and no duplicates.
## Done right: carry into the rebuild

**Interface for agents**
- Strict validation with hints: unknown keys are rejected with the accepted list, a whole batch
  is checked before anything starts, and failures are data with a `hint`, never a thrown error.
- Small responses, and an `activity` line for running tasks.

**Loop**
- The saved transcript is only ever appended. Compaction builds a reduced view for the provider
  and never replaces it; a checkpoint applies only while a hash of the prefix it summarised matches.
- A tool call left without a result becomes "interrupted, outcome unknown, check before
  repeating". Write results are saved as each returns.
- Tool-call arguments and names are repaired before the message is stored, because a provider
  rejects a replayed history it can't parse.
- Calls run together only when nothing in the step can write.
- Turn endings are classified in a deliberate order: stopped, refused, paused, truncated, no answer, step limit.
- Repeating the same read with the same result gets a "change the arguments" reply, then a stop.
- Usage is marked partial whenever any count is missing; compaction never burns a step.

**Tools**
- Every output is bounded and says how to get the rest (`read` pages, `shell` keeps head and
  tail, `grep` says what wasn't searched).
- The `git` tool is an allowlist of read-only commands with per-command flag patterns, hooks and
  filters off.
- `fetch` resolves once, requires every address to be public, connects to the checked address
  and re-checks each redirect.
- One confined reader process per turn (starting a process costs about 80 ms, the sandbox 3).

**Sessions**
- Settings are pinned on the turn (sandbox, tools, timeout), so a restart or config edit can't widen them.
- Readers never write. Atomic, fsynced, private JSON files that tell missing from corrupt.
- A turn has one owner, and a stop in progress excludes a resume.

**Providers**
- A key is only sent to an origin trusted for that provider; the downloaded catalog can't redirect it.
- ChatGPT's rotating refresh token is refreshed under a cross-process lock with a re-read.
- A stale catalog cache still works when the download fails.

**Safety**
- One platform-neutral policy rendered by each backend; probing fails closed.
- Credentials are stripped from the environment even with confinement off.
- ask's own Git calls can't run a repository's hooks or filters.

**Project habits**
- The fake provider that scripts replies in each real wire format and records every request.
- `./x` as the one entry point; the rules test (import layers, one dependency, links resolve).
- Release checks: version format, checksums, a smoke test of the built artifact, provenance.

## Goes

| What | Lines | Where it goes |
| --- | --- | --- |
| Settings screens, key-page hints, suggested models, terminal input (`commands/settings.ts`, `base/input.ts`, most of `base/term.ts`) | ~900 | A separate front end or the host |
| `doctor`, `install`, `remove`, `tools`, `sessions`, `show`, `models` commands | ~800 | Front end; the runtime offers "check a credential" and "list models" calls |
| Editing hosts' config files and installing the skill (`harnesses/delegation.ts`, `skill.ts`) | ~470 | Each host's plugin |
| Claude Code and Codex wrappers (`harnesses/claude.ts`, `codex.ts`) and their cleanup workarounds | ~580 | Optional extensions; no new ones |
| Extension loader that imports JavaScript from disk | ~60 | Replaced by the plugin surface |
| Detached worker per turn, the lock, the claim folders, `ps` checks, hidden `__worker`/`__tool`/`__execute` verbs | ~400 | A connection owns the work |
| Worktrees, branch naming, worktree locks, whole-repo hash snapshots (`base/git.ts`) | ~200 | Copy and patch |
| Git metadata protection (nested-repo walk, include parsing, hardlink scan) and its mounts | ~250 | Not needed once the copy has its own `.git` |
| Bundled bubblewrap build, runtime compile of `sandbox.c` | scripts | Gone, or an optional module (open question 3) |
| QuickJS bundle, its generator, the self-launch and source-copy code | ~400 + bundle | Optional module or host-supplied |
| Typo-suggestion engine in `cli.ts` | ~150 | Front end |
| Web search scrapers (DuckDuckGo, Mwmbl, Wikipedia) | ~165 | An optional tool with a replaceable engine |
| Step descriptions as prose (`agent/steps.ts`), error hints naming `ask doctor` | ~130 | Structured events and error codes; the host writes the words |
| Node and Bun test matrix, npm package, Homebrew formula from compiled TypeScript | build | Static binaries |

## Changes

**Protocol**
- Newline-delimited JSON with request ids and pushed events (`turn.started`, `step`, `retrying`,
  `turn.finished`). The one-shot command becomes an adapter that sends one request.
- One machine-readable schema generates both the built-in guide and the docs. The two hand-kept
  copies have already drifted.
- Structured steps and error codes in place of prose.
- Every request carries its directory and caller identity; nothing is read from the process's
  current directory or sniffed from environment variables.
- Stop is asynchronous (today it can block about 27 seconds).
- Reading never starts work (today `collect` restarts a lost worker as a side effect).
- An append-only, numbered event log replaces rewriting whole JSON files each step, and gives a
  reconnecting host a place to resume.
- The result of a write task is a base and a patch, not a file list and a worktree path.

**Loop**
- A model profile, taken from catalog data, holds what is family-specific today but applied to
  everyone: argument repair, name rules, step and repeat limits, prompt wording, line clipping.
- Tool results are structured (`text`, optional `data`, outcome, whether it changed anything)
  in place of strings where an error is an `"error: "` prefix.
- The checkpoint is its own kind of message, marked as untrusted summary text. Today it is
  injected as a user message.
- Context size is tracked incrementally; today the whole context is serialised several times a step.
- A sandbox is required, never optional. Today `shell` opens a write-granted one when none is passed.
- The loop doesn't know about Code Mode; it is a transform over the tool set.

**Models**
- Resolution returns a tagged kind (API, harness, custom endpoint). Today harnesses and custom
  endpoints are faked as catalog entries.
- Runtime config (default model, timeout, sandbox, tools) is separate from front-end preferences.

**Safety**
- Split what a command may do (read, write, network) from Git metadata protection.
- Network access is one policy axis (none, or an allowlist through the host).

## Bugs in today's code

Found by the audit; worth fixing in the TypeScript version whatever happens to the rebuild.
"Checked" means I confirmed it in the source myself.

| Bug | Where | Checked |
| --- | --- | --- |
| The secret guard covers `read`, `grep` and `git diff` only, so `git show HEAD:.env` prints a committed environment file | `src/agent/git.ts:134` | Yes |
| `wait` accepts `Infinity` (JSON `1e309`), so a `collect` never returns | `src/sessions/protocol.ts:587` | Yes |
| The timeout restarts with every worker restart, so a turn restarted ten times gets ten timeouts | `src/sessions/worker.ts:145` | Yes |
| The checkpoint summary reaches the model as a user message | `src/agent/loop.ts:95` | Yes |
| `{"stop": ["good", "typo"]}` stops the first and returns only an error | `src/sessions/protocol.ts:299` | No |
| One vanished session folder aborts a whole `collect` | `src/sessions/store.ts:168` | No |
| A tool stopped mid-run is saved as an ordinary error, not "outcome unknown" | `src/agent/tools.ts:171`, `loop.ts:329` | No |
| A proactive compaction that fails for any reason, even a transient one, disables it for the turn | `src/agent/loop.ts:156` | Yes |
| The catalog cache is written through one shared `.tmp` name, so two workers can clobber it | `src/providers/catalog.ts:43` | No |
| `auth.json` is read, changed and rewritten without a lock outside the ChatGPT refresh | `src/commands/settings.ts:284` | No |
| A catalog that points a provider at `localhost` is trusted with the key | `src/providers/client.ts:47` | No |
| A models.dev provider named like a custom endpoint makes every request fail | `src/sessions/models.ts:45` | No |
| Abandoned claims nest `retry/retry/…` without bound | `src/sessions/store.ts:216` | Yes |
| `start` checks models one task at a time, each able to wait 15 s on a stale catalog | `src/sessions/protocol.ts:204` | No |
| A `continue` can never clear a `tools` allowlist | `src/sessions/protocol.ts:259` | No |
| The fake provider hangs a test when no reply matches | `test/fake.ts:50` | No |
| The address blocklist misses Teredo and a few other reserved IPv6 ranges | `src/sandbox/address.ts:8` | No |
| If `ps` truncates a long command when piped, a live worker looks dead and a second one starts | `src/sessions/store.ts:268` | No; depends on the platform's `ps` |

## Don't lose these

The behaviors a rewrite would most likely drop by accident.

1. A resumed turn sees "outcome unknown" for calls that were cut off; it never silently repeats
   a write or a command.
2. Arguments are repaired before the message is stored, or the next request fails at the provider.
3. The checkpoint contract: summarise everything before the last assistant turn, keep that turn
   whole, refuse a summary that is incomplete or doesn't shrink, hash the prefix, leave the
   transcript alone.
4. Two collectors restart a lost turn once, and a stop is never undone by a concurrent collect.
5. A restart counted as "the host killed the worker" is separate from a resume the caller asked
   for. After the first kind, `collect` waits for every task and says to wait longer.
6. Which turn a message belongs to is worked out by counting user messages. Three readers depend
   on it; carry an explicit turn number.
7. The key's trust rule: the catalog's address is untrusted, the user's saved address is trusted.
8. A token refresh happens once across processes, and only an `invalid_grant` clears the tokens.
9. `fetch` connects to the address it checked and re-checks every redirect.
10. On macOS, the `fcntl` and ancestor-unlink denies; on Linux, the bind order and probing with
    the exact namespaces used. These matter only if the fence stays.
11. Changing harness mid-session hands the new one the conversation as text; the same harness
    resumes its own session.
12. Stopping kills the whole process group, including leftovers after a normal exit.
13. A read-only command never writes to the home folder.

## What using ask showed

I ran this audit through ask itself: seven read-only tasks in one `start`.

- **Opaque ids cost me.** I had to keep my own map from `e4my9h` to "sessions". A name per task
  would have removed that.
- **Polling is on the caller.** I wrote a loop around `collect`; three rounds, about 25 minutes.
- **A timeout throws the work away.** One task hit 900 seconds and returned only "timed out". I
  had to `continue` it to get findings it already had. A soft deadline that tells the model to
  answer with what it has would fix this.
- **JSON in a shell is clumsy.** Each request went through a temp file to avoid quoting.
- **`activity` was useful**, and `continue` on the timed-out task worked first time.

## Todo

- [ ] Owner: write to the `ask` crate's owner about taking over the name.
- [ ] Port `ai` to Rust (`aroai`), then write the adapter behind `rust/src/model.rs`.
- [ ] Compaction, the step limit and the model profile, once the catalog gives context sizes.
- [ ] Look at both prototypes in the terminal UIs: OpenCode's tool rows and child sessions, Claude Code's agent panel.
- [ ] Run the macOS fence on a Mac, then make its CI job required.
- [ ] Install the Codex plugin from its manifest, and try it in Codex's terminal UI.
- [ ] Push `opencode/secret-git-wait` (five TypeScript fixes) once the owner says so.

Done: the protocol ([protocol.md](protocol.md), draft 2), both prototypes ([provider.ts](provider.ts),
[mod.js](mod.js)), the Rust runtime without providers, how a write task works, the behavior list
gone through, `fetch` and search, the Claude Code engine, the macOS fence (unrun), the Codex
plugin, retention, the Rust checks in `./x check` and CI, and five TypeScript fixes on branch
`opencode/secret-git-wait`: `.env` through `git`, the infinite `wait`, the timeout that restarted,
`stop` with an unknown id, and the catalog cache's temp file.

## The audit reports

Each was written by a read-only subagent given one area. Their line numbers refer to `aa71d7b`.

| Report | Area | Session |
| --- | --- | --- |
| [sessions.md](sessions.md) | `cli.ts`, `sessions/`, the request protocol | `e4my9h` |
| [loop.md](loop.md) | `agent/loop.ts`, `tools.ts`, `system.ts`, `steps.ts`, `git.ts` | `r5b6t1` |
| [codemode.md](codemode.md) | `agent/code.ts`, `sandbox/evaluate.ts`, `wire.ts` | `8sssrj` |
| [sandbox.md](sandbox.md) | `sandbox/`, `native/sandbox.c` | `wx7uze` |
| [harnesses.md](harnesses.md) | `harnesses/` | `cre980` |
| [edges.md](edges.md) | `providers/`, `base/`, `commands/`, fetch and search | `x8lwuj` |
| [tests.md](tests.md) | `test/`, `x`, `scripts/`, workflows | `nq00pm` |
| [opencode.md](opencode.md) | How OpenCode builds subagents | `p2ctgi` |
| [claude.md](claude.md) | How Claude Code builds subagents | `fvt0j8` |
| [codex.md](codex.md) | How Codex builds subagents | `scj441` |

None of them could read `@arocomputer/ai` (no `node_modules` in this checkout), so claims about
retries, usage counts and OAuth internals come from call sites and tests only. No tests were run.