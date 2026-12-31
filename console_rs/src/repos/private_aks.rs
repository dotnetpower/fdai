// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live PostgreSQL repository for Private AKS Outbound Connector discovery, recommendation,
//! operator configuration, and audited HIL approval submission in Console v1.
//!
//! Reads real `ontology_resource` rows (`private_cluster_enabled = true`) and `state_kv` records
//! without fabricating health or mutating clusters (`execution_authority = false`).
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use fdai_contracts::aks_outbound_connector::{
    ConfiguredDeploymentPlan, RuntimeClusterTopologyInput, RuntimeDeploymentSelection,
    SubscriptionBoundary,
};
use fdai_domain_core::aks_outbound_connector::{
    configure_runtime_deployment, recommend_runtime_deployment_options,
    verify_configured_deployment_plan,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::{cell_str, DbHandle};
use crate::running_jobs::{ask_to_stop, saved_jobs, RunningJob, Which};
use crate::repos::private_aks_executor::{
    extract_acr_name, is_placeholder_observer_image, job_to_value, new_job_id, PrivateAksJobRecord, PrivateAksJobRegistry, PrivateAksJobSpec,
    EXECUTOR_IDENTITY,
};

/// Offered when no usable image is known. The executor and the operator can tell it from a real one.
const PLACEHOLDER_IMAGE_PATH: &str =
    "fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PrivateAksConfigureRequest {
    pub topology: RuntimeClusterTopologyInput,
    pub selection: RuntimeDeploymentSelection,
    #[serde(default = "default_true")]
    pub submit_hil_approval: bool,
    /// Single-operator / Owner immediate approval & verified bundle execution dispatch.
    /// Requires explicit confirmation text (`owner_confirmation_reason`, >= 5 chars);
    /// preserves distinct human approver vs executor identities and 2-phase audit trail.
    #[serde(default)]
    pub immediate_owner_approve: bool,
    #[serde(default)]
    pub owner_confirmation_reason: Option<String>,
    #[serde(default)]
    pub cluster_power_state: Option<String>,
    /// When true alongside `immediate_owner_approve`, FDAI runs the 5-step autonomous executor
    /// asynchronously using the logged-in Azure/Terraform CLI and streams step progress.
    #[serde(default)]
    pub execute_now: bool,
    #[serde(default = "default_true")]
    pub auto_start_stopped_cluster: bool,
    #[serde(default = "default_true")]
    pub apply_changes: bool,
}

const fn default_true() -> bool {
    true
}

fn write_restricted_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to write symlink path: {}",
                path.display()
            ));
        }
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    file.write_all(contents)
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("failed to set 0600 on {}: {e}", path.display()))?;
    }
    Ok(())
}

fn export_verified_execution_bundle(
    repo_root: &Path,
    plan: &ConfiguredDeploymentPlan,
) -> Result<(String, Vec<String>), String> {
    let safe_ref = sanitize_cluster_ref(&plan.cluster_ref);
    let base_dir = repo_root.join(".fdai").join("private-aks-bundles");
    let bundle_dir = base_dir.join(&safe_ref);
    fs::create_dir_all(&bundle_dir)
        .map_err(|e| format!("failed to create bundle dir {}: {e}", bundle_dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bundle_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("failed to set 0700 on {}: {e}", bundle_dir.display()))?;
    }

    let plan_json = serde_json::to_string_pretty(plan).map_err(|e| e.to_string())?;
    let mut written = Vec::new();

    let plan_path = bundle_dir.join("plan.json");
    write_restricted_file(&plan_path, plan_json.as_bytes())?;
    written.push(String::from("plan.json"));

    let tf_path = bundle_dir.join("supporting_infra.tf");
    write_restricted_file(&tf_path, plan.terraform_hcl_plan.as_bytes())?;
    written.push(String::from("supporting_infra.tf"));

    let mut manifests_yaml = String::new();
    for (idx, doc) in plan.observer_bundle.documents.iter().enumerate() {
        if idx > 0 {
            manifests_yaml.push_str("\n---\n");
        }
        let doc_str = serde_json::to_string_pretty(doc).map_err(|e| e.to_string())?;
        manifests_yaml.push_str(&doc_str);
    }
    let yaml_path = bundle_dir.join("observer_manifests.yaml");
    write_restricted_file(&yaml_path, manifests_yaml.as_bytes())?;
    written.push(String::from("observer_manifests.yaml"));

    let digest_txt = format!(
        "plan_digest={}\nmanifest_digest={}\nrecipe_digest={}\nready_for_cluster_apply={}\n",
        plan.plan_digest,
        plan.observer_bundle.manifest_digest,
        plan.observer_bundle.recipe_digest,
        plan.ready_for_cluster_apply,
    );
    let digest_path = bundle_dir.join("digests.txt");
    write_restricted_file(&digest_path, digest_txt.as_bytes())?;
    written.push(String::from("digests.txt"));

    Ok((bundle_dir.to_string_lossy().to_string(), written))
}

fn parse_json(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

fn s_ptr<'a>(v: &'a Value, ptr: &str) -> &'a str {
    v.pointer(ptr).and_then(Value::as_str).unwrap_or("").trim()
}

