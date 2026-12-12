//! Usage and quotas — measured only (Lot A.3).
//!
//! Source: the JSON Claude Code documents for status line commands
//! (https://code.claude.com/docs/en/statusline). DevCorePilot's `status-relay` receives it on
//! every status line refresh and forwards it here. Nothing is inferred from terminal text.
//!
//! - `cost.total_cost_usd` is documented as an estimate computed client-side at list price: it is
//!   always labelled "client estimate", never "billed". It is cumulative per Claude session and
//!   resets on `/clear`, so consumption over time is the sum of positive deltas between samples.
//! - `context_window.*` describes the *current* context, not cumulative tokens: it is shown as
//!   context occupancy, never summed.
//! - `rate_limits.five_hour` / `seven_day` (percent + reset epoch) exist only for subscription
//!   accounts and only after the first API response; windows past their reset are dropped.

use crate::error::AppResult;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatuslineSample {
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub cost_usd: Option<f64>,
    pub duration_ms: Option<i64>,
    pub api_duration_ms: Option<i64>,
    pub lines_added: Option<i64>,
    pub lines_removed: Option<i64>,
    pub ctx_input_tokens: Option<i64>,
    pub ctx_output_tokens: Option<i64>,
    pub ctx_size: Option<i64>,
    pub ctx_used_pct: Option<f64>,
    pub five_hour_pct: Option<f64>,
    pub five_hour_resets_at: Option<i64>,
    pub seven_day_pct: Option<f64>,
    pub seven_day_resets_at: Option<i64>,
    pub cli_version: Option<String>,
}

fn f(v: &Value, path: &[&str]) -> Option<f64> {
    path.iter().try_fold(v, |acc, k| acc.get(k))?.as_f64()
}
fn i(v: &Value, path: &[&str]) -> Option<i64> {
    let x = path.iter().try_fold(v, |acc, k| acc.get(k))?;
    x.as_i64().or_else(|| x.as_f64().map(|n| n as i64))
}
fn s(v: &Value, path: &[&str]) -> Option<String> {
    Some(
        path.iter()
            .try_fold(v, |acc, k| acc.get(k))?
            .as_str()?
            .to_string(),
    )
}

/// Parse the documented status line JSON. Unknown or missing fields stay `None`.
pub fn parse_statusline(v: &Value) -> StatuslineSample {
    StatuslineSample {
        model_id: s(v, &["model", "id"]),
        model_name: s(v, &["model", "display_name"]),
        cost_usd: f(v, &["cost", "total_cost_usd"]),
        duration_ms: i(v, &["cost", "total_duration_ms"]),
        api_duration_ms: i(v, &["cost", "total_api_duration_ms"]),
        lines_added: i(v, &["cost", "total_lines_added"]),
        lines_removed: i(v, &["cost", "total_lines_removed"]),
        ctx_input_tokens: i(v, &["context_window", "total_input_tokens"]),
        ctx_output_tokens: i(v, &["context_window", "total_output_tokens"]),
        ctx_size: i(v, &["context_window", "context_window_size"]),
        ctx_used_pct: f(v, &["context_window", "used_percentage"]),
        five_hour_pct: f(v, &["rate_limits", "five_hour", "used_percentage"]),
        five_hour_resets_at: i(v, &["rate_limits", "five_hour", "resets_at"]),
        seven_day_pct: f(v, &["rate_limits", "seven_day", "used_percentage"]),
        seven_day_resets_at: i(v, &["rate_limits", "seven_day", "resets_at"]),
        cli_version: s(v, &["version"]),
    }
}

/// Compact line printed when the user has no status line of their own.
pub fn default_line(x: &StatuslineSample) -> String {
    let mut parts = Vec::new();
    if let Some(m) = &x.model_name {
        parts.push(m.clone());
    }
    if let Some(p) = x.ctx_used_pct {
        parts.push(format!("ctx {p:.0}%"));
    }
    if let Some(p) = x.five_hour_pct {
        parts.push(format!("5h {p:.0}%"));
    }
    if let Some(p) = x.seven_day_pct {
        parts.push(format!("7d {p:.0}%"));
    }
    parts.join(" · ")
}

