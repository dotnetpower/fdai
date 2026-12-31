// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, zero-I/O Subscription-Wide Security Attack-Path Reasoning & Alerting Engine.
//!
//! Evaluates an ontology snapshot covering EVERY resource in a customer's Azure subscription
//! (not only FDAI control-plane resources), discovers multi-hop attack chains and toxic
//! combinations, computes minimal Choke Points, and emits deduplicated, HIL-gated,
//! shadow-mode bilingual security alert notifications.

use fdai_contracts::subscription_security::{
    AttackPathFinding, AttackPathSeverity, SecurityEdge, SecurityExemption,
    SecurityNode, SecurityNodeKind, SecurityRelation, SubscriptionDefenseAssessment,
    SubscriptionSecuritySnapshot, SUBSCRIPTION_SECURITY_SCHEMA_VERSION,
};
use fdai_contracts::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub use crate::unknown_vuln_discovery::{
    correlate_multilayer_weak_signals, detect_silent_disappearance,
    evaluate_agentic_killchain_invariants, evaluate_cost_and_stealth_invariants,
    evaluate_declarative_pattern_ast, evaluate_first_seen_novelty, evaluate_security_invariants, resource_with_gap,
    is_off_hours_local, killchain_stage_for_signal, simulate_counterfactual_compromise,
    ActivityFiveTuple, DeclarativePatternMatch,
    CounterfactualBlastResult, InvariantViolationRecord, NoveltyEvaluation, SecurityInvariantDsl,
    SensorHeartbeatObservation, SilentDisappearanceFinding, WeakSignalChainVerdict,
    WeakSignalEvent,
};
pub use temporal_and_alerting::{alert_state_delta_gate, AlertStateDeltaDecision};
pub mod global_geo_catalog;
pub use global_geo_catalog::{resolve_csp_or_country_geo, GlobalGeoLocation};
pub mod account_creation_burst;
pub use account_creation_burst::{
    classify_account_creation_operation, evaluate_account_creation_bursts,
    extract_account_creation_events_from_m365_audits, is_azure_gpu_sku_or_workload,
    is_ultra_high_cost_gpu_sku, normalize_entra_operation_name, AccountCreationBurstTracker,
    AccountCreationEvent, AccountCreationKind,
};
pub mod entra_advanced_detectors;
pub use entra_advanced_detectors::{
    evaluate_entra_advanced_signals, is_ai_application_surface, is_cognitive_services_audience,
    is_first_party_public_client, is_ropc_protocol, is_script_tool_user_agent,
    is_single_factor_auth,
};
pub mod entra_signin_detector;
pub use entra_signin_detector::{
    classify_entra_error_code, evaluate_entra_signin_csv, evaluate_entra_signin_records,
    extract_risk_event_types_from_value, haversine_km, parse_entra_signin_csv,
    parse_entra_signin_record_from_json, parse_iso8601_utc_ms, parse_rfc4180_csv_row,
    parse_risk_event_tokens_str, EntraSignInDetectionReport, EntraSignInDetectionSummary,
    EntraSignInErrorClass, EntraSignInRecord, MAX_CSV_ROWS_PARSED,
};
pub mod entra_app_changes;
pub use entra_app_changes::{is_app_role_for_people, is_key_list_operation, key_list_change, KeyListChange};
pub mod m365_audit_detector;
pub use m365_audit_detector::{
    evaluate_m365_audit_csv, evaluate_m365_audit_records, evaluate_m365_audit_rows,
    is_m365_audit_headers, is_suspicious_temp_secret_name, parse_m365_audit_record_from_json,
    quiet_directory_rows,
    EphemeralSecretWindow, M365AuditDetectionReport, M365AuditDetectionSummary, M365AuditRecord,
};
pub mod account_alerts;
pub use account_alerts::{beyond_accounts, is_account_signal, ACCOUNT_ALERT_KEY_PREFIX, STANDING_QUIET_MS};
pub mod identity_attack_chain;
pub use identity_attack_chain::{
    attach_to_incidents, identity_story_ko, DailyWork, IdentityContext, IdentityHistory, IdentityIncident, IdentityReport,
    IDENTITY_INCIDENT_NODE_PREFIX,
};
pub mod cross_plane_correlator;
pub use cross_plane_correlator::{
    audit_mg_rbac_policy_bypass, evaluate_aoai_diagnostic_records,
    evaluate_cross_plane_correlation, extract_subscription_from_arm_id,
    parse_arm_activity_records_from_json, AoaiDiagnosticRecord, ArmActivityRecord,
    ContainmentWatchEntry, CrossPlaneCorrelationReport, MgRbacAssignmentRecord,
};
pub mod security_ontology_distiller;
pub use security_ontology_distiller::{
    distill_security_events_to_ontology, is_confounded_runner_or_maintenance,
    BitemporalSecurityEdge, DistilledCausalClaim, DistilledSecurityOntologyBundle,
    SecurityConfounderContext,
};
pub mod extended_threats;
pub use extended_threats::{
    all_148_extended_detectors, evaluate_extended_110_threats, evaluate_extended_148_threats,
    extended_findings_to_activity_signals, find_extended_detector_descriptor,
    promote_extended_findings_to_bitemporal_edges, ExtendedChangeWindow,
    ExtendedDetectorDescriptor, ExtendedResourceSnapshot, ExtendedRuntimeEvent,
    ExtendedTelemetryBundle, ExtendedThreatDomain, ExtendedThreatEvaluationReport,
    ExtendedThreatFinding, ALL_110_EXTENDED_DETECTORS, DETECTORS_PER_DOMAIN,
    EXTENDED_148_DETECTOR_COUNT, EXTENDED_DETECTOR_COUNT, TIER1_38_EXTENDED_DETECTORS,
    TIER1_DETECTOR_COUNT,
};
pub mod offline_geoip;
pub use offline_geoip::{
    parse_offline_geoip_csv, resolve_ip_offline, resolve_ip_offline_with_overrides,
    GeoPrefixOverride, IpNetworkClass, OfflineGeoResolution,
};
pub mod streaming_log;
pub use streaming_log::{
    classify_arm_high_risk_operation, parse_aoai_diagnostic_record_from_value,
    parse_arm_activity_record_from_value, parse_mg_rbac_record_from_value,
    synthesize_extended_runtime_events, EntraStreamingWatchlists, ForensicEvidenceItem,
    SpSecretTrackingEntry, StreamingCrossPlaneAggregator, StreamingCrossPlaneReport,
    StreamingEntraReport, StreamingEntraSignInEvaluator, StreamingM365AuditEvaluator,
    StreamingM365Report, StreamingWindowBudget,
};
pub mod external_attack_surface;
pub use external_attack_surface::{
    build_byok_provider_request_spec, build_zero_credential_chromium_plan,
    cluster_visual_captures_by_hamming, compute_dhash_64, correlate_external_portals_with_entra,
    evaluate_external_surface_observations, evaluate_passive_ct_and_tls_observations,
    evaluate_passive_dns_and_email_hygiene, extract_public_fqdn_from_text,
    extract_public_ipv4_from_text, hamming_distance_64,
    is_blocked_internal_or_special_ip, is_easm_inventory_headers, is_valid_host_label,
    normalize_byok_easm_json, normalize_ip_reputation_and_eoc_json, parse_easm_inventory_csv,
    propose_sub5m_exposure_containment, reconcile_observation_state, HIGH_RISK_DELTA_PORTS,
    scan_public_js_bundle_for_secrets, validate_authorization_scope,
    validate_entra_containment_safeguards, validate_sandbox_probe_url,
    verify_external_containment_effect, ArmPublicExposureDelta, AzureInsideOutInventory,
    ByokConnectorConfig, ByokEasmProvider, ByokProviderRequestSpec,
    EncryptedVisualEvidenceVault, EntraConditionalAccessPosture, EntraContainmentActionKind,
    EntraContainmentSafeguardBundle, ExternalPortalEntraCorrelation, PassiveCtTlsSnapshot,
    PassiveDnsEmailSnapshot, PublicJsSecretFinding, ShadowContainmentProposal, VisualCaptureRef,
    VisualClusterGroup, VisualEvidenceMetadata, VisualProbeExecutionPlan, VisualProbeJobSpec,
    VisualVaultCallerRole, ACTION_BLOCK_CA_NAMED_LOCATION, ACTION_REMOVE_ROGUE_APP_CREDENTIAL,
    ACTION_REVOKE_ENTRA_SESSIONS, SUB5M_CONTAINMENT_SLA_SECONDS,
};
pub mod threat_signature_engine;
pub use threat_signature_engine::{
    all_rule_banks, evaluate_threat_text, normalize_threat_payload, threat_catalog_rules_json,
    threat_catalog_summary_json, threat_filter_words, total_threat_rule_count, AuthoritativeFramework, DefenseTier,
    ThreatCategory, ThreatRuleMatch, ThreatRuleSpec, ThreatSeverity, ThreatSurface,
};
pub mod breach_investigation;
pub mod mandatory_monitoring;
pub use mandatory_monitoring::{
    collect_policy_advisories, evaluate_cost_containment_gate, evaluate_mandatory_monitoring,
    evaluate_mandatory_monitoring_readiness, external_azure_policy_advisories,
    is_kst_business_hours, is_kst_off_hours, is_suspicious_i5_filename, kst_hour_of_day, kst_weekday,
    mandatory_control_ids, mandatory_control_tier, ActivityLogDirectReadStatus, AlertIntakeMode,
    AlertIntakeStatus, AoaiUsageWindowSample, AppDeploymentEvent,
    AppServiceConfigDriftSample, AppServiceTrafficSample, ControlOperationalState,
    ControlReadinessEntry, CostContainmentActionKind, CostContainmentAuthorization,
    CostContainmentGateDecision, CostContainmentProposal, CostContainmentSevenSafeguards,
    CostUsageSpikeSample, DefenderPlanPosture, EgressFlowSample, EntraDirectoryAuditEvent,
    EntraSpAuditEvent, GovernedRunbookDispatchPayload, InfraDriftDelta, KeyVaultAccessSample,
    KuduArtifactProbeSnapshot, MandatoryArmEvent, MandatoryControlFinding, MandatoryControlTier,
    MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy, MandatoryRolloutMode,
    MandatoryMonitoringReadinessReport, MandatoryMonitoringReport,
    MandatoryMonitoringRuntimeContext, MandatoryNotificationChannel, MandatoryPriority,
    PolicyReadinessAdvisory, ReadinessAdvisorySeverity, SpSignInSample, MANDATORY_CONTROL_COUNT,
    MANDATORY_CORE_CONTROL_IDS, MANDATORY_EXTENDED_CONTROL_IDS,
    MAX_COST_CONTAINMENT_BLAST_RADIUS,
};