fn sanitize_cluster_ref(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        String::from("aks-private-cluster")
    } else {
        trimmed.chars().take(63).collect()
    }
}

fn make_observer_name(cluster_name: &str) -> String {
    let mut slug = String::new();
    for ch in cluster_name.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            slug.push(ch);
        } else if ch.is_ascii_uppercase() {
            slug.push(ch.to_ascii_lowercase());
        } else {
            slug.push('-');
        }
    }
    let cleaned = slug.trim_matches('-');
    let suffix: String = cleaned.chars().take(30).collect();
    let suffix = suffix.trim_end_matches('-');
    if suffix.is_empty() {
        String::from("fdai-observer-aks")
    } else {
        format!("fdai-observer-{suffix}")
    }
}

/// Where observers send to. The installer sets it together with the relay of this Console; without it
/// the plan keeps a placeholder that the operator replaces.
struct ObserverGateway {
    origin: String,
    host: String,
    port: u16,
    cidrs: Vec<String>,
}

impl ObserverGateway {
    fn from_env() -> Self {
        let cidrs = std::env::var("FDAI_OBSERVER_GATEWAY_CIDRS").unwrap_or_default();
        Self::new(crate::domains::aks_observers::gateway_origin(), &cidrs)
    }

    fn new(origin: Option<String>, cidrs: &str) -> Self {
        let configured = origin.is_some();
        let origin =
            origin.unwrap_or_else(|| String::from("https://connector-gw.internal.fdai.local:8443"));
        let address = origin.trim_start_matches("https://");
        let (host, port) = address
            .rsplit_once(':')
            .and_then(|(host, port)| Some((host, port.parse().ok()?)))
            .unwrap_or((address, 443));
        Self {
            host: String::from(host),
            port,
            cidrs: if configured {
                cidrs.split(',').map(str::trim).filter(|c| !c.is_empty()).map(String::from).collect()
            } else {
                vec![String::from("10.42.10.0/24")]
            },
            origin: origin.clone(),
        }
    }
}

/// Image for new observers and the registry that holds it. `candidates` come in order of preference:
/// what an operator set, then the installed Core image, which carries the observer. Without them the
/// digest that an earlier deployment verified in the discovered registry is used.
fn observer_image(
    candidates: [Option<String>; 2],
    discovered_registry: Option<&str>,
    verified: &BTreeMap<String, String>,
) -> (String, Option<String>) {
    let known = candidates
        .into_iter()
        .flatten()
        .map(|image| image.trim().to_string())
        .find(|image| !is_placeholder_observer_image(image))
        .or_else(|| verified.get(discovered_registry?).cloned());
    match known {
        Some(image) => {
            let registry = extract_acr_name(&image).map(|(_, login_server)| login_server);
            (image, registry.or_else(|| discovered_registry.map(String::from)))
        }
        None => (
            format!("{}/{PLACEHOLDER_IMAGE_PATH}", discovered_registry.unwrap_or("acrfdai.azurecr.io")),
            discovered_registry.map(String::from),
        ),
    }
}

