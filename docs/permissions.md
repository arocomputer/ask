# Permissions and worktrees

Choose access for each task. You can let one subagent change the checkout code
while two others investigate the same problem with read-only tools.

| Task | Request field | Where changes go |
| --- | --- | --- |
| Read and search | Omit both fields | No edits |
| Edit in place | `"write": true` | Your working folder |
| Edit separately | `"worktree": true` | A new checkout on its own branch |

These are the defaults for Ask's built-in tools with the [sandbox](settings.md#sandbox)
enabled. [Claude Code and Codex](agents.md#what-a-harness-can-reach) use their own controls.
Only use trusted extensions and repositories.

## Worktrees

Give a task its own checkout when you want to review a change before it touches your files.

```json
{
  "start": [{
    "prompt": "Batch the price lookups and add a test",
    "worktree": true
  }]
}
```

**The starting point is your current commit.** Uncommitted edits and untracked files
in your checkout stay there. Ask creates a branch named `ask/NAME` from the prompt
and checks it out under `~/.ask/worktrees/NAME`. Names can get a numeric suffix.
The task starts in the corresponding subfolder. Later turns keep that checkout.

Ask locks the checkout with `git worktree lock` while a turn runs, so Git and cleanup tools
don't remove it. A task whose worker crashed stays locked until you resume or stop it.

Ask refuses checkout filters that run external programs and conditional Git
configuration includes during creation. Use an existing checkout for those repositories.

## Reviewing a patch

Look for `worktree.path` and `worktree.branch` in the [result](requests.md#responses).
Open a terminal in that checkout and inspect both tracked and new files.

```sh
git status --short
git diff HEAD
```

Open untracked files separately. Built-in tasks with the sandbox enabled leave
edits uncommitted. Review and commit the changes you want in that checkout before
merging the branch. Git merges only committed changes.

Ask saves a baseline before a write turn starts. In a Git repository it reports
files added, modified or deleted, including changes before a worker restart. If
you see `changesError`, inspect the checkout directly. The list may be incomplete.

When the worker has stopped and you've integrated your changes, run
`git worktree remove PATH` from your original checkout. Git refuses dirty or locked
worktrees. Keep any worktree you intend to use for a follow-up.

## Read and write

Built-in read tasks can list, search and read files. They can inspect Git history
and changes with `status`, `diff`, `log`, `show` and `blame`. They can also use `grep`,
`ls-files`, `ls-tree`, `rev-parse`, `rev-list`, `merge-base` and `cat-file`. They can use
`branch` and `tag` only to list branches and tags. They have no shell or file editing tools.

The file reader refuses `.env` and `.env.local`, and `grep` skips them. Example files
such as `.env.example` remain readable. Both tools skip hard-linked files because
they may refer to the same files under different names. This restriction doesn't
apply to installed packages in `node_modules` or `site-packages`.

**Web access is separate.** Both kinds of tasks have `fetch` and `search`.
Fetch reads text from public web addresses. Local services, private networks and
cloud metadata addresses are off limits. A fetch can ask a question about a page.
The turn's model extracts an answer unless `ASK_MODEL_SMALL=provider/model`
selects a helper. The helper uses its own provider credentials and its usage counts
toward the turn. Omit the question to inspect the full text.

Search returns titles, addresses and snippets. It tries DuckDuckGo, its lite site,
Mwmbl and Wikipedia without a search key. Use [ask tools](extensions.md#turning-tools-off-and-replacing-them)
to disable or replace tools.

**Write tasks** also get `write`, `edit` and `shell`. Built-in filesystem tools
run in confined child processes by default. These restrictions apply to commands.

- Commands can write in the task folder and a private temporary folder that
  doubles as `HOME`. They can read system files and tools on `PATH`. The rest
  of your home directory stays hidden.
- Commands inherit basic settings such as `PATH`, locale and terminal settings.
  They can't reach your SSH or GPG agent, desktop session or Docker. **Credentials
  in files inside the task folder can still be accessible.**
- Commands have no network access. Ask handles `fetch` and `search` separately.
- Commands can't signal or inspect other programs or gain privileges with `sudo`.
- On Linux, commands can't reach other programs' shared memory or the kernel's keyrings.
- Git metadata stays read-only, including linked worktrees and nested repositories,
  except any inside `node_modules`.
  Ask refuses symlinked `.git` entries and hardlinked metadata files, except the
  objects a local clone shares. Cleanup leaves concurrent Git changes alone.

## Platform requirements

[Install Ask](install.md#system-requirements) lists what the sandbox needs on each
system, and `ask doctor` checks it. Before Linux 7.1, commands can't use Unix sockets,
so use one worker for Python process pools. With confinement enabled, built-in tasks
refuse to run if the required sandbox is unavailable. Code Mode scripts always need it,
even with confinement disabled.
