// Ask owns private ChatGPT account storage, token rotation locks, the host ID and
// remote sign-in UX. Aro AI runs the authorization exchange and validates tokens.
import { randomUUID } from "node:crypto"
import * as plan from "@arocomputer/ai/chatgpt"
import type { Account, Attempt } from "@arocomputer/ai/chatgpt"
export { CallbackError, usagePage } from "@arocomputer/ai/chatgpt"
import { mkdirSync, rmSync, statSync } from "node:fs"
import { userInfo } from "node:os"
import { join } from "node:path"
import { readJSON, writeJSON, type Auth, type Home } from "../base/home.ts"

/** The test override is restricted to a local issuer, just as in the shared client. */
function testOrigin() {
  const origin = process.env.ASK_CHATGPT_ORIGIN
  if (origin && !/^http:\/\/127\.0\.0\.1:\d+$/.test(origin)) throw new Error("Expected a local test issuer")
  return origin || undefined
}

export const api = () => (testOrigin() ?? "https://api.openai.com") + "/v1"
const planScope = "chatgpt.tokens.use.direct"

export function account(h: Home): Account | undefined {
  const a = readJSON<Auth>(h.auth, {}).chatgpt as Account | undefined
  return a?.client_id ? a : undefined
}

function save(h: Home, a: Account | undefined) {
  const auth = readJSON<Auth>(h.auth, {})
  if (a) auth.chatgpt = a
  else delete auth.chatgpt
  writeJSON(h.auth, auth)
}

/** True when there is a sign-in whose tokens may be used for the plan. */
export function signedIn(h: Home): boolean {
  const a = account(h)
  return !!a?.refresh_token && !!a.scopes?.includes(planScope)
}

/** This machine's stable, opaque agent host id, made once. */
function hostId(h: Home): string {
  const path = join(h.root, "host.json")
  const saved = readJSON<{ id?: string }>(path, {}).id
  if (saved) return saved
  const id = `urn:uuid:${randomUUID()}`
  writeJSON(path, { id })
  return id
}

/** True when ask runs away from the screen the user is looking at, so a browser can't open here. */
export function remote(env = process.env, platform = process.platform): boolean {
  if (env.SSH_CONNECTION || env.SSH_CLIENT || env.SSH_TTY) return true
  return platform === "linux" && !env.DISPLAY && !env.WAYLAND_DISPLAY
}

/**
 * The command that forwards the sign-in port from the computer with the browser to this one,
 * when ask runs over SSH: with it running there, the browser's return to 127.0.0.1 reaches
 * ask's listener and nothing needs pasting. The host is the address the SSH client reached.
 */
export function tunnel(port: number, env = process.env, user = userInfo().username): string | undefined {
  const [, , host, sshPort] = (env.SSH_CONNECTION ?? "").split(" ")
  if (!host) return undefined
  return `ssh -N -L ${port}:127.0.0.1:${port} ${sshPort && sshPort !== "22" ? `-p ${sshPort} ` : ""}${user}@${host}`
}

/** Save only a validated sign-in, leaving an existing account intact on failure. */
export async function begin(h: Home): Promise<Attempt> {
  const attempt = await plan.begin({ app: "Ask", hostId: hostId(h), previous: account(h), testOrigin: testOrigin() })
  return {
    ...attempt,
    async finish(address) {
      const next = await attempt.finish(address)
      save(h, next)
      return next
    },
  }
}

const lockStale = 30_000

/**
 * A current access token, renewed when it expires within five minutes or `renew` says the
 * last one was refused. Renewal holds a lock shared by every ask process and reads the record
 * again inside it, so a rotated refresh token is never used twice.
 */
export async function access(h: Home, renew = false): Promise<string> {
  const fresh = (a: Account | undefined) => !!a?.access_token && (a.expires_at ?? 0) - Date.now() > 5 * 60_000
  const before = account(h)
  if (!before?.refresh_token) throw new Error("not signed in to ChatGPT; run ask settings to sign in")
  if (!renew && fresh(before)) return before.access_token!
  const lock = join(h.root, "chatgpt.lock")
  for (const end = Date.now() + 60_000; ; ) {
    try {
      mkdirSync(lock)
      break
    } catch {
      const age = Date.now() - (statSync(lock, { throwIfNoEntry: false })?.mtimeMs ?? Date.now())
      if (age > lockStale) rmSync(lock, { recursive: true, force: true })
      else if (Date.now() > end) throw new Error("another ask process is stuck renewing the ChatGPT sign-in")
      else await new Promise((ok) => setTimeout(ok, 100))
    }
  }
  try {
    const now = account(h)!
    if (now.access_token && now.access_token !== before.access_token && fresh(now)) return now.access_token
    if (!renew && fresh(now)) return now.access_token!
    let next: Account
    try {
      next = await plan.refresh(now, testOrigin())
    } catch (err) {
      const code = (err as { code?: string }).code ?? ""
      if (/invalid_grant|invalid_refresh_token|token_expired|refresh_token_(expired|invalidated|reused)/.test(code)) {
        save(h, { ...now, access_token: undefined, refresh_token: undefined, expires_at: undefined })
        throw new Error("the ChatGPT sign-in has ended; run ask settings to sign in again")
      }
      throw err
    }
    save(h, next)
    return next.access_token!
  } finally {
    rmSync(lock, { recursive: true, force: true })
  }
}

/**
 * Signs out: revokes the renewable session with OpenAI, then forgets the tokens, keeping the
 * client id for the next sign-in. Resolves false when OpenAI couldn't confirm the revocation.
 */
export async function signOut(h: Home): Promise<boolean> {
  const a = account(h)
  if (!a) return true
  const revoked = await plan.revoke(a, testOrigin())
  save(h, { client_id: a.client_id, subject: a.subject, email: a.email, id_token: a.id_token })
  return revoked
}

/** A model the account may use, as OpenAI lists it for this sign-in. */
export type PlanModel = { slug: string; name: string }

/** The account's models, from the cache when it is under a day old, else fetched and cached. */
export async function models(h: Home, refresh = false): Promise<PlanModel[]> {
  const path = join(h.root, "cache", "chatgpt.json")
  const cached = readJSON<{ at?: number; models?: PlanModel[] }>(path, {})
  if (!refresh && cached.models && Date.now() - (cached.at ?? 0) < 86_400_000) return cached.models
  try {
    const list = await plan.models(await access(h), testOrigin())
    writeJSON(path, { at: Date.now(), models: list })
    return list
  } catch (err) {
    if (cached.models) return cached.models
    throw new Error(`cannot list your ChatGPT models: ${(err as Error).message}`)
  }
}
