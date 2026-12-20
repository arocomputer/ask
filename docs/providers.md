# Connect a provider

Run `ask settings` and choose **Connect a provider**. Pick an API provider,
[ChatGPT](#chatgpt), an [installed agent](#claude-code-and-codex) or a
[custom endpoint](#custom-openai-compatible-endpoints). This page covers each one
and where Ask sends your keys. [Settings](settings.md) covers the rest of the menu.

## ChatGPT

Choose **Connect a provider**, then **ChatGPT**. Approve Ask in your browser.
On the same machine, sign-in finishes when the browser returns to Ask. Your
account's models appear as `chatgpt/MODEL`. Requests count toward your Plus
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
- **Transfer the sign-in.** Follow [OpenAI's guidance for remote machines](https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms).
  After a local sign-in, transfer only the `chatgpt` entry of `~/.ask/auth.json`
  over SSH. Leave the server's `host.json` in place.

Esc or Ctrl-C cancels sign-in. Ask renews the session automatically. Disconnect
ChatGPT in settings to end the session with OpenAI before switching accounts.

## Claude Code and Codex

[Enable the agent](agents.md#running-a-task-with-an-installed-agent) with
`ask install claude` or `ask install codex`. Select it in settings. Ask checks
the installation and sign-in, then asks which models to use.

## Custom OpenAI-compatible endpoints

Choose **Connect a provider**, then **Custom OpenAI-compatible endpoint**. Enter a display
name, base URL, comma-separated model IDs and an optional API key. Ask tests the first model
with a small request before saving the endpoint.

Use the API base URL, which often ends in `/v1`. Ask calls its `/chat/completions` route.
To protect credentials in transit, setup requires HTTPS when you supply a key, except for
localhost. Local endpoints can omit the key. Select custom models like catalog models.
Their names take the form `custom-NAME/MODEL`.

The endpoint must support OpenAI Chat Completions. Ask doesn't support arbitrary OAuth,
cloud signing, custom headers or Anthropic Messages through this route. You can find other
providers in the model catalog. Ask offers API key presets for the providers listed below.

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

The catalog lists more providers. A listing doesn't mean Ask has verified how to sign in
with that provider's API key. OpenCode's free models only work inside OpenCode, so Ask
doesn't offer them.

## Where keys go

Ask sends a key only to an address it has reason to trust:

- the API address built into Ask for each provider in the table above
- the `base_url` you set for that provider in `auth.json`
- a server on your own computer

Any other address comes from the downloaded catalog, so Ask refuses to send the key there.
To use another provider from the catalog, copy its API address from the provider's own
documentation into `auth.json`. The key can stay in its environment variable.

```json
{ "nvidia": { "base_url": "https://integrate.api.nvidia.com/v1" } }
```

You can also set `base_url` to send a provider's requests through a proxy.

## Keys from the environment

You can supply a provider's key through a variable such as `OPENAI_API_KEY`,
`ANTHROPIC_API_KEY` or `OPENROUTER_API_KEY`. The [catalog](models.md#the-catalog)
lists the supported names. A saved key takes precedence over the variable.
Ask leaves other programs' saved sign-ins alone.
