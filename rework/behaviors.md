# Behaviors

Every behavior today's TypeScript tests pin, by test file, with where the Rust runtime stands on
each area. Generated from the test names on 2026-12-24; the status lines are written by hand, last on
2026-12-29. Ported: Rust does it. Replaced: the design makes it moot. Dropped: left out on purpose.
Waiting: needs the Rust `ai` client.
A name is the behavior: the Rust runtime should do it, or this page should say why not.

## test/agent/code.test.ts (19)

Dropped for now. Code Mode is out of the first Rust version.

- scripts have no ambient process, imports, filesystem, network or timers
- console output is kept, and a script that returns nothing shows what its calls returned
- a script that ends in an expression returns its value, and only then
- a result reads as its text and carries the tool's fields
- a result with paths is their array, and still prints and splits as its text
- a field returned whole shows the result, unless it was changed or says more than the text
- returned text comes out as labeled blocks, not escaped inside JSON
- a script wrapped in a code fence or trailed by tool-call markup still runs
- a script error names its line, the calls that completed and the output so far
- a call that doesn't fit the tool's schema fails with its signature, or is repaired when unambiguous
- disabled capabilities are not available inside a write script
- discovery pages the permitted catalog without leaking denied tools
- independent reads overlap and mutations are barriers
- cancelling notifies the active tool and never dispatches a queued mutation
- tool errors can be handled by a script, but unawaited calls cannot outlive it
- CPU limits cover a loop after an awaited callback
- the guest heap is bounded
- one snippet cannot dispatch more than its nested call budget
- the model-facing result is bounded after script processing

## test/agent/fetch.test.ts (2)

Dropped. `fetch` in Rust returns the page only; question-focused extraction needed a helper model and is not carried over.

- cancelling question-focused extraction aborts the helper rather than returning fallback text
- helper failure explicitly offers raw fetch and never substitutes an invented answer

## test/agent/loop.test.ts (37)

