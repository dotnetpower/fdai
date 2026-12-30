// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pillar 1: 6 Physical, Cryptographic & Information Conservation Laws (Zero-I/O, Cloud + On-Premises).
//!
//! Laws enforced without signature hardcoding:
//! 1. Information Flow Non-Interference & Ticket/Session Birth Conservation (+ Kerberos PAC/RC4)
//! 2. Capability Monotonicity (+ Scoped Capability Lease 1-bit departure / Compromised Signed Runner)
//! 3. No-Miracle Bitemporal Causality (clock-skew-aware precedence, NTFS $SI/$FN timestomp, EVTX/USN sequence monotonicity)
//! 4. Physical-Log Residual Conservation (physical/shadow footprint contradicting cleared/missing logs)
//! 5. Cumulative Information Extraction Budget Conservation (Shannon Mutual Information / epsilon-Budget)
//! 6. Cross-Observer Physical Conservation (3rd-party FW/DNS/DC/Billing/Raw MFT vs host logs + Blind Spot contracts)

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::invariant_defense::{
    ClockSkewInterval, ConservationLawKind, ConservationViolationReceipt, ExecutionPlane,
    LeaseActionCheck, ObservabilityBlindSpotContract, ProofWitness, ProofWitnessKind,
    ScopedCapabilityLease, TemporalOrdering, CONSERVATION_RECEIPT_SCHEMA,
};
use serde::{Deserialize, Serialize};

/// Claimed benign operational confounder context (maintenance, CI/CD, backup, Patch Tuesday).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfounderClaim {
    /// E.g. `"maintenance"`, `"ci_cd_runner"`, `"backup_job"`, `"patch_tuesday"`, `"edr_scanner"`.
    pub label: String,
    /// Optional out-of-band ticket or signed pipeline digest reference.
    pub ticket_or_attestation_id: Option<String>,
    /// True ONLY when independently corroborated out-of-band (signed pipeline, immutable CMDB/ticket,
    /// trusted hardware attestation) rather than self-declared inside the suspect event stream.
    pub out_of_band_corroborated: bool,
}

/// Plane-agnostic normalized telemetry event consumed by the Invariant Defense engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TelemetryEvent {
    pub event_id: String,
    pub plane: ExecutionPlane,
    pub tenant_or_domain: String,
    pub host_or_resource_id: String,
    pub actor_principal: String,
    pub target_entity: String,
    pub action_kind: String,
    pub event_time_ms: i64,
    pub knowledge_time_ms: i64,
    /// Effective privilege tier achieved (`0`=anon, `1`=user, `2`=elevated/svc, `3`=admin, `4`=SYSTEM/DA/Owner).
    pub privilege_level: u8,
    /// Known parent or prior session privilege tier.
    pub parent_privilege_level: Option<u8>,
    /// True iff a verifiable authorization grant, PIM elevation, or UAC/RBAC parent exists.
    pub has_verified_grant_or_elevation: bool,
    /// Information sensitivity (`0`=public, `1`=internal, `2`=confidential, `3`=secret/PII/krbtgt).
    pub taint_sensitivity: u8,
    /// Destination trust (`0`=external_untrusted, `1`=cross_tenant, `2`=internal_trusted, `3`=boundary_cleared).
    pub destination_trust: u8,
    /// True iff an antecedent authentication/ticket-birth record (e.g., Kerberos 4768 TGT or Entra SignIn) exists.
    pub prior_birth_token_present: bool,
    /// Optional secondary artifact timestamp (e.g., NTFS `$FILE_NAME` / USN / Prefetch) for timestomp verification.
    pub secondary_timestamp_ms: Option<i64>,
    /// Measured physical or out-of-band shadow activity (egress MB, billing delta, DC/DNS/FW/Exchange hits).
    pub physical_activity_units: f64,
    /// Corresponding audit-logged units in primary telemetry.
    pub audit_logged_units: f64,
    /// Explicit anti-forensics indicator (Event 1102, 4719 audit strip, Diagnostic Settings off, ETW/AMSI patch).
    pub anti_forensics_signal: bool,
    pub confounder_claim: Option<ConfounderClaim>,
    pub pivot_keys: Vec<String>,
    pub causal_parent_ids: Vec<String>,
    pub command_or_api_tokens: Vec<String>,
    pub in_change_window: bool,
    /// Optional cryptographic Scoped Capability Lease authorizing bounded DR / migration / CI/CD work.
    #[serde(default)]
    pub scoped_lease_id: Option<String>,
    /// Newly acquired capability bitmask delta compared to baseline/prior signed deployments (`0` = none).
    #[serde(default)]
    pub capability_delta_bits: u32,
    /// Estimated Shannon mutual information extracted by this read/query/export event (bits) for Law 5.
    #[serde(default)]
    pub information_bits_extracted: f64,
    /// Independent 3rd-party cross-observer physical activity units (FW/DNS/DC/Billing/Raw MFT-USN) for Law 6.
    #[serde(default)]
    pub third_party_observer_units: Option<f64>,
    /// Monotonic audit/journal record sequence ID (EVTX `EventRecordID` or NTFS USN `$J`) for Law 3/6.
    #[serde(default)]
    pub sequence_record_id: Option<u64>,
    /// Non-empty iff this event touched a Stackelberg Zero-FP Canary / Honeytoken (`P(hit | Benign) == 0`).
    #[serde(default)]
    pub canary_token_id: Option<String>,
    /// Fine-grained session / LogonId (LUID) / ProcessGuid used by Hub-Cut causal consolidation.
    #[serde(default)]
    pub session_or_luid_id: Option<String>,
    /// Immutable process/artifact hash used by Hub-Cut causal consolidation.
    #[serde(default)]
    pub process_or_object_hash: Option<String>,
    /// Explicitly marks shared hub entities (`SYSTEM`, bastion/jump hosts, shared service accounts).
    #[serde(default)]
    pub is_shared_hub_entity: bool,
    /// True when cryptographic ticket verification observes invalid PAC or forced RC4 downgrade (e.g. 0x17).
    #[serde(default)]
    pub kerberos_pac_invalid_or_rc4_downgrade: bool,
}