pub const ROUTE_ATTACK_PATH_ALERT: &str = "subscription_security_attack_path_alert";
pub const ROUTE_POSTURE_DIGEST_DAILY: &str = "digest_subscription_security_posture_daily";
pub const TRUST_TIER_A2_OPERATIONAL_ALERT: &str = "a2_operational_alert";
pub const TRUST_TIER_A4_DIGEST: &str = "a4_digest";
pub const SHADOW_AUTONOMY_MODE: &str = "shadow";

const MAX_GRAPH_HOPS: usize = 6;
const MAX_TRAVERSED_PATHS: usize = 128;

pub(super) fn is_traversal_edge(rel: SecurityRelation) -> bool {
    matches!(
        rel,
        SecurityRelation::ExposesToInternet
            | SecurityRelation::ExposesToAzureCloud
            | SecurityRelation::CanRouteTo
            | SecurityRelation::HasIdentity
            | SecurityRelation::HasRoleOn
            | SecurityRelation::CanReadSecret
            | SecurityRelation::CanWriteData
            | SecurityRelation::CanMutateRbac
            | SecurityRelation::CanDeleteOrPurge
            | SecurityRelation::CanDisableGuardrail
            | SecurityRelation::SharesHostWith
    )
}

/// Whether anyone on the internet, or a build machine, can start from this resource.
#[must_use]
pub fn is_untrusted_entry(node: &SecurityNode) -> bool {
    node.is_internet_exposed
        || node.is_azure_cloud_exposed
        || node.public_network_access_enabled
        || matches!(
            node.kind,
            SecurityNodeKind::Internet
                | SecurityNodeKind::PublicEndpoint
                | SecurityNodeKind::RunnerHost
        )
}

