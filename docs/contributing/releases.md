# Releases

A release is a `vX.Y.Z` tag (without leading zeros) on a commit with successful push CI on
main. Everything after the tag is automatic. A `vX.Y.Z-rc.N` tag is a pre-release: it gets the
same checks and archives, is marked as such on GitHub, and neither "latest" nor the Homebrew
formula move to it. Release scripts live in `.github/release/`.

## The notes

`CHANGELOG.md` is the record. A change lands as a bullet under `## Unreleased`, in its
`### New`, `### Improved` or `### Fixed` list. The section's first line is the release's title,
and an optional paragraph after it says what the release is about; the comment at the top of
the file gives the shape. The release's section becomes its GitHub release notes, and
aro.computer/ask/changelog shows every section, Unreleased included, with each list in its own
colour, so a section that strays from the shape shows wrongly there.

## Cutting one

The owner decides the version. Whoever cuts the release, a person or an agent, confirms the
number with the owner before either step below.

From a clean, up-to-date main checkout, with git and the authenticated GitHub CLI (`gh`)
installed. Choose a tag that has not been released:

```sh
tag=v0.1.0                  # replace with the version the owner chose
.github/release/release.sh "$tag"   # opens a PR naming CHANGELOG.md's Unreleased section
# Merge the PR, then update your main checkout before running it again.
git pull --ff-only
.github/release/release.sh "$tag"   # checks CI passed on main, then dispatches Actions with that SHA
```

The first run requires exactly one nonempty Unreleased section and leaves a fresh, empty
Unreleased heading above the release notes. The second requires exactly one nonempty section
for the tag. If main advances between the CI check and dispatch, Actions refuses to tag it;
update main, wait for its push CI, and retry. Existing tags and release branches are rejected.

`.github/release/release.sh --dry-run vX.Y.Z` runs the same validation and then builds and verifies the
archives and the formula for that commit in Actions, tagging and publishing nothing. Use it to
rehearse a release or to check that the pipeline still works.

## What the tag runs

`.github/workflows/release.yml` creates the tag after checking main, the changelog, and CI, with
Aro's shared [`release/tag`](https://github.com/arocomputer/actions/tree/main/release) action. The
tag starts the build and publication jobs. Tagging runs as `thearobot`, Aro's machine account,
with `BOT_TOKEN` from the `Automations` environment, which only main can use; a tag pushed with
the workflow's own token would not start the release. Everything that publishes runs in one job
in the `Release` environment, which only `v*` tags can use and which waits for the owner's
approval. `Release` holds its own copy of `BOT_TOKEN`, for the Homebrew tap.

1. **check**: the stable tag is on main, its exact commit passed main push CI, and
   `CHANGELOG.md` has exactly one nonempty section for it; the typecheck, the tests under Node
   and Bun, ShellCheck and actionlint.
   Maintainer-pushed tags pass the same gates.
2. **release**: `.github/release/package.sh` compiles ask with Bun into one file for macOS and
   Linux (arm64 and amd64), in archives named `ask_vX.Y.Z_OS_ARCH.tar.gz`, with the version
   from the tag. Each binary embeds the pinned QuickJS Wasm evaluator; archive validation
   executes a script with the host binary. The Linux archives also hold `ask.sandbox`, which `zig cc` compiles statically
   from `native/sandbox.c` for each architecture into `native/build/`, where `npm run build`
   picks it up for the npm package; the workflow installs zig with `pip install ziglang`.
   The archives and `checksums.txt` receive build provenance; the GitHub release uses the
   changelog section as its notes. The generated formula must pass Ruby syntax checking
   before publication. `npm pack` makes the npm package at the tag's version, which gets
   provenance and goes on the GitHub release with the archives. Then the shared `release/npm`
   action publishes that same file to npm, under `next` for a pre-release; rerunning the job
   after a publish is safe. npm trusts the workflow through
   [trusted publishing](https://docs.npmjs.com/trusted-publishers), so there is no npm token,
   and adds provenance itself. The package's trusted publisher on npmjs.com names
   `arocomputer/ask`, `release.yml` and the `Release` environment, which allows only `v*` tags;
   a publish from anything else is refused. Finally the shared `release/formula` action
   regenerates `Formula/ask.rb` in Aro's tap,
   [arocomputer/homebrew-tap](https://github.com/arocomputer/homebrew-tap), from
   `.github/release/formula.sh`, and pushes it to the tap's main, where the tap's own check
   installs and tests it on macOS and Linux. It leaves the formula alone for a tag that isn't
   GitHub's latest stable release (a pre-release never is), checking before generating and
   again before pushing. If the tap's main moves meanwhile, the push fails; rerun the job. An
   unchanged formula needs no commit.
3. **install**: a real `install.sh` install of the release on both systems, then an install
   from npm.

## Checking without publishing

CI runs the typecheck and the tests under Node and Bun on Linux and macOS, ShellCheck on the
scripts, actionlint on the workflows, and the real packaging and formula scripts. To package
locally, from the repository root, with Bun and npm on PATH:

```sh
out=$(mktemp -d)
.github/release/package.sh v0.0.0 "$out"
.github/release/formula.sh v0.0.0 "$out/checksums.txt" > "$out/ask.rb"
ruby -c "$out/ask.rb"
rm -rf "$out"
```

Packaging requires an empty output directory so stale assets cannot be published. It sets the
version in `package.json` for the build and restores it after, verifies that each archive
contains only the executable `ask` and `LICENSE` (Linux archives also the sandbox's
`ask.sandbox`, `ask.bwrap` and `ask.sandbox.sources.tar.gz`), compares extracted contents, checks each
binary's system and architecture by its file type, runs `--version` only for the host's, and
checks all four SHA-256 entries. Formula generation requires one valid checksum per exact
archive name and rejects invalid input before emitting Ruby. None of this needs GitHub
credentials or publishes anything.

## Where people get it

- `curl -fsSL https://raw.githubusercontent.com/arocomputer/ask/main/install.sh | sh`: `install.sh` from main, which downloads
  the latest release and checks its checksum.
- `brew install arocomputer/tap/ask`: from Aro's tap.
- `npm install -g @arocomputer/ask`: from npm, published by the release workflow.
