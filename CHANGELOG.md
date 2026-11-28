# Changelog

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
