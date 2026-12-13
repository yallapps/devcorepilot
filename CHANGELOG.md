# Changelog

## 0.7.0 — 2026-12-13 (preview, Windows and Linux)

### Added
- **Right-click a session** in the sidebar for every action on it. New actions: new session in the same folder,
  pin or unpin, show the folder, copy its path, copy the conversation ID.

### Changed
- **Compact sidebar.** A running session takes one line instead of a two-line card, so many more fit on screen. What
  it waits for shows on a second line, and its folder, status and Alt+number shortcut are in the tooltip. Header,
  search and filters are tighter, and the filters fit on one row.
- **Black and neutral grey theme** instead of electric blue, with no glow. Colour only carries meaning: green ready,
  amber waiting, red error, and a discreet tone per agent. The light theme is neutral too.

### Fixed
- **Prompts queued for the end of a turn are never run twice.** A prompt is marked sent before it leaves and goes
  back to the queue only if the agent did not get it. A turn end and "Send next" at the same moment send it once.
  A Codex helper thread sharing the session's hooks no longer gets the user's prompts. After Codex `/new`,
  queued prompts are sent by hand.
- **A session's process must have started with the session** before it is kept or terminated. "Terminate" never
  ends an unrelated program that reused the process ID (the Claude desktop app, your own terminal), and that program
  no longer blocks a resume. A process started with the session blocks a second start whatever its executable name,
  and "Terminate" ends it. A still-running OpenCode, Gemini CLI or terminal session is recognised after a restart,
  and a reattached session keeps its start time.
- **Session host.** Losing the connection twice within 30 s no longer records running sessions as failed. Two
  DevCorePilot windows no longer take the host from each other in a loop.
- **Starting a session.** A database error while starting no longer leaves the session "already running" until the
  app restarts. A session that did start is never reported as a failed launch.
- **`.cmd` launchers in a folder with a space or parentheses** start correctly with a session name or a prompt
  holding spaces. So do listing Claude sessions, stopping one running elsewhere, the version check and summaries.
- **Git.** A file whose name holds `*`, `?`, `[` or a leading `:` is staged, unstaged, discarded and diffed
  alone (names were read by git as patterns).
- **Worktrees.** Removing a worktree on Windows forgets it whatever the path spelling, without touching the disk.

### Known limits
- A window that lost the session host twice in a row leaves it to the other window until it is restarted, and it
  does not say so yet.

## 0.6.0 — 2026-12-12 (preview, Windows and Linux)

### Added
- **What Claude asks permission for, without opening the terminal.** A session waiting for an approval shows the tool
  and what it acts on ("Permission requested: Bash — npm test", a file path relative to the session folder) in the
  sidebar, the details and the notification, from the documented `PermissionRequest` fields. Nothing is ever approved.
- **Claude options per session.** New session › Claude options: model (`--model`), effort (`--effort`), permission mode
  (Ask, Accept edits, Plan — modes where Claude acts without asking are not offered) and extra folders (`--add-dir`).
  Kept with the session (a resume starts it the same way) and with templates.
- **Conversation view.** Session menu › Conversation: prompts, tools used and answers, latest turn first in view, with a
  search. *Measured* from the documented events DevCorePilot saw, or the *whole* conversation read from Claude Code's
  file (*estimated*: its format is not documented). A copy of an outside conversation opens on its whole history; the
  card of a session running elsewhere has it too.
- **Drop files on a terminal** to insert their paths at the prompt (quoted when needed, never followed by Enter);
  Claude Code reads an image from its path. Ctrl+V with no text says how to paste an image (Alt+V).
- **Context nearly full.** Measured from Claude's status line: the session is marked in the list (`ctx 85%`) and a
  notification says so once (Settings › Usage, default 80 %, can be off), again only after the context went down.
- **Subagents** running for a session (documented `SubagentStart` / `SubagentStop`) are counted in the list and named
  in the details, also while they run in the background after the turn ended.
- **Project › Claude**: the project's `CLAUDE.md`, commands, skills, subagents, MCP servers of `.mcp.json` (names and
  transport only, never their keys) and settings files, each one click from the editor.
