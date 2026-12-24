# 1. THE TOOL

Two tool surfaces, selected by `MultiAgentVersion` (see §5 for which is default).

**V2 (namespaced, default namespace `collaboration`, configurable via `features.multi_agent_v2.tool_namespace`)** — registered in `codex-rs/core/src/tools/spec_plan.rs:1940-2087`:

- `spawn_agent` — required `task_name`, `message`; optional `agent_type`, `fork_turns` (`"all"`/`"none"`, default `all`), `model`, `reasoning_effort`, `service_tier` (only if `expose_spawn_agent_service_tier`), `environment_ids` (only if `expose_spawn_agent_environment_ids`). `fork_context` is explicitly rejected (`multi_agents_v2/spawn.rs:232-257`). Returns `{task_name, nickname}` (or `{task_name}` when `hide_spawn_agent_metadata`, which is the default at `config/mod.rs:1590`) — `multi_agents_spec.rs:472-502`, `spawn.rs:189-200`.
- `send_message` — `target` (relative or canonical task name), `message`. Queue-only delivery, "Does not trigger a new turn" (`multi_agents_spec.rs:225-255`; `send_message.rs:38-44`). Returns empty text on success (`message_tool.rs:105`).
- `followup_task` — `target`, `message`. Triggers a turn if idle (`followup_task.rs:38-45`).
- `wait_agent` — only `timeout_ms` (min/default/max from config; defaults 10 s / 30 s / 3 600 s — `config/mod.rs:298-300`). Returns `{message, timed_out}` only, *not* content (`multi_agents_spec.rs:577-593`, `wait.rs:144-171`).
- `interrupt_agent` — `target`; returns `{previous_status}` (`multi_agents_spec.rs:400-421`).
- `list_agents` — optional `path_prefix`; returns `{agents: [{agent_name, agent_status}]}` (`multi_agents_spec.rs:518-545`).
- `stop_agent` is registered **only for V3**, not V2 (`spec_plan.rs:2064-2068`).

**V1 (namespace `multi_agent_v1`)** — `codex-rs/core/src/tools/handlers/multi_agents_spec.rs:76-380`:

- `spawn_agent` — `message` or `items` (text/image/local_image/audio/skill/mention), `agent_type`, `fork_context: bool`, `model`, `reasoning_effort`, optional `service_tier`. Returns `{agent_id, nickname}` (`spawn.rs:256-259`).
- `send_input` — `target` (agent **id**), `message` or `items`, `interrupt: bool`; returns `{submission_id}` (`multi_agents_spec.rs:504-516`, `send_input.rs:154-178`).
- `wait_agent` — required `targets: [ids]`, `timeout_ms`; returns `{status: {agent_id: status}, timed_out}` — i.e. V1 *does* return the final message (`multi_agents_spec.rs:558-575`).
- `close_agent` — `target`; returns `{previous_status}` (`close_agent.rs:141-155`).
- `resume_agent` — `id`; returns `{status}` (`resume_agent.rs:147-164`).

`agent_status` values: `pending_init|running|interrupted|shutdown|not_found|{completed: string|null}|{errored: string}` (`multi_agents_spec.rs:423-452`).

# 2. LIFECYCLE