impl Default for TelemetryEvent {
    fn default() -> Self {
        Self {
            event_id: String::new(),
            plane: ExecutionPlane::CloudControlAndData,
            tenant_or_domain: String::from("default"),
            host_or_resource_id: String::from("unknown"),
            actor_principal: String::from("unknown"),
            target_entity: String::from("unknown"),
            action_kind: String::from("observe"),
            event_time_ms: 0,
            knowledge_time_ms: 0,
            privilege_level: 1,
            parent_privilege_level: Some(1),
            has_verified_grant_or_elevation: true,
            taint_sensitivity: 0,
            destination_trust: 2,
            prior_birth_token_present: true,
            secondary_timestamp_ms: None,
            physical_activity_units: 0.0,
            audit_logged_units: 0.0,
            anti_forensics_signal: false,
            confounder_claim: None,
            pivot_keys: Vec::new(),
            causal_parent_ids: Vec::new(),
            command_or_api_tokens: Vec::new(),
            in_change_window: false,
            scoped_lease_id: None,
            capability_delta_bits: 0,
            information_bits_extracted: 0.0,
            third_party_observer_units: None,
            sequence_record_id: None,
            canary_token_id: None,
            session_or_luid_id: None,
            process_or_object_hash: None,
            is_shared_hub_entity: false,
            kerberos_pac_invalid_or_rc4_downgrade: false,
        }
    }
}

/// Epistemic ambiguity recorded when missing coverage or clock-skew overlap prevents a safe verdict.
/// Drives honest abstention (`AbstainNeedsProbe`) + Max-EIG probe synthesis -> 0% FP.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EpistemicAmbiguity {
    pub ambiguity_id: String,
    pub plane: ExecutionPlane,
    pub law: ConservationLawKind,
    pub host_or_resource_id: String,
    pub actor_principal: String,
    pub target_entity: String,
    pub event_id: String,
    pub event_time_ms: i64,
    pub pivot_keys: Vec<String>,
    pub missing_coverage_hint: String,
    pub prior_attack_prob_01: f64,
    pub rationale_en: String,
    pub rationale_ko: String,
}

/// Default cumulative Shannon mutual information budget (bits) per actor before Law 5 fires.
pub const DEFAULT_INFO_EXTRACTION_BUDGET_BITS: f64 = 256.0;

/// Output of evaluating all 6 conservation laws, Stackelberg canary hits, Scoped Capability Lease
/// breaches, and observability blind-spot contracts across a telemetry batch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConservationBatchResult {
    pub receipts: Vec<ConservationViolationReceipt>,
    pub ambiguities: Vec<EpistemicAmbiguity>,
    pub blind_spots: Vec<ObservabilityBlindSpotContract>,
    pub direct_witnesses_by_event: BTreeMap<String, Vec<ProofWitness>>,
    pub skew_protected_count: usize,
}

fn build_receipt(
    ev: &TelemetryEvent,
    law: ConservationLawKind,
    seq: usize,
    skew_tol_ms: i64,
    residual: f64,
    summary_en: String,
    summary_ko: String,
) -> ConservationViolationReceipt {
    let mut chain = vec![ev.event_id.clone()];
    for p in &ev.causal_parent_ids {
        if !chain.contains(p) {
            chain.push(p.clone());
        }
    }
    let mut pivots = ev.pivot_keys.clone();
    if !ev.actor_principal.is_empty() && !pivots.iter().any(|p| p == &ev.actor_principal) {
        pivots.push(format!("actor:{}", ev.actor_principal));
    }
    if !ev.host_or_resource_id.is_empty() && !pivots.iter().any(|p| p == &ev.host_or_resource_id) {
        pivots.push(format!("host:{}", ev.host_or_resource_id));
    }
    let mut r = ConservationViolationReceipt {
        receipt_id: format!("CVR-{:?}-{seq:04}", law),
        schema_version: String::from(CONSERVATION_RECEIPT_SCHEMA),
        plane: ev.plane,
        law,
        tenant_or_domain: ev.tenant_or_domain.clone(),
        host_or_resource_id: ev.host_or_resource_id.clone(),
        actor_principal: ev.actor_principal.clone(),
        target_entity: ev.target_entity.clone(),
        event_time_ms: ev.event_time_ms,
        knowledge_time_ms: ev.knowledge_time_ms.max(ev.event_time_ms),
        clock_skew_tolerance_ms: skew_tol_ms,
        residual_magnitude: residual.max(0.0),
        causal_chain_ids: chain,
        cross_plane_pivot_keys: pivots,
        counterfactual_survived: false,
        confounder_falsified: false,
        summary_en,
        summary_ko,
        canonical_digest_fnv1a: 0,
        execution_authority: false,
    };
    r.canonical_digest_fnv1a = r.compute_digest();
    r
}

