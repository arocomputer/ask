// The agent interface: one JSON request in, one JSON response out. The command line reads a
// request on stdin; the library and any other front end call `handle` with the same object.
//
// A request holds exactly one operation:
//   {"start": [TASK, ...], "wait": SECONDS?}    start tasks; with wait, collect them as below
//   {"collect": [ID, ...], "wait": SECONDS?}     block until one has finished (default 600s)
//   {"continue": ID, "prompt": TEXT, ...}        a finished session's next turn, with TASK's options
//   {"continue": ID}                             resume a stopped or failed turn
//   {"stop": [ID, ...]}
//   {"show": ID}                                 the session with the steps of its latest turn
//   {"sessions": {"all"?: true}}                 the caller's sessions, newest first
// TASK is {"prompt", "model"?, "write"?, "worktree"?, "dir"?, "effort"?, "schema"?, "timeout"?, "tools"?}.
//
// Every response is {"tasks": [RESULT, ...]} with a "hint" when the caller should change how it
// waits, or {"error": {"message", "hint"}} for a request ask can't carry out. RESULT is {"id",
// "state", "answer"?, "error"?, "changes"?, "commits"?, "worktree"?, "retrying"?, "activity"?,
// "resumed"?, "task"?}; state is running, retrying, succeeded, failed or stopped. collect
// restarts a turn whose worker was stopped, from where its transcript ends. A session records
// the agent conversation that started it (extensions.ts `parent`) and the repository it came
// from, so "sessions" lists only the caller's own unless it asks for all.

import { statSync } from "node:fs"
import { resolve as absolute } from "node:path"
import { checkConfig, maxTimeout, readJSON, type Config, type Home } from "../base/home.ts"
import { resolve as model } from "./models.ts"
import type { Failure } from "../agent/loop.ts"
import { active, alive, claim, create, latest, list, lock, now, open, reload, save, scoped, status, transcript, unlock, worker, type Change, type Session, type State } from "./store.ts"
import { parent } from "../harnesses/extensions.ts"
import { support } from "../sandbox/confine.ts"
import { activity, steps } from "../agent/steps.ts"
import { present, slug, top, worktree } from "../base/git.ts"
import { launch } from "./worker.ts"

/** The protocol as `ask -h requests` prints it. */
export const guide = `Agents use ask by sending one JSON request on stdin and reading one JSON response on stdout.
Subagents work in the background; a request returns as soon as they start, or once one has
finished if it says how long to wait.

REQUESTS
  {"start": [TASK, ...], "wait": seconds}
      Start tasks. Without wait, returns at once; with it, blocks until one finishes or the
      wait is over, like collect.
  {"collect": [ID, ...], "wait": seconds}
      Block until at least one of the sessions has finished (or wait passes, default 600),
      then report them all. Finished ones stay finished; collect the rest again. A task
      whose worker was stopped is restarted where it left off.
  {"continue": ID, "prompt": "...", "wait": seconds, ...}
      Give a finished session its next prompt. It keeps the conversation and its folder.
      Takes TASK's fields, except dir and worktree.
  {"continue": ID, "wait": seconds}
      Without a prompt, resume a stopped or failed turn where it left off.
  {"stop": [ID, ...]}
      Stop sessions. A stopped session can be continued.
  {"show": ID}
      The session, with every step of its latest turn.
  {"sessions": {}}
      Your sessions, newest first: those your conversation started, or, when ask can't tell
      which conversation is calling, those started from this repository or folder. Each has
      its task. {"sessions": {"all": true}} lists everyone's. ASK_PARENT, when set, names
      your conversation.

A session can switch models when continued, even between ask's own loop and a harness like
claude/ or codex/: the new model gets the conversation so far.

TASK
  prompt     What to do (required)
  model      provider/model (default: config.json's model)
  write      true to let it edit files and run commands (default: read-only)
  worktree   true to work on a new branch, ask/NAME, in its own checkout under
             ~/.ask/worktrees, so your files stay untouched; implies write
  dir        Where it works (default: the current directory)
  effort     Reasoning effort, like low, medium or high
  schema     A JSON Schema its answer must match
  timeout    Seconds before it is stopped (default: 900)
  tools      Optional allowlist of tool names for ask's own loop; [] allows none.
             Can't enable a disabled tool or override read-only. Follow-ups inherit it unless
             they supply a new list. Not supported by external harnesses.

RESPONSE
  {"tasks": [{"id", "state", "answer", "error", "changes", "retrying", "activity"}]}
  state      running, retrying, succeeded, failed or stopped
  answer     The subagent's answer, when it succeeded
  error      {"message", "hint"}, when it failed; hint says what to do next
  changes    Files a write task changed: [{"path", "change"}]
  commits    How many commits it made, when it made any
  reverted   Legacy turns only: Git hooks or config restored by an older ask version.
             New built-in turns protect Git metadata during execution instead.
  worktree   {"path", "branch"} of a worktree task's checkout
  retrying   Why the provider is being retried, while it is
  activity   Its latest step, while it runs
  task       The first line of its first prompt, in sessions listings
  resumed    How many times ask restarted it after its worker was stopped. collect does
             that by itself. Where background work stops when a command ends, collect then
             waits for every task listed rather than the first, and the response carries a
             hint: subagents only make progress while you wait, so wait as long as you can.
  A request ask can't carry out gets {"error": {"message", "hint"}} and exit status 2.

EXAMPLE
  $ ask <<'EOF'
  {"start": [{"prompt": "Where is the retry logic?"}, {"prompt": "List the API routes"}], "wait": 300}
  EOF
`