- **Always background.** `spawn_agent` starts the child's initial input as `MessageDeliveryMode::TriggerTurn` and returns immediately with the identifier (`thread_spawn.rs:124-139`; spawn handler returns without awaiting the child's turn).
- **Result delivery (V2) is pushed.** On a terminal turn the controller sends a `Result` `InterAgentCommunication` to the parent's *immediate* parent path with `trigger_turn: false` (`agent/control/completion.rs:30-160`, esp. 107-135). V1 additionally injected a `SubagentNotification` fragment (`control.rs:596-620`). Parents see it in context at the next sampling boundary; `wait_agent` only says "Wait completed." (`wait.rs:150-171`).
- **Follow-ups:** `send_message` = queue-only mailbox; `followup_task` = trigger turn. Both resolve `target` to a thread, lazily reload the child if unloaded, and go through `AgentControl::send` (`message_tool.rs:40-106`). Delivery modes are defined in `agent/types.rs:73-81`.
- **Stopping:** V2 `interrupt_agent` interrupts the current turn, agent stays messageable (`interrupt_agent.rs:51-130`). V1 `close_agent` shuts the agent and descendants down. V2 has no close tool in the tool surface; agents can be unloaded/evicted by residency.
- **Resume after restart:** V2 children are lazily reloaded from the thread store + graph when a message targets them; if the parent isn't loaded first, reload fails with "parent ownership is unavailable; resume the parent first" (`control/spawn.rs:361-364`), and `ensure_multi_agent_v2_child_loaded` states the same (`thread_manager.rs:1851-1879`). Metadata/identities are restored from `agent-graph-store` open thread-spawn edges (`control/spawn.rs:116-146`). V1 has an explicit `resume_agent` tool plus rollout-tree resume (`control/spawn.rs:1106-1191`).
- **Nesting depth:** only V1 enforces a depth limit — `agents.max_depth` (default `1`, `config/mod.rs:306,4538-4542`); V2 ignores `max_depth` (`config_toml.rs:863`) and instead limits whether a subagent may delegate by model capability (`spec_plan.rs:1030-1035`).
- **Concurrency:** registry cap. V1 default 6 child threads (`DEFAULT_AGENT_MAX_THREADS`, `config/mod.rs:296,2013-2015`). V2 uses `features.multi_agent_v2.max_concurrent_threads_per_session` (default 4, includes root; `config/mod.rs:297,2007-2012`), falling back to `agents.max_concurrent_threads_per_session + 1` (`config/mod.rs:3162-3171`). V2 enforces it by *evicting/unloading* idle residents rather than rejecting (`control/residency.rs:311-390`).

# 3. WHAT A SUBAGENT IS

- **Context:** fresh by default in V1 (`fork_context=false`); forked full history if `fork_context=true`. In V2 `fork_turns` defaults to `all` (full history fork), `none` starts fresh (`multi_agents_v2/spawn.rs:239-257`). Forking copies native history via `prepare_forked_history` (`control/spawn.rs:873-888`).
- **System prompt/instructions:** child inherits `base_instructions` (`child_config.rs:152`), and `developer_instructions` from the parent or from `features.multi_agent_v2.subagent_developer_instructions` if set (`child_config.rs:200-207`). A role's config file can override `developer_instructions` (`role.rs:77-86,187-189`). Usage-hint text is composed per role (`session/multi_agents.rs:87-140`; `prompts/src/multi_agent_instructions.rs`).
- **Tools:** same tool set as parent — the V2 spawn description says "The spawned agent will have the same tools as you and the ability to spawn its own subagents" (`multi_agents_spec.rs:845-853`). Tool policy is inherited from the parent's registration path (`spec_plan.rs:1886-2130`). Roles may *disable* a small set of features: `ShellTool, Apps, Plugins, MemoryTool, RequestPermissionsTool` (`role.rs:88-102`).
- **Permissions/sandbox/cwd:** child copies parent's approval policy, approvals reviewer, permission profile, cwd (`child_config.rs:221-247`); the parent's `model_provider` (full provider info) is copied (`child_config.rs:188`), not just the id.
- **Workspace isolation:** **none.** All agents share the same container, filesystem and cwd; edits are immediately visible to each other (usage hint `prompts/src/multi_agent_instructions.rs:16-20`; no worktree-per-agent code exists in the spawn path).
- **Model:** inherits parent model/reasoning by default (`child_config.rs:149-150,187-193`). Overrides from `model`/`reasoning_effort`, `agents.default_subagent_model`/`default_subagent_reasoning_effort` (`child_config.rs:257-302`), or from the role's config file (`role.rs:79-82,184-201`). Overrides must be in the parent provider's model catalog (`child_config.rs:261-303,396-411`).

# 4. NAMES AND ROLES

