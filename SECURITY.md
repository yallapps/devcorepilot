# Security

DevCorePilot runs coding agents on your computer. It is designed so that it never acts on your
behalf without you, and never sends your data anywhere.

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub's **Report a vulnerability** button
(Security tab of the repository), not in a public issue. Include the version, your operating
system and the steps to reproduce.

## What DevCorePilot guarantees

| Rule | How it is enforced |
|---|---|
| Never approves an agent's permission or trust dialog for you | No code path answers them. Launch options that make an agent approve actions on its own (`--dangerously-*`, `--permission-mode bypassPermissions`, `--yolo`, `-a never`, `--full-auto`, `danger-full-access`, `approval_policy=never`, Gemini `-y`, in any spelling) are refused when saved **and again at every launch**. The OpenCode plugin never uses the permission hook. |
| Never types into an agent unattended | Queued prompts are delivered through documented turn-end hooks, never as keystrokes (TD-021 / TD-023). |
| Local first, nothing sent out | No account, no telemetry. Every server binds `127.0.0.1` only. Network traffic comes only from the agents you start, and from the update check if you turn it on (it contacts github.com; off until you agree). |
| Signed updates | An update is installed only if its signature matches the project's public key and the signed version matches the announced one (no forced downgrade); it installs only when you click "Restart to update", never while an agent is working. |
| Secrets never in clear | Values live only in the OS keychain (Credential Manager / Keychain / Secret Service). They are passed to the processes you start and never written to the database, the logs, the activity history or the screen. |
| Your own configuration is not modified | Hooks and plugins are given to each session through documented per-invocation options; the only file DevCorePilot can edit outside its folder is Codex's `hooks.json`, on your explicit request (backed up, other hooks kept). |

## Local channels

| Channel | Protection |
|---|---|
| Session host (keeps sessions alive when the window is closed) | Loopback TCP; 64-hex-character token checked in constant time in the first frame; the first frame is limited to 4 KiB and at most 16 handshakes run at once; the token file is private to the user (0600 on Unix, per-user AppData ACL on Windows). |
| Hook server (agents report their events) | Loopback TCP; **one token per session** (HMAC-SHA256 of the session id with a secret that never leaves DevCorePilot), checked in constant time, so a process in one session cannot report events for, or take the queued prompts of, another session; 1 MiB per message, 3 s read timeout, at most 64 connections at once. |
| Memory MCP server | Opens the database read-only and only offers search tools. |

## Webview

Strict content security policy (`script-src 'self'`, no remote content, `object-src 'none'`).
No HTML is ever built from agent output or memory text. Tauri capabilities: no shell or file
system plugin; links open only for `http`/`https` URLs. Every git command is checked against a
registered project, uses an argument list (never a shell), validates paths and branch names, and
disables `core.fsmonitor` so a downloaded repository cannot run a program when DevCorePilot reads
it (commit hooks still run, as `git commit` does).

## Known limits

- **Same-user processes.** Any program running under your account can read DevCorePilot's data
  folder, as it can read the rest of your files. An agent you start runs under your account too:
  it could, like any program, read the session host token. Isolating agents from each other needs
  the operating system's sandbox, which the agents provide themselves.
- **`.cmd` launchers that are not npm shims** must go through `cmd.exe`, which does not follow
  normal argument quoting: DevCorePilot then refuses prompts or options containing
  `" & | < > ^ % !` or line breaks, and asks you to set the agent's real executable instead.
- **A project's own Claude status line** (in the project's `.claude/settings.json`) is neither run
  nor replaced by DevCorePilot; Claude Code applies it under its own workspace-trust rules, and
  usage is not captured for that project.
- **Unsigned builds.** Until code signing is set up, Windows SmartScreen and macOS Gatekeeper warn
  on first launch. Verify the SHA-256 published with each release.

## Dependency audit

`cargo audit` and `npm audit` are run before each release. Last run (2026-11-29): no known
vulnerability after upgrading SQLite (`rusqlite` 0.43 / `libsqlite3-sys` 0.40, fixing
RUSTSEC-2026-0459); remaining warnings concern unmaintained crates pulled by Tauri and its Linux
dependencies, with no fixed version available.