export type Task = { prompt: string; model?: string; write?: boolean; worktree?: boolean; dir?: string; effort?: string; schema?: object; timeout?: number; tools?: string[] }

export type Request =
  | { start: Task[]; wait?: number }
  | { collect: string[]; wait?: number }
  | ({ continue: string } & Task & { wait?: number })
  | { stop: string[] }
  | { show: string }
  | { sessions: { all?: boolean } }

export type Result = {
  id: string
  state: State
  answer?: string
  error?: Failure
  changes?: Change[]
  changesError?: string
  /** Commits a write task made on top of where it started. */
  commits?: number
  /** Legacy cleanup report, retained for reading older turns. */
  reverted?: string[]
  /** The checkout and branch a worktree task works on. */
  worktree?: { path: string; branch: string }
  /** Why the provider is being retried, while it is. */
  retrying?: string
  /** The latest step of a running task, like "read src/a.ts". */
  activity?: string
  /** How many times ask restarted the turn after its worker was stopped. */
  resumed?: number
  /** With show: every step of the latest turn. */
  steps?: string[]
  /** In sessions listings: the first line of the first prompt. */
  task?: string
}

/** `hint` appears when the tasks need the caller to do something differently. */
export type Response = { tasks: Result[]; hint?: string } | { error: Failure; tasks?: Result[] }

const fragileHint =
  "This environment stops subagents when your command ends, so they only make progress while you wait. Collect again with the longest wait your shell allows."

/** A request ask can't carry out, with what to send instead. */
class Invalid extends Error {
  started?: Session[]
  hint?: string
  constructor(message: string, hint?: string) {
    super(message)
    this.hint = hint
  }
}

const taskKeys = ["prompt", "model", "write", "worktree", "dir", "effort", "schema", "timeout", "tools"]
const ops = ["start", "collect", "continue", "stop", "show", "sessions"]

/** Parses and carries out one request. Never throws: failures become `{"error"}`. */
export async function handle(h: Home, request: unknown): Promise<Response> {
  try {
    const tasks = await carry(h, request)
    const fragile = tasks.some((t) => t.resumed) && tasks.some((t) => t.state === "running" || t.state === "retrying")
    return fragile ? { tasks, hint: fragileHint } : { tasks }
  } catch (err) {
    const e = err as Invalid
    return { error: { message: e.message, ...(e.hint ? { hint: e.hint } : {}) }, ...(e.started?.length ? { tasks: e.started.map(result) } : {}) }
  }
}

