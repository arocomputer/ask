# Commands

Run `ask -h` for a list of commands or add `-h` to a command for its options.
With no command, Ask reads a [JSON request](requests.md) from standard input.

## Settings and diagnostics

```sh
ask settings
ask doctor
ask models
ask models openrouter
ask models --refresh
```

**ask settings** opens the [settings menu](settings.md). Connect a provider, pick a
default model or change the task timeout. Each completed action saves immediately.

**ask doctor** checks the runtime, home folder, catalog, credentials, integrations,
sandbox, worker and Git. The key check sends a small request. A failed check includes
a suggested fix and makes the command exit with status 1.

**ask models** lists your shortlist or the models available through your providers.
Name a provider to see its full list. Use `--refresh` to update the catalog now.

## Sessions and results

```sh
ask sessions
ask sessions --all --limit 5
ask show k3f9a2
ask legacy
ask legacy k3f9a2 --transcript
```

**ask sessions** lists up to 20 recent sessions from this repository or folder.
Use `-a` or `--all` for every location and `-L N` or `--limit N` to change the count.

**ask show ID** prints prompts, answers, activity and changed files.
Replace the example ID with one from [your sessions](sessions.md).

**ask legacy** lists [Go-era sessions](migration.md). Supply an ID to print its original
record as JSON. Add `--transcript` to read the native transcript.

## Integrations and tools

```sh
ask install
ask install skill
ask install claude
ask install codex
ask tools
```

**ask install** lists integrations. Give it `claude` or `codex` to enable an installed
agent, `skill` to teach a caller how to delegate, or a trusted folder or Git URL to
[install an extension](extensions.md#installing-an-extension). Review the changes to
native delegation before using [`--prefer-ask`](agents.md#the-agent-skill).

**ask remove NAME** disables an integration and removes its models from your shortlist.
For a third-party extension it deletes the installed copy. For `skill` it also restores
the caller settings Ask changed where it can do so safely.

**ask tools** lists available tools, their source and whether they’re enabled.
`ask tools off NAME` and `ask tools on NAME` change that choice for Ask’s own agent loop.

## Help and version

```sh
ask --version
ask -h
ask sessions -h
ask -h requests
ask -h environment
```

The older `ask help` and `--help` forms still work. If you mistype a command or flag,
Ask may suggest a correction. You decide whether to run it.
