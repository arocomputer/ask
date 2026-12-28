// ask doctor: checks everything a task needs, one line each, with what to do about any that
// fail. Exits 1 when something is broken.

import { execFile } from "node:child_process"
import { accessSync, constants, mkdirSync, statSync } from "node:fs"
import { fileURLToPath } from "node:url"
import { find, providers, type Catalog } from "../providers/catalog.ts"
import { readJSON, type Auth, type Config, type Home } from "../base/home.ts"
import { catalog, credential } from "../sessions/models.ts"
import { alive, commandLine, latest, list, running } from "../sessions/store.ts"
import { ago, heading, spinner, style, text } from "../base/term.ts"
import { harnesses, settings } from "../harnesses/extensions.ts"
import { broken } from "../harnesses/harness.ts"
import { support } from "../sandbox/confine.ts"
import { runCode } from "../agent/code.ts"
import { check } from "./settings.ts"
import { positional } from "./command.ts"

export const summary = "Check your setup"
export const about = `Check that ask can run tasks: its runtime, its home folder, the model catalog, the default
model and its key, each harness and extension, Code Mode when it is on, the background worker and git. Anything broken comes with how to fix it.`
export const usage = "ask doctor"

type Line = { mark: "ok" | "warn" | "fail"; name: string; detail: string; fix?: string }

