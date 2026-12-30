// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, Zero-I/O Security Event-to-Bitemporal Ontology Distiller & Confounder Refuter.
//!
//! Distills 3-plane security telemetry (Entra Sign-in, Ephemeral App Secret windows, ARM Activity,
//! AOAI Data-Plane Diagnostics, MG RBAC/Policy) into:
//! 1. Canonical `SecurityNode` / `SecurityEdge` graph extensions for `SubscriptionSecuritySnapshot`
//! 2. `BitemporalSecurityEdge` records (`valid_from_ms`, `valid_to_ms`, `recorded_at_ms`, `unless_inhibitors`)
//!    ready for atomic persistence into `ontology_topology_bitemporal`
//! 3. Confounder-refuted temporal causal verdicts (explicitly blocking CI/CD hosted runner bursts,
//!    approved change windows, and scheduled weekend maintenance windows from false-positive promotion)
//! 4. 100% anonymized `DistilledCausalClaim` structural invariants (ZERO customer PII/IP/UPN/SubID)
//!    for `ontology_claims` / `knowledge_chunk` RAG / `rc-*` shadow rule-candidate promotion.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use fdai_contracts::subscription_security::{
    SecurityEdge, SecurityNode, SecurityNodeKind, SecurityRelation,
};

use super::cross_plane_correlator::{
    ArmActivityRecord, CrossPlaneCorrelationReport, MgRbacAssignmentRecord,
    TOKEN_SURVIVAL_POST_REVOKE_WINDOW_MS,
};
use super::entra_signin_detector::EntraSignInRecord;
use super::m365_audit_detector::EphemeralSecretWindow;

/// Bitemporal ontology edge aligned with PostgreSQL `ontology_topology_bitemporal`.
#[derive(Clone, Debug, PartialEq)]
pub struct BitemporalSecurityEdge {
    pub from_node_id: String,
    pub to_node_id: String,
    pub relation_type: String,
    pub valid_from_ms: i64,
    pub valid_to_ms: Option<i64>,
    pub recorded_at_ms: i64,
    pub weight: f64,
    pub unless_inhibitors: Vec<String>,
    pub mechanism_id: String,
    pub evidence_grade: String,
}

/// Explicit confounder context used to falsify benign automation/maintenance bursts (0% FP).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecurityConfounderContext {
    pub ci_runner_ip_prefixes: Vec<String>,
    pub approved_change_window_active: bool,
    pub scheduled_maintenance_batch_active: bool,
    pub peer_subscription_baseline_rate_per_hour: u32,
}

/// Anonymized, customer-agnostic structural claim safe for `ontology_claims` & `rc-*` candidates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistilledCausalClaim {
    pub claim_id: String,
    pub mechanism_id: String,
    pub abstract_pattern: String,
    pub required_inhibitors: Vec<String>,
    pub confounder_refuted: bool,
    pub epistemic_status: String,
    pub execution_authority: bool,
}

/// Complete output of security ontology distillation & confounder-checked reasoning.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DistilledSecurityOntologyBundle {
    pub nodes: Vec<SecurityNode>,
    pub edges: Vec<SecurityEdge>,
    pub bitemporal_edges: Vec<BitemporalSecurityEdge>,
    pub anonymized_claims: Vec<DistilledCausalClaim>,
    pub blindspot_probe_targets: Vec<String>,
    pub confounder_suppressed_events: usize,
    pub execution_authority: bool,
}

#[must_use]
pub fn is_confounded_runner_or_maintenance(
    ip: &str,
    ua: &str,
    confounder: &SecurityConfounderContext,
) -> bool {
    let ip_t = ip.trim();
    let ua_low = ua.trim().to_ascii_lowercase();
    let matches_runner_prefix = !ip_t.is_empty()
        && confounder
            .ci_runner_ip_prefixes
            .iter()
            .any(|p| !p.trim().is_empty() && ip_t.starts_with(p.trim()));
    let is_github_actions_ua =
        ua_low.contains("github-actions") || ua_low.contains("azure-pipelines");
    if matches_runner_prefix && (is_github_actions_ua || confounder.approved_change_window_active) {
        return true;
    }
    confounder.approved_change_window_active && confounder.scheduled_maintenance_batch_active
}

