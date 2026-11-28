// Prevents an additional console window on Windows in release. DO NOT REMOVE.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // `devcorepilot hook-relay [json]`: invoked by agent hooks / notify. Must stay tiny and fast:
    // it runs before any Tauri/WebView initialization.
    if args.get(1).map(String::as_str) == Some("hook-relay") {
        std::process::exit(devcorepilot_lib::run_relay(&args[2..]));
    }
    devcorepilot_lib::run()
}
