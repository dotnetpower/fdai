// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_deliberations` for Domain 3 (`agents`).
//! Provides direct PostgreSQL read/write fallbacks for Pantheon agent deliberations
//! (`agent_deliberation_session`, `agent_deliberation_turn`, `state_kv`) when the
//! core-control-plane HTTP service (`:8014`) is unreachable.

#[allow(unused_imports)]
use super::*;

pub const DELIBERATION_POLICY_KV_KEY: &str = "operator-state:agents:deliberation-policy";
pub const DELIBERATION_CALIBRATION_KV_KEY: &str = "operator-state:agents:deliberation-calibration";
pub const DELIBERATION_FEEDBACK_KV_KEY: &str = "operator-state:agents:deliberation-feedback";
pub const DELIBERATION_HOT_CALIBRATION_KV_KEY: &str =
    "operator-state:agents:deliberation-hot-calibration";

// Limits the deliberation engine applies while no policy is stored. The engine
// (`services_rs/core-control-plane/src/pantheon_deliberation`) owns them and this crate cannot
// depend on that service, so a test below compares these copies with the engine source.
const ENGINE_DAILY_TOKEN_CAP: u64 = 120_000;
const ENGINE_MONTHLY_TOKEN_CAP: u64 = 1_800_000;
const ENGINE_SESSION_TOKEN_CAP: u64 = 24_000;

fn default_deliberation_policy() -> Value {
    json!({
        "enabled": true,
        "timezone_offset_minutes": 540,
        "scope_filter": "all",
        "custom_focus_note": "",
        "cadences": {
            "morning": { "enabled": true, "hour": 9, "minute": 0 },
            "weekly": { "enabled": true, "weekday": 1, "hour": 10, "minute": 0 },
            "monthly": { "enabled": true, "day": 1, "hour": 10, "minute": 0 },
            "situational": {
                "enabled": true,
                "on_unanswered_security_or_incident": true,
                "unanswered_wait_minutes": 15,
                "on_new_high_exposure": true,
                "on_hil_expiring": true,
                "cooldown_minutes": 60,
                "max_per_day": 6
            }
        },
        "categories": {
            "security": true,
            "resilience": true,
            "cost": true,
            "distillation": true,
            "improvement": true
        },
        "budget": {
            "preset": "recommended",
            "daily_token_cap": ENGINE_DAILY_TOKEN_CAP,
            "monthly_token_cap": ENGINE_MONTHLY_TOKEN_CAP,
            "session_token_cap": ENGINE_SESSION_TOKEN_CAP,
            "emergency_reserve_pct": 20
        },
        "mentions": {
            "enabled": true,
            "max_mentions_per_session": 4,
            "max_mention_depth": 1
        },
        "escalation": {
            "enabled": true,
            "prefer_mixed_model_critic": true,
            "escalate_on_weekly_monthly_situational": true,
            "escalate_on_conflict": true,
            "max_escalation_budget_pct": 35
        }
    })
}

fn row_to_session_summary(r: &[Option<String>]) -> Value {
    json!({
        "id": cell_str(r, 0),
        "cadence": cell_str(r, 1),
        "category": cell_str(r, 2),
        "trigger_kind": cell_str(r, 3),
        "status": cell_str(r, 4),
        "consensus_state": cell_str(r, 5),
        "title_ko": cell_str(r, 6),
        "title_en": cell_str(r, 7),
        "summary_ko": cell_str(r, 8),
        "summary_en": cell_str(r, 9),
        "scope_ref": cell_str(r, 10),
        "moderator_agent": cell_str(r, 11),
        "participants": serde_json::from_str::<Value>(&cell_str(r, 12)).unwrap_or_else(|_| json!([])),
        "mentioned_agents": serde_json::from_str::<Value>(&cell_str(r, 13)).unwrap_or_else(|_| json!([])),
        "artifacts": serde_json::from_str::<Value>(&cell_str(r, 14)).unwrap_or_else(|_| json!([])),
        "evidence_refs": serde_json::from_str::<Value>(&cell_str(r, 15)).unwrap_or_else(|_| json!([])),
        "round_count": cell_i64(r, 16).unwrap_or(0),
        "mention_count": cell_i64(r, 17).unwrap_or(0),
        "prompt_tokens": cell_i64(r, 18).unwrap_or(0),
        "completion_tokens": cell_i64(r, 19).unwrap_or(0),
        "total_tokens": cell_i64(r, 20).unwrap_or(0),
        "cost_microusd": cell_i64(r, 21).unwrap_or(0),
        "cost_estimated": true,
        "duration_ms": cell_i64(r, 22).unwrap_or(0),
        "model_used": cell_str(r, 23),
        "transcript_sha256": cell_str(r, 24),
        "created_at": cell_str(r, 25),
        "completed_at": cell_str(r, 26)
    })
}

