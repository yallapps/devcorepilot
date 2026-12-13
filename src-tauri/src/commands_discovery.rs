//! Tauri commands for sessions started outside DevCorePilot (Lot A.5).

use crate::db::repo::SessionRecord;
use crate::discovery::{self, ExternalSession};
use crate::error::{AppError, AppResult};
use crate::providers::{self, ProviderId, detect};
use crate::session::{ImportRequest, process};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::State;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Process(e.to_string()))?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalList {
    sessions: Vec<ExternalSession>,
    warnings: Vec<String>,
}

#[tauri::command]
pub async fn external_sessions_list(
    state: State<'_, Arc<AppState>>,
    limit: Option<usize>,
) -> AppResult<ExternalList> {
    let st = state.inner().clone();
    blocking(move || {
        let (sessions, warnings) =
            discovery::list(&st.db, &st.data_dir, limit.unwrap_or(60).clamp(1, 300))?;
        Ok(ExternalList { sessions, warnings })
    })
    .await
}

/// Agent sessions running on this computer outside DevCorePilot, whatever started them (TD-033).
#[tauri::command]
pub async fn external_running(state: State<'_, Arc<AppState>>) -> AppResult<ExternalList> {
    let st = state.inner().clone();
    blocking(move || {
        let (sessions, warnings) = discovery::list_running(&st.db, &st.data_dir)?;
        Ok(ExternalList { sessions, warnings })
    })
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenExternal {
    #[serde(flatten)]
    pub request: ImportRequest,
    /// Explicitly confirmed by the user: stop the copy running elsewhere, then resume here.
    #[serde(default)]
    pub take_over: bool,
}

/// Resume or fork an external conversation in DevCorePilot. A Claude conversation that is
/// running elsewhere (per `claude agents --json`) is never resumed twice: the user forks it, or
/// explicitly takes it over (it is stopped there first).
#[tauri::command]
pub async fn external_session_open(
    state: State<'_, Arc<AppState>>,
    open: OpenExternal,
) -> AppResult<SessionRecord> {
    let st = state.inner().clone();
    blocking(move || {
        let req = open.request;
        if req.provider == ProviderId::ClaudeCode.as_str() && !req.fork {
            let running = discovery::claude_active(&st.db)?
                .into_iter()
                .find(|s| s.provider_session_id == req.provider_session_id);
            if let Some(r) = running {
                if !open.take_over {
                    return Err(AppError::Conflict(format!(
                        "this conversation is running elsewhere (PID {}): open a copy, or take it over",
                        r.pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
                    )));
                }
                take_over(&st, &r)?;
            }
        }
        st.sessions.import_external(req)
    })
    .await
}

/// Stop the external copy of a Claude conversation: `claude stop <id>` (documented) for a
/// background session, otherwise terminate its process after checking it is still that agent.
fn take_over(st: &AppState, s: &ExternalSession) -> AppResult<()> {
    if s.kind.as_deref() == Some("background") {
        let cfg = st
            .db
            .with(|c| crate::db::repo::provider_config_get(c, "claude-code"))?;
        let (exe, _) = detect::resolve_executable(
            providers::provider(ProviderId::ClaudeCode)
                .info()
                .executable_name,
            cfg.custom_path.as_deref(),
        )
        .map_err(AppError::Provider)?;
        let (program, prefix, launcher) = detect::launch_target(&exe);
        let mut cmd = std::process::Command::new(&program);
        cmd.args(prefix.iter())
            .args(["stop", &s.provider_session_id])
            .env_clear()
            .envs(crate::session::agent_environment(&launcher))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let status = cmd
            .status()
            .map_err(|e| AppError::Process(format!("claude stop failed: {e}")))?;
        if !status.success() {
            return Err(AppError::Process("claude stop did not succeed".into()));
        }
    } else {
        let pid = s
            .pid
            .ok_or_else(|| AppError::Conflict("the running copy has no PID".into()))?;
        if !process::is_alive(pid) || !process::looks_like_agent(pid) {
            return Err(AppError::Conflict(format!(
                "PID {pid} is no longer the running conversation; refresh the list"
            )));
        }
        process::kill_tree(pid);
    }
    // Wait until Claude no longer lists it as running.
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(300));
        let still = discovery::claude_active(&st.db)
            .map(|v| {
                v.iter()
                    .any(|x| x.provider_session_id == s.provider_session_id)
            })
            .unwrap_or(false);
        if !still {
            return Ok(());
        }
    }
    Err(AppError::Process(
        "the other copy is still running; close it there and try again".into(),
    ))
}