async function carry(h: Home, r: unknown): Promise<Result[]> {
  if (!r || typeof r !== "object" || Array.isArray(r)) throw new Invalid("a request is one JSON object", '{"start": [{"prompt": "..."}]}')
  const req = r as Record<string, unknown>
  const op = ops.filter((k) => k in req)
  if (op.length !== 1) throw new Invalid(`a request holds exactly one of ${ops.join(", ")}`, '{"start": [{"prompt": "..."}]}')
  const wait = seconds(req.wait, "wait")
  switch (op[0]) {
    case "start": {
      only(req, ["start", "wait"])
      if (!Array.isArray(req.start) || !req.start.length) throw new Invalid("start takes a list of tasks", '{"start": [{"prompt": "..."}]}')
      const tasks = req.start.map((t, i) => task(t, `start[${i}]`))
      const ready: { t: Task; dir: string; model: string }[] = []
      for (const [i, t] of tasks.entries()) {
        const dir = folder(t.dir, `start[${i}]`)
        if (t.worktree && !top(dir)) throw new Invalid(`start[${i}].worktree needs a git repository, and ${dir} is not in one`)
        ready.push({ t, dir, model: await chosen(h, t.model, t.tools) })
      }
      const started: Session[] = []
      try {
        for (const r of ready) started.push(begin(h, r.t, r.dir, r.model))
      } catch (err) {
        const failure = new Invalid((err as Error).message, "some tasks may already have started; collect the returned task ids")
        failure.started = started
        throw failure
      }
      return wait === undefined ? started.map(result) : collect(started, wait)
    }
    case "collect": {
      only(req, ["collect", "wait"])
      return collect(ids(req.collect, "collect").map((id) => find(h, id)), wait ?? 600)
    }
    case "continue": {
      only(req, ["continue", "wait", ...taskKeys.filter((k) => k !== "dir" && k !== "worktree")])
      if (typeof req.continue !== "string") throw new Invalid("continue takes a session id", '{"continue": "k3f9a2", "prompt": "..."}')
      const found = find(h, req.continue)
      if (found.worktree && !present(found.worktree))
        throw new Invalid(`${found.id} worked in the worktree ${found.worktree.path}, which is gone`, "start a new task instead")
      let s = lost(found) ?? reload(found)
      let last = latest(s)
      let dead = running(s) && !alive(s)
      if (!dead && running(s)) throw new Invalid(`${s.id} is still running`, `{"collect": ["${s.id}"]} first`)
      // A worker saves its result just before it lets go of the turn, so give it a moment.
      for (const end = Date.now() + 5000; !dead && active(s) && Date.now() < end; ) await new Promise((ok) => setTimeout(ok, 20))
      const { continue: _, wait: __, ...rest } = req
      if (rest.prompt === undefined) {
        only(rest, [], "continue without a prompt")
        if (last.state === "succeeded") throw new Invalid(`${s.id} finished; give it a prompt for its next turn`, `{"continue": "${s.id}", "prompt": "..."}`)
        resume(s)
        return wait === undefined ? [result(reload(s))] : collect([s], wait)
      }
      const t = task(rest, "continue")
      const capabilities = t.tools ?? last.tools
      const target = await chosen(h, t.model ?? last.model, capabilities)
      if (active(s) || !claim(s)) throw new Invalid(`${s.id} is changing or still running; collect it first`)
      const fresh = reload(s)
      if (fresh.turns.length !== s.turns.length || (latest(fresh).generation ?? latest(fresh).resumed ?? 0) !== (last.generation ?? last.resumed ?? 0) || active(fresh))
        throw new Invalid(`${s.id} changed while continuing; collect it first`)
      s = fresh
      last = latest(s)
      dead = running(s)
      if (dead) {
        Object.assign(last, { state: "failed", finished: now(), error: { message: "the worker stopped before the turn finished" } })
        delete last.retry
      }
      s.turns.push({
        prompt: t.prompt,
        model: target,
        write: t.write ?? false,
        tools: capabilities,
        sandbox: readJSON<Config>(h.config, {}).sandbox !== false,
        codemode: readJSON<Config>(h.config, {}).codemode === true || undefined,
        effort: t.effort ?? (t.model ? undefined : last.effort),
        schema: t.schema,
        timeout: t.timeout ?? defaultTimeout(h),
        state: "running",
        started: now(),
      })
      save(s)
      try {
        launch(s)
      } catch (err) {
        s.turns.pop()
        save(s)
        throw err
      }
      return wait === undefined ? [result(s)] : collect([s], wait)
    }
    case "stop": {
      only(req, ["stop"])
      const out: Result[] = []
      for (const id of ids(req.stop, "stop")) out.push(result(await stop(find(h, id))))
      return out
    }
    case "show": {
      only(req, ["show"])
      if (typeof req.show !== "string") throw new Invalid("show takes a session id", '{"show": "k3f9a2"}')
      const s = find(h, req.show)
      return [{ ...result(s), steps: steps(transcript(s), s.turns.length, latest(s).actions) }]
    }
    case "sessions": {
      only(req, ["sessions"])
      const o = req.sessions
      if (!o || typeof o !== "object" || Array.isArray(o)) throw new Invalid("sessions takes an object", '{"sessions": {}}')
      only(o as Record<string, unknown>, ["all"], "sessions")
      const all = (o as { all?: unknown }).all
      if (all !== undefined && typeof all !== "boolean") throw new Invalid("sessions.all must be true or false")
      const found = all ? list(h) : scoped(list(h), caller())
      return found.slice(0, 50).map((s) => ({ ...result(s), task: firstLine(s.turns[0].prompt) }))
    }
  }
  throw new Invalid("unreachable")
}

