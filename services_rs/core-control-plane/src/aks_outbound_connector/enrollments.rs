// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enrolls and revokes observers, and derives the key that each one signs with.

use super::store::Refusal;
use super::{
    error_reply, hmac_hex, is_valid_cluster_ref, is_valid_entra_principal,
    is_valid_sha256_fingerprint, verify_operator_control_auth, AuthProfile, ConnectorEnrollment,
    ConnectorGatewayState, EnrollmentChange, EnrollmentRecord, MAX_ENROLLMENTS,
};
use fdai_contracts::aks_outbound_connector::{contains_secret_or_control_chars, is_valid_k8s_dns_label};
use fdai_http_runtime::axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::json_no_store;
use fdai_http_runtime::serde_json::{json, Value};
use serde::Deserialize;

const OBSERVER_KEY_PREFIX: &str = "fdaiobs1.";
const CAPABILITIES: [&str; 2] = ["inventory.snapshot", "lifecycle.events"];
const DEFAULT_VALID_DAYS: u32 = 90;
const MAX_VALID_DAYS: u32 = 366;
const MAX_ALLOWED_NAMESPACES: usize = 256;
const SECONDS_PER_DAY: i64 = 86_400;

/// The key of one observer: `fdaiobs1.<version>.<hex>`.
///
/// Core derives it from its master key and never stores it, so the key of one cluster cannot sign
/// for another one, and a new version replaces the old key.
#[must_use]
pub fn issue_observer_key(master_key: &[u8], principal_ref: &str, key_version: u32) -> String {
    let tag = hmac_hex(
        master_key,
        &format!("fdai-observer-key:v1:{key_version}:{principal_ref}"),
    );
    format!("{OBSERVER_KEY_PREFIX}{key_version}.{tag}")
}

/// The version inside a key that `issue_observer_key` made.
#[must_use]
pub fn observer_key_version(observer_key: &str) -> Option<u32> {
    let (version, tag) = observer_key.strip_prefix(OBSERVER_KEY_PREFIX)?.split_once('.')?;
    (tag.len() == 64).then(|| version.parse().ok()).flatten().filter(|version| *version > 0)
}

fn default_capabilities() -> Vec<String> {
    CAPABILITIES.iter().map(|name| String::from(*name)).collect()
}

