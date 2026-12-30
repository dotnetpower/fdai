// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    is_safe_hcl_identifier, ConfiguredDeploymentPlan, RuntimeClusterTopologyInput,
    RuntimeDeploymentSelection, MAX_PLANS_STORED,
};
use fdai_domain_core::aks_outbound_connector::{
    configure_runtime_deployment, recommend_runtime_deployment_options,
    verify_configured_deployment_plan,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, Path as AxumPath, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, RwLock};

pub const MAX_PROVISIONING_INPUT_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_PROVISIONING_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

#[derive(Clone, Default)]
pub struct ProvisioningRouteState {
    operator_token: Arc<Option<String>>,
    plans: Arc<RwLock<BTreeMap<String, ConfiguredDeploymentPlan>>>,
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
            plans: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }

    pub fn with_token(token: String) -> Result<Self, &'static str> {
        if token.len() < 16 {
            return Err("provisioning operator token must be at least 16 bytes");
        }
        Ok(Self {
            operator_token: Arc::new(Some(token)),
            plans: Arc::new(RwLock::new(BTreeMap::new())),
        })
    }

    pub fn store_plan(
        &self,
        plan: ConfiguredDeploymentPlan,
    ) -> Result<(), (StatusCode, &'static str)> {
        if !is_safe_hcl_identifier(&plan.cluster_ref) {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref"));
        }
        let mut guard = self
            .plans
            .write()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "provisioning plan store unavailable"))?;
        if !guard.contains_key(&plan.cluster_ref) && guard.len() >= MAX_PLANS_STORED {
            return Err((
                StatusCode::INSUFFICIENT_STORAGE,
                "provisioning plan store capacity reached",
            ));
        }
        guard.insert(plan.cluster_ref.clone(), plan);
        Ok(())
    }

    #[must_use]
    pub fn get_plan(&self, cluster_ref: &str) -> Option<ConfiguredDeploymentPlan> {
        self.plans.read().ok().and_then(|g| g.get(cluster_ref).cloned())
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
    use std::io::Read;
    let p = Path::new(path);
    let link_meta = std::fs::symlink_metadata(p)
        .map_err(|e| format!("failed to inspect '{path}': {e}"))?;
    if !link_meta.file_type().is_file() {
        return Err(format!("refusing to read symlink or non-regular file '{path}'"));
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .open(p)
        .map_err(|e| format!("failed to open '{path}': {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed to stat open handle '{path}': {e}"))?;
    if !meta.file_type().is_file() || meta.len() > MAX_PROVISIONING_INPUT_BYTES {
        return Err(format!(
            "input file '{path}' is non-regular or exceeds MAX_PROVISIONING_INPUT_BYTES ({MAX_PROVISIONING_INPUT_BYTES})"
        ));
    }
    let mut raw = String::new();
    file.take(MAX_PROVISIONING_INPUT_BYTES + 1)
        .read_to_string(&mut raw)
        .map_err(|e| format!("failed to read '{path}': {e}"))?;
    if (raw.len() as u64) > MAX_PROVISIONING_INPUT_BYTES {
        return Err(format!(
            "input file '{path}' exceeded MAX_PROVISIONING_INPUT_BYTES during read"
        ));
    }
    serde_json::from_str(&raw).map_err(|e| format!("failed to parse JSON from '{path}': {e}"))
}

fn ensure_private_directory(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        let meta = std::fs::symlink_metadata(dir)
            .map_err(|e| format!("failed to inspect dir '{}': {e}", dir.display()))?;
        if !meta.file_type().is_dir() {
            return Err(format!(
                "refusing to use symlink or non-directory '{}'",
                dir.display()
            ));
        }
    } else {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("failed to create dir '{}': {e}", dir.display()))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("failed to set 0700 on '{}': {e}", dir.display()))?;
    }
    Ok(())
}

