// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust AKS Private Cluster Outbound Connector Gateway & Control-Plane routes.
//!
//! Zero `unsafe`, zero panics. Hardened against header spoofing, unauthenticated exposure,
//! revocation resurrection, lease bypass, and memory-exhaustion DoS:
//! - HMAC-SHA256 constant-time edge attestation (`x-fdai-edge-attestation`) required for
//!   observer identity headers (`x-fdai-workload-principal` / `x-fdai-client-cert-sha256`),
//!   covering the method, path, and body of the request. Each observer signs with its own key.
//! - Enrollments and stream positions live in PostgreSQL, so they survive a restart and every
//!   replica sees them. Only a process without a database keeps them in memory.
//! - Constant-time operator control authentication required on preflight/render/audit/status routes.
//! - Strict HTTP body limit (`2 MiB`) and bounded in-memory ledger caps (`MAX_ENROLLMENTS`,
//!   ring-capped `MAX_COVERAGE_GAPS_PER_CLUSTER`).
//! - None of these routes ever claim `execution_authority=true` or mutate managed clusters.
#![deny(clippy::all)]

mod enrollments;
mod store;
pub(crate) use store::SNAPSHOT_PREFIX;
#[cfg(test)]
mod store_pg_tests;

pub use enrollments::{issue_observer_key, observer_key_version};

use fdai_contracts::aks_outbound_connector::{
    AuthProfile, AzureIamBindingObservation, CapacityPreflightRequest, ConfiguredDeploymentPlan,
    ConnectorEnrollment, EventAckReceipt, InventorySnapshotSubmission, LifecycleCoverageSegment,
    LifecycleEventBatch, LifecycleEventCursor, ObserverInstallationSpec,
    RuntimeClusterTopologyInput, RuntimeDeploymentSelection, SnapshotAckReceipt, MAX_PLANS_STORED, OBSERVER_SIGNED_PATHS,
};
use fdai_domain_core::aks_outbound_connector::{
    admit_event_batch, admit_inventory_snapshot, audit_azure_iam_posture,
    configure_runtime_deployment, evaluate_node_capacity, recommend_runtime_deployment_options,
    render_observer_bundle, verify_configured_deployment_plan,
};
use fdai_http_runtime::axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::pg_adapter::PgConnectionConfig;
use fdai_http_runtime::ring::hmac;
use fdai_http_runtime::serde_json::{json, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Semaphore;

pub const HEADER_WORKLOAD_PRINCIPAL: &str = "x-fdai-workload-principal";
pub const HEADER_CLIENT_CERT_SHA256: &str = "x-fdai-client-cert-sha256";
pub const HEADER_EDGE_ATTESTATION: &str = "x-fdai-edge-attestation";
pub const HEADER_EDGE_TIMESTAMP: &str = "x-fdai-edge-timestamp";
pub const HEADER_EDGE_KEY_VERSION: &str = "x-fdai-edge-key-version";
pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";
pub const EDGE_ATTESTATION_MAX_SKEW_SECONDS: u64 = 60;
pub const DEFAULT_LEASE_DURATION_SECONDS: i64 = 60;
pub const MAX_CONNECTOR_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ENROLLMENTS: usize = 1_024;
pub const MAX_TRACKED_CLUSTERS: usize = 1_024;
pub const MAX_COVERAGE_GAPS_PER_CLUSTER: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EnrollmentChange {
    Enrolled,
    Revoked,
}

impl EnrollmentChange {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Enrolled => "enrolled",
            Self::Revoked => "revoked",
        }
    }
}

/// An enrollment with the last person who changed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct EnrollmentRecord {
    enrollment: ConnectorEnrollment,
    change: EnrollmentChange,
    changed_by: String,
    changed_at_epoch_s: i64,
    reason: String,
}

/// The last complete snapshot that was accepted from a cluster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SnapshotPosition {
    generation: u64,
    digest: String,
    observed_at_epoch_s: i64,
    resources: usize,
}

#[derive(Default)]
struct GatewayLedger {
    enrollments: BTreeMap<String, EnrollmentRecord>,
    cursors: BTreeMap<String, LifecycleEventCursor>,
    coverage_gaps: BTreeMap<String, VecDeque<LifecycleCoverageSegment>>,
    accepted_observations: BTreeMap<String, usize>,
    snapshots: BTreeMap<String, SnapshotPosition>,
    configured_plans: BTreeMap<String, ConfiguredDeploymentPlan>,
    threat_rule_hits: BTreeMap<String, VecDeque<String>>,
}

/// Shared, thread-safe Pure-Rust state for the AKS Outbound Connector Gateway.
///
/// Fails closed whenever edge attestation or operator control secrets are not configured.
#[derive(Clone, Default)]
pub struct ConnectorGatewayState {
    ledger: Arc<RwLock<GatewayLedger>>,
    /// The master key. An observer never holds it; `issue_observer_key` derives a key for each one.
    edge_attestation_key: Arc<Option<Vec<u8>>>,
    operator_control_token: Arc<Option<String>>,
    /// Where enrollments and stream positions are kept. `None` keeps them in this process.
    database: Option<Arc<PgConnectionConfig>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticatedConnectorPrincipal {
    pub principal_ref: String,
    pub transport_auth: AuthProfile,
    /// The version of the observer key that signed the request.
    pub key_version: u32,
}

fn current_unix_epoch_s() -> i64 {
    fdai_contracts::digest::now_unix_secs_i64()
}

#[must_use]
pub fn is_valid_cluster_ref(cluster_ref: &str) -> bool {
    let bytes = cluster_ref.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 256
        && !cluster_ref.contains("..")
        && bytes.iter().all(|b| {
            b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b':' | b'/')
        })
}

fn is_valid_sha256_fingerprint(value: &str) -> bool {
    let Some(hex) = value.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_valid_entra_principal(value: &str) -> bool {
    let is_id = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    value.len() <= 256
        && value
            .strip_prefix("entra:")
            .and_then(|ids| ids.split_once(':'))
            .is_some_and(|(tenant, client)| is_id(tenant) && is_id(client))
}

/// Reject compressed request bodies (`Content-Encoding` != `identity`) to prevent zip-bomb DoS.
pub fn reject_compressed_content_encoding(
    headers: &HeaderMap,
) -> Result<(), (StatusCode, &'static str)> {
    if let Some(val) = headers.get("content-encoding") {
        let enc = val.to_str().unwrap_or("").trim();
        if !enc.is_empty() && !enc.eq_ignore_ascii_case("identity") {
            return Err((
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "uncompressed JSON (Content-Encoding: identity) required",
            ));
        }
    }
    Ok(())
}

/// Compute lowercase hex HMAC-SHA256 edge attestation tag binding
/// `(timestamp_epoch_s, method, path, principal_ref, sha256(body))`.
///
/// The body digest keeps a captured tag from carrying a different body inside the replay window.
/// `v2` separates it from the older tag, which did not cover the body and is no longer accepted.
#[must_use]
pub fn compute_edge_attestation_hex(
    key: &[u8],
    timestamp_epoch_s: i64,
    method: &str,
    path: &str,
    principal_ref: &str,
    body: &[u8],
) -> String {
    let body_digest = fdai_contracts::aks_outbound_connector::sha256_hex(body);
    let payload = format!("v2:{timestamp_epoch_s}:{method}:{path}:{body_digest}:{principal_ref}");
    hmac_hex(key, &payload)
}

/// Lowercase hex HMAC-SHA256 of `payload`.
fn hmac_hex(key: &[u8], payload: &str) -> String {
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), payload.as_bytes());
    let mut out = String::with_capacity(64);
    for b in tag.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Extract authenticated connector principal and verify the timestamped HMAC-SHA256 edge attestation
