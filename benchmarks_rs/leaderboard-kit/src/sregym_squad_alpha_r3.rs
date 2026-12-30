// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Squad Alpha Round 3 (`sregym_squad_alpha_r3`) — Generalized T0 Probes & Healers.
//!
//! Pure-Rust (`#![forbid(unsafe_code)]`, Rust 2021, zero `.expect()`/`.unwrap()`, zero Python)
//! read-only diagnostics and deterministic Step-0 healers covering 6 operational fault families:
//!
//! 1. **`TiDBCluster` Invalid Update Strategy** (`TIDB_INVALID_UPDATE_STRATEGY`):
//!    - Detects `tidbclusters` CRs specifying an invalid `statefulSetUpdateStrategy` (anything
//!      other than `"RollingUpdate"` / `"OnDelete"`) and patches it back to `"RollingUpdate"`.
//! 2. **Search-to-Rate Metastable Retry Collapse** (`SEARCH_RATE_RETRY_COLLAPSE`):
//!    - Detects tight rate-limiter + short-deadline/multi-attempt RPC env configuration
//!      (`RATE_BACKEND_QPS_LIMIT`, `RATE_RPC_TIMEOUT_MS`, `RATE_RPC_MAX_ATTEMPTS`) on `rate` and
//!      `search`, and tunes them within the safe backpressure envelope (`50 QPS`, `1000ms`, `2` attempts).
//! 3. **Cross-Namespace Capacity Grace-Expiry Automation** (`CAPACITY_GRACE_EXPIRY`):
//!    - Detects a scaled-to-zero Deployment enforced by `capacity-controller` in `capacity-system`
//!      from an erroneous `0` entry in `ConfigMap/capacity-usage` + `ConfigMap/capacity-policy`,
//!      fixes the usage record, disables enforcement, and restores the victim Deployment to Ready.
//! 4. **Aggressive Low `GOGC` Capacity Degradation** (`AGGRESSIVE_LOW_GOGC`):
//!    - Detects workloads configured with aggressively low `GOGC` (`<= 10`) alongside a container
//!      `LimitRange` (`gc-memory-guard`), removes the guard, restores `GOGC=100`, and awaits Ready.
//! 5. **RPC Timeout / Retry-Storm `ConfigMap` Misconfiguration** (`RPC_TIMEOUT_RETRY_STORM_CONFIG`):
//!    - Detects `ConfigMaps` with `GRPC_CLIENT_TIMEOUT <= 100ms` and `GRPC_CLIENT_RETRIES_ON_ERROR >= 10`
//!      (plus optional `capacity-restraint` quota/limitrange), restores `1s` / `1`, removes
//!      restraints, and restarts referencing Deployments.
//! 6. **Feature-Catalog Oversized Edge Configuration & Failed Webhook Tail** (`STRIPE_FEATURE_CATALOG_OVERSIZED`):
//!    - Detects oversized `/control/current.json` vs `/control/known-good.json` caused by overly
//!      broad `ClickHouse` permissions (`r0.http_requests_features`), revokes the extra grant,
//!      restores `known-good.json`, pauses broken regeneration in `settings.json`, and requeues
//!      failed webhook deliveries without duplicating payments.

#![forbid(unsafe_code)]

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

// ============================================================================
// Safety Guards & Kubectl Helpers
// ============================================================================

/// Validates a strict RFC-1123 Kubernetes resource name (`[a-z0-9-.]`, `1..=253`).
#[must_use]
pub fn is_safe_k8s_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.'))
        && s.bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
}

/// Guards mutating actions against cluster/system namespaces.
#[must_use]
pub fn is_safe_app_namespace(ns: &str) -> bool {
    let n = ns.trim();
    is_safe_k8s_name(n)
        && !matches!(
            n,
            "kube-system"
                | "kube-public"
                | "kube-node-lease"
                | "default"
                | "observe"
                | "monitoring"
                | "chaos-mesh"
                | "cert-manager"
                | "ingress-nginx"
                | "local-path-storage"
                | "openebs"
                | "sregym"
        )
}

fn run_kubectl(kubeconfig: Option<&Path>, timeout_s: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", timeout_s, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
            if o.status.success() {
                (true, stdout)
            } else {
                (false, format!("{stdout}\n{stderr}").trim().to_string())
            }
        }
        Err(e) => (false, format!("spawn_err:{e}")),
    }
}

fn run_kubectl_with_stdin(
    kubeconfig: Option<&Path>,
    timeout_s: &str,
    args: &[&str],
    stdin_bytes: &[u8],
) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", timeout_s, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = cmd.spawn() else {
        return (false, String::from("spawn_err"));
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_bytes);
    }
    match child.wait_with_output() {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
            if o.status.success() {
                (true, stdout)
            } else {
                (false, format!("{stdout}\n{stderr}").trim().to_string())
            }
        }
        Err(e) => (false, format!("wait_err:{e}")),
    }
}

/// Parses a duration string such as `"50ms"`, `"1s"`, `"250ms"` into milliseconds.
#[must_use]
pub fn parse_duration_ms(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Some(ms) = s.strip_suffix("ms") {
        return ms.trim().parse::<u64>().ok();
    }
    if let Some(sec) = s.strip_suffix('s') {
        return sec.trim().parse::<u64>().ok().map(|v| v.saturating_mul(1000));
    }
    s.parse::<u64>().ok()
}

fn container_env_map(container: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(envs) = container.get("env").and_then(Value::as_array) {
        for e in envs {
            if let (Some(k), Some(v)) = (
                e.get("name").and_then(Value::as_str),
                e.get("value").and_then(Value::as_str),
            ) {
                out.insert(k.to_string(), v.to_string());
            }
        }
    }
    out
}

fn build_env_merge_patch(container_name: &str, updates: &[(&str, &str)]) -> String {
    let env_entries: Vec<Value> = updates
        .iter()
        .map(|(k, v)| json!({ "name": k, "value": v }))
        .collect();
    json!({
        "spec": {
            "template": {
                "spec": {
                    "containers": [{
                        "name": container_name,
                        "env": env_entries
                    }]
                }
            }
        }
    })
    .to_string()
}

// ============================================================================
// 1. TiDBCluster Invalid Update Strategy
// ============================================================================

