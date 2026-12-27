# Development

You need Node 24 or newer, the Bun version in `.bun-version`, Git, ShellCheck and, on Linux, a C
compiler and bubblewrap for the sandbox tests.

```sh
./x setup                        # dependencies and Git hooks, once per checkout
bun src/cli.ts doctor            # run this checkout; node src/cli.ts works too
./x test test/cli.test.ts        # one test file, under both runtimes; --node or --bun first for one
./x check                        # everything, before a pull request
```

`./x help` lists every command, and CI runs the same ones. Set `ASK_HOME` to a scratch folder to
keep a development build away from your own sessions.

The tests use a fake provider and never call a network or a real model. `./x test` ignores your
global Git configuration, so test repositories don't pick up your filters or hooks.

[The source map](../../src/README.md) lists the modules and their import rules.
See [the sandbox](sandbox.md) and [terminal design](terminal.md) for design details.

## CI

Every pull request runs `lint` and `audit`, and whichever of these its changes call for:

- `unit` on the newest Linux and macOS, under Node and Bun side by side, for code and for prose.
  The tests check the prose's links.
- `e2e` on the oldest supported Linux and macOS, for code.
- `e2e (wsl)` when the sandbox changes.
- `build` when what a release ships changes.

The `plan` job's rules in `.github/workflows/ci.yml` decide, and a path no rule matches runs
everything. `ci` passes only when every job the change called for did, and dev requires it along
with `workflows` and `secrets`.
If you change dev's ruleset in `.github/rulesets/dev.json`, make the same change on GitHub, then
run `sh .github/rulesets/check.sh`.

## Code Mode's engine

Run `./x engine` to rebuild `src/sandbox/engine.cjs` from pinned development dependencies.
Rebuild it only to change the engine, and review the lockfile and license notices when you do.

## Packaging

`./x package` builds the four archives, the npm package and the Homebrew formula without
publishing them. CI and the release run the same script. It needs Zig (or
`pip install ziglang`), npm and Ruby. It checks the archives' contents and checksums and each
binary's system and architecture. It runs only the binary built for this machine.

## Releasing

A release is a `vX.Y.Z` tag on a commit that passed push CI on dev. Omit leading zeros.
The tag starts the build. Publishing requires the owner's approval.

A `vX.Y.Z-rc.N` tag marks a pre-release. It gets the same checks and archives. GitHub marks
it as a pre-release. Neither "latest" nor the Homebrew formula changes. The release scripts
are in `scripts/release/`.

### The notes

Add each change to `CHANGELOG.md` under `## Unreleased`, in the `### New`, `### Improved` or
`### Fixed` list. The section's first line is the release title. You can follow it with a short
paragraph about the release. Use the format in the comment at the top of the file.

The release section becomes the GitHub release notes. The page at aro.computer/ask/changelog
shows every released section. Unreleased changes stay in this repository until they ship.
The site rejects other formats, which stops the sync.

### Cutting one

1. The owner chooses the version. On GitHub, open Actions, **release**, **Run workflow** and type it,
   or run `gh workflow run release.yml -f tag=vX.Y.Z`. A pull request opens that moves the
   Unreleased notes under that version.
2. Merge the pull request to release that version. Once CI passes on dev, the workflow tags
   and builds it.
3. Approve the `publish` job, which waits in the `Release` environment before anything goes out.

To include changes merged after the pull request opened, run step 1 again with the same version. CI
builds the same archives, formula and npm package on the pull request as it does for the release.
If tagging fails, rerun the failed job. Never move or delete a tag. Use a new version for fixes.

### What the tag runs

`.github/workflows/release.yml` opens the pull request and creates the tag with Aro's shared
[release actions](https://github.com/arocomputer/actions/tree/main/release). Both steps run as
`thearobot`, Aro's machine account, with `BOT_TOKEN` from the `Automations` environment.
Only dev can use that environment. A tag pushed with the workflow's own token wouldn't
start the release.

The tag starts the build and publication jobs. A single job publishes everything in the
`Release` environment. Only `v*` tags can use it, and it requires the owner's approval.
`Release` holds its own copy of `BOT_TOKEN` for the Homebrew tap. After the build, a comment
on the release pull request links to the approval. The comment then shows where to get
the release or what failed.

1. **verify** checks that the stable tag is on dev and its exact commit passed dev push CI.
   It checks that `CHANGELOG.md` has exactly one nonempty section for the tag and runs
   `./x check`. The same checks apply to tags pushed by maintainers.

   Before approval, `scripts/release/package.sh` builds everything for publication. Bun compiles
   Ask into one file for each combination of macOS or Linux and arm64 or amd64. The archives
   use the name `ask_vX.Y.Z_OS_ARCH.tar.gz` and the version from the tag. Each binary embeds
   the pinned QuickJS Wasm evaluator. Archive validation runs a script with the host binary.

   The Linux archives also include `ask.sandbox`. For each architecture, `zig cc` compiles it
   statically from `native/sandbox.c` into `native/build/`. The workflow installs Zig with
   `pip install ziglang`. The `npm run build` step includes the helper in the npm package.
   `npm pack` makes the package at the tag's version. The generated formula must pass Ruby
   syntax checking.

2. **publish** adds build provenance to the archives, the npm package and `checksums.txt` after
   approval. It publishes them on GitHub with the changelog section as the release notes.
   The shared `release/npm` action publishes the same package to npm, under `next` for a
   pre-release. You can rerun the job safely after publication.

   npm uses [trusted publishing](https://docs.npmjs.com/trusted-publishers) and adds provenance
   itself. The workflow needs no npm token. The package's trusted publisher on npmjs.com
   specifies `arocomputer/ask`, `release.yml` and the `Release` environment, which allows only
   `v*` tags. npm refuses publication from any other source.

   The shared `release/formula` action puts the formula on main in Aro's tap,
   [arocomputer/homebrew-tap](https://github.com/arocomputer/homebrew-tap). The tap's check
   installs and tests it on macOS and Linux. The action checks that the tag is GitHub's latest
   stable release both at the start and before pushing. It skips pre-releases and older tags.
   If the tap's main changes in the meantime, the push fails. Rerun the job. An unchanged
   formula needs no commit.

3. **install** installs the release with `install.sh` on both systems, then installs it from npm.

## Where people get it

- `curl -fsSL https://get.aro.computer/ask/install.sh | sh`: `install.sh` from dev, which downloads
  the latest release and checks its checksum.
- `brew install arocomputer/tap/ask`: from Aro's tap.
- `npm install -g @arocomputer/ask`: from npm, published by the release workflow.