/// over the method, path, and exact request body.
pub fn extract_authenticated_principal(
    headers: &HeaderMap,
    edge_key: Option<&[u8]>,
    method: &str,
    path: &str,
    body: &[u8],
    now_epoch_s: i64,
) -> Result<AuthenticatedConnectorPrincipal, (StatusCode, &'static str)> {
    let Some(key) = edge_key.filter(|k| k.len() >= 16) else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "connector gateway edge attestation key not configured (fail-closed)",
        ));
    };

    let ts_raw = headers
        .get(HEADER_EDGE_TIMESTAMP)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("");
    let Ok(timestamp_epoch_s) = ts_raw.parse::<i64>() else {
        return Err((
            StatusCode::UNAUTHORIZED,
            "missing or invalid x-fdai-edge-timestamp header",
        ));
    };
    if now_epoch_s.abs_diff(timestamp_epoch_s) > EDGE_ATTESTATION_MAX_SKEW_SECONDS {
        return Err((
            StatusCode::UNAUTHORIZED,
            "edge attestation timestamp outside +-60s replay window",
        ));
    }

    let wi_hdr = headers
        .get(HEADER_WORKLOAD_PRINCIPAL)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mtls_hdr = headers
        .get(HEADER_CLIENT_CERT_SHA256)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let key_version = headers
        .get(HEADER_EDGE_KEY_VERSION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|version| *version > 0)
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "missing or invalid x-fdai-edge-key-version header",
        ))?;

    let principal = match (wi_hdr, mtls_hdr) {
        (Some(_), Some(_)) => {
            return Err((
                StatusCode::BAD_REQUEST,
                "conflicting authentication headers: provide either workload identity or client cert fingerprint",
            ));
        }
        (Some(p), None) => {
            if !is_valid_entra_principal(p) {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid Entra Workload Identity principal format",
                ));
            }
            AuthenticatedConnectorPrincipal {
                principal_ref: String::from(p),
                transport_auth: AuthProfile::EntraWorkloadIdentity,
                key_version,
            }
        }
        (None, Some(fp)) => {
            if !is_valid_sha256_fingerprint(fp) {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid mTLS client certificate SHA-256 fingerprint",
                ));
            }
            AuthenticatedConnectorPrincipal {
                principal_ref: String::from(fp),
                transport_auth: AuthProfile::AutoRotatedMtls,
                key_version,
            }
        }
        (None, None) => {
            return Err((
                StatusCode::UNAUTHORIZED,
                "verified Entra Workload Identity or mTLS client certificate required",
            ));
        }
    };

    let provided_tag = headers
        .get(HEADER_EDGE_ATTESTATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("");
    let observer_key = issue_observer_key(key, &principal.principal_ref, key_version);
    let expected_tag = compute_edge_attestation_hex(
        observer_key.as_bytes(),
        timestamp_epoch_s,
        method,
        path,
        &principal.principal_ref,
        body,
    );
    if !constant_time_eq_str(provided_tag, &expected_tag) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "missing or invalid HMAC edge attestation signature (observer and Core must run the same release)",
        ));
    }

    Ok(principal)
}

type ErrorReply = (StatusCode, Json<Value>);

fn error_reply(code: StatusCode, msg: &str) -> ErrorReply {
    (code, Json(json!({ "error": msg, "execution_authority": false })))
}

/// Authenticates an observer request on its raw bytes, and only then decodes the body.
fn authenticated_body<T: serde::de::DeserializeOwned>(
    state: &ConnectorGatewayState,
    headers: &HeaderMap,
    path: &str,
    body: &[u8],
    now_epoch_s: i64,
) -> Result<(AuthenticatedConnectorPrincipal, T), ErrorReply> {
    reject_compressed_content_encoding(headers).map_err(|(code, msg)| error_reply(code, msg))?;
    let principal = extract_authenticated_principal(
        headers,
        state.edge_attestation_key.as_deref(),
        "POST",
        path,
        body,
        now_epoch_s,
    )
    .map_err(|(code, msg)| error_reply(code, msg))?;
    let payload = fdai_http_runtime::serde_json::from_slice(body)
        .map_err(|_| error_reply(StatusCode::BAD_REQUEST, "request body is not valid JSON for this route"))?;
    Ok((principal, payload))
}

/// Fail-closed constant-time operator authentication gate for control-plane & status routes.
pub fn verify_operator_control_auth(
    headers: &HeaderMap,
    expected_token: Option<&str>,
) -> Result<(), (StatusCode, &'static str)> {
    let Some(expected) = expected_token.filter(|t| t.len() >= 16) else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "connector operator control authentication not configured (fail-closed)",
        ));
    };
    let candidate = headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .or_else(|| {
            headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .map(str::trim)
        })
        .unwrap_or("");
    if !constant_time_eq_str(candidate, expected) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "valid operator control token required",
        ));
    }
    Ok(())
}

fn auth_profile_matches_transport(enrollment_auth: AuthProfile, transport_auth: AuthProfile) -> bool {
    matches!(
        (enrollment_auth, transport_auth),
        (AuthProfile::EntraWorkloadIdentity, AuthProfile::EntraWorkloadIdentity)
            | (AuthProfile::AutoRotatedMtls, AuthProfile::AutoRotatedMtls)
            | (AuthProfile::StaticSecretMtls, AuthProfile::AutoRotatedMtls)
    )
}

impl GatewayLedger {
    /// The enrollment that this request was signed for. A key from before the last enrollment fails.
    fn enrollment_of(
        &self,
        principal: &AuthenticatedConnectorPrincipal,
    ) -> Result<&ConnectorEnrollment, (StatusCode, &'static str)> {
        let enrollment = self
            .enrollments
            .get(&principal.principal_ref)
            .map(|record| &record.enrollment)
            .ok_or((StatusCode::FORBIDDEN, "connector enrollment unavailable"))?;
        if enrollment.key_version != principal.key_version {
            return Err((
                StatusCode::FORBIDDEN,
                "observer key was replaced by a later enrollment",
            ));
        }
        if !auth_profile_matches_transport(enrollment.auth_profile, principal.transport_auth) {
            return Err((
                StatusCode::FORBIDDEN,
                "transport authentication profile does not match enrollment",
            ));
        }
        Ok(enrollment)
    }
}