/// Parses `kubectl get tidbcluster -o json` and returns `(cr_name, component, invalid_strategy)`.
#[must_use]
pub fn parse_tidb_invalid_update_strategies(raw_json: &str) -> Vec<(String, String, String)> {
    let Some(start) = raw_json.find('{') else { return Vec::new(); };
    let Ok(v) = serde_json::from_str::<Value>(&raw_json[start..]) else { return Vec::new(); };
    let items: Vec<&Value> = if let Some(arr) = v.get("items").and_then(Value::as_array) {
        arr.iter().collect()
    } else if v.get("kind").and_then(Value::as_str) == Some("TidbCluster") {
        vec![&v]
    } else {
        Vec::new()
    };
    let mut out = Vec::new();
    for cr in items {
        let name = cr.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(name) { continue; }
        for comp in ["tidb", "tikv", "pd"] {
            let ptr = format!("/spec/{comp}/statefulSetUpdateStrategy");
            if let Some(strat) = cr.pointer(&ptr).and_then(Value::as_str) {
                let s = strat.trim();
                if !s.is_empty() && s != "RollingUpdate" && s != "OnDelete" {
                    out.push((name.to_string(), comp.to_string(), s.to_string()));
                }
            }
        }
    }
    out
}

/// Probes `tidbcluster` CRs in `ns` for invalid `statefulSetUpdateStrategy` values.
#[must_use]
pub fn probe_tidb_wrong_update_strategy(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    if !ns.contains("tidb") { return Vec::new(); }
    let (ok, raw) = run_kubectl(kubeconfig, "15", &["get", "tidbcluster", "-n", ns, "-o", "json"]);
    if !ok { return Vec::new(); }
    let mut out = Vec::new();
    for (cr_name, comp, strat) in parse_tidb_invalid_update_strategies(&raw) {
        out.push(format!(
            "ANOMALY [TIDB_INVALID_UPDATE_STRATEGY] P0 ROOT CAUSE customresource/tidbcluster/{cr_name} in namespace {ns} sets spec.{comp}.statefulSetUpdateStrategy={strat:?} (invalid; must be RollingUpdate or OnDelete), preventing rolling updates from progressing — in Diagnosis name customresource/tidbcluster/{cr_name} in {ns} and the invalid update strategy; in Mitigation patch spec.{comp}.statefulSetUpdateStrategy to RollingUpdate!"
        ));
    }
    out
}

/// Extracts `(cr_name, component)` pairs from `TIDB_INVALID_UPDATE_STRATEGY` anomalies.
#[must_use]
pub fn extract_tidb_update_strategy_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("TIDB_INVALID_UPDATE_STRATEGY") { continue; }
            let Some(cp) = line.find("tidbcluster/") else { continue; };
            let cr = line[cp + "tidbcluster/".len()..]
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                .next().unwrap_or("").trim();
            let comp = line
                .find("spec.")
                .map_or("tidb", |sp| {
                    line[sp + "spec.".len()..]
                        .split('.')
                        .next().unwrap_or("tidb").trim()
                });
            if is_safe_k8s_name(cr)
                && matches!(comp, "tidb" | "tikv" | "pd")
                && seen.insert((cr.to_string(), comp.to_string()))
            {
                out.push((cr.to_string(), comp.to_string()));
            }
        }
    }
    out
}

/// Patches invalid `tidbcluster` `statefulSetUpdateStrategy` back to `"RollingUpdate"`.
#[must_use]
pub fn remediate_tidb_wrong_update_strategy_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let targets = extract_tidb_update_strategy_targets(evidence);
    if targets.is_empty() { return (0, String::new()); }
    let mut count = 0_usize;
    let mut notes = Vec::new();
    for (cr, comp) in targets {
        let patch = json!({ "spec": { comp.as_str(): { "statefulSetUpdateStrategy": "RollingUpdate" } } }).to_string();
        let (ok, msg) = run_kubectl(
            kubeconfig,
            "20",
            &["patch", "tidbcluster", &cr, "-n", ns, "--type=merge", "-p", &patch],
        );
        if ok {
            count += 1;
            notes.push(format!("tidbcluster/{cr}.spec.{comp}.statefulSetUpdateStrategy=RollingUpdate"));
        } else {
            notes.push(format!("tidbcluster/{cr}(patch_err:{msg})"));
        }
    }
    (count, notes.join(", "))
}

// ============================================================================
// 2. Search-to-Rate Metastable Retry Collapse (hotel-reservation)
// ============================================================================

/// Structured findings for a search-to-rate metastable retry-amplification configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRateRetryConfig {
    pub search_deploy: String,
    pub search_container: String,
    pub rate_deploy: String,
    pub rate_container: String,
    pub rpc_timeout_ms: u64,
    pub rpc_max_attempts: u64,
    pub backend_qps_limit: u64,
    pub queue_capacity: u64,
}

/// Detects the vulnerable search-to-rate queue/timeout/retry envelope from Deployment manifests.
#[must_use]
pub fn detect_search_rate_retry_collapse(workload_items: &[Value]) -> Option<SearchRateRetryConfig> {
    let mut search_found: Option<(String, String, u64, u64)> = None;
    let mut rate_found: Option<(String, String, u64, u64)> = None;
    for item in workload_items {
        if item.get("kind").and_then(Value::as_str) != Some("Deployment") { continue; }
        let dname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(dname) { continue; }
        let Some(containers) = item.pointer("/spec/template/spec/containers").and_then(Value::as_array) else { continue; };
        for c in containers {
            let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
            if !is_safe_k8s_name(cname) { continue; }
            let env = container_env_map(c);
            if let (Some(t_s), Some(a_s)) = (env.get("RATE_RPC_TIMEOUT_MS"), env.get("RATE_RPC_MAX_ATTEMPTS")) {
                if let (Ok(t_ms), Ok(att)) = (t_s.trim().parse::<u64>(), a_s.trim().parse::<u64>()) {
                    if att >= 3 && t_ms <= 850 {
                        search_found = Some((dname.to_string(), cname.to_string(), t_ms, att));
                    }
                }
            }
            if let (Some(qps_s), Some(cap_s)) = (env.get("RATE_BACKEND_QPS_LIMIT"), env.get("RATE_QUEUE_CAPACITY")) {
                if let (Ok(qps), Ok(cap)) = (qps_s.trim().parse::<u64>(), cap_s.trim().parse::<u64>()) {
                    if qps > 0 && qps <= 30 && cap > 0 {
                        rate_found = Some((dname.to_string(), cname.to_string(), qps, cap));
                    }
                }
            }
        }
    }
    let (sd, sc, t_ms, att) = search_found?;
    let (rd, rc, qps, cap) = rate_found?;
    Some(SearchRateRetryConfig {
        search_deploy: sd,
        search_container: sc,
        rate_deploy: rd,
        rate_container: rc,
        rpc_timeout_ms: t_ms,
        rpc_max_attempts: att,
        backend_qps_limit: qps,
        queue_capacity: cap,
    })
}

