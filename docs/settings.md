# Settings

Run `ask settings` in a terminal to connect your first provider. You can change
the default model and task timeout here later. For scripts, use the
[settings files](#the-files) or a [provider environment variable](#keys-from-the-environment).

## ask settings

1. Choose **Connect a provider**. Pick an API provider, [ChatGPT](#chatgpt),
   an [installed agent](#claude-code-and-codex) or a [custom endpoint](#custom-openai-compatible-endpoints).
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

## ChatGPT

Choose **Connect a provider**, then **ChatGPT**. Approve Ask in your browser.
On the same machine, sign-in finishes when the browser returns to Ask. Your
account’s models appear as `chatgpt/MODEL`. Requests count toward your Plus
or Pro plan. Check [usage](https://chatgpt.com/settings/usage) for limits.

**Over SSH**, the browser returns to `127.0.0.1:1455` on the computer running the
browser. Ask detects SSH automatically. Choose one way to finish.

- **Forward the port.** Run the SSH forwarding command Ask prints on the computer
  with your browser. Use your usual SSH destination if you connect through a jump
  host. Then open the sign-in link there.
- **Paste the return address.** If the local page fails to load, copy the full
  address into the same Ask prompt. Keep this address private. Ask joins wrapped
  lines and explains incomplete or mismatched addresses. This also works on phones
  that show the full address.
- **Transfer the sign-in.** Follow [OpenAI’s guidance for remote machines](https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms).
  After a local sign-in, transfer only the `chatgpt` entry of `~/.ask/auth.json`
  over SSH. Leave the server’s `host.json` in place.

Esc or Ctrl-C cancels sign-in. Ask renews the session automatically. Disconnect
ChatGPT in settings to end the session with OpenAI before switching accounts.

## Claude Code and Codex

[Enable the agent](agents.md#running-a-task-with-an-installed-agent) with
`ask install claude` or `ask install codex`. Select it in settings. Ask checks
the installation and sign-in, then asks which models to use.

## Custom OpenAI-compatible endpoints

Choose **Connect a provider → Custom OpenAI-compatible endpoint**, then enter a display name,
base URL, comma-separated model IDs, and an optional API key. Ask tests the first model with a
small request before saving the endpoint. The URL should be the API base (often ending in `/v1`).
Ask calls its `/chat/completions` route. In the setup flow, HTTPS is required when sending a key,
except for localhost, so credentials aren't sent over an unencrypted network. Local endpoints can omit the
key. Custom models appear as `custom-NAME/MODEL` and can be selected like catalog models.

This route requires OpenAI Chat Completions compatibility. It doesn’t handle arbitrary OAuth,
cloud signing, custom headers or Anthropic Messages endpoints. The model catalog remains useful for discovery,
but its entries alone don't guarantee an authentication flow. Ask's one-click API-key presets
are the providers listed below.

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

Each entry is one thing a task needs. Each installed harness gets an entry of its own. Narrow
terminals stack the details below the name. Anything broken is marked `fail` with how to fix it,
and `ask doctor` then exits 1. The key check sends one tiny request.

## Sandbox

OS confinement for task tools and harnesses is enabled by default. To disable it, add `"sandbox": false` to
`~/.ask/config.json` (or `$ASK_HOME/config.json`). Omit the field or set it to `true` to enable it.
This is a config-only boolean, with no mode switcher or per-task override.

New turns inherit the setting. Interrupted turns retain their recorded choice. Built-in tools
and the shipped Claude Code/Codex adapters honor it. Extensions receive `Run.sandbox`.
Existing read/write tool selection remains independent. Disabling confinement does not add
write tools to built-in read tasks. Without confinement, read-only intent is not OS-enforced.

Disabled task processes have normal account-level filesystem and network access. Environment
credential filtering, cancellation and output limits remain, but accessible credential files
are no longer protected by OS policy. `ask doctor` reports the disabled setting.

`ask.sandbox` is a bundled, short-lived Linux helper executable, not a service or daemon.
Disabled execution does not require it or bubblewrap, unless Code Mode is on.

## Code Mode

By default a subagent in Ask's own loop calls its tools directly. To have it write JavaScript
over them instead, add `"codemode": true` to `~/.ask/config.json`. This is a config-only
boolean, off unless set, with no per-task override. New turns take the setting; a turn
that was interrupted continues the way it started. Claude Code and Codex are not affected.
[Sessions](sessions.md#code-mode) describes what a script can do, and
[the benchmark report](../bench/reports/2026-11-codemode.md) what it changed: fewer turns and
tokens on every model tried, and less thorough diff reviews on one.

The evaluator that runs the scripts is always confined, even with `"sandbox": false`. On Linux
it needs working bubblewrap, Landlock and the `ask.sandbox` helper; `ask doctor` checks it
when Code Mode is on.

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

## API keys

When it asks for a key, `ask settings` says where to make one and how it starts. These are the
curated API-key providers in the setup menu.

| Provider | Where | Starts with |
| --- | --- | --- |
| OpenCode Go, OpenCode | [opencode.ai/console](https://opencode.ai/console), Account › Personal API keys (a workspace with Go for `opencode-go`) | `oc_sk_` |
| OpenAI | [platform.openai.com/api-keys](https://platform.openai.com/api-keys) | `sk-` |
| Anthropic | [platform.claude.com/settings/keys](https://platform.claude.com/settings/keys) | `sk-ant-` |
| OpenRouter | [openrouter.ai/settings/keys](https://openrouter.ai/settings/keys) | `sk-or-` |
| DeepSeek | [platform.deepseek.com/api_keys](https://platform.deepseek.com/api_keys) | `sk-` |
| xAI | [console.x.ai](https://console.x.ai), API Keys | `xai-` |
| Mistral | [console.mistral.ai/api-keys](https://console.mistral.ai/api-keys) | |
| Groq | [console.groq.com/keys](https://console.groq.com/keys) | `gsk_` |
| Together AI | [api.together.ai/settings/api-keys](https://api.together.ai/settings/api-keys) | |
| Fireworks AI | [app.fireworks.ai/settings/users/api-keys](https://app.fireworks.ai/settings/users/api-keys) | `fw_` |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai), API Keys | `csk-` |
| Z.AI | [z.ai/manage-apikey/apikey-list](https://z.ai/manage-apikey/apikey-list) | |
| Moonshot AI | [platform.kimi.ai/console/api-keys](https://platform.kimi.ai/console/api-keys) | `sk-` |
| DeepInfra | [deepinfra.com/dash/api_keys](https://deepinfra.com/dash/api_keys) | |

The catalog contains more providers than this curated list. Catalog presence does not mean Ask
has verified that provider's key-auth flow. OpenCode's free models only work inside OpenCode, so
Ask doesn't offer them.

A provider may also have `"base_url"` to send its requests somewhere other than the catalog's
endpoint, such as a proxy.

## Keys from the environment

You can supply a provider’s key through a variable such as `OPENAI_API_KEY`,
`ANTHROPIC_API_KEY` or `OPENROUTER_API_KEY`. The [catalog](models.md#the-catalog)
lists the supported names. A saved key takes precedence over the variable.
Ask leaves other programs’ saved sign-ins alone.

## Environment

- `ASK_HOME` changes the directory where Ask stores settings, keys and sessions.
- `ASK_PARENT` identifies the [calling conversation](sessions.md#whose-sessions)
  when Ask can’t recognize it.
- `NO_COLOR` disables terminal emphasis. Set `CLICOLOR_FORCE` to a value other
  than `0` to force monochrome emphasis in prose.
- `TERM=dumb` disables styling and interactive prompts.

Tables in pipes stay tab-separated. JSON responses keep the same format with
or without terminal styling.
