// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! O(N) Non-Turing-Complete Pure-Rust Evaluator for `DeclarativeThreatPatternAst`.
//!
//! Validates the closed-vocabulary AST before every evaluation, enforces `unless` inhibitor
//! semantics, and returns deterministic match evidence in `< 2ms` with zero regexes and zero I/O.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use crate::azure_resource_hot_causal_shield::is_trusted_azure_backup_actor;
use fdai_contracts::subscription_security::{AttackPathSeverity, SubscriptionSecuritySnapshot};
use fdai_contracts::threat_pattern_ast::{
    DeclarativeThreatPatternAst, ThreatPredicateNode, UnlessInhibitorKind,
};

use super::killchain_stage_for_signal;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclarativePatternMatch {
    pub pattern_id: String,
    pub severity: AttackPathSeverity,
    pub matched_actor_id: String,
    pub matched_target_id: String,
    pub matched_mitre: Vec<String>,
    pub recommended_action_type: String,
    pub summary_en: String,
    pub summary_ko: String,
}

/// Strictly verifies whether a signal `detail` carries an affirmative `signed_cicd_pipeline`
/// attestation marker without being negated (rejects `unsigned_cicd_pipeline`,
/// `not_signed_cicd_pipeline`, `signed_cicd_pipeline=false`, `signed_cicd_pipeline: false`, `=0`).
#[must_use]
pub(crate) fn has_verified_signed_cicd_marker(detail: &str) -> bool {
    let low = detail.to_ascii_lowercase();
    let needle = "signed_cicd_pipeline";
    let bytes = low.as_bytes();
    let mut start = 0_usize;
    while let Some(rel) = low[start..].find(needle) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let prefix = &low[..idx];
        let negated_prefix = prefix.ends_with("not_")
            || prefix.ends_with("not-")
            || prefix.ends_with("non_")
            || prefix.ends_with("non-")
            || prefix.ends_with('!');
        let after_idx = idx + needle.len();
        let after_ok = after_idx == bytes.len()
            || (!bytes[after_idx].is_ascii_alphanumeric() && bytes[after_idx] != b'_');
        if before_ok && !negated_prefix && after_ok {
            let tail = low[after_idx..]
                .trim_start_matches(['"', '\''])
                .trim_start();
            let negated_value = if let Some(val_raw) =
                tail.strip_prefix('=').or_else(|| tail.strip_prefix(':'))
            {
                let val = val_raw
                    .trim_start()
                    .trim_start_matches(['"', '\'']);
                val.starts_with("false") || val.starts_with('0') || val.starts_with("no") || val.starts_with("off")
            } else {
                false
            };
            if !negated_value {
                return true;
            }
        }
        start = idx + 1;
    }
    false
}