impl ConnectorGatewayState {
    /// Fail-closed default state with no credentials configured.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Load attestation and operator control secrets from environment variables (fail-closed if unset).
    #[must_use]
    pub fn from_env() -> Self {
        let edge_key = std::env::var("FDAI_CONNECTOR_EDGE_HMAC_KEY")
            .ok()
            .filter(|v| v.len() >= 16)
            .map(String::into_bytes);
        // The installer sets only the control token that the Console already uses.
        let op_token = ["FDAI_CONNECTOR_OPERATOR_TOKEN", "FDAI_OPERATOR_CONTROL_TOKEN"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .map(|v| v.trim().to_string())
            .find(|v| v.len() >= 16);
        Self {
            ledger: Arc::new(RwLock::new(GatewayLedger::default())),
            edge_attestation_key: Arc::new(edge_key),
            operator_control_token: Arc::new(op_token),
            database: store::database_from_env(),
        }
    }

    /// Construct an authenticated gateway state with explicit edge attestation key and operator token.
    pub fn with_secrets(
        edge_attestation_key: Vec<u8>,
        operator_control_token: String,
    ) -> Result<Self, &'static str> {
        if edge_attestation_key.len() < 16 || operator_control_token.len() < 16 {
            return Err("gateway secrets must be at least 16 bytes");
        }
        Ok(Self {
            ledger: Arc::new(RwLock::new(GatewayLedger::default())),
            edge_attestation_key: Arc::new(Some(edge_attestation_key)),
            operator_control_token: Arc::new(Some(operator_control_token)),
            database: None,
        })
    }

    pub fn acquire_cursor(
        &self,
        principal: &AuthenticatedConnectorPrincipal,
        cluster_ref: &str,
        now_epoch_s: i64,
    ) -> Result<LifecycleEventCursor, (StatusCode, &'static str)> {
        if !is_valid_cluster_ref(cluster_ref) {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref"));
        }
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let enrollment = guard.enrollment_of(principal)?.clone();
        enrollment
            .admit(
                &principal.principal_ref,
                cluster_ref,
                "lifecycle.events",
                now_epoch_s,
            )
            .map_err(|msg| (StatusCode::FORBIDDEN, msg))?;

        if !guard.cursors.contains_key(cluster_ref) && guard.cursors.len() >= MAX_TRACKED_CLUSTERS {
            return Err((
                StatusCode::INSUFFICIENT_STORAGE,
                "tracked cluster cursor limit reached",
            ));
        }
        let cursor = guard
            .cursors
            .entry(String::from(cluster_ref))
            .or_insert_with(|| LifecycleEventCursor {
                cluster_ref: String::from(cluster_ref),
                sequence: 0,
                resume_token: None,
                lease_holder: None,
                lease_until_epoch_s: 0,
                coverage_started_at_epoch_s: 0,
                coverage_through_at_epoch_s: 0,
                last_batch_digest: None,
            });

        if let Some(ref holder) = cursor.lease_holder {
            if holder != &principal.principal_ref && cursor.lease_until_epoch_s > now_epoch_s {
                return Err((
                    StatusCode::CONFLICT,
                    "another active observer holds the event cursor lease",
                ));
            }
        }
        cursor.lease_holder = Some(principal.principal_ref.clone());
        cursor.lease_until_epoch_s = now_epoch_s.saturating_add(DEFAULT_LEASE_DURATION_SECONDS);
        Ok(cursor.clone())
    }

    pub fn submit_event_batch(
        &self,
        principal: &AuthenticatedConnectorPrincipal,
        batch: &LifecycleEventBatch,
        now_epoch_s: i64,
    ) -> Result<EventAckReceipt, (StatusCode, &'static str)> {
        if !is_valid_cluster_ref(&batch.cluster_ref) {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref"));
        }
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let enrollment = guard.enrollment_of(principal)?.clone();

        let current_cursor = guard
            .cursors
            .get(&batch.cluster_ref)
            .cloned()
            .unwrap_or_else(|| LifecycleEventCursor {
                cluster_ref: batch.cluster_ref.clone(),
                sequence: 0,
                resume_token: None,
                lease_holder: None,
                lease_until_epoch_s: 0,
                coverage_started_at_epoch_s: 0,
                coverage_through_at_epoch_s: 0,
                last_batch_digest: None,
            });

        let (next_cursor, receipt) = admit_event_batch(
            &enrollment,
            &principal.principal_ref,
            &current_cursor,
            batch,
            now_epoch_s,
        )
        .map_err(|msg| {
            let code = if msg.contains("revoked")
                || msg.contains("expired")
                || msg.contains("mismatch")
                || msg.contains("capability")
                || msg.contains("allowlist")
            {
                StatusCode::FORBIDDEN
            } else if msg.contains("expected_sequence")
                || msg.contains("replay")
                || msg.contains("lease")
            {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            (code, msg)
        })?;

        if !receipt.idempotent_duplicate {
            guard
                .cursors
                .insert(batch.cluster_ref.clone(), next_cursor);
            let total = guard
                .accepted_observations
                .entry(batch.cluster_ref.clone())
                .or_insert(0);
            *total = total.saturating_add(receipt.accepted_observations);
            for obs in &batch.observations {
                let raw_obs = fdai_http_runtime::serde_json::to_string(obs).unwrap_or_default();
                let hits = fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                    fdai_domain_core::subscription_security_shield::ThreatSurface::KubernetesSupplyChain,
                    &raw_obs,
                );
                if !hits.is_empty() {
                    let ring = guard
                        .threat_rule_hits
                        .entry(batch.cluster_ref.clone())
                        .or_default();
                    for m in hits.iter().take(2) {
                        if ring.len() >= 64 {
                            ring.pop_front();
                        }
                        ring.push_back(String::from(m.rule.id));
                    }
                }
            }
            if let Some(ref gap) = batch.incomplete_coverage_segment {
                let ring = guard
                    .coverage_gaps
                    .entry(batch.cluster_ref.clone())
                    .or_default();
                if ring.len() >= MAX_COVERAGE_GAPS_PER_CLUSTER {
                    ring.pop_front();
                }
                ring.push_back(gap.clone());
            }
        }
        Ok(receipt)
    }

    pub fn store_configured_plan(
        &self,
        plan: ConfiguredDeploymentPlan,
    ) -> Result<(), (StatusCode, &'static str)> {
        if !is_valid_cluster_ref(&plan.cluster_ref) {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref"));
        }
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        if !guard.configured_plans.contains_key(&plan.cluster_ref)
            && guard.configured_plans.len() >= MAX_PLANS_STORED
        {
            return Err((
                StatusCode::INSUFFICIENT_STORAGE,
                "configured deployment plan capacity limit reached",
            ));
        }
        guard.configured_plans.insert(plan.cluster_ref.clone(), plan);
        Ok(())
    }

    #[must_use]
    pub fn get_configured_plan(&self, cluster_ref: &str) -> Option<ConfiguredDeploymentPlan> {
        self.ledger
            .read()
            .ok()
            .and_then(|g| g.configured_plans.get(cluster_ref).cloned())
    }

