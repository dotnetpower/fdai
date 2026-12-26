//! SRP submodule `part5_detect_situational_trigger` split from `pantheon_deliberation`.

#[allow(unused_imports)]
use super::*;


pub(super) async fn detect_situational_trigger(
    client: &mut PgWireClient,
    policy: &DeliberationPolicy,
) -> Option<(String, String, String)> {
    let sit = &policy.cadences.situational;
    let today_sit_cnt = client
        .simple_query(
            "SELECT count(*) FROM agent_deliberation_session \
             WHERE cadence = 'situational' AND created_at >= date_trunc('day', NOW())",
        )
        .await
        .ok()
        .and_then(|r| r.rows.first().map(|row| col_i64(row, 0)))
        .unwrap_or(0);
    if today_sit_cnt >= i64::from(sit.max_per_day) {
        return None;
    }
    let wait_min = i64::from(sit.unanswered_wait_minutes);
    let cooldown_min = i64::from(sit.cooldown_minutes);

    if sit.on_unanswered_security_or_incident {
        if let Some(dkey) = part6_unsolved_signals::next(client).await {
            if !session_dedup_exists(client, &dkey, cooldown_min).await {
                return Some((
                    String::from("situational_unanswered_alert"),
                    dkey,
                    String::from("resilience"),
                ));
            }
        }
        let sql = format!(
            "SELECT COALESCE(correlation_id, 'hil-' || seq::text) \
             FROM audit_log \
             WHERE action_kind = 'hil.requested' \
               AND created_at <= NOW() - INTERVAL '{wait_min} minutes' \
               AND created_at >= NOW() - INTERVAL '6 hours' \
               AND NOT EXISTS ( \
                 SELECT 1 FROM audit_log a2 \
                 WHERE a2.correlation_id = audit_log.correlation_id \
                   AND a2.action_kind IN ('hil.approved', 'hil.rejected', 'hil.timeout') \
               ) \
             ORDER BY seq DESC LIMIT 1"
        );
        if let Ok(res) = client.simple_query(&sql).await {
            if let Some(row) = res.rows.first() {
                let cid = col_str(row, 0);
                let dkey = format!("situational:unanswered:{cid}");
                if !session_dedup_exists(client, &dkey, cooldown_min).await {
                    return Some((
                        String::from("situational_unanswered_alert"),
                        dkey,
                        String::from("resilience"),
                    ));
                }
            }
        }
    }
    if sit.on_new_high_exposure {
        let sql = format!(
            "SELECT COALESCE(rule_id, 'sec'), COALESCE(resource_ref, 'sub') \
             FROM ontology_finding \
             WHERE state = 'open' AND lower(COALESCE(severity, '')) IN ('critical', 'high') \
               AND detected_at <= NOW() - INTERVAL '{wait_min} minutes' \
               AND detected_at >= NOW() - INTERVAL '6 hours' \
             ORDER BY detected_at DESC LIMIT 1"
        );
        if let Ok(res) = client.simple_query(&sql).await {
            if let Some(row) = res.rows.first() {
                let rule = col_str(row, 0);
                let target = short_resource_label(&col_str(row, 1));
                let dkey = format!("situational:exposure:{rule}:{target}");
                if !session_dedup_exists(client, &dkey, cooldown_min).await {
                    return Some((
                        String::from("situational_exposure"),
                        dkey,
                        String::from("security"),
                    ));
                }
            }
        }
    }
    if sit.on_hil_expiring {
        let exp_wait = wait_min.max(30);
        let sql = format!(
            "SELECT COALESCE(correlation_id, 'hil-exp-' || seq::text) \
             FROM audit_log \
             WHERE action_kind = 'hil.requested' \
               AND created_at <= NOW() - INTERVAL '{exp_wait} minutes' \
               AND created_at >= NOW() - INTERVAL '12 hours' \
               AND NOT EXISTS ( \
                 SELECT 1 FROM audit_log a2 \
                 WHERE a2.correlation_id = audit_log.correlation_id \
                   AND a2.action_kind IN ('hil.approved', 'hil.rejected', 'hil.timeout') \
               ) \
             ORDER BY seq ASC LIMIT 1"
        );
        if let Ok(res) = client.simple_query(&sql).await {
            if let Some(row) = res.rows.first() {
                let cid = col_str(row, 0);
                let dkey = format!("situational:hil-expiring:{cid}");
                if !session_dedup_exists(client, &dkey, cooldown_min).await {
                    return Some((
                        String::from("situational_hil_expiring"),
                        dkey,
                        String::from("resilience"),
                    ));
                }
            }
        }
    }
    None
}