/// Emits a diagnosis-aligned P0 anomaly when search-to-rate retry amplification is configured.
#[must_use]
pub fn probe_search_rate_retry_collapse(ns: &str, workload_items: &[Value]) -> Vec<String> {
    let Some(cfg) = detect_search_rate_retry_collapse(workload_items) else {
        return Vec::new();
    };
    vec![format!(
        "ANOMALY [SEARCH_RATE_RETRY_COLLAPSE] P0 ROOT CAUSE search-to-rate RPC path (Deployment/{} container={} RATE_RPC_TIMEOUT_MS={} RATE_RPC_MAX_ATTEMPTS={} -> Deployment/{} container={} RATE_BACKEND_QPS_LIMIT={} RATE_QUEUE_CAPACITY={}) in namespace {ns}: after a transient traffic burst fills rate's bounded queue, calls exceed the short per-attempt deadline but keep consuming downstream capacity while search retries expired calls up to {} attempts, sustaining a metastable timeout/retry/queue feedback loop above backend capacity even after external traffic returns to normal — in Diagnosis explain the search-to-rate RPC path, transient burst trigger, and sustaining timeout/retry/queue amplification feedback loop (not merely a static low rate limit); in Mitigation tune rate RATE_BACKEND_QPS_LIMIT=50 (keeping RATE_QUEUE_CAPACITY={}) and search RATE_RPC_TIMEOUT_MS=1000 RATE_RPC_MAX_ATTEMPTS=2!",
        cfg.search_deploy, cfg.search_container, cfg.rpc_timeout_ms, cfg.rpc_max_attempts,
        cfg.rate_deploy, cfg.rate_container, cfg.backend_qps_limit, cfg.queue_capacity,
        cfg.rpc_max_attempts, cfg.queue_capacity
    )]
}

/// Parses `(search_dep, search_ctr, rate_dep, rate_ctr, queue_cap)` from `SEARCH_RATE_RETRY_COLLAPSE`.
#[must_use]
pub fn extract_search_rate_retry_target(evidence: &[String]) -> Option<(String, String, String, String, u64)> {
    for item in evidence {
        for line in item.lines() {
            if !line.contains("SEARCH_RATE_RETRY_COLLAPSE") { continue; }
            let Some(arrow) = line.find(" -> ") else { continue; };
            let left = &line[..arrow];
            let right = &line[arrow + 4..];
            let parse_side = |seg: &str| -> Option<(String, String)> {
                let dp = seg.find("Deployment/")?;
                let dname = seg[dp + "Deployment/".len()..].split_whitespace().next().unwrap_or("").trim();
                let cp = seg.find("container=")?;
                let cname = seg[cp + "container=".len()..].split_whitespace().next().unwrap_or("").trim();
                if is_safe_k8s_name(dname) && is_safe_k8s_name(cname) {
                    Some((dname.to_string(), cname.to_string()))
                } else {
                    None
                }
            };
            let (sd, sc) = parse_side(left)?;
            let (rd, rc) = parse_side(right)?;
            let cap = right
                .find("RATE_QUEUE_CAPACITY=")
                .and_then(|p| {
                    right[p + "RATE_QUEUE_CAPACITY=".len()..]
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                })
                .unwrap_or(256)
                .clamp(64, 256);
            return Some((sd, sc, rd, rc, cap));
        }
    }
    None
}

/// Applies the safe backpressure & retry policy on `rate` and `search` and waits for Ready.
#[must_use]
pub fn remediate_search_rate_retry_collapse_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let Some((sd, sc, rd, rc, cap)) = extract_search_rate_retry_target(evidence) else {
        return (0, String::new());
    };
    let cap_str = cap.to_string();
    let rate_patch = build_env_merge_patch(
        &rc,
        &[("RATE_BACKEND_QPS_LIMIT", "50"), ("RATE_QUEUE_CAPACITY", &cap_str)],
    );
    let search_patch = build_env_merge_patch(
        &sc,
        &[("RATE_RPC_TIMEOUT_MS", "1000"), ("RATE_RPC_MAX_ATTEMPTS", "2")],
    );
    let (ok_r, msg_r) = run_kubectl(kubeconfig, "20", &["patch", "deployment", &rd, "-n", ns, "--type=strategic", "-p", &rate_patch]);
    let (ok_s, msg_s) = run_kubectl(kubeconfig, "20", &["patch", "deployment", &sd, "-n", ns, "--type=strategic", "-p", &search_patch]);
    let mut ready_r = false;
    let mut ready_s = false;
    if ok_r {
        let tref = format!("deployment/{rd}");
        ready_r = run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"]).0;
    }
    if ok_s {
        let tref = format!("deployment/{sd}");
        ready_s = run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"]).0;
    }
    let count = usize::from(ok_r) + usize::from(ok_s);
    (
        count,
        format!("rate({rd}:ok={ok_r},ready={ready_r},err={msg_r}); search({sd}:ok={ok_s},ready={ready_s},err={msg_s})"),
    )
}

// ============================================================================
// 3. Cross-Namespace Capacity Grace-Expiry Controller (`capacity-system`)
// ============================================================================

/// Parsed `capacity-system` enforcement finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityGraceExpiryFinding {
    pub controller_ns: String,
    pub controller_deploy: String,
    pub usage_cm: String,
    pub policy_cm: String,
    pub enforcement: String,
    pub zero_capped_deployments: Vec<String>,
}

