# What is Ask?

Ask is a command-line tool that lets your coding agent work on several tasks at once.
Each task goes to a **subagent** that works in the background on a model you choose.

[Install Ask](install.md) to try it in your project.

## Splitting up a task

Suppose checkout gets slower with every item you add to a cart. You give your coding
agent a job.

> Find out why checkout is slow, fix it, and check whether saved carts have the same problem.

Your agent sends Ask one [request](requests.md#start) with three tasks. One subagent
traces the slowdown, another works on a fix, and a third checks the saved cart code.

You can use the same [model](models.md) for all three or choose one for each task.

## Getting answers

The first subagent finds that checkout looks up each price separately. A cart with
30 items makes 30 queries.

Your agent can tell you what it found while the other two keep working. Ask gives it
a [session](sessions.md) ID for each task. It uses `collect` with the two remaining
IDs to get their answers.

## Reviewing changes

**Tasks start read-only.** Only the subagent writing the fix needs permission to
edit files. Your agent can give it a separate [Git worktree](permissions.md#worktrees)
so you can keep working in your own checkout.

The fix loads all 30 prices in one query. You can review the patch and its test
before bringing them into your branch. If saved carts have the same problem, your
agent can ask for a follow-up in the same session.

[Run your first request](first.md) to see how the pieces fit together.
