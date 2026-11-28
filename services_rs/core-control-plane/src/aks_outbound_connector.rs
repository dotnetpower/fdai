//! Pure-Rust AKS Private Cluster Outbound Connector Gateway & Control-Plane routes.
//!
//! Zero `unsafe`, zero panics. Exposes bounded, non-privileged Axum HTTP endpoints for:
//! - Taint/toleration-aware capacity preflight (`POST /v1/connector/preflight/capacity`)
//! - Hardened Observer manifest rendering + safety guard (`POST /v1/connector/render`)
//! - Azure IAM least-privilege posture auditing (`POST /v1/connector/audit/iam`)
//! - Durable leased Event cursor acquisition (`POST /v1/connector/events/cursor`)
//! - Content-safe Event batch admission with sequence fencing & idempotency (`POST /v1/connector/events`)
//! - Read-only cluster observation status (`GET /v1/connector/status/{cluster_ref}`)
//!
//! None of these routes ever claim `execution_authority=true` or mutate managed clusters.
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    AuthProfile, AzureIamBindingObservation, CapacityPreflightRequest, ConnectorEnrollment,
    EventAckReceipt, LifecycleCoverageSegment, LifecycleEventBatch, LifecycleEventCursor,
    ObserverInstallationSpec,
};
use fdai_domain_core::aks_outbound_connector::{
    admit_event_batch, audit_azure_iam_posture, evaluate_node_capacity, render_observer_bundle,
};
use fdai_http_runtime::axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const HEADER_WORKLOAD_PRINCIPAL: &str = "x-fdai-workload-principal";
pub const HEADER_CLIENT_CERT_SHA256: &str = "x-fdai-client-cert-sha256";
pub const DEFAULT_LEASE_DURATION_SECONDS: i64 = 60;

#[derive(Default)]
struct GatewayLedger {
    enrollments: BTreeMap<String, ConnectorEnrollment>,
    cursors: BTreeMap<String, LifecycleEventCursor>,
    coverage_gaps: BTreeMap<String, Vec<LifecycleCoverageSegment>>,
    accepted_observations: BTreeMap<String, usize>,
}

/// Shared, thread-safe Pure-Rust state for the AKS Outbound Connector Gateway.
#[derive(Clone, Default)]
pub struct ConnectorGatewayState {
    ledger: Arc<RwLock<GatewayLedger>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticatedConnectorPrincipal {
    pub principal_ref: String,
    pub transport_auth: AuthProfile,
}

fn current_unix_epoch_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn is_valid_sha256_fingerprint(value: &str) -> bool {
    let Some(hex) = value.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Extract authenticated connector principal from verified transport headers.
///
/// Rejects missing, malformed, or conflicting headers so untrusted requests fail closed.
pub fn extract_authenticated_principal(
    headers: &HeaderMap,
) -> Result<AuthenticatedConnectorPrincipal, (StatusCode, &'static str)> {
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

    match (wi_hdr, mtls_hdr) {
        (Some(_), Some(_)) => Err((
            StatusCode::BAD_REQUEST,
            "conflicting authentication headers: provide either workload identity or client cert fingerprint",
        )),
        (Some(principal), None) => {
            if !principal.starts_with("entra:") || principal.len() < 10 || principal.len() > 256 {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid Entra Workload Identity principal format",
                ));
            }
            Ok(AuthenticatedConnectorPrincipal {
                principal_ref: String::from(principal),
                transport_auth: AuthProfile::EntraWorkloadIdentity,
            })
        }
        (None, Some(fp)) => {
            if !is_valid_sha256_fingerprint(fp) {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid mTLS client certificate SHA-256 fingerprint",
                ));
            }
            Ok(AuthenticatedConnectorPrincipal {
                principal_ref: String::from(fp),
                transport_auth: AuthProfile::AutoRotatedMtls,
            })
        }
        (None, None) => Err((
            StatusCode::UNAUTHORIZED,
            "verified Entra Workload Identity or mTLS client certificate required",
        )),
    }
}

fn auth_profile_matches_transport(enrollment_auth: AuthProfile, transport_auth: AuthProfile) -> bool {
    matches!(
        (enrollment_auth, transport_auth),
        (AuthProfile::EntraWorkloadIdentity, AuthProfile::EntraWorkloadIdentity)
            | (AuthProfile::AutoRotatedMtls, AuthProfile::AutoRotatedMtls)
            | (AuthProfile::StaticSecretMtls, AuthProfile::AutoRotatedMtls)
    )
}