async fn load_state_kv_json(db: &DbHandle, key: &str) -> Option<Value> {
    let key_lit = pg_quote_literal(key);
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1");
    let res = db.query_single_readonly(&sql).await.ok()?;
    let raw = res
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(|v| v.as_deref())?;
    serde_json::from_str::<Value>(raw).ok()
}

async fn query_token_usage(db: &DbHandle, tz_offset_minutes: i64) -> (i64, i64) {
    let tz = tz_offset_minutes.clamp(-720, 840);
    let sql = format!(
        "SELECT \
         COALESCE(SUM(total_tokens) FILTER (WHERE cadence != 'calibration' \
           AND date_trunc('month', created_at + make_interval(mins => {tz})) \
             = date_trunc('month', NOW() + make_interval(mins => {tz}))), 0), \
         COALESCE(SUM(total_tokens) FILTER (WHERE cadence != 'calibration' \
           AND date_trunc('day', created_at + make_interval(mins => {tz})) \
             = date_trunc('day', NOW() + make_interval(mins => {tz}))), 0) \
         FROM agent_deliberation_session"
    );
    match db.query_single_readonly(&sql).await {
        Ok(res) => match res.rows.first() {
            Some(r) => (
                cell_i64(r, 0).unwrap_or(0).max(0),
                cell_i64(r, 1).unwrap_or(0).max(0),
            ),
            None => (0, 0),
        },
        Err(_) => (0, 0),
    }
}

async fn query_deliberation_roi(db: &DbHandle) -> Value {
    let stats_sql = "SELECT \
         count(*) FILTER (WHERE cadence != 'calibration'), \
         count(*) FILTER (WHERE cadence != 'calibration' AND consensus_state = 'conflicting'), \
         count(*) FILTER (WHERE cadence != 'calibration' AND (\
             (model_used LIKE '%gpt-5.4%' AND model_used NOT LIKE '%mini%') \
             OR model_used LIKE '%gpt-5.5%' \
             OR model_used LIKE '%gpt-5.6%' \
             OR model_used LIKE '%o1%' \
             OR model_used LIKE '%o3%' \
             OR model_used LIKE '%mixed%')) \
         FROM agent_deliberation_session";
    let (fb_opt, stats_res, hot_opt) = tokio::join!(
        load_state_kv_json(db, DELIBERATION_FEEDBACK_KV_KEY),
        db.query_single_readonly(stats_sql),
        load_state_kv_json(db, DELIBERATION_HOT_CALIBRATION_KV_KEY),
    );
    let feedback_map = fb_opt.unwrap_or_else(|| json!({}));

    let mut adopted = 0_u64;
    let mut dismissed = 0_u64;
    let mut deferred = 0_u64;
    if let Some(obj) = feedback_map.as_object() {
        for entry in obj.values() {
            if let Some(items) = entry.as_object() {
                for rec in items.values() {
                    match rec.get("decision").and_then(Value::as_str).unwrap_or("") {
                        "adopted" => adopted += 1,
                        "dismissed" => dismissed += 1,
                        "deferred" => deferred += 1,
                        _ => {}
                    }
                }
            }
        }
    }
    let decided = adopted + dismissed;
    let adoption_rate_pct = if decided > 0 {
        Some((adopted * 100) / decided)
    } else {
        None
    };

    let (total_ops, conflicts, escalated) =
        match stats_res.ok().and_then(|r| r.rows.into_iter().next()) {
            Some(r) => (
                cell_i64(&r, 0).unwrap_or(0).max(0),
                cell_i64(&r, 1).unwrap_or(0).max(0),
                cell_i64(&r, 2).unwrap_or(0).max(0),
            ),
            None => (0, 0, 0),
        };

    let hot_brier_ema = hot_opt
        .as_ref()
        .and_then(|v| v.get("rolling_brier_ema").and_then(Value::as_f64))
        .unwrap_or(0.0);
    let hot_settlements = hot_opt
        .as_ref()
        .and_then(|v| v.get("external_settlements").and_then(Value::as_u64))
        .unwrap_or(0);

    json!({
        "operational_sessions": total_ops,
        "conflicts_detected": conflicts,
        "escalated_or_mixed_sessions": escalated,
        "adopted_count": adopted,
        "dismissed_count": dismissed,
        "deferred_count": deferred,
        "adoption_rate_pct": adoption_rate_pct,
        "hot_rolling_brier_ema": hot_brier_ema,
        "hot_external_settlements": hot_settlements,
        "feedback_by_session": feedback_map
    })
}

