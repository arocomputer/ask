// Prototype: ask as an OpenCode provider, over the protocol. A session whose model is
// `ask/default` hands each prompt to `ask serve` (the Rust runtime in rust/) as a named task and
// turns the events it pushes into the session's stream: a step ask ran becomes a tool call the
// provider already executed, text becomes the reply, `done` ends it with real token counts.
// Not for release. ASK_BIN names the binary and ASK_PROTOTYPE_MODEL the model a task runs on.
import { Model, Plugin, Provider } from "@opencode/plugin"

const PACKAGE = "aisdk:ask-prototype"
let count = 0

/** The last user message's text, which is the task. */
function task(prompt: any[]): string {
  const user = prompt.findLast((m) => m.role === "user")
  const parts = Array.isArray(user?.content) ? user.content : []
  return parts
    .filter((p: any) => p.type === "text")
    .map((p: any) => p.text)
    .join("\n")
}

function model(id: string, dir: string) {
  return {
    specificationVersion: "v3",
    provider: "ask",
    modelId: id,
    supportedUrls: {},
    async doGenerate(): Promise<never> {
      throw new Error("ask only streams")
    },
    async doStream(options: any) {
      const name = `oc-${Date.now().toString(36)}-${++count}`
      const child = Bun.spawn([process.env.ASK_BIN ?? "ask", "serve"], { stdin: "pipe", stdout: "pipe", cwd: dir })
      const say = (request: object) => {
        child.stdin.write(JSON.stringify(request) + "\n")
        child.stdin.flush()
      }
      const stream = new ReadableStream({
        async start(controller) {
          controller.enqueue({ type: "stream-start", warnings: [] })
          say({ id: 1, hello: { protocol: 1, client: { name: "opencode-prototype" }, conversation: name } })
          say({ id: 2, start: [{ name, prompt: task(options.prompt), model: process.env.ASK_PROTOTYPE_MODEL }] })
          let text = false
          let rest = ""
          const decoder = new TextDecoder()
          try {
            for await (const chunk of child.stdout) {
              rest += decoder.decode(chunk, { stream: true })
              const lines = rest.split("\n")
              rest = lines.pop() ?? ""
              for (const line of lines.filter(Boolean)) {
                const m = JSON.parse(line)
                if (m.error) throw new Error(`${m.error.message}${m.error.hint ? ` (${m.error.hint})` : ""}`)
                if (m.event === "step" && m.state === "started")
                  controller.enqueue({
                    type: "tool-call",
                    toolCallId: m.call,
                    toolName: m.tool,
                    input: JSON.stringify(m.input ?? {}),
                    providerExecuted: true,
                  })
                else if (m.event === "step")
                  controller.enqueue({
                    type: "tool-result",
                    toolCallId: m.call,
                    toolName: m.tool,
                    result: { output: m.output ?? "" },
                    isError: m.state === "failed",
                    providerExecuted: true,
                  })
                else if (m.event === "text") {
                  if (!text) controller.enqueue({ type: "text-start", id: name })
                  text = true
                  controller.enqueue({ type: "text-delta", id: name, delta: m.delta })
                } else if (m.event === "done") {
                  const r = m.result
                  if (r.state !== "succeeded") {
                    if (!text) controller.enqueue({ type: "text-start", id: name })
                    text = true
                    const why = r.error ? `${r.error.code}: ${r.error.message}` : "no answer"
                    controller.enqueue({ type: "text-delta", id: name, delta: `ask ${r.state} (${why})` })
                  }
                  if (text) controller.enqueue({ type: "text-end", id: name })
                  controller.enqueue({
                    type: "finish",
                    finishReason: { unified: r.state === "succeeded" ? "stop" : "error", raw: r.state },
                    usage: {
                      inputTokens: {
                        total: r.usage?.input,
                        noCache: (r.usage?.input ?? 0) - (r.usage?.cached ?? 0),
                        cacheRead: r.usage?.cached,
                      },
                      outputTokens: { total: r.usage?.output, reasoning: r.usage?.reasoning },
                    },
                  })
                  child.stdin.end()
                  return controller.close()
                }
              }
            }
            throw new Error("ask serve ended before the task did")
          } catch (error) {
            controller.error(error)
          }
        },
        cancel() {
          say({ stop: [name] })
          child.stdin.end()
        },
      })
      return { stream }
    },
  }
}

export default Plugin.define({
  id: "ask-prototype",
  async setup(ctx) {
    const providerID = Provider.ID.make("ask")
    await ctx.provider.transform((editor) => {
      editor.add({
        info: { ...Provider.Info.empty(providerID), name: "Ask", activation: "enabled", package: PACKAGE },
        models: [{ ...Model.Info.default(providerID, Model.ID.make("default")), name: "Ask" }],
      })
    })
    await ctx.aisdk.hook(
      "sdk",
      (event) => {
        if (event.package !== PACKAGE && event.package !== "ask-prototype") return
        event.sdk = { languageModel: (id: string) => model(id, ctx.location.directory) }
      },
      { providerID: "ask" },
    )
  },
})