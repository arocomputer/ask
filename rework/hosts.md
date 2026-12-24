# How the hosts build subagents

Researched 2026-12-24. OpenCode from its source at `8d3fd1b49f` (v2.6.7), Codex from its source at
`c38deaa`, Claude Code from its public docs (it is closed source; installed here as 2.1.354).
The full reports are [opencode.md](opencode.md), [claude.md](claude.md) and [codex.md](codex.md).

## Side by side

| | OpenCode | Claude Code | Codex |
| --- | --- | --- | --- |
| Tool the model calls | `subagent` | `Agent` (was `Task`) | `spawn_agent` |
| Its fields | `agent`, `description`, `prompt`, `model`, `sessionID` | `description`, `prompt`, `subagent_type`, `model`, `effort`, `run_in_background`, `name`, `isolation` | `message`, `agent_type`, `fork_context`, `model`, `reasoning_effort` |
| Runs | Always in the background | Background from the main conversation, blocking from inside a subagent | Always in the background |
| Result reaches the parent | Pushed as a message when the child goes idle | Returned, or pushed as a notification when backgrounded | Pushed as a notification; `wait_agent` blocks for it |
| Follow-up to the same subagent | Same tool with `sessionID`; joins a running child | `SendMessage` by id or name | `send_input`, with `interrupt` to redirect |
| Stop | Session interrupt, which stops the whole tree | `TaskStop` | `close_agent` |
| Survives a restart | Yes: durable job rows, redelivered once | Yes: a transcript file per agent, resumed by id | Yes: `resume_agent` |
| Starting context | Fresh | Fresh, or a fork of the parent | Fresh, or a fork of the parent |
| File isolation | None | Optional git worktree | None; all agents share the directory |
| Model per subagent | Any provider and model | Claude models only; an alias per call | The parent's provider only, and only the Responses API |
| Roles defined in | `agents` config or a plugin | `agents/*.md` with frontmatter | `agents/*.toml` or `[agents.NAME]` |
| Instance name | The `description` label | Optional `name`, plus an id | A random nickname; task paths like `/root/review` in V2 |
| Nesting depth | 2 | 3 | 1 |
| Concurrency cap | None found | 64, or 32 on small machines | 6 |
| Scripted fan-out | `agent()` and `llm()` inside Code Mode | Workflows | Not in the default version |

Codex has two tool sets. V1 is the default and is what the table shows. V2 is off by default and
adds task paths, `send_message` (inform) and `followup_task` (wake), and a `wait_agent` that
returns no content.

## What all three agree on

- Background first, and the result is pushed. The model is told not to poll.
- A subagent can be sent a follow-up and keeps its history.
- A role is a small file: a description, a prompt, tools and a model.
- A depth limit that removes the tool instead of failing a call.

Ask today has none of the first two: the caller polls with `collect`.

## Can ask be the thing that runs a subagent?

**OpenCode: yes, natively, as a provider.** A plugin can register a provider and supply the
model object behind it (`ctx.provider.transform`, `ctx.aisdk.hook`). OpenCode's own Claude Agent
provider does exactly this to run the Claude CLI as a "model"
(`packages/core/src/plugin/provider/claude-agent/aisdk.ts`). A child session whose model is
`ask/…` would get OpenCode's whole subagent system unchanged: background, pushed result,
follow-ups, tabs, cost. Text, reasoning and tool calls that ask marks as already executed are
recorded and drawn in the child session
(`packages/core/src/session/runner/publish-stream-event.ts:523`).

Overriding the `subagent` tool by name also works, but there is no plugin call that writes
messages or tool steps into a session, so that route shows only a progress row.

Not yet tried: how an executed tool call is drawn when its name isn't one of OpenCode's tools.

**Claude Code: partly, through a mod.** A mod is JavaScript that runs inside Claude Code. Its
`tool.call` hook can answer a call itself by returning a result in the tool's own shape, so the
tool never runs. That lets a mod answer the native `Agent` call with ask's output. `ui.render`
has an `AgentRow` site. Not yet tried: whether an answered call appears in the agent panel, and
how a background run reports back. Mods run unsandboxed and the user has to trust them.

Without a mod, a plugin can bundle a skill, a tool and agent definitions in one install, and ask
shows as a tool call. Anthropic's docs say routing Claude Code to non-Claude models through a
gateway is unsupported.

**Codex: no.** A subagent is an in-process thread. Its provider is copied from the parent
(`codex-rs/core/src/agent/child_config.rs:188`), a role file can't change it, and custom
providers must speak the Responses API. The extension points are Rust traits with no wire
protocol. Ask can only be a tool the model calls.

## Worth copying

- **OpenCode:** a subagent is an ordinary session with a parent. A report is held while the child
  still has background work, so one report covers it. Reports are written to a durable outbox
  with an id, so a restart redelivers once.
- **OpenCode:** `agent(prompt, { schema })` checks the answer against a schema and gives the
  model the exact problems to fix.
- **Claude Code:** the result is a tagged value carrying the model actually used, token counts
  and tool counts. Fork mode reuses the parent's context and cache. Transcripts are one file per
  agent and are deleted after a set number of days.
- **Claude Code:** a subagent's report is scanned for text that reads like instructions before
  the parent sees it.
- **Codex V2:** names are paths (`/root/review`), so a name is the address. "Inform" and "wake"
  are separate messages. An idle agent is unloaded to make room instead of refusing a new one.
- **Codex:** a role can only reduce what the parent allows.