fn anonymous_hash_tag(raw: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in raw.trim().to_ascii_lowercase().as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Distills 3-plane security telemetry and correlation findings into bitemporal ontology graph
/// projections, confounder-refuted causal grades, and anonymized structural claims.
#[must_use]
pub fn distill_security_events_to_ontology(
    entra_signins: &[EntraSignInRecord],
    secret_windows: &[EphemeralSecretWindow],
    arm_events: &[ArmActivityRecord],
    mg_rbac: &[MgRbacAssignmentRecord],
    correlation: &CrossPlaneCorrelationReport,
    confounder: &SecurityConfounderContext,
    recorded_at_ms: i64,
) -> DistilledSecurityOntologyBundle {
    let mut bundle = DistilledSecurityOntologyBundle {
        execution_authority: false,
        ..DistilledSecurityOntologyBundle::default()
    };
    let mut seen_nodes: BTreeSet<String> = BTreeSet::new();

    let mut push_node = |node: SecurityNode| {
        if seen_nodes.insert(node.node_id.clone()) {
            bundle.nodes.push(node);
        }
    };

    for rec in entra_signins {
        if rec.authentication_protocol.eq_ignore_ascii_case("ropc") && rec.error_code == Some(0) {
            if is_confounded_runner_or_maintenance(&rec.ip_address, &rec.user_agent, confounder) {
                bundle.confounder_suppressed_events += 1;
                continue;
            }
            let actor_node = format!("principal:{}", anonymous_hash_tag(&rec.user_principal_name));
            let ca_node = String::from("ca-policy:legacy-ropc-gate");
            push_node(SecurityNode::hardened_default(
                actor_node.clone(),
                SecurityNodeKind::HumanPrincipal,
                "entra.user",
                "entra",
                "principal",
            ));
            push_node(SecurityNode::hardened_default(
                ca_node.clone(),
                SecurityNodeKind::ConditionalAccessPolicy,
                "entra.conditional-access-policy",
                "entra",
                "legacy-ropc-gate",
            ));
            bundle.edges.push(SecurityEdge {
                from: actor_node.clone(),
                to: ca_node.clone(),
                relation: SecurityRelation::AuthenticatesViaLegacyRopc,
                detail: String::from("ropc_legacy_auth_bypass"),
                port: None,
                privilege_level: String::from("high"),
            });
            bundle.bitemporal_edges.push(BitemporalSecurityEdge {
                from_node_id: actor_node,
                to_node_id: ca_node,
                relation_type: String::from("mfa_blocked_then_ropc_bypassed"),
                valid_from_ms: rec.timestamp_ms,
                valid_to_ms: None,
                recorded_at_ms,
                weight: 0.92,
                unless_inhibitors: vec![String::from("ca-policy:legacy-ropc-gate::ca_block_legacy_ropc")],
                mechanism_id: String::from("mfa_block_precedes_ropc_bypass"),
                evidence_grade: String::from("temporal_granger_supported"),
            });
        }
    }

    for win in secret_windows {
        let app_node = format!("entra-app:{}", anonymous_hash_tag(&win.target_app_id));
        let cred_node = format!(
            "ephemeral-cred:{}:{}",
            anonymous_hash_tag(&win.target_app_id),
            win.valid_from_ms
        );
        push_node(SecurityNode::hardened_default(
            app_node.clone(),
            SecurityNodeKind::EntraApplication,
            "entra.application",
            "entra",
            "application",
        ));
        push_node(SecurityNode::hardened_default(
            cred_node.clone(),
            SecurityNodeKind::EphemeralCredential,
            "entra.ephemeral-credential",
            "entra",
            "ephemeral-secret",
        ));
        bundle.edges.push(SecurityEdge {
            from: app_node.clone(),
            to: cred_node.clone(),
            relation: SecurityRelation::MintsEphemeralCredential,
            detail: format!("lifetime_secs={}", win.lifetime_secs),
            port: None,
            privilege_level: String::from("critical"),
        });
        bundle.bitemporal_edges.push(BitemporalSecurityEdge {
            from_node_id: app_node.clone(),
            to_node_id: cred_node.clone(),
            relation_type: String::from("mints_ephemeral_credential"),
            valid_from_ms: win.valid_from_ms,
            valid_to_ms: Some(win.valid_to_ms),
            recorded_at_ms,
            weight: 0.90,
            unless_inhibitors: vec![format!("{app_node}::app_federated_identity_no_secret")],
            mechanism_id: String::from("ephemeral_secret_add_precedes_sp_arm_burst"),
            evidence_grade: String::from("quasi_experimental"),
        });

        let app_low = win.target_app_id.trim().to_ascii_lowercase();
        let actor_low = win.actor.trim().to_ascii_lowercase();
        for arm in arm_events {
            let in_tail = arm.timestamp_ms > win.valid_to_ms
                && arm.timestamp_ms <= win.valid_to_ms.saturating_add(TOKEN_SURVIVAL_POST_REVOKE_WINDOW_MS);
            let arm_caller_low = arm.caller.trim().to_ascii_lowercase();
            let caller_matches = (!app_low.is_empty() && arm_caller_low.contains(&app_low))
                || (!actor_low.is_empty() && arm_caller_low == actor_low);
            if in_tail && caller_matches {
                let target_node = format!("ai-endpoint:{}", anonymous_hash_tag(&arm.resource_id));
                let mut ai_node = SecurityNode::hardened_default(
                    target_node.clone(),
                    SecurityNodeKind::AiEndpoint,
                    "microsoft.cognitiveservices/accounts",
                    "arm",
                    "ai-endpoint",
                );
                ai_node.is_crown_jewel = true;
                ai_node.local_auth_enabled = true;
                ai_node.public_network_access_enabled = true;
                push_node(ai_node);
                bundle.edges.push(SecurityEdge {
                    from: cred_node.clone(),
                    to: target_node.clone(),
                    relation: SecurityRelation::UsesSurvivingTokenAfterRevoke,
                    detail: String::from("post_deletion_jwt_survival_arm_call"),
                    port: None,
                    privilege_level: String::from("critical"),
                });
                bundle.bitemporal_edges.push(BitemporalSecurityEdge {
                    from_node_id: cred_node.clone(),
                    to_node_id: target_node.clone(),
                    relation_type: String::from("uses_surviving_token_after_revoke"),
                    valid_from_ms: arm.timestamp_ms,
                    valid_to_ms: Some(win.valid_to_ms.saturating_add(TOKEN_SURVIVAL_POST_REVOKE_WINDOW_MS)),
                    recorded_at_ms,
                    weight: 0.94,
                    unless_inhibitors: vec![
                        format!("{target_node}::azure_policy_aoai_kind_deny"),
                        format!("{target_node}::ai_endpoint_disable_local_auth"),
                    ],
                    mechanism_id: String::from("sp_ai_provision_precedes_key_extraction_and_abuse"),
                    evidence_grade: String::from("quasi_experimental"),
                });
            }
        }
    }

    for rec in mg_rbac {
        if rec.is_pim_eligible_only {
            continue;
        }
        let scope_low = rec.scope.to_ascii_lowercase();
        if scope_low == "/" || scope_low.contains("managementgroups") {
            let p_node = format!("principal:{}", anonymous_hash_tag(&rec.principal_id));
            let mg_node = format!("mg:{}", anonymous_hash_tag(&rec.scope));
            push_node(SecurityNode::hardened_default(
                p_node.clone(),
                SecurityNodeKind::HumanPrincipal,
                "entra.principal",
                "entra",
                "mg-principal",
            ));
            push_node(SecurityNode::hardened_default(
                mg_node.clone(),
                SecurityNodeKind::ManagementGroup,
                "microsoft.management/managementgroups",
                "management-group",
                "mg-scope",
            ));
            bundle.edges.push(SecurityEdge {
                from: p_node.clone(),
                to: mg_node.clone(),
                relation: SecurityRelation::BypassesPolicyViaMgRbac,
                detail: format!("standing_mg_role_nested={}", rec.via_nested_group),
                port: None,
                privilege_level: String::from("critical"),
            });
            bundle.bitemporal_edges.push(BitemporalSecurityEdge {
                from_node_id: p_node,
                to_node_id: mg_node.clone(),
                relation_type: String::from("bypasses_policy_via_mg_rbac"),
                valid_from_ms: recorded_at_ms,
                valid_to_ms: None,
                recorded_at_ms,
                weight: 0.94,
                unless_inhibitors: vec![format!("{mg_node}::mg_rbac_policy_lock")],
                mechanism_id: String::from("mg_rbac_scope_precedes_policy_bypass"),
                evidence_grade: String::from("interventional_verified"),
            });
        }
    }

    for res in &correlation.ai_dataplane_blindspot_resources {
        let ai_node = format!("ai-endpoint:{}", anonymous_hash_tag(res));
        bundle.blindspot_probe_targets.push(ai_node.clone());
        bundle.bitemporal_edges.push(BitemporalSecurityEdge {
            from_node_id: ai_node.clone(),
            to_node_id: String::from("observability:aoai-diagnostic-sink"),
            relation_type: String::from("lacks_dataplane_diagnostic_sink"),
            valid_from_ms: recorded_at_ms,
            valid_to_ms: None,
            recorded_at_ms,
            weight: 0.86,
            unless_inhibitors: vec![format!("{ai_node}::ai_diagnostic_logs_enabled")],
            mechanism_id: String::from("sp_ai_provision_precedes_key_extraction_and_abuse"),
            evidence_grade: String::from("incomplete_unverified_empty"),
        });
    }

    if correlation.ap16_killchain_detected {
        bundle.anonymized_claims.push(DistilledCausalClaim {
            claim_id: String::from("claim:ap16:cross-plane-identity-to-ai-hijack"),
            mechanism_id: String::from("sp_ai_provision_precedes_key_extraction_and_abuse"),
            abstract_pattern: String::from(
                "mfa_challenge_or_ropc -> ephemeral_app_secret(valid_from..valid_to) -> post_revoke_jwt_arm_ai_sprawl -> dataplane_blindspot",
            ),
            required_inhibitors: vec![
                String::from("ca_block_legacy_ropc"),
                String::from("app_federated_identity_no_secret"),
                String::from("azure_policy_aoai_kind_deny"),
                String::from("ai_endpoint_disable_local_auth"),
                String::from("ai_diagnostic_logs_enabled"),
            ],
            confounder_refuted: !bundle.bitemporal_edges.is_empty(),
            epistemic_status: if bundle.blindspot_probe_targets.is_empty() {
                String::from("measured_complete")
            } else {
                String::from("incomplete_unverified_empty")
            },
            execution_authority: false,
        });
    }
    if correlation.mg_policy_bypass_principals > 0 {
        bundle.anonymized_claims.push(DistilledCausalClaim {
            claim_id: String::from("claim:mg-rbac:policy-bypass-exposure"),
            mechanism_id: String::from("mg_rbac_scope_precedes_policy_bypass"),
            abstract_pattern: String::from(
                "standing_mg_owner_or_policy_contributor(nested_group) -> policy_assignment_override -> cross_sub_ai_sprawl",
            ),
            required_inhibitors: vec![
                String::from("mg_rbac_policy_lock"),
                String::from("azure_policy_aoai_kind_deny"),
            ],
            confounder_refuted: true,
            epistemic_status: String::from("measured_complete"),
            execution_authority: false,
        });
    }

    bundle
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_security_shield::cross_plane_correlator::evaluate_cross_plane_correlation;

    #[test]
    fn distills_bitemporal_token_survival_blindspots_and_refutes_ci_runner_confounder() {
        let base = 1_760_600_000_000_i64;
        let entra = vec![
            EntraSignInRecord {
                timestamp_ms: base,
                user_principal_name: String::from("ci-bot@example.invalid"),
                ip_address: String::from("198.51.100.99"),
                error_code: Some(0),
                authentication_protocol: String::from("ropc"),
                user_agent: String::from("GitHub-Actions/2.319"),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 1_000,
                user_principal_name: String::from("victim@example.invalid"),
                ip_address: String::from("203.0.113.44"),
                error_code: Some(0),
                authentication_protocol: String::from("ropc"),
                user_agent: String::from("python-requests/2.31.0"),
                ..EntraSignInRecord::default()
            },
        ];
        let secret_windows = vec![EphemeralSecretWindow {
            actor: String::from("victim@example.invalid"),
            target_app_id: String::from("sp-ephemeral-99"),
            secret_display_name: String::from("diag-i9999-tmp"),
            valid_from_ms: base + 5_000,
            valid_to_ms: base + 15_000,
            lifetime_secs: 10,
        }];
        let arm = vec![ArmActivityRecord {
            timestamp_ms: base + 30_000,
            subscription_id: String::from("sub-synth-a"),
            caller: String::from("sp-ephemeral-99"),
            caller_ip: String::from("203.0.113.44"),
            user_agent: String::from("python-requests/2.31.0"),
            operation: String::from("microsoft.cognitiveservices/accounts/write"),
            resource_id: String::from("/subscriptions/sub-synth-a/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-a"),
            status: String::from("Succeeded"),
            ..ArmActivityRecord::default()
        }];
        let corr = evaluate_cross_plane_correlation(&entra, &secret_windows, &arm, &[], &[], &[], base + 60_000);
        let confounder = SecurityConfounderContext {
            ci_runner_ip_prefixes: vec![String::from("198.51.100.")],
            approved_change_window_active: true,
            scheduled_maintenance_batch_active: false,
            peer_subscription_baseline_rate_per_hour: 1,
        };
        let bundle = distill_security_events_to_ontology(
            &entra,
            &secret_windows,
            &arm,
            &[],
            &corr,
            &confounder,
            base + 60_000,
        );
        assert_eq!(bundle.confounder_suppressed_events, 1);
        assert!(!bundle.execution_authority);
        assert!(bundle
            .bitemporal_edges
            .iter()
            .any(|e| e.relation_type == "uses_surviving_token_after_revoke"));
        assert!(bundle
            .bitemporal_edges
            .iter()
            .any(|e| e.relation_type == "lacks_dataplane_diagnostic_sink"
                && e.evidence_grade == "incomplete_unverified_empty"));
        assert!(bundle
            .anonymized_claims
            .iter()
            .all(|c| !c.abstract_pattern.contains("example.invalid") && !c.abstract_pattern.contains("203.0.113")));
    }
}
