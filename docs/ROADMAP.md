# Roadmap & Feature Matrix

Status: ✅ done & tested · 🟡 partial · ⏳ planned · ⛔ blocked by provider

## Phases

| Phase | Scope | Status |
|---|---|---|
| 0 | Investigation, architecture, provider capabilities | ✅ |
| 1 | Tauri shell, theme, SQLite + migrations, projects, provider abstraction, settings | ✅ |
| 2 | Detection, real CLI launch in PTY, live terminal, input, process management | ✅ (Windows verified live) |
| 3 | Multi-session, persistence, resume, status, search, notifications, tray/hide | ✅ (Windows verified live) |
| 4 | Split view, git integration, worktrees, prompt library, prompt queue | ✅ |
| 5 | Cross-agent handoff, project memory, usage analytics | ✅ first version |
| 6 | Tests, CI matrix, packaging, release automation | 🟡 workflows written, not yet run on GitHub; signing not configured |

## Feature matrix

| Feature | Claude Code | Codex | Notes |
|---|---|---|---|
| Detection (path, version, credentials presence) | ✅ | ✅ | npm shims resolved to `node script` |
| Launch in real PTY | ✅ live-tested | ✅ live-tested | |
| Resume stopped session | ✅ live-tested | 🟡 launches `codex resume <id>`; no event until next turn | |
| Precise status | ✅ measured via hooks | 🟡 turn-complete measured, rest estimated | F6/F7 in PROVIDER_CAPABILITIES |
| Notifications | ✅ needs input, turn complete, failures | ✅ turn complete, exits | |
| Prompt queue auto-send | ✅ live-tested (gating verified) | ✅ after a measured turn completion | TD-012 |
| Handoff (as initial prompt) | ✅ | ✅ | ≤ 20 000 chars (command-line limit) |
| Token usage | ⏳ statusline-based capture | ⏳ trusted hooks (opt-in) | never fabricated |

## Next

1. Run CI on GitHub; manual validation on macOS (Apple Silicon + Intel) and Ubuntu.
2. Plain shell terminal sessions (PowerShell / cmd / WSL / bash / zsh) with default-shell setting.
3. Persistent mode: optional detached host so sessions survive Quit (evaluate Claude `--bg`/`attach`).
4. Opt-in Codex hooks installer (with trust explanation) for approval detection.
5. Token usage from Claude statusline JSON (measured) — clearly labelled.
6. Cross-session conflict detection on overlapping modified files across worktrees.
7. Code signing / notarization, updater with signature verification.
8. i18n (French first).

## Technical risks

| Risk | Impact | Mitigation |
|---|---|---|
| Claude hook trust dialog in new folders | Status estimated until trusted | UI explains; `estimated` badge |
| Codex hooks need hash-trust | No approval detection | opt-in installation, honest UI |
| CLI flag / event drift between versions | Launch failures or missing statuses | version shown, live smoke test, capability gating |
| Orphaned processes after crash | Resource leak | PID persisted, orphan reconciliation at startup (on Windows the OS closes the ConPTY and terminates children) |
| macOS notarization / Windows signing | Install friction | docs/RELEASE.md |