fn now_ts() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Store a sample unless it is identical to the session's previous one (status lines refresh
/// often with unchanged data). Returns whether a row was written.
pub fn record(
    c: &Connection,
    session_id: &str,
    provider: &str,
    x: &StatuslineSample,
) -> AppResult<bool> {
    let last: Option<String> = c
        .query_row(
            "SELECT payload FROM usage_samples WHERE session_id = ?1 ORDER BY id DESC LIMIT 1",
            [session_id],
            |r| r.get(0),
        )
        .optional()?;
    let payload = serde_json::to_string(x)?;
    if last.as_deref() == Some(payload.as_str()) {
        return Ok(false);
    }
    c.execute(
        "INSERT INTO usage_samples (session_id, provider, source, created_at, model, cost_usd,
            ctx_used_pct, five_hour_pct, five_hour_resets_at, seven_day_pct, seven_day_resets_at, payload)
         VALUES (?1, ?2, 'claude-statusline', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            session_id,
            provider,
            now_ts(),
            x.model_id.as_deref().or(x.model_name.as_deref()),
            x.cost_usd,
            x.ctx_used_pct,
            x.five_hour_pct,
            x.five_hour_resets_at,
            x.seven_day_pct,
            x.seven_day_resets_at,
            payload
        ],
    )?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub used_percentage: f64,
    /// Unix epoch seconds.
    pub resets_at: i64,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaSnapshot {
    pub five_hour: Option<QuotaWindow>,
    pub seven_day: Option<QuotaWindow>,
    /// When the provider reported these values (RFC 3339).
    pub sampled_at: Option<String>,
    pub session_id: Option<String>,
    pub source: &'static str,
}