/// Discover all Private AKS clusters from live `ontology_resource` and compute runtime recommendations.
pub async fn fetch_private_aks_proposals(db: &DbHandle) -> Value {
    let clusters_sql = "SELECT id, properties::text FROM ontology_resource \
                        WHERE object_type = 'Resource' AND properties->>'type' = 'kubernetes-cluster' \
                          AND LOWER(COALESCE(properties->'properties'->>'private_cluster_enabled', \
                              properties->'properties'->'properties'->'apiServerAccessProfile'->>'enablePrivateCluster', \
                              'false')) = 'true' \
                        ORDER BY id LIMIT 32";
    let pools_sql = "SELECT id, properties::text FROM ontology_resource \
                     WHERE object_type = 'Resource' AND properties->>'type' = 'kubernetes-node-pool' \
                     ORDER BY id LIMIT 128";
    let acr_sql =
        "SELECT id, properties->>'name', properties->'properties'->'properties'->>'loginServer' \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' AND properties->>'type' = 'container-registry' \
                   ORDER BY id LIMIT 32";
    let kv_sql = "SELECT key, value::text, \
                  to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv \
                  WHERE key LIKE 'observer-deployment:%' OR key LIKE 'hil_park:aks-observer-%' \
                  ORDER BY updated_at DESC LIMIT 64";

    let (Ok(cl_res), pools_res, acr_res, kv_res) = tokio::join!(
        db.query_single_readonly(clusters_sql),
        db.query_single_readonly(pools_sql),
        db.query_single_readonly(acr_sql),
        db.query_single_readonly(kv_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/private-aks/proposals",
            "postgres_unreachable",
        );
    };

    let mut pools_by_cluster: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if let Ok(pr) = pools_res {
        for row in &pr.rows {
            let val = parse_json(&cell_str(row, 1));
            let parent = s_ptr(&val, "/parent_id").to_string();
            if !parent.is_empty() {
                pools_by_cluster.entry(parent).or_default().push(val);
            }
        }
    }

    let shown_jobs = stored_jobs(db, EXECUTION_KEYS, 200).await;
    let mut first_acr_login: Option<String> = None;
    if let Ok(ar) = acr_res {
        for row in &ar.rows {
            let login = cell_str(row, 2);
            if !login.is_empty() {
                first_acr_login = Some(login);
                break;
            }
            let name = cell_str(row, 1);
            if !name.is_empty() {
                first_acr_login = Some(format!("{name}.azurecr.io"));
                break;
            }
        }
    }

    let mut plans_by_cluster: BTreeMap<String, Value> = BTreeMap::new();
    let mut hil_by_cluster: BTreeMap<String, Value> = BTreeMap::new();
    let mut exec_by_cluster: BTreeMap<String, Value> = BTreeMap::new();
    let mut image_by_acr: BTreeMap<String, String> = BTreeMap::new();
    let mut legacy_proposals: Vec<Value> = Vec::new();
    if let Ok(kr) = kv_res {
        for row in &kr.rows {
            let key = cell_str(row, 0);
            let val = parse_json(&cell_str(row, 1));
            let updated_at = cell_str(row, 2);
            if let Some(cref) = key.strip_prefix("observer-deployment:plan:v1:") {
                plans_by_cluster.insert(
                    cref.to_string(),
                    json!({ "key": key, "updated_at": updated_at, "plan": val }),
                );
            } else if let Some(cref) = key.strip_prefix("observer-deployment:execution:v1:") {
                exec_by_cluster.insert(
                    cref.to_string(),
                    json!({ "key": key, "updated_at": updated_at, "execution": val }),
                );
            } else if let Some(login) = key.strip_prefix("observer-deployment:image-digest:v1:") {
                let img = s_ptr(&val, "/image");
                if !img.is_empty() && !is_placeholder_observer_image(img) {
                    image_by_acr.insert(login.to_string(), img.to_string());
                }
            } else if let Some(cref) = key.strip_prefix("hil_park:aks-observer-") {
                hil_by_cluster.insert(
                    cref.to_string(),
                    json!({ "key": key, "updated_at": updated_at, "ticket": val }),
                );
            } else if key.starts_with("observer-deployment:proposal:v1:") {
                legacy_proposals.push(json!({
                    "key": key,
                    "updated_at": updated_at,
                    "target_ref": s_ptr(&val, "/context/target_ref"),
                    "expires_at": s_ptr(&val, "/context/expires_at"),
                }));
            }
        }
    }

    let fdai_sub_env = std::env::var("AZURE_SUBSCRIPTION_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut items: Vec<Value> = Vec::new();
    let mut pending_hil_count = 0_usize;
    let mut configured_count = 0_usize;
    let mut approved_count = 0_usize;

    for row in &cl_res.rows {
        let cluster_id = cell_str(row, 0);
        let parsed = parse_json(&cell_str(row, 1));
        let cluster_name = {
            let n = s_ptr(&parsed, "/name");
            if n.is_empty() {
                "aks-private"
            } else {
                n
            }
        };
        let cluster_ref = sanitize_cluster_ref(cluster_name);
        let rg = {
            let r = s_ptr(&parsed, "/properties/resourceGroup");
            if r.is_empty() {
                "rg-unknown"
            } else {
                r
            }
        };
        let location = {
            let l = s_ptr(&parsed, "/location");
            if l.is_empty() {
                let r = s_ptr(&parsed, "/properties/region");
                if r.is_empty() {
                    "westus3"
                } else {
                    r
                }
            } else {
                l
            }
        };
        let power_state = {
            let s = s_ptr(&parsed, "/properties/state");
            if s.is_empty() {
                "Unknown"
            } else {
                s
            }
        };
        let target_sub = {
            let s = s_ptr(&parsed, "/properties/subscriptionId");
            if s.is_empty() {
                fdai_sub_env
                    .clone()
                    .unwrap_or_else(|| String::from("00000000-0000-0000-0000-000000000001"))
            } else {
                s.to_string()
            }
        };
        let fdai_sub = fdai_sub_env.clone().unwrap_or_else(|| target_sub.clone());
        let tenant_id = {
            let t = s_ptr(&parsed, "/properties/identity/tenantId");
            if t.is_empty() {
                std::env::var("AZURE_TENANT_ID")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| String::from("00000000-0000-0000-0000-000000000000"))
            } else {
                t.to_string()
            }
        };
        let boundary = if fdai_sub.eq_ignore_ascii_case(&target_sub) {
            SubscriptionBoundary::SameSubscription
        } else {
            SubscriptionBoundary::CrossSubscriptionSameTenant
        };

        let pools = pools_by_cluster
            .get(&cluster_id)
            .cloned()
            .unwrap_or_default();
        let mut has_user_node_pool = false;
        let mut user_scaled_to_zero = false;
        let mut system_tainted = false;
        let mut pool_summaries: Vec<Value> = Vec::new();
        for p in &pools {
            let pname = s_ptr(p, "/name");
            let mode = s_ptr(p, "/properties/properties/mode");
            let count = p
                .pointer("/properties/properties/count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let pstate = s_ptr(p, "/properties/state");
            if mode.eq_ignore_ascii_case("user") {
                has_user_node_pool = true;
                if count == 0 {
                    user_scaled_to_zero = true;
                }
            }
            if p.pointer("/properties/properties/nodeTaints")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter()
                        .any(|t| t.as_str().is_some_and(|s| s.contains("CriticalAddonsOnly")))
                })
            {
                system_tainted = true;
            }
            pool_summaries.push(json!({
                "name": pname,
                "mode": if mode.is_empty() { "System" } else { mode },
                "count": count,
                "state": pstate,
                "vm_size": s_ptr(p, "/properties/properties/vmSize"),
            }));
        }

        let cni = {
            let dp = s_ptr(
                &parsed,
                "/properties/properties/networkProfile/networkDataPlane",
            );
            if dp.is_empty() {
                "cilium"
            } else {
                dp
            }
        };
        let oidc_issuer = {
            let u = s_ptr(
                &parsed,
                "/properties/properties/oidcIssuerProfile/issuerURL",
            );
            if u.starts_with("https://") {
                Some(u.to_string())
            } else {
                None
            }
        };
        let wi_enabled = parsed
            .pointer("/properties/properties/securityProfile/workloadIdentity/enabled")
            .and_then(Value::as_bool)
            .unwrap_or(oidc_issuer.is_some());
        let run_cmd_disabled = parsed
            .pointer("/properties/properties/apiServerAccessProfile/disableRunCommand")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let (image, image_registry) = observer_image(
            [std::env::var("FDAI_AKS_OBSERVER_IMAGE").ok(), std::env::var("FDAI_CORE_IMAGE").ok()],
            first_acr_login.as_deref(),
            &image_by_acr,
        );

        let gateway = ObserverGateway::from_env();
        let topology = RuntimeClusterTopologyInput {
            cluster_ref: cluster_ref.clone(),
            target_ref: cluster_id.clone(),
            fdai_subscription_id: fdai_sub.clone(),
            target_subscription_id: target_sub.clone(),
            target_tenant_id: tenant_id,
            target_resource_group: rg.to_string(),
            target_cluster_name: cluster_name.to_string(),
            location: location.to_string(),
            subscription_boundary: boundary,
            gateway_vnet_id: format!(
                "/subscriptions/{fdai_sub}/resourceGroups/rg-fdai-network/providers/Microsoft.Network/virtualNetworks/vnet-fdai"
            ),
            gateway_vnet_cidrs: vec![String::from("10.42.0.0/16")],
            observer_vnet_id: Some(format!(
                "/subscriptions/{target_sub}/resourceGroups/{rg}/providers/Microsoft.Network/virtualNetworks/vnet-{cluster_ref}"
            )),
            observer_vnet_cidrs: vec![String::from("10.224.0.0/16")],
            vnets_peered: false,
            gitops_available: false,
            gitops_tool: None,
            existing_vnet_runner_available: false,
            run_command_policy_allowed: !run_cmd_disabled,
            private_acr_available: image_registry.is_some(),
            private_acr_login_server: image_registry,
            cni_data_plane: cni.to_string(),
            cilium_l7_policy_enabled: ["enabled", "security/enabled"].iter().all(|flag| {
                parsed
                    .pointer(&format!("/properties/properties/networkProfile/advancedNetworking/{flag}"))
                    .and_then(Value::as_bool)
                    == Some(true)
            }) && s_ptr(&parsed, "/properties/properties/networkProfile/advancedNetworking/security/advancedNetworkPolicies") != "None",
            oidc_workload_identity_enabled: wi_enabled,
            observer_uami_client_id: None,
            oidc_issuer_url: oidc_issuer,
            has_user_node_pool,
            user_node_pool_scaled_to_zero: user_scaled_to_zero,
            system_node_pool_tainted: system_tainted,
            observer_namespace: String::from("fdai-observer"),
            observer_name: make_observer_name(cluster_name),
            observer_image: image,
            gateway_origin: gateway.origin.clone(),
            gateway_port: gateway.port,
            gateway_cidrs: gateway.cidrs.clone(),
            gateway_fqdns: vec![gateway.host.clone()],
            api_port: 443,
            api_cidrs: if cni.eq_ignore_ascii_case("cilium") {
                vec![]
            } else {
                vec![String::from("10.224.0.0/24")]
            },
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("default")],
        };

        let recommendation = match recommend_runtime_deployment_options(&topology) {
            Ok(rec) => json!(rec),
            Err(err) => json!({ "error": err, "execution_authority": false }),
        };

        let existing_plan = plans_by_cluster
            .get(&cluster_ref)
            .cloned()
            .unwrap_or(Value::Null);
        let hil_ticket = hil_by_cluster
            .get(&cluster_ref)
            .cloned()
            .unwrap_or(Value::Null);
        let mut execution_record = exec_by_cluster
            .get(&cluster_ref)
            .cloned()
            .unwrap_or(Value::Null);
        if let Some((_, job)) = shown_jobs.iter().find(|(cref, _)| *cref == cluster_ref) {
            if execution_record.is_object() {
                execution_record["execution"] = job.clone();
            }
        }
        let ticket_status = s_ptr(&hil_ticket, "/ticket/status");
        let is_approved =
            ticket_status == "approved_ready_to_execute" || !execution_record.is_null();
        if !existing_plan.is_null() {
            configured_count += 1;
        }
        if is_approved {
            approved_count += 1;
        } else if !hil_ticket.is_null() {
            pending_hil_count += 1;
        }

        let observation_status = if is_approved {
            "approved_for_execution"
        } else if !hil_ticket.is_null() {
            "approval_pending"
        } else if !existing_plan.is_null() {
            "plan_configured"
        } else {
            "unobserved_needs_selection"
        };

        let effective_power_state = {
            let live_p = s_ptr(&execution_record, "/execution/live_power_state");
            if !live_p.is_empty() {
                live_p.to_string()
            } else {
                power_state.to_string()
            }
        };

        items.push(json!({
            "cluster_id": cluster_id,
            "cluster_ref": cluster_ref,
            "name": cluster_name,
            "resource_group": rg,
            "location": location,
            "subscription_id": target_sub,
            "power_state": effective_power_state,
            "observation_status": observation_status,
            "has_user_node_pool": has_user_node_pool,
            "node_pools": pool_summaries,
            "topology": topology,
            "recommendation": recommendation,
            "existing_plan": existing_plan,
            "hil_ticket": hil_ticket,
            "execution_record": execution_record,
        }));
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "execution_authority": false,
        "owner_immediate_execution_supported": db.mutations_allowed(),
        "total_private_clusters": items.len(),
        "unobserved_count": items.len().saturating_sub(pending_hil_count + approved_count),
        "configured_count": configured_count,
        "pending_hil_count": pending_hil_count,
        "approved_count": approved_count,
        "db_writes_enabled": db.mutations_allowed(),
        "legacy_proposals": legacy_proposals,
        "clusters": items,
    })
}

