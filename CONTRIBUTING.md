# Contributing

Run `./x setup` once, then `./x check` before a pull request. [Development](docs/contributing/development.md)
lists what you need and explains CI and releases. Use [the source map](src/README.md) to find
the code and [AGENTS.md](AGENTS.md) for the conventions.

Ask has one runtime dependency, no daemon and an engine independent of any particular coding
agent. Changes that simplify Ask are welcome. Give a clear reason for any added complexity.

Include one test for each behavior change. For a user-visible change, also add a line to
`CHANGELOG.md` under New, Improved or Fixed and update `docs/`.

When reporting an issue, include your operating system, what you ran, what you expected and
what happened. Include the output of `ask --version` and `ask doctor`. Redact private paths,
prompts and other sensitive details before sharing them.

By contributing you agree that your work is licensed under this project's Apache License 2.0 (section 5).
