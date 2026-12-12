# Provider Capabilities

Investigated on 2026-11-28 against the CLIs installed on the reference machine
(Windows 11) and the official documentation. Every DevCorePilot feature that
depends on a provider must be traceable to a row in this document.

| Legend | Meaning |
|---|---|
| **Documented** | Described in official docs; DevCorePilot relies on it. |
| **Observed** | Seen in the installed CLI (`--help`, files) but not documented; used only as best-effort with graceful fallback. |
| **Unsupported** | Not available; DevCorePilot shows an honest limitation. |

## Versions inspected

| Provider | Binary | Version | Install docs |
|---|---|---|---|
| Claude Code | `claude` | 2.1.332 | https://code.claude.com/docs/en/setup |
| OpenAI Codex CLI | `codex` | 0.159.0 | https://learn.chatgpt.com/docs/cli |
| Google Gemini CLI | `gemini` | docs read for 0.71 (not yet installed on the reference machine) | https://github.com/google-gemini/gemini-cli |
| OpenCode | `opencode` | docs read for 1.19.6 (not yet installed on the reference machine) | https://opencode.ai/v1/docs |

## Claude Code

| Capability | Mechanism | Status |
|---|---|---|
| Interactive session in a PTY | `claude` with cwd = project | Documented |
| Pre-assign session id | `--session-id <uuid>` (must be a valid UUID) | Documented |
| Display name | `-n, --name <name>` | Documented (CLI help) |
| Resume a stopped session | `--resume <session-id>` (`-r`) | Documented |
| Continue last session in cwd | `--continue` (`-c`) | Documented |
| Fork on resume | `--fork-session` | Documented |
| Per-invocation hooks | `--settings '<json>'` containing a `hooks` key; hooks merge with user hooks | Documented (merge precedence partially confirmed) |
| Status: working | `UserPromptSubmit`, `PreToolUse`, `PostToolUse` hooks | Documented |
| Status: waiting for permission | `PermissionRequest` hook; `Notification` with `notification_type=permission_prompt` | Documented |
| Status: idle waiting for input | `Notification` with `notification_type=idle_prompt`; `Stop` (turn finished) | Documented |
| Status: ended | `SessionEnd` (reason) + process exit | Documented |
| Hook payload | stdin JSON: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, event fields (`message`, `notification_type`, `last_assistant_message`…) | Documented |
| Transcript location | `~/.claude/projects/<cwd-encoded>/<session-id>.jsonl` (overridable by `CLAUDE_CONFIG_DIR`) | Documented — **line format declared internal/unstable: never parsed as a contract**; read best effort only for the *estimated* conversation view and outside-session titles (TD-019, TD-035) |
| Usage, context, quotas | Status line command (`statusLine` in `--settings`) receives JSON: `model.{id,display_name}`, `cost.total_cost_usd` (documented as estimated client-side at list price; resets on `/clear`), `cost.total_duration_ms`, `context_window.{total_input_tokens,total_output_tokens,context_window_size,used_percentage}` (current context, not cumulative), `rate_limits.five_hour/seven_day.{used_percentage,resets_at}` (subscription accounts only, after the first API response) | Documented — **used** (Lot A.3) via `devcorepilot status-relay`, which chains the user’s own status line |
| Background sessions | `--bg` (with `--resume <id>` continues that session in the background), `claude attach <id|name>`, `logs`, `stop`, `respawn`, `rm` | Documented (CLI help, 2.1.332) — evaluated for TD-007, **not used** for persistence (Claude-only; see below) |
| List active sessions | `claude agents --json` → `[{pid, cwd, kind: interactive|background, startedAt, sessionId, name, status: idle|busy}]`, `--all` adds completed background sessions, `--cwd` filters | Documented (CLI help) — planned source for discovering sessions started outside DevCorePilot (Lot A.5) |
| Worktree per session | `-w, --worktree [name]` | Documented (CLI help) |
| Per-session options | `--model <alias|name>`, `--effort low|medium|high|xhigh|max`, `--permission-mode manual|acceptEdits|plan|auto|dontAsk|bypassPermissions`, `--add-dir <dirs...>` | Documented (CLI help, 2.1.346) — **used** (TD-034) with `manual`, `acceptEdits`, `plan` only |
| Permission target | `PermissionRequest` / `PostToolUse` fields `tool_name`, `tool_input` | Documented — **used** (TD-036): one target field shown, relay forwards only those fields |
| Compaction | `PreCompact` (`trigger`: manual/auto); afterwards `SessionStart` with `source: "compact"` | Documented — logged; a compact start is **not** a Ready state (TD-036) |
| Subagents | `SubagentStart` / `SubagentStop` (`agent_id`, `agent_type`) | Documented — **used**: counted per session; never change the session state |
| Interrupt | Escape key; the `Stop` hook does not run on a user interrupt | Documented — after Escape the state is *Ready, estimated* (TD-036) |

