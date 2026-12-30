// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Canonical Pure-Rust, Zero-I/O Contracts & 148-Detector Registry (`DET-001`..`DET-148`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::super::cross_plane_correlator::{
    AoaiDiagnosticRecord, ArmActivityRecord, ContainmentWatchEntry, MgRbacAssignmentRecord,
};
use super::super::entra_signin_detector::EntraSignInRecord;
use super::super::m365_audit_detector::M365AuditRecord;

pub const EXTENDED_DETECTOR_COUNT: usize = 110;
pub const TIER1_DETECTOR_COUNT: usize = 38;
pub const EXTENDED_148_DETECTOR_COUNT: usize = EXTENDED_DETECTOR_COUNT + TIER1_DETECTOR_COUNT;
pub const DETECTORS_PER_DOMAIN: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExtendedThreatDomain {
    DomainAEntraAuth,
    DomainBAppWorkload,
    DomainCAiFoundry,
    DomainDMcpAgentic,
    DomainEGovernanceBypass,
    DomainFArmCompute,
    DomainGDataplaneStorage,
    DomainHNetworkEgress,
    DomainIObservabilityBlinding,
    DomainJAksSupplyChainBilling,
    DomainKMultiSubControl,
    DomainLResilienceOutage,
    DomainMPaasBlindspots,
    DomainNAutonomySafety,
}

