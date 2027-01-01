// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_short_scope_label_ko` split from `evidence`.

#[allow(unused_imports)]
use super::*;
use crate::repos::overview::current_incident_sql;
use crate::repos::sample_records::{real_process_sql, REAL_PROCESS_SQL};

pub(crate) fn short_scope_label_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return String::from("전체 연결 범위");
    }
    if let Some(rest) = trimmed.strip_prefix("scope-") {
        let head: String = rest.chars().take(6).collect();
        let tail: String = rest
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if rest.len() > 12 {
            return format!("구독 {head}…{tail}");
        }
        return format!("구독 {rest}");
    }
    if trimmed.len() > 28 {
        let head: String = trimmed.chars().take(18).collect();
        let tail: String = trimmed
            .chars()
            .rev()
            .take(6)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return format!("{head}…{tail}");
    }
    trimmed.to_string()
}

pub(super) async fn fetch_connected_scopes(db: &DbHandle) -> (i64, Vec<Value>) {
    let sub_sql = concat!("SELECT split_part(id, '/', 1) AS scope_id, count(*), \
        COALESCE(NULLIF(MAX(CASE WHEN LOWER(COALESCE(properties->>'type','')) = 'subscription' THEN COALESCE(properties->>'name','') END), ''), ''), \
        COALESCE(NULLIF(MAX(COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''))), ''), '') \
        FROM ontology_resource \
        WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), " AND id LIKE 'scope-%' \
        GROUP BY 1 ORDER BY 2 DESC LIMIT 8");
    let rg_sql = concat!("SELECT split_part(id, '/', 3) AS rg, count(*) \
        FROM ontology_resource \
        WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), " AND id LIKE 'scope-%/resource-group/%' \
        GROUP BY 1 ORDER BY 2 DESC LIMIT 6");
    let (sub_res, rg_res) = tokio::join!(
        db.query_single_readonly(sub_sql),
        db.query_single_readonly(rg_sql),
    );
    let mut total_resources = 0_i64;
    let mut scopes: Vec<Value> = Vec::new();
    if let Ok(sr) = sub_res {
        for r in &sr.rows {
            let sid = cell_str(r, 0);
            let cnt = cell_i64(r, 1).unwrap_or(0);
            let disp_name = cell_str(r, 2);
            let sub_uuid = cell_str(r, 3);
            if sid.is_empty() {
                continue;
            }
            total_resources = total_resources.saturating_add(cnt);
            if crate::repos::overview::is_unattributed_subscription_key(&sid) {
                continue;
            }
            let short_sid = if !disp_name.is_empty() && disp_name != sid {
                disp_name.clone()
            } else {
                short_scope_label_ko(&sid)
            };
            scopes.push(json!({
                "id": sid,
                "subscription_id": if sub_uuid.is_empty() { Value::Null } else { json!(sub_uuid) },
                "subscription_name": if disp_name.is_empty() { Value::Null } else { json!(disp_name) },
                "kind": "subscription_scope",
                "label": format!("{short_sid} ({cnt}개 리소스)"),
                "resource_count": cnt
            }));
        }
    }
    if let Ok(rr) = rg_res {
        for r in &rr.rows {
            let rg = cell_str(r, 0);
            let cnt = cell_i64(r, 1).unwrap_or(0);
            if rg.is_empty() {
                continue;
            }
            scopes.push(json!({
                "id": rg,
                "kind": "resource_group",
                "label": format!("리소스 그룹: {rg} ({cnt}개)"),
                "resource_count": cnt
            }));
        }
    }
    (total_resources, scopes)
}

pub async fn fetch_evidence_summary(db: &DbHandle) -> Value {
    // Older versions of an incident are not further incidents.
    let counts_sql = concat!(
        "SELECT \
        (SELECT count(*) FROM audit_log), \
        (SELECT count(*) FROM process_event WHERE ",
        real_process_sql!(),
        "), \
        (SELECT count(*) FROM operator_incident_projection WHERE ",
        current_incident_sql!(),
        "), \
        (SELECT count(*) FROM ontology_resource WHERE ",
        recorded_change_where_sql!(),
        "), \
        (SELECT count(*) FROM operational_retention_policy), \
        (SELECT count(*) FROM browser_evidence_artifact), \
        (SELECT count(*) FROM conversation_outbound_delivery)"
    );

    let (counts_res, head_res, (ontology_resources, available_scopes)) = tokio::join!(
        db.query_single_readonly(counts_sql),
        check_head_integrity(db, 25),
        fetch_connected_scopes(db),
    );
    let Ok(cr) = counts_res else {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/summary",
            "postgres_unreachable",
        );
    };
    let Some(row) = cr.rows.first() else {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/summary",
            "empty_summary_result",
        );
    };

    let audit_total = cell_i64(row, 0).unwrap_or(0);
    let process_events = cell_i64(row, 1).unwrap_or(0);
    let incidents = cell_i64(row, 2).unwrap_or(0);
    let transitions = cell_i64(row, 3).unwrap_or(0);
    let retention_policies = cell_i64(row, 4).unwrap_or(0);
    let browser_artifacts = cell_i64(row, 5).unwrap_or(0);
    let conversations = cell_i64(row, 6).unwrap_or(0);

    let (
        integrity_status,
        integrity_verified,
        integrity_alert,
        gaps_json,
        checked_window,
        latest_seq,
        reason_json,
    ) = match head_res {
        Some((gaps, cw, lseq)) => {
            let verified = gaps == 0;
            (
                if verified { "verified" } else { "tampered" },
                verified,
                !verified,
                json!(gaps),
                cw,
                lseq,
                if verified {
                    Value::Null
                } else {
                    json!("hash_chain_gap_detected")
                },
            )
        }
        None => (
            "not-measured",
            false,
            false,
            Value::Null,
            0,
            None,
            json!("integrity_check_not_measured"),
        ),
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "audit_integrity": {
            "status": integrity_status,
            "reason": reason_json,
            "current_record_count": audit_total,
            "current_link_gap_count": gaps_json,
            "checked_window": checked_window
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": integrity_alert,
        "latest_audit_seq": latest_seq,
        "ontology_resource_count": ontology_resources,
        "available_scopes": available_scopes,
        "counts": {
            "audit_log": audit_total,
            "process_event": process_events,
            "operator_incident_projection": incidents,
            "recorded_changes": transitions,
            "operational_retention_policy": retention_policies,
            "browser_evidence_artifact": browser_artifacts,
            "conversation_outbound_delivery": conversations,
            "ontology_resource": ontology_resources
        }
    })
}