pub(super) fn row_to_session_summary(r: &[Option<String>]) -> Value {
    json!({
        "id": col_str(r, 0),
        "cadence": col_str(r, 1),
        "category": col_str(r, 2),
        "trigger_kind": col_str(r, 3),
        "status": col_str(r, 4),
        "consensus_state": col_str(r, 5),
        "title_ko": col_str(r, 6),
        "title_en": col_str(r, 7),
        "summary_ko": col_str(r, 8),
        "summary_en": col_str(r, 9),
        "scope_ref": col_str(r, 10),
        "moderator_agent": col_str(r, 11),
        "participants": serde_json::from_str::<Value>(&col_str(r, 12)).unwrap_or_else(|_| json!([])),
        "mentioned_agents": serde_json::from_str::<Value>(&col_str(r, 13)).unwrap_or_else(|_| json!([])),
        "artifacts": serde_json::from_str::<Value>(&col_str(r, 14)).unwrap_or_else(|_| json!([])),
        "evidence_refs": serde_json::from_str::<Value>(&col_str(r, 15)).unwrap_or_else(|_| json!([])),
        "round_count": col_i64(r, 16),
        "mention_count": col_i64(r, 17),
        "prompt_tokens": col_i64(r, 18),
        "completion_tokens": col_i64(r, 19),
        "total_tokens": col_i64(r, 20),
        "cost_microusd": col_i64(r, 21),
        "cost_estimated": true,
        "duration_ms": col_i64(r, 22),
        "model_used": col_str(r, 23),
        "transcript_sha256": col_str(r, 24),
        "created_at": col_str(r, 25),
        "completed_at": col_str(r, 26)
    })
}

pub(super) fn col_str(row: &[Option<String>], idx: usize) -> String {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .unwrap_or("")
        .to_string()
}

pub(super) fn col_i64(row: &[Option<String>], idx: usize) -> i64 {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0)
}

pub(super) fn short_resource_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::from("azure-subscription");
    }
    trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .chars()
        .take(48)
        .collect()
}

pub(super) fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub(super) fn current_local_parts(offset_minutes: i32) -> (i64, u8, u8, u8, u8, u8) {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let shifted = now_secs + i64::from(offset_minutes) * 60;
    let days = shifted.div_euclid(86_400);
    let sod = shifted.rem_euclid(86_400);
    let hour = u8::try_from(sod / 3_600).unwrap_or(0);
    let min = u8::try_from((sod % 3_600) / 60).unwrap_or(0);
    // 1970-01-01 was Thursday (ISO weekday 4).
    let weekday = u8::try_from(((days + 3).rem_euclid(7)) + 1).unwrap_or(1);

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        u8::try_from(m).unwrap_or(1),
        u8::try_from(d).unwrap_or(1),
        weekday,
        hour,
        min,
    )
}

/// Evaluate Higher-Order Thought (HOT) convergence and Zombie-Habit stagnation veto for an
/// off-path Pantheon deliberation session (`Odin`, `execution_authority = false`).
#[must_use]
pub fn evaluate_deliberation_hot_guard(
    session_key: &str,
    participant_count: usize,
    conflicting_positions: usize,
    evidence_backed_claims: usize,
    total_claims: usize,
    repeated_unimproved_sessions: u32,
    sweeps_executed: u8,
) -> fdai_domain_core::higher_order_monitor::HotDeliberationMetaContract {
    fdai_domain_core::higher_order_monitor::evaluate_deliberation_hot_meta(
        session_key,
        participant_count,
        conflicting_positions,
        evidence_backed_claims,
        total_claims,
        repeated_unimproved_sessions,
        sweeps_executed,
    )
}
