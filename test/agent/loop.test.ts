import assert from "node:assert/strict"
import { mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { describe, test } from "node:test"
import type { Model, Protocol } from "../../src/providers/catalog.ts"
import { interrupted, run, toolset, type Checkpoint } from "../../src/agent/loop.ts"
import { catalog } from "../../src/agent/code.ts"
import { connect, type Message, type Provider } from "../../src/providers/client.ts"
import { responses } from "@arocomputer/ai"
import { code, serve, use } from "../fake.ts"

function project(): string {
  const dir = mkdtempSync(join(tmpdir(), "ask-loop-"))
  writeFileSync(join(dir, "port.txt"), "service-alpha listens on 7341\n")
  return dir
}

function model(protocol: Protocol, url: string): Model {
  return { provider: "fake", id: "m", name: "M", protocol, baseURL: url, env: [], reasoning: false }
}

describe("loop", () => {
  for (const protocol of ["responses", "chat", "anthropic"] as const) {
    test(`${protocol}: a tool call's output reaches the model and the answer comes back`, async () => {
      const fake = await serve(protocol, [{ calls: [use("read", { path: "port.txt" })] }, { text: "It is 7341." }])
      try {
        const r = await run({
          provider: connect(model(protocol, fake.url), "k"),
          model: "m",
          dir: project(),
          prompt: "Which port?",
        })
        assert.equal(r.answer, "It is 7341.")
        assert.match(JSON.stringify(fake.requests[1]), /1\\tservice-alpha listens on 7341/)
        assert.deepEqual(r.usage, { input: 200, output: 20, cached: 0 })
      } finally {
        await fake.close()
      }
    })

    test(`${protocol}: in Code Mode execute alone is offered and only the script's return reaches the model`, async () => {
      const fake = await serve(protocol, [
        {
          calls: [
            code(`
        const { matches: [hit] } = await tools.grep({ pattern: "service-" + "alpha" });
        const text = await tools.read({ path: hit.path, line: hit.line });
        return { port: Number(text.match(/\\d+$/m)[0]) };
      `),
          ],
        },
        { text: "It is 7341." },
      ])
      try {
        const actions: string[] = []
        const r = await run({
          provider: connect(model(protocol, fake.url), "k"),
          model: "m",
          dir: project(),
          prompt: "Which port?",
          code: true,
          onAction: (action) => actions.push(`${action.label}: ${action.state}`),
        })
        assert.deepEqual(
          fake.requests[0].tools.map((t: any) => t.function?.name ?? t.name),
          ["execute"],
        )
        assert.equal(r.answer, "It is 7341.")
        assert.deepEqual(
          r.messages.find((m) => m.role === "tool"),
          { role: "tool", id: "call_1_0", name: "execute", output: '{"port":7341}' },
        )
        assert.doesNotMatch(JSON.stringify(fake.requests[1]), /service-alpha|read port.txt/)
        assert.deepEqual(actions, [
          "grep: started",
          "grep: finished",
          "read port.txt:1: started",
          "read port.txt:1: finished",
        ])
        assert.deepEqual(r.usage, { input: 200, output: 20, cached: 0 })
      } finally {
        await fake.close()
      }
    })
  }

  test("an extension's tool runs in the loop, and a read-only task gets only read-only ones", async () => {
    const tool = (name: string, readonly: boolean) => ({
      name,
      description: name,
      parameters: { type: "object", properties: {} },
      readonly,
      run: async () => `${name} ran`,
    })
    const fake = await serve("chat", [{ calls: [use("weather")] }, { text: "Sunny." }])
    try {
      const r = await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Weather?",
        extra: [tool("weather", true), tool("deploy", false)],
      })
      assert.equal(r.answer, "Sunny.")
      const offered = fake.requests[0].tools.map((t: any) => t.function.name)
      assert.ok(offered.includes("weather") && !offered.includes("deploy"))
      assert.match(JSON.stringify(fake.requests[1]), /weather ran/)
    } finally {
      await fake.close()
    }
  })

  test("search is offered, even read-only, only when there is an engine to search with", async () => {
    const fake = await serve("chat", [
      { calls: [use("search", { query: "bun release" })] },
      { text: "Done." },
      { text: "Done." },
    ])
    try {
      const engine = async (q: string) => [{ title: `found ${q}`, url: "https://example.com/", snippet: "" }]
      await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Look it up",
        search: engine,
      })
      assert.ok(fake.requests[0].tools.some((t: any) => t.function.name === "search"))
      assert.match(JSON.stringify(fake.requests[1]), /found bun release/)
      await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir: project(), prompt: "Again" })
      assert.ok(!fake.requests[2].tools.some((t: any) => t.function.name === "search"))
    } finally {
      await fake.close()
    }
  })

  test("large tool schemas stay out of the prompt and can be discovered on demand", () => {
    const extra = Array.from({ length: 50 }, (_, i) => ({
      name: `extension-${i}`,
      description: "marker".repeat(300),
      parameters: {},
      readonly: true,
      run: async () => "",
    }))
    const prompt = catalog(toolset({ extra }))
    assert.match(prompt, /tools\.read\(/)
    assert.match(prompt, /await discover/)
    assert.doesNotMatch(prompt, /extension-49/)
  })

  test("the review recipe is only shown when the task calls for a diff and git is available", () => {
    const prompt = "Review the uncommitted changes for bugs"
    assert.match(catalog(toolset({}), prompt), /For a simple diff review/)
    assert.doesNotMatch(catalog(toolset({}), "Total the daily data"), /For a simple diff review/)
    assert.doesNotMatch(catalog(toolset({ off: ["git"] }), prompt), /For a simple diff review/)
  })

  test("read-only calls sent together run together", { timeout: 10_000 }, async () => {
    let started = 0
    const both = Promise.withResolvers<void>()
    const gate = {
      name: "gate",
      description: "gate",
      parameters: {},
      readonly: true,
      run: async () => {
        if (++started === 2) both.resolve()
        await both.promise
        return "open"
      },
    }
    const fake = await serve("chat", [{ calls: [use("gate"), use("gate")] }, { text: "Done." }])
    const saved: number[] = []
    try {
      const r = await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Go",
        extra: [gate],
        onUpdate: (messages) => saved.push(messages.length),
      })
      assert.equal(r.answer, "Done.")
      // The request, both results in one save, then the answer.
      assert.deepEqual(saved, [2, 4, 5])
      assert.deepEqual(
        r.messages.filter((m) => m.role === "tool").map((m) => m.output),
        ["open", "open"],
      )
    } finally {
      await fake.close()
    }
  })

  test("an added tool replaces the built-in of its name, a read-only task only takes read-only ones, and off leaves tools out", () => {
    const tool = (name: string, readonly: boolean) => ({
      name,
      description: "mine",
      parameters: {},
      readonly,
      run: async () => "mine",
    })
    const write = toolset({
      write: true,
      search: async () => [],
      extra: [tool("search", true), tool("shell", false)],
      off: ["edit"],
    })
    assert.equal(write.find((t) => t.name === "search")?.description, "mine")
    assert.equal(write.find((t) => t.name === "shell")?.description, "mine")
    assert.ok(!write.some((t) => t.name === "edit"))
    const read = toolset({ write: false, extra: [tool("read", false)] })
    assert.notEqual(read.find((t) => t.name === "read")?.description, "mine")
  })

  test("a conversation started on one protocol continues on another", async () => {
    const dir = project()
    const first = await serve("chat", [{ calls: [use("read", { path: "port.txt" })] }, { text: "7341" }])
    const second = await serve("anthropic", [{ text: "Still 7341." }])
    try {
      const a = await run({ provider: connect(model("chat", first.url), "k"), model: "m", dir, prompt: "Which port?" })
      const b = await run({
        provider: connect(model("anthropic", second.url), "k"),
        model: "m",
        dir,
        prompt: "Sure?",
        messages: a.messages,
      })
      assert.equal(b.answer, "Still 7341.")
      const sent = second.requests[0].messages
      assert.deepEqual(
        sent.map((m: any) => m.role),
        ["user", "assistant", "user", "assistant", "user"],
      )
      assert.equal(sent[2].content[0].type, "tool_result")
    } finally {
      await first.close()
      await second.close()
    }
  })

  for (const protocol of ["responses", "chat", "anthropic"] as const)
    test(`${protocol}: overflow is summarized without changing the transcript or latest tool exchange`, async () => {
      const dir = project()
      writeFileSync(join(dir, "big.txt"), "x".repeat(5000))
      const fake = await serve(protocol, [
        { calls: [use("read", { path: "big.txt" })] },
        { text: "", calls: [use("list")] },
        { status: 400, error: "This model's maximum context length is 1000 tokens" },
        { text: "Goal: Go. The file contained x's." },
        { text: "done" },
      ])
      try {
        const r = await run({ provider: connect(model(protocol, fake.url), "k"), model: "m", dir, prompt: "Go" })
        assert.equal(r.answer, "done")
        assert.match(JSON.stringify(fake.requests[3]), /xxxxx/)
        assert.match(JSON.stringify(fake.requests[4]), /conversation-checkpoint/)
        assert.match(JSON.stringify(fake.requests[4]), /Goal: Go/)
        assert.match(JSON.stringify(fake.requests[4]), /list/)
        assert.doesNotMatch(JSON.stringify(fake.requests[4]), /xxxxx/)
        assert.match(JSON.stringify(r.messages), /xxxxx/)
        assert.doesNotMatch(JSON.stringify(r.messages), /output elided/)
        assert.equal(r.usage.input, 400)
      } finally {
        await fake.close()
      }
    })

  test("a checkpoint request that overflows retries without long older tool outputs", async () => {
    const dir = project()
    writeFileSync(join(dir, "big.txt"), "x".repeat(5000))
    const overflow = { status: 400, error: "This model's maximum context length is 1000 tokens" }
    const fake = await serve("chat", [
      { calls: [use("read", { path: "big.txt" })] },
      { calls: [use("list")] },
      overflow,
      overflow,
      overflow,
      { text: "Goal: Go; reread big.txt if needed." },
      { text: "done" },
    ])
    try {
      const r = await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir, prompt: "Go" })
      assert.equal(r.answer, "done")
      assert.match(JSON.stringify(fake.requests[4]), /output elided/)
      assert.match(JSON.stringify(fake.requests[4]), /xxxxx/)
      assert.doesNotMatch(JSON.stringify(fake.requests[5]), /xxxxx/)
      assert.match(JSON.stringify(r.messages), /xxxxx/)
    } finally {
      await fake.close()
    }
  })

  test("a failed compaction leaves the original conversation recoverable", async () => {
    const dir = project()
    writeFileSync(join(dir, "big.txt"), "x".repeat(5000))
    const fake = await serve("chat", [
      { calls: [use("read", { path: "big.txt" })] },
      { calls: [use("list")] },
      { status: 400, error: "This model's maximum context length is 1000 tokens" },
      { text: "" },
    ])
    try {
      const r = await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir, prompt: "Go" })
      assert.match(r.error?.message ?? "", /compaction failed/)
      assert.match(JSON.stringify(r.messages), /xxxxx/)
    } finally {
      await fake.close()
    }
  })

  test("a checkpoint is reused on a later turn only when its transcript prefix matches", async () => {
    const dir = project()
    writeFileSync(join(dir, "big.txt"), "x".repeat(5000))
    const fake = await serve("chat", [
      { calls: [use("read", { path: "big.txt" })] },
      { calls: [use("list")] },
      { status: 400, error: "This model's maximum context length is 1000 tokens" },
      { text: "Goal: Go." },
      { text: "done" },
      { text: "continued" },
      { text: "again" },
    ])
    try {
      let saved: Checkpoint | undefined
      const provider = connect(model("chat", fake.url), "k")
      const first = await run({
        provider,
        model: "m",
        dir,
        prompt: "Go",
        onCheckpoint: (c) => {
          saved = c
        },
      })
      assert.ok(saved)
      await run({ provider, model: "m", dir, messages: first.messages, prompt: "Continue", checkpoint: saved })
      assert.match(JSON.stringify(fake.requests[5]), /conversation-checkpoint/)
      assert.doesNotMatch(JSON.stringify(fake.requests[5]), /xxxxx/)
      const changed: Message[] = [{ role: "user", text: "Different task" }, ...first.messages.slice(1)]
      await run({ provider, model: "m", dir, messages: changed, prompt: "Continue", checkpoint: saved })
      assert.doesNotMatch(JSON.stringify(fake.requests[6]), /conversation-checkpoint/)
      assert.match(JSON.stringify(fake.requests[6]), /xxxxx/)
    } finally {
      await fake.close()
    }
  })

  test("a known context limit triggers compaction before an overflow", async () => {
    const fake = await serve("chat", [{ text: "Goal: investigate." }, { text: "done" }])
    const messages: Message[] = [
      { role: "user", text: "investigate " + "x".repeat(5000) },
      { role: "assistant", text: "working", calls: [] },
      { role: "user", text: "continue" },
      { role: "assistant", text: "checking", calls: [] },
    ]
    try {
      const r = await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        messages,
        contextLimit: 1000,
      })
      assert.equal(r.answer, "done")
      assert.match(JSON.stringify(fake.requests[0]), /concise handoff/)
      assert.match(JSON.stringify(fake.requests[1]), /conversation-checkpoint/)
    } finally {
      await fake.close()
    }
  })

  test("a resumed turn adds new usage to the usage already recorded", async () => {
    const fake = await serve("chat", [{ text: "done" }])
    try {
      const r = await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Go",
        initialUsage: { input: 300, output: 20, cached: 10 },
      })
      assert.deepEqual(r.usage, { input: 400, output: 30, cached: 10 })
    } finally {
      await fake.close()
    }
  })

  test("failed proactive compaction still attempts the original request", async () => {
    const fake = await serve("chat", [{ text: "x".repeat(8000) }, { text: "done" }])
    const messages: Message[] = [
      { role: "user", text: "x".repeat(5000) },
      { role: "assistant", text: "working", calls: [] },
      { role: "user", text: "continue" },
      { role: "assistant", text: "checking", calls: [] },
    ]
    try {
      const r = await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        messages,
        contextLimit: 1000,
      })
      assert.equal(r.answer, "done")
      assert.doesNotMatch(JSON.stringify(fake.requests[1]), /conversation-checkpoint/)
    } finally {
      await fake.close()
    }
  })

  test("a failed early compaction isn't paid for again on every step", async () => {
    let summaries = 0
    let steps = 0
    const provider: Provider = {
      async complete(request) {
        if (!request.tools.length) {
          summaries++
          throw new Error("summary failed")
        }
        const done = ++steps > 5
        return {
          message: {
            role: "assistant",
            text: done ? "done" : "",
            calls: done ? [] : [{ id: `c${steps}`, name: "missing", arguments: "{}" }],
          },
          usage: { input: 900, output: 1, cached: 0 },
        }
      },
    }
    const r = await run({ provider, model: "m", dir: project(), prompt: "Go", instructions: "s", contextLimit: 1000 })
    assert.equal(r.answer, "done")
    assert.equal(summaries, 1)
  })

  test("an older result with the same id does not hide an interrupted call", () => {
    const call = { id: "reused", name: "shell", arguments: "{}" }
    const messages: Message[] = [
      { role: "assistant", text: "", calls: [call] },
      { role: "tool", id: "reused", name: "shell", output: "old result" },
      { role: "user", text: "next" },
      { role: "assistant", text: "", calls: [call] },
    ]
    assert.match(JSON.stringify(interrupted(messages).at(-1)), /interrupted before it finished/)
  })

  test("a read-only task is offered no way to write or run commands", async () => {
    const fake = await serve("chat", [{ text: "ok" }])
    try {
      await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir: project(), prompt: "Look" })
      assert.deepEqual(
        fake.requests[0].tools.map((t: any) => t.function.name),
        ["read", "list", "grep", "git", "fetch"],
      )
      assert.doesNotMatch(fake.requests[0].messages[0].content, /# Code Mode/)
    } finally {
      await fake.close()
    }
  })

  test("in Code Mode a read-only task's catalog and scripts have no way to write or run commands", async () => {
    const fake = await serve("chat", [
      { calls: [code('return ["write", "edit", "shell", "read"].map((name) => name in tools);')] },
      { text: "ok" },
    ])
    try {
      await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Look",
        code: true,
      })
      const prompt = fake.requests[0].messages[0].content
      assert.doesNotMatch(prompt, /tools\.(write|edit|shell)\(/)
      assert.equal(fake.requests[1].messages.at(-1).content, "[false,false,false,true]")
    } finally {
      await fake.close()
    }
  })

  test("the project's instructions reach the model", async () => {
    const dir = project()
    writeFileSync(join(dir, "AGENTS.md"), "Indent with tabs.\n")
    const fake = await serve("chat", [{ text: "ok" }])
    try {
      await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir, prompt: "Look" })
      assert.match(fake.requests[0].messages[0].content, /# Project instructions\n\nIndent with tabs\./)
    } finally {
      await fake.close()
    }
  })

  test("requests store nothing upstream, and sealed reasoning replays on the next step", async () => {
    const fake = await serve("responses", [
      { reasoning: { encrypted: "sealed" }, calls: [use("list")] },
      { text: "done" },
    ])
    try {
      await run({
        provider: responses({ baseURL: fake.url, key: "k" }, true),
        model: "m",
        dir: project(),
        prompt: "Look",
      })
      assert.equal(fake.requests[0].store, false)
      assert.deepEqual(fake.requests[0].include, ["reasoning.encrypted_content"])
      assert.ok(fake.requests[1].input.some((i: any) => i.type === "reasoning" && i.encrypted_content === "sealed"))
    } finally {
      await fake.close()
    }
  })

  test("a gateway's unsealed reasoning is not sent back", async () => {
    const fake = await serve("responses", [{ reasoning: {}, calls: [use("list")] }, { text: "done" }])
    try {
      await run({ provider: connect(model("responses", fake.url), "k"), model: "m", dir: project(), prompt: "Look" })
      assert.equal(fake.requests[0].include, undefined)
      assert.ok(!fake.requests[1].input.some((i: any) => i.type === "reasoning"))
    } finally {
      await fake.close()
    }
  })

  test("providers hear who is calling and which conversation it is", async () => {
    const fake = await serve("anthropic", [{ text: "ok" }])
    try {
      await run({
        provider: connect(model("anthropic", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Look",
        session: "k3f9a2",
      })
      assert.match(String(fake.headers[0]["user-agent"]), /^ask\//)
      assert.equal(fake.headers[0]["x-opencode-session"], "k3f9a2")
    } finally {
      await fake.close()
    }
  })

  test("a schema reaches the provider as the answer's format", async () => {
    const schema = { type: "object", properties: { port: { type: "integer" } } }
    const fake = await serve("chat", [{ text: '{"port": 7341}' }])
    try {
      await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Port?",
        schema,
      })
      assert.deepEqual(fake.requests[0].response_format, {
        type: "json_schema",
        json_schema: { name: "answer", schema },
      })
    } finally {
      await fake.close()
    }
  })

  test("a call to a missing tool, or with arguments that aren't JSON, goes back to the model as an error", async () => {
    const fake = await serve("chat", [{ calls: [use("delete_everything")] }, { text: "ok" }])
    try {
      const r = await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir: project(), prompt: "Go" })
      assert.equal(r.answer, "ok")
      assert.match(
        fake.requests[1].messages.at(-1).content,
        /^error: no tool named delete_everything; the tools are read, list, grep, git, fetch$/,
      )
    } finally {
      await fake.close()
    }
    const bad = await run({
      provider: {
        complete: async () => ({
          message: { role: "assistant", text: "", calls: [{ id: "c", name: "read", arguments: "{not json" }] },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
      maxSteps: 1,
    })
    assert.equal((bad.messages.at(-1) as { output: string }).output, "error: arguments must be a JSON object")
    assert.equal(
      (bad.messages.at(-2) as { calls: { arguments: string }[] }).calls[0].arguments,
      '{"malformed":"{not json"}',
    )
  })

  test("a wrong argument is an error that shows the signature, and digits in a string still count", async () => {
    const r = await run({
      provider: {
        complete: async () => ({
          message: {
            role: "assistant",
            text: "",
            calls: [
              { id: "a", name: "read", arguments: '{"path":"port.txt","offset":3}' },
              { id: "b", name: "read", arguments: '{"path":"port.txt","line":"1"}' },
            ],
          },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
      maxSteps: 1,
    })
    assert.deepEqual(
      r.messages.slice(-2).map((m) => (m as { output: string }).output),
      [
        'error: unknown argument "offset"; read takes {path: string, line?: integer}',
        "1\tservice-alpha listens on 7341\n",
      ],
    )
  })

  test("in Code Mode a direct call is refused with the script that makes it, and malformed execute fails", async () => {
    const fake = await serve("chat", [{ calls: [use("read", { path: "port.txt" })] }, { text: "ok" }])
    try {
      const r = await run({
        provider: connect(model("chat", fake.url), "k"),
        model: "m",
        dir: project(),
        prompt: "Go",
        code: true,
      })
      assert.equal(r.answer, "ok")
      assert.equal(
        fake.requests[1].messages.at(-1).content,
        'error: read is not callable directly. Call execute with this code instead: return await tools["read"]({"path":"port.txt"})',
      )
    } finally {
      await fake.close()
    }
    const bad = await run({
      provider: {
        complete: async () => ({
          message: { role: "assistant", text: "", calls: [{ id: "c", name: "execute", arguments: "{not json" }] },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
      maxSteps: 1,
      code: true,
    })
    assert.equal(
      (bad.messages.at(-1) as { output: string }).output,
      'error: execute takes one JSON object, {"code": "..."}, with the script as a string',
    )
  })

  test("a call with no name or a name no provider would issue is kept under one it will accept", async () => {
    const r = await run({
      provider: {
        complete: async () => ({
          message: {
            role: "assistant",
            text: "",
            calls: [
              { id: "a", name: "", arguments: "{}" },
              { id: "b", name: 'tools.list({path: ""})</arg_value>', arguments: "" },
            ],
          },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
      maxSteps: 1,
    })
    assert.deepEqual(
      (r.messages.at(-3) as { calls: { name: string }[] }).calls.map((c) => c.name),
      ["unknown", "tools_list__path________arg_value_"],
    )
    assert.match(
      (r.messages.at(-1) as { output: string }).output,
      /^error: no tool named tools\.list\(\{path: ""\}\)<\/arg_value>; the tools are read, /,
    )
  })

  test("arguments cut off, markup and all, still run and are kept as valid JSON", async () => {
    const direct = await run({
      provider: {
        complete: async () => ({
          message: {
            role: "assistant",
            text: "",
            calls: [{ id: "c", name: "read", arguments: '{"path": "port.txt"</tool_call>' }],
          },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
      maxSteps: 1,
    })
    assert.equal((direct.messages.at(-1) as { output: string }).output, "1\tservice-alpha listens on 7341\n")
    assert.equal(
      (direct.messages.at(-2) as { calls: { arguments: string }[] }).calls[0].arguments,
      '{"path":"port.txt"}',
    )
    const script = await run({
      provider: {
        complete: async () => ({
          message: {
            role: "assistant",
            text: "",
            calls: [{ id: "c", name: "execute", arguments: '{"code": "return 1 + 1;\\n</function></tool_call>' }],
          },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
      maxSteps: 1,
      code: true,
    })
    assert.equal((script.messages.at(-1) as { output: string }).output, "2")
    assert.equal(
      (script.messages.at(-2) as { calls: { arguments: string }[] }).calls[0].arguments,
      '{"code":"return 1 + 1;\\n"}',
    )
  })

  test("a model that repeats a read is told so, and one that keeps on is stopped", async () => {
    let requests = 0
    const r = await run({
      provider: {
        complete: async () => ({
          message: {
            role: "assistant",
            text: "",
            calls: [{ id: `c${++requests}`, name: "read", arguments: '{"path":"port.txt"}' }],
          },
          usage: { input: 0, output: 0, cached: 0 },
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Go",
    })
    const outputs = r.messages.filter((m) => m.role === "tool").map((m) => m.output)
    assert.equal(outputs[0], "1\tservice-alpha listens on 7341\n")
    assert.match(outputs[1], /^\(the same call as in the last step, with the same result/)
    assert.deepEqual(
      [requests, r.steps, r.error?.message],
      [6, 6, "made the same call 6 times in a row and got nowhere"],
    )
  })

  test("a reply cut off at the output limit is a failure, not an answer", async () => {
    const r = await run({
      provider: {
        complete: async () => ({
          message: { role: "assistant", text: "The port is 73", calls: [] },
          usage: { input: 0, output: 0, cached: 0 },
          incomplete: "max_output_tokens",
        }),
      },
      model: "m",
      dir: project(),
      prompt: "Port?",
    })
    assert.equal(r.answer, undefined)
    assert.equal(r.error!.message, "the model stopped early (max_output_tokens)")
  })

  test("a call cut off by a stopped worker reaches the resumed model as interrupted", () => {
    const out = interrupted([
      { role: "user", text: "Deploy" },
      {
        role: "assistant",
        text: "",
        calls: [
          { id: "c1", name: "execute", arguments: "{\"code\":\"await tools.write({path:'notes',content:'hello'})\"}" },
        ],
      },
    ])
    assert.equal(out.length, 3)
    assert.match(
      (out[2] as { output: string }).output,
      /^error: this call was interrupted.*check whether it took effect/,
    )
  })

  test("a failure says what to do next", async () => {
    const fake = await serve("chat", [{ status: 401, error: "Invalid credential" }])
    try {
      const r = await run({ provider: connect(model("chat", fake.url), "k"), model: "m", dir: project(), prompt: "Go" })
      assert.equal(r.answer, undefined)
      assert.match(r.error!.message, /rejected the credential: Invalid credential/)
      assert.match(r.error!.hint!, /ask doctor/)
    } finally {
      await fake.close()
    }
  })
})

test("duplicate IDs reject the entire streamed batch before parallel tools start", async () => {
  let ran = false
  const item = { type: "function_call", call_id: "same", name: "probe", arguments: "{}" }
  const events = [
    { type: "response.output_item.done", item },
    { type: "response.output_item.done", item },
    { type: "response.completed", response: { status: "completed" } },
  ]
  const provider = responses({
    baseURL: "https://example.invalid/v1",
    key: "",
    fetch: async () => new Response(events.map((e) => "data: " + JSON.stringify(e) + "\n\n").join("")),
  })
  const r = await run({
    provider,
    model: "m",
    dir: project(),
    prompt: "probe",
    maxSteps: 1,
    extra: [
      {
        name: "probe",
        description: "Probe",
        parameters: {},
        readonly: true,
        run: async () => {
          ran = true
          return "ok"
        },
      },
    ],
  })
  assert.match(r.error!.message, /duplicate tool call ID/)
  assert.equal(ran, false)
})

test("a refusal with missing usage is distinct from running out of output tokens", async () => {
  const r = await run({
    model: "m",
    dir: project(),
    prompt: "hello",
    provider: {
      complete: async () => ({
        message: { role: "assistant", text: "", calls: [] },
        outcome: "refused",
        incomplete: "refusal",
        usageKnown: false,
        usage: { input: 0, output: 0, cached: 0 },
      }),
    },
  })
  assert.match(r.error!.message, /declined/)
  assert.equal(r.usage.partial, true)
})

test("stopping from a transcript update prevents parallel read-only dispatch", async () => {
  const controller = new AbortController()
  let ran = false
  const r = await run({
    model: "m",
    dir: project(),
    prompt: "probe",
    signal: controller.signal,
    onUpdate: () => controller.abort(),
    extra: [
      {
        name: "probe",
        description: "Probe",
        parameters: {},
        readonly: true,
        run: async () => {
          ran = true
          return "ok"
        },
      },
    ],
    provider: {
      complete: async () => ({
        message: { role: "assistant", text: "", calls: [{ id: "a", name: "probe", arguments: "{}" }] },
        usage: { input: 1, output: 2, cached: 0 },
      }),
    },
  })
  assert.equal(r.error?.message, "stopped")
  assert.equal(ran, false)
})
