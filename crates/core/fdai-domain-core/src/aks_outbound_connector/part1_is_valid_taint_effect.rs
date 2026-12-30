// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_is_valid_taint_effect` split from `aks_outbound_connector`.

#[allow(unused_imports)]
use super::*;


pub(super) const FORBIDDEN_STANDING_AZURE_ROLES: [&str; 3] = [
    "owner",
    "contributor",
    "user access administrator",
];

/// The AKS workload identity webhook mounts a volume with this name. With any other name for the same
/// token it adds a second mount at the same path, and Kubernetes refuses the Pod.
const ENTRA_TOKEN_VOLUME: &str = "azure-identity-token";

pub(super) const ALLOWED_RENDERED_KINDS: [&str; 10] = [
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

pub(super) const FORBIDDEN_BOUND_ROLE_NAMES: [&str; 4] = ["cluster-admin", "admin", "edit", "system:masters"];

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

pub(super) fn is_system_critical_taint(taint: &NodeTaint) -> bool {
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

pub(super) fn observer_labels(spec: &ObserverInstallationSpec) -> Value {
    json!({
        "app.kubernetes.io/name": "fdai-cluster-observer",
        "app.kubernetes.io/instance": spec.name,
        MANAGED_BY_LABEL: OBSERVER_FIELD_MANAGER,
    })
}

pub(super) fn observer_annotations(spec: &ObserverInstallationSpec) -> Value {
    json!({
        EXECUTION_AUTHORITY_ANNOTATION: "false",
        "fdai.dev/placement-profile": spec.placement_profile.as_str(),
        "fdai.dev/workload-shape": spec.workload_shape.as_str(),
        "fdai.dev/rbac-profile": spec.rbac_profile.as_str(),
        "fdai.dev/auth-profile": spec.auth_profile.as_str(),
    })
}

pub(super) fn build_read_only_rules(include_cluster_resources: bool) -> Vec<Value> {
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

pub(super) fn build_cluster_metadata_only_rules() -> Vec<Value> {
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

/// The Secret that holds the identity and the key from the enrollment, and the CA of a private gateway.
#[must_use]
pub fn observer_key_secret_name(observer_name: &str) -> String {
    format!("{observer_name}-edge-key")
}

/// What the observer needs to sign and deliver. The Secret is optional, because an operator enrolls
/// the observer after this workload exists; without it the observer runs and delivers nothing.
fn observer_delivery_env(spec: &ObserverInstallationSpec) -> Vec<Value> {
    if spec.cluster_ref.is_empty() {
        return Vec::new();
    }
    let secret = observer_key_secret_name(&spec.name);
    let from_secret = |name: &str| {
        json!({ "name": name, "valueFrom": {
            "secretKeyRef": { "name": secret, "key": name, "optional": true }
        }})
    };
    vec![
        json!({ "name": "FDAI_OBSERVER_CLUSTER_REF", "value": spec.cluster_ref }),
        from_secret("FDAI_OBSERVER_PRINCIPAL"),
        from_secret("FDAI_EDGE_HMAC_KEY"),
        from_secret("FDAI_GATEWAY_CA_PEM"),
    ]
}

pub(super) fn build_pod_spec(spec: &ObserverInstallationSpec) -> (Value, Value) {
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
                "name": ENTRA_TOKEN_VOLUME,
                "mountPath": "/var/run/secrets/azure/tokens",
                "readOnly": true
            }));
            volumes.push(json!({
                "name": ENTRA_TOKEN_VOLUME,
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

    let mut container_env: Vec<Value> = observer_delivery_env(spec);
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
            // The release ships the observer inside the Core image, whose own entry point is Core.
            "command": ["/usr/local/bin/fdai-aks-observer"],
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

pub(super) fn build_network_policy_document(spec: &ObserverInstallationSpec, labels: &Value, ann: &Value) -> Value {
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
        NetworkPolicyMode::CiliumNetworkPolicy | NetworkPolicyMode::CiliumCidrNetworkPolicy => {
            let by_name = spec.network_policy_mode == NetworkPolicyMode::CiliumNetworkPolicy;
            let mut dns_rules: Vec<Value> = spec
                .gateway_fqdns
                .iter()
                .map(|f| json!({ "matchName": f }))
                .collect();
            if spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
                dns_rules.push(json!({ "matchName": "login.microsoftonline.com" }));
            }
            dns_rules.push(json!({ "matchPattern": "*.svc.cluster.local" }));

            let mut dns_ports = json!({
                "ports": [
                    { "port": "53", "protocol": "UDP" },
                    { "port": "53", "protocol": "TCP" }
                ]
            });
            if by_name {
                // Mandatory Cilium L7 DNS visibility rules so `toFQDNs` caches gateway & Entra IPs.
                dns_ports["rules"] = json!({ "dns": dns_rules });
            }
            let mut egress: Vec<Value> = vec![
                // Resilient to Private Endpoint IP drift & API Server VNet Integration DNAT.
                json!({
                    "toEntities": ["kube-apiserver"],
                    "toPorts": [{
                        "ports": [{ "port": spec.api_port.to_string(), "protocol": "TCP" }]
                    }]
                }),
                json!({
                    "toEndpoints": [{
                        "matchLabels": {
                            "io.kubernetes.pod.namespace": "kube-system",
                            "k8s-app": "kube-dns"
                        }
                    }],
                    "toPorts": [dns_ports]
                }),
            ];
            if by_name && spec.auth_profile == AuthProfile::EntraWorkloadIdentity {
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
            if by_name && !spec.gateway_fqdns.is_empty() {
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

pub(super) fn verify_container_pss_restricted(c: &Value) -> Result<(), &'static str> {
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