/// Whether reaching this resource is worth reporting as an attack path.
#[must_use]
pub fn is_sensitive_target(node: &SecurityNode) -> bool {
    node.is_crown_jewel
        || node.is_evidence_store
        || matches!(
            node.kind,
            SecurityNodeKind::KeyVault
                | SecurityNodeKind::Database
                | SecurityNodeKind::SubscriptionControlPlane
        )
}

pub(super) fn is_local_auth_sensitive_kind(kind: SecurityNodeKind) -> bool {
    matches!(
        kind,
        SecurityNodeKind::Database
            | SecurityNodeKind::StorageAccount
            | SecurityNodeKind::KeyVault
            | SecurityNodeKind::ContainerRegistry
            | SecurityNodeKind::AiEndpoint
            | SecurityNodeKind::ContainerCluster
    )
}

pub(super) fn compute_evidence_digest(pairs: &[(&str, &str)]) -> u64 {
    let bytes = canonical_kv_jcs_bytes(pairs);
    canonical_digest_fnv1a64(&bytes)
}

pub(super) fn dedup_key_for(subscription_id: &str, signature_id: &str, choke_point_id: &str, target_id: &str) -> String {
    let digest = compute_evidence_digest(&[
        ("choke_point", choke_point_id),
        ("signature", signature_id),
        ("subscription", subscription_id),
        ("target", target_id),
    ]);
    format!("ap:{signature_id}:{digest:016x}")
}

pub(super) fn finding_id_for(signature_id: &str, entry_id: &str, target_id: &str, digest: u64) -> String {
    let short_entry = entry_id.chars().take(16).collect::<String>();
    let short_target = target_id.chars().take(16).collect::<String>();
    format!("{signature_id}-{short_entry}-{short_target}-{digest:08x}")
}

pub(super) fn is_active_exemption(
    exemptions: &[SecurityExemption],
    signature_id: &str,
    target_node_id: &str,
    observed_at_ms: i64,
) -> bool {
    exemptions.iter().any(|ex| {
        ex.signature_id == signature_id
            && ex.target_node_id.eq_ignore_ascii_case(target_node_id)
            && ex.expires_at_ms > observed_at_ms
            && !ex.approved_by.trim().is_empty()
    })
}

pub(super) fn is_in_change_window(snapshot: &SubscriptionSecuritySnapshot, resource_group: &str) -> bool {
    let Some(cw) = &snapshot.active_change_window else {
        return false;
    };
    snapshot.observed_at_ms >= cw.starts_at_ms
        && snapshot.observed_at_ms <= cw.ends_at_ms
        && cw
            .scoped_resource_groups
            .iter()
            .any(|rg| rg.eq_ignore_ascii_case(resource_group))
}

