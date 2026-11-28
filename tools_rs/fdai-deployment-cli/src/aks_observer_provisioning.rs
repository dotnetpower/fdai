//! Provisioning-stage AKS Private Cluster Outbound Observer recommendation & configuration.
//!
//! Enables operators during FDAI provisioning (CLI or HTTP API) to:
//! 1. Inspect observed target cluster topology (same-subscription, cross-subscription, or
//!    cross-tenant) and receive ranked deployment options + required supporting Azure resources.
//! 2. Select an eligible option with explicit overrides and subscription approval to produce a
//!    SHA-256-sealed deployment plan (`ConfiguredDeploymentPlan`) containing verified Kubernetes
//!    manifests, minimal-privilege Terraform HCL, rollout steps, and rollback steps.
//!
//! Never executes Azure or Kubernetes mutations directly (`execution_authority=false`).
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    RuntimeClusterTopologyInput, RuntimeDeploymentSelection,
};
use fdai_domain_core::aks_outbound_connector::{
    configure_runtime_deployment, recommend_runtime_deployment_options,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::serde_json::{self, json, Value};
use std::path::Path;
use std::sync::Arc;

pub const MAX_PROVISIONING_INPUT_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_PROVISIONING_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

#[derive(Clone, Default)]
pub struct ProvisioningRouteState {
    operator_token: Arc<Option<String>>,
}

impl ProvisioningRouteState {
    #[must_use]
    pub fn from_env() -> Self {
        let token = std::env::var("FDAI_PROVISIONING_OPERATOR_TOKEN")
            .ok()
            .or_else(|| std::env::var("FDAI_CONNECTOR_OPERATOR_TOKEN").ok())
            .filter(|v| v.len() >= 16);
        Self {
            operator_token: Arc::new(token),
        }
    }

    pub fn with_token(token: String) -> Result<Self, &'static str> {
        if token.len() < 16 {
            return Err("provisioning operator token must be at least 16 bytes");
        }
        Ok(Self {
            operator_token: Arc::new(Some(token)),
        })
    }
}

fn verify_provisioning_auth(
    headers: &HeaderMap,
    expected: Option<&str>,
) -> Result<(), (StatusCode, &'static str)> {
    let Some(secret) = expected.filter(|t| t.len() >= 16) else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "provisioning operator authentication not configured (fail-closed)",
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
    if !constant_time_eq_str(candidate, secret) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "valid provisioning operator token required",
        ));
    }
    Ok(())
}

fn read_regular_json_file<T: fdai_http_runtime::serde::de::DeserializeOwned>(
    path: &str,
) -> Result<T, String> {
    let p = Path::new(path);
    let meta = std::fs::symlink_metadata(p)
        .map_err(|e| format!("failed to inspect '{path}': {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("refusing to read symlink or non-regular file '{path}'"));
    }
    if meta.len() > MAX_PROVISIONING_INPUT_BYTES {
        return Err(format!(
            "input file '{path}' exceeds MAX_PROVISIONING_INPUT_BYTES ({MAX_PROVISIONING_INPUT_BYTES})"
        ));
    }
    let raw = std::fs::read_to_string(p)
        .map_err(|e| format!("failed to read '{path}': {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("failed to parse JSON from '{path}': {e}"))
}

/// Handle `fdai-deployment-cli provision aks-observer <recommend|configure> ...`.
pub fn run_provision_aks_observer_cli(args: &[String]) -> Result<String, String> {
    let Some(action) = args.first().map(String::as_str) else {
        return Err(String::from(
            "usage: fdai-deployment-cli provision aks-observer <recommend <topology.json> | configure <topology.json> <selection.json>>",
        ));
    };
    match action {
        "recommend" => {
            let topo_path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let topo: RuntimeClusterTopologyInput = read_regular_json_file(topo_path)?;
            let rec = recommend_runtime_deployment_options(&topo).map_err(String::from)?;
            serde_json::to_string_pretty(&rec).map_err(|e| e.to_string())
        }
        "configure" => {
            let topo_path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let sel_path = args.get(2).ok_or_else(|| String::from("missing <selection.json>"))?;
            let topo: RuntimeClusterTopologyInput = read_regular_json_file(topo_path)?;
            let sel: RuntimeDeploymentSelection = read_regular_json_file(sel_path)?;
            let plan = configure_runtime_deployment(&topo, &sel).map_err(String::from)?;
            serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())
        }
        other => Err(format!("unknown aks-observer provisioning action '{other}'")),
    }
}

async fn handle_provision_recommend(
    State(state): State<ProvisioningRouteState>,
    headers: HeaderMap,
    Json(input): Json<RuntimeClusterTopologyInput>,
) -> impl IntoResponse {
    if let Err((code, msg)) = verify_provisioning_auth(&headers, state.operator_token.as_deref()) {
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

async fn handle_provision_configure(
    State(state): State<ProvisioningRouteState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Err((code, msg)) = verify_provisioning_auth(&headers, state.operator_token.as_deref()) {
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
    let Ok(topology) = serde_json::from_value::<RuntimeClusterTopologyInput>(topo_val.clone())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid topology payload", "execution_authority": false })),
        );
    };
    let Ok(selection) = serde_json::from_value::<RuntimeDeploymentSelection>(sel_val.clone())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid selection payload", "execution_authority": false })),
        );
    };
    match configure_runtime_deployment(&topology, &selection) {
        Ok(plan) => (StatusCode::CREATED, Json(json!(plan))),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": msg, "execution_authority": false })),
        ),
    }
}

