//! DevCorePilot — The Ultimate AI Coding Workspace (YallApps).

pub mod commands;
pub mod commands_features;
pub mod db;
pub mod error;
pub mod features;
pub mod git;
pub mod hooks;
pub mod providers;
pub mod session;
pub mod state;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

pub use hooks::run_relay;

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db = Arc::new(db::Database::open(&data_dir.join("devcorepilot.db"))?);

            // Session manager needs the hook endpoint, and the hook server needs the manager:
            // tie the knot through a OnceLock.
            let manager_cell: Arc<std::sync::OnceLock<Arc<session::SessionManager>>> =
                Arc::new(std::sync::OnceLock::new());
            let cell = manager_cell.clone();
            let hook_endpoint = match hooks::HookServer::start(Arc::new(move |msg| {
                if let Some(m) = cell.get() {
                    m.handle_hook(msg);
                }
            })) {
                Ok(server) => Some(providers::HookEndpoint {
                    relay_executable: std::env::current_exe()?,
                    port: server.port,
                    token: server.token,
                }),
                Err(e) => {
                    log::error!("hook server unavailable, statuses will be estimated: {e}");
                    None
                }
            };
            let sink = Arc::new(state::TauriSink {
                app: app.handle().clone(),
                db: db.clone(),
            });
            let manager =
                session::SessionManager::new(db.clone(), sink, hook_endpoint, data_dir.clone());
            let _ = manager_cell.set(manager.clone());
            match manager.reconcile_on_startup() {
                Ok((o, r)) if o + r > 0 => {
                    log::info!("startup reconciliation: {o} orphaned, {r} recovered")
                }
                Err(e) => log::error!("startup reconciliation failed: {e}"),
                _ => {}
            }
            app.manage(Arc::new(state::AppState {
                db,
                sessions: manager,
                data_dir,
                quitting: Default::default(),
            }));

            // Tray: the app keeps running (and sessions keep working) while the window is hidden.
            let show = MenuItem::with_id(app, "show", "Show DevCorePilot", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit…", true, None::<&str>)?;
            let menu =
                Menu::with_items(app, &[&show, &PredefinedMenuItem::separator(app)?, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().ok_or("missing icon")?)
                .tooltip("DevCorePilot")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "show" => show_main(app),
                    "quit" => {
                        show_main(app);
                        // The UI asks for confirmation when sessions are running.
                        let _ = app.emit("quit-requested", ());
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = ev
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let Some(state) = app.try_state::<Arc<state::AppState>>() else {
                    return;
                };
                if state.quitting.load(Ordering::SeqCst) {
                    return;
                }
                let close_to_tray = state
                    .db
                    .with(|c| db::repo::setting_get(c, "behavior.closeToTray"))
                    .ok()
                    .flatten()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                api.prevent_close();
                if close_to_tray {
                    let _ = window.hide();
                } else {
                    let _ = app.emit("quit-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::app_quit,
            commands::app_hide,
            commands::db_backup,
            commands::settings_get,
            commands::setting_set,
            commands::providers_list,
            commands::providers_detect,
            commands::provider_config_set,
            commands::projects_list,
            commands::project_add,
            commands::project_update,
            commands::project_remove,
            commands::sessions_list,
            commands::session_get,
            commands::session_create,
            commands::session_resume,
            commands::session_stop,
            commands::sessions_stop_all,
            commands::session_kill_orphan,
            commands::session_rename,
            commands::session_archive,
            commands::session_delete,
            commands::session_events,
            commands::session_submit_prompt,
            commands::terminal_attach,
            commands::terminal_detach,
            commands::terminal_write,
            commands::terminal_resize,
            commands::git_overview,
            commands::git_diff,
            commands::git_log,
            commands::git_checkout,
            commands::git_worktree_add,
            commands::git_worktree_remove,
            commands_features::prompts_list,
            commands_features::prompt_save,
            commands_features::prompt_delete,
            commands_features::queue_list,
            commands_features::queue_add,
            commands_features::queue_update,
            commands_features::queue_remove,
            commands_features::queue_reorder,
            commands_features::queue_send_next,
            commands_features::memory_list,
            commands_features::memory_save,
            commands_features::memory_delete,
            commands_features::memory_export,
            commands_features::memory_export_file,
            commands_features::usage_summary,
            commands_features::handoff_draft,
        ])
        .build(tauri::generate_context!())
        .expect("error while building DevCorePilot")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // Never leak agent processes when the app exits.
                if let Some(state) = app.try_state::<Arc<state::AppState>>() {
                    state.sessions.stop_all();
                }
            }
        });
}