**Caveats**
- In interactive mode, hooks are held until the **workspace trust dialog** is accepted for the folder. Until then DevCorePilot receives no hook event and displays the status as *estimated*.
- `--settings` is **not** restored on resume; DevCorePilot re-passes its hook settings on every resume.
- Two processes resuming the same session write to the same transcript. DevCorePilot prevents launching a resume for a session it already owns as running (duplicate-ownership guard).

## OpenAI Codex CLI

| Capability | Mechanism | Status |
|---|---|---|
| Interactive session in a PTY | `codex` with cwd = project (`-C` also available) | Documented |
| Resume | `codex resume <SESSION_ID>` / `--last` | Documented |
| Fork | `codex fork` | Documented (CLI help) |
| Pre-assign session id | — | **Unsupported** |
| Learn session id of a launched session | `notify` payload `thread-id` (after first turn); hook payload `session_id` | Documented |
| Learn session id before first turn | Rollout file `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`, first line `session_meta` with `id`, `cwd`, `cli_version` | **Observed** — best effort, matched on cwd + creation time |
| Turn complete | `-c 'notify=["<exe>", …]'` → `agent-turn-complete` with `thread-id`, `turn-id`, `cwd`, `last-assistant-message` | Documented |
| Waiting for approval | `PermissionRequest` hook (`tool_name`, `tool_input`) | Documented — **used when the user installed DevCorePilot's Codex hooks and trusted them** (TD-025); observed only, never answered |
| Lifecycle hooks | `$CODEX_HOME/hooks.json`, project `.codex/hooks.json`, `[hooks]` in `config.toml`; events `SessionStart` (`source`), `UserPromptSubmit` (`prompt`), `PermissionRequest`, `Stop` (`stop_hook_active`, `last_assistant_message`), `PostModelRequest` (`token_usage`), `SessionEnd`, …; common fields `session_id`, `cwd`, `hook_event_name`, `model` | Documented — non-managed hooks run only after the user trusts them in `/hooks` (hash). **Verified (codex-cli 0.159, `codex exec`): hooks passed with `-c hooks.<Event>=…` are skipped without trust.** DevCorePilot installs its hooks only on request (TD-025) |
| Turn-end delivery | `Stop` hook output `{"decision":"block","reason":"…"}` creates a continuation prompt | Documented — used with DevCorePilot's Codex hooks (TD-025); **live check pending the user's trust in `/hooks`** |
| Token usage | `PostModelRequest` hook `token_usage` (sub-fields not documented); `codex exec --json` `turn.completed.usage` (non-interactive only); OpenTelemetry `turn.token_usage` | Documented — **not used**: hooks need hash trust, exec is non-interactive, OTel needs a collector. Codex sessions are reported as “without usage data” |
| Rate limits (5h / weekly) | Shown by the TUI `/status`; no documented feed for external programs | **Unsupported** for DevCorePilot |

**Consequences for DevCorePilot (v0.1)**
- Codex status is **estimated**: process alive + PTY activity → *Working*; `agent-turn-complete` notify → *Ready* (measured); process exit → *Stopped/Failed* (measured). Approval prompts cannot be detected without trusted hooks, so the prompt queue never auto-sends to a Codex session unless its last measured event is a turn completion.
- Installing DevCorePilot hooks into `~/.codex/hooks.json` is an **opt-in** setting (Settings › Agents › Codex, TD-025), never silent; the user trusts them in Codex (`/hooks`).

