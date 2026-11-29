// Prevents an additional console window on Windows in release. DO NOT REMOVE.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        // `devcorepilot hook-relay [json]`: invoked by agent hooks / notify. Must stay tiny and
        // fast: it runs before any Tauri/WebView initialization.
        Some("hook-relay") => std::process::exit(devcorepilot_lib::run_relay(&args[2..])),
        // `devcorepilot status-relay`: Claude Code status line command (usage and quotas).
        Some("status-relay") => std::process::exit(devcorepilot_lib::run_status_relay(&args[2..])),
        // `devcorepilot mcp-memory --data-dir <dir>`: local MCP server over the AI memory (read-only).
        Some("mcp-memory") => std::process::exit(devcorepilot_lib::run_mcp(&args[2..])),
        // `devcorepilot pty-host --data-dir <dir>`: the detached session host (no WebView).
        Some("pty-host") => std::process::exit(devcorepilot_lib::run_host(&args[2..])),
        _ => devcorepilot_lib::run(),
    }
}