    pub fn submit_inventory_snapshot(
        &self,
        principal: &AuthenticatedConnectorPrincipal,
        submission: &InventorySnapshotSubmission,
        now_epoch_s: i64,
    ) -> Result<SnapshotAckReceipt, (StatusCode, &'static str)> {
        if !is_valid_cluster_ref(&submission.cluster_ref) {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref"));
        }
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let enrollment = guard.enrollment_of(principal)?.clone();
        let (last_gen, last_digest) = guard
            .snapshots
            .get(&submission.cluster_ref)
            .map_or((0_u64, None), |last| (last.generation, Some(last.digest.as_str())));

        let (new_gen, new_digest, receipt) = admit_inventory_snapshot(
            &enrollment,
            &principal.principal_ref,
            last_gen,
            last_digest,
            submission,
            now_epoch_s,
        )
        .map_err(|msg| {
            let code = if msg.contains("revoked")
                || msg.contains("expired")
                || msg.contains("mismatch")
                || msg.contains("capability")
                || msg.contains("allowlist")
            {
                StatusCode::FORBIDDEN
            } else if msg.contains("replay") || msg.contains("stale") {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            (code, msg)
        })?;

        if !receipt.idempotent_duplicate {
            if !guard.snapshots.contains_key(&submission.cluster_ref)
                && guard.snapshots.len() >= MAX_TRACKED_CLUSTERS
            {
                return Err((
                    StatusCode::INSUFFICIENT_STORAGE,
                    "tracked cluster snapshot limit reached",
                ));
            }
            guard.snapshots.insert(
                submission.cluster_ref.clone(),
                SnapshotPosition {
                    generation: new_gen,
                    digest: new_digest,
                    observed_at_epoch_s: submission.observed_at_epoch_s,
                    resources: submission.resources.len(),
                },
            );
        }
        Ok(receipt)
    }

    /// Non-persisting authenticated gateway preflight probe verifying enrollment & scope only.
    pub fn probe_enrollment(
        &self,
        principal: &AuthenticatedConnectorPrincipal,
        cluster_ref: &str,
        nonce: &str,
        now_epoch_s: i64,
    ) -> Result<Value, (StatusCode, &'static str)> {
        if !is_valid_cluster_ref(cluster_ref) || nonce.trim().is_empty() || nonce.len() > 128 {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref or probe nonce"));
        }
        let guard = self
            .ledger
            .read()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let enrollment = guard.enrollment_of(principal)?;
        let cap = enrollment
            .capabilities
            .first()
            .map(String::as_str)
            .unwrap_or("inventory.snapshot");
        enrollment
            .admit(&principal.principal_ref, cluster_ref, cap, now_epoch_s)
            .map_err(|msg| (StatusCode::FORBIDDEN, msg))?;
        Ok(json!({
            "probe_verified": true,
            "cluster_ref": cluster_ref,
            "nonce": nonce,
            "auth_profile": enrollment.auth_profile.as_str(),
            "capabilities": enrollment.capabilities,
            "server_time_epoch_s": now_epoch_s,
            "persisted": false,
            "execution_authority": false
        }))
    }

    #[must_use]
    pub fn cluster_status(&self, cluster_ref: &str) -> Value {
        let Ok(guard) = self.ledger.read() else {
            return json!({
                "status": "unavailable",
                "cluster_ref": cluster_ref,
                "execution_authority": false
            });
        };
        let cursor = guard.cursors.get(cluster_ref);
        let accepted = guard.accepted_observations.get(cluster_ref).copied().unwrap_or(0);
        let gap_count = guard.coverage_gaps.get(cluster_ref).map_or(0, VecDeque::len);
        let snap = guard.snapshots.get(cluster_ref);
        let threat_hits: Vec<String> = guard
            .threat_rule_hits
            .get(cluster_ref)
            .map(|r| r.iter().cloned().collect())
            .unwrap_or_default();
        json!({
            "status": if cursor.is_some() || snap.is_some() { "observing" } else { "unobserved" },
            "cluster_ref": cluster_ref,
            "sequence": cursor.map_or(0, |c| c.sequence),
            "resume_token": cursor.and_then(|c| c.resume_token.clone()),
            "accepted_observations": accepted,
            "coverage_gap_count": gap_count,
            "threat_signature_hits": threat_hits.len(),
            "recent_threat_rule_ids": threat_hits,
            "snapshot_generation": snap.map_or(0, |last| last.generation),
            "snapshot_digest": snap.map(|last| last.digest.clone()),
            "snapshot_observed_at_epoch_s": snap.map(|last| last.observed_at_epoch_s),
            "snapshot_resources": snap.map(|last| last.resources),
            "execution_authority": false
        })
    }
}

async fn handle_capacity_preflight(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(req): Json<CapacityPreflightRequest>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    match evaluate_node_capacity(&req) {
        Ok(verdict) => (StatusCode::OK, Json(json!(verdict))),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_render_observer(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(spec): Json<ObserverInstallationSpec>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    match render_observer_bundle(&spec) {
        Ok(bundle) => (StatusCode::OK, Json(json!(bundle))),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_audit_iam(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(bindings): Json<Vec<AzureIamBindingObservation>>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    let report = audit_azure_iam_posture(&bindings);
    (StatusCode::OK, Json(json!(report)))
}

async fn handle_acquire_cursor(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let now = current_unix_epoch_s();
    let (principal, payload) = match authenticated_body::<Value>(
        &state,
        &headers,
        "/v1/connector/events/cursor",
        &body,
        now,
    ) {
        Ok(request) => request,
        Err(reply) => return reply,
    };
    let Some(cluster_ref) = payload.get("cluster_ref").and_then(Value::as_str) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "cluster_ref is required", "execution_authority": false })),
        );
    };
    let outcome = state
        .on_cluster(&principal.principal_ref, cluster_ref, None, |stored| {
            stored.acquire_cursor(&principal, cluster_ref, now)
        })
        .await;
    match outcome {
        Ok(cursor) => (StatusCode::OK, Json(json!(cursor))),
        Err((code, msg)) => (
            code,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_submit_events(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let now = current_unix_epoch_s();
    let (principal, batch) = match authenticated_body::<LifecycleEventBatch>(
        &state,
        &headers,
        "/v1/connector/events",
        &body,
        now,
    ) {
        Ok(request) => request,
        Err(reply) => return reply,
    };
    let outcome = state
        .on_cluster(&principal.principal_ref, &batch.cluster_ref, None, |stored| {
            stored.submit_event_batch(&principal, &batch, now)
        })
        .await;
    match outcome {
        Ok(receipt) => {
            if !receipt.idempotent_duplicate && !batch.observations.is_empty() {
                if let Ok(dsn) = std::env::var("FDAI_DATABASE_URL").or_else(|_| std::env::var("FDAI_STATE_STORE_DSN")) {
                    let obs_iso = fdai_http_runtime::format_utc_rfc3339_now();
                    let recs: Vec<crate::aks_persistence::K8sLifecycleObservationRecord> = batch
                        .observations
                        .iter()
                        .take(64)
                        .map(|o| crate::aks_persistence::K8sLifecycleObservationRecord {
                            observation_id: o.observation_id.clone(),
                            cluster_ref: batch.cluster_ref.clone(),
                            namespace: o.namespace.clone(),
                            workload_ref: format!("k8s://{}/{}/{}", batch.cluster_ref, o.namespace, o.object_uid),
                            node_ref: o.owner_uid.clone().unwrap_or_else(|| o.object_kind.clone()),
                            event_kind: o.lifecycle_kind.clone(),
                            observed_at_iso: obs_iso.clone(),
                            payload_json: json!({"reason": o.reason, "action": o.action, "event_type": o.event_type}).to_string(),
                        })
                        .collect();
                    tokio::spawn(async move {
                        let _ = crate::aks_persistence::persist_k8s_lifecycle_batch(&dsn, &recs).await;
                    });
                }
            }
            let status = if receipt.idempotent_duplicate {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            };
            (status, Json(json!(receipt)))
        }
        Err((code, msg)) => (
            code,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_submit_snapshot(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let now = current_unix_epoch_s();
    let (principal, submission) = match authenticated_body::<InventorySnapshotSubmission>(
        &state,
        &headers,
        "/v1/connector/snapshots",
        &body,
        now,
    ) {
        Ok(request) => request,
        Err(reply) => return reply,
    };
    let outcome = state
        .on_cluster(&principal.principal_ref, &submission.cluster_ref, Some(&submission), |stored| {
            stored.submit_inventory_snapshot(&principal, &submission, now)
        })
        .await;
    match outcome {
        Ok(receipt) => {
            let status = if receipt.idempotent_duplicate {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            };
            (status, Json(json!(receipt)))
        }
        Err((code, msg)) => (
            code,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_gateway_probe(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let now = current_unix_epoch_s();
    let (principal, payload) = match authenticated_body::<Value>(
        &state,
        &headers,
        "/v1/connector/probe",
        &body,
        now,
    ) {
        Ok(request) => request,
        Err(reply) => return reply,
    };
    let Some(cluster_ref) = payload.get("cluster_ref").and_then(Value::as_str) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "cluster_ref is required", "execution_authority": false })),
        );
    };
    let nonce = payload
        .get("nonce")
        .and_then(Value::as_str)
        .unwrap_or("preflight");
    let outcome = state
        .on_cluster(&principal.principal_ref, cluster_ref, None, |stored| {
            stored.probe_enrollment(&principal, cluster_ref, nonce, now)
        })
        .await;
    match outcome {
        Ok(body) => (StatusCode::OK, Json(body)),
        Err((code, msg)) => (
            code,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_cluster_status(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Path(cluster_ref): Path<String>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    if !is_valid_cluster_ref(&cluster_ref) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid cluster_ref", "execution_authority": false })),
        );
    }
    match state
        .on_cluster("", &cluster_ref, None, |stored| Ok(stored.cluster_status(&cluster_ref)))
        .await
    {
        Ok(status) => (StatusCode::OK, Json(status)),
        Err((code, msg)) => error_reply(code, msg),
    }
}

async fn handle_runtime_recommend(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(input): Json<RuntimeClusterTopologyInput>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    match recommend_runtime_deployment_options(&input) {
        Ok(rec) => (StatusCode::OK, Json(json!(rec))),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_runtime_configure(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    let Some(topo_val) = payload.get("topology") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "topology field is required", "execution_authority": false })),
        );
    };
    let Some(sel_val) = payload.get("selection") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "selection field is required", "execution_authority": false })),
        );
    };
    let Ok(topology) = fdai_http_runtime::serde_json::from_value::<RuntimeClusterTopologyInput>(
        topo_val.clone(),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid topology payload", "execution_authority": false })),
        );
    };
    let Ok(selection) = fdai_http_runtime::serde_json::from_value::<RuntimeDeploymentSelection>(
        sel_val.clone(),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid selection payload", "execution_authority": false })),
        );
    };
    match configure_runtime_deployment(&topology, &selection) {
        Ok(plan) => {
            if let Err((code, msg)) = state.store_configured_plan(plan.clone()) {
                return (code, Json(json!({ "error": msg, "execution_authority": false })));
            }
            (StatusCode::CREATED, Json(json!(plan)))
        }
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_get_runtime_plan(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Path(cluster_ref): Path<String>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    if !is_valid_cluster_ref(&cluster_ref) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid cluster_ref", "execution_authority": false })),
        );
    }
    match state.get_configured_plan(&cluster_ref) {
        Some(plan) => (StatusCode::OK, Json(json!(plan))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no configured deployment plan found", "execution_authority": false })),
        ),
    }
}