pub(super) fn default_action_for_signature(signature_id: &str, target_kind: Option<SecurityNodeKind>) -> &'static str {
    match signature_id {
        "AP-01" => "remediate.disable-public-access",
        "AP-02" => match target_kind {
            Some(SecurityNodeKind::KeyVault) => "remediate.enable-purge-protection",
            _ => "remediate.azure-policy-managed",
        },
        "AP-03" | "AP-05" | "AP-11" => "remediate.right-size-role",
        "AP-04" => "remediate.azure-policy-managed",
        "AP-06" => "remediate.restrict-network-access",
        "AP-07" => "remediate.enable-rbac",
        "AP-08" => "remediate.enable-diagnostic-settings",
        "AP-09" => "remediate.set-retention-policy",
        "AP-10" | "AP-26" => "remediate.kubernetes-network-policy",
        "AP-17" | "AP-18" | "AP-27" => "remediate.right-size-role",
        "AP-21" | "AP-28" => "remediate.azure-policy-managed",
        "AP-23" | "AP-24" | "AP-29" => "remediate.restrict-network-access",
        "AP-25" => "remediate.enable-diagnostic-settings",
        "AP-12" | "AP-13" | "AP-14" | "AP-15" | "AP-16" | "AP-19" | "AP-20" | "AP-22" | "AP-30" => {
            "tool.file-security-followup"
        }
        _ => "tool.file-security-followup",
    }
}

pub(super) fn choose_choke_point(
    hop_nodes: &[String],
    hop_relations: &[SecurityRelation],
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
) -> String {
    // Prefer the first concrete non-Internet exposure/identity/network choke point along the path.
    for (idx, rel) in hop_relations.iter().enumerate() {
        if matches!(
            rel,
            SecurityRelation::ExposesToInternet
                | SecurityRelation::ExposesToAzureCloud
                | SecurityRelation::CanMutateRbac
                | SecurityRelation::HasIdentity
        ) {
            if let Some(next_id) = hop_nodes.get(idx + 1) {
                if nodes_by_id
                    .get(next_id.as_str())
                    .is_some_and(|n| n.kind != SecurityNodeKind::Internet)
                {
                    return next_id.clone();
                }
            }
        }
    }
    for nid in hop_nodes {
        if nodes_by_id
            .get(nid.as_str())
            .is_some_and(|n| n.kind != SecurityNodeKind::Internet)
        {
            return nid.clone();
        }
    }
    hop_nodes.first().cloned().unwrap_or_default()
}

pub(super) struct FindingSpec<'a> {
    signature_id: &'a str,
    severity: AttackPathSeverity,
    confidence_bps: u16,
    is_active_attack_chain: bool,
    is_canary_tripwire: bool,
    hop_node_ids: Vec<String>,
    hop_relations: Vec<SecurityRelation>,
    mitre_techniques: &'a [&'a str],
    blast_radius_score: u16,
    choke_point_node_id: String,
    recommended_action_type: &'a str,
    summary_en: String,
    summary_ko: String,
}

pub(super) fn build_finding(
    snapshot: &SubscriptionSecuritySnapshot,
    spec: FindingSpec<'_>,
) -> AttackPathFinding {
    let entry_node_id = spec.hop_node_ids.first().cloned().unwrap_or_default();
    let target_crown_jewel_id = spec.hop_node_ids.last().cloned().unwrap_or_default();
    let hops_joined = spec.hop_node_ids.join("->");
    let digest = compute_evidence_digest(&[
        ("choke_point", spec.choke_point_node_id.as_str()),
        ("hops", hops_joined.as_str()),
        ("signature", spec.signature_id),
        ("subscription", snapshot.subscription_id.as_str()),
        ("target", target_crown_jewel_id.as_str()),
    ]);
    AttackPathFinding {
        finding_id: finding_id_for(spec.signature_id, &entry_node_id, &target_crown_jewel_id, digest),
        signature_id: String::from(spec.signature_id),
        severity: spec.severity,
        confidence_bps: spec.confidence_bps,
        is_active_attack_chain: spec.is_active_attack_chain,
        is_canary_tripwire: spec.is_canary_tripwire,
        entry_node_id,
        target_crown_jewel_id,
        hop_node_ids: spec.hop_node_ids,
        hop_relations: spec.hop_relations,
        mitre_techniques: spec.mitre_techniques.iter().map(|s| String::from(*s)).collect(),
        blast_radius_score: spec.blast_radius_score,
        choke_point_node_id: spec.choke_point_node_id,
        recommended_action_type: String::from(spec.recommended_action_type),
        requires_hil_approval: true,
        autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
        summary_en: spec.summary_en,
        summary_ko: spec.summary_ko,
        evidence_digest_fnv1a: digest,
    }
}