Partly ported. Calls, retries, the schema check, repeated reads, missing tools, interrupted calls and the deadline are in `rust/src/agent.rs`. Waiting for `aroai`: compaction and checkpoints, the step limit, reasoning replay, protocol switching, what providers are told. Dropped: the Code Mode ones, extension tools (a host's tools arrive over the connection instead) and on-demand tool discovery.

- ${protocol}: a tool call's output reaches the model and the answer comes back
- ${protocol}: in Code Mode execute alone is offered and only the script's return reaches the model
- an extension's tool runs in the loop, and a read-only task gets only read-only ones
- search is offered, even read-only, only when there is an engine to search with
- large tool schemas stay out of the prompt and can be discovered on demand
- the review recipe is only shown when the task calls for a diff and git is available
- read-only calls sent together run together
- an added tool replaces the built-in of its name, a read-only task only takes read-only ones, and off leaves tools out
- a conversation started on one protocol continues on another
- ${protocol}: overflow is summarized without changing the transcript or latest tool exchange
- a checkpoint request that overflows retries without long older tool outputs
- a failed compaction leaves the original conversation recoverable
- a checkpoint is reused on a later turn only when its transcript prefix matches
- a known context limit triggers compaction before an overflow
- a resumed turn adds new usage to the usage already recorded
- failed proactive compaction still attempts the original request
- a failed early compaction isn't paid for again on every step
- an older result with the same id does not hide an interrupted call
- a read-only task is offered no way to write or run commands
- in Code Mode a read-only task's catalog and scripts have no way to write or run commands
- the project's instructions reach the model
- requests store nothing upstream, and sealed reasoning replays on the next step
- a gateway's unsealed reasoning is not sent back
- providers hear who is calling and which conversation it is
- a schema reaches the provider as the answer's format
- a call to a missing tool, or with arguments that aren't JSON, goes back to the model as an error
- a wrong argument is an error that shows the signature, and digits in a string still count
- in Code Mode a direct call is refused with the script that makes it, and malformed execute fails
- a call with no name or a name no provider would issue is kept under one it will accept
- arguments cut off, markup and all, still run and are kept as valid JSON
- a model that repeats a read is told so, and one that keeps on is stopped
- a reply cut off at the output limit is a failure, not an answer
- a call cut off by a stopped worker reaches the resumed model as interrupted
- a failure says what to do next
- duplicate IDs reject the entire streamed batch before parallel tools start
- a refusal with missing usage is distinct from running out of output tokens
- stopping from a transcript update prevents parallel read-only dispatch

## test/agent/system.test.ts (2)

Partly ported. The project's instructions are read in `rust/src/prompt.rs`; the symlink and fsmonitor cases are not tested there yet.

- instruction symlinks cannot send outside files to a provider
- prompt construction never executes repository fsmonitor

## test/agent/tools.test.ts (39)

Ported, except the dropped ones. The file tools, `shell` and `git` are in `rust/src/tools.rs` and `git.rs`, `fetch` in `fetch.rs`, search in `search.rs`. Dropped: the shared confined reader (file tools run in-process behind path checks, a known gap), the structured results that only Code Mode read, and the clean-filter cases (the Rust tools never run a Git filter).

- directory/symlink replacement cannot send reads or writes outside the OS grants
- a turn's reads share one confined child, which survives a cancelled read and ends with the turn
- a shared reader refuses tools that write or start a program
- text with a Unicode line separator reaches a confined tool whole
- a later file tool discovers newly created repository metadata in the same turn
- hard-link aliases cannot expose environment secrets through read or grep
- an installed package's hard-linked files can be read and searched, but not edited
- read numbers lines from the start line
- a symlink can't lead outside the working directory
- a write can't land outside the working directory
- built-in writes cannot bypass Git metadata protection
- a Git clean filter cannot write into a read-only tool's workspace
- cancelling a filesystem tool stops its Git filter process tree
- shell commands can't see provider keys
- list with a pattern finds files at any depth
- list gives paths from the working directory, whatever directory it listed
- an empty grep says how much it searched and what it left out
- grep searches for the text of a pattern that is not a regular expression, and says so
- grep reports path:line:text, limited by glob
- a read for Code Mode carries the unnumbered content whole beside the numbered text
- an oversized structured line is visibly clipped and the next line remains reachable
- grep takes (?i) as the flag other regex dialects make it
- structured grep separates paths and lines and reports truncation
- structured git leaves a command failure and its output separate
- grep skips symlinks to outside files and environment files
- edit refuses text that occurs more than once
- shell stops a command at its timeout, children included
- shell keeps the start and the end of long output
- refuses this machine, the local network and cloud metadata, and anything but http
- turns HTML into readable text
- a character reference that names no character stays as written
- lists each result once, with its title, address and snippet, and needs a query
- reads DuckDuckGo's results page, ads left out, addresses unwrapped
- reads the lite page, Mwmbl's and Wikipedia's answers, the engines tried when DuckDuckGo turns a search away
- read refuses them and grep skips them; their examples stay readable
- shows uncommitted changes without executing textconv or fsmonitor
- looks around a repository, with branch and tag held to listing and nothing able to start a program
- takes only read-only commands, and nothing that reads outside the repository or writes a file
- diff and blame can't be used to print a file outside the task or an environment file

## test/base/git.test.ts (9)

Replaced. A write task works in a copy and returns a patch (`rust/src/workspace.rs`), so there is no change bookkeeping and no worktree to create, lock or release. The copy's Git calls run behind the fence, which covers hooks and filters.

- change bookkeeping never runs a repository's clean filter
- files a turn committed count as changes, with the commits
- a file dirty before the turn counts only if the turn changed it again
- a deleted file is reported as deleted
- worktrees started together get their own folder and branch, in the caller's subfolder
- releasing a worktree keeps a lock someone else put on it
- creating a worktree does not execute a repository's post-checkout hook
- worktree creation refuses external checkout filters before running them
- a slug comes from the prompt's first words

## test/base/input.test.ts (2)

Dropped. The runtime has no terminal interface; that belongs to a front end.

- keys that arrive together are read one at a time
- mouse reports, paste markers and Alt-keys are never read as the Esc key

## test/base/term.test.ts (6)

Dropped. The runtime has no terminal interface; that belongs to a front end.

- human fixtures reflow on phones using only monochrome emphasis
- a multiselect marks membership with checkboxes and focus with bold, never the focus bar
- NO_COLOR produces the same readable fixtures without styling escapes
- piped table fields stay TSV even when emphasis is forced
- phone output keeps standalone login URLs intact for copying
- secret input reveals only a long key's four-character prefix, and nothing of a short one

## test/cli.test.ts (40)

Mostly ported, in `rust/src/runtime.rs` and `rust/tests/cli.rs`: start, wait, collect, follow-up, stop, resume, restart after a lost runtime, timeouts, `dir`, all-or-nothing batches. Replaced: workers and their locks (one runtime process), worktrees (copies), `continue` (`send` and `resume`), sessions (named tasks). Dropped: `doctor`, help and typo suggestions, capability allowlists, the confinement switch (there is no unfenced mode). Waiting for `aroai`: missing keys and empty model lists.

- empty model lists distinguish missing connections from unavailable selections
- sandbox preparation failures finish the turn and release its worker lock
- disabled built-in confinement survives restart after config changes
- a started task is collected with its answer
- waiting returns once the first task finishes and reports the rest as running
- stop ends a running task as stopped
- collect resumes a task whose worker was killed
- a restarted worker preserves the turn's previously recorded usage
- two collects that find the same lost turn restart it once
- concurrent follow-ups cannot launch two workers or overwrite a turn
- collect cannot resurrect a worker while stop escalates to SIGKILL
- a killed write worker retains changes made before its restart
- a killed Code Mode worker retains changes made before its restart, and shows the script's unfinished call
- once a task has been restarted, collect waits for all of them
- a response says to wait longer while restarted tasks are still running
- continue without a prompt resumes a stopped turn
- continue carries the conversation into the next turn
- a turn that ended before saving anything keeps its place in the conversation
- continue waits for a finished turn's worker to let go
- a write task lists the files it changed
- a task allowlist narrows access and stays in force on follow-up
- looking around creates nothing in the home folder
- a task without a key for its provider fails before it starts
- a task past its timeout fails as timed out
- a timeout longer than a timer can hold is refused
- dir sets where a task works
- piped, sessions prints one tab-separated line per session with an exact time
- the sessions request lists the calling conversation's own sessions, or everyone's
- a word ask doesn't know is an error, never a prompt
- short help is canonical and old help forms remain equivalent aliases
- close command and flag typos get suggestions without executing them
- misplaced flags and topics explain where to use them
- one bad task in a start request starts none of them
- the worker never runs a finished turn again
- doctor names what is broken and how to fix it
- a worktree task works on its own branch and leaves the caller's files alone
- a later turn works in the session's worktree
- a worktree is locked until its turn ends, even when its worker is killed
- continue refuses a session whose worktree is gone
- a request ask can't carry out says what to send instead

## test/harnesses/harness.test.ts (29)

Partly ported. The Claude Code engine is `rust/src/claude.rs`: restricted runs, the sandboxed write task, one session across turns, decoy cleanup, sign-in failures, no API keys or caller markers, a model name that reads as a flag. Stopping Claude Code is built but has no test. Dropped: the Codex wrapper, extensions, `config.json` harness entries, and installing skills (a host integration's job).

- an error Codex recovers from doesn't discard its answer
- a Codex failure that only mentions a login file isn't taken for being signed out
- stopping a harness ends one that ignores the request to stop
- config disables confinement for both shipped harnesses and persists the turn choice
- a read-only claude/ task runs Claude Code restricted to reading its folder, without API keys or the caller's markers
- a write task gets Claude Code's edit tools and Bash, confined to its folder, never bypassing permissions
- a write task where Claude Code's sandbox can't run is refused
- where the sandbox can run, a write task's commands must run in it, with the home folder unreadable
- a later turn resumes the same Claude session
- Claude Code that isn't signed in fails with how to sign in
- stopping a task stops Claude Code
- config.json's harness entry adds arguments after ask's, and environment
- a harness takes model names the catalog doesn't list, but never one that looks like a flag
- a harness cannot silently ignore a task capability allowlist
- a harness that isn't installed says how to install it
- a read-only codex/ task runs Codex under ask's read-only profile, without the user's config, API keys or leftovers
- Codex older than the profiles ask relies on doesn't run
- commands may read the toolchains on PATH, never the home folder or what holds it
- a write task may write its folder, and a later turn resumes the thread under its own rules
- only new, empty decoys are removed; what was there and what the task wrote stay
- a session moves between harnesses, each new one getting the conversation so far
- installing a harness turns it on and writes its settings; removing undoes both
- an extension turned off in config.json never runs
- remove refuses a name that isn't one
- the skill replaces an agent's own file only for as long as it is installed, and only for agents that are here
- removing the preferred delegation skill restores owned settings and keeps unrelated edits
- an ambiguous settings edit does not prevent removing the skill from other callers
- skill removal leaves a pre-existing native delegation deny alone
- an extension is copied in only when installed, runs as a harness, and leaves no folder once removed

## test/providers/catalog.test.ts (4)

Waiting for `aroai`.

- a model's protocol and endpoint come from its provider, or its own override
- OpenCode's free-tier models, which answer 403 outside OpenCode, aren't offered
- a model named without its provider gets a suggestion
- a stale cache is used when models.dev can't be reached

## test/providers/chatgpt.test.ts (13)

Waiting for `aroai`.

- a sign-in pasted from another device saves a checked account for this host
- the callback listener rejects unrelated returns before accepting the active sign-in
- an ID token with the wrong nonce is refused, and nothing is saved
- an ID token signed with a key OpenAI didn't publish is refused
- a pasted OpenAI page is named as unfinished, with the address to look for
- over SSH, the port-forward command targets the address the client reached
- an address from another sign-in is refused without invalidating the active attempt
- processes renewing at once refresh the rotating token only once
- a token the API refuses is renewed and the request sent once more
- plan requests offer the tools in a namespace, and its calls come back by their own names
- signing out revokes the renewable session and keeps the registration
- ask knows when it runs away from the user's screen
- the catalog offers the models the account lists

## test/providers/client.test.ts (4)

Waiting for `aroai`.

- a key goes only to the provider's own address, one the user saved, or this computer
- a transient failure is retried and reported
- a provider asking to wait longer than the retry budget is not retried early
- a slow failure is not retried

## test/providers/custom.test.ts (2)

Waiting for `aroai`.

- creates a valid chat-completions catalog entry from manually supplied models
- validates URLs and avoids sending a key over remote HTTP

## test/rules.test.ts (7)

Dropped for now. The crate has one layer and no provider dependency yet; the import rule comes back with `aroai`.

- Ai is the only runtime dependency
- only provider modules may import Ai
- the engine names no coding agent but the two harnesses it ships
- each harness's command line lives only in its own file
- each layer imports only from itself and the layers below it
- every link between the Markdown files points at a file
- every module says what it is for

## test/sandbox/confine.test.ts (21)

Partly ported. `rust/src/fence.rs` tests that a command writes only its folder and scratch, reads nothing outside, gets no keys or agent sockets and has no network; public and private addresses are in `fetch.rs`. Replaced: every Git metadata protection, since the real repository is never writable to a task, only its copy. Dropped: the confinement switch and the Code Mode evaluator's policy. Not tested in Rust: shared memory, kernel keyrings and outside Unix sockets, which the same bubblewrap and helper enforce.

- explicitly disabled confinement runs directly while filtering credentials
- the evaluator's OS policy has no workspace read or scratch write access
- a hard-link alias created during execution cannot make existing Git metadata writable
- failed policy construction removes all newly created scratch state
- a command writes its own folder and temp folder, and nothing else
- a command can't read outside its folder, the home folder included
- a command gets no API keys or agent sockets
- sandbox commands do not inherit arbitrary credential-bearing variables
- a command can't use the host's shared memory or kernel keyrings
- git hooks and config are protected during execution
- git hook symlinks cannot be replaced
- working files are writable but staging is refused
- closing concurrent sandboxes preserves the user's Git changes
- linked worktree configuration cannot be planted
- nested Git metadata cannot be moved out of protection
- Git metadata with writable hardlink aliases is refused
- a repository cloned from a local folder, whose objects are hard links, is accepted
- included Git configuration in the workspace is read-only
- a command can't reach a Unix socket made outside it
- commands cannot connect to a host service on a nonstandard port
- private, loopback, link-local and mapped addresses are blocked; public ones aren't

## test/sandbox/linux.test.ts (1)

Ported without its own test: `probe` in `rust/src/fence.rs` tries the bundled then the system bubblewrap and keeps the first that runs.

- bubblewrap discovery probes bundled/system candidates and pins only a successful executable

## test/sessions/models.test.ts (3)

Waiting for `aroai`. The helper model is dropped.

- an explicitly named helper uses its own provider, credential and endpoint
- an incomplete helper response is not presented as an answer
- a custom OpenAI-compatible endpoint resolves from its saved URL, model IDs and optional key

## test/sessions/store.test.ts (2)

Replaced. The append-only log in `rust/src/store.rs` has no locks or claim folders to test.

- each restart of a turn can be claimed by one caller only
- the worker recognizes its own lock without an external process listing