pub(crate) fn humanize_trace_corr_ko(corr: &str) -> String {
    let trimmed = corr.trim();
    if trimmed.is_empty() {
        return String::from("운영 실행 흐름");
    }
    let low = trimmed.to_ascii_lowercase();
    let suffix = trimmed
        .rsplit('-')
        .next()
        .filter(|s| !s.is_empty() && s.len() <= 6 && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|s| format!(" (#{s})"))
        .unwrap_or_default();
    if low.contains("arch-review") || low.contains("architecture-review") {
        return format!("아키텍처 검토 흐름{suffix}");
    }
    if low.contains("deploy") || low.contains("release") {
        return format!("배포 승인 실행 흐름{suffix}");
    }
    if low.contains("rollback") {
        return format!("안전 롤백 복구 흐름{suffix}");
    }
    if low.contains("campaign-") || low.contains("observation") {
        return format!("정기 관측 캠페인{suffix}");
    }
    if low.contains("hil") || low.contains("approval") {
        return format!("담당자 승인 요청 흐름{suffix}");
    }
    if low.contains("rca") || low.contains("incident") {
        return format!("장애 원인 분석 흐름{suffix}");
    }
    let short = short_resource_name(trimmed);
    let is_uuid_like = short.len() == 36
        && short.chars().filter(|&c| c == '-').count() == 4
        && short
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-');
    if is_uuid_like {
        let tail = &short[short.len().saturating_sub(6)..];
        format!("운영 실행 흐름 (#{tail})")
    } else if short.len() > 22 {
        let tail = &short[short.len().saturating_sub(6)..];
        format!("운영 실행 흐름 (#{tail})")
    } else {
        format!("운영 실행 흐름 ({short})")
    }
}

pub(crate) fn humanize_step_id_ko(step: &str) -> String {
    let trimmed = step.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains("production")
        && (low.contains("approv") || low.contains("gate") || low.contains("deploy"))
    {
        return String::from("운영 배포 승인");
    }
    if low.contains("arch") && low.contains("review") {
        return String::from("아키텍처 검토");
    }
    if low.contains("risk_gate") || low.contains("policy") {
        return String::from("정책 · 위험 평가");
    }
    if low.contains("rollback") {
        return String::from("안전 롤백");
    }
    if low.contains("verify") || low.contains("observ") {
        return String::from("독립 효과 검증");
    }
    if low.contains("approv") || low.contains("hil") {
        return String::from("담당자 승인 확인");
    }
    if low.contains("remediat") || low.contains("exec") {
        return String::from("안전 조치 실행");
    }
    let rule_ko = humanize_rule_id_ko(trimmed);
    if !rule_ko.is_empty() && rule_ko != trimmed {
        return rule_ko;
    }
    trimmed.replace(['_', '-'], " ")
}

pub(super) fn classify_trace_lifecycle_stage(kind: &str, step_id: &str) -> &'static str {
    let k = kind.trim().to_ascii_lowercase();
    let s = step_id.trim().to_ascii_lowercase();
    // The estimate and the plan belong to the judgement, and storing the result is no detection.
    match k.as_str() {
        "agent.prospective-lineage" | "agent.action_run.planned" | "agent.action_run.recommended" => return "policy",
        "agent.action_run.recorded" | "agent.action_run.superseded" | "agent.context-index" => return "audit",
        _ => {}
    }
    if k.contains("verify") || k.contains("effect") || s.contains("verify") {
        "verify"
    } else if k.contains("rollback")
        || k.contains("remediat")
        || k.starts_with("action.")
        || k.starts_with("executor.")
        || s.contains("remediat")
        || s.contains("exec")
    {
        "execute"
    } else if k.contains("hil")
        || k.contains("approv")
        || k.contains("waiting")
        || s.contains("approv")
        || s.contains("hil")
        || s.contains("gate")
    {
        "approval"
    } else if k.starts_with("risk_gate")
        || k.starts_with("policy.")
        || k.starts_with("rule.")
        || k.contains("t0_evaluate")
        || k.contains("t1_evaluate")
        || k.contains("evaluate")
        || k.contains("abstain")
        || k.contains("compliant")
        || s.contains("risk_gate")
        || s.contains("policy")
    {
        "policy"
    } else if k.starts_with("audit.") || k.contains("completed") || k.contains("closed") {
        "audit"
    } else {
        "observe"
    }
}

pub(super) fn classify_decision_tier(kind: &str, source_table: &str) -> &'static str {
    let k = kind.trim().to_ascii_lowercase();
    if k.contains("t2") || k.contains("llm") {
        "AI 정밀 검토"
    } else if k.contains("t1") {
        "유사 사례 비교"
    } else if k.starts_with("risk_gate")
        || k.starts_with("policy.")
        || k.starts_with("hil.")
        || k.contains("t0_evaluate")
        || k.contains("t0_")
        || k.contains("evaluate")
        || k.contains("compliant")
        || k.contains("abstain")
    {
        "규칙 기반 점검"
    } else if source_table == "process_event" {
        "워크플로 제어"
    } else {
        "관측·기록"
    }
}

fn parse_iso_utc_epoch_ms(ts: &str) -> Option<i64> {
    let s = ts.trim();
    if s.len() < 19 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    let hh: i64 = s[11..13].parse().ok()?;
    let mm: i64 = s[14..16].parse().ok()?;
    let ss: i64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    let frac_ms: i64 = if bytes.get(19) == Some(&b'.') {
        let digits: String = s[20..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            0
        } else {
            let mut norm = digits.chars().take(3).collect::<String>();
            while norm.len() < 3 {
                norm.push('0');
            }
            norm.parse::<i64>().unwrap_or(0)
        }
    } else {
        0
    };
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 86400 + hh * 3600 + mm * 60 + ss) * 1000) + frac_ms)
}

/// What a step says about the approval of its work, or `None` when it says nothing.
fn approval_state(span: &Value) -> Option<&'static str> {
    let kind = span.get("kind").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| kind.contains(w));
    if has(&["hil.timeout", "hil.expired"]) {
        Some("승인 기한 지남")
    } else if has(&["hil.rejected", "denied", "timeout"]) {
        Some("승인 거절")
    } else if has(&["hil.approved", "approval.granted"]) {
        Some("승인 완료")
    } else if has(&["superseded"]) {
        Some("요청 종료")
    } else if has(&["waiting", "awaiting_approval", "hil.requested"]) {
        Some("승인 대기")
    } else {
        None
    }
}

