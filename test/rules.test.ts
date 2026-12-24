import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { existsSync, readdirSync, readFileSync } from "node:fs"
import { dirname, join, relative } from "node:path"
import { describe, test } from "node:test"

const root = join(import.meta.dirname, "..")
const sources = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? sources(join(dir, e.name)) : e.name.endsWith(".ts") ? [join(dir, e.name)] : [],
  )
const files = sources(join(root, "src")).map((f) => ({
  name: relative(root, f),
  text: readFileSync(f, "utf8"),
}))

describe("rules", () => {
  test("Ai is the only runtime dependency", () => {
    const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"))
    assert.deepEqual(Object.keys(pkg.dependencies ?? {}), ["@arocomputer/ai"])
  })

  test("only provider modules may import Ai", () => {
    const outside = files.flatMap(({ name, text }) =>
      [...text.matchAll(/^\s*(?:import|export)\s[^'"]*?from\s+["']([^"']+)["']/gm)]
        .map((m) => m[1])
        .filter(
          (s) =>
            !s.startsWith("node:") &&
            !s.startsWith(".") &&
            !(name.startsWith("src/providers/") && ["@arocomputer/ai", "@arocomputer/ai/chatgpt"].includes(s)),
        )
        .map((s) => `${name}: ${s}`),
    )
    assert.deepEqual(outside, [])
  })

  test("the engine names no coding agent but the two harnesses it ships", () => {
    const others = files.filter(({ text }) => /\b(Cursor|Copilot|Aider|Gemini CLI)\b/.test(text)).map((f) => f.name)
    assert.deepEqual(others, [])
  })

  test("each harness's command line lives only in its own file", () => {
    const flags: Record<string, RegExp> = {
      "src/harnesses/claude.ts": /--session-id|disableAllHooks|stream-json|--setting-sources/,
      "src/harnesses/codex.ts": /--ignore-user-config|--skip-git-repo-check|approval_policy/,
    }
    const stray = Object.entries(flags).flatMap(([own, re]) =>
      files.filter(({ name, text }) => name !== own && re.test(text)).map((f) => `${f.name} has ${own}'s flags`),
    )
    assert.deepEqual(stray, [])
  })

  test("each layer imports only from itself and the layers below it", () => {
    const layers = ["base", "providers", "sandbox", "agent", "harnesses", "sessions", "commands"]
    const rank = (file: string) => {
      const top = relative(join(root, "src"), file).split("/")
      return top.length === 1 ? layers.length : layers.indexOf(top[0])
    }
    const upward = files.flatMap(({ name, text }) => {
      const from = join(root, name)
      return [...text.matchAll(/^\s*(?:import|export)\s[^'"]*?from\s+["'](\.[^"']+)["']/gm)]
        .map((m) => join(dirname(from), m[1]))
        .filter((to) => to.startsWith(join(root, "src")) && rank(to) > rank(from))
        .map((to) => `${name} imports ${relative(root, to)}`)
    })
    assert.deepEqual(upward, [])
  })

  test("every link between the Markdown files points at a file", () => {
    const pages = execFileSync("git", ["ls-files", "-co", "--exclude-standard", "*.md"], {
      cwd: root,
      encoding: "utf8",
    })
    const broken = pages
      .split("\n")
      .filter((page) => page && existsSync(join(root, page)))
      .flatMap((page) =>
        [...readFileSync(join(root, page), "utf8").matchAll(/\]\((?![a-z]+:|#)([^)#\s]+)[^)]*\)/g)]
          .filter((m) => !existsSync(join(root, dirname(page), m[1])))
          .map((m) => `${page} links to ${m[1]}`),
      )
    assert.deepEqual(broken, [])
  })

  test("every module says what it is for", () => {
    const silent = files.filter(({ text }) => !text.replace(/^#!.*\n/, "").startsWith("//")).map((f) => f.name)
    assert.deepEqual(silent, [])
  })

  test("every skill and command names its front matter", () => {
    const listed = execFileSync("git", ["ls-files", "-co", "--exclude-standard", ".opencode"], {
      cwd: root,
      encoding: "utf8",
    })
      .split("\n")
      .filter((file) => existsSync(join(root, file)))
    const skills = listed.filter((file) => /^\.opencode\/skills\/[^/]+\/SKILL\.md$/.test(file))
    assert.notDeepEqual(skills, [])
    for (const file of skills) {
      const text = readFileSync(join(root, file), "utf8")
      const folder = file.split("/")[2]
      assert.equal(/^name: (.+)$/m.exec(text)?.[1], folder, `${file} name must match its folder`)
      assert.match(text, /^description: .+$/m, `${file} needs a description`)
    }
    const commands = listed.filter((file) => /^\.opencode\/commands\/[^/]+\.md$/.test(file))
    assert.notDeepEqual(commands, [])
    for (const file of commands)
      assert.match(readFileSync(join(root, file), "utf8"), /^description: .+$/m, `${file} needs a description`)
  })
})
