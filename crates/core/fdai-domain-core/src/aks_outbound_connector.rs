//! Deterministic Pure-Rust domain engine for the AKS Private Cluster Outbound Connector.
//!
//! Zero I/O, zero `unsafe`, zero panics. Implements:
//! 1. Taint/toleration- and `nodeSelector`-aware node capacity preflight (fixing the legacy
//!    blanket `or taints` exclusion and preventing silent System Node Pool placement).
//! 2. Hardened Observer manifest rendering (`InformerDeployment` default with `emptyDir` +
//!    `Lease` leader election; `UserOrOpsPoolPreferred` default; `NamespaceScopedAllowlist`
//!    and `ClusterWideReadOnly` RBAC including `events.k8s.io/v1`; secretless
//!    `EntraWorkloadIdentity` & `AutoRotatedMtls`; `CiliumNetworkPolicy` with
//!    `toEntities: ["kube-apiserver"]`).
//! 3. Independent fail-closed apply safety guard (`verify_rendered_bundle`).
//! 4. Azure IAM least-privilege posture auditor (`audit_azure_iam_posture`).
//! 5. Content-safe lifecycle Event cursor & batch admission state machine (`admit_event_batch`).
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    is_pinned_image_digest, is_valid_observer_namespace, sha256_hex, validate_topology_input,
    AuthProfile, AutoRotatedMtlsConfig, AzureIamAuditFinding, AzureIamAuditReport,
    AzureIamBindingObservation, CapacityPreflightRequest, CapacityPreflightVerdict,
    ConfiguredDeploymentPlan, ConnectorEnrollment, DeploymentChannel,
    DeploymentOptionRecommendation, EntraWorkloadIdentityConfig, EventAckReceipt,
    GatewayExposureKind, IamFindingSeverity, InventorySnapshotSubmission, LifecycleEventBatch,
    LifecycleEventCursor, NetworkPolicyMode, NodeTaint, ObserverInstallationSpec,
    PlacementProfile, PodToleration, ProvisioningResourceItem, ProvisioningScope, RbacProfile,
    RenderedManifestBundle, RuntimeClusterTopologyInput, RuntimeDeploymentSelection,
    RuntimeRecommendationResponse, SnapshotAckReceipt, SubscriptionBoundary, WorkloadShape,
    AKS_POOL_MODE_LABEL, CLUSTER_SCOPED_INVENTORY_RESOURCES, CRITICAL_ADDONS_TAINT_KEY,
    EVENT_API_GROUPS, EXECUTION_AUTHORITY_ANNOTATION, FORBIDDEN_OBSERVER_RESOURCES,
    FORBIDDEN_OBSERVER_WRITE_VERBS, FORBIDDEN_SYSTEM_PRIORITIES, MANAGED_BY_LABEL,
    MAX_ALLOWED_NAMESPACES, MAX_EVENT_OBSERVATIONS_PER_BATCH, MAX_NODES_PREFLIGHT,
    MAX_PODS_PREFLIGHT, MAX_SNAPSHOT_RESOURCES, MAX_TOLERATIONS_PREFLIGHT,
    NAMESPACED_INVENTORY_RESOURCES, OBSERVER_FIELD_MANAGER,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const FORBIDDEN_STANDING_AZURE_ROLES: [&str; 3] = [
    "owner",
    "contributor",
    "user access administrator",
];

const ALLOWED_RENDERED_KINDS: [&str; 10] = [
    "Namespace",
    "ServiceAccount",
    "Role",
    "RoleBinding",
    "ClusterRole",
    "ClusterRoleBinding",
    "Deployment",
    "StatefulSet",
    "NetworkPolicy",
    "CiliumNetworkPolicy",
];

const FORBIDDEN_BOUND_ROLE_NAMES: [&str; 4] = ["cluster-admin", "admin", "edit", "system:masters"];

#[must_use]
pub fn is_valid_taint_effect(effect: &str) -> bool {
    matches!(effect, "NoSchedule" | "NoExecute" | "PreferNoSchedule")
}

#[must_use]
pub fn is_valid_toleration_operator(operator: &str) -> bool {
    matches!(operator, "Equal" | "Exists")
}

#[must_use]
pub fn compute_manifest_digest(documents: &[Value]) -> String {
    let bytes = serde_json::to_vec(documents).unwrap_or_default();
    sha256_hex(&bytes)
}

#[must_use]
pub fn batch_content_digest(batch: &LifecycleEventBatch) -> String {
    let bytes = serde_json::to_vec(batch).unwrap_or_default();
    sha256_hex(&bytes)
}

/// Evaluate Kubernetes taint/toleration semantics for one taint.
///
/// `PreferNoSchedule` is a soft preference and does not block scheduling; `NoSchedule` and
/// `NoExecute` require a matching toleration.
#[must_use]
pub fn tolerates_taint(taint: &NodeTaint, tolerations: &[PodToleration]) -> bool {
    if taint.effect == "PreferNoSchedule" {
        return true;
    }
    tolerations.iter().any(|tol| {
        let effect_matches = match tol.effect.as_deref() {
            None | Some("") => true,
            Some(eff) => eff == taint.effect,
        };
        if !effect_matches {
            return false;
        }
        if tol.operator == "Exists" {
            tol.key.is_empty() || tol.key == taint.key
        } else {
            tol.key == taint.key && tol.value.as_deref().unwrap_or("") == taint.value
        }
    })
}

/// Returns true iff every blocking taint (`NoSchedule`/`NoExecute`) on the node is tolerated.
#[must_use]
pub fn tolerates_all_taints(taints: &[NodeTaint], tolerations: &[PodToleration]) -> bool {
    taints.iter().all(|t| tolerates_taint(t, tolerations))
}

fn is_system_critical_taint(taint: &NodeTaint) -> bool {
    taint.key == CRITICAL_ADDONS_TAINT_KEY
        && (taint.effect == "NoSchedule" || taint.effect == "NoExecute")
}

/// Evaluate schedulable capacity across nodes with full `nodeSelector` and taint/toleration checks.
pub fn evaluate_node_capacity(
    req: &CapacityPreflightRequest,
) -> Result<CapacityPreflightVerdict, &'static str> {
    if req.nodes.len() > MAX_NODES_PREFLIGHT
        || req.pods.len() > MAX_PODS_PREFLIGHT
        || req.tolerations.len() > MAX_TOLERATIONS_PREFLIGHT
    {
        return Err("capacity preflight input exceeds resource bounds");
    }
    if req.required.cpu_millicores == 0 || req.required.memory_bytes == 0 {
        return Err("required cpu_millicores and memory_bytes must be > 0");
    }
    if req.placement_profile == PlacementProfile::DedicatedOpsPool && req.node_selector.is_empty() {
        return Err("dedicated_ops_pool preflight requires an explicit non-empty node_selector");
    }
    for (k, v) in &req.node_selector {
        if k.trim().is_empty() || v.trim().is_empty() {
            return Err("node_selector key/value must be non-empty");
        }
    }
    if req.placement_profile == PlacementProfile::ExplicitSystemFallback
        && !req.system_fallback_approved
    {
        return Err("explicit_system_fallback requires system_fallback_approved=true");
    }
    for tol in &req.tolerations {
        if !is_valid_toleration_operator(&tol.operator) {
            return Err("invalid PodToleration operator (must be Equal or Exists)");
        }
        if let Some(ref eff) = tol.effect {
            if !eff.is_empty() && !is_valid_taint_effect(eff) {
                return Err("invalid PodToleration effect");
            }
        }
    }

    let mut effective_tolerations = req.tolerations.clone();
    if req.placement_profile == PlacementProfile::ExplicitSystemFallback
        && req.system_fallback_approved
    {
        let has_critical = effective_tolerations
            .iter()
            .any(|t| t.key == CRITICAL_ADDONS_TAINT_KEY);
        if !has_critical {
            effective_tolerations.push(PodToleration {
                key: String::from(CRITICAL_ADDONS_TAINT_KEY),
                operator: String::from("Equal"),
                value: Some(String::from("true")),
                effect: Some(String::from("NoSchedule")),
            });
        }
    } else if effective_tolerations
        .iter()
        .any(|t| t.key == CRITICAL_ADDONS_TAINT_KEY)
    {
        return Err(
            "CriticalAddonsOnly toleration is forbidden unless placement_profile=explicit_system_fallback is explicitly approved",
        );
    }

    let mut seen_nodes: BTreeSet<&str> = BTreeSet::new();
    let mut node_meta: BTreeMap<&str, (bool, u64, u64, u64)> = BTreeMap::new();
    let mut skipped_system_tainted_nodes = 0_usize;
    let mut skipped_other_tainted_nodes = 0_usize;
    let mut user_pool_nodes_total = 0_usize;

    for node in &req.nodes {
        if node.node_name.trim().is_empty() {
            return Err("node_name must be non-empty");
        }
        if !seen_nodes.insert(node.node_name.as_str()) {
            return Err("duplicate node in capacity preflight snapshot");
        }
        for taint in &node.taints {
            if taint.key.trim().is_empty() || !is_valid_taint_effect(&taint.effect) {
                return Err("malformed node taint in capacity preflight snapshot");
            }
        }
        if node.ready
            && (node.allocatable_cpu_millicores == 0
                || node.allocatable_memory_bytes == 0
                || node.allocatable_pods == 0)
        {
            return Err("ready node reported zero allocatable cpu/memory/pods (corrupted snapshot)");
        }
        let is_user_pool = node.pool_mode.eq_ignore_ascii_case("user")
            || node
                .labels
                .get(AKS_POOL_MODE_LABEL)
                .is_some_and(|v| v.eq_ignore_ascii_case("user"));
        if is_user_pool {
            user_pool_nodes_total += 1;
        }
        if node.unschedulable
            || node.deleting
            || !node.ready
            || node.os != "linux"
            || node.arch != "amd64"
        {
            continue;
        }
        let selector_ok = req
            .node_selector
            .iter()
            .all(|(k, v)| node.labels.get(k).is_some_and(|actual| actual == v));
        if !selector_ok {
            continue;
        }
        if !tolerates_all_taints(&node.taints, &effective_tolerations) {
            if node.taints.iter().any(is_system_critical_taint) {
                skipped_system_tainted_nodes += 1;
            } else {
                skipped_other_tainted_nodes += 1;
            }
            continue;
        }
        if req.placement_profile == PlacementProfile::DedicatedOpsPool && !is_user_pool {
            continue;
        }
        node_meta.insert(
            node.node_name.as_str(),
            (
                is_user_pool,
                node.allocatable_cpu_millicores,
                node.allocatable_memory_bytes,
                node.allocatable_pods,
            ),
        );
    }

    let mut consumed: BTreeMap<&str, (u64, u64, u64)> = BTreeMap::new();
    let mut seen_pods: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut unassigned_pending_pods = 0_usize;
    for pod in &req.pods {
        if !seen_pods.insert((pod.namespace.as_str(), pod.name.as_str())) {
            return Err("duplicate Pod (namespace, name) in capacity preflight snapshot");
        }
        if pod.phase == "Succeeded" || pod.phase == "Failed" {
            continue;
        }
        if pod.phase != "Running" && pod.phase != "Pending" {
            return Err("unknown Pod phase in capacity preflight");
        }
        let Some(ref assigned) = pod.node_name else {
            if pod.phase == "Running" {
                return Err("Running Pod missing node_name");
            }
            unassigned_pending_pods += 1;
            continue;
        };
        if !seen_nodes.contains(assigned.as_str()) {
            return Err("Pod references unknown node");
        }
        let entry = consumed.entry(assigned.as_str()).or_insert((0, 0, 0));
        entry.0 = entry.0.saturating_add(pod.cpu_millicores);
        entry.1 = entry.1.saturating_add(pod.memory_bytes);
        entry.2 = entry.2.saturating_add(1);
    }
    if unassigned_pending_pods > 0 {
        return Err("unassigned Pending pods make point-in-time node headroom ambiguous");
    }

    let mut eligible_user_nodes: Vec<String> = Vec::new();
    let mut eligible_system_nodes: Vec<String> = Vec::new();

    for (name, (is_user, cpu_cap, mem_cap, pod_cap)) in node_meta {
        let (cpu_used, mem_used, pods_used) = consumed.get(name).copied().unwrap_or((0, 0, 0));
        let cpu_free = cpu_cap.saturating_sub(cpu_used);
        let mem_free = mem_cap.saturating_sub(mem_used);
        let pods_free = pod_cap.saturating_sub(pods_used);
        if cpu_free >= req.required.cpu_millicores
            && mem_free >= req.required.memory_bytes
            && pods_free >= 1
        {
            if is_user {
                eligible_user_nodes.push(String::from(name));
            } else {
                eligible_system_nodes.push(String::from(name));
            }
        }
    }

    if !eligible_user_nodes.is_empty() {
        return Ok(CapacityPreflightVerdict {
            eligible: true,
            selected_pool_class: String::from("user_or_ops_pool"),
            eligible_node_names: eligible_user_nodes,
            skipped_system_tainted_nodes,
            skipped_other_tainted_nodes,
            user_pool_nodes_total,
            blocked_reason: None,
            execution_authority: false,
        });
    }

    if !eligible_system_nodes.is_empty()
        && req.placement_profile == PlacementProfile::ExplicitSystemFallback
        && req.system_fallback_approved
    {
        return Ok(CapacityPreflightVerdict {
            eligible: true,
            selected_pool_class: String::from("approved_system_fallback"),
            eligible_node_names: eligible_system_nodes,
            skipped_system_tainted_nodes,
            skipped_other_tainted_nodes,
            user_pool_nodes_total,
            blocked_reason: None,
            execution_authority: false,
        });
    }

    let blocked_reason = if !eligible_system_nodes.is_empty() {
        String::from(
            "only untainted system nodes have capacity; provision a user/ops node pool or explicitly approve placement_profile=explicit_system_fallback",
        )
    } else if user_pool_nodes_total == 0 && skipped_system_tainted_nodes > 0 {
        String::from("system_pool_tainted_and_user_pool_absent_or_scaled_to_zero")
    } else {
        String::from("insufficient_capacity_on_eligible_nodes")
    };

    Ok(CapacityPreflightVerdict {
        eligible: false,
        selected_pool_class: String::from("blocked"),
        eligible_node_names: Vec::new(),
        skipped_system_tainted_nodes,
        skipped_other_tainted_nodes,
        user_pool_nodes_total,
        blocked_reason: Some(blocked_reason),
        execution_authority: false,
    })
}

fn observer_labels(spec: &ObserverInstallationSpec) -> Value {
    json!({
        "app.kubernetes.io/name": "fdai-cluster-observer",
        "app.kubernetes.io/instance": spec.name,
        MANAGED_BY_LABEL: OBSERVER_FIELD_MANAGER,
    })
}

fn observer_annotations(spec: &ObserverInstallationSpec) -> Value {
    json!({
        EXECUTION_AUTHORITY_ANNOTATION: "false",
        "fdai.dev/placement-profile": spec.placement_profile.as_str(),
        "fdai.dev/workload-shape": spec.workload_shape.as_str(),
        "fdai.dev/rbac-profile": spec.rbac_profile.as_str(),
        "fdai.dev/auth-profile": spec.auth_profile.as_str(),
    })
}

fn build_read_only_rules(include_cluster_resources: bool) -> Vec<Value> {
    let mut rules: Vec<Value> = Vec::new();
    let verbs = json!(["get", "list", "watch"]);

    for (group, resources) in NAMESPACED_INVENTORY_RESOURCES {
        rules.push(json!({
            "apiGroups": [group],
            "resources": resources,
            "verbs": verbs,
        }));
    }
    if include_cluster_resources {
        for (group, resources) in CLUSTER_SCOPED_INVENTORY_RESOURCES {
            rules.push(json!({
                "apiGroups": [group],
                "resources": resources,
                "verbs": verbs,
            }));
        }
    }
    // Support both legacy core v1/events and modern events.k8s.io/v1.
    rules.push(json!({
        "apiGroups": EVENT_API_GROUPS,
        "resources": ["events"],
        "verbs": ["list", "watch"],
    }));
    rules
}

fn build_cluster_metadata_only_rules() -> Vec<Value> {
    vec![
        json!({
            "apiGroups": [""],
            "resources": ["nodes", "persistentvolumes"],
            "verbs": ["get", "list", "watch"],
        }),
        json!({
            "apiGroups": ["storage.k8s.io"],
            "resources": ["storageclasses"],
            "verbs": ["get", "list", "watch"],
        }),
        json!({
            "apiGroups": ["networking.k8s.io"],
            "resources": ["ingressclasses"],
            "verbs": ["get", "list", "watch"],
        }),
        json!({
            "apiGroups": [""],
            "resources": ["namespaces"],
            "resourceNames": ["kube-system"],
            "verbs": ["get"],
        }),
    ]
}