pub(super) fn build_honest_lifecycle_summary(
    spans: &[Value],
    integrity_status: &str,
) -> Vec<Value> {
    let stage_count = |stage: &str| -> usize {
        spans
            .iter()
            .filter(|s| s.get("lifecycle_stage").and_then(Value::as_str) == Some(stage))
            .count()
    };
    let obs_cnt = stage_count("observe");
    let pol_cnt = stage_count("policy");
    let app_cnt = stage_count("approval");
    let exe_cnt = stage_count("execute");
    let ver_cnt = stage_count("verify");
    // Steps come in the order of time. The newest word about the approval counts: a request that was
    // answered afterwards no longer waits.
    let approval = spans.iter().filter_map(approval_state).next_back();
    // A way back that was only prepared, or a change recorded in monitor-only mode, did not run.
    let only_prepared = exe_cnt > 0
        && spans
            .iter()
            .filter(|s| s.get("lifecycle_stage").and_then(Value::as_str) == Some("execute"))
            .all(|s| {
                s.pointer("/entry/state").and_then(Value::as_str) == Some("prepared")
                    || s.get("mode_label_ko").and_then(Value::as_str) == Some("관찰 전용")
            });
    let all_shadow = !spans.is_empty()
        && spans.iter().all(|s| {
            let m = s
                .get("mode_label_ko")
                .and_then(Value::as_str)
                .unwrap_or("관찰 전용");
            m == "관찰 전용"
        });
    let audit_state = match integrity_status {
        "verified" => "검증 완료",
        "tampered" => "무결성 경고",
        _ if !spans.is_empty() => "기록됨",
        _ => "미측정",
    };

    vec![
        json!({
            "key": "observe",
            "step": "1. 감지·관측",
            "owner": "Heimdall · Odin",
            "span_count": obs_cnt,
            "state": if obs_cnt > 0 || !spans.is_empty() { "기록됨" } else { "미관측" },
            "current": false
        }),
        json!({
            "key": "policy",
            "step": "2. 정책·위험 평가",
            "owner": "Forseti · Mimir",
            "span_count": pol_cnt,
            "state": if pol_cnt > 0 { "평가 완료" } else { "미수행" },
            "current": false
        }),
        json!({
            "key": "approval",
            "step": "3. 담당자 승인",
            "owner": "Var",
            "span_count": app_cnt,
            "state": if let Some(state) = approval {
                state
            } else if app_cnt > 0 {
                "승인 완료"
            } else if all_shadow {
                "해당 없음 (관찰 전용)"
            } else {
                "미요청"
            },
            "current": approval == Some("승인 대기")
        }),
        json!({
            "key": "execute",
            "step": "4. 안전 실행",
            "owner": "Thor",
            "span_count": exe_cnt,
            "state": if only_prepared {
                "준비만 함 (실행 안 함)"
            } else if exe_cnt > 0 {
                "실행 기록됨"
            } else if all_shadow {
                "해당 없음 (관찰 전용)"
            } else {
                "미실행"
            },
            "current": false
        }),
        json!({
            "key": "verify",
            "step": "5. 독립 효과 검증",
            "owner": "Vidar",
            "span_count": ver_cnt,
            "state": if ver_cnt > 0 {
                "검증 완료"
            } else if exe_cnt > 0 && !only_prepared {
                "검증 대기"
            } else {
                "미수행"
            },
            "current": exe_cnt > 0 && !only_prepared && ver_cnt == 0
        }),
        json!({
            "key": "audit",
            "step": "6. 운영 이력 기록",
            "owner": "Saga",
            "span_count": spans.len(),
            "state": audit_state,
            "current": false
        }),
    ]
}

/// Synthesizes a structured execution-trace projection (`available_correlations`,
/// ordered `spans`, and honest 6-stage `lifecycle_summary`) when upstream `/audit`
/// returns flat audit `items` without a dedicated trace projection.
pub(crate) fn build_trace_from_audit_items(
    items: &[Value],
    requested_corr: Option<&str>,
    integrity: &Value,
) -> Value {
    let mut order: Vec<String> = Vec::new();
    let mut by_corr: HashMap<String, Vec<Value>> = HashMap::new();
    for item in items {
        let mut norm = item.clone();
        if let Some(obj) = norm.as_object_mut() {
            normalize_and_humanize_audit_item(obj);
        }
        let cid = norm
            .get("correlation_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                let seq = norm.get("seq").and_then(Value::as_i64).unwrap_or(0);
                format!("audit-seq-{seq}")
            });
        if !by_corr.contains_key(&cid) {
            order.push(cid.clone());
        }
        by_corr.entry(cid).or_default().push(norm);
    }

    let available: Vec<Value> = order
        .iter()
        .take(20)
        .map(|cid| {
            let group = by_corr.get(cid).map_or(&[][..], Vec::as_slice);
            let first = group.first();
            let last = group.last();
            let corr_ko = humanize_trace_corr_ko(cid);
            let act_label = first
                .and_then(|v| v.get("action_label_ko").and_then(Value::as_str))
                .unwrap_or("운영 이벤트");
            let target_ko = first
                .and_then(|v| v.get("target_label_ko").and_then(Value::as_str))
                .filter(|s| !s.is_empty() && *s != "대상 미지정")
                .unwrap_or("");
            let label = if !target_ko.is_empty() {
                format!("{act_label} · {target_ko} ({}단계)", group.len())
            } else {
                format!("{act_label} · {corr_ko} ({}단계)", group.len())
            };
            json!({
                "correlation_id": cid,
                "span_count": group.len(),
                "started_at": last.and_then(|v| v.get("recorded_at").and_then(Value::as_str)).unwrap_or(""),
                "ended_at": first.and_then(|v| v.get("recorded_at").and_then(Value::as_str)).unwrap_or(""),
                "target_label_ko": if target_ko.is_empty() { Value::Null } else { json!(target_ko) },
                "label": label,
                "origin": "operator_audit"
            })
        })
        .collect();

    let selected_cid = requested_corr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| order.first().cloned());

    let mut spans: Vec<Value> = Vec::new();
    let mut target_ref = String::new();
    let mut target_label = String::new();
    let mut target_icon = String::from("/azure-icons/resource-graph.svg");
    if let Some(ref cid) = selected_cid {
        if let Some(group) = by_corr.get(cid) {
            let mut ordered = group.clone();
            ordered.sort_by_key(|v| v.get("seq").and_then(Value::as_i64).unwrap_or(0));
            for (idx, it) in ordered.iter().enumerate() {
                let kind = it
                    .get("action_kind")
                    .and_then(Value::as_str)
                    .unwrap_or("audit.record");
                let kind_ko = it
                    .get("action_label_ko")
                    .and_then(Value::as_str)
                    .unwrap_or("운영 기록");
                let rule_id = it.get("rule_id").and_then(Value::as_str).unwrap_or("");
                let actor_role = it
                    .get("actor_role")
                    .and_then(Value::as_str)
                    .or_else(|| it.get("actor").and_then(Value::as_str))
                    .unwrap_or("FDAI 시스템");
                let actor_label = it
                    .get("actor_label")
                    .and_then(Value::as_str)
                    .unwrap_or(actor_role);
                let agent_icon = it
                    .get("agent_icon")
                    .and_then(Value::as_str)
                    .unwrap_or("/agent-icons/saga.svg");
                let mode_ko = it
                    .get("mode_label_ko")
                    .and_then(Value::as_str)
                    .unwrap_or("관찰 전용");
                let recorded_at = it
                    .get("recorded_at")
                    .or_else(|| it.get("timestamp"))
                    .or_else(|| it.get("created_at"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let summary = it
                    .get("summary_ko")
                    .or_else(|| it.get("title_ko"))
                    .and_then(Value::as_str)
                    .unwrap_or(kind_ko);
                let status = it
                    .get("status_ko")
                    .and_then(Value::as_str)
                    .unwrap_or("기록 완료");
                let seq = it
                    .get("seq")
                    .and_then(Value::as_i64)
                    .unwrap_or((idx + 1) as i64);
                let first_target = target_ref.is_empty();
                if first_target {
                    if let Some(tr) = it
                        .get("target_resource_ref")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        target_ref = tr.to_string();
                    }
                }
                if target_label.is_empty() {
                    if let Some(tl) = it
                        .get("target_label_ko")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty() && *s != "대상 미지정")
                    {
                        target_label = tl.to_string();
                    }
                }
                if let Some(ti) = it
                    .get("target_icon")
                    .and_then(Value::as_str)
                    .filter(|s| first_target && !s.is_empty())
                {
                    target_icon = ti.to_string();
                }
                let stage = classify_trace_lifecycle_stage(kind, rule_id);
                let tier = classify_decision_tier(kind, "audit_log");
                spans.push(json!({
                    "source_table": "audit_log",
                    "seq": seq,
                    "audit_seq": seq,
                    "event_id": it.get("event_id").and_then(Value::as_str).unwrap_or(""),
                    "kind": kind,
                    "kind_ko": kind_ko,
                    "step_id": rule_id,
                    "step_label_ko": it.get("rule_label_ko").and_then(Value::as_str).unwrap_or(""),
                    "actor": actor_role,
                    "actor_label": actor_label,
                    "raw_actor": it.get("actor").and_then(Value::as_str).unwrap_or(""),
                    "agent_icon": agent_icon,
                    "mode_label_ko": mode_ko,
                    "lifecycle_stage": stage,
                    "decision_tier": tier,
                    "authority_boundary": if mode_ko == "관찰 전용" { "읽기 전용 · 감시" } else { "승인 경계 적용" },
                    "status": status,
                    "recorded_at": recorded_at,
                    "timestamp": recorded_at,
                    "epoch_ms": parse_iso_utc_epoch_ms(recorded_at).unwrap_or((idx as i64) * 1000),
                    "epoch_s": parse_iso_utc_epoch_ms(recorded_at).map(|ms| ms / 1000).unwrap_or(idx as i64),
                    "summary": summary
                }));
            }
        }
    }

    let integrity_status = integrity
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    let lifecycle_summary = build_honest_lifecycle_summary(&spans, integrity_status);
    let final_target = if !target_label.is_empty() {
        target_label
    } else if let Some(ref cid) = selected_cid {
        humanize_trace_corr_ko(cid)
    } else {
        String::from("대상 리소스 미지정")
    };

    json!({
        "correlation_id": selected_cid,
        "target_resource_ref": target_ref,
        "target_label_ko": final_target,
        "target_icon": target_icon,
        "available_correlations": available,
        "span_count": spans.len(),
        "spans": spans,
        "lifecycle_summary": lifecycle_summary,
        "constitution_guards": {
            "correlation_is_not_causation": true,
            "read_only_replay_disabled": true,
            "independent_verification_required": true
        }
    })
}

