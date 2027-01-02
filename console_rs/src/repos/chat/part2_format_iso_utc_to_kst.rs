// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_format_iso_utc_to_kst` split from `chat`.

#[allow(unused_imports)]
use super::*;

/// Parse an ISO-8601 / RFC3339 timestamp with optional fractional seconds and timezone offset
/// (`Z`, `+HH:MM`, `-HH:MM`, `+HHMM`, `-HHMM`, or bare UTC) and convert to KST (UTC+9).
fn parse_iso_to_kst_parts(iso: &str) -> Option<(u32, u32, u32, u32, u32, u32)> {
    let trimmed = iso.trim();
    if trimmed.len() < 19 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let mut year = trimmed[0..4].parse::<u32>().ok()?;
    let mut month = trimmed[5..7].parse::<u32>().ok()?;
    let mut day = trimmed[8..10].parse::<u32>().ok()?;
    let hour = trimmed[11..13].parse::<u32>().ok()?;
    let minute = trimmed[14..16].parse::<u32>().ok()?;
    let second = trimmed[17..19].parse::<u32>().ok()?;
    if month == 0
        || month > 12
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }

    // Parse optional fractional seconds and timezone offset (`Z`, `+HH:MM`, `-HH:MM`, `+HHMM`, `-HHMM`)
    let mut tail = &trimmed[19..];
    if tail.starts_with('.') {
        let frac_end = tail[1..]
            .find(|c: char| !c.is_ascii_digit())
            .map_or(tail.len(), |i| i + 1);
        tail = &tail[frac_end..];
    }
    let tail = tail.trim();
    let tz_offset_minutes: i32 = if tail.is_empty() || tail.eq_ignore_ascii_case("Z") {
        0
    } else if tail.starts_with('+') || tail.starts_with('-') {
        let sign: i32 = if tail.starts_with('-') { -1 } else { 1 };
        let rest = &tail[1..];
        let (oh, om) = if rest.len() >= 5 && rest.as_bytes()[2] == b':' {
            (
                rest[0..2].parse::<i32>().ok()?,
                rest[3..5].parse::<i32>().ok()?,
            )
        } else if rest.len() >= 4 && rest.as_bytes()[0..4].iter().all(u8::is_ascii_digit) {
            (
                rest[0..2].parse::<i32>().ok()?,
                rest[2..4].parse::<i32>().ok()?,
            )
        } else if rest.len() >= 2 && rest.as_bytes()[0..2].iter().all(u8::is_ascii_digit) {
            (rest[0..2].parse::<i32>().ok()?, 0)
        } else {
            return None;
        };
        if oh > 23 || om > 59 {
            return None;
        }
        sign * (oh * 60 + om)
    } else {
        0
    };

    // Convert local time at `tz_offset_minutes` -> UTC -> KST (+540 minutes)
    let delta_minutes: i32 = 540 - tz_offset_minutes;
    let mut total_minutes: i32 = (hour as i32) * 60 + (minute as i32) + delta_minutes;
    while total_minutes >= 1440 {
        total_minutes -= 1440;
        day += 1;
        let dim = days_in_month(year, month);
        if day > dim {
            day = 1;
            month += 1;
            if month > 12 {
                month = 1;
                year += 1;
            }
        }
    }
    while total_minutes < 0 {
        total_minutes += 1440;
        if day > 1 {
            day -= 1;
        } else {
            if month > 1 {
                month -= 1;
            } else {
                month = 12;
                year = year.saturating_sub(1);
            }
            day = days_in_month(year, month);
        }
    }
    let kst_hour = (total_minutes / 60) as u32;
    let kst_minute = (total_minutes % 60) as u32;
    Some((year, month, day, kst_hour, kst_minute, second))
}

/// Convert ISO-8601 / RFC3339 timestamp to Korean local display (`YYYY년 M월 D일 HH:MM:SS KST`).
#[must_use]
pub fn format_iso_utc_to_kst(iso: &str) -> String {
    let Some((year, month, day, hour, minute, second)) = parse_iso_to_kst_parts(iso) else {
        return "미측정".to_string();
    };
    format!("{year:04}년 {month}월 {day}일 {hour:02}:{minute:02}:{second:02} KST")
}

/// Convert ISO-8601 / RFC3339 timestamp to ASCII English/ISO local display (`YYYY-MM-DD HH:MM:SS KST`).
#[must_use]
pub fn format_iso_utc_to_kst_en(iso: &str) -> String {
    let Some((year, month, day, hour, minute, second)) = parse_iso_to_kst_parts(iso) else {
        return "unmeasured".to_string();
    };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} KST")
}

/// Build an event-centric Korean sentence using actual target resource, triggered rule,
/// proposed remediation action, and severity (never falling back to vague "구독 전체").
#[must_use]
pub fn build_audit_event_sentence(
    actor: &str,
    action_kind: &str,
    target_resource: &str,
    rule_id: &str,
    remediation_action: &str,
    severity: &str,
    mode: &str,
) -> String {
    let actor_ko = human_actor_ko(actor);
    let action_ko = human_action_ko(action_kind);
    let target_clean = short_resource_label(target_resource);
    let has_target = !target_resource.trim().is_empty();
    let rule_ko = human_rule_ko(rule_id);
    let rem_ko = human_remediation_ko(remediation_action);
    let sev_ko = if severity.trim().is_empty() {
        ""
    } else {
        human_severity_ko(severity)
    };
    let mode_ko = human_mode_ko(mode);

    let mut parts: Vec<String> = Vec::new();
    if has_target {
        parts.push(format!("{target_clean} 대상에서"));
    }
    if !rule_ko.is_empty() {
        parts.push(format!("'{rule_ko}' 규칙과 관련해"));
    }
    if !rem_ko.is_empty() && rem_ko != action_ko {
        parts.push(format!("'{rem_ko}' 제안을 포함한 {action_ko} 작업이"));
    } else {
        parts.push(format!("{action_ko} 작업이"));
    }
    parts.push(format!("{actor_ko}에 의해 기록되었습니다."));

    let mut tail: Vec<String> = Vec::new();
    if !sev_ko.is_empty() && sev_ko != "미측정" {
        tail.push(format!("심각도 {sev_ko}"));
    }
    if !mode.trim().is_empty() {
        tail.push(mode_ko.to_string());
    }
    if tail.is_empty() {
        parts.join(" ")
    } else {
        format!("{} ({})", parts.join(" "), tail.join(" · "))
    }
}