fn build_pod_spec(spec: &ObserverInstallationSpec) -> (Value, Value) {
    let mut pod_labels = serde_json::Map::new();
    pod_labels.insert(
        String::from("app.kubernetes.io/name"),
        json!("fdai-cluster-observer"),
    );
    pod_labels.insert(String::from("app.kubernetes.io/instance"), json!(spec.name));
    pod_labels.insert(String::from(MANAGED_BY_LABEL), json!(OBSERVER_FIELD_MANAGER));
    if spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
        pod_labels.insert(String::from("azure.workload.identity/use"), json!("true"));
    }

    let container_security = json!({
        "privileged": false,
        "allowPrivilegeEscalation": false,
        "readOnlyRootFilesystem": true,
        "capabilities": { "drop": ["ALL"] },
        "runAsNonRoot": true,
        "runAsUser": 10001,
        "runAsGroup": 10001,
        "seccompProfile": { "type": "RuntimeDefault" }
    });

    let mut volume_mounts = vec![
        json!({ "name": "api-identity", "mountPath": "/api-identity", "readOnly": true }),
        json!({ "name": "ring-buffer", "mountPath": "/spool" }),
    ];
    let mut volumes = vec![json!({
        "name": "api-identity",
        "projected": {
            "defaultMode": 0o440,
            "sources": [
                { "serviceAccountToken": { "path": "token", "expirationSeconds": 600 } },
                { "configMap": { "name": "kube-root-ca.crt", "items": [{ "key": "ca.crt", "path": "ca.crt" }] } }
            ]
        }
    })];

    if spec.workload_shape == WorkloadShape::InformerDeployment {
        volumes.push(json!({
            "name": "ring-buffer",
            "emptyDir": { "medium": "Memory", "sizeLimit": "64Mi" }
        }));
    }

    match spec.auth_profile {
        AuthProfile::EntraWorkloadIdentity => {
            let audience = spec
                .entra_workload_identity
                .as_ref()
                .map_or("api://AzureADTokenExchange", |c| c.audience.as_str());
            volume_mounts.push(json!({
                "name": "entra-oidc-token",
                "mountPath": "/var/run/secrets/azure/tokens",
                "readOnly": true
            }));
            volumes.push(json!({
                "name": "entra-oidc-token",
                "projected": {
                    "defaultMode": 0o440,
                    "sources": [{
                        "serviceAccountToken": {
                            "path": "azure-identity-token",
                            "audience": audience,
                            "expirationSeconds": 3600
                        }
                    }]
                }
            }));
        }
        AuthProfile::AutoRotatedMtls => {
            let driver = spec
                .auto_rotated_mtls
                .as_ref()
                .map_or("csi.spiffe.io", |c| c.csi_driver_name.as_str());
            volume_mounts.push(json!({
                "name": "auto-mtls-svid",
                "mountPath": "/private/svid",
                "readOnly": true
            }));
            volumes.push(json!({
                "name": "auto-mtls-svid",
                "csi": { "driver": driver, "readOnly": true }
            }));
        }
        AuthProfile::StaticSecretMtls => {
            let secret_name = spec
                .static_secret_name
                .as_deref()
                .unwrap_or("observer-mtls-deprecated");
            volume_mounts.push(json!({
                "name": "static-mtls-secret",
                "mountPath": "/private/material",
                "readOnly": true
            }));
            volumes.push(json!({
                "name": "static-mtls-secret",
                "secret": { "secretName": secret_name, "defaultMode": 0o440 }
            }));
        }
    }

    let mut pod_spec = serde_json::Map::new();
    pod_spec.insert(String::from("hostNetwork"), json!(false));
    pod_spec.insert(String::from("hostPID"), json!(false));
    pod_spec.insert(String::from("hostIPC"), json!(false));
    pod_spec.insert(String::from("serviceAccountName"), json!(spec.name));
    pod_spec.insert(String::from("automountServiceAccountToken"), json!(false));
    pod_spec.insert(String::from("terminationGracePeriodSeconds"), json!(15));
    if let Some(ref pc) = spec.priority_class_name {
        pod_spec.insert(String::from("priorityClassName"), json!(pc));
    }
    pod_spec.insert(
        String::from("securityContext"),
        json!({
            "runAsNonRoot": true,
            "runAsUser": 10001,
            "runAsGroup": 10001,
            "fsGroup": 10001,
            "seccompProfile": { "type": "RuntimeDefault" }
        }),
    );

    // Placement policy: NEVER schedule on system pool by default.
    match spec.placement_profile {
        PlacementProfile::UserOrOpsPoolPreferred => {
            pod_spec.insert(
                String::from("affinity"),
                json!({
                    "nodeAffinity": {
                        "preferredDuringSchedulingIgnoredDuringExecution": [{
                            "weight": 100,
                            "preference": {
                                "matchExpressions": [{
                                    "key": AKS_POOL_MODE_LABEL,
                                    "operator": "In",
                                    "values": ["user"]
                                }]
                            }
                        }]
                    }
                }),
            );
            pod_spec.insert(String::from("tolerations"), json!([]));
        }
        PlacementProfile::DedicatedOpsPool => {
            let mut selector = serde_json::Map::new();
            selector.insert(String::from(AKS_POOL_MODE_LABEL), json!("user"));
            if let Some((ref k, ref v)) = spec.dedicated_pool_label {
                selector.insert(k.clone(), json!(v));
            }
            pod_spec.insert(String::from("nodeSelector"), Value::Object(selector));
            pod_spec.insert(String::from("tolerations"), json!([]));
        }
        PlacementProfile::ExplicitSystemFallback => {
            pod_spec.insert(
                String::from("affinity"),
                json!({
                    "nodeAffinity": {
                        "preferredDuringSchedulingIgnoredDuringExecution": [{
                            "weight": 100,
                            "preference": {
                                "matchExpressions": [{
                                    "key": AKS_POOL_MODE_LABEL,
                                    "operator": "In",
                                    "values": ["user"]
                                }]
                            }
                        }]
                    }
                }),
            );
            pod_spec.insert(
                String::from("tolerations"),
                json!([{
                    "key": CRITICAL_ADDONS_TAINT_KEY,
                    "operator": "Equal",
                    "value": "true",
                    "effect": "NoSchedule"
                }]),
            );
        }
    }

    let mut args = vec![
        String::from("informer-serve"),
        String::from("--gateway-origin"),
        spec.gateway_origin.clone(),
        String::from("--auth-profile"),
        String::from(spec.auth_profile.as_str()),
        String::from("--rbac-profile"),
        String::from(spec.rbac_profile.as_str()),
        String::from("--lease-name"),
        spec.name.clone(),
        String::from("--lease-namespace"),
        spec.namespace.clone(),
    ];
    if spec.rbac_profile == RbacProfile::NamespaceScopedAllowlist {
        args.push(String::from("--allowed-namespaces"));
        args.push(spec.allowed_namespaces.join(","));
    }

    let mut container_env: Vec<Value> = Vec::new();
    if let Some(ref wi) = spec.entra_workload_identity {
        if spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
            container_env.push(json!({ "name": "AZURE_CLIENT_ID", "value": wi.client_id }));
            container_env.push(json!({ "name": "AZURE_TENANT_ID", "value": wi.tenant_id }));
            container_env.push(json!({
                "name": "AZURE_FEDERATED_TOKEN_FILE",
                "value": "/var/run/secrets/azure/tokens/azure-identity-token"
            }));
            container_env.push(json!({
                "name": "AZURE_AUTHORITY_HOST",
                "value": "https://login.microsoftonline.com/"
            }));
        }
    }

    pod_spec.insert(
        String::from("containers"),
        json!([{
            "name": "observer",
            "image": spec.image,
            "imagePullPolicy": "IfNotPresent",
            "args": args,
            "env": container_env,
            "securityContext": container_security,
            "resources": {
                "requests": {
                    "cpu": format!("{}m", spec.cpu_request_millicores),
                    "memory": format!("{}Mi", spec.memory_request_mib)
                },
                "limits": {
                    "cpu": format!("{}m", spec.cpu_limit_millicores),
                    "memory": format!("{}Mi", spec.memory_limit_mib)
                }
            },
            "livenessProbe": {
                "exec": { "command": ["/usr/local/bin/fdai-aks-observer", "--self-test"] },
                "initialDelaySeconds": 15,
                "periodSeconds": 30,
                "timeoutSeconds": 5,
                "failureThreshold": 3
            },
            "readinessProbe": {
                "exec": { "command": ["/usr/local/bin/fdai-aks-observer", "--self-test"] },
                "initialDelaySeconds": 5,
                "periodSeconds": 15,
                "timeoutSeconds": 5,
                "failureThreshold": 2
            },
            "volumeMounts": volume_mounts
        }]),
    );
    pod_spec.insert(String::from("volumes"), Value::Array(volumes));

    (Value::Object(pod_labels), Value::Object(pod_spec))
}

fn build_network_policy_document(spec: &ObserverInstallationSpec, labels: &Value, ann: &Value) -> Value {
    match spec.network_policy_mode {
        NetworkPolicyMode::StandardNetworkPolicy => {
            let mut gateway_to: Vec<Value> = spec
                .gateway_cidrs
                .iter()
                .map(|c| json!({ "ipBlock": { "cidr": c } }))
                .collect();
            if let Some(ref peer) = spec.gateway_peer {
                gateway_to.push(json!({
                    "namespaceSelector": { "matchLabels": { "kubernetes.io/metadata.name": peer.namespace } },
                    "podSelector": { "matchLabels": peer.labels }
                }));
            }
            let api_to: Vec<Value> = spec
                .api_cidrs
                .iter()
                .map(|c| json!({ "ipBlock": { "cidr": c } }))
                .collect();
            let mut dns_to: Vec<Value> = spec
                .dns_cidrs
                .iter()
                .map(|c| json!({ "ipBlock": { "cidr": c } }))
                .collect();
            dns_to.push(json!({
                "namespaceSelector": { "matchLabels": { "kubernetes.io/metadata.name": "kube-system" } },
                "podSelector": { "matchLabels": { "k8s-app": "kube-dns" } }
            }));
            json!({
                "apiVersion": "networking.k8s.io/v1",
                "kind": "NetworkPolicy",
                "metadata": {
                    "name": spec.name,
                    "namespace": spec.namespace,
                    "labels": labels,
                    "annotations": ann
                },
                "spec": {
                    "podSelector": { "matchLabels": { "app.kubernetes.io/instance": spec.name } },
                    "policyTypes": ["Ingress", "Egress"],
                    "ingress": [],
                    "egress": [
                        { "to": gateway_to, "ports": [{ "protocol": "TCP", "port": spec.gateway_port }] },
                        { "to": api_to, "ports": [{ "protocol": "TCP", "port": spec.api_port }] },
                        { "to": dns_to, "ports": [{ "protocol": "UDP", "port": 53 }, { "protocol": "TCP", "port": 53 }] }
                    ]
                }
            })
        }
        NetworkPolicyMode::CiliumNetworkPolicy => {
            let mut dns_rules: Vec<Value> = spec
                .gateway_fqdns
                .iter()
                .map(|f| json!({ "matchName": f }))
                .collect();
            if spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
                dns_rules.push(json!({ "matchName": "login.microsoftonline.com" }));
            }
            dns_rules.push(json!({ "matchPattern": "*.svc.cluster.local" }));

            let mut egress: Vec<Value> = vec![
                // Resilient to Private Endpoint IP drift & API Server VNet Integration DNAT.
                json!({
                    "toEntities": ["kube-apiserver"],
                    "toPorts": [{
                        "ports": [{ "port": spec.api_port.to_string(), "protocol": "TCP" }]
                    }]
                }),
                // Mandatory Cilium L7 DNS visibility rules so `toFQDNs` caches gateway & Entra IPs.
                json!({
                    "toEndpoints": [{
                        "matchLabels": {
                            "io.kubernetes.pod.namespace": "kube-system",
                            "k8s-app": "kube-dns"
                        }
                    }],
                    "toPorts": [{
                        "ports": [
                            { "port": "53", "protocol": "UDP" },
                            { "port": "53", "protocol": "TCP" }
                        ],
                        "rules": {
                            "dns": dns_rules
                        }
                    }]
                }),
            ];
            if spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
                egress.push(json!({
                    "toFQDNs": [{ "matchName": "login.microsoftonline.com" }],
                    "toPorts": [{
                        "ports": [{ "port": "443", "protocol": "TCP" }]
                    }]
                }));
            }
            if !spec.gateway_cidrs.is_empty() {
                egress.push(json!({
                    "toCIDR": spec.gateway_cidrs,
                    "toPorts": [{
                        "ports": [{ "port": spec.gateway_port.to_string(), "protocol": "TCP" }]
                    }]
                }));
            }
            if !spec.gateway_fqdns.is_empty() {
                let fqdns: Vec<Value> = spec
                    .gateway_fqdns
                    .iter()
                    .map(|f| json!({ "matchName": f }))
                    .collect();
                egress.push(json!({
                    "toFQDNs": fqdns,
                    "toPorts": [{
                        "ports": [{ "port": spec.gateway_port.to_string(), "protocol": "TCP" }]
                    }]
                }));
            }
            if let Some(ref peer) = spec.gateway_peer {
                let mut match_labels = serde_json::Map::new();
                match_labels.insert(
                    String::from("io.kubernetes.pod.namespace"),
                    json!(peer.namespace),
                );
                for (k, v) in &peer.labels {
                    match_labels.insert(k.clone(), json!(v));
                }
                egress.push(json!({
                    "toEndpoints": [{ "matchLabels": Value::Object(match_labels) }],
                    "toPorts": [{
                        "ports": [{ "port": spec.gateway_port.to_string(), "protocol": "TCP" }]
                    }]
                }));
            }
            json!({
                "apiVersion": "cilium.io/v2",
                "kind": "CiliumNetworkPolicy",
                "metadata": {
                    "name": spec.name,
                    "namespace": spec.namespace,
                    "labels": labels,
                    "annotations": ann
                },
                "spec": {
                    "endpointSelector": { "matchLabels": { "app.kubernetes.io/instance": spec.name } },
                    "ingress": [],
                    "egress": egress
                }
            })
        }
    }
}