fn write_private_regular_file(path: &Path, content: &[u8]) -> Result<(), String> {
    if path.exists() {
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| format!("failed to inspect '{}': {e}", path.display()))?;
        if !meta.file_type().is_file() {
            return Err(format!(
                "refusing to overwrite symlink or non-regular file '{}'",
                path.display()
            ));
        }
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true).mode(0o600);
        let mut file = opts
            .open(path)
            .map_err(|e| format!("failed to open '{}' for write: {e}", path.display()))?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("failed to enforce 0600 on '{}': {e}", path.display()))?;
        file.write_all(content)
            .map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        // fdai-ignore: fdai-ql/rust-toctou-race reason=the file is in a folder that belongs to the user who runs this
        std::fs::write(path, content)
            .map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
    }
    Ok(())
}

/// Export verified Kubernetes manifests and supporting Terraform HCL to a safe non-symlink directory.
pub fn export_verified_bundle(
    plan: &ConfiguredDeploymentPlan,
    topology: &RuntimeClusterTopologyInput,
    out_dir: &str,
) -> Result<String, String> {
    verify_configured_deployment_plan(plan, topology).map_err(String::from)?;
    if out_dir.contains("..") {
        return Err(String::from("output directory must not contain '..'"));
    }
    let root = Path::new(out_dir);
    ensure_private_directory(root)?;
    let k8s_dir = root.join("k8s");
    let tf_dir = root.join("terraform");
    ensure_private_directory(&k8s_dir)?;
    ensure_private_directory(&tf_dir)?;

    let manifests_json = serde_json::to_string_pretty(&plan.observer_bundle.documents)
        .map_err(|e| format!("serialize manifests failed: {e}"))?;
    let plan_json = serde_json::to_string_pretty(plan)
        .map_err(|e| format!("serialize plan failed: {e}"))?;

    write_private_regular_file(&k8s_dir.join("observer-manifests.json"), manifests_json.as_bytes())?;
    write_private_regular_file(
        &tf_dir.join("supporting-resources.tf"),
        plan.terraform_hcl_plan.as_bytes(),
    )?;
    write_private_regular_file(&root.join("deployment-plan.json"), plan_json.as_bytes())?;

    serde_json::to_string_pretty(&json!({
        "exported": true,
        "output_dir": out_dir,
        "plan_digest": plan.plan_digest,
        "ready_for_cluster_apply": plan.ready_for_cluster_apply,
        "execution_authority": false
    }))
    .map_err(|e| e.to_string())
}