## Google Gemini CLI (B.1, from the official docs — live check pending)

Source: github.com/google-gemini/gemini-cli `docs/` (cli/cli-reference.md, cli/session-management.md,
hooks/reference.md, reference/configuration.md, cli/trusted-folders.md), read 2026-11-29.

| Capability | Mechanism | Status |
|---|---|---|
| Interactive session in a PTY | `gemini` with cwd = project | Documented |
| First prompt, staying interactive | `-i, --prompt-interactive <prompt>` | Documented |
| Resume | `--resume <session UUID>` (also `latest` / index); sessions are per project (`~/.gemini/tmp/<project_hash>/chats/`) | Documented |
| Pre-assign session id | — | Unsupported (id reported by the `SessionStart` hook) |
| Fork / copy a session | — | Unsupported (checkpoints exist inside a session only) |
| Per-invocation hooks | `GEMINI_CLI_SYSTEM_SETTINGS_PATH` → generated copy of the administrator's system settings (kept as is) + DevCorePilot hook entries appended + memory MCP server. User settings are never modified. If the existing system settings are not plain JSON, nothing is injected (status estimated). | Documented (the variable); merging of hook lists across layers is not specified → live check |
| Status: working | `BeforeAgent` (carries `prompt`), `AfterTool` | Documented |
| Status: waiting for permission | `Notification` with `notification_type = ToolPermission` | Documented |
| Status: ready | `AfterAgent` (carries `prompt_response`); `SessionStart` | Documented |
| Hook payload | stdin JSON: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, `timestamp` + event fields; stdout must be JSON or empty | Documented |
| Folder trust | dialog "Trust folder / parent / Don't trust" when enabled; `--skip-trust` / `GEMINI_CLI_TRUST_WORKSPACE` exist | Documented — **never used** by DevCorePilot (the user answers) |
| Project hook trust | project hooks are fingerprinted and warned about when new or changed | Documented — DevCorePilot's hooks are in the system layer, not the project |
| MCP servers | `mcpServers.<name>.{command,args,env}` (off in untrusted folders) | Documented |
| Credentials | `GEMINI_API_KEY`, `GOOGLE_API_KEY` (+ Vertex variables), `.gemini/.env`; cached Google login (`~/.gemini/oauth_creds.json`, observed name, presence only) | Documented / Observed |
| Turn-end delivery of queued prompts | `AfterAgent` decision semantics are not documented precisely enough | Not used (queue: "Type next now") |
| Session memory summary | no documented way to question a copy of a session without writing to it | Not used |

## OpenCode 1.x (B.1, from the official docs — verified live on Linux 2026-11-29)

Source: opencode.ai/v1/docs (cli, config, plugins, permissions, mcp-servers, troubleshooting) and the
published `@opencode-ai/sdk` / `@opencode-ai/plugin` types at tag v1.19.6, read 2026-11-29.
**OpenCode 2** (`@opencode/cli`, no Windows packages) changed the CLI, plugin and config formats and
is not supported yet.

