# ask

Hands tasks to subagents. Agents send JSON requests on stdin; people run a few commands. ask runs
its own agent loop against model providers. TypeScript with one runtime dependency (`@arocomputer/ai`), on Node 24
or Bun.

## Commands

```sh
bun install --frozen-lockfile            # install the pinned client, development tools and pre-commit hook
bun run check                            # the typecheck (bun check)
bun run lint                             # bun lint; its rules are in bunfig.toml
bun run test                             # every test, under Node and then Bun
node --test test/cli.test.ts             # one area; --test-name-pattern="..." for one behavior
                                         # (the sandbox tests compile native/sandbox.c with cc)
bun src/cli.ts doctor                    # run this checkout (node src/cli.ts works too)
.github/release/release.sh vX.Y.Z        # prepare a changelog PR, then dispatch the checked main commit
sh .github/rulesets/check.sh             # compare main's live ruleset with .github/rulesets/main.json
```

`ask -h`, `ask COMMAND -h` and `ask -h requests` are the contract for commands and requests.

## Where things live

| Task | Start here |
| --- | --- |
| Handle CLI commands | `src/cli.ts` and `src/commands/` |
| Change the JSON interface | `src/sessions/protocol.ts` |
| Resolve a model | `src/providers/catalog.ts` and `src/sessions/models.ts` |
| Open a provider connection | `src/providers/client.ts` |
| Run a model turn | `src/agent/loop.ts` and `src/agent/tools.ts` |
| Run a separate coding agent | `src/harnesses/` |
| Change Linux confinement | `native/sandbox.c` and [sandbox design](docs/contributing/sandbox.md) |
| Exercise a command or provider | `test/cli.test.ts` and `test/fake.ts` |
| Package a release | `.github/release/` and [release guide](docs/contributing/releases.md) |
| Change how main is protected | `.github/rulesets/main.json`, then the same change on GitHub, then `check.sh` |

The [architecture guide](docs/contributing/architecture.md) maps import layers.
`test/` mirrors `src/`. A file can import from its own layer and those below it.
User guides live in `docs/` and contributor guides in `docs/contributing/`. The guides
`docs/README.md` links, in its order and under its `##` groups, and `CHANGELOG.md` go live on
aro.computer within minutes of reaching main (`.github/workflows/docs.yml`). Each guide starts with
`# Title`; a link must point at a file that exists, and a `#section` at one of its `##` headings,
or the site refuses the sync and keeps what it had.

Run `bun bench/run.ts list` to see the benchmark suites. Compare performance
before shipping changes to prompts, tools or the delegation skill. Benchmarks
spend quota and run separately from `bun run test`.

## Conventions

- Fewest moving parts. One shared provider dependency, no daemon, no configuration beyond what a change
  needs.
- One word per file and folder; `.test` is the only suffix.
- Only provider modules may import `@arocomputer/ai`. Other engine code imports Node built-ins and local modules. It ships two harnesses, Claude
  Code and Codex, and how each is run lives in its own file (`src/harnesses/claude.ts`, `src/harnesses/codex.ts`);
  other agents come as extensions. `test/rules.test.ts` checks these.
- Grow by need: a new tool, request field or setting only when a real use needs it. New request
  fields are free; changing or removing one breaks every agent that uses it.
- Document module purpose, public contracts and non-obvious reasons. Omit comments that repeat
  names or code. Update the comments and docs a change touches.
- One focused test per behavior change, in its area's file. Never call a network or a real model
  in a test.
- A user-visible change gets a `CHANGELOG.md` bullet under `## Unreleased`, in its `### New`,
  `### Improved` or `### Fixed` list (the shape is at the top of that file), and an update to
  `docs/`.
- Never choose a version number or release on your own. Before running
  `.github/release/release.sh`, in either step, or pushing a tag, ask the owner which version to
  release and wait for their go-ahead. Suggest a number if you like, but the owner decides.

## Skills

Run [decomment](.agents/skills/decomment/SKILL.md) explicitly before review to
trim the diff's comments and check the code behind them. Use `$decomment` in
Codex. Edit skills in `.agents/skills/`. Claude Code reads skills only from `.claude/skills`, which this repository
doesn't keep. `CLAUDE.md` links to this file.
