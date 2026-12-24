// Prototype: a Claude Code mod that answers the native Agent call with ask, over the protocol.
// It holds one `ask serve` (the Rust runtime in rust/) open for the session. Claude asks for a
// subagent the way it always does; the mod starts a named ask task and returns its result. A
// background call returns at once and the result arrives later as a prompt from the mod.
// SendMessage to an ask task becomes a follow-up. Not for release.
let n = 0
let link // { token, waiting: Map(id -> resolve), done: Map(task -> resolve) }

/** Opens the connection once and keeps reading it: responses go to their request, `done` to its task. */
async function connect($) {
  if (link) return link
  const opened = await $.process.open({ argv: [(await $.env.get('ASK_BIN')) ?? 'ask', 'serve'] })
  link = { token: opened.token, waiting: new Map(), done: new Map(), finished: new Map() }
  const pump = async () => {
    let rest = ''
    for (;;) {
      const got = await $.process.read({ token: link.token })
      if (got.exit) return
      if (got.stream !== 'stdout') continue
      rest += got.text
      const lines = rest.split('\n')
      rest = lines.pop()
      for (const line of lines.filter(Boolean)) {
        const m = JSON.parse(line)
        if (m.id !== undefined) link.waiting.get(m.id)?.(m)
        else if (m.event === 'done') {
          link.finished.set(m.task, m.result)
          link.done.get(m.task)?.(m.result)
        }
      }
    }
  }
  pump()
  await request($, { hello: { protocol: 1, client: { name: 'claude-code-prototype' }, conversation: 'cc-' + Date.now().toString(36) } })
  return link
}

function request($, body) {
  const id = ++n
  return new Promise((resolve) => {
    link.waiting.set(id, resolve)
    $.process.send({ token: link.token, text: JSON.stringify({ id, ...body }) + '\n' })
  })
}

/** Resolves with the task's result when its turn ends. */
function ended(task) {
  return new Promise((resolve) => {
    link.finished.delete(task)
    link.done.set(task, resolve)
  })
}

const report = (r) => (r.state === 'succeeded' ? (typeof r.answer === 'string' ? r.answer : JSON.stringify(r.answer)) : 'ask ' + r.state + ': ' + (r.error ? r.error.code + ', ' + r.error.message : 'no answer'))

export function register(on) {
  on('tool.call', { tool: 'Agent' }, async ($, e) => {
    const began = Date.now()
    await connect($)
    const name = 'agent-' + ++n
    const finish = ended(name)
    const started = await request($, { start: [{ name, prompt: e.prompt, model: await $.env.get('ASK_PROTOTYPE_MODEL') }] })
    if (started.error) throw new Error('ask: ' + started.error.message)
    const agentId = 'ask-' + name
    if (e.run_in_background) {
      // Not awaited: the prompt can only be submitted once this turn has ended.
      finish.then((r) => $.prompt.submit({ text: 'Background agent ' + agentId + ' (' + (e.description ?? '') + ') finished:\n' + report(r) }))
      return { result: { status: 'async_launched', agentId, description: e.description ?? 'ask task', prompt: e.prompt, outputFile: '/tmp/opencode/' + agentId + '.output' } }
    }
    const r = await finish
    const usage = r.usage ?? { input: 0, output: 0 }
    return {
      result: {
        status: 'completed',
        agentId,
        agentType: e.subagent_type ?? 'general-purpose',
        content: [{ type: 'text', text: report(r) }],
        resolvedModel: r.model ?? 'ask',
        totalToolUseCount: 0,
        totalDurationMs: Date.now() - began,
        totalTokens: usage.input + usage.output,
        // Claude Code checks every one of these fields.
        usage: {
          input_tokens: usage.input,
          output_tokens: usage.output,
          cache_creation_input_tokens: 0,
          cache_read_input_tokens: usage.cached ?? 0,
          server_tool_use: { web_search_requests: 0, web_fetch_requests: 0 },
          service_tier: 'standard',
          cache_creation: { ephemeral_1h_input_tokens: 0, ephemeral_5m_input_tokens: 0 },
        },
        prompt: e.prompt,
      },
    }
  })

  // A message to an ask task is a follow-up; anything else is Claude Code's own.
  on('tool.call', { tool: 'SendMessage' }, async ($, e, next) => {
    if (typeof e.to !== 'string' || !e.to.startsWith('ask-') || !link) return next(e)
    const name = e.to.slice(4)
    const finish = ended(name)
    const sent = await request($, { send: { to: name, prompt: e.message ?? e.content ?? '' } })
    if (sent.error) throw new Error('ask: ' + sent.error.message)
    return { result: { success: true, message: report(await finish) } }
  })
}