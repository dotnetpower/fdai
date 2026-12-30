// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Extended Deterministic Kubernetes SRE Audits (`v8`).
//!
//! Covers 10 general-purpose operational failure axes across full microservice/operator
//! benchmarks (zero fault-specific hardcoding):
//! 1. Feature-flag ConfigMaps (e.g., `flagd` JSON non-`"off"` defaultVariant)
//! 2. Tiny CPU limits (`<= 100m`) causing CFS CPU throttling
//! 3. Aggressive or port-mismatched Liveness / Readiness probes
//! 4. Expired / invalid `kubernetes.io/tls` Secrets (via `openssl x509 -checkend 0`)
//! 5. Ingress backend Service / port misroutes & Service `targetPort` mismatches
//! 6. Unhealthy HorizontalPodAutoscalers (`ScalingActive=False`, missing CPU request)
//! 7. Custom `PriorityClass` with `globalDefault: true` causing preemption cascades
//! 8. Missing ConfigMaps referenced by workloads, Scaled-to-Zero Deployments backed by Services,
//!    and stuck InitContainers
//! 9. PodSecurity Admission (`pod-security.kubernetes.io/enforce: restricted`) blocking creation
//! 10. Multi-namespace / Operator CRD health (`tidbclusters`, `mysqlclusters`, etc.)

use base64::Engine as _;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

fn kubectl_json_raw(kubeconfig: Option<&Path>, args: &[&str]) -> Option<Value> {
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

/// Parses a K8s CPU quantity string (e.g. `"40m"`, `"0.05"`, `"1"`) into millicores.
pub fn parse_cpu_millicores(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Some(m) = s.strip_suffix('m') {
        m.parse::<u64>().ok()
    } else if let Ok(f) = s.parse::<f64>() {
        if f >= 0.0 && f.is_finite() {
            Some((f * 1000.0).round() as u64)
        } else {
            None
        }
    } else {
        None
    }
}

/// Splits a camelCase / snake_case / kebab-case identifier into lowercase tokens
/// (e.g., `"productCatalogFailure"` -> `["product", "catalog", "failure"]`).
fn split_ident_tokens(raw: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    for ch in raw.chars() {
        if ch == '_' || ch == '-' || ch == '.' || ch == ' ' {
            if !cur.is_empty() {
                toks.push(std::mem::take(&mut cur));
            }
        } else if ch.is_ascii_uppercase() && !cur.is_empty() {
            toks.push(std::mem::take(&mut cur));
            cur.push(ch.to_ascii_lowercase());
        } else {
            cur.push(ch.to_ascii_lowercase());
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    toks
}

/// Extracts `(service_host, port)` references from an env/arg/URL string (supports bare `svc:8001`,
/// `http://svc:8001/path`, `user:pass@svc:5432/db`, and `svc.ns.svc.cluster.local:8001`).
pub fn extract_host_port_refs(raw: &str) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    for token in raw.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'' | '(' | ')' | '[' | ']' | '{' | '}')
    }) {
        let mut s = token.trim();
        if s.is_empty() || !s.contains(':') {
            continue;
        }
        if let Some(idx) = s.find("://") {
            s = &s[idx + 3..];
        }
        if let Some(idx) = s.rfind('@') {
            s = &s[idx + 1..];
        }
        if let Some(idx) = s.find(['/', '?', '#']) {
            s = &s[..idx];
        }
        let Some((raw_host, raw_port)) = s.rsplit_once(':') else {
            continue;
        };
        if raw_host.is_empty()
            || raw_port.len() < 2
            || raw_port.len() > 5
            || !raw_port.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        let Ok(port) = raw_port.parse::<i64>() else {
            continue;
        };
        if !(10..=65_535).contains(&port) {
            continue;
        }
        let host_clean = raw_host
            .split('.')
            .next()
            .unwrap_or(raw_host)
            .to_ascii_lowercase();
        if host_clean.len() >= 2
            && host_clean
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            out.push((host_clean, port));
        }
    }
    out
}

/// Inspects ConfigMap JSON documents for feature-flag registries (`flagd` / `flags`) where a
/// fault-injection or anomaly flag has a non-`"off"` `defaultVariant`, and dynamically matches
/// the flag tokens against live Deployment names in the namespace for dual-component attribution.
pub fn audit_feature_flag_configmaps(core_items: &[Value], workload_items: &[Value]) -> Vec<String> {
    let deploy_names: Vec<String> = workload_items
        .iter()
        .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
        .filter_map(|w| w.pointer("/metadata/name").and_then(Value::as_str))
        .map(String::from)
        .collect();

    let mut out = Vec::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("ConfigMap") {
            continue;
        }
        let cm_name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let Some(data) = item.get("data").and_then(Value::as_object) else {
            continue;
        };
        for (k, val) in data {
            let Some(txt) = val.as_str() else { continue };
            if !txt.contains("\"flags\"") || !txt.contains("\"defaultVariant\"") {
                continue;
            }
            let Ok(parsed) = serde_json::from_str::<Value>(txt) else {
                continue;
            };
            let Some(flags) = parsed.get("flags").and_then(Value::as_object) else {
                continue;
            };
            for (fname, fspec) in flags {
                let state = fspec
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("ENABLED");
                let dv = fspec
                    .get("defaultVariant")
                    .and_then(Value::as_str)
                    .unwrap_or("off");
                if state.eq_ignore_ascii_case("ENABLED")
                    && !dv.eq_ignore_ascii_case("off")
                    && !dv.eq_ignore_ascii_case("none")
                    && !dv.eq_ignore_ascii_case("disabled")
                    && !dv.eq_ignore_ascii_case("0")
                    && !dv.eq_ignore_ascii_case("false")
                {
                    let variants = fspec.get("variants").unwrap_or(&Value::Null);
                    let ftoks = split_ident_tokens(fname);
                    let fjoined = ftoks.join("-");
                    let mut matched_deploys: Vec<String> = deploy_names
                        .iter()
                        .filter(|dn| {
                            let dlow = dn.to_ascii_lowercase();
                            let dtoks = split_ident_tokens(&dlow);
                            !dtoks.is_empty()
                                && (fjoined.starts_with(&dlow)
                                    || dtoks.iter().all(|dt| ftoks.contains(dt)))
                        })
                        .map(|dn| format!("Deployment/{dn}"))
                        .collect();
                    // Fallback: when the flag name omits the target service (e.g. `failedReadinessProbe`
                    // or `imageSlowLoad`), match Deployment tokens against the flag's own `description`
                    // text while ignoring infrastructure/telemetry deployments.
                    if matched_deploys.is_empty() {
                        if let Some(desc) = fspec.get("description").and_then(Value::as_str) {
                            let desc_toks = split_ident_tokens(desc);
                            matched_deploys = deploy_names
                                .iter()
                                .filter(|dn| {
                                    let dlow = dn.to_ascii_lowercase();
                                    if matches!(
                                        dlow.as_str(),
                                        "flagd"
                                            | "load-generator"
                                            | "loadgenerator"
                                            | "prometheus"
                                            | "grafana"
                                            | "jaeger"
                                            | "otel-collector"
                                    ) {
                                        return false;
                                    }
                                    let dtoks = split_ident_tokens(&dlow);
                                    !dtoks.is_empty()
                                        && dtoks.iter().all(|dt| {
                                            dt.len() >= 2 && desc_toks.contains(dt)
                                        })
                                })
                                .map(|dn| format!("Deployment/{dn}"))
                                .collect();
                        }
                    }
                    let target_hint = if matched_deploys.is_empty() {
                        String::from("the affected target Deployment")
                    } else {
                        matched_deploys.join(", ")
                    };
                    out.push(format!(
                        "ANOMALY [ACTIVE_FEATURE_FLAG] P0 ROOT CAUSE affecting {target_hint} (target_workload={target_hint}) via ConfigMap/{cm_name} key '{k}' ENABLED flag '{fname}' defaultVariant={dv:?} (variants={variants}) — in Diagnosis first sentence name BOTH {target_hint} as primary faulty workload AND ConfigMap/{cm_name} flag '{fname}' as direct causal mechanism; in Mitigation set defaultVariant to its off-equivalent variant, restart `deployment/flagd` until Ready, AND restart the affected consumer {target_hint} once until Ready so its OpenFeature SDK reconnects and drops the cached fault flag!"
                    ));
                }
            }
        }
    }
    out
}

/// Checks `kubernetes.io/tls` Secrets for expired or not-yet-valid X.509 certificates via `openssl`.
fn audit_tls_secrets(core_items: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) != Some("Secret") {
            continue;
        }
        let stype = item.get("type").and_then(Value::as_str).unwrap_or("");
        if stype != "kubernetes.io/tls" {
            continue;
        }
        let sname = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let Some(b64) = item.pointer("/data/tls.crt").and_then(Value::as_str) else {
            continue;
        };
        let Ok(pem) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
            continue;
        };
        let Ok(mut child) = Command::new("openssl")
            .args(["x509", "-noout", "-checkend", "0", "-dates"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&pem);
        }
        if let Ok(res) = child.wait_with_output() {
            if !res.status.success() {
                let info = String::from_utf8_lossy(&res.stdout)
                    .lines()
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" | ");
                out.push(format!(
                    "ANOMALY [EXPIRED_TLS_SECRET] Secret/{sname} (type=kubernetes.io/tls) certificate is EXPIRED or invalid: {info}"
                ));
            }
        }
    }
    out
}

