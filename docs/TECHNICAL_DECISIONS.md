# Technical Decisions

| ID | Decision | Rationale | Alternatives rejected |
|---|---|---|---|
| TD-001 | Tauri 2 + Rust + React/TS/Vite | Small binaries, native performance, Rust for process/PTY work. | Electron (size, memory). |
| TD-002 | `portable-pty` for PTYs | Mature (wezterm), ConPTY on Windows, openpty on macOS/Linux, one API. | Raw ConPTY bindings; `tauri-plugin-pty` (thin wrapper, less control). |
| TD-003 | `rusqlite` (bundled SQLite) + hand-written versioned migrations | No external SQLite needed on any OS; migrations are plain SQL run in a transaction with a pre-migration backup. | sqlx (async + compile-time DB not needed), Diesel (heavy). |
| TD-004 | Status from provider hooks/notify, never from screen scraping | The spec forbids unreliable text matching. Each status carries `measured`/`estimated`. | Regex on terminal output. |
| TD-005 | Hook relay = same executable with `hook-relay` subcommand + loopback TCP with per-launch token | Cross-platform, no extra binary to ship, no dependence on bash/PowerShell/curl presence. | Named pipes (platform-specific), writing files (polling), HTTP server crate (extra deps). |
| TD-006 | Claude sessions get a pre-assigned UUID via `--session-id` | Exact resume via `--resume <id>`, no guessing. | Parsing transcripts (format declared unstable). |
| TD-007 | v0.1: PTY host lives in the app process; closing the window hides to tray; Quit stops sessions gracefully and they become resumable | A detached PTY supervisor that survives app exit is equivalent to building tmux for 3 OSes. Provider resume gives the user their conversation back. Claude's official `--bg`/`attach` is a candidate for a later “persistent mode” for Claude only. | Custom daemon (high risk), tmux (not on Windows). |
| TD-008 | Codex session id from notify `thread-id`, with best-effort rollout `session_meta` matching | Codex cannot pre-assign ids. Rollout files are observed but undocumented, so matching is a fallback flagged as such. | Requiring users to copy ids. |
| TD-009 | Git via the `git` CLI, argv-only, never via shell | Matches user's git config/credentials, no libgit2 build on 3 OSes. | git2-rs. |
| TD-010 | Terminal output streamed with `tauri::ipc::Channel<Vec<u8>>`-style batched chunks (base64-free raw bytes) | Ordered, fast, per-terminal; avoids global event fan-out. | Global `emit` events per chunk. |
| TD-011 | Frontend state with zustand | Minimal, no boilerplate. | Redux. |
| TD-012 | No auto-submit to an agent unless its last state is `Ready` with `measured` confidence | Prevents accidental approval of a permission prompt. | Time-based heuristics. |
| TD-013 | Tailwind v4 + CSS variables tokens, shadcn-style components written in-repo | Full design control, theming, no runtime CSS-in-JS. | MUI/Chakra (generic look). |
