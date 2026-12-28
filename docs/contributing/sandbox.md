# The sandbox

See [Permissions](../permissions.md) to choose what a task can access.

## Threat model

The parent process holds credentials and talks to providers. A task's commands and file tools run
in child processes without those credentials, under an operating-system policy. The policy
limits access to the task's folder, private scratch space and the system and toolchain folders
commands need.

Fetch and search run in the parent and refuse addresses that aren't public. Extensions, harness
configuration and your other processes are trusted. Another program running as you can change
Ask's binaries or settings before a launch. Claude Code and Codex use their own sandboxes.

This isn't a virtual machine and doesn't protect against kernel exploits. Secrets inside the task's
folder stay readable to its commands.

## What is confined

- **Reads.** `read`, `list` and `grep` share one process for a turn, because starting it takes about
  80 ms and the sandbox only about 3. The process handles one call at a time. It exits when
  the turn ends or a read is cancelled or times out. A `read` or `list` that starts while the
  process is busy waits for it. A `grep` gets its own process then, since a search can be long,
  and so does `git`, which can run a repository's filters.
- **Writes and commands.** Each runs in its own process. Read-only tools can't write to the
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

Bubblewrap mounts a read-only root and writable folders. It mounts existing Git metadata
read-only. It provides private process, IPC and network namespaces and a private `/dev`.
Inside those namespaces, `ask.sandbox` (`native/sandbox.c`) applies Landlock read and write rules
and a seccomp filter. Landlock can't make `.git` read-only inside a writable folder. Bubblewrap
alone doesn't enforce the full policy. Before Landlock ABI 9, the sandbox blocks Unix sockets.

Releases include static builds of both programs from pinned sources, without setuid.
`scripts/release/bubblewrap.sh` builds bubblewrap. Ask tries its own copies before the system's
`bwrap`. It tests the namespaces a command needs and uses the copy that passed. Confined tools
refuse to run if the kernel lacks Landlock or user namespaces. `ask.sandbox.sources.tar.gz`
contains the sources, licenses and `build.sh`. To rebuild, run `sh build.sh OUTPUT .`.

## macOS

Seatbelt starts from deny and grants the system, toolchain and task folders. The root folder itself
is readable because the loader needs it, which grants nothing below it. Paths are resolved first,
so `/tmp` and `/private/tmp` agree. Writing Git metadata or removing the folders above it is denied.

## Git metadata

A task can't stage, commit or change a repository's configuration. This covers the task's
repository, linked worktrees, nested repositories (except inside `node_modules`) and configuration
files they include. Symlinked `.git` entries, hard-linked metadata and writable include paths that
are missing or symlinked are refused. Git's objects may be hard links, as a local clone makes them.

Ask protects Git metadata while a command runs. It never restores a snapshot afterwards because
that could undo your edits. Ask's own Git calls turn off hooks and fsmonitor, hash raw files and
refuse to create a worktree where a checkout filter or conditional include would run.

## Known limits

- File tools check paths before opening them, so another process could swap a path in between. The
  operating-system policy is what holds in that case.
- A repository created by a command while it runs isn't protected until the next command.
- Edits you make while a policy is being built aren't frozen.
- CI tests Ubuntu, macOS and Ubuntu under WSL2. Other distributions and kernels may differ.

## Compared with Codex

Compared at commit `8aedba0` (2026-12-19). Codex also uses bubblewrap and seccomp on Linux and
Seatbelt on macOS, and confines its own file tools.

- Ask adopted Codex's shared reader, private IPC namespace and restrictions on `request_key`.
  Both deny macOS calls that change a file through a read-only descriptor. Ask also refuses
  `keyctl` and `add_key`.
- Codex lets commands read the whole disk and write `/tmp` by default. Ask hides the home
  folder, gives each task its own temporary folder and protects nested repositories.
- Codex makes a project's `.agents`, `.codex` and `.aws` read-only. Ask leaves them writable
  because tasks may need to edit them and the changes show in the diff.

## References

- [Landlock](https://docs.kernel.org/userspace-api/landlock.html)
- [Bubblewrap](https://github.com/containers/bubblewrap/blob/main/README.md)
- [macOS `fcntl` commands](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/fcntl.h)
- [Codex on Linux](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/linux-sandbox/src/bwrap.rs)
  and [on macOS](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/sandboxing/src/seatbelt.rs)