fn default_valid_days() -> u32 {
    DEFAULT_VALID_DAYS
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollRequest {
    principal_ref: String,
    #[serde(default)]
    auth_profile: AuthProfile,
    cluster_ref: String,
    #[serde(default = "default_capabilities")]
    capabilities: Vec<String>,
    /// The namespaces that the observer may report. An empty list allows all of them.
    #[serde(default)]
    allowed_namespaces: Vec<String>,
    #[serde(default = "default_valid_days")]
    valid_days: u32,
    /// Replaces the key of an observer that is still enrolled.
    #[serde(default)]
    replace: bool,
    /// The signed-in operator, as the Console verified them.
    actor: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeRequest {
    principal_ref: String,
    reason: String,
    actor: String,
}

fn checked_text(value: &str, max: usize, refusal: &'static str) -> Result<String, Refusal> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max || contains_secret_or_control_chars(value) {
        return Err((StatusCode::BAD_REQUEST, refusal));
    }
    Ok(String::from(value))
}

impl EnrollRequest {
    fn into_record(self, now_epoch_s: i64) -> Result<(EnrollmentRecord, bool), Refusal> {
        let refuse = |message| Err((StatusCode::BAD_REQUEST, message));
        if !is_valid_cluster_ref(&self.cluster_ref) {
            return refuse("invalid cluster_ref");
        }
        let principal_ok = match self.auth_profile {
            AuthProfile::EntraWorkloadIdentity => is_valid_entra_principal(&self.principal_ref),
            AuthProfile::AutoRotatedMtls | AuthProfile::StaticSecretMtls => {
                is_valid_sha256_fingerprint(&self.principal_ref)
            }
        };
        if !principal_ok {
            return refuse("principal_ref must be 'entra:<tenant>:<client>' or 'sha256:<64hex>'");
        }
        if self.capabilities.is_empty()
            || !self.capabilities.iter().all(|name| CAPABILITIES.contains(&name.as_str()))
        {
            return refuse("capabilities must be inventory.snapshot or lifecycle.events");
        }
        if self.allowed_namespaces.len() > MAX_ALLOWED_NAMESPACES
            || !self.allowed_namespaces.iter().all(|name| is_valid_k8s_dns_label(name))
        {
            return refuse("allowed_namespaces must be Kubernetes namespace names");
        }
        if self.valid_days == 0 || self.valid_days > MAX_VALID_DAYS {
            return refuse("valid_days must be between 1 and 366");
        }
        let changed_by = checked_text(&self.actor, 256, "actor is required")?;
        let record = EnrollmentRecord {
            enrollment: ConnectorEnrollment {
                principal_ref: self.principal_ref,
                auth_profile: self.auth_profile,
                cluster_ref: self.cluster_ref,
                capabilities: self.capabilities,
                allowed_namespaces: self.allowed_namespaces,
                revoked: false,
                issued_at_epoch_s: now_epoch_s,
                expires_at_epoch_s: now_epoch_s
                    .saturating_add(i64::from(self.valid_days) * SECONDS_PER_DAY),
                key_version: 0,
            },
            change: EnrollmentChange::Enrolled,
            changed_by,
            changed_at_epoch_s: now_epoch_s,
            reason: String::new(),
        };
        Ok((record, self.replace))
    }
}

impl EnrollmentRecord {
    fn status(&self, now_epoch_s: i64) -> &'static str {
        if self.enrollment.revoked {
            "revoked"
        } else if now_epoch_s >= self.enrollment.expires_at_epoch_s {
            "expired"
        } else {
            "active"
        }
    }
}

impl ConnectorGatewayState {
    /// Adds an enrollment with the next key version. One cluster has one active observer, because
    /// two of them would replace each other's snapshots.
    pub(super) fn enroll(
        &self,
        mut record: EnrollmentRecord,
        replace: bool,
        now_epoch_s: i64,
    ) -> Result<EnrollmentRecord, Refusal> {
        let mut ledger = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let principal_ref = record.enrollment.principal_ref.clone();
        if ledger.enrollments.values().any(|other| {
            other.enrollment.cluster_ref == record.enrollment.cluster_ref
                && other.enrollment.principal_ref != principal_ref
                && other.status(now_epoch_s) == "active"
        }) {
            return Err((
                StatusCode::CONFLICT,
                "another observer is enrolled for this cluster; revoke it first",
            ));
        }
        let previous_version = match ledger.enrollments.get(&principal_ref) {
            Some(existing) if existing.status(now_epoch_s) == "active" && !replace => {
                return Err((
                    StatusCode::CONFLICT,
                    "this observer is already enrolled; set replace to issue a new key",
                ));
            }
            Some(existing) => existing.enrollment.key_version,
            None if ledger.enrollments.len() >= MAX_ENROLLMENTS => {
                return Err((
                    StatusCode::INSUFFICIENT_STORAGE,
                    "connector enrollment capacity limit reached",
                ));
            }
            None => 0,
        };
        record.enrollment.key_version = previous_version
            .checked_add(1)
            .ok_or((StatusCode::CONFLICT, "observer key versions are used up"))?;
        ledger.enrollments.insert(principal_ref, record.clone());
        Ok(record)
    }

