// Prototype: ask as an OpenCode provider. A session whose model is `ask/default` hands each
// prompt to the installed `ask` command and streams back what its subagent does: every step as
// a tool call ask already ran, then the answer as text. Not for release; it polls `ask show`.
import { Model, Plugin, Provider } from "@opencode/plugin"

const PACKAGE = "aisdk:ask-prototype"

async function ask(request: object, dir: string): Promise<any> {
  const child = Bun.spawn(["ask"], { stdin: new Blob([JSON.stringify(request)]), stdout: "pipe", stderr: "pipe", cwd: dir })
  const text = await new Response(child.stdout).text()
  return JSON.parse(text)
}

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
      let stopped = false
      const stream = new ReadableStream({
        async start(controller) {
          const usage = { inputTokens: { total: undefined }, outputTokens: { total: undefined } }
          try {
            controller.enqueue({ type: "stream-start", warnings: [] })
            const started = await ask({ start: [{ prompt: task(options.prompt), dir }] }, dir)
            if (started.error) throw new Error(started.error.message)
            const session = started.tasks[0].id
            let shown = 0
            for (;;) {
              if (stopped) {
                await ask({ stop: [session] }, dir)
                return
              }
              const now = (await ask({ show: session }, dir)).tasks[0]
              const steps: string[] = now.steps ?? []
              for (; shown < steps.length; shown++) {
                const [name, ...rest] = steps[shown].split(" ")
                const toolCallId = `${session}-${shown}`
                controller.enqueue({
                  type: "tool-call",
                  toolCallId,
                  toolName: name,
                  input: JSON.stringify({ what: rest.join(" ") }),
                  providerExecuted: true,
                })
                controller.enqueue({
                  type: "tool-result",
                  toolCallId,
                  toolName: name,
                  result: { done: true },
                  providerExecuted: true,
                })
              }
              if (now.state !== "running" && now.state !== "retrying") {
                const text = now.answer ?? `ask ${now.state}: ${now.error?.message ?? "no answer"}`
                controller.enqueue({ type: "text-start", id: session })
                controller.enqueue({ type: "text-delta", id: session, delta: text })
                controller.enqueue({ type: "text-end", id: session })
                controller.enqueue({ type: "finish", finishReason: { unified: "stop", raw: now.state }, usage })
                return controller.close()
              }
              await Bun.sleep(700)
            }
          } catch (error) {
            controller.error(error)
          }
        },
        cancel() {
          stopped = true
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