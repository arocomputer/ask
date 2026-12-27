---
name: develop
description: Use when running, debugging or changing Ask: the CLI, agent loop, Code Mode, sandboxes, harnesses or providers.
---

# Developing Ask

Read `AGENTS.md`, `src/README.md` and the relevant guide under `docs/` first. `src/README.md` follows a request through the code and lists the layers.

## Rules

- Use `./x setup` once per checkout and `./x check` before review. Run `bun src/cli.ts doctor` to check this checkout; `node src/cli.ts` works too. Set `ASK_HOME` to a scratch folder to keep a development build away from your own sessions.
- Ask has one runtime dependency, `@arocomputer/ai`. Only provider modules may import it. Other engine code imports Node built-ins and local modules, including the bundled evaluator.
- Keep one word per file and folder, with `.test` as the only suffix. `test/rules.test.ts` checks the layers, imports, opening comments and Markdown links.
- Keep the two shipped harnesses, Claude Code and Codex, in their own files. Other agents come as extensions.
- Change Code Mode's engine only when the engine changes: `./x engine` rebuilds `src/sandbox/engine.cjs`. Review the lockfile and license notices when you do.
- Grow by need. New request fields are free; changing or removing one breaks every agent that uses it.
- Document module purpose, public contracts and non-obvious reasons. Omit comments that repeat names or code, and update comments and docs the change touches.
- Keep solutions small: no daemon and no configuration beyond what a change needs.

## Commands

```sh
./x setup
./x check
./x format
./x test test/cli.test.ts
./x shell
./x workflows
./x audit
```

Report the focused commands you ran and any check or tool you skipped.