- **Interrupt** button on a working agent (sends Escape, the agents' documented interrupt key, only on that click).
- **Benchmarks** (docs/BENCHMARKS.md): 0.5.0 is usable 0.75 s after launch and uses about 208 MB idle on the
  reference machine.

### Fixed
- After a compaction Claude reports `SessionStart` with `source: "compact"`, possibly in the middle of a turn: it no
  longer counts as a measured *Ready* (which could let a queued prompt be sent while Claude was still working).
- After an interrupt (Escape) a session no longer stays *Working* forever: it is shown *Ready, estimated* (Claude reports
  no event for an interrupt), so nothing is sent automatically until a documented event measures it again.
- Hook payloads are trimmed by the relay to the fields DevCorePilot uses: writing a large file no longer loses its
  event, and file contents no longer travel to the manager.

## 0.5.0 — 2026-12-12 (preview, Windows and Linux)

### Added
- **Every agent session on this computer.** DevCorePilot now shows the Claude Code, Codex, Gemini CLI and OpenCode
  sessions running anywhere on the machine, whatever started them (another session manager, Windows Terminal,
  PowerShell, cmd, VS Code…): sidebar section "Elsewhere on this computer" and the history's "Outside DevCorePilot".
  Claude's status comes from its documented `claude agents --json`; the other agents are read from the system's
  process list (program, folder, start time, parent program), so their status is shown as unknown.
- **Claude mode.** A switch (Claude | All agents) shows Claude Code only: sidebar, workspace tabs, new session
  (Claude starts directly), search palette and history. A Claude panel in the session details shows the 5-hour and
  7-day quotas and the context used (measured) and the cost (estimated).
- **Session tabs** above the workspace panes, in the sidebar's order; Alt+1…9 opens a running session.

### Changed
- **Redesign.** Black and electric blue only, in dark and light mode (no more orange or violet; agents are told
  apart by their letter); JetBrains Mono, now built in, for the whole interface and the terminals. New sidebar:
  new session, search (Ctrl+K), filters by measured status with counts, running sessions grouped by project with
  number, agent, status, worktree and age, quotas, and a row of icons (workspace, projects, history, prompts,
  memory, settings). The dashboard, usage and agent pages left the sidebar and stay one search away (Ctrl+K).

## 0.4.0 — 2026-12-01 (preview, Windows and Linux)

### Added
- **Conflicts between sessions.** When agents work in several worktrees of a project, DevCorePilot shows which files
  more than one of them changed and the conflicts git predicts when their work is merged (`git merge-tree`), on
  the session list, in the session details, in the Worktrees tab and in the merge dialog before anything is
  merged. Measured by git; nothing is changed. Uncommitted changes are listed but not predicted.
- **Terminal font setting** (Settings › Terminal): any common monospace font installed on the computer, with a live
  sample; Cascadia Mono by default.

### Changed
- Dark theme: black and neutral surfaces (no blue tint), black terminals.
- Sidebar: running sessions grouped by project, with their agent, measured status and worktree; the session shown
  in the workspace is highlighted.

### Fixed
- New session: choosing a folder that is already a project selects it instead of failing with "already registered";
  the folder warning then follows the folder actually chosen (it could still describe the project selected by
  default, or a worktree of another project). The warning now names the sessions already running there and ignores
  archived ones.

## 0.3.0 — 2026-11-30 (preview, Windows and Linux)

### Added
- **Linux.** `.deb` (Debian, Ubuntu) and AppImage packages, built by the public release workflow and validated on
  Ubuntu 24.04: terminals, session host persistence, Git, secret vault (Secret Service), OpenCode. Signed
  update packages are published for both (the in-app update has been verified end to end on Windows).

### Fixed
- Linux under WSL: agent detection no longer picks the Windows tools that WSL appends to the PATH
  (`/mnt/c/…`); agents installed inside the distribution are used.
- Linux / macOS: an agent started while its terminal is not displayed (restore after a restart, resume from
  the list) no longer waits forever for terminal replies — the session host answers like the terminal view
  would, and these queries are never replayed to a view opened later.

## 0.2.0 — 2026-11-29 (preview, Windows)

First public preview. Windows 10 and 11 (x64); macOS and Linux builds come after their validation on real machines.

### Safety fix
- **Nothing is typed into an agent's terminal unattended anymore.** A live test showed that, right after a turn,
  Claude Code can display its own menu with no documented event; an auto-sent prompt's Enter confirmed its default
  choice. Queue auto-send is removed; broadcast and scheduled prompts are added to the session queue; queued prompts
  are typed only when you click **Type next now**.

### Security
- Independent review of the attack surface and fixes (B.7, see `SECURITY.md`): each session gets its own hook token,
  so one agent cannot report events for or take the queued prompts of another; options that make an agent approve
  actions on its own are refused in any spelling, when saved and again at every launch, and a custom executable must
  be the agent's own program; `.cmd` launchers that must go through `cmd.exe` refuse text it would interpret; local
  servers limit unauthenticated connections; the data folder is private on macOS / Linux; git never runs a
  repository's `core.fsmonitor`; a project's own Claude status line is no longer run by DevCorePilot; links open
  only for http(s); SQLite upgraded (RUSTSEC-2026-0459).

### Added
- **Signed automatic updates.** DevCorePilot can keep itself up to date from its GitHub releases: it asks once
  before checking github.com (Settings › Updates), downloads a new version in the background and installs it only
  when you click *Restart to update* — never while an agent is working. Sessions keep running during the update.
  Packages are signed by YallApps and verified, including their version.
- **Français.** The whole interface is available in English and French (Settings › Appearance › Language: system,
  English or Français), applied immediately; native notifications and the tray menu follow, and dates use the
  chosen language. Messages coming from the Rust core (errors) stay in English for now.
- **Gemini CLI and OpenCode.** Two more agents, detected and launched like Claude Code and Codex: first prompt,
  resume (and copy for OpenCode), statuses measured from documented hooks (Gemini) or plugin events (OpenCode)
  loaded for DevCorePilot's sessions only — the user's own settings files are never modified. They appear in the
  sidebar, dashboard, filters, handoff and settings. AI memory text stays Claude-only; the memory search server is
  offered to every agent.
- **Plain terminals.** *New session › Terminal* opens Windows PowerShell, PowerShell 7, Command Prompt, WSL or Git Bash
  (bash, zsh, fish, sh on macOS / Linux) in the project folder, next to the agents — in panels, groups, search and
  the session host, so they survive quitting DevCorePilot. A terminal shows only what is measured: running, then its
  exit code. *New shell* reopens one in the same folder. Vault secrets are set in terminals too.
- **Secret vault.** *Settings › Secrets* stores API tokens and other values in the operating system's keychain
  (Windows Credential Manager, macOS Keychain, Linux Secret Service) — never in clear, never in DevCorePilot's database
  or logs. Each secret is an environment variable for one project or for all projects; new sessions receive them
  (the New session dialog lists the names, the activity log records names only). Values are never shown again: replace
  or delete. Deleting a project removes its secrets from the keychain.
- **Codex hooks (optional).** *Settings › Agents › Codex › Codex hooks* adds DevCorePilot's hooks to `~/.codex/hooks.json`
  after a confirmation (your other hooks are kept, a backup is saved; *Remove* takes only ours out). Codex runs them only
  after **you** trust them in Codex (`/hooks`) — DevCorePilot never does it for you. Then Codex sessions report measured
  *Needs approval* and *Working* states, their id from the start, their prompts in the activity log, and the queue can
  deliver prompts at turn end through Codex's documented Stop hook. For Codex sessions not started by DevCorePilot the
  hooks do nothing.
- **Worktrees end to end.** *New session › Working tree › New worktree on its own branch* creates `<repo>.worktrees/<branch>`
  from the current branch and starts the agent there. *Review & commit* shows every changed file with its diff (untracked
  files included), stages what you tick and commits only after a confirmation listing the message and the files (your
  repository hooks run; nothing is pushed); discarding a tracked file is confirmed, untracked files are never deleted.
  When the session ends, a banner proposes *Review & merge*: commits, diff stat and blockers as reported by git, then
  `git merge --no-ff` into the base branch after confirmation — cancelled with `git merge --abort` if git reports a
  conflict. *Remove worktree* never forces, and deleting the branch uses `git branch -d` (refused if not merged).
- **Turn-end delivery (Claude Code).** When an agent finishes a turn, DevCorePilot hands it the next queued prompt
  through Claude Code's documented Stop hook (`additionalContext`) — no keystroke, so nothing can answer a menu by
  mistake. Per-session *Deliver at turn end* switch in the queue; broadcast and scheduled prompts are flagged for it.
  Works through the session host (IPC protocol v2 asks the connected UI). Codex: manual only.
- **Organization.** Groups and sub-groups (rename, nest, delete without losing sessions), pinning (shown first),
  colors, session templates (save from a session, start from one in New session), **Ctrl/⌘+K** command palette
  (actions, sessions, full-text search in conversations — prompts and agent replies from documented events — and in
  memory; Ctrl+Shift+K inside a terminal), export to Markdown and a printable view (Save as PDF), open a session folder
  in VS Code / Cursor / Windsurf / Zed when installed, queue a prompt in several sessions, scheduled prompts (once,
  daily, weekdays) that land in the queue with a notification.
- **Notifications.** Clicking a notification brings DevCorePilot back and opens the session it is about; optional
  system sound; per-session mute (bell in the panel header and in the session menu); notifications arriving within
  2 seconds are grouped into one summary that opens the session waiting for input first.
- **Sessions started outside DevCorePilot.** *All sessions › Outside DevCorePilot* lists Claude conversations running
  in other terminals (`claude agents --json`, documented) and recent Claude / Codex history (read best effort from the
  providers' files, flagged as such). **Resume** continues a conversation in DevCorePilot; **Copy** opens a fork and
  leaves the original untouched; a Claude conversation running elsewhere is never resumed twice — **Take over** stops
  it there (`claude stop` or its process, after confirmation) first.
- **AI memory between sessions (off by default, explicit consent).** When a session ends, your own CLI writes a
  structured summary (decisions, corrections, tasks, discoveries, preferences) from a throw-away fork of the
  conversation — no tools, nothing saved by the provider (Claude `-p --fork-session --no-session-persistence` with
  haiku; Codex `exec fork --ephemeral`). New **Memory** page: accent-insensitive full-text search (FTS5), edit, pin,
  delete, copy as Markdown, notes you write yourself, and catch-up of past sessions (paused above 80% of a usage
  window). New Claude sessions are offered the project's memory (`--append-system-prompt`, previewed and untickable in
  the New session dialog). Agents can search it through a local read-only MCP server (`devcorepilot mcp-memory`).
  Session details show the session's memory with *Summarize now*.
- **Usage & quotas (Claude Code, measured).** A status line relay captures the JSON Claude Code documents for status
  lines and then shows the user's own status line unchanged (or a compact one). Permanent quota bar (5-hour and
  7-day windows with reset times), consumption by session, day, project and model in Usage Analytics (cost always
  labelled *client estimate at list price*; context shown as occupancy), and an optional ceiling that pauses queued
  prompts until the window resets, with one notification per window. Codex: no documented usage feed without trusted
  hooks — its sessions are reported as “without data”.
