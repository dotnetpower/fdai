// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only probe authority allowlist, tri-state Azure guard synthesis,
//! monotonic fail-closed override, and cross-authority probe adjudication.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::{MAX_PROBE_AGE_MS, MAX_PROBE_FRESHNESS_SECONDS};
use crate::anti_hallucination::adjudicate_cross_authority;
use fdai_contracts::azure_resource_hot_causal::{
    AzureReadOnlyProbeKind, AzureReadOnlyProbeOutcomeContract,
};
use fdai_contracts::subscription_security::{
    SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

/// Allowlist of trusted independent Azure read-only probe authorities (`AZHC-RT-03`).
#[must_use]
pub fn is_trusted_azure_probe_authority(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    matches!(
        s.as_str(),
        "azure-arm-read-only-probe"
            | "azure-arm-probe"
            | "azure-arm-probe-1"
            | "azure-arm-probe-2"
            | "azure-resource-graph"
            | "azure-network-watcher"
            | "azure-rbac-checkaccess"
            | "azure-aks-sar"
            | "azure-dns-resolver"
            | "azure-defender-read"
            | "azure-monitor-diagnostic"
            | "heimdall-readonly-probe"
            | "vidar-readonly-probe"
    )
}

#[must_use]
pub fn is_valid_sha256_probe_digest(raw: &str) -> bool {
    let s = raw.trim();
    let Some(hex) = s.strip_prefix("sha256:") else {
        return false;
    };
    (16..=64).contains(&hex.len()) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

#[must_use]
pub(crate) fn is_constitutional_floor_node(node: &SecurityNode) -> bool {
    node.is_evidence_store
        || node
            .tags
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("canary") || v.eq_ignore_ascii_case("canary"))
        || node.name.to_ascii_lowercase().contains("canary")
}

/// Sanitizes and deduplicates snapshot nodes & strips dangling edges (`AZHC-RT-12`).
#[must_use]
pub(crate) fn sanitize_and_dedup_snapshot_nodes(
    snapshot: &SubscriptionSecuritySnapshot,
) -> SubscriptionSecuritySnapshot {
    let mut clean = snapshot.clone();
    let mut seen_ids = BTreeSet::new();
    let mut valid_nodes = Vec::with_capacity(snapshot.nodes.len());
    for node in &snapshot.nodes {
        let id = node.node_id.trim();
        if id.is_empty()
            || id.len() > 256
            || id.contains("::")
            || id.chars().any(char::is_control)
        {
            continue;
        }
        if seen_ids.insert(id.to_string()) {
            let mut n = node.clone();
            n.node_id = id.to_string();
            valid_nodes.push(n);
        }
    }
    clean.edges = snapshot
        .edges
        .iter()
        .filter(|e| seen_ids.contains(e.from.trim()) && seen_ids.contains(e.to.trim()))
        .cloned()
        .collect();
    clean.nodes = valid_nodes;
    clean
}


/// Derives tri-state guard predicates (`Some(true)` active / `Some(false)` absent / `None` unknown)
/// from deployed Azure resource properties, explicit overrides, and verified read-only probe outcomes.
pub(crate) fn synthesize_tri_state_guard_map(
    snapshot: &SubscriptionSecuritySnapshot,
    explicit_guards: &BTreeMap<String, Option<bool>>,
    verified_probe_map: &BTreeMap<(String, AzureReadOnlyProbeKind), Option<bool>>,
) -> BTreeMap<String, Option<bool>> {
    let mut guards: BTreeMap<String, Option<bool>> = BTreeMap::new();

    for node in &snapshot.nodes {
        let prefix = &node.node_id;
        // Network exposure guard
        if node.public_network_access_enabled || node.is_internet_exposed || node.is_azure_cloud_exposed {
            guards.insert(format!("{prefix}::nsg_deny_public_ingress"), Some(false));
        } else if matches!(
            node.kind,
            SecurityNodeKind::PublicEndpoint
                | SecurityNodeKind::NetworkSecurityGroup
                | SecurityNodeKind::ContainerCluster
                | SecurityNodeKind::ComputeWorkload
                | SecurityNodeKind::Database
                | SecurityNodeKind::KeyVault
                | SecurityNodeKind::StorageAccount
        ) {
            // Without explicit NSG/PE probe evidence, mark uncertain if azure_policy_guardrail_enabled is false
            if node.azure_policy_guardrail_enabled {
                guards.insert(format!("{prefix}::nsg_deny_public_ingress"), Some(true));
            } else {
                guards.insert(format!("{prefix}::nsg_deny_public_ingress"), None);
            }
        }

        // Key Vault / Storage immutability & anti-ransomware guards
        if node.kind == SecurityNodeKind::KeyVault {
            let active = node.purge_protection_enabled
                && node.resource_lock_can_not_delete
                && !node.public_network_access_enabled;
            guards.insert(
                format!("{prefix}::kv_purge_protection_and_pe"),
                if active { Some(true) } else { Some(false) },
            );
        }
        if node.kind == SecurityNodeKind::StorageAccount {
            let active = node.worm_locked
                && node.resource_lock_can_not_delete
                && !node.public_network_access_enabled
                && !node.local_auth_enabled;
            guards.insert(
                format!("{prefix}::storage_worm_and_private_only"),
                if active { Some(true) } else { Some(false) },
            );
            // PII Exfiltration guard (`PII-EXF-01..06`): SAS expiration & cross-tenant replication lock
            let sas_state = if node.public_network_access_enabled || node.local_auth_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled && node.worm_locked {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::storage_sas_and_cross_tenant_locked"), sas_state);
        }

        // AKS / Compute / Managed Identity guards
        if node.kind == SecurityNodeKind::ContainerCluster {
            let state = if node.public_network_access_enabled || node.local_auth_enabled {
                Some(false)
            } else if node.defender_enabled && node.azure_policy_guardrail_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::aks_rbac_workload_isolation"), state);
        }
        if matches!(
            node.kind,
            SecurityNodeKind::ManagedIdentity | SecurityNodeKind::ComputeWorkload | SecurityNodeKind::RunnerHost
        ) {
            let state = if node.local_auth_enabled || !node.trusted_launch_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::single_scoped_managed_identity"), state);
        }

        // Database (PostgreSQL / Azure SQL), ACR, and Azure OpenAI / AI Foundry resource guards
        if node.kind == SecurityNodeKind::Database {
            let active = !node.public_network_access_enabled
                && !node.local_auth_enabled
                && node.resource_lock_can_not_delete;
            guards.insert(
                format!("{prefix}::database_private_aad_only"),
                if active { Some(true) } else { Some(false) },
            );
            // PII Exfiltration guard (`PII-EXF-09..12`): TDE/CMK, backup isolation & dynamic data masking
            let db_pii_state = if node.public_network_access_enabled || node.local_auth_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled && node.defender_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::db_backup_encryption_and_masking"), db_pii_state);
        }
        if node.kind == SecurityNodeKind::ContainerRegistry {
            let active = !node.public_network_access_enabled
                && !node.local_auth_enabled
                && node.defender_enabled;
            guards.insert(
                format!("{prefix}::acr_signed_private_registry"),
                if active { Some(true) } else { Some(false) },
            );
        }
        if node.kind == SecurityNodeKind::AiEndpoint {
            let active = !node.public_network_access_enabled
                && !node.local_auth_enabled
                && node.defender_enabled;
            guards.insert(
                format!("{prefix}::ai_endpoint_private_managed_auth"),
                if active { Some(true) } else { Some(false) },
            );
            // PII Exfiltration guard (`PII-EXF-36..42`): AI/RAG/MCP egress & PII boundary
            let rag_state = if node.public_network_access_enabled
                || node.local_auth_enabled
                || node.is_internet_exposed
            {
                Some(false)
            } else if node.azure_policy_guardrail_enabled && node.defender_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::api_rag_egress_and_pii_boundary"), rag_state);
        }
        if node.kind == SecurityNodeKind::PublicEndpoint {
            let api_state = if node.public_network_access_enabled && !node.defender_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled && node.defender_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::api_rag_egress_and_pii_boundary"), api_state);
        }
        if node.is_evidence_store || node.daily_log_quota_capped {
            let ampls_state = if node.daily_log_quota_capped || node.public_network_access_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled && node.defender_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::monitor_ampls_private_only"), ampls_state);
        }
        if matches!(
            node.kind,
            SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot
        ) {
            let active = !node.public_network_access_enabled
                && !node.is_internet_exposed
                && !node.local_auth_enabled
                && node.azure_policy_guardrail_enabled
                && node.defender_enabled;
            let exposed = node.public_network_access_enabled
                || node.is_internet_exposed
                || node.local_auth_enabled
                || node.tags.get("disk_state").map(String::as_str) == Some("activesas")
                || node.tags.get("cross_subscription_source").map(String::as_str) == Some("true");
            guards.insert(
                format!("{prefix}::compute_disk_snapshot_locked"),
                if exposed {
                    Some(false)
                } else if active {
                    Some(true)
                } else {
                    None
                },
            );
        }

        // Human principals & CI/CD runner hosts deployed/connected to subscription (`AZHC-RT-17`)
        if node.kind == SecurityNodeKind::HumanPrincipal {
            let state = if node.local_auth_enabled || !node.defender_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::entra_mfa_and_ca_enforced"), state);
        }
        if node.kind == SecurityNodeKind::RunnerHost {
            let state = if !node.trusted_launch_enabled || node.public_network_access_enabled {
                Some(false)
            } else if node.azure_policy_guardrail_enabled && node.defender_enabled {
                Some(true)
            } else {
                None
            };
            guards.insert(format!("{prefix}::runner_trusted_launch_ephemeral"), state);
        }

        // Telemetry & Defender watchdog guard
        if !node.defender_enabled || node.daily_log_quota_capped {
            guards.insert(
                format!("{prefix}::diagnostic_settings_and_defender_active"),
                Some(false),
            );
        } else if node.azure_policy_guardrail_enabled {
            guards.insert(
                format!("{prefix}::diagnostic_settings_and_defender_active"),
                Some(true),
            );
        } else {
            guards.insert(
                format!("{prefix}::diagnostic_settings_and_defender_active"),
                None,
            );
        }

        // RBAC least privilege guard on RoleAssignments / ControlPlane
        if matches!(
            node.kind,
            SecurityNodeKind::RoleAssignment | SecurityNodeKind::SubscriptionControlPlane
        ) {
            guards.insert(
                format!("{prefix}::rbac_least_privilege_abac"),
                if node.azure_policy_guardrail_enabled {
                    None
                } else {
                    Some(false)
                },
            );
        }
    }

    monotonic_fail_closed_guard_override(&mut guards, explicit_guards);

    // Independent read-only probe outcomes have highest authority (provider_observed)
    for ((res_id, probe_kind), confirmed_absent) in verified_probe_map {
        let key = format!("{res_id}::{}", probe_kind.guard_key());
        match confirmed_absent {
            Some(true) => {
                guards.insert(key, Some(false));
            }
            Some(false) => {
                guards.insert(key, Some(true));
            }
            None => {
                guards.entry(key).or_insert(None);
            }
        }
    }

    guards
}

/// Monotonic fail-closed caller override merge (`AZHC-RT-05`):
/// Never lets a caller's `explicit_guards` overwrite a measured vulnerable state (`Some(false)`)
/// with `Some(true)` to hide an active vulnerability. Only independent `provider_observed` probes
/// may flip a guard to active.
pub(crate) fn monotonic_fail_closed_guard_override(
    guards: &mut BTreeMap<String, Option<bool>>,
    explicit_guards: &BTreeMap<String, Option<bool>>,
) {
    for (k, v) in explicit_guards {
        if k.trim().is_empty() || k.len() > 256 || k.chars().any(char::is_control) {
            continue;
        }
        match (guards.get(k).copied().flatten(), *v) {
            (Some(false), Some(true)) | (Some(false), None) => {}
            _ => {
                guards.insert(k.clone(), *v);
            }
        }
    }
}

pub(crate) fn probe_kind_for_guard(guard_predicate: &str, kind: SecurityNodeKind) -> AzureReadOnlyProbeKind {
    if guard_predicate.contains("nsg_deny_public_ingress") {
        AzureReadOnlyProbeKind::EffectiveNsgRules
    } else if guard_predicate.contains("rbac_least_privilege_abac")
        || guard_predicate.contains("entra_mfa_and_ca_enforced")
    {
        AzureReadOnlyProbeKind::ArmCheckAccess
    } else if guard_predicate.contains("aks_rbac_workload_isolation") {
        AzureReadOnlyProbeKind::K8sSubjectAccessReview
    } else if guard_predicate.contains("dns_cname_ownership_verified") {
        AzureReadOnlyProbeKind::DanglingDnsCheck
    } else if guard_predicate.contains("kv_purge_protection_and_pe") {
        AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint
    } else if guard_predicate.contains("storage_worm_and_private_only") {
        AzureReadOnlyProbeKind::StorageImmutabilityAndPublicAccess
    } else if guard_predicate.contains("diagnostic_settings_and_defender_active") {
        AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog
    } else if guard_predicate.contains("single_scoped_managed_identity")
        || guard_predicate.contains("runner_trusted_launch_ephemeral")
    {
        AzureReadOnlyProbeKind::ManagedIdentityImdsScope
    } else if guard_predicate.contains("database_private_aad_only") {
        AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth
    } else if guard_predicate.contains("acr_signed_private_registry") {
        AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess
    } else if guard_predicate.contains("ai_endpoint_private_managed_auth") {
        AzureReadOnlyProbeKind::AiEndpointPrivateAndManagedAuth
    } else if guard_predicate.contains("storage_sas_and_cross_tenant_locked") {
        AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy
    } else if guard_predicate.contains("db_backup_encryption_and_masking") {
        AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking
    } else if guard_predicate.contains("monitor_ampls_private_only") {
        AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil
    } else if guard_predicate.contains("api_rag_egress_and_pii_boundary") {
        AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary
    } else if guard_predicate.contains("compute_disk_snapshot_locked") {
        AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary
    } else if guard_predicate.contains("ca_block_legacy_ropc") {
        AzureReadOnlyProbeKind::ConditionalAccessRopcPolicy
    } else if guard_predicate.contains("ai_diagnostic_logs_enabled") {
        AzureReadOnlyProbeKind::AiDiagnosticSettingsCoverage
    } else if guard_predicate.contains("azure_policy_aoai_kind_deny")
        || guard_predicate.contains("ai_endpoint_disable_local_auth")
        || guard_predicate.contains("ai_endpoint_private_network_only")
    {
        AzureReadOnlyProbeKind::AiPolicyAndLocalAuth
    } else if guard_predicate.contains("mg_rbac_policy_lock") {
        AzureReadOnlyProbeKind::ManagementGroupNestedRbac
    } else if guard_predicate.contains("app_federated_identity_no_secret") {
        AzureReadOnlyProbeKind::EntraAppCredentialAndConsent
    } else {
        match kind {
            SecurityNodeKind::KeyVault => AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint,
            SecurityNodeKind::StorageAccount => {
                AzureReadOnlyProbeKind::StorageImmutabilityAndPublicAccess
            }
            SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot => {
                AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary
            }
            SecurityNodeKind::Database => AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth,
            SecurityNodeKind::ContainerRegistry => {
                AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess
            }
            SecurityNodeKind::AiEndpoint => AzureReadOnlyProbeKind::AiEndpointPrivateAndManagedAuth,
            SecurityNodeKind::ContainerCluster => AzureReadOnlyProbeKind::K8sSubjectAccessReview,
            SecurityNodeKind::ManagedIdentity | SecurityNodeKind::RunnerHost => {
                AzureReadOnlyProbeKind::ManagedIdentityImdsScope
            }
            SecurityNodeKind::RoleAssignment
            | SecurityNodeKind::SubscriptionControlPlane
            | SecurityNodeKind::HumanPrincipal => AzureReadOnlyProbeKind::ArmCheckAccess,
            SecurityNodeKind::PublicEndpoint => AzureReadOnlyProbeKind::DanglingDnsCheck,
            SecurityNodeKind::ConditionalAccessPolicy => {
                AzureReadOnlyProbeKind::ConditionalAccessRopcPolicy
            }
            SecurityNodeKind::ManagementGroup | SecurityNodeKind::PolicyAssignment => {
                AzureReadOnlyProbeKind::ManagementGroupNestedRbac
            }
            SecurityNodeKind::EntraApplication
            | SecurityNodeKind::ServicePrincipal
            | SecurityNodeKind::EphemeralCredential
            | SecurityNodeKind::OAuthConsentGrant => {
                AzureReadOnlyProbeKind::EntraAppCredentialAndConsent
            }
            SecurityNodeKind::AiModelDeployment => AzureReadOnlyProbeKind::AiPolicyAndLocalAuth,
            _ => AzureReadOnlyProbeKind::EffectiveNsgRules,
        }
    }
}

pub(crate) fn action_type_for_guard(guard_predicate: &str) -> &'static str {
    if guard_predicate.contains("nsg_deny_public_ingress")
        || guard_predicate.contains("database_private_aad_only")
        || guard_predicate.contains("acr_signed_private_registry")
        || guard_predicate.contains("ai_endpoint_private_managed_auth")
        || guard_predicate.contains("ai_endpoint_private_network_only")
    {
        "remediate.disable-public-access"
    } else if guard_predicate.contains("azure_policy_aoai_kind_deny") {
        "remediate.azure-policy-managed"
    } else if guard_predicate.contains("ai_endpoint_disable_local_auth") {
        "remediate.enable-rbac"
    } else if guard_predicate.contains("ai_diagnostic_logs_enabled") {
        "remediate.enable-diagnostic-settings"
    } else if guard_predicate.contains("ca_block_legacy_ropc")
        || guard_predicate.contains("app_federated_identity_no_secret")
        || guard_predicate.contains("mg_rbac_policy_lock")
        || guard_predicate.contains("rbac_least_privilege_abac")
        || guard_predicate.contains("single_scoped_managed_identity")
        || guard_predicate.contains("entra_mfa_and_ca_enforced")
    {
        "governance.scope-rbac-assignment"
    } else if guard_predicate.contains("aks_rbac_workload_isolation")
        || guard_predicate.contains("runner_trusted_launch_ephemeral")
    {
        "remediate.harden-aks-workload"
    } else if guard_predicate.contains("kv_purge_protection_and_pe") {
        "remediate.enable-keyvault-purge-protection"
    } else if guard_predicate.contains("storage_worm_and_private_only")
        || guard_predicate.contains("storage_sas_and_cross_tenant_locked")
    {
        "remediate.enable-storage-immutability"
    } else if guard_predicate.contains("db_backup_encryption_and_masking") {
        "remediate.enforce-database-encryption-and-masking"
    } else if guard_predicate.contains("compute_disk_snapshot_locked") {
        "azure.compute.lock_disk_snapshot_private_aad_and_deny_sas"
    } else if guard_predicate.contains("monitor_ampls_private_only")
        || guard_predicate.contains("diagnostic_settings_and_defender_active")
    {
        "remediate.enable-diagnostic-watchdog"
    } else if guard_predicate.contains("api_rag_egress_and_pii_boundary") {
        "remediate.enforce-api-rag-pii-egress-boundary"
    } else {
        "remediate.disable-public-access"
    }
}

type AuthorityObservation = (String, String, String);
type ProbeObservationGroup = BTreeMap<(String, AzureReadOnlyProbeKind), Vec<AuthorityObservation>>;

/// Adjudicates incoming read-only probe outcomes using `anti_hallucination::adjudicate_cross_authority`
/// while enforcing strict `as_of` cutoff, max age, trusted provider allowlist (`AZHC-RT-03`),
/// `sha256:` evidence digest format, and Sybil/echo-chamber deduplication (`AZHC-RT-13`).
#[must_use]
pub fn adjudicate_read_only_probe_outcomes(
    outcomes: &[AzureReadOnlyProbeOutcomeContract],
    as_of_ms: i64,
) -> BTreeMap<(String, AzureReadOnlyProbeKind), Option<bool>> {
    let mut grouped: ProbeObservationGroup = BTreeMap::new();
    let mut seen_authority_digests: BTreeSet<(String, AzureReadOnlyProbeKind, String, String)> =
        BTreeSet::new();

    for out in outcomes {
        let target = out.target_resource_id.trim();
        let src = out.source_authority.trim();
        let digest = out.evidence_digest.trim();
        if target.is_empty()
            || out.observed_at_ms <= 0
            || out.observed_at_ms > as_of_ms
            || as_of_ms.saturating_sub(out.observed_at_ms) > MAX_PROBE_AGE_MS
            || out.freshness_seconds > MAX_PROBE_FRESHNESS_SECONDS
            || !is_valid_sha256_probe_digest(digest)
        {
            continue;
        }
        let src_low = src.to_ascii_lowercase();
        // Hardened (`HR-01` + `AZHC-RT-03`): allowlist trusted independent Azure provider authorities only.
        if src_low.is_empty()
            || src_low.starts_with("self:")
            || src_low.starts_with("advisory:")
            || !is_trusted_azure_probe_authority(&src_low)
        {
            continue;
        }
        // Hardened (`AZHC-RT-13`): deduplicate duplicate submissions from the same authority+digest (anti-Sybil).
        if !seen_authority_digests.insert((
            target.to_string(),
            out.probe_kind,
            src_low.clone(),
            digest.to_ascii_lowercase(),
        )) {
            continue;
        }
        let auth_class = "provider_observed";
        let value_tok = match out.control_confirmed_absent {
            Some(true) => "absent",
            Some(false) => "present",
            None => "inconclusive",
        };
        grouped
            .entry((target.to_string(), out.probe_kind))
            .or_default()
            .push((src.to_string(), auth_class.to_string(), value_tok.to_string()));
    }

    let mut resolved = BTreeMap::new();
    for (key, obs) in grouped {
        let res = adjudicate_cross_authority(&obs);
        if res.withheld {
            resolved.insert(key, None);
        } else {
            match res.resolved_value.as_deref() {
                Some("absent") => {
                    resolved.insert(key, Some(true));
                }
                Some("present") => {
                    resolved.insert(key, Some(false));
                }
                _ => {
                    resolved.insert(key, None);
                }
            }
        }
    }
    resolved
}

