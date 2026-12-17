# Your first request

Start with two questions about a project you know. Both tasks are read-only and
use your default model. They send project context to that model and count toward
your provider’s usage.

[Install Ask](install.md#set-up) and open a terminal in a project you’re comfortable
sharing with your provider.

## Start two tasks

Paste this into a shell that supports here documents, such as Bash or Zsh.

```sh
ask <<'EOF'
{
  "start": [
    {"prompt": "Where does the application start?"},
    {"prompt": "How do I run the tests?"}
  ],
  "wait": 30
}
EOF
```

Ask reads one JSON request and prints one JSON response. With `"wait": 30`, it
returns when the first task finishes or 30 seconds pass. Each task gets its own ID.

## Read the result

In a TypeScript project, you might see something like this.

```json
{
  "tasks": [
    {
      "id": "k3f9a2",
      "state": "succeeded",
      "answer": "The application starts in src/main.ts."
    },
    {
      "id": "p0q8zz",
      "state": "running",
      "activity": "read package.json"
    }
  ]
}
```

Your IDs and answers will differ. If both tasks succeeded, you already have both answers.
If a task failed, read its `error.hint` and run [ask doctor](settings.md#ask-doctor)
to check your setup.

## Collect the rest

Replace `p0q8zz` with the ID of a running or retrying task. If both are still active,
include both IDs in the array.

```sh
ask <<'EOF'
{"collect": ["p0q8zz"], "wait": 30}
EOF
```

Repeat with just the remaining IDs until each task has finished. A short wait leaves
the tasks running. The separate [timeout](requests.md#start) limits each turn.

## Look inside a session

Run these commands with one of your own IDs.

```sh
ask sessions
ask show k3f9a2
```

The first command lists recent tasks. The second shows the prompt, answer and steps,
so you can check which files the subagent actually read.

Your coding agent can send these requests for you. [Install the agent skill](agents.md#the-agent-skill)
to teach it how, or [continue a session](sessions.md#asking-a-follow-up) yourself.
