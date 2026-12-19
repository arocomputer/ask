// The git tool: lets every task, read-only ones included, see what changed and why (status,
// diff, log, show, blame) and look around the repository (grep, ls-files, ls-tree, rev-parse,
// rev-list, merge-base, cat-file, and branch and tag held to listing). Every command here only
// reads. tools.ts runs it in a read-only OS sandbox, since Git may execute configured clean
// filters even for status. It also turns off external diffs, signature checks (which would
// start gpg.program), the filesystem monitor, the pager and optional locks, and takes no option
// that writes a file (--output), reads outside the repository (--no-index), or starts a program
// (a pager for grep, filters for cat-file).

import { execFile } from "node:child_process"
import { relative, resolve, sep } from "node:path"
import { result } from "./context.ts"
import { secret, type Tool } from "./tools.ts"

const commands = [
  "status",
  "diff",
  "log",
  "show",
  "blame",
  "grep",
  "ls-files",
  "ls-tree",
  "rev-parse",
  "rev-list",
  "merge-base",
  "cat-file",
  "branch",
  "tag",
]
// After a command, -c and -C are that command's own flags (grep's count and context, diff's
// copy detection), not git's config and directory options, which only come before it.
const refused =
  /^(--output|--no-index|--ext-diff|--textconv|--filters|--exec|--git-dir|--work-tree|--upload-pack|--receive-pack|--open-files-in-pager|-O)/
/**
 * branch and tag can also create, move and delete, so they are held to listing: only these
 * flags pass, and --list is added, which makes any other word a pattern to match and never a
 * name to create.
 */
const listing: Record<string, RegExp> = {
  branch:
    /^(-a|-r|-v|-vv|-l|-i|--all|--remotes|--verbose|--list|--ignore-case|--show-current|--(no-)?(contains|merged)|--points-at|--sort=.+|--format=.+)$/,
  tag: /^(-l|-i|-n\d*|--list|--ignore-case|--(no-)?(contains|merged)|--points-at|--sort=.+|--format=.+)$/,
}
/**
 * grep can open a pager and cat-file can run filters, under names git also takes shortened or
 * bundled (`-nOless`, `--open=less`), so they too get only the flags listed here.
 */
const allowed: Record<string, RegExp> = {
  grep: /^(--|-\d+|-[aIinwvhHEGPFlLcoWpqrz]*([ABCm]\d*|e.*)?|--(cached|and|or|not|all-match|ignore-case|word-regexp|invert-match|extended-regexp|basic-regexp|perl-regexp|fixed-strings|line-number|column|full-name|name-only|files-with-matches|files-without-match|only-matching|count|heading|break|show-function|function-context|quiet|null|text)|--(context|after-context|before-context|max-count|max-depth)(=\d+)?)$/,
  "cat-file": /^-[tspe]$/,
}
const limit = 32 * 1024

/** git with the repository unable to start anything, whatever its config says. */
const safety = [
  "-c",
  "core.fsmonitor=false",
  "-c",
  "core.pager=cat",
  "-c",
  "gpg.program=false",
  "-c",
  "log.showSignature=false",
  "-c",
  "diff.external=",
  "-c",
  "color.ui=false",
  "--no-pager",
]

/** Flags each command takes to switch off what config could turn on. */
const off: Record<string, string[]> = {
  diff: ["--no-ext-diff", "--no-textconv"],
  log: ["--no-ext-diff", "--no-textconv", "--no-show-signature"],
  show: ["--no-ext-diff", "--no-textconv", "--no-show-signature"],
  blame: ["--no-textconv"],
  grep: ["--no-textconv"],
}

/** blame's options that print or parse any file they are given, however git lets them be shortened. */
const foreign = /^--(con|ignore-revs)/

/**
 * Why `git diff` may not take a path. Given one outside the repository, or run outside one, it
 * compares plain files as with --no-index, which would print what `read` refuses.
 */
function unreadable(dir: string, path: string): string | undefined {
  if (path.startsWith("-")) return
  const from = relative(dir, resolve(dir, path))
  if (from === ".." || from.startsWith(`..${sep}`)) return `${path} is outside the working directory`
  if (secret(path)) return `${path} is an environment file, which holds secrets`
}

export const git: Tool = {
  name: "git",
  description:
    'Run a read-only git command in the working directory: status, diff, log, show or blame, with their usual arguments, like ["diff", "--stat"], ["log", "-5", "--oneline"] or ["show", "HEAD~1:src/a.ts"]. Use it to see what changed (git diff for uncommitted work) and why. It also runs grep, ls-files, ls-tree, rev-parse, rev-list, merge-base and cat-file, and branch and tag to list.',
  parameters: {
    type: "object",
    properties: {
      args: {
        type: "array",
        items: { type: "string" },
        description: 'The command and its arguments, like ["diff", "--stat"]',
      },
    },
    required: ["args"],
    additionalProperties: false,
  },
  readonly: true,
  structured: "{ stdout: string, stderr: string, exitCode: number, truncated: boolean }",
  run(input, { dir, signal }) {
    const args = Array.isArray(input.args) ? input.args.map(String) : []
    const [command, ...given] = args
    if (!commands.includes(command))
      return Promise.reject(new Error(`git takes one of ${commands.join(", ")}; nothing here changes the repository`))
    const bad = given.find(
      (a) =>
        refused.test(a) ||
        (command === "blame" && foreign.test(a)) ||
        (allowed[command] && a.startsWith("-") && !allowed[command].test(a)),
    )
    if (bad) return Promise.reject(new Error(`${bad} isn't allowed here`))
    let rest = given
    if (listing[command]) {
      const current = given.includes("--show-current")
      const other =
        current && given.length > 1
          ? "--show-current with anything else"
          : given.find((a) => a.startsWith("-") && !listing[command].test(a))
      if (other) return Promise.reject(new Error(`git ${command} only lists here, and ${other} isn't allowed`))
      if (!current) rest = ["--list", ...given]
    }
    const closed = command === "diff" && rest.map((a) => unreadable(dir, a)).find(Boolean)
    if (closed) return Promise.reject(new Error(closed))
    return new Promise(
      (done) =>
        execFile(
          "git",
          [...safety, command, ...(off[command] ?? []), ...rest],
          {
            cwd: dir,
            signal,
            maxBuffer: 16 * 1024 * 1024,
            env: {
              ...process.env,
              GIT_OPTIONAL_LOCKS: "0",
              GIT_PAGER: "cat",
              GIT_EXTERNAL_DIFF: "",
              GIT_TERMINAL_PROMPT: "0",
            },
          },
          (err, stdout, stderr) => {
            const exitCode = err && typeof err.code === "number" ? err.code : err ? 1 : 0
            // git grep exits 1 for no matches, which is an answer and not a failure.
            if (command === "grep" && exitCode === 1 && !stdout && !stderr)
              return done(result(input, "(no matches)", { stdout: "", stderr: "", exitCode, truncated: false }))
            let out = stdout || (err ? "" : "(no output)")
            if (out.length > limit)
              out = `${out.slice(0, limit)}\n[cut at ${limit / 1024} KiB of ${Math.round(stdout.length / 1024)}; narrow it with a path, --stat or -n]`
            const text = err ? `exit ${exitCode}\n${out}${stderr ? `stderr:\n${stderr.slice(0, 4000)}` : ""}` : out
            done(
              result(input, text, {
                stdout: stdout.slice(0, limit),
                stderr: stderr.slice(0, 4000),
                exitCode,
                truncated: stdout.length > limit || stderr.length > 4000,
              }),
            )
          },
        ).stdin?.end(), // --stdin would otherwise wait for input that never comes
    )
  },
}
