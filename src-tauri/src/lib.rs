//! DevCorePilot — The Ultimate AI Coding Workspace (YallApps).

pub mod claude_config;
pub mod codex_hooks;
pub mod commands;
pub mod commands_discovery;
pub mod commands_features;
pub mod commands_memory;
pub mod commands_organize;
pub mod conversation;
pub mod db;
pub mod discovery;
pub mod error;
pub mod features;
pub mod git;
pub mod hooks;
pub mod i18n;
pub mod mcp;
pub mod memory;
pub mod notifier;
pub mod organize;
pub mod providers;
pub mod pty;
pub mod secrets;
pub mod session;
pub mod state;
pub mod usage;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

pub use hooks::{run_relay, run_status_relay};
pub use mcp::run_mcp;
pub use pty::host::run_host;

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn local_backend(data_dir: &std::path::Path) -> std::io::Result<Arc<dyn pty::PtyBackend>> {
    let b = pty::LocalBackend::new(Some(pty::scrollback_dir(data_dir)));
    if let Err(e) = b.start_hook_server(std::env::current_exe()?) {
        log::error!("hook server unavailable, statuses will be estimated: {e}");
    }
    Ok(b)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let isolated = std::env::var_os("DEVCOREPILOT_DATA_DIR").is_some();
    let mut builder = tauri::Builder::default();
    if !isolated {
        // One UI per profile: a second launch focuses the running window (two UIs would fight
        // over the session host).
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app)
        }));
    }
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // R.1: signed updates (checked by the UI, installed only on the user's click) and relaunch.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .setup(|app| {
            // DEVCOREPILOT_DATA_DIR: isolated profile (end-to-end tests, portable use).
            let data_dir = match std::env::var_os("DEVCOREPILOT_DATA_DIR") {
                Some(d) => std::path::PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&data_dir)?;
            // Terminal output, generated agent settings and the database are private to the
            // user (B.7). Windows: the per-user AppData ACL already does this.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Err(e) =
                    std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700))
                {
                    log::warn!("could not restrict the data folder permissions: {e}");
                }
            }
            let db = Arc::new(db::Database::open(&data_dir.join("devcorepilot.db"))?);
            let tray_lang = i18n::lang(&db);
            let setting = |key: &str, default: bool| {
                db.with(|c| db::repo::setting_get(c, key))
                    .ok()
                    .flatten()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(default)
            };

            // Sessions live in the detached host when persistent mode is on (TD-007); otherwise,
            // or if the host cannot be reached, in this process.
            let version = app.package_info().version.to_string();
            let mut backend_note = None;
            let backend: Arc<dyn pty::PtyBackend> = if setting("sessions.persistent", true) {
                match pty::remote::RemoteBackend::connect_or_launch(&data_dir, &version) {
                    Ok(b) => {
                        log::info!("connected to session host (pid {})", b.hello.pid);
                        b
                    }
                    Err(e) => {
                        log::error!("session host unavailable, using in-process sessions: {e}");
                        backend_note = Some(e.to_string());
                        local_backend(&data_dir)?
                    }
                }
            } else {
                local_backend(&data_dir)?
            };
            let sink = Arc::new(state::TauriSink {
                app: app.handle().clone(),
                db: db.clone(),
                data_dir: data_dir.clone(),
                pending: Default::default(),
            });
            let manager = session::SessionManager::new(db.clone(), sink, backend, data_dir.clone());
            {
                // Reconnect to (or restart) the host if its connection drops; in-process otherwise.
                let (dir, ver) = (data_dir.clone(), version.clone());
                manager.set_reconnector(Box::new(move || {
                    match pty::remote::RemoteBackend::connect_or_launch(&dir, &ver) {
                        Ok(b) => Some(b as Arc<dyn pty::PtyBackend>),
                        Err(e) => {
                            log::error!("cannot reconnect to the session host: {e}");
                            local_backend(&dir).ok()
                        }
                    }
                }));
                let probe_dir = data_dir.clone();
                manager.set_host_probe(Box::new(move || {
                    pty::host::read_endpoint(&probe_dir)
                        .is_some_and(|e| session::process::is_alive(e.pid))
                }));
            }
            match manager.reconcile_detailed() {
                Ok((o, r)) => {
                    if o + r.len() > 0 {
                        log::info!(
                            "startup reconciliation: {o} orphaned, {} recovered",
                            r.len()
                        );
                    }
                    if !r.is_empty() && setting("sessions.restoreAfterRestart", false) {
                        let m = manager.clone();
                        std::thread::spawn(move || {
                            let n = m.restore(&r);
                            log::info!("restored {n} session(s) after restart");
                        });
                    }
                }
                Err(e) => log::error!("startup reconciliation failed: {e}"),
            }
            app.manage(Arc::new(state::AppState {
                db,
                sessions: manager,
                data_dir,
                quitting: Default::default(),
                backend_note,
            }));
            // Scheduled prompts: checked every 20 s; sent only to measured-Ready agents (TD-012).
            {
                let state = app.state::<Arc<state::AppState>>().inner().clone();
                std::thread::Builder::new()
                    .name("scheduler".into())
                    .spawn(move || {
                        loop {
                            std::thread::sleep(std::time::Duration::from_secs(20));
                            organize::run_due(&state.sessions, &state.db, chrono::Utc::now());
                        }
                    })?;
            }
            // A click on a notification brings DevCorePilot back and opens the session it is about.
            {
                use tauri_plugin_notification::NotificationExt;
                let handle = app.handle().clone();
                let _ = app.notification().on_action(move |p| {
                    if p.action_id() != "tap" {
                        return;
                    }
                    let id = p
                        .notification()
                        .and_then(|n| n.extra().get("sessionId"))
                        .and_then(|v| v.as_str())
                        .filter(|s| commands::check_id(s).is_ok())
                        .map(String::from);
                    show_main(&handle);
                    let _ = handle.emit("open-session", id);
                });
            }
            // Started at login with `--background`: stay in the tray.
            if !std::env::args().any(|a| a == "--background") {
                show_main(app.handle());
            }

            // Tray: the app keeps running (and sessions keep working) while the window is hidden.
            let l = tray_lang;
            let show = MenuItem::with_id(app, "show", i18n::tray_show(l), true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", i18n::tray_quit(l), true, None::<&str>)?;
            app.manage(TrayItems {
                show: show.clone(),
                quit: quit.clone(),
            });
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
            commands::autostart_get,
            commands::autostart_set,
            commands::session_saved_scrollback,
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
            commands::session_conversation,
            commands::project_claude_config,
            commands::sessions_subagents,
            commands::external_conversation,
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
            commands::git_stage,
            commands::git_commit,
            commands::git_discard,
            commands::git_merge_info,
            commands::git_overlaps,
            commands::git_merge,
            commands::codex_hooks_status,
            commands::codex_hooks_install,
            commands::codex_hooks_uninstall,
            commands::secrets_list,
            commands::shells_list,
            commands::secret_save,
            commands::secret_delete,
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
            commands_features::usage_report,
            commands_features::usage_quota,
            commands_memory::ai_memory_status,
            commands_memory::ai_memory_set_enabled,
            commands_memory::ai_memories_list,
            commands_memory::ai_memory_for_session,
            commands_memory::ai_memory_update,
            commands_memory::ai_memory_delete,
            commands_memory::ai_memory_note,
            commands_memory::ai_memory_markdown,
            commands_memory::ai_memory_preview,
            commands_memory::ai_memory_summarize,
            commands_memory::ai_memory_backfill,
            commands_discovery::external_sessions_list,
            commands_discovery::external_running,
            commands_discovery::external_session_open,
            commands_organize::groups_list,
            commands_organize::group_create,
            commands_organize::group_update,
            commands_organize::group_delete,
            commands_organize::session_set_group,
            commands_organize::session_set_pinned,
            commands_organize::session_set_color,
            commands_organize::templates_list,
            commands_organize::template_save,
            commands_organize::template_delete,
            commands_organize::schedule_create,
            commands_organize::schedule_list,
            commands_organize::schedule_cancel,
            commands_organize::global_search,
            commands_organize::session_export_markdown,
            commands_organize::session_export_file,
            commands_organize::editors_list,
            commands_organize::open_in_editor,
            commands_organize::broadcast_prompt,
            commands_features::handoff_draft,
        ])
        .build(tauri::generate_context!())
        .expect("error while building DevCorePilot")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // In-process sessions must not leak when the app exits. Sessions owned by the
                // detached host keep running (that is the point of persistent mode).
                if let Some(state) = app.try_state::<Arc<state::AppState>>()
                    && state.sessions.backend_kind() == pty::BackendKind::InProcess
                {
                    state.sessions.stop_all();
                }
            }
        });
}

/// Tray menu entries, kept to follow the interface language (B.9).
pub struct TrayItems {
    pub show: tauri::menu::MenuItem<tauri::Wry>,
    pub quit: tauri::menu::MenuItem<tauri::Wry>,
}

pub fn retitle_tray(app: &tauri::AppHandle, l: i18n::Lang) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.show.set_text(i18n::tray_show(l));
        let _ = items.quit.set_text(i18n::tray_quit(l));
    }
}
