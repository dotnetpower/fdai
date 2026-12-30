// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Regression tests for Live Monitor ("이 화면 질문하기") intent routing,
//! telemetry vs FOCUS cost separation, and citation numbering parity.

#[allow(unused_imports)]
use super::*;

#[test]
pub(super) fn live_monitor_screen_ask_never_misroutes_to_focus_cost_and_grounds_observer_sources() {
    use crate::repos::chat::ChatIncidentRow;
    use crate::repos::chat_focus_resolver::FocusLedgerEvidence;
    use fdai_domain_core::chat_focus_grounding::{
        classify_chat_focus_domain, ChatFocusContext, T0OpaEvalSummary,
    };

    let focus = ChatFocusContext {
        source_domain: String::from("operations"),
        source_panel: String::from("live"),
        entity_kind: String::from("observer_source"),
        entity_id: String::new(),
        display_title: String::from("실시간 모니터링"),
        ..ChatFocusContext::default()
    };
    let cls = classify_chat_focus_domain(
        "[운영 · 실시간 모니터링] 현재 화면의 핵심 이상 징후와 우선 확인해야 할 조치를 요약해 줘.",
        &focus,
    );
    assert_eq!(cls.domain_kind, "observer_source");

    let focus_ev = FocusLedgerEvidence {
        classification: cls,
        opa_summary: T0OpaEvalSummary::default(),
        evidence_block: String::from(
            "[OBSERVER SOURCE HEALTH LEDGER EVIDENCE] healthy_sources=0/11\n\
             * source=inventory | status=stale | coverage=partial | duration_ms=120 | updated_utc=2026-12-04T06:56:00Z | reasons=[]\n\
             * source=metrics | status=stale | coverage=partial | duration_ms=95 | updated_utc=2026-12-02T01:00:00Z | reasons=[]",
        ),
        observed_identifiers: vec![String::from("inventory"), String::from("metrics")],
        ledger_found: true,
    };

    let db_ev = ChatDbEvidence {
        resources_total: 2275,
        azure_resources_total: 870,
        links_total: 3728,
        audits_total: 11504,
        audits_24h: 0,
        latest_audit_seq: Some(97808),
        latest_audit_at: String::from("2026-12-03T21:56:47Z"),
        incidents_total: 2,
        incidents_open_total: 1,
        hil_pending_total: 20,
        failed_resources_total: 1,
        stopped_or_deallocated_total: 7,
        focus_cost_export_count: 0,
        incidents: vec![ChatIncidentRow {
            correlation_id: String::from("corr-local-incident-001"),
            incident_number: String::from("INC-1001"),
            state: String::from("in_progress"),
            vertical: String::from("resilience"),
            severity: String::from("high"),
            target_resource: String::from("gpu-validation"),
            ..Default::default()
        }],
        ..ChatDbEvidence::default()
    };

    let req = parse_stream_request(&json!({
        "message": "[운영 · 실시간 모니터링] 현재 화면의 핵심 이상 징후와 우선 확인해야 할 조치를 요약해 줘.",
        "selected_node": "live",
        "context": "운영 / 실시간 모니터링",
        "focus_context": {
            "source_domain": "operations",
            "source_panel": "live",
            "entity_kind": "observer_source",
            "display_title": "실시간 모니터링"
        }
    }));

    let (body, cites, _prop, _followups, topic) =
        build_db_grounded_reply_with_focus(&req, &db_ev, Some(&focus_ev));
    assert_eq!(topic, "live_monitor");
    assert!(
        !body.contains("비용 내보내기") && !body.contains("/settings/integrations"),
        "live monitor summary must never misroute to FOCUS billing template: {body}"
    );
    assert!(
        body.contains("11개 중 정상 0개 · 만료/주의 11개"),
        "must cite observer ledger: {body}"
    );
    assert!(
        body.contains("승인 대기열(HIL)"),
        "must summarize pending HIL: {body}"
    );
    assert_eq!(
        cites.len(),
        3,
        "live_monitor must emit 3 citations matching [1],[2],[3]"
    );
    assert!(body.contains("[1]") && body.contains("[2]") && body.contains("[3]"));
}

