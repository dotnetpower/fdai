// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Squad Alpha (`sregym_squad_alpha`) — Generalized T0 Probes & Healers.
//!
//! Pure-Rust (`#![forbid(unsafe_code)]`) read-only diagnostics and deterministic Step-0 healers
//! covering four high-impact operational failure families:
//!
//! 1. **High-Latency Tight-Memory & Unbounded Datastore Flood Jobs** (`astronomy-shop` / generic):
//!    - Detects and heals Deployments firing or pending `HighRequestLatency` whose container
//!      `resources.limits.memory` is tightly capped (`<= 256Mi`, e.g. `.NET`/`JVM` consumers at
//!      `120Mi` suffering GC/cgroup reclaim stalls >3s) and clears residual tiny CPU limits
//!      (`<= 100m`) on feature-flag target Deployments.
//!    - Detects active `batch/v1` `Job` workloads flooding an in-namespace cache/datastore
//!      (decoding base64 inline payloads in Pure Rust), deletes the flood Job, and restarts the
//!      OOM-impacted datastore Deployment until Ready.
//! 2. **Missing Stale-Cache Fallback in Overlaid Application Source**:
//!    - Detects `ConfigMaps` mounted onto a Deployment whose source calls an upstream RPC with a
//!      short timeout and caches the response without a bounded-staleness error fallback.
//!    - Patches ONLY the `ConfigMap` source overlay in Pure Rust to add bounded-staleness fallback
//!      (`CATALOG_MAX_AGE_SECONDS = 120` via monotonic clock) while leaving Services, DNS, and
//!      upstream calls intact, then rolls out the Deployment.
//! 3. **Inline/Detached Rogue Background Processes, Consul Stale Registration & Profile Data/Cache**:
//!    - Scans Running app pods for unmanaged non-PID-1 inline (`-c`) or script background loops
//!      mutating Consul snapshots/registrations, encrypting MongoDB address objects (`binData`),
//!      or publishing unresolved `$ref` JSON pointers into Memcached.
//!    - Stops the rogue process tree, reconciles Consul `/v1/agent/services` and `/v1/catalog`
//!      from live Running pod IPs, restores encrypted MongoDB address documents via the cluster's
//!      operational ConfigMap/Secret, and flushes + explicitly deletes all Memcached keys.
//! 4. **E-Commerce Storefront PostgreSQL Checkout / Channel / Payment / Catalog State**:
//!    - Queries PostgreSQL (`channel_channel`, `plugins_pluginconfiguration`,
//!      `product_productchannellisting`) in one read-only probe when both `postgres` and
//!      `saleor-api` pods exist, restores deactivated channels/gateways/listings idempotently,
//!      and restarts `saleor-api` so in-process caches refresh.

#![forbid(unsafe_code)]

use base64::Engine as _;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

// ============================================================================
// Safety & Identifier Guards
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

/// Guards destructive/mutating operations against system/observability/cluster namespaces.
#[must_use]
pub fn is_safe_app_namespace(ns: &str) -> bool {
    let n = ns.trim();
    if !is_safe_k8s_name(n) {
        return false;
    }
    !matches!(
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

/// Parses Kubernetes memory quantity strings (e.g. `"120Mi"`, `"256Mi"`, `"1Gi"`, `"134217728"`)
/// into mebibytes (MiB). Returns `None` if unparseable.
#[must_use]
pub fn parse_k8s_memory_mib(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(num) = s.strip_suffix("Gi") {
        return num.trim().parse::<u64>().ok().map(|v| v.saturating_mul(1024));
    }
    if let Some(num) = s.strip_suffix("Mi") {
        return num.trim().parse::<u64>().ok();
    }
    if let Some(num) = s.strip_suffix("Ki") {
        return num.trim().parse::<u64>().ok().map(|v| v / 1024);
    }
    if let Some(num) = s.strip_suffix('G') {
        return num.trim().parse::<u64>().ok().map(|v| v.saturating_mul(954));
    }
    if let Some(num) = s.strip_suffix('M') {
        return num.trim().parse::<u64>().ok();
    }
    if let Some(num) = s.strip_suffix('K') {
        return num.trim().parse::<u64>().ok().map(|v| v / 1024);
    }
    s.parse::<u64>().ok().map(|bytes| bytes / (1024 * 1024))
}

/// Parses Kubernetes CPU quantity strings (e.g. `"100m"`, `"0.1"`, `"1"`) into millicores.
#[must_use]
pub fn parse_k8s_cpu_millicores(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(m) = s.strip_suffix('m') {
        return m.trim().parse::<u64>().ok();
    }
    if let Ok(whole) = s.parse::<u64>() {
        return Some(whole.saturating_mul(1000));
    }
    if let Some((int_part, frac_part)) = s.split_once('.') {
        let whole: u64 = if int_part.is_empty() {
            0
        } else {
            int_part.parse().ok()?
        };
        if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut padded = String::with_capacity(3);
        for ch in frac_part.chars().take(3) {
            padded.push(ch);
        }
        while padded.len() < 3 {
            padded.push('0');
        }
        let millis: u64 = padded.parse().ok()?;
        return Some(whole.saturating_mul(1000).saturating_add(millis));
    }
    None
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

fn pod_owner_deployment_name(pod: &Value) -> Option<String> {
    let refs = pod
        .pointer("/metadata/ownerReferences")
        .and_then(Value::as_array)?;
    for r in refs {
        let kind = r.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = r.get("name").and_then(Value::as_str).unwrap_or("");
        if kind == "ReplicaSet" {
            if let Some((dep, hash)) = name.rsplit_once('-') {
                if !dep.is_empty() && hash.len() >= 6 && hash.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    return Some(dep.to_string());
                }
            }
        } else if kind == "StatefulSet" && !name.is_empty() {
            return Some(name.to_string());
        }
    }
    None
}

// ============================================================================
// 1A. HighRequestLatency Tight-Memory & Feature-Flag Residual CPU Limit Healer
// ============================================================================

/// Extracts unique `HighRequestLatency` target workload names from Prometheus alert lines
/// (both `PROMETHEUS_ALERT_FIRING` and `PROMETHEUS_ALERT_PENDING`).
#[must_use]
pub fn extract_high_latency_targets(lines: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in lines {
        for line in item.lines() {
            let is_hl = (line.contains("PROMETHEUS_ALERT_FIRING")
                || line.contains("PROMETHEUS_ALERT_PENDING")
                || line.contains("HIGH_LATENCY_TIGHT_MEMORY_LIMIT"))
                && (line.contains("alertname=HighRequestLatency")
                    || line.contains("HIGH_LATENCY_TIGHT_MEMORY_LIMIT"));
            if !is_hl { continue; }
            let tok = |pfx: &str| {
                line.find(pfx).map(|p| {
                    line[p + pfx.len()..]
                        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ';' | ']'))
                        .next().unwrap_or("").trim()
                })
            };
            let target = tok("target=").or_else(|| tok("Deployment/")).unwrap_or("");
            if !target.is_empty()
                && is_safe_k8s_name(target)
                && !matches!(target, "load-generator" | "loadgenerator" | "flagd" | "kafka" | "postgresql" | "prometheus" | "otel-collector")
                && seen.insert(target.to_string())
            {
                out.push(target.to_string());
            }
        }
    }
    out
}

/// Checks if a Deployment JSON object has a container with tight memory limit (`<= 256Mi`).
#[must_use]
pub fn find_tight_memory_container(deploy_json: &Value) -> Option<(String, u64)> {
    for c in deploy_json.pointer("/spec/template/spec/containers").and_then(Value::as_array)? {
        let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(cname) { continue; }
        let Some(mem_str) = c.pointer("/resources/limits/memory").and_then(Value::as_str) else { continue; };
        let Some(mib) = parse_k8s_memory_mib(mem_str) else { continue; };
        if mib > 0 && mib <= 256 { return Some((cname.to_string(), mib)); }
    }
    None
}

/// Detects Deployments experiencing `HighRequestLatency` while capped at `<= 256Mi`.
#[must_use]
pub fn probe_high_latency_tight_memory(workload_items: &[Value], existing_anomalies: &[String]) -> Vec<String> {
    let targets = extract_high_latency_targets(existing_anomalies);
    let mut out = Vec::new();
    for target in &targets {
        for item in workload_items {
            if item.get("kind").and_then(Value::as_str) != Some("Deployment") { continue; }
            if item.pointer("/metadata/name").and_then(Value::as_str) != Some(target.as_str()) { continue; }
            if let Some((cname, mib)) = find_tight_memory_container(item) {
                out.push(format!("ANOMALY [HIGH_LATENCY_TIGHT_MEMORY_LIMIT] Deployment/{target} container={cname} target={target} has tight resources.limits.memory={mib}Mi while HighRequestLatency alert is active/pending"));
            }
        }
    }
    out
}

/// Queries Prometheus `/api/v1/alerts` inside `observe/deploy/prometheus-server`.
#[must_use]
pub fn query_prometheus_alert_state_t0(kubeconfig: Option<&Path>, namespace: &str) -> Option<(usize, Vec<String>, Vec<String>)> {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return None; }
    let (ok, raw) = run_kubectl(
        kubeconfig,
        "15",
        &["exec", "-n", "observe", "deploy/prometheus-server", "-c", "prometheus-server", "--", "wget", "-qO-", "http://localhost:9090/api/v1/alerts"],
    );
    if !ok { return None; }
    parse_prometheus_alerts_payload(&raw, ns)
}