pub async fn fetch_deliberations_list(
    db: &DbHandle,
    limit: u16,
    category: Option<&str>,
    cadence: Option<&str>,
) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    let lim = limit.clamp(1, 100);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(cat) = category
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        clauses.push(format!("category = {}", pg_quote_literal(cat)));
    }
    if let Some(cad) = cadence
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        clauses.push(format!("cadence = {}", pg_quote_literal(cad)));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let list_sql = format!(
        "SELECT id, cadence, category, trigger_kind, status, consensus_state, \
         title_ko, title_en, summary_ko, summary_en, scope_ref, moderator_agent, \
         participants::text, mentioned_agents::text, artifacts::text, evidence_refs::text, \
         round_count, mention_count, prompt_tokens, completion_tokens, total_tokens, \
         cost_microusd, duration_ms, model_used, transcript_sha256, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM agent_deliberation_session {where_sql} \
         ORDER BY created_at DESC LIMIT {lim}"
    );

    let (policy_opt, calib_opt, list_res, roi) = tokio::join!(
        load_state_kv_json(db, DELIBERATION_POLICY_KV_KEY),
        load_state_kv_json(db, DELIBERATION_CALIBRATION_KV_KEY),
        db.query_single_readonly(&list_sql),
        query_deliberation_roi(db),
    );
    let list_ok = list_res.ok()?;
    let policy = policy_opt.unwrap_or_else(default_deliberation_policy);
    let tz_offset = policy
        .get("timezone_offset_minutes")
        .and_then(Value::as_i64)
        .unwrap_or(540);
    let (monthly_used, daily_used) = query_token_usage(db, tz_offset).await;

    let items: Vec<Value> = list_ok
        .rows
        .iter()
        .map(|r| row_to_session_summary(r))
        .collect();
    Some(json!({
        "measurement_status": "measured",
        "read_only_surface": true,
        "grants_execution_authority": false,
        "policy": policy,
        "calibration": calib_opt,
        "usage": {
            "monthly_tokens": monthly_used,
            "daily_tokens": daily_used
        },
        "roi": roi,
        "count": items.len(),
        "items": items
    }))
}