    /// Stops an observer. Its key never works again; a later enrollment issues a new one.
    pub(super) fn revoke(
        &self,
        principal_ref: &str,
        actor: String,
        reason: String,
        now_epoch_s: i64,
    ) -> Result<EnrollmentRecord, Refusal> {
        let mut ledger = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let record = ledger
            .enrollments
            .get_mut(principal_ref)
            .ok_or((StatusCode::NOT_FOUND, "no enrollment for this principal_ref"))?;
        if !record.enrollment.revoked {
            record.enrollment.revoked = true;
            record.change = EnrollmentChange::Revoked;
            record.changed_by = actor;
            record.changed_at_epoch_s = now_epoch_s;
            record.reason = reason;
        }
        Ok(record.clone())
    }
}

fn describe(record: &EnrollmentRecord, now_epoch_s: i64) -> Value {
    json!({
        "enrollment": record.enrollment,
        "status": record.status(now_epoch_s),
        "changed_by": record.changed_by,
        "changed_at_epoch_s": record.changed_at_epoch_s,
        "reason": record.reason,
    })
}

fn refused((code, message): Refusal) -> Response {
    error_reply(code, message).into_response()
}

async fn list(State(state): State<ConnectorGatewayState>, headers: HeaderMap) -> Response {
    if let Err(refusal) = verify_operator_control_auth(&headers, state.operator_control_token.as_deref()) {
        return refused(refusal);
    }
    let now = super::current_unix_epoch_s();
    match state.list_enrollments().await {
        Ok(records) => {
            let items: Vec<Value> = records
                .iter()
                .map(|(record, stream)| {
                    let mut item = describe(record, now);
                    item["stream"] = stream.clone();
                    item
                })
                .collect();
            json_no_store(
                StatusCode::OK,
                json!({
                    "key_configured": state.edge_attestation_key.is_some(),
                    "enrollments": items,
                    "execution_authority": false,
                }),
            )
        }
        Err(refusal) => refused(refusal),
    }
}

async fn enroll(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(request): Json<EnrollRequest>,
) -> Response {
    if let Err(refusal) = verify_operator_control_auth(&headers, state.operator_control_token.as_deref()) {
        return refused(refusal);
    }
    let Some(master_key) = state.edge_attestation_key.as_deref() else {
        return refused((
            StatusCode::SERVICE_UNAVAILABLE,
            "connector gateway edge attestation key not configured (fail-closed)",
        ));
    };
    let now = super::current_unix_epoch_s();
    let (record, replace) = match request.into_record(now) {
        Ok(checked) => checked,
        Err(refusal) => return refused(refusal),
    };
    match state.change_enrollment(|stored| stored.enroll(record, replace, now)).await {
        Ok(record) => {
            let mut reply = describe(&record, now);
            // The only time that the key leaves Core. It is not stored anywhere.
            reply["observer_key"] = Value::String(issue_observer_key(
                master_key,
                &record.enrollment.principal_ref,
                record.enrollment.key_version,
            ));
            reply["execution_authority"] = Value::Bool(false);
            json_no_store(StatusCode::CREATED, reply)
        }
        Err(refusal) => refused(refusal),
    }
}

async fn revoke(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(request): Json<RevokeRequest>,
) -> Response {
    if let Err(refusal) = verify_operator_control_auth(&headers, state.operator_control_token.as_deref()) {
        return refused(refusal);
    }
    let now = super::current_unix_epoch_s();
    let checked = checked_text(&request.actor, 256, "actor is required")
        .and_then(|actor| Ok((actor, checked_text(&request.reason, 500, "reason is required")?)));
    let (actor, reason) = match checked {
        Ok(texts) => texts,
        Err(refusal) => return refused(refusal),
    };
    match state
        .change_enrollment(|stored| stored.revoke(&request.principal_ref, actor, reason, now))
        .await
    {
        Ok(record) => json_no_store(StatusCode::OK, describe(&record, now)),
        Err(refusal) => refused(refusal),
    }
}

pub(super) fn routes() -> Router<ConnectorGatewayState> {
    Router::new()
        .route("/v1/connector/enrollments", get(list).post(enroll))
        .route("/v1/connector/enrollments/revoke", post(revoke))
}