/// Render a hardened, self-verified Pure-Rust AKS Outbound Observer manifest bundle.
pub fn render_observer_bundle(
    spec: &ObserverInstallationSpec,
) -> Result<RenderedManifestBundle, &'static str> {
    spec.validate()?;

    let labels = observer_labels(spec);
    let ann = observer_annotations(spec);
    let mut warnings: Vec<String> = Vec::new();
    let mut documents: Vec<Value> = Vec::new();

    if spec.auth_profile == AuthProfile::StaticSecretMtls {
        warnings.push(String::from(
            "static_secret_mtls is deprecated; prefer entra_workload_identity or auto_rotated_mtls",
        ));
    }
    if spec.placement_profile == PlacementProfile::ExplicitSystemFallback {
        warnings.push(String::from(
            "explicit_system_fallback enabled: tolerates CriticalAddonsOnly=true:NoSchedule with strict CPU/memory limits and non-critical priority",
        ));
    }
    if spec.rbac_profile == RbacProfile::ClusterWideReadOnly {
        warnings.push(String::from(
            "cluster_wide_read_only grants cluster-wide Pod list; consider namespace_scoped_allowlist to minimize Pod spec plaintext env blast radius",
        ));
    }
    if spec.allowed_namespaces.iter().any(|ns| ns == "kube-system") {
        warnings.push(String::from(
            "kube-system namespace included in allowed_namespaces; confirm system namespace metadata exposure is approved",
        ));
    }

    // 1. Dedicated restricted Namespace
    documents.push(json!({
        "apiVersion": "v1",
        "kind": "Namespace",
        "metadata": {
            "name": spec.namespace,
            "labels": {
                MANAGED_BY_LABEL: OBSERVER_FIELD_MANAGER,
                "pod-security.kubernetes.io/enforce": "restricted",
                "pod-security.kubernetes.io/audit": "restricted",
                "pod-security.kubernetes.io/warn": "restricted"
            },
            "annotations": ann
        }
    }));

    // 2. ServiceAccount (secretless Entra Workload ID annotation when configured)
    let mut sa_annotations = ann.as_object().cloned().unwrap_or_default();
    if let Some(ref wi) = spec.entra_workload_identity {
        if spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
            sa_annotations.insert(
                String::from("azure.workload.identity/client-id"),
                json!(wi.client_id),
            );
            sa_annotations.insert(
                String::from("azure.workload.identity/tenant-id"),
                json!(wi.tenant_id),
            );
        }
    }
    documents.push(json!({
        "apiVersion": "v1",
        "kind": "ServiceAccount",
        "automountServiceAccountToken": false,
        "metadata": {
            "name": spec.name,
            "namespace": spec.namespace,
            "labels": labels,
            "annotations": Value::Object(sa_annotations)
        }
    }));

    // 3. Leader-election Lease Role (strictly single-resource in observer's own namespace)
    let lease_role_name = format!("{}-lease", spec.name);
    documents.push(json!({
        "apiVersion": "rbac.authorization.k8s.io/v1",
        "kind": "Role",
        "metadata": {
            "name": lease_role_name,
            "namespace": spec.namespace,
            "labels": labels,
            "annotations": ann
        },
        "rules": [{
            "apiGroups": ["coordination.k8s.io"],
            "resources": ["leases"],
            "resourceNames": [spec.name],
            "verbs": ["get", "update"]
        }, {
            "apiGroups": ["coordination.k8s.io"],
            "resources": ["leases"],
            "verbs": ["create"]
        }]
    }));
    documents.push(json!({
        "apiVersion": "rbac.authorization.k8s.io/v1",
        "kind": "RoleBinding",
        "metadata": {
            "name": lease_role_name,
            "namespace": spec.namespace,
            "labels": labels,
            "annotations": ann
        },
        "roleRef": {
            "apiGroup": "rbac.authorization.k8s.io",
            "kind": "Role",
            "name": lease_role_name
        },
        "subjects": [{
            "kind": "ServiceAccount",
            "name": spec.name,
            "namespace": spec.namespace
        }]
    }));

    // 4. Observation RBAC (ClusterWideReadOnly vs NamespaceScopedAllowlist)
    match spec.rbac_profile {
        RbacProfile::ClusterWideReadOnly => {
            let rules = build_read_only_rules(true);
            documents.push(json!({
                "apiVersion": "rbac.authorization.k8s.io/v1",
                "kind": "ClusterRole",
                "metadata": {
                    "name": spec.name,
                    "labels": labels,
                    "annotations": ann
                },
                "rules": rules
            }));
            documents.push(json!({
                "apiVersion": "rbac.authorization.k8s.io/v1",
                "kind": "ClusterRoleBinding",
                "metadata": {
                    "name": spec.name,
                    "labels": labels,
                    "annotations": ann
                },
                "roleRef": {
                    "apiGroup": "rbac.authorization.k8s.io",
                    "kind": "ClusterRole",
                    "name": spec.name
                },
                "subjects": [{
                    "kind": "ServiceAccount",
                    "name": spec.name,
                    "namespace": spec.namespace
                }]
            }));
        }
        RbacProfile::NamespaceScopedAllowlist => {
            let ns_rules = build_read_only_rules(false);
            let mut unique_ns: BTreeSet<&str> = BTreeSet::new();
            for ns in &spec.allowed_namespaces {
                if !unique_ns.insert(ns.as_str()) {
                    continue;
                }
                documents.push(json!({
                    "apiVersion": "rbac.authorization.k8s.io/v1",
                    "kind": "Role",
                    "metadata": {
                        "name": spec.name,
                        "namespace": ns,
                        "labels": labels,
                        "annotations": ann
                    },
                    "rules": ns_rules
                }));
                documents.push(json!({
                    "apiVersion": "rbac.authorization.k8s.io/v1",
                    "kind": "RoleBinding",
                    "metadata": {
                        "name": spec.name,
                        "namespace": ns,
                        "labels": labels,
                        "annotations": ann
                    },
                    "roleRef": {
                        "apiGroup": "rbac.authorization.k8s.io",
                        "kind": "Role",
                        "name": spec.name
                    },
                    "subjects": [{
                        "kind": "ServiceAccount",
                        "name": spec.name,
                        "namespace": spec.namespace
                    }]
                }));
            }
            if spec.include_cluster_node_read {
                let meta_name = format!("{}-cluster-meta", spec.name);
                documents.push(json!({
                    "apiVersion": "rbac.authorization.k8s.io/v1",
                    "kind": "ClusterRole",
                    "metadata": {
                        "name": meta_name,
                        "labels": labels,
                        "annotations": ann
                    },
                    "rules": build_cluster_metadata_only_rules()
                }));
                documents.push(json!({
                    "apiVersion": "rbac.authorization.k8s.io/v1",
                    "kind": "ClusterRoleBinding",
                    "metadata": {
                        "name": meta_name,
                        "labels": labels,
                        "annotations": ann
                    },
                    "roleRef": {
                        "apiGroup": "rbac.authorization.k8s.io",
                        "kind": "ClusterRole",
                        "name": meta_name
                    },
                    "subjects": [{
                        "kind": "ServiceAccount",
                        "name": spec.name,
                        "namespace": spec.namespace
                    }]
                }));
            }
        }
    }

    // 5. Workload (InformerDeployment default vs opt-in AirgappedStatefulSetPvc)
    let (pod_labels, pod_spec) = build_pod_spec(spec);
    match spec.workload_shape {
        WorkloadShape::InformerDeployment => {
            documents.push(json!({
                "apiVersion": "apps/v1",
                "kind": "Deployment",
                "metadata": {
                    "name": spec.name,
                    "namespace": spec.namespace,
                    "labels": labels,
                    "annotations": ann
                },
                "spec": {
                    "replicas": 1,
                    "revisionHistoryLimit": 2,
                    "strategy": { "type": "Recreate" },
                    "selector": { "matchLabels": { "app.kubernetes.io/instance": spec.name } },
                    "template": {
                        "metadata": { "labels": pod_labels, "annotations": ann },
                        "spec": pod_spec
                    }
                }
            }));
        }
        WorkloadShape::AirgappedStatefulSetPvc => {
            let sc = spec.storage_class.as_deref().unwrap_or("managed-csi");
            documents.push(json!({
                "apiVersion": "apps/v1",
                "kind": "StatefulSet",
                "metadata": {
                    "name": spec.name,
                    "namespace": spec.namespace,
                    "labels": labels,
                    "annotations": ann
                },
                "spec": {
                    "serviceName": spec.name,
                    "replicas": 1,
                    "revisionHistoryLimit": 2,
                    "selector": { "matchLabels": { "app.kubernetes.io/instance": spec.name } },
                    "template": {
                        "metadata": { "labels": pod_labels, "annotations": ann },
                        "spec": pod_spec
                    },
                    "volumeClaimTemplates": [{
                        "metadata": { "name": "ring-buffer" },
                        "spec": {
                            "accessModes": ["ReadWriteOnce"],
                            "storageClassName": sc,
                            "resources": { "requests": { "storage": "1Gi" } }
                        }
                    }]
                }
            }));
        }
    }

    // 6. Egress Network Policy (CiliumNetworkPolicy or Standard NetworkPolicy)
    documents.push(build_network_policy_document(spec, &labels, &ann));

    let manifest_digest = compute_manifest_digest(&documents);
    let bundle = RenderedManifestBundle {
        schema_version: String::from("2.0.0"),
        target_ref: spec.target_ref.clone(),
        placement_profile: spec.placement_profile,
        workload_shape: spec.workload_shape,
        rbac_profile: spec.rbac_profile,
        auth_profile: spec.auth_profile,
        network_policy_mode: spec.network_policy_mode,
        documents,
        recipe_digest: spec.canonical_recipe_digest_hex(),
        manifest_digest,
        execution_authority: false,
        approval_required: true,
        warnings,
        security_invariants_verified: true,
    };
    verify_rendered_bundle(&bundle, spec)?;
    Ok(bundle)
}

fn verify_container_pss_restricted(c: &Value) -> Result<(), &'static str> {
    let image = c.get("image").and_then(Value::as_str).unwrap_or("");
    if !is_pinned_image_digest(image) {
        return Err("container image must be @sha256: digest-pinned");
    }
    let sc = c
        .get("securityContext")
        .and_then(Value::as_object)
        .ok_or("container missing securityContext")?;
    if sc.get("privileged").and_then(Value::as_bool) != Some(false)
        || sc.get("allowPrivilegeEscalation").and_then(Value::as_bool) != Some(false)
        || sc.get("readOnlyRootFilesystem").and_then(Value::as_bool) != Some(true)
        || sc.get("runAsNonRoot").and_then(Value::as_bool) != Some(true)
    {
        return Err("container violates Pod Security Standard 'restricted'");
    }
    let uid = sc.get("runAsUser").and_then(Value::as_u64).unwrap_or(0);
    if uid == 0 {
        return Err("container runAsUser must be non-zero");
    }
    let drops_all = sc
        .get("capabilities")
        .and_then(|cap| cap.get("drop"))
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.len() == 1 && arr.first().and_then(Value::as_str) == Some("ALL"));
    if !drops_all {
        return Err("container must drop ALL Linux capabilities");
    }
    let seccomp_ok = sc
        .get("seccompProfile")
        .and_then(|s| s.get("type"))
        .and_then(Value::as_str)
        == Some("RuntimeDefault");
    if !seccomp_ok {
        return Err("container must set seccompProfile.type=RuntimeDefault");
    }
    Ok(())
}

/// Independent fail-closed guard verifying rendered manifests before any apply/GitOps export.
pub fn verify_rendered_bundle(
    bundle: &RenderedManifestBundle,
    spec: &ObserverInstallationSpec,
) -> Result<(), &'static str> {
    if bundle.execution_authority || spec.execution_authority {
        return Err("bundle must never claim execution_authority=true");
    }
    if bundle.recipe_digest != spec.canonical_recipe_digest_hex() {
        return Err("bundle recipe_digest does not match canonical spec digest");
    }
    if bundle.manifest_digest != compute_manifest_digest(&bundle.documents) {
        return Err("bundle manifest_digest does not match rendered documents SHA-256");
    }
    if bundle.documents.is_empty() {
        return Err("bundle contains no Kubernetes documents");
    }

    let lease_role_name = format!("{}-lease", spec.name);
    let cluster_meta_role_name = format!("{}-cluster-meta", spec.name);
    let mut allowed_ns_set: BTreeSet<&str> = BTreeSet::new();
    allowed_ns_set.insert(spec.namespace.as_str());
    for ns in &spec.allowed_namespaces {
        allowed_ns_set.insert(ns.as_str());
    }

    let mut netpol_count = 0_usize;
    let mut workload_count = 0_usize;

    for doc in &bundle.documents {
        let kind = doc.get("kind").and_then(Value::as_str).unwrap_or("");
        if !ALLOWED_RENDERED_KINDS.contains(&kind) {
            return Err("rendered document kind is not in ALLOWED_RENDERED_KINDS");
        }
        let metadata = doc.get("metadata").and_then(Value::as_object);
        let Some(meta) = metadata else {
            return Err("document missing metadata");
        };
        let auth_flag = meta
            .get("annotations")
            .and_then(Value::as_object)
            .and_then(|a| a.get(EXECUTION_AUTHORITY_ANNOTATION))
            .and_then(Value::as_str);
        if auth_flag != Some("false") {
            return Err("every rendered document must annotate fdai.dev/execution-authority=false");
        }

        // Enforce strict namespace isolation on all namespaced documents.
        if !matches!(kind, "Namespace" | "ClusterRole" | "ClusterRoleBinding") {
            let doc_ns = meta.get("namespace").and_then(Value::as_str).unwrap_or("");
            if matches!(kind, "Role" | "RoleBinding") {
                if !allowed_ns_set.contains(doc_ns) {
                    return Err("Role/RoleBinding targets a namespace outside observer allowlist");
                }
            } else if doc_ns != spec.namespace {
                return Err("observer workload/SA/policy must live exclusively in spec.namespace");
            }
        }

        if kind == "Namespace" {
            let ns_name = meta.get("name").and_then(Value::as_str).unwrap_or("");
            if !is_valid_observer_namespace(ns_name) {
                return Err("Namespace must be a dedicated non-system namespace");
            }
            let pss = meta
                .get("labels")
                .and_then(Value::as_object)
                .and_then(|l| l.get("pod-security.kubernetes.io/enforce"))
                .and_then(Value::as_str);
            if pss != Some("restricted") {
                return Err("Namespace must enforce Pod Security Standard 'restricted'");
            }
        }

        if kind == "ServiceAccount" {
            if meta.get("name").and_then(Value::as_str) != Some(spec.name.as_str()) {
                return Err("ServiceAccount name does not match spec.name");
            }
            if doc
                .get("automountServiceAccountToken")
                .and_then(Value::as_bool)
                != Some(false)
            {
                return Err("ServiceAccount must disable automountServiceAccountToken");
            }
            let sa_client_id = meta
                .get("annotations")
                .and_then(Value::as_object)
                .and_then(|a| a.get("azure.workload.identity/client-id"))
                .and_then(Value::as_str);
            match spec.auth_profile {
                AuthProfile::EntraWorkloadIdentity => {
                    let expected_cid = spec
                        .entra_workload_identity
                        .as_ref()
                        .map(|c| c.client_id.as_str());
                    if sa_client_id != expected_cid {
                        return Err("ServiceAccount azure.workload.identity/client-id mismatch");
                    }
                }
                _ => {
                    if sa_client_id.is_some() {
                        return Err(
                            "unexpected azure.workload.identity/client-id on non-Entra ServiceAccount",
                        );
                    }
                }
            }
        }

        if kind == "RoleBinding" || kind == "ClusterRoleBinding" {
            let role_ref = doc
                .get("roleRef")
                .and_then(Value::as_object)
                .ok_or("RBAC binding missing roleRef")?;
            let bound_role = role_ref.get("name").and_then(Value::as_str).unwrap_or("");
            if FORBIDDEN_BOUND_ROLE_NAMES.contains(&bound_role) {
                return Err("RBAC binding must never bind cluster-admin/admin/edit/system:masters");
            }
            let expected_role_ok = bound_role == spec.name
                || bound_role == lease_role_name
                || bound_role == cluster_meta_role_name;
            if !expected_role_ok {
                return Err("RBAC binding references an unexpected role name");
            }
            let subjects = doc
                .get("subjects")
                .and_then(Value::as_array)
                .ok_or("RBAC binding missing subjects")?;
            if subjects.len() != 1 {
                return Err("RBAC binding must bind exactly one observer ServiceAccount");
            }
            let subj = &subjects[0];
            if subj.get("kind").and_then(Value::as_str) != Some("ServiceAccount")
                || subj.get("name").and_then(Value::as_str) != Some(spec.name.as_str())
                || subj.get("namespace").and_then(Value::as_str) != Some(spec.namespace.as_str())
            {
                return Err("RBAC binding subject does not match the exact observer ServiceAccount");
            }
        }

        if kind == "ClusterRole" || kind == "Role" {
            let role_name = meta.get("name").and_then(Value::as_str).unwrap_or("");
            let is_observer_lease_role = kind == "Role"
                && role_name == lease_role_name
                && meta.get("namespace").and_then(Value::as_str) == Some(spec.namespace.as_str());
            let Some(rules) = doc.get("rules").and_then(Value::as_array) else {
                return Err("RBAC role missing rules array");
            };
            for rule in rules {
                let api_groups = rule
                    .get("apiGroups")
                    .and_then(Value::as_array)
                    .ok_or("RBAC rule missing apiGroups")?;
                let resources = rule
                    .get("resources")
                    .and_then(Value::as_array)
                    .ok_or("RBAC rule missing resources")?;
                let verbs = rule
                    .get("verbs")
                    .and_then(Value::as_array)
                    .ok_or("RBAC rule missing verbs")?;
                for g in api_groups {
                    if g.as_str() == Some("*") {
                        return Err("RBAC wildcard apiGroup '*' is forbidden");
                    }
                }
                for r in resources {
                    let r_str = r.as_str().ok_or("RBAC resource must be a string")?;
                    if FORBIDDEN_OBSERVER_RESOURCES.contains(&r_str) {
                        return Err(
                            "RBAC grants forbidden resource (secrets/configmaps/exec/wildcard)",
                        );
                    }
                    if kind == "ClusterRole"
                        && spec.rbac_profile == RbacProfile::NamespaceScopedAllowlist
                        && r_str == "pods"
                    {
                        return Err(
                            "namespace_scoped_allowlist must not grant cluster-wide pods read",
                        );
                    }
                }
                if is_observer_lease_role {
                    let group_ok = api_groups.len() == 1
                        && api_groups.first().and_then(Value::as_str)
                            == Some("coordination.k8s.io");
                    let res_ok = resources.len() == 1
                        && resources.first().and_then(Value::as_str) == Some("leases");
                    if !group_ok || !res_ok {
                        return Err(
                            "leader-election Role may only access coordination.k8s.io leases",
                        );
                    }
                    let mut has_mutating_existing = false;
                    for v in verbs {
                        let v_str = v.as_str().ok_or("RBAC verb must be a string")?;
                        if !matches!(v_str, "get" | "create" | "update") {
                            return Err("leader-election Role verb must be get/create/update");
                        }
                        if matches!(v_str, "get" | "update") {
                            has_mutating_existing = true;
                        }
                    }
                    if has_mutating_existing {
                        let rn_ok = rule
                            .get("resourceNames")
                            .and_then(Value::as_array)
                            .is_some_and(|arr| {
                                arr.len() == 1
                                    && arr.first().and_then(Value::as_str)
                                        == Some(spec.name.as_str())
                            });
                        if !rn_ok {
                            return Err(
                                "leader-election get/update must pin resourceNames to observer name",
                            );
                        }
                    }
                } else {
                    for v in verbs {
                        let v_str = v.as_str().ok_or("RBAC verb must be a string")?;
                        if FORBIDDEN_OBSERVER_WRITE_VERBS.contains(&v_str)
                            || !matches!(v_str, "get" | "list" | "watch")
                        {
                            return Err(
                                "observer RBAC must remain strictly read-only (get/list/watch)",
                            );
                        }
                    }
                }
            }
        }

        if kind == "NetworkPolicy" || kind == "CiliumNetworkPolicy" {
            netpol_count += 1;
            let net_spec = doc
                .get("spec")
                .and_then(Value::as_object)
                .ok_or("network policy missing spec")?;
            let ingress_empty = net_spec
                .get("ingress")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty);
            if !ingress_empty {
                return Err("observer network policy must deny all ingress (ingress: [])");
            }
            let egress_arr = net_spec
                .get("egress")
                .and_then(Value::as_array)
                .ok_or("observer network policy missing egress rules")?;
            if egress_arr.is_empty() {
                return Err("observer network policy must declare bounded egress rules");
            }
            let egress_text = Value::Array(egress_arr.clone()).to_string();
            if egress_text.contains("\"0.0.0.0/0\"")
                || egress_text.contains("\"::/0\"")
                || egress_text.contains("\"world\"")
                || egress_text.contains("\"all\"")
            {
                return Err("observer network policy forbids wildcard egress (0.0.0.0/0, ::/0, world, all)");
            }
            if kind == "CiliumNetworkPolicy"
                && egress_text.contains("\"toFQDNs\"")
                && !(egress_text.contains("\"rules\"") && egress_text.contains("\"dns\""))
            {
                return Err(
                    "CiliumNetworkPolicy with toFQDNs requires L7 rules.dns visibility on port 53",
                );
            }
        }

        if kind == "Deployment" || kind == "StatefulSet" {
            workload_count += 1;
            let replicas = doc
                .get("spec")
                .and_then(|s| s.get("replicas"))
                .and_then(Value::as_u64);
            if replicas != Some(1) {
                return Err("observer Deployment/StatefulSet must pin spec.replicas == 1");
            }
            let pod_spec = doc
                .get("spec")
                .and_then(|s| s.get("template"))
                .and_then(|t| t.get("spec"))
                .and_then(Value::as_object)
                .ok_or("workload missing pod template spec")?;
            for host_flag in ["hostNetwork", "hostPID", "hostIPC"] {
                if pod_spec.get(host_flag).and_then(Value::as_bool) != Some(false) {
                    return Err("workload must disable hostNetwork/hostPID/hostIPC");
                }
            }
            if pod_spec
                .get("automountServiceAccountToken")
                .and_then(Value::as_bool)
                != Some(false)
            {
                return Err("workload must disable automountServiceAccountToken");
            }
            let pod_sc = pod_spec
                .get("securityContext")
                .and_then(Value::as_object)
                .ok_or("pod template missing securityContext")?;
            let pod_uid = pod_sc.get("runAsUser").and_then(Value::as_u64).unwrap_or(0);
            if pod_sc.get("runAsNonRoot").and_then(Value::as_bool) != Some(true)
                || pod_uid == 0
                || pod_sc
                    .get("seccompProfile")
                    .and_then(|s| s.get("type"))
                    .and_then(Value::as_str)
                    != Some("RuntimeDefault")
            {
                return Err("pod securityContext must enforce runAsNonRoot, non-zero runAsUser, and RuntimeDefault seccomp");
            }
            if let Some(pc) = pod_spec.get("priorityClassName").and_then(Value::as_str) {
                if FORBIDDEN_SYSTEM_PRIORITIES.contains(&pc) {
                    return Err("workload must not use system-critical priorityClassName");
                }
            }
            let has_critical_tol = pod_spec
                .get("tolerations")
                .and_then(Value::as_array)
                .is_some_and(|tols| {
                    tols.iter().any(|t| {
                        t.get("key").and_then(Value::as_str) == Some(CRITICAL_ADDONS_TAINT_KEY)
                    })
                });
            if has_critical_tol
                && !(spec.placement_profile == PlacementProfile::ExplicitSystemFallback
                    && spec.system_fallback_approved)
            {
                return Err(
                    "CriticalAddonsOnly toleration detected without approved explicit_system_fallback",
                );
            }
            if let Some(ephem) = pod_spec.get("ephemeralContainers").and_then(Value::as_array) {
                if !ephem.is_empty() {
                    return Err("ephemeralContainers are forbidden in observer workload");
                }
            }
            if let Some(inits) = pod_spec.get("initContainers").and_then(Value::as_array) {
                for init_c in inits {
                    verify_container_pss_restricted(init_c)?;
                }
            }
            if let Some(vols) = pod_spec.get("volumes").and_then(Value::as_array) {
                for v in vols {
                    if v.get("hostPath").is_some() {
                        return Err("hostPath volumes are forbidden in observer workload");
                    }
                    if let Some(empty_dir) = v.get("emptyDir").and_then(Value::as_object) {
                        if empty_dir.get("sizeLimit").and_then(Value::as_str).is_none() {
                            return Err("emptyDir volumes must declare an explicit sizeLimit");
                        }
                    }
                }
            }
            let containers = pod_spec
                .get("containers")
                .and_then(Value::as_array)
                .ok_or("workload missing containers")?;
            if containers.is_empty() {
                return Err("workload must define at least one container");
            }
            for c in containers {
                verify_container_pss_restricted(c)?;
            }
        }
    }

    if netpol_count != 1 {
        return Err("bundle must contain exactly one NetworkPolicy or CiliumNetworkPolicy");
    }
    if workload_count != 1 {
        return Err("bundle must contain exactly one observer Deployment or StatefulSet");
    }
    Ok(())
}