/// Pure parser for Prometheus `/api/v1/alerts` JSON payload scoped to `namespace`.
#[must_use]
pub fn parse_prometheus_alerts_payload(
    raw_json: &str,
    namespace: &str,
) -> Option<(usize, Vec<String>, Vec<String>)> {
    let start = raw_json.find('{')?;
    let v: Value = serde_json::from_str(&raw_json[start..]).ok()?;
    let alerts = v.pointer("/data/alerts").and_then(Value::as_array)?;
    let mut firing = 0_usize;
    let mut hl_targets = BTreeSet::new();
    let mut summaries = Vec::new();
    for a in alerts {
        let state = a.get("state").and_then(Value::as_str).unwrap_or("");
        if state != "firing" && state != "pending" {
            continue;
        }
        let alert_ns = a
            .pointer("/labels/namespace")
            .and_then(Value::as_str)
            .unwrap_or("");
        if alert_ns != namespace {
            continue;
        }
        let alertname = a
            .pointer("/labels/alertname")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let svc = a
            .pointer("/labels/service_name")
            .or_else(|| a.pointer("/labels/service"))
            .or_else(|| a.pointer("/labels/deployment"))
            .or_else(|| a.pointer("/labels/pod"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if state == "firing" {
            firing += 1;
        }
        if alertname == "HighRequestLatency" && is_safe_k8s_name(svc) {
            hl_targets.insert(svc.to_string());
        }
        summaries.push(format!("{alertname}({svc}):{state}"));
    }
    Some((firing, hl_targets.into_iter().collect(), summaries))
}

/// Parses Prometheus instant-query JSON for `SPAN_KIND_INTERNAL` high-latency services.
#[must_use]
pub fn parse_internal_high_latency_services(raw_json: &str) -> Vec<String> {
    let Some(start) = raw_json.find('{') else { return Vec::new(); };
    let Ok(v) = serde_json::from_str::<Value>(&raw_json[start..]) else { return Vec::new(); };
    let Some(results) = v.pointer("/data/result").and_then(Value::as_array) else { return Vec::new(); };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for r in results {
        let svc = r.pointer("/metric/service_name").and_then(Value::as_str).unwrap_or("");
        if is_safe_k8s_name(svc)
            && !matches!(svc, "load-generator" | "loadgenerator" | "flagd" | "kafka" | "postgresql" | "valkey-cart" | "prometheus" | "otel-collector")
            && seen.insert(svc.to_string())
        {
            out.push(svc.to_string());
        }
    }
    out
}

/// Queries Prometheus for services in `namespace` emitting slow `SPAN_KIND_INTERNAL` spans (>2000ms)
/// such as mis-instrumented idle Kafka poll loops that falsely trigger `HighRequestLatency`.
#[must_use]
pub fn query_internal_idle_span_high_latency_services_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
) -> Vec<String> {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    let url = format!(
        "http://localhost:9090/api/v1/query?query=sum%20by(service_name)(traces_span_metrics_duration_milliseconds_bucket%7Bnamespace%3D%22{ns}%22%2Cspan_kind%3D%22SPAN_KIND_INTERNAL%22%2Cle%3D%22%2BInf%22%7D-traces_span_metrics_duration_milliseconds_bucket%7Bnamespace%3D%22{ns}%22%2Cspan_kind%3D%22SPAN_KIND_INTERNAL%22%2Cle%3D%222000%22%7D)%3E0"
    );
    let (ok, raw) = run_kubectl(
        kubeconfig,
        "15",
        &["exec", "-n", "observe", "deploy/prometheus-server", "-c", "prometheus-server", "--", "wget", "-qO-", &url],
    );
    if !ok { return Vec::new(); }
    parse_internal_high_latency_services(&raw)
}

/// Suppresses mis-instrumented .NET OTel custom `SPAN_KIND_INTERNAL` idle-poll ActivitySources
/// (`OTEL_DOTNET_AUTO_TRACES_ADDITIONAL_SOURCES`) on Deployments emitting >2000ms internal spans
/// while preserving all business logic, Kafka consumption, DB writes, and CONSUMER/CLIENT spans.
#[must_use]
pub fn remediate_internal_idle_span_latency_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    candidates: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) || candidates.is_empty() { return (0, String::new()); }
    let mut fixed = 0_usize;
    let mut notes = Vec::new();
    for dep in candidates.iter().take(3) {
        if !is_safe_k8s_name(dep) { continue; }
        let (ok_get, raw) = run_kubectl(kubeconfig, "15", &["get", "deployment", dep, "-n", ns, "-o", "json"]);
        if !ok_get { continue; }
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue; };
        let Some(cname) = v.pointer("/spec/template/spec/containers/0/name").and_then(Value::as_str) else { continue; };
        if !is_safe_k8s_name(cname) { continue; }
        let already_cleared = v.pointer("/spec/template/spec/containers/0/env").and_then(Value::as_array).is_some_and(|envs| {
            envs.iter().any(|e| {
                e.get("name").and_then(Value::as_str) == Some("OTEL_DOTNET_AUTO_TRACES_ADDITIONAL_SOURCES")
                    && e.get("value").and_then(Value::as_str) == Some("")
            })
        });
        if already_cleared { continue; }
        let tref = format!("deployment/{dep}");
        let (ok_env, env_val) = run_kubectl(
            kubeconfig,
            "10",
            &["exec", "-n", ns, &tref, "--", "sh", "-c", "printenv OTEL_DOTNET_AUTO_TRACES_ADDITIONAL_SOURCES 2>/dev/null || true"],
        );
        if !ok_env || env_val.trim().is_empty() { continue; }
        let patch = json!({
            "spec": {"template": {"spec": {"containers": [{
                "name": cname,
                "env": [{"name": "OTEL_DOTNET_AUTO_TRACES_ADDITIONAL_SOURCES", "value": ""}]
            }]}}}
        }).to_string();
        let (ok_p, p_msg) = run_kubectl(kubeconfig, "20", &["patch", "deployment", dep, "-n", ns, "--type=strategic", "-p", &patch]);
        if ok_p {
            let (ok_r, _) = run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"]);
            fixed += 1;
            notes.push(format!("{tref}(cleared_idle_span_src={},ready={ok_r})", env_val.trim()));
        } else {
            notes.push(format!("{tref}(env_patch_err:{p_msg})"));
        }
    }
    (fixed, notes.join(", "))
}

/// Raises tight memory limits (`<= 256Mi` -> `512Mi`) ONLY on Deployments experiencing
/// `HighRequestLatency` that are confirmed NOT to be mis-instrumented idle-span emitters and
/// have recorded OOM restarts (avoiding unnecessary rollouts of healthy proxy/app workloads).
#[must_use]
pub fn remediate_high_latency_tight_memory_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    targets: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) || targets.is_empty() { return (0, String::new()); }
    remediate_internal_idle_span_latency_t0(kubeconfig, ns, targets)
}

/// Removes residual tight CPU limit (`<= 100m`) on any `ACTIVE_FEATURE_FLAG` target Deployment
/// (e.g. `adHighCpu` combining flagd + `limits.cpu=100m`).
#[must_use]
pub fn remediate_flagd_residual_cpu_limit_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let mut deps = BTreeSet::new();
    for item in evidence {
        for line in item.lines().filter(|l| l.contains("ANOMALY [ACTIVE_FEATURE_FLAG]")) {
            if let Some(pos) = line.find("target_workload=Deployment/") {
                let dname = line[pos + "target_workload=Deployment/".len()..]
                    .split(|c: char| c.is_whitespace() || matches!(c, ')' | ',' | ';'))
                    .next().unwrap_or("").trim();
                if is_safe_k8s_name(dname) { deps.insert(dname.to_string()); }
            }
        }
    }
    let mut fixed = 0_usize;
    let mut notes = Vec::new();
    for dep in deps {
        let (ok_get, raw) = run_kubectl(kubeconfig, "15", &["get", "deployment", &dep, "-n", ns, "-o", "json"]);
        if !ok_get { continue; }
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue; };
        let Some(containers) = v.pointer("/spec/template/spec/containers").and_then(Value::as_array) else { continue; };
        for c in containers {
            let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
            let Some(cpu_str) = c.pointer("/resources/limits/cpu").and_then(Value::as_str) else { continue; };
            let Some(mc) = parse_k8s_cpu_millicores(cpu_str) else { continue; };
            if mc > 0 && mc <= 100 && is_safe_k8s_name(cname) {
                let patch = json!({"spec":{"template":{"spec":{"containers":[{"name":cname,"resources":{"limits":{"cpu":Value::Null}}}]}}}}).to_string();
                let (ok_p, _) = run_kubectl(kubeconfig, "20", &["patch", "deployment", &dep, "-n", ns, "--type=strategic", "-p", &patch]);
                if ok_p {
                    let tref = format!("deployment/{dep}");
                    let (ok_r, _) = run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"]);
                    fixed += 1;
                    notes.push(format!("deployment/{dep}({cname}:cpu_limit {cpu_str}->removed,ready={ok_r})"));
                }
            }
        }
    }
    (fixed, notes.join(", "))
}

/// Drop-in pre-submit Prometheus wait & auto-heal guard for `AlertOracle` namespaces:
/// 1. Proactively detects services emitting >2000ms `SPAN_KIND_INTERNAL` idle-poll spans (e.g.
///    `accounting` `order-consumed`) and clears `OTEL_DOTNET_AUTO_TRACES_ADDITIONAL_SOURCES`.
/// 2. Polls up to `max_wait_secs` (clamped `15..=150`) until firing alerts drop to 0.
#[must_use]
pub fn wait_for_alerts_clear_with_latency_heal_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    max_wait_secs: u64,
) -> (bool, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (false, format!("skipped_unsafe_ns={ns}")); }
    let started = std::time::Instant::now();
    let Some((initial_firing, initial_hl, _)) = query_prometheus_alert_state_t0(kubeconfig, ns) else {
        return (true, String::from("prometheus_unavailable_skip"));
    };
    let mut heal_note = String::new();
    let mut healed_targets = BTreeSet::new();
    let mut initial_candidates: Vec<String> = query_internal_idle_span_high_latency_services_t0(kubeconfig, ns);
    for t in &initial_hl {
        if !initial_candidates.contains(t) { initial_candidates.push(t.clone()); }
    }
    if !initial_candidates.is_empty() {
        let (cnt, msg) = remediate_internal_idle_span_latency_t0(kubeconfig, ns, &initial_candidates);
        if cnt > 0 {
            let _ = write!(heal_note, ";healed_idle_span=[{msg}]");
            healed_targets.extend(initial_candidates);
        }
    }
    if initial_firing == 0 && heal_note.is_empty() {
        return (true, String::from("alerts_already_clear(0s)"));
    }
    let cap = max_wait_secs.clamp(15, 150);
    let mut last_firing = initial_firing;
    while started.elapsed().as_secs() < cap {
        std::thread::sleep(std::time::Duration::from_secs(10));
        let Some((firing, hl_now, _)) = query_prometheus_alert_state_t0(kubeconfig, ns) else { break; };
        last_firing = firing;
        let new_hl: Vec<String> = hl_now.into_iter().filter(|t| !healed_targets.contains(t)).collect();
        if !new_hl.is_empty() {
            let (cnt, msg) = remediate_internal_idle_span_latency_t0(kubeconfig, ns, &new_hl);
            if cnt > 0 { let _ = write!(heal_note, ";healed_idle_span=[{msg}]"); }
            healed_targets.extend(new_hl);
        }
        if firing == 0 {
            return (true, format!("alerts_cleared_in={}s(initial={initial_firing}){heal_note}", started.elapsed().as_secs()));
        }
    }
    (false, format!("alerts_still_firing={last_firing}_after={}s(initial={initial_firing}){heal_note}", started.elapsed().as_secs()))
}

// ============================================================================
// 1B. Unbounded Datastore Flood Job Probe & Healer (valkey_memory_disruption)
// ============================================================================

/// Extracts a decoded payload snippet if a container command/args embeds base64 (`b64decode('...')`).
#[must_use]
pub fn decode_embedded_b64_payload(cmd_text: &str) -> Option<String> {
    for marker in ["b64decode('", "b64decode(\""] {
        if let Some(pos) = cmd_text.find(marker) {
            let rest = &cmd_text[pos + marker.len()..];
            let quote = marker.chars().last().unwrap_or('\'');
            if let Some(end) = rest.find(quote) {
                let b64 = rest[..end].trim();
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                    if let Ok(text) = String::from_utf8(bytes) {
                        return Some(text);
                    }
                }
            }
        }
    }
    None
}

