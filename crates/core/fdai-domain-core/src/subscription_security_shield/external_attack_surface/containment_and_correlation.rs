// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Outside-In login/VPN portal x Entra Conditional Access / spray correlation,
//! sub-5-minute public-exposure-to-containment T0 shadow proposals, and the three
//! governed Entra identity containment ActionType safeguard validators.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::digest::sha256_hex_raw;
use fdai_contracts::external_attack_surface::{
    EasmDetectionDomain, EasmFindingTier, EasmTriageReport,
};
use serde::{Deserialize, Serialize};

use crate::subscription_security_shield::entra_signin_detector::EntraSignInDetectionSummary;

pub const SUB5M_CONTAINMENT_SLA_SECONDS: u64 = 300;
pub const ACTION_REVOKE_ENTRA_SESSIONS: &str = "remediate.revoke-entra-sessions";
pub const ACTION_REMOVE_ROGUE_APP_CREDENTIAL: &str = "remediate.remove-rogue-app-credential";
pub const ACTION_BLOCK_CA_NAMED_LOCATION: &str = "remediate.block-ca-named-location";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraConditionalAccessPosture {
    pub tenant_id: String,
    pub mfa_enforced_all_users: bool,
    pub legacy_auth_blocked: bool,
    pub vpn_app_covered_by_ca: bool,
    pub named_location_blocklist_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalPortalEntraCorrelation {
    pub correlation_id: String,
    pub host: String,
    pub url: String,
    pub domain: EasmDetectionDomain,
    pub tier: EasmFindingTier,
    pub compound_roi_score: u8,
    pub severity: String,
    pub recommended_action_type: String,
    pub active_spray_detected: bool,
    pub ca_gap_reasons: Vec<String>,
    pub rationale_ko: String,
    pub rationale_en: String,
}

/// Correlates Outside-In discovered login/VPN portals (`EASM-02`) with Entra Conditional Access
/// enforcement posture and Entra sign-in spray telemetry (`spray_ips_detected` +
/// `distributed_spray_waves`) to surface high-ROI identity attack paths.
#[must_use]
pub fn correlate_external_portals_with_entra(
    triage: &EasmTriageReport,
    ca_posture: &EntraConditionalAccessPosture,
    signin_summary: &EntraSignInDetectionSummary,
) -> Vec<ExternalPortalEntraCorrelation> {
    let active_spray = signin_summary.spray_ips_detected > 0
        || signin_summary.distributed_spray_waves > 0
        || signin_summary.high_risk_compromises > 0;

    let mut out = Vec::new();
    for item in &triage.assessments {
        if item.domain != EasmDetectionDomain::RemoteAccessLoginVpn {
            continue;
        }
        let mut gaps = Vec::new();
        if !ca_posture.mfa_enforced_all_users {
            gaps.push(String::from("mfa_not_enforced_all_users"));
        }
        if !ca_posture.legacy_auth_blocked {
            gaps.push(String::from("legacy_auth_not_blocked"));
        }
        if !ca_posture.vpn_app_covered_by_ca {
            gaps.push(String::from("vpn_portal_missing_ca_policy"));
        }
        if gaps.is_empty() && !active_spray {
            continue;
        }

        let boost: u8 = if active_spray && !gaps.is_empty() {
            15
        } else if active_spray {
            10
        } else {
            6
        };
        let compound_roi = item.attacker_roi_score.saturating_add(boost).min(100);
        let severity = if compound_roi >= 90 || (active_spray && !gaps.is_empty()) {
            String::from("critical")
        } else {
            String::from("high")
        };
        let recommended_action_type = if signin_summary.high_risk_compromises > 0 {
            String::from(ACTION_REVOKE_ENTRA_SESSIONS)
        } else if active_spray {
            String::from(ACTION_BLOCK_CA_NAMED_LOCATION)
        } else {
            String::from("remediate.restrict-network-access")
        };

        let target_label = if !item.host.is_empty() {
            item.host.as_str()
        } else {
            item.ip.as_str()
        };
        let cid_seed = format!(
            "portal-entra|{}|{}|{}",
            ca_posture.tenant_id, target_label, item.url
        );
        let correlation_id = format!("corr-entra-{}", &sha256_hex_raw(cid_seed.as_bytes())[..16]);

        let rationale_ko = format!(
            "외부 노출 로그인/VPN 포털({target_label})이 Entra 조건부 액세스 공백({}) 또는 활성 패스워드 스프레이(단일IP {}건, 분산 {}파동)와 교차 상관되었습니다.",
            if gaps.is_empty() {
                String::from("없음")
            } else {
                gaps.join(", ")
            },
            signin_summary.spray_ips_detected,
            signin_summary.distributed_spray_waves
        );
        let rationale_en = format!(
            "Externally exposed login/VPN portal ({target_label}) correlated with Entra Conditional Access gaps ({}) or active password spray (per-IP {}, distributed waves {}).",
            if gaps.is_empty() {
                String::from("none")
            } else {
                gaps.join(", ")
            },
            signin_summary.spray_ips_detected,
            signin_summary.distributed_spray_waves
        );

        out.push(ExternalPortalEntraCorrelation {
            correlation_id,
            host: item.host.clone(),
            url: item.url.clone(),
            domain: item.domain,
            tier: item.tier,
            compound_roi_score: compound_roi,
            severity,
            recommended_action_type,
            active_spray_detected: active_spray,
            ca_gap_reasons: gaps,
            rationale_ko,
            rationale_en,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.compound_roi_score));
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmPublicExposureDelta {
    pub neutral_resource_id: String,
    pub scope_prefix: String,
    pub change_type: String,
    pub change_time_iso: String,
    pub detected_latency_secs: u64,
    pub public_access_enabled: bool,
    pub exposed_ports: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowContainmentProposal {
    pub proposal_id: String,
    pub autonomy_mode: String,
    pub target_resource_id: String,
    pub scope_prefix: String,
    pub action_type: String,
    pub within_sub5m_sla: bool,
    pub detected_latency_secs: u64,
    pub logical_target_lock_key: String,
    pub idempotency_key: String,
    pub blast_radius_cap: u16,
    pub stop_condition: String,
    pub rollback_contract: String,
    pub requires_dry_run: bool,
    pub requires_two_phase_audit: bool,
    pub requires_external_effect_verification: bool,
    pub rationale_ko: String,
    pub rationale_en: String,
}

/// Ports of remote access and databases.
pub const HIGH_RISK_DELTA_PORTS: &[u16] = &[22, 23, 445, 1433, 3306, 3389, 5432, 6379, 9200, 27017];

fn is_public_exposure_resource(neutral_resource_id: &str) -> bool {
    let low = neutral_resource_id.to_ascii_lowercase();
    [
        "networksecuritygroups",
        "azurefirewalls",
        "firewallpolicies",
        "publicipaddresses",
        "storageaccounts",
        "keyvault",
        "dbforpostgresql",
        "sql/servers",
        "applicationgateways",
        "frontdoor",
        "managedclusters",
        "containerregistries",
    ]
    .iter()
    .any(|needle| low.contains(needle))
}

/// Takes resources whose settings prove that the internet can reach them and generates shadow-mode T0
/// containment proposals equipped with all seven FDAI safeguards and post-action external
/// verification requirements.
#[must_use]
pub fn propose_sub5m_exposure_containment(
    deltas: &[ArmPublicExposureDelta],
) -> Vec<ShadowContainmentProposal> {
    let mut proposals = Vec::new();
    for d in deltas {
        if d.change_type.eq_ignore_ascii_case("delete") {
            continue;
        }
        let mut risky_ports: Vec<u16> = d
            .exposed_ports
            .iter()
            .copied()
            .filter(|p| HIGH_RISK_DELTA_PORTS.contains(p))
            .collect();
        risky_ports.sort_unstable();
        risky_ports.dedup();
        let eligible_resource = is_public_exposure_resource(&d.neutral_resource_id);
        if !eligible_resource && risky_ports.is_empty() && !d.public_access_enabled {
            continue;
        }
        if !d.public_access_enabled && risky_ports.is_empty() {
            continue;
        }

        let action_type = if !risky_ports.is_empty()
            || d.neutral_resource_id
                .to_ascii_lowercase()
                .contains("networksecuritygroups")
            || d.neutral_resource_id
                .to_ascii_lowercase()
                .contains("firewall")
        {
            "remediate.restrict-network-access"
        } else {
            "remediate.disable-public-access"
        };

        let idem_seed = format!(
            "sub5m|{}|{}|{}|{:?}",
            d.neutral_resource_id, action_type, d.change_time_iso, risky_ports
        );
        let idempotency_key = format!("idem-{}", &sha256_hex_raw(idem_seed.as_bytes())[..24]);
        let proposal_id = format!("prop-easm-{}", &sha256_hex_raw(idem_seed.as_bytes())[..16]);
        let within_sla = d.detected_latency_secs <= SUB5M_CONTAINMENT_SLA_SECONDS;

        proposals.push(ShadowContainmentProposal {
            proposal_id,
            autonomy_mode: String::from("shadow"),
            target_resource_id: d.neutral_resource_id.clone(),
            scope_prefix: d.scope_prefix.clone(),
            action_type: String::from(action_type),
            within_sub5m_sla: within_sla,
            detected_latency_secs: d.detected_latency_secs,
            logical_target_lock_key: format!("lock:{}", d.neutral_resource_id),
            idempotency_key,
            blast_radius_cap: 5,
            stop_condition: String::from("dependent_resource_degraded_or_3_provider_errors"),
            rollback_contract: if action_type == "remediate.disable-public-access" {
                String::from("state_forward_only:remediate.enable-public-access")
            } else {
                String::from("restore_previous_nsg_firewall_rule_snapshot")
            },
            requires_dry_run: true,
            requires_two_phase_audit: true,
            requires_external_effect_verification: true,
            rationale_ko: format!(
                "실시간 ARM 변경({}초 지연)에서 공용 노출({})이 감지되어 shadow 모드 {} 격리 제안(7대 안전장치+외부 재확인 포함)을 생성했습니다.",
                d.detected_latency_secs, d.neutral_resource_id, action_type
            ),
            rationale_en: format!(
                "Real-time ARM delta ({}s latency) exposed {} publicly; generated shadow-mode {} containment proposal with all 7 safeguards and external re-probe verification.",
                d.detected_latency_secs, d.neutral_resource_id, action_type
            ),
        });
    }
    proposals
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntraContainmentActionKind {
    RevokeEntraSessions,
    RemoveRogueAppCredential,
    BlockCaNamedLocation,
}

impl EntraContainmentActionKind {
    #[must_use]
    pub fn action_type_name(self) -> &'static str {
        match self {
            Self::RevokeEntraSessions => ACTION_REVOKE_ENTRA_SESSIONS,
            Self::RemoveRogueAppCredential => ACTION_REMOVE_ROGUE_APP_CREDENTIAL,
            Self::BlockCaNamedLocation => ACTION_BLOCK_CA_NAMED_LOCATION,
        }
    }

    /// Hard catalog blast-radius ceiling that callers cannot self-override.
    #[must_use]
    pub const fn catalog_max_blast_radius(self) -> u16 {
        match self {
            Self::RevokeEntraSessions => 5,
            Self::RemoveRogueAppCredential => 3,
            Self::BlockCaNamedLocation => 5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraContainmentSafeguardBundle {
    pub kind: EntraContainmentActionKind,
    pub target_object_id: String,
    pub autonomy_mode: String,
    pub human_approver_id: String,
    pub executor_identity_id: String,
    pub stop_condition: String,
    pub rollback_contract: String,
    pub blast_radius_affected: u16,
    pub max_blast_radius: u16,
    pub dry_run_passed: bool,
    pub logical_target_lock_id: String,
    pub idempotency_key: String,
    pub two_phase_audit_token: String,
}

/// Validates all seven FDAI execution safeguards plus distinct human approver and executor
/// identities before any of the three Entra containment `ActionType`s may advance past shadow mode.
pub fn validate_entra_containment_safeguards(
    bundle: &EntraContainmentSafeguardBundle,
) -> Result<(), String> {
    if bundle.target_object_id.trim().is_empty() {
        return Err(String::from("target_object_id must not be empty"));
    }
    let approver = bundle.human_approver_id.trim();
    let executor = bundle.executor_identity_id.trim();
    if approver.is_empty() || executor.is_empty() {
        return Err(String::from(
            "both human_approver_id and executor_identity_id are mandatory",
        ));
    }
    if approver.eq_ignore_ascii_case(executor) {
        return Err(String::from(
            "human_approver_id and executor_identity_id must remain strictly distinct",
        ));
    }
    if bundle.stop_condition.trim().is_empty() {
        return Err(String::from("stop_condition is mandatory"));
    }
    if bundle.rollback_contract.trim().is_empty() {
        return Err(String::from("tested rollback_contract is mandatory"));
    }
    let effective_cap = bundle
        .max_blast_radius
        .min(bundle.kind.catalog_max_blast_radius());
    if bundle.blast_radius_affected == 0 || bundle.blast_radius_affected > effective_cap {
        return Err(format!(
            "blast_radius_affected ({}) exceeds allowed cap ({})",
            bundle.blast_radius_affected, effective_cap
        ));
    }
    if !bundle.dry_run_passed {
        return Err(String::from(
            "successful dry-run receipt is required before Entra containment execution",
        ));
    }
    if bundle.logical_target_lock_id.trim().is_empty() {
        return Err(String::from("logical_target_lock_id is mandatory"));
    }
    if bundle.idempotency_key.trim().len() < 12 {
        return Err(String::from(
            "stable idempotency_key (>= 12 chars) is mandatory",
        ));
    }
    if bundle.two_phase_audit_token.trim().is_empty() {
        return Err(String::from("two_phase_audit_token is mandatory"));
    }
    if !matches!(
        bundle.autonomy_mode.trim(),
        "shadow" | "enforce_hil" | "dev_full_authority_scoped"
    ) {
        return Err(format!(
            "unsupported autonomy_mode '{}' for governed Entra containment",
            bundle.autonomy_mode
        ));
    }
    Ok(())
}

/// One shadow-mode dry-run soak trial for a governed Entra containment `ActionType`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowDryRunSoakSample {
    pub sample_id: String,
    pub bundle: EntraContainmentSafeguardBundle,
    pub simulated_graph_latency_ms: u32,
    pub dry_run_diff_verified: bool,
    pub rollback_dry_run_verified: bool,
    pub observed_at_ms: i64,
}

/// Tamper-evident independent Heimdall external re-probe receipt proving post-remediation
/// exposure closure or HTTP restriction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeimdallExternalReprobeReceipt {
    pub verifier_agent: String,
    pub action_type: String,
    pub effect: fdai_contracts::external_attack_surface::ExternalEffectVerificationReceipt,
    pub receipt_digest: String,
}

/// Fail-closed shadow soak promotion evaluation for a governed Entra containment `ActionType`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowSoakPromotionEvaluation {
    pub action_type: String,
    pub total_samples: usize,
    pub passed_samples: usize,
    pub verified_heimdall_receipts: usize,
    pub eligible_for_promotion: bool,
    pub blocking_reasons: Vec<String>,
}

fn compute_heimdall_reprobe_digest(
    verifier_agent: &str,
    action_type: &str,
    effect: &fdai_contracts::external_attack_surface::ExternalEffectVerificationReceipt,
) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{:?}|{}|{:?}|{:?}|{:?}|{}|{}",
        verifier_agent.trim().to_ascii_lowercase(),
        action_type.trim(),
        effect.action_run_id.trim(),
        effect.target_url.trim(),
        effect.before_reachable,
        effect.before_http_status,
        effect.after_reachable,
        effect.after_http_status,
        effect.before_dhash64,
        effect.after_dhash64,
        effect.containment_verified,
        effect.observed_at_ms,
    );
    fdai_contracts::digest::sha256_hex_raw(canonical.as_bytes())
}

/// Builds a tamper-evident Heimdall external re-probe verification receipt for an executed
/// or shadow-tested containment action.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn build_heimdall_external_reprobe_receipt(
    kind: EntraContainmentActionKind,
    action_run_id: &str,
    target_url: &str,
    before_reachable: bool,
    before_http_status: Option<u16>,
    after_reachable: bool,
    after_http_status: Option<u16>,
    before_dhash64: Option<u64>,
    after_dhash64: Option<u64>,
    observed_at_ms: i64,
) -> HeimdallExternalReprobeReceipt {
    let effect = crate::subscription_security_shield::external_attack_surface::triage_and_reconcile::verify_external_containment_effect(
        action_run_id,
        target_url,
        before_reachable,
        before_http_status,
        after_reachable,
        after_http_status,
        before_dhash64,
        after_dhash64,
        observed_at_ms,
    );
    let verifier_agent = String::from("heimdall");
    let action_type = String::from(kind.action_type_name());
    let receipt_digest = compute_heimdall_reprobe_digest(&verifier_agent, &action_type, &effect);
    HeimdallExternalReprobeReceipt {
        verifier_agent,
        action_type,
        effect,
        receipt_digest,
    }
}

/// Verifies a `HeimdallExternalReprobeReceipt` for agent identity, digest integrity, and
/// positive containment effect.
#[must_use]
pub fn verify_heimdall_reprobe_receipt_integrity(
    receipt: &HeimdallExternalReprobeReceipt,
    expected_kind: EntraContainmentActionKind,
) -> bool {
    if !receipt.verifier_agent.eq_ignore_ascii_case("heimdall") {
        return false;
    }
    if receipt.action_type != expected_kind.action_type_name() {
        return false;
    }
    if !receipt.effect.containment_verified {
        return false;
    }
    let expected = compute_heimdall_reprobe_digest(
        &receipt.verifier_agent,
        &receipt.action_type,
        &receipt.effect,
    );
    receipt.receipt_digest == expected
}

/// Evaluates whether a governed Entra containment `ActionType` has satisfied all shadow-mode
/// dry-run soak and independent Heimdall external re-probe prerequisites for promotion review.
/// Fails closed if any safeguard fails, if sample count is below `min_required_samples.max(3)`,
/// or if no tamper-evident verified Heimdall receipt is present.
#[must_use]
pub fn evaluate_entra_shadow_soak_promotion_gate(
    kind: EntraContainmentActionKind,
    samples: &[ShadowDryRunSoakSample],
    reprobe_receipts: &[HeimdallExternalReprobeReceipt],
    min_required_samples: usize,
) -> ShadowSoakPromotionEvaluation {
    let required = min_required_samples.max(3);
    let mut passed_samples = 0usize;
    let mut blocking_reasons: Vec<String> = Vec::new();

    for sample in samples {
        if sample.bundle.kind != kind {
            blocking_reasons.push(format!(
                "sample '{}' targets mismatched action kind '{}'",
                sample.sample_id,
                sample.bundle.kind.action_type_name()
            ));
            continue;
        }
        if sample.bundle.autonomy_mode.trim() != "shadow" {
            blocking_reasons.push(format!(
                "sample '{}' must run in autonomy_mode='shadow' during soak",
                sample.sample_id
            ));
            continue;
        }
        if let Err(err) = validate_entra_containment_safeguards(&sample.bundle) {
            blocking_reasons.push(format!("sample '{}' safeguard rejected: {err}", sample.sample_id));
            continue;
        }
        if !sample.dry_run_diff_verified || !sample.rollback_dry_run_verified {
            blocking_reasons.push(format!(
                "sample '{}' missing dry_run_diff_verified or rollback_dry_run_verified",
                sample.sample_id
            ));
            continue;
        }
        passed_samples += 1;
    }

    if passed_samples < required {
        blocking_reasons.push(format!(
            "insufficient passing shadow soak samples ({passed_samples}/{required})"
        ));
    }

    let verified_heimdall_receipts = reprobe_receipts
        .iter()
        .filter(|r| verify_heimdall_reprobe_receipt_integrity(r, kind))
        .count();
    if verified_heimdall_receipts == 0 {
        blocking_reasons.push(String::from(
            "at least one tamper-evident verified Heimdall external re-probe receipt is required",
        ));
    }

    let eligible_for_promotion =
        blocking_reasons.is_empty() && passed_samples >= required && verified_heimdall_receipts > 0;
    ShadowSoakPromotionEvaluation {
        action_type: String::from(kind.action_type_name()),
        total_samples: samples.len(),
        passed_samples,
        verified_heimdall_receipts,
        eligible_for_promotion,
        blocking_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_security_shield::external_attack_surface::triage_and_reconcile::{
        evaluate_external_surface_observations, AzureInsideOutInventory,
    };
    use fdai_contracts::external_attack_surface::{
        AuthorizationScopePolicy, ExternalSurfaceObservation,
    };

    #[test]
    fn entra_shadow_soak_promotion_gate_enforces_safeguards_and_heimdall_receipt_integrity() {
        let make_sample = |idx: usize, mode: &str| ShadowDryRunSoakSample {
            sample_id: format!("soak-{idx}"),
            bundle: EntraContainmentSafeguardBundle {
                kind: EntraContainmentActionKind::RevokeEntraSessions,
                target_object_id: format!("user-obj-{idx}"),
                autonomy_mode: String::from(mode),
                human_approver_id: String::from("owner@contoso.example"),
                executor_identity_id: String::from("fdai-executor-sp"),
                stop_condition: String::from("halt on Graph 429/5xx"),
                rollback_contract: String::from("re-issue session after operator verification"),
                blast_radius_affected: 1,
                max_blast_radius: 5,
                dry_run_passed: true,
                logical_target_lock_id: format!("lock-user-{idx}"),
                idempotency_key: format!("idem-revoke-session-{idx:04}"),
                two_phase_audit_token: format!("audit-2pc-{idx:04}"),
            },
            simulated_graph_latency_ms: 140,
            dry_run_diff_verified: true,
            rollback_dry_run_verified: true,
            observed_at_ms: 1_760_000_000_000 + idx as i64 * 1_000,
        };

        let samples = vec![
            make_sample(1, "shadow"),
            make_sample(2, "shadow"),
            make_sample(3, "shadow"),
        ];
        let verified_receipt = build_heimdall_external_reprobe_receipt(
            EntraContainmentActionKind::RevokeEntraSessions,
            "run-001",
            "https://vpn.contoso.example/remote/login",
            true,
            Some(200),
            false,
            None,
            Some(0x1122_3344_5566_7788),
            None,
            1_760_000_010_000,
        );
        let ok_eval = evaluate_entra_shadow_soak_promotion_gate(
            EntraContainmentActionKind::RevokeEntraSessions,
            &samples,
            std::slice::from_ref(&verified_receipt),
            3,
        );
        assert!(ok_eval.eligible_for_promotion, "{ok_eval:?}");
        assert_eq!(ok_eval.passed_samples, 3);
        assert_eq!(ok_eval.verified_heimdall_receipts, 1);

        // Tampered digest or tampered visual dHash64 must fail closed.
        let mut tampered = verified_receipt.clone();
        tampered.receipt_digest = String::from("0000tampered");
        let tampered_eval = evaluate_entra_shadow_soak_promotion_gate(
            EntraContainmentActionKind::RevokeEntraSessions,
            &samples,
            &[tampered],
            3,
        );
        assert!(!tampered_eval.eligible_for_promotion);

        let mut dhash_tampered = verified_receipt.clone();
        dhash_tampered.effect.before_dhash64 = Some(0xDEAD_BEEF);
        assert!(!verify_heimdall_reprobe_receipt_integrity(
            &dhash_tampered,
            EntraContainmentActionKind::RevokeEntraSessions,
        ));

        // Still-reachable external endpoint must fail closed.
        let unverified = build_heimdall_external_reprobe_receipt(
            EntraContainmentActionKind::RevokeEntraSessions,
            "run-002",
            "https://vpn.contoso.example/remote/login",
            true,
            Some(200),
            true,
            Some(200),
            None,
            None,
            1_760_000_020_000,
        );
        let unverified_eval = evaluate_entra_shadow_soak_promotion_gate(
            EntraContainmentActionKind::RevokeEntraSessions,
            &samples,
            &[unverified],
            3,
        );
        assert!(!unverified_eval.eligible_for_promotion);

        // Insufficient samples (< 3) must fail closed.
        let short_eval = evaluate_entra_shadow_soak_promotion_gate(
            EntraContainmentActionKind::RevokeEntraSessions,
            &samples[..2],
            &[verified_receipt],
            3,
        );
        assert!(!short_eval.eligible_for_promotion);
    }

    #[test]
    fn external_portal_correlates_with_entra_ca_gaps_and_distributed_spray() {
        let obs = ExternalSurfaceObservation {
            observation_id: String::from("o-vpn"),
            host: String::from("vpn.contoso.example"),
            url: String::from("https://vpn.contoso.example/login"),
            port: 443,
            page_title: String::from("Corporate SSL VPN Sign In"),
            server_banner: String::from("ssl-vpn"),
            ..Default::default()
        };
        let policy = AuthorizationScopePolicy {
            verified_domains: vec![String::from("contoso.example")],
            ..Default::default()
        };
        let triage = evaluate_external_surface_observations(
            &[obs],
            &AzureInsideOutInventory::default(),
            &policy,
        );

        let ca = EntraConditionalAccessPosture {
            tenant_id: String::from("tenant-demo"),
            mfa_enforced_all_users: false,
            legacy_auth_blocked: false,
            vpn_app_covered_by_ca: false,
            named_location_blocklist_enabled: true,
        };
        let signin = EntraSignInDetectionSummary {
            distributed_spray_waves: 2,
            ..Default::default()
        };
        let corrs = correlate_external_portals_with_entra(&triage, &ca, &signin);
        assert_eq!(corrs.len(), 1);
        assert_eq!(corrs[0].severity, "critical");
        assert!(corrs[0].active_spray_detected);
        assert_eq!(corrs[0].recommended_action_type, ACTION_BLOCK_CA_NAMED_LOCATION);
        assert_eq!(corrs[0].ca_gap_reasons.len(), 3);
    }

    #[test]
    fn sub5m_exposure_containment_and_entra_safeguards_fail_closed() {
        let deltas = vec![ArmPublicExposureDelta {
            neutral_resource_id: String::from("sub-1/rg-prod/networksecuritygroups/nsg-edge"),
            scope_prefix: String::from("sub-1"),
            change_type: String::from("update"),
            change_time_iso: String::from("2026-12-15T10:00:00Z"),
            detected_latency_secs: 42,
            public_access_enabled: true,
            exposed_ports: vec![3389, 5432],
        }];
        let proposals = propose_sub5m_exposure_containment(&deltas);
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].autonomy_mode, "shadow");
        assert!(proposals[0].within_sub5m_sla);
        assert_eq!(proposals[0].action_type, "remediate.restrict-network-access");
        assert!(proposals[0].requires_external_effect_verification);

        let mut bundle = EntraContainmentSafeguardBundle {
            kind: EntraContainmentActionKind::RevokeEntraSessions,
            target_object_id: String::from("user-obj-001"),
            autonomy_mode: String::from("shadow"),
            human_approver_id: String::from("owner@contoso.example"),
            executor_identity_id: String::from("owner@contoso.example"),
            stop_condition: String::from("graph_api_5xx_streak_3"),
            rollback_contract: String::from("reissue_verified_interactive_session"),
            blast_radius_affected: 1,
            max_blast_radius: 5,
            dry_run_passed: true,
            logical_target_lock_id: String::from("lock:user-obj-001"),
            idempotency_key: String::from("idem-revoke-0001"),
            two_phase_audit_token: String::from("audit-2pc-0001"),
        };
        assert!(validate_entra_containment_safeguards(&bundle).is_err());
        bundle.executor_identity_id = String::from("spn-fdai-thor-executor");
        assert!(validate_entra_containment_safeguards(&bundle).is_ok());
        bundle.dry_run_passed = false;
        assert!(validate_entra_containment_safeguards(&bundle).is_err());

        // Caller attempting to self-override blast_radius above catalog ceiling must fail closed
        bundle.dry_run_passed = true;
        bundle.max_blast_radius = 100;
        bundle.blast_radius_affected = 10;
        assert!(validate_entra_containment_safeguards(&bundle).is_err());

        // Port permutation / duplicates must produce the exact same stable idempotency key
        let d_a = ArmPublicExposureDelta {
            neutral_resource_id: String::from("sub-1/rg-prod/networksecuritygroups/nsg-edge"),
            scope_prefix: String::from("sub-1"),
            change_type: String::from("update"),
            change_time_iso: String::from("2026-12-15T10:00:00Z"),
            detected_latency_secs: 30,
            public_access_enabled: true,
            exposed_ports: vec![5432, 3389, 5432],
        };
        let d_b = ArmPublicExposureDelta {
            exposed_ports: vec![3389, 5432],
            ..d_a.clone()
        };
        let p_a = propose_sub5m_exposure_containment(&[d_a]);
        let p_b = propose_sub5m_exposure_containment(&[d_b]);
        assert_eq!(p_a[0].idempotency_key, p_b[0].idempotency_key);
    }
}