pub async fn fetch_chat_sessions_filtered(
    db: &DbHandle,
    viewer: &crate::access_gate::PrivateDataViewer,
    filter: &str,
    search: &str,
) -> Value {
    let deliv_sql = format!("SELECT delivery_id, COALESCE(conversation_id, ''), channel_kind, state, \
                     COALESCE(response->>'summary', ''), COALESCE(scope_ref, ''), \
                     to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM conversation_outbound_delivery WHERE {} ORDER BY created_at DESC LIMIT 24",
        viewer.owner_condition("principal_id"));
    let inc_sql = format!(
        "SELECT correlation_id, {}, projected_vertical, projected_severity, \
         COALESCE(canonical_incident_number, correlation_id), COALESCE(search_document, '') \
         FROM operator_incident_projection WHERE {} \
         ORDER BY last_seq DESC LIMIT 20",
        crate::repos::overview::INCIDENT_STATE_SQL,
        crate::repos::overview::CURRENT_INCIDENT_PREDICATE_SQL
    );

    let (deliv_res, inc_res) = tokio::join!(
        db.query_single_readonly(&deliv_sql),
        db.query_single_readonly(&inc_sql),
    );
    let Ok(d_res) = deliv_res else {
        return db.not_measured("chat", "/api/v1/chat/sessions", "postgres_unreachable");
    };
    let inc_rows = inc_res.map(|r| r.rows).unwrap_or_default();

    let total_deliveries = d_res.rows.len();
    let total_incidents = inc_rows.len();

    let mut all_sessions: Vec<Value> = Vec::with_capacity(total_deliveries + total_incidents);

    for r in &inc_rows {
        let corr = cell_str(r, 0);
        let p_state = cell_str(r, 1);
        let vertical = cell_str(r, 2);
        let severity = cell_str(r, 3);
        let inc_no = cell_str(r, 4);
        let doc = cell_str(r, 5);
        let unread = is_open_incident_state(&p_state);
        let starred =
            severity.eq_ignore_ascii_case("high") || severity.eq_ignore_ascii_case("critical");
        let state_ko = human_state_ko(&p_state);
        let vertical_ko = human_vertical_ko(&vertical);
        let severity_ko = human_severity_ko(&severity);
        let target_res = extract_incident_target_resource(&doc);
        let title = if target_res.is_empty() {
            format!("{inc_no} · {vertical_ko}")
        } else {
            format!("{inc_no} · {target_res}")
        };
        let subtitle = format!("{vertical_ko} · 심각도 {severity_ko} · {state_ko}");
        let context = format!("인시던트 · {inc_no}");
        let human_summary = if target_res.is_empty() {
            format!("{inc_no} 인시던트는 {vertical_ko} 영역, 심각도 {severity_ko}로 분류되었으며 현재 {state_ko} 상태입니다.")
        } else {
            format!("{target_res} 대상의 {inc_no} 인시던트는 {vertical_ko} 영역, 심각도 {severity_ko}로 분류되었으며 현재 {state_ko} 상태입니다.")
        };
        let prompt = if target_res.is_empty() {
            format!("{inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 영향 범위와 감사 이력 근거를 요약해 줘.")
        } else {
            format!("{target_res} 대상 {inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 영향 범위와 감사 이력 근거를 요약해 줘.")
        };
        all_sessions.push(json!({
            "id": corr,
            "record_kind": "incident_projection",
            "category": "incidents",
            "title": title,
            "display_title": title,
            "subtitle": subtitle,
            "display_subtitle": subtitle,
            "context": context,
            "summary": doc,
            "human_summary": human_summary,
            "target_resource": target_res,
            "prompt": prompt,
            "state": p_state,
            "human_state": state_ko,
            "severity": severity,
            "human_severity": severity_ko,
            "vertical": vertical,
            "human_vertical": vertical_ko,
            "incident_number": inc_no,
            "deep_link_panel": "incidents",
            "deep_link_item_id": corr,
            "unread": unread,
            "starred": starred,
            "measurement_status": "measured",
            "measurement_state": "measured",
            "source": "postgres-direct"
        }));
    }

    for (idx, r) in d_res.rows.iter().enumerate() {
        let delivery_id = cell_str(r, 0);
        let conversation_id = cell_str(r, 1);
        let channel_kind = cell_str(r, 2);
        let state = cell_str(r, 3);
        let summary = cell_str(r, 4);
        let scope_ref = cell_str(r, 5);
        let created_at = cell_str(r, 6);
        let conv_label = if conversation_id.is_empty() {
            delivery_id.clone()
        } else {
            conversation_id.clone()
        };
        let channel_ko = human_channel_ko(&channel_kind);
        let state_ko = human_state_ko(&state);
        let kst_full = format_iso_utc_to_kst(&created_at);
        let kst_short = kst_full
            .strip_suffix(" KST")
            .unwrap_or(&kst_full)
            .rsplit_once(':')
            .map(|(head, _sec)| head.to_string())
            .unwrap_or_else(|| kst_full.clone());
        let title = if summary.is_empty() {
            if kst_short != "미측정" {
                format!("{channel_ko} 대화 알림 ({kst_short})")
            } else {
                format!("{channel_ko} 대화 알림 ({state_ko})")
            }
        } else if summary.eq_ignore_ascii_case("Operational posture notification delivered") {
            if kst_short != "미측정" {
                format!("{channel_ko} · 운영 안내 ({kst_short})")
            } else {
                format!("{channel_ko} · 운영 안내 ({state_ko})")
            }
        } else {
            format!("{channel_ko} · {summary}")
        };
        let subtitle = format!("{channel_ko} · {state_ko}");
        let context = format!("대화 전달 · {channel_ko}");
        let prompt = format!(
            "{channel_ko} 대화 세션({conv_label})의 전달 상태({state_ko})와 최신 온톨로지·감사 근거를 점검해 줘."
        );
        all_sessions.push(json!({
            "id": delivery_id,
            "delivery_id": delivery_id,
            "conversation_id": conversation_id,
            "channel_kind": channel_kind,
            "human_channel": channel_ko,
            "state": state,
            "human_state": state_ko,
            "scope_ref": scope_ref,
            "created_at": created_at,
            "record_kind": "outbound_delivery",
            "category": "governance",
            "title": title,
            "display_title": title,
            "subtitle": subtitle,
            "display_subtitle": subtitle,
            "context": context,
            "summary": summary,
            "human_summary": format!("{channel_ko} 채널로 운영 안내가 {state_ko} 상태로 기록되었습니다."),
            "prompt": prompt,
            "deep_link_panel": "conversation-delivery",
            "deep_link_item_id": delivery_id,
            "unread": !state.eq_ignore_ascii_case("delivered"),
            "starred": idx == 0,
            "measurement_status": "measured",
            "measurement_state": "measured",
            "source": "postgres-direct"
        }));
    }

    let q_low = search.trim().to_ascii_lowercase();
    let filtered: Vec<Value> = all_sessions
        .into_iter()
        .filter(|s| {
            let unread = s.get("unread").and_then(Value::as_bool).unwrap_or(false);
            let starred = s.get("starred").and_then(Value::as_bool).unwrap_or(false);
            let category = s.get("category").and_then(Value::as_str).unwrap_or("");
            if filter == "user" {
                return false;
            }
            if filter == "incidents" && category != "incidents" {
                return false;
            }
            if filter == "governance" && category != "governance" {
                return false;
            }
            if filter == "unread" && !unread {
                return false;
            }
            if filter == "starred" && !starred {
                return false;
            }
            if !q_low.is_empty() {
                let hay = format!(
                    "{} {} {} {} {}",
                    s.get("id").and_then(Value::as_str).unwrap_or(""),
                    s.get("title").and_then(Value::as_str).unwrap_or(""),
                    s.get("subtitle").and_then(Value::as_str).unwrap_or(""),
                    s.get("context").and_then(Value::as_str).unwrap_or(""),
                    s.get("summary").and_then(Value::as_str).unwrap_or(""),
                )
                .to_ascii_lowercase();
                return hay.contains(&q_low);
            }
            true
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "measurement_state": "measured",
        "source": "postgres-direct",
        "domain": "chat",
        "read_only_boundary": true,
        "unmeasured_never_zero": true,
        "filter": filter,
        "query": q_low,
        "count": filtered.len(),
        "total_deliveries": total_deliveries,
        "total_incidents": total_incidents,
        "sessions": filtered
    })
}