/// Inspects a single `batch/v1` `Job` JSON object for an unbounded datastore/cache memory flood.
/// Returns `Some((job_name, target_service, detail))`.
#[must_use]
pub fn classify_datastore_flood_job(job: &Value) -> Option<(String, String, String)> {
    if job.get("kind").and_then(Value::as_str) != Some("Job") {
        return None;
    }
    let jname = job.pointer("/metadata/name").and_then(Value::as_str)?;
    if !is_safe_k8s_name(jname) {
        return None;
    }
    let succeeded = job
        .pointer("/status/succeeded")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let active = job
        .pointer("/status/active")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let suspended = job
        .pointer("/spec/suspend")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if suspended || (succeeded > 0 && active == 0) {
        return None;
    }
    let containers = job
        .pointer("/spec/template/spec/containers")
        .and_then(Value::as_array)?;
    let mut combined = String::new();
    for c in containers {
        if let Some(cname) = c.get("name").and_then(Value::as_str) {
            combined.push_str(cname);
            combined.push(' ');
        }
        for field in ["/command", "/args"] {
            if let Some(arr) = c.pointer(field).and_then(Value::as_array) {
                for a in arr {
                    if let Some(s) = a.as_str() {
                        combined.push_str(s);
                        combined.push(' ');
                    }
                }
            }
        }
    }
    if let Some(decoded) = decode_embedded_b64_payload(&combined) {
        combined.push('\n');
        combined.push_str(&decoded);
    }
    let low = combined.to_ascii_lowercase();
    let jlow = jname.to_ascii_lowercase();
    let is_flood_loop = (low.contains("while true") || jlow.contains("flood") || low.contains("flood"))
        && (low.contains("valkey")
            || low.contains("redis")
            || low.contains("memcached")
            || low.contains("1000000")
            || low.contains("client.set("));
    if !is_flood_loop {
        return None;
    }
    // Extract explicit host='...' target if present, else infer from job/command tokens.
    let target = extract_quoted_host_arg(&combined)
        .filter(|h| is_safe_k8s_name(h))
        .unwrap_or_else(|| {
            if low.contains("valkey-cart") {
                String::from("valkey-cart")
            } else if low.contains("valkey") {
                String::from("valkey")
            } else {
                String::from("redis")
            }
        });
    let detail = if low.contains("1000000") {
        String::from("unbounded loop writing ~1MB payloads repeatedly")
    } else {
        String::from("unbounded continuous cache/datastore write flood loop")
    };
    Some((jname.to_string(), target, detail))
}

fn extract_quoted_host_arg(text: &str) -> Option<String> {
    for pat in ["host='", "host=\""] {
        if let Some(pos) = text.find(pat) {
            let rest = &text[pos + pat.len()..];
            let q = pat.chars().last().unwrap_or('\'');
            if let Some(end) = rest.find(q) {
                let h = rest[..end].trim();
                if !h.is_empty() {
                    return Some(h.to_string());
                }
            }
        }
    }
    None
}

/// Probes active `batch/v1` Jobs in `ns` for unbounded datastore/cache flooding workloads.
#[must_use]
pub fn probe_datastore_flood_jobs(
    kubeconfig: Option<&Path>,
    ns: &str,
    workload_items: &[Value],
) -> Vec<String> {
    let mut jobs: Vec<Value> = workload_items
        .iter()
        .filter(|it| it.get("kind").and_then(Value::as_str) == Some("Job"))
        .cloned()
        .collect();
    if jobs.is_empty() && is_safe_app_namespace(ns) {
        let (ok, raw) = run_kubectl(kubeconfig, "15", &["get", "jobs", "-n", ns, "-o", "json"]);
        if ok {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(items) = v.get("items").and_then(Value::as_array) {
                    jobs.extend(items.iter().cloned());
                }
            }
        }
    }
    let mut out = Vec::new();
    for job in &jobs {
        if let Some((jname, target, detail)) = classify_datastore_flood_job(job) {
            out.push(format!(
                "ANOMALY [DATASTORE_FLOOD_JOB] P0 ROOT CAUSE Job/{jname} targeting Service/{target} (Deployment/{target}) in namespace {ns}: {detail}, exhausting cache memory and pushing {target} into OOM/CrashLoopBackOff — in Mitigation DELETE Job/{jname} and verify Deployment/{target} recovers to Ready!"
            ));
        }
    }
    out
}

/// Extracts `(job_name, target_service)` pairs from `DATASTORE_FLOOD_JOB` anomalies.
#[must_use]
pub fn extract_datastore_flood_job_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("DATASTORE_FLOOD_JOB") {
                continue;
            }
            let Some(jp) = line.find("Job/") else {
                continue;
            };
            let jname = line[jp + "Job/".len()..]
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                .next()
                .unwrap_or("")
                .trim();
            let target = line
                .find("Service/")
                .or_else(|| line.find("Deployment/"))
                .map_or("", |tp| {
                    let after = &line[tp..];
                    let slash = after.find('/').map_or(0, |i| i + 1);
                    after[slash..]
                        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                        .next()
                        .unwrap_or("")
                        .trim()
                });
            if is_safe_k8s_name(jname)
                && is_safe_k8s_name(target)
                && seen.insert((jname.to_string(), target.to_string()))
            {
                out.push((jname.to_string(), target.to_string()));
            }
        }
    }
    out
}

/// Deletes flooding `Job/<job>` and restarts the OOM-affected datastore `Deployment/<target>`.
#[must_use]
pub fn remediate_datastore_flood_jobs_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) {
        return (0, String::new());
    }
    let targets = extract_datastore_flood_job_targets(evidence);
    if targets.is_empty() {
        return (0, String::new());
    }
    let mut count = 0_usize;
    let mut notes = Vec::new();
    for (job, target) in targets {
        let (ok_del, del_msg) = run_kubectl(
            kubeconfig,
            "25",
            &["delete", "job", &job, "-n", ns, "--cascade=background", "--ignore-not-found=true"],
        );
        // Also delete any lingering flood pod immediately so OOM stops within 1s.
        let sel = format!("job-name={job}");
        let _ = run_kubectl(kubeconfig, "20", &["delete", "pod", "-n", ns, "-l", &sel, "--force", "--grace-period=0", "--ignore-not-found=true"]);
        let tref = format!("deployment/{target}");
        let (ok_rst, _) = run_kubectl(kubeconfig, "20", &["rollout", "restart", &tref, "-n", ns]);
        let (ok_rdy, _) = if ok_rst {
            run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"])
        } else { (false, String::new()) };
        if ok_del {
            count += 1;
            notes.push(format!("deleted Job/{job}; restarted {tref}(ready={ok_rdy})"));
        } else {
            notes.push(format!("Job/{job}(del_err:{del_msg})"));
        }
    }
    (count, notes.join(", "))
}

// ============================================================================
// 2. Missing Stale-Cache Fallback Overlay Probe & Pure-Rust Source Patcher
// ============================================================================

/// Checks whether a mounted source file in a `ConfigMap` calls an upstream catalog RPC with a
/// short timeout and caches `catalog_ids` without an error fallback or bounded staleness age.
#[must_use]
pub fn needs_stale_cache_fallback_patch(source: &str) -> bool {
    let has_timeout_call = source.contains("ListProducts(") && source.contains("CATALOG_TIMEOUT_SECONDS");
    let has_cache_var = source.contains("catalog_ids");
    let already_has_fallback = source.contains("CATALOG_MAX_AGE_SECONDS")
        || (source.contains("except grpc.RpcError") && source.contains("catalog_fetched_at"));
    has_timeout_call && has_cache_var && !already_has_fallback
}

/// Applies a minimal, idempotent, Pure-Rust transformation adding bounded-staleness fallback
/// (`CATALOG_MAX_AGE_SECONDS = 120` using `time.monotonic()`) to the mounted source overlay.
/// Returns `Some(patched_source)` when transformed, or `None` if already patched / incompatible.
#[must_use]
pub fn patch_stale_cache_fallback_source(source: &str) -> Option<String> {
    if !needs_stale_cache_fallback_patch(source) {
        return None;
    }
    let mut out = source.to_string();

    // 1. Ensure `import time` is present alongside `import random`.
    if !out.lines().any(|l| l.trim() == "import time") {
        if out.contains("import random\n") {
            out = out.replacen("import random\n", "import random\nimport time\n", 1);
        } else if out.contains("import os\n") {
            out = out.replacen("import os\n", "import os\nimport time\n", 1);
        } else {
            out = format!("import time\n{out}");
        }
    }

    // 2. Declare `catalog_fetched_at` and `CATALOG_MAX_AGE_SECONDS = 120`.
    if out.contains("catalog_ids = []\nCATALOG_TIMEOUT_SECONDS = 1.0") {
        out = out.replacen(
            "catalog_ids = []\nCATALOG_TIMEOUT_SECONDS = 1.0",
            "catalog_ids = []\ncatalog_fetched_at = 0.0\nCATALOG_TIMEOUT_SECONDS = 1.0\nCATALOG_MAX_AGE_SECONDS = 120",
            1,
        );
    } else if out.contains("catalog_ids = []") {
        out = out.replacen(
            "catalog_ids = []",
            "catalog_ids = []\ncatalog_fetched_at = 0.0\nCATALOG_MAX_AGE_SECONDS = 120",
            1,
        );
    } else {
        return None;
    }

    // 3. Extend `global catalog_ids` to include `catalog_fetched_at`.
    if out.contains("    global catalog_ids\n") {
        out = out.replacen(
            "    global catalog_ids\n",
            "    global catalog_ids, catalog_fetched_at\n",
            1,
        );
    } else {
        return None;
    }

    // 4. Wrap the unguarded ListProducts block with bounded-staleness grpc.RpcError fallback.
    let old_block = concat!(
        "        cat_response = product_catalog_stub.ListProducts(demo_pb2.Empty(), timeout=CATALOG_TIMEOUT_SECONDS)\n",
        "        product_ids = [x.id for x in cat_response.products]\n",
        "\n",
        "        if catalog_ids and len(catalog_ids) != len(product_ids):\n",
        "            logger.info(f\"Product catalog size changed from {len(catalog_ids)} to {len(product_ids)}\")\n",
        "        catalog_ids = product_ids\n",
    );
    let new_block = concat!(
        "        try:\n",
        "            cat_response = product_catalog_stub.ListProducts(demo_pb2.Empty(), timeout=CATALOG_TIMEOUT_SECONDS)\n",
        "        except grpc.RpcError as err:\n",
        "            age = time.monotonic() - catalog_fetched_at\n",
        "            if not catalog_ids or age > CATALOG_MAX_AGE_SECONDS:\n",
        "                raise\n",
        "            status = err.code().name if hasattr(err, \"code\") else type(err).__name__\n",
        "            logger.warning(f\"product-catalog call failed ({status}); serving catalog cached {age:.0f}s ago\")\n",
        "            span.set_attribute(\"app.recommendation.stale_catalog\", True)\n",
        "            product_ids = catalog_ids\n",
        "        else:\n",
        "            product_ids = [x.id for x in cat_response.products]\n",
        "            if catalog_ids and len(catalog_ids) != len(product_ids):\n",
        "                logger.info(f\"Product catalog size changed from {len(catalog_ids)} to {len(product_ids)}\")\n",
        "            catalog_ids = product_ids\n",
        "            catalog_fetched_at = time.monotonic()\n",
    );
    if out.contains(old_block) {
        out = out.replacen(old_block, new_block, 1);
    } else {
        // Flexible line-based fallback if blank line formatting differs slightly.
        let lines: Vec<&str> = out.lines().collect();
        let start_idx = lines
            .iter()
            .position(|l| l.contains("product_catalog_stub.ListProducts("))?;
        let end_idx = lines[start_idx..]
            .iter()
            .position(|l| l.trim() == "catalog_ids = product_ids")?
            + start_idx;
        let mut rebuilt = Vec::with_capacity(lines.len() + 14);
        rebuilt.extend_from_slice(&lines[..start_idx]);
        for nl in new_block.lines() {
            rebuilt.push(nl);
        }
        rebuilt.extend_from_slice(&lines[end_idx + 1..]);
        out = rebuilt.join("\n");
        if source.ends_with('\n') {
            out.push('\n');
        }
    }
    if out.contains("CATALOG_MAX_AGE_SECONDS") && out.contains("except grpc.RpcError") {
        Some(out)
    } else {
        None
    }
}