/** A session's latest turn as the agent sees it: small, with detail only where it helps. */
function result(s: Session): Result {
  const t = status(s)
  const r: Result = { id: s.id, state: t.state }
  if (t.answer !== undefined) r.answer = t.answer
  if (t.error) r.error = t.error
  if (t.changes?.length) r.changes = t.changes
  if (t.changesError) r.changesError = t.changesError
  if (t.commits) r.commits = t.commits
  if (t.reverted?.length) r.reverted = t.reverted
  if (s.worktree) r.worktree = s.worktree
  if (t.retry) r.retrying = t.retry
  if (t.resumed) r.resumed = t.resumed
  if (t.state === "running" || t.state === "retrying") r.activity = activity(transcript(s), t.actions)
  return r
}

/** Restarts this many times at most on its own; after that a turn's lost worker is a failure. */
const resumes = 10

/**
 * Blocks until one of the sessions has finished or `wait` seconds pass, then reports them all.
 * A turn whose worker was stopped (a host that ends background processes with each command, a
 * crash, a reboot) is restarted from where it stopped, up to `resumes` times. Once any of them
 * has been restarted, the host is taken to stop background work when a command ends, so
 * collect waits for all of them: returning at the first would stop the rest midway.
 */
async function collect(sessions: Session[], wait: number): Promise<Result[]> {
  const deadline = Date.now() + wait * 1000
  for (;;) {
    let done = 0
    // Each look at a running turn's worker starts a process, so take one per turn and poll.
    sessions = sessions.map((s) => {
      const fresh = reload(s)
      const found = lost(fresh)
      if (found && (latest(found).resumed ?? 0) < resumes) {
        resume(found)
        return reload(found)
      }
      if (found || !running(fresh)) done++
      return fresh
    })
    const fragile = sessions.some((s) => (latest(s).resumed ?? 0) > 0)
    if ((done > 0 && (!fragile || done === sessions.length)) || Date.now() >= deadline) return sessions.map(result)
    await new Promise((ok) => setTimeout(ok, 250))
  }
}

const running = (s: Session) => ["running", "retrying"].includes(latest(s).state)

/**
 * The session freshly read, when its latest turn is marked running but no worker is running
 * it. The record is read again after checking the worker, since a worker saves its outcome
 * just before it lets go of the turn.
 */
function lost(s: Session): Session | undefined {
  if (!running(s) || alive(s)) return undefined
  const fresh = reload(s)
  return running(fresh) && !alive(fresh) ? fresh : undefined
}

