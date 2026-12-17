# Install Ask

On macOS and Linux, the installer and Homebrew include the runtime. If you have
Node.js 24 or newer, you can also use [npm](#npm). Choose one method, then
[connect a model](#set-up).

Coming from the Go version? [Check your settings and old sessions](migration.md)
before upgrading.

## The installer

```sh
curl -fsSL https://raw.githubusercontent.com/arocomputer/ask/main/install.sh | sh
```

The installer checks the macOS or Linux release against `checksums.txt` and puts
`ask` in `~/.local/bin`. It supports Intel and ARM. On Linux it also installs
the sandbox helpers and `ask.sandbox.sources.tar.gz` with sources, licenses and
an offline rebuild script. It leaves your shell files alone.

To choose a release and install directory, replace the example version below
with a published tag.

```sh
curl -fsSL https://raw.githubusercontent.com/arocomputer/ask/main/install.sh | sh -s -- --version v1.0.0 --dir ~/bin
```

`ASK_INSTALL_DIR` and `ASK_VERSION` do the same as `--dir` and `--version`. The script is
[`install.sh`](../install.sh) in Ask’s repository. Run it again to update.

## Set up

1. Run `ask --version`. If your shell can’t find Ask, check that the install directory
   is on your `PATH` and open a new terminal.
2. Run `ask settings`. Choose **Connect a provider**, follow the prompts and pick
   a default model. See [Settings](settings.md) for other ways to connect.
3. Run `ask doctor`. Look for a working model, sandbox and background worker.
   If a check fails, follow its suggestion and run the check again.

Once those checks pass, [send your first request](first.md).

## Homebrew

Ask is in [Aro’s Homebrew tap](https://github.com/arocomputer/homebrew-tap).

```sh
brew install arocomputer/tap/ask
```

Each release updates the formula, so `brew upgrade ask` brings the latest.

If you installed Ask from its own repository’s tap before, `brew update` tells you it has moved.
Move it over with:

```sh
brew tap arocomputer/tap
brew trust arocomputer/tap/ask
brew reinstall ask
```

## npm

```sh
npm install -g @arocomputer/ask
```

The same package is a library. The function in `import { handle } from "@arocomputer/ask"` takes the requests
described in [Requests](requests.md) and returns the same responses.

## By hand

Download `ask_VERSION_OS_ARCH.tar.gz` for your system and `checksums.txt` from
[Releases](https://github.com/arocomputer/ask/releases/latest), check the archive's SHA-256
(`sha256sum` on Linux, `shasum -a 256` on macOS), extract it and put `ask` on your `PATH`. Each
archive's build provenance can be verified with
`gh attestation verify ask_VERSION_OS_ARCH.tar.gz -R arocomputer/ask`.
On Linux, keep both helper executables beside `ask` and retain the source/license archive.

## System requirements

Git lets Ask create worktrees and report changed files. The system `ps` command
(`procps` on minimal Linux images) lets Ask identify workers before stopping or
restarting them. Ask refuses to guess when it can’t verify a worker.

macOS uses Seatbelt. Linux needs Landlock and working unprivileged user namespaces.
Linux releases include `ask.sandbox` and a static, non-setuid copy of bubblewrap
0.13.1 as `ask.bwrap`. If host policy blocks that copy, Ask checks system copies on
`PATH` with the same probe. A source checkout without built helpers needs system
bubblewrap and a C compiler.

`ask doctor` checks availability. It leaves host security settings alone. When the
sandbox is enabled, built-in tasks require working confinement.

## Removing Ask

If you installed the agent skill, run `ask remove skill` with the same `ASK_HOME` before
removing the binary or its package. This restores native delegation settings changed by
`ask install skill --prefer-ask` and removes the installed skill without deleting
sessions or worktrees. See [the agent skill](agents.md#the-agent-skill).

## Where Ask keeps things

Ask creates these files as needed. Set `ASK_HOME` to change the root directory.

```text
~/.ask/
├── config.json      your default model, chosen models and timeout
├── auth.json        pasted provider keys, mode 0600
├── cache/           the model catalog, safe to delete
├── sessions/        one folder per session (see sessions.md)
├── skill/           receipts for native delegation settings changed by Ask
└── worktrees/       the checkouts worktree tasks work in
```
