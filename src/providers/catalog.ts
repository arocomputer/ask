// Ask's models.dev cache, custom harnesses and model eligibility. Aro AI resolves
// the wire protocol and model overrides and performs each HTTP turn.
import { mkdir, readFile, rename, stat, writeFile } from "node:fs/promises"
import { dirname } from "node:path"
import { anthropic, chat, find as resolve, parseCatalog, responses, source, type Catalog, type Model as APIModel } from "@arocomputer/ai"
import { version } from "../base/version.ts"
import type { Key, Protocol, Provider } from "./stream.ts"
import { api } from "./chatgpt.ts"

export { source, type Catalog }
export type Model = Omit<APIModel, "protocol"> & { protocol: Protocol }
type ModelEntry = Catalog[string]["models"][string]

/**
 * OpenCode's free-tier models, the ones priced at zero, work only inside OpenCode: other tools
 * get HTTP 403 even with a key (opencode.ai/v2/docs/console/harnesses).
 */
function freeOnlyInOpenCode(provider: string, m: ModelEntry): boolean {
  return (provider === "opencode" || provider === "opencode-go") && m.cost?.input === 0 && m.cost?.output === 0
}

/** The marker ask gives a harness's provider entry: a coding agent ask runs, not an HTTP API. */
export const harnessMarker = "ask-harness"

const day = 24 * 60 * 60 * 1000

/**
 * Loads the catalog from the cache at `path`, fetching a fresh copy when the cache is older
 * than `maxAge` (or `refresh` is set). Fails only when there is neither a cache nor a network.
 */
export async function load(path: string, opts: { maxAge?: number; refresh?: boolean; url?: string } = {}): Promise<Catalog> {
  const age = await stat(path).then((s) => Date.now() - s.mtimeMs, () => Infinity)
  if (!opts.refresh && age < (opts.maxAge ?? day)) {
    const cached = await read(path)
    if (cached) return cached
  }
  try {
    const res = await fetch(opts.url ?? source, { signal: AbortSignal.timeout(15_000) })
    if (!res.ok) throw new Error(`HTTP ${res.status}`)
    const text = await res.text()
    const catalog = parseCatalog(JSON.parse(text))
    await mkdir(dirname(path), { recursive: true })
    await writeFile(`${path}.tmp`, text)
    await rename(`${path}.tmp`, path)
    return catalog
  } catch (err) {
    const cached = await read(path)
    if (cached) return cached
    throw new Error(`cannot load the model catalog from ${opts.url ?? source}: ${(err as Error).message}`)
  }
}

async function read(path: string): Promise<Catalog | undefined> {
  try {
    return parseCatalog(JSON.parse(await readFile(path, "utf8")))
  } catch {
    return undefined
  }
}

/**
 * Finds a model named `provider/model`; the model id may itself contain slashes. Throws a
 * message that says what to do when the name is malformed, unknown or unusable.
 */
export function find(catalog: Catalog, name: string): Model {
  const slash = name.indexOf("/")
  if (slash <= 0 || slash === name.length - 1) {
    const hits = Object.values(catalog).filter((p) => p.models[name]).map((p) => `${p.id}/${name}`)
    throw new Error(`models are named provider/model${hits.length ? `; did you mean ${hits.slice(0, 3).join(" or ")}?` : ", like openai/gpt-5.5"}`)
  }
  const pid = name.slice(0, slash)
  const mid = name.slice(slash + 1)
  const p = Object.hasOwn(catalog, pid) ? catalog[pid] : undefined
  if (!p && (pid === "claude" || pid === "codex")) throw new Error(`${pid}/ models need ask's ${pid} harness; run ask install ${pid}`)
  if (!p) throw new Error(`no provider ${pid} in the catalog; ask models lists them`)
  if (p.npm === harnessMarker) {
    // A harness takes model names the catalog doesn't know yet; never one its CLI could take for a flag.
    if (!/^[A-Za-z0-9][\w.:@-]*$/.test(mid)) throw new Error(`${JSON.stringify(mid)} isn't a model name`)
    return { provider: pid, id: mid, name: p.models[mid]?.name ?? mid, protocol: "harness", baseURL: "", env: [], reasoning: true }
  }
  const m = Object.hasOwn(p.models, mid) ? p.models[mid] : undefined
  if (!m) throw new Error(`${pid} has no model ${mid}; ask models ${pid} lists its models`)
  if (m.tool_call === false) throw new Error(`${name} can't call tools, so it can't work as a subagent`)
  if (freeOnlyInOpenCode(pid, m)) throw new Error(`${name} is free only inside OpenCode, and answers 403 to other tools; choose a paid or Go model`)
  return resolve(catalog, name)
}

/** A provider ask can talk to, with how many of its models can work as subagents. */
export type ProviderInfo = { id: string; name: string; models: number; env: string[] }

/**
 * The models of one provider that ask can use, by name; ask's own providers keep their order,
 * which means something there (a harness's aliases first, ChatGPT's models as OpenAI lists them).
 */
export function usable(catalog: Catalog, provider: string): Model[] {
  const p = catalog[provider]
  if (!p) return []
  const out: Model[] = []
  for (const id of Object.keys(p.models)) {
    try {
      out.push(find(catalog, `${provider}/${id}`))
    } catch {}
  }
  const own = provider === "chatgpt" || p.npm === harnessMarker
  return own ? out : out.sort((a, b) => a.name.localeCompare(b.name))
}

/** Every provider with at least one usable model, by name. */
export function providers(catalog: Catalog): ProviderInfo[] {
  return Object.values(catalog)
    .map((p) => ({ id: p.id, name: p.name, models: usable(catalog, p.id).length, env: p.env ?? [] }))
    .filter((p) => p.models > 0)
    .sort((a, b) => a.name.localeCompare(b.name))
}

/** The usable model with the lowest input price, for a check that costs next to nothing. */
export function cheapest(catalog: Catalog, provider: string): Model | undefined {
  const price = (m: Model) => catalog[provider].models[m.id].cost?.input ?? Infinity
  return usable(catalog, provider).sort((a, b) => price(a) - price(b))[0]
}

/**
 * Opens a provider client for a model with a credential; `baseURL` overrides the catalog's.
 * ChatGPT's plan route wants function tools grouped in a namespace.
 */
export function connect(model: Model, key: Key, baseURL?: string): Provider {
  const plan = model.provider === "chatgpt"
  const endpoint = { baseURL: (baseURL ?? model.baseURL).replace(/\/+$/, ""), key, userAgent: `ask/${version}` }
  if (plan && (endpoint.baseURL !== api() || model.protocol !== "responses")) throw new Error("Unexpected ChatGPT endpoint")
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