pub(super) const MAX_PERSISTED_SESSION_BYTES: usize = 1_048_576;

/// Strictly validate chat session keys persisted into `state_kv` to prevent key namespace collision,
/// SQL LIKE wildcard injection, or path traversal.
#[must_use]
pub fn is_safe_chat_session_key(id: &str) -> bool {
    let s = id.trim();
    !s.is_empty()
        && s.len() <= 64
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Persist a user chat session snapshot into PostgreSQL `state_kv` (`chat:session:<id>`)
/// so unique session URLs (`/chat/sessions/{id}` and `?chat={id}`) survive browser refresh
/// and server restarts. `false` means that it was not stored, for example because writes are off.
pub async fn upsert_persisted_chat_session(db: &DbHandle, session_id: &str, session_json: &Value) -> bool {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) || !db.is_configured() {
        return false;
    }
    let mut bounded = session_json.clone();
    if let Some(obj) = bounded.as_object_mut() {
        obj.insert(String::from("deleted"), Value::Bool(false));
    }
    fit_persisted_session(&mut bounded);
    // Only then whole turns go, oldest first.
    while bounded.to_string().len() > MAX_PERSISTED_SESSION_BYTES {
        let trimmed = bounded
            .get_mut("turns")
            .and_then(Value::as_array_mut)
            .is_some_and(|arr| {
                if arr.len() > 1 {
                    arr.remove(0);
                    true
                } else {
                    false
                }
            });
        if !trimmed {
            break;
        }
    }
    let payload_str = bounded.to_string();
    if payload_str.len() > MAX_PERSISTED_SESSION_BYTES {
        return false;
    }
    let key = format!("chat:session:{clean}");
    let idem = format!("chat-save-{clean}");
    db
        .execute_audited_kv_mutation(
            &key,
            &payload_str,
            "console-chat",
            "chat_session_save",
            &idem,
        )
        .await
        .is_ok()
}

/// The recorded steps with their prompts are most of a turn. They go before any question or answer
/// does, oldest first.
fn fit_persisted_session(session: &mut Value) {
    let mut size = session.to_string().len();
    let Some(turns) = session.get_mut("turns").and_then(Value::as_array_mut) else {
        return;
    };
    for turn in turns {
        if size <= MAX_PERSISTED_SESSION_BYTES {
            return;
        }
        let before = turn.to_string().len();
        turn["trajectory"] = json!([]);
        turn["model_calls"] = json!([]);
        size -= before - turn.to_string().len();
    }
}

/// When a session was last stored. The inner `None` means that it was deleted, the outer one that
/// there is no record or that it could not be read.
pub async fn persisted_chat_session_time(db: &DbHandle, session_id: &str) -> Option<Option<String>> {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) {
        return None;
    }
    let sql = format!(
        "SELECT COALESCE(value->>'deleted', 'false'), COALESCE(value->>'updated_at', '') \
         FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(&format!("chat:session:{clean}"))
    );
    let table = db.query_single_readonly(&sql).await.ok()?;
    let row = table.rows.first()?;
    Some((cell_str(row, 0) != "true").then(|| cell_str(row, 1)))
}

/// Load a persisted user chat session snapshot from PostgreSQL `state_kv`.
pub async fn load_persisted_chat_session(db: &DbHandle, session_id: &str) -> Option<Value> {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) || !db.is_configured() {
        return None;
    }
    let key = format!("chat:session:{clean}");
    let q_key = pg_quote_literal(&key);
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {q_key} LIMIT 1");
    let tbl = db.query_single_readonly(&sql).await.ok()?;
    let raw = tbl.rows.first().map(|r| cell_str(r, 0))?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    if parsed
        .get("deleted")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    Some(parsed)
}

/// List the chat sessions in PostgreSQL `state_kv` that `viewer` may open (newest first, up to 200
/// active). The filters run in SQL so that other people's sessions cannot use up the limit. `search`
/// looks at the title, the questions and the answers.
pub(crate) async fn list_persisted_chat_sessions(
    db: &DbHandle,
    viewer: &crate::access_gate::PrivateDataViewer,
    search: &str,
) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let owner_clause = match viewer.restriction() {
        None => String::new(),
        Some((owner, sees_unowned)) => {
            let owned = format!("COALESCE(value->>'owner', '') = {}", pg_quote_literal(owner));
            if sees_unowned {
                format!(" AND ({owned} OR COALESCE(value->>'owner', '') = '')")
            } else {
                format!(" AND {owned}")
            }
        }
    };
    let search_clause = if search.trim().is_empty() {
        String::new()
    } else {
        let escaped = search.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let like = pg_quote_literal(&format!("%{escaped}%"));
        format!(
            " AND (value->>'title' ILIKE {like} OR value->>'context' ILIKE {like} OR value->>'session_id' ILIKE {like} \
             OR EXISTS (SELECT 1 FROM jsonb_array_elements(turns) t \
             WHERE t->>'user_message' ILIKE {like} OR t->>'assistant_answer' ILIKE {like}))"
        )
    };
    let sql = format!(
        "SELECT value->>'session_id', COALESCE(value->>'title', '저장된 운영 대화'), \
         COALESCE(value->>'context', '온톨로지 · 활성 스코프'), COALESCE(value->>'selected_node', 'active-scope'), \
         COALESCE(value->>'updated_at', ''), COALESCE(value->>'updated_at_kst', ''), \
         jsonb_array_length(turns), COALESCE(value->>'starred', 'false') \
         FROM (SELECT value, updated_at, CASE WHEN jsonb_typeof(value->'turns') = 'array' \
         THEN value->'turns' ELSE '[]'::jsonb END AS turns FROM state_kv \
         WHERE key LIKE 'chat:session:%' AND COALESCE((value->>'deleted')::boolean, false) = false{owner_clause}) s \
         WHERE jsonb_array_length(turns) > 0{search_clause} ORDER BY updated_at DESC LIMIT 200"
    );
    let Ok(tbl) = db.query_single_readonly(&sql).await else {
        return Vec::new();
    };
    tbl.rows
        .iter()
        .filter_map(|row| {
            let id = cell_str(row, 0);
            if !is_safe_chat_session_key(&id) {
                return None;
            }
            let title = cell_str(row, 1);
            let context = cell_str(row, 2);
            let selected_node = cell_str(row, 3);
            let updated_at = cell_str(row, 4);
            let updated_at_kst = cell_str(row, 5);
            let turn_count = cell_i64(row, 6).unwrap_or(0);
            let starred = cell_str(row, 7) == "true";
            Some(json!({
                "id": id,
                "session_id": id,
                "title": title,
                "display_title": title,
                "subtitle": format!("대화 {turn_count}턴 · {updated_at_kst}"),
                "display_subtitle": format!("대화 {turn_count}턴 · {updated_at_kst}"),
                "context": context,
                "selected_node": selected_node,
                "updated_at": updated_at,
                "updated_at_kst": updated_at_kst,
                "turn_count": turn_count,
                "record_kind": "user_session",
                "unread": false,
                "starred": starred,
                "source": "postgres-state-kv"
            }))
        })
        .collect()
}

