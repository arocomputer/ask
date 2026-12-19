# Contributing

Smallness is the point: one runtime dependency, no daemon, and an engine that knows nothing about
any particular coding agent. A change that makes ask simpler is welcome; one that adds a moving
part needs a strong reason.

Run `./x setup` once, then `./x check` before a pull request. [Development](docs/development.md)
lists what you need and how CI and releases work, [the source map](src/README.md) says where
everything lives, and [AGENTS.md](AGENTS.md) has the conventions.

A behavior change comes with one test for it. A user-visible change also gets a line in
`CHANGELOG.md`, under New, Improved or Fixed, and an update to `docs/`.

To report an issue, include your operating system, what you ran, what you expected, and what
happened, with the output of `ask --version` and `ask doctor`; redact private paths, prompts and
other sensitive details before sharing them.

By contributing you agree that your work is licensed under this project's Apache License 2.0 (section 5).