fn eval_node(
    node: &ThreatPredicateNode,
    snapshot: &SubscriptionSecuritySnapshot,
    matched_actor: &mut String,
    matched_target: &mut String,
) -> bool {
    match node {
        ThreatPredicateNode::All { children } => {
            if children.is_empty() {
                return false;
            }
            let mut cand_actor = matched_actor.clone();
            let mut cand_target = matched_target.clone();
            for c in children {
                if !eval_node(c, snapshot, &mut cand_actor, &mut cand_target) {
                    return false;
                }
            }
            *matched_actor = cand_actor;
            *matched_target = cand_target;
            true
        }
        ThreatPredicateNode::Any { children } => {
            for c in children {
                let mut cand_actor = matched_actor.clone();
                let mut cand_target = matched_target.clone();
                if eval_node(c, snapshot, &mut cand_actor, &mut cand_target) {
                    *matched_actor = cand_actor;
                    *matched_target = cand_target;
                    return true;
                }
            }
            false
        }
        ThreatPredicateNode::SignalCountAtLeast {
            kind,
            min_count,
            within_window_ms,
            min_anomaly_score_x100,
        } => {
            if *min_count == 0 {
                return false;
            }
            let cutoff = snapshot.observed_at_ms.saturating_sub(*within_window_ms);
            let max_ts = snapshot.observed_at_ms.saturating_add(60_000);
            let mut count = 0_usize;
            let mut cand_actor = String::new();
            let mut cand_target = String::new();
            for sig in &snapshot.activity_signals {
                if sig.kind == *kind
                    && sig.anomaly_score_x100 >= *min_anomaly_score_x100
                    && sig.event_time_ms >= cutoff
                    && sig.event_time_ms <= max_ts
                {
                    count += 1;
                    if cand_actor.is_empty() {
                        cand_actor = sig.actor_id.clone();
                    }
                    if cand_target.is_empty() {
                        cand_target = sig.target_node_id.clone();
                    }
                }
            }
            if count >= *min_count {
                if matched_actor.is_empty() {
                    *matched_actor = cand_actor;
                }
                if matched_target.is_empty() {
                    *matched_target = cand_target;
                }
                true
            } else {
                false
            }
        }
        ThreatPredicateNode::NodeKindMatches {
            kind,
            require_public_exposure,
            require_local_auth,
        } => {
            for n in &snapshot.nodes {
                if n.kind == *kind
                    && (!*require_public_exposure
                        || n.is_internet_exposed
                        || n.public_network_access_enabled)
                    && (!*require_local_auth || n.local_auth_enabled)
                {
                    if matched_target.is_empty() {
                        *matched_target = n.node_id.clone();
                    }
                    return true;
                }
            }
            false
        }
        ThreatPredicateNode::ArmResourceTypePresent { arm_resource_type } => {
            let needle = arm_resource_type.trim().to_ascii_lowercase();
            for n in &snapshot.nodes {
                if n.resource_type.trim().to_ascii_lowercase() == needle {
                    if matched_target.is_empty() {
                        *matched_target = n.node_id.clone();
                    }
                    return true;
                }
            }
            false
        }
        ThreatPredicateNode::EdgeRelationPresent { relation } => {
            for e in &snapshot.edges {
                if e.relation == *relation {
                    if matched_target.is_empty() {
                        *matched_target = e.to.clone();
                    }
                    return true;
                }
            }
            false
        }
        ThreatPredicateNode::KillchainStageCountAtLeast {
            min_distinct_stages,
        } => {
            let mut stages = BTreeSet::new();
            for sig in &snapshot.activity_signals {
                if let Some(st) = killchain_stage_for_signal(sig.kind) {
                    stages.insert(st);
                }
            }
            let total = stages
                .len()
                .max(snapshot.breakout_horizon.distinct_killchain_stages_30m);
            total >= *min_distinct_stages
        }
    }
}

