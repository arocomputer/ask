# The sandbox

## Linux distribution and platform checks

Linux releases carry separate static `ask.sandbox` and `ask.bwrap` executables. The latter is
bubblewrap 0.13.1 with libcap 2.78 (BSD-3-Clause licensing option), without setuid or optional
SELinux integration. `.github/release/bubblewrap.sh` verifies pinned source digests and builds
x64/arm64 using Zig. `ask.sandbox.sources.tar.gz` ships upstream archives, license notices and
`build.sh`; extract it and run `sh build.sh OUTPUT .` on Linux with Zig, make, cc and Python 3
installed to rebuild without downloading upstream sources. Homebrew stores this archive in
the formula's shared-data directory; the shell installer keeps it beside the binaries.

Discovery tries bundled helpers before system `bwrap` candidates, probes the same namespace/root
setup used by commands, and pins the successful executable. Bundling cannot supply missing kernel
Landlock support or override namespace restrictions imposed by the host.

The follow-up suite passed under Node and Bun on Debian 13 / Linux 6.12 x64 and macOS 27.2 arm64.
Tests cover concurrent directory/symlink replacement, runtime Git hard-link creation, discovering
repositories created after a turn starts, and scratch cleanup after failed preparation. Release
archives built for all four targets; Linux x64 binary and npm confined reads were exercised.
Cross-compilation alone does not validate execution on Linux arm64 or macOS x64.

Hosted CI run `42188894263` passed Ubuntu 22.04, macOS 15 and Windows Server 2025's WSL2 with Ubuntu,
alongside the required Linux/macOS jobs. WSL tests run as an ordinary Linux user on the distro
filesystem and require working confinement before tests start. These results cover the hosted
images, not every WSL kernel or Windows-mounted filesystem. Performance methodology and measurements are
in [bench/README.md](../../bench/README.md).

## Boundary

The following boundary is enabled by default. Config-only `"sandbox": false` disables OS
confinement for new turns; the choice is persisted per turn, and older turns default to enabled.
Disabled task tool execution retains child processes, credential environment filtering, cancellation
and output limits, but allows normal account access. Shipped harnesses honor the same choice;
extensions receive `Run.sandbox`. The bundled `ask.sandbox` is a short-lived helper, not a service.

ask confines commands and built-in filesystem tools, not provider requests. The parent agent
holds credentials and talks to providers; filesystem tools run in separate credential-free
processes with bounded output and a two-minute timeout. Read-only tools receive no workspace
write grant. A turn's `read`, `list` and `grep` calls share one such process, because starting it
takes about 80 ms and the sandbox only about 3. It takes one call at a time; a call made while it is
busy, `git` (which can run a repository's filters) and every write get their own process. A
cancelled or timed-out read ends the shared process, and it always ends with the turn. Fetch and search run in the parent with public-address checks.

Code Mode, an opt-in setting, always starts a credential-free QuickJS/Wasm child, even with `"sandbox": false`. It
has a fresh read-only scratch directory, only the runtime and loader files it needs, no task
directory or Git grants, and no network. Source and npm launches copy just the evaluator and
its dependencies into scratch instead of granting reads on the install tree. The compiled CLI
uses its internal `__execute` entry point. A bounded JSON-lines bridge carries capability requests
and replies; only the parent dispatches tools. JavaScript never receives host handles, imports,
timers or raw network access. The child has a fresh 32 MiB guest heap and 1.5 seconds of cumulative
guest execution time; the parent caps script wall time at 620 seconds to preserve the ten-minute
shell limit and stops it sooner when the turn is cancelled. A pending nested action can be
interrupted, but a completed side effect is not rolled back.

## Enforcement

- **Linux:** bundled bubblewrap (or a working system copy) creates a read-only root, writable task/scratch mounts, read-only
  mounts over existing Git metadata, private PID/IPC/network namespaces and a private `/dev`.
  Inside that view, the bundled `ask.sandbox` applies Landlock read/write grants and seccomp.
  An actual namespace probe must succeed; installation alone is insufficient. No privileged
  setup is performed by ask. Without these prerequisites, confined tools fail closed.
- **macOS:** Seatbelt starts with deny-default and grants system/toolchain/task reads explicitly.
  The root directory itself is readable because dyld needs it; this does not grant descendants.
  Paths are canonicalized to handle `/tmp` versus `/private/tmp`. Git metadata writes and
  removal of its ancestors are denied. A Seatbelt launch probe must succeed.
- Both platforms disable command networking, preserve only basic environment settings, and
  use private scratch HOME/TMPDIR. Before Landlock ABI 9, Unix sockets are disabled outright;
  process pools that require them should use one worker.

Git metadata protection covers regular, nested and linked repositories discovered at setup
(those inside `node_modules` aside),
including configuration files included from within the workspace. Missing or symlinked writable
include paths, symlinked `.git` entries and hardlinked metadata files are refused; Git's
objects may be hard links, as a local clone makes them. Staging and committing are
deliberately unavailable. Cleanup removes scratch only, never restores repository state.
This avoids the old cleanup race with concurrent tasks or user edits.

Source/npm builds use `src/files.ts` as the filesystem child entry point; compiled binaries
use `__tool`. The installation code and runtime are readable by that child. The child exposes
only read/list/grep/git/write/edit and an internal instruction loader; provider credentials are never passed to it. Shell commands
also require a sandbox even when tools are used through the library API.
Project instruction loading uses the same child boundary, rooted at the repository so parent
instructions remain available. The exported `instructions()` helper is asynchronous. Prompt
construction reads branch identity but never runs Git status or working-tree filters.

Claude Code and Codex run their own sandbox implementations. Extensions are trusted code in
the parent process and are not made safe by the built-in tool boundary.

## Limits and outstanding validation

This is not a VM and does not protect against kernel exploits. Files in granted task/system/
toolchain directories are readable; secrets inside the task folder remain accessible to shell.
File tools retain path checks, but these are not race-free capability-based opens: the OS
boundary, including its runtime/system read grants, is the security backstop. Narrowing those
reads further requires descriptor-relative operations or a dedicated minimal filesystem helper.

Concurrent host modification during policy construction, pre-existing
aliases, newly created repositories and Git operations outside the sandbox still require review.
Do not infer complete security or PR readiness from passing regression tests. Platform coverage
and decisions are tracked in [security.md](security.md).

There is no dormant command proxy: only fetch/search retain the public-address checks.

## References

- [Landlock](https://docs.kernel.org/userspace-api/landlock.html)
- [Bubblewrap](https://github.com/containers/bubblewrap)
- [Codex Linux implementation](https://github.com/openai/codex/blob/faeb379646bdbad016e11f7c9ca91113cad4bc9d/codex-rs/linux-sandbox/src/bwrap.rs)
- [Codex Seatbelt implementation](https://github.com/openai/codex/blob/faeb379646bdbad016e11f7c9ca91113cad4bc9d/codex-rs/sandboxing/src/seatbelt.rs)