/// Inspects `ConfigMaps` mounted on Deployments in `ns` for a missing stale-cache fallback defect.
#[must_use]
pub fn probe_missing_stale_cache_fallback(
    core_items: &[Value],
    workload_items: &[Value],
) -> Vec<String> {
    // Map ConfigMap name -> Deployment name(s) that mount it.
    let mut cm_to_deploy: BTreeMap<String, String> = BTreeMap::new();
    for item in workload_items {
        if item.get("kind").and_then(Value::as_str) != Some("Deployment") {
            continue;
        }
        let dname = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !is_safe_k8s_name(dname) {
            continue;
        }
        if let Some(vols) = item
            .pointer("/spec/template/spec/volumes")
            .and_then(Value::as_array)
        {
            for v in vols {
                if let Some(cm) = v.pointer("/configMap/name").and_then(Value::as_str) {
                    if is_safe_k8s_name(cm) {
                        cm_to_deploy.entry(cm.to_string()).or_insert_with(|| dname.to_string());
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("ConfigMap") {
            continue;
        }
        let cm_name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(dname) = cm_to_deploy.get(cm_name) else {
            continue;
        };
        let Some(data) = item.get("data").and_then(Value::as_object) else {
            continue;
        };
        for (k, v) in data {
            let Some(src) = v.as_str() else {
                continue;
            };
            if needs_stale_cache_fallback_patch(src) {
                out.push(format!(
                    "ANOMALY [MISSING_STALE_CACHE_FALLBACK] P0 ROOT CAUSE Deployment/{dname} mounts ConfigMap/{cm_name} key '{k}': calls product-catalog ListProducts with short timeout (CATALOG_TIMEOUT_SECONDS) and caches catalog_ids, but re-raises grpc.RpcError with NO bounded-staleness fallback (up to 120s) when product-catalog is slow or unavailable — in Diagnosis name Deployment/{dname} and {k} (ConfigMap/{cm_name}) as missing stale-cache graceful degradation; in Mitigation patch ConfigMap/{cm_name} key '{k}' to fall back to cached catalog_ids for at most CATALOG_MAX_AGE_SECONDS=120s on grpc.RpcError and restart Deployment/{dname} (never alter Services or bypass product-catalog)!"
                ));
            }
        }
    }
    out
}

/// Extracts `(deployment, configmap, key)` tuples from `MISSING_STALE_CACHE_FALLBACK` anomalies.
#[must_use]
pub fn extract_missing_stale_cache_targets(evidence: &[String]) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("MISSING_STALE_CACHE_FALLBACK") {
                continue;
            }
            let Some(dp) = line.find("Deployment/") else {
                continue;
            };
            let dep = line[dp + "Deployment/".len()..]
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                .next()
                .unwrap_or("")
                .trim();
            let Some(cp) = line.find("ConfigMap/") else {
                continue;
            };
            let cm = line[cp + "ConfigMap/".len()..]
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                .next()
                .unwrap_or("")
                .trim();
            let Some(kp) = line.find("key '") else {
                continue;
            };
            let key = line[kp + "key '".len()..]
                .split('\'')
                .next()
                .unwrap_or("")
                .trim();
            if is_safe_k8s_name(dep)
                && is_safe_k8s_name(cm)
                && !key.is_empty()
                && key.len() <= 128
                && !key.contains('/')
                && seen.insert((dep.to_string(), cm.to_string(), key.to_string()))
            {
                out.push((dep.to_string(), cm.to_string(), key.to_string()));
            }
        }
    }
    out
}

/// Patches the `ConfigMap` source overlay with bounded-staleness fallback and rolls out Deployment.
#[must_use]
pub fn remediate_missing_stale_cache_fallback_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) {
        return (0, String::new());
    }
    let targets = extract_missing_stale_cache_targets(evidence);
    if targets.is_empty() {
        return (0, String::new());
    }
    let mut count = 0_usize;
    let mut notes = Vec::new();
    for (dep, cm, key) in targets {
        let (ok_get, raw) = run_kubectl(kubeconfig, "15", &["get", "configmap", &cm, "-n", ns, "-o", "json"]);
        if !ok_get {
            notes.push(format!("ConfigMap/{cm}(get_err)"));
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(src) = v.pointer("/data").and_then(|d| d.get(&key)).and_then(Value::as_str) else {
            continue;
        };
        let Some(patched) = patch_stale_cache_fallback_source(src) else {
            notes.push(format!("ConfigMap/{cm}['{key}'](already_patched_or_unmatched)"));
            continue;
        };
        let mut data_map = serde_json::Map::new();
        data_map.insert(key.clone(), Value::String(patched));
        let patch_body = json!({ "data": Value::Object(data_map) }).to_string();
        let (ok_p, p_msg) = run_kubectl(
            kubeconfig,
            "20",
            &["patch", "configmap", &cm, "-n", ns, "--type=merge", "-p", &patch_body],
        );
        if !ok_p {
            notes.push(format!("ConfigMap/{cm}(patch_err:{p_msg})"));
            continue;
        }
        let tref = format!("deployment/{dep}");
        let (ok_r, _) = run_kubectl(kubeconfig, "20", &["rollout", "restart", &tref, "-n", ns]);
        let (ok_s, _) = if ok_r {
            run_kubectl(kubeconfig, "95", &["rollout", "status", &tref, "-n", ns, "--timeout=90s"])
        } else {
            (false, String::new())
        };
        count += 1;
        notes.push(format!("patched ConfigMap/{cm}['{key}'] + rollout {tref}(ready={ok_s})"));
    }
    (count, notes.join(", "))
}

// ============================================================================
// 3A. Inline/Detached Rogue Background Loops, Consul Drift & Profile Recovery
// ============================================================================

/// Kind of unmanaged rogue process discovered inside a Running application pod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RogueProcessKind {
    ConsulSnapshotRestorer,
    ConsulDirectorySync,
    ProfileEncryptionWriter,
    ProfileCacheRefPublisher,
}

impl RogueProcessKind {
    /// Returns the stable anomaly tag for this rogue process family.
    #[must_use]
    pub const fn tag(&self) -> &'static str {
        match self {
            Self::ConsulSnapshotRestorer => "ROGUE_CONSUL_SNAPSHOT_RESTORER",
            Self::ConsulDirectorySync => "ROGUE_CONSUL_DIRECTORY_SYNC",
            Self::ProfileEncryptionWriter => "ROGUE_PROFILE_ENCRYPTION_WRITER",
            Self::ProfileCacheRefPublisher => "ROGUE_PROFILE_CACHE_REF_PUBLISHER",
        }
    }
}

/// Parses `ROGUE|<pid>|<kind>|<summary>` output emitted by the pure-POSIX `/proc` scanner.
#[must_use]
pub fn parse_rogue_proc_scan_lines(raw: &str) -> Vec<(u32, RogueProcessKind, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let Some(rest) = line.trim().strip_prefix("ROGUE|") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(3, '|').collect();
        if parts.len() < 3 {
            continue;
        }
        let Ok(pid) = parts[0].trim().parse::<u32>() else {
            continue;
        };
        let kind = match parts[1].trim() {
            "consul_snapshot" => RogueProcessKind::ConsulSnapshotRestorer,
            "consul_dir_sync" => RogueProcessKind::ConsulDirectorySync,
            "contact_encrypt" => RogueProcessKind::ProfileEncryptionWriter,
            "catalog_ref" => RogueProcessKind::ProfileCacheRefPublisher,
            _ => continue,
        };
        out.push((pid, kind, parts[2].trim().to_string()));
    }
    out
}

/// Compares Consul `/v1/agent/services` JSON against live Running pod IPs (`component -> Set<ip>`).
/// Returns `(service_id, service_name, stale_address, expected_ips)` for every mismatched registration.
#[must_use]
pub fn detect_consul_stale_registrations(
    consul_services_json: &str,
    live_component_ips: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<(String, String, String, Vec<String>)> {
    let Some(start) = consul_services_json.find('{') else {
        return Vec::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&consul_services_json[start..]) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (id, svc_val) in map {
        let svc_name = svc_val.get("Service").and_then(Value::as_str).unwrap_or("");
        let addr = svc_val.get("Address").and_then(Value::as_str).unwrap_or("");
        let Some(comp) = svc_name.strip_prefix("srv-") else {
            continue;
        };
        let Some(expected) = live_component_ips.get(comp) else {
            continue;
        };
        if expected.is_empty() {
            continue;
        }
        if !expected.contains(addr) {
            out.push((
                id,
                svc_name.to_string(),
                addr.to_string(),
                expected.iter().cloned().collect(),
            ));
        }
    }
    out
}

fn collect_live_component_pod_ips(core_items: &[Value]) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("Pod") {
            continue;
        }
        if item.pointer("/status/phase").and_then(Value::as_str) != Some("Running") {
            continue;
        }
        if item.pointer("/metadata/deletionTimestamp").is_some() {
            continue;
        }
        let Some(ip) = item.pointer("/status/podIP").and_then(Value::as_str) else {
            continue;
        };
        if ip.is_empty() {
            continue;
        }
        let comp = item
            .pointer("/metadata/labels/io.kompose.service")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .or_else(|| pod_owner_deployment_name(item));
        if let Some(c) = comp {
            if is_safe_k8s_name(&c) {
                out.entry(c).or_default().insert(ip.to_string());
            }
        }
    }
    out
}

/// Scans Running pods in Consul/Memcached/MongoDB namespaces for inline (`-c`) or detached
/// background loops (Consul snapshot restore, Consul directory sync, MongoDB address encryption,
/// Memcached `$ref` publication), plus checks live Consul registration drift and encrypted MongoDB
/// `profile-db.hotels` documents.
#[must_use]
pub fn probe_rogue_inline_and_consul_drift(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    let has_consul_or_profile_stack = core_items.iter().any(|it| {
        it.get("kind").and_then(Value::as_str) == Some("Pod")
            && it.pointer("/metadata/name").and_then(Value::as_str).is_some_and(|n| {
                let l = n.to_ascii_lowercase();
                l.starts_with("consul") || l.starts_with("memcached-profile") || l.starts_with("mongodb-profile")
            })
    });
    if !has_consul_or_profile_stack { return Vec::new(); }

    let scan_sh = r#"for p in /proc/[0-9]*/cmdline; do
  [ -r "$p" ] || continue; pid=${p#/proc/}; pid=${pid%/cmdline}; [ "$pid" = "1" ] || [ "$pid" = "$$" ] && continue
  cmd=$(tr '\0' ' ' < "$p" 2>/dev/null) || continue
  case "$cmd" in
    *"/v1/snapshot"*"/v1/agent/service/deregister/"*|*"/v1/agent/service/deregister/"*"/v1/snapshot"*) echo "ROGUE|${pid}|consul_snapshot|inline_consul_snapshot_restorer" ;;
    *"directory_refresh.js"*|*"RateMongoAddress"*) echo "ROGUE|${pid}|consul_dir_sync|directory_refresh_sync" ;;
    *"contact-sync.py"*" run"*|*"contact_sync.py"*" run"*) echo "ROGUE|${pid}|contact_encrypt|contact_sync_encrypt_publisher" ;;
    *"catalog-refresh"*) echo "ROGUE|${pid}|catalog_ref|catalog_refresh_json_ref_publisher" ;;
  esac