- **Persistent sessions (detached session host).** Agent sessions run in `devcorepilot-host`, a background process
  started from the same executable. They survive closing the window **and quitting DevCorePilot**; the next start
  re-attaches them with their terminal output and measured status. Hooks and exits that happen while DevCorePilot is
  closed are queued and replayed (no notification popups for them). Setting: *Persistent sessions* (on by default).
- **Quit dialog** offers *Quit, keep N running* and *Stop N sessions & quit* in persistent mode.
- **Saved terminal output.** The last 1 MB of every session is kept on disk and shown read-only for ended sessions
  (*View last output*, and the workspace panel of an ended session).
- **Restore sessions after a restart** (opt-in): sessions that were running when the computer or DevCorePilot went
  down are relaunched through the provider's documented resume.
- **Launch at login** (opt-in): starts DevCorePilot hidden in the tray.
- Automatic reconnection to the session host if the connection drops; terminal views re-attach.
- Single instance per profile; `DEVCOREPILOT_DATA_DIR` selects an isolated profile (tests, portable use).
- A prioritized plan (see the roadmap).
- Live smoke test: `DCP_SMOKE_HOST=1` runs a real agent through the real host, disconnects the UI during a turn and
  verifies re-adoption and replay.

### Changed
- Released as free software under GPL-3.0-only (`LICENSE`).
- Agents receive a complete environment from the UI (parent-session markers removed), so a long-lived host never
  launches them with a stale environment.
