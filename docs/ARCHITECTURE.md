# DevCorePilot — Architecture

> One workspace. Every coding agent. Total control.

## 1. Overview

```
┌──────────────── DevCorePilot UI process ────────────────┐        ┌──────── devcorepilot-host (detached) ────────┐
│ WebView (React + TS)            Rust core (Tauri 2)      │        │ pty::LocalBackend  (portable-pty)            │
│ ┌──────────────────┐ IPC cmds ┌──────────────────────┐   │ loop-  │   ├─ PTYs + 4 MB scrollback / session         │
│ │ pages, stores    │ ───────▶ │ commands/            │   │ back   │   ├─ scrollback tail on disk (1 MB)           │
│ │ xterm.js  ◀──────┼─Channel──│ session::Session-    │◀──┼─TCP───▶│   └─ answers terminal queries if no view      │
│ └──────────────────┘          │   Manager (status,   │   │ token  │ hooks::HookServer (127.0.0.1)  ◀── relay ──┐ │
│                               │   DB, notifications) │   │        │ event queue while no UI is connected       │ │
│                               │ pty::remote::Remote- │   │        └────────────────────────────────────────────┼─┘
│                               │   Backend            │   │                 │ PTY                                │
│                               │ db (SQLite), git     │   │                 ▼                                    │
│                               └──────────────────────┘   │        claude / codex ── hooks / notify ─────────────┘
└──────────────────────────────────────────────────────────┘        (`devcorepilot hook-relay`)
```

Persistent mode (default): the UI talks to the detached host through `pty::remote::RemoteBackend`.
In-process mode (setting off, or host unavailable): the same `pty::LocalBackend` runs inside the UI
process. The `SessionManager` only sees the `pty::PtyBackend` trait.

## 2. Layers

| Layer | Location | Responsibility |
|---|---|---|
| UI | `src/` | Pages, components, terminals, stores. No business rules about providers. |
| IPC | `src-tauri/src/commands/` | Thin, validated Tauri commands. Errors mapped to a serializable `AppError`. |
| Domain | `src-tauri/src/session/`, `providers/`, `git/`, `prompts/` | Session lifecycle, provider adapters, git operations. |
| Infrastructure | `src-tauri/src/db/`, `pty/`, `hooks.rs` | SQLite, PTY backends (in-process and detached host), local hook server. |

## 3. Provider abstraction

`providers::AgentProvider` (trait) — one implementation per CLI:

```rust
trait AgentProvider: Send + Sync {
    fn id(&self) -> ProviderId;                       // "claude-code" | "codex"
    fn detect(&self, custom_path: Option<&Path>) -> ProviderDetection;
    fn capabilities(&self) -> AgentCapabilities;      // resume, preassigned id, hooks, …
    fn build_launch(&self, req: &LaunchContext) -> Result<LaunchSpec>;  // program, args, env
    fn interpret_hook(&self, payload: &serde_json::Value) -> Option<AgentEvent>;
}
```

The generic `SessionManager` only manipulates `LaunchSpec`, `AgentEvent` and
`SessionStatus`. Adding Gemini CLI / OpenCode = one new adapter + registry entry.

## 4. Session lifecycle

1. UI calls `session_create { project_id, provider, name, mode: New|Resume }`.
2. SessionManager inserts a `sessions` row (status `starting`), asks the adapter for a `LaunchSpec`
   (Claude: `--session-id <uuid> --settings <hooks json>`; Codex: `-c notify=[…]`).
3. The manager sends a `SpawnSpec` (program, argv, cwd, **complete** environment without parent-session markers, size)
   to the `PtyBackend`, which spawns the process in a PTY (ConPTY on Windows, openpty on Unix) — in the host in
   persistent mode, in-process otherwise.
4. A reader thread pumps PTY output into a bounded scrollback (replayed to every newly attached view, atomically with
   registration) and to the subscribed views (Tauri `Channel` → xterm.js, through the host connection if detached).
5. Hook relays post events to the backend's `HookServer`; they reach the manager as backend events, are mapped by the
   adapter into an `AgentSignal`, reduced into a status `{ state, confidence }`, persisted to `session_events`, and
   emitted to the UI.
6. A waiter thread reports the exit code → `stopped` / `failed`, notifications (unless replayed).

### Hook relay
The hook command is the DevCorePilot executable itself: `devcorepilot hook-relay --port P --token T --session S`.
It reads stdin (or the notify JSON argument for Codex), sends one line to `127.0.0.1:P`, and exits within
milliseconds. The server rejects connections without the per-launch random token. No network exposure.