fn is_inhibited_by_unless(
    inhibitors: &[UnlessInhibitorKind],
    snapshot: &SubscriptionSecuritySnapshot,
    matched_actor: &str,
    matched_target: &str,
) -> bool {
    for inh in inhibitors {
        match inh {
            UnlessInhibitorKind::TrustedAzureBackupActor => {
                if !matched_actor.is_empty() && is_trusted_azure_backup_actor(matched_actor) {
                    return true;
                }
            }
            UnlessInhibitorKind::SignedCiCdPipeline => {
                let all_signed = !snapshot.activity_signals.is_empty()
                    && snapshot
                        .activity_signals
                        .iter()
                        .all(|s| has_verified_signed_cicd_marker(&s.detail));
                if all_signed {
                    return true;
                }
            }
            UnlessInhibitorKind::BudgetApprovedTag => {
                if let Some(node) = snapshot
                    .nodes
                    .iter()
                    .find(|n| n.node_id.eq_ignore_ascii_case(matched_target))
                {
                    if node
                        .tags
                        .get("cost_budget_approved")
                        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                    {
                        return true;
                    }
                }
            }
            UnlessInhibitorKind::ApprovedChangeWindow => {
                if let Some(cw) = &snapshot.active_change_window {
                    let in_time = snapshot.observed_at_ms >= cw.starts_at_ms
                        && snapshot.observed_at_ms <= cw.ends_at_ms;
                    if in_time {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Deterministically evaluates a validated `DeclarativeThreatPatternAst` in O(N) time.
pub fn evaluate_declarative_pattern_ast(
    ast: &DeclarativeThreatPatternAst,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Result<Option<DeclarativePatternMatch>, &'static str> {
    ast.validate()?;
    let mut matched_actor = String::new();
    let mut matched_target = String::new();
    if !eval_node(
        &ast.root_predicate,
        snapshot,
        &mut matched_actor,
        &mut matched_target,
    ) {
        return Ok(None);
    }
    if matched_actor.is_empty() {
        matched_actor = String::from("subscription-posture");
    }
    if matched_target.is_empty() {
        matched_target = snapshot.subscription_id.clone();
    }
    if is_inhibited_by_unless(
        &ast.unless_inhibitors,
        snapshot,
        &matched_actor,
        &matched_target,
    ) {
        return Ok(None);
    }
    Ok(Some(DeclarativePatternMatch {
        pattern_id: ast.pattern_id.clone(),
        severity: ast.severity,
        matched_actor_id: matched_actor.clone(),
        matched_target_id: matched_target.clone(),
        matched_mitre: ast.mitre_techniques.clone(),
        recommended_action_type: ast.recommended_action_type.clone(),
        summary_en: format!(
            "[DYNAMIC AST {}] {} on `{}` by `{}`",
            ast.pattern_id, ast.title_en, matched_target, matched_actor
        ),
        summary_ko: format!(
            "[동적 온톨로지 패턴 {}] `{}`에서 `{}`의 {} 탐지",
            ast.pattern_id, matched_target, matched_actor, ast.title_ko
        ),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::{
        ActivitySignalKind, SecurityActivitySignal, SecurityNode, SecurityNodeKind,
    };
    use fdai_contracts::threat_pattern_ast::THREAT_PATTERN_AST_SCHEMA_VERSION;

    #[test]
    fn evaluates_valid_declarative_ast_honors_unless_inhibitor_and_rejects_hallucinated_ast() {
        let now = 1_760_000_000_000_i64;
        let ast = DeclarativeThreatPatternAst {
            schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
            pattern_id: String::from("ti-ast-rsv-cmk"),
            title_en: String::from("Backup vault CMK tamper"),
            title_ko: String::from("복구 볼트 CMK 변조"),
            severity: AttackPathSeverity::Critical,
            mitre_techniques: vec![String::from("T1486")],
            recommended_action_type: String::from("remediate.enable-purge-protection"),
            root_predicate: ThreatPredicateNode::All {
                children: vec![
                    ThreatPredicateNode::ArmResourceTypePresent {
                        arm_resource_type: String::from("Microsoft.RecoveryServices/vaults"),
                    },
                    ThreatPredicateNode::SignalCountAtLeast {
                        kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
                        min_count: 1,
                        within_window_ms: 600_000,
                        min_anomaly_score_x100: 400,
                    },
                ],
            },
            unless_inhibitors: vec![UnlessInhibitorKind::TrustedAzureBackupActor],
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            provenance_sources: Vec::new(),
        };

        let mut snap = SubscriptionSecuritySnapshot::new("sub-ast-1", now);
        snap.nodes.push(SecurityNode::hardened_default(
            "rsv-prod",
            SecurityNodeKind::StorageAccount,
            "Microsoft.RecoveryServices/vaults",
            "rg-bak",
            "rsv-prod",
        ));
        snap.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("sig-1"),
            event_time_ms: now - 5_000,
            actor_id: String::from("spn-attacker"),
            target_node_id: String::from("rsv-prod"),
            kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
            anomaly_score_x100: 510,
            detail: String::from("CMK swapped"),
        });

        let hit = evaluate_declarative_pattern_ast(&ast, &snap)
            .expect("valid ast")
            .expect("should match attacker");
        assert_eq!(hit.pattern_id, "ti-ast-rsv-cmk");

        // TrustedAzureBackupActor inhibitor suppresses false positive!
        snap.activity_signals[0].actor_id = String::from("AzureBackup");
        assert!(evaluate_declarative_pattern_ast(&ast, &snap)
            .expect("valid ast")
            .is_none());

        // Hallucinated ARM type fails closed!
        let mut bad = ast;
        bad.root_predicate = ThreatPredicateNode::ArmResourceTypePresent {
            arm_resource_type: String::from("Microsoft.Fake/quantum"),
        };
        assert!(evaluate_declarative_pattern_ast(&bad, &snap).is_err());
    }

    #[test]
    fn round4_ast_rejects_negated_signed_cicd_bypass_and_prevents_any_attribution_pollution() {
        assert!(has_verified_signed_cicd_marker("verified signed_cicd_pipeline=true"));
        assert!(has_verified_signed_cicd_marker("signed_cicd_pipeline"));
        assert!(!has_verified_signed_cicd_marker("unsigned_cicd_pipeline"));
        assert!(!has_verified_signed_cicd_marker("not_signed_cicd_pipeline"));
        assert!(!has_verified_signed_cicd_marker("signed_cicd_pipeline=false"));
        assert!(!has_verified_signed_cicd_marker("{\"signed_cicd_pipeline\": false}"));

        // First failing child in Any must NOT pollute matched_actor with AzureBackup and suppress
        // a real attacker matched by the second child!
        let now = 1_760_000_000_000_i64;
        let ast = DeclarativeThreatPatternAst {
            schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
            pattern_id: String::from("ti-ast-any-attr"),
            title_en: String::from("Any branch attribution isolation"),
            title_ko: String::from("Any 분기 귀속 격리"),
            severity: AttackPathSeverity::Critical,
            mitre_techniques: vec![String::from("T1486")],
            recommended_action_type: String::from("remediate.enable-purge-protection"),
            root_predicate: ThreatPredicateNode::Any {
                children: vec![
                    // Requires 3 BackupOrRecoveryNeutralized signals; snapshot only has 1 by AzureBackup -> FAILS
                    ThreatPredicateNode::SignalCountAtLeast {
                        kind: ActivitySignalKind::BackupOrRecoveryNeutralized,
                        min_count: 3,
                        within_window_ms: 600_000,
                        min_anomaly_score_x100: 100,
                    },
                    // Matches 1 CloudCmkOrCryptoTampered by spn-attacker -> SUCCEEDS
                    ThreatPredicateNode::SignalCountAtLeast {
                        kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
                        min_count: 1,
                        within_window_ms: 600_000,
                        min_anomaly_score_x100: 400,
                    },
                ],
            },
            unless_inhibitors: vec![
                UnlessInhibitorKind::TrustedAzureBackupActor,
                UnlessInhibitorKind::SignedCiCdPipeline,
            ],
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            provenance_sources: Vec::new(),
        };
        let mut snap = SubscriptionSecuritySnapshot::new("sub-ast-2", now);
        snap.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("sig-bak"),
            event_time_ms: now - 10_000,
            actor_id: String::from("AzureBackup"),
            target_node_id: String::from("rsv-1"),
            kind: ActivitySignalKind::BackupOrRecoveryNeutralized,
            anomaly_score_x100: 200,
            detail: String::from("unsigned_cicd_pipeline"),
        });
        snap.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("sig-atk"),
            event_time_ms: now - 5_000,
            actor_id: String::from("spn-attacker"),
            target_node_id: String::from("kv-prod"),
            kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
            anomaly_score_x100: 520,
            detail: String::from("signed_cicd_pipeline=false"),
        });
        let hit = evaluate_declarative_pattern_ast(&ast, &snap)
            .expect("valid ast")
            .expect("real attacker in second branch must NOT be suppressed by failing first branch");
        assert_eq!(hit.matched_actor_id, "spn-attacker");
        assert_eq!(hit.matched_target_id, "kv-prod");
    }
}