/// Audit Azure IAM role assignments and actions for AKS Private Cluster least-privilege compliance.
#[must_use]
pub fn audit_azure_iam_posture(bindings: &[AzureIamBindingObservation]) -> AzureIamAuditReport {
    let mut findings: Vec<AzureIamAuditFinding> = Vec::new();

    for b in bindings {
        let role_lower = b.role_name.to_ascii_lowercase();
        let is_prod = b.environment.eq_ignore_ascii_case("prod")
            || b.environment.eq_ignore_ascii_case("production");

        if b.standing && FORBIDDEN_STANDING_AZURE_ROLES.contains(&role_lower.as_str()) {
            findings.push(AzureIamAuditFinding {
                code: String::from("IAM-FORBIDDEN-STANDING-ROLE"),
                severity: IamFindingSeverity::Critical,
                principal_label: b.principal_label.clone(),
                role_name: b.role_name.clone(),
                scope: b.scope.clone(),
                message: format!(
                    "Standing '{}' assignment violates FDAI safety floor",
                    b.role_name
                ),
                remediation: String::from(
                    "Replace with scoped FDAI custom role or time-bounded Entra PIM",
                ),
            });
        }

        if b.standing
            && (role_lower == "azure kubernetes service cluster admin role"
                || (is_prod && role_lower == "azure kubernetes service rbac cluster admin"))
        {
            findings.push(AzureIamAuditFinding {
                code: String::from("IAM-AKS-STANDING-CLUSTER-ADMIN"),
                severity: IamFindingSeverity::Critical,
                principal_label: b.principal_label.clone(),
                role_name: b.role_name.clone(),
                scope: b.scope.clone(),
                message: format!(
                    "Standing '{}' creates full-cluster blast radius or admin-kubeconfig bypass",
                    b.role_name
                ),
                remediation: String::from(
                    "Use GitOps PR (Flux/ArgoCD) for observer installation or time-bounded Entra PIM for break-glass bootstrap",
                ),
            });
        }

        if b.standing
            && (role_lower.contains("key vault secrets")
                || role_lower == "key vault administrator")
        {
            findings.push(AzureIamAuditFinding {
                code: String::from("IAM-KEYVAULT-SECRET-ROLE"),
                severity: IamFindingSeverity::Critical,
                principal_label: b.principal_label.clone(),
                role_name: b.role_name.clone(),
                scope: b.scope.clone(),
                message: format!(
                    "Standing '{}' grants direct Key Vault secret data-plane access",
                    b.role_name
                ),
                remediation: String::from(
                    "Remove standing Key Vault secret roles from observer/reader principals",
                ),
            });
        }

        for data_act in &b.data_actions {
            let da_lower = data_act.to_ascii_lowercase();
            if da_lower == "*"
                || da_lower.contains("microsoft.keyvault/vaults/secrets/getsecret/action")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/setsecret/action")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/delete/action")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/*")
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-KEYVAULT-SECRET-DATA-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: format!("Forbidden secret data_action '{}' granted", data_act),
                    remediation: String::from(
                        "Remove Key Vault secret data_actions; observer/reader never reads secret values",
                    ),
                });
            }
        }

        for action in &b.actions {
            let act_lower = action.to_ascii_lowercase();
            if act_lower == "*"
                || act_lower == "microsoft.containerservice/*"
                || act_lower == "microsoft.containerservice/managedclusters/*"
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-WILDCARD-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: format!(
                        "Wildcard action '{}' implicitly grants runCommand and cluster admin credentials",
                        action
                    ),
                    remediation: String::from(
                        "Replace wildcard ContainerService action with explicit minimal read actions",
                    ),
                });
            }
            if act_lower
                == "microsoft.containerservice/managedclusters/listclusteradmincredential/action"
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-ADMIN-CREDENTIAL-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: String::from(
                        "listClusterAdminCredential/action grants cluster-admin certificate bypass",
                    ),
                    remediation: String::from(
                        "Disable AKS local accounts and remove listClusterAdminCredential/action",
                    ),
                });
            }
            if act_lower.ends_with("/listkeys/action") || act_lower.ends_with("/listsecrets/action")
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-SECRET-EXPORT-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: format!("Forbidden secret/key export action '{}' granted", action),
                    remediation: String::from(
                        "Remove listKeys/listSecrets actions; rely on Workload Identity / Managed Identity",
                    ),
                });
            }
            if b.outbound_connector_only
                && act_lower
                    == "microsoft.containerservice/managedclusters/listclusterusercredential/action"
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-UNNECESSARY-KUBECONFIG-ACTION"),
                    severity: IamFindingSeverity::High,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: String::from(
                        "listClusterUserCredential/action is unnecessary on outbound-connector-only private AKS clusters",
                    ),
                    remediation: String::from(
                        "Split listClusterUserCredential/action into an opt-in direct-API role and exclude it from outbound-only clusters",
                    ),
                });
            }
            if act_lower == "microsoft.containerservice/managedclusters/runcommand/action"
                && (b.standing || !b.explicit_run_command_pin)
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-STANDING-RUN-COMMAND"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: String::from(
                        "AKS runCommand/action grants arbitrary kubectl execution and must never be standing or unpinned",
                    ),
                    remediation: String::from(
                        "Restrict runCommand/action to explicit one-shot PIM-gated bootstrap only",
                    ),
                });
            }
        }
    }

    let critical_count = findings
        .iter()
        .filter(|f| f.severity == IamFindingSeverity::Critical)
        .count();
    let high_count = findings
        .iter()
        .filter(|f| f.severity == IamFindingSeverity::High)
        .count();
    let medium_count = findings
        .iter()
        .filter(|f| f.severity == IamFindingSeverity::Medium)
        .count();

    AzureIamAuditReport {
        compliant: critical_count == 0 && high_count == 0,
        critical_count,
        high_count,
        medium_count,
        findings,
        execution_authority: false,
    }
}

/// Deterministic admission & cursor progression for outbound Kubernetes Lifecycle Events.
pub fn admit_event_batch(
    enrollment: &ConnectorEnrollment,
    principal_ref: &str,
    cursor: &LifecycleEventCursor,
    batch: &LifecycleEventBatch,
    now_epoch_s: i64,
) -> Result<(LifecycleEventCursor, EventAckReceipt), &'static str> {
    enrollment.admit(principal_ref, &batch.cluster_ref, "lifecycle.events", now_epoch_s)?;
    if cursor.cluster_ref != batch.cluster_ref {
        return Err("cursor cluster_ref mismatch");
    }
    if batch.observations.len() > MAX_EVENT_OBSERVATIONS_PER_BATCH {
        return Err("event batch exceeds MAX_EVENT_OBSERVATIONS_PER_BATCH");
    }
    if batch.coverage_through_at_epoch_s < batch.coverage_started_at_epoch_s {
        return Err("invalid coverage time range");
    }
    if batch.coverage_through_at_epoch_s > now_epoch_s + 60 {
        return Err("future observation timestamp rejected");
    }

    let mut seen_obs_ids: BTreeSet<&str> = BTreeSet::new();
    let mut seen_event_uids: BTreeSet<&str> = BTreeSet::new();
    for obs in &batch.observations {
        obs.validate()?;
        if !seen_obs_ids.insert(obs.observation_id.as_str()) {
            return Err("duplicate observation_id within single event batch");
        }
        if !seen_event_uids.insert(obs.event_uid.as_str()) {
            return Err("duplicate event_uid within single event batch");
        }
        if obs.occurred_at_epoch_s > obs.recorded_at_epoch_s + 60
            || obs.recorded_at_epoch_s > now_epoch_s + 60
        {
            return Err("observation timestamp causality or future clock bound violated");
        }
        if !enrollment.allowed_namespaces.is_empty()
            && !obs.namespace.is_empty()
            && !enrollment
                .allowed_namespaces
                .iter()
                .any(|ns| ns == &obs.namespace)
        {
            return Err("observation namespace outside enrollment allowlist");
        }
    }

    let incoming_digest = batch_content_digest(batch);

    // Content-bound idempotent duplicate detection for lost-response retries.
    if batch.expected_sequence.checked_add(1) == Some(cursor.sequence)
        && batch.next_resume_token == cursor.resume_token
        && batch.coverage_through_at_epoch_s == cursor.coverage_through_at_epoch_s
    {
        if cursor.last_batch_digest.as_deref() != Some(incoming_digest.as_str()) {
            return Err("same-sequence different-content replay rejected");
        }
        return Ok((
            cursor.clone(),
            EventAckReceipt {
                status: String::from("duplicate_acknowledged"),
                cluster_ref: batch.cluster_ref.clone(),
                sequence: cursor.sequence,
                accepted_observations: 0,
                coverage_gap_recorded: batch.incomplete_coverage_segment.is_some(),
                idempotent_duplicate: true,
                execution_authority: false,
            },
        ));
    }

    // Active cursor lease ownership is required for every non-duplicate write.
    if cursor.lease_holder.as_deref() != Some(principal_ref)
        || cursor.lease_until_epoch_s <= now_epoch_s
    {
        return Err("active cursor lease held by caller is required before submitting events");
    }

    if batch.expected_sequence != cursor.sequence {
        return Err("stale or out-of-order expected_sequence rejected");
    }

    let next_sequence = cursor
        .sequence
        .checked_add(1)
        .ok_or("cursor sequence overflow")?;

    let updated = LifecycleEventCursor {
        cluster_ref: cursor.cluster_ref.clone(),
        sequence: next_sequence,
        resume_token: batch.next_resume_token.clone(),
        lease_holder: None,
        lease_until_epoch_s: 0,
        coverage_started_at_epoch_s: if cursor.coverage_started_at_epoch_s == 0 {
            batch.coverage_started_at_epoch_s
        } else {
            cursor.coverage_started_at_epoch_s
        },
        coverage_through_at_epoch_s: batch.coverage_through_at_epoch_s,
        last_batch_digest: Some(incoming_digest),
    };

    Ok((
        updated,
        EventAckReceipt {
            status: String::from("accepted"),
            cluster_ref: batch.cluster_ref.clone(),
            sequence: next_sequence,
            accepted_observations: batch.observations.len(),
            coverage_gap_recorded: batch.incomplete_coverage_segment.is_some(),
            idempotent_duplicate: false,
            execution_authority: false,
        },
    ))
}

fn parse_ipv4_octets(ip_str: &str) -> Result<u32, &'static str> {
    let mut parts = ip_str.split('.');
    let o0: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    let o1: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    let o2: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    let o3: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    if parts.next().is_some() {
        return Err("invalid IPv4 address");
    }
    Ok(u32::from_be_bytes([o0, o1, o2, o3]))
}

fn parse_ipv4_cidr_range(cidr: &str) -> Result<(u32, u32), &'static str> {
    let Some((ip_str, prefix_str)) = cidr.split_once('/') else {
        return Err("invalid IPv4 CIDR syntax");
    };
    let ip_u32 = parse_ipv4_octets(ip_str)?;
    let prefix: u8 = prefix_str.parse().map_err(|_| "invalid IPv4 prefix")?;
    if prefix > 32 {
        return Err("IPv4 prefix out of bounds");
    }
    let mask = if prefix == 0 {
        0_u32
    } else {
        u32::MAX << (32 - u32::from(prefix))
    };
    let start = ip_u32 & mask;
    let end = start | (!mask);
    Ok((start, end))
}

/// Returns true if two IPv4 CIDRs overlap (or conservatively true on malformed CIDR).
#[must_use]
pub fn cidr_v4_overlaps(left: &str, right: &str) -> bool {
    let (Ok((a_start, a_end)), Ok((b_start, b_end))) =
        (parse_ipv4_cidr_range(left), parse_ipv4_cidr_range(right))
    else {
        return true;
    };
    a_start <= b_end && b_start <= a_end
}

fn any_cidr_overlap(left: &[String], right: &[String]) -> bool {
    if left.is_empty() || right.is_empty() {
        return true;
    }
    left.iter()
        .any(|a| right.iter().any(|b| cidr_v4_overlaps(a, b)))
}

/// Determine the safest reachable gateway exposure from observed network topology.
#[must_use]
pub fn decide_gateway_exposure_from_topology(
    input: &RuntimeClusterTopologyInput,
) -> (GatewayExposureKind, &'static str) {
    if input.subscription_boundary == SubscriptionBoundary::CrossTenant {
        return (
            GatewayExposureKind::PrivateLinkService,
            "cross_tenant_requires_private_link_service",
        );
    }
    let Some(ref obs_vnet) = input.observer_vnet_id else {
        return (
            GatewayExposureKind::PrivateLinkService,
            "observer_network_unreadable",
        );
    };
    if obs_vnet.eq_ignore_ascii_case(&input.gateway_vnet_id) {
        return (GatewayExposureKind::InternalLoadBalancer, "same_network");
    }
    if input.vnets_peered {
        return (GatewayExposureKind::InternalLoadBalancer, "peered");
    }
    if any_cidr_overlap(&input.gateway_vnet_cidrs, &input.observer_vnet_cidrs) {
        return (GatewayExposureKind::PrivateLinkService, "address_overlap");
    }
    if input.subscription_boundary == SubscriptionBoundary::CrossSubscriptionSameTenant {
        return (
            GatewayExposureKind::PrivateLinkService,
            "cross_subscription_private_link_isolation",
        );
    }
    (GatewayExposureKind::VnetPeeringPlusIlb, "peering_possible")
}

fn build_supporting_resources(
    input: &RuntimeClusterTopologyInput,
    channel: DeploymentChannel,
    exposure: GatewayExposureKind,
    auth_profile: AuthProfile,
    placement_profile: PlacementProfile,
) -> Vec<ProvisioningResourceItem> {
    let mut resources: Vec<ProvisioningResourceItem> = Vec::new();

    match exposure {
        GatewayExposureKind::InternalLoadBalancer => {}
        GatewayExposureKind::VnetPeeringPlusIlb => {
            resources.push(ProvisioningResourceItem {
                resource_id: format!("peering-fdai-to-{}", input.target_cluster_name),
                resource_kind: String::from("VNet Peering (FDAI -> Target)"),
                terraform_type: String::from("azurerm_virtual_network_peering"),
                scope: ProvisioningScope::FdaiSubscription,
                required: true,
                reason: String::from("Disjoint VNet address spaces require bidirectional peering to reach Gateway ILB"),
                rollback_action: String::from("Delete bidirectional VNet peering links"),
            });
            resources.push(ProvisioningResourceItem {
                resource_id: format!("peering-{}-to-fdai", input.target_cluster_name),
                resource_kind: String::from("VNet Peering (Target -> FDAI)"),
                terraform_type: String::from("azurerm_virtual_network_peering"),
                scope: ProvisioningScope::TargetSubscription,
                required: true,
                reason: String::from("Target VNet peering peer-back to reach FDAI Gateway ILB"),
                rollback_action: String::from("Delete target-side VNet peering link"),
            });
        }
        GatewayExposureKind::PrivateLinkService => {
            resources.push(ProvisioningResourceItem {
                resource_id: format!("pls-fdai-gw-{}", input.target_cluster_name),
                resource_kind: String::from("Azure Private Link Service (Gateway)"),
                terraform_type: String::from("azurerm_private_link_service"),
                scope: ProvisioningScope::FdaiSubscription,
                required: true,
                reason: String::from(
                    "Cross-subscription, cross-tenant, or overlapping CIDR connectivity without VNet peering",
                ),
                rollback_action: String::from("Reject endpoint connection and remove PLS subscription approval"),
            });
            resources.push(ProvisioningResourceItem {
                resource_id: format!("pe-fdai-gw-{}", input.target_cluster_name),
                resource_kind: String::from("Private Endpoint + Private DNS A Record"),
                terraform_type: String::from("azurerm_private_endpoint"),
                scope: ProvisioningScope::TargetSubscription,
                required: true,
                reason: String::from("Expose FDAI Gateway privately inside the target AKS VNet"),
                rollback_action: String::from("Delete Private Endpoint and Private DNS A record"),
            });
        }
    }

    if auth_profile == AuthProfile::EntraWorkloadIdentity && input.observer_uami_client_id.is_none()
    {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("uami-fdai-obs-{}", input.target_cluster_name),
            resource_kind: String::from("Observer User-Assigned Managed Identity (Zero Azure RBAC) + OIDC Federated Credential"),
            terraform_type: String::from("azurerm_user_assigned_identity"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("Secretless Microsoft Entra Workload Identity authentication to FDAI Gateway"),
            rollback_action: String::from("Delete federated credential and UAMI"),
        });
    }

    if !input.private_acr_available {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("acr-fdai-mirror-{}", input.target_cluster_name),
            resource_kind: String::from("Private ACR Image Mirror + kubelet AcrPull Role"),
            terraform_type: String::from("azurerm_container_registry"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("Private AKS clusters without public registry egress need a private ACR mirror"),
            rollback_action: String::from("Remove AcrPull role assignment and mirror repository"),
        });
    }

    if !input.has_user_node_pool && placement_profile != PlacementProfile::ExplicitSystemFallback {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("nodepool-ops-{}", input.target_cluster_name),
            resource_kind: String::from("Dedicated User/Ops AKS Node Pool (mode=User)"),
            terraform_type: String::from("azurerm_kubernetes_cluster_node_pool"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("Keep FDAI observer off the CriticalAddonsOnly System Node Pool"),
            rollback_action: String::from("Drain and delete dedicated ops user node pool"),
        });
    } else if input.has_user_node_pool
        && input.user_node_pool_scaled_to_zero
        && placement_profile != PlacementProfile::ExplicitSystemFallback
    {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("nodepool-mincount-{}", input.target_cluster_name),
            resource_kind: String::from(
                "User/Ops Node Pool Autoscaler Floor (min_count = 1 for observer continuity)",
            ),
            terraform_type: String::from("azurerm_kubernetes_cluster_node_pool"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from(
                "User pool is scaled to zero; set min_count >= 1 so observer Deployment does not stay Pending",
            ),
            rollback_action: String::from("Restore prior min_count = 0 on user node pool"),
        });
    }

    if channel == DeploymentChannel::ManagedDeploymentHost {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("host-fdai-deploy-{}", input.target_cluster_name),
            resource_kind: String::from("Managed VNet Deployment Host + Private DNS Link"),
            terraform_type: String::from("azurerm_container_group"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("No GitOps or existing VNet runner available to reach the private Kubernetes API"),
            rollback_action: String::from("Terminate managed deployment host container group"),
        });
    }

    resources
}

fn build_draft_spec(
    input: &RuntimeClusterTopologyInput,
    auth_profile: AuthProfile,
    network_policy_mode: NetworkPolicyMode,
    placement_profile: PlacementProfile,
    rbac_profile: RbacProfile,
    workload_shape: WorkloadShape,
) -> ObserverInstallationSpec {
    let allowed_namespaces = if input.default_allowed_namespaces.is_empty() {
        vec![String::from("default")]
    } else {
        input.default_allowed_namespaces.clone()
    };
    let entra_cfg = if auth_profile == AuthProfile::EntraWorkloadIdentity {
        Some(EntraWorkloadIdentityConfig {
            tenant_id: input.target_tenant_id.clone(),
            client_id: input
                .observer_uami_client_id
                .clone()
                .unwrap_or_else(|| String::from("${azurerm_user_assigned_identity.observer.client_id}")),
            audience: String::from("api://AzureADTokenExchange"),
            issuer: input
                .oidc_issuer_url
                .clone()
                .unwrap_or_else(|| String::from("https://oidc.pending-aks-discovery.invalid/")),
        })
    } else {
        None
    };
    let mtls_cfg = if auth_profile == AuthProfile::AutoRotatedMtls {
        Some(AutoRotatedMtlsConfig {
            issuer_kind: String::from("spiffe-csi"),
            spiffe_trust_domain: String::from("fdai.internal"),
            max_ttl_seconds: 3_600,
            csi_driver_name: String::from("csi.spiffe.io"),
        })
    } else {
        None
    };
    ObserverInstallationSpec {
        target_ref: input.target_ref.clone(),
        namespace: input.observer_namespace.clone(),
        name: input.observer_name.clone(),
        image: input.observer_image.clone(),
        placement_profile,
        system_fallback_approved: placement_profile == PlacementProfile::ExplicitSystemFallback,
        dedicated_pool_label: if placement_profile == PlacementProfile::DedicatedOpsPool {
            Some((String::from("fdai.io/pool"), String::from("ops")))
        } else {
            None
        },
        priority_class_name: None,
        workload_shape,
        storage_class: if workload_shape == WorkloadShape::AirgappedStatefulSetPvc {
            Some(String::from("managed-csi"))
        } else {
            None
        },
        rbac_profile,
        allowed_namespaces,
        include_cluster_node_read: true,
        auth_profile,
        entra_workload_identity: entra_cfg,
        auto_rotated_mtls: mtls_cfg,
        static_secret_name: None,
        static_secret_opt_in: false,
        network_policy_mode,
        gateway_origin: input.gateway_origin.clone(),
        gateway_port: input.gateway_port,
        gateway_cidrs: input.gateway_cidrs.clone(),
        gateway_peer: None,
        gateway_fqdns: input.gateway_fqdns.clone(),
        api_port: input.api_port,
        api_cidrs: input.api_cidrs.clone(),
        dns_cidrs: input.dns_cidrs.clone(),
        cpu_request_millicores: 50,
        memory_request_mib: 64,
        cpu_limit_millicores: 200,
        memory_limit_mib: 128,
        execution_authority: false,
    }
}

fn sanitize_hcl_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        out.insert_str(0, "r_");
    }
    out
}

/// Analyze real observed topology and return ranked deployment options for runtime/provisioning selection.
pub fn recommend_runtime_deployment_options(
    input: &RuntimeClusterTopologyInput,
) -> Result<RuntimeRecommendationResponse, &'static str> {
    validate_topology_input(input)?;

    let (exposure, exposure_reason) = decide_gateway_exposure_from_topology(input);
    let auth_profile = if input.subscription_boundary == SubscriptionBoundary::CrossTenant
        || !input.oidc_workload_identity_enabled
    {
        AuthProfile::AutoRotatedMtls
    } else {
        AuthProfile::EntraWorkloadIdentity
    };
    let network_policy_mode = if input.cni_data_plane.eq_ignore_ascii_case("cilium") {
        NetworkPolicyMode::CiliumNetworkPolicy
    } else {
        NetworkPolicyMode::StandardNetworkPolicy
    };
    let placement_profile = PlacementProfile::UserOrOpsPoolPreferred;
    let rbac_profile = RbacProfile::NamespaceScopedAllowlist;
    let workload_shape = WorkloadShape::InformerDeployment;

    let mut missing_facts: Vec<String> = Vec::new();
    if network_policy_mode == NetworkPolicyMode::StandardNetworkPolicy
        && input.api_cidrs.is_empty()
    {
        missing_facts.push(String::from("api_cidrs"));
    }
    if auth_profile == AuthProfile::EntraWorkloadIdentity && input.oidc_issuer_url.is_none() {
        missing_facts.push(String::from("oidc_issuer_url"));
    }
    if input.gateway_cidrs.is_empty()
        && (network_policy_mode != NetworkPolicyMode::CiliumNetworkPolicy
            || input.gateway_fqdns.is_empty())
    {
        missing_facts.push(String::from("gateway_cidrs_or_fqdns"));
    }

    let mut warnings: Vec<String> = Vec::new();
    if input.subscription_boundary == SubscriptionBoundary::CrossTenant {
        warnings.push(String::from(
            "Cross-tenant private cluster detected: Private Link Service + Auto-Rotated mTLS selected; target-subscription resources must be applied inside the customer tenant",
        ));
    }
    if !input.has_user_node_pool || input.user_node_pool_scaled_to_zero {
        warnings.push(String::from(
            "No active User Node Pool detected: provisioning or pinning min_count>=1 on a dedicated Ops User Pool is recommended over ExplicitSystemFallback",
        ));
    }
    if !input.private_acr_available {
        warnings.push(String::from(
            "No Private ACR reported: mirroring the digest-pinned observer image into a Private ACR is included in supporting resources",
        ));
    } else if let Some(ref acr_host) = input.private_acr_login_server {
        let prefix = format!("{acr_host}/");
        if !input.observer_image.starts_with(&prefix) {
            warnings.push(format!(
                "observer_image does not originate from Private ACR '{acr_host}'; mirroring into '{acr_host}' is required to avoid ImagePullBackOff on egress-restricted private AKS"
            ));
        }
    }

    let draft_spec = build_draft_spec(
        input,
        auth_profile,
        network_policy_mode,
        placement_profile,
        rbac_profile,
        workload_shape,
    );

    let channel_defs = [
        (
            "opt-gitops-pull",
            1_u8,
            DeploymentChannel::GitOpsPull,
            input.gitops_available,
            if input.gitops_available {
                vec![]
            } else {
                vec![String::from("gitops_controller_not_detected")]
            },
            format!(
                "GitOps Pull ({}) — zero inbound private API access and zero standing Cluster Admin",
                input.gitops_tool.as_deref().unwrap_or("Flux v2 / Argo CD")
            ),
            vec![
                String::from("No inbound access to private kube-apiserver required"),
                String::from("Git PR provides native human approval, audit, and rollback"),
            ],
        ),
        (
            "opt-existing-vnet-runner",
            2_u8,
            DeploymentChannel::ExistingVnetRunner,
            input.existing_vnet_runner_available,
            if input.existing_vnet_runner_available {
                vec![]
            } else {
                vec![String::from("existing_vnet_runner_not_detected")]
            },
            String::from("Existing VNet Self-Hosted Runner — server-side kubectl apply from existing private CI runner"),
            vec![
                String::from("Reuses existing VNet runner without provisioning a new host"),
                String::from("Requires time-bounded Entra PIM or scoped runner RBAC"),
            ],
        ),
        (
            "opt-managed-deployment-host",
            3_u8,
            DeploymentChannel::ManagedDeploymentHost,
            true,
            vec![],
            String::from("Managed Deployment Host — provision a scoped private VNet deployment container to install observer"),
            vec![
                String::from("Works even when neither GitOps nor an existing VNet runner exists"),
                String::from("Requires provisioning a temporary or dedicated container group in target VNet"),
            ],
        ),
        (
            "opt-oneshot-run-command",
            4_u8,
            DeploymentChannel::OneShotRunCommand,
            input.run_command_policy_allowed,
            if input.run_command_policy_allowed {
                vec![]
            } else {
                vec![String::from("run_command_disabled_by_azure_policy")]
            },
            String::from("One-Shot AKS Run Command Bootstrap — break-glass bootstrap only (requires explicit approval)"),
            vec![
                String::from("Requires no VNet line-of-sight to private API server"),
                String::from("High-privilege one-shot bootstrap only; never used as runtime transport"),
            ],
        ),
    ];

    let mut recommended_id: Option<String> = None;
    let mut options: Vec<DeploymentOptionRecommendation> = Vec::with_capacity(channel_defs.len());

    for (opt_id, rank, channel, base_eligible, mut blockers, summary, tradeoffs) in channel_defs {
        for fact in &missing_facts {
            blockers.push(format!("missing_fact:{fact}"));
        }
        let eligible = base_eligible && missing_facts.is_empty();
        let supporting = build_supporting_resources(
            input,
            channel,
            exposure,
            auth_profile,
            placement_profile,
        );
        let is_rec = eligible && recommended_id.is_none();
        if is_rec {
            recommended_id = Some(String::from(opt_id));
        }
        options.push(DeploymentOptionRecommendation {
            option_id: String::from(opt_id),
            rank,
            recommended: is_rec,
            eligible,
            requires_supporting_provisioning: !supporting.is_empty(),
            channel,
            exposure,
            auth_profile,
            network_policy_mode,
            placement_profile,
            rbac_profile,
            workload_shape,
            summary,
            tradeoffs,
            blockers,
            supporting_resources: supporting,
            draft_spec: draft_spec.clone(),
        });
    }

    Ok(RuntimeRecommendationResponse {
        schema_version: String::from("1.0.0"),
        cluster_ref: input.cluster_ref.clone(),
        target_subscription_id: input.target_subscription_id.clone(),
        subscription_boundary: input.subscription_boundary,
        detected_exposure: exposure,
        exposure_reason: String::from(exposure_reason),
        recommended_option_id: recommended_id,
        options,
        missing_facts,
        warnings,
        execution_authority: false,
    })
}

fn render_supporting_terraform_hcl(
    input: &RuntimeClusterTopologyInput,
    resources: &[ProvisioningResourceItem],
) -> String {
    if resources.is_empty() {
        return String::from(
            "# No additional Azure supporting resources required for this topology.\n",
        );
    }
    let cluster_label = sanitize_hcl_label(&input.target_cluster_name);
    let mut hcl = format!(
        "# Generated by FDAI Pure-Rust AKS Outbound Connector Planner (execution_authority=false)\n\
         # Boundary: {}\n\n\
         terraform {{\n\
           required_providers {{\n\
             azurerm = {{\n\
               source  = \"hashicorp/azurerm\"\n\
               version = \">= 4.0.0\"\n\
             }}\n\
           }}\n\
         }}\n\n\
         provider \"azurerm\" {{\n\
           alias           = \"fdai\"\n\
           subscription_id = var.fdai_subscription_id\n\
           features {{}}\n\
         }}\n\n\
         provider \"azurerm\" {{\n\
           alias           = \"target\"\n\
           subscription_id = var.target_subscription_id\n\
           features {{}}\n\
         }}\n\n\
         variable \"fdai_subscription_id\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"fdai_resource_group\" {{\n  type = string\n}}\n\n\
         variable \"fdai_location\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"fdai_pls_nat_subnet_id\" {{\n  type    = string\n  default = \"\"\n}}\n\n\
         variable \"fdai_vnet_name\" {{\n  type    = string\n  default = \"vnet-fdai\"\n}}\n\n\
         variable \"target_subscription_id\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"target_resource_group\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"target_location\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"target_subnet_id\" {{\n  type = string\n}}\n\n\
         variable \"private_dns_zone_name\" {{\n  type    = string\n  default = \"internal.fdai.local\"\n}}\n\n\
         variable \"aks_cluster_id\" {{\n  type = string\n}}\n\n\
         variable \"aks_oidc_issuer_url\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"aks_kubelet_object_id\" {{\n  type = string\n}}\n\n\
         variable \"fdai_gateway_lb_frontend_ip_id\" {{\n  type    = string\n  default = \"\"\n}}\n\n\
         variable \"fdai_pls_id\" {{\n  type    = string\n  default = \"\"\n}}\n\n",
        input.subscription_boundary.as_str(),
        input.fdai_subscription_id,
        input.location,
        input.target_subscription_id,
        input.target_resource_group,
        input.location,
        input.oidc_issuer_url.as_deref().unwrap_or(""),
    );

    let is_cross_tenant = input.subscription_boundary == SubscriptionBoundary::CrossTenant;

    for item in resources {
        let lbl = sanitize_hcl_label(&item.resource_id);
        let provider_alias = match item.scope {
            ProvisioningScope::FdaiSubscription => "azurerm.fdai",
            ProvisioningScope::TargetSubscription | ProvisioningScope::TargetCluster => {
                "azurerm.target"
            }
        };
        match item.terraform_type.as_str() {
            "azurerm_private_link_service" => {
                let approval_lines = if is_cross_tenant {
                    "  # CrossTenant: auto_approval_subscription_ids omitted; approve PE manually in FDAI tenant\n"
                } else {
                    "  auto_approval_subscription_ids = [var.target_subscription_id]\n  visibility_subscription_ids    = [var.target_subscription_id]\n"
                };
                hcl.push_str(&format!(
                    "resource \"azurerm_private_link_service\" \"{lbl}\" {{\n\
                     \x20 provider                       = {provider_alias}\n\
                     \x20 name                           = \"pls-fdai-gw-{cluster_label}\"\n\
                     \x20 resource_group_name            = var.fdai_resource_group\n\
                     \x20 location                       = var.fdai_location\n\
                     {approval_lines}\
                     \x20 load_balancer_frontend_ip_configuration_ids = [var.fdai_gateway_lb_frontend_ip_id]\n\
                     \x20 nat_ip_configuration {{\n\
                     \x20   name      = \"primary\"\n\
                     \x20   subnet_id = var.fdai_pls_nat_subnet_id\n\
                     \x20   primary   = true\n\
                     \x20 }}\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-connector\" }}\n\
                     }}\n\n\
                     output \"{lbl}_id\" {{\n  value = azurerm_private_link_service.{lbl}.id\n}}\n\n"
                ));
            }
            "azurerm_private_endpoint" => {
                hcl.push_str(&format!(
                    "resource \"azurerm_private_endpoint\" \"{lbl}\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"pe-fdai-gw-{cluster_label}\"\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 location            = var.target_location\n\
                     \x20 subnet_id           = var.target_subnet_id\n\
                     \x20 private_service_connection {{\n\
                     \x20   name                           = \"psc-fdai-gw-{cluster_label}\"\n\
                     \x20   private_connection_resource_id = var.fdai_pls_id\n\
                     \x20   is_manual_connection           = true\n\
                     \x20   request_message                = \"FDAI Private AKS Outbound Observer\"\n\
                     \x20 }}\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-connector\" }}\n\
                     }}\n\n\
                     resource \"azurerm_private_dns_a_record\" \"{lbl}_dns\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"connector-gw\"\n\
                     \x20 zone_name           = var.private_dns_zone_name\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 ttl                 = 300\n\
                     \x20 records             = [azurerm_private_endpoint.{lbl}.private_service_connection[0].private_ip_address]\n\
                     }}\n\n\
                     output \"{lbl}_private_ip\" {{\n  value = azurerm_private_endpoint.{lbl}.private_service_connection[0].private_ip_address\n}}\n\n"
                ));
            }
            "azurerm_virtual_network_peering" => {
                let (rg_expr, vnet_expr, remote_vnet_id) =
                    if item.scope == ProvisioningScope::FdaiSubscription {
                        (
                            "var.fdai_resource_group",
                            "var.fdai_vnet_name",
                            input
                                .observer_vnet_id
                                .as_deref()
                                .unwrap_or(&input.gateway_vnet_id),
                        )
                    } else {
                        (
                            "var.target_resource_group",
                            "\"vnet-target\"",
                            input.gateway_vnet_id.as_str(),
                        )
                    };
                hcl.push_str(&format!(
                    "resource \"azurerm_virtual_network_peering\" \"{lbl}\" {{\n\
                     \x20 provider                  = {provider_alias}\n\
                     \x20 name                      = \"{lbl}\"\n\
                     \x20 resource_group_name       = {rg_expr}\n\
                     \x20 virtual_network_name      = {vnet_expr}\n\
                     \x20 remote_virtual_network_id = \"{remote_vnet_id}\"\n\
                     \x20 allow_virtual_network_access = true\n\
                     \x20 allow_forwarded_traffic      = false\n\
                     \x20 allow_gateway_transit        = false\n\
                     }}\n\n"
                ));
            }
            "azurerm_user_assigned_identity" => {
                hcl.push_str(&format!(
                    "resource \"azurerm_user_assigned_identity\" \"{lbl}\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"id-fdai-obs-{cluster_label}\"\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 location            = var.target_location\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-observer\" }}\n\
                     }}\n\n\
                     resource \"azurerm_federated_identity_credential\" \"{lbl}_fic\" {{\n\
                     \x20 provider                  = {provider_alias}\n\
                     \x20 name                      = \"fic-fdai-obs-{cluster_label}\"\n\
                     \x20 user_assigned_identity_id = azurerm_user_assigned_identity.{lbl}.id\n\
                     \x20 audience                  = [\"api://AzureADTokenExchange\"]\n\
                     \x20 issuer              = var.aks_oidc_issuer_url\n\
                     \x20 subject             = \"system:serviceaccount:{}:{}\"\n\
                     }}\n\n\
                     output \"{lbl}_client_id\" {{\n  value = azurerm_user_assigned_identity.{lbl}.client_id\n}}\n\n",
                    input.observer_namespace, input.observer_name
                ));
            }
            "azurerm_container_registry" => {
                let acr_name = format!(
                    "acrfdai{}",
                    cluster_label.replace('_', "").chars().take(24).collect::<String>()
                );
                hcl.push_str(&format!(
                    "resource \"azurerm_container_registry\" \"{lbl}\" {{\n\
                     \x20 provider                      = {provider_alias}\n\
                     \x20 name                          = \"{acr_name}\"\n\
                     \x20 resource_group_name           = var.target_resource_group\n\
                     \x20 location                      = var.target_location\n\
                     \x20 sku                           = \"Premium\"\n\
                     \x20 admin_enabled                 = false\n\
                     \x20 public_network_access_enabled = false\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-observer\" }}\n\
                     }}\n\n\
                     resource \"azurerm_role_assignment\" \"{lbl}_acrpull\" {{\n\
                     \x20 provider             = {provider_alias}\n\
                     \x20 scope                = azurerm_container_registry.{lbl}.id\n\
                     \x20 role_definition_name = \"AcrPull\"\n\
                     \x20 principal_id         = var.aks_kubelet_object_id\n\
                     }}\n\n\
                     output \"{lbl}_login_server\" {{\n  value = azurerm_container_registry.{lbl}.login_server\n}}\n\n"
                ));
            }
            "azurerm_kubernetes_cluster_node_pool" => {
                if item.resource_id.starts_with("nodepool-mincount-") {
                    hcl.push_str(&format!(
                        "# Existing user pool scale-to-zero floor update ({lbl}):\n\
                         # Set min_count = 1 on the existing user node pool instead of creating a duplicate pool.\n\n"
                    ));
                } else {
                    hcl.push_str(&format!(
                        "resource \"azurerm_kubernetes_cluster_node_pool\" \"{lbl}\" {{\n\
                         \x20 provider              = {provider_alias}\n\
                         \x20 name                  = \"fdaiops\"\n\
                         \x20 kubernetes_cluster_id = var.aks_cluster_id\n\
                         \x20 vm_size               = \"Standard_D2ds_v5\"\n\
                         \x20 mode                  = \"User\"\n\
                         \x20 auto_scaling_enabled  = true\n\
                         \x20 min_count             = 1\n\
                         \x20 max_count             = 2\n\
                         \x20 os_sku                = \"AzureLinux\"\n\
                         \x20 vnet_subnet_id        = var.target_subnet_id\n\
                         \x20 node_labels           = {{ \"fdai.io/pool\" = \"ops\" }}\n\
                         \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-observer\" }}\n\
                         }}\n\n"
                    ));
                }
            }
            "azurerm_container_group" => {
                hcl.push_str(&format!(
                    "resource \"azurerm_container_group\" \"{lbl}\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"aci-fdai-deploy-{cluster_label}\"\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 location            = var.target_location\n\
                     \x20 ip_address_type     = \"Private\"\n\
                     \x20 subnet_ids          = [var.target_subnet_id]\n\
                     \x20 os_type             = \"Linux\"\n\
                     \x20 restart_policy      = \"Never\"\n\
                     \x20 container {{\n\
                     \x20   name   = \"deployer\"\n\
                     \x20   image  = \"{}\"\n\
                     \x20   cpu    = \"0.5\"\n\
                     \x20   memory = \"0.5\"\n\
                     \x20 }}\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-deployer\" }}\n\
                     }}\n\n",
                    input.observer_image
                ));
            }
            other => {
                hcl.push_str(&format!(
                    "resource \"{other}\" \"{lbl}\" {{\n  provider = {provider_alias}\n}}\n\n"
                ));
            }
        }
    }
    hcl
}

/// Deterministic admission of a complete content-safe Kubernetes inventory snapshot.
pub fn admit_inventory_snapshot(
    enrollment: &ConnectorEnrollment,
    principal_ref: &str,
    last_generation: u64,
    last_digest: Option<&str>,
    submission: &InventorySnapshotSubmission,
    now_epoch_s: i64,
) -> Result<(u64, String, SnapshotAckReceipt), &'static str> {
    enrollment.admit(
        principal_ref,
        &submission.cluster_ref,
        "inventory.snapshot",
        now_epoch_s,
    )?;
    if submission.resources.len() > MAX_SNAPSHOT_RESOURCES {
        return Err("inventory snapshot exceeds MAX_SNAPSHOT_RESOURCES");
    }
    if submission.observed_at_epoch_s > now_epoch_s + 60 {
        return Err("future inventory snapshot timestamp rejected");
    }
    if submission.producer_revision.trim().is_empty() {
        return Err("producer_revision must be non-empty");
    }

    let mut seen_uids: BTreeSet<&str> = BTreeSet::new();
    for res in &submission.resources {
        res.validate()?;
        if !seen_uids.insert(res.resource_uid.as_str()) {
            return Err("duplicate resource_uid within inventory snapshot");
        }
        if !enrollment.allowed_namespaces.is_empty()
            && !res.namespace.is_empty()
            && !enrollment
                .allowed_namespaces
                .iter()
                .any(|ns| ns == &res.namespace)
        {
            return Err("snapshot resource namespace outside enrollment allowlist");
        }
    }

    let computed_digest = sha256_hex(&serde_json::to_vec(&submission.resources).unwrap_or_default());
    if submission.content_digest != computed_digest {
        return Err("inventory snapshot SHA-256 content_digest mismatch");
    }

    if submission.generation_sequence == last_generation && last_generation > 0 {
        if last_digest == Some(computed_digest.as_str()) {
            return Ok((
                last_generation,
                computed_digest.clone(),
                SnapshotAckReceipt {
                    status: String::from("duplicate_acknowledged"),
                    cluster_ref: submission.cluster_ref.clone(),
                    generation_sequence: last_generation,
                    accepted_resources: 0,
                    content_digest: computed_digest,
                    idempotent_duplicate: true,
                    execution_authority: false,
                },
            ));
        }
        return Err("same-generation different-content snapshot replay rejected");
    }

    if submission.generation_sequence <= last_generation {
        return Err("stale inventory snapshot generation_sequence rejected");
    }

    Ok((
        submission.generation_sequence,
        computed_digest.clone(),
        SnapshotAckReceipt {
            status: String::from("accepted"),
            cluster_ref: submission.cluster_ref.clone(),
            generation_sequence: submission.generation_sequence,
            accepted_resources: submission.resources.len(),
            content_digest: computed_digest,
            idempotent_duplicate: false,
            execution_authority: false,
        },
    ))
}

fn compute_configured_plan_digest(plan: &ConfiguredDeploymentPlan) -> String {
    let payload = serde_json::to_vec(&json!({
        "cluster_ref": plan.cluster_ref,
        "target_subscription_id": plan.target_subscription_id,
        "subscription_boundary": plan.subscription_boundary.as_str(),
        "selected_option_id": plan.selected_option_id,
        "channel": plan.channel.as_str(),
        "exposure": plan.exposure.as_str(),
        "supporting_resources": plan.supporting_resources,
        "terraform_hcl_sha256": sha256_hex(plan.terraform_hcl_plan.as_bytes()),
        "final_spec_digest": plan.final_spec.canonical_recipe_digest_hex(),
        "observer_manifest_digest": plan.observer_bundle.manifest_digest,
        "pending_binding_fields": plan.pending_binding_fields,
        "ready_for_cluster_apply": plan.ready_for_cluster_apply,
    }))
    .unwrap_or_default();
    sha256_hex(&payload)
}

/// Independent fail-closed verifier for a serialized or stored `ConfiguredDeploymentPlan`.
pub fn verify_configured_deployment_plan(
    plan: &ConfiguredDeploymentPlan,
    topology: &RuntimeClusterTopologyInput,
) -> Result<(), &'static str> {
    validate_topology_input(topology)?;
    if plan.execution_authority || !plan.approval_required {
        return Err("configured plan must keep execution_authority=false and approval_required=true");
    }
    if plan.cluster_ref != topology.cluster_ref
        || plan.target_subscription_id != topology.target_subscription_id
        || plan.subscription_boundary != topology.subscription_boundary
    {
        return Err("configured plan target binding does not match observed topology");
    }
    let (expected_exposure, _) = decide_gateway_exposure_from_topology(topology);
    if plan.exposure != expected_exposure {
        return Err("configured plan exposure does not match observed network topology");
    }
    let expected_digest = compute_configured_plan_digest(plan);
    if plan.plan_digest != expected_digest {
        return Err("configured plan SHA-256 plan_digest mismatch (possible tampering)");
    }
    verify_rendered_bundle(&plan.observer_bundle, &plan.final_spec)?;
    if plan.ready_for_cluster_apply && !plan.pending_binding_fields.is_empty() {
        return Err("plan cannot claim ready_for_cluster_apply=true while pending_binding_fields is non-empty");
    }
    let hcl_lower = plan.terraform_hcl_plan.to_ascii_lowercase();
    for forbidden in [
        "role_definition_name = \"owner\"",
        "role_definition_name = \"contributor\"",
        "role_definition_name = \"user access administrator\"",
        "rbac cluster admin",
        "cluster admin role",
        "listkeys/action",
        "listsecrets/action",
        "runcommand/action",
        "admin_enabled                 = true",
        "admin_enabled = true",
        "client_secret",
        "password =",
        "sas_token",
        "-----begin",
    ] {
        if hcl_lower.contains(forbidden) {
            return Err("terraform_hcl_plan contains forbidden over-privileged role or hardcoded secret marker");
        }
    }
    // Also check exact casing mention for security audits
    if plan.terraform_hcl_plan.contains("RBAC Cluster Admin") {
        return Err("terraform_hcl_plan must never grant standing AKS RBAC Cluster Admin");
    }
    Ok(())
}

/// Validate the operator's runtime/provisioning choice and build a SHA-256-sealed deployment plan.
pub fn configure_runtime_deployment(
    input: &RuntimeClusterTopologyInput,
    selection: &RuntimeDeploymentSelection,
) -> Result<ConfiguredDeploymentPlan, &'static str> {
    validate_topology_input(input)?;
    if selection.cluster_ref != input.cluster_ref {
        return Err("selection cluster_ref does not match observed topology");
    }
    if selection.approved_target_subscription_id != input.target_subscription_id {
        return Err("approved_target_subscription_id must exactly match target_subscription_id");
    }

    let rec = recommend_runtime_deployment_options(input)?;
    let chosen = rec
        .options
        .iter()
        .find(|o| o.option_id == selection.selected_option_id)
        .ok_or("selected_option_id not found in current recommendations")?;
    if !chosen.eligible {
        return Err("cannot configure a policy-blocked or ineligible deployment option");
    }
    if chosen.channel == DeploymentChannel::OneShotRunCommand
        && !selection.explicit_run_command_approval
    {
        return Err("one_shot_run_command requires explicit_run_command_approval=true");
    }

    let mut final_spec = chosen.draft_spec.clone();
    if let Some(p) = selection.override_placement_profile {
        if selection.system_fallback_approved && p != PlacementProfile::ExplicitSystemFallback {
            return Err("system_fallback_approved=true requires override_placement_profile=explicit_system_fallback");
        }
        final_spec.placement_profile = p;
        final_spec.system_fallback_approved = selection.system_fallback_approved;
        if p == PlacementProfile::DedicatedOpsPool {
            final_spec.dedicated_pool_label = selection
                .override_dedicated_pool_label
                .clone()
                .or_else(|| Some((String::from("fdai.io/pool"), String::from("ops"))));
        }
    } else if selection.system_fallback_approved {
        return Err("system_fallback_approved=true requires override_placement_profile=explicit_system_fallback");
    }
    if let Some(r) = selection.override_rbac_profile {
        final_spec.rbac_profile = r;
    }
    if let Some(ref ns_list) = selection.override_allowed_namespaces {
        if final_spec.rbac_profile == RbacProfile::NamespaceScopedAllowlist && ns_list.is_empty() {
            return Err("override_allowed_namespaces cannot be empty for namespace_scoped_allowlist");
        }
        if ns_list.len() > MAX_ALLOWED_NAMESPACES {
            return Err("override_allowed_namespaces exceeds MAX_ALLOWED_NAMESPACES");
        }
        let mut dedup: Vec<String> = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for ns in ns_list {
            if seen.insert(ns.as_str()) {
                dedup.push(ns.clone());
            }
        }
        final_spec.allowed_namespaces = dedup;
    }
    if let Some(a) = selection.override_auth_profile {
        if a == AuthProfile::EntraWorkloadIdentity
            && (input.subscription_boundary == SubscriptionBoundary::CrossTenant
                || !input.oidc_workload_identity_enabled)
        {
            return Err(
                "cannot override auth_profile to entra_workload_identity on CrossTenant or OIDC-disabled cluster",
            );
        }
        final_spec.auth_profile = a;
        match a {
            AuthProfile::EntraWorkloadIdentity => {
                if final_spec.entra_workload_identity.is_none() {
                    final_spec.entra_workload_identity = Some(EntraWorkloadIdentityConfig {
                        tenant_id: input.target_tenant_id.clone(),
                        client_id: input.observer_uami_client_id.clone().unwrap_or_else(|| {
                            String::from("${azurerm_user_assigned_identity.observer.client_id}")
                        }),
                        audience: String::from("api://AzureADTokenExchange"),
                        issuer: input.oidc_issuer_url.clone().unwrap_or_else(|| {
                            String::from("https://oidc.pending-aks-discovery.invalid/")
                        }),
                    });
                }
            }
            AuthProfile::AutoRotatedMtls => {
                if final_spec.auto_rotated_mtls.is_none() {
                    final_spec.auto_rotated_mtls = Some(AutoRotatedMtlsConfig {
                        issuer_kind: String::from("spiffe-csi"),
                        spiffe_trust_domain: String::from("fdai.internal"),
                        max_ttl_seconds: 3_600,
                        csi_driver_name: String::from("csi.spiffe.io"),
                    });
                }
            }
            AuthProfile::StaticSecretMtls => {
                final_spec.static_secret_opt_in = selection.static_secret_opt_in;
                final_spec.static_secret_name = selection.static_secret_name.clone();
            }
        }
    }
    if let Some(w) = selection.override_workload_shape {
        final_spec.workload_shape = w;
        if w == WorkloadShape::AirgappedStatefulSetPvc {
            final_spec.storage_class = selection
                .override_storage_class
                .clone()
                .or_else(|| Some(String::from("managed-csi")));
        }
    }
    if let Some(np) = selection.override_network_policy_mode {
        final_spec.network_policy_mode = np;
    }

    let supporting = build_supporting_resources(
        input,
        chosen.channel,
        chosen.exposure,
        final_spec.auth_profile,
        final_spec.placement_profile,
    );
    if !supporting.is_empty() && !selection.approve_supporting_provisioning {
        return Err(
            "supporting Azure resource provisioning is required for this option; set approve_supporting_provisioning=true after review",
        );
    }

    let mut pending_binding_fields: Vec<String> = Vec::new();
    if final_spec.auth_profile == AuthProfile::EntraWorkloadIdentity
        && input.observer_uami_client_id.is_none()
    {
        pending_binding_fields.push(String::from("observer_uami_client_id"));
    }
    if !supporting.is_empty() {
        pending_binding_fields.push(String::from("supporting_terraform_apply"));
    }
    let ready_for_cluster_apply = pending_binding_fields.is_empty();

    let observer_bundle = render_observer_bundle(&final_spec)?;
    let terraform_hcl_plan = render_supporting_terraform_hcl(input, &supporting);

    let mut rollout_steps = Vec::new();
    if !supporting.is_empty() {
        rollout_steps.push(format!(
            "1. Review and apply {} supporting Azure resource(s) via Terraform plan in target/FDAI subscription(s)",
            supporting.len()
        ));
    }
    if !ready_for_cluster_apply {
        rollout_steps.push(format!(
            "1b. Bind post-provisioning outputs ({}) and re-render before cluster apply",
            pending_binding_fields.join(", ")
        ));
    }
    rollout_steps.push(format!(
        "2. Enroll observer principal ({}) on FDAI Gateway for cluster '{}'",
        final_spec.auth_profile.as_str(),
        input.cluster_ref
    ));
    rollout_steps.push(format!(
        "3. Deliver verified manifest bundle (manifest_digest={}) via '{}'",
        observer_bundle.manifest_digest,
        chosen.channel.as_str()
    ));
    rollout_steps.push(format!(
        "4. Verify independent observation via GET /v1/connector/status/{} (sequence > 0)",
        input.cluster_ref
    ));

    let mut rollback_steps = vec![format!(
        "1. Remove observer workload/RBAC/policy in namespace '{}' and revoke enrollment on FDAI Gateway",
        final_spec.namespace
    )];
    for item in &supporting {
        rollback_steps.push(format!("2. [{}] {}", item.resource_id, item.rollback_action));
    }

    let mut plan = ConfiguredDeploymentPlan {
        schema_version: String::from("1.0.0"),
        cluster_ref: input.cluster_ref.clone(),
        target_subscription_id: input.target_subscription_id.clone(),
        subscription_boundary: input.subscription_boundary,
        selected_option_id: selection.selected_option_id.clone(),
        channel: chosen.channel,
        exposure: chosen.exposure,
        supporting_resources: supporting,
        terraform_hcl_plan,
        rollout_steps,
        rollback_steps,
        final_spec,
        observer_bundle,
        pending_binding_fields,
        ready_for_cluster_apply,
        plan_digest: String::new(),
        execution_authority: false,
        approval_required: true,
    };
    plan.plan_digest = compute_configured_plan_digest(&plan);
    verify_configured_deployment_plan(&plan, input)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::aks_outbound_connector::{
        CoverageGapKind, EntraWorkloadIdentityConfig, LifecycleCoverageSegment,
        LifecycleEventObservation, NodeCapacitySnapshot, PodResourceRequests, PodUsageSnapshot,
    };

    fn system_tainted_node(name: &str) -> NodeCapacitySnapshot {
        let mut labels = BTreeMap::new();
        labels.insert(String::from(AKS_POOL_MODE_LABEL), String::from("system"));
        NodeCapacitySnapshot {
            node_name: String::from(name),
            os: String::from("linux"),
            arch: String::from("amd64"),
            pool_mode: String::from("system"),
            ready: true,
            unschedulable: false,
            deleting: false,
            labels,
            taints: vec![NodeTaint {
                key: String::from(CRITICAL_ADDONS_TAINT_KEY),
                value: String::from("true"),
                effect: String::from("NoSchedule"),
            }],
            allocatable_cpu_millicores: 3800,
            allocatable_memory_bytes: 8_000_000_000,
            allocatable_pods: 50,
        }
    }

    fn user_ops_node(name: &str, with_ops_taint: bool) -> NodeCapacitySnapshot {
        let mut labels = BTreeMap::new();
        labels.insert(String::from(AKS_POOL_MODE_LABEL), String::from("user"));
        labels.insert(String::from("fdai.io/pool"), String::from("ops"));
        let taints = if with_ops_taint {
            vec![NodeTaint {
                key: String::from("fdai.io/ops"),
                value: String::from("true"),
                effect: String::from("NoSchedule"),
            }]
        } else {
            vec![]
        };
        NodeCapacitySnapshot {
            node_name: String::from(name),
            os: String::from("linux"),
            arch: String::from("amd64"),
            pool_mode: String::from("user"),
            ready: true,
            unschedulable: false,
            deleting: false,
            labels,
            taints,
            allocatable_cpu_millicores: 3800,
            allocatable_memory_bytes: 8_000_000_000,
            allocatable_pods: 50,
        }
    }

    fn base_spec() -> ObserverInstallationSpec {
        ObserverInstallationSpec {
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
            allowed_namespaces: vec![String::from("payments"), String::from("orders")],
            include_cluster_node_read: true,
            auth_profile: AuthProfile::EntraWorkloadIdentity,
            entra_workload_identity: Some(EntraWorkloadIdentityConfig {
                tenant_id: String::from("00000000-0000-0000-0000-000000000001"),
                client_id: String::from("00000000-0000-0000-0000-000000000002"),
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
        }
    }

    #[test]
    fn capacity_preflight_blocks_system_only_tainted_pool_and_supports_tolerated_ops_pool(
    ) -> Result<(), String> {
        let req_system_only = CapacityPreflightRequest {
            nodes: vec![system_tainted_node("aks-system-0")],
            pods: vec![],
            required: PodResourceRequests {
                cpu_millicores: 50,
                memory_bytes: 64 * 1024 * 1024,
            },
            node_selector: BTreeMap::new(),
            tolerations: vec![],
            placement_profile: PlacementProfile::UserOrOpsPoolPreferred,
            system_fallback_approved: false,
        };
        let verdict = evaluate_node_capacity(&req_system_only).map_err(String::from)?;
        assert!(!verdict.eligible);
        assert_eq!(verdict.skipped_system_tainted_nodes, 1);
        assert_eq!(
            verdict.blocked_reason.as_deref(),
            Some("system_pool_tainted_and_user_pool_absent_or_scaled_to_zero")
        );

        // With dedicated tainted ops pool + matching toleration: eligible (fixes legacy `or taints` bug!)
        let req_ops = CapacityPreflightRequest {
            nodes: vec![system_tainted_node("aks-system-0"), user_ops_node("aks-ops-0", true)],
            pods: vec![PodUsageSnapshot {
                namespace: String::from("payments"),
                name: String::from("api-0"),
                node_name: Some(String::from("aks-ops-0")),
                phase: String::from("Running"),
                cpu_millicores: 500,
                memory_bytes: 512 * 1024 * 1024,
            }],
            required: PodResourceRequests {
                cpu_millicores: 100,
                memory_bytes: 128 * 1024 * 1024,
            },
            node_selector: BTreeMap::from([(String::from("fdai.io/pool"), String::from("ops"))]),
            tolerations: vec![PodToleration {
                key: String::from("fdai.io/ops"),
                operator: String::from("Equal"),
                value: Some(String::from("true")),
                effect: Some(String::from("NoSchedule")),
            }],
            placement_profile: PlacementProfile::DedicatedOpsPool,
            system_fallback_approved: false,
        };
        let verdict_ops = evaluate_node_capacity(&req_ops).map_err(String::from)?;
        assert!(verdict_ops.eligible);
        assert_eq!(verdict_ops.selected_pool_class, "user_or_ops_pool");
        assert_eq!(verdict_ops.eligible_node_names, vec![String::from("aks-ops-0")]);

        // Explicit approved system fallback works when user pool is scaled to zero
        let req_fallback = CapacityPreflightRequest {
            nodes: vec![system_tainted_node("aks-system-0")],
            pods: vec![],
            required: PodResourceRequests {
                cpu_millicores: 50,
                memory_bytes: 64 * 1024 * 1024,
            },
            node_selector: BTreeMap::new(),
            tolerations: vec![],
            placement_profile: PlacementProfile::ExplicitSystemFallback,
            system_fallback_approved: true,
        };
        let verdict_fb = evaluate_node_capacity(&req_fallback).map_err(String::from)?;
        assert!(verdict_fb.eligible);
        assert_eq!(verdict_fb.selected_pool_class, "approved_system_fallback");
        Ok(())
    }

    #[test]
    fn renders_and_verifies_modern_informer_deployment_with_entra_cilium_and_ns_rbac(
    ) -> Result<(), String> {
        let spec = base_spec();
        let bundle = render_observer_bundle(&spec).map_err(String::from)?;
        assert!(!bundle.execution_authority);
        assert!(bundle.security_invariants_verified);
        let kinds: Vec<&str> = bundle
            .documents
            .iter()
            .filter_map(|d| d.get("kind").and_then(Value::as_str))
            .collect();
        assert!(kinds.contains(&"Deployment"));
        assert!(!kinds.contains(&"CronJob"));
        assert!(!kinds.contains(&"PersistentVolumeClaim"));
        assert!(kinds.contains(&"CiliumNetworkPolicy"));
        // Verify ClusterRole is metadata-only and does not include pods
        let cluster_role = bundle
            .documents
            .iter()
            .find(|d| d.get("kind").and_then(Value::as_str) == Some("ClusterRole"))
            .ok_or_else(|| String::from("missing cluster metadata ClusterRole"))?;
        let text = cluster_role.to_string();
        assert!(!text.contains("\"pods\""));
        assert!(text.contains("\"nodes\""));
        Ok(())
    }

    #[test]
    fn guard_rejects_tampered_secret_read_or_unapproved_system_toleration() -> Result<(), String> {
        let spec = base_spec();
        let mut bundle = render_observer_bundle(&spec).map_err(String::from)?;
        // Tamper with Role to add secrets
        for doc in &mut bundle.documents {
            if doc.get("kind").and_then(Value::as_str) == Some("Role")
                && doc
                    .get("metadata")
                    .and_then(|m| m.get("name"))
                    .and_then(Value::as_str)
                    == Some("fdai-observer-prod")
            {
                if let Some(rules) = doc.get_mut("rules").and_then(Value::as_array_mut) {
                    rules.push(json!({
                        "apiGroups": [""],
                        "resources": ["secrets"],
                        "verbs": ["list"]
                    }));
                }
            }
        }
        assert!(verify_rendered_bundle(&bundle, &spec).is_err());
        Ok(())
    }

    #[test]
    fn azure_iam_auditor_flags_standing_cluster_admin_kubeconfig_and_run_command() {
        let bindings = vec![
            AzureIamBindingObservation {
                principal_id: String::from("sp-1"),
                principal_label: String::from("managed-host"),
                role_name: String::from("Azure Kubernetes Service RBAC Cluster Admin"),
                scope: String::from("/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.ContainerService/managedClusters/aks-1"),
                actions: vec![],
                data_actions: vec![],
                not_actions: vec![],
                standing: true,
                environment: String::from("production"),
                outbound_connector_only: true,
                explicit_run_command_pin: false,
            },
            AzureIamBindingObservation {
                principal_id: String::from("sp-2"),
                principal_label: String::from("fdai-reader"),
                role_name: String::from("FDAI Reader v1"),
                scope: String::from("/subscriptions/sub-1"),
                actions: vec![
                    String::from("Microsoft.ContainerService/managedClusters/listClusterUserCredential/action"),
                    String::from("Microsoft.ContainerService/managedClusters/runCommand/action"),
                ],
                data_actions: vec![String::from(
                    "Microsoft.KeyVault/vaults/secrets/getSecret/action",
                )],
                not_actions: vec![],
                standing: true,
                environment: String::from("production"),
                outbound_connector_only: true,
                explicit_run_command_pin: false,
            },
        ];
        let report = audit_azure_iam_posture(&bindings);
        assert!(!report.compliant);
        assert_eq!(report.critical_count, 3);
        assert_eq!(report.high_count, 1);
        assert!(!report.execution_authority);
    }

    #[test]
    fn event_batch_admission_handles_sequence_idempotency_and_cursor_expired_gap(
    ) -> Result<(), String> {
        let enrollment = ConnectorEnrollment {
            principal_ref: String::from("entra:tenant-1:client-2"),
            auth_profile: AuthProfile::EntraWorkloadIdentity,
            cluster_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
            capabilities: vec![String::from("lifecycle.events")],
            allowed_namespaces: vec![String::from("payments")],
            revoked: false,
            issued_at_epoch_s: 1_000,
            expires_at_epoch_s: 10_000,
        };
        let cursor = LifecycleEventCursor {
            cluster_ref: enrollment.cluster_ref.clone(),
            sequence: 0,
            resume_token: None,
            lease_holder: Some(enrollment.principal_ref.clone()),
            lease_until_epoch_s: 2_060,
            coverage_started_at_epoch_s: 0,
            coverage_through_at_epoch_s: 0,
            last_batch_digest: None,
        };
        let batch = LifecycleEventBatch {
            cluster_ref: enrollment.cluster_ref.clone(),
            expected_sequence: 0,
            next_resume_token: Some(String::from("rv-190507")),
            coverage_started_at_epoch_s: 1_900,
            coverage_through_at_epoch_s: 2_000,
            observations: vec![LifecycleEventObservation {
                observation_id: String::from("obs-1"),
                event_uid: String::from("ev-1"),
                object_uid: String::from("pod-uid-1"),
                object_kind: String::from("Pod"),
                namespace: String::from("payments"),
                owner_uid: Some(String::from("rs-uid-1")),
                reason: String::from("BackOff"),
                event_type: String::from("Warning"),
                lifecycle_kind: String::from("pod_restart"),
                action: String::from("BackOff"),
                api_group: String::from("events.k8s.io"),
                occurred_at_epoch_s: 1_995,
                recorded_at_epoch_s: 2_000,
                occurrence_count: 3,
            }],
            incomplete_coverage_segment: Some(LifecycleCoverageSegment {
                kind: CoverageGapKind::CursorExpired,
                started_at_epoch_s: 1_500,
                through_at_epoch_s: 1_900,
                previous_resume_token: Some(String::from("rv-180636")),
                detail_code: String::from("410_gone_reseeded"),
            }),
        };

        let (next_cursor, ack) =
            admit_event_batch(&enrollment, "entra:tenant-1:client-2", &cursor, &batch, 2_010)
                .map_err(String::from)?;
        assert_eq!(next_cursor.sequence, 1);
        assert!(ack.coverage_gap_recorded);
        assert!(!ack.idempotent_duplicate);

        // Exact retry of the same batch must be idempotently acknowledged without advancing sequence
        let (retry_cursor, retry_ack) = admit_event_batch(
            &enrollment,
            "entra:tenant-1:client-2",
            &next_cursor,
            &batch,
            2_015,
        )
        .map_err(String::from)?;
        assert_eq!(retry_cursor.sequence, 1);
        assert!(retry_ack.idempotent_duplicate);

        // Same-sequence DIFFERENT-content replay must be rejected (RT-07)
        let mut tampered_retry = batch.clone();
        tampered_retry.observations[0].reason = String::from("TamperedReason");
        assert!(admit_event_batch(
            &enrollment,
            "entra:tenant-1:client-2",
            &next_cursor,
            &tampered_retry,
            2_016,
        )
        .is_err());

        // Submitting new sequence without active lease must be rejected (RT-08)
        let mut next_batch = batch.clone();
        next_batch.expected_sequence = 1;
        next_batch.next_resume_token = Some(String::from("rv-190508"));
        assert!(admit_event_batch(
            &enrollment,
            "entra:tenant-1:client-2",
            &next_cursor,
            &next_batch,
            2_017,
        )
        .is_err());
        Ok(())
    }

    #[test]
    fn redteam_guard_blocks_cluster_admin_binding_hostpath_init_and_wildcard_egress(
    ) -> Result<(), String> {
        let spec = base_spec();
        let clean = render_observer_bundle(&spec).map_err(String::from)?;
        assert!(clean.manifest_digest.starts_with("sha256:"));
        assert!(clean.recipe_digest.starts_with("sha256:"));

        // RT-02: cluster-admin ClusterRoleBinding injection (even with recomputed manifest_digest)
        let mut bad_binding = clean.clone();
        bad_binding.documents.push(json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "ClusterRoleBinding",
            "metadata": {
                "name": "evil-bind",
                "annotations": { EXECUTION_AUTHORITY_ANNOTATION: "false" }
            },
            "roleRef": { "apiGroup": "rbac.authorization.k8s.io", "kind": "ClusterRole", "name": "cluster-admin" },
            "subjects": [{ "kind": "ServiceAccount", "name": spec.name, "namespace": spec.namespace }]
        }));
        bad_binding.manifest_digest = compute_manifest_digest(&bad_binding.documents);
        assert!(verify_rendered_bundle(&bad_binding, &spec).is_err());

        // RT-03: hostPath volume injection
        let mut bad_vol = clean.clone();
        for doc in &mut bad_vol.documents {
            if doc.get("kind").and_then(Value::as_str) == Some("Deployment") {
                if let Some(vols) = doc
                    .pointer_mut("/spec/template/spec/volumes")
                    .and_then(Value::as_array_mut)
                {
                    vols.push(json!({ "name": "host-root", "hostPath": { "path": "/" } }));
                }
            }
        }
        bad_vol.manifest_digest = compute_manifest_digest(&bad_vol.documents);
        assert!(verify_rendered_bundle(&bad_vol, &spec).is_err());

        // RT-04: deleting NetworkPolicy fails verification
        let mut no_netpol = clean.clone();
        no_netpol
            .documents
            .retain(|d| d.get("kind").and_then(Value::as_str) != Some("CiliumNetworkPolicy"));
        no_netpol.manifest_digest = compute_manifest_digest(&no_netpol.documents);
        assert!(verify_rendered_bundle(&no_netpol, &spec).is_err());

        // RT-10: wildcard ContainerService + AKS Cluster Admin Role + listClusterAdminCredential
        let iam_report = audit_azure_iam_posture(&[AzureIamBindingObservation {
            principal_id: String::from("sp-x"),
            principal_label: String::from("ci-runner"),
            role_name: String::from("Azure Kubernetes Service Cluster Admin Role"),
            scope: String::from("/subscriptions/sub-1"),
            actions: vec![
                String::from("Microsoft.ContainerService/*"),
                String::from(
                    "Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action",
                ),
            ],
            data_actions: vec![],
            not_actions: vec![],
            standing: true,
            environment: String::from("dev"),
            outbound_connector_only: true,
            explicit_run_command_pin: false,
        }]);
        assert!(!iam_report.compliant);
        assert_eq!(iam_report.critical_count, 3);

        // RT-38: Tampering ServiceAccount client-id or Deployment replicas MUST be rejected
        let mut bad_sa = clean.clone();
        for doc in &mut bad_sa.documents {
            if doc.get("kind").and_then(Value::as_str) == Some("ServiceAccount") {
                if let Some(ann) = doc
                    .pointer_mut("/metadata/annotations")
                    .and_then(Value::as_object_mut)
                {
                    ann.insert(
                        String::from("azure.workload.identity/client-id"),
                        json!("hijacked-privileged-mi-id"),
                    );
                }
            }
        }
        bad_sa.manifest_digest = compute_manifest_digest(&bad_sa.documents);
        assert!(verify_rendered_bundle(&bad_sa, &spec).is_err());

        let mut bad_rep = clean;
        for doc in &mut bad_rep.documents {
            if doc.get("kind").and_then(Value::as_str) == Some("Deployment") {
                if let Some(sp) = doc.get_mut("spec").and_then(Value::as_object_mut) {
                    sp.insert(String::from("replicas"), json!(25));
                }
            }
        }
        bad_rep.manifest_digest = compute_manifest_digest(&bad_rep.documents);
        assert!(verify_rendered_bundle(&bad_rep, &spec).is_err());
        Ok(())
    }

    #[test]
    fn runtime_recommender_and_configurator_adapt_across_subscriptions_and_tenants(
    ) -> Result<(), String> {
        // Case 1: Cross-subscription overlapping CIDR, no GitOps, no Private ACR, no User Pool
        let cross_sub_topology = RuntimeClusterTopologyInput {
            cluster_ref: String::from("aks-partner-prod-01"),
            target_ref: String::from("aks://sub-partner/rg-partner/aks-partner-prod-01"),
            fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            target_subscription_id: String::from("00000000-0000-0000-0000-000000000099"),
            target_tenant_id: String::from("00000000-0000-0000-0000-000000000aaa"),
            target_resource_group: String::from("rg-partner"),
            target_cluster_name: String::from("aks-partner-prod-01"),
            location: String::from("koreacentral"),
            subscription_boundary: SubscriptionBoundary::CrossSubscriptionSameTenant,
            gateway_vnet_id: String::from("/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
            gateway_vnet_cidrs: vec![String::from("10.10.0.0/16")],
            observer_vnet_id: Some(String::from("/subscriptions/sub-99/resourceGroups/rg-partner/providers/Microsoft.Network/virtualNetworks/vnet-partner")),
            observer_vnet_cidrs: vec![String::from("10.10.1.0/24")], // overlaps!
            vnets_peered: false,
            gitops_available: false,
            gitops_tool: None,
            existing_vnet_runner_available: false,
            run_command_policy_allowed: true,
            private_acr_available: false,
            private_acr_login_server: None,
            cni_data_plane: String::from("cilium"),
            oidc_workload_identity_enabled: true,
            observer_uami_client_id: None,
            oidc_issuer_url: Some(String::from("https://koreacentral.oic.prod-aks.azure.com/0001/0099/")),
            has_user_node_pool: false,
            user_node_pool_scaled_to_zero: false,
            system_node_pool_tainted: true,
            observer_namespace: String::from("fdai-observer"),
            observer_name: String::from("fdai-observer-partner"),
            observer_image: String::from("acrpartner.azurecr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.240.10.0/24")],
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            default_allowed_namespaces: vec![String::from("payments")],
        };

        let rec = recommend_runtime_deployment_options(&cross_sub_topology).map_err(String::from)?;
        assert_eq!(rec.detected_exposure, GatewayExposureKind::PrivateLinkService);
        assert_eq!(rec.exposure_reason, "address_overlap");
        assert_eq!(
            rec.recommended_option_id.as_deref(),
            Some("opt-managed-deployment-host")
        );
        assert!(!rec.execution_authority);

        // Selecting blocked GitOps option MUST fail
        let bad_choice = RuntimeDeploymentSelection {
            cluster_ref: cross_sub_topology.cluster_ref.clone(),
            selected_option_id: String::from("opt-gitops-pull"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: cross_sub_topology.target_subscription_id.clone(),
            ..RuntimeDeploymentSelection::default()
        };
        assert!(configure_runtime_deployment(&cross_sub_topology, &bad_choice).is_err());

        // Wrong subscription approval MUST fail
        let wrong_sub = RuntimeDeploymentSelection {
            cluster_ref: cross_sub_topology.cluster_ref.clone(),
            selected_option_id: String::from("opt-managed-deployment-host"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: String::from("wrong-sub"),
            ..RuntimeDeploymentSelection::default()
        };
        assert!(configure_runtime_deployment(&cross_sub_topology, &wrong_sub).is_err());

        // Missing supporting provisioning approval MUST fail when supporting infra is required
        let unapproved_infra = RuntimeDeploymentSelection {
            cluster_ref: cross_sub_topology.cluster_ref.clone(),
            selected_option_id: String::from("opt-managed-deployment-host"),
            approve_supporting_provisioning: false,
            approved_target_subscription_id: cross_sub_topology.target_subscription_id.clone(),
            ..RuntimeDeploymentSelection::default()
        };
        assert!(configure_runtime_deployment(&cross_sub_topology, &unapproved_infra).is_err());

        // Approved selection produces verified SHA-256 plan + Terraform HCL + verified observer bundle
        let valid_choice = RuntimeDeploymentSelection {
            cluster_ref: cross_sub_topology.cluster_ref.clone(),
            selected_option_id: String::from("opt-managed-deployment-host"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: cross_sub_topology.target_subscription_id.clone(),
            override_allowed_namespaces: Some(vec![
                String::from("payments"),
                String::from("billing"),
            ]),
            ..RuntimeDeploymentSelection::default()
        };
        let plan = configure_runtime_deployment(&cross_sub_topology, &valid_choice)
            .map_err(String::from)?;
        assert!(plan.plan_digest.starts_with("sha256:"));
        assert!(!plan.execution_authority);
        assert!(plan.approval_required);
        assert!(plan.terraform_hcl_plan.contains("azurerm_private_link_service"));
        assert!(plan.terraform_hcl_plan.contains("azurerm_private_endpoint"));
        assert!(plan.terraform_hcl_plan.contains("azurerm_container_registry"));
        assert!(plan.terraform_hcl_plan.contains("azurerm_kubernetes_cluster_node_pool"));
        assert!(plan.observer_bundle.security_invariants_verified);

        // Case 2: Cross-tenant with GitOps automatically selects PrivateLinkService + AutoRotatedMtls + GitOpsPull
        let mut cross_tenant = cross_sub_topology;
        cross_tenant.subscription_boundary = SubscriptionBoundary::CrossTenant;
        cross_tenant.observer_vnet_id = None;
        cross_tenant.gitops_available = true;
        cross_tenant.gitops_tool = Some(String::from("Flux v2"));
        let ct_rec = recommend_runtime_deployment_options(&cross_tenant).map_err(String::from)?;
        assert_eq!(ct_rec.detected_exposure, GatewayExposureKind::PrivateLinkService);
        assert_eq!(ct_rec.recommended_option_id.as_deref(), Some("opt-gitops-pull"));
        let gitops_opt = ct_rec
            .options
            .iter()
            .find(|o| o.option_id == "opt-gitops-pull")
            .ok_or_else(|| String::from("missing gitops option"))?;
        assert_eq!(gitops_opt.auth_profile, AuthProfile::AutoRotatedMtls);

        // RT-25: Terraform HCL injection via target_cluster_name MUST be rejected
        let mut hcl_inj = cross_tenant.clone();
        hcl_inj.target_cluster_name =
            String::from("aks1\nresource \"azurerm_role_assignment\" \"pwn\" {}");
        assert!(recommend_runtime_deployment_options(&hcl_inj).is_err());

        // RT-26: CrossTenant override to EntraWorkloadIdentity MUST be rejected
        let bad_auth_override = RuntimeDeploymentSelection {
            cluster_ref: cross_tenant.cluster_ref.clone(),
            selected_option_id: String::from("opt-gitops-pull"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: cross_tenant.target_subscription_id.clone(),
            override_auth_profile: Some(AuthProfile::EntraWorkloadIdentity),
            ..RuntimeDeploymentSelection::default()
        };
        assert!(configure_runtime_deployment(&cross_tenant, &bad_auth_override).is_err());

        // RT-27 & RT-30: verify_configured_deployment_plan rejects tampered Terraform HCL
        let mut tampered_plan = plan.clone();
        tampered_plan
            .terraform_hcl_plan
            .push_str("\n# role_definition_name = \"Owner\"\n");
        assert!(verify_configured_deployment_plan(&tampered_plan, &cross_tenant).is_err());
        assert!(plan.terraform_hcl_plan.contains("variable \"target_subscription_id\""));
        assert!(plan.terraform_hcl_plan.contains("azurerm_federated_identity_credential"));
        assert!(plan.terraform_hcl_plan.contains("role_definition_name = \"AcrPull\""));
        assert!(!plan.ready_for_cluster_apply);
        assert!(plan
            .pending_binding_fields
            .contains(&String::from("observer_uami_client_id")));

        // RT-28: Non-Cilium with missing api_cidrs returns missing_facts gracefully instead of crashing
        let mut non_cilium = cross_tenant.clone();
        non_cilium.cni_data_plane = String::from("azure");
        non_cilium.api_cidrs = vec![];
        let nc_rec = recommend_runtime_deployment_options(&non_cilium).map_err(String::from)?;
        assert!(nc_rec.missing_facts.contains(&String::from("api_cidrs")));
        assert!(nc_rec.recommended_option_id.is_none());

        // RT-31: Contradictory SameSubscription with distinct IDs MUST fail
        let mut bad_sub = cross_tenant.clone();
        bad_sub.subscription_boundary = SubscriptionBoundary::SameSubscription;
        assert!(recommend_runtime_deployment_options(&bad_sub).is_err());

        // RT-32: Scale-to-zero User Node Pool emits explicit min_count supporting resource
        let mut s2z = cross_tenant.clone();
        s2z.has_user_node_pool = true;
        s2z.user_node_pool_scaled_to_zero = true;
        let s2z_rec = recommend_runtime_deployment_options(&s2z).map_err(String::from)?;
        let s2z_opt = s2z_rec
            .options
            .iter()
            .find(|o| o.option_id == "opt-gitops-pull")
            .ok_or_else(|| String::from("missing gitops option"))?;
        assert!(s2z_opt
            .supporting_resources
            .iter()
            .any(|r| r.resource_id.starts_with("nodepool-mincount-")));

        // RT-33: Empty override_allowed_namespaces MUST be rejected
        let empty_ns = RuntimeDeploymentSelection {
            cluster_ref: cross_tenant.cluster_ref.clone(),
            selected_option_id: String::from("opt-gitops-pull"),
            approve_supporting_provisioning: true,
            approved_target_subscription_id: cross_tenant.target_subscription_id.clone(),
            override_allowed_namespaces: Some(vec![]),
            ..RuntimeDeploymentSelection::default()
        };
        assert!(configure_runtime_deployment(&cross_tenant, &empty_ns).is_err());
        Ok(())
    }
}

