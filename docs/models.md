# Models and providers

The part before the slash tells Ask how to reach a model. For example,
`claude/sonnet` runs your installed Claude Code. `anthropic/claude-sonnet-5-5`
uses Ask's own agent loop with your Anthropic API key. The account, tools and
permissions can differ even when the underlying model is the same.

## Choosing a model

Connect a provider in [settings](settings.md), then list your models.

```sh
ask models
ask models openai
```

The first command shows your shortlist, or all available models from connected
providers if you haven't made a shortlist. The second shows a provider's full list.
Use the complete `provider/model` name from the output.

Omit `model` to use your default. To choose a model for one task, include it in
the [request](requests.md#start). This example assumes you've connected OpenAI
and have access to the named model.

```json
{"start": [{"prompt": "Find the price lookup", "model": "openai/gpt-5.5"}]}
```

A [follow-up](sessions.md#asking-a-follow-up) keeps the last model unless you
supply a different one. Ask carries the conversation across providers.

## Harnesses

Use [Claude Code or Codex](agents.md) to run tasks through your installed agent.
`claude/MODEL` and `codex/MODEL` use the agent's own sign-in. The separate
[ChatGPT connection](providers.md#chatgpt) makes your account's models available
under `chatgpt/`.

## The catalog

Ask saves the [models.dev](https://models.dev) catalog in `~/.ask/cache/models.json`
for offline use. It checks for updates when it needs the catalog and the copy is
at least a day old. Run `ask models --refresh` to refresh it sooner. The catalog
describes endpoints and protocols. A provider can use different protocols for
different models. The catalog can't choose where your keys go: Ask checks each
address against [the ones it trusts](providers.md#where-keys-go).

Ask supports the OpenAI Responses API, Chat Completions and Anthropic Messages.
It filters out models that can't call tools or require another protocol.
A catalog listing doesn't guarantee that Ask can authenticate with a provider.
Check [API keys](providers.md#api-keys) for guided setup or connect a
[custom endpoint](providers.md#custom-openai-compatible-endpoints).

## Effort

`"effort"` asks a reasoning model to use `low`, `medium` or `high` effort. Ask maps it
to the Responses API's reasoning effort, Chat Completions' `reasoning_effort` or a
thinking budget for the Messages API. For installed agents, Ask sets Claude Code's
`--effort` or Codex's reasoning effort. Claude Code also accepts `xhigh` and `max`.

## Usage

Ask records input, output and cached input tokens for each turn. It requests
prompt caching where available because each step resends the conversation.
A turn has a timeout and a 100-step limit. Ask doesn't enforce a spending limit.

## Long conversations

Ask can [summarize earlier steps](sessions.md#long-conversations) when a session
approaches a model's context limit. If the conversation still won't fit, narrow
the task or continue with a model that has a larger context window.