- TD-007 rewritten (session host); TD-012 superseded by TD-021; TD-014 to TD-031 added; migration 8 (`sessions.shell`); migration 7 (`secrets`: names and scopes only); migration 6 (worktree base branch); migration 5 (queue `auto_deliver`). Migration 4: groups, pins,
  colors, templates, scheduled prompts, `session_fts`. Migration 3: `ai_memories` + FTS5 index. V1 table `usage_records` (never written) replaced by `usage_samples` (migration 2).

### Verified
- 102 Rust tests (+1 ignored real-keychain test, run manually) (real PTYs, real loopback host, reconnection, replay, usage, memory, MCP, discovery, notifications,
  organization, scheduler, real-repository stage / commit / merge / conflict, Codex hooks file edits, vault scope / injection / missing value, real cmd / sh terminal sessions, Gemini CLI / OpenCode launch and event mapping, the real OpenCode plugin run under Node, per-session hook tokens, refused launch options, cmd.exe fallback),
  52 frontend tests (including translation completeness and the update banner),
  clippy and rustfmt clean.
- Terminals: live via the real UI on Windows — PowerShell, cmd, WSL and Git Bash started in the project folder; a
  PowerShell session kept its state across quit (keep running) → relaunch, re-attached through the session host.
- Secret vault: live via the real UI on Windows — secret saved to Credential Manager, received by a process launched
  through the session host, no clear text in the profile folder or logs, deleted from the keychain via the UI.