/// Handle `fdai-deployment-cli provision aks-observer <recommend|configure|verify-plan|export-bundle> ...`.
pub fn run_provision_aks_observer_cli(args: &[String]) -> Result<String, String> {
    let Some(action) = args.first().map(String::as_str) else {
        return Err(String::from(
            "usage: fdai-deployment-cli provision aks-observer <recommend <topology.json> | configure <topology.json> <selection.json> | verify-plan <topology.json> <plan.json> | export-bundle <topology.json> <plan.json> <out-dir>>",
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
        "verify-plan" => {
            let topo_path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let plan_path = args.get(2).ok_or_else(|| String::from("missing <plan.json>"))?;
            let topo: RuntimeClusterTopologyInput = read_regular_json_file(topo_path)?;
            let plan: ConfiguredDeploymentPlan = read_regular_json_file(plan_path)?;
            verify_configured_deployment_plan(&plan, &topo).map_err(String::from)?;
            serde_json::to_string_pretty(&json!({
                "verified": true,
                "plan_digest": plan.plan_digest,
                "ready_for_cluster_apply": plan.ready_for_cluster_apply,
                "pending_binding_fields": plan.pending_binding_fields,
                "execution_authority": false
            }))
            .map_err(|e| e.to_string())
        }
        "export-bundle" => {
            let topo_path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let plan_path = args.get(2).ok_or_else(|| String::from("missing <plan.json>"))?;
            let out_dir = args.get(3).ok_or_else(|| String::from("missing <out-dir>"))?;
            let topo: RuntimeClusterTopologyInput = read_regular_json_file(topo_path)?;
            let plan: ConfiguredDeploymentPlan = read_regular_json_file(plan_path)?;
            export_verified_bundle(&plan, &topo, out_dir)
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
        Ok(plan) => {
            if let Err((code, msg)) = state.store_plan(plan.clone()) {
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

async fn handle_provision_get_plan(
    State(state): State<ProvisioningRouteState>,
    headers: HeaderMap,
    AxumPath(cluster_ref): AxumPath<String>,
) -> impl IntoResponse {
    if let Err((code, msg)) = verify_provisioning_auth(&headers, state.operator_token.as_deref()) {
        return (code, Json(json!({ "error": msg, "execution_authority": false })));
    }
    if !is_safe_hcl_identifier(&cluster_ref) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid cluster_ref", "execution_authority": false })),
        );
    }
    match state.get_plan(&cluster_ref) {
        Some(plan) => (StatusCode::OK, Json(json!(plan))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no configured provisioning plan found", "execution_authority": false })),
        ),
    }
}

async fn handle_provision_verify_plan(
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
    let Some(plan_val) = payload.get("plan") else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "plan field is required", "execution_authority": false })),
        );
    };
    let Ok(topology) = serde_json::from_value::<RuntimeClusterTopologyInput>(topo_val.clone())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid topology payload", "execution_authority": false })),
        );
    };
    let Ok(plan) = serde_json::from_value::<ConfiguredDeploymentPlan>(plan_val.clone()) else {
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

/// Build authenticated Axum routes for provisioning-stage AKS observer recommendation & configuration.
pub fn build_provisioning_aks_observer_routes(state: ProvisioningRouteState) -> Router {
    Router::new()
        .route("/v1/provisioning/aks-observer/recommend", post(handle_provision_recommend))
        .route("/v1/provisioning/aks-observer/configure", post(handle_provision_configure))
        .route("/v1/provisioning/aks-observer/verify-plan", post(handle_provision_verify_plan))
        .route("/v1/provisioning/aks-observer/plans/{cluster_ref}", get(handle_provision_get_plan))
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
            cilium_l7_policy_enabled: false,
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

        // 4. Readback stored plan via GET /v1/provisioning/aks-observer/plans/{cluster_ref}
        let get_req = Request::builder()
            .method("GET")
            .uri(format!(
                "http://{addr}/v1/provisioning/aks-observer/plans/{}",
                topo.cluster_ref
            ))
            .header(HEADER_OPERATOR_TOKEN, TEST_TOKEN)
            .body(axum::body::Body::empty())
            .map_err(|e| e.to_string())?;
        let get_resp = client.request(get_req).await.map_err(|e| e.to_string())?;
        assert_eq!(get_resp.status(), StatusCode::OK);

        // 5. Independent verify-plan accepts unmodified plan and rejects tampered plan
        let verify_ok_bytes = serde_json::to_vec(&json!({
            "topology": topo,
            "plan": plan_json,
        }))
        .map_err(|e| e.to_string())?;
        let verify_ok_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/provisioning/aks-observer/verify-plan"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_TOKEN)
            .body(axum::body::Body::from(verify_ok_bytes))
            .map_err(|e| e.to_string())?;
        let verify_ok_resp = client.request(verify_ok_req).await.map_err(|e| e.to_string())?;
        assert_eq!(verify_ok_resp.status(), StatusCode::OK);

        let mut tampered_plan = plan_json;
        if let Some(obj) = tampered_plan.as_object_mut() {
            obj.insert(
                String::from("terraform_hcl_plan"),
                json!("role_definition_name = \"Owner\""),
            );
        }
        let verify_bad_bytes = serde_json::to_vec(&json!({
            "topology": topo,
            "plan": tampered_plan,
        }))
        .map_err(|e| e.to_string())?;
        let verify_bad_req = Request::builder()
            .method("POST")
            .uri(format!("http://{addr}/v1/provisioning/aks-observer/verify-plan"))
            .header("content-type", "application/json")
            .header(HEADER_OPERATOR_TOKEN, TEST_TOKEN)
            .body(axum::body::Body::from(verify_bad_bytes))
            .map_err(|e| e.to_string())?;
        let verify_bad_resp = client
            .request(verify_bad_req)
            .await
            .map_err(|e| e.to_string())?;
        assert_eq!(verify_bad_resp.status(), StatusCode::BAD_REQUEST);

        server_handle.abort();
        Ok(())
    }
}