## 5. Persistence and recovery

- SQLite in the app data dir (`<data>/devcorepilot.db`, or `$DEVCOREPILOT_DATA_DIR`), WAL mode, forward-only versioned migrations
  in a transaction, automatic backup copy before running any pending migration.
- **Session host (TD-007).** `devcorepilot pty-host --data-dir <data>` is started detached (Windows: own process group, no
  console, outside the UI's job object, from a versioned copy of the exe — TD-014; Unix: own process group). It holds an
  exclusive lock on `<data>/host/host.lock`, listens on `127.0.0.1:<random>`, writes `<data>/host/endpoint.json`
  (port, 256-bit token, pid, protocol) and exits after 60 s without session and without UI.
- **Protocol (TD-015).** `HELLO{token, protocol}` → `HELLO_OK{hook endpoint, live sessions, pending}` followed by the queued
  events; then requests (spawn / resize / kill / attach / detach / list / goodbye / shutdown), raw `INPUT` and `OUTPUT`
  frames, and `EVENT` frames (first output, exit, hook). One UI at a time.
- **UI start-up.** Connect (or launch) the host → adopt its live sessions (`reattached` event) → apply replayed events
  (hooks and exits that happened while closed; no notification popups) → reconcile what is left in the DB:
  - PID still alive and not owned → **orphan** (offer to terminate).
  - Process gone (e.g. after a reboot) → **recovered**; with *Restore sessions after a restart* on, relaunched through
    the provider's resume (`restored_after_restart`).
  - Otherwise → **historical** (inspect only).
- **Connection loss.** The UI reconnects (at most every 30 s), re-adopts what is still alive and records the rest as
  `host_lost`. Terminal views re-attach automatically.
- **Saved output.** The last 1 MB of each session's terminal output is written to `<data>/scrollback/<id>.log`
  (every 5 s while it changes, and at exit) and replayed read-only for ended sessions.

## 6. Window and process lifecycle

| Action | Effect |
|---|---|
| Close window (Hide) | Window hidden to tray; sessions keep running. |
| Quit, keep sessions (persistent mode) | UI exits; sessions keep running in the host and are re-attached at next start. |
| Stop sessions & quit | Graceful stop, metadata persisted; sessions become resumable. In-process mode always does this. |
| Stop session | Kill child process tree for that session only. |
| Stop all | Confirmation, then stop every owned session. |
| Login (optional) | *Launch at login* starts DevCorePilot hidden in the tray (`--background`). |

## 7. Security

- CSP restricted to self + IPC; no remote content.
- Capabilities file grants only the plugins used (dialog, notification, opener).
- Every command validates inputs (ids, paths must be existing directories registered as projects,
  git refs validated against a safe charset, no shell interpolation — processes are spawned with argv arrays).
- No telemetry. Provider credentials are never read: providers keep their own auth. User secrets (vault, TD-026) live
  only in the OS keychain; the database keeps names and scopes, logs and events never contain values.
- Git writes (stage, commit, discard one file, merge, worktree removal, `branch -d`) are single-purpose commands run only after a confirmation in the UI (TD-024): no `--force`, no `-D`, no `--no-verify`, no push; a conflicting merge is aborted. Checkout refuses a dirty tree.

## 8. Frontend

- React 19, Vite, Tailwind v4 with CSS-variable design tokens (dark default, light option).
- shadcn-style primitives on Radix, Lucide icons, Framer Motion for subtle transitions.
- zustand stores per domain (`projects`, `sessions`, `providers`, `settings`, `ui`).
- `src/lib/api.ts` is the only module that calls `invoke`; it is typed against `src/lib/types.ts`,
  which mirrors the Rust DTOs.

## 9. Usage and AI memory

- **Usage (TD-017).** Claude sessions get `statusLine: "<exe> status-relay"` in their per-launch settings. The relay
  forwards the documented status line JSON through the hook channel (`{"devcorepilot":"statusline"}`), then prints
  the user's own status line. `usage.rs` stores changed samples in `usage_samples` and derives quotas and consumption.
- **AI memory (TD-018, opt-in).** `memory.rs` runs the provider CLI on a fork of the conversation (`claude -p
  --fork-session --no-session-persistence …` / `codex exec fork --ephemeral …`) when a session ends (sink
  `session_ended`), on demand or for catch-up; stores `ai_memories` + `ai_memories_fts`; builds the context offered to
  new sessions. `mcp.rs` is the read-only stdio MCP server (`devcorepilot mcp-memory --data-dir <dir>`), opened with a
  read-only SQLite connection.
