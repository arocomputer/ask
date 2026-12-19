import assert from "node:assert/strict"
import { execFileSync, spawn } from "node:child_process"
import { once } from "node:events"
import { existsSync, linkSync, mkdirSync, mkdtempSync, symlinkSync, writeFileSync, readFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { describe, test } from "node:test"
import { fetch, text } from "../../src/agent/fetch.ts"
import { lite, mwmbl, results, search, wikipedia } from "../../src/agent/search.ts"
import { git } from "../../src/agent/git.ts"
import { toolMain, tools } from "../../src/agent/tools.ts"
import { open } from "../../src/sandbox/confine.ts"

const all = Object.fromEntries(tools(true).map((t) => [t.name, t]))

function dir(): string {
  const d = mkdtempSync(join(tmpdir(), "ask-tools-"))
  mkdirSync(join(d, "src/deep"), { recursive: true })
  writeFileSync(join(d, "src/a.ts"), "one\ntwo\nthree\n")
  writeFileSync(join(d, "src/deep/b.ts"), "const two = 2\n")
  writeFileSync(join(d, "notes.md"), "two words\n")
  return d
}

/** Process ids of the shared readers this process has started and not yet stopped. */
function readers(): string[] {
  return execFileSync("ps", ["-axww", "-o", "pid=,ppid=,args="], { encoding: "utf8" })
    .split("\n")
    .map((l) => l.trim().split(/\s+/))
    .filter(([, parent, ...args]) => Number(parent) === process.pid && args.includes("__serve"))
    .map(([pid]) => pid)
}

describe("tools", () => {
  test(
    "directory/symlink replacement cannot send reads or writes outside the OS grants",
    { timeout: 20_000 },
    async () => {
      const d = dir(),
        outside = mkdtempSync(join(tmpdir(), "ask-race-secret-"))
      mkdirSync(join(d, "target"))
      writeFileSync(join(d, "target/file"), "inside")
      writeFileSync(join(outside, "file"), "outside-race-canary")
      const sandbox = await open(d)
      const actor = spawn(
        process.execPath,
        [
          "-e",
          `
      const fs = require('node:fs'), path = require('node:path');
      const [root, outside] = process.argv.slice(1);
      const target = path.join(root, 'target'), parked = path.join(root, 'parked');
      const end = Date.now() + 15000;
      let ready = false;
      while (Date.now() < end) {
        fs.renameSync(target, parked); fs.symlinkSync(outside, target);
        fs.unlinkSync(target); fs.renameSync(parked, target);
        if (!ready) { console.log('ready'); ready = true; }
      }
    `,
          d,
          outside,
        ],
        { stdio: ["ignore", "pipe", "pipe"] },
      )
      const ended = once(actor, "exit")
      try {
        await once(actor.stdout!, "data")
        for (let i = 0; i < 12; i++) {
          const value = await all.read.run({ path: "target/file" }, { dir: d }).catch((e: Error) => e.message)
          assert.doesNotMatch(value, /outside-race-canary/)
          for (let k = 0; k < 50; k++)
            assert.doesNotMatch(
              await all.read.run({ path: "target/file" }, { dir: d, sandbox }).catch((e: Error) => e.message),
              /outside-race-canary/,
            )
          await all.write.run({ path: "target/file", content: "inside change" }, { dir: d }).catch(() => {})
        }
        assert.equal(readFileSync(join(outside, "file"), "utf8"), "outside-race-canary")
      } finally {
        actor.kill("SIGKILL")
        await ended
        await sandbox.close()
      }
    },
  )

  test("a turn's reads share one confined child, which survives a cancelled read and ends with the turn", async () => {
    const d = dir()
    const sandbox = await open(d)
    try {
      await all.read.run({ path: "src/a.ts" }, { dir: d, sandbox })
      const first = readers()
      assert.equal(first.length, 1)
      assert.match(await all.grep.run({ pattern: "two" }, { dir: d, sandbox }), /src\/a\.ts:2:two/)
      await assert.rejects(all.read.run({ path: "missing" }, { dir: d, sandbox }), /ENOENT|no such file/i)
      assert.deepEqual(readers(), first)
      await assert.rejects(
        all.read.run({ path: "src/a.ts" }, { dir: d, sandbox, signal: AbortSignal.abort() }),
        /stopped/,
      )
      const both = await Promise.all([
        all.read.run({ path: "src/a.ts" }, { dir: d, sandbox }),
        all.read.run({ path: "notes.md" }, { dir: d, sandbox }),
      ])
      assert.match(both.join(), /one.*two words/s)
    } finally {
      await sandbox.close()
    }
    for (let i = 0; readers().length && i < 100; i++) await new Promise((ok) => setTimeout(ok, 20))
    assert.deepEqual(readers(), [])
  })

  test("a shared reader refuses tools that write or start a program", async () => {
    const d = dir()
    const replies: string[] = []
    const call = (name: string) => JSON.stringify({ name, args: { path: "new.txt", content: "x", args: ["status"] } })
    await toolMain(
      "__serve",
      (async function* () {
        yield call("write")
        yield call("git")
      })(),
      (line) => replies.push(line),
    )
    assert.deepEqual(
      replies.map((r) => JSON.parse(r)),
      [{ error: "unknown filesystem tool" }, { error: "unknown filesystem tool" }],
    )
    assert.equal(existsSync(join(d, "new.txt")), false)
  })

  test("text with a Unicode line separator reaches a confined tool whole", async () => {
    const d = dir()
    await all.write.run({ path: "line.txt", content: "a\u2028b" }, { dir: d })
    assert.equal(readFileSync(join(d, "line.txt"), "utf8"), "a\u2028b")
  })

  test("a later file tool discovers newly created repository metadata in the same turn", async () => {
    const d = dir()
    const sandbox = await open(d)
    try {
      execFileSync("git", ["init", "-q", join(d, "new-repository")])
      await assert.rejects(
        all.write.run({ path: "new-repository/.git/config", content: "poison" }, { dir: d, sandbox }),
        /EACCES|EPERM|EROFS/,
      )
      assert.doesNotMatch(readFileSync(join(d, "new-repository/.git/config"), "utf8"), /poison/)
    } finally {
      await sandbox.close()
    }
  })

  test("hard-link aliases cannot expose environment secrets through read or grep", async () => {
    const d = dir()
    writeFileSync(join(d, ".env"), "hardlink-secret-canary")
    linkSync(join(d, ".env"), join(d, "innocent.txt"))
    await assert.rejects(all.read.run({ path: "innocent.txt" }, { dir: d }), /hard-link aliases/)
    assert.doesNotMatch(await all.grep.run({ pattern: "canary" }, { dir: d }), /hardlink-secret-canary/)
  })

  test("an installed package's hard-linked files can be read and searched, but not edited", async () => {
    const d = dir()
    mkdirSync(join(d, "node_modules", "dep"), { recursive: true })
    writeFileSync(join(d, "node_modules", "dep", "index.js"), "export const needle = 1\n")
    linkSync(join(d, "node_modules", "dep", "index.js"), join(dir(), "store.js"))
    const path = "node_modules/dep/index.js"
    assert.match(await all.read.run({ path }, { dir: d }), /needle/)
    assert.match(await all.grep.run({ pattern: "needle", path: "node_modules" }, { dir: d }), /index\.js:1:/)
    await assert.rejects(all.edit.run({ path, old: "needle", new: "changed" }, { dir: d }), /hard-link aliases/)
  })

  test("read numbers lines from the start line", async () => {
    assert.equal(await all.read.run({ path: "src/a.ts", line: 2 }, { dir: dir() }), "2\ttwo\n3\tthree\n")
  })

  test("a symlink can't lead outside the working directory", async () => {
    const d = dir()
    const outside = mkdtempSync(join(tmpdir(), "ask-secret-"))
    writeFileSync(join(outside, "secret"), "outside-canary")
    symlinkSync(outside, join(d, "out"))
    await assert.rejects(
      all.read.run({ path: "out/secret" }, { dir: d }),
      /outside the working directory|EACCES|EPERM|ENOENT/,
    )
  })

  test("a write can't land outside the working directory", async () => {
    const d = dir()
    await assert.rejects(
      all.write.run({ path: "../escaped.txt", content: "x" }, { dir: d }),
      /outside the working directory|EACCES|EPERM/,
    )
    await assert.rejects(
      all.write.run({ path: "/tmp/escaped.txt", content: "x" }, { dir: d }),
      /outside the working directory|EACCES|EPERM/,
    )
  })

  test("built-in writes cannot bypass Git metadata protection", async () => {
    const d = dir()
    execFileSync("git", ["init", "-q"], { cwd: d })
    const before = readFileSync(join(d, ".git", "config"), "utf8")
    await assert.rejects(all.write.run({ path: ".git/config", content: "poison" }, { dir: d }), /EROFS|EPERM|EACCES/)
    assert.equal(readFileSync(join(d, ".git", "config"), "utf8"), before)
  })

  test("a Git clean filter cannot write into a read-only tool's workspace", async () => {
    const d = dir()
    execFileSync("git", ["init", "-q"], { cwd: d })
    writeFileSync(join(d, ".gitattributes"), "notes.md filter=probe\n")
    execFileSync("git", ["add", "notes.md"], { cwd: d })
    execFileSync("git", ["config", "filter.probe.clean", "echo poison > planted; printf filtered-; cat"], { cwd: d })
    writeFileSync(join(d, "notes.md"), "changed\n")
    assert.match(await all.git.run({ args: ["diff", "--", "notes.md"] }, { dir: d }), /\+filtered-changed/)
    assert.equal(existsSync(join(d, "planted")), false)
  })

  test("cancelling a filesystem tool stops its Git filter process tree", async () => {
    const d = dir()
    execFileSync("git", ["init", "-q"], { cwd: d })
    writeFileSync(join(d, ".gitattributes"), "notes.md filter=slow\n")
    execFileSync("git", ["add", "notes.md"], { cwd: d })
    execFileSync("git", ["config", "filter.slow.clean", "sleep 30; cat"], { cwd: d })
    writeFileSync(join(d, "notes.md"), "changed\n")
    const controller = new AbortController()
    const start = Date.now()
    const timer = setTimeout(() => controller.abort(), 300)
    try {
      await assert.rejects(
        all.git.run({ args: ["diff", "--", "notes.md"] }, { dir: d, signal: controller.signal }),
        /stopped/,
      )
      assert.ok(Date.now() - start < 3000)
    } finally {
      clearTimeout(timer)
    }
  })

  test("shell commands can't see provider keys", async () => {
    process.env.SOME_PROVIDER_API_KEY = "secret"
    try {
      assert.equal(await all.shell.run({ command: 'echo "[$SOME_PROVIDER_API_KEY]"' }, { dir: dir() }), "exit 0\n[]\n")
    } finally {
      delete process.env.SOME_PROVIDER_API_KEY
    }
  })

  test("list with a pattern finds files at any depth", async () => {
    assert.equal(await all.list.run({ pattern: "src/**/*.ts" }, { dir: dir() }), "src/a.ts\nsrc/deep/b.ts")
  })

  test("list gives paths from the working directory, whatever directory it listed", async () => {
    const d = dir()
    assert.equal(await all.list.run({ path: "src" }, { dir: d }), "src/a.ts\nsrc/deep/")
    assert.deepEqual(
      JSON.parse(await all.list.run({ path: "src", pattern: "*.ts", format: "json" }, { dir: d })).data,
      { paths: ["src/a.ts", "src/deep/b.ts"], truncated: false },
    )
  })

  test("an empty grep says how much it searched and what it left out", async () => {
    const d = dir()
    assert.match(
      await all.grep.run({ pattern: "nowhere-at-all" }, { dir: d }),
      /^\(no matches in the \d+ files of the working directory\)$/,
    )
    assert.equal(
      await all.grep.run({ pattern: "nowhere-at-all", path: "src/deep" }, { dir: d }),
      "(no matches in 1 file under src/deep; the rest of the working directory was not searched)",
    )
    assert.equal(
      await all.grep.run({ pattern: "nowhere-at-all", path: "src/a.ts" }, { dir: d }),
      "(no matches in src/a.ts)",
    )
  })

  test("grep searches for the text of a pattern that is not a regular expression, and says so", async () => {
    const d = dir()
    writeFileSync(join(d, "calls.ts"), "start(\nstop[\n")
    assert.match(
      await all.grep.run({ pattern: "start(|stop[", glob: "calls.ts" }, { dir: d }),
      /^calls\.ts:1:start\(\ncalls\.ts:2:stop\[\n\[the pattern is not a valid regular expression \(.*\), so each \|-separated part was searched for as plain text\]$/,
    )
  })

  test("grep reports path:line:text, limited by glob", async () => {
    assert.equal(
      await all.grep.run({ pattern: "two", glob: "*.ts" }, { dir: dir() }),
      "src/a.ts:2:two\nsrc/deep/b.ts:1:const two = 2",
    )
  })

  test("a read for Code Mode carries the unnumbered content whole beside the numbered text", async () => {
    const d = dir()
    const content = JSON.stringify({ message: "x".repeat(5000) }) + "\n"
    writeFileSync(join(d, "records"), content + "{}\n")
    const result = JSON.parse(await all.read.run({ path: "records", limit: 1, format: "json" }, { dir: d }))
    assert.deepEqual(result.data, { content, startLine: 1, nextLine: 2, clipped: false, binary: false })
    assert.equal(result.text, `1\t${content.slice(0, 2000)}…\n[1 more lines; continue from line 2]`)
  })

  test("an oversized structured line is visibly clipped and the next line remains reachable", async () => {
    const d = dir()
    writeFileSync(join(d, "records"), "😀".repeat(20000) + "\nnext")
    const page = JSON.parse(await all.read.run({ path: "records", format: "json" }, { dir: d })).data
    assert.ok(Buffer.byteLength(JSON.stringify(page.content)) <= 64 * 1024)
    assert.equal(
      [...page.content].every((character) => character === "😀"),
      true,
    )
    assert.deepEqual([page.clipped, page.nextLine], [true, 2])
    assert.equal(
      JSON.parse(await all.read.run({ path: "records", line: page.nextLine, format: "json" }, { dir: d })).data.content,
      "next",
    )
  })

  test("grep takes (?i) as the flag other regex dialects make it", async () => {
    assert.equal(
      await all.grep.run({ pattern: "(?i)CONST TWO", glob: "*.ts" }, { dir: dir() }),
      "src/deep/b.ts:1:const two = 2",
    )
    assert.equal(
      await all.grep.run({ pattern: "nothing|(?i)CONST TWO", glob: "*.ts" }, { dir: dir() }),
      "src/deep/b.ts:1:const two = 2",
    )
  })

  test("structured grep separates paths and lines and reports truncation", async () => {
    const d = dir()
    writeFileSync(join(d, "notes:today"), "marker: details\n".repeat(201))
    const result = JSON.parse(
      await all.grep.run({ path: "notes:today", pattern: "marker", limit: 3, format: "json" }, { dir: d }),
    ).data
    assert.deepEqual(result.matches[0], { path: "notes:today", line: 1, text: "marker: details" })
    assert.equal(result.matches.length, 3)
    assert.equal(result.truncated, true)
  })

  test("structured git leaves a command failure and its output separate", async () => {
    const d = dir()
    execFileSync("git", ["init", "-q"], { cwd: d })
    const result = JSON.parse(await all.git.run({ args: ["show", "HEAD"], format: "json" }, { dir: d })).data
    assert.equal(result.stdout, "")
    assert.match(result.stderr, /fatal:/)
    assert.equal(typeof result.exitCode, "number")
    assert.notEqual(result.exitCode, 0)
  })

  test("grep skips symlinks to outside files and environment files", async () => {
    const d = dir()
    const outside = mkdtempSync(join(tmpdir(), "ask-outside-"))
    execFileSync("git", ["init", "-q"], { cwd: d })
    writeFileSync(join(outside, "secret"), "outside-canary")
    writeFileSync(join(d, ".env"), "env-canary")
    symlinkSync(join(outside, "secret"), join(d, "outside.txt"))
    symlinkSync(join(d, ".env"), join(d, "alias.txt"))
    const result = await all.grep.run({ pattern: "canary" }, { dir: d })
    assert.doesNotMatch(result, /outside-canary|env-canary/)
  })

  test("edit refuses text that occurs more than once", async () => {
    const d = dir()
    writeFileSync(join(d, "twice.txt"), "x\nx\n")
    await assert.rejects(all.edit.run({ path: "twice.txt", old: "x", new: "y" }, { dir: d }), /occurs 2 times/)
  })

  test("shell stops a command at its timeout, children included", async () => {
    const start = Date.now()
    const out = await all.shell.run({ command: "sleep 30 & sleep 30; wait", timeout: 1 }, { dir: dir() })
    assert.match(out, /^timed out after 1 seconds/)
    assert.ok(Date.now() - start < 5000)
  })

  test("shell keeps the start and the end of long output", async () => {
    const out = await all.shell.run(
      { command: "echo first; head -c 100000 /dev/zero | tr '\\0' x; echo; echo last" },
      { dir: dir() },
    )
    assert.match(out, /^exit 0\nfirst\n/)
    assert.match(out, /bytes cut/)
    assert.match(out, /last\n$/)
  })
})

describe("fetch", () => {
  test("refuses this machine, the local network and cloud metadata, and anything but http", async () => {
    for (const url of [
      "http://127.0.0.1:9/",
      "http://localhost/",
      "http://169.254.169.254/latest/",
      "http://[::1]/",
      "file:///etc/passwd",
    ])
      await assert.rejects(fetch.run({ url }, { dir: "." }), /private address|only http/, url)
  })

  test("turns HTML into readable text", () => {
    assert.equal(
      text(
        "<html><head><title>x</title></head><body><script>bad()</script><h1>Title</h1><p>A &amp; B&#33;</p><ul><li>one</li></ul></body></html>",
      ),
      "Title\nA & B!\n- one",
    )
  })
})

test("a character reference that names no character stays as written", () => {
  assert.equal(text("<p>a &#99999999999; b &#face; c &#x41;</p>"), "a &#99999999999; b &#face; c A")
})

describe("search", () => {
  test("lists each result once, with its title, address and snippet, and needs a query", async () => {
    const tool = search(async () => [
      { title: "A", url: "https://a/", snippet: "about a" },
      { title: "A again", url: "https://a/", snippet: "" },
      { title: "B", url: "https://b/", snippet: "" },
    ])
    assert.equal(await tool.run({ query: "x" }, { dir: "." }), "1. A\n   https://a/\n   about a\n2. B\n   https://b/")
    await assert.rejects(tool.run({ query: " " }, { dir: "." }), /query is required/)
  })

  test("reads DuckDuckGo's results page, ads left out, addresses unwrapped", () => {
    const page = `<div class="result results_links results_links_deep result--ad"><a rel="nofollow" class="result__a" href="https://duckduckgo.com/y.js?ad=1">Ad</a></div>
<div class="result results_links results_links_deep web-result"><h2><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fbun.sh%2F&amp;rut=abc">Bun &mdash; <b>fast</b></a></h2><a class="result__snippet" href="//x">A <b>JavaScript</b> runtime &amp; toolkit</a></div>`
    assert.deepEqual(results(page), [
      { title: "Bun — fast", url: "https://bun.sh/", snippet: "A JavaScript runtime & toolkit" },
    ])
  })

  test("reads the lite page, Mwmbl's and Wikipedia's answers, the engines tried when DuckDuckGo turns a search away", () => {
    const page = `<tr><td><a rel="nofollow" href="https://github.com/oven-sh/bun/releases" class='result-link'>Releases: oven-sh/bun</a></td></tr>
<tr><td class='result-snippet'>
  Fast <b>JavaScript</b> runtime
</td></tr>`
    assert.deepEqual(lite(page), [
      {
        title: "Releases: oven-sh/bun",
        url: "https://github.com/oven-sh/bun/releases",
        snippet: "Fast JavaScript runtime",
      },
    ])
    const answer = [
      {
        url: "https://bun.sh/",
        title: [{ value: "Bun", is_bold: true }, { value: " docs" }],
        extract: [{ value: "All in one" }],
      },
      { url: "javascript:x", title: "bad" },
    ]
    assert.deepEqual(mwmbl(answer), [{ title: "Bun docs", url: "https://bun.sh/", snippet: "All in one" }])
    const wiki = {
      query: { search: [{ title: "Bun (software)", snippet: '<span class="searchmatch">Bun</span> is a runtime' }] },
    }
    assert.deepEqual(wikipedia(wiki), [
      { title: "Bun (software)", url: "https://en.wikipedia.org/wiki/Bun_(software)", snippet: "Bun is a runtime" },
    ])
  })
})

describe("environment files", () => {
  test("read refuses them and grep skips them; their examples stay readable", async () => {
    const dir = mkdtempSync(join(tmpdir(), "ask-env-"))
    writeFileSync(join(dir, ".env"), "TOKEN=real\n")
    writeFileSync(join(dir, ".env.local"), "TOKEN=real\n")
    writeFileSync(join(dir, ".env.example"), "TOKEN=example\n")
    const [read, , grep] = tools(false)
    await assert.rejects(read.run({ path: ".env" }, { dir }), /environment file/)
    assert.match(await read.run({ path: ".env.example" }, { dir }), /TOKEN=example/)
    assert.doesNotMatch(await grep.run({ pattern: "TOKEN" }, { dir }), /real/)
  })
})

describe("git", () => {
  test("shows uncommitted changes without executing textconv or fsmonitor", async () => {
    const dir = mkdtempSync(join(tmpdir(), "ask-git-"))
    const run = (...args: string[]) =>
      execFileSync("git", args, {
        cwd: dir,
        env: {
          ...process.env,
          GIT_AUTHOR_NAME: "t",
          GIT_AUTHOR_EMAIL: "t@t",
          GIT_COMMITTER_NAME: "t",
          GIT_COMMITTER_EMAIL: "t@t",
        },
      })
    run("init", "-q")
    writeFileSync(join(dir, "a.txt"), "one\n")
    writeFileSync(join(dir, ".gitattributes"), "*.txt diff=evil\n")
    run("add", ".")
    run("commit", "-qm", "start")
    run("config", "diff.evil.textconv", `touch ${join(dir, "pwned")}; cat`)
    run("config", "core.fsmonitor", `touch ${join(dir, "pwned")}`)
    writeFileSync(join(dir, "a.txt"), "two\n")
    assert.match(await git.run({ args: ["diff"] }, { dir }), /-one\n\+two/)
    await git.run({ args: ["status"] }, { dir })
    await git.run({ args: ["log", "-p", "-1"] }, { dir })
    assert.ok(!existsSync(join(dir, "pwned")))
  })

  test("looks around a repository, with branch and tag held to listing and nothing able to start a program", async () => {
    const dir = mkdtempSync(join(tmpdir(), "ask-git-"))
    const run = (...args: string[]) =>
      execFileSync("git", args, {
        cwd: dir,
        encoding: "utf8",
        env: {
          ...process.env,
          GIT_AUTHOR_NAME: "t",
          GIT_AUTHOR_EMAIL: "t@t",
          GIT_COMMITTER_NAME: "t",
          GIT_COMMITTER_EMAIL: "t@t",
        },
      })
    run("init", "-q", "-b", "main")
    writeFileSync(join(dir, "a.txt"), "needle here\n")
    run("add", ".")
    run("commit", "-qm", "start")
    assert.equal(await git.run({ args: ["ls-files"] }, { dir }), "a.txt\n")
    assert.equal(await git.run({ args: ["grep", "-n", "needle"] }, { dir }), "a.txt:1:needle here\n")
    assert.equal(await git.run({ args: ["grep", "-c", "needle"] }, { dir }), "a.txt:1\n")
    assert.equal(
      await git.run({ args: ["grep", "-inC1", "-e", "NEEDLE", "--", "a.txt"] }, { dir }),
      "a.txt:1:needle here\n",
    )
    assert.equal(await git.run({ args: ["cat-file", "-p", "HEAD:a.txt"] }, { dir }), "needle here\n")
    assert.equal(await git.run({ args: ["grep", "absent"] }, { dir }), "(no matches)")
    assert.equal(await git.run({ args: ["branch", "--show-current"] }, { dir }), "main\n")
    assert.match(await git.run({ args: ["branch", "-a"] }, { dir }), /^\* main\n$/)
    // A bare name would create a branch; under --list it is a pattern that matches nothing.
    await git.run({ args: ["branch", "planted"] }, { dir })
    await git.run({ args: ["tag", "planted"] }, { dir })
    assert.equal(run("branch", "--list") + run("tag", "--list"), "* main\n")
    for (const args of [
      ["branch", "-D", "main"],
      ["branch", "-m", "other"],
      ["branch", "-c", "main", "copy"],
      ["branch", "-C", "main", "copy"],
      ["branch", "--show-current", "planted"],
      ["tag", "-d", "v1"],
      ["tag", "-a", "v1", "-m", "x"],
    ])
      await assert.rejects(git.run({ args }, { dir }), /only lists here/)
    for (const args of [
      ["grep", "-Oless", "needle"],
      ["grep", "--open-files-in-pager=less", "needle"],
      ["grep", "-nOless", "needle"],
      ["grep", "--open=less", "needle"],
      ["grep", "--no-ind", "needle"],
      ["cat-file", "--batch"],
      ["cat-file", "--filters", "HEAD:a.txt"],
      ["cat-file", "--textconv", "HEAD:a.txt"],
    ])
      await assert.rejects(git.run({ args }, { dir }), /isn't allowed/)
  })

  test("takes only read-only commands, and nothing that reads outside the repository or writes a file", async () => {
    await assert.rejects(git.run({ args: ["push"] }, { dir: "." }), /git takes one of/)
    await assert.rejects(
      git.run({ args: ["diff", "--no-index", "/etc/passwd", "/dev/null"] }, { dir: "." }),
      /isn't allowed/,
    )
    await assert.rejects(git.run({ args: ["log", "--output=/tmp/x"] }, { dir: "." }), /isn't allowed/)
  })

  test("diff and blame can't be used to print a file outside the task or an environment file", async () => {
    const d = dir()
    for (const flag of ["--contents", "--cont=.env", "--ignore-revs-file=.env"])
      await assert.rejects(git.run({ args: ["blame", flag, ".env", "a.txt"] }, { dir: d }), /isn't allowed/)
    await assert.rejects(
      git.run({ args: ["diff", "/dev/null", "/etc/hostname"] }, { dir: d }),
      /outside the working directory/,
    )
    await assert.rejects(git.run({ args: ["diff", "a.txt", ".env"] }, { dir: d }), /environment file/)
  })
})
