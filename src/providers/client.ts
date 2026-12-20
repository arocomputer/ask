// Open one model connection. External harnesses run in Ask's session worker.
import { anthropic, chat, responses, type Key, type Provider, type Usage as Counts } from "@arocomputer/ai"
import { version } from "../base/version.ts"
import type { Model } from "./catalog.ts"
import { api } from "./chatgpt.ts"
import { local } from "./custom.ts"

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

/**
 * Where each provider's key may go. The model catalog is downloaded, so an address in it can't be
 * trusted with a key on its own.
 */
const origins: Record<string, string[]> = {
  anthropic: ["https://api.anthropic.com"],
  cerebras: ["https://api.cerebras.ai"],
  deepinfra: ["https://api.deepinfra.com"],
  deepseek: ["https://api.deepseek.com"],
  "fireworks-ai": ["https://api.fireworks.ai", "https://us.api.fireworks.ai"],
  groq: ["https://api.groq.com"],
  mistral: ["https://api.mistral.ai"],
  moonshotai: ["https://api.moonshot.ai"],
  openai: ["https://api.openai.com"],
  opencode: ["https://opencode.ai"],
  "opencode-go": ["https://opencode.ai"],
  openrouter: ["https://openrouter.ai"],
  togetherai: ["https://api.together.xyz"],
  xai: ["https://api.x.ai"],
  zai: ["https://api.z.ai"],
}

/** Refuse to send a key to an address that only the catalog vouches for. */
function trust(model: Model): void {
  const url = new URL(model.baseURL)
  const known = Object.hasOwn(origins, model.provider) ? origins[model.provider] : []
  if (known.includes(url.origin) || local(url)) return
  throw new Error(
    `ask won't send your ${model.provider} key to ${url.origin}, an address it knows only from the model catalog; ` +
      `if the provider's own documentation gives that address, set "base_url" for ${model.provider} in auth.json`,
  )
}

/**
 * Open a provider at `baseURL`, the address the user saved, or else at the catalog's. ChatGPT plan
 * credentials require the public Responses route and a tool namespace.
 */
export function connect(model: Model, key: Key, baseURL?: string): Provider {
  const plan = model.provider === "chatgpt"
  if (key && !plan && !baseURL && model.protocol !== "harness") trust(model)
  const endpoint = {
    baseURL: (baseURL ?? model.baseURL).replace(/\/+$/, ""),
    key,
    userAgent: `ask/${version}`,
  }
  if (plan && (endpoint.baseURL !== api() || model.protocol !== "responses"))
    throw new Error("Unexpected ChatGPT endpoint")
  switch (model.protocol) {
    case "responses":
      return responses(endpoint, plan || endpoint.baseURL === "https://api.openai.com/v1", plan ? "ask" : undefined)
    case "anthropic":
      return anthropic(endpoint)
    case "chat":
      return chat(endpoint)
    case "harness":
      throw new Error(`${model.provider}/ models run through a harness, not a provider client`)
  }
}