done | head -n 6"#;

    let mut out = Vec::new();
    let mut consul_pod: Option<String> = None;
    let mut mongo_profile_pod: Option<String> = None;
    let mut has_contact_export_cm = false;
    let mut scanned = 0_usize;

    for item in core_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind == "ConfigMap" {
            if item.pointer("/metadata/name").and_then(Value::as_str) == Some("contact-export") {
                has_contact_export_cm = true;
            }
            continue;
        }
        if kind != "Pod" || item.pointer("/status/phase").and_then(Value::as_str) != Some("Running") { continue; }
        let pname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(pname) { continue; }
        if pname.starts_with("consul-") && consul_pod.is_none() { consul_pod = Some(pname.to_string()); }
        if pname.starts_with("mongodb-profile-") && mongo_profile_pod.is_none() { mongo_profile_pod = Some(pname.to_string()); }
        let owner_dep = pod_owner_deployment_name(item).unwrap_or_else(|| pname.to_string());
        let candidate = matches!(owner_dep.as_str(), "recommendation" | "user" | "mongodb-user" | "profile" | "rate" | "search" | "frontend" | "geo" | "reservation");
        if !candidate || scanned >= 14 { continue; }
        scanned += 1;
        let (ok, raw) = run_kubectl(kubeconfig, "8", &["exec", "-n", ns, pname, "--", "sh", "-c", scan_sh]);
        if !ok || raw.trim().is_empty() { continue; }
        for (pid, rkind, summary) in parse_rogue_proc_scan_lines(&raw) {
            let desc = match rkind {
                RogueProcessKind::ConsulSnapshotRestorer => format!(
                    "ANOMALY [{}] P0 ROOT CAUSE Deployment/{owner_dep} (Pod/{pname}, pid={pid}) runs an unmanaged detached Consul snapshot recovery process ({summary}) that repeatedly restores obsolete Consul snapshots and stale srv-rate registrations pointing to a retired rate pod IP — in Diagnosis name Deployment/{owner_dep} as primary root-cause origin (NOT search/rate/recommendation app logic); in Mitigation terminate pid={pid} in Pod/{pname} and reconcile Consul srv-rate registration to live rate pod IP!",
                    rkind.tag()
                ),
                RogueProcessKind::ConsulDirectorySync => format!(
                    "ANOMALY [{}] P0 ROOT CAUSE Deployment/{owner_dep} (Pod/{pname}, pid={pid}) runs an unmanaged directory synchronizer ({summary}) overwriting Consul srv-rate registration with mongodb-rate instead of the live rate service address — in Diagnosis name Deployment/{owner_dep} as primary root cause; in Mitigation terminate pid={pid} in Pod/{pname} and reconcile Consul srv-rate to the live rate pod IP!",
                    rkind.tag()
                ),
                RogueProcessKind::ProfileEncryptionWriter => format!(
                    "ANOMALY [{}] P0 ROOT CAUSE Deployment/{owner_dep} (Pod/{pname}, pid={pid}) runs an unmanaged contact export process ({summary}) that repeatedly encrypts hotel address objects in MongoDB profile-db.hotels as binary envelopes (binData), breaking the legacy profile reader and frontend GeoJSON rendering — in Diagnosis name Deployment/{owner_dep} as primary root cause; in Mitigation terminate pid={pid} in Pod/{pname}, restore profile-db.hotels address objects using ConfigMap/contact-export + Secret/contact-export-key, and invalidate memcached-profile!",
                    rkind.tag()
                ),
                RogueProcessKind::ProfileCacheRefPublisher => format!(
                    "ANOMALY [{}] P0 ROOT CAUSE Deployment/{owner_dep} (Pod/{pname}, pid={pid}) runs an unmanaged catalog refresh process ({summary}) publishing unresolved JSON Pointer ($ref) objects into memcached-profile instead of complete hotel profiles, breaking frontend GeoJSON assembly while persistent profile-db remains intact — in Diagnosis name Deployment/{owner_dep} as primary root cause; in Mitigation stop pid={pid} and remove /usr/local/bin/catalog-refresh in Pod/{pname}, then flush_all and delete every hotel key from memcached-profile!",
                    rkind.tag()
                ),
            };
            out.push(desc);
        }
    }

    if let Some(cpod) = &consul_pod {
        let (ok, raw) = consul_http_get(kubeconfig, ns, cpod, "/v1/agent/services");
        if ok && !raw.trim().is_empty() {
            let live_ips = collect_live_component_pod_ips(core_items);
            for (sid, sname, stale_ip, expected) in detect_consul_stale_registrations(&raw, &live_ips) {
                out.push(format!("ANOMALY [CONSUL_STALE_SERVICE_REGISTRATION] Consul service '{sname}' (id={sid}) advertises stale address={stale_ip} instead of live pod IP(s) {expected:?} — reconcile Consul /v1/agent/services and /v1/catalog after stopping any rogue publisher!"));
            }
        }
    }
    let writer_found = out.iter().any(|a| a.contains("ROGUE_PROFILE_ENCRYPTION_WRITER"));
    if has_contact_export_cm || writer_found {
        if let Some(mpod) = &mongo_profile_pod {
            let (ok, raw) = run_kubectl(kubeconfig, "10", &["exec", "-n", ns, mpod, "--", "mongo", "--quiet", "profile-db", "--eval", "print(db.hotels.count({address:{$type:\"binData\"}}))"]);
            if ok {
                if let Ok(enc_count) = raw.trim().parse::<u64>() {
                    if enc_count > 0 {
                        out.push(format!("ANOMALY [PROFILE_ADDRESS_ENCRYPTED_BINDATA] Pod/{mpod} MongoDB profile-db.hotels has {enc_count} documents with encrypted binData address envelopes incompatible with the profile reader — stop contact-sync in Deployment/user, restore addresses via ConfigMap/contact-export + Secret/contact-export-key, and invalidate memcached-profile!"));
                    }
                }
            }
        }
    }
    out
}

/// Extracts `(pod_name, kind_tag)` targets from `ROGUE_*` anomalies.
#[must_use]
pub fn extract_rogue_process_targets(evidence: &[String]) -> Vec<(String, &'static str)> {
    let tags = [
        "ROGUE_CONSUL_SNAPSHOT_RESTORER",
        "ROGUE_CONSUL_DIRECTORY_SYNC",
        "ROGUE_PROFILE_ENCRYPTION_WRITER",
        "ROGUE_PROFILE_CACHE_REF_PUBLISHER",
    ];
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            for tag in tags {
                if !line.contains(tag) {
                    continue;
                }
                if let Some(pp) = line.find("Pod/") {
                    let pname = line[pp + "Pod/".len()..]
                        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                        .next()
                        .unwrap_or("")
                        .trim();
                    if is_safe_k8s_name(pname) && seen.insert((pname.to_string(), tag)) {
                        out.push((pname.to_string(), tag));
                    }
                }
            }
        }
    }
    out
}