fn is_birth_required_action(action: &str) -> bool {
    let low = action.to_ascii_lowercase();
    low.contains("4769")
        || low.contains("tgs")
        || low.contains("kerberos_logon")
        || low.contains("4624_kerberos")
        || low.contains("dataplane_token_use")
        || low.contains("secret_read_with_token")
}

fn is_birth_grant_action(action: &str) -> bool {
    let low = action.to_ascii_lowercase();
    low.contains("4768")
        || low.contains("tgt")
        || low.contains("signin_issued")
        || low.contains("entra_token_issue")
}

fn is_high_impact_effect(action: &str) -> bool {
    let low = action.to_ascii_lowercase();
    low.contains("exfil")
        || low.contains("dcsync")
        || low.contains("encrypt")
        || low.contains("vss_delete")
        || low.contains("snapshot_export")
        || low.contains("ntds_dump")
        || low.contains("lsass_dump")
        || low.contains("role_assign")
        || low.contains("secret_export")
}

fn is_verified_benign_confounder(ev: &TelemetryEvent) -> bool {
    ev.confounder_claim
        .as_ref()
        .is_some_and(|c| c.out_of_band_corroborated)
}

/// Check if an event is strictly authorized by a verified cryptographic `ScopedCapabilityLease`.
#[must_use]
pub fn event_permitted_by_lease(
    ev: &TelemetryEvent,
    leases: &BTreeMap<String, ScopedCapabilityLease>,
) -> bool {
    let Some(lid) = ev.scoped_lease_id.as_deref() else {
        return false;
    };
    leases.get(lid).is_some_and(|lease| {
        lease.permits_action(&LeaseActionCheck {
            principal: &ev.actor_principal,
            target: &ev.target_entity,
            action: &ev.action_kind,
            ts_ms: ev.event_time_ms,
            taint_sensitivity: ev.taint_sensitivity,
            capability_delta_bits: ev.capability_delta_bits,
            egress_units: ev.physical_activity_units.max(ev.information_bits_extracted),
        })
    })
}

/// Evaluate all 6 conservation laws with clock-skew, coverage,
/// Scoped Capability Lease, Canary, and Blind-Spot propagation.
#[must_use]
pub fn evaluate_conservation_laws(
    events: &[TelemetryEvent],
    skew_map: &BTreeMap<String, ClockSkewInterval>,
) -> ConservationBatchResult {
    evaluate_conservation_laws_strict(
        events,
        skew_map,
        &BTreeMap::new(),
        DEFAULT_INFO_EXTRACTION_BUDGET_BITS,
    )
}