async fn handle_verify_runtime_plan(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Err((code, msg)) =
        verify_operator_control_auth(&headers, state.operator_control_token.as_deref())
    {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    let Some(topo_val) = payload.get("topology") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "topology field is required", "execution_authority": false })),
        );
    };
    let Some(plan_val) = payload.get("plan") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "plan field is required", "execution_authority": false })),
        );
    };
    let Ok(topology) = fdai_http_runtime::serde_json::from_value::<RuntimeClusterTopologyInput>(
        topo_val.clone(),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid topology payload", "execution_authority": false })),
        );
    };
    let Ok(plan) = fdai_http_runtime::serde_json::from_value::<ConfiguredDeploymentPlan>(
        plan_val.clone(),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid plan payload", "execution_authority": false })),
        );
    };
    match verify_configured_deployment_plan(&plan, &topology) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({
                "verified": true,
                "plan_digest": plan.plan_digest,
                "ready_for_cluster_apply": plan.ready_for_cluster_apply,
                "pending_binding_fields": plan.pending_binding_fields,
                "execution_authority": false
            })),
        ),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "verified": false, "error": msg, "execution_authority": false })),
        ),
    }
}

/// Observer requests that may be open at once. Their body is read before the signature can be
/// checked, so this bounds the memory that callers without a valid key can take.
const MAX_OPEN_OBSERVER_REQUESTS: usize = 32;
const OBSERVER_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
static OPEN_OBSERVER_REQUESTS: Semaphore = Semaphore::const_new(MAX_OPEN_OBSERVER_REQUESTS);

async fn limit_observer_requests(req: Request, next: Next) -> Response {
    let Ok(_permit) = OPEN_OBSERVER_REQUESTS.try_acquire() else {
        return error_reply(StatusCode::SERVICE_UNAVAILABLE, "too many open observer requests")
            .into_response();
    };
    match tokio::time::timeout(OBSERVER_REQUEST_TIMEOUT, next.run(req)).await {
        Ok(response) => response,
        Err(_) => error_reply(StatusCode::REQUEST_TIMEOUT, "observer request took too long")
            .into_response(),
    }
}

