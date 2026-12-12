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
| 6 | Tests, CI matrix, packaging, release automation | 🟡 local Windows preview verified 2026-11-29 (unsigned NSIS / MSI from `tauri build`; installed per user; Claude session with measured hooks through the installed host, quit → relaunch re-attach, host idle exit); published at github.com/yallapps/devcorepilot (GPL-3.0); CI green on Windows, macOS and Ubuntu (2026-11-29: build, typecheck, frontend and Rust tests incl. real PTYs and the session host); v0.2.0 released (Windows NSIS installer, signed update package, latest.json, checksums; page live on yallapps.github.io/devcorepilot); installer code signing not configured yet |
| B.7 | Security: independent review of the attack surface, per-session hook tokens, refusal of auto-approval options in any spelling (saved and at launch), safe `cmd.exe` fallback, pre-auth limits on local servers, private data folder, git `core.fsmonitor` off, project status lines never run, `opener` scope, dependency audit (SQLite CVE fixed), `SECURITY.md` | ✅ (tests + live: refused configs through the real IPC, Claude session with measured hooks through the session host using the per-session token) |
| B.9 | Interface in English and French: language setting (system / English / Français) applied immediately, about 930 messages, notifications and tray menu in the same language, dates and numbers in the interface language | ✅ (typecheck + key/placeholder completeness test + live via the real UI: French everywhere checked, persistence across reload, back to English, native side updated) |
| R.1 | Signed automatic updates: Tauri updater plugin, packages signed with the project key and signed version required, opt-in check (asked once) twice a day, background download, “Restart to update” disabled while an agent works, sessions re-attached through the session host; release workflow builds the signed NSIS installer, `latest.json` and checksums on a draft release | ✅ locally (real 0.2.0 → 0.2.1 update with a PowerShell session kept alive, same PID and state; a tampered 0.2.2 announcement refused); v0.2.0 released 2026-11-29 on GitHub (signature, checksums and installed build verified before publication) |
| R.2 | Microsoft Store: MSIX package signed by the Store (no SmartScreen warning, Store-managed install and updates), developer account and app identity on the user’s side; alternative to a paid certificate if the source stays private (SignPath’s free signing requires open source) | ⏳ |
| A.1 | Persistent sessions: detached session host, reconnection, saved output, restore after restart, launch at login | ✅ (Windows verified live: real host process + Claude Code, real UI via CDP) |
| A.6 | Worktrees end to end: new session in its own worktree/branch, Changes review (per-file diff, stage, confirmed commit, confirmed discard), proposed merge at session end (`--no-ff`, aborted on conflict), worktree removal with `branch -d` | ✅ (Windows verified live via the real UI: worktree created, Claude launched in it, review → commit → merge → conflict aborted → removal with unmerged branch kept) |
| B.1 | Gemini CLI and OpenCode adapters: detection, launch, resume (and OpenCode copy), measured statuses through documented hooks / plugin events, memory MCP server, handoff target | 🟡 OpenCode verified live on Linux (2026-11-29: plugin events session.created → id, chat.message → working, session.status, session.idle → measured Ready, reply received; resume with --session restores the conversation); Gemini CLI live check pending (sign-in) |
| B.3 | Conflicts between sessions (TD-032): files changed in several working folders of a project (main folder, worktrees) and the conflicts `git merge-tree` predicts for their commits — badge on the session list, Overlaps section in the session details, Worktrees tab, prediction in the merge dialog, one in-app notice per new predicted conflict; measured only while live sessions work in two or more folders | ✅ (2026-12-01, Windows via the real UI: two shell sessions in two worktrees → shared file, then predicted conflict + notice; prediction confirmed by the real merge, cancelled on `a.txt`, main untouched; French checked; git unit tests on real repositories) |
| UI.1 | Redesign: black and electric blue only (dark and light), JetBrains Mono built in, new sidebar (status filters, numbered sessions, quotas, icon row), Claude mode (Claude Code only everywhere, Claude panel), workspace tabs, Alt+1…9 | ✅ (2026-12-12, Windows via the real UI: dark and light, Claude mode with a live Claude session, tabs, French) |
| B.10 | Every agent session on the computer, whatever started it (TD-033): Claude from `claude agents --json`, Codex / Gemini CLI / OpenCode from the process list, launcher named, own sessions left out | ✅ (2026-12-12, Windows: 9 Claude sessions of another manager and 1 of another DevCorePilot listed with their documented status and launcher; Codex, Gemini CLI and OpenCode each found once with their folder; an OpenCode started from PowerShell shown with launcher and unknown status; no false entry during agent detection) |
| C.1 | Claude sessions, daily use: permission requests shown with their target, per-session Claude options (model, effort, permission mode, extra folders), conversation view (measured / whole conversation estimated), files dropped on terminals, context-nearly-full warning, compaction and subagents followed, project Claude configuration tab, interrupt button | ✅ (2026-12-12, Windows via the real UI with live Claude Code: real permission request shown and never answered, options on the real `claude.exe` command line and kept on resume, conversation read from a real 61-turn transcript, a background Explore subagent counted, interrupt → Ready estimated; drop verified through Tauri's drop event, not with a mouse from Explorer; context warning covered by tests, not reached live) |
| B.6 | Benchmarks: launch → usable interface 748 ms, 208 MB idle, 362 MB with 3 terminals (0.5.0, docs/BENCHMARKS.md) | ✅ Windows (2026-12-12); macOS / Linux not measured |
| B.4 | Linux validated on a real Ubuntu 24.04 desktop session (WSLg): build from the public repository, frontend and Rust tests, the app window, bash / zsh terminals in a project, Git panel, session host persistence across quit → relaunch (same PID and shell state), secret vault through Secret Service (value only in the process environment), OpenCode agent; Windows tools on a WSL PATH ignored | ✅ Linux (2026-11-30: .deb and AppImage built by the release workflow, installed .deb verified — launch, bash session kept across quit → relaunch, uninstall; AppImage starts); F17 fixed; macOS not validated (no Mac) |
| B.5 | Plain terminals next to agents: PowerShell, PowerShell 7, cmd, WSL, Git Bash (Windows); bash, zsh, fish, sh (macOS / Linux); measured Running / exit only; survive quitting the UI; new shell on resume | ✅ (Windows verified live via the real UI: PowerShell, cmd, WSL and Git Bash in the project folder, a PowerShell variable kept across quit → relaunch through the session host; macOS / Linux shells unit-tested only) |
| A.8 | Secret vault: OS keychain only (Credential Manager / Keychain / Secret Service), per-project or global, injected into new sessions' environment, names only in DB and activity log | ✅ (Windows verified live: real Credential Manager round trip, secret added and deleted via the real UI, value received by a process launched through the session host, no clear text in the profile; macOS / Linux keychains compiled, not yet validated) |
| TD-025 | Opt-in Codex hooks (`hooks.json`, user trusts them in `/hooks`): measured approval / working states, session id at start, turn-end delivery for Codex | 🟡 installer, relay and delivery implemented and tested (unit + real UI on an isolated Codex home, relay inert outside DevCorePilot); Codex actually running the hooks needs the user's trust in `/hooks` — live check pending |
| TD-023 | Turn-end delivery of queued, broadcast and scheduled prompts through the documented Claude Stop hook (local and session host) | ✅ (Windows verified live: FIRST → SECOND → THIRD delivered without keystrokes, through the host and in the real UI) |
| A.4 | Organization: groups / sub-groups, pin, colors, templates, Ctrl+K palette, FTS5 search (sessions + memory), Markdown / PDF export, open in editor, queue in several sessions, scheduled prompts (queued) | ✅ (Windows verified live via the real UI; unattended typing removed — TD-021) |
| A.7 | Notifications: optional sound, per-session mute, grouping of bursts, click opens the session | ✅ (Windows: delivery, sound and mute verified live via the toast history; click path verified up to the UI event — the banner did not show on the test machine, so the OS click itself is not live-verified) |
| A.5 | Sessions started outside DevCorePilot: running Claude sessions (documented), Claude / Codex history (best effort, flagged), resume, copy (fork), confirmed take-over | ✅ (Windows verified live with Claude Code; Codex resume/fork not yet live-verified) |
| A.2 | AI memory (opt-in, consent): summaries by the user’s CLI, local storage with FTS5 search, edit / pin / delete / notes, offered to new sessions, local MCP server, catch-up of past sessions | ✅ (Windows verified live with Claude Code; Codex summary implemented, not yet live-verified) |
| A.3 | Usage & quotas: status line capture (chaining the user’s own), permanent quota bar, consumption by session / day / project / model, queue pause at a ceiling | ✅ (Windows verified live with Claude Code; Codex unsupported by provider) |

## Feature matrix

| Feature | Claude Code | Codex | Notes |
|---|---|---|---|
| Detection (path, version, credentials presence) | ✅ | ✅ | npm shims resolved to `node script` |
| Launch in real PTY | ✅ live-tested | ✅ live-tested | |
| Resume stopped session | ✅ live-tested | 🟡 launches `codex resume <id>`; no event until next turn | |
| Precise status | ✅ measured via hooks | 🟡 turn-complete measured; approval / working measured with the opt-in Codex hooks once trusted (TD-025) | F6/F7 in PROVIDER_CAPABILITIES |
| Notifications | ✅ needs input, turn complete, failures | ✅ turn complete, exits | |
| Prompt queue | ✅ turn-end delivery via the documented Stop hook (live-tested, also through the host); manual "Type next now" | 🟡 Stop hook delivery with the opt-in Codex hooks (live check pending); otherwise manual | TD-021, TD-023, TD-025 |
| Handoff (as initial prompt) | ✅ | ✅ | ≤ 20 000 chars (command-line limit) |
| Usage & quotas | ✅ live-tested (status line: cost estimate, context, 5h/7d windows) | ⛔ no documented feed without trusted hooks; shown as “without data” | TD-017 |
| Pause queued prompts at a usage ceiling | ✅ live-tested | n/a | never sends or approves anything |
| Survives UI quit (session host) | ✅ live-tested | ✅ integration-tested (same mechanism) | TD-007 |
| Restore after reboot | ✅ live-tested (`--resume`, simulated reboot) | 🟡 via `codex resume <id>` once the id is known | opt-in |

## Next

Prioritized plan:

1. Live check of the Codex hooks once trusted in `/hooks` (approval state, session id, Stop delivery); then `PostModelRequest` token usage (sub-fields undocumented: observe first).
2. Live verification of Codex memory summaries (`codex exec fork --ephemeral`).
3. Live verification of Codex resume / fork of outside sessions.
4. Manual check: clicking a notification banner opens its session (Windows, macOS, Linux).
5. v0.3.0 with Linux (released 2026-12-01); B.3 done; Gemini CLI live check (sign-in); B.6 done (docs/BENCHMARKS.md); then B.2; B.8 proposal only.
6. SignPath code signing request (open-source program) so the installer stops triggering SmartScreen; then R.2 Microsoft Store. Done: public repository (GPL-3.0), v0.2.0 released with signed automatic updates, page and privacy policy on yallapps.github.io/devcorepilot.
7. Manual validation on macOS (Apple Silicon + Intel) and Ubuntu, including the session host.

## Technical risks

| Risk | Impact | Mitigation |
|---|---|---|
| Claude hook trust dialog in new folders | Status estimated until trusted | UI explains; `estimated` badge |
| Codex hooks need hash-trust | No approval detection | opt-in installation, honest UI |
| CLI flag / event drift between versions | Launch failures or missing statuses | version shown, live smoke test, capability gating |
| Session host left running | Background process after quit | Exits after 60 s without session and UI; single host per profile (lock file) |
| Host and UI versions differ after an update | Incompatible protocol | Idle host replaced automatically; busy host kept, UI falls back to in-process sessions and says so |
| Orphaned processes after crash | Resource leak | PID persisted, orphan reconciliation at startup (on Windows the OS closes the ConPTY and terminates children) |
| macOS notarization / Windows signing | Install friction | docs/RELEASE.md |
