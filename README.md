# DevCorePilot

**The Ultimate AI Coding Workspace** — by YallApps.

> One workspace. Every coding agent. Total control.

DevCorePilot is a local-first desktop app (Windows, macOS, Linux) that runs **real** Claude Code and
OpenAI Codex CLI sessions in integrated terminals, tracks their status through the providers'
documented events, and keeps your sessions, projects, Git worktrees, prompts and project memory
organized — with no account and no cloud backend.

Download: [yallapps.github.io/devcorepilot](https://yallapps.github.io/devcorepilot/) · Security model and how to report a
vulnerability: [`SECURITY.md`](SECURITY.md) · [Code signing policy](#code-signing-policy).

## Features (v0.1)

| Area | What you get |
|---|---|
| Agents | Auto-detection of Claude Code, Codex, Gemini CLI and OpenCode (path, version, credentials presence), custom executable paths, extra launch arguments (permission-bypass flags are refused) |
| Sessions | Real CLI processes in PTYs (ConPTY / openpty), several at once, names, projects, search & filters, archive, history |
| Status | Working / Needs input / Ready / Stopped / Failed — **measured** from documented hooks (Claude Code, Gemini CLI), `notify` (Codex) and plugin events (OpenCode), otherwise explicitly marked *estimated* |
| Persistence | Sessions survive closing and quitting the app (detached session host), saved terminal output for ended sessions, optional restore after a reboot and launch at login; SQLite with versioned migrations and pre-migration backup; crash reconciliation |
| Resume | `claude --resume <id>` (id pre-assigned with `--session-id`), `codex resume <id>` (id captured from the session) |
| Outside sessions | Lists Claude conversations running in other terminals and recent Claude / Codex history; resume, copy (fork) or take over (confirmed) |
| Plain terminals | PowerShell, PowerShell 7, cmd, WSL, Git Bash (Windows); bash, zsh, fish, sh (macOS / Linux) as sessions next to the agents — measured running / exit only, kept alive by the session host |
| Terminal | xterm.js, resize, ANSI colors, scrollback, search, copy/paste, clickable links |
| Workspace | Single / two / four resizable panels mixing providers; details panel with Git, activity timeline |
| Git | Branch, status, diff viewer, commit log, safe branch switching, same-folder conflict warning; **worktrees end to end**: start a session on its own branch, review changes file by file, stage and commit after confirmation, merge into the base at the end (confirmed, `--no-ff`, cancelled on conflict), remove the worktree (never forced) |
| Prompt queue | Queue, reorder, edit; **turn-end delivery** for Claude Code (and Codex with its optional hooks) through the documented Stop hook — nothing is typed; otherwise "Type next now" (never typed unattended — TD-021 / TD-023); broadcast and scheduled prompts are delivered at the next turn end |
| Organization | Groups and sub-groups, pinning, colors, session templates, Ctrl/⌘+K command palette with full-text search in conversations and memory, export to Markdown / PDF, open in VS Code / Cursor / Windsurf / Zed, queue a prompt in several sessions, scheduled prompts |
| Prompt library | Categories, tags, favorites, `{{variables}}`, project templates |
| Handoff | Editable handoff package between any two agents built only from observable data |
| AI memory (opt-in) | Session summaries written by your own CLI after explicit consent, searchable (FTS5), editable, offered to new sessions, local MCP server for agents, catch-up of past sessions |
| Project memory | Architecture, conventions, decisions, dependencies, issues, instructions — edit, export, delete |
| Secrets | API tokens and other values in the OS keychain (Credential Manager / Keychain / Secret Service), per project or global, injected as environment variables into new sessions — never in clear, never in logs |
| Usage & quotas | Claude Code 5-hour / 7-day quota bar, consumption by session / day / project / model (cost labelled as a client estimate), optional queue pause at a ceiling — from the documented status line data, your own status line kept |
| Analytics | Sessions and agent run time per day / provider / project — measured only, no invented tokens or costs |
| Desktop | Tray, Hide vs Quit (keep or stop sessions) vs Stop all, launch at login, single instance, native notifications (click opens the session, sound, per-session mute, grouping), dark & light themes, shortcuts |

## Requirements

- At least one of Claude Code, Codex CLI, Gemini CLI or OpenCode (1.x) installed and signed in with their own official login.
- Git (for Git features).
- Windows 10 1809+ / macOS 11+ / Ubuntu 22.04+ (WebKitGTK 4.1).

## Development

```bash
npm install
npm run tauri dev        # run the app
npm test                 # frontend tests (Vitest + Testing Library)
npm run typecheck
cd src-tauri && cargo test   # backend tests: real PTYs, real git, hook server
```

Prerequisites: Node 20+, Rust stable, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
(Windows: MSVC C++ build tools + WebView2; Linux: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev`).

### Live smoke test against the real CLIs

Not part of CI (it uses your agent accounts). It drives the real `SessionManager`, hook server
and hook relay, and never answers trust or permission prompts:

```bash
cd src-tauri && cargo build && cargo build --example live_smoke
./target/debug/examples/live_smoke claude-code /path/to/trusted/project "Reply with exactly OK"
DCP_SMOKE_RESUME=1 ./target/debug/examples/live_smoke claude-code /path/to/project "Reply with OK"
DCP_SMOKE_EXTRA="-c model=<model>" ./target/debug/examples/live_smoke codex /path/to/trusted/project "Reply with OK"
# Through the real detached session host: second turn while the UI is disconnected, then re-adoption.
DCP_SMOKE_HOST=1 ./target/debug/examples/live_smoke claude-code /path/to/trusted/project "Reply with exactly OK"
```

`DEVCOREPILOT_DATA_DIR=<folder>` runs the app on an isolated profile (own database and session host), which is how
the UI is driven end to end without touching your real data.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Technical decisions](docs/TECHNICAL_DECISIONS.md)
- [Provider capabilities](docs/PROVIDER_CAPABILITIES.md) — what each CLI officially supports, and what DevCorePilot relies on
- [Roadmap & feature matrix](docs/ROADMAP.md)
- [Changelog](CHANGELOG.md)
- [Release, signing & notarization](docs/RELEASE.md)

## Known limitations

- **Processes cannot survive a reboot.** After a restart, sessions that were running can be relaunched through the
  provider's resume (opt-in); the screen is then the provider's own redraw of the conversation (saved output is
  kept per session, not per run). A host started by an older version with a different protocol keeps its sessions, but
  the new UI cannot attach to them until they end (it says so in Settings).
- **Codex status is partly estimated** unless you install DevCorePilot's Codex hooks (Settings › Agents › Codex) and
  trust them in Codex (`/hooks`): without them only turn completion is reported. A turn
  that ends with an API error sends no notification, so the status stays *Working (estimated)*.
- **Codex session id** is captured from the session file (observed format) or the first turn
  notification; until then a Codex session cannot be resumed from DevCorePilot.
- **Claude hooks require workspace trust.** In a folder Claude Code has not trusted yet, the trust
  dialog appears in the terminal; statuses are estimated until you accept it. A new worktree is a new folder for
  Claude Code, so it asks again there.
- Terminals: WSL opens the default distribution; choosing another one is not offered yet.
- AI memory: offering memory to new sessions works for Claude Code only (Codex gets the MCP server); Codex summaries
  are implemented but not yet verified live. Summaries are model output: review them in the Memory page.
- Usage and quotas are available for Claude Code only (status line). Quotas exist only for subscription accounts and
  appear after the first reply of a session. Codex usage needs trusted hooks (not installed by DevCorePilot yet).
- Secrets: an agent that prints a secret puts it in its own terminal output, which DevCorePilot saves for ended
  sessions (last 1 MB). Linux needs a Secret Service (GNOME Keyring, KWallet…); without one, saving a secret fails
  (no plain-text fallback).
- UI languages: English and French (Settings › Appearance › Language); error messages from the core stay in English.
- Verified end-to-end on Windows 11. Linux validated on Ubuntu 24.04 (WSLg): terminals, session host,
  Git, secret vault, OpenCode; Linux packages are not published yet. macOS is compiled and tested by CI
  but not validated manually.
- Linux / macOS: an agent started while its terminal is not displayed (restore, resume from the list)
  may wait for terminal replies and show a blank screen (OpenCode); start it from *New session*.

## Privacy

No telemetry, no account, no upload. Data lives in the OS app-data folder
(`com.yallapps.devcorepilot`). DevCorePilot never reads provider credentials — it only checks
whether they exist. The only network request DevCorePilot makes itself is the optional update check
(github.com), off until the user agrees. Full policy:
[yallapps.github.io/devcorepilot/privacy](https://yallapps.github.io/devcorepilot/privacy/).

## Code signing policy

Windows installers are intended to be signed through the [SignPath Foundation](https://signpath.org)
free code signing program for open-source projects (application pending). Until then the installer
is not code-signed; update packages are always signed with the project's own key and verified by the
app before installation (see [`docs/RELEASE.md`](docs/RELEASE.md)).

- Builds are produced only by the public GitHub Actions workflow
  [`.github/workflows/release.yml`](.github/workflows/release.yml) from tagged commits of this
  repository; no locally built binary is ever released or signed.
- Committers and reviewers: members of the [YallApps](https://github.com/yallapps) GitHub organization.
- Approvers (release signing): owners of the [YallApps](https://github.com/yallapps) GitHub organization.
- Every release is approved manually before it is published.
- Privacy: this program does not transfer any information to other networked systems unless
  specifically requested by the user or the person installing or operating it; the optional update
  check is described in the [privacy policy](https://yallapps.github.io/devcorepilot/privacy/).

## License

DevCorePilot is free software, released under the [GNU General Public License v3.0](LICENSE)
(GPL-3.0-only). You may use, study, share and modify it; versions you distribute must stay under the
same license, with their source code.

© 2026 YallApps.