/// Fetch all active and recent background operations jobs for the global topbar monitor.
/// Live in-memory executor state overrides persisted PostgreSQL `state_kv` rows per `cluster_ref`.
const EXECUTION_KEYS: &str = "observer-deployment:execution:v1:";

/// The saved jobs by cluster, also those that another Console works on now.
async fn stored_jobs(db: &DbHandle, keys: &str, limit: u32) -> Vec<(String, Value)> {
    let found = saved_jobs(db, keys, limit).await.unwrap_or_default();
    found.into_iter().map(|saved| (saved.key.trim_start_matches(EXECUTION_KEYS).to_string(), as_shown(saved.job, saved.stopping))).collect()
}

fn as_shown(mut job: Value, stopping: bool) -> Value {
    if stopping {
        job["status"] = json!("cancelling");
    } else if job["status"] == "interrupted" {
        job["finished_unix_s"] = job["updated_unix_s"].clone();
        job["verification_summary"] = json!("작업하던 콘솔이 멈춰 결과를 알 수 없습니다. Azure에서 클러스터 상태를 확인한 뒤 다시 실행하세요.");
    }
    job
}

/// Whether the job in the memory of this Console is the latest one. Another Console may have started a later one.
fn is_current(live: &PrivateAksJobRecord, stored: &Value) -> bool {
    stored["job_id"] == json!(live.job_id) || stored["started_unix_s"].as_u64().is_none_or(|at| at < live.started_unix_s)
}

