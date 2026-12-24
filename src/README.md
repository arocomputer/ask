# Source map

Ask uses TypeScript on Node 24 or Bun and has one runtime dependency, `@arocomputer/ai`.
It turns a JSON request into sessions, runs each turn in a detached worker and records the
result. The worker runs Ask's own agent loop against a model provider.

The table lists the layers in `src/` starting with the lowest. `test/` mirrors `src/`, one file
per area. `test/rules.test.ts` checks the import rules.

| Layer                | Holds                                                                                                                                                                                                                                                    |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `base/`              | Nothing particular to ask: `home` (the folder, its files and their shapes), `term`, `input`, `git`, `version`                                                                                                                                            |
| `providers/`         | Model selection and cache (`catalog`), model connections and retries (`client`), private ChatGPT account storage and locking (`chatgpt`). Ai handles protocols and OAuth exchanges.                                                                      |
| `sandbox/`           | Confining tools: `policy` (what they may touch), `linux` (ask.sandbox and bubblewrap), `macos` (Seatbelt), `address` (public-address checks), `confine` (per-turn execution), `evaluate` and `wire` (the Code Mode QuickJS child and its message frames) |
| `agent/`             | ask's own loop: `loop`, `code` (Code Mode catalog and broker), `tools`, `fetch`, `search` (ask's own web search: DuckDuckGo, its lite page, Mwmbl, Wikipedia), `system` (the prompt), `steps` (a turn's steps in a few words)                            |
| `harnesses/`         | Other agents: `harness` (the contract, running a CLI, history handoff, loading extensions), `claude`, `codex`, `extensions` (what is on, the calling conversation), `skill`                                                                              |
| `sessions/`          | A request's life: `protocol` (the agent interface), `store` (session folders, turns, the lock), `worker` (running a turn, detached), `models` (which model and key a task uses)                                                                          |
| `commands/`          | What people run: `settings`, `doctor`, `models`, `sessions`, `show`, `tools`, `install`, `remove`, and `command`, their shared shape                                                                                                                     |
| `cli.ts`, `index.ts` | The entry points: the command, and the library                                                                                                                                                                                                           |

The Linux sandbox helper is in `native/sandbox.c`. In a checkout, Ask compiles the C source
into `native/build/`. Release builds use `zig cc`. See
[docs/contributing/sandbox.md](../docs/contributing/sandbox.md) for the sandbox design.

## Model replies

Ai validates the full provider batch before returning calls. Ask checks
for cancellation again after recording a reply and before running tools in parallel.
If the provider refuses, pauses or truncates a reply, Ask ends the turn without running tools.
If any token count is missing, including during compaction or page extraction, Ask marks
the total as incomplete. `ask show` reports the missing counts without displaying a zero.

## How a turn goes

```text
ask < request.json                         cli.ts reads it; sessions/protocol.ts checks every task
  │  protocol    start, collect, continue, stop, show; results and hints
  │  sessions    the folder, session.json, transcript.json, the lock
  │  worker      launch: a detached `ask __worker FOLDER`, its pid in the lock
  ▼
ask __worker FOLDER                         sessions/worker.ts, in its own session of the system
   ├─ loop        provider ⇄ tools (or execute, in Code Mode), until an answer or a limit; saves model messages
  │    catalog       models.dev: which protocol and endpoint each model uses
  │    @arocomputer/ai   Responses, Chat Completions and Messages clients
  │    tools         read, list, grep, fetch, search; write, edit, shell in a write turn
  │    sandbox       tools and commands: ask.sandbox/bubblewrap or Seatbelt; a narrower evaluator policy
  │    code          Code Mode: child ⇄ broker ⇄ filtered tools; saves nested action summaries locally
  │    system        the system prompt and the project's AGENTS.md
  └─ git         what a write turn changed; worktrees
  ▼
session.json: the turn succeeded, failed or stopped     collect, show and ask sessions read it
```

The launcher records a "starting" lock before it spawns the worker and the worker's process ID
right after. This lets callers tell whether a turn still has a live owner. The collect operation
polls `session.json`, show reads `transcript.json` and stop signals the process named in the lock.

If the worker is gone, the next collect restarts the turn from its transcript. It first claims
the restart by creating a folder atomically. Continue and stop use the same generation-scoped
claims. Callers reread the records while holding a claim. A live owner prevents another caller
from taking over. Abandoned claims use immutable retry slots. Ask keeps each turn's raw-file
baseline across restarts, so a restarted write turn reports changes made before the crash too.

Ask marks the outcome of an interrupted `execute` call as unknown and doesn't replay it.
It records each nested call before dispatch so the local activity record shows which actions
may have run.

The Code Mode broker uses the same set of permitted tools for its catalog, `discover()` and
dispatch. It sends the evaluator bounded text and any fields the tool declares. The evaluator
combines them into one value that behaves like text and provides access to the fields.
The guest side is deliberately forgiving (console output, a fallback when nothing is returned, errors
with lines and signatures), because in testing about one script in five was lost to a mistake
the runtime could absorb or explain.

Inline entries use compact argument signatures. Discovery returns the full JSON Schema.
For a likely diff review, the catalog adds a short example only if Git is permitted.
This separation of the catalog and permissions follows
[OpenCode Code Mode](https://opencode.ai/docs/tools/#execute). The evaluator has no built-in
HTTP client.

Code Mode defaults to off. Each turn keeps the `codemode` setting from config.json at its start.
With Code Mode off, the loop offers the permitted tools to the model directly. Both modes
use the same tools, check arguments the same way and repair malformed calls the same way.

## Rules the layout keeps

[`test/rules.test.ts`](../test/rules.test.ts) checks these on every change:

- **One runtime dependency.** Only the provider layer imports `@arocomputer/ai`.
  The rest of the engine imports only Node built-ins and local modules. It has no Bun-specific
  imports. The source, npm package and standalone binaries all include the pinned QuickJS Wasm
  engine as a generated bundle.
- **Each harness has its own file.** Ask ships two harnesses, Claude Code and Codex. Each file,
  `claude.ts` or `codex.ts`, defines the command-line flags for that agent. The engine names
  no other coding agents. Extensions can add more.
- **Imports follow the layer order.** A file imports only from its own layer and those below it.
  You can understand and test each layer independently of the layers above it.
- **Every module says what it is for.**

Tests and review also check these rules.

- Add a tool, request field or setting only when a use case requires it.
- You can add request fields without breaking existing callers. Changing or removing a field
  breaks every agent that uses it.
