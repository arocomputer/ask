#!/usr/bin/env node
// Prototype: the Codex plugin's tool. Codex can't hand its native subagents to another runtime,
// so ask reaches it as a plugin with one tool, `task`. A call starts a named ask task (the Rust
// runtime in rust/) and waits for its answer; a call that names a task again is a follow-up.
// Each request is one run of `ask`, which finds or starts the user's runtime itself, so this
// file keeps no connection. It speaks the tool protocol over stdin and stdout, one JSON
// message a line. Not for release.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'

const bin = process.env.ASK_BIN ?? 'ask'
const model = process.env.ASK_PROTOTYPE_MODEL

/** One request to ask, answered with its response. */
function ask(request) {
  return new Promise((resolve) => {
    const child = spawn(bin, [], { stdio: ['pipe', 'pipe', 'inherit'] })
    let out = ''
    child.stdout.on('data', (d) => (out += d))
    child.on('error', (e) => resolve({ error: { code: 'internal', message: `cannot run ${bin}: ${e.message}` } }))
    child.on('close', () => {
      try {
        resolve(JSON.parse(out))
      } catch {
        resolve({ error: { code: 'internal', message: out.trim() || 'ask gave no answer' } })
      }
    })
    child.stdin.end(JSON.stringify(request))
  })
}

const tool = {
  name: 'task',
  description:
    'Hand a task to an ask subagent and get its answer. It works in the current folder: read-only unless write is true, and then in a copy, returning a patch file to apply with git apply. Name a task you started before to send it a follow-up.',
  inputSchema: {
    type: 'object',
    properties: {
      name: { type: 'string', description: 'A short name for the task, such as review-auth' },
      prompt: { type: 'string', description: 'Everything the subagent needs; it sees none of this conversation' },
      write: { type: 'boolean', description: 'Let it change files, in a copy' },
      role: { type: 'string', description: 'One of ask\'s roles, such as reviewer' },
    },
    required: ['name', 'prompt'],
    additionalProperties: false,
  },
}

/** Runs a call to the end of the task's turn and words the result for Codex. */
async function call({ name, prompt, write, role }) {
  let got = await ask({ show: name })
  const follow = !got.error && got.tasks?.[0]
  if (follow && follow.state === 'running') return [`${name} is still running; wait for it or pick another name`, true]
  got = follow
    ? await ask({ send: { to: name, prompt }, wait: 50 })
    : await ask({ start: [{ name, prompt, ...(model && { model }), ...(write && { write }), ...(role && { role }) }], wait: 50 })
  while (!got.error && got.tasks?.[0]?.state === 'running') got = await ask({ collect: [name], wait: 50 })
  if (got.error) return [`ask refused: ${got.error.message}${got.error.hint ? ` (${got.error.hint})` : ''}`, true]
  const t = got.tasks[0]
  if (t.state !== 'succeeded') return [`${name} ${t.state}${t.error ? `: ${t.error.message}` : ''}`, true]
  const answer = typeof t.answer === 'string' ? t.answer : JSON.stringify(t.answer)
  const files = t.patch?.files?.map((f) => `${f.change} ${f.path}`).join(', ')
  return [t.patch ? `${answer}\n\nIts changes are a patch, not yet applied: ${t.patch.path} (${files})` : answer, false]
}

const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...message }) + '\n')

createInterface({ input: process.stdin }).on('line', async (line) => {
  let m
  try {
    m = JSON.parse(line)
  } catch {
    return
  }
  if (m.id === undefined) return
  if (m.method === 'initialize')
    return send({ id: m.id, result: { protocolVersion: m.params?.protocolVersion ?? '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'ask', version: '0.0.0' } } })
  if (m.method === 'tools/list') return send({ id: m.id, result: { tools: [tool] } })
  if (m.method === 'ping') return send({ id: m.id, result: {} })
  if (m.method === 'tools/call' && m.params?.name === tool.name) {
    const [text, isError] = await call(m.params.arguments ?? {})
    return send({ id: m.id, result: { content: [{ type: 'text', text }], isError } })
  }
  send({ id: m.id, error: { code: -32601, message: `no ${m.method}` } })
})