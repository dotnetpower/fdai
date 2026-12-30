// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Persisted Lifecycle Hub data model (serde records) and schema migration.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub use crate::hub_audit::AuditRecord;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaintenanceWindow {
    pub start: String,
    pub duration_minutes: u32,
    pub timezone: String,
    pub allows_downtime: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntityRecord {
    pub entity_id: String,
    pub kind: String,
    pub managed: bool,
    pub ownership_gap: Option<String>,
    pub release_id: Option<String>,
    pub health: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SuppressionRecord {
    pub scope: String,
    pub starts_at: String,
    pub ends_at: String,
    pub origin: String,
    pub failed_plan_id: Option<String>,
    #[serde(default)]
    pub lifted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanEventRecord {
    pub kind: String,
    pub recorded_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CandidateCheckRecord {
    pub release_id: String,
    pub blocks: Vec<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvaluationRecord {
    pub outcome: String,
    pub target_release_id: Option<String>,
    pub plan_id: Option<String>,
    pub checks: Vec<CandidateCheckRecord>,
    pub evaluated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerifiedRollbackReadback {
    pub release_id: String,
    pub image_digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanReportRecord {
    pub plan_id: String,
    pub attempt: u64,
    pub outcome: String,
    pub reason_code: String,
    pub exact_plan_digest: Option<String>,
    pub summary: String,
    pub reported_at: String,
    pub received_at: String,
    #[serde(default)]
    pub authenticated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_readback: Option<VerifiedRollbackReadback>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stencil_rollback_readback: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanRecord {
    pub plan_id: String,
    pub installation_id: String,
    pub sequence: u64,
    pub plan_type: String,
    pub target_release_id: String,
    #[serde(default)]
    pub target_release_digest: String,
    #[serde(default)]
    pub target_images: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_source_registry: Option<String>,
    #[serde(default)]
    pub target_schema_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_edition: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub target_stencil_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlement_carrier_handoff: Option<Value>,
    pub source_state_digest: String,
    pub configuration_digest: String,
    pub hub_key_id: String,
    pub entity_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before: Option<String>,
    pub expires_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature_domain: Option<String>,
    pub exact_plan_digest: String,
    pub signature: String,
    pub events: Vec<PlanEventRecord>,
    pub evaluations: Vec<EvaluationRecord>,
    pub reports: Vec<PlanReportRecord>,
}

impl PlanRecord {
    /// A Plan is open if and only if it has NO `SUPERSEDED` event (append-only event invariant).
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.events.iter().any(|e| e.kind == "SUPERSEDED")
    }

    #[must_use]
    pub fn derived_status(&self) -> &'static str {
        if self.is_open() { "open" } else { "superseded" }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingEnrollmentRecord {
    pub installation_id: String,
    pub installation_key_id: String,
    #[serde(default)]
    pub installation_public_key_b64: Option<String>,
    pub requested_at: String,
    pub request_id: Option<String>,
    pub requested_by: Option<String>,
    pub requested_via: Option<String>,
    pub channel: String,
    pub version_range: String,
    pub region: String,
    pub allowed_regions: Vec<String>,
    pub entities: Vec<EntityRecord>,
    pub reported_at: String,
    pub schema_revision: u64,
    pub configuration_digest: String,
    #[serde(default)]
    pub console_url: Option<String>,
    #[serde(default)]
    pub current_edition: Option<String>,
    #[serde(default)]
    pub database_mode: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallationRecord {
    pub installation_id: String,
    pub enrollment: String,
    pub installation_key_id: String,
    #[serde(default)]
    pub installation_public_key_b64: Option<String>,
    pub channel: String,
    pub version_range: String,
    pub region: String,
    pub allowed_regions: Vec<String>,
    pub windows: Vec<MaintenanceWindow>,
    pub plan_duration_minutes: u32,
    #[serde(default)]
    pub upgrade_policy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_target_release: Option<String>,
    pub product: Option<String>,
    pub settings_digest: String,
    pub configuration_digest: String,
    pub reported_at: String,
    pub schema_revision: u64,
    pub current_release: Option<String>,
    pub health: Option<String>,
    pub entities: Vec<EntityRecord>,
    pub suppressions: Vec<SuppressionRecord>,
    pub last_evaluation: Option<EvaluationRecord>,
    pub plan_sequence: u64,
    #[serde(default)]
    pub console_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desired_edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_target_edition: Option<String>,
    #[serde(default)]
    pub allow_trial_watermark_upgrade: bool,
    #[serde(default)]
    pub override_maintenance_window: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desired_stencil_panels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlement_status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed_workloads: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applied_command_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_block_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LifecycleCommandRecord {
    pub command_id: String,
    pub installation_id: String,
    pub kind: String,
    pub actor: String,
    pub reason: String,
    pub scope: String,
    pub starts_at: String,
    pub expires_at: String,
    pub target_action_type: Option<String>,
    pub target_mode: Option<String>,
    pub target_autonomy: Option<String>,
    pub engage_kill_switch: bool,
    pub bypass_scopes: Vec<String>,
    pub override_count: u64,
    /// SHA-256 of the canonical request body (idempotent `command_id` replay detection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_digest: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DestructiveConfirmationRecord {
    pub installation_id: String,
    pub plan_id: String,
    pub exact_plan_digest: String,
    pub change_kind: String,
    pub title: String,
    pub summary: String,
    pub impact: String,
    pub replace_count: u64,
    pub delete_count: u64,
    pub affected_addresses: Vec<String>,
    pub foundation_ownership_verified: bool,
    pub within_local_envelope: bool,
    pub dry_run_succeeded: bool,
    pub status: String,
    pub created_at: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BundleImportRecord {
    pub bundle_id: String,
    pub extends_bundle_id: Option<String>,
    pub catalog_export_sha256: String,
    pub imported_at: String,
    pub operator: String,
    pub verification: Value,
    pub contents: Value,
    pub recall_sequence_end: u64,
    pub metadata_expiry_days: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AcceptedCatalogRelease {
    pub release_id: String,
    pub digest: String,
    pub source_commit: String,
    pub platform_tag: String,
    pub channels: Vec<String>,
    pub schema_target: Option<u64>,
    pub schema_range: Option<Value>,
    pub images: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_registry: Option<String>,
    pub recall_notices: Vec<Value>,
    #[serde(default)]
    pub recalled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CatalogTrustState {
    pub trusted_key_id: Option<String>,
    pub trusted_public_key_b64: Option<String>,
    pub approved_by: Option<String>,
    pub approved_at: Option<String>,
    pub root_version: u64,
    pub snapshot_version: u64,
    pub timestamp_version: u64,
    pub max_recall_sequence: u64,
    #[serde(default)]
    pub approved_revision: u64,
    #[serde(default)]
    pub approved_sha256: Option<String>,
    #[serde(default)]
    pub approval_reason: Option<String>,
    /// Anti-rollback floors ratcheted only from verified TUF metadata (W2-9).
    #[serde(default)]
    pub tuf_floors: crate::hub_catalog_tuf::TufFloors,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AcceptedCatalogState {
    pub revision: u64,
    pub sha256: String,
    pub expires_at: String,
    pub releases: Vec<AcceptedCatalogRelease>,
    pub channels: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseHubConnectionState {
    pub endpoint: String,
    pub configured_endpoint: Option<String>,
    pub revision: u64,
    pub source: String,
    pub editable: bool,
    pub requires_migration: bool,
}

/// Current persisted-state schema. `0` marks snapshots written before schema versioning.
pub const CURRENT_STATE_SCHEMA_VERSION: u32 = 2;

/// Persisted cross-restart lock for an Azure direct update of one `subscription/resource-group`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureUpdateLockRecord {
    pub job_id: String,
    pub resource_group: String,
    #[serde(default)]
    pub subscription_id: String,
    pub actor: String,
    pub dry_run: bool,
    pub started_at: String,
    pub expires_at_unix: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedLifecycleHubData {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub state_version: u64,
    #[serde(default)]
    pub installations: BTreeMap<String, InstallationRecord>,
    #[serde(default)]
    pub pending_enrollments: BTreeMap<String, PendingEnrollmentRecord>,
    #[serde(default)]
    pub plans: BTreeMap<String, PlanRecord>,
    #[serde(default)]
    pub audit_records: Vec<AuditRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_anchor: Option<crate::hub_audit::AuditChainAnchor>,
    #[serde(default)]
    pub commands: Vec<LifecycleCommandRecord>,
    #[serde(default)]
    pub confirmations: Vec<DestructiveConfirmationRecord>,
    #[serde(default)]
    pub bundle_imports: Vec<BundleImportRecord>,
    pub release_connection: ReleaseHubConnectionState,
    #[serde(default)]
    pub catalog_trust: CatalogTrustState,
    #[serde(default)]
    pub accepted_catalog: Option<AcceptedCatalogState>,
    #[serde(default)]
    pub pending_candidate_export: Option<Value>,
    #[serde(default)]
    pub last_update_check: Option<Value>,
    #[serde(default)]
    pub update_events: Vec<Value>,
    #[serde(default)]
    pub local_channels: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub configuration_keys: BTreeMap<String, Value>,
    #[serde(default)]
    pub configurations: BTreeMap<String, Value>,
    #[serde(default)]
    pub native_ownership: BTreeMap<String, Value>,
    #[serde(default)]
    pub stencil_states: BTreeMap<String, Value>,
    #[serde(default)]
    pub entitlement_handoffs: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub azure_direct_installations: BTreeMap<String, crate::hub_azure_update::AzureDirectInstallationRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub azure_update_locks: BTreeMap<String, AzureUpdateLockRecord>,
    /// Runtime-only audit seal key (derived from the Hub signing key); never serialized.
    #[serde(skip)]
    pub audit_mac_key: Option<crate::hub_audit::AuditMacKey>,
}

impl PersistedLifecycleHubData {
    #[must_use]
    pub fn fresh(default_endpoint: String, source: String) -> Self {
        Self {
            schema_version: CURRENT_STATE_SCHEMA_VERSION,
            state_version: 0,
            installations: BTreeMap::new(),
            pending_enrollments: BTreeMap::new(),
            plans: BTreeMap::new(),
            audit_records: Vec::new(),
            audit_anchor: None,
            commands: Vec::new(),
            confirmations: Vec::new(),
            bundle_imports: Vec::new(),
            release_connection: ReleaseHubConnectionState {
                endpoint: default_endpoint,
                configured_endpoint: None,
                revision: 0,
                source,
                editable: true,
                requires_migration: false,
            },
            catalog_trust: CatalogTrustState::default(),
            accepted_catalog: None,
            pending_candidate_export: None,
            last_update_check: None,
            update_events: Vec::new(),
            local_channels: BTreeMap::new(),
            configuration_keys: BTreeMap::new(),
            configurations: BTreeMap::new(),
            native_ownership: BTreeMap::new(),
            stencil_states: BTreeMap::new(),
            entitlement_handoffs: BTreeMap::new(),
            azure_direct_installations: BTreeMap::new(),
            azure_update_locks: BTreeMap::new(),
            audit_mac_key: None,
        }
    }

    /// Decodes a persisted snapshot and migrates it to [`CURRENT_STATE_SCHEMA_VERSION`].
    /// A snapshot written by a newer binary is rejected so it is never silently overwritten.
    pub fn decode_and_migrate(raw: &[u8]) -> Result<Self, String> {
        let mut data: Self = serde_json::from_slice(raw).map_err(|e| format!("state_decode_failed: {e}"))?;
        data.migrate()?;
        Ok(data)
    }

    pub fn migrate(&mut self) -> Result<(), String> {
        if self.schema_version > CURRENT_STATE_SCHEMA_VERSION {
            return Err(format!(
                "state_schema_newer_than_binary: {} > {CURRENT_STATE_SCHEMA_VERSION}",
                self.schema_version
            ));
        }
        if self.schema_version < 2 {
            let legacy = std::mem::take(&mut self.azure_direct_installations);
            for (_, rec) in legacy {
                let key = crate::hub_azure_update::direct_installation_key(&rec.subscription_id, &rec.resource_group);
                self.azure_direct_installations.insert(key, rec);
            }
            for inst in self.installations.values_mut() {
                for s in &mut inst.suppressions {
                    normalize_rfc3339_utc_in_place(&mut s.starts_at);
                    normalize_rfc3339_utc_in_place(&mut s.ends_at);
                }
            }
            for c in &mut self.commands {
                normalize_rfc3339_utc_in_place(&mut c.starts_at);
                normalize_rfc3339_utc_in_place(&mut c.expires_at);
            }
        }
        self.schema_version = CURRENT_STATE_SCHEMA_VERSION;
        Ok(())
    }
}

/// Rewrites a parseable RFC3339 timestamp (any offset) as canonical UTC `...Z`.
pub fn normalize_rfc3339_utc_in_place(ts: &mut String) {
    if let Some(u) = crate::hub_state::parse_rfc3339_to_unix(ts) {
        *ts = crate::hub_state::format_unix_rfc3339(u);
    }
}

/// Normalizes an RFC3339 timestamp to UTC, returning `None` when it does not parse.
#[must_use]
pub fn normalize_rfc3339_utc(ts: &str) -> Option<String> {
    crate::hub_state::parse_rfc3339_to_unix(ts.trim()).map(crate::hub_state::format_unix_rfc3339)
}

/// `true` when the suppression is not lifted and `starts_at <= now < ends_at` (unix comparison).
#[must_use]
pub fn suppression_is_active(s: &SuppressionRecord, now_u: u64) -> bool {
    if s.lifted {
        return false;
    }
    let start = crate::hub_state::parse_rfc3339_to_unix(&s.starts_at).unwrap_or(0);
    let Some(end) = crate::hub_state::parse_rfc3339_to_unix(&s.ends_at) else {
        return false;
    };
    start <= now_u && now_u < end
}

/// `(active, expired)` for a lifecycle command using unix comparison and honouring `starts_at`.
#[must_use]
pub fn command_window_state(c: &LifecycleCommandRecord, now_u: u64) -> (bool, bool) {
    let start = crate::hub_state::parse_rfc3339_to_unix(&c.starts_at).unwrap_or(0);
    let expired = crate::hub_state::parse_rfc3339_to_unix(&c.expires_at).is_none_or(|e| e <= now_u);
    (!expired && start <= now_u, expired)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveEntraSession {
    pub principal: String,
    pub display_name: String,
    pub tenant_id: String,
    pub auth_method: String,
    pub signed_in_at: String,
}

/// `true` when an Agent state report changed anything beyond the heartbeat timestamp, so
/// heartbeats with no material change do not grow the audit trail.
#[must_use]
pub fn installation_report_changed(before: &InstallationRecord, after: &InstallationRecord) -> bool {
    let strip = |r: &InstallationRecord| {
        let mut v = serde_json::to_value(r).unwrap_or(Value::Null);
        if let Some(obj) = v.as_object_mut() {
            obj.remove("reported_at");
            obj.remove("last_evaluation");
        }
        v
    };
    strip(before) != strip(after)
}