/// Nodes with an outgoing path of any length to a sensitive target or an RBAC mutation edge.
/// Other nodes cannot add a finding, so following them would only use up the budget.
fn nodes_leading_to_target<'a>(
    snapshot: &'a SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
) -> BTreeSet<&'a str> {
    let mut sources: BTreeMap<&str, Vec<&'a str>> = BTreeMap::new();
    let mut found: BTreeSet<&'a str> = BTreeSet::new();
    let mut open: Vec<&'a str> = Vec::new();
    for edge in snapshot.edges.iter().filter(|e| is_traversal_edge(e.relation)) {
        let Some(to) = nodes_by_id.get(edge.to.as_str()) else {
            continue;
        };
        if edge.relation == SecurityRelation::CanMutateRbac || is_sensitive_target(to) {
            if found.insert(&edge.from) {
                open.push(&edge.from);
            }
        } else {
            sources.entry(&edge.to).or_default().push(&edge.from);
        }
    }
    while let Some(node) = open.pop() {
        for &from in sources.get(node).into_iter().flatten() {
            if found.insert(from) {
                open.push(from);
            }
        }
    }
    found
}

fn discover_multi_hop_exposure_paths(
    snapshot: &SubscriptionSecuritySnapshot,
    nodes_by_id: &BTreeMap<&str, &SecurityNode>,
    adjacency: &BTreeMap<&str, Vec<&SecurityEdge>>,
    budget: fdai_contracts::vuln_proof_contract::TraversalBudget,
    out: &mut Vec<AttackPathFinding>,
) -> fdai_contracts::vuln_proof_contract::TruncatedBudgetReceipt {
    let mut seen_pair_sigs: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut max_observed_hops: usize = 0;
    let mut visited_nodes: usize = 0;
    let mut omitted_count: usize = 0;
    if !budget.is_valid() {
        return fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
            budget,
            0,
            snapshot.nodes.len(),
            0,
            snapshot.nodes.len().max(1),
        );
    }

    // Report every directly exposed crown jewel before the budget can run out (0-hop exposure).
    for entry in snapshot.nodes.iter().filter(|n| is_untrusted_entry(n)) {
        if is_sensitive_target(entry) && entry.kind != SecurityNodeKind::Internet {
            let key = (
                String::from("AP-01"),
                entry.node_id.clone(),
                entry.node_id.clone(),
            );
            if seen_pair_sigs.insert(key) {
                // An open network alone still asks for a sign-in.
                let only_network = !entry.is_azure_cloud_exposed
                    && !entry.is_internet_exposed
                    && entry.kind != SecurityNodeKind::PublicEndpoint;
                let exposure_label = if entry.is_azure_cloud_exposed {
                    "AzureCloud service tag"
                } else {
                    "public internet"
                };
                out.push(build_finding(
                    snapshot,
                    FindingSpec {
                        signature_id: "AP-01",
                        severity: if only_network {
                            AttackPathSeverity::High
                        } else {
                            AttackPathSeverity::Critical
                        },
                        confidence_bps: 9600,
                        is_active_attack_chain: false,
                        is_canary_tripwire: false,
                        hop_node_ids: vec![entry.node_id.clone()],
                        hop_relations: vec![if entry.is_azure_cloud_exposed {
                            SecurityRelation::ExposesToAzureCloud
                        } else {
                            SecurityRelation::ExposesToInternet
                        }],
                        mitre_techniques: &["T1190", "T1530"],
                        blast_radius_score: if only_network { 60 } else { 90 },
                        choke_point_node_id: entry.node_id.clone(),
                        recommended_action_type: default_action_for_signature(
                            "AP-01",
                            Some(entry.kind),
                        ),
                        summary_en: if only_network {
                            format!(
                                "Crown-jewel resource `{}` ({}) accepts connections from every network, so only its sign-in protects it.",
                                entry.name, entry.resource_type
                            )
                        } else {
                            format!(
                                "Crown-jewel resource `{}` ({}) is directly exposed to {}.",
                                entry.name, entry.resource_type, exposure_label
                            )
                        },
                        summary_ko: if only_network {
                            format!(
                                "핵심 자산 `{}`({})이(가) 모든 네트워크의 접속을 받아 로그인만으로 보호됩니다.",
                                entry.name, entry.resource_type
                            )
                        } else {
                            format!(
                                "핵심 자산 `{}`({})이(가) {}에 직접 노출되어 즉시 침투 경로가 열려 있습니다.",
                                entry.name, entry.resource_type, exposure_label
                            )
                        },
                    },
                ));
            }
        }
    }

    let leads_to_target = nodes_leading_to_target(snapshot, nodes_by_id);
    for entry in &snapshot.nodes {
        if !is_untrusted_entry(entry) || !leads_to_target.contains(entry.node_id.as_str()) {
            continue;
        }
        // A second path to a node finds nothing new.
        let mut expanded: BTreeSet<&str> = BTreeSet::from([entry.node_id.as_str()]);
        // Bounded BFS multi-hop traversal to sensitive crown jewels or RBAC mutation edges
        let mut queue: VecDeque<(Vec<String>, Vec<SecurityRelation>)> = VecDeque::new();
        queue.push_back((vec![entry.node_id.clone()], Vec::new()));

        while let Some((path, rels)) = queue.pop_front() {
            visited_nodes = visited_nodes.saturating_add(1);
            if visited_nodes > budget.max_nodes {
                omitted_count = omitted_count.saturating_add(queue.len().saturating_add(1));
                return fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
                    budget,
                    max_observed_hops,
                    visited_nodes,
                    out.len(),
                    omitted_count,
                );
            }
            if out.len() >= budget.max_paths {
                omitted_count = omitted_count.saturating_add(queue.len().saturating_add(1));
                return fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
                    budget,
                    max_observed_hops,
                    visited_nodes,
                    out.len(),
                    omitted_count,
                );
            }
            if rels.len() > max_observed_hops {
                max_observed_hops = rels.len();
            }
            if rels.len() >= budget.max_hops {
                if let Some(curr_id) = path.last() {
                    if let Some(edges) = adjacency.get(curr_id.as_str()) {
                        let extra = edges
                            .iter()
                            .filter(|e| {
                                is_traversal_edge(e.relation)
                                    && !path.iter().any(|v| v == &e.to)
                                    && (leads_to_target.contains(e.to.as_str())
                                        || e.relation == SecurityRelation::CanMutateRbac
                                        || nodes_by_id
                                            .get(e.to.as_str())
                                            .is_some_and(|n| is_sensitive_target(n)))
                            })
                            .count();
                        if extra > 0 {
                            max_observed_hops = max_observed_hops.max(rels.len().saturating_add(1));
                            omitted_count = omitted_count.saturating_add(extra);
                        }
                    }
                }
                continue;
            }
            let Some(curr_id) = path.last() else {
                continue;
            };
            let Some(edges) = adjacency.get(curr_id.as_str()) else {
                continue;
            };
            for edge in edges {
                if !is_traversal_edge(edge.relation) {
                    continue;
                }
                // Rights over a resource that the path already passed are still an escalation.
                if edge.relation != SecurityRelation::CanMutateRbac
                    && path.iter().any(|visited| visited == &edge.to)
                {
                    continue;
                }
                let Some(next_node) = nodes_by_id.get(edge.to.as_str()) else {
                    continue;
                };
                let mut next_path = path.clone();
                next_path.push(edge.to.clone());
                let mut next_rels = rels.clone();
                next_rels.push(edge.relation);

                if edge.relation == SecurityRelation::CanMutateRbac {
                    let key = (
                        String::from("AP-03"),
                        entry.node_id.clone(),
                        next_node.node_id.clone(),
                    );
                    if seen_pair_sigs.insert(key) {
                        let choke = choose_choke_point(&next_path, &next_rels, nodes_by_id);
                        out.push(build_finding(
                            snapshot,
                            FindingSpec {
                                signature_id: "AP-03",
                                severity: AttackPathSeverity::Critical,
                                confidence_bps: 9700,
                                is_active_attack_chain: false,
                                is_canary_tripwire: false,
                                hop_node_ids: next_path.clone(),
                                hop_relations: next_rels.clone(),
                                mitre_techniques: &["T1098", "T1078.004"],
                                blast_radius_score: 98,
                                choke_point_node_id: choke,
                                recommended_action_type: default_action_for_signature(
                                    "AP-03",
                                    Some(next_node.kind),
                                ),
                                summary_en: format!(
                                    "Privilege escalation path from `{}` reaches unconstrained RBAC mutation on `{}` ({} hops).",
                                    entry.name,
                                    next_node.name,
                                    next_rels.len()
                                ),
                                summary_ko: format!(
                                    "`{}`에서 시작해 {}홉 만에 `{}`의 RBAC 권한 변경(권한 상승)에 도달할 수 있습니다.",
                                    entry.name,
                                    next_rels.len(),
                                    next_node.name
                                ),
                            },
                        ));
                    }
                    continue;
                }

                if is_sensitive_target(next_node) {
                    let key = (
                        String::from("AP-01"),
                        entry.node_id.clone(),
                        next_node.node_id.clone(),
                    );
                    if seen_pair_sigs.insert(key) {
                        let choke = choose_choke_point(&next_path, &next_rels, nodes_by_id);
                        // Closing network access does not help at an identity or a role.
                        let action = match nodes_by_id.get(choke.as_str()).map(|n| n.kind) {
                            Some(
                                SecurityNodeKind::ManagedIdentity
                                | SecurityNodeKind::RoleAssignment,
                            ) => "remediate.right-size-role",
                            _ => default_action_for_signature("AP-01", Some(next_node.kind)),
                        };
                        let blast = (75_u16 + (next_rels.len() as u16).saturating_mul(5)).min(95);
                        out.push(build_finding(
                            snapshot,
                            FindingSpec {
                                signature_id: "AP-01",
                                severity: AttackPathSeverity::Critical,
                                confidence_bps: 9400,
                                is_active_attack_chain: false,
                                is_canary_tripwire: false,
                                hop_node_ids: next_path.clone(),
                                hop_relations: next_rels.clone(),
                                mitre_techniques: &["T1190", "T1552.005", "T1530"],
                                blast_radius_score: blast,
                                choke_point_node_id: choke,
                                recommended_action_type: action,
                                summary_en: format!(
                                    "Multi-hop attack path ({} hops) connects exposed `{}` to crown jewel `{}` ({}).",
                                    next_rels.len(),
                                    entry.name,
                                    next_node.name,
                                    next_node.resource_type
                                ),
                                summary_ko: format!(
                                    "외부/신뢰경계 노출 진입점 `{}`에서 {}홉을 거쳐 핵심 자산 `{}`({})에 도달하는 공격 경로가 추론되었습니다.",
                                    entry.name,
                                    next_rels.len(),
                                    next_node.name,
                                    next_node.resource_type
                                ),
                            },
                        ));
                    }
                    continue;
                }

                if leads_to_target.contains(edge.to.as_str())
                    && expanded.insert(edge.to.as_str())
                {
                    queue.push_back((next_path, next_rels));
                }
            }
        }
    }
    fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
        budget,
        max_observed_hops,
        visited_nodes,
        out.len(),
        omitted_count,
    )
}


