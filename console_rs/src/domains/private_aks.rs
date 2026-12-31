// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Private AKS Outbound Connector Console v1 REST API (`/api/v1/operations/private-aks/*`).
//!
//! Integrated inline under the existing `Operations` domain (zero 9th rail menu).
//! Surfaces live `private_cluster_enabled = true` AKS clusters from PostgreSQL, lets
//! operators pick deployment channels/options and supporting Azure resource provisioning,
//! and submits verified SHA-256-sealed HIL approval tickets into `/operations/hil-queue`.
#![deny(clippy::all)]

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_contracts::aks_outbound_connector::{
    ConfiguredDeploymentPlan, RuntimeClusterTopologyInput,
};
use fdai_domain_core::aks_outbound_connector::verify_configured_deployment_plan;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    repos::private_aks::{self, PrivateAksConfigureRequest},
    AppState,
};

const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

fn json_no_store(status: StatusCode, payload: Value) -> Response {
    fdai_http_runtime::json_no_store(status, payload)
}

#[derive(Debug, Deserialize)]
struct VerifyPlanBody {
    topology: RuntimeClusterTopologyInput,
    plan: ConfiguredDeploymentPlan,
}

async fn api_private_aks_proposals(State(state): State<AppState>) -> Response {
    let payload = private_aks::fetch_private_aks_proposals(&state.db).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_private_aks_configure(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PrivateAksConfigureRequest>,
) -> Response {
    let policy = if req.immediate_owner_approve {
        crate::mutation_auth::MutationAuthPolicy::owner_write()
    } else {
        crate::mutation_auth::MutationAuthPolicy::operator_write()
    };
    let actor = match crate::mutation_auth::verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        policy,
    )
    .await
    {
        Ok(a) => a,
        Err((status, code)) => {
            return json_no_store(
                status,
                json!({ "error": code, "execution_authority": false }),
            );
        }
    };
    match private_aks::configure_and_submit_private_aks_hil(
        &state.db,
        &state.workspace_root,
        &state.private_aks_jobs,
        &req,
        &actor,
    )
    .await
    {
        Ok(body) => json_no_store(StatusCode::CREATED, body),
        Err(msg) => {
            let status = if msg.contains("already running") || msg.contains("이미 실행 중입니다") {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            json_no_store(
                status,
                json!({ "error": msg, "execution_authority": false }),
            )
        }
    }
}

async fn api_operations_active_jobs(State(state): State<AppState>) -> Response {
    let payload =
        private_aks::fetch_active_operations_jobs(&state.db, &state.private_aks_jobs).await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_private_aks_job_status(
    State(state): State<AppState>,
    Path(cluster_ref): Path<String>,
) -> Response {
    let payload =
        private_aks::fetch_private_aks_job_status(&state.db, &state.private_aks_jobs, &cluster_ref)
            .await;
    json_no_store(StatusCode::OK, payload)
}

async fn api_private_aks_job_cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(cluster_ref): Path<String>,
) -> Response {
    let actor = match crate::mutation_auth::verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        crate::mutation_auth::MutationAuthPolicy::operator_write(),
    )
    .await
    {
        Ok(actor) => actor,
        Err((status, code)) => {
            return json_no_store(
                status,
                json!({
                    "cluster_ref": cluster_ref,
                    "cancel_requested": false,
                    "error": code,
                    "execution_authority": false,
                }),
            );
        }
    };
    let cancelled = private_aks::cancel_private_aks_job(&state.db, &state.private_aks_jobs, &cluster_ref).await;
    if cancelled {
        state.db.note_person_action(&actor, "aks_observer.cancel", &cluster_ref).await;
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "cluster_ref": cluster_ref,
            "cancel_requested": cancelled,
        }),
    )
}

