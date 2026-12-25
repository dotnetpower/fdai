use super::*;

#[test]
fn postgres_direct_collect_scope_subscriptions_reads_monitoring_and_observe_entries() {
    let eff = json!({
        "monitoring": {
            "axis": "monitoring",
            "entries": [
                {
                    "subscription": "635f8861-9d50-4b05-b1f9-1ae35cf98389",
                    "address": "635f8861-9d50-4b05-b1f9-1ae35cf98389",
                    "state": "included"
                }
            ]
        },
        "observe": {
            "entries": [
                {
                    "subscription": "da48d69b-fe60-44b7-8b9c-19ffd5c6cc36"
                }
            ]
        }
    });
    let mut seen: Vec<String> = Vec::new();
    crate::repos::operations::collect_scope_subscriptions_from_effective(&eff, &mut |sub| {
        if !seen.iter().any(|s| s == sub) {
            seen.push(sub.to_string());
        }
    });
    assert!(seen.contains(&"635f8861-9d50-4b05-b1f9-1ae35cf98389".to_string()));
    assert!(seen.contains(&"da48d69b-fe60-44b7-8b9c-19ffd5c6cc36".to_string()));
}

#[test]
fn incidents_lite_mode_review_status_and_layout_overflow_guards() {
    for required in [
        "isLiteOperationsMode",
        "isRuleConfirmed",
        "조치 검토",
        "1. 탐지·관측",
        "2. 조치 가이드",
        "3. 해소 재검증",
        "권장 조치안 · Dry-Run 및 실행 가이드 (CLI · Terraform)",
        "장애 대응 3단계 수명주기",
        "읽기 전용 관측 · Dry-Run 사전 검증 · 조치 후 상태 재검증",
        "ops-wb-item-time",
        "resolveFallbackSubUuid",
        "resolveSubDisplayLabel",
        "ops-inc-btn-primary",
        "ops-inc-remediation-col",
        "position: sticky;",
        "minmax(min(220px, 100%), 1fr)",
        "minmax(min(145px, 100%), 1fr)",
        "flex-wrap: wrap !important;",
    ] {
        assert!(
            TEMPLATE.contains(required),
            "incidents missing required Lite/status/layout token: {required}"
        );
    }
}

#[test]
fn incidents_lite_mode_hides_stored_approval_controls() {
    assert!(TEMPLATE.contains("const linkedApproval = liteOps ? null : cur.linkedHil;"));
    assert_eq!(
        TEMPLATE
            .matches("\"data-jump-hil\": linkedApproval")
            .count(),
        3
    );
    assert!(TEMPLATE.contains("const approvalBtn = linkedApproval\n        ?"));
    for ungated in ["\"data-jump-hil\": cur.linkedHil", "if (cur.linkedHil) {"] {
        assert!(
            !TEMPLATE.contains(ungated),
            "approval control ignores Lite mode: {ungated}"
        );
    }
}
