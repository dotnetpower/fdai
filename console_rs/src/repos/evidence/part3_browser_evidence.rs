// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_browser_evidence` split from `evidence`.

#[allow(unused_imports)]
use super::*;
use super::report_risks::{
    analyzer_findings_where, incidents_where, open_findings_where, pending_approvals_where,
    resources_where, DEFENDER_CVE_COUNT_SQL,
};
use crate::repos::overview::{CURRENT_INCIDENT_PREDICATE_SQL, INCIDENT_STATE_SQL};
use crate::repos::sample_records::REAL_PROCESS_SQL;

pub async fn fetch_rca(
    db: &DbHandle,
    correlation_id: Option<&str>,
    case_id: Option<&str>,
) -> Value {
    let mut inc_clauses: Vec<String> = Vec::new();
    if let Some(cid) = correlation_id.map(str::trim).filter(|s| !s.is_empty()) {
        inc_clauses.push(format!("correlation_id = {}", pg_quote_literal(cid)));
    }
    if let Some(id) = case_id.map(str::trim).filter(|s| !s.is_empty()) {
        let lit = pg_quote_literal(id);
        inc_clauses.push(format!(
            "(correlation_id = {lit} OR canonical_incident_id = {lit} OR canonical_incident_number = {lit})"
        ));
    }
    // An older version of an incident still says "open" after it was resolved, so only the current one counts.
    let inc_where = if inc_clauses.is_empty() {
        format!("WHERE {CURRENT_INCIDENT_PREDICATE_SQL}")
    } else {
        format!("WHERE valid_to_seq IS NULL AND {}", inc_clauses.join(" AND "))
    };
    let inc_sql = format!(
        "SELECT correlation_id, {INCIDENT_STATE_SQL}, projected_vertical, projected_severity, \
         COALESCE(canonical_incident_id, ''), COALESCE(canonical_incident_number, ''), \
         COALESCE(canonical_opened_at, ''), group_history_count, \
         COALESCE(history->0->'entry'->>'title', ''), \
         COALESCE(history->0->'entry'->>'summary', ''), \
         COALESCE(history->0->>'actor', 'Heimdall'), \
         COALESCE(NULLIF(history->0->'entry'->>'target_ref', ''), NULLIF(history->0->'entry'->>'resource_id', ''), \
         history->0->'entry'->>'resource_ref', ''), \
         COALESCE(history->-1->>'created_at', '') \
         FROM operator_incident_projection {inc_where} \
         ORDER BY last_seq DESC, correlation_id ASC LIMIT 15"
    );
    // A state transition belongs to an incident by its correlation id. One without it was unrelated only
    // when it happened in the hour before: an older record says nothing about the incident.
    let trans_sql = concat!("SELECT transition_id, subject_ref, subject_type, state_type, \
        from_state, to_state, lane, authority, \
        to_char(effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
        source_identity, completeness_basis_points, \
        COALESCE(array_to_string(correlation_refs, ','), ''), \
        COALESCE(array_to_string(evidence_refs, ','), ''), before.incidents \
        FROM operational_state_transition CROSS JOIN LATERAL ( \
          SELECT COALESCE(string_agg(DISTINCT p.correlation_id, ','), '') AS incidents \
          FROM operator_incident_projection p \
          WHERE CASE WHEN p.canonical_opened_at ~ '^\\d{4}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
            THEN (left(p.canonical_opened_at, 19) || 'Z')::timestamptz \
              BETWEEN effective_at AND effective_at + interval '1 hour' \
            ELSE false END AND ", fdai_http_runtime::real_incident_sql!(), ") before \
        WHERE before.incidents <> '' OR EXISTS (SELECT 1 FROM operator_incident_projection p \
          WHERE p.correlation_id = ANY(correlation_refs)) \
        ORDER BY effective_at DESC LIMIT 30");
    let hyp_sql = "SELECT seq, COALESCE(correlation_id, ''), \
        COALESCE(entry->>'rule_id', ''), COALESCE(entry->>'rca_cause', ''), \
        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
        COALESCE(actor, 'Mimir'), \
        COALESCE(mode, 'shadow'), \
        COALESCE(entry->>'target_resource_ref', entry->>'resource_ref', entry->>'resource_type', '') \
        FROM audit_log WHERE action_kind = 'rca.hypothesis' \
        ORDER BY seq DESC LIMIT 15";
    let hil_sql = "SELECT \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->'approval_context'->>'expires_at', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 20";
    let recent_audit_sql = "SELECT seq, COALESCE(correlation_id, ''), COALESCE(actor, ''), \
        COALESCE(action_kind, ''), COALESCE(mode, 'shadow'), \
        COALESCE(entry->>'rule_id', ''), \
        COALESCE(entry->>'target_resource_ref', entry->>'resource_id', ''), \
        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
        FROM audit_log ORDER BY seq DESC LIMIT 30";
    let snap_link_sql = concat!("SELECT \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_resource WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), "), 0), COALESCE((SELECT resource_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0))");

    let (inc_res, trans_res, hyp_res, hil_res, audit_res, snap_res, latest_change) = tokio::join!(
        db.query_single_readonly(&inc_sql),
        db.query_single_readonly(trans_sql),
        db.query_single_readonly(hyp_sql),
        db.query_single_readonly(hil_sql),
        db.query_single_readonly(recent_audit_sql),
        db.query_single_readonly(snap_link_sql),
        db.query_single_readonly(crate::repos::recorded_changes::LATEST_AT_SQL),
    );
    let latest_change_at = latest_change.ok().and_then(|r| r.rows.first().map(|row| cell_str(row, 0)));
    let (Ok(ir), Ok(tr)) = (inc_res, trans_res) else {
        return db.not_measured("evidence", "/api/v1/evidence/rca", "postgres_unreachable");
    };

    let incident_ids: Vec<String> = ir.rows.iter().map(|r| cell_str(r, 0)).collect();
    let (changes, planned_work) = tokio::join!(
        super::incident_changes::changes_before(db, &incident_ids),
        super::incident_work::PlannedWork::load(db),
    );

    let (snap_res_cnt, snap_link_cnt) = snap_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|r| (cell_i64(&r, 0).unwrap_or(0), cell_i64(&r, 1).unwrap_or(0)))
        .unwrap_or((0, 0));

    let hil_items: Vec<Value> = hil_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rid = cell_str(r, 0);
                    let act = cell_str(r, 1);
                    let sev = cell_str(r, 2);
                    let tref = cell_str(r, 3);
                    let exp = cell_str(r, 4);
                    json!({
                        "rule_id": rid,
                        "rule_label_ko": if rid.is_empty() { String::from("운영 거버넌스 정책") } else { humanize_rule_id_ko(&rid) },
                        "action_label_ko": if act.is_empty() { String::from("권장 조치 실행") } else { humanize_remediation_action_ko(&act) },
                        "severity_ko": humanize_severity_ko(&sev),
                        "target": short_resource_name(&tref),
                        "expires_at": exp
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_audits: Vec<(i64, String, String, String, String, String, String, String)> =
        audit_res
            .ok()
            .map(|qr| {
                qr.rows
                    .iter()
                    .map(|r| {
                        (
                            cell_i64(r, 0).unwrap_or(0),
                            cell_str(r, 1),
                            cell_str(r, 2),
                            cell_str(r, 3),
                            cell_str(r, 4),
                            cell_str(r, 5),
                            cell_str(r, 6),
                            cell_str(r, 7),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

    let transitions: Vec<Value> = tr
        .rows
        .iter()
        .map(|r| {
            let subj = cell_str(r, 1);
            json!({
                "transition_id": cell_str(r, 0),
                "subject_ref": subj,
                "subject_short": short_resource_name(&subj),
                "subject_type": cell_str(r, 2),
                "state_type": cell_str(r, 3),
                "from_state": cell_str(r, 4),
                "to_state": cell_str(r, 5),
                "lane": cell_str(r, 6),
                "authority": cell_str(r, 7),
                "effective_at": cell_str(r, 8),
                "source_identity": cell_str(r, 9),
                "completeness_bps": cell_i64(r, 10).unwrap_or(0),
                "correlation_refs": cell_str(r, 11),
                "evidence_refs": cell_str(r, 12),
                "incidents_after": cell_str(r, 13)
            })
        })
        .collect();

    // A change of the resource that has the problem belongs to the picture. It is no unrelated event.
    let is_about = |t: &Value, target: &str| {
        !target.is_empty() && t.get("subject_ref").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case(target))
    };
    let excluded_for = |corr: &str, target: &str| -> Vec<Value> {
        let names = |t: &Value, key: &str| {
            t.get(key).and_then(Value::as_str).is_some_and(|c| csv_contains_exact_token(c, corr))
        };
        transitions
            .iter()
            .filter(|t| names(t, "incidents_after") && !names(t, "correlation_refs") && !is_about(t, target))
            .take(5)
            .cloned()
            .collect()
    };

    let hypotheses: Vec<Value> = hyp_res
        .map(|hr| {
            hr.rows
                .iter()
                .map(|r| {
                    let raw_actor = cell_str(r, 5);
                    let (actor_lbl, actor_role, _) = human_actor_meta(&raw_actor);
                    let rid = cell_str(r, 2);
                    let tref = cell_str(r, 7);
                    json!({
                        "seq": cell_i64(r, 0).unwrap_or(0),
                        "correlation_id": cell_str(r, 1),
                        "rule_id": rid,
                        "rule_label_ko": if rid.is_empty() { String::new() } else { humanize_rule_id_ko(&rid) },
                        "rca_cause": cell_str(r, 3),
                        "created_at": cell_str(r, 4),
                        "actor": actor_lbl,
                        "actor_role": actor_role,
                        "mode": mode_label_ko(&cell_str(r, 6)),
                        "target_ref": tref,
                        "target_short": short_resource_name(&tref),
                        "target_icon": target_icon_for(&tref, &rid)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut seen_corrs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut cases: Vec<Value> = Vec::new();
    for r in &ir.rows {
        let corr = cell_str(r, 0);
        seen_corrs.insert(corr.clone());
        let state = cell_str(r, 1);
        let vertical = cell_str(r, 2);
        let severity = cell_str(r, 3);
        let inc_id = cell_str(r, 4);
        let inc_num = cell_str(r, 5);
        let opened_at = cell_str(r, 6);
        let history_count = cell_i64(r, 7).unwrap_or(0);
        let title = cell_str(r, 8);
        let summary = cell_str(r, 9);
        let actor = cell_str(r, 10);
        let target_ref = cell_str(r, 11);
        let target_short = short_resource_name(&target_ref);

        let matched_transitions: Vec<Value> = transitions
            .iter()
            .filter(|t| {
                t.get("correlation_refs")
                    .and_then(Value::as_str)
                    .is_some_and(|c| csv_contains_exact_token(c, &corr))
            })
            .cloned()
            .collect();

        let matched_hypotheses: Vec<Value> = hypotheses
            .iter()
            .filter(|h| {
                h.get("correlation_id")
                    .and_then(Value::as_str)
                    .is_some_and(|c| !c.is_empty() && c == corr)
            })
            .cloned()
            .collect();

        let matched_audits: Vec<Value> = recent_audits
            .iter()
            .filter(|(_, c, _, _, _, _, _, _)| !c.is_empty() && *c == corr)
            .take(8)
            .map(|(seq, _, act, ak, md, rid, tref, ts)| {
                let (al, ar, _) = human_actor_meta(act);
                json!({
                    "seq": seq,
                    "actor": al,
                    "actor_role": ar,
                    "action_kind": ak,
                    "action_label_ko": humanize_action_ko(ak),
                    "mode": mode_label_ko(md),
                    "rule_id": rid,
                    "target": short_resource_name(tref),
                    "timestamp": ts
                })
            })
            .collect();

        let candidates = changes.get(&corr).map(Vec::as_slice).unwrap_or_default();

        // Honest grounded verdict: requires direct correlated transition or RCA hypothesis (never resolved alone).
        let has_direct_evidence = !matched_transitions.is_empty() || !matched_hypotheses.is_empty();
        let status_code = if has_direct_evidence {
            "grounded"
        } else {
            "abstained"
        };

        let case_id_str = if inc_num.is_empty() {
            corr.clone()
        } else {
            inc_num.clone()
        };
        let raw_title = if title.is_empty() {
            format!("{case_id_str} 운영 사건 분석")
        } else {
            title.clone()
        };
        let title_ko = {
            let h = humanize_incident_text_ko(&raw_title);
            if h.is_empty() {
                format!("{case_id_str} 운영 사건 분석")
            } else {
                h
            }
        };
        let summary_ko = {
            let h = humanize_incident_text_ko(&summary);
            if h.is_empty() {
                format!("{title_ko}에 대한 시간 선행성 및 토폴로지 근거를 대조 중입니다.")
            } else {
                h
            }
        };
        let severity_label_ko = humanize_severity_ko(&severity);
        let state_label_ko = match state.trim().to_ascii_lowercase().as_str() {
            "open" | "active" | "in_progress" => "대응 중",
            "resolved" | "closed" => {
                if has_direct_evidence {
                    "해결됨"
                } else {
                    "해결됨 (원인 미확정)"
                }
            }
            "mitigated" => "완화됨",
            "abstained" => "근거 보류",
            "investigating" => "조사 중",
            _ => "관측 중",
        };
        let target_hint = format!("{raw_title} {summary}");
        let t_icon = target_icon_for(&target_ref, "");

        let excluded_transitions = excluded_for(&corr, &target_ref);

        let causal_gates = vec![
            json!({
                "key": "temporal",
                "label": "시간 선행성 (Δt)",
                "status": if matched_transitions.is_empty() && candidates.is_empty() { "not-measured" } else { "met" },
                "detail": if !matched_transitions.is_empty() {
                    format!("직접 연관 상태 전이 {}건 시간 선행 확인", matched_transitions.len())
                } else if !candidates.is_empty() {
                    format!("사건 전 1시간 안에 같은 리소스의 변경 {}건", candidates.len())
                } else {
                    String::from("사건 발생 전후 직접 연결 전이 미확인")
                }
            }),
            json!({
                "key": "topology",
                "label": "온톨로지 의존 경로",
                "status": if has_direct_evidence { "met" } else { "not-measured" },
                "detail": if snap_link_cnt > 0 {
                    format!("활성 스냅샷 기준 연결 관계 {}건 대조 대상", fmt_ko_num(snap_link_cnt))
                } else {
                    String::from("의존성 링크 스냅샷 미수집")
                }
            }),
            json!({
                "key": "evidence",
                "label": "독립 관측 근거",
                "status": if has_direct_evidence { "met" } else { "unmet" },
                "detail": format!(
                    "연관 전이 {}건 · RCA 가설 {}건 · 감사 기록 {}건",
                    matched_transitions.len(),
                    matched_hypotheses.len(),
                    matched_audits.len()
                )
            }),
            json!({
                "key": "exclusion",
                "label": "비인과 이벤트 배제",
                "status": if excluded_transitions.is_empty() { "not-measured" } else { "met" },
                "detail": format!("Excluded {} unrelated concurrent state transition(s)", excluded_transitions.len()),
                "detail_ko": format!("동시 관측 무관 전이 {}건 원인에서 분리", excluded_transitions.len())
            }),
        ];

        let mut timeline_events: Vec<Value> = Vec::new();
        timeline_events.push(json!({
            "offset": "T0 (감지)",
            "kind": "incident",
            "title": title_ko,
            "source": human_actor_meta(&actor).1,
            "timestamp": opened_at,
            "is_causal": true
        }));
        for mt in matched_transitions.iter().take(4) {
            timeline_events.push(json!({
                "offset": "연관 전이",
                "kind": "transition",
                "title": format!(
                    "{} ({} → {})",
                    mt.get("subject_short").and_then(Value::as_str).unwrap_or("관측 대상"),
                    mt.get("from_state").and_then(Value::as_str).unwrap_or("-"),
                    mt.get("to_state").and_then(Value::as_str).unwrap_or("-")
                ),
                "source": mt.get("source_identity").and_then(Value::as_str).unwrap_or("operational_state_transition"),
                "timestamp": mt.get("effective_at").and_then(Value::as_str).unwrap_or(""),
                "is_causal": true
            }));
        }
        let own = transitions.iter().filter(|t| {
            is_about(t, &target_ref)
                && !matched_transitions.contains(t)
                && t.get("incidents_after").and_then(Value::as_str).is_some_and(|c| csv_contains_exact_token(c, &corr))
        });
        for change in own.take(4) {
            let word = |key: &str| change.get(key).and_then(Value::as_str).unwrap_or("-");
            timeline_events.push(json!({
                "offset": "같은 리소스의 상태 변화",
                "kind": "transition",
                "title": format!("{} ({} → {})", word("subject_short"), word("from_state"), word("to_state")),
                "source": word("source_identity"),
                "timestamp": word("effective_at"),
                "is_causal": false
            }));
        }
        timeline_events.extend(candidates.iter().map(|change| change.timeline_event()));
        for ma in matched_audits.iter().take(4) {
            timeline_events.push(json!({
                "offset": format!("#{}", ma.get("seq").and_then(Value::as_i64).unwrap_or(0)),
                "kind": "audit",
                "title": ma.get("action_label_ko").and_then(Value::as_str).unwrap_or("운영 이벤트"),
                "source": ma.get("actor_role").and_then(Value::as_str).unwrap_or("Saga"),
                "timestamp": ma.get("timestamp").and_then(Value::as_str).unwrap_or(""),
                "is_causal": true
            }));
        }

        let mut competing_hypotheses: Vec<Value> = Vec::new();
        if let Some(mh) = matched_hypotheses.first() {
            competing_hypotheses.push(json!({
                "verdict": "adopted",
                "verdict_label": "근거 확인",
                "title": mh.get("rule_label_ko").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(&title_ko),
                "supporting": mh.get("rca_cause").and_then(Value::as_str).unwrap_or(&summary_ko),
                "missing_or_refuting": "독립 관측 및 운영 이력 대조 완료"
            }));
        } else if let Some(change) = candidates.first() {
            competing_hypotheses.push(change.candidate(&title_ko));
        } else {
            competing_hypotheses.push(json!({
                "verdict": "abstained",
                "verdict_label": "근거 부족 보류",
                "title": format!("{title_ko} — 직접 추정 원인"),
                "supporting": format!("인시던트 투영 이력 {history_count}건 관측 ({})", human_actor_meta(&actor).0),
                "missing_or_refuting": "사건 correlation_id와 직접 연결된 상태 전이·배포 변경 이력 미수집 (0 대체·추측 확정 금지)"
            }));
        }
        for ex in excluded_transitions.iter().take(2) {
            competing_hypotheses.push(json!({
                "verdict": "refuted",
                "verdict_label": "반증 기각 (비인과)",
                "title": format!(
                    "{} 상태 변경 ({} → {})",
                    ex.get("subject_short").and_then(Value::as_str).unwrap_or("관측 대상"),
                    ex.get("from_state").and_then(Value::as_str).unwrap_or("-"),
                    ex.get("to_state").and_then(Value::as_str).unwrap_or("-")
                ),
                "observed_at": ex.get("effective_at").and_then(Value::as_str).unwrap_or(""),
                "subject_short": ex.get("subject_short").and_then(Value::as_str).unwrap_or(""),
                "supporting": format!("시각 {} 관측", ex.get("effective_at").and_then(Value::as_str).unwrap_or("-")),
                "missing_or_refuting": "사건 correlation_id 및 온톨로지 의존 경로 불일치로 원인에서 배제"
            }));
        }

        let mut evidence_citations: Vec<Value> = Vec::new();
        for ma in matched_audits.iter().take(3) {
            evidence_citations.push(json!({
                "source_tag": format!("감사 #{}", ma.get("seq").and_then(Value::as_i64).unwrap_or(0)),
                "title": ma.get("action_label_ko").and_then(Value::as_str).unwrap_or("운영 이벤트"),
                "summary": format!("{} · {}", ma.get("actor_role").and_then(Value::as_str).unwrap_or("-"), ma.get("mode").and_then(Value::as_str).unwrap_or("-")),
                "timestamp": ma.get("timestamp").and_then(Value::as_str).unwrap_or(""),
                "tab": "audit",
                "audit_seq": ma.get("seq").and_then(Value::as_i64)
            }));
        }
        evidence_citations.extend(candidates.iter().take(2).map(|change| change.citation()));
        for mt in matched_transitions.iter().take(2) {
            evidence_citations.push(json!({
                "source_tag": "상태 전이",
                "title": format!(
                    "{} ({} → {})",
                    mt.get("subject_short").and_then(Value::as_str).unwrap_or("대상"),
                    mt.get("from_state").and_then(Value::as_str).unwrap_or("-"),
                    mt.get("to_state").and_then(Value::as_str).unwrap_or("-")
                ),
                "summary": mt.get("source_identity").and_then(Value::as_str).unwrap_or("operational_state_transition"),
                "timestamp": mt.get("effective_at").and_then(Value::as_str).unwrap_or(""),
                "tab": "trace"
            }));
        }

        cases.push(json!({
            "case_id": case_id_str,
            "case_kind": "incident",
            "canonical_incident_id": inc_id,
            "canonical_incident_number": inc_num,
            "correlation_id": corr,
            "projected_state": state,
            "state_label_ko": state_label_ko,
            "projected_vertical": vertical,
            "projected_severity": severity,
            "severity_label_ko": severity_label_ko,
            "opened_at": opened_at,
            "history_count": history_count,
            "actor": actor,
            "target_ref": target_ref,
            "target_short": target_short,
            "state_at": cell_str(r, 12),
            "target_icon": t_icon,
            "title": raw_title,
            "title_ko": title_ko,
            "summary": summary,
            "summary_ko": summary_ko,
            "status": status_code,
            "correlation_is_not_causation": true,
            "matched_transitions": matched_transitions,
            "matched_hypotheses": matched_hypotheses,
            "excluded_transitions": excluded_transitions,
            "planned_work": planned_work.at(&target_ref, &opened_at),
            "changes_before": candidates.iter().map(|change| change.facts()).collect::<Vec<_>>(),
            "timeline_transitions": transitions.iter().take(6).cloned().collect::<Vec<_>>(),
            "causal_gates": causal_gates,
            "timeline_events": timeline_events,
            "competing_hypotheses": competing_hypotheses,
            "evidence_citations": evidence_citations,
            "blast_radius": {
                "target_label": if target_short.is_empty() { humanize_target_ko(&title_ko) } else { target_short.clone() },
                "target_icon": t_icon,
                "snapshot_resources": snap_res_cnt,
                "snapshot_links": snap_link_cnt,
                "direct_affected_count": if has_direct_evidence { Value::from(matched_transitions.len().max(1)) } else { Value::Null },
                "scope_note": if has_direct_evidence {
                    String::from("연결된 상태 전이 및 온톨로지 기준 영향 범위 확인")
                } else {
                    String::from("직접 인과 경로 미확정으로 영향 범위 추측 보류 (미측정)")
                }
            },
            "linked_hil": filter_linked_hil_for_case(&hil_items, &target_hint, "")
        }));
    }

    // Surface recorded audit_log rca.hypothesis entries as selectable hypothesis cases (including ?case_id=HYP-<seq> deep links).
    {
        let case_filter = case_id.map(str::trim).filter(|s| !s.is_empty());
        let corr_filter = correlation_id.map(str::trim).filter(|s| !s.is_empty());
        let mut hyp_counts: HashMap<(String, String), usize> = HashMap::new();
        for h in &hypotheses {
            let k = (
                h.get("rule_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                h.get("target_short")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            );
            *hyp_counts.entry(k).or_insert(0) += 1;
        }
        let mut seen_hyp_keys: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();
        for h in hypotheses.iter().take(15) {
            let h_corr = h
                .get("correlation_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let h_seq = h.get("seq").and_then(Value::as_i64).unwrap_or(0);
            let h_rule = h
                .get("rule_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let h_target = h
                .get("target_short")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let cid = format!("HYP-{h_seq}");
            if !matches_rca_case_filter(&cid, &h_corr, case_filter, corr_filter) {
                continue;
            }
            if !h_corr.is_empty() && seen_corrs.contains(&h_corr) {
                continue;
            }
            if corr_filter.is_none()
                && case_filter.is_none()
                && !seen_hyp_keys.insert((h_rule.clone(), h_target.clone()))
            {
                continue;
            }
            let repeat_count = hyp_counts
                .get(&(h_rule.clone(), h_target.clone()))
                .copied()
                .unwrap_or(1);
            let rule_ko = h
                .get("rule_label_ko")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    if h_rule.is_empty() {
                        String::from("정책 위반 추정 원인")
                    } else {
                        humanize_rule_id_ko(&h_rule)
                    }
                });
            let cause_raw = h.get("rca_cause").and_then(Value::as_str).unwrap_or("");
            let cause_ko = humanize_reason_ko(cause_raw);
            let created_at = h.get("created_at").and_then(Value::as_str).unwrap_or("");
            let h_icon = h
                .get("target_icon")
                .and_then(Value::as_str)
                .unwrap_or("/azure-icons/resource-graph.svg");
            let hyp_matched_trans: Vec<Value> = transitions
                .iter()
                .filter(|t| {
                    t.get("correlation_refs")
                        .and_then(Value::as_str)
                        .is_some_and(|c| csv_contains_exact_token(c, &h_corr))
                })
                .cloned()
                .collect();
            let has_hyp_trans = !hyp_matched_trans.is_empty();
            let hyp_excluded = excluded_for(&h_corr, &h_target);
            let hyp_excluded_count = hyp_excluded.len();
            let direct_affected_val = if h_target.is_empty() {
                Value::Null
            } else {
                Value::from(1)
            };
            cases.push(json!({
                "case_id": cid,
                "case_kind": "hypothesis",
                "repeat_count": repeat_count,
                "canonical_incident_id": "",
                "canonical_incident_number": "",
                "correlation_id": h_corr,
                "projected_state": "observed",
                "state_label_ko": "정책 가설 기록",
                "projected_vertical": "change_safety",
                "projected_severity": "medium",
                "severity_label_ko": "보통",
                "opened_at": created_at,
                "history_count": repeat_count,
                "actor": h.get("actor").and_then(Value::as_str).unwrap_or("Mimir"),
                "target_icon": h_icon,
                "title": format!("{rule_ko} 위반 추정 원인"),
                "title_ko": format!("{rule_ko} 위반 추정 원인"),
                "summary": cause_raw,
                "summary_ko": if cause_ko.is_empty() { cause_raw.to_string() } else { cause_ko },
                "status": "grounded",
                "correlation_is_not_causation": true,
                "matched_transitions": hyp_matched_trans,
                "matched_hypotheses": [h.clone()],
                "excluded_transitions": hyp_excluded,
                "timeline_transitions": [],
                "causal_gates": [
                    {
                        "key": "temporal",
                        "label": "시간 선행성 (Δt)",
                        "status": if has_hyp_trans { "met" } else { "not-measured" },
                        "detail": if has_hyp_trans {
                            format!("선행 상태 전이 연동 확인 (감사 #{h_seq})")
                        } else {
                            format!("단일 정책 평가 기록(#{h_seq}) · 선행 전이 Δt 미측정")
                        }
                    },
                    {
                        "key": "topology",
                        "label": "온톨로지 의존 경로",
                        "status": if !h_target.is_empty() { "met" } else { "not-measured" },
                        "detail": if !h_target.is_empty() {
                            format!("규칙 {h_rule} · 대상 {h_target} 매칭")
                        } else {
                            format!("규칙 {h_rule} 유형 매칭 · 개별 인스턴스 경로 미측정")
                        }
                    },
                    { "key": "evidence", "label": "Independent observation evidence", "label_ko": "독립 관측 근거", "status": "met", "detail": format!("audit_log #{h_seq} (rca.hypothesis) immutable seal · {repeat_count} repeat(s)"), "detail_ko": format!("audit_log #{h_seq} (rca.hypothesis) 불변 봉인 · 반복 {repeat_count}건") },
                    { "key": "exclusion", "label": "Non-causal exclusion", "label_ko": "비인과 이벤트 배제", "status": if hyp_excluded_count == 0 { "not-measured" } else { "met" }, "detail": format!("Excluded {hyp_excluded_count} unrelated concurrent transition(s)"), "detail_ko": format!("무관한 동시 상태 전이 {hyp_excluded_count}건 분리") }
                ],
                "timeline_events": [
                    { "offset": format!("#{h_seq}"), "kind": "hypothesis", "title": format!("{rule_ko} 위반 식별"), "source": h.get("actor_role").and_then(Value::as_str).unwrap_or("규칙 관리 (Mimir)"), "timestamp": created_at, "is_causal": true }
                ],
                "competing_hypotheses": [
                    { "verdict": "adopted", "verdict_label": "정책 근거 확인", "title": rule_ko, "supporting": cause_raw, "missing_or_refuting": "OPA Rego 정해진 규칙 평가로 검증됨 (관찰 전용)" }
                ],
                "evidence_citations": [
                    { "source_tag": format!("감사 #{h_seq}"), "title": format!("{rule_ko} (rca.hypothesis)"), "summary": cause_raw, "timestamp": created_at, "tab": "audit", "audit_seq": h_seq }
                ],
                "blast_radius": {
                    "target_label": if h_target.is_empty() { rule_ko.clone() } else { humanize_target_ko(&h_target) },
                    "target_icon": h_icon,
                    "snapshot_resources": snap_res_cnt,
                    "snapshot_links": snap_link_cnt,
                    "direct_affected_count": direct_affected_val,
                    "scope_note": if h_target.is_empty() {
                        "정책 규칙 유형 매칭 · 개별 영향 인스턴스 수 미측정"
                    } else {
                        "정책 위반 규칙 매칭 대상 (관찰 전용 · 자동 변경 없음)"
                    }
                },
                "linked_hil": filter_linked_hil_for_case(&hil_items, &h_target, &h_rule)
            }));
        }
    }

    let grounded_count = cases
        .iter()
        .filter(|c| c.get("status").and_then(Value::as_str) == Some("grounded"))
        .count();
    let abstained_count = cases.len().saturating_sub(grounded_count);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "correlation_is_not_causation": true,
        "abstained_supported": true,
        "summary": {
            "case_count": cases.len(),
            "grounded_count": grounded_count,
            "abstained_count": abstained_count,
            "transition_count": transitions.len(),
            "latest_change_at": latest_change_at,
            "hypothesis_count": hypotheses.len()
        },
        "cases": cases,
        "transitions": transitions,
        "recent_hypotheses": hypotheses
    })
}

pub async fn fetch_browser_evidence(db: &DbHandle) -> Value {
    fetch_browser_evidence_filtered(db, None, None, None, Some(50)).await
}

pub async fn fetch_browser_evidence_filtered(
    db: &DbHandle,
    retention: Option<&str>,
    finding: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 25, 100);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ret) = retention
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        match ret.to_ascii_lowercase().as_str() {
            "held" => clauses.push(String::from("legal_hold = TRUE")),
            "retained" => clauses.push(String::from("legal_hold = FALSE AND expires_at > NOW()")),
            "expiring" => clauses.push(String::from(
                "legal_hold = FALSE AND expires_at > NOW() AND expires_at <= NOW() + CAST('7 days' AS interval)",
            )),
            "expired_pending_purge" => {
                clauses.push(String::from("legal_hold = FALSE AND expires_at <= NOW()"));
            }
            _ => {}
        }
    }
    if let Some(f) = finding
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        match f.to_ascii_lowercase().as_str() {
            "present" => clauses.push(String::from(
                "jsonb_array_length(prompt_injection_findings) > 0",
            )),
            "clear" => clauses.push(String::from(
                "jsonb_array_length(prompt_injection_findings) = 0",
            )),
            _ => {}
        }
    }
    if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(artifact_id ILIKE {pat} ESCAPE '\\' OR canonical_source_url ILIKE {pat} ESCAPE '\\' \
             OR canonical_final_url ILIKE {pat} ESCAPE '\\' OR policy_id ILIKE {pat} ESCAPE '\\')"
        ));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT artifact_id, canonical_source_url, canonical_final_url, policy_id, policy_version, \
         content_digest, COALESCE(screenshot_hash, ''), COALESCE(text_hash, ''), COALESCE(snapshot_hash, ''), \
         COALESCE(chain_of_custody_audit_ref, ''), legal_hold, COALESCE(legal_hold_ref, ''), \
         jsonb_array_length(prompt_injection_findings), browser_version, \
         to_char(captured_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         jsonb_array_length(selectors), jsonb_array_length(redaction_manifest) \
         FROM browser_evidence_artifact {where_sql} ORDER BY captured_at DESC LIMIT {lim}"
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/browser-evidence",
            "postgres_unreachable",
        );
    };

    let mut injection_blocked = 0_usize;
    let mut legal_hold_count = 0_usize;
    let items: Vec<Value> = res
        .rows
        .iter()
        .map(|r| {
            let inj = cell_i64(r, 12).unwrap_or(0);
            let held = cell_str(r, 10) == "t" || cell_str(r, 10).eq_ignore_ascii_case("true");
            if inj > 0 {
                injection_blocked = injection_blocked.saturating_add(1);
            }
            if held {
                legal_hold_count = legal_hold_count.saturating_add(1);
            }
            json!({
                "artifact_id": cell_str(r, 0),
                "canonical_source_url": cell_str(r, 1),
                "canonical_final_url": cell_str(r, 2),
                "policy_id": cell_str(r, 3),
                "policy_version": cell_i64(r, 4).unwrap_or(1),
                "content_digest": cell_str(r, 5),
                "screenshot_hash": cell_str(r, 6),
                "text_hash": cell_str(r, 7),
                "snapshot_hash": cell_str(r, 8),
                "chain_of_custody_audit_ref": cell_str(r, 9),
                "legal_hold": held,
                "legal_hold_ref": cell_str(r, 11),
                "injection_count": inj,
                "browser_version": cell_str(r, 13),
                "captured_at": cell_str(r, 14),
                "expires_at": cell_str(r, 15),
                "selector_count": cell_i64(r, 16).unwrap_or(0),
                "redaction_count": cell_i64(r, 17).unwrap_or(0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": items.len(),
        "summary": {
            "total": items.len(),
            "injection_blocked": injection_blocked,
            "legal_hold": legal_hold_count,
            "withheld": Value::Null
        },
        "items": items
    })
}

pub async fn fetch_conversations(
    db: &DbHandle,
    viewer: &crate::access_gate::PrivateDataViewer,
    search: Option<&str>,
    channel: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 25, 100);
    let search_q = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let mut where_sql = format!("WHERE {}", viewer.owner_condition("principal_id"));
    if let Some(ch) = channel
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        where_sql.push_str(&format!(" AND channel_kind = {}", pg_quote_literal(ch)));
    }
    let fetch_lim = if search_q.is_some() {
        lim.saturating_mul(4).clamp(100, 200)
    } else {
        lim
    };
    let sql = format!(
        "SELECT delivery_id, conversation_id, channel_kind, state, attempt_count, \
         response_digest, COALESCE(response->>'summary', ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(last_error_code, '') \
         FROM conversation_outbound_delivery {where_sql} ORDER BY created_at DESC LIMIT {fetch_lim}"
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/conversations",
            "postgres_unreachable",
        );
    };

    let items: Vec<Value> = res
        .rows
        .iter()
        .filter_map(|r| {
            let delivery_id = cell_str(r, 0);
            let conv_id = cell_str(r, 1);
            let channel_kind = cell_str(r, 2);
            let state = cell_str(r, 3);
            let attempts = cell_i64(r, 4).unwrap_or(1);
            let digest = cell_str(r, 5);
            let raw_summary = cell_str(r, 6);
            let created_at = cell_str(r, 7);
            let err_code = cell_str(r, 8);
            let channel_label = match channel_kind.to_ascii_lowercase().as_str() {
                "web" => "웹 콘솔",
                "teams" => "Microsoft Teams",
                "slack" => "Slack",
                "telegram" => "Telegram",
                _ => "채널",
            };
            let status_ko = match state.to_ascii_lowercase().as_str() {
                "delivered" => "전달 완료",
                "pending" | "queued" | "sending" => "전달 대기",
                "failed" | "abandoned" => "전달 실패",
                "ambiguous" => "전달 여부 불명",
                _ => "기록됨",
            };
            let summary_display = if raw_summary.is_empty() {
                String::from("저장된 내용 요약이 없습니다.")
            } else {
                raw_summary.clone()
            };
            if let Some(ref q_low) = search_q {
                let haystack = format!(
                    "{delivery_id} {conv_id} {channel_kind} {channel_label} {state} {status_ko} {raw_summary} {summary_display} {err_code}"
                )
                .to_lowercase();
                if !haystack.contains(q_low.as_str()) {
                    return None;
                }
            }
            Some(json!({
                "id": conv_id,
                "delivery_id": delivery_id,
                "conversation_id": cell_str(r, 1),
                "channel_kind": channel_kind,
                "channel_label": channel_label,
                "state": state,
                "status_ko": status_ko,
                "attempt_count": attempts,
                "response_digest": digest,
                "summary": summary_display,
                "created_at": created_at,
                "last_error_code": if err_code.is_empty() { Value::Null } else { json!(err_code) },
                "redaction_applied": true
            }))
        })
        .take(lim)
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": items.len(),
        "items": items,
        "conversations": items,
        "conversation_page": {
            "has_more": false,
            "next_cursor": Value::Null
        }
    })
}

pub async fn fetch_reports(
    db: &DbHandle,
    window: Option<&str>,
    scope: Option<&str>,
    report_id: Option<&str>,
) -> Value {
    let win = window
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("7d");
    let sc = scope
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");

    let ret_sql = "SELECT policy_id, fact_family, purpose, archive_class, deletion_method, \
        policy_digest, \
        to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
        FROM operational_retention_policy ORDER BY policy_id ASC LIMIT 50";
    let win_iv = match win.to_ascii_lowercase().as_str() {
        "24h" => "24 hours",
        "30d" => "30 days",
        "90d" => "90 days",
        _ => "7 days",
    };
    let win_ko = match win.to_ascii_lowercase().as_str() {
        "24h" => "최근 24시간",
        "30d" => "최근 30일",
        "90d" => "최근 90일",
        _ => "최근 7일",
    };
    let is_all_scope = sc.eq_ignore_ascii_case("all");
    // Findings, incidents and approvals follow the scope. The audit log and the code scans record
    // no subscription, so they stay complete.
    let one_scope = (!is_all_scope).then_some(sc);
    let scope_res_clause = resources_where(one_scope);
    let incident_where = incidents_where(one_scope);
    let hil_where = pending_approvals_where(one_scope);
    let analyzer_where = analyzer_findings_where(one_scope);
    let open_where = open_findings_where(one_scope);
    let q_win_iv = pg_quote_literal(win_iv);
    let change_where = recorded_change_where_sql!();
    let counts_sql = format!(
        "SELECT \
         (SELECT count(*) FROM audit_log), \
         (SELECT count(*) FROM audit_log WHERE (action_kind LIKE 'hil.%' OR action_kind LIKE 'risk_gate%') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM process_event WHERE {REAL_PROCESS_SQL}), \
         (SELECT count(*) FROM operator_incident_projection WHERE {incident_where}), \
         (SELECT count(*) FROM operator_incident_projection WHERE {incident_where} AND {INCIDENT_STATE_SQL} NOT IN ('resolved', 'closed')), \
         (SELECT count(*) FROM ontology_resource WHERE {change_where}), \
         (SELECT count(*) FROM browser_evidence_artifact), \
         (SELECT count(*) FROM conversation_outbound_delivery), \
         (SELECT count(*) FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode = 'shadow' AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE (action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%') AND COALESCE(mode, 'shadow') <> 'shadow' AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM ontology_resource WHERE {scope_res_clause}), \
         (SELECT count(*) FROM state_kv kv WHERE {hil_where}), \
         (SELECT count(*) FROM state_kv WHERE {analyzer_where}), \
         (SELECT count(*) FROM operational_state_transition_coverage), \
         (SELECT COALESCE(SUM(CASE WHEN complete THEN 1 ELSE 0 END), 0) FROM operational_state_transition_coverage), \
         COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
         to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    );
    let hil_top_sql = format!(
        "SELECT \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->'approval_context'->>'expires_at', '') \
        FROM state_kv kv WHERE {hil_where} ORDER BY updated_at DESC LIMIT 30"
    );
    let open_inc_sql = format!(
        "SELECT \
        COALESCE(canonical_incident_number, canonical_incident_id, correlation_id), \
        COALESCE({INCIDENT_STATE_SQL}, 'unknown'), \
        COALESCE(projected_severity, 'medium'), \
        COALESCE(history->0->'entry'->>'title', ''), \
        COALESCE(canonical_opened_at, '') \
        FROM operator_incident_projection WHERE {incident_where} ORDER BY last_seq DESC LIMIT 5"
    );
    let open_ont_sql = format!("SELECT \
        count(*), \
        count(*) FILTER (WHERE LOWER(COALESCE(severity, '')) IN ('critical', 'high', 'error')), \
        count(*) FILTER (WHERE LOWER(rule_id) LIKE 'defender.cve.%' OR UPPER(rule_id) LIKE '%CVE-%') \
        FROM ontology_finding WHERE {open_where}");

    let (
        ret_res,
        cnt_res,
        head_integrity,
        (ontology_total, available_scopes),
        hil_top_res,
        inc_list_res,
        code_issue_counts,
        (defender_cve_res, open_ont_res),
        rules_summary,
    ) = tokio::join!(
        db.query_single_readonly(ret_sql),
        db.query_single_readonly(&counts_sql),
        check_head_integrity(db, 25),
        fetch_connected_scopes(db),
        db.query_single_readonly(&hil_top_sql),
        db.query_single_readonly(&open_inc_sql),
        crate::repos::operations::fetch_code_issue_counts(db),
        async {
            tokio::join!(
                db.query_single_readonly(DEFENDER_CVE_COUNT_SQL),
                db.query_single_readonly(&open_ont_sql),
            )
        },
        crate::repos::governance::fetch_rules_findings_summary(db),
    );
    let (Ok(rr), Ok(cr)) = (ret_res, cnt_res) else {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/reports",
            "postgres_unreachable",
        );
    };

    let (
        audit_total,
        hil_in_window,
        proc_total,
        inc_total,
        inc_open,
        trans_total,
        browser_total,
        conv_total,
        audit_in_window,
        shadow_in_window,
        enforce_in_window,
        auto_in_window,
        action_in_window,
        scoped_resources,
        hil_pending_total,
        active_findings,
        cov_total,
        cov_complete,
        link_count,
        generated_at,
    ) = if let Some(row) = cr.rows.first() {
        (
            cell_i64(row, 0).unwrap_or(0),
            cell_i64(row, 1).unwrap_or(0),
            cell_i64(row, 2).unwrap_or(0),
            cell_i64(row, 3).unwrap_or(0),
            cell_i64(row, 4).unwrap_or(0),
            cell_i64(row, 5).unwrap_or(0),
            cell_i64(row, 6).unwrap_or(0),
            cell_i64(row, 7).unwrap_or(0),
            cell_i64(row, 8).unwrap_or(0),
            cell_i64(row, 9).unwrap_or(0),
            cell_i64(row, 10).unwrap_or(0),
            cell_i64(row, 11).unwrap_or(0),
            cell_i64(row, 12).unwrap_or(0),
            cell_i64(row, 13).unwrap_or(0),
            cell_i64(row, 14).unwrap_or(0),
            cell_i64(row, 15).unwrap_or(0),
            cell_i64(row, 16).unwrap_or(0),
            cell_i64(row, 17).unwrap_or(0),
            cell_i64(row, 18).unwrap_or(0),
            cell_str(row, 19),
        )
    } else {
        (
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            String::new(),
        )
    };

    // Distinguish integrity check failure (None -> not-measured) from verified (0 gaps) or tampered (>0 gaps).
    let (
        integrity_status,
        integrity_verified,
        integrity_gaps_val,
        checked_window,
        _latest_seq,
        integrity_summary_ko,
    ) = match head_integrity {
        Some((gaps, cw, lseq)) => {
            let verified = gaps == 0;
            let st = if verified { "verified" } else { "tampered" };
            let scope_txt = if (cw as i64) < audit_total {
                format!("최근 {cw}건 부분 검사 · 결손 {gaps}건")
            } else {
                format!("전체 {cw}건 검사 · 결손 {gaps}건")
            };
            (st, verified, json!(gaps), cw, lseq, scope_txt)
        }
        None => (
            "not-measured",
            false,
            Value::Null,
            0,
            None,
            String::from("미측정 (무결성 검사 미수행)"),
        ),
    };
    let integrity_alert = integrity_status == "tampered";

    // Same count as the code security screen. Defender CVEs and open posture findings are added below.
    let code_issues = code_issue_counts.unwrap_or_default();
    let (cs_total, cs_crit_high) = (code_issues.total, code_issues.critical_high);
    let cs_measured = code_issue_counts.is_some_and(|counts| counts.scanned);
    let (open_ont_total, open_ont_crit_high, open_ont_cve) = open_ont_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|r| {
            (
                cell_i64(&r, 0).unwrap_or(0),
                cell_i64(&r, 1).unwrap_or(0),
                cell_i64(&r, 2).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0, 0));
    let mut defender_cve_measured = open_ont_cve > 0;
    let mut defender_cve_count: i64 = open_ont_cve;
    // This count covers every subscription.
    if let Some(df) = defender_cve_res.ok().filter(|_| is_all_scope) {
        if let Some(row) = df.rows.first() {
            defender_cve_measured = true;
            defender_cve_count = cell_i64(row, 0).unwrap_or(0);
        }
    }
    let vuln_measured = cs_measured || defender_cve_measured;
    let defender_cve_text = if defender_cve_measured {
        format!("{}건", fmt_ko_num(defender_cve_count))
    } else if is_all_scope {
        String::from("미수집")
    } else {
        String::from("구독별 구분 없음")
    };
    let vuln_crit_high = cs_crit_high + defender_cve_count;
    let vuln_total = cs_total + defender_cve_count;
    let effective_exposure_findings = active_findings.max(open_ont_total);

    // Group pending HIL approvals by rule + action so executives see actionable decision items.
    let mut hil_groups: HashMap<(String, String, String), (usize, String)> = HashMap::new();
    if let Ok(hr) = hil_top_res {
        for r in &hr.rows {
            let rid = cell_str(r, 0);
            let act = cell_str(r, 1);
            let sev = cell_str(r, 2);
            let exp = cell_str(r, 4);
            let entry = hil_groups
                .entry((rid, act, sev))
                .or_insert((0, String::new()));
            entry.0 += 1;
            if entry.1.is_empty() && !exp.is_empty() {
                entry.1 = exp;
            }
        }
    }

    let mut decisions_ranked: Vec<(u8, i64, Value)> = Vec::new();
    let mut hil_group_vec: Vec<_> = hil_groups.into_iter().collect();
    hil_group_vec.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for ((rid, act, sev), (cnt, exp)) in hil_group_vec.into_iter().take(3) {
        let rule_ko = if rid.is_empty() {
            String::from("운영 거버넌스 정책")
        } else {
            humanize_rule_id_ko(&rid)
        };
        let act_ko = if act.is_empty() {
            String::from("권장 조치 실행")
        } else {
            humanize_remediation_action_ko(&act)
        };
        let sev_ko = humanize_severity_ko(&sev);
        let sev_disp = if sev_ko.is_empty() {
            "미지정"
        } else {
            sev_ko
        };
        let prio: u8 = match sev.trim().to_ascii_lowercase().as_str() {
            "critical" | "high" | "a4" | "a3" => 2,
            "medium" | "moderate" | "a2" => 4,
            _ => 5,
        };
        let cnt_i64 = i64::try_from(cnt).unwrap_or(i64::MAX);
        decisions_ranked.push((
            prio,
            cnt_i64,
            json!({
                "kind": "승인 대기",
                "severity": sev_disp,
                "tone": if prio <= 2 { "sec" } else { "human" },
                "title": format!("{rule_ko}: {act_ko} ({}건)", fmt_ko_num(cnt_i64)),
                "reason": format!(
                    "심각도 {sev_disp} · 담당자 승인 대기열에 {}건 대기 중",
                    fmt_ko_num(cnt_i64)
                ),
                "impact": format!("대상 리소스 {}개 (전체 범위 기준)", fmt_ko_num(cnt_i64)),
                "owner": "담당 승인자 미배정",
                "time_kind": "due",
                "due_at": if exp.is_empty() { String::from("만료 시각 미기록") } else { exp }
            }),
        ));
    }

    if let Ok(ir) = inc_list_res {
        for r in &ir.rows {
            let num = cell_str(r, 0);
            let st = cell_str(r, 1);
            let sev = cell_str(r, 2);
            let title = cell_str(r, 3);
            let opened = cell_str(r, 4);
            if st != "resolved" && st != "closed" {
                let sev_ko = humanize_severity_ko(&sev);
                let sev_disp = if sev_ko.is_empty() { "높음" } else { sev_ko };
                let title_ko = humanize_incident_text_ko(&title);
                decisions_ranked.push((
                    1,
                    10_000,
                    json!({
                        "kind": "검토 권장 사항",
                        "severity": sev_disp,
                        "tone": "sec",
                        "title": format!("진행 중 장애 {num} 원인 확정 및 대응 점검"),
                        "reason": format!(
                            "심각도 {sev_disp} · {}",
                            if title_ko.is_empty() { "운영 이상 대응 진행 중" } else { &title_ko }
                        ),
                        "impact": "서비스 회복탄력성 (전체 범위 기준)",
                        "owner": "장애 대응 책임자 (미지정)",
                        "time_kind": "opened",
                        "due_at": if opened.is_empty() { String::from("즉시 검토") } else { opened }
                    }),
                ));
            }
        }
    }

    if cs_crit_high > 0 {
        decisions_ranked.push((
            3,
            cs_crit_high,
            json!({
                "kind": "검토 권장 사항",
                "severity": "높음",
                "tone": "sec",
                "title": format!("코드 보안 중요·높음 사전 점검 항목 {}건 우선 개선 계획 승인", fmt_ko_num(cs_crit_high)),
                "reason": format!(
                    "최근 스캔 총 {}건 중 중요·높음 {}건 식별 (전체 저장소 기준)",
                    fmt_ko_num(cs_total),
                    fmt_ko_num(cs_crit_high)
                ),
                "impact": "애플리케이션 보안 및 배포 안전성",
                "owner": "보안·개발 리드 (미지정)",
                "time_kind": "plan",
                "due_at": "차기 스프린트 전 검토"
            }),
        ));
    }

    decisions_ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    let decisions: Vec<Value> = decisions_ranked.into_iter().map(|(_, _, v)| v).collect();

    let retention_policies: Vec<Value> = rr
        .rows
        .iter()
        .map(|r| {
            json!({
                "policy_id": cell_str(r, 0),
                "fact_family": cell_str(r, 1),
                "purpose": cell_str(r, 2),
                "archive_class": cell_str(r, 3),
                "deletion_method": cell_str(r, 4),
                "policy_digest": cell_str(r, 5),
                "recorded_at": cell_str(r, 6)
            })
        })
        .collect();
    let retain_count = retention_policies
        .iter()
        .filter(|p| p.get("deletion_method").and_then(Value::as_str) == Some("retain"))
        .count();

    let short_sc = short_scope_label_ko(sc);
    let scope_display = if is_all_scope {
        format!("전체 연결 범위 ({ontology_total}개 리소스)")
    } else {
        format!("{short_sc} ({scoped_resources} / 전체 {ontology_total}개 리소스)")
    };
    let scope_qualifier = if is_all_scope {
        String::from("전체 연결 범위")
    } else {
        format!("선택 범위({short_sc})의 리소스·장애·승인·점검 결과 집계 · 감사 이력과 코드 보안은 전체 범위")
    };

    // Deterministic, fact-only executive highlights (zero fabricated scores or trends).
    let shadow_pct = if audit_in_window > 0 {
        format!(
            "{:.0}%",
            (shadow_in_window as f64 / audit_in_window as f64) * 100.0
        )
    } else {
        String::from("미측정")
    };
    let exec_highlights = vec![
        format!(
            "자산 · 통제: 현재 {}개 연결 자산(연결 관계 {}건)을 모니터링 중이며, {} 운영 이력 {}건 중 관찰 전용 비중은 {}입니다. ({})",
            fmt_ko_num(scoped_resources),
            fmt_ko_num(link_count),
            win_ko,
            fmt_ko_num(audit_in_window),
            shadow_pct,
            integrity_summary_ko
        ),
        format!(
            "즉시 주목 리스크: 진행 중 장애 {}건(전체 {}건), 담당자 승인 대기 {}건, 코드 보안 중요·높음 {}건(전체 {}건)이 식별되어 담당자 검토 및 승인이 필요합니다.",
            fmt_ko_num(inc_open),
            fmt_ko_num(inc_total),
            fmt_ko_num(hil_pending_total),
            if cs_measured { fmt_ko_num(cs_crit_high) } else { String::from("미측정") },
            if cs_measured { fmt_ko_num(cs_total) } else { String::from("미측정") }
        ),
        format!(
            "아직 수집되지 않은 항목: 외부 과금·청구서 데이터는 연동 전이며, 모니터링 점검 완료는 {} / {}건, 웹 수집 자료는 {}건입니다.",
            fmt_ko_num(cov_complete),
            fmt_ko_num(cov_total),
            fmt_ko_num(browser_total)
        ),
    ];

    let scope_bars: Vec<Value> = available_scopes
        .iter()
        .filter(|s| s.get("kind").and_then(Value::as_str) == Some("resource_group"))
        .take(6)
        .map(|s| {
            json!({
                "label": s.get("id").and_then(Value::as_str).unwrap_or("-"),
                "value": s.get("resource_count").and_then(Value::as_i64).unwrap_or(0),
                "unit": "개"
            })
        })
        .collect();

    let autonomy_bars = vec![
        json!({ "label": "관찰 전용", "value": shadow_in_window, "tone": "auto", "unit": "건" }),
        json!({ "label": "승인 후 조치", "value": enforce_in_window, "tone": "human", "unit": "건" }),
        json!({ "label": "자동 조치", "value": auto_in_window, "tone": "live", "unit": "건" }),
    ];

    let coverage_rings = vec![
        json!({
            "label": "모니터링 점검 완료율",
            "completed": cov_complete,
            "total": cov_total,
            "unit": "건",
            "tone": "auto",
            "note": format!("완료 {} / 전체 {}건", fmt_ko_num(cov_complete), fmt_ko_num(cov_total))
        }),
        json!({
            "label": "자동 삭제 방지 보관",
            "completed": retain_count,
            "total": retention_policies.len(),
            "unit": "건",
            "tone": "live",
            "note": format!("안전 보관 {} / 전체 {}건", retain_count, retention_policies.len())
        }),
        json!({
            "label": "최근 운영 이력 무결성",
            "completed": if integrity_status == "not-measured" { Value::Null } else { json!(i64::from(integrity_verified)) },
            "total": 1,
            "unit": "",
            "tone": if integrity_alert { "sec" } else if integrity_verified { "live" } else { "neutral" },
            "status_label": integrity_summary_ko,
            // Only the latest records are checked, so the note never claims the whole history.
            "note": integrity_summary_ko
        }),
    ];

    let risk_bars = vec![
        json!({ "label": "코드 보안 중요·높음", "value": if cs_measured { json!(cs_crit_high) } else { Value::Null }, "tone": "sec", "unit": "건", "note": if cs_measured { format!("전체 {cs_total}건 중") } else { String::from("미측정") } }),
        json!({ "label": "담당자 승인 대기", "value": hil_pending_total, "tone": "human", "unit": "건", "note": "명시적 승인 필요" }),
        json!({ "label": "진행 중 장애", "value": inc_open, "tone": "sec", "unit": "건", "note": format!("전체 {inc_total}건 중") }),
        json!({ "label": "감지된 주의 항목", "value": active_findings, "tone": "sre", "unit": "건", "note": "자동 점검 감지" }),
    ];

    let blind_spots = vec![
        json!({
            "area": "클라우드 비용 · 청구서 대조",
            "priority": "중기 · 비용 관리 연동",
            "status": "미수집",
            "reason": "External cloud cost export source is not connected; never substituted with zero.",
                "reason_ko": "외부 클라우드 비용 내보내기 데이터가 연결되지 않아 0원으로 표시하지 않았습니다.",
            "recommendation": "구독별 비용 내보내기 저장소를 연결해 비용 관리 지표를 활성화하세요.",
            "expected_outcome": "구독별 실지출·유휴 절감 가시성 확보"
        }),
        json!({
            "area": "모니터링 점검 완료율",
            "priority": "단기 · 즉시 보완",
            "status": format!("완료 {} / 전체 {}건", fmt_ko_num(cov_complete), fmt_ko_num(cov_total)),
            "reason": "Tracked monitoring targets and verified state-transition counts are reported separately.",
                "reason_ko": "등록된 모니터링 대상 수와 실제 상태 변경 이력 검증 완료 수를 구분해 집계합니다.",
            "recommendation": "핵심 운영 리소스 그룹부터 상태 변경 수집 파이프라인의 완전성 검증을 우선 완료하세요.",
            "expected_outcome": "핵심 워크로드 상태 변경 탐지 완결성 확보"
        }),
        json!({
            "area": "격리 브라우저 웹 수집 자료",
            "priority": "중기 · 정책 활성화",
            "status": format!("보관 {}건 · 보류 미수집", fmt_ko_num(browser_total)),
            "reason": "No browser evidence items are stored and pending archive aggregation is not connected.",
                "reason_ko": "현재 저장된 웹 수집 자료가 없으며 보류 기록 집계 데이터가 연결되지 않았습니다.",
            "recommendation": "외부 웹 자료 수집 정책 활성화 시 3종 확인 지문(화면 구조·텍스트·스크린샷)을 함께 기록하세요.",
            "expected_outcome": "외부 웹 자료 위변조 검증 및 악성 입력 차단"
        }),
    ];

    let cs_ratio = if cs_measured && cs_total > 0 {
        Some((cs_crit_high as f64 / cs_total as f64).clamp(0.0, 1.0))
    } else {
        None
    };
    let exec_scorecards = vec![
        json!({
            "area": "서비스 안정성",
            "headline": format!("진행 중 장애 {}건", fmt_ko_num(inc_open)),
            "detail": format!("{} total incidents · {} state transitions · {} workflows", inc_total, trans_total, proc_total),
                "detail_ko": format!("전체 장애 {}건 · 상태 변경 {}건 · 워크플로 {}건", fmt_ko_num(inc_total), fmt_ko_num(trans_total), fmt_ko_num(proc_total)),
            "scope_label": if is_all_scope { "전체 범위 누적" } else { "장애는 선택 범위 · 나머지는 전체 범위" },
            "ratio": Value::Null,
            "tone": if inc_open > 0 { "human" } else { "live" }
        }),
        json!({
            "area": "변경 안전 · 자동화 통제",
            "headline": format!("승인 대기 {}건", fmt_ko_num(hil_pending_total)),
            "detail": format!("Shadow {shadow_pct} · {} automated actions in window", action_in_window),
                "detail_ko": format!("{win_ko} 관찰 전용 {shadow_pct} · 자동 변경 실행 {}건 · {integrity_summary_ko}", fmt_ko_num(action_in_window)),
            "scope_label": if is_all_scope { format!("{win_ko} · 전체 범위") } else { String::from("승인 대기는 선택 범위 · 나머지는 전체 범위") },
            "ratio": Value::Null,
            "tone": if integrity_alert { "sec" } else if hil_pending_total > 0 { "human" } else { "live" }
        }),
        json!({
            "area": "보안 · 설정 준수 위험",
            "headline": if cs_measured { format!("중요·높음 {}건", fmt_ko_num(cs_crit_high)) } else { String::from("미수집") },
            "detail": if cs_measured { format!("Code security: {cs_crit_high} critical/high of {cs_total} · {active_findings} active") } else { String::from("Code security scan not collected") },
                "detail_ko": if cs_measured { format!("코드 보안 총 {}건 중 중요·높음 {}건 · 주의 항목 {}건", fmt_ko_num(cs_total), fmt_ko_num(cs_crit_high), fmt_ko_num(active_findings)) } else { String::from("코드 보안 스캔 데이터 미수집") },
            "scope_label": "전체 저장소 기준",
            "ratio": cs_ratio,
            "ratio_label": cs_ratio.map(|r| format!("전체 {}건 중 {:.1}%", fmt_ko_num(cs_total), r * 100.0)),
            "tone": if cs_crit_high > 0 { "sec" } else { "live" }
        }),
        json!({
            "area": "자산 · 비용 관리",
            "headline": format!("{}개 자산 모니터링", fmt_ko_num(scoped_resources)),
            "detail": format!("{link_count} links · {} retention policies ({retain_count} retain) · cost: not collected", retention_policies.len()),
                "detail_ko": format!("연결 관계 {}건 · 보관 정책 {}건(자동 삭제 방지 {}건) · 비용: 미수집", fmt_ko_num(link_count), retention_policies.len(), retain_count),
            "scope_label": if is_all_scope { String::from("전체 연결 범위") } else { format!("선택 범위: {short_sc}") },
            "ratio": Value::Null,
            "tone": "auto"
        }),
    ];

    let rules_measured = rules_summary
        .get("measurement_status")
        .and_then(Value::as_str)
        == Some("measured");
    let rules_total_cnt = rules_summary
        .get("total_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_active_cnt = rules_summary
        .get("active_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_mandatory_cnt = rules_summary
        .get("mandatory_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_eval_cnt = rules_summary
        .get("evaluated_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_compliant_cnt = rules_summary
        .get("compliant_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_abstain_cnt = rules_summary
        .get("abstain_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_row_result = if rules_measured {
        format!(
            "활성 {} / 전체 {}개 (필수 {}개) · 평가 {}건 · 준수 {}건 · 보류 {}건",
            fmt_ko_num(rules_active_cnt),
            fmt_ko_num(rules_total_cnt),
            fmt_ko_num(rules_mandatory_cnt),
            fmt_ko_num(rules_eval_cnt),
            fmt_ko_num(rules_compliant_cnt),
            fmt_ko_num(rules_abstain_cnt)
        )
    } else {
        String::from("운영 규칙 카탈로그 미측정")
    };

    let entra_snap = crate::repos::operations::entra_log_monitor::load_latest_entra_snapshot_value(
        db, win,
    )
    .await;
    let entra_state = entra_snap
        .get("measurement_state")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    let entra_measured = entra_state != "not-measured";
    let entra_eval_total = entra_snap
        .pointer("/summary/signins_evaluated")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + entra_snap
            .pointer("/summary/audit_events_evaluated")
            .and_then(Value::as_i64)
            .unwrap_or(0);
    let entra_high_risk = entra_snap
        .pointer("/summary/critical_signals")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + entra_snap
            .pointer("/summary/high_signals")
            .and_then(Value::as_i64)
            .unwrap_or(0);
    let entra_priv_chg = entra_snap
        .pointer("/summary/privileged_role_changes")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + entra_snap
            .pointer("/summary/app_credential_changes")
            .and_then(Value::as_i64)
            .unwrap_or(0)
        + entra_snap
            .pointer("/summary/ca_policy_changes")
            .and_then(Value::as_i64)
            .unwrap_or(0);

    let all_reports = vec![
        json!({
            "id": "security-posture-live",
            "title": "보안 · Entra 로그인·감사 로그 종합 분석 보고서",
            "version": "v1-live",
            "category": "보안 · Entra 포렌식",
            "status": if entra_high_risk > 0 || vuln_crit_high > 0 || open_ont_crit_high > 0 { "검토 필요" } else if entra_measured || vuln_measured || effective_exposure_findings > 0 { "수집 완료" } else { "부분 수집" },
            "tone": if entra_high_risk > 0 || vuln_crit_high > 0 || open_ont_crit_high > 0 { "sec" } else if entra_measured || vuln_measured { "live" } else { "human" },
            "avail_label": format!("{} · {} · Excel(8시트+차트) · 벡터 PDF 지원", if entra_measured { "Entra 실측 연동" } else if vuln_measured || effective_exposure_findings > 0 { "클라우드 보안 실측 연동" } else { "Entra 권한 연결 대기" }, win_ko),
            "prov_kind": format!("실제 보안 · Entra 로그 데이터 (읽기 전용 · Zero-PII · {scope_qualifier})"),
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "integrity_summary": integrity_summary_ko,
            "executive_highlights": [
                if entra_measured {
                    format!("{win_ko} 동안 Entra 로그인·디렉터리 감사 총 {}건을 평가해 고위험 이상 신호 {}건과 특권 역할·앱 시크릿·CA 정책 변경 {}건을 탐지했습니다.", fmt_ko_num(entra_eval_total), fmt_ko_num(entra_high_risk), fmt_ko_num(entra_priv_chg))
                } else {
                    String::from("Entra Graph(AuditLog.Read.All · Directory.Read.All) 또는 Log Analytics 읽기 권한 연결 대기 중이며, 미수집 수치는 0으로 대체하지 않고 정직하게 표시합니다.")
                },
                format!("확인된 취약점 {}건(코드 보안 중요·높음 {}건 · Defender CVE {defender_cve_text})과 노출·사전 점검 신호 {}건(중요·높음 {}건)을 3계층 보안 기준으로 분리해 Excel(Summary 대시보드·차트·8개 상세 시트) 및 WEF 벡터 PDF로 즉시 추출하거나 정기 이메일 발송할 수 있습니다.", fmt_ko_num(vuln_crit_high), fmt_ko_num(cs_crit_high), fmt_ko_num(effective_exposure_findings), fmt_ko_num(open_ont_crit_high))
            ],
            "scorecards": exec_scorecards,
            "decisions": decisions,
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": autonomy_bars,
                "risk_breakdown": risk_bars,
                "coverage_rings": coverage_rings
            },
            "blind_spots": blind_spots,
            "metrics": [
                { "k": "Entra 평가 이벤트", "v": if entra_measured { format!("{}건", fmt_ko_num(entra_eval_total)) } else { String::from("미수집") }, "note": if entra_measured { format!("{win_ko} 로그인 · 디렉터리 감사") } else { String::from("Graph / LA 읽기 권한 필요") }, "unavail": !entra_measured },
                { "k": "고위험 Entra 이상 신호", "v": if entra_measured { format!("{}건", fmt_ko_num(entra_high_risk)) } else { String::from("미수집") }, "note": if entra_measured { format!("특권·앱·CA 변경 {}건 포함", fmt_ko_num(entra_priv_chg)) } else { String::from("미수집 시 0 대체 금지") }, "unavail": !entra_measured },
                { "k": "코드 보안 · Defender 취약점", "v": if vuln_measured { format!("{}건", fmt_ko_num(vuln_crit_high)) } else { String::from("미수집") }, "note": if cs_measured && defender_cve_measured { format!("코드 중요·높음 {}건 · Defender CVE {}건", fmt_ko_num(cs_crit_high), fmt_ko_num(defender_cve_count)) } else if defender_cve_measured { format!("Defender for Cloud 실측 CVE {}건", fmt_ko_num(defender_cve_count)) } else if cs_measured { format!("전체 {}건 중 (CVE·SCA 분리)", fmt_ko_num(cs_total)) } else { String::from("코드 스캔·Defender CVE 미수집") }, "unavail": !vuln_measured },
                { "k": "노출 위험 · 사전 점검", "v": format!("{}건", fmt_ko_num(effective_exposure_findings)), "note": if open_ont_crit_high > 0 { format!("중요·높음 {}건 · 공식 CVE·KEV와 분리", fmt_ko_num(open_ont_crit_high)) } else { String::from("공식 CVE·KEV와 분리 집계") }, "unavail": false }
            ],
            "rows": [
                { "item": "Entra 로그인 · 디렉터리 감사 자동 분석", "owner": "보안 관측 · Zero-PII", "result": if entra_measured { format!("평가 {}건 · 고위험 {}건 · 특권/앱/CA 변경 {}건", fmt_ko_num(entra_eval_total), fmt_ko_num(entra_high_risk), fmt_ko_num(entra_priv_chg)) } else { String::from("미수집 (AuditLog.Read.All · Directory.Read.All 권한 연결 대기)") }, "as_of": generated_at },
                { "item": "코드 보안 · Defender 확인된 취약점 (CVE·KEV)", "owner": "보안 점검", "result": if vuln_measured { format!("{}건 (코드 중요·높음 {} · Defender CVE {defender_cve_text} / 전체 {}건)", fmt_ko_num(vuln_crit_high), fmt_ko_num(cs_crit_high), fmt_ko_num(vuln_total)) } else { String::from("스캔 미수집") }, "as_of": generated_at },
                { "item": "노출 · 연계 위험 및 사전 점검 신호", "owner": "구성 · 노출 분석", "result": format!("주의 항목 {}건 (중요·높음 {}건) · 진행 중 장애 {}건", fmt_ko_num(effective_exposure_findings), fmt_ko_num(open_ont_crit_high), fmt_ko_num(inc_open)), "as_of": generated_at },
                { "item": "Excel · 벡터 PDF · 정기 이메일 첨부", "owner": "보고서 내보내기", "result": "Excel 8개 상세 시트+차트 · WEF 벡터 PDF(요약/상세) · 정기 메일 발송 지원", "as_of": generated_at }
            ],
            "sources": [
                { "name": "Entra Sign-in · Directory Audit 자동 수집", "state": if entra_measured { format!("수집 완료 · {}건", fmt_ko_num(entra_eval_total)) } else { String::from("미수집 (읽기 권한 연결 대기)") }, "tone": if entra_measured { "live" } else { "human" }, "as_of": generated_at },
                { "name": "코드 보안 · Defender CVE 점검", "state": if vuln_measured { format!("수집 완료 · 취약점 {}건 (Defender {defender_cve_text})", fmt_ko_num(vuln_crit_high)) } else { String::from("미수집") }, "tone": if vuln_crit_high > 0 { "sec" } else if vuln_measured { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "연결된 자산 목록 · 규칙 평가", "state": format!("수집 완료 · {} / {}개 · 미해결 점검 {}건", fmt_ko_num(scoped_resources), fmt_ko_num(ontology_total), fmt_ko_num(effective_exposure_findings)), "tone": if open_ont_crit_high > 0 { "sec" } else { "live" }, "as_of": generated_at }
            ]
        }),
        json!({
            "id": "executive-brief-live",
            "title": "FDAI 자율 운영 현황 보고서",
            "version": "v1-live",
            "category": "종합 운영 요약",
            "status": if integrity_alert { "무결성 경고" } else if inc_open > 0 || cs_crit_high > 0 || hil_pending_total > 0 { "검토 필요" } else { "안정 운영" },
            "tone": if integrity_alert || cs_crit_high > 0 { "sec" } else if inc_open > 0 || hil_pending_total > 0 { "human" } else { "live" },
            "avail_label": format!("수집 완료 · {} · {}", win_ko, scope_display),
            "prov_kind": format!("실제 운영 데이터 (읽기 전용 · {scope_qualifier})"),
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "integrity_summary": integrity_summary_ko,
            "executive_highlights": exec_highlights,
            "scorecards": exec_scorecards,
            "decisions": decisions,
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": autonomy_bars,
                "risk_breakdown": risk_bars,
                "coverage_rings": coverage_rings
            },
            "blind_spots": blind_spots,
            "metrics": [
                { "k": "연결된 클라우드 자산", "v": format!("{scoped_resources}개"), "note": format!("연결 관계 {link_count}건 · {scope_display}"), "unavail": false },
                { "k": "담당자 승인 대기", "v": format!("{hil_pending_total}건"), "note": format!("{win_ko} 위험·승인 기록 {hil_in_window}건 (전체 범위)"), "unavail": false },
                { "k": "코드 보안 중요·높음", "v": if cs_measured { format!("{cs_crit_high}건") } else { String::from("미수집") }, "note": if cs_measured { format!("전체 {cs_total}건 중 (전체 저장소 기준)") } else { String::from("스캔 데이터 미수집") }, "unavail": !cs_measured },
                { "k": "진행 중 장애", "v": format!("{inc_open}건"), "note": format!("전체 {inc_total}건 중 대응 진행 중 (전체 범위)"), "unavail": false }
            ],
            "rows": [
                { "item": "운영 이력 위변조 점검", "owner": "기록 관리", "result": format!("전체 {audit_total}건 · {integrity_summary_ko}"), "as_of": generated_at },
                { "item": "자동화 통제 실행 모드 분포", "owner": "운영 제어 · 승인 관리", "result": format!("{win_ko} 관찰 전용 {shadow_in_window}건 · 승인 후 조치 {enforce_in_window}건 · 자동 조치 {auto_in_window}건"), "as_of": generated_at },
                { "item": "장애 대응 및 원인 분석", "owner": "상태 모니터링 · 원인 분석", "result": format!("진행 중 {inc_open}건 / 전체 {inc_total}건 · 상태 변경 {trans_total}건"), "as_of": generated_at },
                { "item": "보안 · 설정 준수 · 승인 대기", "owner": "정책·보안 점검 · 승인 관리", "result": format!("코드 보안 중요·높음 {}건 · 승인 대기 {hil_pending_total}건 · 주의 항목 {active_findings}건", if cs_measured { cs_crit_high.to_string() } else { String::from("미수집") }), "as_of": generated_at },
                { "item": "운영 규칙 카탈로그 · 평가", "owner": "정책 판정 (Forseti)", "result": rules_row_result, "as_of": generated_at },
                { "item": "데이터 보관 정책 · 알림 전달", "owner": "기록 관리 · 알림·소통 관리", "result": format!("보관 정책 {}건(자동 삭제 방지 {retain_count}건) · 알림 전달 {conv_total}건", retention_policies.len()), "as_of": generated_at }
            ],
            "sources": [
                { "name": "운영 이력", "state": format!("수집 완료 · {win_ko} {}건 / 누적 {}건", fmt_ko_num(audit_in_window), fmt_ko_num(audit_total)), "tone": "live", "as_of": generated_at },
                { "name": "운영 규칙 카탈로그", "state": if rules_measured { format!("수집 완료 · 활성 {} / {}개", fmt_ko_num(rules_active_cnt), fmt_ko_num(rules_total_cnt)) } else { String::from("미측정") }, "tone": if rules_measured { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {} / 전체 {}개", fmt_ko_num(scoped_resources), fmt_ko_num(ontology_total)), "tone": "live", "as_of": generated_at },
                { "name": "담당자 승인 대기열", "state": format!("수집 완료 · 대기 {}건 (전체 범위)", fmt_ko_num(hil_pending_total)), "tone": if hil_pending_total > 0 { "human" } else { "live" }, "as_of": generated_at },
                { "name": "코드 보안 스캔 결과", "state": if cs_measured { format!("수집 완료 · 중요·높음 {} / {}건", fmt_ko_num(cs_crit_high), fmt_ko_num(cs_total)) } else { String::from("미수집") }, "tone": if cs_crit_high > 0 { "sec" } else if cs_measured { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "격리 브라우저 수집 자료", "state": format!("수집 완료 · 보관 {}건", fmt_ko_num(browser_total)), "tone": if browser_total > 0 { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "외부 클라우드 과금 원천", "state": "미수집", "tone": "neutral", "as_of": "미연동" }
            ]
        }),
        json!({
            "id": "audit-governance-live",
            "title": "운영 이력 · 위변조 점검 및 운영 현황 보고서",
            "version": "v1-live",
            "category": "이력 · 무결성",
            "status": if integrity_status == "verified" { "수집 완료" } else if integrity_status == "tampered" { "무결성 경고" } else { "무결성 미수집" },
            "tone": if integrity_status == "verified" { "live" } else if integrity_status == "tampered" { "sec" } else { "neutral" },
            "avail_label": format!("수집 완료 · {} {}건 · {}", win_ko, audit_in_window, integrity_summary_ko),
            "prov_kind": format!("실제 운영 데이터 (읽기 전용 · {scope_qualifier})"),
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "integrity_summary": integrity_summary_ko,
            "executive_highlights": [
                format!("{win_ko} 동안 {audit_in_window}건(누적 {audit_total}건)의 운영 기록이 변경 불가 이력에 저장되었으며, 위변조 점검 결과는 '{integrity_summary_ko}'입니다."),
                format!("동일 기간 담당자 승인·위험 평가 기록은 {hil_in_window}건, 자동 변경 실행은 {action_in_window}건(관찰 전용 비중 {shadow_pct})입니다.")
            ],
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": autonomy_bars,
                "risk_breakdown": [],
                "coverage_rings": coverage_rings
            },
            "blind_spots": [blind_spots[1].clone(), blind_spots[2].clone()],
            "metrics": [
                { "k": format!("운영 이력 ({win_ko})"), "v": format!("{audit_in_window}건"), "note": format!("누적 {audit_total}건 · {integrity_summary_ko}"), "unavail": false },
                { "k": format!("승인·위험 평가 ({win_ko})"), "v": format!("{hil_in_window}건"), "note": format!("현재 승인 대기 {hil_pending_total}건 (전체 범위)"), "unavail": false },
                { "k": "연결된 클라우드 자산", "v": format!("{scoped_resources}개"), "note": format!("대상 범위: {scope_display} · 상태 변경 {trans_total}건"), "unavail": false }
            ],
            "rows": [
                { "item": "변경 불가 운영 이력 위변조 점검", "owner": "기록 관리", "result": format!("전체 {audit_total}건 · {integrity_summary_ko}"), "as_of": generated_at },
                { "item": "연결된 자산 범위 현황", "owner": "자산 현황 관리", "result": format!("{} ({} / 전체 {}개)", scope_display, scoped_resources, ontology_total), "as_of": generated_at },
                { "item": "장애 현황 및 원인 분석", "owner": "원인 분석 · 상태 모니터링", "result": format!("사건 {}건(진행 중 {}건) · 워크플로 {}건 · 상태 변경 {}건", inc_total, inc_open, proc_total, trans_total), "as_of": generated_at },
                { "item": "웹 수집 · 알림 전달 기록", "owner": "정책·보안 점검 · 알림·소통 관리", "result": format!("웹 수집 자료 {}건 · 알림 전달 {}건", browser_total, conv_total), "as_of": generated_at }
            ],
            "sources": [
                { "name": "운영 이력", "state": format!("수집 완료 · {win_ko} {audit_in_window}건 / 누적 {audit_total}건"), "tone": "live", "as_of": generated_at },
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {scoped_resources} / {ontology_total}개"), "tone": "live", "as_of": generated_at },
                { "name": "상태 변경 이력", "state": format!("수집 완료 · {trans_total}건 (전체 범위)"), "tone": "live", "as_of": generated_at },
                { "name": "데이터 보관 정책", "state": format!("수집 완료 · {}건", retention_policies.len()), "tone": "live", "as_of": generated_at }
            ]
        }),
        json!({
            "id": "retention-policy-live",
            "title": "운영 데이터 보관 정책 보고서",
            "version": "v1-live",
            "category": "보관 · 컴플라이언스",
            "status": "수집 완료",
            "tone": "live",
            "avail_label": format!("보관 정책 {}건 수집 완료", retention_policies.len()),
            "prov_kind": "데이터 보관 정책 (읽기 전용 · 전체 설치 범위)",
            "generated_at": generated_at,
            "scope_qualifier": "보관 정책은 플랫폼 전체 범위에 일괄 적용됩니다.",
            "executive_highlights": [
                format!("총 {}건의 데이터 보관 정책 중 {}건이 자동 삭제 방지(안전 보관)로 구성되어 운영 기록 임의 삭제를 방지하고 있습니다.", retention_policies.len(), retain_count),
                "외부 과금·청구서 대조 데이터는 아직 연동 전이므로 비용 정합성 지표는 0으로 표시하지 않고 미수집으로 유지합니다."
            ],
            "blind_spots": [blind_spots[0].clone()],
            "metrics": [
                { "k": "등록된 보관 정책", "v": format!("{}건", retention_policies.len()), "note": "보관 정책 목록 실제 기준 (전체 범위)", "unavail": false },
                { "k": "자동 삭제 방지 정책", "v": format!("{}건", retain_count), "note": "미구성 시 기본 안전 보관", "unavail": false },
                { "k": "외부 청구서 대조", "v": "미수집", "note": "외부 과금 데이터 미연동", "unavail": true }
            ],
            "rows": retention_policies.iter().map(|p| json!({
                "item": p.get("policy_id").and_then(Value::as_str).unwrap_or("-"),
                "owner": p.get("fact_family").and_then(Value::as_str).unwrap_or("-"),
                "result": format!("{} / {}", p.get("archive_class").and_then(Value::as_str).unwrap_or("-"), p.get("deletion_method").and_then(Value::as_str).unwrap_or("-")),
                "as_of": p.get("recorded_at").and_then(Value::as_str).unwrap_or("-")
            })).collect::<Vec<_>>(),
            "sources": [
                { "name": "데이터 보관 정책", "state": format!("수집 완료 · {}건", retention_policies.len()), "tone": "live", "as_of": generated_at },
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {ontology_total}개"), "tone": "live", "as_of": generated_at },
                { "name": "외부 청구서 내보내기", "state": "미수집", "tone": "neutral", "as_of": "연동 전" }
            ]
        }),
        json!({
            "id": "ontology-scope-inventory-live",
            "title": "연결 구독 · 리소스 그룹 관리 범위 보고서",
            "version": "v1-live",
            "category": "구독 · 자산 범위",
            "status": "수집 완료",
            "tone": "live",
            "avail_label": format!("연결 범위 {}개 · {}개 자산 수집", available_scopes.len(), ontology_total),
            "prov_kind": "연결된 자산 목록 (읽기 전용)",
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "executive_highlights": [
                format!("총 {ontology_total}개 연결 자산(연결 관계 {link_count}건)이 {}개 구독·리소스 그룹 범위에 분포해 있으며, 선택 범위({sc})에는 {scoped_resources}개 자산이 포함됩니다.", available_scopes.len())
            ],
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": [],
                "risk_breakdown": []
            },
            "metrics": [
                { "k": "선택 범위 자산", "v": format!("{scoped_resources}개"), "note": format!("전체 {ontology_total}개 중 · 연결 관계 {link_count}건"), "unavail": false },
                { "k": "식별된 구독 · 리소스 그룹", "v": format!("{}개", available_scopes.len()), "note": format!("선택 범위: {scope_display}"), "unavail": false },
                { "k": "연동 운영 이력 기록", "v": format!("{audit_total}건"), "note": format!("보관 정책 {}건 적용 (전체 범위)", retention_policies.len()), "unavail": false }
            ],
            "rows": available_scopes.iter().map(|s| json!({
                "item": s.get("id").and_then(Value::as_str).unwrap_or("-"),
                "owner": if s.get("kind").and_then(Value::as_str) == Some("subscription_scope") { "연결 구독 범위" } else { "리소스 그룹" },
                "result": format!("{}개 자산", s.get("resource_count").and_then(Value::as_i64).unwrap_or(0)),
                "as_of": generated_at
            })).collect::<Vec<_>>(),
            "sources": [
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {ontology_total}개"), "tone": "live", "as_of": generated_at },
                { "name": "운영 이력", "state": format!("수집 완료 · {audit_total}건"), "tone": "live", "as_of": generated_at }
            ]
        }),
    ];

    let filtered: Vec<Value> = if let Some(rid) = report_id.map(str::trim).filter(|s| !s.is_empty())
    {
        all_reports
            .into_iter()
            .filter(|r| r.get("id").and_then(Value::as_str) == Some(rid))
            .collect()
    } else {
        all_reports
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": win,
        "scope": sc,
        "generated_at": generated_at,
        "execution_authority": false,
        "hash_algorithm": "SHA-256",
        "ontology_resource_count": ontology_total,
        "available_scopes": available_scopes,
        "audit_integrity": {
            "status": integrity_status,
            "current_record_count": audit_total,
            "current_link_gap_count": integrity_gaps_val,
            "checked_window": checked_window,
            "summary": integrity_summary_ko
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": integrity_alert,
        "retention_policies": retention_policies,
        "count": filtered.len(),
        "items": filtered
    })
}