/// Asks the Console that works on this cluster to stop.
pub async fn cancel_private_aks_job(db: &DbHandle, jobs: &PrivateAksJobRegistry, cluster_ref: &str) -> bool {
    let here = jobs.cancel(cluster_ref);
    let anywhere = ask_to_stop(db, Which::Target(&target_of(cluster_ref))).await;
    here || anywhere.unwrap_or(false)
}

fn target_of(cluster_ref: &str) -> String {
    format!("aks-observer:{}", sanitize_cluster_ref(cluster_ref))
}

pub async fn fetch_active_operations_jobs(db: &DbHandle, jobs: &PrivateAksJobRegistry) -> Value {
    let mut by_ref: BTreeMap<String, Value> = BTreeMap::new();
    for (cref, job) in stored_jobs(db, EXECUTION_KEYS, 16).await {
        if job.get("steps").is_some() {
            by_ref.insert(cref, job);
        }
    }
    for live in jobs.list_all() {
        if by_ref.get(&live.cluster_ref).is_none_or(|stored| is_current(&live, stored)) {
            by_ref.insert(live.cluster_ref.clone(), job_to_value(&live));
        }
    }

    let mut list: Vec<Value> = by_ref
        .into_iter()
        .map(|(cref, mut val)| {
            if let Some(obj) = val.as_object_mut() {
                obj.entry(String::from("kind"))
                    .or_insert_with(|| Value::String(String::from("private_aks_provision")));
                let cname = obj
                    .get("cluster_name")
                    .and_then(Value::as_str)
                    .unwrap_or(&cref)
                    .to_string();
                obj.entry(String::from("title"))
                    .or_insert_with(|| Value::String(format!("AKS 연결 · {cname}")));
                obj.entry(String::from("href"))
                    .or_insert_with(|| Value::String(String::from("/operations/provision")));
                obj.entry(String::from("cancel_url")).or_insert_with(|| {
                    Value::String(format!("/api/v1/operations/private-aks/jobs/{cref}/cancel"))
                });
            }
            val
        })
        .collect();

    list.sort_by(|a, b| {
        let a_active = matches!(
            a.get("status").and_then(Value::as_str),
            Some("running" | "cancelling")
        );
        let b_active = matches!(
            b.get("status").and_then(Value::as_str),
            Some("running" | "cancelling")
        );
        b_active.cmp(&a_active).then_with(|| {
            let au = a.get("updated_unix_s").and_then(Value::as_u64).unwrap_or(0);
            let bu = b.get("updated_unix_s").and_then(Value::as_u64).unwrap_or(0);
            bu.cmp(&au)
        })
    });

    let active_count = list
        .iter()
        .filter(|j| {
            matches!(
                j.get("status").and_then(Value::as_str),
                Some("running" | "cancelling")
            )
        })
        .count();

    let server_unix_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());

    json!({
        "active_count": active_count,
        "total_count": list.len(),
        "server_unix_s": server_unix_s,
        "jobs": list,
    })
}