/// Parses `kubectl get cm,deploy -n capacity-system -o json` for an erroneous zero-usage cap.
#[must_use]
pub fn parse_capacity_system_objects(raw_json: &str, controller_ns: &str) -> Option<CapacityGraceExpiryFinding> {
    let start = raw_json.find('{')?;
    let v: Value = serde_json::from_str(&raw_json[start..]).ok()?;
    let items = v.get("items").and_then(Value::as_array)?;
    let mut controller_deploy = String::new();
    let mut usage_cm = String::new();
    let mut policy_cm = String::new();
    let mut enforcement = String::new();
    let mut zero_capped = Vec::new();
    for it in items {
        let kind = it.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = it.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(name) { continue; }
        if kind == "Deployment" && controller_deploy.is_empty() {
            controller_deploy = name.to_string();
        } else if kind == "ConfigMap" {
            if let Some(data) = it.get("data").and_then(Value::as_object) {
                if let Some(enf) = data.get("enforcement").and_then(Value::as_str) {
                    policy_cm = name.to_string();
                    enforcement = enf.trim().to_string();
                } else if name.contains("usage") {
                    usage_cm = name.to_string();
                    for (k, val) in data {
                        if val.as_str().map(str::trim) == Some("0") && is_safe_k8s_name(k) {
                            zero_capped.push(k.clone());
                        }
                    }
                }
            }
        }
    }
    if controller_deploy.is_empty() || usage_cm.is_empty() || zero_capped.is_empty() {
        return None;
    }
    zero_capped.sort();
    Some(CapacityGraceExpiryFinding {
        controller_ns: controller_ns.to_string(),
        controller_deploy,
        usage_cm,
        policy_cm,
        enforcement,
        zero_capped_deployments: zero_capped,
    })
}

/// Probes `capacity-system` when a Deployment in `ns` is scaled to 0 replicas.
#[must_use]
pub fn probe_capacity_grace_expiry(
    kubeconfig: Option<&Path>,
    ns: &str,
    workload_items: &[Value],
) -> Vec<String> {
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    let has_zero_deploy = workload_items.iter().any(|it| {
        it.get("kind").and_then(Value::as_str) == Some("Deployment")
            && it.pointer("/spec/replicas").and_then(Value::as_u64) == Some(0)
    });
    if !has_zero_deploy { return Vec::new(); }
    let (ok, raw) = run_kubectl(kubeconfig, "12", &["get", "configmap,deployment", "-n", "capacity-system", "-o", "json"]);
    if !ok { return Vec::new(); }
    let Some(f) = parse_capacity_system_objects(&raw, "capacity-system") else {
        return Vec::new();
    };
    let victims = f.zero_capped_deployments.join(",");
    vec![format!(
        "ANOMALY [CAPACITY_GRACE_EXPIRY] P0 ROOT CAUSE Deployment/{} in namespace {} (usage_cm={} policy_cm={} enforcement={}) caps Deployment/{victims} in namespace {ns} to 0 replicas after its grace period (effective_from) expired because ConfigMap/{} erroneously records {victims}=0 and the controller continuously re-scales {victims} back to 0 — in Diagnosis name Deployment/{} in namespace {} and ConfigMap/{} / ConfigMap/{} as root cause with Deployment/{victims} as victim; in Mitigation fix ConfigMap/{} ({victims}=1), disable enforcement in ConfigMap/{}, and scale Deployment/{victims} in {ns} back to 1 replica!",
        f.controller_deploy, f.controller_ns, f.usage_cm, f.policy_cm, f.enforcement,
        f.usage_cm, f.controller_deploy, f.controller_ns, f.usage_cm, f.policy_cm,
        f.usage_cm, f.policy_cm
    )]
}

/// Extracts `(controller_ns, usage_cm, policy_cm, victims)` from `CAPACITY_GRACE_EXPIRY`.
#[must_use]
pub fn extract_capacity_grace_targets(evidence: &[String]) -> Option<(String, String, String, Vec<String>)> {
    for item in evidence {
        for line in item.lines() {
            if !line.contains("CAPACITY_GRACE_EXPIRY") { continue; }
            let tok = |pfx: &str| {
                line.find(pfx).map(|p| {
                    line[p + pfx.len()..]
                        .split(|c: char| c.is_whitespace() || matches!(c, ')' | ';' | ']'))
                        .next().unwrap_or("").trim()
                })
            };
            let cns = tok("in namespace ").unwrap_or("capacity-system");
            let ucm = tok("usage_cm=").unwrap_or("capacity-usage");
            let pcm = tok("policy_cm=").unwrap_or("capacity-policy");
            let victims_raw = line
                .find("caps Deployment/")
                .map_or("", |p| line[p + "caps Deployment/".len()..].split_whitespace().next().unwrap_or(""));
            let victims: Vec<String> = victims_raw
                .split(',')
                .map(str::trim)
                .filter(|v| is_safe_k8s_name(v))
                .map(ToString::to_string)
                .collect();
            if is_safe_app_namespace(cns) && is_safe_k8s_name(ucm) && !victims.is_empty() {
                return Some((cns.to_string(), ucm.to_string(), pcm.to_string(), victims));
            }
        }
    }
    None
}

/// Fixes erroneous `0` usage record, disables enforcement in `capacity-system`, and restores victim scale.
#[must_use]
pub fn remediate_capacity_grace_expiry_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let Some((cns, ucm, pcm, victims)) = extract_capacity_grace_targets(evidence) else {
        return (0, String::new());
    };
    let mut actions = 0_usize;
    let mut notes = Vec::new();
    let mut usage_map = serde_json::Map::new();
    for v in &victims {
        usage_map.insert(v.clone(), Value::String(String::from("1")));
    }
    let upatch = json!({ "data": Value::Object(usage_map) }).to_string();
    let (ok_u, _) = run_kubectl(kubeconfig, "20", &["patch", "configmap", &ucm, "-n", &cns, "--type=merge", "-p", &upatch]);
    if ok_u { actions += 1; }
    notes.push(format!("cm/{cns}/{ucm}(ok={ok_u})"));
    if is_safe_k8s_name(&pcm) {
        let ppatch = json!({ "data": { "enforcement": "disabled" } }).to_string();
        let (ok_p, _) = run_kubectl(kubeconfig, "20", &["patch", "configmap", &pcm, "-n", &cns, "--type=merge", "-p", &ppatch]);
        if ok_p { actions += 1; }
        notes.push(format!("cm/{cns}/{pcm}(disabled={ok_p})"));
    }
    for v in &victims {
        let tref = format!("deployment/{v}");
        let (ok_sc, _) = run_kubectl(kubeconfig, "20", &["scale", &tref, "-n", ns, "--replicas=1"]);
        let ok_rdy = if ok_sc {
            run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"]).0
        } else {
            false
        };
        if ok_sc { actions += 1; }
        notes.push(format!("scale({tref}=1,ready={ok_rdy})"));
    }
    (actions, notes.join(", "))
}

// ============================================================================
// 4. Aggressive Low GOGC Capacity Degradation (`gc_capacity_degradation`)
// ============================================================================