impl ConnectorGatewayState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_enrollment(
        &self,
        enrollment: ConnectorEnrollment,
    ) -> Result<(), &'static str> {
        if enrollment.principal_ref.trim().is_empty() || enrollment.cluster_ref.trim().is_empty() {
            return Err("enrollment principal_ref and cluster_ref must be non-empty");
        }
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| "connector gateway ledger lock poisoned")?;
        guard
            .enrollments
            .insert(enrollment.principal_ref.clone(), enrollment);
        Ok(())
    }

    pub fn revoke_principal(&self, principal_ref: &str) -> Result<bool, &'static str> {
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| "connector gateway ledger lock poisoned")?;
        if let Some(entry) = guard.enrollments.get_mut(principal_ref) {
            entry.revoked = true;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn acquire_cursor(
        &self,
        principal: &AuthenticatedConnectorPrincipal,
        cluster_ref: &str,
        now_epoch_s: i64,
    ) -> Result<LifecycleEventCursor, (StatusCode, &'static str)> {
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let enrollment = guard
            .enrollments
            .get(&principal.principal_ref)
            .ok_or((StatusCode::FORBIDDEN, "connector enrollment unavailable"))?
            .clone();
        if !auth_profile_matches_transport(enrollment.auth_profile, principal.transport_auth) {
            return Err((
                StatusCode::FORBIDDEN,
                "transport authentication profile does not match enrollment",
            ));
        }
        enrollment
            .admit(
                &principal.principal_ref,
                cluster_ref,
                "lifecycle.events",
                now_epoch_s,
            )
            .map_err(|msg| (StatusCode::FORBIDDEN, msg))?;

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
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "gateway state unavailable"))?;
        let enrollment = guard
            .enrollments
            .get(&principal.principal_ref)
            .ok_or((StatusCode::FORBIDDEN, "connector enrollment unavailable"))?
            .clone();
        if !auth_profile_matches_transport(enrollment.auth_profile, principal.transport_auth) {
            return Err((
                StatusCode::FORBIDDEN,
                "transport authentication profile does not match enrollment",
            ));
        }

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
            } else if msg.contains("expected_sequence") {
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
            if let Some(ref gap) = batch.incomplete_coverage_segment {
                guard
                    .coverage_gaps
                    .entry(batch.cluster_ref.clone())
                    .or_default()
                    .push(gap.clone());
            }
        }
        Ok(receipt)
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
        let gap_count = guard.coverage_gaps.get(cluster_ref).map_or(0, Vec::len);
        json!({
            "status": if cursor.is_some() { "observing" } else { "unobserved" },
            "cluster_ref": cluster_ref,
            "sequence": cursor.map_or(0, |c| c.sequence),
            "resume_token": cursor.and_then(|c| c.resume_token.clone()),
            "accepted_observations": accepted,
            "coverage_gap_count": gap_count,
            "execution_authority": false
        })
    }
}