/// Full 6-Law conservation evaluator with Scoped Capability Leases and Information Extraction Budget.
#[must_use]
pub fn evaluate_conservation_laws_strict(
    events: &[TelemetryEvent],
    skew_map: &BTreeMap<String, ClockSkewInterval>,
    leases: &BTreeMap<String, ScopedCapabilityLease>,
    default_info_budget_bits: f64,
) -> ConservationBatchResult {
    let mut out = ConservationBatchResult::default();
    let default_skew = ClockSkewInterval::default();
    let info_budget = default_info_budget_bits.max(16.0);

    let event_by_id: BTreeMap<&str, &TelemetryEvent> = events
        .iter()
        .map(|e| (e.event_id.as_str(), e))
        .collect();
    let mut birth_times_by_actor: BTreeMap<&str, Vec<(&TelemetryEvent, &ClockSkewInterval)>> =
        BTreeMap::new();
    for ev in events {
        if is_birth_grant_action(&ev.action_kind) {
            let sk = skew_map
                .get(&ev.host_or_resource_id)
                .unwrap_or(&default_skew);
            birth_times_by_actor
                .entry(ev.actor_principal.as_str())
                .or_default()
                .push((ev, sk));
        }
    }

    let anti_forensic_hosts: BTreeSet<&str> = events
        .iter()
        .filter(|e| e.anti_forensics_signal)
        .map(|e| e.host_or_resource_id.as_str())
        .collect();

    let mut seq = 0_usize;

    for ev in events {
        let host_skew = skew_map
            .get(&ev.host_or_resource_id)
            .unwrap_or(&default_skew);
        let tol_ms = host_skew.effective_tolerance_ms();
        let host_has_af = ev.anti_forensics_signal
            || host_skew.anti_forensics_observed
            || anti_forensic_hosts.contains(ev.host_or_resource_id.as_str());

        // LAW 1A: Information Flow Non-Interference
        if ev.taint_sensitivity >= 2 && ev.destination_trust <= 1 && !ev.has_verified_grant_or_elevation
        {
            let benign_cleared = is_verified_benign_confounder(ev) && ev.destination_trust >= 1;
            if !benign_cleared {
                seq += 1;
                let residual = f64::from(ev.taint_sensitivity - ev.destination_trust)
                    * (1.0 + (ev.physical_activity_units / 100.0).min(3.0));
                out.receipts.push(build_receipt(
                    ev,
                    ConservationLawKind::InformationFlowNonInterference,
                    seq,
                    tol_ms,
                    residual,
                    format!(
                        "Non-interference violation: sensitivity={} data flowed to trust={} destination '{}' without cleared boundary",
                        ev.taint_sensitivity, ev.destination_trust, ev.target_entity
                    ),
                    format!(
                        "정보흐름 비간섭 위반: 민감도 {} 데이터가 승인 경계 없이 신뢰도 {} 목적지('{}')로 유출됨",
                        ev.taint_sensitivity, ev.destination_trust, ev.target_entity
                    ),
                ));
            }
        }

        // LAW 1B: Ticket / Session Birth Conservation (Kerberos 4769/4624 without 4768 TGT)
        if is_birth_required_action(&ev.action_kind) && !ev.prior_birth_token_present {
            let found_prior_birth = birth_times_by_actor
                .get(ev.actor_principal.as_str())
                .is_some_and(|births| {
                    births.iter().any(|(b_ev, b_sk)| {
                        matches!(
                            b_sk.compare_timestamps(b_ev.event_time_ms, ev.event_time_ms, host_skew),
                            TemporalOrdering::StrictlyBefore | TemporalOrdering::AmbiguousWithinSkew
                        )
                    })
                });
            if !found_prior_birth {
                if host_skew.coverage_ratio_01 < 0.70 && !host_has_af {
                    out.ambiguities.push(EpistemicAmbiguity {
                        ambiguity_id: format!("AMB-BIRTH-{}", ev.event_id),
                        plane: ev.plane,
                        law: ConservationLawKind::InformationFlowNonInterference,
                        host_or_resource_id: ev.host_or_resource_id.clone(),
                        actor_principal: ev.actor_principal.clone(),
                        target_entity: ev.target_entity.clone(),
                        event_id: ev.event_id.clone(),
                        event_time_ms: ev.event_time_ms,
                        pivot_keys: ev.pivot_keys.clone(),
                        missing_coverage_hint: String::from("kerberos_tgt_4768_or_idp_signin"),
                        prior_attack_prob_01: 0.45,
                        rationale_en: format!(
                            "No prior TGT/SignIn seen for '{}' but host coverage={:.0}%; abstaining to avoid false Golden-Ticket alert",
                            ev.actor_principal,
                            host_skew.coverage_ratio_01 * 100.0
                        ),
                        rationale_ko: format!(
                            "'{}'의 선행 TGT/SignIn이 미관측되었으나 커버리지가 {:.0}%이므로 오탐 방지를 위해 기권하고 정밀 수집 프로브를 제안함",
                            ev.actor_principal,
                            host_skew.coverage_ratio_01 * 100.0
                        ),
                    });
                } else {
                    seq += 1;
                    let residual = if host_has_af { 2.5 } else { 1.8 };
                    out.receipts.push(build_receipt(
                        ev,
                        ConservationLawKind::InformationFlowNonInterference,
                        seq,
                        tol_ms,
                        residual,
                        format!(
                            "Ticket/session birth conservation violated: '{}' exercised '{}' without any prior TGT/SignIn birth under {:.0}% coverage",
                            ev.actor_principal,
                            ev.action_kind,
                            host_skew.coverage_ratio_01 * 100.0
                        ),
                        format!(
                            "티켓/세션 생성 보존법칙 위반: 커버리지 {:.0}% 조건에서 '{}'가 선행 TGT/SignIn 없이 '{}'를 실행함 (Golden/Silver Ticket 또는 위조 토큰 의심)",
                            host_skew.coverage_ratio_01 * 100.0,
                            ev.actor_principal,
                            ev.action_kind
                        ),
                    ));
                }
            }
        }

        // LAW 2: Capability Monotonicity
        if let Some(parent_priv) = ev.parent_privilege_level {
            if ev.privilege_level > parent_priv && !ev.has_verified_grant_or_elevation {
                let jump = ev.privilege_level.saturating_sub(parent_priv);
                let benign_ops = is_verified_benign_confounder(ev)
                    && jump == 1
                    && !host_has_af
                    && !is_high_impact_effect(&ev.action_kind);
                if !benign_ops
                    && (jump >= 2 || ev.privilege_level >= 3 || is_high_impact_effect(&ev.action_kind))
                {
                    seq += 1;
                    let residual = f64::from(jump) * 1.15;
                    out.receipts.push(build_receipt(
                        ev,
                        ConservationLawKind::CapabilityMonotonicity,
                        seq,
                        tol_ms,
                        residual,
                        format!(
                            "Capability monotonicity violated: '{}' escalated privilege {} -> {} on '{}' without authorized grant lineage",
                            ev.actor_principal, parent_priv, ev.privilege_level, ev.host_or_resource_id
                        ),
                        format!(
                            "권한 단조성 위반: '{}'가 '{}'에서 검증된 실제 적용 전환 계보 없이 권한 등급 {} -> {}로 비인가 도약함",
                            ev.actor_principal, ev.host_or_resource_id, parent_priv, ev.privilege_level
                        ),
                    ));
                }
            }
        }

        // LAW 3A: No-Miracle Bitemporal Causality — Timestomp ($SI vs $FN / USN / Prefetch)
        if let Some(sec_ts) = ev.secondary_timestamp_ms {
            let margin_ms = tol_ms.max(60_000);
            let backdate_ms = sec_ts.saturating_sub(ev.event_time_ms);
            if backdate_ms > margin_ms {
                seq += 1;
                let residual = ((backdate_ms as f64) / 60_000.0).clamp(1.2, 10.0);
                out.receipts.push(build_receipt(
                    ev,
                    ConservationLawKind::NoMiracleBitemporalCausality,
                    seq,
                    tol_ms,
                    residual,
                    format!(
                        "Timestomp causality miracle: primary timestamp precedes immutable secondary artifact timestamp by {} ms (> tolerance {} ms)",
                        backdate_ms, margin_ms
                    ),
                    format!(
                        "타임스톰프 인과 불가능성 탐지: 주 타임스탬프($SI)가 불변 보조 아티팩트($FN/USN/Prefetch)보다 {}ms 앞서도록 역조작됨 (허용오차 {}ms 초과)",
                        backdate_ms, margin_ms
                    ),
                ));
            }
        }

        // LAW 3B: No-Miracle Bitemporal Causality — Causal Parent Ordering under Clock Skew
        for parent_id in &ev.causal_parent_ids {
            if let Some(parent_ev) = event_by_id.get(parent_id.as_str()) {
                let parent_skew = skew_map
                    .get(&parent_ev.host_or_resource_id)
                    .unwrap_or(&default_skew);
                match parent_skew.compare_timestamps(
                    parent_ev.event_time_ms,
                    ev.event_time_ms,
                    host_skew,
                ) {
                    TemporalOrdering::StrictlyBefore => {}
                    TemporalOrdering::AmbiguousWithinSkew => {
                        out.skew_protected_count += 1;
                    }
                    TemporalOrdering::StrictlyAfter => {
                        let delta_ms = parent_ev.event_time_ms.saturating_sub(ev.event_time_ms);
                        seq += 1;
                        let residual = ((delta_ms as f64) / 10_000.0).clamp(1.3, 8.0);
                        out.receipts.push(build_receipt(
                            ev,
                            ConservationLawKind::NoMiracleBitemporalCausality,
                            seq,
                            tol_ms.saturating_add(parent_skew.effective_tolerance_ms()),
                            residual,
                            format!(
                                "Bitemporal causal inversion: effect '{}' occurred {} ms before declared parent '{}' outside combined clock skew",
                                ev.event_id, delta_ms, parent_ev.event_id
                            ),
                            format!(
                                "이중시점 인과 역전: 결과 이벤트('{}')가 결합 시계 오차 범위를 초과해 원인 이벤트('{}')보다 {}ms 먼저 기록됨",
                                ev.event_id, parent_ev.event_id, delta_ms
                            ),
                        ));
                    }
                }
            }
        }

        // LAW 4: Physical-Log Residual Conservation
        if ev.physical_activity_units > 1.0 {
            let unlogged = (ev.physical_activity_units - ev.audit_logged_units).max(0.0);
            let discrepancy_ratio = unlogged / ev.physical_activity_units.max(1.0);
            if discrepancy_ratio >= 0.65 {
                if !host_has_af
                    && host_skew.coverage_ratio_01 < 0.50
                    && !is_high_impact_effect(&ev.action_kind)
                {
                    out.ambiguities.push(EpistemicAmbiguity {
                        ambiguity_id: format!("AMB-RESID-{}", ev.event_id),
                        plane: ev.plane,
                        law: ConservationLawKind::PhysicalLogResidual,
                        host_or_resource_id: ev.host_or_resource_id.clone(),
                        actor_principal: ev.actor_principal.clone(),
                        target_entity: ev.target_entity.clone(),
                        event_id: ev.event_id.clone(),
                        event_time_ms: ev.event_time_ms,
                        pivot_keys: ev.pivot_keys.clone(),
                        missing_coverage_hint: String::from("diagnostic_or_security_evtx_corroboration"),
                        prior_attack_prob_01: 0.40,
                        rationale_en: format!(
                            "Physical activity ({:.1}) exceeds logged telemetry ({:.1}) but primary coverage is only {:.0}% without anti-forensics; requesting corroboration probe",
                            ev.physical_activity_units,
                            ev.audit_logged_units,
                            host_skew.coverage_ratio_01 * 100.0
                        ),
                        rationale_ko: format!(
                            "물리/그림자 활동({:.1}) 대비 로그({:.1})가 적으나 안티포렌식 없이 커버리지가 {:.0}%이므로 기권 후 교차증빙 프로브를 요청함",
                            ev.physical_activity_units,
                            ev.audit_logged_units,
                            host_skew.coverage_ratio_01 * 100.0
                        ),
                    });
                } else if !is_verified_benign_confounder(ev) || host_has_af {
                    seq += 1;
                    let residual = discrepancy_ratio * (if host_has_af { 2.4 } else { 1.6 });
                    out.receipts.push(build_receipt(
                        ev,
                        ConservationLawKind::PhysicalLogResidual,
                        seq,
                        tol_ms,
                        residual,
                        format!(
                            "Physical-Log residual violation: physical/shadow footprint={:.1} vs logged={:.1} (gap={:.0}%, anti_forensics={})",
                            ev.physical_activity_units,
                            ev.audit_logged_units,
                            discrepancy_ratio * 100.0,
                            host_has_af
                        ),
                        format!(
                            "물리-로그 잔차 보존법칙 위반: 물리/그림자 활동량 {:.1} 대비 감사 로그 {:.1} (누락 {:.0}%, 안티포렌식={})",
                            ev.physical_activity_units,
                            ev.audit_logged_units,
                            discrepancy_ratio * 100.0,
                            host_has_af
                        ),
                    ));
                }
            }
        } else if ev.anti_forensics_signal && !is_verified_benign_confounder(ev) {
            seq += 1;
            out.receipts.push(build_receipt(
                ev,
                ConservationLawKind::PhysicalLogResidual,
                seq,
                tol_ms,
                1.75,
                format!(
                    "Explicit anti-forensics conservation breach on '{}' by '{}' ({})",
                    ev.host_or_resource_id, ev.actor_principal, ev.action_kind
                ),
                format!(
                    "명시적 안티포렌식 보존법칙 위반: '{}'에서 '{}'가 감사/텔레메트리 무력화('{}')를 수행함",
                    ev.host_or_resource_id, ev.actor_principal, ev.action_kind
                ),
            ));
        }

        // LAW 1C (Cryptographic Kerberos PAC / RC4 Downgrade invariant)
        if ev.kerberos_pac_invalid_or_rc4_downgrade {
            seq += 1;
            let rec = build_receipt(
                ev,
                ConservationLawKind::InformationFlowNonInterference,
                seq,
                tol_ms,
                3.2,
                format!(
                    "Cryptographic Kerberos invariant breach: invalid PAC or forced RC4 downgrade by '{}' on '{}'",
                    ev.actor_principal, ev.host_or_resource_id
                ),
                format!(
                    "Kerberos 암호 불변식 위반: '{}'가 '{}'에서 비정상 PAC 서명 또는 강제 RC4 다운그레이드 티켓을 사용함",
                    ev.actor_principal, ev.host_or_resource_id
                ),
            );
            let digest = rec.canonical_digest_fnv1a;
            out.direct_witnesses_by_event
                .entry(ev.event_id.clone())
                .or_default()
                .push(ProofWitness {
                    witness_id: format!("WIT-KRB-PAC-{seq:04}"),
                    kind: ProofWitnessKind::ConservationLawBreach,
                    law_or_axis: String::from("law1_kerberos_pac_rc4"),
                    verifiable_claim: rec.summary_en.clone(),
                    artifact_digest_fnv1a: digest,
                    e_value: 500.0,
                });
            out.receipts.push(rec);
        }

        // STACKELBERG ZERO-FP CANARY / HONEYTOKEN HIT (`P(hit | Benign) == 0.0`)
        if let Some(canary_id) = ev.canary_token_id.as_deref().filter(|s| !s.trim().is_empty()) {
            seq += 1;
            let rec = build_receipt(
                ev,
                ConservationLawKind::InformationFlowNonInterference,
                seq,
                tol_ms,
                5.0,
                format!(
                    "Stackelberg Zero-FP Canary '{}' touched by '{}' on '{}' (P(hit|Benign)==0)",
                    canary_id, ev.actor_principal, ev.host_or_resource_id
                ),
                format!(
                    "Stackelberg 0%-FP 카나리('{}') 접촉 증명: '{}'가 정상 경로 도달 불가 미끼를 '{}'에서 건드림",
                    canary_id, ev.actor_principal, ev.host_or_resource_id
                ),
            );
            let digest = rec.canonical_digest_fnv1a;
            out.direct_witnesses_by_event
                .entry(ev.event_id.clone())
                .or_default()
                .push(ProofWitness {
                    witness_id: format!("WIT-CANARY-{seq:04}"),
                    kind: ProofWitnessKind::StackelbergCanaryHit,
                    law_or_axis: format!("stackelberg_canary:{canary_id}"),
                    verifiable_claim: rec.summary_en.clone(),
                    artifact_digest_fnv1a: digest,
                    e_value: 1_000_000.0,
                });
            out.receipts.push(rec);
        }

        // SCOPED CAPABILITY LEASE & COMPROMISED SIGNED RUNNER CHECK (1-bit departure = PROVEN_VIOLATION)
        let lease_permitted = event_permitted_by_lease(ev, leases);
        let claimed_signed_runner = ev.scoped_lease_id.is_some()
            || is_verified_benign_confounder(ev);
        let lease_breached = if let Some(lid) = ev.scoped_lease_id.as_deref() {
            leases.get(lid).is_some_and(|_| !lease_permitted)
        } else {
            // Compromised signed CI/CD runner without an explicit lease that introduces brand-new
            // capability bits (`capability_delta_bits > 0`) on sensitive/external boundaries!
            claimed_signed_runner
                && ev.capability_delta_bits > 0
                && (ev.taint_sensitivity >= 2 || ev.destination_trust <= 1 || host_has_af)
        };
        if lease_breached {
            seq += 1;
            let rec = build_receipt(
                ev,
                ConservationLawKind::CapabilityMonotonicity,
                seq,
                tol_ms,
                3.0 + f64::from(ev.capability_delta_bits.count_ones()) * 0.5,
                format!(
                    "Scoped Capability Lease / Signed-Runner breach: '{}' departed signed envelope on '{}' (cap_delta_bits=0x{:x})",
                    ev.actor_principal, ev.target_entity, ev.capability_delta_bits
                ),
                format!(
                    "서명된 작업 계약(Scoped Capability Lease) 이탈: '{}'가 '{}'에서 허용 범위를 1비트 이상 이탈함 (신규 권한 차분=0x{:x}, 공급망 탈취 의심)",
                    ev.actor_principal, ev.target_entity, ev.capability_delta_bits
                ),
            );
            let digest = rec.canonical_digest_fnv1a;
            out.direct_witnesses_by_event
                .entry(ev.event_id.clone())
                .or_default()
                .push(ProofWitness {
                    witness_id: format!("WIT-LEASE-{seq:04}"),
                    kind: ProofWitnessKind::ScopedCapabilityLeaseBreach,
                    law_or_axis: String::from("law2_scoped_capability_lease"),
                    verifiable_claim: rec.summary_en.clone(),
                    artifact_digest_fnv1a: digest,
                    e_value: 250.0,
                });
            out.receipts.push(rec);
        }

        // LAW 6A: Cross-Observer Physical Conservation (3rd-party FW/DNS/DC/Billing/Raw MFT vs Host Logs)
        if let Some(obs_units) = ev.third_party_observer_units {
            if obs_units > 1.0 && !lease_permitted {
                let gap = (obs_units - ev.audit_logged_units).max(0.0);
                let ratio = gap / obs_units.max(1.0);
                if ratio >= 0.70 {
                    seq += 1;
                    let residual = (ratio * 3.0).max(1.8);
                    let rec = build_receipt(
                        ev,
                        ConservationLawKind::CrossObserverPhysicalConservation,
                        seq,
                        tol_ms,
                        residual,
                        format!(
                            "Cross-Observer conservation breach: independent 3rd-party observer measured {:.1} units vs host audit {:.1} on '{}' (Ring-0/BYOVD/ETW blinding)",
                            obs_units, ev.audit_logged_units, ev.host_or_resource_id
                        ),
                        format!(
                            "제3자 교차 관측자 보존법칙 위반: 외부 불변 관측량({:.1}) 대비 호스트 로그({:.1})가 {:.0}% 누락됨 ('{}' 커널/ETW 블라인딩 의심)",
                            obs_units, ev.audit_logged_units, ratio * 100.0, ev.host_or_resource_id
                        ),
                    );
                    let digest = rec.canonical_digest_fnv1a;
                    out.direct_witnesses_by_event
                        .entry(ev.event_id.clone())
                        .or_default()
                        .push(ProofWitness {
                            witness_id: format!("WIT-XOBS-{seq:04}"),
                            kind: ProofWitnessKind::CrossObserverResidualDiscrepancy,
                            law_or_axis: String::from("law6_cross_observer_conservation"),
                            verifiable_claim: rec.summary_en.clone(),
                            artifact_digest_fnv1a: digest,
                            e_value: 200.0,
                        });
                    out.receipts.push(rec);
                }
            }
        } else if host_skew.coverage_ratio_01 <= 0.05 && !host_has_af && !lease_permitted {
            // Neither primary telemetry nor any independent 3rd-party observer covers this host!
            // Never falsely report `PROVEN_BENIGN` -> emit explicit `ObservabilityBlindSpotContract`.
            let bs_id = format!("BLIND-{}", ev.host_or_resource_id);
            if !out.blind_spots.iter().any(|b| b.blind_spot_id == bs_id) {
                out.blind_spots.push(ObservabilityBlindSpotContract {
                    blind_spot_id: bs_id,
                    plane: ev.plane,
                    scope_entity: ev.host_or_resource_id.clone(),
                    missing_observers: vec![
                        String::from("primary_host_audit_telemetry"),
                        String::from("third_party_network_or_billing_observer"),
                    ],
                    recommended_observer_or_canary: format!(
                        "Enable out-of-band FW/DNS/DC/Billing observer or place Stackelberg Canary on '{}'",
                        ev.host_or_resource_id
                    ),
                    rationale_en: format!(
                        "Zero telemetry coverage ({:.0}%) and no 3rd-party cross-observer for '{}'; refusing false-benign declaration",
                        host_skew.coverage_ratio_01 * 100.0,
                        ev.host_or_resource_id
                    ),
                    rationale_ko: format!(
                        "'{}'의 주 텔레메트리 커버리지가 {:.0}%이고 독립 제3자 관측자도 부재하므로 거짓 안전 판정을 거부하고 관측 맹점 계약을 발행함",
                        ev.host_or_resource_id,
                        host_skew.coverage_ratio_01 * 100.0
                    ),
                });
            }
        }
    }

    // LAW 3C / 6B: EVTX `EventRecordID` / NTFS USN `$J` Monotonic Sequence Inversion per host
    let mut seq_by_host: BTreeMap<&str, Vec<&TelemetryEvent>> = BTreeMap::new();
    for ev in events {
        if ev.sequence_record_id.is_some() {
            seq_by_host
                .entry(ev.host_or_resource_id.as_str())
                .or_default()
                .push(ev);
        }
    }
    for (host, mut host_events) in seq_by_host {
        host_events.sort_by_key(|e| e.knowledge_time_ms);
        let host_skew = skew_map.get(host).unwrap_or(&default_skew);
        let tol_ms = host_skew.effective_tolerance_ms();
        for w in host_events.windows(2) {
            let (prev, curr) = (w[0], w[1]);
            if let (Some(prev_rid), Some(curr_rid)) = (prev.sequence_record_id, curr.sequence_record_id) {
                // Strictly later immutable record ID with strictly earlier event timestamp beyond skew => forged/rolled-back log!
                let ts_inverted = curr_rid > prev_rid
                    && prev.event_time_ms.saturating_sub(curr.event_time_ms) > tol_ms.max(60_000);
                // Strictly backwards record ID jump (>100) indicating truncated/tampered EVTX or USN stream
                let rid_rolled_back = curr.knowledge_time_ms > prev.knowledge_time_ms + tol_ms.max(1_000)
                    && curr_rid + 100 < prev_rid;
                if ts_inverted || rid_rolled_back {
                    seq += 1;
                    let rec = build_receipt(
                        curr,
                        ConservationLawKind::NoMiracleBitemporalCausality,
                        seq,
                        tol_ms,
                        2.8,
                        format!(
                            "Audit sequence monotonicity inversion on '{}': record_id {} -> {} contradicts bitemporal ordering",
                            host, prev_rid, curr_rid
                        ),
                        format!(
                            "감사 레코드 시퀀스 단조성 역전('{}'): EventRecordID/USN {} -> {} 가 이중시점 순서와 모순됨 (로그 변조/롤백 증명)",
                            host, prev_rid, curr_rid
                        ),
                    );
                    let digest = rec.canonical_digest_fnv1a;
                    out.direct_witnesses_by_event
                        .entry(curr.event_id.clone())
                        .or_default()
                        .push(ProofWitness {
                            witness_id: format!("WIT-SEQMONO-{seq:04}"),
                            kind: ProofWitnessKind::CrossObserverResidualDiscrepancy,
                            law_or_axis: String::from("law3_evtx_usn_sequence_monotonicity"),
                            verifiable_claim: rec.summary_en.clone(),
                            artifact_digest_fnv1a: digest,
                            e_value: 300.0,
                        });
                    out.receipts.push(rec);
                }
            }
        }
    }

    // LAW 5: Cumulative Information Extraction Budget Conservation (Catches slow zero-violation insider / AI prompt injection exfiltration)
    let mut info_bits_by_actor: BTreeMap<&str, (f64, Vec<&TelemetryEvent>)> = BTreeMap::new();
    for ev in events {
        if ev.information_bits_extracted > 0.0 && !event_permitted_by_lease(ev, leases) {
            let entry = info_bits_by_actor
                .entry(ev.actor_principal.as_str())
                .or_insert_with(|| (0.0, Vec::new()));
            entry.0 += ev.information_bits_extracted;
            entry.1.push(ev);
        }
    }
    for (actor, (total_bits, evs)) in info_bits_by_actor {
        if total_bits > info_budget {
            if let Some(last_ev) = evs.last().copied() {
                let host_skew = skew_map
                    .get(&last_ev.host_or_resource_id)
                    .unwrap_or(&default_skew);
                let tol_ms = host_skew.effective_tolerance_ms();
                seq += 1;
                let excess_ratio = (total_bits / info_budget).clamp(1.1, 10.0);
                let rec = build_receipt(
                    last_ev,
                    ConservationLawKind::InformationExtractionBudget,
                    seq,
                    tol_ms,
                    1.5 * excess_ratio,
                    format!(
                        "Cumulative information extraction budget exceeded: '{}' extracted {:.1} bits across {} events (budget={:.1} bits)",
                        actor, total_bits, evs.len(), info_budget
                    ),
                    format!(
                        "누적 정보 추출 예산(Law 5) 초과: '{}'가 {}건의 정상 권한 요청으로 총 {:.1} bits를 반출함 (예산 {:.1} bits 초과, 저속 침묵 유출/프롬프트 인젝션 반출 탐지)",
                        actor, evs.len(), total_bits, info_budget
                    ),
                );
                let digest = rec.canonical_digest_fnv1a;
                out.direct_witnesses_by_event
                    .entry(last_ev.event_id.clone())
                    .or_default()
                    .push(ProofWitness {
                        witness_id: format!("WIT-INFOBUDGET-{seq:04}"),
                        kind: ProofWitnessKind::InformationBudgetExceeded,
                        law_or_axis: String::from("law5_information_extraction_budget"),
                        verifiable_claim: rec.summary_en.clone(),
                        artifact_digest_fnv1a: digest,
                        e_value: (25.0 * excess_ratio).min(1000.0),
                    });
                out.receipts.push(rec);
            }
        }
    }

    // Also evaluate pure skew_map entries that had 0 events and 0 coverage -> explicit blind spot
    for (host, sk) in skew_map {
        if sk.coverage_ratio_01 <= 0.05 && !sk.anti_forensics_observed {
            let bs_id = format!("BLIND-{host}");
            if !out.blind_spots.iter().any(|b| b.blind_spot_id == bs_id) {
                out.blind_spots.push(ObservabilityBlindSpotContract {
                    blind_spot_id: bs_id,
                    plane: ExecutionPlane::CloudControlAndData,
                    scope_entity: host.clone(),
                    missing_observers: vec![
                        String::from("primary_telemetry_stream"),
                        String::from("third_party_cross_observer"),
                    ],
                    recommended_observer_or_canary: format!(
                        "Attach independent observer or Stackelberg Canary on '{host}'"
                    ),
                    rationale_en: format!(
                        "Host/plane '{host}' reports {:.0}% telemetry coverage with no events; classified as ObservabilityBlindSpot",
                        sk.coverage_ratio_01 * 100.0
                    ),
                    rationale_ko: format!(
                        "자산/평면 '{host}'의 텔레메트리 커버리지가 {:.0}%이고 수집 이벤트가 없으므로 관측 맹점으로 명시 분리함",
                        sk.coverage_ratio_01 * 100.0
                    ),
                });
            }
        }
    }

    out
}