| Capability | Mechanism | Status |
|---|---|---|
| Interactive session in a PTY | `opencode` with cwd = project | Documented |
| First prompt | `--prompt <text>` | Documented |
| Resume / copy | `--session <id>`; `--session <id> --fork` | Documented |
| Pre-assign session id | — | Unsupported (id reported by the plugin, `properties.sessionID`) |
| Per-invocation events | plugin `devcorepilot.js` in `<data>/opencode/plugins/`, given as `OPENCODE_CONFIG_DIR` (an extra directory loaded after the user's own; skipped if the user already sets this variable). It observes events and forwards them over the local hook server; it never uses `permission.ask` | Documented (plugins, `OPENCODE_CONFIG_DIR`); event shapes from the published SDK types |
| Status: working | `chat.message` hook (user prompt), `session.status` = `busy` / `retry`, `permission.replied` | Documented |
| Status: waiting for permission | `permission.updated` | Documented |
| Status: ready | `session.idle` (turn complete), `session.status` = `idle` | Documented |
| Errors | `session.error` (error name only) | Documented |
| Sub-agent sessions | `session.created` with `info.parentID` → that session's events are ignored | Documented (SDK types) |
| MCP servers | `OPENCODE_CONFIG_CONTENT` = `{"mcp":{"devcorepilot-memory":{"type":"local","command":[…]}}}` (merged; skipped if the user sets the variable) | Documented |
| Credentials | `~/.local/share/opencode/auth.json` (presence only) | Documented |
| Default permissions | most actions allowed by default in OpenCode itself; DevCorePilot changes nothing | Documented |
| Turn-end delivery / memory summary | — | Not used |

## Findings from live tests (2026-11-28, Windows 11)

Verified with `src-tauri/examples/live_smoke.rs` and by driving the real app UI.

| # | Finding | Handling in DevCorePilot |
|---|---|---|
| F1 | Claude Code: `--session-id` + `--settings <file>` hooks work in interactive mode in a trusted folder. Observed sequence: `SessionStart` → `UserPromptSubmit` → `Stop` (with `last_assistant_message`). | Measured statuses; notification on `Stop`. |
| F2 | `claude --resume <id>` relaunches the conversation and fires `SessionStart` again. | Resume sets *Ready (measured)*. |
| F3 | When DevCorePilot is started from inside a Claude Code session, the inherited `CLAUDE_CODE_CHILD_SESSION` marker makes child sessions **disable transcript saving** (resume then impossible). | Parent-session runtime markers are removed from agent environments (`PARENT_SESSION_MARKERS`); user configuration variables are kept. |
| F4 | Windows ConPTY sends a cursor-position request (`ESC[6n`) at start-up and blocks until answered. | Answered by the backend when no terminal view is attached; terminal queries are never replayed from scrollback (prevents duplicate answers being typed into the agent). |
| F5 | `codex.cmd` (npm shim) cannot be spawned safely through `cmd.exe` with arbitrary arguments. | The shim is resolved to `node <codex.js>` and executed directly. |
| F6 | Codex `notify` also sends `agent-turn-complete` for **ephemeral auxiliary threads** (automatic thread-title generation) that have no rollout file and a different `thread-id`. | Such signals are ignored (`belongs_to_session`): accepted only if the thread id matches the session's id or has a rollout in the same cwd. |
| F7 | A Codex turn that fails with an API error (e.g. model not available for the account) sends **no** `notify`. | Status stays *Working (estimated)*; documented limitation. |
| F8 | Codex shows its own folder-trust and update prompts in the TUI. | Left to the user; never auto-answered. |

## Status model

| DevCorePilot state | Claude Code source | Codex source |
|---|---|---|
| Starting | process spawned, no event yet | process spawned |
| Working | `UserPromptSubmit`/`PreToolUse`/`PostToolUse` (measured) | PTY output after user input (estimated) |
| WaitingForInput | `PermissionRequest`, `Notification(permission_prompt / elicitation_dialog)` (measured) | — (not detectable without trusted hooks) |
| Ready | `Stop`, `Notification(idle_prompt)`, `SessionStart` (measured) | `agent-turn-complete` (measured) |
| Stopped | process exit code 0 / `SessionEnd` | process exit code 0 |
| Failed | non-zero exit, spawn error, `StopFailure` | non-zero exit, spawn error |
| Unknown | after app restart until reconciled | idem |

Each status carries a `confidence` field: `measured` or `estimated`. The UI always shows which.

## Persistence: official Claude background mode vs DevCorePilot session host (2026-11-28)

| Criterion | `claude --bg` + `claude attach` | DevCorePilot session host (TD-007) |
|---|---|---|
| Providers | Claude Code only | Every adapter (Claude Code, Codex, future Gemini CLI / OpenCode) |
| Survives UI quit | Yes (Claude's own supervisor) | Yes |
| Survives reboot | No process survives; resume by id | No process survives; opt-in restore through the provider's resume |
| Measured status while UI closed | Claude's own `status: idle/busy` via `claude agents --json` | All documented hooks/notify events queued and replayed |
| Terminal re-attach | `claude attach` draws Claude's TUI in a terminal | Raw PTY scrollback replayed into xterm.js |
| Per-session hooks (`--settings`) | Owned by Claude's supervisor; to be re-verified per version | Passed by DevCorePilot at every launch/resume |

Decision: the session host is the persistence mechanism for all providers. `claude agents --json` is kept for
discovery of sessions started elsewhere; attaching to a Claude background session from DevCorePilot (running
`claude attach <id>` in a PTY) is a possible later interop and would be labelled as such.

## Usage and quotas (Lot A.3, verified live 2026-11-28)

- Claude Code sessions launched by DevCorePilot get `statusLine: { type: "command", command: "<devcorepilot> status-relay" }`
  in their per-launch `--settings`. The relay forwards the documented JSON to DevCorePilot, then prints the user's own
  status line (its command is looked up in `<cwd>/.claude/settings.local.json`, `<cwd>/.claude/settings.json`, then the
  user settings, and run with the same stdin; `padding` / `refreshInterval` / `hideVimModeIndicator` are kept), or a
  compact `model · ctx % · 5h % · 7d %` line when the user has none. `disableAllHooks` is respected (no injection).
- Live check (Claude Code 2.1.332, Team account): `model.id = claude-opus-5-5`, `cost.total_cost_usd` present,
  `context_window.context_window_size = 1000000`, `rate_limits.five_hour` and `seven_day` present after the first reply,
  absent right after a resume until the next reply (as documented).
- Consumption over time = sum of positive deltas of `cost.total_cost_usd` per session (a drop = `/clear`). It is always
  labelled *client estimate*. Context tokens are shown as occupancy, never summed.
- Windows-specific: the user's status line command is run with Git Bash when found (`CLAUDE_CODE_GIT_BASH_PATH`, or
  `<git>\bin\bash.exe`), else `cmd /C` — best effort, as Claude Code's own shell choice is not documented for this case.

## AI memory (Lot A.2, opt-in with consent, verified live 2026-11-28)

| Use | Mechanism | Status |
|---|---|---|
| Summarize a Claude session | `claude -p --resume <id> --fork-session --no-session-persistence --tools "" --strict-mcp-config --disable-slash-commands --settings '{"disableAllHooks":true}' --output-format json --json-schema <schema> --model haiku "<prompt>"` | Documented — **used**. Live: 7–9 s with haiku; result in the JSON envelope; no transcript left (`--no-session-persistence`) |
| Summarize a Codex session | `codex exec fork --ephemeral --skip-git-repo-check --output-schema <file> -c sandbox_mode="read-only" [-m <model>] <id> "<prompt>"` | Documented (CLI help 0.159.0) — implemented, **not yet verified live** |
| Offer memory to a new session | Claude `--append-system-prompt <text>` (≤ 4,000 chars, new sessions only) | Documented — used, verified live (the new session quoted the memory title) |
| Offer memory to Codex | No per-invocation system/developer prompt option confirmed | Not used — Codex gets the MCP server only |
| Memory search for agents | Claude `--mcp-config=<file>` (adds to the user's servers); Codex `-c mcp_servers.devcorepilot_memory.command/args` | Documented — used (`devcorepilot mcp-memory`, read-only, stdio) |

| # | Finding | Handling |
|---|---|---|
| F9 | `--mcp-config <configs...>` is **variadic**: placed before the positional prompt it swallows it (`Error: Input must be provided…`, exit 1). | Always passed as `--mcp-config=<file>`. |
| F10 | Summaries of a session resumed in the user's project also see the session's system context (memory files, policies) and may restate it. | The summary prompt restricts the summary to the user/assistant exchange; items are bounded and editable. |
| F11 | Claude Code's own auto-memory may record facts stated in test prompts (it saved a fictional "decision" during a live test). | Live tests use prompts explicitly marked as tests; the polluted entry was removed. |

## Sessions started outside DevCorePilot (Lot A.5, verified live 2026-11-29)

| Use | Mechanism | Status |
|---|---|---|
| Claude conversations running now | `claude agents --json` (pid, cwd, kind, startedAt, sessionId, name, status) | Documented — used. Live: 4 running interactive sessions listed with idle/busy |
| Claude history | `<config>/projects/<dir>/<session-id>.jsonl`: only `customTitle`, `cwd` and the first non-sidechain user text, from the first 256 KB | Location documented, format internal — **best effort, flagged in the UI** |
| Codex history | `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`: `session_meta` + first `user_message` | Observed — **best effort, flagged** |
| Continue an outside conversation | Claude `--resume <id>`, Codex `resume <id>` | Documented — used (refused while Claude lists it as running) |
| Copy an outside conversation | Claude `--resume <id> --fork-session --session-id <new uuid>` (new id honoured, verified live); Codex `fork <id>` (id discovered like a new session) | Documented — used |
| Take over a conversation running elsewhere | Background: `claude stop <id>` (documented). Interactive: terminate the PID listed by `claude agents --json` after checking it is still that agent, only after explicit confirmation | Used, guarded |
| Codex sessions running elsewhere | No documented listing | Unsupported — the UI asks the user to make sure it is closed before resuming |

## Prompt delivery safety (2026-11-29)

| # | Finding | Handling |
|---|---|---|
| F12 | Right after a turn (`Stop`), Claude Code 2.1.332 displayed its own menu "Teach auto mode about your environment? 1. Yes / 2. Not now / 3. Don't show again — Enter to confirm" with **no hook and no Notification** (the documented Notification types do not cover tips or onboarding). A prompt auto-sent on the measured Ready state was swallowed by the menu and its Enter confirmed "1. Yes", opening `/auto-mode-setup` (cancelled, nothing applied). | Unattended typing removed everywhere (TD-021). Planned: queued prompts delivered at turn end by the documented Stop hook output `{"decision":"block","reason":…}` (Claude continues without keystrokes; 8-continuation cap, `stop_hook_active` set). |
| F13 | `UserPromptSubmit` carries the submitted `prompt` (documented). | Recorded in the activity log and the full-text index (never shown as the agent's message). |
| F14 | Stop hook output `{"hookSpecificOutput":{"hookEventName":"Stop","additionalContext":"…"}}` makes Claude Code 2.1.332 continue the conversation with that text (shown as "Ran 1 stop hook"); `{"decision":"block","reason":"…"}` does too but is shown as "stop hook problem". Verified live, locally and through the session host. | Used for turn-end delivery (TD-023). |
| F15 | After a turn, Claude Code pre-fills its input box with its own suggested next prompt (no event). | Another reason never to press Enter unattended (TD-021). |
| F17 | Linux / macOS: a terminal UI asks the terminal about its capabilities at start (OpenCode 1.19.6 sends DA, XTGETTCAP, DECRQM, kitty graphics and size queries; Codex reads the cursor position). The visible terminal view (xterm.js) answers them; on Windows ConPTY answers itself. When an agent starts while no view of it is open (restore after restart, resume from the list, background start), nothing answers and OpenCode stays on a blank screen even after the view is opened. Started from New session (view opened at once), it works. | Fixed: while no view is attached, the session host answers like the view would (device attributes, status, cursor position, modes reported as not recognised) and leaves the others unanswered; every query is removed from the replayed output so a view opened later never answers twice. Verified on Ubuntu (WSLg): OpenCode started in the background renders normally when opened 15 s later. |
| F18 | Inside WSL the Windows PATH is appended to the Linux one, so agent lookup found Windows npm shims (`/mnt/c/…/npm/opencode`, run through interop with Windows paths). | Fixed: under WSL, executables on Windows drives (`/mnt/<letter>/…`) are never picked; agents must be installed inside the distribution. |
| F19 | Windows: once, OpenCode 1.19.6 started while its terminal was not displayed (created at the same moment as a Claude session) stayed blank when opened later. Not reproduced in three further attempts (background start then single or split view): the interface appears as soon as the view opens. | Observed once, not reproduced; watch for it. |
| F16 | A new git worktree is a new folder for Claude Code 2.1.332: its workspace trust dialog appears again (trust of the main folder or of a parent folder is not inherited), so hooks only start once the user accepts it. | DevCorePilot never answers it (rule); the New session dialog says so when creating a worktree; status stays *estimated* until the user accepts (A.6, 2026-11-29). |
