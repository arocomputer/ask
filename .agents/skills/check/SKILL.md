---
name: check
description: Run Ask's checks and fix what they find.
disable-model-invocation: true
---

# Checks

Run `./x check` from the repository root. Fix failures starting with the narrowest stage: `./x fmt`, `./x types`, `./x lint`, `./x shell`, then `./x test <file>`. Run `./x workflows` when a workflow changes and `./x audit` when dependencies change.

Do not rebuild `src/sandbox/engine.cjs` unless the engine change is the point of the work. Keep each fix focused on the failure. Rerun every stage that failed and report what passed, what was skipped and any missing tool.