/// Tombstone-delete a persisted user chat session in PostgreSQL `state_kv`.
pub async fn delete_persisted_chat_session(db: &DbHandle, session_id: &str) {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) || !db.is_configured() {
        return;
    }
    let deleted_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!("chat:session:{clean}");
    let payload = json!({
        "session_id": clean,
        "deleted": true,
        "deleted_at": deleted_at
    })
    .to_string();
    let idem = format!("chat-del-{clean}-{deleted_at}");
    let _ = db
        .execute_audited_kv_mutation(&key, &payload, "console-chat", "chat_session_delete", &idem)
        .await;
}

pub(super) static NETWORK_POSTURE_CACHE: OnceLock<
    RwLock<Option<(Instant, NetworkDeepPostureReport)>>,
> = OnceLock::new();
pub(super) const NETWORK_POSTURE_TTL: Duration = Duration::from_secs(120);
pub(super) static ARG_HEALTH_CACHE: OnceLock<RwLock<Option<(Instant, String, Value)>>> =
    OnceLock::new();
pub(super) const ARG_HEALTH_TTL: Duration = Duration::from_secs(120);
pub(super) const MAX_CONCURRENT_ARG_PROBES: usize = 4;
pub(super) const MAX_ARG_STDOUT_BYTES: usize = 524_288;
pub(super) const MAX_MEMORY_PAYLOAD_BYTES: usize = 131_072;
pub(super) const MAX_LIVE_REPORT_BYTES: usize = 65_536;
pub(super) static CHAT_MEMORY_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

/// Query full ARM JSON properties of observed VNet/Subnet/NSG/Private-Endpoint resources from
/// local PostgreSQL and run the deterministic Pure-Rust `network_posture_analyzer` (45s TTL cache).
pub async fn query_network_deep_posture(db: &DbHandle) -> Option<NetworkDeepPostureReport> {
    if !db.is_configured() {
        return None;
    }
    let cache = NETWORK_POSTURE_CACHE.get_or_init(|| RwLock::new(None));
    if let Some((cached_at, rep)) = cache.read().await.as_ref() {
        if cached_at.elapsed() < NETWORK_POSTURE_TTL {
            return Some(rep.clone());
        }
    }
    let net_sql = "SELECT id, \
                   COALESCE(properties->>'type', ''), \
                   COALESCE(NULLIF(trim(properties->>'name'), ''), split_part(id, '/', 5), id), \
                   split_part(id, '/', 3), \
                   COALESCE(properties->>'location', ''), \
                   split_part(id, '/', 1), \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   properties::text \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' \
                     AND COALESCE(properties->>'type', '') IN ('network.vnet', 'network.subnet', 'network.nsg', 'network.private-endpoint') \
                   LIMIT 400";
    let ids_sql = format!("SELECT id, COALESCE(NULLIF(trim(properties->>'subscription_id'), ''), NULLIF(trim(properties->'properties'->>'subscriptionId'), ''), split_part(id, '/', 1)) \
                   FROM ontology_resource WHERE object_type = 'Resource' ORDER BY {} LIMIT 4000",
                   crate::resource_index::CLUSTER_OBJECTS_LAST);
    let (net_res, ids_res) = tokio::join!(
        db.query_single_readonly(net_sql),
        db.query_single_readonly(&ids_sql),
    );
    let Ok(net_tbl) = net_res else {
        return None;
    };
    let mut observed_subs: BTreeSet<String> = BTreeSet::new();
    let mut all_ids: BTreeSet<String> = BTreeSet::new();
    if let Ok(ids_tbl) = ids_res {
        for r in &ids_tbl.rows {
            let rid = cell_str(r, 0);
            let sub = cell_str(r, 1);
            if !rid.is_empty() {
                all_ids.insert(rid);
            }
            if !sub.is_empty() && !crate::repos::overview::is_unattributed_subscription_key(&sub) {
                observed_subs.insert(sub);
            }
        }
    }
    let rows: Vec<RawNetworkResource> = net_tbl
        .rows
        .iter()
        .map(|r| {
            let props_raw = cell_str(r, 7);
            let props = serde_json::from_str::<Value>(&props_raw).unwrap_or(Value::Null);
            RawNetworkResource {
                id: cell_str(r, 0),
                resource_type: cell_str(r, 1),
                name: cell_str(r, 2),
                resource_group: cell_str(r, 3),
                location: cell_str(r, 4),
                subscription_id: cell_str(r, 5),
                updated_at: cell_str(r, 6),
                properties: props,
            }
        })
        .collect();
    let report = analyze_network_posture(&rows, &observed_subs, &all_ids);
    *cache.write().await = Some((Instant::now(), report.clone()));
    Some(report)
}

/// Optional read-only Azure Resource Graph (ARG) KQL live cross-check via local `az graph query`
/// with strict KQL safety validation, 120s TTL cache, bounded concurrency (`MAX_CONCURRENT_ARG_PROBES`),
/// stdout byte cap (`MAX_ARG_STDOUT_BYTES`), and a 2.5s timeout.
pub async fn query_azure_resource_graph_readonly(kql: &str) -> Option<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    if !is_safe_readonly_arg_kql(kql) {
        return None;
    }
    let kql_owned = kql.trim().to_string();
    let cache = ARG_HEALTH_CACHE.get_or_init(|| RwLock::new(None));
    if let Some((cached_at, cached_kql, cached_val)) = cache.read().await.as_ref() {
        if cached_at.elapsed() < ARG_HEALTH_TTL && cached_kql == &kql_owned {
            return Some(cached_val.clone());
        }
    }
    static ACTIVE_ARG_PROBES: AtomicUsize = AtomicUsize::new(0);
    struct ArgLease;
    impl Drop for ArgLease {
        fn drop(&mut self) {
            ACTIVE_ARG_PROBES.fetch_sub(1, Ordering::SeqCst);
        }
    }
    if ACTIVE_ARG_PROBES.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_ARG_PROBES {
        ACTIVE_ARG_PROBES.fetch_sub(1, Ordering::SeqCst);
        return None;
    }
    let _lease = ArgLease;
    let out = tokio::time::timeout(
        Duration::from_millis(2500),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args([
                "graph", "query", "-q", &kql_owned, "--first", "25", "--output", "json",
            ])
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !out.status.success() || out.stdout.len() > MAX_ARG_STDOUT_BYTES {
        return None;
    }
    let parsed = serde_json::from_slice::<Value>(&out.stdout).ok()?;
    *cache.write().await = Some((Instant::now(), kql_owned, parsed.clone()));
    Some(parsed)
}

pub(super) const MAX_CONCURRENT_K8S_PROBES: usize = 3;
pub(super) const MAX_K8S_STDOUT_BYTES: usize = 1_048_576;
pub(super) const K8S_POSTURE_CACHE_TTL_SECS: u64 = 180;

/// Strict CLI argument token validator: blocks leading `-` (flag injection), control chars, and whitespace.
pub(super) fn is_safe_cli_arg_token(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 80
        && !s.starts_with('-')
        && s.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.')
}

pub(super) static K8S_POSTURE_CACHE: OnceLock<
    tokio::sync::Mutex<Option<(std::time::Instant, K8sWorkloadPostureReport)>>,
> = OnceLock::new();
pub(super) static K8S_REFRESH_IN_FLIGHT: OnceLock<std::sync::atomic::AtomicBool> = OnceLock::new();

