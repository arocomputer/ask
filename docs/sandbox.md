# The sandbox

What ask's sandbox protects, how, and where it stops. [Permissions](permissions.md) is the guide
for people using ask.

## Threat model

The parent process holds credentials and talks to providers. A task's commands and file tools run
in child processes without those credentials, under an operating-system policy. The boundary is
what the policy lets them read and write: the task's folder, private scratch space, and the system
and toolchain folders commands need.

Fetch and search run in the parent and refuse addresses that aren't public. Extensions, harness
configuration and your other processes are trusted: another program running as you can change
ask's binaries or settings before a launch. Claude Code and Codex use their own sandboxes.

This isn't a virtual machine and doesn't protect against kernel exploits. Secrets inside the task's
folder stay readable to its commands.

## What is confined

- **Reads.** `read`, `list` and `grep` share one process for a turn, because starting it takes about
  80 ms and the sandbox only about 3. It takes one call at a time and ends with the turn, or when a
  read is cancelled or times out. `git`, which can run a repository's filters, and a read made
  while that process is busy get their own.
- **Writes and commands.** Each gets its own process. Read-only tools get no write access to the
  task's folder.
- **Code Mode.** Scripts run in a QuickJS child with no files, network, timers or host objects,
  even with `"sandbox": false`. Only the parent runs tools, over a bounded message pipe. A script
  gets 32 MiB of memory, 1.5 seconds of running time and 620 seconds overall. Cancelling
  one doesn't undo what its tools already did.

Commands have no network. They get basic environment settings and a private home and temporary
folder. Output is bounded.

`"sandbox": false`, in `config.json` only, removes the boundary for new turns and is recorded on
each one. Credentials are still kept out of the environment and output limits still apply.

## Linux

Bubblewrap builds the view: a read-only root, the writable folders, read-only mounts over existing
Git metadata, private process, IPC and network namespaces, and a private `/dev`. Inside it,
`ask.sandbox` (`native/sandbox.c`) applies Landlock read and write rules and a seccomp filter. Both
are needed: Landlock can't make `.git` read-only inside a writable folder, and bubblewrap isn't a
policy by itself. Before Landlock ABI 9, Unix sockets are refused.

Releases carry both programs, built statically by `scripts/release/bubblewrap.sh` from pinned
sources, without setuid. ask tries its own copies before the system's `bwrap`, tests the namespaces
a command will need, and uses the one that worked. Nothing can supply a kernel without Landlock or
user namespaces; confined tools then refuse to run. `ask.sandbox.sources.tar.gz` holds the sources,
licenses and `build.sh` to rebuild them: `sh build.sh OUTPUT .`.

## macOS

Seatbelt starts from deny and grants the system, toolchain and task folders. The root folder itself
is readable because the loader needs it, which grants nothing below it. Paths are resolved first,
so `/tmp` and `/private/tmp` agree. Writing Git metadata or removing the folders above it is denied.

## Git metadata

A task can't stage, commit or change a repository's configuration. This covers the task's
repository, linked worktrees, nested repositories (except inside `node_modules`) and configuration
files they include. Symlinked `.git` entries, hard-linked metadata and writable include paths that
are missing or symlinked are refused. Git's objects may be hard links, as a local clone makes them.

Protection happens while a command runs; ask never restores a snapshot afterwards, which could undo
your own edits. Its own Git calls turn off hooks and fsmonitor, hash raw files, and refuse to
create a worktree where a checkout filter or conditional include would run.

## Known limits

- File tools check paths before opening them, so another process could swap a path in between. The
  operating-system policy is what holds in that case.
- A repository created by a command while it runs isn't protected until the next command.
- Edits you make while a policy is being built aren't frozen.
- CI tests Ubuntu, macOS and Ubuntu under WSL2. Other distributions and kernels may differ.

## Compared with Codex

Compared at commit `8aedba0` (2026-12-19). Codex also uses bubblewrap and seccomp on Linux and
Seatbelt on macOS, and confines its own file tools.

- **Taken from it:** the shared reader, a private IPC namespace, refusing `request_key`, and denying
  the macOS calls that change a file through a read-only descriptor. ask also refuses `keyctl` and
  `add_key`.
- **Stricter here:** Codex lets commands read the whole disk and write `/tmp` by default. ask hides
  the home folder, gives each task its own temporary folder and protects nested repositories.
- **Stricter there:** Codex makes a project's `.agents`, `.codex` and `.aws` read-only. ask leaves
  them writable, since tasks are asked to edit them and the changes show in the diff.

## References

- [Landlock](https://docs.kernel.org/userspace-api/landlock.html)
- [Bubblewrap](https://github.com/containers/bubblewrap/blob/main/README.md)
- [macOS `fcntl` commands](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/fcntl.h)
- [Codex on Linux](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/linux-sandbox/src/bwrap.rs)
  and [on macOS](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/sandboxing/src/seatbelt.rs)