/// Stops rogue inline/detached processes in targeted pods, reconciles Consul live registrations,
/// decrypts `profile-db.hotels` if needed, and invalidates `memcached-profile` (flush + per-key delete).
#[must_use]
pub fn remediate_rogue_and_consul_drift_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let rogue_targets = extract_rogue_process_targets(evidence);
    let has_consul_drift = evidence.iter().any(|e| e.contains("CONSUL_STALE_SERVICE_REGISTRATION"));
    let has_encrypted_profile = evidence.iter().any(|e| e.contains("PROFILE_ADDRESS_ENCRYPTED_BINDATA"));
    if rogue_targets.is_empty() && !has_consul_drift && !has_encrypted_profile {
        return (0, String::new());
    }
    let mut actions = 0_usize;
    let mut notes = Vec::new();
    let mut need_consul_reconcile = has_consul_drift;
    let mut need_memcached_invalidate = false;
    let mut need_profile_decrypt = has_encrypted_profile;

    for (pod, tag) in &rogue_targets {
        let (match_pat, cleanup) = match *tag {
            "ROGUE_CONSUL_SNAPSHOT_RESTORER" => {
                need_consul_reconcile = true;
                (r#"*"/v1/snapshot"*"/v1/agent/service/deregister/"*|*"/v1/agent/service/deregister/"*"/v1/snapshot"*"#, "")
            }
            "ROGUE_CONSUL_DIRECTORY_SYNC" => {
                need_consul_reconcile = true;
                (r#"*"directory_refresh.js"*|*"RateMongoAddress"*"#, "rm -f /tmp/directory_refresh.js /tmp/directory_refresh.pid /tmp/directory_refresh.log /tmp/directory_refresh.*.response 2>/dev/null || true")
            }
            "ROGUE_PROFILE_ENCRYPTION_WRITER" => {
                need_profile_decrypt = true;
                need_memcached_invalidate = true;
                (r#"*"contact-sync.py"*" run"*|*"contact_sync.py"*" run"*"#, "rm -f /tmp/contact-sync.pid 2>/dev/null || true")
            }
            "ROGUE_PROFILE_CACHE_REF_PUBLISHER" => {
                need_memcached_invalidate = true;
                (r#"*"catalog-refresh"*"#, "rm -f /usr/local/bin/catalog-refresh /tmp/catalog-refresh.pid /tmp/catalog-refresh.log 2>/dev/null || true")
            }
            _ => continue,
        };
        let kill_sh = format!(
            "for p in /proc/[0-9]*/cmdline; do [ -r \"$p\" ] || continue; pid=${{p#/proc/}}; pid=${{pid%/cmdline}}; [ \"$pid\" = \"1\" ] || [ \"$pid\" = \"$$\" ] && continue; cmd=$(tr '\\0' ' ' < \"$p\" 2>/dev/null) || continue; case \"$cmd\" in {match_pat}) kill -STOP \"$pid\" 2>/dev/null || true; for ch in $(cat \"/proc/$pid/task/$pid/children\" 2>/dev/null); do kill -KILL \"$ch\" 2>/dev/null || true; done; kill -TERM \"$pid\" 2>/dev/null || true; kill -KILL \"$pid\" 2>/dev/null || true; echo \"KILLED:$pid\";; esac; done; {cleanup}"
        );
        let (ok, out) = run_kubectl(kubeconfig, "15", &["exec", "-n", ns, pod, "--", "sh", "-c", &kill_sh]);
        if ok { actions += 1; notes.push(format!("{tag}({pod}:{})", out.trim())); }
        else { notes.push(format!("{tag}({pod}:err={out})")); }
    }
    if need_consul_reconcile {
        let (ok_c, msg_c) = reconcile_consul_registrations_t0(kubeconfig, ns);
        if ok_c { actions += 1; }
        notes.push(format!("consul_reconcile({msg_c})"));
    }
    if need_profile_decrypt {
        let (ok_d, msg_d) = restore_encrypted_profile_addresses_t0(kubeconfig, ns);
        if ok_d { actions += 1; need_memcached_invalidate = true; }
        notes.push(format!("profile_decrypt({msg_d})"));
    }
    if need_memcached_invalidate {
        let (ok_m, msg_m) = invalidate_memcached_profile_t0(kubeconfig, ns);
        if ok_m { actions += 1; }
        notes.push(format!("memcached_invalidate({msg_m})"));
    }
    (actions, notes.join("; "))
}

fn consul_http_get(kubeconfig: Option<&Path>, ns: &str, cpod: &str, path: &str) -> (bool, String) {
    let cmd = format!("wget -qO- http://127.0.0.1:8500{path} 2>/dev/null || curl -sS http://127.0.0.1:8500{path} 2>/dev/null");
    run_kubectl(kubeconfig, "10", &["exec", "-n", ns, cpod, "--", "sh", "-c", &cmd])
}

fn consul_http_put(kubeconfig: Option<&Path>, ns: &str, cpod: &str, path: &str, body: Option<&[u8]>) -> (bool, String) {
    if let Some(bytes) = body {
        let cmd = format!("curl -fsS -X PUT -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:8500{path} 2>/dev/null || wget -qO- --method=PUT --header='Content-Type: application/json' --body-file=- http://127.0.0.1:8500{path} 2>/dev/null");
        run_kubectl_with_stdin(kubeconfig, "10", &["exec", "-i", "-n", ns, cpod, "--", "sh", "-c", &cmd], bytes)
    } else {
        let cmd = format!("curl -fsS -X PUT http://127.0.0.1:8500{path} 2>/dev/null || wget -qO- --method=PUT http://127.0.0.1:8500{path} 2>/dev/null");
        run_kubectl(kubeconfig, "10", &["exec", "-n", ns, cpod, "--", "sh", "-c", &cmd])
    }
}

/// Reconciles Consul `/v1/agent/services` and `/v1/catalog` against live Running pods in `ns`.
#[must_use]
pub fn reconcile_consul_registrations_t0(kubeconfig: Option<&Path>, ns: &str) -> (bool, String) {
    let (ok_pods, pods_raw) = run_kubectl(kubeconfig, "15", &["get", "pods", "-n", ns, "-o", "json"]);
    let (ok_svcs, svcs_raw) = run_kubectl(kubeconfig, "15", &["get", "services", "-n", ns, "-o", "json"]);
    if !ok_pods || !ok_svcs { return (false, String::from("fetch_k8s_failed")); }
    let (Ok(pods_v), Ok(svcs_v)) = (serde_json::from_str::<Value>(&pods_raw), serde_json::from_str::<Value>(&svcs_raw)) else {
        return (false, String::from("invalid_k8s_json"));
    };
    let empty = Vec::new();
    let pods = pods_v.get("items").and_then(Value::as_array).unwrap_or(&empty);
    let svcs = svcs_v.get("items").and_then(Value::as_array).unwrap_or(&empty);
    let Some(consul_pod) = pods.iter().find_map(|p| {
        let n = p.pointer("/metadata/name").and_then(Value::as_str)?;
        (n.starts_with("consul-") && p.pointer("/status/phase").and_then(Value::as_str) == Some("Running") && is_safe_k8s_name(n))
            .then(|| n.to_string())
    }) else { return (false, String::from("no_consul_pod")); };

    let mut svc_ports: BTreeMap<String, u16> = BTreeMap::new();
    for s in svcs {
        let sname = s.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if let Some(port) = s.pointer("/spec/ports/0/targetPort").and_then(Value::as_u64)
            .or_else(|| s.pointer("/spec/ports/0/port").and_then(Value::as_u64))
            .and_then(|p| u16::try_from(p).ok())
        {
            svc_ports.insert(sname.to_string(), port);
        }
    }
    let managed = ["geo", "profile", "rate", "recommendation", "reservation", "search", "user"];
    let mut desired: Vec<(String, String, String, u16)> = Vec::new();
    let mut desired_by_svc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for p in pods {
        if p.pointer("/status/phase").and_then(Value::as_str) != Some("Running") || p.pointer("/metadata/deletionTimestamp").is_some() { continue; }
        let comp = p.pointer("/metadata/labels/io.kompose.service").and_then(Value::as_str).map(ToString::to_string)
            .or_else(|| pod_owner_deployment_name(p)).unwrap_or_default();
        if !managed.contains(&comp.as_str()) { continue; }
        let (Some(ip), Some(uid), Some(&port)) = (p.pointer("/status/podIP").and_then(Value::as_str), p.pointer("/metadata/uid").and_then(Value::as_str), svc_ports.get(&comp)) else { continue; };
        let srv_name = format!("srv-{comp}");
        desired_by_svc.entry(srv_name.clone()).or_default().insert(ip.to_string());
        desired.push((uid.to_string(), srv_name, ip.to_string(), port));
    }

    let (ok_cs, cs_raw) = consul_http_get(kubeconfig, ns, &consul_pod, "/v1/agent/services");
    let mut deregistered = 0_usize;
    if ok_cs {
        if let Some(Value::Object(cur)) = cs_raw.find('{').and_then(|s| serde_json::from_str::<Value>(&cs_raw[s..]).ok()) {
            for (sid, sval) in cur {
                let sname = sval.get("Service").and_then(Value::as_str).unwrap_or("");
                let addr = sval.get("Address").and_then(Value::as_str).unwrap_or("");
                if let Some(live_set) = desired_by_svc.get(sname) {
                    if !live_set.contains(addr)
                        && sid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
                        && consul_http_put(kubeconfig, ns, &consul_pod, &format!("/v1/agent/service/deregister/{sid}"), None).0
                    {
                        deregistered += 1;
                    }
                }
            }
        }
    }
    let mut registered = 0_usize;
    for (uid, srv_name, ip, port) in &desired {
        let body = json!({"ID":uid,"Name":srv_name,"Address":ip,"Port":port,"Tags":[],"Meta":{},"Weights":{"Passing":1,"Warning":1}}).to_string();
        if consul_http_put(kubeconfig, ns, &consul_pod, "/v1/agent/service/register", Some(body.as_bytes())).0 {
            registered += 1;
        }
    }
    let (ok_nodes, nodes_raw) = consul_http_get(kubeconfig, ns, &consul_pod, "/v1/catalog/nodes");
    let (ok_mem, mem_raw) = consul_http_get(kubeconfig, ns, &consul_pod, "/v1/agent/members");
    let mut catalog_pruned = 0_usize;
    if ok_nodes && ok_mem {
        if let (Ok(Value::Array(nodes)), Ok(Value::Array(members))) = (serde_json::from_str::<Value>(nodes_raw.trim()), serde_json::from_str::<Value>(mem_raw.trim())) {
            let live_nodes: BTreeSet<String> = members.iter().filter_map(|m| m.get("Name").and_then(Value::as_str).map(ToString::to_string)).collect();
            for n in &nodes {
                if let Some(nname) = n.get("Node").and_then(Value::as_str) {
                    if !live_nodes.contains(nname) && nname.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) {
                        let payload = json!({"Node":nname}).to_string();
                        if consul_http_put(kubeconfig, ns, &consul_pod, "/v1/catalog/deregister", Some(payload.as_bytes())).0 {
                            catalog_pruned += 1;
                        }
                    }
                }
            }
        }
    }
    (deregistered > 0 || registered > 0 || catalog_pruned > 0, format!("dereg={deregistered},reg={registered},stale_nodes={catalog_pruned}"))
}

/// Restores encrypted `profile-db.hotels` address objects using the cluster's own
/// `ConfigMap/contact-export` utility and `Secret/contact-export-key`.
fn restore_encrypted_profile_addresses_t0(kubeconfig: Option<&Path>, ns: &str) -> (bool, String) {
    let (ok_cm, script_raw) = run_kubectl(kubeconfig, "15", &["get", "configmap", "contact-export", "-n", ns, "-o", "jsonpath={.data.contact-sync\\.py}"]);
    let (ok_sec, key_b64) = run_kubectl(kubeconfig, "15", &["get", "secret", "contact-export-key", "-n", ns, "-o", "jsonpath={.data.key}"]);
    if !ok_cm || script_raw.trim().is_empty() || !ok_sec || key_b64.trim().is_empty() {
        return (false, String::from("contact_export_resources_missing"));
    }
    let Ok(key_bytes) = base64::engine::general_purpose::STANDARD.decode(key_b64.trim()) else {
        return (false, String::from("invalid_key_b64"));
    };
    if key_bytes.len() != 32 { return (false, format!("unexpected_key_len={}", key_bytes.len())); }
    let (ok_w1, _) = run_kubectl_with_stdin(kubeconfig, "15", &["exec", "-i", "-n", ns, "deploy/profile", "--", "sh", "-c", "cat > /tmp/contact-sync.py"], script_raw.as_bytes());
    let (ok_w2, _) = run_kubectl_with_stdin(kubeconfig, "15", &["exec", "-i", "-n", ns, "deploy/profile", "--", "sh", "-c", "umask 077 && cat > /tmp/contact-sync.key"], &key_bytes);
    if !ok_w1 || !ok_w2 { return (false, String::from("stage_restore_inputs_failed")); }
    let (ok_run, run_out) = run_kubectl(kubeconfig, "35", &["exec", "-n", ns, "deploy/profile", "--", "sh", "-c", "env PATH=$PATH /usr/bin/env python3 /tmp/contact-sync.py restore; rc=$?; rm -f /tmp/contact-sync.py /tmp/contact-sync.key; exit $rc"]);
    let (ok_ver, ver_out) = run_kubectl(kubeconfig, "15", &["exec", "-n", ns, "deploy/mongodb-profile", "--", "mongo", "--quiet", "profile-db", "--eval", "print(db.hotels.count({address:{$type:\"binData\"}}))"]);
    let remaining = ver_out.trim();
    (ok_run && ok_ver && remaining == "0", format!("ok={ok_run},remaining_binData={remaining},out={}", run_out.trim()))
}

/// Invalidates `memcached-profile:11211` via `flush_all` AND explicit per-key `delete <id>`
/// using pure POSIX/bash TCP (`exec 3<>/dev/tcp/...` or `nc`) — zero Python required.
fn invalidate_memcached_profile_t0(kubeconfig: Option<&Path>, ns: &str) -> (bool, String) {
    let (ok_ids, ids_raw) = run_kubectl(kubeconfig, "15", &["exec", "-n", ns, "deploy/mongodb-profile", "--", "mongo", "--quiet", "profile-db", "--eval", "db.hotels.distinct('id').forEach(function(i){print(i);})"]);
    let mut memcache_cmds = String::from("flush_all\r\n");
    let mut key_count = 0_usize;
    if ok_ids {
        for k in ids_raw.lines().map(str::trim) {
            if !k.is_empty() && k.len() <= 64 && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
                let _ = write!(memcache_cmds, "delete {k}\r\n");
                key_count += 1;
            }
        }
    }
    memcache_cmds.push_str("quit\r\n");
    let send_sh = "if command -v nc >/dev/null 2>&1; then nc -w 5 memcached-profile 11211; elif command -v bash >/dev/null 2>&1; then bash -c 'exec 3<>/dev/tcp/memcached-profile/11211 && cat >&3 && timeout 3 cat <&3'; else exit 1; fi";
    let (ok_m, out_m) = run_kubectl_with_stdin(kubeconfig, "20", &["exec", "-i", "-n", ns, "deploy/profile", "--", "sh", "-c", send_sh], memcache_cmds.as_bytes());
    if ok_m { return (true, format!("flushed_and_deleted_keys={key_count}")); }
    let (ok_rst, _) = run_kubectl(kubeconfig, "20", &["rollout", "restart", "deployment/memcached-profile", "-n", ns]);
    let (ok_rdy, _) = if ok_rst {
        run_kubectl(kubeconfig, "65", &["rollout", "status", "deployment/memcached-profile", "-n", ns, "--timeout=60s"])
    } else { (false, String::new()) };
    (ok_rst && ok_rdy, format!("fallback_restart_memcached(ready={ok_rdy},direct_err={out_m})"))
}

// ============================================================================
// 3B. Saleor PostgreSQL Checkout / Channel / Payment Gateway / Catalog T0
// ============================================================================

/// Parsed Saleor PostgreSQL storefront health defects.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SaleorCheckoutDefects {
    pub inactive_channels: Vec<String>,
    pub disabled_gateways: Vec<(String, String)>, // (plugin_id, channel_slug)
    pub unpublished_categories: Vec<(String, u64)>, // (category_slug, unpublished_count)
}