/// Incidents listed in the trace selector. Older ones open by their number.
const TRACE_LIST_LIMIT: usize = 100;
/// Steps read per source for one incident. Of a longer one the newest are read.
const TRACE_SPAN_LIMIT: usize = 100;
/// Records that say how far a piece of work has come. The newest one is its state. The screen knows the
/// same list (`TRACE_STATE_KINDS` in `04b-trace-screen.js`).
const TRACE_STATE_SQL: &str = "(action_kind LIKE 'hil.%' OR action_kind IN ('agent.action_run.planned', \
    'agent.action_run.awaiting_approval', 'agent.action_run.recommended', 'agent.action_run.superseded', \
    'agent.context-index', 'control_loop.t0_evaluate', 'control_loop.abstain', 'control_loop.compliant', \
    'risk_gate.unified', 'incident.open', 'incident.transition'))";

pub async fn fetch_trace(
    db: &DbHandle,
    correlation_id: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, TRACE_SPAN_LIMIT, TRACE_SPAN_LIMIT);
    let proc_list_sql = format!("SELECT correlation_id, count(*), \
        to_char(min(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
        to_char(max(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
        COALESCE(max(NULLIF(COALESCE(payload->>'target_resource_ref', payload->>'resource_id', ''), '')), '') \
        FROM process_event \
        WHERE correlation_id IS NOT NULL AND correlation_id <> '' AND {REAL_PROCESS_SQL} \
        GROUP BY correlation_id \
        ORDER BY max(recorded_at) DESC, max(seq) DESC LIMIT {TRACE_LIST_LIMIT}");
    let audit_list_sql = format!("WITH recent AS (SELECT correlation_id, max(seq) AS last_seq \
        FROM (SELECT correlation_id, seq FROM audit_log WHERE correlation_id <> '' ORDER BY seq DESC LIMIT 50000) AS newest \
        GROUP BY correlation_id ORDER BY 2 DESC LIMIT {TRACE_LIST_LIMIT}), \
        opened AS (SELECT DISTINCT ON (correlation_id) correlation_id, action_kind AS opened_kind, \
        actor AS opened_actor, {detail} AS opened_entry FROM audit_log JOIN recent USING (correlation_id) \
        ORDER BY correlation_id, seq ASC), \
        reached AS (SELECT DISTINCT ON (correlation_id) correlation_id, action_kind AS state_kind, \
        {detail} AS state_entry FROM audit_log JOIN recent USING (correlation_id) WHERE {TRACE_STATE_SQL} \
        ORDER BY correlation_id, seq DESC), \
        problem AS (SELECT DISTINCT ON (correlation_id) correlation_id, entry->>'rule_id' AS problem_rule, \
        {detail} AS problem_entry FROM audit_log JOIN recent USING (correlation_id) \
        WHERE action_kind = 'control_loop.t0_evaluate' AND COALESCE(entry->>'rule_title', entry->>'rule_id', '') <> '' \
        ORDER BY correlation_id, seq DESC) \
        SELECT correlation_id, count(*), \
        to_char(min(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
        to_char(max(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
        max(action_kind), \
        COALESCE(max(NULLIF(COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', entry->>'resource_ref', entry->>'subject_ref', ''), '')), ''), \
        max(opened_kind), max(opened_actor), max(opened_entry), \
        max(state_kind), max(state_entry), max(problem_rule), max(problem_entry) \
        FROM audit_log JOIN recent USING (correlation_id) JOIN opened USING (correlation_id) \
        LEFT JOIN reached USING (correlation_id) LEFT JOIN problem USING (correlation_id) \
        GROUP BY correlation_id \
        ORDER BY max(last_seq) DESC", detail = entry_detail_sql());
    // The list is bounded; these are the numbers behind it.
    let span_total_sql = correlation_id.map(str::trim).filter(|s| !s.is_empty()).map_or_else(
        || String::from("NULL::bigint"),
        |cid| {
            let q = pg_quote_literal(cid);
            format!(
                "(SELECT count(*) FROM audit_log WHERE correlation_id = {q}) \
                 + (SELECT count(*) FROM process_event WHERE correlation_id = {q})"
            )
        },
    );
    let totals_sql = format!(
        "SELECT (SELECT count(*) FROM (\
         SELECT correlation_id FROM audit_log WHERE correlation_id <> '' \
         UNION SELECT correlation_id FROM process_event WHERE correlation_id <> '' AND {REAL_PROCESS_SQL}) t), \
         {span_total_sql}"
    );

    let hil_map_sql = "SELECT COALESCE(value->>'correlation_id', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->>'rule_id', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 80";

    let (proc_list_res, audit_list_res, head_integrity, hil_map_res, totals_res) = tokio::join!(
        db.query_single_readonly(&proc_list_sql),
        db.query_single_readonly(&audit_list_sql),
        check_head_integrity(db, 25),
        db.query_single_readonly(hil_map_sql),
        db.query_single_readonly(&totals_sql),
    );
    let totals_row = totals_res.ok().and_then(|t| t.rows.into_iter().next());
    let correlation_total = totals_row.as_deref().and_then(|r| cell_i64(r, 0));
    let (Ok(pl), Ok(al)) = (proc_list_res, audit_list_res) else {
        return db.not_measured("evidence", "/api/v1/evidence/trace", "postgres_unreachable");
    };

    let mut hil_target_by_corr: HashMap<String, (String, String, String)> = HashMap::new();
    if let Ok(hr) = hil_map_res {
        for r in &hr.rows {
            let cid = cell_str(r, 0);
            if cid.is_empty() {
                continue;
            }
            let raw_ref = cell_str(r, 1);
            hil_target_by_corr.entry(cid).or_insert_with(|| {
                (
                    short_resource_name(&raw_ref),
                    humanize_rule_id_ko(&cell_str(r, 2)),
                    raw_ref,
                )
            });
        }
    }

    let mut available_by_cid: HashMap<String, Value> = HashMap::new();

    for r in &pl.rows {
        let cid = cell_str(r, 0);
        if cid.is_empty() {
            continue;
        }
        let cnt = cell_i64(r, 1).unwrap_or(0);
        let started_at = cell_str(r, 2);
        let ended_at = cell_str(r, 3);
        let raw_target = cell_str(r, 4);
        let corr_ko = humanize_trace_corr_ko(&cid);
        let (target_ko, label) = if let Some((res_name, rule_ko, _)) = hil_target_by_corr.get(&cid)
        {
            let t_ko = if !res_name.is_empty() {
                humanize_target_ko(res_name)
            } else {
                corr_ko.clone()
            };
            let lbl = if !rule_ko.is_empty() && !res_name.is_empty() {
                format!("{rule_ko} · {t_ko} ({cnt}단계)")
            } else {
                format!("{t_ko} · 워크플로 ({cnt}단계)")
            };
            (t_ko, lbl)
        } else if !raw_target.is_empty() {
            let t_ko = humanize_target_ko(&short_resource_name(&raw_target));
            (t_ko.clone(), format!("{corr_ko} · {t_ko} ({cnt}단계)"))
        } else {
            (corr_ko.clone(), format!("{corr_ko} ({cnt}단계)"))
        };
        available_by_cid.insert(
            cid.clone(),
            json!({
                "correlation_id": cid,
                "span_count": cnt,
                "started_at": started_at,
                "ended_at": ended_at,
                "target_label_ko": target_ko,
                "label": label,
                "origin": "process_event"
            }),
        );
    }
    for r in &al.rows {
        let cid = cell_str(r, 0);
        if cid.is_empty() {
            continue;
        }
        let cnt = cell_i64(r, 1).unwrap_or(0);
        let started_at = cell_str(r, 2);
        let ended_at = cell_str(r, 3);
        let act_label = humanize_action_ko(&cell_str(r, 4));
        let raw_target = cell_str(r, 5);
        let short_target = short_resource_name(&raw_target);
        if let Some(existing) = available_by_cid.get_mut(&cid) {
            let prev_cnt = existing.get("span_count").and_then(Value::as_i64).unwrap_or(0);
            let total_cnt = prev_cnt + cnt;
            existing["span_count"] = json!(total_cnt);
            let prev_end = existing.get("ended_at").and_then(Value::as_str).unwrap_or("");
            if ended_at.as_str() > prev_end {
                existing["ended_at"] = json!(ended_at);
            }
            let prev_start = existing.get("started_at").and_then(Value::as_str).unwrap_or("");
            if !started_at.is_empty() && (prev_start.is_empty() || started_at.as_str() < prev_start) {
                existing["started_at"] = json!(started_at);
            }
            if let Some(lbl) = existing.get("label").and_then(Value::as_str).map(String::from) {
                if let Some((prefix, _)) = lbl.rsplit_once('(') {
                    existing["label"] = json!(format!("{}({total_cnt}단계)", prefix));
                }
            }
            continue;
        }
        let corr_ko = humanize_trace_corr_ko(&cid);
        let (target_ko, label) = if let Some((res_name, rule_ko, _)) = hil_target_by_corr.get(&cid)
        {
            let t_ko = if !res_name.is_empty() {
                humanize_target_ko(res_name)
            } else if !short_target.is_empty() {
                humanize_target_ko(&short_target)
            } else {
                String::new()
            };
            let lbl = if !t_ko.is_empty() && !rule_ko.is_empty() {
                format!("{rule_ko} · {t_ko} ({cnt}단계)")
            } else if !t_ko.is_empty() {
                format!("{act_label} · {t_ko} ({cnt}단계)")
            } else {
                format!("{act_label} · {corr_ko} ({cnt}단계)")
            };
            (t_ko, lbl)
        } else if !short_target.is_empty() {
            let t_ko = humanize_target_ko(&short_target);
            (t_ko.clone(), format!("{act_label} · {t_ko} ({cnt}단계)"))
        } else {
            (
                String::new(),
                format!("{act_label} · {corr_ko} ({cnt}단계)"),
            )
        };
        available_by_cid.insert(
            cid.clone(),
            json!({
                "correlation_id": cid,
                "span_count": cnt,
                "started_at": started_at,
                "ended_at": ended_at,
                "target_label_ko": if target_ko.is_empty() { Value::Null } else { json!(target_ko) },
                "label": label,
                "target_resource_ref": raw_target,
                "opened_kind": cell_str(r, 6),
                "opened_actor": cell_str(r, 7),
                "opened_entry": serde_json::from_str::<Value>(&cell_str(r, 8)).unwrap_or(Value::Null),
                "state_kind": cell_str(r, 9),
                "state_entry": serde_json::from_str::<Value>(&cell_str(r, 10)).unwrap_or(Value::Null),
                "problem_rule": cell_str(r, 11),
                "problem_entry": serde_json::from_str::<Value>(&cell_str(r, 12)).unwrap_or(Value::Null),
                "origin": "audit_log"
            }),
        );
    }

    let mut available: Vec<Value> = available_by_cid.into_values().collect();
    available.sort_by(|a, b| {
        let eb = b.get("ended_at").and_then(Value::as_str).unwrap_or("");
        let ea = a.get("ended_at").and_then(Value::as_str).unwrap_or("");
        eb.cmp(ea).then_with(|| {
            let cb = b.get("span_count").and_then(Value::as_i64).unwrap_or(0);
            let ca = a.get("span_count").and_then(Value::as_i64).unwrap_or(0);
            cb.cmp(&ca)
        })
    });
    available.truncate(TRACE_LIST_LIMIT);

    let selected_cid = correlation_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            available
                .first()
                .and_then(|v| v.get("correlation_id").and_then(Value::as_str))
                .map(String::from)
        });

    let mut spans: Vec<Value> = Vec::new();
    let mut trace_target_ref = String::new();
    let mut trace_resource_type = String::new();
    if let Some(ref cid) = selected_cid {
        if let Some((_, _, raw_ref)) = hil_target_by_corr.get(cid) {
            if !raw_ref.is_empty() {
                trace_target_ref = raw_ref.clone();
            }
        }
        let q_cid = pg_quote_literal(cid);
        let p_sql = format!(
            "SELECT seq, event_id, process_id, kind, COALESCE(step_id, ''), attempt, \
             to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             COALESCE(payload->>'reason', payload->>'step_kind', payload->>'workflow_ref', ''), \
             (EXTRACT(EPOCH FROM recorded_at) * 1000)::bigint, \
             COALESCE(payload->>'target_resource_ref', payload->>'resource_id', '') \
             FROM process_event WHERE correlation_id = {q_cid} ORDER BY seq DESC LIMIT {lim}"
        );
        let a_sql = format!(
            "SELECT seq, event_id::text, actor, action_kind, mode, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             COALESCE(entry->>'rule_id', entry->>'stage', ''), \
             COALESCE(entry->>'rca_cause', entry->>'reason', entry->>'t1_reason', ''), \
             (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
             COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', NULLIF(entry->>'resource_ref', ''), entry->>'subject_ref', ''), \
             COALESCE(entry->>'resource_type', ''), \
             {detail} \
             FROM audit_log WHERE correlation_id = {q_cid} ORDER BY seq DESC LIMIT {lim}",
            detail = entry_detail_sql()
        );
        let (p_res, a_res) = tokio::join!(
            db.query_single_readonly(&p_sql),
            db.query_single_readonly(&a_sql),
        );

        let mut merged: Vec<(i64, i64, Value)> = Vec::new();
        if let Ok(pr) = p_res {
            for r in &pr.rows {
                let seq = cell_i64(r, 0).unwrap_or(0);
                let kind = cell_str(r, 3);
                let step = cell_str(r, 4);
                let recorded_at = cell_str(r, 6);
                let detail = cell_str(r, 7);
                let epoch_ms = cell_i64(r, 8).unwrap_or(0);
                let epoch_s = epoch_ms / 1000;
                let p_target = cell_str(r, 9);
                if trace_target_ref.is_empty() && !p_target.is_empty() {
                    trace_target_ref = p_target;
                }
                let status = if kind.contains("completed") {
                    "완료"
                } else if kind.contains("waiting") {
                    "승인 대기"
                } else {
                    "진행됨"
                };
                let kind_ko = humanize_action_ko(&kind);
                let step_ko = humanize_step_id_ko(&step);
                let detail_ko = match detail.trim().to_ascii_lowercase().as_str() {
                    "architecture-review" => "아키텍처 검토",
                    "approval" => "승인 단계",
                    "completed" => "완료",
                    _ => detail.as_str(),
                };
                let stage = classify_trace_lifecycle_stage(&kind, &step);
                let tier = classify_decision_tier(&kind, "process_event");
                merged.push((
                    epoch_ms,
                    seq,
                    json!({
                        "source_table": "process_event",
                        "seq": seq,
                        "event_id": cell_str(r, 1),
                        "process_id": cell_str(r, 2),
                        "kind": kind,
                        "kind_ko": kind_ko,
                        "step_id": step,
                        "step_label_ko": step_ko,
                        "actor": "총괄 조정 (Odin)",
                        "agent_icon": "/agent-icons/odin.svg",
                        "mode_label_ko": "관찰 전용",
                        "lifecycle_stage": stage,
                        "decision_tier": tier,
                        "authority_boundary": if status == "승인 대기" { "담당자 승인 필요" } else { "읽기 전용 · 감시" },
                        "status": status,
                        "recorded_at": recorded_at,
                        "timestamp": recorded_at,
                        "epoch_ms": epoch_ms,
                        "epoch_s": epoch_s,
                        "summary": if detail_ko.is_empty() {
                            if step_ko.is_empty() {
                                format!("{kind_ko} 단계가 워크플로에 기록되었습니다.")
                            } else {
                                format!("{kind_ko} ({step_ko}) 단계가 워크플로에 기록되었습니다.")
                            }
                        } else {
                            format!("{kind_ko} · {detail_ko}")
                        }
                    }),
                ));
            }
        }
        if let Ok(ar) = a_res {
            for r in &ar.rows {
                let seq = cell_i64(r, 0).unwrap_or(0);
                let actor = cell_str(r, 2);
                let action_kind = cell_str(r, 3);
                let mode = cell_str(r, 4);
                let recorded_at = cell_str(r, 5);
                let stage = cell_str(r, 6);
                let reason = cell_str(r, 7);
                let epoch_ms = cell_i64(r, 8).unwrap_or(0);
                let epoch_s = epoch_ms / 1000;
                let a_target = cell_str(r, 9);
                let a_rtype = cell_str(r, 10);
                let entry = serde_json::from_str::<Value>(&cell_str(r, 11)).unwrap_or(Value::Null);
                if trace_target_ref.is_empty() && !a_target.is_empty() {
                    trace_target_ref = a_target.clone();
                }
                if trace_resource_type.is_empty() && !a_rtype.is_empty() {
                    trace_resource_type = a_rtype;
                }
                let (actor_label, actor_role, agent_icon) = human_actor_meta(&actor);
                let mode_ko = mode_label_ko(&mode);
                let kind_ko = audit_action_ko(&action_kind, &reason);
                let reason_ko = humanize_reason_ko(&reason);
                let stage_ko = if stage.is_empty() {
                    String::new()
                } else {
                    humanize_rule_id_ko(&stage)
                };
                let summary = if !reason_ko.is_empty() {
                    format!("{kind_ko}: {reason_ko}")
                } else if !stage_ko.is_empty() {
                    format!("{actor_label}에서 {stage_ko} 기준 '{kind_ko}' 단계를 기록했습니다.")
                } else {
                    format!("{actor_label}에서 '{kind_ko}' 작업을 기록했습니다.")
                };
                let lifecycle_stage = classify_trace_lifecycle_stage(&action_kind, &stage);
                let decision_tier = classify_decision_tier(&action_kind, "audit_log");
                merged.push((
                    epoch_ms,
                    seq,
                    json!({
                        "source_table": "audit_log",
                        "seq": seq,
                        "audit_seq": seq,
                        "event_id": cell_str(r, 1),
                        "kind": action_kind,
                        "kind_ko": kind_ko,
                        "step_id": stage,
                        "step_label_ko": stage_ko,
                        "actor": actor_role,
                        "actor_label": actor_label,
                        "raw_actor": actor,
                        "agent_icon": agent_icon,
                        "mode_label_ko": mode_ko,
                        "lifecycle_stage": lifecycle_stage,
                        "decision_tier": decision_tier,
                        "authority_boundary": if mode_ko == "관찰 전용" { "읽기 전용 · 감시" } else { "승인 경계 적용" },
                        "status": if action_kind.contains("abstain") {
                            "보류"
                        } else if action_kind.contains("timeout") || action_kind.contains("denied") {
                            "승인 차단"
                        } else if action_kind.contains("hil") {
                            "승인 요청"
                        } else {
                            "기록 완료"
                        },
                        "recorded_at": recorded_at,
                        "timestamp": recorded_at,
                        "epoch_ms": epoch_ms,
                        "epoch_s": epoch_s,
                        "target_resource_ref": a_target,
                        "entry": entry,
                        "summary": summary
                    }),
                ));
            }
        }

        merged.sort_by_key(|(ep, seq, _)| (*ep, *seq));
        spans = merged.into_iter().map(|(_, _, v)| v).collect();

        if spans.is_empty() {
            let act_payload = crate::repos::agents::fetch_activity(
                db,
                crate::repos::agents::ActivityScope {
                    correlation_id: Some(cid),
                    limit: Some(lim),
                    ..Default::default()
                },
            )
            .await;
            if let Some(items) = act_payload.get("items").and_then(Value::as_array) {
                let mut fallback_merged: Vec<(i64, i64, Value)> = Vec::new();
                for item in items {
                    let seq = item.get("seq").and_then(Value::as_i64).unwrap_or(0);
                    let actor = item.get("actor").and_then(Value::as_str).unwrap_or("");
                    let action_kind = item.get("action_kind").and_then(Value::as_str).unwrap_or("activity.observed");
                    let mode = item.get("mode").and_then(Value::as_str).unwrap_or("shadow");
                    let recorded_at = item
                        .get("created_at")
                        .or_else(|| item.get("timestamp"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let epoch_ms = item.get("created_at_ms").and_then(Value::as_i64).unwrap_or(0);
                    let epoch_s = epoch_ms / 1000;
                    let stage = item.get("stage").and_then(Value::as_str).unwrap_or("");
                    let target_ref = item
                        .get("target_resource_ref")
                        .or_else(|| item.get("target"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if trace_target_ref.is_empty() && !target_ref.is_empty() {
                        trace_target_ref = target_ref.to_string();
                    }
                    let (actor_label, actor_role, agent_icon) = human_actor_meta(actor);
                    let mode_ko = mode_label_ko(mode);
                    let kind_ko = humanize_action_ko(action_kind);
                    let step_ko = if stage.is_empty() {
                        String::new()
                    } else {
                        humanize_rule_id_ko(stage)
                    };
                    let summary = item
                        .get("summary")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| format!("{actor_label}에서 '{kind_ko}' 관측 단계를 기록했습니다."));
                    let lifecycle_stage = classify_trace_lifecycle_stage(action_kind, stage);
                    let decision_tier = classify_decision_tier(action_kind, "agent_activity");
                    let src_tbl = item.get("source").and_then(Value::as_str).unwrap_or("agent_activity");
                    fallback_merged.push((
                        epoch_ms,
                        seq,
                        json!({
                            "source_table": src_tbl,
                            "seq": seq,
                            "event_id": item.get("id").and_then(Value::as_str).unwrap_or(""),
                            "kind": action_kind,
                            "kind_ko": kind_ko,
                            "step_id": stage,
                            "step_label_ko": step_ko,
                            "actor": actor_role,
                            "actor_label": actor_label,
                            "raw_actor": actor,
                            "agent_icon": agent_icon,
                            "mode_label_ko": mode_ko,
                            "lifecycle_stage": lifecycle_stage,
                            "decision_tier": decision_tier,
                            "authority_boundary": "읽기 전용 · 감시",
                            "status": "기록 완료",
                            "recorded_at": recorded_at,
                            "timestamp": recorded_at,
                            "epoch_ms": epoch_ms,
                            "epoch_s": epoch_s,
                            "summary": summary
                        }),
                    ));
                }
                fallback_merged.sort_by_key(|(ep, seq, _)| (*ep, *seq));
                spans = fallback_merged.into_iter().map(|(_, _, v)| v).collect();
                if !spans.is_empty() && !available.iter().any(|x| x.get("correlation_id").and_then(Value::as_str) == Some(cid.as_str())) {
                    let started_at = spans.first().and_then(|s| s.get("recorded_at")).and_then(Value::as_str).unwrap_or("");
                    let ended_at = spans.last().and_then(|s| s.get("recorded_at")).and_then(Value::as_str).unwrap_or("");
                    let corr_ko = humanize_trace_corr_ko(cid);
                    let cnt = spans.len();
                    available.insert(
                        0,
                        json!({
                            "correlation_id": cid,
                            "span_count": cnt,
                            "started_at": started_at,
                            "ended_at": ended_at,
                            "target_label_ko": corr_ko,
                            "label": format!("{corr_ko} ({cnt}단계)"),
                            "origin": "agent_activity"
                        }),
                    );
                }
            }
        }
    }

    let target_short = short_resource_name(&trace_target_ref);
    let target_label_ko = if !target_short.is_empty() {
        humanize_target_ko(&target_short)
    } else if !trace_resource_type.is_empty() {
        humanize_target_ko(&trace_resource_type)
    } else if let Some(ref cid) = selected_cid {
        humanize_trace_corr_ko(cid)
    } else {
        String::from("대상 리소스 미지정")
    };
    let target_icon = target_icon_for(&trace_target_ref, &trace_resource_type);

    let (integrity_status, integrity_verified, integrity_alert, gaps_json, checked_window) =
        match head_integrity {
            Some((gaps, cw, _)) => {
                let verified = gaps == 0;
                (
                    if verified { "verified" } else { "tampered" },
                    verified,
                    !verified,
                    json!(gaps),
                    cw,
                )
            }
            None => ("not-measured", false, false, Value::Null, 0),
        };

    let lifecycle_summary = build_honest_lifecycle_summary(&spans, integrity_status);
    // Without a requested incident the newest one is shown, and its count comes from the list.
    let span_total = totals_row
        .as_deref()
        .and_then(|r| cell_i64(r, 1))
        .or_else(|| {
            available
                .iter()
                .find(|v| v.get("correlation_id").and_then(Value::as_str) == selected_cid.as_deref())
                .and_then(|v| v.get("span_count").and_then(Value::as_i64))
        })
        .map(|n| n.max(i64::try_from(spans.len()).unwrap_or(0)));

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "correlation_total": correlation_total,
        "span_total": span_total,
        "correlation_id": selected_cid,
        "target_resource_ref": trace_target_ref,
        "target_label_ko": target_label_ko,
        "target_icon": target_icon,
        "available_correlations": available,
        "span_count": spans.len(),
        "spans": spans,
        "lifecycle_summary": lifecycle_summary,
        "constitution_guards": {
            "correlation_is_not_causation": true,
            "read_only_replay_disabled": true,
            "independent_verification_required": true
        },
        "integrity": {
            "status": integrity_status,
            "current_link_gap_count": gaps_json,
            "checked_window": checked_window
        },
        "audit_integrity": {
            "status": integrity_status,
            "current_link_gap_count": gaps_json,
            "checked_window": checked_window
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": integrity_alert
    })
}

pub(crate) fn humanize_incident_text_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    let extract_res_suffix = |s: &str| -> String {
        if let Some(pos) = s.find("resource:") {
            let tail = s[pos + "resource:".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches(|c: char| c == '.' || c == ',' || c == ')' || c == ';');
            let short = short_resource_name(tail);
            if !short.is_empty() {
                return humanize_target_ko(&short);
            }
        }
        String::new()
    };
    let res_label = extract_res_suffix(trimmed);

    if low.starts_with("one actor gained privilege, removed logs") {
        return String::from("권한 획득 뒤 로그 삭제와 키 조회");
    }
    if low.contains("elevated container restart") || low.contains("container restart rate") {
        return if res_label.is_empty() {
            String::from("컨테이너 재시작 비율 급증 감지")
        } else {
            format!("{res_label} 컨테이너 재시작 비율 급증 감지")
        };
    }
    if low.contains("configuration baseline drift") || low.contains("baseline drift reconciled") {
        return if res_label.is_empty() {
            String::from("기준과 달라진 설정 감지 및 정합성 확인")
        } else {
            format!("{res_label} 기준과 달라진 설정 확인")
        };
    }
    if low.contains("connection pool")
        && (low.contains("exhaust") || low.contains("saturat") || low.contains("spike"))
    {
        return if res_label.is_empty() {
            String::from("데이터베이스 커넥션 풀 포화 감지")
        } else {
            format!("{res_label} 커넥션 풀 포화 감지")
        };
    }
    if low.contains("cpu")
        && (low.contains("high")
            || low.contains("saturat")
            || low.contains("spike")
            || low.contains("elevated"))
    {
        return if res_label.is_empty() {
            String::from("CPU 사용률 임계치 초과 감지")
        } else {
            format!("{res_label} CPU 사용률 임계치 초과")
        };
    }
    if low.contains("memory")
        && (low.contains("high")
            || low.contains("saturat")
            || low.contains("pressure")
            || low.contains("oom"))
    {
        return if res_label.is_empty() {
            String::from("메모리 사용률 급증 및 압박 감지")
        } else {
            format!("{res_label} 메모리 압박 감지")
        };
    }
    if low.contains("latency") || low.contains("timeout") || low.contains("503") {
        return if res_label.is_empty() {
            String::from("응답 지연 및 시간 초과 급증 감지")
        } else {
            format!("{res_label} 응답 지연 · 시간 초과 감지")
        };
    }
    if low.starts_with("resource:") {
        let short = short_resource_name(trimmed.trim_start_matches("resource:"));
        return format!("{} 운영 상태 이상 감지", humanize_target_ko(&short));
    }
    if !res_label.is_empty() && trimmed.contains("resource:") {
        let cleaned = trimmed
            .split("resource:")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(|c: char| c == ' ' || c == '-' || c == ':' || c == '(')
            .trim_end_matches(" on")
            .trim();
        if cleaned.is_empty() {
            return format!("{res_label} 운영 이상 감지");
        }
        return format!("{res_label}: {cleaned}");
    }
    trimmed.to_string()
}

pub(crate) fn csv_contains_exact_token(csv: &str, needle: &str) -> bool {
    let target = needle.trim();
    if target.is_empty() || csv.trim().is_empty() {
        return false;
    }
    csv.split(',').any(|seg| seg.trim() == target)
}

pub(crate) fn matches_rca_case_filter(
    case_id: &str,
    corr: &str,
    case_filter: Option<&str>,
    corr_filter: Option<&str>,
) -> bool {
    if let Some(cf) = case_filter.map(str::trim).filter(|s| !s.is_empty()) {
        if !case_id.eq_ignore_ascii_case(cf) && !corr.eq_ignore_ascii_case(cf) {
            return false;
        }
    }
    if let Some(rf) = corr_filter.map(str::trim).filter(|s| !s.is_empty()) {
        if !corr.eq_ignore_ascii_case(rf) {
            return false;
        }
    }
    true
}

pub(crate) fn filter_linked_hil_for_case(
    hil_items: &[Value],
    target_hint: &str,
    rule_id: &str,
) -> Vec<Value> {
    let hint_low = target_hint.to_ascii_lowercase();
    let rule_low = rule_id.trim().to_ascii_lowercase();
    hil_items
        .iter()
        .filter(|item| {
            let h_rule = item
                .get("rule_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let h_target = item
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let rule_match = !rule_low.is_empty() && h_rule == rule_low;
            let target_match = h_target.len() >= 4 && hint_low.contains(&h_target);
            rule_match || target_match
        })
        .take(3)
        .cloned()
        .collect()
}
