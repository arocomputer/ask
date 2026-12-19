// Open one model connection. External harnesses run in Ask's session worker.
import { anthropic, chat, responses, type Key, type Provider, type Usage as Counts } from "@arocomputer/ai"
import { version } from "../base/version.ts"
import type { Model } from "./catalog.ts"
import { api } from "./chatgpt.ts"

export {
  overflowed,
  ProviderError,
  withRetries,
  type Key,
  type Message,
  type Provider,
  type ToolSpec,
} from "@arocomputer/ai"

/** A turn total is partial if any contributing provider omitted token counts. */
export type Usage = Counts & { partial?: true }

/** ChatGPT plan credentials require the public Responses route and a tool namespace. */
export function connect(model: Model, key: Key, baseURL?: string): Provider {
  const plan = model.provider === "chatgpt"
  const endpoint = {
    baseURL: (baseURL ?? model.baseURL).replace(/\/+$/, ""),
    key,
    userAgent: `ask/${version}`,
  }
  if (plan && (endpoint.baseURL !== api() || model.protocol !== "responses"))
    throw new Error("Unexpected ChatGPT endpoint")
  switch (model.protocol) {
    case "responses":
      return responses(
        endpoint,
        plan || endpoint.baseURL === "https://api.openai.com/v1",
        plan ? "ask" : undefined,
      )
    case "anthropic":
      return anthropic(endpoint)
    case "chat":
      return chat(endpoint)
    case "harness":
      throw new Error(`${model.provider}/ models run through a harness, not a provider client`)
  }
}
