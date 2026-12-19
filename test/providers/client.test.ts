import assert from "node:assert/strict"
import { describe, test } from "node:test"
import { chat } from "@arocomputer/ai"
import { ProviderError, withRetries } from "../../src/providers/client.ts"
import { serve } from "../fake.ts"

const req = { model: "m", instructions: "", messages: [{ role: "user" as const, text: "hi" }], tools: [] }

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