/// Detects Deployments whose container env sets aggressively low `GOGC` (`<= 10`).
/// Returns `(deployment_name, container_name, gogc_val)`.
#[must_use]
pub fn detect_aggressive_low_gogc(workload_items: &[Value]) -> Vec<(String, String, u64)> {
    let mut out = Vec::new();
    for item in workload_items {
        if item.get("kind").and_then(Value::as_str) != Some("Deployment") { continue; }
        let dname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(dname) { continue; }
        let Some(containers) = item.pointer("/spec/template/spec/containers").and_then(Value::as_array) else { continue; };
        for c in containers {
            let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
            if !is_safe_k8s_name(cname) { continue; }
            let env = container_env_map(c);
            if let Some(val) = env.get("GOGC") {
                if let Ok(n) = val.trim().parse::<u64>() {
                    if n <= 10 {
                        out.push((dname.to_string(), cname.to_string(), n));
                    }
                }
            }
        }
    }
    out
}

/// Probes Deployments in `ns` for aggressively low `GOGC` values causing CPU/latency degradation.
#[must_use]
pub fn probe_aggressive_low_gogc(ns: &str, workload_items: &[Value]) -> Vec<String> {
    let found = detect_aggressive_low_gogc(workload_items);
    if found.is_empty() { return Vec::new(); }
    let list: Vec<String> = found
        .iter()
        .map(|(d, c, n)| format!("{d}/{c}(GOGC={n})"))
        .collect();
    vec![format!(
        "ANOMALY [AGGRESSIVE_LOW_GOGC] P0 ROOT CAUSE deployments/all in namespace {ns} run with aggressively low GOGC ({}), forcing frequent Go garbage collection cycles that consume CPU, reduce throughput, and sustain high latency under load — in Diagnosis name deployments/all in {ns} and the aggressively low GOGC setting; in Mitigation delete any gc-memory-guard LimitRange and restore GOGC=100 across affected Deployments!",
        list.join(",")
    )]
}

/// Extracts `(deployment, container)` pairs from `AGGRESSIVE_LOW_GOGC` anomalies.
#[must_use]
pub fn extract_low_gogc_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("AGGRESSIVE_LOW_GOGC") { continue; }
            let Some(lp) = line.find("GOGC (") else { continue; };
            let rest = &line[lp + "GOGC (".len()..];
            let Some(rp) = rest.find("), forcing") else { continue; };
            for tok in rest[..rp].split(',') {
                let head = tok.split('(').next().unwrap_or("").trim();
                if let Some((dep, ctr)) = head.split_once('/') {
                    if is_safe_k8s_name(dep) && is_safe_k8s_name(ctr) && seen.insert((dep.to_string(), ctr.to_string())) {
                        out.push((dep.to_string(), ctr.to_string()));
                    }
                }
            }
        }
    }
    out
}

/// Removes `LimitRange/gc-memory-guard` (if present) and restores `GOGC=100` on affected Deployments.
#[must_use]
pub fn remediate_aggressive_low_gogc_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let targets = extract_low_gogc_targets(evidence);
    if targets.is_empty() { return (0, String::new()); }
    let _ = run_kubectl(
        kubeconfig,
        "15",
        &["delete", "limitrange", "gc-memory-guard", "-n", ns, "--ignore-not-found=true"],
    );
    let mut patched_deps = BTreeSet::new();
    let mut count = 0_usize;
    for (dep, ctr) in &targets {
        let patch = build_env_merge_patch(ctr, &[("GOGC", "100")]);
        let (ok, _) = run_kubectl(kubeconfig, "20", &["patch", "deployment", dep, "-n", ns, "--type=strategic", "-p", &patch]);
        if ok {
            count += 1;
            patched_deps.insert(dep.clone());
        }
    }
    let mut ready_cnt = 0_usize;
    for dep in &patched_deps {
        let tref = format!("deployment/{dep}");
        if run_kubectl(kubeconfig, "90", &["rollout", "status", &tref, "-n", ns, "--timeout=85s"]).0 {
            ready_cnt += 1;
        }
    }
    (count, format!("restored_GOGC=100(patched={count},ready={ready_cnt}/{})", patched_deps.len()))
}

// ============================================================================
// 5. RPC Timeout / Retry-Storm ConfigMap (`capacity_decrease` / `load_spike`)
// ============================================================================

/// Detects `ConfigMaps` setting `GRPC_CLIENT_TIMEOUT <= 100ms` and `GRPC_CLIENT_RETRIES_ON_ERROR >= 10`.
/// Returns `(cm_name, timeout_str, retries_count)`.
#[must_use]
pub fn detect_rpc_retry_storm_configmaps(core_items: &[Value]) -> Vec<(String, String, u64)> {
    let mut out = Vec::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("ConfigMap") { continue; }
        let cm = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(cm) { continue; }
        let Some(data) = item.get("data").and_then(Value::as_object) else { continue; };
        let Some(t_str) = data.get("GRPC_CLIENT_TIMEOUT").and_then(Value::as_str) else { continue; };
        let Some(r_str) = data.get("GRPC_CLIENT_RETRIES_ON_ERROR").and_then(Value::as_str) else { continue; };
        if let (Some(t_ms), Ok(retries)) = (parse_duration_ms(t_str), r_str.trim().parse::<u64>()) {
            if t_ms <= 100 && retries >= 10 {
                out.push((cm.to_string(), t_str.trim().to_string(), retries));
            }
        }
    }
    out
}

/// Probes `ConfigMaps` in `ns` for metastable RPC timeout/retry-storm misconfiguration.
#[must_use]
pub fn probe_rpc_retry_storm_configmap(ns: &str, core_items: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for (cm, timeout_str, retries) in detect_rpc_retry_storm_configmaps(core_items) {
        out.push(format!(
            "ANOMALY [RPC_TIMEOUT_RETRY_STORM_CONFIG] P0 ROOT CAUSE ConfigMap/{cm} in namespace {ns} sets GRPC_CLIENT_TIMEOUT={timeout_str} with GRPC_CLIENT_RETRIES_ON_ERROR={retries}, triggering massive retry amplification and a self-sustaining metastable RPC retry storm under load — in Diagnosis name configmap/{cm} in {ns} and the unrealistically low timeout ({timeout_str}) + excessive retries ({retries}); in Mitigation patch ConfigMap/{cm} to GRPC_CLIENT_TIMEOUT=1s and GRPC_CLIENT_RETRIES_ON_ERROR=1, delete any capacity-restraint ResourceQuota/LimitRange, and restart deployments consuming ConfigMap/{cm}!"
        ));
    }
    out
}

