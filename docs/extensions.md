# Extensions

An extension can give Ask another tool, replace a built-in tool or run tasks with a
different coding agent. Extensions run with your account's permissions. Review their
code before installing them, including anything that runs when the module loads.

## The agent skill

To hand tasks to Ask from Claude Code, Codex or OpenCode,
[install the skill](agents.md#the-agent-skill). No custom extension is needed.

## What a harness can reach

The shipped agents have [different permissions](agents.md#what-a-harness-can-reach).
A third-party harness must enforce its own permissions.

## Changing how a harness runs

You can [change the command, arguments and environment](agents.md#changing-how-a-harness-runs)
for an installed harness in `config.json`. Treat overrides as executable code.

## Turning tools off, and replacing them

Ask's built-in loop gives a subagent `read`, `list`, `grep`, `git`, `fetch` and `search`, plus
`write`, `edit` and `shell` in a write task. `ask tools` lists each tool, its source and
whether it's on. A [Code Mode](sessions.md#code-mode) script can call the same tools.
You can't turn off `execute` itself. It's the interface for running scripts.

```sh
ask tools               # every tool, built-in or from an extension
ask tools off shell     # write tasks edit files but run no commands
ask tools on shell
```

Turning a tool off sets it to `false` under `"tools"` in `~/.ask/config.json`. You can also edit
the file. To replace a built-in tool, give an extension tool the same name. For example, you can
replace Ask's `search` with another engine or use a version of `fetch` that renders pages.
Read-only tasks can use only read-only tools. A replacement for `read`, `list`, `grep`, `git`,
`fetch` or `search` must declare `readonly: true`. These settings apply to Ask's built-in loop.
Claude Code and Codex use their own tools.

Callers can also narrow access for one task with the [request's `tools` list](requests.md#start).

To add fields to a tool's result in [Code Mode](sessions.md#code-mode), declare their types
in `structured`, for example `"{ rows: object[], total: number }"`. When `run` receives
`format: "json"`, return JSON `{ text, data }` with the text to display and an object
containing the declared fields. Code Mode decodes the JSON inside the
sandbox. If the result has a `paths` field, the script gets an array of those paths.
Use `scripting` for a sentence that appears only in the Code Mode catalog. Keep the default
text response for models that call the tool directly.

## Installing an extension

```sh
ask install ./my-harness
ask install https://github.com/someone/ask-gemini
```

An extension is a folder or a Git repository. Ask clones a repository, loads the extension
to check it, then copies it to `~/.ask/extensions/NAME`. Ask creates the extensions directory
on the first install. Install an extension again to update it. `ask remove NAME` deletes it.
Ask skips extensions that fail to load or take more than ten seconds to load.
Run `ask doctor` to find out why.

## Writing an extension

Use an ES module as the entry point, either `index.js` or the file named by `package.json`'s
`"main"`. Its default export names the extension and adds a harness, tools for Ask's built-in
loop, or both. Ask loads the module as written. Import only Node's built-ins and your own
files. Bundle anything else. For TypeScript, get the `Extension`, `Harness` and `Tool` types
from `@arocomputer/ask` as a development dependency.

```js
// index.js
import { spawnSync } from "node:child_process"

export default {
  name: "gemini",
  harness: {
    name: "gemini",
    title: "Gemini",
    command: "gemini",
    models: () => [{ id: "pro", name: "Gemini Pro" }],
    status(settings) {
      const ok = spawnSync(settings.command ?? "gemini", ["--version"]).status === 0
      return ok ? { ready: true, detail: "Gemini is installed" } : { ready: false, detail: "Gemini isn't installed", fix: "install it" }
    },
    async run(r) {
      // r: model, dir, prompt, history, write, effort, schema, session, messages, settings, signal
      // Call r.onSession(id) once its own session id is known, and r.onUpdate(messages, usage)
      // after each step, so Ask saves progress. Resolve with {answer} or {error}, plus the
      // messages and usage.
    },
  },
  tools: [
    {
      name: "weather",
      description: "Today's weather for a city",
      parameters: { type: "object", properties: { city: { type: "string" } }, required: ["city"] },
      readonly: true,
      async run(args, { dir, signal }) {
        return "sunny"
      },
    },
  ],
}
```

- **name** uses lowercase letters, digits and dashes. It names the folder and the harness.
- **harness.run** runs one turn. If the harness missed earlier turns, `history` contains the
  conversation so far as text. Send it before the prompt. If the harness has a session to
  continue, `session` identifies it. Ask omits `prompt` when resuming a stopped turn.
  Stop when `signal` aborts. Honor `write`. A read-only task must not change anything. Restrict
  the agent to `dir` as far as it allows. Follow Ask's own harnesses and pass `*_API_KEY`
  variables only if `settings.env` sets them.
- **harness.status** says whether it can run here, and how to fix it if not.
- **harness.parent** is optional. It reads the calling conversation's ID from the environment
  the agent passes to commands. Ask uses the ID to limit `sessions` to that conversation.
- **tools** lists the tools to add to Ask's built-in loop. A tool with the same name as a
  built-in tool replaces it. Read-only tasks get only tools marked `readonly` and can run them
  in parallel. `run(args, context)` gets `context.dir`, the task's folder, and `context.signal`,
  which aborts when the task stops.
  Write tasks also get `context.sandbox`. Use its `command(script)` method for shell commands.
  It returns the program, arguments and environment needed to run the command in Ask's
  sandbox. The model receives the text the tool returns or the error it throws.

This extension replaces `search` with [ddgs](https://github.com/deedy5/ddgs). It requires
ddgs, which you can install with `pip install ddgs`.

```js
// ~/my-search/index.js; install with: ask install ~/my-search
import { execFileSync } from "node:child_process"

export default {
  name: "ddgs",
  tools: [
    {
      name: "search",
      description: "Search the web; returns results with their title, address and a snippet.",
      parameters: { type: "object", properties: { query: { type: "string" } }, required: ["query"] },
      readonly: true,
      async run({ query }) {
        const script = "import json, sys; from ddgs import DDGS; print(json.dumps(DDGS().text(sys.argv[1], max_results=8)))"
        const results = JSON.parse(execFileSync("python3", ["-c", script, String(query)], { encoding: "utf8" }))
        return results.map((r, i) => `${i + 1}. ${r.title}\n   ${r.href}\n   ${r.body}`).join("\n")
      },
    },
  ],
}
```
