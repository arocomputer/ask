# Source map

ask is TypeScript with one runtime dependency (`@arocomputer/ai`), on Node 24 or Bun. It turns a JSON request into
sessions, runs each turn in a detached worker, and records what happened. The worker runs ask's
own agent loop against a model provider.

`src/` is in layers, lowest first; a file imports only from its own layer and those below it,
which `test/rules.test.ts` checks. `test/` mirrors `src/`, one file per area.

| Layer                | Holds                                                                                                                                                                                                                                                    |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `base/`              | Nothing particular to ask: `home` (the folder, its files and their shapes), `term`, `input`, `git`, `version`                                                                                                                                            |
| `providers/`         | Model selection and cache (`catalog`), model connections and retries (`client`), private ChatGPT account storage and locking (`chatgpt`). Aro AI handles protocols and OAuth exchanges.                                                                  |
| `sandbox/`           | Confining tools: `policy` (what they may touch), `linux` (ask.sandbox and bubblewrap), `macos` (Seatbelt), `address` (public-address checks), `confine` (per-turn execution), `evaluate` and `wire` (the Code Mode QuickJS child and its message frames) |
| `agent/`             | ask's own loop: `loop`, `code` (Code Mode catalog and broker), `tools`, `fetch`, `search` (ask's own web search: DuckDuckGo, its lite page, Mwmbl, Wikipedia), `system` (the prompt), `steps` (a turn's steps in a few words)                            |
| `harnesses/`         | Other agents: `harness` (the contract, running a CLI, history handoff, loading extensions), `claude`, `codex`, `extensions` (what is on, the calling conversation), `skill`                                                                              |
| `sessions/`          | A request's life: `protocol` (the agent interface), `store` (session folders, turns, the lock), `worker` (running a turn, detached), `models` (which model and key a task uses)                                                                          |
| `commands/`          | What people run: `settings`, `doctor`, `models`, `sessions`, `show`, `tools`, `install`, `remove`, and `command`, their shared shape                                                                                                                     |
| `cli.ts`, `index.ts` | The entry points: the command, and the library                                                                                                                                                                                                           |

`native/sandbox.c` is the one file that isn't TypeScript: the Linux sandbox helper, built into
`native/build/` (from source in a checkout, by `zig cc` for releases). The sandbox's design is
[docs/sandbox.md](../docs/sandbox.md).

## Model replies

Aro AI validates the full provider batch before returning calls. Ask checks
cancellation again after recording a reply, before starting parallel tools.
Refusals, pauses and truncations end the turn without tool dispatch. A
missing token count marks the aggregate partial, including during compaction
and page extraction. `ask show` labels this instead of displaying a zero.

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

The launcher records a "starting" lock before it spawns the worker and the worker's pid right
after, so a turn always has a live owner or is visibly lost. Everything else reads the folder:
collect polls `session.json`, show reads `transcript.json`, stop signals the lock's pid. A turn
whose worker is gone is restarted from its transcript by the next collect, after claiming that
restart with an atomic folder create. Continue and stop use the same generation-scoped claims;
records are re-read under a claim. A live transition owner prevents another caller from taking
over, and abandoned claims use immutable retry slots. Per-turn raw-file baselines survive worker
death, so a restarted write turn reports changes made before the crash too.
An interrupted `execute` call gets an unknown-outcome result, not a replay. Nested starts are
persisted before dispatch, so the local activity record can show which actions may have run.
The Code Mode broker builds its catalog from the same filtered set it dispatches. `discover()`
uses that set too; it never exposes a capability unavailable to the current turn. A result
crosses the bridge as bounded text, with a tool's fields beside it when it declares any, and
becomes one value in the evaluator that reads as the text and carries the fields. The guest
side is deliberately forgiving (console output, a fallback when nothing is returned, errors
with lines and signatures), because in testing about one script in five was lost to a mistake
the runtime could absorb or explain.
Inline entries use compact argument signatures; discovery returns the full JSON Schema.
For a likely diff review, the catalog adds a short recipe only if Git is permitted.
This follows the catalog-and-permission split in
[OpenCode Code Mode](https://opencode.ai/docs/tools/#execute), without an ambient HTTP client in
the evaluator. Code Mode is a setting, off by default (`codemode` in config.json, pinned on
each turn when it starts): otherwise the loop offers the same filtered tools to the model
directly. Both paths share the tools, their argument checks, and the repair of malformed calls.

## Rules the layout keeps

[`test/rules.test.ts`](../test/rules.test.ts) checks these on every change:

- **One runtime dependency.** Only the provider layer imports `@arocomputer/ai`.
  The rest of the engine imports Node built-ins and local modules, and nothing particular to
  Bun, so it runs on both. The pinned QuickJS Wasm engine ships as a generated bundle,
  including for source, npm, and standalone use.
- **Each harness in one place.** ask ships two harnesses, Claude Code and Codex, and how each
  is run (its command-line flags) lives in its own file, `claude.ts` or `codex.ts`. No other
  coding agent is named; more come as extensions.
- **Layers only look down.** A file imports from its own layer and the ones below it, never
  above, so each layer can be understood, and tested, without the ones on top.
- **Every module says what it is for.**

Two more are kept by tests and review:

- **Grow by need.** A new tool, request field or setting arrives with the use that needs it.
- **The request protocol changes carefully.** New fields are free; changing or removing one breaks
  every agent that uses it.