/**
 * Restarts the latest turn from where its transcript stops, unless another caller already is.
 * Only a turn that lost its worker counts as `resumed`, the sign of a host that stops background
 * work; one that had ended was resumed because the caller asked.
 */
function resume(s: Session) {
  if (active(s) || !claim(s)) return
  const fresh = reload(s)
  if (fresh.turns.length !== s.turns.length || latest(fresh).state === "succeeded" || active(fresh) ||
      (latest(fresh).generation ?? latest(fresh).resumed ?? 0) !== (latest(s).generation ?? latest(s).resumed ?? 0)) return
  s = fresh
  lock(s)
  const t = latest(s)
  t.generation = (t.generation ?? t.resumed ?? 0) + 1
  if (running(s)) t.resumed = (t.resumed ?? 0) + 1
  t.state = "running"
  delete t.error
  delete t.finished
  delete t.retry
  save(s)
  launch(s)
}

/** A task's working directory, made absolute; it must exist. */
function folder(dir: string | undefined, where: string): string {
  const full = absolute(dir ?? ".")
  if (!statSync(full, { throwIfNoEntry: false })?.isDirectory()) throw new Invalid(`${where}.dir ${JSON.stringify(dir)} is not a directory`)
  return full
}

/** Who is calling: their conversation when ask can tell, and the repository or folder they're in. */
function caller(): { parent?: string; origin: string } {
  return { parent: parent(), origin: top(process.cwd()) ?? process.cwd() }
}

function firstLine(text: string): string {
  const line = text.trim().split("\n")[0]
  return line.length > 100 ? line.slice(0, 99) + "…" : line
}

/** Creates and launches a session for a task already checked, in a new worktree if it asks for one. */
function begin(h: Home, t: Task, dir: string, model: string): Session {
  const w = t.worktree ? worktree(dir, slug(t.prompt), h.worktrees) : undefined
  const s = create(
    h,
    w?.dir ?? dir,
    {
      prompt: t.prompt,
      model,
      write: (t.write ?? false) || !!w,
      tools: t.tools,
      sandbox: readJSON<Config>(h.config, {}).sandbox !== false,
      codemode: readJSON<Config>(h.config, {}).codemode === true || undefined,
      effort: t.effort,
      schema: t.schema,
      timeout: t.timeout ?? defaultTimeout(h),
    },
    w && { path: w.path, branch: w.branch },
  )
  const who = caller()
  if (who.parent) s.parent = who.parent
  s.origin = who.origin
  save(s)
  try {
    launch(s)
  } catch (err) {
    latest(s).state = "failed"
    latest(s).finished = now()
    latest(s).error = { message: `cannot launch worker: ${(err as Error).message}` }
    save(s)
    unlock(s)
  }
  return s
}

/**
 * Sends SIGTERM, waits up to five seconds, then SIGKILL; records the turn as stopped. A worker
 * still starting is waited for, so it can't begin running after the stop.
 */
async function stop(s: Session): Promise<Session> {
  s = reload(s)
  if (!running(s)) return s
  if (!claim(s)) throw new Invalid(`${s.id} is changing; retry stop after collecting it`)
  let pid = worker(s)
  for (const end = Date.now() + 20_000; !pid && active(s) && Date.now() < end; pid = worker(s)) await new Promise((ok) => setTimeout(ok, 50))
  if (!pid && active(s)) throw new Invalid(`${s.id} is still starting; retry stop`)
  const gone = async (ms: number) => {
    for (const end = Date.now() + ms; Date.now() < end; ) {
      if (!worker(s)) return true
      await new Promise((ok) => setTimeout(ok, 50))
    }
    return !worker(s)
  }
  const signal = (sig: NodeJS.Signals) => {
    if (!pid || worker(s) !== pid) return
    try {
      process.kill(pid, sig)
    } catch {}
  }
  signal("SIGTERM")
  if (pid && !(await gone(5_000))) {
    signal("SIGKILL")
    if (!(await gone(2_000))) throw new Invalid(`${s.id} worker has not exited; retry stop`)
  }
  const fresh = reload(s)
  const t = latest(fresh)
  t.generation = (t.generation ?? t.resumed ?? 0) + 1
  if (t.state === "running" || t.state === "retrying") {
    Object.assign(t, { state: "stopped", finished: now() })
    delete t.retry
    unlock(fresh)
  }
  save(fresh)
  return fresh
}

