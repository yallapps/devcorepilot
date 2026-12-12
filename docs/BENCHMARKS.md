# Benchmarks (B.6)

Measured, not estimated: each figure below comes from the script runs described here, on one machine.
They are a reference point, not a promise; other machines and other workloads will differ.

## Setup

| | |
|---|---|
| Build | DevCorePilot **0.5.0**, the published release (`DevCorePilot_0.5.0_x64-setup.exe`), installed per user |
| Machine | 13th Gen Intel Core i7-1355U, 32 GB RAM, Windows 11 Pro, WebView2 shipped with Windows |
| Profile | A fresh, isolated profile for each run (`DEVCOREPILOT_DATA_DIR` and `WEBVIEW2_USER_DATA_FOLDER` in a temporary folder) |
| Date | 2026-12-12 |
| Runs | 5 launches; medians reported |

The script starts the release executable, polls the interface through the WebView2 debugging protocol (`--remote-debugging-port`,
which adds a little work of its own), waits 10 s, reads the memory of the whole process tree, opens three PowerShell
terminals through the app's own command, waits 8 s and reads it again. Memory is the **private** memory (bytes no other
process shares) of every process: DevCorePilot, its WebView2 processes, its detached session host and, in the second
reading, the terminals' own processes.

## Results

| Measure | Median | Runs |
|---|---|---|
| Launch → usable interface (page loaded, sidebar rendered) | **748 ms** | 711, 748, 747, 754, 787 ms |
| Memory, idle (no session), 8 processes | **208 MB** | 205, 201, 209, 223, 219 MB |
| Memory with 3 PowerShell terminals, 14 processes | **362 MB** | 362, 361, 368, 362, 362 MB |

About 150 MB of the difference between the last two lines are the three shells themselves (Windows PowerShell and its
console host take about 50 MB each on this machine), not DevCorePilot.

Download sizes of the same release:

| File | Size |
|---|---|
| Windows installer (`_x64-setup.exe`) | 4.3 MB |
| Debian package (`.deb`) | 7.2 MB |
| AppImage | 81.8 MB (bundles its own libraries) |

## Not measured yet

- Agent sessions (Claude Code, Codex…): their memory is the agent's own and varies with the conversation.
- macOS and Linux desktops (the Linux build was checked for function under WSLg, not for performance).
- Other managers: no figures were found published by them, and measuring them is left to their authors.

## Reproduce

The script is kept outside the repository (it drives a copy of the installed executable). Steps:
copy `%LOCALAPPDATA%\DevCorePilot\devcorepilot.exe` to an empty folder, launch it five times with a fresh
`DEVCOREPILOT_DATA_DIR` / `WEBVIEW2_USER_DATA_FOLDER` and `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>`,
time until `document.querySelector('aside button')` exists, then sum `PrivateMemorySize64` over the process tree
(plus the session host found by its path in the data folder).