impl QuotaSnapshot {
    /// Highest used percentage among the windows still in force.
    pub fn max_used(&self) -> Option<(f64, i64)> {
        [&self.five_hour, &self.seven_day]
            .into_iter()
            .flatten()
            .map(|w| (w.used_percentage, w.resets_at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// Latest reported value of each window still in force at `now` (epoch seconds).
pub fn quota_current(c: &Connection, now: i64) -> AppResult<QuotaSnapshot> {
    let mut snap = QuotaSnapshot {
        source: "claude-statusline",
        ..Default::default()
    };
    let q = |pct: &str, reset: &str| -> AppResult<Option<(QuotaWindow, String, String)>> {
        Ok(c.query_row(
            &format!(
                "SELECT {pct}, {reset}, created_at, session_id FROM usage_samples
                 WHERE {pct} IS NOT NULL AND {reset} > ?1 ORDER BY id DESC LIMIT 1"
            ),
            [now],
            |r| {
                Ok((
                    QuotaWindow {
                        used_percentage: r.get(0)?,
                        resets_at: r.get(1)?,
                    },
                    r.get(2)?,
                    r.get(3)?,
                ))
            },
        )
        .optional()?)
    };
    let five = q("five_hour_pct", "five_hour_resets_at")?;
    let seven = q("seven_day_pct", "seven_day_resets_at")?;
    for (at, sid) in [&five, &seven]
        .into_iter()
        .flatten()
        .map(|(_, a, s)| (a, s))
    {
        if snap
            .sampled_at
            .as_deref()
            .is_none_or(|cur| at.as_str() > cur)
        {
            snap.sampled_at = Some(at.clone());
            snap.session_id = Some(sid.clone());
        }
    }
    snap.five_hour = five.map(|x| x.0);
    snap.seven_day = seven.map(|x| x.0);
    Ok(snap)
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CostBucket {
    pub key: String,
    pub label: String,
    pub cost_usd: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUsage {
    pub session_id: String,
    pub name: String,
    pub provider: String,
    pub project_name: Option<String>,
    pub model: Option<String>,
    pub cost_usd: f64,
    pub ctx_used_pct: Option<f64>,
    pub ctx_input_tokens: Option<i64>,
    pub ctx_size: Option<i64>,
    pub last_sample_at: String,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    /// Sum of positive deltas of `cost.total_cost_usd` (client estimate at list price).
    pub total_cost_usd: f64,
    pub by_day: Vec<CostBucket>,
    pub by_project: Vec<CostBucket>,
    pub by_model: Vec<CostBucket>,
    pub sessions: Vec<SessionUsage>,
    /// Sessions that ran in the period without any usage data (e.g. Codex, API-key accounts
    /// for quotas, capture disabled).
    pub sessions_without_data: i64,
}

struct Row {
    session_id: String,
    created_at: String,
    model: Option<String>,
    cost: Option<f64>,
    payload: String,
    name: String,
    provider: String,
    project_id: Option<String>,
    project_name: Option<String>,
}

/// Consumption over the last `days` days, by day (local date of the sample), project and model.
pub fn report(c: &Connection, days: i64) -> AppResult<UsageReport> {
    let since = format!("-{} days", days.clamp(1, 3650));
    let mut st = c.prepare(
        "SELECT u.session_id, u.created_at, u.model, u.cost_usd, u.payload, s.name, s.provider,
                s.project_id, p.name
         FROM usage_samples u JOIN sessions s ON s.id = u.session_id
         LEFT JOIN projects p ON p.id = s.project_id
         WHERE u.created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)
         ORDER BY u.session_id, u.id",
    )?;
    let rows = st
        .query_map([&since], |r| {
            Ok(Row {
                session_id: r.get(0)?,
                created_at: r.get(1)?,
                model: r.get(2)?,
                cost: r.get(3)?,
                payload: r.get(4)?,
                name: r.get(5)?,
                provider: r.get(6)?,
                project_id: r.get(7)?,
                project_name: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // The cost before the period counts as the baseline of the first in-period sample.
    let mut baseline = c.prepare(
        "SELECT cost_usd FROM usage_samples WHERE session_id = ?1 AND cost_usd IS NOT NULL
         AND created_at < strftime('%Y-%m-%dT%H:%M:%fZ','now', ?2) ORDER BY id DESC LIMIT 1",
    )?;

    let mut rep = UsageReport::default();
    let mut day: HashMap<String, f64> = HashMap::new();
    let mut project: HashMap<String, (String, f64)> = HashMap::new();
    let mut model: HashMap<String, f64> = HashMap::new();
    let mut i = 0;
    while i < rows.len() {
        let sid = rows[i].session_id.clone();
        let mut prev: Option<f64> = baseline
            .query_row(params![sid, since], |r| r.get(0))
            .optional()?;
        let mut session_cost = 0.0;
        let mut last = &rows[i];
        while i < rows.len() && rows[i].session_id == sid {
            let r = &rows[i];
            if let Some(cost) = r.cost {
                // A drop means the Claude session restarted its counter (`/clear`).
                let delta = match prev {
                    Some(p) if cost >= p => cost - p,
                    _ => cost,
                };
                prev = Some(cost);
                if delta > 0.0 {
                    session_cost += delta;
                    let local_day = chrono::DateTime::parse_from_rfc3339(&r.created_at)
                        .map(|d| {
                            d.with_timezone(&chrono::Local)
                                .format("%Y-%m-%d")
                                .to_string()
                        })
                        .unwrap_or_else(|_| r.created_at.chars().take(10).collect());
                    *day.entry(local_day).or_default() += delta;
                    let pk = r.project_id.clone().unwrap_or_default();
                    let e = project.entry(pk).or_insert_with(|| {
                        (
                            r.project_name
                                .clone()
                                .unwrap_or_else(|| "No project".into()),
                            0.0,
                        )
                    });
                    e.1 += delta;
                    *model
                        .entry(r.model.clone().unwrap_or_else(|| "unknown".into()))
                        .or_default() += delta;
                }
            }
            last = r;
            i += 1;
        }
        rep.total_cost_usd += session_cost;
        let sample: Value = serde_json::from_str(&last.payload).unwrap_or(Value::Null);
        rep.sessions.push(SessionUsage {
            session_id: sid,
            name: last.name.clone(),
            provider: last.provider.clone(),
            project_name: last.project_name.clone(),
            model: last.model.clone(),
            cost_usd: session_cost,
            ctx_used_pct: sample.get("ctxUsedPct").and_then(Value::as_f64),
            ctx_input_tokens: sample.get("ctxInputTokens").and_then(Value::as_i64),
            ctx_size: sample.get("ctxSize").and_then(Value::as_i64),
            last_sample_at: last.created_at.clone(),
        });
    }
    let mut by_day: Vec<CostBucket> = day
        .into_iter()
        .map(|(k, v)| CostBucket {
            label: k.clone(),
            key: k,
            cost_usd: v,
        })
        .collect();
    by_day.sort_by(|a, b| a.key.cmp(&b.key));
    rep.by_day = by_day;
    let mut by_project: Vec<CostBucket> = project
        .into_iter()
        .map(|(k, (label, v))| CostBucket {
            key: k,
            label,
            cost_usd: v,
        })
        .collect();
    by_project.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd));
    rep.by_project = by_project;
    let mut by_model: Vec<CostBucket> = model
        .into_iter()
        .map(|(k, v)| CostBucket {
            label: k.clone(),
            key: k,
            cost_usd: v,
        })
        .collect();
    by_model.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd));
    rep.by_model = by_model;
    rep.sessions
        .sort_by(|a, b| b.last_sample_at.cmp(&a.last_sample_at));
    rep.sessions_without_data = c.query_row(
        "SELECT COUNT(*) FROM sessions s WHERE s.started_at IS NOT NULL
         AND s.started_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)
         AND NOT EXISTS (SELECT 1 FROM usage_samples u WHERE u.session_id = s.id)",
        [&since],
        |r| r.get(0),
    )?;
    Ok(rep)
}

/// Usage ceiling (percent of a quota window) above which queued prompts are paused.
/// Setting `usage.pauseAtPercent`; absent or 0 = off.
/// Share of the context at which the user is warned (`usage.contextWarnPercent`, default 80;
/// 0 turns it off).
pub fn context_warn_pct(db: &crate::db::Database) -> Option<f64> {
    let v = db
        .with(|c| crate::db::repo::setting_get(c, "usage.contextWarnPercent"))
        .ok()
        .flatten()
        .and_then(|v| v.as_f64())
        .unwrap_or(80.0);
    (1.0..=100.0).contains(&v).then_some(v)
}

pub fn ceiling(db: &crate::db::Database) -> Option<f64> {
    db.with(|c| crate::db::repo::setting_get(c, "usage.pauseAtPercent"))
        .ok()
        .flatten()
        .and_then(|v| v.as_f64())
        .filter(|p| (1.0..=100.0).contains(p))
}

/// `Some((used %, reset epoch))` when a window in force is at or above the ceiling.
pub fn paused_by_ceiling(db: &crate::db::Database, now: i64) -> Option<(f64, i64)> {
    let ceiling = ceiling(db)?;
    db.with(|c| quota_current(c, now))
        .ok()?
        .max_used()
        .filter(|(p, _)| *p >= ceiling)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::db::repo::{self, NewSession};

    fn sample_json(cost: f64, five: Option<(f64, i64)>) -> Value {
        let mut v = serde_json::json!({
            "session_id": "abc",
            "model": { "id": "claude-opus-5-5", "display_name": "Opus" },
            "version": "2.1.332",
            "cost": { "total_cost_usd": cost, "total_duration_ms": 45000, "total_api_duration_ms": 2300,
                      "total_lines_added": 156, "total_lines_removed": 23 },
            "context_window": { "total_input_tokens": 15500, "total_output_tokens": 1200,
                                "context_window_size": 200000, "used_percentage": 8, "remaining_percentage": 92 }
        });
        if let Some((p, r)) = five {
            v["rate_limits"] = serde_json::json!({
                "five_hour": { "used_percentage": p, "resets_at": r },
                "seven_day": { "used_percentage": 41.2, "resets_at": r + 86_400 }
            });
        }
        v
    }

    fn db_with_session() -> (Database, String) {
        let db = Database::open_in_memory().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        db.with(|c| {
            let p = repo::project_insert(c, "Proj", &std::env::temp_dir().to_string_lossy())?;
            repo::session_insert(
                c,
                &NewSession {
                    id: &id,
                    project_id: Some(&p.id),
                    provider: "claude-code",
                    name: "s1",
                    cwd: "C:/x",
                    provider_session_id: None,
                    worktree_path: None,
                },
            )?;
            repo::session_mark_started(c, &id, Some(1))
        })
        .unwrap();
        (db, id)
    }

    #[test]
    fn parses_documented_fields_and_tolerates_missing_ones() {
        let x = parse_statusline(&sample_json(0.5, Some((23.5, 1_738_425_600))));
        assert_eq!(x.model_id.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(x.cost_usd, Some(0.5));
        assert_eq!(x.ctx_used_pct, Some(8.0));
        assert_eq!(x.ctx_size, Some(200_000));
        assert_eq!(x.five_hour_pct, Some(23.5));
        assert_eq!(x.seven_day_resets_at, Some(1_738_425_600 + 86_400));
        assert_eq!(default_line(&x), "Opus · ctx 8% · 5h 24% · 7d 41%");
        let empty =
            parse_statusline(&serde_json::json!({ "context_window": { "used_percentage": null } }));
        assert_eq!(empty, StatuslineSample::default());
        assert_eq!(default_line(&empty), "");
    }

    #[test]
    fn records_only_changes_and_reports_cost_deltas_with_resets() {
        let (db, id) = db_with_session();
        db.with(|c| {
            let rec = |cost: f64| {
                record(
                    c,
                    &id,
                    "claude-code",
                    &parse_statusline(&sample_json(cost, None)),
                )
            };
            assert!(rec(0.10)?);
            assert!(!rec(0.10)?, "identical refresh is not stored");
            assert!(rec(0.25)?);
            assert!(rec(0.05)?, "/clear reset the counter");
            assert!(rec(0.08)?);
            let r = report(c, 7)?;
            // 0.10 + 0.15 + 0.05 (after reset) + 0.03
            assert!(
                (r.total_cost_usd - 0.33).abs() < 1e-9,
                "{}",
                r.total_cost_usd
            );
            assert_eq!(r.by_model[0].key, "claude-opus-5-5");
            assert_eq!(r.by_project[0].label, "Proj");
            assert_eq!(r.by_day.len(), 1);
            assert_eq!(r.sessions[0].ctx_used_pct, Some(8.0));
            assert_eq!(r.sessions_without_data, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn quota_keeps_windows_in_force_only() {
        let (db, id) = db_with_session();
        db.with(|c| {
            let now = 1_000_000;
            assert_eq!(quota_current(c, now)?.max_used(), None);
            record(
                c,
                &id,
                "claude-code",
                &parse_statusline(&sample_json(0.1, Some((50.0, now + 100)))),
            )?;
            record(
                c,
                &id,
                "claude-code",
                &parse_statusline(&sample_json(0.2, None)),
            )?;
            let q = quota_current(c, now)?;
            assert_eq!(q.five_hour.as_ref().unwrap().used_percentage, 50.0);
            assert_eq!(q.max_used(), Some((50.0, now + 100)));
            assert_eq!(q.session_id.as_deref(), Some(id.as_str()));
            // After the 5-hour reset only the 7-day window remains.
            let later = quota_current(c, now + 200)?;
            assert!(later.five_hour.is_none());
            assert_eq!(later.seven_day.as_ref().unwrap().used_percentage, 41.2);
            Ok(())
        })
        .unwrap();
    }
}
