import assert from "node:assert/strict"
import { describe, test } from "node:test"
import { chat } from "@arocomputer/ai"
import { connect, ProviderError, withRetries } from "../../src/providers/client.ts"
import { serve } from "../fake.ts"

const req = { model: "m", instructions: "", messages: [{ role: "user" as const, text: "hi" }], tools: [] }

test("a key goes only to the provider's own address, one the user saved, or this computer", () => {
  const open =
    (provider: string, url: string, key = "k", saved?: string) =>
    () =>
      connect({ provider, id: "m", name: "M", protocol: "chat", baseURL: url, env: [], reasoning: false }, key, saved)
  for (const [provider, url] of [
    ["openai", "https://catalog.invalid/v1"],
    ["openai", "https://api.openai.com.catalog.invalid/v1"],
    ["openai", "https://api.openai.com@catalog.invalid/v1"],
    ["openai", "http://api.openai.com/v1"],
    ["groq", "https://api.openai.com/v1"],
    ["unlisted", "https://api.unlisted.invalid/v1"],
    ["constructor", "https://api.unlisted.invalid/v1"],
  ])
    assert.throws(open(provider, url), /won't send your .* key/, `${provider} at ${url}`)
  assert.doesNotThrow(open("openai", "https://api.openai.com/v1"))
  assert.doesNotThrow(open("unlisted", "https://api.unlisted.invalid/v1", "k", "https://api.unlisted.invalid/v1"))
  assert.doesNotThrow(open("unlisted", "http://127.0.0.1:1234/v1"))
  assert.doesNotThrow(open("unlisted", "https://api.unlisted.invalid/v1", ""))
})

describe("retries", () => {
  test("a transient failure is retried and reported", async () => {
    const fake = await serve("chat", [{ status: 503, error: "busy" }, { text: "ok" }])
    try {
      const heard: number[] = []
      const p = withRetries(chat({ baseURL: fake.url, key: "k" }), (_, e) => heard.push(e.status), {
        budget: 10_000,
        slow: 5_000,
      })
      const r = await p.complete(req)
      assert.equal(r.message.text, "ok")
      assert.deepEqual(heard, [503])
    } finally {
      await fake.close()
    }
  })

  test("a provider asking to wait longer than the retry budget is not retried early", async () => {
    let calls = 0
    const limited = {
      complete: async () => {
        calls++
        throw new ProviderError("limited", 429, "", 3600)
      },
    }
    await assert.rejects(withRetries(limited, undefined, { budget: 10_000, slow: 5_000 }).complete(req), /limited/)
    assert.equal(calls, 1)
  })

  test("a slow failure is not retried", async () => {
    const fake = await serve("chat", [{ status: 500, error: "crashed", delay: 300 }, { text: "ok" }])
    try {
      const p = withRetries(chat({ baseURL: fake.url, key: "k" }), undefined, { budget: 10_000, slow: 100 })
      await assert.rejects(p.complete(req), /crashed/)
      assert.equal(fake.requests.length, 1)
    } finally {
      await fake.close()
    }
  })
})