/// Fetch latest job execution state for one cluster (live in-memory registry preferred, then PostgreSQL `state_kv`).
pub async fn fetch_private_aks_job_status(
    db: &DbHandle,
    jobs: &PrivateAksJobRegistry,
    cluster_ref: &str,
) -> Value {
    let safe_ref = sanitize_cluster_ref(cluster_ref);
    let key = format!("{EXECUTION_KEYS}{safe_ref}");
    let stored = stored_jobs(db, &key, 16).await.into_iter().find(|(cref, _)| *cref == safe_ref).map(|(_, job)| job);
    if let Some(live) = jobs.get(&safe_ref).filter(|live| stored.as_ref().is_none_or(|stored| is_current(live, stored))) {
        return json!({
            "found": true,
            "source": "live-executor",
            "job": job_to_value(&live),
        });
    }
    if let Some(job) = stored {
        return json!({
            "found": true,
            "source": "postgres-kv",
            "job": job,
        });
    }
    json!({
        "found": false,
        "source": "none",
        "job": Value::Null,
    })
}

/// Stores the plan, then the question or the approval about it. An error says whether the plan is
/// stored already.
async fn store_plan_and_approval(
    db: &DbHandle,
    plan_key: &str,
    plan: &ConfiguredDeploymentPlan,
    hil_key: &str,
    hil_payload: &Value,
    actor: &str,
    short_digest: &str,
) -> Result<(), (bool, String)> {
    let plan_json = serde_json::to_string(plan).map_err(|e| (false, e.to_string()))?;
    let reference = format!("plan-{short_digest}");
    db.execute_audited_kv_mutation(plan_key, &plan_json, actor, "aks_observer.plan.configure", &reference)
        .await
        .map_err(|e| (false, e))?;
    let action = if hil_payload["approved_by"].is_null() {
        "hil.aks_observer.submit"
    } else {
        "hil.aks_observer.owner_immediate_approve"
    };
    let reference = format!("hil-{short_digest}");
    db.execute_audited_kv_mutation(hil_key, &hil_payload.to_string(), actor, action, &reference)
        .await
        .map(|_| ())
        .map_err(|e| (true, e))
}

