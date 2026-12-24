---
name: review
description: Review the current Ask change before a pull request.
disable-model-invocation: true
---

# Review

Review the current branch against `origin/dev`, including uncommitted files. Read the changed code and its tests. Look for bugs, missing tests, stale docs or changelog entries, broken rules in `AGENTS.md` or `test/rules.test.ts`, unnecessary complexity and accidental debug code.

Do not edit files. Report findings by file and line, strongest first, with a concrete failure or rule for each. If the change is clean, say so and name the checks you inspected.