async fn handle_capacity_preflight(
    Json(req): Json<CapacityPreflightRequest>,
) -> impl IntoResponse {
    match evaluate_node_capacity(&req) {
        Ok(verdict) => (StatusCode::OK, Json(json!(verdict))),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_render_observer(
    Json(spec): Json<ObserverInstallationSpec>,
) -> impl IntoResponse {
    match render_observer_bundle(&spec) {
        Ok(bundle) => (StatusCode::OK, Json(json!(bundle))),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

async fn handle_audit_iam(
    Json(bindings): Json<Vec<AzureIamBindingObservation>>,
) -> impl IntoResponse {
    let report = audit_azure_iam_posture(&bindings);
    (StatusCode::OK, Json(json!(report)))
}

async fn handle_acquire_cursor(
    State(state): State<ConnectorGatewayState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let principal = match extract_authenticated_principal(&headers) {
        Ok(p) => p,
        Err((code, msg)) => {
            return (
                code,
                Json(json!({ "error": msg, "execution_authority": false })),
            );
        }
    };
    let Some(cluster_ref) = payload.get("cluster_ref").and_then(Value::as_str) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "cluster_ref is required", "execution_authority": false })),
        );
    };
    match state.acquire_cursor(&principal, cluster_ref, current_unix_epoch_s()) {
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
    Json(batch): Json<LifecycleEventBatch>,
) -> impl IntoResponse {
    let principal = match extract_authenticated_principal(&headers) {
        Ok(p) => p,
        Err((code, msg)) => {
            return (
                code,
                Json(json!({ "error": msg, "execution_authority": false })),
            );
        }
    };
    match state.submit_event_batch(&principal, &batch, current_unix_epoch_s()) {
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

async fn handle_cluster_status(
    State(state): State<ConnectorGatewayState>,
    Path(cluster_ref): Path<String>,
) -> impl IntoResponse {
    (StatusCode::OK, Json(state.cluster_status(&cluster_ref)))
}

/// Build the Axum router for the Pure-Rust AKS Outbound Connector Gateway.
pub fn build_connector_gateway_routes(state: ConnectorGatewayState) -> Router {
    Router::new()
        .route("/v1/connector/preflight/capacity", post(handle_capacity_preflight))
        .route("/v1/connector/render", post(handle_render_observer))
        .route("/v1/connector/audit/iam", post(handle_audit_iam))
        .route("/v1/connector/events/cursor", post(handle_acquire_cursor))
        .route("/v1/connector/events", post(handle_submit_events))
        .route("/v1/connector/status/{cluster_ref}", get(handle_cluster_status))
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

    fn sample_enrollment() -> ConnectorEnrollment {
        ConnectorEnrollment {
            principal_ref: String::from("entra:tenant-001:client-002"),
            auth_profile: AuthProfile::EntraWorkloadIdentity,
            cluster_ref: String::from("aks-private-01"),
            capabilities: vec![String::from("lifecycle.events")],
            allowed_namespaces: vec![String::from("payments")],
            revoked: false,
            issued_at_epoch_s: 100,
            expires_at_epoch_s: 9_999_999_999,
        }
    }

    #[test]
    fn gateway_enforces_workload_identity_cursor_lease_sequence_and_revocation(
    ) -> Result<(), String> {
        let state = ConnectorGatewayState::new();
        state
            .register_enrollment(sample_enrollment())
            .map_err(String::from)?;

        let mut headers = HeaderMap::new();
        headers.insert(
            HEADER_WORKLOAD_PRINCIPAL,
            HeaderValue::from_static("entra:tenant-001:client-002"),
        );
        let principal = extract_authenticated_principal(&headers)
            .map_err(|(_, m)| String::from(m))?;

        let cursor = state
            .acquire_cursor(&principal, "aks-private-01", 1_000)
            .map_err(|(_, m)| String::from(m))?;
        assert_eq!(cursor.sequence, 0);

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

        let ack = state
            .submit_event_batch(&principal, &batch, 1_005)
            .map_err(|(_, m)| String::from(m))?;
        assert_eq!(ack.sequence, 1);
        assert!(ack.coverage_gap_recorded);
        assert!(!ack.execution_authority);

        let status = state.cluster_status("aks-private-01");
        assert_eq!(status.get("sequence").and_then(Value::as_u64), Some(1));
        assert_eq!(
            status.get("accepted_observations").and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(
            status.get("coverage_gap_count").and_then(Value::as_u64),
            Some(1)
        );

        // Revocation must immediately deny subsequent batches
        let revoked = state
            .revoke_principal("entra:tenant-001:client-002")
            .map_err(String::from)?;
        assert!(revoked);
        let denied = state.submit_event_batch(&principal, &batch, 1_010);
        assert!(matches!(denied, Err((StatusCode::FORBIDDEN, _))));
        Ok(())
    }

    #[tokio::test]
    async fn axum_loopback_http_render_and_event_routes_work_end_to_end() -> Result<(), String> {
        let state = ConnectorGatewayState::new();
        state
            .register_enrollment(sample_enrollment())
            .map_err(String::from)?;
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

        // 1. Test POST /v1/connector/render
        let spec = ObserverInstallationSpec {
            target_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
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
        let req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/render"))
            .header("content-type", "application/json")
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

        // 2. Test unauthenticated /v1/connector/events/cursor returns 401
        let unauth_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/events/cursor"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(r#"{"cluster_ref":"aks-private-01"}"#))
            .map_err(|e| e.to_string())?;
        let unauth_resp = client.request(unauth_req).await.map_err(|e| e.to_string())?;
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 3. Test authenticated /v1/connector/events/cursor returns 200
        let auth_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/connector/events/cursor"))
            .header("content-type", "application/json")
            .header(HEADER_WORKLOAD_PRINCIPAL, "entra:tenant-001:client-002")
            .body(axum::body::Body::from(r#"{"cluster_ref":"aks-private-01"}"#))
            .map_err(|e| e.to_string())?;
        let auth_resp = client.request(auth_req).await.map_err(|e| e.to_string())?;
        assert_eq!(auth_resp.status(), StatusCode::OK);

        server_handle.abort();
        Ok(())
    }
}