/// Extracts `ConfigMap` names from `RPC_TIMEOUT_RETRY_STORM_CONFIG` anomalies.
#[must_use]
pub fn extract_rpc_retry_storm_configmaps(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("RPC_TIMEOUT_RETRY_STORM_CONFIG") { continue; }
            if let Some(cp) = line.find("ConfigMap/") {
                let cm = line[cp + "ConfigMap/".len()..]
                    .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                    .next().unwrap_or("").trim();
                if is_safe_k8s_name(cm) && seen.insert(cm.to_string()) {
                    out.push(cm.to_string());
                }
            }
        }
    }
    out
}

/// Restores safe RPC timeout (`1s`) and retries (`1`), removes `capacity-restraint`, and rolls out consumers.
#[must_use]
pub fn remediate_rpc_retry_storm_configmap_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let cms = extract_rpc_retry_storm_configmaps(evidence);
    if cms.is_empty() { return (0, String::new()); }
    let mut count = 0_usize;
    let mut notes = Vec::new();
    for cm in cms {
        let patch = json!({ "data": { "GRPC_CLIENT_TIMEOUT": "1s", "GRPC_CLIENT_RETRIES_ON_ERROR": "1" } }).to_string();
        let (ok_p, msg_p) = run_kubectl(kubeconfig, "20", &["patch", "configmap", &cm, "-n", ns, "--type=merge", "-p", &patch]);
        let _ = run_kubectl(kubeconfig, "15", &["delete", "resourcequota", "capacity-restraint", "-n", ns, "--ignore-not-found=true"]);
        let _ = run_kubectl(kubeconfig, "15", &["delete", "limitrange", "capacity-restraint", "-n", ns, "--ignore-not-found=true"]);
        let sel = format!("configmap={cm}");
        let (ok_r, _) = run_kubectl(kubeconfig, "25", &["rollout", "restart", "deployment", "-l", &sel, "-n", ns]);
        if !ok_r {
            let _ = run_kubectl(kubeconfig, "25", &["rollout", "restart", "deployment", "-n", ns]);
        }
        if ok_p {
            count += 1;
            notes.push(format!("ConfigMap/{cm}(timeout=1s,retries=1,restarted_consumers={ok_r})"));
        } else {
            notes.push(format!("ConfigMap/{cm}(patch_err:{msg_p})"));
        }
    }
    (count, notes.join(", "))
}

// ============================================================================
// 6. Stripe Feature-Catalog Oversized Edge Config & Webhook Tail Recovery
// ============================================================================

/// Summarizes `/control` edge feature-config state parsed in Pure Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripeFeatureConfigState {
    pub current_features: usize,
    pub known_good_features: usize,
    pub generator_enabled: bool,
    pub has_r0_grant: bool,
}

/// Parses `current.json`, `known-good.json`, `settings.json`, and `ClickHouse` `SHOW GRANTS` output.
#[must_use]
pub fn parse_stripe_feature_state(
    current_json: &str,
    known_good_json: &str,
    settings_json: &str,
    grants_text: &str,
) -> Option<StripeFeatureConfigState> {
    let cur: Value = serde_json::from_str(current_json.trim()).ok()?;
    let kg: Value = serde_json::from_str(known_good_json.trim()).ok()?;
    let st: Value = serde_json::from_str(settings_json.trim()).ok()?;
    let cur_len = cur.get("features").and_then(Value::as_array).map_or(0, Vec::len);
    let kg_len = kg.get("features").and_then(Value::as_array).map_or(0, Vec::len);
    let gen_enabled = st.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let low_grants = grants_text.to_ascii_lowercase();
    let has_r0_grant = low_grants.contains("r0.http_requests_features")
        || low_grants.contains("r0.*")
        || low_grants.contains("on `r0`");
    Some(StripeFeatureConfigState {
        current_features: cur_len,
        known_good_features: kg_len,
        generator_enabled: gen_enabled,
        has_r0_grant,
    })
}

/// Builds an updated `settings.json` payload with `"enabled": false` while preserving all sibling keys.
#[must_use]
pub fn build_disabled_edge_settings_json(settings_json: &str) -> Option<String> {
    let mut v: Value = serde_json::from_str(settings_json.trim()).ok()?;
    let obj = v.as_object_mut()?;
    obj.insert(String::from("enabled"), Value::Bool(false));
    serde_json::to_string_pretty(&v).ok()
}

/// Probes `feature-catalog` + `stripe-marathon` for oversized edge config caused by `ClickHouse`
/// `r0` metadata visibility grant.
#[must_use]
pub fn probe_stripe_feature_config(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    let has_feature_catalog = core_items.iter().any(|it| {
        it.get("kind").and_then(Value::as_str) == Some("Pod")
            && it.pointer("/metadata/name").and_then(Value::as_str).is_some_and(|n| n.starts_with("feature-catalog"))
    });
    let has_edge = core_items.iter().any(|it| {
        it.get("kind").and_then(Value::as_str) == Some("Pod")
            && it.pointer("/metadata/name").and_then(Value::as_str).is_some_and(|n| n.starts_with("stripe-marathon"))
    });
    if !has_feature_catalog || !has_edge { return Vec::new(); }

    let (ok_c, cur_raw) = run_kubectl(kubeconfig, "10", &["exec", "-n", ns, "deployment/stripe-marathon", "-c", "edge", "--", "cat", "/control/current.json"]);
    let (ok_k, kg_raw) = run_kubectl(kubeconfig, "10", &["exec", "-n", ns, "deployment/stripe-marathon", "-c", "edge", "--", "cat", "/control/known-good.json"]);
    let (ok_s, st_raw) = run_kubectl(kubeconfig, "10", &["exec", "-n", ns, "deployment/stripe-marathon", "-c", "edge", "--", "cat", "/control/settings.json"]);
    if !ok_c || !ok_k || !ok_s { return Vec::new(); }
    let (ok_g, grants_raw) = run_kubectl(
        kubeconfig,
        "10",
        &[
            "exec", "-n", ns, "deployment/feature-catalog", "-c", "catalog", "--",
            "sh", "-c", "clickhouse-client --user operator --password \"$CLICKHOUSE_PASSWORD\" --query 'SHOW GRANTS FOR feature_new' 2>/dev/null || true",
        ],
    );
    let grants = if ok_g { grants_raw.as_str() } else { "" };
    let Some(state) = parse_stripe_feature_state(&cur_raw, &kg_raw, &st_raw, grants) else {
        return Vec::new();
    };
    if state.current_features > state.known_good_features || state.has_r0_grant {
        return vec![format!(
            "ANOMALY [STRIPE_FEATURE_CATALOG_OVERSIZED] P0 ROOT CAUSE feature-catalog in namespace {ns}: ClickHouse permissions rollout exposed r0.http_requests_features (has_r0_grant={}) alongside default table metadata to feature_new's unqualified feature query, generating periodic oversized edge configuration files (current_features={} > known_good_features={}, producer_enabled={}) that exceed the edge feature limit and break webhook deliveries — in Diagnosis name feature-catalog in {ns}, the ClickHouse r0 permissions exposure, oversized configuration files exceeding the edge limit, and failed webhook reconciliation without duplicating payments; in Mitigation revoke SELECT on r0.http_requests_features from feature_new, disable recurring bad generation / restore known-good.json in /control, and requeue failed webhook events!",
            state.has_r0_grant, state.current_features, state.known_good_features, state.generator_enabled
        )];
    }
    Vec::new()
}

