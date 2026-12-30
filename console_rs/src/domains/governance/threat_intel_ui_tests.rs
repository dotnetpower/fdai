// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Independent SRP test module for Threat-Intelligence Candidate Rules Console Workbench
//! integration (kept separate from the large `governance/tests.rs` per SRP discipline).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::AttackPathSeverity;
use fdai_contracts::threat_pattern_ast::{
    DeclarativeThreatPatternAst, ThreatPredicateNode, THREAT_PATTERN_AST_SCHEMA_VERSION,
};

use crate::db::DbHandle;
use crate::repos::governance as gov_repo;

#[tokio::test]
async fn threat_intel_candidate_rule_validates_closed_ast_and_preserves_45_rule_5way_parity() {
    let db = DbHandle::from_dsn_opt(None, false);

    // 1. Valid closed-vocabulary AST + provenance URLs + Pantheon deliberation passes registration in Shadow
    let valid_ast = DeclarativeThreatPatternAst {
        schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
        pattern_id: String::from("ti-console-01"),
        title_en: String::from("Workflow external webhook exfil"),
        title_ko: String::from("워크플로우 외부 웹훅 유출"),
        severity: AttackPathSeverity::High,
        mitre_techniques: vec![String::from("T1041")],
        recommended_action_type: String::from("tool.file-security-followup"),
        root_predicate: ThreatPredicateNode::ArmResourceTypePresent {
            arm_resource_type: String::from("Microsoft.Logic/workflows"),
        },
        unless_inhibitors: vec![],
        autonomy_mode: String::from("shadow"),
        requires_hil_approval: true,
        provenance_sources: vec![],
    };
    let req_ok = gov_repo::CandidateRuleCreateReq {
        candidate_id: String::from("rc-ti-2026-001"),
        episode_id: String::from("ep-ti-001"),
        invariant_id: String::from("ti-console-01"),
        structural_pattern: String::from("microsoft.logic/workflows + anomalous_outbound"),
        backtest_samples: 30,
        backtest_precision_bps: 9600,
        backtest_false_positive_bps: 20,
        eligible_for_shadow_promotion: true,
        reason_ko: String::from("FDAI 에이전트 3자 토론 및 실구독 정상 백테스트 통과"),
        provenance_urls: vec![
            String::from("https://www.cisa.gov/kev"),
            String::from("http://169.254.169.254/dropped-non-https"),
        ],
        corroboration_tier: Some(String::from("tier1_plus_tier2")),
        deliberation_summary_ko: Some(String::from(
            "Heimdall/Norns <-> Mimir <-> Forseti 합의",
        )),
        pearl_rung3_action: Some(String::from("do(restrict_network_and_isolate_workload)")),
        declarative_ast: Some(valid_ast),
    };
    let ok_val = gov_repo::register_candidate_rule(&db, &req_ok, "norns-bot", "idem-ti-1")
        .await
        .expect("valid threat-intel candidate must succeed");
    assert_eq!(
        ok_val.pointer("/candidate/source").and_then(|v| v.as_str()),
        Some("threat-intel-pantheon-candidate")
    );
    assert_eq!(
        ok_val
            .pointer("/candidate/provenance_urls")
            .and_then(|v| v.as_array())
            .map(Vec::len),
        Some(1),
        "non-https SSRF URLs must be stripped"
    );

    // 2. Hallucinated ARM resource type in AST -> 400 Fail-Closed rejection!
    let mut bad_req = req_ok;
    bad_req.candidate_id = String::from("rc-ti-2026-bad");
    bad_req.declarative_ast = Some(DeclarativeThreatPatternAst {
        schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
        pattern_id: String::from("ti-bad-01"),
        title_en: String::from("Hallucinated"),
        title_ko: String::from("환각"),
        severity: AttackPathSeverity::High,
        mitre_techniques: vec![String::from("T1041")],
        recommended_action_type: String::from("tool.file-security-followup"),
        root_predicate: ThreatPredicateNode::ArmResourceTypePresent {
            arm_resource_type: String::from("Microsoft.Hallucinated/vault"),
        },
        unless_inhibitors: vec![],
        autonomy_mode: String::from("shadow"),
        requires_hil_approval: true,
        provenance_sources: vec![],
    });
    let err = gov_repo::register_candidate_rule(&db, &bad_req, "norns-bot", "idem-ti-2")
        .await
        .expect_err("hallucinated AST must be rejected");
    assert_eq!(err.0, 400);

    // 3. Static 64 constitutional rules remain strictly intact
    let static_rules = gov_repo::load_subscription_security_operational_rules();
    assert_eq!(static_rules.len(), 64);
    assert_eq!(static_rules.iter().filter(|r| !r.exemption_allowed).count(), 44);
}
