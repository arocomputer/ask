# Settings

Run `ask settings` in a terminal to connect your first provider. You can change
the default model and task timeout here later. For scripts, use the
[settings files](#the-files) or a [provider environment variable](providers.md#keys-from-the-environment).

## ask settings

1. Choose **Connect a provider**. Pick an API provider, [ChatGPT](providers.md#chatgpt),
   an [installed agent](providers.md#claude-code-and-codex) or a [custom endpoint](providers.md#custom-openai-compatible-endpoints).
2. Follow the sign-in prompts. For an API key, Ask masks the input and checks it
   with a small request before saving. Keys of at least twelve characters show
   their first four characters. Shorter keys stay hidden.
3. Choose models with Space, then confirm with Enter. Pick a default for tasks
   that omit `model`. Choose **Done** to leave settings.
4. Run [ask doctor](#ask-doctor) to verify the connection.

Use the arrow keys to move. In lists longer than seven options, type to filter.
Esc clears the filter, backs out of a prompt or exits the main menu. Ask saves
each completed action immediately.

**Models** shows how many you selected. An empty shortlist makes all models from
connected providers available in the list. **Task timeout** accepts seconds
and displays whole minutes when possible.

Disconnecting a provider removes its saved credential and selections. If an
environment variable still supplies a key, Ask reports the remaining access.

## ask doctor

```text
ask / doctor

ok    Runtime    Bun 1.4.4
ok    Home       /home/you/.ask is writable
ok    Catalog    218 providers, updated about 2 hours ago
ok    Model      opencode-go/glm-5.3
ok    Key        OpenCode Go accepts the pasted key
ok    claude     Claude Code is signed in
ok    Sandbox    bubblewrap + Landlock 6; no command network; read-only Git metadata
ok    Worker     background tasks can start
ok    Git        git 2.47.3
```

Each entry checks a task requirement. Ask checks each installed harness separately. On narrow
terminals, the details appear below the name. If a check fails, `ask doctor` prints `fail` and a
suggested fix, then exits with status 1. The key check sends one small request.

## Sandbox

Ask enables OS confinement for task tools and harnesses by default. To disable it, add
`"sandbox": false` to `~/.ask/config.json` or `$ASK_HOME/config.json`. Omit the field or set it
to `true` to enable confinement. You can change this boolean only in the config file.
There's no mode switch or per-task override.

New turns inherit the setting. Interrupted turns retain their recorded choice. Built-in tools
and the Claude Code and Codex adapters use it. Extensions receive `Run.sandbox`.

Disabling confinement leaves the choice of read and write tools unchanged. Built-in read
tasks still have no write tools, but the OS no longer enforces read-only access. Task
processes have your account's usual filesystem and network access, including access to any
credential files you can read. Ask still filters credentials from the environment, supports
cancellation and limits output. `ask doctor` reports when confinement is off.

Ask bundles `ask.sandbox` as a short-lived Linux helper. It doesn't run as a service or daemon.
With confinement off, only Code Mode needs it and bubblewrap.

## Code Mode

By default a subagent in Ask's own loop calls its tools directly. To let it combine tool
calls in JavaScript, add `"codemode": true` to `~/.ask/config.json`. This boolean defaults to
false. You can set it only in the config file, with no per-task override. New turns use the
setting. Interrupted turns keep their original setting. Code Mode doesn't affect Claude Code
or Codex.
[Sessions](sessions.md#code-mode) describes what a script can do. In our tests it took fewer
turns and tokens on every model tried, and one model reviewed diffs less thoroughly.

Ask always confines the script evaluator, even with `"sandbox": false`. On Linux it needs
working bubblewrap, Landlock and the `ask.sandbox` helper. When Code Mode is on,
`ask doctor` checks the evaluator.

## The files

`~/.ask/config.json` holds your defaults.

```json
{
  "model": "opencode-go/glm-5.3",
  "models": ["opencode-go/glm-5.3", "opencode-go/minimax-m3"],
  "timeout": 900
}
```

- `model` is the default for tasks that don't name one.
- `models` are the models you chose. `ask models` lists them and `ask settings` offers them
  first. A request can still use any model in the catalog.
- `timeout` is how many seconds a turn may run before it is stopped (default 900).
- Set `tools` to `{"shell": false}` to disable the built-in shell. See `ask tools` and
  [turning tools off](extensions.md#turning-tools-off-and-replacing-them).
- `codemode` set to `true` turns on [Code Mode](#code-mode) in Ask's own loop.
- `extensions` and `harnesses` are what `ask install` turned on and how each harness runs. See
  [harness settings](agents.md#changing-how-a-harness-runs).

`~/.ask/auth.json`, mode 0600, holds pasted keys, custom endpoints, and the ChatGPT sign-in under `chatgpt`.

```json
{ "opencode-go": { "api_key": "..." } }
```

For example, a local endpoint can omit the key.

```json
{
  "custom-local": {
    "base_url": "http://localhost:11434/v1",
    "custom": { "name": "Local", "models": ["qwen3"] }
  }
}
```

## Environment

- `ASK_HOME` changes the directory where Ask stores settings, keys and sessions.
- `ASK_PARENT` identifies the [calling conversation](sessions.md#whose-sessions)
  when Ask can't recognize it.
- `NO_COLOR` disables terminal emphasis. Set `CLICOLOR_FORCE` to a value other
  than `0` to force monochrome emphasis in prose.
- `TERM=dumb` disables styling and interactive prompts.

Tables in pipes stay tab-separated. JSON responses keep the same format with
or without terminal styling.
