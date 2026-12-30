// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-Dependency Pure-Rust Kubernetes Workload & AKS PowerState Posture Analyzer.
//!
//! Combines three grounded sources without hallucination (`execution_authority = false`):
//! 1. PostgreSQL `kubernetes_lifecycle_cursor` + `kubernetes_lifecycle_observation` receipts.
//! 2. Read-only AKS `powerState` / `provisioningState` inspection (`Running` vs `Stopped`).
//! 3. Strictly whitelisted read-only Kubernetes workload snapshots (`pods`, `deployments`, `services`, `events`)
//!    when clusters are `Running`, with Korean <-> English microservice alias matching (`주문서비스` -> `order`).

use crate::ag_ui_surface::{GraphEdgeInput, MetricBarItem};
use crate::azure_support_ticket::redact_support_payload_secrets;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AksClusterPowerStatus {
    pub name: String,
    pub resource_group: String,
    pub power_state: String,        // "Running" | "Stopped" | "Unknown"
    pub provisioning_state: String, // "Succeeded" | ...
    pub k8s_version: String,
    pub observer_limitation: String, // e.g., "source_unavailable" | "active" | ""
    /// `None` when the count could not be read.
    pub observer_observations_count: Option<i64>,
    pub observer_updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K8sPodSummary {
    pub cluster: String,
    pub namespace: String,
    pub name: String,
    pub phase: String,
    pub ready_containers: usize,
    pub total_containers: usize,
    pub restarts: u64,
    pub waiting_or_terminated_reason: String, // e.g., "CrashLoopBackOff" | "OOMKilled" | "ImagePullBackOff"
    pub owner_kind: String,
    pub owner_name: String,
    pub healthy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K8sDeploymentSummary {
    pub cluster: String,
    pub namespace: String,
    pub name: String,
    pub desired: i64,
    pub ready: i64,
    pub available: i64,
    pub healthy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K8sServiceSummary {
    pub cluster: String,
    pub namespace: String,
    pub name: String,
    pub service_type: String,
    pub cluster_ip: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K8sWarningEvent {
    pub cluster: String,
    pub namespace: String,
    pub involved_name: String,
    pub reason: String,
    pub message: String,
    pub count: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct K8sWorkloadPostureReport {
    pub clusters: Vec<AksClusterPowerStatus>,
    pub pods: Vec<K8sPodSummary>,
    pub deployments: Vec<K8sDeploymentSummary>,
    pub services: Vec<K8sServiceSummary>,
    pub warning_events: Vec<K8sWarningEvent>,
    pub live_k8s_probed: bool,
    pub observed_identifiers: Vec<String>,
    pub execution_authority: bool,
}

/// Detect whether a prompt is asking about AKS clusters, Kubernetes workloads, Pods, Deployments,
/// or common Korean/English microservice names (`주문서비스`, `상품서비스`, `order-service`, etc.).
#[must_use]
pub fn is_k8s_workload_prompt(prompt: &str) -> bool {
    let low = prompt.to_ascii_lowercase();
    let explicit_aks_k8s = low.contains("aks")
        || low.contains("k8s")
        || low.contains("kubernetes")
        || prompt.contains("쿠버네티스")
        || prompt.contains("에이케이에스");
    // Never trigger AKS/K8s workload probes on non-K8s Azure/cloud services (ACR, Service Fabric,
    // ADX/Kusto, SignalR, OpenShift, AWS EKS, GCP GKE, Chaos Studio) unless AKS/K8s is explicitly asked.
    let non_aks_service = [
        "service fabric",
        "data explorer",
        "kusto",
        "signalr",
        "container registry",
        "openshift",
        "chaos studio",
        "aws ",
        "eks",
        "gcp ",
        "gke",
        "cloud run",
        "cosmos",
    ]
    .iter()
    .any(|k| low.contains(k))
        || prompt.contains("레지스트리")
        || low.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "acr");
    if non_aks_service && !explicit_aks_k8s {
        return false;
    }
    let en_hits = [
        "aks",
        "k8s",
        "kubernetes",
        "pod",
        "pods",
        "deployment",
        "statefulset",
        "daemonset",
        "namespace",
        "crashloop",
        "oomkill",
        "imagepull",
        "kubectl",
        "order-service",
        "product-service",
        "store-front",
        "makeline",
        "aks-store-demo",
    ];
    if en_hits.iter().any(|k| low.contains(k)) {
        return true;
    }
    let ko_hits = [
        "파드",
        "포드",
        "디플로이먼트",
        "네임스페이스",
        "쿠버네티스",
        "에이케이에스",
        "주문서비스",
        "주문 서비스",
        "상품서비스",
        "상품 서비스",
        "제품서비스",
        "결제서비스",
        "재고서비스",
        "장바구니",
        "스토어",
    ];
    if ko_hits.iter().any(|k| prompt.contains(k)) {
        return true;
    }
    // Generic `클러스터` / `컨테이너` / `워크로드` only trigger K8s when not paired with container-app/registry/other clusters
    if (prompt.contains("클러스터") || prompt.contains("워크로드"))
        && !low.contains("container app")
        && !prompt.contains("컨테이너 앱")
    {
        return true;
    }
    false
}

/// Extract normalized service/workload search tokens from Korean or English prompts.
#[must_use]
pub fn extract_k8s_service_focus_terms(prompt: &str) -> Vec<String> {
    let low = prompt.to_ascii_lowercase();
    let mut terms: BTreeSet<String> = BTreeSet::new();

    let alias_map: &[(&[&str], &str)] = &[
        (&["주문서비스", "주문 서비스", "주문", "order-service", "order"], "order"),
        (&["상품서비스", "상품 서비스", "제품서비스", "상품", "product-service", "product"], "product"),
        (&["스토어", "프론트", "store-front", "aks-store-demo", "store"], "store"),
        (&["결제서비스", "결제", "payment"], "payment"),
        (&["재고서비스", "재고", "inventory"], "inventory"),
        (&["장바구니", "cart"], "cart"),
        (&["메이크라인", "makeline"], "makeline"),
        (&["래빗", "rabbitmq", "mq"], "rabbitmq"),
    ];
    for (needles, canonical) in alias_map {
        if needles
            .iter()
            .any(|n| prompt.contains(n) || low.contains(n))
        {
            terms.insert((*canonical).to_string());
        }
    }

    for tok in low.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        if tok.contains('-') && tok.len() >= 5 && tok.len() <= 64 {
            terms.insert(tok.to_string());
        }
    }

    terms.into_iter().collect()
}

/// Strictly validate that any `kubectl` command string is 100% read-only and secret-safe.
/// Rejects shell metacharacters, mutations (`delete`/`apply`/`patch`/`exec`/`scale`/etc.), and `secrets`.
#[must_use]
pub fn is_safe_readonly_kubectl_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || trimmed.len() > 240 {
        return false;
    }
    let forbidden_chars = [';', '|', '&', '`', '$', '>', '<', '\n', '\r', '\0', '(', ')'];
    if trimmed.chars().any(|c| forbidden_chars.contains(&c)) {
        return false;
    }
    let tokens: Vec<String> = trimmed
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    if tokens.len() < 3 || tokens[0] != "kubectl" {
        return false;
    }
    if tokens[1] != "get" && tokens[1] != "describe" {
        return false;
    }
    let blocked_tokens = [
        "secret",
        "secrets",
        "configmap",
        "configmaps",
        "cm",
        "serviceaccount",
        "serviceaccounts",
        "sa",
        "delete",
        "apply",
        "patch",
        "edit",
        "exec",
        "scale",
        "drain",
        "cordon",
        "uncordon",
        "rollout",
        "port-forward",
        "cp",
        "create",
        "replace",
        "run",
        "attach",
        "debug",
        "proxy",
        "auth",
    ];
    let blocked_flag_prefixes = [
        "--kubeconfig",
        "--token",
        "--server",
        "--as",
        "--certificate-authority",
        "--client-key",
        "--client-certificate",
        "--password",
        "--username",
        "-s=",
    ];
    for tok in &tokens[2..] {
        if blocked_flag_prefixes.iter().any(|p| tok.starts_with(p)) {
            return false;
        }
        for part in tok.split(',') {
            if blocked_tokens.contains(&part) {
                return false;
            }
        }
    }
    true
}

/// Parse standard `kubectl get pods,deployments,services -A -o json` (List of mixed Items)
/// into deterministic Pod/Deployment/Service summaries.
pub fn parse_kubectl_list_json(
    cluster_name: &str,
    list_json: &Value,
    report: &mut K8sWorkloadPostureReport,
) {
    let Some(items) = list_json.get("items").and_then(Value::as_array) else {
        return;
    };
    let mut id_set: BTreeSet<String> = report.observed_identifiers.iter().cloned().collect();
    id_set.insert(cluster_name.to_string());

    for item in items.iter().take(400) {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let ns = item
            .pointer("/metadata/namespace")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        id_set.insert(ns.clone());
        id_set.insert(name.clone());

        match kind {
            "Pod" => {
                let phase = item
                    .pointer("/status/phase")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown")
                    .to_string();
                let statuses = item
                    .pointer("/status/containerStatuses")
                    .and_then(Value::as_array);
                let mut total_c = 0_usize;
                let mut ready_c = 0_usize;
                let mut restarts = 0_u64;
                let mut problem_reason = String::new();
                if let Some(arr) = statuses {
                    total_c = arr.len();
                    for cs in arr {
                        if cs.get("ready").and_then(Value::as_bool).unwrap_or(false) {
                            ready_c += 1;
                        }
                        restarts = restarts
                            .saturating_add(cs.get("restartCount").and_then(Value::as_u64).unwrap_or(0));
                        if problem_reason.is_empty() {
                            if let Some(r) = cs.pointer("/state/waiting/reason").and_then(Value::as_str) {
                                problem_reason = r.to_string();
                            } else if let Some(r) =
                                cs.pointer("/lastState/terminated/reason").and_then(Value::as_str)
                            {
                                if r != "Completed" {
                                    problem_reason = r.to_string();
                                }
                            } else if let Some(r) =
                                cs.pointer("/state/terminated/reason").and_then(Value::as_str)
                            {
                                if r != "Completed" {
                                    problem_reason = r.to_string();
                                }
                            }
                        }
                    }
                }
                let owner_kind = item
                    .pointer("/metadata/ownerReferences/0/kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let owner_name = item
                    .pointer("/metadata/ownerReferences/0/name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let healthy = (phase == "Running"
                    && total_c > 0
                    && ready_c == total_c
                    && problem_reason.is_empty()
                    && restarts < 3)
                    || phase == "Succeeded";
                report.pods.push(K8sPodSummary {
                    cluster: cluster_name.to_string(),
                    namespace: ns,
                    name,
                    phase,
                    ready_containers: ready_c,
                    total_containers: total_c,
                    restarts,
                    waiting_or_terminated_reason: problem_reason,
                    owner_kind,
                    owner_name,
                    healthy,
                });
            }
            "Deployment" => {
                let desired = item.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
                let ready = item
                    .pointer("/status/readyReplicas")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let available = item
                    .pointer("/status/availableReplicas")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let healthy = desired == 0 || (ready >= desired && available >= desired);
                report.deployments.push(K8sDeploymentSummary {
                    cluster: cluster_name.to_string(),
                    namespace: ns,
                    name,
                    desired,
                    ready,
                    available,
                    healthy,
                });
            }
            "Service" => {
                let stype = item
                    .pointer("/spec/type")
                    .and_then(Value::as_str)
                    .unwrap_or("ClusterIP")
                    .to_string();
                let cip = item
                    .pointer("/spec/clusterIP")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                report.services.push(K8sServiceSummary {
                    cluster: cluster_name.to_string(),
                    namespace: ns,
                    name,
                    service_type: stype,
                    cluster_ip: cip,
                });
            }
            "Event" => {
                let ev_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                if ev_type.eq_ignore_ascii_case("Warning") && report.warning_events.len() < 25 {
                    let involved = item
                        .pointer("/involvedObject/name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let reason = item.get("reason").and_then(Value::as_str).unwrap_or("").to_string();
                    let raw_msg = item.get("message").and_then(Value::as_str).unwrap_or("");
                    let (redacted_msg, _) = redact_support_payload_secrets(raw_msg);
                    let msg: String = redacted_msg
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(180)
                        .collect();
                    let cnt = item.get("count").and_then(Value::as_i64).unwrap_or(1);
                    report.warning_events.push(K8sWarningEvent {
                        cluster: cluster_name.to_string(),
                        namespace: ns,
                        involved_name: involved,
                        reason,
                        message: msg,
                        count: cnt,
                    });
                }
            }
            _ => {}
        }
    }

    report.observed_identifiers = id_set.into_iter().take(240).collect();
    report.execution_authority = false;
}

impl K8sWorkloadPostureReport {
    #[must_use]
    pub fn to_evidence_block(&self, prompt: &str) -> String {
        if self.clusters.is_empty() && self.pods.is_empty() && self.deployments.is_empty() {
            return String::new();
        }
        let focus_terms = extract_k8s_service_focus_terms(prompt);
        let mut out = String::from(
            "[KUBERNETES WORKLOAD & AKS POWERSTATE REAL-TIME AUDIT (execution_authority=false)]\n",
        );

        let running_clusters = self
            .clusters
            .iter()
            .filter(|c| c.power_state.eq_ignore_ascii_case("Running"))
            .count();
        let stopped_clusters = self
            .clusters
            .iter()
            .filter(|c| c.power_state.eq_ignore_ascii_case("Stopped"))
            .count();
        out.push_str(&format!(
            "- AKS Clusters audited: total={}, Running={}, Stopped={}\n",
            self.clusters.len(),
            running_clusters,
            stopped_clusters
        ));
        for c in &self.clusters {
            let observed = c
                .observer_observations_count
                .map_or_else(|| String::from("unmeasured"), |count| count.to_string());
            let obs_note = if c.observer_limitation.is_empty() {
                format!("observer_observations={observed}")
            } else {
                format!(
                    "observer_limitation={}, observer_observations={observed}",
                    c.observer_limitation
                )
            };
            out.push_str(&format!(
                "  * cluster=`{}` (rg=`{}`, k8s=`{}`, provisioning=`{}`, powerState=`{}`, {})\n",
                c.name, c.resource_group, c.k8s_version, c.provisioning_state, c.power_state, obs_note
            ));
        }

        if stopped_clusters > 0 && running_clusters == 0 && self.pods.is_empty() {
            out.push_str(
                "- CRITICAL ROOT CAUSE: All observed AKS clusters are currently `PowerState=Stopped` (control plane & nodes halted). \
                 Therefore in-cluster workloads/pods (e.g., `order-service`, `product-service`) are NOT running and Kubernetes API/observer reports `source_unavailable`. \
                 Do NOT claim pods are healthy; explicitly report that the AKS cluster itself is Stopped and workloads are unavailable until the cluster is started under operator approval.\n",
            );
        }

        if !self.pods.is_empty() {
            let healthy_cnt = self.pods.iter().filter(|p| p.healthy).count();
            let unhealthy: Vec<&K8sPodSummary> = self.pods.iter().filter(|p| !p.healthy).collect();
            out.push_str(&format!(
                "- Live Kubernetes Pods: total={}, healthy={}, unhealthy={}\n",
                self.pods.len(),
                healthy_cnt,
                unhealthy.len()
            ));

            if !focus_terms.is_empty() {
                let matched_pods: Vec<&K8sPodSummary> = self
                    .pods
                    .iter()
                    .filter(|p| {
                        let nm = p.name.to_ascii_lowercase();
                        let ow = p.owner_name.to_ascii_lowercase();
                        focus_terms.iter().any(|t| nm.contains(t) || ow.contains(t))
                    })
                    .collect();
                out.push_str(&format!(
                    "- Focus-matched Pods (terms={:?}): {} found\n",
                    focus_terms,
                    matched_pods.len()
                ));
                for p in matched_pods.iter().take(15) {
                    out.push_str(&format!(
                        "  * pod=`{}` (cluster=`{}`, ns=`{}`, phase={}, ready={}/{}, restarts={}, reason=`{}`, healthy={})\n",
                        p.name,
                        p.cluster,
                        p.namespace,
                        p.phase,
                        p.ready_containers,
                        p.total_containers,
                        p.restarts,
                        if p.waiting_or_terminated_reason.is_empty() { "none" } else { &p.waiting_or_terminated_reason },
                        p.healthy
                    ));
                }
            }

            for p in unhealthy.iter().take(12) {
                out.push_str(&format!(
                    "  ! UNHEALTHY pod=`{}` (cluster=`{}`, ns=`{}`, phase={}, ready={}/{}, restarts={}, reason=`{}`)\n",
                    p.name,
                    p.cluster,
                    p.namespace,
                    p.phase,
                    p.ready_containers,
                    p.total_containers,
                    p.restarts,
                    if p.waiting_or_terminated_reason.is_empty() { "not_ready" } else { &p.waiting_or_terminated_reason }
                ));
            }
        }

        if !self.deployments.is_empty() {
            let degraded: Vec<&K8sDeploymentSummary> =
                self.deployments.iter().filter(|d| !d.healthy).collect();
            out.push_str(&format!(
                "- Live Deployments: total={}, degraded={}\n",
                self.deployments.len(),
                degraded.len()
            ));
            for d in degraded.iter().take(10) {
                out.push_str(&format!(
                    "  ! DEGRADED deployment=`{}` (cluster=`{}`, ns=`{}`, ready={}/{})\n",
                    d.name, d.cluster, d.namespace, d.ready, d.desired
                ));
            }
        }

        if !self.warning_events.is_empty() {
            out.push_str(&format!(
                "- Recent Kubernetes Warning Events: {} captured\n",
                self.warning_events.len()
            ));
            for ev in self.warning_events.iter().take(8) {
                out.push_str(&format!(
                    "  ! event ns=`{}` target=`{}` reason=`{}` (x{}): {}\n",
                    ev.namespace, ev.involved_name, ev.reason, ev.count, ev.message
                ));
            }
        }

        out
    }

    /// Build Zero-Dep AG-UI 3-hop topology graph edges (`Cluster -> Namespace -> Deployment -> Pod`
    /// or `Cluster -> Observer(source_unavailable)` when Stopped).
    #[must_use]
    pub fn to_ag_ui_graph_edges(&self, prompt: &str) -> Vec<GraphEdgeInput> {
        let mut edges = Vec::new();
        let focus = extract_k8s_service_focus_terms(prompt);

        if !self.pods.is_empty() {
            let mut selected_pods: Vec<&K8sPodSummary> = if !focus.is_empty() {
                self.pods
                    .iter()
                    .filter(|p| {
                        let nm = p.name.to_ascii_lowercase();
                        let ow = p.owner_name.to_ascii_lowercase();
                        focus.iter().any(|t| nm.contains(t) || ow.contains(t))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            if selected_pods.is_empty() {
                selected_pods = self.pods.iter().filter(|p| !p.healthy).take(10).collect();
            }
            if selected_pods.is_empty() {
                selected_pods = self.pods.iter().take(10).collect();
            }
            for p in selected_pods.iter().take(12) {
                let c_id = format!("aks/{}", p.cluster);
                let ns_id = format!("aks/{}/ns/{}", p.cluster, p.namespace);
                let owner_id = if !p.owner_name.is_empty() {
                    format!("aks/{}/ns/{}/workload/{}", p.cluster, p.namespace, p.owner_name)
                } else {
                    ns_id.clone()
                };
                let pod_id = format!("aks/{}/ns/{}/pod/{}", p.cluster, p.namespace, p.name);
                edges.push(GraphEdgeInput {
                    root_id: c_id.clone(),
                    from_id: c_id.clone(),
                    to_id: ns_id.clone(),
                    link_type: String::from("contains_ns"),
                    direction: String::from("outbound"),
                    hop_depth: 1,
                });
                if owner_id != ns_id {
                    edges.push(GraphEdgeInput {
                        root_id: c_id.clone(),
                        from_id: ns_id,
                        to_id: owner_id.clone(),
                        link_type: String::from("runs_workload"),
                        direction: String::from("outbound"),
                        hop_depth: 2,
                    });
                    edges.push(GraphEdgeInput {
                        root_id: c_id,
                        from_id: owner_id,
                        to_id: pod_id,
                        link_type: if p.healthy {
                            String::from("pod_ready")
                        } else {
                            String::from("pod_unhealthy")
                        },
                        direction: String::from("outbound"),
                        hop_depth: 3,
                    });
                } else {
                    edges.push(GraphEdgeInput {
                        root_id: c_id,
                        from_id: ns_id,
                        to_id: pod_id,
                        link_type: if p.healthy {
                            String::from("pod_ready")
                        } else {
                            String::from("pod_unhealthy")
                        },
                        direction: String::from("outbound"),
                        hop_depth: 2,
                    });
                }
            }
            return edges;
        }

        // When clusters are Stopped or observer is source_unavailable, visualize Cluster -> State/Observer graph
        for c in self.clusters.iter().take(6) {
            let rg_id = format!("rg/{}", c.resource_group);
            let c_id = format!("aks/{}", c.name);
            let state_id = format!("state/{}:{}", c.name, c.power_state);
            edges.push(GraphEdgeInput {
                root_id: c_id.clone(),
                from_id: rg_id,
                to_id: c_id.clone(),
                link_type: String::from("contains"),
                direction: String::from("inbound"),
                hop_depth: 1,
            });
            edges.push(GraphEdgeInput {
                root_id: c_id.clone(),
                from_id: c_id.clone(),
                to_id: state_id,
                link_type: format!("power_{}", c.power_state.to_ascii_lowercase()),
                direction: String::from("outbound"),
                hop_depth: 1,
            });
            if !c.observer_limitation.is_empty() {
                edges.push(GraphEdgeInput {
                    root_id: c_id.clone(),
                    from_id: c_id,
                    to_id: format!("observer/{}:{}", c.name, c.observer_limitation),
                    link_type: String::from("observer_status"),
                    direction: String::from("outbound"),
                    hop_depth: 2,
                });
            }
        }
        edges
    }

    /// One bar per cluster power state, and the pods that were read. A power state or a pod list that
    /// was not read stays unmeasured, never `0`.
    #[must_use]
    pub fn to_ag_ui_metric_bars(&self, en: bool) -> Vec<MetricBarItem> {
        let pick = |ko: &str, english: &str| if en { english.to_string() } else { ko.to_string() };
        let bar = |id: &str, label: String, value: Option<usize>, tone: &str, detail: String| MetricBarItem {
            id: id.to_string(),
            label,
            value: value.map(|n| n as f64),
            measured: value.is_some(),
            unit: pick("개", ""),
            tone: tone.to_string(),
            detail,
        };
        let in_state = |state: &str| {
            self.clusters
                .iter()
                .filter(|c| c.power_state.trim().eq_ignore_ascii_case(state))
                .count()
        };
        let (running, stopped) = (in_state("Running"), in_state("Stopped"));
        let other = self.clusters.len() - running - stopped;
        let mut items = Vec::new();
        if !self.clusters.is_empty() {
            items.push(bar(
                "aks_running",
                pick("실행 중인 클러스터", "Running clusters"),
                Some(running),
                "ok",
                String::new(),
            ));
            items.push(bar(
                "aks_stopped",
                pick("중지된 클러스터", "Stopped clusters"),
                Some(stopped),
                if stopped > 0 { "warn" } else { "neutral" },
                String::new(),
            ));
            if other > 0 {
                items.push(bar(
                    "aks_unknown",
                    pick("전원 상태를 모르는 클러스터", "Clusters with an unknown power state"),
                    Some(other),
                    "neutral",
                    String::new(),
                ));
            }
        }
        if self.pods.is_empty() {
            if !self.clusters.is_empty() {
                items.push(bar(
                    "k8s_pods_unobserved",
                    pick("파드", "Pods"),
                    None,
                    "neutral",
                    pick(
                        "클러스터 안을 읽지 못해 수를 알 수 없음",
                        "The cluster was not read, so the number is unknown",
                    ),
                ));
            }
        } else {
            let ready = self.pods.iter().filter(|p| p.healthy).count();
            let unhealthy = self.pods.len() - ready;
            items.push(bar("k8s_pods_healthy", pick("정상 파드", "Ready pods"), Some(ready), "ok", String::new()));
            items.push(bar(
                "k8s_pods_unhealthy",
                pick("이상 파드", "Unhealthy pods"),
                Some(unhealthy),
                if unhealthy == 0 { "neutral" } else { "bad" },
                if en {
                    format!("{} warning events", self.warning_events.len())
                } else {
                    format!("경고 이벤트 {}건", self.warning_events.len())
                },
            ));
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn k8s_workload_analyzer_stopped_running_and_security_invariants() {
        // 1. Korean/English prompt detection & service alias extraction
        assert!(is_k8s_workload_prompt("주문서비스 pod 문제 없나?"));
        assert!(is_k8s_workload_prompt("aks-store-demo product-service 상태 알려줘"));
        assert!(!is_k8s_workload_prompt("안녕하세요 반갑습니다"));
        let terms = extract_k8s_service_focus_terms("주문서비스와 product-service pod 문제 없나?");
        assert!(terms.contains(&String::from("order")));
        assert!(terms.contains(&String::from("product")));

        // 2. Strict read-only kubectl command whitelist
        assert!(is_safe_readonly_kubectl_command("kubectl get pods,deployments,services -A -o json"));
        assert!(!is_safe_readonly_kubectl_command("kubectl delete pod order-service-1"));
        assert!(!is_safe_readonly_kubectl_command("kubectl get secrets -A -o json"));
        assert!(!is_safe_readonly_kubectl_command("kubectl get configmaps -A -o json"));
        assert!(!is_safe_readonly_kubectl_command("kubectl get pods --kubeconfig=/etc/passwd"));
        assert!(!is_safe_readonly_kubectl_command("kubectl get pods --as=system:admin"));
        assert!(!is_safe_readonly_kubectl_command("kubectl get pods -A; rm -rf /"));
        assert!(!is_safe_readonly_kubectl_command("kubectl exec -it order-service -- sh"));

        // 3. Stopped cluster root-cause report + unmeasured-never-zero AG-UI bars
        let mut stopped_rep = K8sWorkloadPostureReport::default();
        stopped_rep.clusters.push(AksClusterPowerStatus {
            name: String::from("aks-store-demo"),
            resource_group: String::from("rg-fdai-sre-lab-wus3"),
            power_state: String::from("Stopped"),
            provisioning_state: String::from("Succeeded"),
            k8s_version: String::from("1.36.4"),
            observer_limitation: String::from("source_unavailable"),
            observer_observations_count: Some(0),
            observer_updated_at: String::from("2026-11-25T10:34:21Z"),
        });
        let blk = stopped_rep.to_evidence_block("주문서비스 pod 문제 없나?");
        assert!(blk.contains("PowerState=Stopped"));
        assert!(blk.contains("aks-store-demo"));
        assert!(blk.contains("source_unavailable"));
        let bars = stopped_rep.to_ag_ui_metric_bars(false);
        assert!(bars.iter().any(|b| b.id == "k8s_pods_unobserved" && !b.measured && b.value.is_none()));
        assert!(!stopped_rep.to_ag_ui_graph_edges("주문서비스 pod").is_empty());

        // 4. Running cluster kubectl JSON parsing (order-service CrashLoopBackOff vs product-service Running)
        let mut running_rep = K8sWorkloadPostureReport::default();
        running_rep.clusters.push(AksClusterPowerStatus {
            name: String::from("aks-store-demo"),
            resource_group: String::from("rg-fdai-sre-lab-wus3"),
            power_state: String::from("Running"),
            provisioning_state: String::from("Succeeded"),
            k8s_version: String::from("1.36.4"),
            observer_limitation: String::new(),
            observer_observations_count: Some(12),
            observer_updated_at: String::from("2026-11-30T12:00:00Z"),
        });
        let sample = json!({
            "items": [
                {
                    "kind": "Pod",
                    "metadata": {
                        "namespace": "pets",
                        "name": "order-service-7f9b8c-abc12",
                        "ownerReferences": [{"kind": "ReplicaSet", "name": "order-service-7f9b8c"}]
                    },
                    "status": {
                        "phase": "Running",
                        "containerStatuses": [{
                            "ready": false,
                            "restartCount": 6,
                            "state": {"waiting": {"reason": "CrashLoopBackOff"}}
                        }]
                    }
                },
                {
                    "kind": "Pod",
                    "metadata": {
                        "namespace": "pets",
                        "name": "product-service-6d4c2-xyz99",
                        "ownerReferences": [{"kind": "ReplicaSet", "name": "product-service-6d4c2"}]
                    },
                    "status": {
                        "phase": "Running",
                        "containerStatuses": [{
                            "ready": true,
                            "restartCount": 0,
                            "state": {"running": {}}
                        }]
                    }
                },
                {
                    "kind": "Deployment",
                    "metadata": {"namespace": "pets", "name": "order-service"},
                    "spec": {"replicas": 1},
                    "status": {"readyReplicas": 0, "availableReplicas": 0}
                }
            ]
        });
        parse_kubectl_list_json("aks-store-demo", &sample, &mut running_rep);
        assert!(!running_rep.execution_authority);
        assert_eq!(running_rep.pods.len(), 2);
        assert!(!running_rep.pods[0].healthy);
        assert_eq!(running_rep.pods[0].waiting_or_terminated_reason, "CrashLoopBackOff");
        assert!(running_rep.pods[1].healthy);
        let run_blk = running_rep.to_evidence_block("주문서비스 pod 문제 없나?");
        assert!(run_blk.contains("order-service-7f9b8c-abc12"));
        assert!(run_blk.contains("CrashLoopBackOff"));
        let run_edges = running_rep.to_ag_ui_graph_edges("주문서비스 pod 문제 없나?");
        assert!(run_edges.iter().any(|e| e.to_id.contains("order-service-7f9b8c-abc12") && e.link_type == "pod_unhealthy"));
    }
}