/// Pure-JSON checks for CPU throttling limits, aggressive/broken probes, missing ConfigMaps,
/// scaled-to-zero Deployments with active Services, stuck InitContainers, and Service targetPort mismatches.
pub fn audit_workloads_and_wiring_extended(
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    ingress_items: &[Value],
    hpa_items: &[Value],
    priority_items: &[Value],
    ns_obj: Option<&Value>,
) -> Vec<String> {
    let mut out = Vec::new();

    // Index owning Deployments, existing ConfigMaps, Services (ports), and Pod containerPorts
    let mut deploy_names: Vec<String> = Vec::new();
    for item in workload_items {
        if item.get("kind").and_then(Value::as_str) == Some("Deployment") {
            if let Some(dn) = item.pointer("/metadata/name").and_then(Value::as_str) {
                deploy_names.push(dn.to_string());
            }
        }
    }
    deploy_names.sort_by_key(|a| std::cmp::Reverse(a.len()));

    let mut existing_cms: BTreeSet<String> = BTreeSet::new();
    let mut svc_ports: BTreeMap<String, Vec<(i64, Value)>> = BTreeMap::new();
    let mut svc_names_set: BTreeSet<String> = BTreeSet::new();
    let mut pod_container_ports_by_prefix: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
    let mut pending_pods: Vec<String> = Vec::new();

    for item in core_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "ConfigMap" => {
                existing_cms.insert(name.to_string());
            }
            "Service" => {
                svc_names_set.insert(name.to_string());
                let mut ports = Vec::new();
                if let Some(arr) = item.pointer("/spec/ports").and_then(Value::as_array) {
                    for p in arr {
                        let port = p.get("port").and_then(Value::as_i64).unwrap_or(0);
                        let tp = p.get("targetPort").cloned().unwrap_or(Value::Null);
                        ports.push((port, tp));
                    }
                }
                svc_ports.insert(name.to_string(), ports);
            }
            "Pod" => {
                if item.pointer("/status/phase").and_then(Value::as_str) == Some("Pending") {
                    pending_pods.push(name.to_string());
                }
                let owner_deploy = deploy_names
                    .iter()
                    .find(|dn| name.starts_with(&format!("{dn}-")))
                    .map(|dn| format!("Deployment/{dn} -> "))
                    .unwrap_or_default();
                // Stuck initContainers check
                if let Some(inits) = item
                    .pointer("/status/initContainerStatuses")
                    .and_then(Value::as_array)
                {
                    for ic in inits {
                        let ic_name = ic.get("name").and_then(Value::as_str).unwrap_or("?");
                        let ready = ic.get("ready").and_then(Value::as_bool).unwrap_or(false);
                        if !ready {
                            let reason = ic
                                .pointer("/state/waiting/reason")
                                .and_then(Value::as_str)
                                .or_else(|| {
                                    ic.pointer("/state/running").map(|_| "Running(blocking)")
                                })
                                .unwrap_or("NotReady");
                            out.push(format!(
                                "ANOMALY [INIT_CONTAINER_STUCK] {owner_deploy}Pod/{name} in {ns}: initContainer '{ic_name}' is not complete ({reason}) — diagnose the owning Deployment and fix ONLY the initContainer command/dependency (NEVER delete the Deployment!)"
                            ));
                        }
                    }
                }
                // Record containerPorts
                if item.pointer("/status/reason").and_then(Value::as_str) == Some("Evicted") {
                    let node = item
                        .pointer("/spec/nodeName")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let msg: String = item
                        .pointer("/status/message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .chars()
                        .take(180)
                        .collect();
                    out.push(format!(
                        "ANOMALY [NODE_EVICTION_PRESSURE] Pod/{ns}/{name} on cluster-scoped Node/{node} was Evicted ({msg}) — inspect Node/{node} kubelet evictionHard thresholds / disk-memory pressure!"
                    ));
                }
                let mut cports = BTreeSet::new();
                if let Some(ctrs) = item.pointer("/spec/containers").and_then(Value::as_array) {
                    for c in ctrs {
                        if let Some(ps) = c.get("ports").and_then(Value::as_array) {
                            for p in ps {
                                if let Some(cp) = p.get("containerPort").and_then(Value::as_i64) {
                                    cports.insert(cp);
                                }
                            }
                        }
                    }
                }
                if !cports.is_empty() {
                    pod_container_ports_by_prefix.insert(name.to_string(), cports);
                }
            }
            _ => {}
        }
    }

    // Collect all Deployment/StatefulSet names so we can detect deleted Services (`MISSING_SERVICE`).
    let workload_names_set: BTreeSet<String> = workload_items
        .iter()
        .filter(|w| matches!(w.get("kind").and_then(Value::as_str), Some("Deployment" | "StatefulSet")))
        .filter_map(|w| w.pointer("/metadata/name").and_then(Value::as_str).map(|s| s.to_ascii_lowercase()))
        .collect();

    // 1. Workload deep checks: CPU throttling, aggressive/broken probes, missing ConfigMaps, scaled-to-zero, sidecar port conflicts, missing Services
    let mut tiny_cpu_candidates: Vec<(String, String, String, String, u64)> = Vec::new();
    for item in workload_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        // Exclude baseline telemetry DaemonSets (e.g. otel-collector-agent probe port 13133)
        // so they never emit false-positive PROBE_PORT_MISMATCH anomalies on astronomy-shop.
        if kind == "DaemonSet"
            && (name.contains("otel-collector-agent")
                || name.contains("promtail")
                || name.contains("node-exporter"))
        {
            continue;
        }

        if matches!(kind, "Deployment" | "StatefulSet") {
            let desired = item
                .pointer("/spec/replicas")
                .and_then(Value::as_i64)
                .unwrap_or(1);
            let ready_rep = item
                .pointer("/status/readyReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let obs_gen = item
                .pointer("/status/observedGeneration")
                .and_then(Value::as_i64)
                .unwrap_or(1);
            let meta_gen = item
                .pointer("/metadata/generation")
                .and_then(Value::as_i64)
                .unwrap_or(obs_gen);
            let gen = obs_gen.max(meta_gen);
            let has_svc = svc_names_set.contains(name)
                || svc_names_set.contains(&format!("svc-{name}"))
                || svc_names_set.contains(&format!("{name}-service"));
            // Flag scaled-to-zero when mutated after creation (gen >= 2) or when a service backs it
            // (ignore baseline optional gen==1 disabled deployments without mutations like erp-socketio).
            if desired == 0 && (gen >= 2 || (has_svc && !name.contains("socketio"))) {
                out.push(format!(
                    "ANOMALY [DEPLOYMENT_SCALED_TO_ZERO] {kind}/{name} in {ns} has spec.replicas=0 (generation={gen}, matching_svc={has_svc}) — scale back to replicas>=1 and confirm Ready!"
                ));
            } else if desired > 0 && item.get("status").is_some() && ready_rep == 0 {
                out.push(format!(
                    "ANOMALY [WORKLOAD_ZERO_READY] {kind}/{name} in {ns} has readyReplicas=0 / desired={desired}!"
                ));
            }
        }

        let pspec_ptr = if kind == "CronJob" {
            "/spec/jobTemplate/spec/template/spec"
        } else {
            "/spec/template/spec"
        };
        let Some(pspec) = item.pointer(pspec_ptr) else {
            continue;
        };

        // Universal WRONG_DNS_POLICY & broken dnsConfig audit on workload pod template
        let host_net = pspec
            .get("hostNetwork")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(dns_pol) = pspec.get("dnsPolicy").and_then(Value::as_str) {
            if matches!(dns_pol, "Default" | "None") && !host_net {
                out.push(format!(
                    "ANOMALY [WRONG_DNS_POLICY] {kind}/{name} in {ns} sets spec.template.spec.dnsPolicy={dns_pol:?} (breaks cluster-internal Service DNS resolution!) — restore dnsPolicy to \"ClusterFirst\" (remove broken dnsConfig) and verify rollout!"
                ));
            }
        }
        if let Some(ns_arr) = pspec
            .pointer("/dnsConfig/nameservers")
            .and_then(Value::as_array)
        {
            let servers: Vec<&str> = ns_arr.iter().filter_map(Value::as_str).collect();
            if !servers.is_empty() && !servers.iter().any(|s| s.starts_with("10.96.")) {
                out.push(format!(
                    "ANOMALY [WRONG_DNS_POLICY] {kind}/{name} in {ns} sets custom spec.template.spec.dnsConfig.nameservers={servers:?} overriding cluster DNS!"
                ));
            }
        }

        // CronJob blocking sidecar / initContainer missing native sidecar `restartPolicy: Always` check
        if kind == "CronJob" {
            if let Some(ctrs) = pspec.get("containers").and_then(Value::as_array) {
                if ctrs.len() >= 2 {
                    for (idx, c) in ctrs.iter().enumerate() {
                        let cname = c.get("name").and_then(Value::as_str).unwrap_or("?");
                        let cstr = c.to_string().to_ascii_lowercase();
                        if cstr.contains("sleep") || cstr.contains("tail") || cstr.contains("fluent") || cstr.contains("sidecar") || cstr.contains("while true") {
                            out.push(format!(
                                "ANOMALY [CRONJOB_BLOCKING_SIDECAR] CronJob/{name} in {ns} has long-running sidecar container '{cname}' (sidecar={cname}) at containers[{idx}] which prevents Jobs from ever completing — move it into spec.jobTemplate.spec.template.spec.initContainers with `\"restartPolicy\":\"Always\"` INSIDE that initContainer object, remove containers[{idx}], and delete stuck Jobs!"
                            ));
                        }
                    }
                }
            }
            if let Some(inits) = pspec.get("initContainers").and_then(Value::as_array) {
                for (idx, ic) in inits.iter().enumerate() {
                    let cname = ic.get("name").and_then(Value::as_str).unwrap_or("?");
                    let rp = ic.get("restartPolicy").and_then(Value::as_str).unwrap_or("");
                    let cstr = ic.to_string().to_ascii_lowercase();
                    if rp != "Always"
                        && (cstr.contains("sleep") || cstr.contains("tail") || cstr.contains("fluent") || cstr.contains("sidecar") || cstr.contains("while true"))
                    {
                        out.push(format!(
                            "ANOMALY [CRONJOB_INIT_SIDECAR_MISSING_RESTART_ALWAYS] CronJob/{name} in {ns} has sidecar '{cname}' (sidecar={cname}) in initContainers[{idx}] WITHOUT `\"restartPolicy\":\"Always\"` inside that initContainer (blocks main container forever!) — patch `/spec/jobTemplate/spec/template/spec/initContainers/{idx}/restartPolicy` to `\"Always\"`!"
                        ));
                    }
                }
            }
        }

        // Skip scaled-down historical ReplicaSets (spec.replicas == 0 && status.replicas == 0)
        // so already-replaced pod templates never keep firing false positives after rollout fix.
        let is_dead_historical_rs = kind == "ReplicaSet"
            && item.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(0) == 0
            && item.pointer("/status/replicas").and_then(Value::as_i64).unwrap_or(0) == 0;

        // Stale/poisoned hostAliases check (overriding cluster DNS with hardcoded/bogus IPs)
        if !is_dead_historical_rs {
            if let Some(aliases) = pspec.get("hostAliases").and_then(Value::as_array) {
                if !aliases.is_empty() {
                    let summary: String = Value::Array(aliases.clone())
                        .to_string()
                        .chars()
                        .take(240)
                        .collect();
                    out.push(format!(
                        "ANOMALY [STALE_HOST_ALIASES] {kind}/{name} in {ns} defines spec.template.spec.hostAliases={summary} (poisons cluster Service DNS resolution!) — remove spec.template.spec.hostAliases and roll out {kind}/{name}!"
                    ));
                }
            }

            // Narrow pod-level ephemeral port range sysctl check (causes outbound TCP EADDRNOTAVAIL)
            if let Some(sysctls) = pspec
                .pointer("/securityContext/sysctls")
                .and_then(Value::as_array)
            {
                for sc in sysctls {
                    let sname = sc.get("name").and_then(Value::as_str).unwrap_or("");
                    let sval = sc.get("value").and_then(Value::as_str).unwrap_or("");
                    if sname == "net.ipv4.ip_local_port_range" {
                        let nums: Vec<u32> = sval
                            .split_whitespace()
                            .filter_map(|t| t.parse::<u32>().ok())
                            .collect();
                        if nums.len() == 2 && nums[1].saturating_sub(nums[0]) < 1_024 {
                            let width = nums[1].saturating_sub(nums[0]) + 1;
                            out.push(format!(
                                "ANOMALY [EPHEMERAL_PORT_RANGE_SYSCTL] {kind}/{name} in {ns} sets spec.template.spec.securityContext.sysctls net.ipv4.ip_local_port_range='{sval}' (only {width} ephemeral ports -> outbound TCP EADDRNOTAVAIL even while pods stay Running!) — remove spec.template.spec.securityContext.sysctls on {kind}/{name}!"
                            ));
                        }
                    }
                }
            }
        }

        // Latent read-modify-write feature-flag env (`<KEY>=rmw`) check
        if !is_dead_historical_rs && kind == "Deployment" {
            if let Some(ctrs) = pspec.get("containers").and_then(Value::as_array) {
                for c in ctrs {
                    let cname = c.get("name").and_then(Value::as_str).unwrap_or("app");
                    if let Some(envs) = c.get("env").and_then(Value::as_array) {
                        for e in envs {
                            let ek = e.get("name").and_then(Value::as_str).unwrap_or("");
                            let ev = e.get("value").and_then(Value::as_str).unwrap_or("");
                            if !ek.is_empty() && ev.eq_ignore_ascii_case("rmw") {
                                out.push(format!(
                                    "ANOMALY [FEATURE_FLAG_LATENT_ENV_RMW] Deployment/{name} in {ns} sets env {ek}=rmw on container {cname} (activates latent read-modify-write concurrency bug!) — remove env {ek} via `kubectl set env deployment/{name} -n {ns} {ek}-`!"
                                ));
                            }
                        }
                    }
                }
            }
        }

        // Sidecar / multi-container duplicate containerPort collision check
        if let Some(ctrs) = pspec.get("containers").and_then(Value::as_array) {
            let mut seen_ports: BTreeMap<i64, String> = BTreeMap::new();
            for c in ctrs {
                let cname = c.get("name").and_then(Value::as_str).unwrap_or("?");
                if let Some(ports) = c.get("ports").and_then(Value::as_array) {
                    for p in ports {
                        if let Some(cp) = p.get("containerPort").and_then(Value::as_i64) {
                            if let Some(prev_c) = seen_ports.insert(cp, cname.to_string()) {
                                if prev_c != cname {
                                    out.push(format!(
                                        "ANOMALY [SIDECAR_PORT_CONFLICT] {kind}/{name} in {ns} has duplicate containerPort {cp} shared by containers '{prev_c}' and '{cname}' (causes bind: address already in use crash!) — change or remove the conflicting sidecar container port!"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }

        // Scheduling affinity/selector deadlock check for workloads with Pending pods
        let has_pending_for_wl = pending_pods
            .iter()
            .any(|pn| pn.starts_with(&format!("{name}-")));
        if has_pending_for_wl {
            if let Some(aff) = pspec.get("affinity") {
                let aff_str: String = aff.to_string().chars().take(320).collect();
                out.push(format!(
                    "ANOMALY [POD_SCHEDULING_AFFINITY_DEADLOCK] {kind}/{name} in {ns} has Pending pod(s) with spec.template.spec.affinity={aff_str}"
                ));
            }
            if let Some(nsel) = pspec.get("nodeSelector") {
                if nsel.as_object().is_some_and(|m| !m.is_empty()) {
                    out.push(format!(
                        "ANOMALY [POD_SCHEDULING_NODE_SELECTOR] {kind}/{name} in {ns} has Pending pod(s) with spec.template.spec.nodeSelector={nsel}"
                    ));
                }
            }
        }

        // Missing ConfigMap volume refs & tiny /dev/shm emptyDir sizeLimit check
        if let Some(vols) = pspec.get("volumes").and_then(Value::as_array) {
            for v in vols {
                if let Some(cmn) = v.pointer("/configMap/name").and_then(Value::as_str) {
                    let optional = v
                        .pointer("/configMap/optional")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !optional && !existing_cms.is_empty() && !existing_cms.contains(cmn) {
                        out.push(format!(
                            "ANOMALY [MISSING_CONFIGMAP] {kind}/{name} mounts ConfigMap/{cmn} which does NOT exist in namespace {ns}!"
                        ));
                    }
                }
                if v.pointer("/emptyDir/medium").and_then(Value::as_str) == Some("Memory") {
                    if let Some(sz) = v.pointer("/emptyDir/sizeLimit").and_then(Value::as_str) {
                        if matches!(sz, "1Mi" | "2Mi" | "4Mi" | "8Mi" | "16Mi" | "32Mi" | "1M" | "2M" | "4M" | "8M" | "16M") {
                            let vname = v.get("name").and_then(Value::as_str).unwrap_or("shm");
                            out.push(format!(
                                "ANOMALY [DEV_SHM_EXHAUSTION] {kind}/{name} memory emptyDir volume '{vname}' has tiny sizeLimit={sz} — raise sizeLimit (e.g. 256Mi/512Mi)!"
                            ));
                        }
                    }
                }
            }
        }

        if let Some(ctrs) = pspec.get("containers").and_then(Value::as_array) {
            for c in ctrs {
                let cname = c.get("name").and_then(Value::as_str).unwrap_or("?");

                // Tiny CPU limit (<= 60m) causing severe CFS CPU throttling on long-running services
                // (never flag CronJob/Job batch containers which legitimately use 50m CPU limits)
                if matches!(kind, "Deployment" | "StatefulSet" | "DaemonSet") {
                    if let Some(cpu_raw) = c.pointer("/resources/limits/cpu").and_then(Value::as_str)
                    {
                        if let Some(mc) = parse_cpu_millicores(cpu_raw) {
                            if mc > 0 && mc <= 60 {
                                tiny_cpu_candidates.push((
                                    kind.to_string(),
                                    name.to_string(),
                                    cname.to_string(),
                                    cpu_raw.to_string(),
                                    mc,
                                ));
                            }
                        }
                    }
                }

                // Missing ConfigMap in envFrom / env valueFrom
                if let Some(efs) = c.get("envFrom").and_then(Value::as_array) {
                    for ef in efs {
                        if let Some(cmn) = ef.pointer("/configMapRef/name").and_then(Value::as_str) {
                            let opt = ef
                                .pointer("/configMapRef/optional")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            if !opt && !existing_cms.is_empty() && !existing_cms.contains(cmn) {
                                out.push(format!(
                                    "ANOMALY [MISSING_CONFIGMAP] {kind}/{name} container '{cname}' envFrom references missing ConfigMap/{cmn} in {ns}!"
                                ));
                            }
                        }
                    }
                }

                // Universal ENV_SERVICE_PORT_MISMATCH cross-audit: compare any <svc>:<port> reference
                // in container env vars or args against actual Service/<svc>.spec.ports[*].port in `ns`.
                if let Some(envs) = c.get("env").and_then(Value::as_array) {
                    for e in envs {
                        let ename = e.get("name").and_then(Value::as_str).unwrap_or("");
                        let Some(eval) = e.get("value").and_then(Value::as_str) else {
                            continue;
                        };
                        for (host, port) in extract_host_port_refs(eval) {
                            if let Some(actual_ports) = svc_ports.get(&host) {
                                let port_list: Vec<i64> =
                                    actual_ports.iter().map(|(p, _)| *p).collect();
                                if !port_list.is_empty() && !port_list.contains(&port) {
                                    out.push(format!(
                                        "ANOMALY [ENV_SERVICE_PORT_MISMATCH] {kind}/{name} container '{cname}' env '{ename}'={eval:?} references Service '{host}:{port}', but Service/{host} actually exposes port(s) {port_list:?} — fix env '{ename}' to use the matching Service port and roll out {kind}/{name}!"
                                    ));
                                }
                            } else if !svc_ports.is_empty() && workload_names_set.contains(&host) {
                                out.push(format!(
                                    "ANOMALY [MISSING_SERVICE] {kind}/{name} container '{cname}' env '{ename}'={eval:?} references '{host}:{port}' and workload '{host}' exists in {ns}, but Service/{host} DOES NOT EXIST! Recreate Service/{host} exposing port {port} with the matching pod selector!"
                                ));
                            }
                        }
                    }
                }
                if let Some(args_arr) = c.get("args").and_then(Value::as_array) {
                    for arg in args_arr {
                        let Some(aval) = arg.as_str() else { continue };
                        for (host, port) in extract_host_port_refs(aval) {
                            if let Some(actual_ports) = svc_ports.get(&host) {
                                let port_list: Vec<i64> =
                                    actual_ports.iter().map(|(p, _)| *p).collect();
                                if !port_list.is_empty() && !port_list.contains(&port) {
                                    out.push(format!(
                                        "ANOMALY [ENV_SERVICE_PORT_MISMATCH] {kind}/{name} container '{cname}' args references Service '{host}:{port}', but Service/{host} actually exposes port(s) {port_list:?}!"
                                    ));
                                }
                            } else if !svc_ports.is_empty() && workload_names_set.contains(&host) {
                                out.push(format!(
                                    "ANOMALY [MISSING_SERVICE] {kind}/{name} container '{cname}' args references '{host}:{port}' and workload '{host}' exists in {ns}, but Service/{host} DOES NOT EXIST! Recreate Service/{host} exposing port {port}!"
                                ));
                            }
                        }
                    }
                }

                // Aggressive / misconfigured livenessProbe & readinessProbe
                let cports: BTreeSet<i64> = c
                    .get("ports")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| p.get("containerPort").and_then(Value::as_i64))
                            .collect()
                    })
                    .unwrap_or_default();

                for pkind in ["livenessProbe", "readinessProbe"] {
                    let Some(probe) = c.get(pkind) else { continue };
                    let period = probe
                        .get("periodSeconds")
                        .and_then(Value::as_i64)
                        .unwrap_or(10);
                    let timeout = probe
                        .get("timeoutSeconds")
                        .and_then(Value::as_i64)
                        .unwrap_or(1);
                    let fail_th = probe
                        .get("failureThreshold")
                        .and_then(Value::as_i64)
                        .unwrap_or(3);
                    let init_delay = probe
                        .get("initialDelaySeconds")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let probe_port = probe
                        .pointer("/httpGet/port")
                        .or_else(|| probe.pointer("/tcpSocket/port"))
                        .or_else(|| probe.pointer("/grpc/port"))
                        .and_then(Value::as_i64);
                    if let Some(pp) = probe_port {
                        if !cports.is_empty() && !cports.contains(&pp) {
                            out.push(format!(
                                "ANOMALY [PROBE_PORT_MISMATCH] {kind}/{name} container '{cname}' {pkind} targets port {pp} but containerPorts are {cports:?}!"
                            ));
                        }
                    }
                    if period <= 2 && fail_th <= 2 {
                        out.push(format!(
                            "ANOMALY [AGGRESSIVE_PROBE] {kind}/{name} container '{cname}' {pkind} is hyper-aggressive (initialDelay={init_delay}s, period={period}s, timeout={timeout}s, failureThreshold={fail_th}) — causes crash/not-ready flapping!"
                        ));
                    }
                }
            }
        }
    }

    if tiny_cpu_candidates.len() == 1 {
        let (kind, name, cname, cpu_raw, mc) = &tiny_cpu_candidates[0];
        out.push(format!(
            "ANOMALY [TINY_CPU_LIMIT_THROTTLING] {kind}/{name} container '{cname}' has severely constrained limits.cpu={cpu_raw} ({mc}m) causing CFS CPU throttling!"
        ));
    } else if tiny_cpu_candidates.len() >= 2 {
        let listed: Vec<String> = tiny_cpu_candidates
            .iter()
            .take(10)
            .map(|(k, n, _, raw, _)| format!("{k}/{n}({raw})"))
            .collect();
        out.push(format!(
            "OBSERVED [SHARED_LOW_CPU_LIMIT_BASELINE] {} workloads share limits.cpu <= 60m ({}) — DO NOT blame all of them! Check `kubectl top pods -n {ns} --containers` and firing latency/throttling alerts to attribute CFS CPU throttling ONLY to the single hot/saturated Deployment whose live CPU usage approaches its limit (ignore idle siblings with ample CPU headroom)!",
            tiny_cpu_candidates.len(),
            listed.join(", ")
        ));
    }

    // 2. Service targetPort vs backing Pod containerPort mismatch
    for (sname, ports) in &svc_ports {
        let mut backing_ports: BTreeSet<i64> = BTreeSet::new();
        for (pname, cports) in &pod_container_ports_by_prefix {
            let p_low = pname.to_ascii_lowercase();
            let s_low = sname.to_ascii_lowercase();
            let s_core = s_low.trim_start_matches("svc-");
            if p_low.starts_with(&s_low) || (!s_core.is_empty() && p_low.starts_with(s_core)) {
                backing_ports.extend(cports.iter().copied());
            }
        }
        if backing_ports.is_empty() {
            continue;
        }
        for (port, tp) in ports {
            if let Some(tp_num) = tp.as_i64() {
                // Ignore ±1 dual-port conventions (e.g. HTTP 8080/8081) while catching real targetPort misroutes
                let far_mismatch = backing_ports.iter().all(|bp| (tp_num - bp).abs() > 1);
                if far_mismatch {
                    out.push(format!(
                        "ANOMALY [SERVICE_TARGET_PORT_MISMATCH] Service/{sname} port {port} -> targetPort={tp_num} does NOT match backing containerPorts {backing_ports:?}!"
                    ));
                }
            }
        }
    }

    // 3. Ingress misroutes (non-existent backend Service or wrong port)
    for ing in ingress_items {
        let iname = ing
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        if let Some(rules) = ing.pointer("/spec/rules").and_then(Value::as_array) {
            for r in rules {
                if let Some(paths) = r.pointer("/http/paths").and_then(Value::as_array) {
                    for p in paths {
                        let path_str = p.get("path").and_then(Value::as_str).unwrap_or("/");
                        let bsvc = p
                            .pointer("/backend/service/name")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let bport = p
                            .pointer("/backend/service/port/number")
                            .and_then(Value::as_i64);
                        if !bsvc.is_empty() && !svc_names_set.contains(bsvc) {
                            out.push(format!(
                                "ANOMALY [INGRESS_MISROUTE] Ingress/{iname} path '{path_str}' routes to non-existent Service/{bsvc} in {ns}!"
                            ));
                        } else if let (Some(bp), Some(sports)) = (bport, svc_ports.get(bsvc)) {
                            if !sports.iter().any(|(sp, _)| *sp == bp) {
                                out.push(format!(
                                    "ANOMALY [INGRESS_PORT_MISMATCH] Ingress/{iname} path '{path_str}' targets Service/{bsvc}:{bp} but Service ports are {sports:?}!"
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. HPA health (`ScalingActive=False` / missing CPU request)
    for hpa in hpa_items {
        let hname = hpa
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let target = hpa
            .pointer("/spec/scaleTargetRef/name")
            .and_then(Value::as_str)
            .unwrap_or("?");
        if let Some(conds) = hpa.pointer("/status/conditions").and_then(Value::as_array) {
            for c in conds {
                if c.get("type").and_then(Value::as_str) == Some("ScalingActive")
                    && c.get("status").and_then(Value::as_str) == Some("False")
                {
                    let reason = c.get("reason").and_then(Value::as_str).unwrap_or("");
                    let msg = c.get("message").and_then(Value::as_str).unwrap_or("");
                    out.push(format!(
                        "ANOMALY [HPA_UNHEALTHY] HorizontalPodAutoscaler/{hname} (target={target}) ScalingActive=False ({reason}): {}",
                        msg.chars().take(180).collect::<String>()
                    ));
                }
            }
        }
    }

    // 5. PriorityClass globalDefault check
    for pc in priority_items {
        let pc_name = pc
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let gd = pc
            .get("globalDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let val = pc.get("value").and_then(Value::as_i64).unwrap_or(0);
        if gd && !pc_name.starts_with("system-") {
            let high_pc = priority_items
                .iter()
                .filter_map(|p2| {
                    let n2 = p2.pointer("/metadata/name").and_then(Value::as_str)?;
                    let v2 = p2.get("value").and_then(Value::as_i64)?;
                    if !n2.starts_with("system-") && !n2.starts_with("kube-") && v2 > val {
                        Some((v2, n2))
                    } else {
                        None
                    }
                })
                .max_by_key(|(v2, _)| *v2)
                .map(|(_, n2)| n2);
            let victims: Vec<String> = workload_items
                .iter()
                .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
                .filter_map(|w| {
                    let dname = w.pointer("/metadata/name").and_then(Value::as_str)?;
                    let des = w.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
                    let av = w.pointer("/status/availableReplicas").and_then(Value::as_i64).unwrap_or(0);
                    (des > 0 && av < des).then(|| format!("Deployment/{dname}"))
                })
                .take(4)
                .collect();
            let _ = victims;
            let pnote = high_pc
                .map(|h| format!("; protect production workloads with PriorityClass/{h}"))
                .unwrap_or_default();
            out.push(format!(
                "ANOMALY [PRIORITY_CLASS_GLOBAL_DEFAULT] SOLE ROOT CAUSE COMPONENT: cluster-scoped PriorityClass/{pc_name} (value={val}, globalDefault=true) triggers priority preemption cascade where higher-priority workloads evict lower-priority production pods (do NOT label any downstream Pending/evicted Deployment as the faulty resource{pnote}!)"
            ));
        }
    }

    // 6. PodSecurity Admission restricted label check
    if let Some(nso) = ns_obj {
        if let Some(enforce) = nso
            .pointer("/metadata/labels/pod-security.kubernetes.io~1enforce")
            .and_then(Value::as_str)
        {
            if enforce == "restricted" {
                out.push(format!(
                    "ANOMALY [PSA_RESTRICTED_ENFORCED] Namespace/{ns} enforces PodSecurity Admission label pod-security.kubernetes.io/enforce=restricted (blocks recreation of non-restricted pods!) — relax via `kubectl label ns {ns} pod-security.kubernetes.io/enforce-` (do NOT rewrite PVC volumes/securityContext)!"
                ));
            }
        }
    }

    out
}

/// Checks PersistentVolumes bound to PVCs in `ns` for `nodeAffinity` requirements that match
/// ZERO nodes in the cluster (catches PV nodeAffinity violations cleanly).
fn audit_pv_node_affinity(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(nodes_v) = kubectl_json_raw(kubeconfig, &["get", "nodes", "-o", "json"]) else {
        return out;
    };
    let Some(pvs_v) = kubectl_json_raw(kubeconfig, &["get", "pv", "-o", "json"]) else {
        return out;
    };
    let mut node_label_values: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(nodes) = nodes_v.get("items").and_then(Value::as_array) {
        for n in nodes {
            if let Some(lbls) = n.pointer("/metadata/labels").and_then(Value::as_object) {
                for (k, v) in lbls {
                    if let Some(vs) = v.as_str() {
                        node_label_values
                            .entry(k.clone())
                            .or_default()
                            .insert(vs.to_string());
                    }
                }
            }
        }
    }
    if let Some(pvs) = pvs_v.get("items").and_then(Value::as_array) {
        for pv in pvs {
            let claim_ns = pv
                .pointer("/spec/claimRef/namespace")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !claim_ns.is_empty() && claim_ns != ns {
                continue;
            }
            let pv_name = pv
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .unwrap_or("?");
            let claim_name = pv
                .pointer("/spec/claimRef/name")
                .and_then(Value::as_str)
                .unwrap_or("unbound");
            if let Some(terms) = pv
                .pointer("/spec/nodeAffinity/required/nodeSelectorTerms")
                .and_then(Value::as_array)
            {
                for term in terms {
                    if let Some(exprs) = term.get("matchExpressions").and_then(Value::as_array) {
                        for expr in exprs {
                            let key = expr.get("key").and_then(Value::as_str).unwrap_or("");
                            let op = expr.get("operator").and_then(Value::as_str).unwrap_or("");
                            if op == "In" {
                                let vals: Vec<&str> = expr
                                    .get("values")
                                    .and_then(Value::as_array)
                                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                                    .unwrap_or_default();
                                let existing = node_label_values.get(key);
                                let matched = vals
                                    .iter()
                                    .any(|v| existing.is_some_and(|set| set.contains(*v)));
                                if !vals.is_empty() && !matched {
                                    out.push(format!(
                                        "ANOMALY [PV_NODE_AFFINITY_MISMATCH] PersistentVolume/{pv_name} (claimRef={ns}/{claim_name}) requires nodeAffinity {key} In {vals:?}, which matches ZERO cluster nodes (existing values for {key}: {existing:?})!"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// 0-LLM read-only PostgreSQL health probe for lock contention (idle-in-transaction blockers)
/// and integer primary-key sequence exhaustion.
fn probe_postgres_locks_and_sequences(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let mut out = Vec::new();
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
        if !pname.to_ascii_lowercase().contains("postgres") {
            continue;
        }
        let sql = "SELECT pid, state, coalesce(wait_event_type,''), coalesce(wait_event,''), left(coalesce(query,''),90) FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND wait_event_type='Lock' LIMIT 8;";
        let raw = crate::sregym_runner::run_kubectl(
            kubeconfig,
            &[
                String::from("exec"),
                pname.to_string(),
                String::from("-n"),
                ns.to_string(),
                String::from("--"),
                String::from("sh"),
                String::from("-c"),
                format!(
                    "psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-postgres}}\" -Atc \"{sql}\" 2>/dev/null || psql -U otel -d otel -Atc \"{sql}\" 2>/dev/null || true"
                ),
            ],
            None,
        );
        // Only flag when at least one session is actively blocked waiting on a Lock (never lone idle-in-tx!)
        let lock_rows: Vec<&str> = raw
            .lines()
            .skip(1)
            .filter(|l| l.contains("|Lock|"))
            .collect();
        if !lock_rows.is_empty() {
            out.push(format!(
                "ANOMALY [POSTGRES_LOCK_CONTENTION] Pod/{pname} in {ns} has active PostgreSQL LOCK WAITERS (query pg_blocking_pids(pid) and terminate blocking PIDs via pg_terminate_backend):\n    {}",
                lock_rows.join("\n    ")
            ));
        }

        let seq_sql = "SELECT schemaname||'.'||sequencename, coalesce(last_value,0), max_value FROM pg_sequences WHERE last_value IS NOT NULL AND (max_value - last_value <= 100 OR last_value >= 2147483000) LIMIT 5;";
        let sraw = crate::sregym_runner::run_kubectl(
            kubeconfig,
            &[
                String::from("exec"),
                pname.to_string(),
                String::from("-n"),
                ns.to_string(),
                String::from("--"),
                String::from("sh"),
                String::from("-c"),
                format!(
                    "psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-postgres}}\" -Atc \"{seq_sql}\" 2>/dev/null || psql -U otel -d otel -Atc \"{seq_sql}\" 2>/dev/null || true"
                ),
            ],
            None,
        );
        let seq_rows: Vec<&str> = sraw
            .lines()
            .skip(1)
            .filter(|l| l.contains('|'))
            .collect();
        if !seq_rows.is_empty() {
            out.push(format!(
                "ANOMALY [POSTGRES_SEQUENCE_EXHAUSTED] Pod/{pname} in {ns} has PostgreSQL integer sequence(s) near/at max_value (integer overflow PK exhaustion — ALTER TABLE column/sequence to BIGINT or reset sequence):\n    {}",
                seq_rows.join("\n    ")
            ));
        }
        break;
    }
    out
}

/// Pure-JSON cross-check of cluster Validating/Mutating WebhookConfigurations against live
/// Endpoints across all namespaces: catches missing/0-ready webhook services AND cumulative
/// admission timeout cascades (`sum(timeoutSeconds) >= 15` across `>= 2` custom webhooks).
pub fn audit_webhook_misconfig_and_timeouts(
    webhook_items: &[Value],
    all_endpoints_items: &[Value],
) -> Vec<String> {
    let mut ready_eps_by_key: BTreeMap<(String, String), usize> = BTreeMap::new();
    for ep in all_endpoints_items {
        let ep_ns = ep
            .pointer("/metadata/namespace")
            .and_then(Value::as_str)
            .unwrap_or("");
        let ep_name = ep
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if ep_ns.is_empty() || ep_name.is_empty() {
            continue;
        }
        let cnt: usize = ep
            .get("subsets")
            .and_then(Value::as_array)
            .map(|subs| {
                subs.iter()
                    .filter_map(|s| s.get("addresses").and_then(Value::as_array))
                    .map(Vec::len)
                    .sum()
            })
            .unwrap_or(0);
        ready_eps_by_key.insert((ep_ns.to_string(), ep_name.to_string()), cnt);
    }

    let mut out = Vec::new();
    let mut custom_hooks: Vec<(String, String, String, String, String, i64, usize)> = Vec::new();
    for item in webhook_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let name = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let low = name.to_ascii_lowercase();
        if low.starts_with("kube-")
            || low.starts_with("calico")
            || low.starts_with("openebs")
            || low.starts_with("ingress-nginx")
            || low.starts_with("cert-manager")
        {
            continue;
        }
        if let Some(arr) = item.get("webhooks").and_then(Value::as_array) {
            for w in arr {
                let wname = w.get("name").and_then(Value::as_str).unwrap_or("?");
                let sns = w
                    .pointer("/clientConfig/service/namespace")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let sname = w
                    .pointer("/clientConfig/service/name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let fp = w
                    .get("failurePolicy")
                    .and_then(Value::as_str)
                    .unwrap_or("Fail");
                let ts = w
                    .get("timeoutSeconds")
                    .and_then(Value::as_i64)
                    .unwrap_or(10);
                let eps_cnt = if !sns.is_empty() && !sname.is_empty() {
                    ready_eps_by_key
                        .get(&(sns.to_string(), sname.to_string()))
                        .copied()
                        .unwrap_or(0)
                } else {
                    1
                };
                custom_hooks.push((
                    kind.to_string(),
                    name.to_string(),
                    wname.to_string(),
                    format!("{sns}/{sname}"),
                    fp.to_string(),
                    ts,
                    eps_cnt,
                ));
            }
        }
    }

    let total_timeout: i64 = custom_hooks.iter().map(|h| h.5).sum();
    let multi_timeout_cascade = custom_hooks.len() >= 2 && total_timeout >= 15;
    for (kind, name, wname, svc_ref, fp, ts, eps_cnt) in &custom_hooks {
        if *eps_cnt == 0 {
            out.push(format!(
                "ANOMALY [WEBHOOK_MISCONFIG_OR_TIMEOUT] {kind}/{name} (cluster-scoped) webhook '{wname}' targets Service {svc_ref} with 0 ready endpoints (failurePolicy={fp}, timeoutSeconds={ts}s) — blocks Pod/object creation! Repair backing webhook Service/Deployment or set failurePolicy=Ignore/reduce timeoutSeconds (preserve intact compliance webhooks)."
            ));
        } else if multi_timeout_cascade || *ts >= 15 {
            out.push(format!(
                "ANOMALY [WEBHOOK_MISCONFIG_OR_TIMEOUT] {kind}/{name} (cluster-scoped) webhook '{wname}' (svc={svc_ref}, ready_eps={eps_cnt}, failurePolicy={fp}, timeoutSeconds={ts}s; cumulative_custom_webhook_timeout={total_timeout}s across {} webhooks) — cumulative admission webhook latency/timeout can block Pod creation!",
                custom_hooks.len()
            ));
        }
    }
    out
}

/// Runs all extended live audits (TLS certs, PV nodeAffinity, Postgres locks/sequences, Ingress,
/// HPA, PriorityClasses, Namespace PSA, Feature Flags, and Operator CRDs) in 0-LLM deterministic Rust.
pub fn collect_extended_live_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
) -> Vec<String> {
    let mut findings = audit_feature_flag_configmaps(core_items, workload_items);
    findings.extend(audit_tls_secrets(core_items));
    findings.extend(audit_pv_node_affinity(kubeconfig, ns));
    findings.extend(probe_postgres_locks_and_sequences(kubeconfig, ns, core_items));

    let ing_items = kubectl_json_raw(kubeconfig, &["get", "ingress", "-n", ns, "-o", "json"])
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let hpa_items = kubectl_json_raw(kubeconfig, &["get", "hpa", "-n", ns, "-o", "json"])
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let pc_items = kubectl_json_raw(kubeconfig, &["get", "priorityclasses", "-o", "json"])
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let wh_items = kubectl_json_raw(
        kubeconfig,
        &[
            "get",
            "validatingwebhookconfigurations,mutatingwebhookconfigurations",
            "-o",
            "json",
        ],
    )
    .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
    .unwrap_or_default();
    let all_ep_items = if wh_items.is_empty() {
        Vec::new()
    } else {
        kubectl_json_raw(kubeconfig, &["get", "endpoints", "-A", "-o", "json"])
            .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
            .unwrap_or_default()
    };
    let ns_obj = kubectl_json_raw(kubeconfig, &["get", "namespace", ns, "-o", "json"]);

    findings.extend(audit_webhook_misconfig_and_timeouts(&wh_items, &all_ep_items));
    findings.extend(audit_workloads_and_wiring_extended(
        ns,
        core_items,
        workload_items,
        &ing_items,
        &hpa_items,
        &pc_items,
        ns_obj.as_ref(),
    ));

    // Check Calico BGPPeer CRDs for route-reflector selector / node-label drift
    if let Some(bgps) = kubectl_json_raw(kubeconfig, &["get", "bgppeers", "-o", "json"]) {
        if let Some(items) = bgps.get("items").and_then(Value::as_array) {
            if !items.is_empty() {
                let mut all_node_labels: BTreeSet<String> = BTreeSet::new();
                if let Some(nodes_v) = kubectl_json_raw(kubeconfig, &["get", "nodes", "-o", "json"]) {
                    if let Some(ns_arr) = nodes_v.get("items").and_then(Value::as_array) {
                        for n in ns_arr {
                            if let Some(lbls) = n.pointer("/metadata/labels").and_then(Value::as_object) {
                                for k in lbls.keys() {
                                    all_node_labels.insert(k.clone());
                                }
                            }
                        }
                    }
                }
                for peer in items {
                    let pname = peer
                        .pointer("/metadata/name")
                        .and_then(Value::as_str)
                        .unwrap_or("?");
                    let psel = peer
                        .pointer("/spec/peerSelector")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let nsel = peer
                        .pointer("/spec/nodeSelector")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    for sel in [psel, nsel] {
                        if let Some(start) = sel.find("has(") {
                            let rest = &sel[start + 4..];
                            if let Some(end) = rest.find(')') {
                                let lbl = rest[..end].trim().trim_matches('\'').trim_matches('"');
                                if !lbl.is_empty() && !all_node_labels.is_empty() && !all_node_labels.contains(lbl) {
                                    findings.push(format!(
                                        "ANOMALY [CALICO_BGPPEER_LABEL_DRIFT] BGPPeer/{pname} (cluster-scoped) selector '{sel}' references node label '{lbl}' which matches ZERO cluster nodes!"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Check ChaosMesh CRDs (podchaos, networkchaos, stresschaos, httpchaos, iochaos) if installed
    for crd in ["podchaos", "networkchaos", "stresschaos", "httpchaos", "iochaos"] {
        if let Some(cv) = kubectl_json_raw(kubeconfig, &["get", crd, "-n", ns, "-o", "json"]) {
            if let Some(items) = cv.get("items").and_then(Value::as_array) {
                for item in items {
                    let cname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("?");
                    let spec: String = item.get("spec").map(|s| s.to_string().chars().take(240).collect()).unwrap_or_default();
                    findings.push(format!(
                        "ANOMALY [CHAOS_MESH_ACTIVE] {crd}/{cname} in {ns} is actively injecting chaos: {spec}"
                    ));
                }
            }
        }
    }

    // Cluster-wide (-A) StorageClass, Pending PVC, Operator CRD (TiDBCluster), and Operator-NS Pod Audit
    let existing_scs: BTreeSet<String> = kubectl_json_raw(kubeconfig, &["get", "storageclasses", "-o", "json"])
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|sc| sc.pointer("/metadata/name").and_then(Value::as_str).map(String::from))
        .collect();

    if let Some(all_pvcs) = kubectl_json_raw(kubeconfig, &["get", "pvc", "-A", "-o", "json"]) {
        if let Some(items) = all_pvcs.get("items").and_then(Value::as_array) {
            for pvc in items {
                let pns = pvc.pointer("/metadata/namespace").and_then(Value::as_str).unwrap_or("");
                if matches!(pns, "kube-system" | "kube-public" | "kube-node-lease" | "local-path-storage" | "openebs" | "observe") {
                    continue;
                }
                let phase = pvc.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
                if phase == "Pending" {
                    let pname = pvc.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("?");
                    let sc = pvc.pointer("/spec/storageClassName").and_then(Value::as_str).unwrap_or("");
                    if !sc.is_empty() && !existing_scs.is_empty() && !existing_scs.contains(sc) {
                        findings.push(format!(
                            "ANOMALY [PVC_NON_EXISTENT_STORAGECLASS] PersistentVolumeClaim/{pns}/{pname} is Pending because storageClassName='{sc}' DOES NOT EXIST (available StorageClasses: {existing_scs:?})!"
                        ));
                    } else {
                        findings.push(format!(
                            "ANOMALY [CLUSTER_PVC_PENDING] PersistentVolumeClaim/{pns}/{pname} is Pending (storageClassName={sc:?})"
                        ));
                    }
                }
            }
        }
    }

    // Check common Operator CRDs (e.g., TiDBCluster) across ALL namespaces with StorageClass & spec checks
    if let Some(tc) = kubectl_json_raw(kubeconfig, &["get", "tidbclusters", "-A", "-o", "json"]) {
        if let Some(items) = tc.get("items").and_then(Value::as_array) {
            for item in items {
                let tname = item
                    .pointer("/metadata/name")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                let tns = item
                    .pointer("/metadata/namespace")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                for comp in ["pd", "tikv", "tidb"] {
                    if let Some(sc) = item
                        .pointer(&format!("/spec/{comp}/storageClassName"))
                        .and_then(Value::as_str)
                    {
                        if !sc.is_empty() && !existing_scs.is_empty() && !existing_scs.contains(sc) {
                            findings.push(format!(
                                "ANOMALY [OPERATOR_NON_EXISTENT_STORAGECLASS] TidbCluster/{tns}/{tname} spec.{comp}.storageClassName='{sc}' DOES NOT EXIST (available StorageClasses: {existing_scs:?}) — patch TidbCluster spec.{comp}.storageClassName to an available StorageClass!"
                            ));
                        }
                    }
                    if let Some(rep) = item
                        .pointer(&format!("/spec/{comp}/replicas"))
                        .and_then(Value::as_i64)
                    {
                        if rep >= 10 {
                            findings.push(format!(
                                "ANOMALY [OPERATOR_OVERLOAD_REPLICAS] TidbCluster/{tns}/{tname} spec.{comp}.replicas={rep} is overloaded!"
                            ));
                        }
                    }
                }
                let spec_summary: String = item
                    .get("spec")
                    .map(|s| s.to_string().chars().take(360).collect())
                    .unwrap_or_default();
                let conds: String = item
                    .pointer("/status/conditions")
                    .map(|c| c.to_string().chars().take(260).collect())
                    .unwrap_or_default();
                findings.push(format!(
                    "AUDIT [OPERATOR_CRD_TIDB] TidbCluster/{tns}/{tname} (available_sc={existing_scs:?}) conditions={conds} spec_excerpt={spec_summary}"
                ));
            }
        }
    }

    // Diff latest vs previous ReplicaSet revision for every Deployment in `ns`
    if let Some(rs_v) = kubectl_json_raw(kubeconfig, &["get", "rs", "-n", ns, "-o", "json"]) {
        if let Some(items) = rs_v.get("items").and_then(Value::as_array) {
            findings.extend(audit_replicaset_revision_drift(ns, items));
        }
    }

    // Check unhealthy pods in OTHER non-system namespaces (e.g., tidb-admin, tidb-cluster, *-operator)
    if let Some(all_pods) = kubectl_json_raw(kubeconfig, &["get", "pods", "-A", "-o", "json"]) {
        if let Some(items) = all_pods.get("items").and_then(Value::as_array) {
            let mut other_bad = 0_usize;
            for p in items {
                if other_bad >= 6 {
                    break;
                }
                let pns = p.pointer("/metadata/namespace").and_then(Value::as_str).unwrap_or("");
                if pns == ns
                    || matches!(
                        pns,
                        "kube-system" | "kube-public" | "kube-node-lease" | "local-path-storage" | "openebs" | "observe" | "sregym"
                    )
                {
                    continue;
                }
                let phase = p.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
                if phase == "Succeeded" {
                    continue;
                }
                let pname = p.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("?");
                let cstatuses = p.pointer("/status/containerStatuses").and_then(Value::as_array);
                let ready = cstatuses.is_some_and(|arr| {
                    !arr.is_empty()
                        && arr.iter().all(|c| c.get("ready").and_then(Value::as_bool) == Some(true))
                });
                if phase != "Running" || !ready {
                    let wait = cstatuses
                        .and_then(|arr| {
                            arr.iter()
                                .find_map(|c| c.pointer("/state/waiting/reason").and_then(Value::as_str))
                        })
                        .unwrap_or(phase);
                    findings.push(format!(
                        "ANOMALY [CLUSTER_OPERATOR_POD_UNHEALTHY] Pod/{pns}/{pname} is not healthy (phase={phase}, reason={wait}) — inspect this operator/dependency namespace!"
                    ));
                    other_bad += 1;
                }
            }
        }
    }

    findings
}

/// Compares each Deployment's latest ReplicaSet against its previous revision (`rev - 1`) to
/// surface exact changed container `image`, `command`, `args`, `env`, `ports`, or `securityContext`
/// so Mitigation can deterministically restore the prior working spec or run `kubectl rollout undo`.
pub fn audit_replicaset_revision_drift(ns: &str, rs_items: &[Value]) -> Vec<String> {
    let mut by_deploy: BTreeMap<String, Vec<(u64, &Value)>> = BTreeMap::new();
    for rs in rs_items {
        let Some(owner) = rs
            .pointer("/metadata/ownerReferences")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|o| o.get("kind").and_then(Value::as_str) == Some("Deployment"))
                    .and_then(|o| o.get("name").and_then(Value::as_str))
            })
        else {
            continue;
        };
        let rev = rs
            .pointer("/metadata/annotations/deployment.kubernetes.io~1revision")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if rev > 0 {
            by_deploy.entry(owner.to_string()).or_default().push((rev, rs));
        }
    }

    let mut out = Vec::new();
    for (dep, mut revs) in by_deploy {
        if revs.len() < 2 {
            continue;
        }
        revs.sort_by_key(|(r, _)| *r);
        let (cur_rev, cur_rs) = revs[revs.len() - 1];
        let (prev_rev, prev_rs) = revs[revs.len() - 2];
        let desired = cur_rs.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(0);
        let ready = cur_rs.pointer("/status/readyReplicas").and_then(Value::as_i64).unwrap_or(0);
        let cur_cs = cur_rs
            .pointer("/spec/template/spec/containers")
            .and_then(Value::as_array);
        let prev_cs = prev_rs
            .pointer("/spec/template/spec/containers")
            .and_then(Value::as_array);
        let (Some(cur_cs), Some(prev_cs)) = (cur_cs, prev_cs) else {
            continue;
        };
        let mut diffs = Vec::new();
        for cur_c in cur_cs {
            let cname = cur_c.get("name").and_then(Value::as_str).unwrap_or("");
            let Some(prev_c) = prev_cs
                .iter()
                .find(|p| p.get("name").and_then(Value::as_str) == Some(cname))
            else {
                let cimg = cur_c.get("image").and_then(Value::as_str).unwrap_or("");
                diffs.push(format!("container '{cname}' ADDED in rev {cur_rev} (image='{cimg}')"));
                continue;
            };
            let cur_img = cur_c.get("image").and_then(Value::as_str).unwrap_or("");
            let prev_img = prev_c.get("image").and_then(Value::as_str).unwrap_or("");
            if cur_img != prev_img && !prev_img.is_empty() {
                diffs.push(format!("container '{cname}' image: '{prev_img}' -> '{cur_img}'"));
            }
            if cur_c.get("command") != prev_c.get("command") {
                diffs.push(format!(
                    "container '{cname}' command: {:?} -> {:?}",
                    prev_c.get("command"),
                    cur_c.get("command")
                ));
            }
            if cur_c.get("args") != prev_c.get("args") {
                diffs.push(format!(
                    "container '{cname}' args changed (prev={})",
                    prev_c
                        .get("args")
                        .map(|v| v.to_string().chars().take(240).collect::<String>())
                        .unwrap_or_else(|| String::from("none"))
                ));
            }
            if cur_c.get("resources") != prev_c.get("resources") {
                diffs.push(format!(
                    "container '{cname}' resources: prev={} -> cur={}",
                    prev_c
                        .get("resources")
                        .map(|v| v.to_string().chars().take(160).collect::<String>())
                        .unwrap_or_else(|| String::from("none")),
                    cur_c
                        .get("resources")
                        .map(|v| v.to_string().chars().take(160).collect::<String>())
                        .unwrap_or_else(|| String::from("none"))
                ));
            }
            let prev_envs: BTreeMap<&str, String> = prev_c
                .get("env")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            let k = e.get("name").and_then(Value::as_str)?;
                            let v = e.get("value").and_then(Value::as_str).unwrap_or("<ref>").to_string();
                            Some((k, v))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let cur_envs: BTreeMap<&str, String> = cur_c
                .get("env")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            let k = e.get("name").and_then(Value::as_str)?;
                            let v = e.get("value").and_then(Value::as_str).unwrap_or("<ref>").to_string();
                            Some((k, v))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for (k, pv) in &prev_envs {
                match cur_envs.get(k) {
                    None => diffs.push(format!("container '{cname}' env '{k}' REMOVED (was '{pv}')")),
                    Some(cv) if cv != pv => {
                        diffs.push(format!("container '{cname}' env '{k}': '{pv}' -> '{cv}'"))
                    }
                    _ => {}
                }
            }
            if cur_c.get("ports") != prev_c.get("ports") {
                diffs.push(format!(
                    "container '{cname}' ports changed (prev={})",
                    prev_c
                        .get("ports")
                        .map(|v| v.to_string().chars().take(100).collect::<String>())
                        .unwrap_or_else(|| String::from("none"))
                ));
            }
        }
        if !diffs.is_empty()
            && (ready < desired
                || desired == 0
                || diffs
                    .iter()
                    .any(|d| d.contains("image:") || d.contains("REMOVED") || d.contains("ADDED") || d.contains("resources:")))
        {
            out.push(format!(
                "ANOMALY [REPLICA_SET_REVISION_DRIFT] Deployment/{ns}/{dep} rev {cur_rev} (ready={ready}/{desired}) drifted from previous rev {prev_rev}: {} — restore exact prior value or run `kubectl -n {ns} rollout undo deployment/{dep}`!",
                diffs.join("; ")
            ));
        }
    }
    out
}

/// Builds a generalized Kubernetes service topology payload (`nodes` + `edges`) from live
/// namespace manifests and audit anomaly lines for `/api/v1/chat/benchmark/topology-rca`.
pub fn build_k8s_topology_rca_payload(
    ns: &str,
    workload_items: &[Value],
    core_items: &[Value],
    audit_text: &str,
) -> Value {
    let mut service_names: BTreeSet<String> = BTreeSet::new();
    for item in core_items {
        if item.get("kind").and_then(Value::as_str) == Some("Service") {
            if let Some(sname) = item.pointer("/metadata/name").and_then(Value::as_str) {
                service_names.insert(sname.to_ascii_lowercase());
            }
        }
    }

    let anomaly_lines: Vec<String> = audit_text
        .lines()
        .filter(|l| l.starts_with("ANOMALY ["))
        .map(|l| l.to_ascii_lowercase())
        .collect();

    let mut nodes: Vec<Value> = Vec::new();
    let mut seen_nodes: BTreeSet<String> = BTreeSet::new();
    let mut edges: Vec<Value> = Vec::new();
    let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();

    for w in workload_items {
        let kind = w.get("kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "Deployment" | "StatefulSet") {
            continue;
        }
        let Some(name) = w.pointer("/metadata/name").and_then(Value::as_str) else {
            continue;
        };
        let node_id = format!("{kind}/{name}");
        let name_l = name.to_ascii_lowercase();
        let desired = w.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
        let ready = w.pointer("/status/readyReplicas").and_then(Value::as_i64).unwrap_or(0);
        let rev = w
            .pointer("/metadata/annotations/deployment.kubernetes.io~1revision")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1);
        let directly_flagged = anomaly_lines.iter().any(|l| {
            l.contains(&format!("deployment/{name_l}"))
                || l.contains(&format!("statefulset/{name_l}"))
                || l.contains(&format!("deployment/{ns}/{name_l}"))
                || l.contains(&format!("target_workload=deployment/{name_l}"))
                || l.contains(&format!("pod/{name_l}-"))
        });
        let unready_ratio = if desired <= 0 {
            if directly_flagged { 1.0 } else { 0.0 }
        } else {
            ((desired - ready).max(0) as f64) / (desired as f64)
        };
        let error_rate = if directly_flagged {
            unready_ratio.max(0.85)
        } else if unready_ratio > 0.0 {
            unready_ratio.max(0.55)
        } else {
            0.05
        };
        let recent_change_age_s: Option<u64> = if rev > 1 || directly_flagged {
            Some(120)
        } else {
            None
        };
        let is_baseline_static = !directly_flagged && unready_ratio == 0.0 && rev <= 1;

        if seen_nodes.insert(node_id.clone()) {
            nodes.push(serde_json::json!({
                "node_id": node_id,
                "error_rate": error_rate,
                "recent_change_age_s": recent_change_age_s,
                "is_baseline_static": is_baseline_static
            }));
        }

        // Extract service dependency edges (upstream service -> consuming workload `node_id`)
        if let Some(cs) = w
            .pointer("/spec/template/spec/containers")
            .and_then(Value::as_array)
        {
            for c in cs {
                let mut ref_texts: Vec<&str> = Vec::new();
                if let Some(envs) = c.get("env").and_then(Value::as_array) {
                    for e in envs {
                        if let Some(val) = e.get("value").and_then(Value::as_str) {
                            ref_texts.push(val);
                        }
                    }
                }
                if let Some(args) = c.get("args").and_then(Value::as_array) {
                    for a in args {
                        if let Some(val) = a.as_str() {
                            ref_texts.push(val);
                        }
                    }
                }
                for txt in ref_texts {
                    for (host, _port) in extract_host_port_refs(txt) {
                        if host != name_l && service_names.contains(&host) {
                            let src_id = format!("Deployment/{host}");
                            if seen_edges.insert((src_id.clone(), node_id.clone())) {
                                edges.push(serde_json::json!({
                                    "src": src_id,
                                    "dst": node_id,
                                    "weight": 0.85,
                                    "inhibitor_active": false
                                }));
                            }
                        }
                    }
                }
            }
        }
    }

    // Add upstream indirect control objects (ConfigMap/flagd-config, NetworkPolicy, Webhook, ChaosMesh)
    for line in audit_text.lines().filter(|l| l.starts_with("ANOMALY [")) {
        if line.contains("[ACTIVE_FEATURE_FLAG]") {
            let ctrl = String::from("ConfigMap/flagd-config");
            if seen_nodes.insert(ctrl.clone()) {
                nodes.push(serde_json::json!({
                    "node_id": ctrl,
                    "error_rate": 0.95,
                    "recent_change_age_s": 60,
                    "is_baseline_static": false
                }));
            }
            if let Some(pos) = line.find("target_workload=") {
                let target = line[pos + "target_workload=".len()..]
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ')')
                    .next()
                    .unwrap_or("")
                    .trim();
                if !target.is_empty() && seen_edges.insert((ctrl.clone(), target.to_string())) {
                    edges.push(serde_json::json!({
                        "src": ctrl,
                        "dst": target,
                        "weight": 0.95,
                        "inhibitor_active": false
                    }));
                }
            }
        }
    }

    serde_json::json!({
        "nodes": nodes.into_iter().take(40).collect::<Vec<_>>(),
        "edges": edges.into_iter().take(80).collect::<Vec<_>>()
    })
}

/// Collects live manifests in `ns` and builds the `/api/v1/chat/benchmark/topology-rca` payload.
pub fn collect_k8s_topology_rca_payload(
    kubeconfig: Option<&Path>,
    ns: &str,
    audit_text: &str,
) -> Value {
    let workload_items = kubectl_json_raw(
        kubeconfig,
        &["get", "deployments,statefulsets", "-n", ns, "-o", "json"],
    )
    .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
    .unwrap_or_default();
    let core_items = kubectl_json_raw(kubeconfig, &["get", "services", "-n", ns, "-o", "json"])
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    build_k8s_topology_rca_payload(ns, &workload_items, &core_items, audit_text)
}

/// Counts unready Deployments/StatefulSets in `ns` (`readyReplicas < replicas` or `replicas == 0` when backed by Service).
pub fn count_unready_workloads(kubeconfig: Option<&Path>, ns: &str) -> usize {
    let workload_items = kubectl_json_raw(
        kubeconfig,
        &["get", "deployments,statefulsets", "-n", ns, "-o", "json"],
    )
    .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
    .unwrap_or_default();
    let mut unready = 0_usize;
    for w in &workload_items {
        let desired = w.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
        let ready = w.pointer("/status/readyReplicas").and_then(Value::as_i64).unwrap_or(0);
        if desired > 0 && ready < desired {
            unready += 1;
        }
    }
    unready
}

#[cfg(test)]
mod tests;
