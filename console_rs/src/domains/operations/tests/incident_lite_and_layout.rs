// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn postgres_direct_collect_scope_subscriptions_reads_monitoring_and_observe_entries() {
    let eff = json!({
        "monitoring": {
            "axis": "monitoring",
            "entries": [
                {
                    "subscription": "00000000-0000-0000-0000-00000000a060",
                    "address": "00000000-0000-0000-0000-00000000a060",
                    "state": "included"
                }
            ]
        },
        "observe": {
            "entries": [
                {
                    "subscription": "00000000-0000-0000-0000-00000000a070"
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
    assert!(seen.contains(&"00000000-0000-0000-0000-00000000a060".to_string()));
    assert!(seen.contains(&"00000000-0000-0000-0000-00000000a070".to_string()));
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
        "resolveFallbackSubUuid",
        "resolveSubDisplayLabel",
        "function incidentContext(cur)",
        "id=\"incFigures\"",
        "id=\"incListBody\"",
        "id=\"incBody\"",
        "incPrimaryCtaBtn",
        "incActionCard",
        ".inc-master { grid-template-columns: minmax(0, 1fr); }",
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
    // The approval button, the link in the drawer and the request form all read the gated value.
    for gated in [
        "primary.setAttribute(\"data-jump-hil\", linkedApproval)",
        "if (ctx.linkedApproval) links.unshift(",
        "askable: liteOps || linkedApproval ? []",
        "it.linkedHil && !isLiteOpsMode()",
    ] {
        assert!(TEMPLATE.contains(gated), "approval control missing: {gated}");
    }
    for ungated in ["\"data-jump-hil\": cur.linkedHil", "if (cur.linkedHil) {"] {
        assert!(
            !TEMPLATE.contains(ungated),
            "approval control ignores Lite mode: {ungated}"
        );
    }
}