impl ExtendedThreatDomain {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::DomainAEntraAuth => "domain_a_entra_auth",
            Self::DomainBAppWorkload => "domain_b_app_workload",
            Self::DomainCAiFoundry => "domain_c_ai_foundry",
            Self::DomainDMcpAgentic => "domain_d_mcp_agentic",
            Self::DomainEGovernanceBypass => "domain_e_governance_bypass",
            Self::DomainFArmCompute => "domain_f_arm_compute",
            Self::DomainGDataplaneStorage => "domain_g_dataplane_storage",
            Self::DomainHNetworkEgress => "domain_h_network_egress",
            Self::DomainIObservabilityBlinding => "domain_i_observability_blinding",
            Self::DomainJAksSupplyChainBilling => "domain_j_aks_supplychain_billing",
            Self::DomainKMultiSubControl => "domain_k_multisub_control",
            Self::DomainLResilienceOutage => "domain_l_resilience_outage",
            Self::DomainMPaasBlindspots => "domain_m_paas_blindspots",
            Self::DomainNAutonomySafety => "domain_n_autonomy_safety",
        }
    }

    #[must_use]
    pub const fn attack_path_id(self) -> &'static str {
        match self {
            Self::DomainAEntraAuth => "AP-17",
            Self::DomainBAppWorkload => "AP-18",
            Self::DomainCAiFoundry => "AP-19",
            Self::DomainDMcpAgentic => "AP-20",
            Self::DomainEGovernanceBypass => "AP-21",
            Self::DomainFArmCompute => "AP-22",
            Self::DomainGDataplaneStorage => "AP-23",
            Self::DomainHNetworkEgress => "AP-24",
            Self::DomainIObservabilityBlinding => "AP-25",
            Self::DomainJAksSupplyChainBilling => "AP-26",
            Self::DomainKMultiSubControl => "AP-27",
            Self::DomainLResilienceOutage => "AP-28",
            Self::DomainMPaasBlindspots => "AP-29",
            Self::DomainNAutonomySafety => "AP-30",
        }
    }

    #[must_use]
    pub const fn rule_id(self) -> &'static str {
        match self {
            Self::DomainAEntraAuth => "sub-shield.ap-17",
            Self::DomainBAppWorkload => "sub-shield.ap-18",
            Self::DomainCAiFoundry => "sub-shield.ap-19",
            Self::DomainDMcpAgentic => "sub-shield.ap-20",
            Self::DomainEGovernanceBypass => "sub-shield.ap-21",
            Self::DomainFArmCompute => "sub-shield.ap-22",
            Self::DomainGDataplaneStorage => "sub-shield.ap-23",
            Self::DomainHNetworkEgress => "sub-shield.ap-24",
            Self::DomainIObservabilityBlinding => "sub-shield.ap-25",
            Self::DomainJAksSupplyChainBilling => "sub-shield.ap-26",
            Self::DomainKMultiSubControl => "sub-shield.ap-27",
            Self::DomainLResilienceOutage => "sub-shield.ap-28",
            Self::DomainMPaasBlindspots => "sub-shield.ap-29",
            Self::DomainNAutonomySafety => "sub-shield.ap-30",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedDetectorDescriptor {
    pub id: &'static str,
    pub domain: ExtendedThreatDomain,
    pub attack_path_id: &'static str,
    pub rule_id: &'static str,
    pub mitre: &'static str,
    pub title_en: &'static str,
    pub title_ko: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtendedResourceSnapshot {
    pub resource_id: String,
    pub resource_type: String,
    pub subscription_id: String,
    pub location: String,
    pub properties: BTreeMap<String, String>,
    pub tags: BTreeMap<String, String>,
    pub diagnostics_enabled: bool,
    pub diagnostic_categories: Vec<String>,
    pub last_heartbeat_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtendedRuntimeEvent {
    pub event_id: String,
    pub plane: String,
    pub event_type: String,
    pub actor: String,
    pub source_ip: String,
    pub target_resource: String,
    pub subscription_id: String,
    pub timestamp_ms: i64,
    pub status: String,
    pub attributes: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtendedChangeWindow {
    pub window_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub allowed_resource_groups: Vec<String>,
    pub allowed_actors: Vec<String>,
    pub allowed_resource_types: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtendedTelemetryBundle {
    pub now_ms: i64,
    pub entra_signins: Vec<EntraSignInRecord>,
    pub m365_audits: Vec<M365AuditRecord>,
    pub arm_activities: Vec<ArmActivityRecord>,
    pub aoai_diagnostics: Vec<AoaiDiagnosticRecord>,
    pub mg_rbac_assignments: Vec<MgRbacAssignmentRecord>,
    pub containment_watches: Vec<ContainmentWatchEntry>,
    pub resource_snapshots: Vec<ExtendedResourceSnapshot>,
    pub runtime_events: Vec<ExtendedRuntimeEvent>,
    pub change_windows: Vec<ExtendedChangeWindow>,
    pub trusted_tenants: Vec<String>,
    pub owned_subscriptions: Vec<String>,
    pub owned_public_ips: Vec<String>,
    pub approved_registries: Vec<String>,
    pub approved_git_orgs: Vec<String>,
    pub approved_la_workspaces: Vec<String>,
    pub ci_principals: Vec<String>,
    pub finance_principals: Vec<String>,
    pub ca_exclusion_groups: Vec<String>,
    pub approved_mcp_tools: BTreeMap<String, String>,
    pub approved_regions: Vec<String>,
    pub break_glass_accounts: Vec<String>,
    pub prod_subscriptions: Vec<String>,
    pub nonprod_subscriptions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtendedThreatFinding {
    pub detector_id: String,
    pub domain: ExtendedThreatDomain,
    pub attack_path_id: String,
    pub rule_id: String,
    pub severity: AttackPathSeverity,
    pub mitre_techniques: Vec<String>,
    pub actor: String,
    pub target_resource: String,
    pub subscription_id: String,
    pub observed_from_ms: i64,
    pub observed_to_ms: Option<i64>,
    pub is_observability_blindspot: bool,
    pub summary_en: String,
    pub summary_ko: String,
    pub evidence: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtendedThreatEvaluationReport {
    pub findings: Vec<ExtendedThreatFinding>,
    pub domain_hit_counts: BTreeMap<String, usize>,
    pub blindspot_targets: Vec<String>,
    pub detectors_evaluated: usize,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
}

#[must_use]
pub fn attr<'a>(map: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    map.get(key).map(String::as_str).unwrap_or("")
}

#[must_use]
pub fn attr_bool(map: &BTreeMap<String, String>, key: &str) -> bool {
    matches!(
        attr(map, key).trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "enabled"
    )
}

#[must_use]
pub fn attr_i64(map: &BTreeMap<String, String>, key: &str) -> Option<i64> {
    attr(map, key).trim().parse::<i64>().ok()
}

#[must_use]
pub fn attr_u64(map: &BTreeMap<String, String>, key: &str) -> Option<u64> {
    attr(map, key).trim().parse::<u64>().ok()
}

#[must_use]
pub fn is_in_list_ci(list: &[String], candidate: &str) -> bool {
    let needle = candidate.trim().to_ascii_lowercase();
    !needle.is_empty()
        && list
            .iter()
            .any(|item| item.trim().to_ascii_lowercase() == needle)
}

#[must_use]
pub fn levenshtein_distance(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let (n, m) = (av.len(), bv.len());
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut curr = vec![0usize; m + 1];
    for i in 1..=n {
        curr[0] = i;
        for j in 1..=m {
            let cost = usize::from(av[i - 1] != bv[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[m]
}

#[must_use]
pub fn shannon_entropy_bits(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut freq = [0usize; 256];
    let bytes = s.as_bytes();
    for &b in bytes {
        freq[usize::from(b)] += 1;
    }
    let len = bytes.len() as f64;
    let mut ent = 0.0;
    for &c in &freq {
        if c > 0 {
            let p = c as f64 / len;
            ent -= p * p.log2();
        }
    }
    ent
}

#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn make_finding(
    detector_id: &str,
    domain: ExtendedThreatDomain,
    severity: AttackPathSeverity,
    mitre: &[&str],
    actor: impl Into<String>,
    target_resource: impl Into<String>,
    subscription_id: impl Into<String>,
    observed_from_ms: i64,
    observed_to_ms: Option<i64>,
    is_observability_blindspot: bool,
    summary_en: impl Into<String>,
    summary_ko: impl Into<String>,
    evidence: Vec<String>,
) -> ExtendedThreatFinding {
    ExtendedThreatFinding {
        detector_id: detector_id.to_string(),
        domain,
        attack_path_id: domain.attack_path_id().to_string(),
        rule_id: domain.rule_id().to_string(),
        severity,
        mitre_techniques: mitre.iter().map(|s| (*s).to_string()).collect(),
        actor: actor.into(),
        target_resource: target_resource.into(),
        subscription_id: subscription_id.into(),
        observed_from_ms,
        observed_to_ms,
        is_observability_blindspot,
        summary_en: summary_en.into(),
        summary_ko: summary_ko.into(),
        evidence,
    }
}

#[cfg(test)]
mod tests {
    use super::{levenshtein_distance, shannon_entropy_bits};

    #[test]
    fn helpers_compute_distance_and_entropy_accurately() {
        assert_eq!(levenshtein_distance("get_secret", "get_secrt"), 1);
        assert_eq!(levenshtein_distance("abc", "abc"), 0);
        assert!(shannon_entropy_bits("a9f4k2z8m1q7x0p5c3v6b8n2") > 3.5);
        assert!(shannon_entropy_bits("aaaaaaaaaaaa") < 0.1);
    }
}