async fn api_private_aks_verify_plan(Json(body): Json<VerifyPlanBody>) -> Response {
    match verify_configured_deployment_plan(&body.plan, &body.topology) {
        Ok(()) => json_no_store(
            StatusCode::OK,
            json!({
                "verified": true,
                "plan_digest": body.plan.plan_digest,
                "ready_for_cluster_apply": body.plan.ready_for_cluster_apply,
                "pending_binding_fields": body.plan.pending_binding_fields,
                "execution_authority": false,
            }),
        ),
        Err(msg) => json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "verified": false, "error": msg, "execution_authority": false }),
        ),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/operations/private-aks/proposals",
            get(api_private_aks_proposals),
        )
        .route(
            "/api/v1/operations/private-aks/configure",
            post(api_private_aks_configure),
        )
        .route(
            "/api/v1/operations/private-aks/verify-plan",
            post(api_private_aks_verify_plan),
        )
        .route(
            "/api/v1/operations/jobs/active",
            get(api_operations_active_jobs),
        )
        .route(
            "/api/v1/operations/private-aks/jobs/{cluster_ref}",
            get(api_private_aks_job_status),
        )
        .route(
            "/api/v1/operations/private-aks/jobs/{cluster_ref}/cancel",
            post(api_private_aks_job_cancel),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;
    use axum::{body::Body, http::Request};
    use fdai_contracts::aks_outbound_connector::RuntimeDeploymentSelection;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn offline_state() -> AppState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut state = AppState::from_repo_root(root, String::from("http://127.0.0.1:1"));
        state.db = DbHandle::from_dsn_opt(None, false);
        state
    }

    #[tokio::test]
    async fn private_aks_proposals_preserves_not_measured_when_offline() -> Result<(), String> {
        let app = router().with_state(offline_state());
        let req = Request::builder()
            .uri("/api/v1/operations/private-aks/proposals")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let val: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            val.get("measurement_status").and_then(Value::as_str),
            Some("not-measured")
        );
        Ok(())
    }

    #[tokio::test]
    async fn private_aks_configure_generates_sealed_plan_and_hil_ticket() -> Result<(), String> {
        let app = router().with_state(offline_state());
        let topo = RuntimeClusterTopologyInput {
            cluster_ref: String::from("aks-fdai-obstest-wus3"),
            target_ref: String::from("scope-1/resource-group/rg-test/providers/microsoft.containerservice/managedclusters/aks-fdai-obstest-wus3"),
            fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_tenant_id: String::from("00000000-0000-0000-0000-000000000002"),
            target_resource_group: String::from("rg-test"),
            target_cluster_name: String::from("aks-fdai-obstest-wus3"),
            location: String::from("westus3"),
            subscription_boundary: fdai_contracts::aks_outbound_connector::SubscriptionBoundary::SameSubscription,
            gateway_vnet_id: String::from("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
            gateway_vnet_cidrs: vec![String::from("10.42.0.0/16")],
            observer_vnet_id: Some(String::from("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-test/providers/Microsoft.Network/virtualNetworks/vnet-test")),
            observer_vnet_cidrs: vec![String::from("10.224.0.0/16")],
            vnets_peered: false,
            gitops_available: false,
            gitops_tool: None,
            existing_vnet_runner_available: false,
            run_command_policy_allowed: true,
            private_acr_available: false,
            private_acr_login_server: None,
            cni_data_plane: String::from("cilium"),
            cilium_l7_policy_enabled: false,
            oidc_workload_identity_enabled: false,
            observer_uami_client_id: None,
            oidc_issuer_url: None,
            has_user_node_pool: false,
            user_node_pool_scaled_to_zero: false,
            system_node_pool_tainted: false,
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-obstest"),
            observer_image: String::from("acrfdai.azurecr.io/fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.42.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("default")],
        };
        let req = PrivateAksConfigureRequest {
            topology: topo.clone(),
            selection: RuntimeDeploymentSelection {
                cluster_ref: topo.cluster_ref.clone(),
                selected_option_id: String::from("opt-managed-deployment-host"),
                approve_supporting_provisioning: true,
                approved_target_subscription_id: topo.target_subscription_id.clone(),
                ..RuntimeDeploymentSelection::default()
            },
            submit_hil_approval: true,
            immediate_owner_approve: false,
            owner_confirmation_reason: None,
            cluster_power_state: Some(String::from("Stopped")),
            execute_now: false,
            auto_start_stopped_cluster: true,
            apply_changes: true,
        };
        let body = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
        let req_http = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/configure")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req_http).await;
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let val: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(val.get("configured").and_then(Value::as_bool), Some(true));
        assert_eq!(
            val.get("hil_persisted").and_then(Value::as_bool),
            Some(false)
        );
        assert!(val
            .pointer("/plan/plan_digest")
            .and_then(Value::as_str)
            .is_some_and(|s| s.starts_with("sha256:")));
        Ok(())
    }

    #[tokio::test]
    async fn private_aks_configure_accepts_minimal_selection_without_static_secret_opt_in(
    ) -> Result<(), String> {
        let app = router().with_state(offline_state());
        let topo = RuntimeClusterTopologyInput {
            cluster_ref: String::from("aks-fdai-minimal-json"),
            target_ref: String::from("scope-1/resource-group/rg-test/providers/microsoft.containerservice/managedclusters/aks-fdai-minimal-json"),
            fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_tenant_id: String::from("00000000-0000-0000-0000-000000000002"),
            target_resource_group: String::from("rg-test"),
            target_cluster_name: String::from("aks-fdai-minimal-json"),
            location: String::from("westus3"),
            subscription_boundary: fdai_contracts::aks_outbound_connector::SubscriptionBoundary::SameSubscription,
            gateway_vnet_id: String::from("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
            gateway_vnet_cidrs: vec![String::from("10.42.0.0/16")],
            observer_vnet_id: Some(String::from("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-test/providers/Microsoft.Network/virtualNetworks/vnet-test")),
            observer_vnet_cidrs: vec![String::from("10.224.0.0/16")],
            vnets_peered: false,
            gitops_available: false,
            gitops_tool: None,
            existing_vnet_runner_available: false,
            run_command_policy_allowed: true,
            private_acr_available: false,
            private_acr_login_server: None,
            cni_data_plane: String::from("cilium"),
            cilium_l7_policy_enabled: false,
            oidc_workload_identity_enabled: false,
            observer_uami_client_id: None,
            oidc_issuer_url: None,
            has_user_node_pool: false,
            user_node_pool_scaled_to_zero: false,
            system_node_pool_tainted: false,
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-minimal"),
            observer_image: String::from("acrfdai.azurecr.io/fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.42.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("default")],
        };
        let raw_body = json!({
            "topology": topo,
            "selection": {
                "cluster_ref": "aks-fdai-minimal-json",
                "selected_option_id": "opt-managed-deployment-host",
                "approve_supporting_provisioning": true,
                "approved_target_subscription_id": "00000000-0000-0000-0000-000000000001",
            },
            "submit_hil_approval": true
        });
        let body = serde_json::to_vec(&raw_body).map_err(|e| e.to_string())?;
        let req_http = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/configure")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req_http).await;
        assert_eq!(resp.status(), StatusCode::CREATED);
        Ok(())
    }

    #[tokio::test]
    async fn private_aks_owner_immediate_approve_requires_reason_and_exports_bundle(
    ) -> Result<(), String> {
        let tmp_dir =
            std::env::temp_dir().join(format!("fdai-priv-aks-owner-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

        let mut state = offline_state();
        state.workspace_root = tmp_dir.clone();
        let jobs = state.private_aks_jobs.clone();
        let app = router().with_state(state);

        let topo = RuntimeClusterTopologyInput {
            cluster_ref: String::from("aks-owner-exec-test"),
            target_ref: String::from("scope-1/resource-group/rg-test/providers/microsoft.containerservice/managedclusters/aks-owner-exec-test"),
            fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_tenant_id: String::from("00000000-0000-0000-0000-000000000002"),
            target_resource_group: String::from("rg-test"),
            target_cluster_name: String::from("aks-owner-exec-test"),
            location: String::from("westus3"),
            subscription_boundary: fdai_contracts::aks_outbound_connector::SubscriptionBoundary::SameSubscription,
            gateway_vnet_id: String::from("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
            gateway_vnet_cidrs: vec![String::from("10.42.0.0/16")],
            observer_vnet_id: Some(String::from("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-test/providers/Microsoft.Network/virtualNetworks/vnet-test")),
            observer_vnet_cidrs: vec![String::from("10.224.0.0/16")],
            vnets_peered: false,
            gitops_available: false,
            gitops_tool: None,
            existing_vnet_runner_available: false,
            run_command_policy_allowed: true,
            private_acr_available: false,
            private_acr_login_server: None,
            cni_data_plane: String::from("cilium"),
            cilium_l7_policy_enabled: false,
            oidc_workload_identity_enabled: false,
            observer_uami_client_id: None,
            oidc_issuer_url: None,
            has_user_node_pool: false,
            user_node_pool_scaled_to_zero: false,
            system_node_pool_tainted: false,
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-owner"),
            observer_image: String::from("acrfdai.azurecr.io/fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.42.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("default")],
        };

        // 1) Empty confirmation reason must fail closed (400)
        let bad_req = json!({
            "topology": topo,
            "selection": {
                "cluster_ref": "aks-owner-exec-test",
                "selected_option_id": "opt-managed-deployment-host",
                "approve_supporting_provisioning": true,
                "approved_target_subscription_id": "00000000-0000-0000-0000-000000000001"
            },
            "immediate_owner_approve": true,
            "owner_confirmation_reason": "ok"
        });
        let req_bad = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/configure")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::to_vec(&bad_req).map_err(|e| e.to_string())?,
            ))
            .map_err(|e| e.to_string())?;
        let Ok(resp_bad) = app.clone().oneshot(req_bad).await;
        assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);

        // Without a place to store the approval, nothing starts.
        let mut run_req = bad_req.clone();
        run_req["owner_confirmation_reason"] = json!("the owner checked the plan");
        run_req["execute_now"] = json!(true);
        let req_run = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/configure")
            .header("content-type", "application/json")
            .body(Body::from(run_req.to_string()))
            .map_err(|e| e.to_string())?;
        let Ok(resp_run) = app.clone().oneshot(req_run).await;
        assert_eq!(resp_run.status(), StatusCode::BAD_REQUEST);
        let refused = resp_run.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
        let refused: Value = serde_json::from_slice(&refused).map_err(|e| e.to_string())?;
        let error = refused["error"].as_str().unwrap_or_default();
        assert!(error.starts_with("Nothing was started"), "{error}");
        assert!(jobs.list_all().is_empty());

        // 2) Valid owner confirmation exports bundle and preserves approver/executor separation
        let ok_req = json!({
            "topology": topo,
            "selection": {
                "cluster_ref": "aks-owner-exec-test",
                "selected_option_id": "opt-managed-deployment-host",
                "approve_supporting_provisioning": true,
                "approved_target_subscription_id": "00000000-0000-0000-0000-000000000001"
            },
            "immediate_owner_approve": true,
            "owner_confirmation_reason": "단일 관리자 확인 후 실행 번들 즉시 생성",
            "cluster_power_state": "Stopped"
        });
        let req_ok = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/configure")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::to_vec(&ok_req).map_err(|e| e.to_string())?,
            ))
            .map_err(|e| e.to_string())?;
        let Ok(resp_ok) = app.oneshot(req_ok).await;
        assert_eq!(resp_ok.status(), StatusCode::CREATED);
        let bytes = resp_ok
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let val: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(
            val.pointer("/execution/approver_executor_separated")
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            val.pointer("/execution/status").and_then(Value::as_str),
            Some("bundle_ready_cluster_stopped")
        );
        let bundle_dir = val
            .pointer("/execution/bundle_dir")
            .and_then(Value::as_str)
            .ok_or_else(|| String::from("missing bundle_dir"))?;
        assert!(std::path::Path::new(bundle_dir)
            .join("observer_manifests.yaml")
            .is_file());
        assert!(std::path::Path::new(bundle_dir)
            .join("supporting_infra.tf")
            .is_file());
        let _ = std::fs::remove_dir_all(&tmp_dir);
        Ok(())
    }

    #[tokio::test]
    async fn active_operations_jobs_endpoint_surfaces_live_registered_jobs() -> Result<(), String> {
        let state = offline_state();
        let spec = crate::repos::private_aks_executor::PrivateAksJobSpec {
            approval_id: String::from("aks-observer-active-1"),
            approved_by: String::from("local-console-operator"),
            approval_reason: String::from("관리자 확인 후 전역 모니터 테스트"),
            cluster_ref: String::from("aks-active-monitor"),
            cluster_name: String::from("aks-active-monitor"),
            resource_group: String::from("rg-test"),
            subscription_id: String::from("00000000-0000-0000-0000-00000000a060"),
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-active"),
            bundle_dir: std::path::PathBuf::from("/tmp/fdai-active-monitor"),
            files_written: vec![String::from("plan.json")],
            plan: ConfiguredDeploymentPlan::default(),
            auto_start_stopped_cluster: true,
            apply_changes: true,
        };
        let _ = state.private_aks_jobs.try_register_job(&spec)?;
        let app = router().with_state(state);
        let req = Request::builder()
            .uri("/api/v1/operations/jobs/active")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let val: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        assert_eq!(val.get("active_count").and_then(Value::as_u64), Some(1));
        assert_eq!(
            val.pointer("/jobs/0/cluster_ref").and_then(Value::as_str),
            Some("aks-active-monitor")
        );
        Ok(())
    }

    #[tokio::test]
    async fn private_aks_job_cancel_rejects_forged_bearer_and_cross_origin_csrf() -> Result<(), String> {
        let app = router().with_state(offline_state());

        let req_forged = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/jobs/aks-test/cancel")
            .header("authorization", "Bearer 12345678")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp_forged) = app.clone().oneshot(req_forged).await;
        assert_eq!(resp_forged.status(), StatusCode::UNAUTHORIZED);

        let req_csrf = Request::builder()
            .method("POST")
            .uri("/api/v1/operations/private-aks/jobs/aks-test/cancel")
            .header("origin", "https://evil.example")
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        let Ok(resp_csrf) = app.oneshot(req_csrf).await;
        assert_eq!(resp_csrf.status(), StatusCode::FORBIDDEN);
        Ok(())
    }
}
