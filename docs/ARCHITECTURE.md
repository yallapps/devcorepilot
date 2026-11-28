# DevCorePilot — Architecture

> One workspace. Every coding agent. Total control.

## 1. Overview

```
┌──────────────────────────── DevCorePilot process ─────────────────────────────┐
│  WebView (React + TS)                         Rust core (Tauri 2)             │
│  ┌──────────────────────────┐   IPC cmds   ┌───────────────────────────────┐  │
│  │ App shell / pages        │ ───────────▶ │ commands/ (validated inputs)  │  │
│  │ zustand stores           │              │                               │  │
│  │ xterm.js terminals  ◀────┼── Channel ── │ session::SessionManager       │  │
│  │                     ◀────┼── events ─── │   ├─ pty::PtyHost (portable-pty)│ │
│  └──────────────────────────┘              │   ├─ providers::{Claude,Codex}│  │
│                                            │   └─ status reducer           │  │
│                                            │ hooks::HookServer (127.0.0.1) │◀─┼── hook relay
│                                            │ db::Database (SQLite, WAL)    │  │   (same exe,
│                                            │ git:: (git CLI)               │  │   `hook-relay`
│                                            └───────────────────────────────┘  │   subcommand)
└───────────────────────────────────────────────────────────────────────────────┘
        │ PTY                                   ▲ stdin JSON
        ▼                                       │
   claude / codex child processes ──── hooks / notify ───┘
```

## 2. Layers

| Layer | Location | Responsibility |
|---|---|---|
| UI | `src/` | Pages, components, terminals, stores. No business rules about providers. |
| IPC | `src-tauri/src/commands/` | Thin, validated Tauri commands. Errors mapped to a serializable `AppError`. |
| Domain | `src-tauri/src/session/`, `providers/`, `git/`, `prompts/` | Session lifecycle, provider adapters, git operations. |
| Infrastructure | `src-tauri/src/db/`, `pty/`, `hooks/` | SQLite, PTY host, local hook server. |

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
3. `PtyHost` spawns the process in a PTY (ConPTY on Windows, openpty on Unix), with cwd = project/worktree.
4. A reader thread pumps PTY output into: a bounded ring buffer (scrollback replay for re-attached views),
   and the subscribed Tauri `Channel` (xterm.js).
5. Hook relays post events to `HookServer`; events are mapped by the adapter into `AgentEvent`,
   reduced into a `SessionStatus { state, confidence }`, persisted to `session_events`, and emitted to the UI.
6. A waiter thread records exit code → `stopped` / `failed`, triggers notifications.

### Hook relay
The hook command is the DevCorePilot executable itself: `devcorepilot hook-relay --port P --token T --session S`.
It reads stdin (or the notify JSON argument for Codex), sends one line to `127.0.0.1:P`, and exits within
milliseconds. The server rejects connections without the per-launch random token. No network exposure.

## 5. Persistence and recovery

- SQLite in the app data dir (`<data>/devcorepilot.db`), WAL mode, forward-only versioned migrations
  in a transaction, automatic backup copy before running any pending migration.
- Each running session stores its child PID. On startup, sessions left `starting|working|waiting|ready`
  are reconciled:
  - PID still alive and not owned → **orphan** (offer to terminate; we cannot re-attach a PTY owned by a dead process).
  - Provider session id known and provider supports resume → **resumable**.
  - Otherwise → **historical** (inspect only).

## 6. Window and process lifecycle

| Action | Effect |
|---|---|
| Close window (Hide) | Window hidden to tray; sessions keep running. |
| Quit | Confirmation listing running sessions; graceful stop, metadata persisted; sessions become resumable. |
| Stop session | Kill child process tree for that session only. |
| Stop all | Confirmation, then stop every owned session. |

A detached cross-restart supervisor (sessions surviving a Quit) is **not** in v0.1 — see TECHNICAL_DECISIONS TD-007.

## 7. Security

- CSP restricted to self + IPC; no remote content.
- Capabilities file grants only the plugins used (dialog, notification, opener).
- Every command validates inputs (ids, paths must be existing directories registered as projects,
  git refs validated against a safe charset, no shell interpolation — processes are spawned with argv arrays).
- No telemetry. No secrets read or stored: providers keep their own auth.
- Destructive git actions (checkout with dirty tree, worktree removal) require explicit confirmation flags.

## 8. Frontend

- React 19, Vite, Tailwind v4 with CSS-variable design tokens (dark default, light option).
- shadcn-style primitives on Radix, Lucide icons, Framer Motion for subtle transitions.
- zustand stores per domain (`projects`, `sessions`, `providers`, `settings`, `ui`).
- `src/lib/api.ts` is the only module that calls `invoke`; it is typed against `src/lib/types.ts`,
  which mirrors the Rust DTOs.
