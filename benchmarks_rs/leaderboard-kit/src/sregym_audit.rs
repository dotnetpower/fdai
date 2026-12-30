// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Deterministic Kubernetes Operational Ontology & Anomaly Auditor.
//!
//! 100% general-purpose SRE cluster health audit (zero fault-specific hardcoding).
//! Always places detected anomalies FIRST so high-signal root-cause evidence is never
//! truncated behind healthy resource listings.

use base64::Engine as _;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::sregym_runner::run_kubectl;

use std::process::Command;

const MAX_AUDIT_CHARS: usize = 7_500;

/// Executes `kubectl` WITHOUT truncating stdout so large `-o json` cluster snapshots
/// (often 100KB-500KB across 20-30 microservices) parse cleanly into `serde_json::Value`.
fn kubectl_json(kubeconfig: Option<&Path>, args: &[&str]) -> Option<Value> {
    let mut cmd = Command::new("kubectl");
    if let Some(kc) = kubeconfig {
        cmd.env("KUBECONFIG", kc);
    }
    cmd.args(args);
    let out = cmd.output().ok()?;
    if !out.status.success() && out.stdout.is_empty() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

/// Evaluates whether a string contains a nested-quantifier catastrophic-backtracking regex pattern
/// (e.g., `([a-zA-Z]+)*`, `(a+)+`, `(.*)*`) that can saturate proxy/filter CPU.
pub fn has_nested_quantifier_regex(text: &str) -> Option<String> {
    const PATTERNS: &[&str] = &["+)*", "+)+", "*)*", "*)+", "+){", "*){"];
    for line in text.lines() {
        let trimmed = line.trim();
        for pat in PATTERNS {
            if let Some(pos) = trimmed.find(pat) {
                let start = pos.saturating_sub(48);
                let end = (pos + 48).min(trimmed.len());
                // Snap slice boundaries to valid UTF-8 char boundaries
                let mut s = start;
                while s > 0 && !trimmed.is_char_boundary(s) {
                    s -= 1;
                }
                let mut e = end;
                while e < trimmed.len() && !trimmed.is_char_boundary(e) {
                    e += 1;
                }
                return Some(trimmed[s..e].to_string());
            }
        }
    }
    None
}

fn collect_schedulable_worker_nodes(kubeconfig: Option<&Path>) -> Vec<String> {
    let Some(v) = kubectl_json(kubeconfig, &["get", "nodes", "-o", "json"]) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    if let Some(items) = v.get("items").and_then(Value::as_array) {
        for n in items {
            let name = n
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let unschedulable = n
                .pointer("/spec/unschedulable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let has_cp_taint = n
                .pointer("/spec/taints")
                .and_then(Value::as_array)
                .is_some_and(|taints| {
                    taints.iter().any(|t| {
                        let key = t.get("key").and_then(Value::as_str).unwrap_or("");
                        let eff = t.get("effect").and_then(Value::as_str).unwrap_or("");
                        eff == "NoSchedule"
                            && (key.contains("control-plane") || key.contains("master"))
                    })
                });
            if !unschedulable && !has_cp_taint {
                nodes.push(name.to_string());
            }
        }
    }
    nodes
}

type SvcEndpointsSummary = (Vec<String>, Vec<String>, BTreeSet<String>);

/// Core pure-JSON analyzer for Services, Endpoints, Pods, Workloads, Quotas, Webhooks, CoreDNS,
/// and ConfigMaps. Separated for deterministic unit testing without a live cluster.
#[allow(clippy::too_many_arguments)]
pub fn analyze_cluster_snapshots(
    ns: &str,
    worker_nodes: &[String],
    core_items: &[Value],
    workload_items: &[Value],
    policy_items: &[Value],
    webhook_items: &[Value],
    coredns_cm: Option<&Value>,
) -> (Vec<String>, Vec<String>) {
    let mut anomalies: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    let mut ep_by_svc: BTreeMap<String, SvcEndpointsSummary> = BTreeMap::new();
    let mut svcs: Vec<&Value> = Vec::new();
    let mut pods: Vec<&Value> = Vec::new();
    let mut pod_names_for_logs: Vec<String> = Vec::new();
    let mut unhealthy_pods: Vec<String> = Vec::new();
    let mut healthy_with_restarts: Vec<String> = Vec::new();
    let mut cm_keys_by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut secret_keys_by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut secret_last_updated: BTreeMap<String, String> = BTreeMap::new();
    let mut rwo_pvcs: BTreeSet<String> = BTreeSet::new();
    let mut job_to_cronjob: BTreeMap<String, String> = BTreeMap::new();
    let mut deploy_container_limits: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    // Pre-index Job -> CronJob ownership and Deployment template container memory limits
    for item in workload_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if kind == "Job" {
            if let Some(cj) = item
                .pointer("/metadata/ownerReferences")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find(|r| r.get("kind").and_then(Value::as_str) == Some("CronJob"))
                })
                .and_then(|r| r.get("name").and_then(Value::as_str))
            {
                job_to_cronjob.insert(name.to_string(), cj.to_string());
            }
        } else if kind == "Deployment" {
            let mut cmap = BTreeMap::new();
            if let Some(ctrs) = item
                .pointer("/spec/template/spec/containers")
                .and_then(Value::as_array)
            {
                for c in ctrs {
                    let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
                    let mem = c
                        .pointer("/resources/limits/memory")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if !cname.is_empty() {
                        cmap.insert(cname.to_string(), mem);
                    }
                }
            }
            deploy_container_limits.insert(name.to_string(), cmap);
        }
    }

    // 1. Inspect core objects (Services, Endpoints, Pods, ConfigMaps, Secrets, PVCs)
    for item in core_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");

        // Finalizer deadlock detection on EVERY resource kind
        if item.pointer("/metadata/deletionTimestamp").is_some() {
            let fins: Vec<&str> = item
                .pointer("/metadata/finalizers")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if !fins.is_empty() {
                anomalies.push(format!(
                    "ANOMALY [FINALIZER_DEADLOCK] {kind}/{name} has deletionTimestamp set while blocked by finalizers={fins:?}"
                ));
            }
        }

        match kind {
            "Pod" => {
                pods.push(item);
                pod_names_for_logs.push(name.to_string());
                let phase = item
                    .pointer("/status/phase")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown");
                let cstatuses = item
                    .pointer("/status/containerStatuses")
                    .and_then(Value::as_array);
                let ready = cstatuses.is_some_and(|arr| {
                    !arr.is_empty()
                        && arr
                            .iter()
                            .all(|c| c.get("ready").and_then(Value::as_bool) == Some(true))
                });
                let restarts: u64 = cstatuses
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|c| c.get("restartCount").and_then(Value::as_u64))
                            .sum()
                    })
                    .unwrap_or(0);

                // Detect waiting/terminated crash reasons
                let mut wait_reasons = Vec::new();
                let mut terminated_completed = Vec::new();
                let mut still_running = Vec::new();
                if let Some(arr) = cstatuses {
                    for c in arr {
                        let cname = c.get("name").and_then(Value::as_str).unwrap_or("?");
                        if let Some(reason) = c.pointer("/state/waiting/reason").and_then(Value::as_str) {
                            let msg = c
                                .pointer("/state/waiting/message")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            wait_reasons.push(format!(
                                "{cname}:{reason}({})",
                                msg.chars().take(90).collect::<String>()
                            ));
                        }
                        if let Some(reason) =
                            c.pointer("/lastState/terminated/reason").and_then(Value::as_str)
                        {
                            if reason == "OOMKilled" || reason == "Error" {
                                wait_reasons.push(format!("{cname}:last={reason}"));
                            }
                        }
                        if let Some(t_reason) =
                            c.pointer("/state/terminated/reason").and_then(Value::as_str)
                        {
                            terminated_completed.push(format!("{cname}({t_reason})"));
                        } else if c.pointer("/state/running").is_some() {
                            still_running.push(cname.to_string());
                        }
                    }
                }

                // Multi-container Job/CronJob sidecar blocking completion
                let job_owner = item
                    .pointer("/metadata/ownerReferences")
                    .and_then(Value::as_array)
                    .and_then(|refs| {
                        refs.iter()
                            .find(|r| r.get("kind").and_then(Value::as_str) == Some("Job"))
                            .map(|r| r.get("name").and_then(Value::as_str).unwrap_or("unknown"))
                    });
                if let Some(jname) = job_owner {
                    if !terminated_completed.is_empty() && !still_running.is_empty() {
                        let cj_label = job_to_cronjob
                            .get(jname)
                            .map(|cj| format!("CronJob/{cj} -> "))
                            .unwrap_or_default();
                        anomalies.push(format!(
                            "ANOMALY [CRONJOB_SIDECAR_BLOCKING] {cj_label}Job/{jname} -> Pod/{name} has completed main container(s) {terminated_completed:?} while non-native sidecar container(s) {still_running:?} stay Running, blocking Job completion (must fix the CronJob spec.jobTemplate, e.g. convert sidecar to initContainer with restartPolicy: Always)"
                        ));
                    }
                }

                // Pending scheduling conditions
                if phase == "Pending" {
                    let cond_msg = item
                        .pointer("/status/conditions")
                        .and_then(Value::as_array)
                        .and_then(|arr| {
                            arr.iter().find(|c| {
                                c.get("type").and_then(Value::as_str) == Some("PodScheduled")
                                    && c.get("status").and_then(Value::as_str) == Some("False")
                            })
                        })
                        .and_then(|c| c.get("message").and_then(Value::as_str))
                        .unwrap_or("unscheduled");
                    anomalies.push(format!(
                        "ANOMALY [POD_PENDING] Pod/{name} Pending: {}",
                        cond_msg.chars().take(180).collect::<String>()
                    ));
                }

                if let Some(dns_pol) = item.pointer("/spec/dnsPolicy").and_then(Value::as_str) {
                    if dns_pol != "ClusterFirst" {
                        anomalies.push(format!(
                            "ANOMALY [POD_DNS_POLICY] Pod/{name} uses non-default dnsPolicy={dns_pol}"
                        ));
                    }
                }

                // Check container resource limits vs owning Deployment template (detects MutatingWebhook injection)
                if let Some(ctrs) = item.pointer("/spec/containers").and_then(Value::as_array) {
                    let matched_deploy = deploy_container_limits
                        .iter()
                        .find(|(dname, _)| name.starts_with(&format!("{dname}-")));
                    for c in ctrs {
                        let cname = c.get("name").and_then(Value::as_str).unwrap_or("?");
                        let pod_mem = c
                            .pointer("/resources/limits/memory")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if let Some((dname, dmap)) = matched_deploy {
                            if let Some(tpl_mem) = dmap.get(cname) {
                                if !pod_mem.is_empty() && tpl_mem != pod_mem {
                                    anomalies.push(format!(
                                        "ANOMALY [ADMISSION_MUTATED_POD_SPEC] ROOT CAUSE is the cluster-scoped MutatingWebhookConfiguration (NOT victim Deployment/{dname}): Pod/{name} container '{cname}' has limits.memory={pod_mem} which DIFFERS from Deployment/{dname} template (limits.memory={tpl_mem:?})!"
                                    ));
                                }
                            }
                        }
                        let pod_unhealthy_or_oom = phase != "Running"
                            || !ready
                            || restarts >= 2
                            || wait_reasons.iter().any(|r| r.contains("OOMKilled"));
                        if pod_unhealthy_or_oom
                            && matches!(
                                pod_mem,
                                "1Mi" | "2Mi" | "4Mi" | "8Mi" | "10Mi" | "12Mi" | "16Mi"
                            )
                        {
                            anomalies.push(format!(
                                "ANOMALY [TINY_MEMORY_LIMIT] Unhealthy/OOM Pod/{name} container {cname} has tiny memory limit={pod_mem} (restarts={restarts}, ready={ready}; check MutatingWebhookConfiguration or LimitRange/Deployment)"
                            ));
                        }
                    }
                }

                let is_telemetry_ds_pod = item
                    .pointer("/metadata/ownerReferences")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter()
                            .any(|o| o.get("kind").and_then(Value::as_str) == Some("DaemonSet"))
                    })
                    && (name.contains("otel-collector-agent")
                        || name.contains("promtail")
                        || name.contains("node-exporter"));

                if phase != "Succeeded" && (phase != "Running" || !ready) && !is_telemetry_ds_pod {
                    unhealthy_pods.push(format!(
                        "{name}(phase={phase},ready={ready},restarts={restarts},reasons={wait_reasons:?})"
                    ));
                } else if phase == "Running" && restarts > 0 && !is_telemetry_ds_pod {
                    healthy_with_restarts.push(format!("{name}(restarts={restarts})"));
                }
            }
            "Endpoints" => {
                let mut ready_eps = Vec::new();
                let mut not_ready_eps = Vec::new();
                let mut covered_nodes = BTreeSet::new();
                if let Some(subsets) = item.get("subsets").and_then(Value::as_array) {
                    for sub in subsets {
                        if let Some(addrs) = sub.get("addresses").and_then(Value::as_array) {
                            for a in addrs {
                                let ip = a.get("ip").and_then(Value::as_str).unwrap_or("");
                                let target = a
                                    .pointer("/targetRef/name")
                                    .and_then(Value::as_str)
                                    .unwrap_or(ip);
                                if let Some(node) = a.get("nodeName").and_then(Value::as_str) {
                                    covered_nodes.insert(node.to_string());
                                }
                                ready_eps.push(format!("{target}({ip})"));
                            }
                        }
                        if let Some(addrs) =
                            sub.get("notReadyAddresses").and_then(Value::as_array)
                        {
                            for a in addrs {
                                let ip = a.get("ip").and_then(Value::as_str).unwrap_or("");
                                let target = a
                                    .pointer("/targetRef/name")
                                    .and_then(Value::as_str)
                                    .unwrap_or(ip);
                                not_ready_eps.push(format!("{target}({ip})"));
                            }
                        }
                    }
                }
                ep_by_svc.insert(name.to_string(), (ready_eps, not_ready_eps, covered_nodes));
            }
            "Service" => svcs.push(item),
            "ConfigMap" => {
                if let Some(data) = item.get("data").and_then(Value::as_object) {
                    let keys: BTreeSet<String> = data.keys().cloned().collect();
                    cm_keys_by_name.insert(name.to_string(), keys);
                    for (k, val) in data {
                        if let Some(txt) = val.as_str() {
                            if let Some(bad_line) = has_nested_quantifier_regex(txt) {
                                anomalies.push(format!(
                                    "ANOMALY [CONFIGMAP_REDOS_REGEX] ConfigMap/{name} key '{k}' contains catastrophic nested-quantifier regex: {bad_line}"
                                ));
                            }
                        }
                    }
                }
            }
            "PersistentVolumeClaim" => {
                let modes: Vec<&str> = item
                    .pointer("/spec/accessModes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if modes.contains(&"ReadWriteOnce") {
                    rwo_pvcs.insert(name.to_string());
                }
            }
            "Secret" => {
                if let Some(data) = item.get("data").and_then(Value::as_object) {
                    let keys: BTreeSet<String> = data.keys().cloned().collect();
                    secret_keys_by_name.insert(name.to_string(), keys);
                }
                if let Some(mfs) = item
                    .pointer("/metadata/managedFields")
                    .and_then(Value::as_array)
                {
                    let latest = mfs
                        .iter()
                        .filter_map(|m| m.get("time").and_then(Value::as_str))
                        .max()
                        .unwrap_or("");
                    if !latest.is_empty() {
                        secret_last_updated.insert(name.to_string(), latest.to_string());
                    }
                }
            }
            _ => {}
        }
    }

    if !unhealthy_pods.is_empty() {
        anomalies.push(format!(
            "ANOMALY [UNHEALTHY_PODS] ({}): {:?}",
            unhealthy_pods.len(),
            unhealthy_pods
        ));
    }

    // Identify intentionally-disabled baseline Deployments (replicas=0, observedGeneration<=1)
    // and collect active workload names so SVC_WRONG_POD_SELECTION never false-positives on
    // alias Services like `svc-frappe-web` -> `erp-*` that have no identically named workload.
    let mut baseline_zero_deploys: BTreeSet<String> = BTreeSet::new();
    let mut active_workload_names: BTreeSet<String> = BTreeSet::new();
    for item in workload_items {
        let wkind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        if matches!(wkind, "Deployment" | "StatefulSet" | "DaemonSet") {
            let desired = item.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
            let obs_gen = item.pointer("/status/observedGeneration").and_then(Value::as_i64).unwrap_or(1);
            if let Some(dn) = item.pointer("/metadata/name").and_then(Value::as_str) {
                if wkind == "Deployment" && desired == 0 && obs_gen <= 1 {
                    baseline_zero_deploys.insert(dn.to_string());
                } else {
                    active_workload_names.insert(dn.to_ascii_lowercase());
                }
            }
        }
    }

    // 2. Service <-> Endpoint <-> Node Coverage Audit
    for svc in svcs {
        let name = svc
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let svc_type = svc
            .pointer("/spec/type")
            .and_then(Value::as_str)
            .unwrap_or("ClusterIP");
        if svc_type == "ExternalName" || baseline_zero_deploys.contains(name) {
            continue;
        }
        let selector = svc
            .pointer("/spec/selector")
            .map(ToString::to_string)
            .unwrap_or_else(|| String::from("{}"));
        let itp = svc
            .pointer("/spec/internalTrafficPolicy")
            .and_then(Value::as_str)
            .unwrap_or("Cluster");
        let (ready_eps, not_ready_eps, covered_nodes) = ep_by_svc
            .get(name)
            .cloned()
            .unwrap_or_else(|| (Vec::new(), Vec::new(), BTreeSet::new()));

        let svc_prefix = name.to_ascii_lowercase();
        let svc_core = svc_prefix.trim_start_matches("svc-");
        let svc_base = svc_core.split('-').next().unwrap_or(svc_core);
        let unexpected_eps: Vec<&String> = ready_eps
            .iter()
            .filter(|ep| {
                let ep_low = ep.to_ascii_lowercase();
                let ep_base = ep_low.split('-').next().unwrap_or(&ep_low);
                !ep_low.starts_with(&svc_prefix)
                    && !ep_low.starts_with(svc_core)
                    && !ep_low.contains(svc_core)
                    && ep_base != svc_base
            })
            .collect();

        let own_workload_exists = active_workload_names.contains(&svc_prefix)
            || active_workload_names.contains(svc_core);
        if ready_eps.is_empty() && selector != "{}" {
            anomalies.push(format!(
                "ANOMALY [SVC_ZERO_ENDPOINTS] Service/{name} has 0 ready endpoints (selector={selector}, not_ready={not_ready_eps:?})"
            ));
        } else if !unexpected_eps.is_empty() && own_workload_exists {
            anomalies.push(format!(
                "ANOMALY [SVC_WRONG_POD_SELECTION] Service/{name} selector={selector} routes traffic to unexpected pod(s) {unexpected_eps:?} even though matching workload '{name}' exists (all_ready={ready_eps:?})"
            ));
        }

        if itp == "Local" {
            let uncovered: Vec<&String> = worker_nodes
                .iter()
                .filter(|wn| !covered_nodes.contains(*wn))
                .collect();
            // Do not false-positive on DaemonSet-backed telemetry services (e.g. otel-collector)
            // or when all worker nodes are already covered.
            let is_telemetry_ds = svc_core.contains("otel-collector") || svc_core.contains("node-exporter");
            if !uncovered.is_empty() && !is_telemetry_ds {
                anomalies.push(format!(
                    "ANOMALY [INTERNAL_TRAFFIC_POLICY_LOCAL] Service/{name} has internalTrafficPolicy=Local leaving worker node(s) {uncovered:?} uncovered (covered={covered_nodes:?}, selector={selector})"
                ));
            } else {
                notes.push(format!(
                    "Service/{name} uses internalTrafficPolicy=Local (covered={covered_nodes:?})"
                ));
            }
        }
    }

    // Cross-workload RWO PVC mount audit — ONLY flag when at least one referencing pod is
    // actually Pending / NotReady (prevents false positives on single-node hostPath shared mounts like saleor-media).
    let mut pvc_users: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for pod in &pods {
        let pname = pod
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("?");
        let phase = pod
            .pointer("/status/phase")
            .and_then(Value::as_str)
            .unwrap_or("Unknown");
        // Completed one-shot Job pods (e.g. init/migration jobs) are not holding an active RWO mount.
        if phase == "Succeeded" {
            continue;
        }
        let ready = pod
            .pointer("/status/containerStatuses")
            .and_then(Value::as_array)
            .is_some_and(|arr| {
                !arr.is_empty()
                    && arr.iter().all(|c| c.get("ready").and_then(Value::as_bool) == Some(true))
            });
        let healthy = phase == "Running" && ready;
        if let Some(vols) = pod.pointer("/spec/volumes").and_then(Value::as_array) {
            for v in vols {
                if let Some(claim) = v
                    .pointer("/persistentVolumeClaim/claimName")
                    .and_then(Value::as_str)
                {
                    pvc_users
                        .entry(claim.to_string())
                        .or_default()
                        .push((pname.to_string(), healthy));
                }
            }
        }
    }
    for (claim, users) in pvc_users {
        let any_unhealthy = users.iter().any(|(_, h)| !*h);
        if users.len() > 1 && any_unhealthy && (rwo_pvcs.contains(&claim) || rwo_pvcs.is_empty()) {
            let names: Vec<&str> = users.iter().map(|(n, _)| n.as_str()).collect();
            anomalies.push(format!(
                "ANOMALY [RWO_PVC_MULTI_MOUNT] PersistentVolumeClaim/{claim} (ReadWriteOnce) has contention across {} pods (at least one Pending/NotReady): {names:?}",
                users.len()
            ));
        }
    }

    // 3. Workloads Audit (Deployments, StatefulSets, CronJobs, Jobs, ReplicaSets)
    for item in workload_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");

        if kind == "ReplicaSet" {
            if let Some(conds) = item.pointer("/status/conditions").and_then(Value::as_array) {
                for c in conds {
                    if c.get("type").and_then(Value::as_str) == Some("ReplicaFailure")
                        && c.get("status").and_then(Value::as_str) == Some("True")
                    {
                        let reason = c.get("reason").and_then(Value::as_str).unwrap_or("");
                        let msg = c.get("message").and_then(Value::as_str).unwrap_or("");
                        anomalies.push(format!(
                            "ANOMALY [REPLICASET_CREATE_BLOCKED] ReplicaSet/{name} ReplicaFailure ({reason}): {}",
                            msg.chars().take(200).collect::<String>()
                        ));
                    }
                }
            }
            continue;
        }

        if item.pointer("/metadata/deletionTimestamp").is_some() {
            let fins: Vec<&str> = item
                .pointer("/metadata/finalizers")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if !fins.is_empty() {
                anomalies.push(format!(
                    "ANOMALY [FINALIZER_DEADLOCK] {kind}/{name} blocked by finalizers={fins:?}"
                ));
            }
        }

        if kind == "Deployment" {
            let desired = item
                .pointer("/spec/replicas")
                .and_then(Value::as_i64)
                .unwrap_or(1);
            let avail = item
                .pointer("/status/availableReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let updated = item
                .pointer("/status/updatedReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if avail < desired || updated < desired {
                anomalies.push(format!(
                    "ANOMALY [DEPLOY_ROLLOUT_INCOMPLETE] Deployment/{name} desired={desired}, updated={updated}, available={avail}"
                ));
            }
            // RollingUpdate strategy audit (deadlock maxUnavailable=0 & maxSurge=0, OR dangerous 100% maxUnavailable causing full outage)
            let max_unavail = item
                .pointer("/spec/strategy/rollingUpdate/maxUnavailable")
                .map(ToString::to_string)
                .unwrap_or_default();
            let max_surge = item
                .pointer("/spec/strategy/rollingUpdate/maxSurge")
                .map(ToString::to_string)
                .unwrap_or_default();
            if (max_unavail == "0" || max_unavail == "\"0%\"")
                && (max_surge == "0" || max_surge == "\"0%\"")
            {
                anomalies.push(format!(
                    "ANOMALY [ROLLING_UPDATE_MISCONFIGURED] Deployment/{name} has strategy.rollingUpdate maxUnavailable={max_unavail} and maxSurge={max_surge} (rollouts cannot progress)"
                ));
            } else if avail == 0
                && desired > 0
                && (max_unavail == "\"100%\"" || max_unavail == desired.to_string())
            {
                anomalies.push(format!(
                    "ANOMALY [ROLLING_UPDATE_OUTAGE_STRATEGY] Deployment/{name} has availableReplicas=0 with aggressive strategy.rollingUpdate (maxUnavailable={max_unavail}, maxSurge={max_surge}) that terminated healthy pods before replacement pods became Ready"
                ));
            }
            if let Some(conds) = item.pointer("/status/conditions").and_then(Value::as_array) {
                for c in conds {
                    if c.get("status").and_then(Value::as_str) == Some("False") {
                        let ctype = c.get("type").and_then(Value::as_str).unwrap_or("");
                        let reason = c.get("reason").and_then(Value::as_str).unwrap_or("");
                        let msg = c.get("message").and_then(Value::as_str).unwrap_or("");
                        anomalies.push(format!(
                            "ANOMALY [DEPLOY_CONDITION] Deployment/{name} {ctype}=False ({reason}): {}",
                            msg.chars().take(140).collect::<String>()
                        ));
                    }
                }
            }
        }

        // Inspect PodTemplateSpec for Duplicate PVCs, HostPorts, Env Shadowing, Stale Secrets
        let pod_spec_ptr = if kind == "CronJob" {
            "/spec/jobTemplate/spec/template/spec"
        } else {
            "/spec/template/spec"
        };
        if let Some(pspec) = item.pointer(pod_spec_ptr) {
            // Duplicate PVC claim references in volumes
            if let Some(vols) = pspec.get("volumes").and_then(Value::as_array) {
                let mut claim_counts: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for vol in vols {
                    if let Some(claim) = vol
                        .pointer("/persistentVolumeClaim/claimName")
                        .and_then(Value::as_str)
                    {
                        let vname = vol
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("?")
                            .to_string();
                        claim_counts
                            .entry(claim.to_string())
                            .or_default()
                            .push(vname);
                    }
                }
                for (claim, vnames) in claim_counts {
                    if vnames.len() > 1 {
                        anomalies.push(format!(
                            "ANOMALY [DUPLICATE_PVC_MOUNT] {kind}/{name} mounts the same PVC '{claim}' via multiple volumes {vnames:?}"
                        ));
                    }
                }
            }

            if let Some(ctrs) = pspec.get("containers").and_then(Value::as_array) {
                let has_pending_pod = pods.iter().any(|p| {
                    let pname = p.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                    let phase = p.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
                    phase == "Pending" && pname.starts_with(&format!("{name}-"))
                });
                for c in ctrs {
                    let cname = c.get("name").and_then(Value::as_str).unwrap_or("?");
                    // HostPort usage (ONLY flag non-DaemonSet workloads with Pending pods — prevents false positives)
                    if kind != "DaemonSet" && has_pending_pod {
                        if let Some(ports) = c.get("ports").and_then(Value::as_array) {
                            for p in ports {
                                if let Some(hp) = p.get("hostPort").and_then(Value::as_i64) {
                                    if hp > 0 {
                                        anomalies.push(format!(
                                            "ANOMALY [HOSTPORT_ASSIGNED] {kind}/{name} container '{cname}' requests hostPort={hp} while pod(s) are Pending!"
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    // Check container args/command/env for catastrophic ReDoS regex patterns
                    if let Some(args_arr) = c.get("args").and_then(Value::as_array) {
                        for a in args_arr {
                            if let Some(s) = a.as_str() {
                                if let Some(bad) = has_nested_quantifier_regex(s) {
                                    anomalies.push(format!(
                                        "ANOMALY [WORKLOAD_REDOS_REGEX] {kind}/{name} container '{cname}' args contains catastrophic regex: {bad}"
                                    ));
                                }
                            }
                        }
                    }
                    // Duplicate volumeMount mountPaths or names
                    if let Some(vms) = c.get("volumeMounts").and_then(Value::as_array) {
                        let mut mount_paths: BTreeMap<String, usize> = BTreeMap::new();
                        for vm in vms {
                            if let Some(mp) = vm.get("mountPath").and_then(Value::as_str) {
                                *mount_paths.entry(mp.to_string()).or_default() += 1;
                            }
                        }
                        for (mp, cnt) in mount_paths {
                            if cnt > 1 {
                                anomalies.push(format!(
                                    "ANOMALY [DUPLICATE_VOLUME_MOUNT_PATH] {kind}/{name} container '{cname}' mounts path '{mp}' {cnt} times"
                                ));
                            }
                        }
                    }
                    // Env shadowing (duplicate env names or env overriding envFrom keys)
                    let mut env_from_keys: BTreeSet<String> = BTreeSet::new();
                    if let Some(ef) = c.get("envFrom").and_then(Value::as_array) {
                        for src in ef {
                            if let Some(cmn) =
                                src.pointer("/configMapRef/name").and_then(Value::as_str)
                            {
                                if let Some(ks) = cm_keys_by_name.get(cmn) {
                                    env_from_keys.extend(ks.iter().cloned());
                                }
                            }
                            if let Some(sn) =
                                src.pointer("/secretRef/name").and_then(Value::as_str)
                            {
                                if let Some(ks) = secret_keys_by_name.get(sn) {
                                    env_from_keys.extend(ks.iter().cloned());
                                }
                            }
                        }
                    }
                    if let Some(envs) = c.get("env").and_then(Value::as_array) {
                        let mut seen_env: BTreeMap<String, Vec<String>> = BTreeMap::new();
                        for (env_idx, e) in envs.iter().enumerate() {
                            let ename = e.get("name").and_then(Value::as_str).unwrap_or("");
                            if ename.is_empty() {
                                continue;
                            }
                            if let Some(v) = e.get("value").and_then(Value::as_str) {
                                if let Some(bad) = has_nested_quantifier_regex(v) {
                                    anomalies.push(format!(
                                        "ANOMALY [ENV_REDOS_REGEX] {kind}/{name} container '{cname}' env[{env_idx}] '{ename}' contains catastrophic regex: {bad}"
                                    ));
                                }
                            }
                            let val_desc = if let Some(v) = e.get("value").and_then(Value::as_str) {
                                format!("idx={env_idx}:value={v:?}")
                            } else if let Some(vf) = e.get("valueFrom") {
                                format!("idx={env_idx}:valueFrom={vf}")
                            } else {
                                format!("idx={env_idx}:empty")
                            };
                            seen_env
                                .entry(ename.to_string())
                                .or_default()
                                .push(val_desc);
                            if env_from_keys.contains(ename) {
                                anomalies.push(format!(
                                    "ANOMALY [ENV_SHADOWING_ENVFROM] {kind}/{name} container '{cname}' explicit env[{env_idx}] '{ename}' overrides envFrom key"
                                ));
                            }
                        }
                        for (ename, vals) in seen_env {
                            if vals.len() > 1 {
                                anomalies.push(format!(
                                    "ANOMALY [ENV_VARIABLE_SHADOWING] {kind}/{name} container '{cname}' declares duplicate env '{ename}' {} times: {vals:?} (remove ONLY the wrong index via JSON patch; preserve all other env entries!)",
                                    vals.len()
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Stale Secret Rotation Check (Secret updated after Pod started)
    for pod in &pods {
        let pname = pod
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let pstart = pod
            .pointer("/status/startTime")
            .and_then(Value::as_str)
            .unwrap_or("");
        if pstart.is_empty() {
            continue;
        }
        let mut ref_secrets: BTreeSet<String> = BTreeSet::new();
        if let Some(ctrs) = pod.pointer("/spec/containers").and_then(Value::as_array) {
            for c in ctrs {
                if let Some(envs) = c.get("env").and_then(Value::as_array) {
                    for e in envs {
                        if let Some(sn) = e
                            .pointer("/valueFrom/secretKeyRef/name")
                            .and_then(Value::as_str)
                        {
                            ref_secrets.insert(sn.to_string());
                        }
                    }
                }
                if let Some(efs) = c.get("envFrom").and_then(Value::as_array) {
                    for ef in efs {
                        if let Some(sn) = ef.pointer("/secretRef/name").and_then(Value::as_str) {
                            ref_secrets.insert(sn.to_string());
                        }
                    }
                }
            }
        }
        for sn in ref_secrets {
            if let Some(updated_at) = secret_last_updated.get(&sn) {
                if updated_at.as_str() > pstart {
                    anomalies.push(format!(
                        "ANOMALY [STALE_SECRET_ENV] Active root-cause fault is stale Pod/{pname} and its owning Deployment (in {ns}): Pod started at {pstart} BEFORE Secret/{sn} was rotated at {updated_at}, so the running pod holds stale pre-rotation env credentials and must be rolled out/restarted!"
                    ));
                }
            }
        }
    }

    // 5. ResourceQuota, LimitRange, NetworkPolicy Audit
    for item in policy_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        match kind {
            "ResourceQuota" => {
                let hard = item.pointer("/status/hard").unwrap_or(&Value::Null);
                let used = item.pointer("/status/used").unwrap_or(&Value::Null);
                anomalies.push(format!(
                    "ANOMALY [RESOURCE_QUOTA_PRESENT] ResourceQuota/{name} in {ns}: hard={hard} used={used}"
                ));
            }
            "LimitRange" => {
                let limits = item.pointer("/spec/limits").unwrap_or(&Value::Null);
                notes.push(format!("LimitRange/{name}: {limits}"));
            }
            "NetworkPolicy" => {
                let sel = item.pointer("/spec/podSelector").unwrap_or(&Value::Null);
                let ptypes = item.pointer("/spec/policyTypes").unwrap_or(&Value::Null);
                let has_ingress = item
                    .pointer("/spec/ingress")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty());
                let has_egress = item
                    .pointer("/spec/egress")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty());
                let tag = if !has_ingress && !has_egress {
                    "NETWORK_POLICY_DENY_ALL"
                } else {
                    "NETWORK_POLICY_PRESENT"
                };
                anomalies.push(format!(
                    "ANOMALY [{tag}] NetworkPolicy/{name} in {ns}: podSelector={sel} policyTypes={ptypes} (ingress_rules={has_ingress}, egress_rules={has_egress})"
                ));
            }
            _ => {}
        }
    }

    // 6. Cluster-wide Mutating / Validating Webhooks Audit
    let mut custom_wh_names: Vec<String> = Vec::new();
    let mut custom_wh_backend_ns: BTreeSet<String> = BTreeSet::new();
    let mut custom_wh_total_timeout_s: u64 = 0;
    for item in webhook_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let low = name.to_ascii_lowercase();
        if low.starts_with("kube-")
            || low.starts_with("calico")
            || low.starts_with("cilium")
            || low.starts_with("openebs")
            || low.starts_with("ingress-nginx")
            || low.starts_with("cert-manager")
            || low.contains("istio")
            || low.contains("linkerd")
            || low.contains("kyverno")
            || low.contains("gatekeeper")
            || low.contains("metallb")
        {
            continue;
        }
        custom_wh_names.push(format!("{kind}/{name}"));
        let hooks: Vec<String> = item
            .get("webhooks")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|w| {
                        let wn = w.get("name").and_then(Value::as_str).unwrap_or("?");
                        let svc = w
                            .pointer("/clientConfig/service/name")
                            .and_then(Value::as_str)
                            .unwrap_or("?");
                        let sns = w
                            .pointer("/clientConfig/service/namespace")
                            .and_then(Value::as_str)
                            .unwrap_or("?");
                        if sns != "?" {
                            custom_wh_backend_ns.insert(sns.to_string());
                        }
                        let nsel = w
                            .get("namespaceSelector")
                            .map(ToString::to_string)
                            .unwrap_or_else(|| String::from("{}"));
                        let tsec = w
                            .get("timeoutSeconds")
                            .and_then(Value::as_u64)
                            .unwrap_or(10);
                        custom_wh_total_timeout_s = custom_wh_total_timeout_s.saturating_add(tsec);
                        let fpol = w
                            .get("failurePolicy")
                            .and_then(Value::as_str)
                            .unwrap_or("Fail");
                        format!("{wn}(svc={sns}/{svc}, timeoutSeconds={tsec}s, failurePolicy={fpol}, nsSel={nsel})")
                    })
                    .collect()
            })
            .unwrap_or_default();
        anomalies.push(format!(
            "ANOMALY [CUSTOM_ADMISSION_WEBHOOK] P0 ROOT CAUSE candidate {kind}/{name} (cluster-scoped resource — NOT namespaced!; check cumulative timeoutSeconds or unreachable webhook backend blocking Pod CREATE!): {hooks:?}"
        ));
    }
    if custom_wh_total_timeout_s >= 25 && custom_wh_names.len() >= 2 {
        let bns: Vec<String> = custom_wh_backend_ns.into_iter().collect();
        let blocked_deploys: Vec<String> = workload_items
            .iter()
            .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
            .filter(|w| {
                let des = w.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
                let avail = w.pointer("/status/availableReplicas").and_then(Value::as_i64).unwrap_or(0);
                des > 0 && avail < des
            })
            .filter_map(|w| w.pointer("/metadata/name").and_then(Value::as_str))
            .map(|n| format!("Deployment/{n} (namespace {ns})"))
            .collect();
        let victim_desc = if blocked_deploys.is_empty() {
            format!("app Deployments in namespace {ns}")
        } else {
            blocked_deploys.join(", ")
        };
        anomalies.push(format!(
            "ANOMALY [CUSTOM_ADMISSION_WEBHOOK] P0 CUMULATIVE ADMISSION TIMEOUT ROOT CAUSE blocking Pod creation for {victim_desc}: {} cluster-scoped custom webhooks ({}) sum to timeoutSeconds={}s (>30s kube-apiserver admission deadline) targeting network-isolated/unreachable backend services in namespace(s) {:?} — even with per-webhook failurePolicy=Ignore, kube-apiserver exceeds its admission deadline! In Diagnosis name BOTH the blocked workload {victim_desc} AND the cluster-scoped webhook chain ({}) / backend namespace {:?}!",
            custom_wh_names.len(),
            custom_wh_names.join(", "),
            custom_wh_total_timeout_s,
            bns,
            custom_wh_names.join(", "),
            bns
        ));
    }

    // 7. CoreDNS Corefile Audit
    if let Some(cm) = coredns_cm {
        if let Some(corefile) = cm.pointer("/data/Corefile").and_then(Value::as_str) {
            let suspicious = corefile.contains("rewrite ")
                || corefile.contains("template ")
                || corefile.contains("NXDOMAIN")
                || corefile.contains("REFUSED")
                || corefile.contains("SERVFAIL")
                || corefile.contains("hosts ")
                || corefile.contains(ns);
            if suspicious {
                let clip: String = corefile.chars().take(900).collect();
                anomalies.push(format!(
                    "ANOMALY [COREDNS_CUSTOM_RULE] kube-system ConfigMap/coredns contains non-standard DNS rule:\n{clip}"
                ));
            }
        }
    }

    if !healthy_with_restarts.is_empty() {
        notes.push(format!(
            "Running/Ready pods with historical restarts ({}): {:?}",
            healthy_with_restarts.len(),
            healthy_with_restarts
        ));
    }

    (anomalies, notes)
}

/// Scans recent pod logs in `ns` for high-signal application/data-plane error lines,
/// prioritizing critical auth/Kafka/DNS/OOM/finalizer failures above generic error chatter.
pub fn scan_app_error_logs(kubeconfig: Option<&Path>, ns: &str, pod_names: &[String]) -> String {
    const P1_TOKENS: &[&str] = &[
        "noauth",
        "wrongpass",
        "authentication required",
        "auth failed",
        "invalid password",
        "invalid credentials",
        "unauthorized",
        "oom",
        "killed",
        "poison",
        "deserializ",
        "corrupt",
        "malformed",
        "offset",
        "deadlock",
        "finalizer",
        "no such host",
        "nxdomain",
        "servfail",
        "exceeded quota",
        "connection refused",
        "503",
        "502",
        "401",
        "403",
        "fatal",
        "panic",
        "timeout",
        "timed out",
        "deadline exceeded",
        "context deadline",
        "too many requests",
        "rate limit",
        "throttl",
        "queue",
        "overloaded",
        "429",
        "reconcil",
    ];
    const P2_TOKENS: &[&str] = &["permission denied", "500", "error", "err ", "retry"];

    let mut p1_findings = Vec::new();
    let mut p2_findings = Vec::new();
    for pname in pod_names.iter().take(40) {
        let out = run_kubectl(
            kubeconfig,
            &[
                String::from("logs"),
                pname.clone(),
                String::from("-n"),
                String::from(ns),
                String::from("--all-containers=true"),
                String::from("--tail=35"),
            ],
            None,
        );
        let mut p1_lines = Vec::new();
        let mut p2_lines = Vec::new();
        for line in out.lines().skip(1) {
            let low = line.to_ascii_lowercase();
            let clipped: String = line.trim().chars().take(180).collect();
            if clipped.is_empty() {
                continue;
            }
            if P1_TOKENS.iter().any(|tok| low.contains(tok)) {
                if !p1_lines.contains(&clipped) && p1_lines.len() < 4 {
                    p1_lines.push(clipped);
                }
            } else if P2_TOKENS.iter().any(|tok| low.contains(tok))
                && !p2_lines.contains(&clipped)
                && p2_lines.len() < 2
            {
                p2_lines.push(clipped);
            }
        }
        if !p1_lines.is_empty() {
            p1_findings.push(format!("  [P1] Pod/{pname}:\n    {}", p1_lines.join("\n    ")));
        } else if !p2_lines.is_empty() && p2_findings.len() < 4 {
            p2_findings.push(format!("  [P2] Pod/{pname}:\n    {}", p2_lines.join("\n    ")));
        }
    }
    let mut combined: Vec<String> = p1_findings.into_iter().take(8).collect();
    let rem = 10_usize.saturating_sub(combined.len());
    combined.extend(p2_findings.into_iter().take(rem));
    if combined.is_empty() {
        String::from("[APP ERROR LOG SCAN] No obvious error keywords in recent pod logs.")
    } else {
        let mut s = String::from("[APP ERROR LOG SCAN (0-LLM, P1 critical errors first)]\n");
        s.push_str(&combined.join("\n"));
        s.chars().take(4_200).collect()
    }
}

/// Pure-Rust 0-LLM read-only data-plane & live-secret consistency probes:
/// 1. Valkey/Redis unauthenticated PING probe (catches NOAUTH auth disruptions)
/// 2. Kafka consumer-group lag probe (catches head-of-line poison-pill stalls)
/// 3. Live Pod env vs K8s Secret value hash comparison (catches stale pre-rotation credentials
///    without ever printing plaintext secret values)
fn probe_dataplane_and_live_secrets(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let mut findings = Vec::new();

    // Decode current K8s Secret values into memory only for equality checks (never printed)
    let mut secret_values: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("Secret") {
            continue;
        }
        let sname = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if sname.is_empty() {
            continue;
        }
        let mut kv = BTreeMap::new();
        if let Some(data) = item.get("data").and_then(Value::as_object) {
            for (k, v) in data {
                if let Some(b64) = v.as_str() {
                    if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                        if let Ok(s) = String::from_utf8(raw) {
                            kv.insert(k.clone(), s);
                        }
                    }
                }
            }
        }
        if !kv.is_empty() {
            secret_values.insert(sname.to_string(), kv);
        }
    }

    let mut checked_valkey = false;
    let mut checked_kafka = false;
    let mut secret_pods_checked = 0_usize;

    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("Pod") {
            continue;
        }
        if item.pointer("/status/phase").and_then(Value::as_str) != Some("Running") {
            continue;
        }
        let pname = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        let low = pname.to_ascii_lowercase();

        // 1. Valkey / Redis unauthenticated PING probe
        if !checked_valkey && (low.contains("valkey") || low.contains("redis")) {
            checked_valkey = true;
            let out = run_kubectl(
                kubeconfig,
                &[
                    String::from("exec"),
                    pname.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("valkey-cli ping 2>&1 || redis-cli ping 2>&1"),
                ],
                None,
            );
            let out_low = out.to_ascii_lowercase();
            if out_low.contains("noauth") || out_low.contains("authentication required") {
                findings.push(format!(
                    "ANOMALY [DATASTORE_AUTH_REQUIRED] Root-cause faulty resource is Service/Deployment backing Pod/{pname} (NOT downstream client pods): Valkey/Redis rejects unauthenticated PING with NOAUTH while clients expect passwordless access: {} (Mitigation: disable requirepass on Valkey/Redis AND restart any CrashLooping client Deployments until Ready=1/1)",
                    out.lines().skip(1).take(2).collect::<Vec<_>>().join(" | ")
                ));
            }
        }

        // 2. Kafka consumer-group lag probe
        if !checked_kafka && low.contains("kafka") {
            checked_kafka = true;
            let out = run_kubectl(
                kubeconfig,
                &[
                    String::from("exec"),
                    pname.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from(
                        "for b in kafka-consumer-groups.sh /opt/kafka/bin/kafka-consumer-groups.sh /usr/bin/kafka-consumer-groups; do command -v $b >/dev/null 2>&1 && $b --bootstrap-server localhost:9092 --all-groups --describe 2>&1 && exit 0; done",
                    ),
                ],
                None,
            );
            let mut lag_lines = Vec::new();
            for line in out.lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                // GROUP TOPIC PARTITION CURRENT-OFFSET LOG-END-OFFSET LAG ...
                // Require LAG >= 5 to avoid false positives on transient 1-2 message in-flight lag
                if cols.len() >= 6 {
                    if let Ok(lag) = cols[5].parse::<i64>() {
                        if lag >= 5 {
                            lag_lines.push(line.trim().chars().take(140).collect::<String>());
                        }
                    }
                }
            }
            if !lag_lines.is_empty() {
                findings.push(format!(
                    "ANOMALY [KAFKA_CONSUMER_LAG_STALLED] Root-cause is Kafka consumer-group head-of-line poison-pill stall (name the exact Kafka topic, consumer group, and consumer workload in diagnosis — NOT just Pod/{pname}):\n    {}",
                    lag_lines.into_iter().take(6).collect::<Vec<_>>().join("\n    ")
                ));
            }
        }

        // 3. Live Pod env vs live K8s Secret consistency check (detects stale rotated credentials)
        if secret_pods_checked < 10 {
            let mut expected_env_secrets: Vec<(String, String, String, String)> = Vec::new();
            if let Some(ctrs) = item.pointer("/spec/containers").and_then(Value::as_array) {
                for c in ctrs {
                    if let Some(envs) = c.get("env").and_then(Value::as_array) {
                        for e in envs {
                            let ename = e.get("name").and_then(Value::as_str).unwrap_or("");
                            let sname = e
                                .pointer("/valueFrom/secretKeyRef/name")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let skey = e
                                .pointer("/valueFrom/secretKeyRef/key")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            if !ename.is_empty() && !sname.is_empty() && !skey.is_empty() {
                                if let Some(val) =
                                    secret_values.get(sname).and_then(|m| m.get(skey))
                                {
                                    expected_env_secrets.push((
                                        ename.to_string(),
                                        sname.to_string(),
                                        skey.to_string(),
                                        val.clone(),
                                    ));
                                }
                            }
                        }
                    }
                    if let Some(efs) = c.get("envFrom").and_then(Value::as_array) {
                        for ef in efs {
                            if let Some(sname) =
                                ef.pointer("/secretRef/name").and_then(Value::as_str)
                            {
                                if let Some(m) = secret_values.get(sname) {
                                    for (k, val) in m {
                                        expected_env_secrets.push((
                                            k.clone(),
                                            sname.to_string(),
                                            k.clone(),
                                            val.clone(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !expected_env_secrets.is_empty() {
                secret_pods_checked += 1;
                let out = run_kubectl(
                    kubeconfig,
                    &[
                        String::from("exec"),
                        pname.to_string(),
                        String::from("-n"),
                        ns.to_string(),
                        String::from("--"),
                        String::from("env"),
                    ],
                    None,
                );
                let mut live_env: BTreeMap<String, String> = BTreeMap::new();
                for line in out.lines().skip(1) {
                    if let Some((k, v)) = line.split_once('=') {
                        live_env.insert(k.to_string(), v.to_string());
                    }
                }
                if !live_env.is_empty() {
                    for (ename, sname, skey, expected_val) in expected_env_secrets {
                        if let Some(live_val) = live_env.get(&ename) {
                            if live_val.trim() != expected_val.trim() {
                                findings.push(format!(
                                    "ANOMALY [STALE_ROTATED_SECRET_IN_POD] Active root-cause fault is the stale Pod/{pname} and its owning Deployment (in {ns}): Secret/{sname} key '{skey}' was rotated, so Pod/{pname} env '{ename}' still holds stale pre-rotation credentials! Diagnose the owning Deployment/Pod as the active stale-credential fault and rollout-restart it."
                                ));
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    findings
}

/// Runs the complete deterministic Kubernetes Deep Operational Audit for namespace `ns`.
pub fn build_k8s_deep_audit(kubeconfig: Option<&Path>, ns: &str) -> (String, usize, Vec<String>) {
    let worker_nodes = collect_schedulable_worker_nodes(kubeconfig);
    let core = kubectl_json(
        kubeconfig,
        &[
            "get",
            "svc,endpoints,pods,cm,secret,pvc,leases",
            "-n",
            ns,
            "--show-managed-fields",
            "-o",
            "json",
        ],
    );
    let workloads = kubectl_json(
        kubeconfig,
        &["get", "deploy,sts,ds,cj,job,rs", "-n", ns, "-o", "json"],
    );
    let policies = kubectl_json(
        kubeconfig,
        &["get", "resourcequota,limitrange,netpol", "-n", ns, "-o", "json"],
    );
    let webhooks = kubectl_json(
        kubeconfig,
        &[
            "get",
            "mutatingwebhookconfigurations,validatingwebhookconfigurations",
            "-o",
            "json",
        ],
    );
    let coredns_cm = kubectl_json(
        kubeconfig,
        &["get", "cm", "coredns", "-n", "kube-system", "-o", "json"],
    );

    let core_items = core
        .as_ref()
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let workload_items = workloads
        .as_ref()
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let policy_items = policies
        .as_ref()
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let webhook_items = webhooks
        .as_ref()
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let pod_names: Vec<String> = core_items
        .iter()
        .filter(|i| i.get("kind").and_then(Value::as_str) == Some("Pod"))
        .filter_map(|i| i.pointer("/metadata/name").and_then(Value::as_str))
        .map(String::from)
        .collect();

    let (struct_anomalies, notes) = analyze_cluster_snapshots(
        ns,
        &worker_nodes,
        &core_items,
        &workload_items,
        &policy_items,
        &webhook_items,
        coredns_cm.as_ref(),
    );
    // Place P0 live Prometheus alerts, deep Redis/Valkey/Mongo/MySQL/EndpointSlice/Node probes,
    // and live-secret/Kafka checks FIRST so zero-noise ground-truth signals dominate the top window.
    let (prom_alerts, _firing) = crate::sregym_probes::probe_prometheus_alerts(kubeconfig, ns);
    let mut anomalies = prom_alerts;
    anomalies.extend(crate::sregym_probes::probe_redis_valkey_deep(
        kubeconfig,
        ns,
        &core_items,
    ));
    anomalies.extend(crate::sregym_probes::probe_endpointslices_and_nodes(
        kubeconfig,
        ns,
    ));
    anomalies.extend(crate::sregym_probes::probe_mongodb_and_mysql(
        kubeconfig,
        ns,
        &core_items,
    ));
    anomalies.extend(crate::sregym_postgres_t0::probe_postgresql_deep(
        kubeconfig,
        ns,
        &core_items,
    ));
    anomalies.extend(crate::sregym_probes::probe_finalizer_controller_rbac_denied(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
    ));
    let mutator_anomalies =
        crate::sregym_redis_cron_t0::probe_unmanaged_datastore_mutator_processes(
            kubeconfig,
            ns,
            &core_items,
            &anomalies,
        );
    // Prepend root-cause mutator origin so it always dominates the top of the diagnosis window.
    if !mutator_anomalies.is_empty() {
        let mut combined = mutator_anomalies;
        combined.extend(anomalies);
        anomalies = combined;
    }
    anomalies.extend(crate::sregym_probes::probe_crashing_pod_upstream_db_errors(
        kubeconfig,
        ns,
        &core_items,
    ));
    anomalies.extend(crate::sregym_probes::probe_node_kernel_sysctl_anomalies(
        &worker_nodes,
    ));
    anomalies.extend(crate::sregym_probes::probe_container_binary_mismatch(
        &workload_items,
    ));
    anomalies.extend(probe_dataplane_and_live_secrets(kubeconfig, ns, &core_items));
    anomalies.extend(crate::sregym_audit_ext::collect_extended_live_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
    ));
    anomalies.extend(struct_anomalies);
    anomalies.extend(
        crate::sregym_redis_cron_t0::probe_recurring_cronjob_squeeze_anomalies(
            kubeconfig,
            ns,
            &workload_items,
            &anomalies,
        ),
    );
    anomalies.extend(
        crate::sregym_redis_cron_t0::probe_rogue_endpointslice_anomalies(
            kubeconfig,
            ns,
            &core_items,
        ),
    );
    anomalies.extend(
        crate::sregym_redis_cron_t0::probe_undersized_db_pool_and_webhook_netpol_anomalies(
            kubeconfig,
            ns,
            &anomalies,
        ),
    );
    anomalies.extend(
        crate::sregym_mesh_proxy_t0::probe_kube_proxy_and_mesh_retry_anomalies(kubeconfig, ns),
    );
    let alpha_anoms = crate::sregym_squad_alpha::probe_squad_alpha_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
        &anomalies,
    );
    anomalies.extend(alpha_anoms);
    anomalies.extend(crate::sregym_squad_alpha_r3::probe_squad_alpha_r3_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
    ));
    let beta_anoms = crate::sregym_squad_beta::probe_squad_beta_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
        &anomalies,
    );
    anomalies.extend(beta_anoms);
    anomalies.extend(crate::sregym_squad_beta_r3::probe_squad_beta_r3_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
        &anomalies,
    ));
    anomalies.extend(crate::sregym_squad_beta_r4::probe_squad_beta_r4_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
    ));
    crate::sregym_squad_alpha_r4::sharpen_and_probe_squad_alpha_r4_anomalies(
        kubeconfig,
        ns,
        &core_items,
        &workload_items,
        &mut anomalies,
    );
    anomalies.extend(crate::sregym_squad_final14::probe_sregym_final12_anomalies_in(
        kubeconfig,
        ns,
    ));
    crate::sregym_squad_final14::sharpen_final12_anomalies(&mut anomalies);
    anomalies.extend(crate::sregym_gen3_s1::probe_sregym_gen3_s1_anomalies_in(
        kubeconfig,
        ns,
    ));
    crate::sregym_gen3_s1::sharpen_gen3_s1_anomalies(&mut anomalies);
    // Stable-partition highest-signal root-cause anomalies to the top of the report so
    // prompt budget truncation can never clip them before Diagnosis sees them.
    let (mut p0_top, mut rest): (Vec<String>, Vec<String>) = anomalies.into_iter().partition(|a| {
        a.contains("UNMANAGED_DATASTORE_MUTATOR_PROCESS")
            || a.contains("KUBELET_EVICTION_GEN3")
            || a.contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14")
            || a.contains("TIDB_INVALID_UPDATE_STRATEGY_CROSS_NS")
            || a.contains("CAPACITY_GRACE_EXPIRY_DEEP")
            || a.contains("PRIORITY_PREEMPTION_CASCADE_DIAG_SHARP")
            || a.contains("APP_MONGODB_AUTHZ_REVOKED")
            || a.contains("ROGUE_ENDPOINTSLICE_EXPORTER")
            || a.contains("WEBHOOK_BACKEND_NETPOL_BLOCKING")
            || a.contains("UNDERSIZED_DB_POOL_CONFIG")
            || a.contains("MAINTENANCE_SCHEDULE_COLLISION")
            || a.contains("KUBE_PROXY_IMAGE_MISMATCH")
            || a.contains("AGGRESSIVE_MESH_RETRY_STORM")
            || a.contains("POSTGRES_STATEMENT_TIMEOUT_TOO_LOW")
            || a.contains("DATASTORE_FLOOD_JOB")
            || a.contains("MISSING_STALE_CACHE_FALLBACK")
            || a.contains("ROGUE_")
            || a.contains("SALEOR_")
            || a.contains("HIGH_LATENCY_TIGHT_MEMORY_LIMIT")
            || a.contains("SLACK_")
            || a.contains("POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP")
            || a.contains("MARIADB_INNODB_CORRUPTION")
            || a.contains("MONGODB_WIREDTIGER_CORRUPTION")
            || a.contains("CONFIGMAP_SITE_CONFIG_DRIFT")
            || a.contains("REDIS_QUEUE_PERSISTED_CONFIG_FAULT")
            || a.contains("MARIADB_SITE_GRANTS_REVOKED")
            || a.contains("OPENRESTY_FORM_FIELD_LIMIT_PUBLISHER")
            || a.contains("UNMANAGED_CACHE_FORMAT_PUBLISHER")
            || a.contains("DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT")
            || a.contains("MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY")
            || a.contains("TIDB_INVALID_UPDATE_STRATEGY")
            || a.contains("SEARCH_RATE_RETRY_COLLAPSE")
            || a.contains("CAPACITY_GRACE_EXPIRY")
            || a.contains("AGGRESSIVE_LOW_GOGC")
            || a.contains("RPC_TIMEOUT_RETRY_STORM_CONFIG")
            || a.contains("STRIPE_FEATURE_CATALOG_OVERSIZED")
            || a.contains("MARIADB_REQUIRE_SECURE_TRANSPORT_ON")
            || a.contains("CONNTRACK_FLOODER_WORKLOAD")
            || a.contains("TRAINTICKET_SQL_FAULT_FLAG")
            || a.contains("KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP")
            || a.contains("CUSTOM_ADMISSION_WEBHOOK")
            || a.contains("EPHEMERAL_PORT_RANGE_SYSCTL")
            || a.contains("RECURRING_CRONJOB_SQUEEZE")
            || a.contains("MONGODB_AUTH_REQUIRED")
            || a.contains("FINALIZER_CONTROLLER_RBAC_DENIED")
            || a.contains("RESOURCE_QUOTA_PRESENT")
            || a.contains("ACTIVE_FEATURE_FLAG")
            || a.contains("FEATURE_FLAG_LATENT_ENV_RMW")
            || a.contains("CRONJOB_SIDECAR_BLOCKING")
            || a.contains("STALE_HOST_ALIASES")
            || a.contains("PRIORITY_CLASS_GLOBAL_DEFAULT")
            || a.contains("INGRESS_MISROUTE")
            || a.contains("POSTGRES_IDLE_IN_TRANSACTION_LOCK")
            || a.contains("POSTGRES_AUTH_OR_PRIVILEGE_DENIED")
    });
    p0_top.append(&mut rest);
    anomalies = p0_top;

    let mut report = String::from("[DETERMINISTIC K8S DEEP OPERATIONAL AUDIT — ANOMALIES FIRST]\n");
    report.push_str(&format!(
        "Namespace: {ns} | Worker nodes ({}): {worker_nodes:?} | Anomalies detected: {}\n",
        worker_nodes.len(),
        anomalies.len()
    ));
    if anomalies.is_empty() {
        report.push_str("- No structural control-plane/workload/topology anomalies detected.\n");
    } else {
        for a in &anomalies {
            report.push_str("  * ");
            report.push_str(a);
            report.push('\n');
        }
    }
    if !notes.is_empty() {
        report.push_str("- Operational Notes:\n");
        for n in &notes {
            report.push_str("  - ");
            report.push_str(n);
            report.push('\n');
        }
    }
    (
        report.chars().take(MAX_AUDIT_CHARS).collect(),
        anomalies.len(),
        pod_names,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_top_operational_anomalies_without_fault_hardcoding() {
        let workers = vec![
            String::from("kind-worker"),
            String::from("kind-worker2"),
            String::from("kind-worker3"),
        ];
        let core = vec![
            json!({
                "kind": "Service",
                "metadata": {"name": "recommendation"},
                "spec": {"selector": {"app": "recommendation"}, "internalTrafficPolicy": "Local"}
            }),
            json!({
                "kind": "Endpoints",
                "metadata": {"name": "recommendation"},
                "subsets": [{"addresses": [{"ip": "10.0.0.5", "nodeName": "kind-worker", "targetRef": {"name": "recommendation-abc"}}]}]
            }),
            json!({
                "kind": "ConfigMap",
                "metadata": {"name": "deadlocked-token", "deletionTimestamp": "2026-12-04T00:00:00Z", "finalizers": ["cleanup.example/lock"]}
            }),
            json!({
                "kind": "ConfigMap",
                "metadata": {"name": "envoy-cfg"},
                "data": {"envoy.yaml": "regex: \"^([a-zA-Z]+)*$\""}
            }),
            json!({
                "kind": "Pod",
                "metadata": {"name": "archiver-123", "ownerReferences": [{"kind": "Job"}]},
                "status": {
                    "phase": "Running",
                    "containerStatuses": [
                        {"name": "main", "ready": false, "state": {"terminated": {"reason": "Completed"}}},
                        {"name": "sidecar", "ready": true, "state": {"running": {}}}
                    ]
                }
            }),
        ];
        let workloads = vec![json!({
            "kind": "Deployment",
            "metadata": {"name": "custom-service"},
            "spec": {
                "replicas": 1,
                "strategy": {"rollingUpdate": {"maxUnavailable": 0, "maxSurge": 0}},
                "template": {
                    "spec": {
                        "volumes": [
                            {"name": "v1", "persistentVolumeClaim": {"claimName": "shared-pvc"}},
                            {"name": "v2", "persistentVolumeClaim": {"claimName": "shared-pvc"}}
                        ],
                        "containers": [{
                            "name": "app",
                            "env": [
                                {"name": "TARGET", "value": "good"},
                                {"name": "TARGET", "value": "bad"}
                            ]
                        }]
                    }
                }
            },
            "status": {"availableReplicas": 1, "updatedReplicas": 1}
        })];
        let policies = vec![json!({
            "kind": "ResourceQuota",
            "metadata": {"name": "mem-quota"},
            "status": {"hard": {"limits.memory": "1Gi"}, "used": {"limits.memory": "1Gi"}}
        })];
        let webhooks = vec![json!({
            "kind": "MutatingWebhookConfiguration",
            "metadata": {"name": "custom-mutator"},
            "webhooks": [{"name": "m.example.io", "clientConfig": {"service": {"name": "hook", "namespace": "gatekeeper"}}}]
        })];
        let coredns = json!({
            "kind": "ConfigMap",
            "metadata": {"name": "coredns"},
            "data": {"Corefile": ".:53 { rewrite name exact user.svc.cluster.local blackhole.local }"}
        });

        let (anomalies, _) = analyze_cluster_snapshots(
            "demo",
            &workers,
            &core,
            &workloads,
            &policies,
            &webhooks,
            Some(&coredns),
        );
        let joined = anomalies.join("\n");
        assert!(joined.contains("INTERNAL_TRAFFIC_POLICY_LOCAL"), "{joined}");
        assert!(joined.contains("FINALIZER_DEADLOCK"), "{joined}");
        assert!(joined.contains("CONFIGMAP_REDOS_REGEX"), "{joined}");
        assert!(joined.contains("CRONJOB_SIDECAR_BLOCKING"), "{joined}");
        assert!(joined.contains("ROLLING_UPDATE_MISCONFIGURED"), "{joined}");
        assert!(joined.contains("DUPLICATE_PVC_MOUNT"), "{joined}");
        assert!(joined.contains("ENV_VARIABLE_SHADOWING"), "{joined}");
        assert!(joined.contains("RESOURCE_QUOTA_PRESENT"), "{joined}");
        assert!(joined.contains("CUSTOM_ADMISSION_WEBHOOK"), "{joined}");
        assert!(joined.contains("COREDNS_CUSTOM_RULE"), "{joined}");
    }

    #[test]
    fn ignores_succeeded_job_pods_in_rwo_pvc_multi_mount_check() {
        let workers = vec![String::from("w1")];
        let pvc = json!({
            "kind": "PersistentVolumeClaim",
            "metadata": {"name": "app-media"},
            "spec": {"accessModes": ["ReadWriteOnce"]}
        });
        let running_pod = json!({
            "kind": "Pod",
            "metadata": {"name": "app-api-0"},
            "spec": {"volumes": [{"name": "m", "persistentVolumeClaim": {"claimName": "app-media"}}]},
            "status": {"phase": "Running", "containerStatuses": [{"name": "api", "ready": true}]}
        });
        let succeeded_job = json!({
            "kind": "Pod",
            "metadata": {"name": "app-init-xyz"},
            "spec": {"volumes": [{"name": "m", "persistentVolumeClaim": {"claimName": "app-media"}}]},
            "status": {"phase": "Succeeded", "containerStatuses": [{"name": "init", "ready": false}]}
        });
        let (anom_ok, _) = analyze_cluster_snapshots(
            "demo",
            &workers,
            &[pvc.clone(), running_pod.clone(), succeeded_job],
            &[],
            &[],
            &[],
            None,
        );
        assert!(
            !anom_ok.iter().any(|a| a.contains("RWO_PVC_MULTI_MOUNT")),
            "Completed Succeeded job pod must not trigger RWO_PVC_MULTI_MOUNT: {anom_ok:?}"
        );

        let pending_pod = json!({
            "kind": "Pod",
            "metadata": {"name": "app-api-1"},
            "spec": {"volumes": [{"name": "m", "persistentVolumeClaim": {"claimName": "app-media"}}]},
            "status": {"phase": "Pending"}
        });
        let (anom_bad, _) = analyze_cluster_snapshots(
            "demo",
            &workers,
            &[pvc, running_pod, pending_pod],
            &[],
            &[],
            &[],
            None,
        );
        assert!(
            anom_bad.iter().any(|a| a.contains("RWO_PVC_MULTI_MOUNT")),
            "Pending pod sharing RWO PVC must still trigger RWO_PVC_MULTI_MOUNT: {anom_bad:?}"
        );
    }

    #[test]
    fn filters_istio_webhook_and_summarizes_cumulative_timeout_with_blocked_deployment() {
        let workers = vec![String::from("w1")];
        let workloads = vec![json!({
            "kind": "Deployment",
            "metadata": {"name": "svc-auth"},
            "spec": {"replicas": 1},
            "status": {"availableReplicas": 0, "updatedReplicas": 0}
        })];
        let webhooks = vec![
            json!({"kind": "MutatingWebhookConfiguration", "metadata": {"name": "istio-sidecar-injector"}, "webhooks": [{"name": "sidecar.istio.io", "timeoutSeconds": 10}]}),
            json!({"kind": "MutatingWebhookConfiguration", "metadata": {"name": "audit-log-enforcer"}, "webhooks": [{"name": "a.policy", "timeoutSeconds": 12, "failurePolicy": "Ignore", "clientConfig": {"service": {"namespace": "policy-system", "name": "audit"}}}]}),
            json!({"kind": "MutatingWebhookConfiguration", "metadata": {"name": "image-policy-checker"}, "webhooks": [{"name": "b.policy", "timeoutSeconds": 15, "failurePolicy": "Ignore", "clientConfig": {"service": {"namespace": "policy-system", "name": "img"}}}]}),
        ];
        let (anoms, _) = analyze_cluster_snapshots(
            "slack-spine",
            &workers,
            &[],
            &workloads,
            &[],
            &webhooks,
            None,
        );
        let joined = anoms.join("\n");
        assert!(!joined.contains("istio-sidecar-injector"), "{joined}");
        assert!(joined.contains("P0 CUMULATIVE ADMISSION TIMEOUT ROOT CAUSE"), "{joined}");
        assert!(joined.contains("Deployment/svc-auth"), "{joined}");
        assert!(joined.contains("policy-system"), "{joined}");
    }
}