#[test]
pub(super) fn telemetry_and_cost_unavailable_topics_are_separated_with_exact_citations() {
    let db_ev = ChatDbEvidence {
        resources_total: 2275,
        azure_resources_total: 870,
        links_total: 3728,
        audits_total: 11504,
        latest_audit_seq: Some(97808),
        latest_audit_at: String::from("2026-12-03T21:56:47Z"),
        focus_cost_export_count: 0,
        ..ChatDbEvidence::default()
    };

    // 1. Performance telemetry question must NOT route to FOCUS billing template
    let tel_req = parse_stream_request(&json!({
        "message": "현재 서비스의 p99 응답 지연과 5xx 에러율 알려줘"
    }));
    let (tel_body, tel_cites, _, _, tel_topic) =
        build_db_grounded_reply_with_focus(&tel_req, &db_ev, None);
    assert_eq!(tel_topic, "telemetry_unavailable");
    assert!(!tel_body.contains("비용 내보내기"));
    assert_eq!(tel_cites.len(), 2);
    assert!(tel_body.contains("[1]") && tel_body.contains("[2]") && !tel_body.contains("[3]"));

    // 2. Explicit cost question routes to FOCUS cost unavailable with strict 1 citation (no phantom [2]/[3])
    let cost_req = parse_stream_request(&json!({
        "message": "이번 달 Azure 비용과 청구 금액 알려줘"
    }));
    let (cost_body, cost_cites, _, _, cost_topic) =
        build_db_grounded_reply_with_focus(&cost_req, &db_ev, None);
    assert_eq!(cost_topic, "unavailable");
    assert!(cost_body.contains("비용 내보내기"));
    assert_eq!(
        cost_cites.len(),
        1,
        "unavailable must preserve strict 1 cost-governance citation"
    );
    assert!(cost_body.contains("[1]") && !cost_body.contains("[2]") && !cost_body.contains("[3]"));
}

#[test]
pub(super) fn live_monitor_treats_expired_healthy_sources_as_stale_and_does_not_hijack_hil_prompts()
{
    use crate::repos::chat_focus_resolver::FocusLedgerEvidence;
    use fdai_domain_core::chat_focus_grounding::{
        classify_chat_focus_domain, ChatFocusContext, T0OpaEvalSummary,
    };

    let focus = ChatFocusContext {
        source_domain: String::from("operations"),
        source_panel: String::from("live"),
        entity_kind: String::from("observer_source"),
        display_title: String::from("실시간 모니터링"),
        ..ChatFocusContext::default()
    };
    let cls = classify_chat_focus_domain(
        "[운영 · 실시간 모니터링] 현재 화면의 핵심 이상 징후와 우선 확인해야 할 조치를 요약해 줘.",
        &focus,
    );
    // Simulate real DB state: status=healthy/completed recorded days ago (expired freshness)
    let focus_ev = FocusLedgerEvidence {
        classification: cls,
        opa_summary: T0OpaEvalSummary::default(),
        evidence_block: String::from(
            "[OBSERVER SOURCE HEALTH LEDGER EVIDENCE] healthy_sources=2/3\n\
             * source=inventory | status=healthy | coverage=ready | duration_ms=100 | updated_utc=2026-01-01T00:00:00Z | reasons=[]\n\
             * source=rules | status=completed | coverage=ready | duration_ms=80 | updated_utc=2026-01-01T00:00:00Z | reasons=[]\n\
             * source=cost | status=degraded | coverage=partial | duration_ms=50 | updated_utc=2026-01-01T00:00:00Z | reasons=[]",
        ),
        observed_identifiers: vec![String::from("inventory"), String::from("rules"), String::from("cost")],
        ledger_found: true,
    };
    let db_ev = ChatDbEvidence {
        resources_total: 2275,
        azure_resources_total: 870,
        audits_total: 11504,
        hil_pending_total: 20,
        ..ChatDbEvidence::default()
    };
    let live_req = parse_stream_request(&json!({
        "message": "[운영 · 실시간 모니터링] 현재 화면의 핵심 이상 징후와 우선 확인해야 할 조치를 요약해 줘.",
        "selected_node": "live",
        "focus_context": { "source_domain": "operations", "source_panel": "live", "entity_kind": "observer_source" }
    }));
    let (body, _, _, _, topic) =
        build_db_grounded_reply_with_focus(&live_req, &db_ev, Some(&focus_ev));
    assert_eq!(topic, "live_monitor");
    assert!(
        body.contains("3개 중 정상 0개 · 만료/주의 3개"),
        "expired sources must be counted as stale even if last status was healthy: {body}"
    );

    // Explicit HIL question while on /operations/live must NOT be hijacked by live_monitor
    let hil_req = parse_stream_request(&json!({
        "message": "승인 대기 목록 요약해 줘",
        "selected_node": "live",
        "focus_context": { "source_domain": "operations", "source_panel": "live" }
    }));
    let (_hil_body, _, _, _, hil_topic) =
        build_db_grounded_reply_with_focus(&hil_req, &db_ev, Some(&focus_ev));
    assert_eq!(
        hil_topic, "hil",
        "explicit HIL question on live panel must route to hil"
    );
}