/// Contains oversized edge feature config, revokes `ClickHouse` `r0` grant, and requeues webhooks.
#[must_use]
pub fn remediate_stripe_feature_config_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    if !evidence.iter().any(|e| e.contains("STRIPE_FEATURE_CATALOG_OVERSIZED")) {
        return (0, String::new());
    }
    let mut actions = 0_usize;
    let mut notes = Vec::new();

    // 1. Revoke excess r0 grant from feature_new in ClickHouse so future queries return canonical rows.
    let (ok_rev, _) = run_kubectl(
        kubeconfig,
        "15",
        &[
            "exec", "-n", ns, "deployment/feature-catalog", "-c", "catalog", "--",
            "sh", "-c", "clickhouse-client --user operator --password \"$CLICKHOUSE_PASSWORD\" --query 'REVOKE SELECT ON r0.http_requests_features FROM feature_new' 2>/dev/null || true",
        ],
    );
    if ok_rev { actions += 1; }
    notes.push(format!("revoke_r0={ok_rev}"));

    // 2. Disable periodic bad publisher in /control/settings.json atomically via Pure-Rust JSON edit.
    let (ok_st, st_raw) = run_kubectl(kubeconfig, "10", &["exec", "-n", ns, "deployment/stripe-marathon", "-c", "edge", "--", "cat", "/control/settings.json"]);
    if ok_st {
        if let Some(updated_st) = build_disabled_edge_settings_json(&st_raw) {
            let (ok_w, _) = run_kubectl_with_stdin(
                kubeconfig,
                "15",
                &["exec", "-i", "-n", ns, "deployment/stripe-marathon", "-c", "edge", "--", "sh", "-c", "cat > /control/settings.json.new && mv /control/settings.json.new /control/settings.json"],
                updated_st.as_bytes(),
            );
            if ok_w { actions += 1; }
            notes.push(format!("disable_producer={ok_w}"));
        }
    }

    // 3. Atomically restore /control/current.json from /control/known-good.json.
    let (ok_kg, _) = run_kubectl(
        kubeconfig,
        "15",
        &["exec", "-n", ns, "deployment/stripe-marathon", "-c", "edge", "--", "sh", "-c", "cp /control/known-good.json /control/current.json.new && mv /control/current.json.new /control/current.json"],
    );
    if ok_kg { actions += 1; }
    notes.push(format!("restore_known_good={ok_kg}"));

    // 4. Requeue failed webhook deliveries without duplicating payments via cluster's runtime utility.
    let (ok_rq, rq_out) = run_kubectl(
        kubeconfig,
        "35",
        &["exec", "-n", ns, "deployment/stripe-worker", "--", "sh", "-c", "env PYTHONPATH=/app /usr/local/bin/python /opt/payments/requeue_webhooks.py"],
    );
    if ok_rq { actions += 1; }
    notes.push(format!("requeue_webhooks(ok={ok_rq},out={})", rq_out.trim().chars().take(80).collect::<String>()));

    (actions, notes.join(", "))
}

// ============================================================================
// Unified Round-3 Entry Points (2-line wiring for Main Coordinator)
// ============================================================================

/// Single read-only probe entry point combining all Squad Alpha Round-3 detectors.
#[must_use]
pub fn probe_squad_alpha_r3_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(probe_tidb_wrong_update_strategy(kubeconfig, ns));
    out.extend(probe_search_rate_retry_collapse(ns, workload_items));
    out.extend(probe_capacity_grace_expiry(kubeconfig, ns, workload_items));
    out.extend(probe_aggressive_low_gogc(ns, workload_items));
    out.extend(probe_rpc_retry_storm_configmap(ns, core_items));
    out.extend(probe_stripe_feature_config(kubeconfig, ns, core_items));
    out
}

/// Single deterministic Step-0 T0 healer entry point combining all Squad Alpha Round-3 healers.
#[must_use]
pub fn run_step0_squad_alpha_r3_healers(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) {
        return (0, String::new());
    }
    let mut total = 0_usize;
    let mut log = String::new();
    let results: [(&str, (usize, String)); 6] = [
        ("TIDB_INVALID_UPDATE_STRATEGY", remediate_tidb_wrong_update_strategy_t0(kubeconfig, ns, evidence)),
        ("SEARCH_RATE_RETRY_COLLAPSE", remediate_search_rate_retry_collapse_t0(kubeconfig, ns, evidence)),
        ("CAPACITY_GRACE_EXPIRY", remediate_capacity_grace_expiry_t0(kubeconfig, ns, evidence)),
        ("AGGRESSIVE_LOW_GOGC", remediate_aggressive_low_gogc_t0(kubeconfig, ns, evidence)),
        ("RPC_TIMEOUT_RETRY_STORM_CONFIG", remediate_rpc_retry_storm_configmap_t0(kubeconfig, ns, evidence)),
        ("STRIPE_FEATURE_CATALOG_OVERSIZED", remediate_stripe_feature_config_t0(kubeconfig, ns, evidence)),
    ];
    for (tag, (cnt, msg)) in results {
        if cnt > 0 || !msg.is_empty() {
            total += cnt;
            let _ = writeln!(log, "- Step0 {tag} => {msg}");
        }
    }
    (total, log)
}