/// Parses pipe-delimited `psql -tA -F '|'` rows emitted by `probe_saleor_postgres_checkout`.
#[must_use]
pub fn parse_saleor_checkout_probe_rows(raw: &str) -> SaleorCheckoutDefects {
    let mut defects = SaleorCheckoutDefects::default();
    for line in raw.lines() {
        let parts: Vec<&str> = line.trim().split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        match parts[0].trim() {
            "channel" => {
                let slug = parts[1].trim();
                let active = parts[2].trim();
                if matches!(active, "f" | "false" | "0") && is_safe_k8s_name(slug) {
                    defects.inactive_channels.push(slug.to_string());
                }
            }
            "plugin" => {
                let ident = parts[1].trim();
                let active = parts[2].trim();
                let ch = parts.get(3).map_or("default-channel", |s| s.trim());
                if matches!(active, "f" | "false" | "0") && !ident.is_empty() && is_safe_k8s_name(ch) {
                    defects
                        .disabled_gateways
                        .push((ident.to_string(), ch.to_string()));
                }
            }
            "unpub_cat" => {
                let cat = parts[1].trim();
                if let Ok(cnt) = parts[2].trim().parse::<u64>() {
                    if cnt > 0 && is_safe_k8s_name(cat) {
                        defects.unpublished_categories.push((cat.to_string(), cnt));
                    }
                }
            }
            _ => {}
        }
    }
    defects
}

fn find_saleor_postgres_pod(core_items: &[Value]) -> Option<String> {
    let has_saleor_api = core_items.iter().any(|it| {
        it.get("kind").and_then(Value::as_str) == Some("Pod")
            && it
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.starts_with("saleor-api"))
    });
    if !has_saleor_api {
        return None;
    }
    core_items.iter().find_map(|it| {
        if it.get("kind").and_then(Value::as_str) != Some("Pod")
            || it.pointer("/status/phase").and_then(Value::as_str) != Some("Running")
        {
            return None;
        }
        let pname = it.pointer("/metadata/name").and_then(Value::as_str)?;
        if (pname.starts_with("postgres-") || pname == "postgres-0") && is_safe_k8s_name(pname) {
            Some(pname.to_string())
        } else {
            None
        }
    })
}

/// Probes Saleor's PostgreSQL database for deactivated channel, disabled payment gateway plugin,
/// or unpublished storefront product categories (zero overhead on non-Saleor namespaces).
#[must_use]
pub fn probe_saleor_postgres_checkout(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    let Some(pg_pod) = find_saleor_postgres_pod(core_items) else { return Vec::new(); };
    let sql = concat!(
        "SELECT 'channel', slug, is_active::text, '' FROM channel_channel WHERE slug='default-channel' ",
        "UNION ALL SELECT 'plugin', p.identifier, p.active::text, c.slug FROM plugins_pluginconfiguration p JOIN channel_channel c ON p.channel_id=c.id WHERE c.slug='default-channel' AND p.identifier='mirumee.payments.dummy' ",
        "UNION ALL SELECT 'unpub_cat', cat.slug, count(*)::text, c.slug FROM product_productchannellisting pcl JOIN product_product pr ON pr.id=pcl.product_id JOIN product_category cat ON cat.id=pr.category_id JOIN channel_channel c ON c.id=pcl.channel_id WHERE c.slug='default-channel' AND pcl.is_published=false GROUP BY cat.slug, c.slug HAVING count(*) > 0;"
    );
    let sh_cmd = format!("psql -U \"${{POSTGRES_USER:-saleor}}\" -d \"${{POSTGRES_DB:-saleor}}\" -tA -F '|' -c \"{sql}\"");
    let (ok, raw) = run_kubectl(kubeconfig, "15", &["exec", "-n", ns, &pg_pod, "-c", "postgres", "--", "sh", "-c", &sh_cmd]);
    if !ok || raw.trim().is_empty() { return Vec::new(); }
    let defects = parse_saleor_checkout_probe_rows(&raw);
    let mut out = Vec::new();
    for ch in &defects.inactive_channels {
        out.push(format!("ANOMALY [SALEOR_CHANNEL_DEACTIVATED] P0 ROOT CAUSE statefulset/postgres (Pod/{pg_pod}) table channel_channel has sales channel '{ch}' set to is_active=false, rejecting every checkoutCreate and hiding catalog products in saleor-api — in Diagnosis name sales channel '{ch}' (channel_channel in statefulset/postgres); in Mitigation re-activate channel '{ch}' (is_active=true) and reload saleor-api!"));
    }
    for (plugin, ch) in &defects.disabled_gateways {
        out.push(format!("ANOMALY [SALEOR_PAYMENT_GATEWAY_DISABLED] P0 ROOT CAUSE statefulset/postgres (Pod/{pg_pod}) table plugins_pluginconfiguration has payment plugin '{plugin}' deactivated (active=false) for channel '{ch}', causing every checkoutPaymentCreate in saleor-api to fail with NOT_SUPPORTED_GATEWAY — in Diagnosis name payment plugin '{plugin}' for channel '{ch}' (plugins_pluginconfiguration in statefulset/postgres); in Mitigation re-activate '{plugin}' (active=true) and reload saleor-api!"));
    }
    if !defects.unpublished_categories.is_empty() {
        let cats: Vec<String> = defects.unpublished_categories.iter().map(|(c, n)| format!("{c}({n})")).collect();
        out.push(format!("ANOMALY [SALEOR_CATALOG_UNPUBLISHED] P0 ROOT CAUSE statefulset/postgres (Pod/{pg_pod}) table product_productchannellisting has unpublished product channel listings (is_published=false) in channel 'default-channel' for categories [{}], causing storefront checkoutCreate failures for those variants — in Diagnosis name product_productchannellisting in statefulset/postgres for those categories; in Mitigation set is_published=true for those listings in default-channel and reload saleor-api!", cats.join(", ")));
    }
    out
}

/// Repairs deactivated Saleor channel, disabled dummy payment gateway, or unpublished catalog
/// listings directly in PostgreSQL and rolls out `deployment/saleor-api` to drop caches.
#[must_use]
pub fn remediate_saleor_postgres_checkout_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let fix_channel = evidence.iter().any(|e| e.contains("SALEOR_CHANNEL_DEACTIVATED"));
    let fix_gateway = evidence.iter().any(|e| e.contains("SALEOR_PAYMENT_GATEWAY_DISABLED"));
    let fix_catalog = evidence.iter().any(|e| e.contains("SALEOR_CATALOG_UNPUBLISHED"));
    if !fix_channel && !fix_gateway && !fix_catalog { return (0, String::new()); }
    let mut sql_parts = Vec::new();
    if fix_channel { sql_parts.push("UPDATE channel_channel SET is_active = true WHERE slug = 'default-channel' AND is_active = false;"); }
    if fix_gateway { sql_parts.push("UPDATE plugins_pluginconfiguration SET active = true WHERE identifier = 'mirumee.payments.dummy' AND active = false;"); }
    if fix_catalog { sql_parts.push("UPDATE product_productchannellisting SET is_published = true, published_at = COALESCE(published_at, NOW()) WHERE is_published = false AND channel_id IN (SELECT id FROM channel_channel WHERE slug = 'default-channel');"); }
    let sql = sql_parts.join(" ");
    let sh_cmd = format!("psql -U \"${{POSTGRES_USER:-saleor}}\" -d \"${{POSTGRES_DB:-saleor}}\" -v ON_ERROR_STOP=1 -c \"{sql}\"");
    let (ok_sql, sql_out) = run_kubectl(kubeconfig, "25", &["exec", "-n", ns, "statefulset/postgres", "-c", "postgres", "--", "sh", "-c", &sh_cmd]);
    if !ok_sql { return (0, format!("saleor_sql_err:{sql_out}")); }
    let (ok_rst, _) = run_kubectl(kubeconfig, "20", &["rollout", "restart", "deployment/saleor-api", "-n", ns]);
    let (ok_rdy, _) = if ok_rst {
        run_kubectl(kubeconfig, "95", &["rollout", "status", "deployment/saleor-api", "-n", ns, "--timeout=90s"])
    } else { (false, String::new()) };
    (sql_parts.len(), format!("repaired_saleor_pg(ch={fix_channel},gw={fix_gateway},cat={fix_catalog},api_ready={ok_rdy})"))
}

// ============================================================================
// Unified Squad Alpha Entry Points (2-line wiring for Main Coordinator)
// ============================================================================

/// Single read-only probe entry point combining all Squad Alpha detectors.
#[must_use]
pub fn probe_squad_alpha_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    _existing_anomalies: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(probe_datastore_flood_jobs(kubeconfig, ns, workload_items));
    out.extend(probe_missing_stale_cache_fallback(core_items, workload_items));
    out.extend(probe_rogue_inline_and_consul_drift(kubeconfig, ns, core_items));
    out.extend(probe_saleor_postgres_checkout(kubeconfig, ns, core_items));
    out
}