pub(super) async fn fetch_k8s_posture_from_db_fast(
    db: &DbHandle,
) -> Option<K8sWorkloadPostureReport> {
    use std::collections::{BTreeMap, BTreeSet};
    if !db.is_configured() {
        return None;
    }
    let cur_sql = "SELECT cluster_ref, COALESCE(limitation, ''), \
                   COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                   FROM kubernetes_lifecycle_cursor LIMIT 32";
    let cnt_sql = "SELECT count(*) FROM kubernetes_lifecycle_observation";
    let aks_sql = "SELECT COALESCE(properties->>'name', id), \
                          COALESCE(properties->>'resourceGroup', split_part(id, '/', 3)), \
                          COALESCE(properties->'properties'->'properties'->>'provisioningState', properties->'properties'->>'state', 'Unknown'), \
                          COALESCE(properties->'properties'->'properties'->'powerState'->>'code', \
                            substring(properties->'properties'->>'state' from '(?i)^(?:PowerState/)?(running|stopped)$'), 'Unknown'), \
                          COALESCE(properties->'properties'->'properties'->>'currentKubernetesVersion', properties->'properties'->'properties'->>'kubernetesVersion', properties->'properties'->>'kubernetes_version', '') \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' AND COALESCE(properties->>'type', '') = 'kubernetes-cluster' \
                   LIMIT 16";
    let (cur_res, cnt_res, aks_res) = tokio::join!(
        db.query_single_readonly(cur_sql),
        db.query_single_readonly(cnt_sql),
        db.query_single_readonly(aks_sql),
    );
    let mut cursor_map: BTreeMap<String, (String, String)> = BTreeMap::new();
    if let Ok(tbl) = cur_res {
        for row in &tbl.rows {
            let cref = cell_str(row, 0);
            let lim = cell_str(row, 1);
            let upd = cell_str(row, 2);
            if let Some(cname) = cref.rsplit('/').next() {
                if !cname.is_empty() {
                    cursor_map.insert(cname.to_ascii_lowercase(), (lim, upd));
                }
            }
        }
    }
    let obs_count_total = cnt_res
        .ok()
        .and_then(|t| t.rows.first().cloned())
        .and_then(|row| cell_i64(&row, 0));
    let mut report = K8sWorkloadPostureReport::default();
    let mut id_set: BTreeSet<String> = BTreeSet::new();
    if let Ok(tbl) = aks_res {
        for row in &tbl.rows {
            let name = cell_str(row, 0);
            let rg = cell_str(row, 1);
            let prov = cell_str(row, 2);
            let power = cell_str(row, 3);
            let ver = cell_str(row, 4);
            if name.is_empty() {
                continue;
            }
            let (lim, upd) = cursor_map
                .get(&name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
            id_set.insert(name.clone());
            if !rg.is_empty() {
                id_set.insert(rg.clone());
            }
            report.clusters.push(AksClusterPowerStatus {
                name,
                resource_group: rg,
                power_state: if power.is_empty() {
                    String::from("Unknown")
                } else {
                    power
                },
                provisioning_state: if prov.is_empty() {
                    String::from("Unknown")
                } else {
                    prov
                },
                k8s_version: ver,
                observer_limitation: lim,
                observer_observations_count: obs_count_total,
                observer_updated_at: upd,
            });
        }
    }
    for id in id_set {
        if !report
            .observed_identifiers
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&id))
        {
            report.observed_identifiers.push(id);
        }
    }
    report.execution_authority = false;
    if report.clusters.is_empty() && report.pods.is_empty() {
        None
    } else {
        Some(report)
    }
}