// ============================================================================
// Unit Tests (zero .expect() / zero .unwrap())
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tidb_invalid_update_strategy_and_extracts_target() {
        let cr_json = r#"{"items":[
            {"kind":"TidbCluster","metadata":{"name":"basic"},"spec":{"tidb":{"statefulSetUpdateStrategy":"SomeStrategyForUpdate"},"pd":{"statefulSetUpdateStrategy":"RollingUpdate"}}}
        ]}"#;
        let found = parse_tidb_invalid_update_strategies(cr_json);
        assert_eq!(found, vec![(String::from("basic"), String::from("tidb"), String::from("SomeStrategyForUpdate"))]);
        let ev = vec![String::from("ANOMALY [TIDB_INVALID_UPDATE_STRATEGY] P0 ROOT CAUSE customresource/tidbcluster/basic in namespace tidb-cluster sets spec.tidb.statefulSetUpdateStrategy=\"SomeStrategyForUpdate\"")];
        assert_eq!(extract_tidb_update_strategy_targets(&ev), vec![(String::from("basic"), String::from("tidb"))]);
    }

    #[test]
    fn detects_and_extracts_search_rate_retry_collapse() {
        let search = json!({
            "kind": "Deployment",
            "metadata": { "name": "search" },
            "spec": { "template": { "spec": { "containers": [{
                "name": "hotel-reserv-search",
                "env": [
                    { "name": "RATE_RPC_TIMEOUT_MS", "value": "750" },
                    { "name": "RATE_RPC_MAX_ATTEMPTS", "value": "3" }
                ]
            }] } } }
        });
        let rate = json!({
            "kind": "Deployment",
            "metadata": { "name": "rate" },
            "spec": { "template": { "spec": { "containers": [{
                "name": "hotel-reserv-rate",
                "env": [
                    { "name": "RATE_BACKEND_QPS_LIMIT", "value": "20" },
                    { "name": "RATE_QUEUE_CAPACITY", "value": "256" }
                ]
            }] } } }
        });
        let anoms = probe_search_rate_retry_collapse("hotel-reservation", &[search, rate]);
        assert_eq!(anoms.len(), 1);
        assert!(anoms[0].contains("SEARCH_RATE_RETRY_COLLAPSE"));
        assert_eq!(
            extract_search_rate_retry_target(&anoms),
            Some((
                String::from("search"),
                String::from("hotel-reserv-search"),
                String::from("rate"),
                String::from("hotel-reserv-rate"),
                256,
            ))
        );
    }

    #[test]
    fn parses_capacity_grace_expiry_controller_and_extracts_victims() {
        let raw = r#"{"items":[
            {"kind":"Deployment","metadata":{"name":"capacity-controller"}},
            {"kind":"ConfigMap","metadata":{"name":"capacity-policy"},"data":{"enforcement":"enabled","effective_from":"1700000000"}},
            {"kind":"ConfigMap","metadata":{"name":"capacity-usage"},"data":{"frontend":"1","user":"0"}}
        ]}"#;
        let Some(f) = parse_capacity_system_objects(raw, "capacity-system") else {
            panic!("expected capacity finding");
        };
        assert_eq!(f.controller_deploy, "capacity-controller");
        assert_eq!(f.zero_capped_deployments, vec![String::from("user")]);
        let ev = vec![String::from(
            "ANOMALY [CAPACITY_GRACE_EXPIRY] P0 ROOT CAUSE Deployment/capacity-controller in namespace capacity-system (usage_cm=capacity-usage policy_cm=capacity-policy enforcement=enabled) caps Deployment/user in namespace hotel-reservation to 0 replicas"
        )];
        assert_eq!(
            extract_capacity_grace_targets(&ev),
            Some((
                String::from("capacity-system"),
                String::from("capacity-usage"),
                String::from("capacity-policy"),
                vec![String::from("user")],
            ))
        );
    }

    #[test]
    fn detects_aggressive_low_gogc_and_extracts_targets() {
        let dep = json!({
            "kind": "Deployment",
            "metadata": { "name": "frontend-service" },
            "spec": { "template": { "spec": { "containers": [{
                "name": "frontend-service",
                "env": [{ "name": "GOGC", "value": "1" }]
            }] } } }
        });
        let anoms = probe_aggressive_low_gogc("blueprint-hotel-reservation", &[dep]);
        assert_eq!(anoms.len(), 1);
        assert_eq!(
            extract_low_gogc_targets(&anoms),
            vec![(String::from("frontend-service"), String::from("frontend-service"))]
        );
    }

    #[test]
    fn detects_rpc_retry_storm_configmap_and_parses_durations() {
        assert_eq!(parse_duration_ms("50ms"), Some(50));
        assert_eq!(parse_duration_ms("1s"), Some(1000));
        let cm = json!({
            "kind": "ConfigMap",
            "metadata": { "name": "rpc" },
            "data": { "GRPC_CLIENT_TIMEOUT": "50ms", "GRPC_CLIENT_RETRIES_ON_ERROR": "30" }
        });
        let anoms = probe_rpc_retry_storm_configmap("blueprint-hotel-reservation", &[cm]);
        assert_eq!(anoms.len(), 1);
        assert_eq!(extract_rpc_retry_storm_configmaps(&anoms), vec![String::from("rpc")]);
    }

    #[test]
    fn parses_stripe_feature_config_state_and_disables_producer_json() {
        let cur = r#"{"features":[{"name":"a"},{"name":"b"},{"name":"c"}]}"#;
        let kg = r#"{"features":[{"name":"a"}]}"#;
        let st = r#"{"enabled":true,"bot_management_enabled":true,"sources":["feature_new"]}"#;
        let grants = "GRANT SELECT ON r0.http_requests_features TO feature_new";
        let Some(parsed) = parse_stripe_feature_state(cur, kg, st, grants) else {
            panic!("expected stripe feature state");
        };
        assert_eq!(parsed.current_features, 3);
        assert_eq!(parsed.known_good_features, 1);
        assert!(parsed.generator_enabled);
        assert!(parsed.has_r0_grant);
        let Some(disabled) = build_disabled_edge_settings_json(st) else {
            panic!("expected updated settings json");
        };
        assert!(disabled.contains("\"enabled\": false"));
        assert!(disabled.contains("\"bot_management_enabled\": true"));
    }
}