export async function run(h: Home, argv: string[]): Promise<number> {
  positional(argv)
  heading("doctor")
  const out: Line[] = []
  const add = (l: Line) => {
    out.push(l)
    print(l)
  }

  const bun = (process.versions as Record<string, string>).bun
  const major = Number(process.versions.node.split(".")[0])
  add(
    bun
      ? { mark: "ok", name: "Runtime", detail: `Bun ${bun}` }
      : major >= 24
        ? { mark: "ok", name: "Runtime", detail: `Node ${process.versions.node}` }
        : {
            mark: "fail",
            name: "Runtime",
            detail: `Node ${process.versions.node}`,
            fix: "ask needs Node 24 or newer, or Bun",
          },
  )

  try {
    mkdirSync(h.root, { recursive: true, mode: 0o700 })
    accessSync(h.root, constants.W_OK)
    add({ mark: "ok", name: "Home", detail: `${h.root} is writable` })
  } catch {
    add({
      mark: "fail",
      name: "Home",
      detail: `${h.root} isn't writable`,
      fix: "fix its permissions, or point ASK_HOME somewhere writable",
    })
  }

  let c: Catalog | undefined
  try {
    c = await catalog(h)
    const age = statSync(h.catalog).mtime.toISOString()
    const stale = Date.now() - Date.parse(age) > 7 * 86400_000
    add({
      mark: stale ? "warn" : "ok",
      name: "Catalog",
      detail: `${providers(c).length} providers, updated ${ago(age)}`,
      fix: stale ? "models.dev can't be reached; ask models --refresh retries" : undefined,
    })
  } catch (err) {
    add({
      mark: "fail",
      name: "Catalog",
      detail: (err as Error).message,
      fix: "check the network; ask needs models.dev once",
    })
  }

  const cfg = readJSON<Config>(h.config, {})
  let usesHarness = false
  if (c) {
    if (!cfg.model) add({ mark: "fail", name: "Model", detail: "no default model", fix: "ask settings" })
    else {
      try {
        const m = find(c, cfg.model)
        usesHarness = m.protocol === "harness"
        add({ mark: "ok", name: "Model", detail: cfg.model })
        const cred = credential(h, m.provider, m.env)
        if (m.protocol === "harness") {
          // The harness's own line below says whether it can run.
        } else if (!cred) add({ mark: "fail", name: "Key", detail: `no key for ${m.provider}`, fix: "ask settings" })
        else {
          const sp = spinner(`Checking the ${c[m.provider].name} key`)
          const problem = await check(m, cred.key, readJSON<Auth>(h.auth, {})[m.provider]?.base_url)
          sp.stop()
          add(
            problem
              ? { mark: "fail", name: "Key", detail: problem, fix: "ask settings, then Connect a provider" }
              : { mark: "ok", name: "Key", detail: `${c[m.provider].name} accepts the ${cred.source}` },
          )
        }
      } catch (err) {
        add({ mark: "fail", name: "Model", detail: (err as Error).message, fix: "ask settings, then Default model" })
      }
    }
  }

  for (const x of await harnesses(h)) {
    let s
    try {
      s = x.status(settings(h, x.name))
    } catch (err) {
      s = { ready: false, detail: (err as Error).message }
    }
    const needed = cfg.model?.startsWith(`${x.name}/`)
    add({
      mark: s.ready ? (s.fix ? "warn" : "ok") : needed ? "fail" : "warn",
      name: x.name,
      detail: s.detail,
      fix: s.fix,
    })
  }
  for (const [name, why] of broken)
    add({
      mark: "warn",
      name: "Extension",
      detail: `${name} doesn't load: ${why}`,
      fix: `fix it, or ask remove ${name}`,
    })

  const box = support()
  if (cfg.sandbox === false)
    add({
      mark: "warn",
      name: "Sandbox",
      detail: "disabled in config.json; task tools outside the evaluator have normal account access",
    })
  else {
    add(
      box.ok
        ? { mark: "ok", name: "Sandbox", detail: box.detail }
        : { mark: "fail", name: "Sandbox", detail: `${box.detail}; built-in tasks are refused`, fix: box.fix },
    )
  }
  if (cfg.codemode !== true) {
    // Off by default; nothing to check.
  } else if (!box.ok) {
    add({
      mark: usesHarness ? "warn" : "fail",
      name: "Code Mode",
      detail: `${box.detail}; scripts are refused`,
      fix: box.fix,
    })
  } else {
    const probe = await runCode(
      '{"code":"return 42"}',
      [],
      { dir: process.cwd(), signal: AbortSignal.timeout(5_000) },
      () => {},
    )
    add(
      probe === "42"
        ? { mark: "ok", name: "Code Mode", detail: "confined JavaScript evaluator works" }
        : {
            mark: usesHarness ? "warn" : "fail",
            name: "Code Mode",
            detail: probe,
            fix: "check OS confinement and reinstall ask if the evaluator is missing",
          },
    )
  }

  const cli = fileURLToPath(new URL(import.meta.url.endsWith(".ts") ? "../cli.ts" : "../cli.js", import.meta.url))
  const args = cli.startsWith("/$bunfs") ? ["--version"] : [cli, "--version"]
  const started = await output(process.execPath, args)
  add(
    started?.startsWith("ask ")
      ? { mark: "ok", name: "Worker", detail: "background tasks can start" }
      : { mark: "fail", name: "Worker", detail: `${process.execPath} can't run ask`, fix: "reinstall ask" },
  )

  const git = await output("git", ["--version"])
  add(
    git
      ? { mark: "ok", name: "Git", detail: git.replace(/^git version /, "git ") }
      : { mark: "warn", name: "Git", detail: "not found", fix: "install git to see what write tasks changed" },
  )

  // Asked the way a wait asks about a worker, so doctor passes exactly where that works.
  let ps = true
  try {
    commandLine(process.pid)
  } catch {
    ps = false
  }
  add(
    ps
      ? { mark: "ok", name: "Processes", detail: "worker identities can be checked" }
      : {
          mark: "fail",
          name: "Processes",
          detail: "neither /proc nor ps can name a process",
          fix: "install procps on Linux, or restore the system ps command on macOS",
        },
  )
  const lost = ps ? list(h).filter((s) => running(latest(s)) && !alive(s)) : []
  if (lost.length)
    add({
      mark: "warn",
      name: "Sessions",
      detail: `${lost.length} ended without their worker: ${lost
        .slice(0, 3)
        .map((s) => s.id)
        .join(", ")}${lost.length > 3 ? ", …" : ""}`,
      fix: "ask show ID tells you why; continue them to try again",
    })

  return out.some((l) => l.mark === "fail") ? 1 : 0
}

/** One check, with a stacked detail and recovery action on phone-sized terminals. */
export function print(l: Line) {
  const st = style()
  if (process.stdout.isTTY && (process.stdout.columns || 80) < 60) {
    text(`${st.bold(l.name)}  ${l.mark}\n${l.detail}${l.fix ? `\nNext  ${l.fix}` : ""}\n`)
  } else {
    text(`${l.mark.padEnd(4)}  ${l.name.padEnd(9)}  ${l.detail}`)
    if (l.fix) text(st.gray(`      ${" ".repeat(9)}  ${l.fix}`))
  }
}

/** Runs a command and resolves to its trimmed output, or undefined when it fails. */
function output(cmd: string, args: string[]): Promise<string | undefined> {
  return new Promise((done) =>
    execFile(cmd, args, { timeout: 15_000 }, (err, out) => done(err ? undefined : out.trim())),
  )
}