mod structural;
mod temporal_and_alerting;
use structural::evaluate_structural_and_temporal_signatures;
use temporal_and_alerting::{build_notifications, compute_choke_points};

pub fn evaluate_subscription_defense(
    snapshot: &SubscriptionSecuritySnapshot,
) -> SubscriptionDefenseAssessment {
    let budget = fdai_contracts::vuln_proof_contract::TraversalBudget::new(
        MAX_GRAPH_HOPS,
        fdai_contracts::vuln_proof_contract::DEFAULT_MAX_NODES,
        MAX_TRAVERSED_PATHS,
    );
    evaluate_subscription_defense_within(snapshot, budget).0
}

/// `evaluate_subscription_defense` with the caller's budget. The flag is true when that budget
/// ended the search early, so the assessment can lack attack paths.
#[must_use]
pub fn evaluate_subscription_defense_within(
    snapshot: &SubscriptionSecuritySnapshot,
    budget: fdai_contracts::vuln_proof_contract::TraversalBudget,
) -> (SubscriptionDefenseAssessment, bool) {
    // Evidence-governed abstention gate (FDAI Principle 6): never claim a subscription is safe
    // when schema_version is unsupported, inventory is empty, or freshness violates its bound.
    if snapshot.schema_version != SUBSCRIPTION_SECURITY_SCHEMA_VERSION {
        let abstained = SubscriptionDefenseAssessment {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: snapshot.subscription_id.clone(),
            observed_at_ms: snapshot.observed_at_ms,
            evaluated_resources: snapshot.nodes.len(),
            evaluated_edges: snapshot.edges.len(),
            evaluated_signals: snapshot.activity_signals.len(),
            attack_paths: Vec::new(),
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 0,
            posture_grade: String::from("ABSTAINED"),
            stale_evidence_abstained: true,
            abstention_reason: Some(format!(
                "unsupported_schema_version: received `{}` expected `{}`",
                snapshot.schema_version, SUBSCRIPTION_SECURITY_SCHEMA_VERSION
            )),
        };
        return (abstained, false);
    }

    if snapshot.nodes.is_empty() {
        let abstained = SubscriptionDefenseAssessment {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: snapshot.subscription_id.clone(),
            observed_at_ms: snapshot.observed_at_ms,
            evaluated_resources: 0,
            evaluated_edges: snapshot.edges.len(),
            evaluated_signals: snapshot.activity_signals.len(),
            attack_paths: Vec::new(),
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 0,
            posture_grade: String::from("ABSTAINED"),
            stale_evidence_abstained: true,
            abstention_reason: Some(String::from(
                "incomplete_evidence: subscription ontology snapshot contains zero resources",
            )),
        };
        return (abstained, false);
    }

    if snapshot.freshness_seconds > snapshot.max_freshness_seconds {
        let abstained = SubscriptionDefenseAssessment {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: snapshot.subscription_id.clone(),
            observed_at_ms: snapshot.observed_at_ms,
            evaluated_resources: snapshot.nodes.len(),
            evaluated_edges: snapshot.edges.len(),
            evaluated_signals: snapshot.activity_signals.len(),
            attack_paths: Vec::new(),
            choke_points: Vec::new(),
            notifications: Vec::new(),
            defense_score_100: 0,
            posture_grade: String::from("ABSTAINED"),
            stale_evidence_abstained: true,
            abstention_reason: Some(format!(
                "stale_evidence: freshness_seconds={} exceeds max_freshness_seconds={}",
                snapshot.freshness_seconds, snapshot.max_freshness_seconds
            )),
        };
        return (abstained, false);
    }

    let nodes_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();
    let mut adjacency: BTreeMap<&str, Vec<&SecurityEdge>> = BTreeMap::new();
    for edge in &snapshot.edges {
        adjacency
            .entry(edge.from.as_str())
            .or_default()
            .push(edge);
    }

    let mut findings = Vec::new();
    let receipt = discover_multi_hop_exposure_paths(
        snapshot,
        &nodes_by_id,
        &adjacency,
        budget,
        &mut findings,
    );
    let truncated =
        receipt.observed_nodes > budget.max_nodes || receipt.observed_paths >= budget.max_paths;
    evaluate_structural_and_temporal_signatures(snapshot, &nodes_by_id, &adjacency, &mut findings);
    findings.retain(|finding| !snapshot.switched_off_signatures.contains(&finding.signature_id));

    // Deterministic ordering: Canary/Active first -> Severity -> Blast Radius -> Finding ID
    findings.sort_by(|a, b| {
        b.is_canary_tripwire
            .cmp(&a.is_canary_tripwire)
            .then_with(|| b.is_active_attack_chain.cmp(&a.is_active_attack_chain))
            .then_with(|| a.severity.cmp(&b.severity))
            .then_with(|| b.blast_radius_score.cmp(&a.blast_radius_score))
            .then_with(|| a.finding_id.cmp(&b.finding_id))
    });

    let choke_points = compute_choke_points(&findings, &nodes_by_id);
    let notifications = build_notifications(snapshot, &findings, &nodes_by_id);

    let total_penalty: u32 = findings
        .iter()
        .map(|f| {
            let base = f.severity.base_penalty();
            if f.is_active_attack_chain {
                base.saturating_add(10)
            } else {
                base
            }
        })
        .sum();
    let defense_score_100 = u8::try_from(100_u32.saturating_sub(total_penalty)).unwrap_or(0);
    let posture_grade = if findings
        .iter()
        .any(|f| f.is_canary_tripwire || f.is_active_attack_chain)
    {
        "ACTIVE_THREAT"
    } else if defense_score_100 >= 95 {
        "IRONCLAD"
    } else if defense_score_100 >= 80 {
        "HARDENED"
    } else if defense_score_100 >= 60 {
        "ELEVATED_RISK"
    } else {
        "CRITICAL_EXPOSURE"
    };

    let assessment = SubscriptionDefenseAssessment {
        schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
        subscription_id: snapshot.subscription_id.clone(),
        observed_at_ms: snapshot.observed_at_ms,
        evaluated_resources: snapshot.nodes.len(),
        evaluated_edges: snapshot.edges.len(),
        evaluated_signals: snapshot.activity_signals.len(),
        attack_paths: findings,
        choke_points,
        notifications,
        defense_score_100,
        posture_grade: String::from(posture_grade),
        stale_evidence_abstained: false,
        abstention_reason: None,
    };
    (assessment, truncated)
}