/// Build the Axum router for the Pure-Rust AKS Outbound Connector Gateway.
pub fn build_connector_gateway_routes(state: ConnectorGatewayState) -> Router {
    let [probe, cursor, events, snapshots] = OBSERVER_SIGNED_PATHS;
    let observer_routes = Router::new()
        .route(cursor, post(handle_acquire_cursor))
        .route(events, post(handle_submit_events))
        .route(snapshots, post(handle_submit_snapshot))
        .route(probe, post(handle_gateway_probe))
        .layer(fdai_http_runtime::axum::middleware::from_fn(limit_observer_requests));
    Router::new()
        .merge(observer_routes)
        .merge(enrollments::routes())
        .route("/v1/connector/preflight/capacity", post(handle_capacity_preflight))
        .route("/v1/connector/render", post(handle_render_observer))
        .route("/v1/connector/audit/iam", post(handle_audit_iam))
        .route("/v1/connector/runtime/recommend", post(handle_runtime_recommend))
        .route("/v1/connector/runtime/configure", post(handle_runtime_configure))
        .route("/v1/connector/runtime/verify-plan", post(handle_verify_runtime_plan))
        .route("/v1/connector/runtime/plans/{cluster_ref}", get(handle_get_runtime_plan))
        .route("/v1/connector/status/{cluster_ref}", get(handle_cluster_status))
        .layer(DefaultBodyLimit::max(MAX_CONNECTOR_BODY_BYTES))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::aks_outbound_connector::{
        CoverageGapKind, EntraWorkloadIdentityConfig, LifecycleCoverageSegment,
        LifecycleEventObservation, NetworkPolicyMode, PlacementProfile, RbacProfile,
        WorkloadShape,
    };
    use fdai_http_runtime::axum::{self, http::HeaderValue};
    use fdai_http_runtime::http_body_util::BodyExt;
    use fdai_http_runtime::hyper::Request;
    use fdai_http_runtime::serde_json;

    const TEST_EDGE_KEY: &[u8] = b"test-edge-hmac-secret-key-32byte";
    const TEST_OPERATOR_TOKEN: &str = "test-operator-control-token-32ch";

    fn test_observer_key() -> String {
        issue_observer_key(TEST_EDGE_KEY, "entra:tenant-001:client-002", 1)
    }

    fn sample_enrollment() -> EnrollmentRecord {
        let enrollment = ConnectorEnrollment {
            principal_ref: String::from("entra:tenant-001:client-002"),
            auth_profile: AuthProfile::EntraWorkloadIdentity,
            cluster_ref: String::from("aks-private-01"),
            capabilities: vec![
                String::from("lifecycle.events"),
                String::from("inventory.snapshot"),
            ],
            allowed_namespaces: vec![String::from("payments")],
            revoked: false,
            issued_at_epoch_s: 100,
            expires_at_epoch_s: 9_999_999_999,
            key_version: 0,
        };
        EnrollmentRecord {
            enrollment,
            change: EnrollmentChange::Enrolled,
            changed_by: String::from("operator-1"),
            changed_at_epoch_s: 100,
            reason: String::new(),
        }
    }

    fn message((_, message): (StatusCode, &'static str)) -> String {
        String::from(message)
    }

    fn test_state() -> Result<ConnectorGatewayState, String> {
        ConnectorGatewayState::with_secrets(
            TEST_EDGE_KEY.to_vec(),
            String::from(TEST_OPERATOR_TOKEN),
        )
        .map_err(String::from)
    }

    /// The Console prefills the tenant alone when it doesn't know the client yet.
    #[test]
    fn an_entra_principal_names_a_tenant_and_a_client() {
        assert!(is_valid_entra_principal("entra:tenant-001:client-002"));
        for incomplete in ["entra:tenant-001:", "entra::client-002", "entra:tenant-001", "entra:a:b:c", "entra:a:b c"] {
            assert!(!is_valid_entra_principal(incomplete), "{incomplete}");
        }
    }

    #[test]
    fn gateway_enforces_hmac_attestation_lease_revocation_and_no_resurrection() -> Result<(), String>
    {
        let state = test_state()?;
        state
            .enroll(sample_enrollment(), false, 1_000)
            .map_err(message)?;

        // Spoofed header without HMAC attestation MUST be rejected (RT-06)
        let mut spoofed_headers = HeaderMap::new();
        spoofed_headers.insert(
            HEADER_WORKLOAD_PRINCIPAL,
            HeaderValue::from_static("entra:tenant-001:client-002"),
        );
        spoofed_headers.insert(HEADER_EDGE_KEY_VERSION, HeaderValue::from_static("1"));
        assert!(extract_authenticated_principal(
            &spoofed_headers,
            Some(TEST_EDGE_KEY),
            "POST",
            "/v1/connector/events",
            b"{}",
            1_000
        )
        .is_err());

        // Expired timestamped HMAC (>60s skew) MUST be rejected (RT-37)
        let stale_ts = 900_i64;
        let stale_tag = compute_edge_attestation_hex(
            test_observer_key().as_bytes(),
            stale_ts,
            "POST",
            "/v1/connector/events",
            "entra:tenant-001:client-002",
            b"{}",
        );
        let mut stale_headers = spoofed_headers.clone();
        stale_headers.insert(HEADER_EDGE_TIMESTAMP, HeaderValue::from_static("900"));
        stale_headers.insert(
            HEADER_EDGE_ATTESTATION,
            HeaderValue::from_str(&stale_tag).map_err(|e| e.to_string())?,
        );
        assert!(extract_authenticated_principal(
            &stale_headers,
            Some(TEST_EDGE_KEY),
            "POST",
            "/v1/connector/events",
            b"{}",
            1_000
        )
        .is_err());

        // A signed timestamp half the i64 range away must not wrap into the replay window.
        for far in [1_000_i64.wrapping_add(i64::MIN), i64::MIN, i64::MAX] {
            let tag = compute_edge_attestation_hex(
                test_observer_key().as_bytes(),
                far,
                "POST",
                "/v1/connector/events",
                "entra:tenant-001:client-002",
                b"{}",
            );
            let mut far_headers = spoofed_headers.clone();
            for (name, value) in [
                (HEADER_EDGE_TIMESTAMP, far.to_string()),
                (HEADER_EDGE_ATTESTATION, tag),
            ] {
                far_headers.insert(
                    name,
                    HeaderValue::from_str(&value).map_err(|e| e.to_string())?,
                );
            }
            assert!(extract_authenticated_principal(
                &far_headers,
                Some(TEST_EDGE_KEY),
                "POST",
                "/v1/connector/events",
                b"{}",
                1_000
            )
            .is_err());
        }

        // Cross-endpoint HMAC replay (cursor tag replayed to events) MUST be rejected (RT-46)
        let cursor_tag = compute_edge_attestation_hex(
            test_observer_key().as_bytes(),
            1_000,
            "POST",
            "/v1/connector/events/cursor",
            "entra:tenant-001:client-002",
            b"{}",
        );
        let mut cross_headers = spoofed_headers.clone();
        cross_headers.insert(HEADER_EDGE_TIMESTAMP, HeaderValue::from_static("1000"));
        cross_headers.insert(
            HEADER_EDGE_ATTESTATION,
            HeaderValue::from_str(&cursor_tag).map_err(|e| e.to_string())?,
        );
        assert!(extract_authenticated_principal(
            &cross_headers,
            Some(TEST_EDGE_KEY),
            "POST",
            "/v1/connector/events",
            b"{}",
            1_000
        )
        .is_err());

        // Valid method+path+timestamp HMAC-attested header succeeds
        let tag = compute_edge_attestation_hex(
            test_observer_key().as_bytes(),
            1_000,
            "POST",
            "/v1/connector/events",
            "entra:tenant-001:client-002",
            b"{}",
        );
        let tag_hv = HeaderValue::from_str(&tag).map_err(|e| e.to_string())?;
        spoofed_headers.insert(HEADER_EDGE_TIMESTAMP, HeaderValue::from_static("1000"));
        spoofed_headers.insert(HEADER_EDGE_ATTESTATION, tag_hv);
        let principal = extract_authenticated_principal(
            &spoofed_headers,
            Some(TEST_EDGE_KEY),
            "POST",
            "/v1/connector/events",
            b"{}",
            1_000,
        )
        .map_err(|(_, m)| String::from(m))?;

        let batch = LifecycleEventBatch {
            cluster_ref: String::from("aks-private-01"),
            expected_sequence: 0,
            next_resume_token: Some(String::from("rv-100")),
            coverage_started_at_epoch_s: 950,
            coverage_through_at_epoch_s: 1_000,
            observations: vec![LifecycleEventObservation {
                observation_id: String::from("obs-1"),
                event_uid: String::from("ev-1"),
                object_uid: String::from("pod-1"),
                object_kind: String::from("Pod"),
                namespace: String::from("payments"),
                owner_uid: None,
                reason: String::from("OOMKilled"),
                event_type: String::from("Warning"),
                lifecycle_kind: String::from("container_terminated"),
                action: String::from("Killing"),
                api_group: String::from("events.k8s.io"),
                occurred_at_epoch_s: 999,
                recorded_at_epoch_s: 1_000,
                occurrence_count: 1,
            }],
            incomplete_coverage_segment: Some(LifecycleCoverageSegment {
                kind: CoverageGapKind::CursorExpired,
                started_at_epoch_s: 800,
                through_at_epoch_s: 950,
                previous_resume_token: Some(String::from("rv-50")),
                detail_code: String::from("410_gone"),
            }),
        };

        // Submitting without acquiring lease MUST fail with 409 CONFLICT (RT-08)
        let no_lease = state.submit_event_batch(&principal, &batch, 1_005);
        assert!(matches!(no_lease, Err((StatusCode::CONFLICT, _))));

        let cursor = state
            .acquire_cursor(&principal, "aks-private-01", 1_000)
            .map_err(|(_, m)| String::from(m))?;
        assert_eq!(cursor.sequence, 0);

        let ack = state
            .submit_event_batch(&principal, &batch, 1_005)
            .map_err(|(_, m)| String::from(m))?;
        assert_eq!(ack.sequence, 1);
        assert!(ack.coverage_gap_recorded);
        assert!(!ack.execution_authority);

        // Revocation must deny subsequent batches, and a new enrollment must not revive the old
        // key (RT-14).
        let revoked = state
            .revoke(
                "entra:tenant-001:client-002",
                String::from("operator-1"),
                String::from("test"),
                1_006,
            )
            .map_err(message)?;
        assert!(revoked.enrollment.revoked);
        let denied = state.submit_event_batch(&principal, &batch, 1_010);
        assert!(matches!(denied, Err((StatusCode::FORBIDDEN, _))));
        let again = state.enroll(sample_enrollment(), false, 1_011).map_err(message)?;
        assert_eq!(again.enrollment.key_version, 2);
        let denied = state.submit_event_batch(&principal, &batch, 1_012);
        assert!(matches!(denied, Err((StatusCode::FORBIDDEN, _))));
        Ok(())
    }

    #[tokio::test]
    async fn axum_loopback_http_enforces_operator_auth_and_edge_attestation() -> Result<(), String>
    {
        let state = test_state()?;
        state
            .enroll(sample_enrollment(), false, 1_000)
            .map_err(message)?;
        let app = build_connector_gateway_routes(state);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = fdai_http_runtime::hyper_util::client::legacy::Client::builder(
            fdai_http_runtime::hyper_util::rt::TokioExecutor::new(),
        )
        .build_http::<axum::body::Body>();

        let spec = ObserverInstallationSpec {
            target_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
            cluster_ref: String::from("aks-private-01"),
            namespace: String::from("fdai-observer"),
            name: String::from("fdai-observer-prod"),
            image: String::from(
                "ghcr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ),
            placement_profile: PlacementProfile::UserOrOpsPoolPreferred,
            system_fallback_approved: false,
            dedicated_pool_label: None,
            priority_class_name: None,
            workload_shape: WorkloadShape::InformerDeployment,
            storage_class: None,
            rbac_profile: RbacProfile::NamespaceScopedAllowlist,
            allowed_namespaces: vec![String::from("payments")],
            include_cluster_node_read: true,
            auth_profile: AuthProfile::EntraWorkloadIdentity,
            entra_workload_identity: Some(EntraWorkloadIdentityConfig {
                tenant_id: String::from("tenant-001"),
                client_id: String::from("client-002"),
                audience: String::from("api://AzureADTokenExchange"),
                issuer: String::from("https://eastus.oic.prod-aks.azure.com/0001/0002/"),
            }),
            auto_rotated_mtls: None,
            static_secret_name: None,
            static_secret_opt_in: false,
            network_policy_mode: NetworkPolicyMode::CiliumNetworkPolicy,
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.240.10.0/24")],
            gateway_peer: None,
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            cpu_request_millicores: 50,
            memory_request_mib: 64,
            cpu_limit_millicores: 200,
            memory_limit_mib: 128,
            execution_authority: false,
        };
        let render_body = serde_json::to_vec(&spec).map_err(|e| e.to_string())?;

        // 1. Unauthenticated /v1/connector/render MUST fail with 401 (RT-06)
        let unauth_render = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/render"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(render_body.clone()))
            .map_err(|e| e.to_string())?;
        let unauth_render_resp = client.request(unauth_render).await.map_err(|e| e.to_string())?;
        assert_eq!(unauth_render_resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Authenticated /v1/connector/render succeeds with verified SHA-256 manifest_digest
        let req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/render"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_OPERATOR_TOKEN)
            .body(axum::body::Body::from(render_body))
            .map_err(|e| e.to_string())?;
        let resp = client.request(req).await.map_err(|e| e.to_string())?;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let rendered: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            rendered
                .get("security_invariants_verified")
                .and_then(Value::as_bool),
            Some(true)
        );
        assert!(rendered
            .get("manifest_digest")
            .and_then(Value::as_str)
            .is_some_and(|s| s.starts_with("sha256:")));

        // 3. Spoofed /v1/connector/events/cursor without HMAC attestation fails with 401
        let spoof_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/events/cursor"))
            .header("content-type", "application/json")
            .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .header(HEADER_EDGE_KEY_VERSION, "1")
            .body(axum::body::Body::from(r#"{"cluster_ref":"aks-private-01"}"#))
            .map_err(|e| e.to_string())?;
        let spoof_resp = client.request(spoof_req).await.map_err(|e| e.to_string())?;
        assert_eq!(spoof_resp.status(), StatusCode::UNAUTHORIZED);

        // 4. Timestamped method+path HMAC-attested /v1/connector/events/cursor returns 200
        let now_ts = current_unix_epoch_s();
        let now_ts_str = now_ts.to_string();
        let cursor_tag = compute_edge_attestation_hex(
            test_observer_key().as_bytes(),
            now_ts,
            "POST",
            "/v1/connector/events/cursor",
            "entra:tenant-001:client-002",
            br#"{"cluster_ref":"aks-private-01"}"#,
        );
        let auth_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/events/cursor"))
            .header("content-type", "application/json")
            .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .header(HEADER_EDGE_KEY_VERSION, "1")
            .header(HEADER_EDGE_TIMESTAMP, now_ts_str.as_str())
            .header(HEADER_EDGE_ATTESTATION, cursor_tag.as_str())
            .body(axum::body::Body::from(r#"{"cluster_ref":"aks-private-01"}"#))
            .map_err(|e| e.to_string())?;
        let auth_resp = client.request(auth_req).await.map_err(|e| e.to_string())?;
        assert_eq!(auth_resp.status(), StatusCode::OK);

        // The same signed headers on another body MUST be rejected, before the body is decoded.
        for tampered in [r#"{"cluster_ref":"aks-private-02"}"#, "not json"] {
            let req = Request::builder()
                .method("POST")
                .uri(format!("http://{addr}/v1/connector/events/cursor"))
                .header("content-type", "application/json")
                .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .header(HEADER_EDGE_KEY_VERSION, "1")
                .header(HEADER_EDGE_TIMESTAMP, now_ts_str.as_str())
                .header(HEADER_EDGE_ATTESTATION, cursor_tag.as_str())
                .body(axum::body::Body::from(tampered))
                .map_err(|e| e.to_string())?;
            let resp = client.request(req).await.map_err(|e| e.to_string())?;
            assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{tampered}");
        }

        // 4a. Non-persisting gateway preflight probe (/v1/connector/probe) (RT-50)
        let probe_tag = compute_edge_attestation_hex(
            test_observer_key().as_bytes(),
            now_ts,
            "POST",
            "/v1/connector/probe",
            "entra:tenant-001:client-002",
            br#"{"cluster_ref":"aks-private-01","nonce":"n-42"}"#,
        );
        let probe_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/probe"))
            .header("content-type", "application/json")
            .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .header(HEADER_EDGE_KEY_VERSION, "1")
            .header(HEADER_EDGE_TIMESTAMP, now_ts_str.as_str())
            .header(HEADER_EDGE_ATTESTATION, probe_tag.as_str())
            .body(axum::body::Body::from(
                r#"{"cluster_ref":"aks-private-01","nonce":"n-42"}"#,
            ))
            .map_err(|e| e.to_string())?;
        let probe_resp = client.request(probe_req).await.map_err(|e| e.to_string())?;
        assert_eq!(probe_resp.status(), StatusCode::OK);

        // 4b. Complete Inventory Snapshot submission (/v1/connector/snapshots) (RT-39)
        let snap_resources = vec![
            fdai_contracts::aks_outbound_connector::InventorySnapshotResource {
                resource_uid: String::from("uid-pod-1"),
                api_version: String::from("v1"),
                kind: String::from("Pod"),
                namespace: String::from("payments"),
                name: String::from("checkout-0"),
                resource_version: String::from("12345"),
                images: Vec::new(),
                init_images: Vec::new(),
            },
        ];
        let snap_digest = fdai_contracts::aks_outbound_connector::sha256_hex(
            &serde_json::to_vec(&snap_resources).map_err(|e| e.to_string())?,
        );
        let snap_sub = InventorySnapshotSubmission {
            cluster_ref: String::from("aks-private-01"),
            generation_sequence: 1,
            observed_at_epoch_s: now_ts,
            producer_revision: String::from("sha256:rev1"),
            resources: snap_resources,
            content_digest: snap_digest,
        };
        let snap_body = serde_json::to_vec(&snap_sub).map_err(|e| e.to_string())?;
        let snap_tag = compute_edge_attestation_hex(
            test_observer_key().as_bytes(),
            now_ts,
            "POST",
            "/v1/connector/snapshots",
            "entra:tenant-001:client-002",
            &snap_body,
        );
        let snap_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/snapshots"))
            .header("content-type", "application/json")
            .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .header(HEADER_EDGE_KEY_VERSION, "1")
            .header(HEADER_EDGE_TIMESTAMP, now_ts_str.as_str())
            .header(HEADER_EDGE_ATTESTATION, snap_tag.as_str())
            .body(axum::body::Body::from(snap_body))
            .map_err(|e| e.to_string())?;
        let snap_resp = client.request(snap_req).await.map_err(|e| e.to_string())?;
        assert_eq!(snap_resp.status(), StatusCode::CREATED);

        // 4c. Compressed Content-Encoding: gzip MUST be rejected with 415 (RT-49)
        let gzip_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/probe"))
            .header("content-type", "application/json")
            .header("content-encoding", "gzip")
            .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .header(HEADER_EDGE_KEY_VERSION, "1")
            .header(HEADER_EDGE_TIMESTAMP, now_ts_str.as_str())
            .header(HEADER_EDGE_ATTESTATION, probe_tag.as_str())
            .body(axum::body::Body::from(r#"{"cluster_ref":"aks-private-01"}"#))
            .map_err(|e| e.to_string())?;
        let gzip_resp = client.request(gzip_req).await.map_err(|e| e.to_string())?;
        assert_eq!(gzip_resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        // 5. Runtime recommend -> configure -> plan readback over authenticated HTTP
        let topo = RuntimeClusterTopologyInput {
            cluster_ref: String::from("aks-private-01"),
            target_ref: String::from("aks://sub-2/rg-prod/aks-private-01"),
            fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_subscription_id: String::from("00000000-0000-0000-0000-000000000002"),
            target_tenant_id: String::from("tenant-001"),
            target_resource_group: String::from("rg-prod"),
            target_cluster_name: String::from("aks-private-01"),
            location: String::from("koreacentral"),
            subscription_boundary: fdai_contracts::aks_outbound_connector::SubscriptionBoundary::CrossSubscriptionSameTenant,
            gateway_vnet_id: String::from("/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
            gateway_vnet_cidrs: vec![String::from("10.10.0.0/16")],
            observer_vnet_id: Some(String::from("/subscriptions/sub-2/resourceGroups/rg-prod/providers/Microsoft.Network/virtualNetworks/vnet-prod")),
            observer_vnet_cidrs: vec![String::from("10.10.2.0/24")],
            vnets_peered: false,
            gitops_available: true,
            gitops_tool: Some(String::from("Flux v2")),
            existing_vnet_runner_available: false,
            run_command_policy_allowed: false,
            private_acr_available: true,
            private_acr_login_server: Some(String::from("acrprod.azurecr.io")),
            cni_data_plane: String::from("cilium"),
            cilium_l7_policy_enabled: false,
            oidc_workload_identity_enabled: true,
            observer_uami_client_id: Some(String::from("client-002")),
            oidc_issuer_url: Some(String::from("https://koreacentral.oic.prod-aks.azure.com/0001/0002/")),
            has_user_node_pool: true,
            user_node_pool_scaled_to_zero: false,
            system_node_pool_tainted: true,
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-prod"),
            observer_image: String::from("acrprod.azurecr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.240.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("payments")],
        };
        let rec_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/runtime/recommend"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_OPERATOR_TOKEN)
            .body(axum::body::Body::from(
                serde_json::to_vec(&topo).map_err(|e| e.to_string())?,
            ))
            .map_err(|e| e.to_string())?;
        let rec_resp = client.request(rec_req).await.map_err(|e| e.to_string())?;
        assert_eq!(rec_resp.status(), StatusCode::OK);

        let selection = RuntimeDeploymentSelection {
            cluster_ref: String::from("aks-private-01"),
            selected_option_id: String::from("opt-gitops-pull"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: topo.target_subscription_id.clone(),
            ..RuntimeDeploymentSelection::default()
        };
        let cfg_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/runtime/configure"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_OPERATOR_TOKEN)
            .body(axum::body::Body::from(
                serde_json::to_vec(&json!({ "topology": topo, "selection": selection }))
                    .map_err(|e| e.to_string())?,
            ))
            .map_err(|e| e.to_string())?;
        let cfg_resp = client.request(cfg_req).await.map_err(|e| e.to_string())?;
        assert_eq!(cfg_resp.status(), StatusCode::CREATED);

        let get_plan_req = Request::builder()
            .method("GET")
            .uri(format!("http://{addr}/v1/connector/runtime/plans/aks-private-01"))
            .header(HEADER_OPERATOR_TOKEN, TEST_OPERATOR_TOKEN)
            .body(axum::body::Body::empty())
            .map_err(|e| e.to_string())?;
        let get_plan_resp = client.request(get_plan_req).await.map_err(|e| e.to_string())?;
        assert_eq!(get_plan_resp.status(), StatusCode::OK);

        server_handle.abort();
        Ok(())
    }
}