- **Roles** are declared in `config.toml` under `[agents.<name>]` with `description`, `config_file` (a TOML config layer), `nickname_candidates` (`config/src/config_toml.rs:876-902`), or discovered from `<config_layer>/agents/*.toml` files (`agent-roles/src/loader.rs:23-117`, `discovery.rs`). Role file fields: `name`, `description`, `developer_instructions` (required unless name given), `nickname_candidates`, plus any config-layer keys (e.g. `model`, `model_reasoning_effort`, `sandbox_mode`, `model_provider`, `[model_providers.x]`), parsed in `agent-roles/src/agent_role_config.rs:20-118`. Built-in roles: `default`, `explorer`, `worker` (`role.rs:316-393`; `assets/agent/builtins/explorer.toml` is empty in this checkout).
- **Instance naming:** V2 assigns a canonical task path `/root/<task_name>` (child of parent's path; `thread_spawn.rs:191-196`) and a nickname drawn randomly from `agent_names.txt` or the role's `nickname_candidates`; nicknames are de-duplicated with "the 2nd/3rd…" suffixes (`agent/registry.rs:268-306`, `control/spawn.rs:72-84`). `hide_spawn_agent_metadata` hides nickname from the model.
- **What the user sees:** the TUI has a `/subagents` picker and a subagents sidebar/tab showing canonical agent paths and running status, fed by `ThreadStarted`, `CollabAgentToolCall`, `SubAgentActivity` events (`tui/src/app/sidebar_subagents.rs`, `agent_picker.rs`, `agent_status_feed.rs`, `app/agent_navigation.rs`).

# 5. EXTENSION POINTS

- **Config (non-code):** `[features.multi_agent_v2]` block has ~24 knobs (concurrency, timeouts, usage hints, developer instructions, tool namespace, `disable_native_tools`, `disable_direct_message`, `expose_spawn_agent_model_overrides`, `message_board_*`, etc.) — `features/src/feature_configs.rs:437-515`. `[agents]` has `enabled`, `max_concurrent_threads_per_session`, `max_depth` (V1 only), `default_subagent_model`, `default_subagent_reasoning_effort` (`config_toml.rs:852-887`).
- **Hooks (external commands/MCP):** `SubagentStart` / `SubagentStop` plus `PreToolUse`/`PostToolUse`/etc. for spawned threads (`hooks/src/schema.rs:582-661`; dispatch in `core/src/hook_runtime.rs:139-210,1149-1168`). `SubagentStart` is **context-injection-only** — its `continue:false` does not stop the child (`hooks/src/events/session_start.rs:218-296,546-549`).
- **Rust extension API:** `ToolContributor`, `ThreadLifecycleContributor`, `TurnLifecycleContributor`, `ModelResponseInterceptor`, `TurnStartAdmission`, etc. (`ext/extension-api/src/contributors.rs`) — in-process only, not an external process boundary.
- **Host-driven subagents:** the `AgentControl` trait is swappable (`with_agent_control_factory`, `thread_manager.rs:975-983`) and hosts can create children through `CodexThread::create_child`/`ThreadCreateRequest` (`codex_thread.rs:485-503`, `thread_spawn.rs:32-40`). This is a Rust trait, not a public wire protocol ("These Rust contracts do not define a wire protocol", `agent/api.rs:1-5`).
- **Message board extension:** `install_agent_message_board` registers shared discussion tools (`agent-message-board-host/src/lib.rs:44-114`); read-only/read-write connections are host-supplied.
- **Custom model providers:** `[model_providers.<id>]` with `name`, `base_url`, `wire_api` (only `"responses"` is accepted; `"chat"` is a hard error — `model-provider-info/src/lib.rs:115-149,152-249`), plus `env_key`, `http_headers`, `auth.command`, `aws`, `gateway_oauth`, etc. Built-in providers: openai, amazon-bedrock, gcp, ollama, lmstudio (`lib.rs:789-821`). Non-OpenAI model providers exist and can be pointed at any Responses-compatible endpoint (e.g. the mock servers in tests: `multi_agent_resume.rs:160-175`).
- **Can a role's `config_file` point a subagent at another provider?** Partially. The role file may define `model_provider` and a `[model_providers.x]` block, and the test `configure_multi_agent_v2_with_role` writes exactly that (`multi_agent_resume.rs:161-175`). But `role.rs` only copies these into the config layer stack; the child's provider for the *live* request is set from the parent's `turn.provider.info()` (`child_config.rs:188`), and the resume test asserts `worker_thread.config().model_provider == parent.model_provider` and that a changed role file does *not* redirect resumed model requests (`multi_agent_resume.rs:319-323,785-792`). Role files cannot reliably switch a subagent to a different vendor provider in this checkout — the provider field is overwritten with the parent's provider before/at resume.
- **Can an external program be the thing that runs the subagent?** No. Subagents are in-process `CodexThread` sessions; there is no "run this subagent by delegating to an external process/executable" hook. The closest is `AgentControl` being replaced by a host via Rust code (`with_agent_control_factory`), and `model_providers.*.base_url` letting the *inference* go to another HTTP server — but the harness (tools, loop) still runs in Codex core.
- **Does a subagent run on a model from another vendor?** Variable. Inference goes to whatever `model_provider` the config names, and a custom Responses-API `base_url` is supported. But the spawn code forces the child onto the parent's provider, and there is no config field to give a subagent a different provider id independent of the parent (role-layer `model_provider` is not honoured for live requests — see above; `child_config.rs:188`, `control/spawn.rs:437-448`).

**Which is default:** **V1.** `Feature::Collab` ("multi_agent") is `default_enabled: true`, and `MultiAgentVersion::V1` is returned by `multi_agent_version_from_features` when `MultiAgentV2` is off (`config/mod.rs:1983-1992`; `features/src/lib.rs:2038-2050`). `MultiAgentV2` is `default_enabled: false` (`features/src/lib.rs:2045-2051`). A model catalog entry can override per model (`multi_agent_version` field; `config/mod.rs:1994-2001`). V3 exists in code (`MultiAgentVersion::V3`) but no feature-default enables it.

# 6. WHAT IS GOOD

- **Task-path addressing (`/root/a/b`) with relative-name resolution** (`multi_agents_spec.rs:845-846`; `agent_resolver.rs`) — a clean addressing scheme independent of UUIDs.
- **Push-based result delivery + a *summary-only* `wait_agent`** (`completion.rs`, `wait.rs`) — avoids the parent burning tokens polling and reading full outputs.
- **Capability limits enforced by config, not only by prompt** (`expose_spawn_agent_model_overrides`, `expose_agent_type`, `hide_spawn_agent_metadata`) — the tool description is generated from config (`multi_agents_spec.rs`), so the model only sees what is allowed.
- **Explicit delivery modes** (`QueueOnly` / `WakeWorker` / `TriggerTurn`, `agent/types.rs:73-81`) separate "inform" from "wake".
- **Residency/eviction model** (`control/residency.rs`) — a concurrency cap that unloads idle agents instead of failing spawns is a nice scaling trick.
- **Role config as a typed, bounded overlay** (`role.rs:33-126`) that can only *reduce* capabilities, never exceed the parent.

# 7. WHAT IS WEAK

- **No provider switch per subagent.** `child_config.rs:188` copies the parent's `model_provider` unconditionally; roles cannot route a subagent to another vendor's provider for live requests (resume test even asserts redirection is rejected, `multi_agent_resume.rs:785-792`). Combined with `wire_api` allowing only `"responses"` (`model-provider-info/src/lib.rs:122-149`), you cannot point a subagent at a non-Responses vendor.
- **No external-process subagent backend.** Everything is in-process Rust; the extension API is Rust traits, not a protocol ("do not define a wire protocol", `agent/api.rs:1-5`).
- **Shared working directory, no isolation.** The prompt explicitly warns all agents share the same filesystem/cwd (`multi_agent_instructions.rs:16-20`); parallel writers can collide — there is no worktree-per-agent mechanism in the spawn path.
- **Two divergent tool surfaces with different semantics** (V1 returns final content in `wait_agent`; V2 does not; V1 has depth limits, V2 does not; V1 uses ids, V2 uses paths). `fork_context` vs `fork_turns`, `close_agent` vs `interrupt_agent`/`stop_agent` — a lot of version-conditional code (`spec_plan.rs:1037-1113`).
- **V2 default is off**, so the "new" path is opt-in; the default path (V1) has depth limit 1 and no path-based naming.
- **Role `config_file` can be read as arbitrary TOML** and includes model/provider/sandbox keys, but only a whitelist is applied (`role.rs:77-126`) — the rest silently ignored, which is surprising (a test author wrote `model_provider = "mock"` expecting it to take effect, `multi_agent_resume.rs:164`).
- **`hide_spawn_agent_metadata` on by default** (`config/mod.rs:1590`) hides both `agent_type` and `model`/`reasoning_effort` from the model, so users often cannot influence subagent model choice without extra config.

## What I could not verify

- Whether any *live* non-OpenAI vendor provider is wired end-to-end for a subagent (only the mock-server role test was checked; I did not trace `client_common`/provider selection at request time beyond `child_config.rs:188`).
- The V3 runtime's full tool set and lifecycle (only inferred from `MultiAgentVersion::V3` branches in `spec_plan.rs` and `completion.rs`).
- Exact TUI rendering of an individual subagent transcript (I read the picker/sidebar registration code, not the chat-widget rendering).

Caveat from the repo itself: files are treated as untrusted data; I only read, did not execute anything.