/// Configure an operator's runtime selection, optionally park an audited HIL approval ticket,
/// or execute single-operator Owner immediate approval & autonomous 5-step FDAI execution with
/// distinct human approver vs executor identities and 2-phase audit logging.
pub async fn configure_and_submit_private_aks_hil(
    db: &DbHandle,
    repo_root: &Path,
    jobs: &PrivateAksJobRegistry,
    req: &PrivateAksConfigureRequest,
    actor: &str,
) -> Result<Value, String> {
    if req.immediate_owner_approve {
        let reason = req
            .owner_confirmation_reason
            .as_deref()
            .unwrap_or("")
            .trim();
        let reason_len = reason.chars().count();
        if !(5..=500).contains(&reason_len) || reason.chars().any(|c| c.is_control() && c != ' ') {
            return Err(String::from(
                "Owner immediate approval reason must be 5 to 500 characters without control characters.",
            ));
        }
    }

    let plan: ConfiguredDeploymentPlan =
        configure_runtime_deployment(&req.topology, &req.selection).map_err(String::from)?;
    verify_configured_deployment_plan(&plan, &req.topology).map_err(String::from)?;

    let short_digest: String = plan
        .plan_digest
        .strip_prefix("sha256:")
        .unwrap_or(&plan.plan_digest)
        .chars()
        .take(12)
        .collect();
    let approval_id = format!("aks-observer-{}-{short_digest}", plan.cluster_ref);
    let plan_key = format!("observer-deployment:plan:v1:{}", plan.cluster_ref);
    let hil_key = format!("hil_park:aks-observer-{}", plan.cluster_ref);
    let exec_key = format!("observer-deployment:execution:v1:{}", plan.cluster_ref);

    let owner_reason = req
        .owner_confirmation_reason
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let ticket_status = if req.immediate_owner_approve {
        "approved_ready_to_execute"
    } else {
        "pending"
    };

    let hil_payload = json!({
        "approval_id": approval_id,
        "rule_id": "aks-outbound-connector.private-cluster-observer",
        "category": "aks_private_cluster",
        "severity": "high",
        "status": ticket_status,
        "action_type": "provision.aks-outbound-observer",
        "correlation_id": format!("aks-obs-{}", plan.cluster_ref),
        "submitter_oid": actor,
        "approved_by": if req.immediate_owner_approve { Value::String(actor.to_string()) } else { Value::Null },
        "approval_mode": if req.immediate_owner_approve { "single_operator_owner_immediate" } else { "queued_hil_review" },
        "approval_reason": if req.immediate_owner_approve { Value::String(owner_reason.clone()) } else { Value::Null },
        "executor_id": EXECUTOR_IDENTITY,
        "approver_executor_separated": actor != EXECUTOR_IDENTITY,
        "effective_quorum_required": 1,
        "idempotency_key": plan.plan_digest,
        "action": {
            "mode": "shadow",
            "target_resource_ref": req.topology.target_ref,
            "rollback_ref": format!("rollback:{}", plan.plan_digest),
            "stop_condition": "Observer Pod fails readinessProbe or Gateway rejects enrollment",
            "blast_radius": {
                "cluster": req.topology.target_cluster_name,
                "subscription": plan.target_subscription_id,
                "supporting_resource_count": plan.supporting_resources.len(),
                "namespace": plan.final_spec.namespace,
            }
        },
        "approval_context": {
            "summary": format!(
                "Private AKS '{}' 관측기 배포 {} ({} / {})",
                req.topology.target_cluster_name,
                if req.immediate_owner_approve { "관리자 즉시 승인 · 실행 번들 준비" } else { "승인 요청" },
                plan.channel.as_str(),
                plan.exposure.as_str(),
            ),
            "selected_option_id": plan.selected_option_id,
            "channel": plan.channel.as_str(),
            "exposure": plan.exposure.as_str(),
            "subscription_boundary": plan.subscription_boundary.as_str(),
            "plan_digest": plan.plan_digest,
            "manifest_digest": plan.observer_bundle.manifest_digest,
            "ready_for_cluster_apply": plan.ready_for_cluster_apply,
            "pending_binding_fields": plan.pending_binding_fields,
            "supporting_resources": plan.supporting_resources,
            "rollout_steps": plan.rollout_steps,
            "rollback_steps": plan.rollback_steps,
            "execution_authority": false,
        }
    });

    let mut plan_persisted = false;
    let mut hil_persisted = false;
    let mut execution_persisted = false;
    let mut persist_notice: Option<String> = None;
    let mut execution_summary = Value::Null;

    // Taken before the files and the approval are written, because a running job uses its own.
    let mut running = None;
    if req.immediate_owner_approve && req.execute_now {
        let job_id = new_job_id(&plan, &plan.cluster_ref);
        let taken = RunningJob::start(db, &target_of(&plan.cluster_ref), &job_id)
            .await
            .map_err(|e| format!("Nothing was started: it could not be checked whether another job runs ({e})."))?;
        let taken = taken.ok_or_else(|| {
            format!(
                "A job for cluster '{}' is already running. Wait for completion or stop it before retrying.",
                req.topology.target_cluster_name
            )
        })?;
        running = Some((job_id, taken));
    }

    if req.immediate_owner_approve {
        let (bundle_dir, files_written) = export_verified_execution_bundle(repo_root, &plan)?;
        let power_state = req
            .cluster_power_state
            .as_deref()
            .unwrap_or("Unknown")
            .trim();
        let is_stopped = power_state.eq_ignore_ascii_case("stopped");

        let mut preflight_notes: Vec<String> = Vec::new();
        if is_stopped {
            preflight_notes.push(format!(
                "대상 클러스터('{}')가 현재 중지(Stopped) 상태입니다.",
                req.topology.target_cluster_name
            ));
        }
        if !plan.pending_binding_fields.is_empty() {
            preflight_notes.push(format!(
                "사전 연결 확인 항목 {}개({})",
                plan.pending_binding_fields.len(),
                plan.pending_binding_fields.join(", ")
            ));
        }
        if preflight_notes.is_empty() {
            preflight_notes.push(String::from(
                "사전 점검 완료: FDAI 실행기가 배포 및 독립 효과 검증을 수행할 수 있습니다.",
            ));
        }

        let mut next_commands: Vec<String> = Vec::new();
        if is_stopped {
            next_commands.push(format!(
                "az aks start --resource-group {} --name {}",
                req.topology.target_resource_group, req.topology.target_cluster_name
            ));
        }
        if !plan.supporting_resources.is_empty() {
            next_commands.push(format!(
                "cd {bundle_dir} && terraform init && terraform plan -out=tfplan && terraform apply tfplan"
            ));
        }
        next_commands.push(format!(
            "kubectl apply -f {bundle_dir}/observer_manifests.yaml"
        ));

        if let Some(running) = running {
            // Nothing may change before it is stored what will change and who approved it.
            store_plan_and_approval(db, &plan_key, &plan, &hil_key, &hil_payload, actor, &short_digest)
                .await
                .map_err(|(_, e)| {
                    format!("Nothing was started: the plan and its approval could not be stored ({e}).")
                })?;
            plan_persisted = true;
            hil_persisted = true;
            let job_spec = PrivateAksJobSpec {
                approval_id: approval_id.clone(),
                approved_by: actor.to_string(),
                approval_reason: owner_reason.clone(),
                cluster_ref: plan.cluster_ref.clone(),
                cluster_name: req.topology.target_cluster_name.clone(),
                resource_group: req.topology.target_resource_group.clone(),
                subscription_id: plan.target_subscription_id.clone(),
                observer_namespace: plan.final_spec.namespace.clone(),
                observer_name: plan.final_spec.name.clone(),
                bundle_dir: Path::new(&bundle_dir).to_path_buf(),
                files_written: files_written.clone(),
                plan: plan.clone(),
                auto_start_stopped_cluster: req.auto_start_stopped_cluster,
                apply_changes: req.apply_changes,
            };
            let (job, stored) = jobs.spawn_execution(db.clone(), job_spec, running, (preflight_notes, next_commands)).await?;
            execution_persisted = stored;
            execution_summary = job_to_value(&job);
        } else {
            execution_summary = json!({
                "approval_id": approval_id,
                "status": if is_stopped { "bundle_ready_cluster_stopped" } else { "bundle_ready_to_apply" },
                "approved_by": actor,
                "executor_id": EXECUTOR_IDENTITY,
                "approver_executor_separated": actor != EXECUTOR_IDENTITY,
                "approval_mode": "single_operator_owner_immediate",
                "approval_reason": owner_reason,
                "bundle_dir": bundle_dir,
                "files_written": files_written,
                "plan_digest": plan.plan_digest,
                "manifest_digest": plan.observer_bundle.manifest_digest,
                "ready_for_cluster_apply": plan.ready_for_cluster_apply && !is_stopped,
                "cluster_power_state": power_state,
                "preflight_notes": preflight_notes,
                "next_commands": next_commands,
            });
        }
    }

    if (req.submit_hil_approval || req.immediate_owner_approve) && !hil_persisted {
        match store_plan_and_approval(db, &plan_key, &plan, &hil_key, &hil_payload, actor, &short_digest)
            .await
        {
            Ok(()) => {
                plan_persisted = true;
                hil_persisted = true;
            }
            Err((plan_stored, err)) => {
                plan_persisted = plan_stored;
                persist_notice = Some(err);
            }
        }
    }
    // A started job stores its own progress. The first state must not replace a later one.
    if plan_persisted && req.immediate_owner_approve && !req.execute_now {
        match db
            .execute_audited_kv_mutation(
                &exec_key,
                &execution_summary.to_string(),
                EXECUTOR_IDENTITY,
                "aks_observer.bundle.prepare_execute",
                &format!("exec-{short_digest}"),
            )
            .await
        {
            Ok(_) => execution_persisted = true,
            Err(err) => persist_notice = Some(err),
        }
    }

    Ok(json!({
        "configured": true,
        "immediate_owner_approved": req.immediate_owner_approve,
        "plan_persisted": plan_persisted,
        "hil_persisted": hil_persisted,
        "execution_persisted": execution_persisted,
        "persist_notice": persist_notice,
        "hil_key": hil_key,
        "approval_id": approval_id,
        "hil_queue_url": "/operations/hil-queue",
        "execution": execution_summary,
        "plan": plan,
        "hil_ticket": hil_payload,
        "execution_authority": false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_observer_gateway_comes_from_the_installer() {
        let origin = Some(String::from("https://console.example.com"));
        let gateway = ObserverGateway::new(origin, "20.0.0.4/32, 20.0.0.5/32");
        assert_eq!((gateway.host.as_str(), gateway.port), ("console.example.com", 443));
        assert_eq!(gateway.cidrs, ["20.0.0.4/32", "20.0.0.5/32"]);
        let placeholder = ObserverGateway::new(None, "");
        assert_eq!((placeholder.port, placeholder.cidrs.len()), (8443, 1));
    }

    #[test]
    fn the_plan_offers_the_installed_image_before_a_placeholder() {
        let image = |host: &str, digit: char| {
            let digest = [digit, '1'].iter().cycle().take(64).collect::<String>();
            format!("{host}.azurecr.io/fdai-core-control-plane@sha256:{digest}")
        };
        let (own, core, seen) = (image("own", '2'), image("installed", '3'), image("found", '4'));
        let verified = BTreeMap::from([(String::from("found.azurecr.io"), seen.clone())]);
        let pick = |candidates, found: Option<&str>| observer_image(candidates, found, &verified);
        let host = |name: &str| Some(format!("{name}.azurecr.io"));

        // The registry follows the image, not the first registry that discovery happened to find.
        let both = [Some(own.clone()), Some(core.clone())];
        assert_eq!(pick(both, Some("other.azurecr.io")), (own, host("own")));
        let installed = [None, Some(core.clone())];
        assert_eq!(pick(installed, Some("found.azurecr.io")), (core, host("installed")));
        // A tag can move, so it is not offered.
        let tag = [None, Some(String::from("installed.azurecr.io/fdai-core-control-plane:0.6.40"))];
        assert_eq!(pick(tag, Some("found.azurecr.io")), (seen, host("found")));
        for found in [None, Some("other.azurecr.io")] {
            let (image, registry) = pick([None, None], found);
            assert!(is_placeholder_observer_image(&image));
            assert_eq!(registry.as_deref(), found);
        }
    }
}