/// Evaluates a subscription snapshot with an explicit Fail-Closed `TraversalBudget`, returning
/// both the defense assessment, the truncation receipt, and unified `ProofCarryingFindingContract`s.
#[must_use]
pub fn evaluate_subscription_defense_with_budget(
    snapshot: &SubscriptionSecuritySnapshot,
    budget: fdai_contracts::vuln_proof_contract::TraversalBudget,
) -> (
    SubscriptionDefenseAssessment,
    fdai_contracts::vuln_proof_contract::TruncatedBudgetReceipt,
    Vec<fdai_contracts::vuln_proof_contract::ProofCarryingFindingContract>,
) {
    let mut assessment = evaluate_subscription_defense(snapshot);
    if assessment.stale_evidence_abstained {
        let empty_receipt = fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
            budget,
            0,
            snapshot.nodes.len(),
            0,
            snapshot.nodes.len().max(1),
        );
        return (assessment, empty_receipt, Vec::new());
    }
    let nodes_by_id: BTreeMap<&str, &SecurityNode> = snapshot
        .nodes
        .iter()
        .map(|n| (n.node_id.as_str(), n))
        .collect();
    let mut adjacency: BTreeMap<&str, Vec<&SecurityEdge>> = BTreeMap::new();
    for edge in &snapshot.edges {
        adjacency.entry(edge.from.as_str()).or_default().push(edge);
    }
    let mut bounded_findings = Vec::new();
    let receipt = discover_multi_hop_exposure_paths(
        snapshot,
        &nodes_by_id,
        &adjacency,
        budget,
        &mut bounded_findings,
    );
    evaluate_structural_and_temporal_signatures(
        snapshot,
        &nodes_by_id,
        &adjacency,
        &mut bounded_findings,
    );
    assessment.attack_paths = bounded_findings;
    let contracts = assessment
        .attack_paths
        .iter()
        .map(|f| {
            let proof_summary = format!(
                "{}:{}->{}({})",
                f.signature_id,
                f.entry_node_id,
                f.target_crown_jewel_id,
                f.hop_node_ids.join("->")
            );
            fdai_contracts::vuln_proof_contract::ProofCarryingFindingContract::new_shadow_verified(
                f.finding_id.clone(),
                fdai_contracts::vuln_proof_contract::VulnerabilityDomain::CloudFormal,
                f.signature_id.clone(),
                f.target_crown_jewel_id.clone(),
                "SubscriptionSecurityShield+TAC+CloudLens",
                &proof_summary,
                None,
                fdai_contracts::vuln_proof_contract::ProofEvidenceGrade::FormalSmtDatalogProof,
                f64::from(f.confidence_bps) / 10_000.0,
                receipt,
            )
        })
        .collect();
    (assessment, receipt, contracts)
}

#[cfg(test)]
mod tests;