/**
 * Resolve the public model name. Built-in filesystem tools require an OS sandbox even for
 * read turns; reject unsupported hosts before spending model quota.
 */
async function chosen(h: Home, name: string | undefined, capabilities?: string[]): Promise<string> {
  checkConfig(h)
  let m
  try {
    m = (await model(h, name)).model
  } catch (err) {
    throw new Invalid((err as Error).message)
  }
  if (m.protocol === "harness" && capabilities !== undefined)
    throw new Invalid("a tools allowlist requires a built-in ask model", "choose a provider model that runs in ask's loop, or start a separate task without the allowlist")
  if (m.protocol !== "harness" && readJSON<Config>(h.config, {}).sandbox !== false) {
    const can = support()
    if (!can.ok) throw new Invalid(`built-in tasks need a sandbox, and ${can.detail}`, can.fix)
  }
  return `${m.provider}/${m.id}`
}

function defaultTimeout(h: Home): number {
  return readJSON<Config>(h.config, {}).timeout ?? 900
}

function find(h: Home, id: string): Session {
  try {
    return open(h, id)
  } catch (err) {
    throw new Invalid((err as Error).message.replace(/; ask sessions lists them$/, ""))
  }
}

function task(v: unknown, where: string): Task {
  if (!v || typeof v !== "object" || Array.isArray(v)) throw new Invalid(`${where} must be an object with a prompt`)
  const t = v as Record<string, unknown>
  only(t, taskKeys, where)
  if (typeof t.prompt !== "string" || !t.prompt.trim()) throw new Invalid(`${where} needs a prompt`)
  if (t.worktree !== undefined && typeof t.worktree !== "boolean") throw new Invalid(`${where}.worktree must be true or false`)
  for (const k of ["model", "dir", "effort"]) if (t[k] !== undefined && typeof t[k] !== "string") throw new Invalid(`${where}.${k} must be a string`)
  if (typeof t.effort === "string" && !/^[a-z]{1,16}$/.test(t.effort)) throw new Invalid(`${where}.effort is a word like low, medium or high`)
  if (t.write !== undefined && typeof t.write !== "boolean") throw new Invalid(`${where}.write must be true or false`)
  if (t.tools !== undefined && (!Array.isArray(t.tools) || t.tools.length > 100 || !t.tools.every((n) => typeof n === "string" && n.length <= 128 && n.trim() === n && n !== "")))
    throw new Invalid(`${where}.tools must be a list of up to 100 tool names`)
  if (t.schema !== undefined && (!t.schema || typeof t.schema !== "object" || Array.isArray(t.schema))) throw new Invalid(`${where}.schema must be a JSON Schema object`)
  const timeout = seconds(t.timeout, `${where}.timeout`)
  if (timeout === 0) throw new Invalid(`${where}.timeout must be more than 0 seconds`)
  if (timeout !== undefined && timeout > maxTimeout) throw new Invalid(`${where}.timeout must be at most ${maxTimeout} seconds`)
  return { ...(t as Task), prompt: t.prompt.trim(), timeout }
}

function only(o: Record<string, unknown>, allowed: string[], where = "the request") {
  const extra = Object.keys(o).filter((k) => !allowed.includes(k))
  if (extra.length) throw new Invalid(`${where} has unknown ${extra.length > 1 ? "keys" : "key"} ${extra.join(", ")}`, `it takes ${allowed.join(", ")}`)
}

function ids(v: unknown, op: string): string[] {
  if (!Array.isArray(v) || !v.length || !v.every((x) => typeof x === "string")) throw new Invalid(`${op} takes a list of session ids`, `{"${op}": ["k3f9a2"]}`)
  return v
}

function seconds(v: unknown, what: string): number | undefined {
  if (v === undefined) return undefined
  if (typeof v !== "number" || !(v >= 0)) throw new Invalid(`${what} is a number of seconds`)
  return v
}