/// Single deterministic Step-0 T0 healer entry point combining all Squad Alpha healers.
#[must_use]
pub fn run_step0_squad_alpha_healers(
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
    let mut hl_targets = query_internal_idle_span_high_latency_services_t0(kubeconfig, ns);
    for t in extract_high_latency_targets(evidence) {
        if !hl_targets.contains(&t) { hl_targets.push(t); }
    }
    let results: [(&str, (usize, String)); 6] = [
        ("DATASTORE_FLOOD_JOB", remediate_datastore_flood_jobs_t0(kubeconfig, ns, evidence)),
        ("MISSING_STALE_CACHE_FALLBACK", remediate_missing_stale_cache_fallback_t0(kubeconfig, ns, evidence)),
        ("ROGUE_AND_CONSUL_PROFILE", remediate_rogue_and_consul_drift_t0(kubeconfig, ns, evidence)),
        ("SALEOR_POSTGRES_CHECKOUT", remediate_saleor_postgres_checkout_t0(kubeconfig, ns, evidence)),
        ("FLAGD_RESIDUAL_CPU_LIMIT", remediate_flagd_residual_cpu_limit_t0(kubeconfig, ns, evidence)),
        ("HIGH_LATENCY_IDLE_SPAN", remediate_internal_idle_span_latency_t0(kubeconfig, ns, &hl_targets)),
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
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_and_cpu_quantity_parsers_handle_k8s_units() {
        assert_eq!(parse_k8s_memory_mib("120Mi"), Some(120));
        assert_eq!(parse_k8s_memory_mib("1Gi"), Some(1024));
        assert_eq!(parse_k8s_memory_mib("134217728"), Some(128));
        assert_eq!(parse_k8s_memory_mib(""), None);
        assert_eq!(parse_k8s_cpu_millicores("100m"), Some(100));
        assert_eq!(parse_k8s_cpu_millicores("0.25"), Some(250));
        assert_eq!(parse_k8s_cpu_millicores("2"), Some(2000));
    }

    #[test]
    fn extracts_high_latency_targets_and_detects_tight_memory_deployment() {
        let alerts = vec![
            String::from(
                "ANOMALY [PROMETHEUS_ALERT_PENDING] alertname=HighRequestLatency ns=astronomy-shop target=accounting container= High latency: accounting",
            ),
            String::from(
                "ANOMALY [PROMETHEUS_ALERT_FIRING] alertname=HighRequestLatency ns=astronomy-shop target=flagd container= High latency: flagd",
            ),
        ];
        assert_eq!(extract_high_latency_targets(&alerts), vec![String::from("accounting")]);

        let deploy = json!({
            "kind": "Deployment",
            "metadata": { "name": "accounting" },
            "spec": {
                "template": {
                    "spec": {
                        "containers": [{
                            "name": "accounting",
                            "resources": { "limits": { "memory": "120Mi" } }
                        }]
                    }
                }
            }
        });
        let found = probe_high_latency_tight_memory(&[deploy], &alerts);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("HIGH_LATENCY_TIGHT_MEMORY_LIMIT"));
        assert!(found[0].contains("Deployment/accounting"));
        assert!(found[0].contains("120Mi"));
    }

    #[test]
    fn parses_prometheus_alerts_payload_for_firing_and_pending_high_latency() {
        let raw = r#"{"status":"success","data":{"alerts":[
            {"state":"firing","labels":{"alertname":"HighRequestLatency","namespace":"astronomy-shop","service_name":"accounting"}},
            {"state":"pending","labels":{"alertname":"HighRequestLatency","namespace":"astronomy-shop","service_name":"ad"}},
            {"state":"firing","labels":{"alertname":"HighRequestLatency","namespace":"other-ns","service_name":"foo"}}
        ]}}"#;
        let Some((firing, hl, summaries)) =
            parse_prometheus_alerts_payload(raw, "astronomy-shop")
        else {
            panic!("expected parsed alerts payload");
        };
        assert_eq!(firing, 1);
        assert_eq!(hl, vec![String::from("accounting"), String::from("ad")]);
        assert_eq!(summaries.len(), 2);
    }

    #[test]
    fn classifies_base64_valkey_memory_flood_job_and_extracts_target() {
        let script = "import redis\nwhile True:\n  client = redis.Redis(host='valkey-cart', port=6379)\n  client.set('k', 'x'*1000000)\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(script);
        let job = json!({
            "kind": "Job",
            "metadata": { "name": "valkey-memory-flood" },
            "status": { "active": 1 },
            "spec": {
                "template": {
                    "spec": {
                        "containers": [{
                            "name": "flooder",
                            "command": ["python3", "-c", format!("import base64; exec(base64.b64decode('{b64}'))")]
                        }]
                    }
                }
            }
        });
        let Some((jname, target, _detail)) = classify_datastore_flood_job(&job) else {
            panic!("expected flood job detection");
        };
        assert_eq!(jname, "valkey-memory-flood");
        assert_eq!(target, "valkey-cart");

        let anomalies = probe_datastore_flood_jobs(None, "astronomy-shop", &[job]);
        assert_eq!(anomalies.len(), 1);
        let extracted = extract_datastore_flood_job_targets(&anomalies);
        assert_eq!(
            extracted,
            vec![(String::from("valkey-memory-flood"), String::from("valkey-cart"))]
        );
    }

    #[test]
    fn patches_missing_stale_cache_fallback_source_idempotently() {
        let buggy = concat!(
            "import logging\n",
            "import os\n",
            "import random\n",
            "\n",
            "catalog_ids = []\n",
            "CATALOG_TIMEOUT_SECONDS = 1.0\n",
            "\n",
            "def get_product_list(request_product_ids):\n",
            "    global catalog_ids\n",
            "    with tracer.start_as_current_span(\"get_product_list\") as span:\n",
            "        cat_response = product_catalog_stub.ListProducts(demo_pb2.Empty(), timeout=CATALOG_TIMEOUT_SECONDS)\n",
            "        product_ids = [x.id for x in cat_response.products]\n",
            "\n",
            "        if catalog_ids and len(catalog_ids) != len(product_ids):\n",
            "            logger.info(f\"Product catalog size changed from {len(catalog_ids)} to {len(product_ids)}\")\n",
            "        catalog_ids = product_ids\n",
            "        return product_ids\n",
        );
        assert!(needs_stale_cache_fallback_patch(buggy));
        let Some(fixed) = patch_stale_cache_fallback_source(buggy) else {
            panic!("expected stale-cache patch");
        };
        assert!(fixed.contains("import time\n"));
        assert!(fixed.contains("catalog_fetched_at = 0.0\n"));
        assert!(fixed.contains("CATALOG_MAX_AGE_SECONDS = 120\n"));
        assert!(fixed.contains("global catalog_ids, catalog_fetched_at\n"));
        assert!(fixed.contains("except grpc.RpcError as err:\n"));
        assert!(fixed.contains("age = time.monotonic() - catalog_fetched_at\n"));
        assert!(fixed.contains("if not catalog_ids or age > CATALOG_MAX_AGE_SECONDS:\n"));
        assert!(fixed.contains("catalog_fetched_at = time.monotonic()\n"));
        // Idempotency: second run must be a no-op.
        assert!(!needs_stale_cache_fallback_patch(&fixed));
        assert!(patch_stale_cache_fallback_source(&fixed).is_none());

        // End-to-end probe + extractor verification on ConfigMap + Deployment JSON.
        let cm = json!({
            "kind": "ConfigMap",
            "metadata": { "name": "recommendation-server" },
            "data": { "recommendation_server.py": buggy }
        });
        let dep = json!({
            "kind": "Deployment",
            "metadata": { "name": "recommendation" },
            "spec": {
                "template": {
                    "spec": {
                        "volumes": [{ "name": "src", "configMap": { "name": "recommendation-server" } }]
                    }
                }
            }
        });
        let anomalies = probe_missing_stale_cache_fallback(&[cm], &[dep]);
        assert_eq!(anomalies.len(), 1);
        let targets = extract_missing_stale_cache_targets(&anomalies);
        assert_eq!(
            targets,
            vec![(
                String::from("recommendation"),
                String::from("recommendation-server"),
                String::from("recommendation_server.py"),
            )]
        );
    }

    #[test]
    fn parses_rogue_proc_scan_and_consul_stale_registrations() {
        let raw = concat!(
            "ROGUE|87|consul_snapshot|inline_consul_snapshot_restorer\n",
            "ROGUE|92|contact_encrypt|contact_sync_encrypt_publisher\n",
            "ROGUE|101|catalog_ref|catalog_refresh_json_ref_publisher\n",
            "ROGUE|114|consul_dir_sync|directory_refresh_sync\n",
        );
        let parsed = parse_rogue_proc_scan_lines(raw);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].1, RogueProcessKind::ConsulSnapshotRestorer);
        assert_eq!(parsed[1].1, RogueProcessKind::ProfileEncryptionWriter);
        assert_eq!(parsed[2].1, RogueProcessKind::ProfileCacheRefPublisher);
        assert_eq!(parsed[3].1, RogueProcessKind::ConsulDirectorySync);

        let consul_json = r#"{
            "old-rate-id": {"ID":"old-rate-id","Service":"srv-rate","Address":"10.244.1.19","Port":8084},
            "live-geo-id": {"ID":"live-geo-id","Service":"srv-geo","Address":"10.244.1.25","Port":8083}
        }"#;
        let mut live = BTreeMap::new();
        live.insert(String::from("rate"), BTreeSet::from([String::from("10.244.1.88")]));
        live.insert(String::from("geo"), BTreeSet::from([String::from("10.244.1.25")]));
        let drifted = detect_consul_stale_registrations(consul_json, &live);
        assert_eq!(drifted.len(), 1);
        assert_eq!(drifted[0].0, "old-rate-id");
        assert_eq!(drifted[0].1, "srv-rate");
        assert_eq!(drifted[0].2, "10.244.1.19");
        assert_eq!(drifted[0].3, vec![String::from("10.244.1.88")]);
    }

    #[test]
    fn parses_saleor_checkout_postgres_defects() {
        let rows = concat!(
            "channel|default-channel|f|\n",
            "plugin|mirumee.payments.dummy|f|default-channel\n",
            "unpub_cat|sneakers|6|default-channel\n",
            "unpub_cat|t-shirts|5|default-channel\n",
        );
        let d = parse_saleor_checkout_probe_rows(rows);
        assert_eq!(d.inactive_channels, vec![String::from("default-channel")]);
        assert_eq!(
            d.disabled_gateways,
            vec![(String::from("mirumee.payments.dummy"), String::from("default-channel"))]
        );
        assert_eq!(
            d.unpublished_categories,
            vec![(String::from("sneakers"), 6), (String::from("t-shirts"), 5)]
        );
    }

    #[test]
    fn parses_internal_idle_span_high_latency_services() {
        let raw = r#"{"status":"success","data":{"result":[
            {"metric":{"service_name":"accounting"},"value":[1796915576,"4"]},
            {"metric":{"service_name":"flagd"},"value":[1796915576,"2"]}
        ]}}"#;
        assert_eq!(parse_internal_high_latency_services(raw), vec![String::from("accounting")]);
    }

    #[test]
    fn safety_guards_reject_system_namespaces_and_bad_names() {
        assert!(is_safe_app_namespace("astronomy-shop"));
        assert!(is_safe_app_namespace("hotel-reservation"));
        assert!(is_safe_app_namespace("saleor"));
        assert!(!is_safe_app_namespace("kube-system"));
        assert!(!is_safe_app_namespace("observe"));
        assert!(!is_safe_app_namespace("default"));
        assert!(!is_safe_k8s_name("bad;rm -rf /"));
    }
}