/// Build authenticated Axum routes for provisioning-stage AKS observer recommendation & configuration.
pub fn build_provisioning_aks_observer_routes(state: ProvisioningRouteState) -> Router {
    Router::new()
        .route("/v1/provisioning/aks-observer/recommend", post(handle_provision_recommend))
        .route("/v1/provisioning/aks-observer/configure", post(handle_provision_configure))
        .layer(DefaultBodyLimit::max(MAX_PROVISIONING_BODY_BYTES))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::aks_outbound_connector::SubscriptionBoundary;
    use fdai_http_runtime::axum;
    use fdai_http_runtime::http_body_util::BodyExt;
    use fdai_http_runtime::hyper::Request;

    const TEST_TOKEN: &str = "prov-operator-test-token-32bytes";

    fn sample_topology() -> RuntimeClusterTopologyInput {
        RuntimeClusterTopologyInput {
            cluster_ref: String::from("aks-cross-sub-01"),
            target_ref: String::from("aks://sub-2/rg-app/aks-cross-sub-01"),
            fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_subscription_id: String::from("00000000-0000-0000-0000-000000000002"),
            target_tenant_id: String::from("00000000-0000-0000-0000-000000000aaa"),
            target_resource_group: String::from("rg-app"),
            target_cluster_name: String::from("aks-cross-sub-01"),
            location: String::from("koreacentral"),
            subscription_boundary: SubscriptionBoundary::CrossSubscriptionSameTenant,
            gateway_vnet_id: String::from("/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
            gateway_vnet_cidrs: vec![String::from("10.10.0.0/16")],
            observer_vnet_id: Some(String::from("/subscriptions/sub-2/resourceGroups/rg-app/providers/Microsoft.Network/virtualNetworks/vnet-app")),
            observer_vnet_cidrs: vec![String::from("10.20.0.0/16")],
            vnets_peered: false,
            gitops_available: true,
            gitops_tool: Some(String::from("Flux v2")),
            existing_vnet_runner_available: true,
            run_command_policy_allowed: false,
            private_acr_available: true,
            private_acr_login_server: Some(String::from("acrapp.azurecr.io")),
            cni_data_plane: String::from("cilium"),
            oidc_workload_identity_enabled: true,
            observer_uami_client_id: None,
            oidc_issuer_url: Some(String::from("https://koreacentral.oic.prod-aks.azure.com/0001/0002/")),
            has_user_node_pool: true,
            user_node_pool_scaled_to_zero: false,
            system_node_pool_tainted: true,
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-app"),
            observer_image: String::from("acrapp.azurecr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.240.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("payments")],
        }
    }

    #[tokio::test]
    async fn provisioning_http_routes_recommend_and_configure_cross_subscription(
    ) -> Result<(), String> {
        let state = ProvisioningRouteState::with_token(String::from(TEST_TOKEN))
            .map_err(String::from)?;
        let app = build_provisioning_aks_observer_routes(state);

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

        let topo = sample_topology();
        let topo_bytes = serde_json::to_vec(&topo).map_err(|e| e.to_string())?;

        // 1. Unauthenticated recommend fails closed with 401
        let unauth = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/provisioning/aks-observer/recommend"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(topo_bytes.clone()))
            .map_err(|e| e.to_string())?;
        let unauth_resp = client.request(unauth).await.map_err(|e| e.to_string())?;
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Authenticated recommend returns opt-gitops-pull + private_link_service
        let rec_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/provisioning/aks-observer/recommend"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_TOKEN)
            .body(axum::body::Body::from(topo_bytes))
            .map_err(|e| e.to_string())?;
        let rec_resp = client.request(rec_req).await.map_err(|e| e.to_string())?;
        assert_eq!(rec_resp.status(), StatusCode::OK);
        let rec_body = rec_resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let rec_json: Value = serde_json::from_slice(&rec_body).map_err(|e| e.to_string())?;
        assert_eq!(
            rec_json.get("recommended_option_id").and_then(Value::as_str),
            Some("opt-gitops-pull")
        );

        // 3. Configure user selection with supporting resource approval returns 201 + SHA-256 plan_digest
        let selection = RuntimeDeploymentSelection {
            cluster_ref: topo.cluster_ref.clone(),
            selected_option_id: String::from("opt-gitops-pull"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: topo.target_subscription_id.clone(),
            ..RuntimeDeploymentSelection::default()
        };
        let cfg_bytes = serde_json::to_vec(&json!({
            "topology": topo,
            "selection": selection,
        }))
        .map_err(|e| e.to_string())?;
        let cfg_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/provisioning/aks-observer/configure"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_TOKEN)
            .body(axum::body::Body::from(cfg_bytes))
            .map_err(|e| e.to_string())?;
        let cfg_resp = client.request(cfg_req).await.map_err(|e| e.to_string())?;
        assert_eq!(cfg_resp.status(), StatusCode::CREATED);
        let cfg_body = cfg_resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let plan_json: Value = serde_json::from_slice(&cfg_body).map_err(|e| e.to_string())?;
        assert!(plan_json
            .get("plan_digest")
            .and_then(Value::as_str)
            .is_some_and(|s| s.starts_with("sha256:")));
        assert_eq!(
            plan_json
                .get("execution_authority")
                .and_then(Value::as_bool),
            Some(false)
        );

        server_handle.abort();
        Ok(())
    }
}