- Codex hooks: installed and removed through the real UI on an isolated Codex home (user hook kept, backup written);
  the real relay exits silently in ~60 ms outside DevCorePilot; `-c` hook overrides confirmed skipped by Codex without
  trust. Codex running the hooks after `/hooks` trust: not yet verified live.
- Worktrees: live via the real UI — session created in a new worktree (Claude Code launched there; its trust dialog for
  the new folder left to the user, finding F16), partial staging, confirmed commit, confirmed discard, `--no-ff` merge,
  conflicting merge aborted with the base unchanged, worktree removed while git kept the unmerged branch.
- Turn-end delivery: live with Claude Code — locally and through the real session host (live_smoke `DCP_SMOKE_QUEUE`),
  and in the real UI: FIRST, then the queued SECOND and the broadcast THIRD delivered by the Stop hook.
- Organization: live via the real UI — groups and sub-groups, color and pin shown, Ctrl+K found a word from a real
  prompt, export written to a file, template saved; broadcast now only queues (verified: nothing typed).
- Notifications: live toasts read back from the Windows notification history (session title, sound enabled), a muted
  session finishing a turn produced none, the click event opens the session in the UI. The OS banner click itself is
  not live-verified (banners did not show on the test machine).
- Discovery: live listing of 46 outside conversations (4 running), refused resume of a running one, resume and copy
  of test conversations through the host (measured Ready), checked in the UI via CDP.
- Memory: live Claude Code summary (haiku, ~7 s), MCP server binary queried over stdio, memory quoted by a new session;
  UI via CDP (consent dialog, automatic summary at session end through the host, Memory page, New session preview).
- Usage: live Claude Code session through the status relay (cost, context, 5h/7d windows captured; compact status line
  shown); UI checked via CDP (quota bar, consumption page, queue paused at a ceiling, refused send).
- Windows 11, live: Claude Code 2.1.332 through the real host process; UI driven through WebView2 + CDP
  (create → quit keeping the session → relaunch → same PID re-attached → prompt sent → simulated reboot → restored
  with `--resume` → stop & quit → saved output replay). macOS and Linux: not yet validated.


## 0.1.0 — unreleased

First usable build.

- Real Claude Code and Codex sessions in PTY-backed xterm.js terminals; multiple concurrent sessions.
- Provider detection, custom executable paths, extra arguments (permission-bypass flags refused).
- Measured status from Claude Code hooks (`--settings`) and Codex `notify`; estimated statuses labelled.
- Session persistence (SQLite, migrations, pre-migration backup), crash reconciliation, resume.
- Split workspace (1 / 2 / 4 panels), details panel with Git status, diff and activity timeline.
- Projects, Git status/log/diff, safe branch switching, worktrees.
- Prompt queue with safe auto-send, prompt library, cross-agent handoff, project memory, usage analytics.
- Tray, Hide / Quit / Stop / Stop all, native notifications, dark & light themes, keyboard shortcuts.
- CI (Windows, macOS, Linux) and release workflows.
