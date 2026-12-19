# Extensions

An extension can give Ask another tool, replace a built-in tool or run tasks with a
different coding agent. Extensions run with your account’s permissions. Review their
code before installing them, including anything that runs when the module loads.

## The agent skill

To hand tasks to Ask from Claude Code, Codex or OpenCode,
[install the skill](agents.md#the-agent-skill). No custom extension is needed.

## What a harness can reach

The shipped agents have [different permissions](agents.md#what-a-harness-can-reach).
A third-party harness is responsible for enforcing its own boundaries.

## Changing how a harness runs

You can [change the command, arguments and environment](agents.md#changing-how-a-harness-runs)
for an installed harness in `config.json`. Treat overrides as executable code.

## Turning tools off, and replacing them

Ask’s built-in loop gives a subagent `read`, `list`, `grep`, `git`, `fetch` and `search`, plus
`write`, `edit` and `shell` in a write task. `ask tools` lists them, where each comes from, and whether
it is on. In [Code Mode](sessions.md#code-mode) the same tools are what a script can call;
`execute` itself is the interface, not a tool to turn off.

```sh
ask tools               # every tool, built-in or from an extension
ask tools off shell     # write tasks edit files but run no commands
ask tools on shell
```

Turning one off sets it to `false` under `"tools"` in `~/.ask/config.json`, which you can also
edit. An extension's tool with a built-in's name replaces the built-in, so an extension can
swap Ask’s `search` for another engine, or `fetch` for one that renders pages. A read-only task
only takes read-only tools, so a replacement for `read`, `list`, `grep`, `git`, `fetch` or
`search` must say `readonly: true`. These are tools for Ask’s built-in loop. Claude Code and Codex use their
own.

Callers can also narrow access for one task with the [request's `tools` list](requests.md#start).
For [Code Mode](sessions.md#code-mode), tool authors can put fields on a tool's result: name them in `structured`, as a type like
`"{ rows: object[], total: number }"`, and when `run` receives `format: "json"` return JSON
`{ text, data }` with the text the result prints as and an object holding those fields. Code Mode
decodes it inside the sandbox. A `paths` field makes the result the array of those paths in a
script, and `scripting` is a sentence shown only in the Code Mode catalog. Keep the default
text response: it is what a model calling the tool directly sees.

## Installing an extension

```sh
ask install ./my-harness
ask install https://github.com/someone/ask-gemini
```

An extension is a folder or a Git repository. Ask clones a repository, loads it to check it, then copies
it to `~/.ask/extensions/NAME` (made only when the first extension is installed). Installing it
again updates it. `ask remove NAME` deletes it. An extension runs as part of Ask, with your
permissions, so install only ones you trust. One that fails to load, or takes over ten seconds,
is skipped, and `ask doctor` says why.

## Writing an extension

An extension is an ES module, `index.js` or `package.json`'s `"main"`, whose default export
names it and adds a harness, tools for Ask’s built-in loop, or both. It is loaded as it is, so it
imports only Node's built-ins and its own files. Bundle anything else. For TypeScript, the
`Extension`, `Harness` and `Tool` types come from `@arocomputer/ask` as a development
dependency.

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
- **harness.run** runs one turn. `history`, when given, is the conversation so far as text, for
  a harness that wasn't part of it. Send it before the prompt. `session` is the harness's own
  session to continue, when there is one. `prompt` is absent when a stopped turn is resumed.
  Stop when `signal` aborts. Honor `write`. A read-only task must not change anything. Keep the
  agent to `dir` as far as it allows, and, as Ask’s own harnesses do, don't pass `*_API_KEY`
  variables on unless `settings.env` sets them.
- **harness.status** says whether it can run here, and how to fix it if not.
- **harness.parent**, optional, reads the calling conversation's id from the environment a
  command run by that agent gets, so ask can scope `sessions` to it.
- **tools** are added to Ask’s built-in loop. One with a built-in's name replaces it. Read-only
  tasks get only tools marked `readonly`, and may run those in parallel. `run(args, context)`
  gets `context.dir`, the task’s folder, and `context.signal`, which aborts when the task stops.
  Write tasks also get `context.sandbox`, whose `command(script)` gives the program, arguments
  and environment that run a shell command in Ask’s sandbox. A tool that runs commands should
  use it. It returns the text the model sees. What it throws reaches the model as an error.

For example, an extension that replaces `search` with [ddgs](https://github.com/deedy5/ddgs),
for people who have it installed (`pip install ddgs`).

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
