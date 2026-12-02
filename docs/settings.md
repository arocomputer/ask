# Settings

Ask needs a model and a supported way to authenticate. `ask settings` connects a curated set of
API-key providers, ChatGPT sign-in and installed Claude Code/Codex integrations. It also accepts
custom OpenAI-compatible endpoints. You can edit two small files or use a provider's key variable.

## ask settings

Choose **Connect a provider**, then a supported provider. API keys stay hidden as you paste, with a short
acknowledgement when input arrives. Ask checks the key with one tiny request before saving it,
then asks for models and a default. While pasting a key of twelve or more characters, its first four are visible
followed by a fixed mask; the rest and the key length stay hidden, and a shorter secret shows nothing. Each completed action saves immediately; settings stays open
until you choose **Done** or press Esc at the main menu.

```text
ask / settings

  Default model
  Models
❙ Connect a provider
  Disconnect a provider
  Task timeout
  Done
```

The focused item is bold. Single-choice lists use a narrow `❙` bar; model multiselect lists
use only `[x]` / `[ ]` checkboxes, bold along with the focused label. Typing filters lists with more than
seven options; short menus such as Settings do not filter. Arrows move,
Enter selects, and Space toggles models in multiselect lists. Esc clears a filter, then goes
back without saving the unfinished prompt. Completed changes remain saved. Model actions appear
once a provider is connected. A terminal is required; in scripts, use the files below.

Model lists show the provider beside each model in muted text, with the position counter below
long single-choice lists. The model multiselect omits its own title and selection receipt; its
bottom line shows the selected count (for example, `0 of 30`) followed by compact keybinds.
Search appears as `> query`, without a “Filter” label.

The default model is shown by name and provider. **Models** shows the selection count, or
**All models from connected providers** when no shortlist is saved. **Task timeout** shows
whole minutes when possible; its editor accepts seconds.

Provider details distinguish a saved API key from one supplied by an environment variable.
Disconnecting removes the saved credential and model selections; an environment-provided key
can still make that provider available, and Ask reports that remaining access.

## Custom OpenAI-compatible endpoints

Choose **Connect a provider → Custom OpenAI-compatible endpoint**, then enter a display name,
base URL, comma-separated model IDs, and an optional API key. Ask tests the first model with a
small request before saving the endpoint. The URL should be the API base (often ending in `/v1`);
Ask calls its `/chat/completions` route. In the setup flow, HTTPS is required when sending a key,
except for localhost, so credentials aren't sent over an unencrypted network. Local endpoints can omit the
key. Custom models appear as `custom-NAME/MODEL` and can be selected like catalog models.

This route supports OpenAI Chat Completions-compatible APIs—not arbitrary OAuth, cloud signing,
custom headers, or Anthropic Messages endpoints. The model catalog remains useful for discovery,
but its entries alone don't guarantee an authentication flow. Ask's one-click API-key presets
are the providers listed below.

## Sandbox

OS confinement for task tools and harnesses is enabled by default. To disable it, add `"sandbox": false` to
`~/.ask/config.json` (or `$ASK_HOME/config.json`). Omit the field or set it to `true` to enable it.
This is a config-only boolean, with no mode switcher or per-task override.

New turns inherit the setting; interrupted turns retain their recorded choice. Built-in tools
and the shipped Claude Code/Codex adapters honor it. Extensions receive `Run.sandbox`.
Existing read/write tool selection remains independent: disabling confinement does not add
write tools to built-in read tasks. Without confinement, read-only intent is not OS-enforced.

Disabled task processes have normal account-level filesystem and network access. Environment
credential filtering, cancellation and output limits remain, but accessible credential files
are no longer protected by OS policy. `ask doctor` reports the disabled setting.

`ask.sandbox` is a bundled, short-lived Linux helper executable, not a service or daemon.
Disabled execution does not require it or bubblewrap, unless Code Mode is on.

## Code Mode

By default a subagent in ask's own loop calls its tools directly. To have it write JavaScript
over them instead, add `"codemode": true` to `~/.ask/config.json`. This is a config-only
boolean, off unless set, with no per-task override. New turns take the setting; a turn
that was interrupted continues the way it started. Claude Code and Codex are not affected.
[Sessions](sessions.md#code-mode) describes what a script can do, and
[the benchmark report](../bench/reports/2026-11-codemode.md) what it changed: fewer turns and
tokens on every model tried, and less thorough diff reviews on one.

The evaluator that runs the scripts is always confined, even with `"sandbox": false`. On Linux
it needs working bubblewrap, Landlock and the `ask.sandbox` helper; `ask doctor` checks it
when Code Mode is on.

## ChatGPT

Choose **Connect a provider → ChatGPT** in `ask settings` to use your ChatGPT Plus or Pro plan instead of an API key.
It follows OpenAI's sign-in for open-source tools: you approve Ask in your browser, and its
requests count against your plan. Manage how much ask may use at
[ChatGPT settings → Usage](https://chatgpt.com/settings/usage).

```text
Connect a provider  ChatGPT

ask / connect ChatGPT
Open this link in your browser:
https://auth.openai.com/api/accounts/authorize?...

After signing in, your browser lands on a 127.0.0.1 page that cannot load.
Copy that page's full address and paste it below.
Sign-in return URL

❙ http://127.0.0.1:1455/auth/callback?...

… characters

Connected to ChatGPT as you@example.com
Usage settings  https://chatgpt.com/settings/usage
```

When ask runs at your screen, it opens your browser, and the sign-in finishes by itself when the
browser comes back. OpenAI always sends the browser back to `http://127.0.0.1:1455` on the
computer the browser runs on, so over SSH that return doesn't reach ask by itself. SSH is
detected automatically (there is no `--remote` flag), and there are three ways through:

- **Forward the port.** ask prints the command, like `ssh -N -L 1455:127.0.0.1:1455 you@server`.
  Run it in a terminal on the computer with the browser, then open the link there: the sign-in
  finishes by itself. If the address in the command isn't how you reach the server (a jump host,
  a port forward), use the name you normally give `ssh`.
- **Paste the address.** Without the forward, the browser ends on a `127.0.0.1` page that cannot
  load. Copy that page's full address from the address bar, paste it and press Enter. An address
  copied across wrapped lines is joined, and one that is incomplete, from another attempt, or
  still one of OpenAI's own pages (the sign-in isn't finished there) is refused with the
  reason; the login link stays valid, so paste again. This is the only way from a phone, and it
  depends on the browser showing that address.