pub(super) fn spawn_k8s_posture_background_refresh(db: DbHandle) {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let in_flight = K8S_REFRESH_IN_FLIGHT.get_or_init(|| AtomicBool::new(false));
    if in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    tokio::spawn(async move {
        struct InFlightGuard(&'static AtomicBool);
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _in_flight_guard = InFlightGuard(in_flight);

        static ACTIVE_K8S_PROBES: AtomicUsize = AtomicUsize::new(0);
        struct K8sLease;
        impl Drop for K8sLease {
            fn drop(&mut self) {
                ACTIVE_K8S_PROBES.fetch_sub(1, Ordering::SeqCst);
            }
        }
        if ACTIVE_K8S_PROBES.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_K8S_PROBES {
            ACTIVE_K8S_PROBES.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let _lease = K8sLease;

        // 1. PostgreSQL observer cursor & observation counts (read-only)
        let mut cursor_map: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut obs_count_total: Option<i64> = None;
        if db.is_configured() {
            let cur_sql = "SELECT cluster_ref, COALESCE(limitation, ''), \
                           COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                           FROM kubernetes_lifecycle_cursor LIMIT 32";
            let cnt_sql = "SELECT count(*) FROM kubernetes_lifecycle_observation";
            let (cur_res, cnt_res) = tokio::join!(
                db.query_single_readonly(cur_sql),
                db.query_single_readonly(cnt_sql),
            );
            if let Ok(tbl) = cur_res {
                for row in &tbl.rows {
                    let cref = cell_str(row, 0);
                    let lim = cell_str(row, 1);
                    let upd = cell_str(row, 2);
                    if let Some(cname) = cref.rsplit('/').next() {
                        if !cname.is_empty() {
                            cursor_map.insert(cname.to_ascii_lowercase(), (lim, upd));
                        }
                    }
                }
            }
            if let Ok(cnt_tbl) = cnt_res {
                if let Some(row) = cnt_tbl.rows.first() {
                    obs_count_total = cell_i64(row, 0);
                }
            }
        }

        let mut report = K8sWorkloadPostureReport::default();
        let mut id_set: BTreeSet<String> = BTreeSet::new();

        // 2. Live read-only AKS powerState list (`az aks list`) with 4s timeout (background only)
        let az_out = tokio::time::timeout(
            Duration::from_secs(4),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args([
                    "aks",
                    "list",
                    "--query",
                    "[].{name:name,rg:resourceGroup,power:powerState.code,prov:provisioningState,ver:currentKubernetesVersion}",
                    "-o",
                    "json",
                ])
                .output(),
        )
        .await
        .ok()
        .and_then(Result::ok);

        if let Some(out) = az_out {
            if out.status.success() && out.stdout.len() <= MAX_K8S_STDOUT_BYTES {
                if let Ok(Value::Array(arr)) = serde_json::from_slice::<Value>(&out.stdout) {
                    for c in arr.iter().take(16) {
                        let name = c
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if name.is_empty() {
                            continue;
                        }
                        let rg = c
                            .get("rg")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let power = c
                            .get("power")
                            .and_then(Value::as_str)
                            .unwrap_or("Unknown")
                            .trim()
                            .to_string();
                        let prov = c
                            .get("prov")
                            .and_then(Value::as_str)
                            .unwrap_or("Unknown")
                            .trim()
                            .to_string();
                        let ver = c
                            .get("ver")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let (lim, upd) = cursor_map
                            .get(&name.to_ascii_lowercase())
                            .cloned()
                            .unwrap_or_default();
                        id_set.insert(name.clone());
                        if !rg.is_empty() {
                            id_set.insert(rg.clone());
                        }
                        report.clusters.push(AksClusterPowerStatus {
                            name,
                            resource_group: rg,
                            power_state: power,
                            provisioning_state: prov,
                            k8s_version: ver,
                            observer_limitation: lim,
                            observer_observations_count: obs_count_total,
                            observer_updated_at: upd,
                        });
                    }
                }
            }
        }

        if report.clusters.is_empty() {
            if let Some(db_fast) = fetch_k8s_posture_from_db_fast(&db).await {
                let cache = K8S_POSTURE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
                let mut guard = cache.lock().await;
                *guard = Some((std::time::Instant::now(), db_fast));
            }
            return;
        }

        // 3. For `Running` clusters (up to 2), inspect live pods/deployments/services/events read-only
        const READONLY_KUBECTL_CMD: &str =
            "kubectl get pods,deployments,services,events -A -o json";
        if is_safe_readonly_kubectl_command(READONLY_KUBECTL_CMD) {
            let running_targets: Vec<(String, String)> = report
                .clusters
                .iter()
                .filter(|c| c.power_state.eq_ignore_ascii_case("Running"))
                .take(2)
                .map(|c| (c.name.clone(), c.resource_group.clone()))
                .collect();

            for (cname, rg) in running_targets {
                if !is_safe_cli_arg_token(&cname) {
                    continue;
                }
                let local_out = tokio::time::timeout(
                    Duration::from_secs(3),
                    tokio::process::Command::new("kubectl")
                        .args([
                            "--context",
                            &cname,
                            "get",
                            "pods,deployments,services,events",
                            "-A",
                            "-o",
                            "json",
                            "--request-timeout=3s",
                        ])
                        .output(),
                )
                .await
                .ok()
                .and_then(Result::ok);

                let mut parsed_ok = false;
                if let Some(out) = local_out {
                    if out.status.success() && out.stdout.len() <= MAX_K8S_STDOUT_BYTES {
                        if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                            parse_kubectl_list_json(&cname, &val, &mut report);
                            report.live_k8s_probed = true;
                            parsed_ok = true;
                        }
                    }
                }
                if !parsed_ok && is_safe_cli_arg_token(&rg) {
                    let invoke_out = tokio::time::timeout(
                        Duration::from_secs(5),
                        tokio::process::Command::new("az")
                            .kill_on_drop(true)
                            .args([
                                "aks",
                                "command",
                                "invoke",
                                "-g",
                                &rg,
                                "-n",
                                &cname,
                                "--command",
                                READONLY_KUBECTL_CMD,
                                "-o",
                                "json",
                            ])
                            .output(),
                    )
                    .await
                    .ok()
                    .and_then(Result::ok);
                    if let Some(out) = invoke_out {
                        if out.status.success() && out.stdout.len() <= MAX_K8S_STDOUT_BYTES {
                            if let Ok(env_json) = serde_json::from_slice::<Value>(&out.stdout) {
                                if let Some(logs_str) = env_json.get("logs").and_then(Value::as_str)
                                {
                                    if let Ok(val) = serde_json::from_str::<Value>(logs_str) {
                                        parse_kubectl_list_json(&cname, &val, &mut report);
                                        report.live_k8s_probed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        for id in id_set {
            if !report
                .observed_identifiers
                .iter()
                .any(|x| x.eq_ignore_ascii_case(&id))
            {
                report.observed_identifiers.push(id);
            }
        }
        report.execution_authority = false;

        if !report.clusters.is_empty() || !report.pods.is_empty() {
            let cache = K8S_POSTURE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
            let mut guard = cache.lock().await;
            *guard = Some((std::time::Instant::now(), report));
        }
    });
}

/// Read-only Kubernetes Workload & AKS PowerState probe (DB-First + Stale-While-Revalidate):
/// Returns fresh cached live probe or sub-20ms PostgreSQL snapshot immediately on the chat hot path,
/// while refreshing `az aks list` / read-only `kubectl` asynchronously in single-flight background
/// so chat turns never block 3.5-25s on external CLI processes (`execution_authority = false`).
pub async fn query_k8s_workloads_readonly(db: &DbHandle) -> Option<K8sWorkloadPostureReport> {
    let cache = K8S_POSTURE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    let stale_fallback = {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < K8S_POSTURE_CACHE_TTL_SECS {
                return Some(cached.clone());
            }
            Some(cached.clone())
        } else {
            None
        }
    };

    // Trigger single-flight background live CLI refresh without blocking the user chat turn.
    spawn_k8s_posture_background_refresh(db.clone());

    if let Some(stale) = stale_fallback {
        return Some(stale);
    }

    fetch_k8s_posture_from_db_fast(db).await
}

pub(super) const MAX_CONCURRENT_SUPPORT_PROBES: usize = 3;
pub(super) const SUPPORT_SERVICES_CACHE_TTL_SECS: u64 = 300;
pub(super) const MAX_SUPPORT_STDOUT_BYTES: usize = 2 * 1024 * 1024;

pub(super) static SUPPORT_SERVICES_CACHE: OnceLock<
    tokio::sync::Mutex<Option<(std::time::Instant, Vec<SupportServiceEntry>)>>,
> = OnceLock::new();

/// Read-only `GET /providers/Microsoft.Support/services` catalog fetcher (300s TTL cache).
/// Never performs any mutation (`PUT`/`POST`/`DELETE`).
pub async fn fetch_azure_support_services_readonly() -> Vec<SupportServiceEntry> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let cache = SUPPORT_SERVICES_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < SUPPORT_SERVICES_CACHE_TTL_SECS && !cached.is_empty() {
                return cached.clone();
            }
        }
    }

    static ACTIVE_SUP_PROBES: AtomicUsize = AtomicUsize::new(0);
    struct SupLease;
    impl Drop for SupLease {
        fn drop(&mut self) {
            ACTIVE_SUP_PROBES.fetch_sub(1, Ordering::SeqCst);
        }
    }
    if ACTIVE_SUP_PROBES.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_SUPPORT_PROBES {
        ACTIVE_SUP_PROBES.fetch_sub(1, Ordering::SeqCst);
        return Vec::new();
    }
    let _lease = SupLease;

    let url = format!(
        "https://management.azure.com/providers/Microsoft.Support/services?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let out = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["rest", "--method", "get", "--url", &url, "-o", "json"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    let mut entries: Vec<SupportServiceEntry> = Vec::new();
    if let Some(o) = out {
        if o.status.success() && o.stdout.len() <= MAX_SUPPORT_STDOUT_BYTES {
            if let Ok(val) = serde_json::from_slice::<Value>(&o.stdout) {
                if let Some(arr) = val.get("value").and_then(Value::as_array) {
                    for item in arr {
                        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        let display = item
                            .pointer("/properties/displayName")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if !id.is_empty() && !name.is_empty() && !display.is_empty() {
                            entries.push(SupportServiceEntry {
                                id: id.to_string(),
                                name: name.to_string(),
                                display_name: display.to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    if !entries.is_empty() {
        let mut guard = cache.lock().await;
        *guard = Some((std::time::Instant::now(), entries.clone()));
    }
    entries
}

pub(super) const SUPPORT_PREFLIGHT_CACHE_TTL_SECS: u64 = 60;
pub(super) static SUPPORT_PREFLIGHT_CACHE: OnceLock<
    tokio::sync::Mutex<Option<(std::time::Instant, Value)>>,
> = OnceLock::new();
pub(super) static SUPPORT_PROFILE_CACHE: OnceLock<
    tokio::sync::Mutex<Option<(std::time::Instant, Value)>>,
> = OnceLock::new();
pub(super) static SUPPORT_CLASSIFICATIONS_CACHE: OnceLock<
    tokio::sync::Mutex<
        std::collections::HashMap<String, (std::time::Instant, Vec<ProblemClassificationEntry>)>,
    >,
> = OnceLock::new();

/// Read-only `GET /providers/Microsoft.Support/services/{name}/problemClassifications`.
pub async fn fetch_azure_support_classifications_readonly(
    service_name: &str,
) -> Vec<ProblemClassificationEntry> {
    let clean = service_name.trim();
    if !is_safe_cli_arg_token(clean) {
        return Vec::new();
    }
    let cache = SUPPORT_CLASSIFICATIONS_CACHE
        .get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.get(clean) {
            if ts.elapsed().as_secs() < SUPPORT_SERVICES_CACHE_TTL_SECS && !cached.is_empty() {
                return cached.clone();
            }
        }
    }
    let url = format!(
        "https://management.azure.com/providers/Microsoft.Support/services/{clean}/problemClassifications?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["rest", "--method", "get", "--url", &url, "-o", "json"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    let mut entries = Vec::new();
    if let Some(o) = out {
        if o.status.success() && o.stdout.len() <= MAX_SUPPORT_STDOUT_BYTES {
            if let Ok(val) = serde_json::from_slice::<Value>(&o.stdout) {
                if let Some(arr) = val.get("value").and_then(Value::as_array) {
                    for item in arr.iter().take(40) {
                        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        let display = item
                            .pointer("/properties/displayName")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if !id.is_empty() && !name.is_empty() && !display.is_empty() {
                            entries.push(ProblemClassificationEntry {
                                id: id.to_string(),
                                name: name.to_string(),
                                display_name: display.to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    if !entries.is_empty() {
        let mut guard = cache.lock().await;
        if guard.len() >= 64 {
            guard.clear();
        }
        guard.insert(
            clean.to_string(),
            (std::time::Instant::now(), entries.clone()),
        );
    }
    entries
}

/// Read-only Azure Support Preflight: checks `Microsoft.Support` RP availability and lists recent
/// existing support tickets in the active subscription (60s TTL cache + secret redaction, no raw subscription ID).
pub async fn fetch_azure_support_preflight_readonly() -> Value {
    let cache = SUPPORT_PREFLIGHT_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < SUPPORT_PREFLIGHT_CACHE_TTL_SECS {
                return cached.clone();
            }
        }
    }
    let services = fetch_azure_support_services_readonly().await;
    let sub_out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["account", "show", "--query", "id", "-o", "tsv"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    let sub_id = sub_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });

    let mut existing_tickets: Vec<Value> = Vec::new();
    let mut tickets_reachable = false;
    if let Some(sub) = sub_id {
        let url = format!(
            "https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/supportTickets?api-version={AZURE_SUPPORT_API_VERSION}"
        );
        if let Ok(Ok(o)) = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args(["rest", "--method", "get", "--url", &url, "-o", "json"])
                .output(),
        )
        .await
        {
            if o.status.success() && o.stdout.len() <= MAX_SUPPORT_STDOUT_BYTES {
                tickets_reachable = true;
                if let Ok(val) = serde_json::from_slice::<Value>(&o.stdout) {
                    if let Some(arr) = val.get("value").and_then(Value::as_array) {
                        for item in arr.iter().take(10) {
                            let raw_title = item
                                .pointer("/properties/title")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let (safe_title, _) = redact_support_payload_secrets(raw_title);
                            existing_tickets.push(json!({
                                "support_ticket_id": item.pointer("/properties/supportTicketId").and_then(Value::as_str).unwrap_or(""),
                                "title": safe_title,
                                "status": item.pointer("/properties/status").and_then(Value::as_str).unwrap_or(""),
                                "severity": item.pointer("/properties/severity").and_then(Value::as_str).unwrap_or(""),
                                "created_date": item.pointer("/properties/createdDate").and_then(Value::as_str).unwrap_or(""),
                            }));
                        }
                    }
                }
            }
        }
    }

    let result = json!({
        "api_version": AZURE_SUPPORT_API_VERSION,
        "provider_reachable": !services.is_empty(),
        "services_catalog_count": services.len(),
        "tickets_read_reachable": tickets_reachable,
        "existing_tickets_count": existing_tickets.len(),
        "existing_tickets": existing_tickets,
        "submission_enabled": false,
        "execution_authority": false,
        "mode": "phase1_draft_and_pip_helper_only"
    });
    {
        let mut guard = cache.lock().await;
        *guard = Some((std::time::Instant::now(), result.clone()));
    }
    result
}

/// Read-only signed-in operator profile helper (60s TTL cache). Never exposes raw subscription IDs.
pub async fn fetch_azure_signed_in_profile_readonly() -> Value {
    let cache = SUPPORT_PROFILE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < SUPPORT_PREFLIGHT_CACHE_TTL_SECS {
                return cached.clone();
            }
        }
    }
    let (acct_out, user_out) = tokio::join!(
        tokio::time::timeout(
            Duration::from_secs(3),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args([
                    "account",
                    "show",
                    "--query",
                    "{subscription_name:name,user_name:user.name}",
                    "-o",
                    "json",
                ])
                .output(),
        ),
        tokio::time::timeout(
            Duration::from_secs(3),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args([
                    "ad",
                    "signed-in-user",
                    "show",
                    "--query",
                    "{first_name:givenName,last_name:surname,email:mail,upn:userPrincipalName}",
                    "-o",
                    "json",
                ])
                .output(),
        )
    );

    let mut sub_name = String::new();
    let mut fallback_email = String::new();
    if let Ok(Ok(o)) = acct_out {
        if o.status.success() && o.stdout.len() <= 32_768 {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                sub_name = v
                    .get("subscription_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                fallback_email = v
                    .get("user_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
        }
    }

    let mut first_name = String::new();
    let mut last_name = String::new();
    let mut email = String::new();
    if let Ok(Ok(o)) = user_out {
        if o.status.success() && o.stdout.len() <= 32_768 {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                first_name = v
                    .get("first_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                last_name = v
                    .get("last_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                email = v
                    .get("email")
                    .and_then(Value::as_str)
                    .or_else(|| v.get("upn").and_then(Value::as_str))
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
        }
    }
    if email.is_empty() && fallback_email.contains('@') {
        email = fallback_email;
    }

    let prof = json!({
        "subscription_name": sub_name,
        "first_name": first_name,
        "last_name": last_name,
        "email": email,
        "country": "KOR",
        "preferred_time_zone": "Korea Standard Time"
    });
    {
        let mut guard = cache.lock().await;
        *guard = Some((std::time::Instant::now(), prof.clone()));
    }
    prof
}

/// Read-only Azure `Microsoft.Support/checkNameAvailability` preflight check (zero side effects).
pub async fn check_azure_support_ticket_name_readonly(ticket_name: &str) -> Value {
    if !is_safe_cli_arg_token(ticket_name) {
        return json!({
            "checked": false,
            "name_available": false,
            "reason": "invalid_ticket_name"
        });
    }
    let sub_out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["account", "show", "--query", "id", "-o", "tsv"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);
    let Some(sub) = sub_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
    else {
        return json!({
            "checked": false,
            "name_available": false,
            "reason": "azure_cli_subscription_unavailable"
        });
    };

    let url = format!(
        "https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/checkNameAvailability?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let body_str = json!({
        "name": ticket_name,
        "type": "Microsoft.Support/supportTickets"
    })
    .to_string();
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args([
                "rest", "--method", "post", "--url", &url, "--body", &body_str, "-o", "json",
            ])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    if let Some(o) = out {
        if o.status.success() && o.stdout.len() <= 32_768 {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                return json!({
                    "checked": true,
                    "name_available": v.get("nameAvailable").and_then(Value::as_bool).unwrap_or(false),
                    "reason": v.get("reason").and_then(Value::as_str).unwrap_or(""),
                    "message": v.get("message").and_then(Value::as_str).unwrap_or("")
                });
            }
        }
    }
    json!({
        "checked": false,
        "name_available": false,
        "reason": "check_name_availability_failed"
    })
}

/// One write to the support service with its body in a file that only this user can read and that is gone afterwards.
async fn support_write(method: &str, url: &str, body: &Value, seconds: u64) -> Result<Value, String> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let path = std::env::temp_dir().join(format!("fdai-support-body-{}.json", crate::repos::operations::investigations::new_id()));
    struct TempFileGuard(std::path::PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let mut file = options.open(&path).map_err(|e| format!("support_body_temp_open_error: {e}"))?;
    let guard = TempFileGuard(path);
    file.write_all(body.to_string().as_bytes()).map_err(|e| format!("support_body_temp_write_error: {e}"))?;
    drop(file);
    let body_arg = format!("@{}", guard.0.display());
    let run = tokio::process::Command::new("az").kill_on_drop(true).args(["rest", "--method", method, "--url", url, "--body", &body_arg, "-o", "json"]).output();
    let out = tokio::time::timeout(Duration::from_secs(seconds), run)
        .await
        .map_err(|_| String::from("azure_support_put_timeout"))?
        .map_err(|e| format!("azure_support_put_spawn_error: {e}"))?;
    if !out.status.success() {
        let (safe_err, _) = redact_support_payload_secrets(&String::from_utf8_lossy(&out.stderr));
        return Err(safe_err.chars().take(400).collect());
    }
    Ok(serde_json::from_slice(&out.stdout).unwrap_or_else(|_| json!({})))
}

/// A larger file would need several parts. The evidence of one answer never comes near it.
const MAX_SUPPORT_FILE_BYTES: usize = 2_400_000;

/// Puts the evidence into a workspace of the support service, which the request then names.
async fn upload_support_evidence(workspace_url: &str, evidence: &[u8]) -> Result<(), String> {
    use base64::Engine as _;
    if evidence.is_empty() || evidence.len() > MAX_SUPPORT_FILE_BYTES {
        return Err(String::from("evidence_size"));
    }
    let at = |path: &str| format!("{workspace_url}{path}?api-version={AZURE_SUPPORT_API_VERSION}");
    let size = evidence.len();
    support_write("put", &at(""), &json!({}), 15).await?;
    support_write("put", &at("/files/fdai-evidence.pdf"), &json!({ "properties": { "chunkSize": size, "fileSize": size, "numberOfChunks": 1 } }), 15).await?;
    let content = base64::engine::general_purpose::STANDARD.encode(evidence);
    support_write("post", &at("/files/fdai-evidence.pdf/upload"), &json!({ "chunkIndex": 0, "content": content }), 60).await.map(|_| ())
}

/// Submit an Azure Support Ticket (`PUT Microsoft.Support/supportTickets/{name}`) ONLY when explicitly
/// armed via `FDAI_ALLOW_AZURE_SUPPORT_SUBMIT=1`; otherwise performs a real read-only `checkNameAvailability`
/// dry-run receipt so accidental test SR creation is impossible by default. A request without its evidence is
/// better than none, so a failed upload only shows in the receipt.
pub async fn submit_azure_support_ticket_if_armed(
    ticket_name: &str,
    put_body: &Value,
    evidence: Option<&[u8]>,
) -> Result<Value, String> {
    if !is_safe_cli_arg_token(ticket_name) {
        return Err(String::from("invalid_ticket_name"));
    }
    let name_check = check_azure_support_ticket_name_readonly(ticket_name).await;
    let armed = std::env::var("FDAI_ALLOW_AZURE_SUPPORT_SUBMIT")
        .map(|v| matches!(v.trim(), "1" | "true" | "TRUE"))
        .unwrap_or(false);
    if !armed {
        return Ok(json!({
            "submitted": false,
            "dry_run_verified": true,
            "live_submit_armed": false,
            "evidence_ready": evidence.is_some(),
            "ticket_name": ticket_name,
            "name_check": name_check,
            "message_ko": "사전 검증(checkNameAvailability) 및 4단계 필수값 점검이 완료되었습니다. 실제 Azure SR 생성은 안전 스위치(FDAI_ALLOW_AZURE_SUPPORT_SUBMIT=1) 활성화 시 즉시 실행됩니다.",
            "message_en": "Pre-submission checkNameAvailability and 4-step validation succeeded. Set FDAI_ALLOW_AZURE_SUPPORT_SUBMIT=1 to arm live Azure SR creation."
        }));
    }

    let sub_out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["account", "show", "--query", "id", "-o", "tsv"])
            .output(),
    )
    .await
    .map_err(|_| String::from("azure_subscription_timeout"))?
    .map_err(|e| format!("azure_cli_error: {e}"))?;
    if !sub_out.status.success() {
        return Err(String::from("azure_cli_not_logged_in"));
    }
    let sub = String::from_utf8_lossy(&sub_out.stdout).trim().to_string();
    if sub.is_empty() || !sub.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(String::from("invalid_subscription_id"));
    }

    let url = format!(
        "https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/supportTickets/{ticket_name}?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let mut put_body = put_body.clone();
    let mut attached = false;
    if let Some(evidence) = evidence {
        let workspace_url = format!("https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/fileWorkspaces/{ticket_name}");
        match upload_support_evidence(&workspace_url, evidence).await {
            Ok(()) if put_body["properties"].is_object() => {
                put_body["properties"]["fileWorkspaceName"] = ticket_name.into();
                attached = true;
            }
            Ok(()) => {}
            // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
            Err(reason) => eprintln!("[fdai-console] the evidence was not added to a support request: {}", reason.escape_debug()),
        }
    }
    let resp_val = support_write("put", &url, &put_body, 15).await?;
    Ok(json!({
        "submitted": true,
        "dry_run_verified": true,
        "live_submit_armed": true,
        "evidence_attached": attached,
        "ticket_name": ticket_name,
        "support_ticket_id": resp_val.pointer("/properties/supportTicketId").and_then(Value::as_str).unwrap_or(""),
        "status": resp_val.pointer("/properties/status").and_then(Value::as_str).unwrap_or("Open"),
        "portal_url": "https://portal.azure.com/#blade/Microsoft_Azure_Support/HelpAndSupportBlade/managesupportrequest"
    }))
}

/// Where the notes of one person are stored. A local console has no signed-in person and one record.
pub(super) fn chat_memory_key(owner: &str) -> String {
    if owner.is_empty() {
        String::from("chat:memory:versioned")
    } else {
        format!("chat:memory:owner:{owner}")
    }
}

/// The notes that one person asked chat to remember. An error means that they could not be read, so
/// that a write never replaces notes that it did not see.
pub async fn load_safe_versioned_memory(db: &DbHandle, owner: &str) -> Result<Value, String> {
    if !db.is_configured() {
        return Err(String::from("database_not_configured"));
    }
    let q_key = pg_quote_literal(&chat_memory_key(owner));
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {q_key} LIMIT 1");
    let table = db.query_single_readonly(&sql).await.map_err(|_| String::from("memory_not_readable"))?;
    match table.rows.first() {
        Some(row) => serde_json::from_str(&cell_str(row, 0)).map_err(|_| String::from("memory_not_readable")),
        None => Ok(json!({ "version": 0, "entries": [], "read_before_write": true })),
    }
}
