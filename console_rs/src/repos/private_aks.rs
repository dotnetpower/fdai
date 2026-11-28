//! Live PostgreSQL repository for Private AKS Outbound Connector discovery, recommendation,
//! operator configuration, and audited HIL approval submission in Console v4.
//!
//! Reads real `ontology_resource` rows (`private_cluster_enabled = true`) and `state_kv` records
//! without fabricating health or mutating clusters (`execution_authority = false`).
#![deny(clippy::all)]

use std::collections::BTreeMap;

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

const DEFAULT_OBSERVER_IMAGE_DIGEST: &str =
    "acrfdai.azurecr.io/fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PrivateAksConfigureRequest {
    pub topology: RuntimeClusterTopologyInput,
    pub selection: RuntimeDeploymentSelection,
    #[serde(default = "default_true")]
    pub submit_hil_approval: bool,
}

const fn default_true() -> bool {
    true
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

/// Discover all Private AKS clusters from live `ontology_resource` and compute runtime recommendations.
pub async fn fetch_private_aks_proposals(db: &DbHandle) -> Value {
    let clusters_sql = "SELECT id, properties::text FROM ontology_resource \
                        WHERE properties->>'type' = 'kubernetes-cluster' \
                          AND LOWER(COALESCE(properties->'properties'->>'private_cluster_enabled', \
                              properties->'properties'->'properties'->'apiServerAccessProfile'->>'enablePrivateCluster', \
                              'false')) = 'true' \
                        ORDER BY id LIMIT 32";
    let pools_sql = "SELECT id, properties::text FROM ontology_resource \
                     WHERE properties->>'type' = 'kubernetes-node-pool' \
                     ORDER BY id LIMIT 128";
    let acr_sql = "SELECT id, properties->>'name', properties->'properties'->'properties'->>'loginServer' \
                   FROM ontology_resource \
                   WHERE properties->>'type' = 'container-registry' \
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
            "/api/v4/operations/private-aks/proposals",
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

    for row in &cl_res.rows {
        let cluster_id = cell_str(row, 0);
        let parsed = parse_json(&cell_str(row, 1));
        let cluster_name = {
            let n = s_ptr(&parsed, "/name");
            if n.is_empty() { "aks-private" } else { n }
        };
        let cluster_ref = sanitize_cluster_ref(cluster_name);
        let rg = {
            let r = s_ptr(&parsed, "/properties/resourceGroup");
            if r.is_empty() { "rg-unknown" } else { r }
        };
        let location = {
            let l = s_ptr(&parsed, "/location");
            if l.is_empty() {
                let r = s_ptr(&parsed, "/properties/region");
                if r.is_empty() { "westus3" } else { r }
            } else {
                l
            }
        };
        let power_state = {
            let s = s_ptr(&parsed, "/properties/state");
            if s.is_empty() { "Unknown" } else { s }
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

        let pools = pools_by_cluster.get(&cluster_id).cloned().unwrap_or_default();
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
                    arr.iter().any(|t| {
                        t.as_str()
                            .is_some_and(|s| s.contains("CriticalAddonsOnly"))
                    })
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
            let dp = s_ptr(&parsed, "/properties/properties/networkProfile/networkDataPlane");
            if dp.is_empty() { "cilium" } else { dp }
        };
        let oidc_issuer = {
            let u = s_ptr(&parsed, "/properties/properties/oidcIssuerProfile/issuerURL");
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

        let image = match first_acr_login.as_deref() {
            Some(acr) => format!(
                "{acr}/fdai/aks-observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            ),
            None => String::from(DEFAULT_OBSERVER_IMAGE_DIGEST),
        };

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
            private_acr_available: first_acr_login.is_some(),
            private_acr_login_server: first_acr_login.clone(),
            cni_data_plane: cni.to_string(),
            oidc_workload_identity_enabled: wi_enabled,
            observer_uami_client_id: None,
            oidc_issuer_url: oidc_issuer,
            has_user_node_pool,
            user_node_pool_scaled_to_zero: user_scaled_to_zero,
            system_node_pool_tainted: system_tainted,
            observer_namespace: String::from("fdai-observer"),
            observer_name: make_observer_name(cluster_name),
            observer_image: image,
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.42.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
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
        if !existing_plan.is_null() {
            configured_count += 1;
        }
        if !hil_ticket.is_null() {
            pending_hil_count += 1;
        }

        let observation_status = if !hil_ticket.is_null() {
            "approval_pending"
        } else if !existing_plan.is_null() {
            "plan_configured"
        } else {
            "unobserved_needs_selection"
        };

        items.push(json!({
            "cluster_id": cluster_id,
            "cluster_ref": cluster_ref,
            "name": cluster_name,
            "resource_group": rg,
            "location": location,
            "subscription_id": target_sub,
            "power_state": power_state,
            "observation_status": observation_status,
            "has_user_node_pool": has_user_node_pool,
            "node_pools": pool_summaries,
            "topology": topology,
            "recommendation": recommendation,
            "existing_plan": existing_plan,
            "hil_ticket": hil_ticket,
        }));
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "execution_authority": false,
        "total_private_clusters": items.len(),
        "unobserved_count": items.len().saturating_sub(pending_hil_count),
        "configured_count": configured_count,
        "pending_hil_count": pending_hil_count,
        "db_writes_enabled": db.mutations_allowed(),
        "legacy_proposals": legacy_proposals,
        "clusters": items,
    })
}

/// Configure an operator's runtime selection and optionally park an audited HIL approval ticket.
pub async fn configure_and_submit_private_aks_hil(
    db: &DbHandle,
    req: &PrivateAksConfigureRequest,
    actor: &str,
) -> Result<Value, String> {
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

    let hil_payload = json!({
        "approval_id": approval_id,
        "rule_id": "aks-outbound-connector.private-cluster-observer",
        "category": "aks_private_cluster",
        "severity": "high",
        "status": "pending",
        "action_type": "provision.aks-outbound-observer",
        "correlation_id": format!("aks-obs-{}", plan.cluster_ref),
        "submitter_oid": actor,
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
                "Private AKS '{}' 관측기 배포 승인 요청 ({} / {})",
                req.topology.target_cluster_name,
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
    let mut persist_notice: Option<String> = None;

    if req.submit_hil_approval {
        let plan_json = serde_json::to_string(&plan).map_err(|e| e.to_string())?;
        match db
            .execute_audited_kv_mutation(
                &plan_key,
                &plan_json,
                actor,
                "aks_observer.plan.configure",
                &format!("plan-{short_digest}"),
            )
            .await
        {
            Ok(_) => {
                plan_persisted = true;
                match db
                    .execute_audited_kv_mutation(
                        &hil_key,
                        &hil_payload.to_string(),
                        actor,
                        "hil.aks_observer.submit",
                        &format!("hil-{short_digest}"),
                    )
                    .await
                {
                    Ok(_) => {
                        hil_persisted = true;
                    }
                    Err(err) => {
                        persist_notice = Some(err);
                    }
                }
            }
            Err(err) => {
                persist_notice = Some(err);
            }
        }
    }

    Ok(json!({
        "configured": true,
        "plan_persisted": plan_persisted,
        "hil_persisted": hil_persisted,
        "persist_notice": persist_notice,
        "hil_key": hil_key,
        "approval_id": approval_id,
        "hil_queue_url": "/operations/hil-queue",
        "plan": plan,
        "hil_ticket": hil_payload,
        "execution_authority": false,
    }))
}