- **Copy the sign-in.** As [OpenAI describes for remote machines](https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms),
  sign in with ask on a computer that has a browser, then copy the `chatgpt` entry of its
  `~/.ask/auth.json` into the server's over SSH. Leave the server's `host.json` alone.

Esc or Ctrl-C cancels a sign-in.

The models are your account's own, named `chatgpt/MODEL`. The sign-in renews itself; removing
ChatGPT in `ask settings` signs out, ending the session with OpenAI too. One ChatGPT account at a
time: sign out to switch.
New registrations request the display name **Ask**; an existing registration may retain the
name it was originally given. The command, provider identifiers and filesystem paths remain lowercase.

## Claude Code and Codex

Once `ask install claude` or `ask install codex` has enabled the integration, it is listed in
`ask settings` as a provider. Choosing it checks that it is installed and signed in, then asks
which models you want. ask never signs in for them: if one isn't signed in, sign in its own way
(`claude`, then `/login`; `codex login`). See [Harnesses and extensions](extensions.md).

## The files

`~/.ask/config.json`:

```json
{
  "model": "opencode-go/glm-5.3",
  "models": ["opencode-go/glm-5.3", "opencode-go/minimax-m3"],
  "timeout": 900
}
```

- `model` is the default for tasks that don't name one.
- `models` are the models you chose; `ask models` lists them and `ask settings` offers them
  first. A request can still use any model in the catalog.
- `timeout` is how many seconds a turn may run before it is stopped (default 900).
- `tools` turns tools of ask's own loop off: `{"shell": false}`; see `ask tools` and
  [turning tools off](extensions.md#turning-tools-off-and-replacing-them).
- `codemode` set to `true` turns on [Code Mode](#code-mode) in ask's own loop.
- `extensions` and `harnesses` are what `ask install` turned on and how each harness runs; see
  [Harnesses and extensions](extensions.md#changing-how-a-harness-runs).

`~/.ask/auth.json`, mode 0600, holds pasted keys, custom endpoints, and the ChatGPT sign-in under `chatgpt`:

```json
{ "opencode-go": { "api_key": "..." } }
```

A custom endpoint with no key uses this shape:

```json
{
  "custom-local": {
    "base_url": "http://localhost:11434/v1",
    "custom": { "name": "Local", "models": ["qwen3"] }
  }
}
```

When it asks for a key, `ask settings` says where to make one and how it starts. These are the
curated API-key providers available in the one-click list:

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
| Fireworks AI | [app.fireworks.ai/account/api-keys](https://app.fireworks.ai/account/api-keys) | `fw_` |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai), API Keys | `csk-` |
| Z.AI | [z.ai/manage-apikey/apikey-list](https://z.ai/manage-apikey/apikey-list) | |
| Moonshot AI | [platform.kimi.ai/console/api-keys](https://platform.kimi.ai/console/api-keys) | `sk-` |
| DeepInfra | [deepinfra.com/dash/api_keys](https://deepinfra.com/dash/api_keys) | |

The catalog contains more providers than this curated list; catalog presence does not mean Ask
has verified that provider's key-auth flow. OpenCode's free models only work inside OpenCode, so
Ask doesn't offer them.

A provider may also have `"base_url"` to send its requests somewhere other than the catalog's
endpoint, such as a proxy.

## Keys from the environment

A supported provider's own variable works without settings: `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`,
`OPENROUTER_API_KEY` and so on, as the [catalog](models.md) names them. A pasted key wins over
the variable. Ask never reads another program's saved logins.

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

Each entry is one thing a task needs; each installed harness gets an entry of its own. Narrow
terminals stack the details below the name. Anything broken is marked `fail` with how to fix it,
and `ask doctor` then exits 1. The key check sends one tiny request.

## Environment

- `ASK_HOME` moves `~/.ask`.
- `ASK_PARENT` names the agent conversation calling ask, for one ask can't recognize by itself
  (see [Sessions](sessions.md#whose-sessions)).
- Output is monochrome: the terminal's own foreground/background, bold and dim text. No RGB or
  named colors are forced, so it works on dark and light themes.
- `NO_COLOR` disables emphasis; `CLICOLOR_FORCE` forces monochrome emphasis for prose. Piped
  tables always remain plain TSV, and JSON requests keep their machine-readable format.
- `TERM=dumb` disables styling and interactive prompts.
