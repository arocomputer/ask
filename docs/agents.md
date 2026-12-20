# Claude Code and Codex

You can teach your coding agent to **send tasks to Ask**, let Ask **run a task with
that agent**, or do both.

## The agent skill

`ask install skill` writes a short skill, `skills/ask/SKILL.md`, into `~/.claude`, `~/.codex` and
`~/.config/opencode` if those directories exist. Ask respects `CLAUDE_CONFIG_DIR`, `CODEX_HOME`
and `XDG_CONFIG_HOME`. OpenCode can send tasks to Ask. Ask saves any previous skill
as `SKILL.md.bak`.

To use Ask instead of native subagents, run `ask install skill --prefer-ask`. This
adds `Agent` to Claude Code's deny list, sets Codex's `agents.enabled` to `false`, and adds
an OpenCode V2 `subagent` deny rule. Ask edits only user settings. It leaves project and managed
policy unchanged. If the file is a symlink, has an unsupported layout or is otherwise unsafe
to edit, Ask reports the problem and leaves it alone. Plain `ask install skill` doesn't
change native delegation settings.

Run `ask remove skill` with the same `ASK_HOME` before uninstalling Ask. Ask restores
the setting it changed and preserves any existing deny rule and unrelated edits. It restores
a previous skill if its own copy is unchanged. If Ask can't identify a caller's settings
change, it reports the conflict and leaves that caller alone. It still cleans up the others.
Open a new caller session for the change to take effect.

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
| Claude Code | Read files in the task folder | Edit files and run commands where Claude Code's sandbox is available |
| Codex | Run read-only commands with access to the project, system and toolchains | Also write in the project and temporary folders |

These are the default confined policies. Setting [sandbox](settings.md#sandbox)
to false disables OS confinement for all three. Command overrides, extra arguments
and extensions are trusted code and can change these guarantees.

Claude Code uses Anthropic's hosted WebSearch tool. Codex uses OpenAI's cached
search index. Both services run outside the local command sandbox. Codex commands
can read example environment files but can't read `.env` or `.env.local`.

## Moving between harnesses

You can change models on each turn, even between harnesses or between a harness and Ask's
built-in loop. As long as you keep using the same harness, it continues its own session.
When you switch harnesses, Ask sends the new harness the conversation so far as text along
with the new prompt.

## Claude Code

Use an alias such as `claude/sonnet`, `claude/opus`, `claude/fable` or
`claude/haiku` for the current model of that kind. You can also give a full
model ID such as `claude/claude-sonnet-5-5`. For direct API access with your own
key, use the `anthropic/` provider.

Ask runs Claude Code with `--restricted`. File tools stay in the task folder.
Ask disables user and repository settings, hooks, MCP servers, slash commands,
auto memory and background tasks. It denies permission requests.

- Read tasks get Read, Grep and Glob.
- Write tasks also get Edit, Write and Bash. Under the default sandbox, commands
  can write in the task folder and a temporary folder. They can't read your
  home directory or use the network.

Claude Code's command sandbox needs macOS or a Linux installation with both
`bubblewrap` and `socat`. If it can't run, only read tasks are available with
confinement enabled. Run `ask doctor` to check what's missing.

Anthropic permits running the unmodified Claude Code with the user's own sign-in, and asks
developers building on it to use API keys. Ask’s reading is that running your own Claude Code
on your own machine is the first case. Anthropic decides how its terms apply, so if that matters
to you, use `anthropic/` models with an API key.

## Codex

Use `codex/default` for Codex's default model or `codex/MODEL` for a specific one.
Ask requires Codex 0.166 or newer.

Ask supplies a permission profile and skips your Codex `config.toml`, including
its MCP servers, profiles and hooks. Execution-policy rules are skipped and
the run never prompts for approval.

Under the default profile, commands can read the project, system files and
toolchains on `PATH`. Your home directory stays hidden and commands have no
network access. Write tasks can also write to the project and temporary folders.
Codex keeps `.git` read-only and returns the changed files for review.

## Changing how a harness runs

`ask install` adds an entry for the harness to `~/.ask/config.json`. You can edit it to
specify a different Codex executable, for example.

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
- `args` adds arguments after Ask's own, so they can override them.
- `env` adds environment variables after Ask removes API keys. The agent receives any key you
  set here.

`"extensions"` lists the enabled extensions. Remove a name to disable the extension without
uninstalling it. Ask never loads disabled extensions.
`ask remove` deletes the `harnesses` entry only if it hasn't changed since `ask install` wrote it.