pub async fn fetch_deliberation_one(db: &DbHandle, id: &str) -> Result<Option<Value>, String> {
    if !db.is_configured() {
        return Err(String::from("db_unconfigured"));
    }
    let id_lit = pg_quote_literal(id);
    let sess_sql = format!(
        "SELECT id, cadence, category, trigger_kind, status, consensus_state, \
         title_ko, title_en, summary_ko, summary_en, scope_ref, moderator_agent, \
         participants::text, mentioned_agents::text, artifacts::text, evidence_refs::text, \
         round_count, mention_count, prompt_tokens, completion_tokens, total_tokens, \
         cost_microusd, duration_ms, model_used, transcript_sha256, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM agent_deliberation_session WHERE id = {id_lit} LIMIT 1"
    );
    let turn_sql = format!(
        "SELECT turn_index, round_no, speaker_agent, turn_kind, reply_to_turn, \
         mentioned_agent, mention_intent, body_ko, body_en, evidence_refs::text, \
         fact_snapshot::text, prompt_tokens, completion_tokens, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM agent_deliberation_turn WHERE session_id = {id_lit} \
         ORDER BY turn_index ASC"
    );
    let (sess_res, turns_res) = tokio::join!(
        db.query_single_readonly(&sess_sql),
        db.query_single_readonly(&turn_sql),
    );
    let sess_ok = sess_res?;
    let Some(sess_row) = sess_ok.rows.first() else {
        return Ok(None);
    };
    let mut session_val = row_to_session_summary(sess_row);
    let turns: Vec<Value> = match turns_res {
        Ok(res) => res
            .rows
            .iter()
            .map(|r| {
                json!({
                    "turn_index": cell_i64(r, 0).unwrap_or(0),
                    "round_no": cell_i64(r, 1).unwrap_or(0),
                    "speaker_agent": cell_str(r, 2),
                    "turn_kind": cell_str(r, 3),
                    "reply_to_turn": cell_i64(r, 4),
                    "mentioned_agent": cell_str(r, 5),
                    "mention_intent": cell_str(r, 6),
                    "body_ko": cell_str(r, 7),
                    "body_en": cell_str(r, 8),
                    "evidence_refs": serde_json::from_str::<Value>(&cell_str(r, 9)).unwrap_or_else(|_| json!([])),
                    "fact_snapshot": serde_json::from_str::<Value>(&cell_str(r, 10)).unwrap_or_else(|_| json!({})),
                    "prompt_tokens": cell_i64(r, 11).unwrap_or(0),
                    "completion_tokens": cell_i64(r, 12).unwrap_or(0),
                    "created_at": cell_str(r, 13)
                })
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    if let Some(obj) = session_val.as_object_mut() {
        obj.insert(String::from("turns"), json!(turns));
    }
    Ok(Some(json!({
        "measurement_status": "measured",
        "read_only_surface": true,
        "grants_execution_authority": false,
        "session": session_val
    })))
}

pub async fn fetch_deliberation_policy(db: &DbHandle) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    let (policy_opt, calib_opt) = tokio::join!(
        load_state_kv_json(db, DELIBERATION_POLICY_KV_KEY),
        load_state_kv_json(db, DELIBERATION_CALIBRATION_KV_KEY),
    );
    Some(json!({
        "measurement_status": "measured",
        "policy": policy_opt.unwrap_or_else(default_deliberation_policy),
        "calibration": calib_opt
    }))
}

pub async fn save_deliberation_policy(db: &DbHandle, body: &Value) -> Result<Value, String> {
    if !db.is_configured() {
        return Err(String::from("db_unconfigured"));
    }
    if !body.is_object() {
        return Err(String::from("invalid_policy_payload"));
    }
    let idem = format!("delib-policy-{}", now_epoch_ms());
    db.execute_audited_kv_mutation(
        DELIBERATION_POLICY_KV_KEY,
        &body.to_string(),
        "console-v1-operator",
        "agents.deliberation.policy.update",
        &idem,
    )
    .await?;
    Ok(json!({
        "ok": true,
        "source": "postgres-direct",
        "policy": body
    }))
}

pub async fn save_deliberation_feedback(
    db: &DbHandle,
    session_id: &str,
    body: &Value,
) -> Result<Value, String> {
    if !db.is_configured() {
        return Err(String::from("db_unconfigured"));
    }
    let decision = body
        .get("decision")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(decision.as_str(), "adopted" | "dismissed" | "deferred") {
        return Err(String::from("invalid_feedback_decision"));
    }
    let artifact_index = body
        .get("artifact_index")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let note = body
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(200)
        .collect::<String>();

    let id_lit = pg_quote_literal(session_id);
    let check_sql = format!(
        "SELECT COALESCE(jsonb_array_length(artifacts), 0) FROM agent_deliberation_session WHERE id = {id_lit} LIMIT 1"
    );
    let check_res = db.query_single_readonly(&check_sql).await?;
    let Some(row) = check_res.rows.first() else {
        return Err(String::from("deliberation_not_found"));
    };
    let art_len = cell_i64(row, 0).unwrap_or(0).max(0) as u64;
    if art_len > 0 && artifact_index >= art_len {
        return Err(String::from("artifact_index_out_of_bounds"));
    }

    let mut fb_map = load_state_kv_json(db, DELIBERATION_FEEDBACK_KV_KEY)
        .await
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let sess_entry = fb_map
        .entry(session_id.to_string())
        .or_insert_with(|| json!({}));
    if let Some(obj) = sess_entry.as_object_mut() {
        obj.insert(
            artifact_index.to_string(),
            json!({
                "decision": decision,
                "note": note,
                "updated_at_ms": now_epoch_ms()
            }),
        );
    }
    let idem = format!("delib-fb-{session_id}-{artifact_index}-{}", now_epoch_ms());
    db.execute_audited_kv_mutation(
        DELIBERATION_FEEDBACK_KV_KEY,
        &Value::Object(fb_map).to_string(),
        "console-v1-operator",
        "agents.deliberation.feedback",
        &idem,
    )
    .await?;
    let roi = query_deliberation_roi(db).await;
    Ok(json!({
        "ok": true,
        "roi": roi
    }))
}

pub async fn fetch_deliberation_calibration(db: &DbHandle) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    if let Some(existing) = load_state_kv_json(db, DELIBERATION_CALIBRATION_KV_KEY).await {
        return Some(existing);
    }
    let sql = "SELECT cadence, \
               COALESCE(ROUND(AVG(total_tokens))::bigint, 0), \
               COALESCE(ROUND(AVG(cost_microusd))::bigint, 0), \
               count(*) \
               FROM agent_deliberation_session \
               GROUP BY cadence";
    let res = db.query_single_readonly(sql).await.ok()?;
    if res.rows.is_empty() {
        return None;
    }
    let mut avg_per_session: i64 = 4500;
    let mut total_cnt: i64 = 0;
    let mut weighted_tok: i64 = 0;
    for r in &res.rows {
        let tok = cell_i64(r, 1).unwrap_or(0).max(0);
        let cnt = cell_i64(r, 3).unwrap_or(0).max(0);
        weighted_tok = weighted_tok.saturating_add(tok.saturating_mul(cnt));
        total_cnt = total_cnt.saturating_add(cnt);
    }
    if total_cnt > 0 && weighted_tok > 0 {
        avg_per_session = (weighted_tok / total_cnt).clamp(1500, 12000);
    }
    let rec_daily = (avg_per_session * 4).clamp(8000, 60000);
    let rec_monthly = (rec_daily * 12).clamp(60000, 600000);
    Some(json!({
        "source": "postgres-direct",
        "measured_sessions": total_cnt,
        "avg_tokens_per_session": avg_per_session,
        "presets": {
            "minimal": {
                "daily_token_cap": (rec_daily / 2).max(4000),
                "monthly_token_cap": (rec_monthly / 2).max(30000),
                "session_token_cap": (avg_per_session * 3 / 4).max(2500),
                "max_mentions_per_session": 2
            },
            "recommended": {
                "daily_token_cap": rec_daily,
                "monthly_token_cap": rec_monthly,
                "session_token_cap": avg_per_session.max(4000),
                "max_mentions_per_session": 4
            },
            "maximum": {
                "daily_token_cap": rec_daily * 2,
                "monthly_token_cap": rec_monthly * 2,
                "session_token_cap": (avg_per_session * 3 / 2).max(8000),
                "max_mentions_per_session": 6
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `fn default_<name>() -> u64 { 120_000 }` from the engine source.
    fn engine_default(source: &str, name: &str) -> u64 {
        let marker = format!("fn default_{name}() -> u64 {{");
        source
            .split_once(&marker)
            .and_then(|(_, rest)| rest.split_once('}'))
            .and_then(|(value, _)| value.trim().replace('_', "").parse().ok())
            .unwrap_or_default()
    }

    #[test]
    fn unsaved_policy_shows_the_limits_the_engine_applies() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../services_rs/core-control-plane/src/pantheon_deliberation/part1_is_deployment_recently_faile.rs"
        );
        let source = std::fs::read_to_string(path).unwrap_or_default();
        let policy = default_deliberation_policy();
        for name in ["daily_token_cap", "monthly_token_cap", "session_token_cap"] {
            let engine = engine_default(&source, name);
            assert!(engine > 0, "engine default for {name} not found");
            assert_eq!(policy["budget"][name], engine, "{name}");
        }
    }
}
