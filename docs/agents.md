# Claude Code and Codex

There are two ways to use Ask with your coding agent. You can teach your agent to
**send tasks to Ask**, or let Ask **run a task with that agent**. You can use either
direction independently.

## The agent skill

`ask install skill` writes a short skill, `skills/ask/SKILL.md`, into `~/.claude`, `~/.codex` and
`~/.config/opencode` if those directories exist. Ask respects `CLAUDE_CONFIG_DIR`, `CODEX_HOME`
and `XDG_CONFIG_HOME`. OpenCode can send tasks to Ask. A previous skill is
saved as `SKILL.md.bak`.

To use ask instead of native subagents, opt in with `ask install skill --prefer-ask`. This
adds `Agent` to Claude Code's deny list, sets Codex's `agents.enabled` to `false`, and adds
an OpenCode V2 `subagent` deny rule. It edits only user settings, not project or managed
policy. If ask can't safely edit a config (for example, an unsupported layout or a symlink),
it reports the problem rather than rewriting the file. Plain `ask install skill` doesn't
change native delegation settings.

Run `ask remove skill` with the same `ASK_HOME` before uninstalling ask. It restores the
setting ask changed, keeps a native deny that was already there, and puts back a previous
skill if Ask’s own copy is still unchanged. It preserves unrelated edits. If it can't
identify a caller's settings change, it reports the conflict and leaves that caller alone
while still cleaning up the others. Open a new caller session to pick up the change.

## Running a task with an installed agent

A **harness** is a coding agent that runs a turn for Ask. Enable the ones you already
have installed and signed in.

```sh
ask install claude
ask install codex
ask doctor
```

| Harness | Models | Runs |
| --- | --- | --- |
| `claude` | `claude/sonnet`, `claude/opus`, `claude/claude-sonnet-5-5`, … | your installed [Claude Code](https://code.claude.com/docs/en/setup) |
| `codex` | `codex/default`, `codex/gpt-5.5`, … | your installed [Codex](https://developers.openai.com/codex/cli) |

Use `ask settings` to select a default, or name a harness model in a task.
For example, this request uses your Codex installation.

```json
{"start": [{"prompt": "Find the checkout tests", "model": "codex/default"}]}
```

If a check fails, sign in from the agent itself (`/login` in Claude Code or
`codex login`), then run `ask doctor` again. Ask starts the installed program
and leaves sign-in to it. Use `ask remove codex` or `ask remove claude` to disconnect.

## What a harness can reach

Ask removes `*_API_KEY` variables from the environment before launching a
harness. It applies any explicit [environment overrides](#changing-how-a-harness-runs)
afterward. Ask rejects model names that a command could interpret as flags.

| Agent | Read-only task | Write task |
| --- | --- | --- |
| Ask | Read files and inspect Git without a shell | Edit files and run [sandboxed commands](permissions.md#read-and-write) |
| Claude Code | Read files in the task folder | Edit files and run commands where Claude Code’s sandbox is available |
| Codex | Run read-only commands with access to the project, system and toolchains | Also write in the project and temporary folders |

These are the default confined policies. Setting [sandbox](settings.md#sandbox)
to false disables OS confinement for all three. Command overrides, extra arguments
and extensions are trusted code and can change these guarantees.

Claude Code uses Anthropic’s hosted WebSearch tool. Codex uses OpenAI’s cached
search index. Both services run outside the local command sandbox. Codex commands
can read example environment files but can’t read `.env` or `.env.local`.

## Moving between harnesses

A session can change models from one turn to the next, even between Ask’s built-in loop and a
harness, or from one harness to another. A harness continues its own session while turns stay
with it. When a turn moves to a harness that wasn't part of the conversation, Ask sends the
conversation so far along with the prompt, as text, so the new harness picks up where the last
one stopped.

## Claude Code

Use an alias such as `claude/sonnet`, `claude/opus`, `claude/fable` or
`claude/haiku` for the current model of that kind. You can also give a full
model ID such as `claude/claude-sonnet-5-5`. For direct API access with your own
key, use the `anthropic/` provider.

Ask runs Claude Code with `--restricted`. File tools stay in the task folder.
User and repository settings, hooks, MCP servers, slash commands, auto memory
and background tasks are disabled. A request for permission is refused.

- Read tasks get Read, Grep and Glob.
- Write tasks also get Edit, Write and Bash. Under the default sandbox, commands
  can write in the task folder and a temporary folder. They can’t read your
  home directory or use the network.

Claude Code’s command sandbox needs macOS or a Linux installation with both
`bubblewrap` and `socat`. If it can’t run, only read tasks are available with
confinement enabled. Run `ask doctor` to check what’s missing.

Anthropic permits running the unmodified Claude Code with the user's own sign-in, and asks
developers building on it to use API keys. Ask’s reading is that running your own Claude Code
on your own machine is the first case. Anthropic decides how its terms apply, so if that matters
to you, use `anthropic/` models with an API key.

## Codex

Use `codex/default` for Codex’s default model or `codex/MODEL` for a specific one.
Ask requires Codex 0.166 or newer.

Ask supplies a permission profile and skips your Codex `config.toml`, including
its MCP servers, profiles and hooks. Execution-policy rules are skipped and
the run never prompts for approval.

Under the default profile, commands can read the project, system files and
toolchains on `PATH`. Your home directory stays hidden and commands have no
network access. Write tasks can also write to the project and temporary folders.
Codex keeps `.git` read-only and returns the changed files for review.

## Changing how a harness runs

`ask install` adds an entry for the harness to `~/.ask/config.json`, which you can edit. For example, you can specify a different Codex executable.

```json
{
  "extensions": ["claude", "codex"],
  "harnesses": {
    "claude": { "command": "claude", "args": [], "env": {} },
    "codex": { "command": "/opt/codex/bin/codex", "args": ["-c", "model_verbosity=\"low\""], "env": {} }
  }
}
```

- `command` specifies the program as a path or a name on your `PATH`.
- `args` supplies extra arguments, placed after Ask’s own, so they can override them.
- `env` supplies extra environment variables, set after Ask removes API keys, so a key set here is
  passed on.

`"extensions"` lists what is turned on. Taking a name out turns it off without uninstalling it,
and an extension that is turned off is never loaded.
`ask remove` deletes the `harnesses` entry only while it is as `ask install` wrote it.
