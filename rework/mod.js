// Prototype: a Claude Code mod that answers the native Agent call with ask's output, so the
// subagent Claude asked for runs on ask instead. A foreground call waits for the answer; a
// background call returns at once and the answer arrives later as a prompt from the mod.
// Not for release: it polls, and it runs `ask` once per request.
let n = 0

async function ask($, request) {
  const file = '/tmp/opencode/mod-request-' + ++n + '.json'
  await $.fs.write(file, JSON.stringify(request))
  const out = await $.process.run(['sh', '-c', 'ask < ' + file])
  return JSON.parse(out.stdout)
}

const running = (task) => task && (task.state === 'running' || task.state === 'retrying')
const report = (task, reply) =>
  task
    ? (task.answer ?? 'ask ' + task.state + ': ' + (task.error ? task.error.message : 'no answer'))
    : 'ask failed: ' + JSON.stringify(reply.error)

/** Collects until the task ends. Each run of ask stays inside the 30 seconds a mod gives a process. */
async function finish($, task) {
  let reply
  while (running(task)) {
    reply = await ask($, { collect: [task.id], wait: 20 })
    task = reply.tasks ? reply.tasks[0] : undefined
  }
  return report(task, reply)
}

export function register(on) {
  on('tool.call', { tool: 'Agent' }, async ($, e) => {
    const began = Date.now()
    const reply = await ask($, { start: [{ prompt: e.prompt }], wait: e.run_in_background ? 0 : 20 })
    const task = reply.tasks ? reply.tasks[0] : undefined
    const agentId = 'ask-' + (task ? task.id : 'none')
    if (e.run_in_background && task) {
      // Not awaited: the prompt can only be submitted once this turn has ended.
      finish($, task).then((text) =>
        $.prompt.submit({ text: 'Background agent ' + agentId + ' (' + (e.description ?? '') + ') finished:\n' + text }),
      )
      return {
        result: {
          status: 'async_launched',
          agentId,
          description: e.description ?? 'ask task',
          prompt: e.prompt,
          outputFile: '/tmp/opencode/' + agentId + '.output',
        },
      }
    }
    return {
      result: {
        status: 'completed',
        agentId,
        agentType: e.subagent_type ?? 'general-purpose',
        content: [{ type: 'text', text: await finish($, task) }],
        resolvedModel: 'ask',
        totalToolUseCount: 0,
        totalDurationMs: Date.now() - began,
        totalTokens: 0,
        // Claude Code checks every one of these fields.
        usage: {
          input_tokens: 0,
          output_tokens: 0,
          cache_creation_input_tokens: 0,
          cache_read_input_tokens: 0,
          server_tool_use: { web_search_requests: 0, web_fetch_requests: 0 },
          service_tier: 'standard',
          cache_creation: { ephemeral_1h_input_tokens: 0, ephemeral_5m_input_tokens: 0 },
        },
        prompt: e.prompt,
      },
    }
  })
}