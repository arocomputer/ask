---
name: tests
description: Use when writing, fixing or reviewing tests under test/ in Ask, including CLI, provider, sandbox and harness tests.
---

# Ask's tests

`./x test [file] [args]` runs the tests under Node and then Bun. With a file, it runs that file under both runtimes. Tests ignore your global Git configuration so test repositories do not pick up your filters or hooks.

## Rules

- Use the fake provider in `test/fake.ts`. Never call a network or a real model in a test.
- Add one focused test for each behavior change, in its area's file. Keep tests synthetic and remove temporary files before the test ends.
- Keep layer imports inside the order in `src/README.md`. `test/rules.test.ts` checks those rules, opening comments and Markdown links.
- Do not change request fields or remove old behavior without checking every agent that uses the request interface.
- Update `docs/` and `CHANGELOG.md` when a user-visible behavior changes. Run `./x test <file>` while iterating, then `./x check`.
