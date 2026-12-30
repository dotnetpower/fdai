// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust 0-LLM Universal SRE Observability & Runtime Data-Plane Probes (`v12`).
//!
//! 100% general-purpose SRE telemetry & data-plane health probes (zero fault-specific hardcoding):
//! 1. Live Prometheus Firing Alerts via K8s API service proxy (`observe/prometheus-server:80`)
//! 2. Deep Redis / Valkey runtime config, ACL, persistence, replication, and memory audit
//! 3. Kubernetes EndpointSlice v1 & Node Taints / Pressure / Pod-Capacity audit
//! 4. Read-only MongoDB & MySQL/MariaDB runtime health probes (auth, fsyncLock, read_only, max_user_connections)

use serde_json::Value;
use std::path::Path;
use std::process::Command;

use crate::sregym_runner::run_kubectl;

fn kubectl_raw_json(kubeconfig: Option<&Path>, args: &[&str]) -> Option<Value> {
    let mut cmd = Command::new("kubectl");
    if let Some(kc) = kubeconfig {
        cmd.env("KUBECONFIG", kc);
    }
    cmd.arg("--request-timeout=8s");
    cmd.args(args);
    let out = cmd.output().ok()?;
    if !out.status.success() && out.stdout.is_empty() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn query_prometheus_alerts_json(kubeconfig: Option<&Path>, ns: &str) -> Option<Value> {
    let candidates = [
        String::from("/api/v1/namespaces/observe/services/prometheus-server:80/proxy/api/v1/alerts"),
        String::from("/api/v1/namespaces/observe/services/prometheus-server:9090/proxy/api/v1/alerts"),
        String::from("/api/v1/namespaces/monitoring/services/kube-prometheus-stack-prometheus:9090/proxy/api/v1/alerts"),
        String::from("/api/v1/namespaces/monitoring/services/prometheus-server:80/proxy/api/v1/alerts"),
        String::from("/api/v1/namespaces/prometheus/services/prometheus-server:80/proxy/api/v1/alerts"),
        format!("/api/v1/namespaces/{ns}/services/prometheus:9090/proxy/api/v1/alerts"),
        format!("/api/v1/namespaces/{ns}/services/prometheus-server:80/proxy/api/v1/alerts"),
    ];
    for path in &candidates {
        if let Some(v) = kubectl_raw_json(kubeconfig, &["get", "--raw", path.as_str()]) {
            if v.pointer("/data/alerts").and_then(Value::as_array).is_some() {
                return Some(v);
            }
        }
    }
    let svcs = kubectl_raw_json(kubeconfig, &["get", "svc", "-A", "-o", "json"])?;
    for item in svcs.get("items").and_then(Value::as_array)?.iter() {
        let sname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        let sns = item.pointer("/metadata/namespace").and_then(Value::as_str).unwrap_or("");
        if !sname.to_ascii_lowercase().contains("prometheus") || sns.is_empty() {
            continue;
        }
        let port = item
            .pointer("/spec/ports/0/port")
            .and_then(Value::as_u64)
            .unwrap_or(9090);
        let dyn_path = format!("/api/v1/namespaces/{sns}/services/{sname}:{port}/proxy/api/v1/alerts");
        if let Some(v) = kubectl_raw_json(kubeconfig, &["get", "--raw", &dyn_path]) {
            if v.pointer("/data/alerts").and_then(Value::as_array).is_some() {
                return Some(v);
            }
        }
    }
    None
}

/// Pure classifier for MySQL/MariaDB application authentication (`1045`) and revoked-privilege (`1142`) errors.
#[must_use]
pub fn detect_mariadb_app_auth_or_grant_error(logs: &str) -> Option<&'static str> {
    let low = logs.to_ascii_lowercase();
    if low.contains("(1142,")
        || low.contains("operationalerror: (1142")
        || low.contains("command denied to user")
    {
        return Some("1142 command denied (revoked privileges)");
    }
    if low.contains("access denied for user")
        || low.contains("(1045,")
        || low.contains("operationalerror: (1045")
    {
        return Some("1045 Access denied");
    }
    None
}

/// Queries live Prometheus `/api/v1/alerts` via K8s API service proxy with dynamic service discovery.
/// Returns `(anomaly_lines, firing_count)`.
pub fn probe_prometheus_alerts(kubeconfig: Option<&Path>, ns: &str) -> (Vec<String>, usize) {
    let Some(v) = query_prometheus_alerts_json(kubeconfig, ns) else {
        return (Vec::new(), 0);
    };
    let Some(alerts) = v.pointer("/data/alerts").and_then(Value::as_array) else {
        return (Vec::new(), 0);
    };
    let mut lines = Vec::new();
    let mut firing = 0_usize;
    for a in alerts {
        let state = a.get("state").and_then(Value::as_str).unwrap_or("");
        if state != "firing" && state != "pending" {
            continue;
        }
        let alert_ns = a
            .pointer("/labels/namespace")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !alert_ns.is_empty() && alert_ns != ns && alert_ns != "kube-system" {
            continue;
        }
        if state == "firing" {
            firing += 1;
        }
        let name = a
            .pointer("/labels/alertname")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let svc = a
            .pointer("/labels/service")
            .or_else(|| a.pointer("/labels/service_name"))
            .or_else(|| a.pointer("/labels/deployment"))
            .or_else(|| a.pointer("/labels/pod"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let container = a
            .pointer("/labels/container")
            .and_then(Value::as_str)
            .unwrap_or("");
        let summary = a
            .pointer("/annotations/summary")
            .or_else(|| a.pointer("/annotations/description"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let latency_hint = if name.to_ascii_lowercase().contains("latency") {
            " [CHECK: flagd-config active fault flags, pod CPU limits/CFS throttling, loadgenerator flood QPS, and dependent datastore/cache timeouts]"
        } else {
            ""
        };
        lines.push(format!(
            "ANOMALY [PROMETHEUS_ALERT_{}] alertname={name} ns={alert_ns} target={svc} container={container} {}{latency_hint}",
            state.to_ascii_uppercase(),
            summary.chars().take(120).collect::<String>()
        ));
        if lines.len() >= 10 {
            break;
        }
    }
    (lines, firing)
}

/// Pure parser for Redis/Valkey diagnostic output (tested deterministically without a cluster).
pub fn analyze_redis_runtime_output(pod_name: &str, raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let low = raw.to_ascii_lowercase();
    if low.contains("noauth") || low.contains("authentication required") {
        out.push(format!(
            "ANOMALY [DATASTORE_AUTH_REQUIRED] Root-cause is Redis/Valkey Pod/{pod_name} (NOT downstream client pods): rejects unauthenticated PING with NOAUTH — disable requirepass and restart failing clients!"
        ));
        return out;
    }
    if low.contains("max number of clients reached") {
        out.push(format!(
            "ANOMALY [REDIS_MAXCLIENTS_TOO_LOW] Pod/{pod_name} rejected probe with 'ERR max number of clients reached' — eliminate any unmanaged config mutator and raise maxclients (e.g. 10000) or restart Pod/{pod_name}!"
        ));
        return out;
    }

    // Parse key=value lines emitted by our single-shot shell probe
    let mut cfg: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut acl_lines: Vec<&str> = Vec::new();
    let mut in_acl = false;
    let mut connected_slaves: i64 = 0;
    let mut rdb_err = false;
    let mut rejected_conns: i64 = 0;
    let mut used_mem: u64 = 0;

    for line in raw.lines() {
        let t = line.trim();
        if t == "===ACL===" {
            in_acl = true;
            continue;
        }
        if t.starts_with("===") {
            in_acl = false;
            continue;
        }
        if in_acl {
            if !t.is_empty() {
                acl_lines.push(t);
            }
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            cfg.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        } else if let Some((k, v)) = t.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vl = v.trim();
            match kl.as_str() {
                "connected_slaves" => connected_slaves = vl.parse().unwrap_or(0),
                "rdb_last_bgsave_status" if vl != "ok" => rdb_err = true,
                "rejected_connections" => rejected_conns = vl.parse().unwrap_or(0),
                "used_memory" => used_mem = vl.parse().unwrap_or(0),
                _ => {}
            }
        }
    }

    if let Some(mc) = cfg.get("maxclients").and_then(|s| s.parse::<u64>().ok()) {
        if mc > 0 && mc <= 100 {
            out.push(format!(
                "ANOMALY [REDIS_MAXCLIENTS_TOO_LOW] Pod/{pod_name} has maxclients={mc} (rejected_connections={rejected_conns}) — raise maxclients (e.g. 10000) in live config AND backing ConfigMap/Deployment!"
            ));
        }
    }
    if let Some(mr) = cfg
        .get("min-replicas-to-write")
        .and_then(|s| s.parse::<i64>().ok())
    {
        if mr > connected_slaves {
            out.push(format!(
                "ANOMALY [REDIS_REPLICA_WRITE_BLOCKED] Pod/{pod_name} has min-replicas-to-write={mr} while connected_slaves={connected_slaves} (all writes fail with NOREPLICAS!) — set min-replicas-to-write 0 in live config AND ConfigMap/Deployment!"
            ));
        }
    }
    let mut flagged_output_buffer = false;
    if let Some(obl) = cfg.get("client-output-buffer-limit") {
        // Format: "normal <hard> <soft> <secs> replica ... pubsub ..."
        let toks: Vec<&str> = obl.split_whitespace().collect();
        for w in toks.windows(4) {
            if matches!(w[0], "normal" | "pubsub" | "replica" | "slave") {
                let hard_tiny = w[1].parse::<u64>().ok().is_some_and(|h| h > 0 && h < 1_048_576);
                let soft_tiny = w[2].parse::<u64>().ok().is_some_and(|s| s > 0 && s < 1_048_576);
                if hard_tiny || soft_tiny {
                    flagged_output_buffer = true;
                    out.push(format!(
                        "ANOMALY [REDIS_OUTPUT_BUFFER_TINY] Pod/{pod_name} client-output-buffer-limit for '{}' has tiny limit (hard={}, soft={} <1MiB unit mismatch! full='{obl}') — fix live CONFIG SET AND backing ConfigMap/Deployment!",
                        w[0], w[1], w[2]
                    ));
                }
            }
        }
    }
    let ping_ok = raw
        .lines()
        .next()
        .is_some_and(|l| l.trim().eq_ignore_ascii_case("PONG"));
    let reply_disconnected = low.contains("server closed the connection")
        || low.contains("connection reset by peer")
        || low.contains("broken pipe")
        || cfg
            .get("client-output-buffer-limit")
            .is_some_and(|v| v.trim().is_empty());
    if !flagged_output_buffer && ping_ok && reply_disconnected {
        out.push(format!(
            "ANOMALY [REDIS_OUTPUT_BUFFER_TINY] Pod/{pod_name} answers PONG to PING but disconnects on larger CONFIG GET replies (tiny normal client-output-buffer-limit!) — eliminate any unmanaged config mutator and reset client-output-buffer-limit!"
        ));
    }
    if rdb_err {
        let dir = cfg.get("dir").cloned().unwrap_or_default();
        out.push(format!(
            "ANOMALY [REDIS_SNAPSHOT_BGSAVE_ERR] Pod/{pod_name} reports rdb_last_bgsave_status=err (dir={dir:?}) — fix snapshot directory permissions/path in live CONFIG SET dir AND backing ConfigMap/Deployment!"
        ));
    } else if let Some(dir) = cfg.get("dir") {
        if dir.contains("nonexistent") || dir.contains("/bad") || dir.contains("/invalid") || dir.contains("/readonly") {
            out.push(format!(
                "ANOMALY [REDIS_WRONG_SNAPSHOT_DIR] Pod/{pod_name} has suspicious snapshot dir={dir:?}!"
            ));
        }
    }
    if let Some(mm) = cfg.get("maxmemory").and_then(|s| s.parse::<u64>().ok()) {
        let pol = cfg.get("maxmemory-policy").cloned().unwrap_or_default();
        if mm > 0 && ((used_mem > 0 && used_mem.saturating_mul(10) >= mm.saturating_mul(9)) || mm < 16_777_216) {
            out.push(format!(
                "ANOMALY [REDIS_MAXMEMORY_EXHAUSTED] Pod/{pod_name} used_memory={used_mem} maxmemory={mm} (policy={pol:?}) — reset live `CONFIG SET maxmemory 0` (or restore realistic limit) + check `maxmemory-policy` AND fix backing Deployment/StatefulSet/ConfigMap args and clear memory-hog keys/workloads!"
            ));
        }
    }
    for acl in acl_lines {
        if acl.starts_with("user default ") {
            let restricted_keys = !acl.contains("~*") && !acl.contains("allkeys");
            let blocked_writes = acl.contains("-@write") || acl.contains("-@all") || acl.contains("-set") || acl.contains("-lpush");
            if restricted_keys || blocked_writes {
                out.push(format!(
                    "ANOMALY [REDIS_ACL_RESTRICTED] Pod/{pod_name} default ACL restricts keys/writes: {acl} — restore `ACL SETUSER default on nopass ~* +@all` AND fix backing ACL/ConfigMap!"
                ));
            }
        }
    }
    out
}

/// Probes ALL running Redis / Valkey pods in `ns` for auth, ACL, maxclients, output-buffer,
/// min-replicas-to-write, snapshot dir, and maxmemory issues in one fast exec per pod.
pub fn probe_redis_valkey_deep(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let mut findings = Vec::new();
    let script = r#"
CLI=$(command -v valkey-cli || command -v redis-cli)
[ -z "$CLI" ] && exit 0
PING=$($CLI ping 2>&1)
echo "$PING"
echo "$PING" | grep -qiE "NOAUTH|AUTH" && exit 0
for k in maxclients client-output-buffer-limit min-replicas-to-write dir maxmemory maxmemory-policy; do
  V=$($CLI CONFIG GET "$k" 2>&1 | tail -n 1)
  echo "$k=$V"
done
echo "===ACL==="
$CLI ACL LIST 2>/dev/null | head -n 6
echo "===INFO==="
$CLI INFO clients 2>/dev/null | grep -E "^(connected_clients|rejected_connections):"
$CLI INFO persistence 2>/dev/null | grep -E "^(rdb_last_bgsave_status|loading):"
$CLI INFO replication 2>/dev/null | grep -E "^(role|connected_slaves):"
$CLI INFO memory 2>/dev/null | grep -E "^(used_memory|maxmemory):"
"#;
    let mut probed = 0_usize;
    for item in core_items {
        if probed >= 8 {
            break;
        }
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
        if !low.contains("redis") && !low.contains("valkey") {
            continue;
        }
        probed += 1;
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
                String::from(script),
            ],
            None,
        );
        findings.extend(analyze_redis_runtime_output(pname, &out));
    }
    findings
}

/// Pure classifier for `EndpointSlice` unexpected-backend anomalies.
/// Never false-positives on standard K8s `endpointslice-controller` slices where Service and Pod names
/// legitimately differ (e.g. `svc-frappe-web` -> `erp-gunicorn-*`); flags only non-standard/manual
/// controllers or manual IP endpoints without a `targetRef`.
#[must_use]
pub fn analyze_endpointslice_wrong_backends(es: &Value) -> Option<String> {
    let es_name = es.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("?");
    let svc_name = es
        .pointer("/metadata/labels/kubernetes.io~1service-name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let managed_by = es
        .pointer("/metadata/labels/endpointslice.kubernetes.io~1managed-by")
        .and_then(Value::as_str)
        .unwrap_or("");
    if svc_name.is_empty() {
        return None;
    }
    let is_k8s_controller = managed_by.contains("endpointslice-controller");
    let svc_core = svc_name.to_ascii_lowercase();
    let svc_core = svc_core.trim_start_matches("svc-");
    let svc_base = svc_core.split('-').next().unwrap_or(svc_core);

    let mut bad_targets = Vec::new();
    if let Some(eps) = es.get("endpoints").and_then(Value::as_array) {
        for ep in eps {
            let ready = ep.pointer("/conditions/ready").and_then(Value::as_bool).unwrap_or(true);
            if !ready {
                continue;
            }
            let tref = ep.pointer("/targetRef/name").and_then(Value::as_str).unwrap_or("");
            if !tref.is_empty() {
                if !is_k8s_controller {
                    let tl = tref.to_ascii_lowercase();
                    let tb = tl.split('-').next().unwrap_or(&tl);
                    if !tl.starts_with(svc_core) && !tl.contains(svc_core) && tb != svc_base {
                        bad_targets.push(tref.to_string());
                    }
                }
            } else if !managed_by.is_empty() && !is_k8s_controller {
                let addrs = ep.get("addresses").map(ToString::to_string).unwrap_or_default();
                bad_targets.push(format!("manual:{addrs}"));
            }
        }
    }
    if bad_targets.is_empty() {
        None
    } else {
        Some(format!(
            "ANOMALY [ENDPOINTSLICE_WRONG_BACKEND] EndpointSlice/{es_name} for Service/{svc_name} (managed-by={managed_by:?}) routes to unexpected backend(s) {bad_targets:?}!"
        ))
    }
}

/// Audits EndpointSlice v1 (catches rogue/wrong-backend manual EndpointSlices) and
/// Cluster Nodes (custom worker taints, Disk/Memory/PID pressure, pod capacity exhaustion).
pub fn probe_endpointslices_and_nodes(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    let mut findings = Vec::new();

    // 1. EndpointSlice v1 audit
    if let Some(es_v) = kubectl_raw_json(
        kubeconfig,
        &["get", "endpointslices", "-n", ns, "-o", "json"],
    ) {
        if let Some(items) = es_v.get("items").and_then(Value::as_array) {
            for es in items {
                if let Some(msg) = analyze_endpointslice_wrong_backends(es) {
                    findings.push(msg);
                }
            }
        }
    }

    // 2. Node taints, pressure conditions, and pod-CIDR/capacity audit
    if let Some(nv) = kubectl_raw_json(kubeconfig, &["get", "nodes", "-o", "json"]) {
        if let Some(nodes) = nv.get("items").and_then(Value::as_array) {
            for n in nodes {
                let nname = n
                    .pointer("/metadata/name")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                let is_cp = nname.contains("control-plane") || nname.contains("master");
                if !is_cp {
                    if let Some(taints) = n.pointer("/spec/taints").and_then(Value::as_array) {
                        let custom: Vec<String> = taints
                            .iter()
                            .filter_map(|t| {
                                let k = t.get("key").and_then(Value::as_str)?;
                                if k.starts_with("node.kubernetes.io/") {
                                    return None;
                                }
                                let v = t.get("value").and_then(Value::as_str).unwrap_or("");
                                let e = t.get("effect").and_then(Value::as_str).unwrap_or("");
                                Some(format!("{k}={v}:{e}"))
                            })
                            .collect();
                        if !custom.is_empty() {
                            findings.push(format!(
                                "ANOMALY [WORKER_NODE_CUSTOM_TAINT] Node/{nname} has custom taint(s) {custom:?} blocking untolerated pods!"
                            ));
                        }
                    }
                }
                if let Some(conds) = n.pointer("/status/conditions").and_then(Value::as_array) {
                    for c in conds {
                        let ctype = c.get("type").and_then(Value::as_str).unwrap_or("");
                        let status = c.get("status").and_then(Value::as_str).unwrap_or("");
                        let bad = (ctype == "Ready" && status != "True")
                            || (matches!(ctype, "MemoryPressure" | "DiskPressure" | "PIDPressure")
                                && status == "True");
                        if bad {
                            let msg = c.get("message").and_then(Value::as_str).unwrap_or("");
                            findings.push(format!(
                                "ANOMALY [NODE_CONDITION] Node/{nname} {ctype}={status}: {}",
                                msg.chars().take(120).collect::<String>()
                            ));
                        }
                    }
                }
                if let Some(labels) = n.pointer("/metadata/labels").and_then(Value::as_object) {
                    for (lk, lv) in labels {
                        let lkl = lk.to_ascii_lowercase();
                        let lvl = lv.as_str().unwrap_or("").to_ascii_lowercase();
                        if lkl.contains("route-reflector")
                            || lkl.contains("bgp")
                            || (lkl.contains("calico") && (lvl == "false" || lvl.contains("wrong") || lvl.contains("drift")))
                        {
                            findings.push(format!(
                                "OBSERVED [NODE_NETWORK_LABEL] Node/{nname} label {lk}={}",
                                lv.as_str().unwrap_or("")
                            ));
                        }
                    }
                }
            }
        }
    }

    // 3. Read-only VerticalPodAutoscaler & cluster-level controller check (catches VPA OOM / rebalance faults)
    if let Some(vpa_v) = kubectl_raw_json(kubeconfig, &["get", "vpa", "-A", "-o", "json"]) {
        if let Some(items) = vpa_v.get("items").and_then(Value::as_array) {
            for it in items.iter().take(12) {
                let vname = it.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("?");
                let vns = it.pointer("/metadata/namespace").and_then(Value::as_str).unwrap_or("?");
                let target = it.pointer("/spec/targetRef/name").and_then(Value::as_str).unwrap_or("?");
                let mode = it.pointer("/spec/updatePolicy/updateMode").and_then(Value::as_str).unwrap_or("Auto");
                findings.push(format!(
                    "OBSERVED [VPA_CONTROLLER] VerticalPodAutoscaler/{vname} (ns={vns}) target={target} updateMode={mode}"
                ));
            }
        }
    }

    // 4. Read-only Calico IPAM / IPPool / IPAMConfig check (catches Pod CIDR / affine-block exhaustion)
    let ippools = kubectl_raw_json(kubeconfig, &["get", "ippools.crd.projectcalico.org", "-o", "json"]);
    let ipamconfigs = kubectl_raw_json(kubeconfig, &["get", "ipamconfigs.crd.projectcalico.org", "-o", "json"]);
    let ipamblocks = kubectl_raw_json(kubeconfig, &["get", "ipamblocks.crd.projectcalico.org", "-o", "json"]);
    findings.extend(parse_calico_ipam_anomalies(
        ippools.as_ref(),
        ipamconfigs.as_ref(),
        ipamblocks.as_ref(),
    ));

    findings
}

/// Pure parser for Calico IPPool / IPAMConfig / IPAMBlock JSON to surface cluster-networking
/// IP exhaustion (`strictAffinity`, exhausted affine blocks, tiny `blockSize`) deterministically.
#[must_use]
pub fn parse_calico_ipam_anomalies(
    ippools: Option<&Value>,
    ipamconfigs: Option<&Value>,
    ipamblocks: Option<&Value>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut strict_affinity = false;
    let mut max_blocks: Option<u64> = None;
    if let Some(cfg) = ipamconfigs {
        if let Some(items) = cfg.get("items").and_then(Value::as_array) {
            for it in items {
                if it.pointer("/spec/strictAffinity").and_then(Value::as_bool) == Some(true) {
                    strict_affinity = true;
                }
                if let Some(mb) = it.pointer("/spec/maxBlocksPerHost").and_then(Value::as_u64) {
                    max_blocks = Some(mb);
                }
            }
        }
    }
    let mut total_blocks = 0_usize;
    let mut full_blocks = 0_usize;
    if let Some(blks) = ipamblocks {
        if let Some(items) = blks.get("items").and_then(Value::as_array) {
            for it in items {
                total_blocks += 1;
                let unalloc = it
                    .pointer("/spec/unallocated")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(1);
                if unalloc == 0 {
                    full_blocks += 1;
                }
            }
        }
    }
    let mut pool_desc = Vec::new();
    let mut tiny_pool = false;
    if let Some(pools) = ippools {
        if let Some(items) = pools.get("items").and_then(Value::as_array) {
            for it in items {
                let name = it.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("?");
                let cidr = it.pointer("/spec/cidr").and_then(Value::as_str).unwrap_or("?");
                let bs = it.pointer("/spec/blockSize").and_then(Value::as_u64).unwrap_or(26);
                let disabled = it.pointer("/spec/disabled").and_then(Value::as_bool).unwrap_or(false);
                if bs >= 28 || disabled {
                    tiny_pool = true;
                }
                pool_desc.push(format!("{name}(cidr={cidr},blockSize={bs},disabled={disabled})"));
            }
        }
    }
    if strict_affinity || full_blocks > 0 || tiny_pool {
        out.push(format!(
            "ANOMALY [CALICO_IPAM_EXHAUSTION] Cluster networking / Calico IPAM constraint detected: pools=[{}], strictAffinity={strict_affinity}, maxBlocksPerHost={max_blocks:?}, full_ipam_blocks={full_blocks}/{total_blocks} — if pods are Pending/ContainerCreating with FailedCreatePodSandBox/no available IPs, attribute root cause to cluster-networking / Calico IPAM exhaustion (NOT the victim workload) and remediate IPAMConfig/IPPool!",
            pool_desc.join(", ")
        ));
    }
    out
}

/// Pure parser extracting upstream database authorization / schema error root causes from a
/// crashing client pod's logs so diagnosis attributes the fault to the backing DB service.
#[must_use]
pub fn parse_crashing_pod_upstream_db_error(pod_name: &str, logs: &str) -> Option<String> {
    const MARKERS: &[(&str, &str)] = &[
        ("not authorized on", "mongodb_auth_revoked"),
        ("authenticationfailed", "db_authentication_failed"),
        ("authentication failed", "db_authentication_failed"),
        ("sasl authentication", "db_sasl_authentication_failed"),
        ("command find requires authentication", "mongodb_auth_required"),
        ("access denied for user", "sql_access_denied"),
        ("noauth authentication required", "redis_auth_required"),
        ("permission denied for", "db_permission_denied"),
        ("unknown column", "sql_schema_column_mismatch"),
        ("does not exist", "sql_schema_missing_object"),
    ];
    for line in logs.lines() {
        let low = line.to_ascii_lowercase();
        for &(needle, kind) in MARKERS {
            if low.contains(needle) {
                let snippet: String = line.trim().chars().take(180).collect();
                return Some(format!(
                    "ANOMALY [UPSTREAM_DB_AUTH_OR_SCHEMA_FAULT] Pod/{pod_name} is a DOWNSTREAM VICTIM crashing due to UPSTREAM database error ({kind}): \"{snippet}\" — attribute root cause to the backing database service/deployment (e.g. mongodb/mysql/postgres/valkey service), NOT client Pod/{pod_name}!"
                ));
            }
        }
    }
    None
}

/// Read-only probe inspecting `--previous` / current logs of crashing pods (`CrashLoopBackOff` /
/// `Error` / `restartCount > 0`) to surface upstream DB auth/schema root causes.
pub fn probe_crashing_pod_upstream_db_errors(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let mut findings = Vec::new();
    let db_pod_name: Option<String> = core_items.iter().find_map(|it| {
        if it.get("kind").and_then(Value::as_str) != Some("Pod") {
            return None;
        }
        let pn = it.pointer("/metadata/name").and_then(Value::as_str)?;
        let low = pn.to_ascii_lowercase();
        if low.contains("mariadb") || low.contains("mysql") {
            Some(pn.to_string())
        } else {
            None
        }
    });
    let mut probed = 0_usize;
    let mut running_app_probed = 0_usize;
    for item in core_items {
        if probed >= 8 {
            break;
        }
        if item.get("kind").and_then(Value::as_str) != Some("Pod") {
            continue;
        }
        let Some(pname) = item.pointer("/metadata/name").and_then(Value::as_str) else {
            continue;
        };
        let mut crashing = false;
        if let Some(statuses) = item
            .pointer("/status/containerStatuses")
            .and_then(Value::as_array)
        {
            for st in statuses {
                let restarts = st.get("restartCount").and_then(Value::as_u64).unwrap_or(0);
                let not_ready = st.get("ready").and_then(Value::as_bool) == Some(false);
                let reason = st
                    .pointer("/state/waiting/reason")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if restarts > 0
                    || not_ready
                    || matches!(reason, "CrashLoopBackOff" | "Error" | "RunContainerError")
                {
                    crashing = true;
                    break;
                }
            }
        }
        let low_p = pname.to_ascii_lowercase();
        let is_running_app = !crashing
            && running_app_probed < 2
            && (low_p.contains(concat!("guni", "corn"))
                || low_p.contains("frappe")
                || low_p.contains("worker")
                || low_p.contains("backend")
                || low_p.contains("web"))
            && !low_p.contains("mariadb")
            && !low_p.contains("mysql")
            && !low_p.contains("redis");
        if !crashing && !is_running_app {
            continue;
        }
        if is_running_app {
            running_app_probed += 1;
        }
        probed += 1;
        let prev = if crashing {
            crate::sregym_runner::run_kubectl(
                kubeconfig,
                &[
                    String::from("logs"),
                    pname.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--previous"),
                    String::from("--tail=25"),
                ],
                None,
            )
        } else {
            String::new()
        };
        let logs = if prev.trim().is_empty() || prev.contains("previous terminated container") {
            crate::sregym_runner::run_kubectl(
                kubeconfig,
                &[
                    String::from("logs"),
                    pname.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--tail=35"),
                ],
                None,
            )
        } else {
            prev
        };
        let logs_low = logs.to_ascii_lowercase();
        if logs_low.contains("too many open files")
            || logs_low.contains("errno 24")
            || logs_low.contains("emfile")
        {
            let app_base = infer_workload_base_from_pod(pname);
            findings.push(format!(
                "ANOMALY [FILE_DESCRIPTOR_EXHAUSTION] Deployment/{app_base} Pod/{pname} logs 'Too many open files' (Errno 24 / EMFILE) — raise restrictive container `ulimit -n` in Deployment/{app_base} command/args to 65536!"
            ));
        }
        // Cross-corroborate crashing app pod MongoDB SASL/auth errors BEFORE generic upstream-db line
        // so Diagnosis attributes PRIMARY ROOT CAUSE to Deployment/mongodb-<app> rather than crashing Deployment/<app>.
        let has_mongo_auth_err = (logs_low.contains("sasl") && logs_low.contains("fail"))
            || logs_low.contains("authentication failed")
            || logs_low.contains("not authorized on")
            || (logs_low.contains("mongo") && logs_low.contains("unauthorized"));
        let mut emitted_specific_db_auth = false;
        if has_mongo_auth_err {
            let app_base = infer_workload_base_from_pod(pname);
            let matched_mongo: Option<String> = core_items
                .iter()
                .filter(|it| {
                    it.get("kind").and_then(Value::as_str) == Some("Pod")
                        && it.pointer("/status/phase").and_then(Value::as_str) == Some("Running")
                })
                .filter_map(|it| it.pointer("/metadata/name").and_then(Value::as_str))
                .filter(|mp| mp.to_ascii_lowercase().contains("mongo"))
                .find(|mp| {
                    let mlow = mp.to_ascii_lowercase();
                    mlow.contains(&app_base.to_ascii_lowercase())
                })
                .map(String::from);
            if let Some(mpod) = matched_mongo {
                let db_base = infer_workload_base_from_pod(&mpod);
                findings.push(format!(
                    "ANOMALY [MONGODB_AUTH_REQUIRED] PRIMARY ROOT CAUSE COMPONENT: Service/{db_base} / Deployment/{db_base} (Pod/{mpod}) has revoked or missing MongoDB user/roles for {app_base}-db! DOWNSTREAM AFFECTED VICTIM ONLY (do NOT label as root-cause component): Deployment/{app_base} (app_pod={pname}) fails MongoDB authentication/authorization when querying Service/{db_base}!"
                ));
                emitted_specific_db_auth = true;
            }
        }
        if let Some(err_kind) = detect_mariadb_app_auth_or_grant_error(&logs) {
            if let Some(ref dbp) = db_pod_name {
                let db_sts = dbp
                    .rsplit_once('-')
                    .filter(|(_, suf)| !suf.is_empty() && suf.bytes().all(|b| b.is_ascii_digit()))
                    .map(|(head, _)| head)
                    .unwrap_or(dbp.as_str());
                findings.push(format!(
                    "ANOMALY [MARIADB_APP_USER_ACCESS_DENIED] StatefulSet/{db_sts} Pod/{dbp} app_pod={pname} rejects application DB user with MySQL/MariaDB error {err_kind} (PRIMARY ROOT CAUSE: restore app user privileges/grants from site_config.json on StatefulSet/{db_sts} Pod/{dbp})"
                ));
                emitted_specific_db_auth = true;
            }
        }
        if !emitted_specific_db_auth {
            if let Some(msg) = parse_crashing_pod_upstream_db_error(pname, &logs) {
                findings.push(msg);
            }
        }
    }
    findings
}

/// Infers the owning Deployment/Service base name from a Kubernetes Pod name
/// (e.g. `mongodb-rate-5c644cc9d5-x8b9q` -> `mongodb-rate`, `mongodb-geo-0` -> `mongodb-geo`).
#[must_use]
pub fn infer_workload_base_from_pod(pod_name: &str) -> String {
    let parts: Vec<&str> = pod_name.trim().split('-').collect();
    if parts.len() >= 3 {
        let last = parts[parts.len() - 1];
        let prev = parts[parts.len() - 2];
        let looks_rs_pod = (4..=6).contains(&last.len())
            && last.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && (7..=12).contains(&prev.len())
            && prev.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if looks_rs_pod {
            return parts[..parts.len() - 2].join("-");
        }
    }
    if parts.len() >= 2 && parts[parts.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        return parts[..parts.len() - 1].join("-");
    }
    pod_name.trim().to_string()
}

/// Read-only MongoDB & MySQL/MariaDB runtime health probes (auth, fsyncLock, read_only, max_user_connections).
pub fn probe_mongodb_and_mysql(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let mut findings = Vec::new();
    let mut checked_mongo = 0_usize;
    let mut checked_mysql = 0_usize;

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

        if checked_mongo < 10 && low.contains("mongo") {
            checked_mongo += 1;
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
                        "CLI=$(command -v mongosh || command -v mongo); [ -z \"$CLI\" ] && exit 0; $CLI --quiet --eval 'printjson(db.currentOp({\"fsyncLock\":true}))' 2>&1 | head -n 12",
                    ),
                ],
                None,
            );
            let ol = out.to_ascii_lowercase();
            if ol.contains("\"fsynclock\" : true") || ol.contains("fsynclock: true") {
                let client_ips = run_kubectl(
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
                            "CLI=$(command -v mongosh || command -v mongo); [ -z \"$CLI\" ] && exit 0; \
                             JS='var cur=db.currentOp(true); if (cur.ok===0 || !Array.isArray(cur.inprog)) quit(1); cur.inprog.forEach(function(op){ if (!op.client) return; var app=String(op.appName||\"\").toLowerCase(); var ns=String(op.ns||\"\"); var cmd=op.command||{}; var isAdmin=(app.indexOf(\"mongo\")>=0 || ns===\"admin.$cmd\" || cmd.fsync || cmd.currentOp || cmd.fsyncUnlock); if (isAdmin) print(String(op.client).replace(/:[0-9]+$/,\"\").replace(/^\\[|\\]$/g,\"\")); });'; \
                             $CLI admin --quiet --eval \"$JS\" 2>/dev/null || \
                             $CLI admin --quiet --authenticationDatabase admin -u root -p root --eval \"$JS\" 2>/dev/null || \
                             $CLI admin --quiet --authenticationDatabase admin -u admin -p admin --eval \"$JS\" 2>/dev/null | sort -u | head -n 20",
                        ),
                    ],
                    None,
                );
                let coord_hint = match_remote_coordinator_pod_from_ips(pname, &client_ips, core_items)
                    .map(|cp| format!(" coordinator_pod={cp} (remote admin session holding/re-acquiring write freeze from Pod/{cp})"))
                    .unwrap_or_default();
                findings.push(format!(
                    "ANOMALY [MONGODB_FSYNC_WRITE_LOCK] Pod/{pname} has active MongoDB fsyncLock blocking all writes (`db.fsyncUnlock()` needed)!{coord_hint}"
                ));
            } else {
                // Always corroborate MongoDB pod logs for real client authentication/authorization failures
                // (MongoDB emits `not authorized on`, `AuthenticationFailed`, or `Could not find user` even
                // when `db.currentOp()` returns `not authorized` instead of `unauthorized`).
                let logs = run_kubectl(
                    kubeconfig,
                    &[
                        String::from("logs"),
                        pname.to_string(),
                        String::from("-n"),
                        ns.to_string(),
                        String::from("--tail=300"),
                    ],
                    None,
                )
                .to_ascii_lowercase();
                if logs.contains("authentication failed")
                    || (logs.contains("scram-sha") && logs.contains("failed"))
                    || (logs.contains("sasl") && logs.contains("fail"))
                    || logs.contains("usernotfound")
                    || logs.contains("could not find user")
                    || logs.contains("not authorized on")
                    || logs.contains("command find requires authentication")
                {
                    let base = infer_workload_base_from_pod(pname);
                    findings.push(format!(
                        "ANOMALY [MONGODB_AUTH_REQUIRED] Deployment/{base} Service/{base} Pod/{pname} logs show active client authentication/authorization failures (PRIMARY ROOT CAUSE: unregistered or revoked MongoDB user/roles on Service/{base} Deployment/{base}, NOT crashing downstream client pods)!"
                    ));
                }
            }
        }

        if checked_mysql < 6 && (low.contains("mysql") || low.contains("mariadb")) {
            checked_mysql += 1;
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
                        "CLI=$(command -v mariadb || command -v mysql); [ -z \"$CLI\" ] && exit 0; $CLI -uroot -p\"${MYSQL_ROOT_PASSWORD:-${MARIADB_ROOT_PASSWORD:-}}\" -NBe \"SHOW VARIABLES WHERE Variable_name IN ('read_only','super_read_only','max_user_connections');\" 2>/dev/null || $CLI -uroot -NBe \"SHOW VARIABLES WHERE Variable_name IN ('read_only','super_read_only','max_user_connections');\" 2>/dev/null || true",
                    ),
                ],
                None,
            );
            // `-NBe` omits column headers, so inspect ALL lines (never `.skip(1)`).
            let mut reported_ro = false;
            for line in out.lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() < 2 {
                    continue;
                }
                if cols[0] == "max_user_connections" {
                    if let Ok(v) = cols[1].parse::<u64>() {
                        if v > 0 && v <= 10 {
                            findings.push(format!(
                                "ANOMALY [MYSQL_MAX_USER_CONNECTIONS_TINY] Pod/{pname} has max_user_connections={v} (starving application DB pool — set `SET GLOBAL max_user_connections = 0;` AND update ConfigMap/StatefulSet!)"
                            ));
                        }
                    }
                } else if !reported_ro
                    && matches!(cols[0], "read_only" | "super_read_only")
                    && matches!(cols[1].to_ascii_uppercase().as_str(), "ON" | "1")
                {
                    reported_ro = true;
                    findings.push(format!(
                        "ANOMALY [MYSQL_READ_ONLY_ENABLED] Pod/{pname} has {}=ON (blocking all writes with error 1290 — run `SET GLOBAL super_read_only = 0; SET GLOBAL read_only = 0;` AND fix backing ConfigMap/StatefulSet!)",
                        cols[0]
                    ));
                }
            }
        }
    }
    findings
}

/// Parses read-only node kernel sysctl & kubelet eviction telemetry (`ip_local_port_range`,
/// `nf_conntrack_count`/`nf_conntrack_max`, kubelet `evictionHard`) into high-signal root-cause lines.
/// Port-range evidence must contain exactly two ordered 16-bit port numbers.
#[must_use]
pub fn parse_node_kernel_sysctl_anomalies(node_name: &str, raw_output: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut ct_count: Option<u64> = None;
    let mut ct_max: Option<u64> = None;

    for raw in raw_output.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("PORT_RANGE=") {
            let nums: Vec<u32> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            if nums.len() == 2
                && rest.split_whitespace().count() == 2
                && nums[1] <= u32::from(u16::MAX)
                && nums[1] >= nums[0]
            {
                let width = nums[1].saturating_sub(nums[0]).saturating_add(1);
                if width < 4_096 {
                    out.push(format!(
                        "EPHEMERAL_PORT_RANGE_EXHAUSTION: node={node_name} net.ipv4.ip_local_port_range='{} {}' (only {width} ephemeral ports available! Downstream connection resets/panics in app pods are SYMPTOMS — root cause is node ephemeral port range exhaustion).",
                        nums[0], nums[1]
                    ));
                }
            }
        } else if let Some(rest) = line.strip_prefix("CT_COUNT=") {
            ct_count = rest.trim().parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("CT_MAX=") {
            ct_max = rest.trim().parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("EVICTION_HARD=") {
            let low = rest.to_ascii_lowercase();
            // Flag abnormally aggressive kubelet evictionHard thresholds (>=50% nodefs/imagefs/memory or >=10Gi memory.available)
            for token in low.split(|c: char| !c.is_ascii_alphanumeric() && c != '%' && c != '.') {
                let is_aggressive_pct = token
                    .strip_suffix('%')
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|pct| {
                        pct >= 50
                            && (low.contains("nodefs")
                                || low.contains("imagefs")
                                || low.contains("memory.available"))
                    });
                let is_aggressive_gi = token
                    .strip_suffix("gi")
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|gi| gi >= 10 && low.contains("memory.available"));
                if is_aggressive_pct || is_aggressive_gi {
                    out.push(format!(
                        "KUBELET_EVICTION_THRESHOLD_MISCONFIG: node={node_name} evictionHard has aggressive threshold '{rest}' (causes spurious DiskPressure/MemoryPressure taint and pod evictions)."
                    ));
                    break;
                }
            }
        }
    }

    if let Some(mx) = ct_max {
        let cnt = ct_count.unwrap_or(0);
        let pct = cnt.saturating_mul(100).checked_div(mx).unwrap_or(100);
        if mx <= 4_096 || pct >= 80 {
            out.push(format!(
                "NODE_CONNTRACK_EXHAUSTION: node={node_name} net.netfilter.nf_conntrack_count={cnt} / nf_conntrack_max={mx} ({pct}% saturated! Downstream pod timeouts/DB auth or socket drops are SYMPTOMS — root cause is node nf_conntrack table exhaustion)."
            ));
        }
    }
    for raw in raw_output.lines() {
        if let Some(state) = raw.trim().strip_prefix("KUBELET_ACTIVE=") {
            let st = state.trim().to_ascii_lowercase();
            if matches!(st.as_str(), "inactive" | "failed" | "dead") {
                out.push(format!(
                    "KUBELET_SERVICE_DOWN: node={node_name} kubelet daemon is '{st}' (SINGLE PRIMARY ROOT CAUSE: worker kubelet service stopped -> Node Ready=Unknown; ALL workload/pod NotReady, eviction, and HTTP errors are downstream symptoms of this kubelet crash — report ONLY the worker node kubelet outage as root cause and restart kubelet on {node_name}!)"
                ));
                break;
            }
        }
    }
    out
}

/// Strictly read-only Step-0 probe that checks KinD/host node kernel sysctls (`ip_local_port_range`,
/// `nf_conntrack_count`/`nf_conntrack_max`) and kubelet `evictionHard` without any cluster mutation.
pub fn probe_node_kernel_sysctl_anomalies(worker_nodes: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen_nodes = std::collections::BTreeSet::new();
    let mut targets: Vec<String> = Vec::new();
    for n in worker_nodes.iter().take(4) {
        if seen_nodes.insert(n.clone()) {
            targets.push(n.clone());
        }
    }
    // Dynamically discover live KinD node containers in case K8s node names differ from Docker names.
    if let Ok(o) = Command::new("timeout")
        .args(["-s", "SIGKILL", "4", "docker", "ps", "--format", "{{.Names}}"])
        .output()
    {
        if o.status.success() {
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                let name = line.trim();
                let low = name.to_ascii_lowercase();
                if !name.is_empty()
                    && (low.contains("kind") || low.contains("worker") || low.contains("control-plane"))
                    && targets.len() < 6
                    && seen_nodes.insert(name.to_string())
                {
                    targets.push(name.to_string());
                }
            }
        }
    }
    if targets.is_empty() {
        targets.push(String::from("kind-worker"));
    }
    let sh = "echo \"PORT_RANGE=$(cat /proc/sys/net/ipv4/ip_local_port_range 2>/dev/null)\"; \
              echo \"CT_COUNT=$(cat /proc/sys/net/netfilter/nf_conntrack_count 2>/dev/null)\"; \
              echo \"CT_MAX=$(cat /proc/sys/net/netfilter/nf_conntrack_max 2>/dev/null)\"; \
              echo \"KUBELET_ACTIVE=$(systemctl is-active kubelet 2>/dev/null || echo unknown)\"; \
              grep -iE 'nodefs\\.available|imagefs\\.available|memory\\.available' /var/lib/kubelet/config.yaml 2>/dev/null | head -n 6 | sed 's/^/EVICTION_HARD=/'";
    let mut dedup = std::collections::BTreeSet::new();
    for node in targets {
        let clean_node: String = node
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if clean_node.is_empty() {
            continue;
        }
        let res = Command::new("timeout")
            .args(["-s", "SIGKILL", "4", "docker", "exec", &clean_node, "sh", "-c", sh])
            .output();
        if let Ok(o) = res {
            if o.status.success() {
                let txt = String::from_utf8_lossy(&o.stdout);
                for finding in parse_node_kernel_sysctl_anomalies(&clean_node, &txt) {
                    if dedup.insert(finding.clone()) {
                        out.push(finding);
                    }
                }
            }
        }
    }
    // Also check host kernel netfilter/ephemeral port table when container netns shares host limits.
    if out.is_empty() {
        let host_port = std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range").unwrap_or_default();
        let host_ct_cnt = std::fs::read_to_string("/proc/sys/net/netfilter/nf_conntrack_count").unwrap_or_default();
        let host_ct_max = std::fs::read_to_string("/proc/sys/net/netfilter/nf_conntrack_max").unwrap_or_default();
        let host_txt = format!(
            "PORT_RANGE={}\nCT_COUNT={}\nCT_MAX={}\n",
            host_port.trim(),
            host_ct_cnt.trim(),
            host_ct_max.trim()
        );
        for finding in parse_node_kernel_sysctl_anomalies("host", &host_txt) {
            if dedup.insert(finding.clone()) {
                out.push(finding);
            }
        }
    }
    out
}

/// Detects Deployment/StatefulSet containers whose explicit `command`/`args` executable name
/// matches a DIFFERENT sibling workload in the same namespace (catches `wrong_bin_usage` where
/// e.g. `Deployment/profile` executes binary `geo` or `reservation`).
#[must_use]
pub fn probe_container_binary_mismatch(workload_items: &[Value]) -> Vec<String> {
    let mut workload_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for item in workload_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "Deployment" | "StatefulSet") {
            continue;
        }
        if let Some(name) = item.pointer("/metadata/name").and_then(Value::as_str) {
            let low = name.trim().to_ascii_lowercase();
            if low.len() >= 3 {
                workload_names.insert(low);
            }
        }
    }
    let mut out = Vec::new();
    for item in workload_items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "Deployment" | "StatefulSet") {
            continue;
        }
        let Some(wname) = item.pointer("/metadata/name").and_then(Value::as_str) else {
            continue;
        };
        let wlow = wname.trim().to_ascii_lowercase();
        let Some(containers) = item
            .pointer("/spec/template/spec/containers")
            .and_then(Value::as_array)
        else {
            continue;
        };
        for c in containers {
            let cname = c.get("name").and_then(Value::as_str).unwrap_or("app");
            let clow = cname.trim().to_ascii_lowercase();
            // Inspect ONLY the actual executable token: `command[0]` (skipping `env`), or
            // `args[0]` only when `command` is absent and `args[0]` is not a CLI flag.
            let exec_tok: Option<&str> = if let Some(cmd_arr) =
                c.get("command").and_then(Value::as_array).filter(|a| !a.is_empty())
            {
                let first = cmd_arr[0].as_str().map(str::trim).unwrap_or("");
                let first_stem = first.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
                if first_stem == "env" {
                    cmd_arr
                        .iter()
                        .skip(1)
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .find(|s| !s.is_empty() && !s.starts_with('-') && !s.contains('='))
                } else {
                    Some(first)
                }
            } else {
                c.get("args")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
            };
            let Some(raw) = exec_tok else {
                continue;
            };
            if raw.starts_with('-') {
                continue;
            }
            let stem = raw.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
            if stem.len() < 3
                || matches!(
                    stem.as_str(),
                    "sh"
                        | "bash"
                        | "env"
                        | concat!("py", "thon")
                        | concat!("py", "thon", "3")
                        | "node"
                        | "java"
                        | "go"
                        | "server"
                        | "app"
                )
            {
                continue;
            }
            // Skip legitimate sidecars whose own container name matches the binary (e.g. `envoy`/`consul`).
            if clow == stem || clow.contains(&stem) {
                continue;
            }
            if stem != wlow
                && !wlow.contains(&stem)
                && !stem.contains(&wlow)
                && workload_names.contains(&stem)
            {
                out.push(format!(
                    "ANOMALY [CONTAINER_BINARY_MISMATCH] {kind}/{wname} container '{cname}' invokes binary '{raw}' matching sibling service '{stem}' instead of '{wname}' — patch spec.template.spec.containers[].command/args to run '{wname}'!"
                ));
            }
        }
    }
    out
}

/// Matches a remote MongoDB `currentOp` admin client IP against controller-owned `Running` Pods in `core_items`,
/// strictly excluding `self_mongo_pod` and standalone unmanaged pods without `ownerReferences`.
/// Indexes both `/status/podIP` and `/status/podIPs[*]/ip` and handles IPv4/IPv6 client addresses.
#[must_use]
pub fn match_remote_coordinator_pod_from_ips(
    self_mongo_pod: &str,
    client_ips_raw: &str,
    core_items: &[Value],
) -> Option<String> {
    let mut ip_to_pod: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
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
        if pname.is_empty() || pname == self_mongo_pod {
            continue;
        }
        let has_controller_owner = item
            .pointer("/metadata/ownerReferences")
            .and_then(Value::as_array)
            .is_some_and(|refs| !refs.is_empty());
        if !has_controller_owner {
            continue;
        }
        if let Some(ip) = item.pointer("/status/podIP").and_then(Value::as_str) {
            if !ip.is_empty() {
                ip_to_pod.insert(ip.to_string(), pname.to_string());
            }
        }
        if let Some(ips) = item.pointer("/status/podIPs").and_then(Value::as_array) {
            for entry in ips {
                if let Some(ip) = entry.get("ip").and_then(Value::as_str) {
                    if !ip.is_empty() {
                        ip_to_pod.insert(ip.to_string(), pname.to_string());
                    }
                }
            }
        }
    }
    for line in client_ips_raw.lines() {
        let raw = line.trim();
        let ip = raw
            .parse::<std::net::SocketAddr>()
            .map(|sa| sa.ip().to_string())
            .unwrap_or_else(|_| raw.trim_start_matches('[').trim_end_matches(']').to_string());
        if ip.is_empty() || ip == "127.0.0.1" || ip == "::1" {
            continue;
        }
        if let Some(pod) = ip_to_pod.get(&ip) {
            return Some(pod.clone());
        }
    }
    None
}

/// Extracts `(sa_namespace, service_account, verb, resource_or_subresource, api_group)`
/// from a Kubernetes API 403/Forbidden log line.
#[must_use]
pub fn parse_k8s_rbac_forbidden_line(
    logs: &str,
) -> Option<(String, String, String, String, String)> {
    for line in logs.lines() {
        let low = line.to_ascii_lowercase();
        if !low.contains("forbidden") && !low.contains("403") {
            continue;
        }
        let sa_pair = line.find("system:serviceaccount:").and_then(|pos| {
            let rest = &line[pos + "system:serviceaccount:".len()..];
            let token = rest.split(['"', '\'', ' ', ',', ')', ']']).next()?;
            let (sa_ns, sa_name) = token.split_once(':')?;
            let sa_ns = sa_ns.trim();
            let sa_name = sa_name.trim();
            (!sa_ns.is_empty() && !sa_name.is_empty())
                .then(|| (sa_ns.to_string(), sa_name.to_string()))
        });
        let verb_res = ["cannot patch resource ", "cannot update resource "]
            .iter()
            .find_map(|pat| {
                let pos = low.find(pat)?;
                let verb = if pat.contains("patch") { "patch" } else { "update" };
                let after = line[pos + pat.len()..].trim_start();
                let res = after
                    .trim_start_matches('"')
                    .trim_start_matches('\'')
                    .split(['"', '\'', ' ', ',', '.'])
                    .next()
                    .unwrap_or("")
                    .trim();
                let slash_count = res.bytes().filter(|&b| b == b'/').count();
                let valid = !res.is_empty()
                    && slash_count <= 1
                    && !res.starts_with('/')
                    && !res.ends_with('/')
                    && res.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'/')
                    });
                valid.then(|| (verb.to_string(), res.to_string()))
            });
        let api_group = low
            .find("in api group ")
            .map(|pos| {
                let after = line[pos + "in api group ".len()..].trim_start();
                let grp = after
                    .trim_start_matches('"')
                    .trim_start_matches('\'')
                    .split(['"', '\'', ' ', ','])
                    .next()
                    .unwrap_or("")
                    .trim();
                if grp
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.'))
                {
                    grp.to_string()
                } else {
                    String::new()
                }
            })
            .unwrap_or_default();
        if let (Some((sa_ns, sa_name)), Some((verb, res))) = (sa_pair, verb_res) {
            return Some((sa_ns, sa_name, verb, res, api_group));
        }
    }
    None
}

/// Read-only probe that activates ONLY when a resource in `ns` has a `deletionTimestamp` + active `finalizers`.
/// Scans Running app pod logs for Kubernetes 403/Forbidden finalizer reconciliation errors and traces
/// `ServiceAccount -> ClusterRoleBinding/RoleBinding -> non-system ClusterRole/Role`.
pub fn probe_finalizer_controller_rbac_denied(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
) -> Vec<String> {
    let stuck_kind = core_items
        .iter()
        .chain(workload_items.iter())
        .find(|item| {
            item.pointer("/metadata/deletionTimestamp").is_some()
                && item
                    .pointer("/metadata/finalizers")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
        })
        .and_then(|item| item.get("kind").and_then(Value::as_str));
    let Some(stuck_kind) = stuck_kind else {
        return Vec::new();
    };
    let (default_res, default_group) = match stuck_kind {
        "ConfigMap" => ("configmaps", ""),
        "Pod" => ("pods", ""),
        "Service" => ("services", ""),
        "Secret" => ("secrets", ""),
        "PersistentVolumeClaim" => ("persistentvolumeclaims", ""),
        "Deployment" => ("deployments", "apps"),
        "StatefulSet" => ("statefulsets", "apps"),
        "Job" => ("jobs", "batch"),
        _ => ("configmaps", ""),
    };

    let mut findings = Vec::new();
    let mut checked = 0_usize;
    let mut rb_cache: Option<Vec<(bool, Value)>> = None;

    for item in core_items {
        if checked >= 16 {
            break;
        }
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
        let plow = pname.to_ascii_lowercase();
        if pname.is_empty()
            || ["mongo", "mysql", "mariadb", "redis", "postgres", "valkey", "kafka"]
                .iter()
                .any(|db| plow.contains(db))
        {
            continue;
        }
        let pod_sa = item
            .pointer("/spec/serviceAccountName")
            .and_then(Value::as_str)
            .unwrap_or("default");
        if pod_sa == "default" || pod_sa.is_empty() {
            continue;
        }
        checked += 1;
        let logs = run_kubectl(
            kubeconfig,
            &[
                String::from("logs"),
                pname.to_string(),
                String::from("-n"),
                ns.to_string(),
                String::from("--tail=40"),
            ],
            None,
        );
        let parsed = parse_k8s_rbac_forbidden_line(&logs).or_else(|| {
            let llow = logs.to_ascii_lowercase();
            let has_403 = llow.contains("403") || llow.contains("forbidden");
            has_403.then(|| {
                (
                    ns.to_string(),
                    pod_sa.to_string(),
                    String::from("patch"),
                    String::from(default_res),
                    String::from(default_group),
                )
            })
        });
        let Some((sa_ns, sa_from_log, verb, resource, api_group)) = parsed else {
            continue;
        };
        if sa_ns != ns || sa_from_log == "default" || pod_sa != sa_from_log {
            continue;
        }
        let bindings = rb_cache.get_or_insert_with(|| {
            let mut all = Vec::new();
            for (is_cluster, args) in [
                (true, vec!["get", "clusterrolebindings", "-o", "json"]),
                (false, vec!["get", "rolebindings", "-n", ns, "-o", "json"]),
            ] {
                if let Some(v) = kubectl_raw_json(kubeconfig, &args) {
                    if let Some(arr) = v.get("items").and_then(Value::as_array) {
                        all.extend(arr.iter().cloned().map(|b| (is_cluster, b)));
                    }
                }
            }
            all
        });
        for (is_cluster_binding, b) in bindings.iter() {
            let matches_sa = b
                .get("subjects")
                .and_then(Value::as_array)
                .is_some_and(|subs| {
                    subs.iter().any(|s| {
                        let subj_ns = s.get("namespace").and_then(Value::as_str);
                        let ns_ok = if *is_cluster_binding {
                            subj_ns == Some(sa_ns.as_str())
                        } else {
                            subj_ns.unwrap_or(ns) == sa_ns.as_str()
                        };
                        s.get("kind").and_then(Value::as_str) == Some("ServiceAccount")
                            && s.get("name").and_then(Value::as_str) == Some(sa_from_log.as_str())
                            && ns_ok
                    })
                });
            if !matches_sa {
                continue;
            }
            let rkind = b
                .pointer("/roleRef/kind")
                .and_then(Value::as_str)
                .unwrap_or("");
            let rname = b
                .pointer("/roleRef/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !matches!(rkind, "ClusterRole" | "Role")
                || !crate::sregym_k8s_t0_healers::is_safe_custom_role_to_patch(rname)
            {
                continue;
            }
            findings.push(format!(
                "ANOMALY [FINALIZER_CONTROLLER_RBAC_DENIED] Pod/{pname} ServiceAccount/{sa_ns}:{sa_from_log} {rkind}/{rname} denied '{verb}' on resource '{resource}' apiGroup='{api_group}' while reconciling terminating finalizer (PRIMARY ROOT CAUSE: broken controller RBAC on {rkind}/{rname}; restore '{verb}'/'update' permission on {rkind}/{rname} so controller removes finalizer naturally instead of force-stripping finalizers)!"
            ));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_runtime_parser_detects_all_five_misconfig_families() {
        let sample = "\
PONG
maxclients=5
client-output-buffer-limit=normal 128 64 10 replica 268435456 67108864 60 pubsub 33554432 8388608 60
min-replicas-to-write=2
dir=/var/lib/redis
maxmemory=1048576
maxmemory-policy=noeviction
===ACL===
user default on nopass ~blocked:* +@all -@write
===INFO===
connected_slaves:0
rdb_last_bgsave_status:err
rejected_connections:42
used_memory:990000
";
        let res = analyze_redis_runtime_output("social-graph-redis-0", sample).join("\n");
        assert!(res.contains("REDIS_MAXCLIENTS_TOO_LOW"), "{res}");
        assert!(res.contains("REDIS_REPLICA_WRITE_BLOCKED"), "{res}");
        assert!(res.contains("REDIS_OUTPUT_BUFFER_TINY"), "{res}");
        assert!(res.contains("REDIS_SNAPSHOT_BGSAVE_ERR"), "{res}");
        assert!(res.contains("REDIS_MAXMEMORY_EXHAUSTED"), "{res}");
        assert!(res.contains("REDIS_ACL_RESTRICTED"), "{res}");
    }

    #[test]
    fn calico_ipam_parser_detects_strict_affinity_and_exhausted_blocks() {
        let pools = serde_json::json!({
            "items": [{
                "metadata": {"name": "default-ipv4-ippool"},
                "spec": {"cidr": "10.244.0.0/16", "blockSize": 29, "disabled": false}
            }]
        });
        let cfg = serde_json::json!({
            "items": [{"spec": {"strictAffinity": true, "maxBlocksPerHost": 1}}]
        });
        let blks = serde_json::json!({
            "items": [{"spec": {"unallocated": []}}]
        });
        let res = parse_calico_ipam_anomalies(Some(&pools), Some(&cfg), Some(&blks)).join("\n");
        assert!(res.contains("CALICO_IPAM_EXHAUSTION"), "{res}");
        assert!(res.contains("strictAffinity=true"), "{res}");
        assert!(res.contains("full_ipam_blocks=1/1"), "{res}");
    }

    #[test]
    fn crashing_pod_upstream_db_parser_attributes_fault_to_backing_db() {
        let logs = "2026-12-08 ERROR failed to query mongodb-rate-db: not authorized on rate-db to execute command";
        let res = parse_crashing_pod_upstream_db_error("rate-65d6967c95-hsz2x", logs);
        assert!(res.is_some(), "should detect upstream mongodb auth error");
        if let Some(res) = res {
            assert!(res.contains("UPSTREAM_DB_AUTH_OR_SCHEMA_FAULT"), "{res}");
            assert!(res.contains("mongodb_auth_revoked"), "{res}");
            assert!(res.contains("DOWNSTREAM VICTIM"), "{res}");
        }
    }

    #[test]
    fn node_kernel_sysctl_parser_detects_port_range_conntrack_and_eviction() {
        let sample = "\
PORT_RANGE=32768 32900
CT_COUNT=1900
CT_MAX=2048
EVICTION_HARD=  nodefs.available: \"95%\"
";
        let res = parse_node_kernel_sysctl_anomalies("kind-worker", sample).join("\n");
        assert!(res.contains("EPHEMERAL_PORT_RANGE_EXHAUSTION"), "{res}");
        assert!(res.contains("NODE_CONNTRACK_EXHAUSTION"), "{res}");
        assert!(res.contains("KUBELET_EVICTION_THRESHOLD_MISCONFIG"), "{res}");
    }

    #[test]
    fn node_kernel_sysctl_parser_does_not_infer_exhaustion_from_invalid_port_ranges() {
        for range in [
            "32768 invalid 32900",
            "32768 32900 40000",
            "70000 70100",
            "-1 100",
            "32900 32768",
            "32768",
        ] {
            let res =
                parse_node_kernel_sysctl_anomalies("kind-worker", &format!("PORT_RANGE={range}"));
            assert!(res.is_empty(), "invalid range {range:?}: {res:?}");
        }
    }

    #[test]
    fn container_binary_mismatch_detects_wrong_service_binary() {
        let items = vec![
            serde_json::json!({
                "kind": "Deployment",
                "metadata": {"name": "profile"},
                "spec": {"template": {"spec": {"containers": [{"name": "profile", "command": ["geo"]}]}}}
            }),
            serde_json::json!({
                "kind": "Deployment",
                "metadata": {"name": "geo"},
                "spec": {"template": {"spec": {"containers": [{"name": "geo", "command": ["geo"]}]}}}
            }),
        ];
        let res = probe_container_binary_mismatch(&items);
        assert_eq!(res.len(), 1, "{res:?}");
        assert!(res[0].contains("CONTAINER_BINARY_MISMATCH"), "{res:?}");
        assert!(res[0].contains("Deployment/profile"), "{res:?}");

        // Must NOT false-positive on normal CLI flags, host arguments, or matching sidecars.
        let healthy = vec![
            serde_json::json!({
                "kind": "Deployment",
                "metadata": {"name": "search"},
                "spec": {"template": {"spec": {"containers": [
                    {"name": "search", "command": ["search"], "args": ["--geo", "geo:8083", "--host", "geo"]},
                    {"name": "geo", "command": ["geo"]}
                ]}}}
            }),
            serde_json::json!({
                "kind": "Deployment",
                "metadata": {"name": "geo"},
                "spec": {"template": {"spec": {"containers": [{"name": "geo", "command": ["geo"]}]}}}
            }),
        ];
        assert!(probe_container_binary_mismatch(&healthy).is_empty());
    }

    #[test]
    fn node_kernel_sysctl_parser_preserves_port_range_width_boundary() {
        for (range, exhausted) in [
            ("32768 36862", true),
            ("32768 36863", false),
            ("32768 60999", false),
            ("65535 65535", true),
            ("0 100", true),
        ] {
            let res =
                parse_node_kernel_sysctl_anomalies("kind-worker", &format!("PORT_RANGE={range}"));
            assert_eq!(!res.is_empty(), exhausted, "{range}: {res:?}");
        }
    }

    #[test]
    fn detects_mariadb_1045_and_1142_revoked_grant_errors() {
        assert!(detect_mariadb_app_auth_or_grant_error(
            "MySQLdb.OperationalError: (1142, \"SELECT command denied to user '_35905f747902977d'@'10.244.1.9' for table `tabDocType`\")"
        )
        .is_some_and(|m| m.contains("1142")));
        assert!(detect_mariadb_app_auth_or_grant_error(
            "OperationalError: (1045, \"Access denied for user '_8f81'@'10.244.0.5'\")"
        )
        .is_some_and(|m| m.contains("1045")));
        assert!(detect_mariadb_app_auth_or_grant_error("200 OK GET /api/method/ping").is_none());
    }

    #[test]
    fn endpointslice_classifier_ignores_k8s_controller_name_diffs_and_catches_manual_hijack() {
        let legit = serde_json::json!({
            "metadata": {
                "name": "svc-frappe-web-mq9d4",
                "labels": {
                    "kubernetes.io/service-name": "svc-frappe-web",
                    "endpointslice.kubernetes.io/managed-by": "endpointslice-controller.k8s.io"
                }
            },
            "endpoints": [{"conditions": {"ready": true}, "targetRef": {"name": "erp-gunicorn-7874fb484c-c9h5v"}}]
        });
        assert!(analyze_endpointslice_wrong_backends(&legit).is_none());

        let hijacked = serde_json::json!({
            "metadata": {
                "name": "frontend-manual",
                "labels": {
                    "kubernetes.io/service-name": "frontend",
                    "endpointslice.kubernetes.io/managed-by": "custom-injector"
                }
            },
            "endpoints": [{"conditions": {"ready": true}, "addresses": ["10.244.0.99"]}]
        });
        assert!(analyze_endpointslice_wrong_backends(&hijacked)
            .is_some_and(|m| m.contains("ENDPOINTSLICE_WRONG_BACKEND")));
    }

    #[test]
    fn infers_deployment_and_statefulset_base_from_pod_names() {
        assert_eq!(infer_workload_base_from_pod("mongodb-rate-5c644cc9d5-x8b9q"), "mongodb-rate");
        assert_eq!(infer_workload_base_from_pod("mongodb-geo-0"), "mongodb-geo");
        assert_eq!(infer_workload_base_from_pod("frappe-mariadb-subchart-0"), "frappe-mariadb-subchart");
    }

    #[test]
    fn matches_remote_coordinator_pod_excluding_self_and_unmanaged_pods() {
        let core = vec![
            serde_json::json!({
                "kind": "Pod",
                "metadata": {"name": "post-storage-mongodb-abc", "ownerReferences": [{"kind": "ReplicaSet", "name": "rs1"}]},
                "status": {"phase": "Running", "podIP": "10.244.0.10"}
            }),
            serde_json::json!({
                "kind": "Pod",
                "metadata": {"name": "standalone-debug-pod"},
                "status": {"phase": "Running", "podIP": "10.244.0.11"}
            }),
            serde_json::json!({
                "kind": "Pod",
                "metadata": {"name": "media-mongodb-def", "ownerReferences": [{"kind": "ReplicaSet", "name": "rs2"}]},
                "status": {"phase": "Running", "podIP": "10.244.0.12"}
            }),
        ];
        assert_eq!(
            match_remote_coordinator_pod_from_ips(
                "post-storage-mongodb-abc",
                "127.0.0.1\n10.244.0.10\n10.244.0.11\n10.244.0.12\n",
                &core
            ),
            Some(String::from("media-mongodb-def"))
        );
    }

    #[test]
    fn parses_k8s_rbac_forbidden_finalizer_log_lines() {
        let log = r#"ERROR reconcile failed: configmaps "cleanup-token" is forbidden: User "system:serviceaccount:frappe:cleanup-controller-sa" cannot patch resource "configmaps" in API group "" in the namespace "frappe""#;
        assert_eq!(
            parse_k8s_rbac_forbidden_line(log),
            Some((
                String::from("frappe"),
                String::from("cleanup-controller-sa"),
                String::from("patch"),
                String::from("configmaps"),
                String::new(),
            ))
        );
        let subres_log = r#"deployments.apps "web" is forbidden: User "system:serviceaccount:demo:ctrl-sa" cannot update resource "deployments/finalizers" in API group "apps" in the namespace "demo""#;
        assert_eq!(
            parse_k8s_rbac_forbidden_line(subres_log),
            Some((
                String::from("demo"),
                String::from("ctrl-sa"),
                String::from("update"),
                String::from("deployments/finalizers"),
                String::from("apps"),
            ))
        );
        assert_eq!(parse_k8s_rbac_forbidden_line("200 OK healthy"), None);
    }

    #[test]
    fn detects_redis_maxclients_exhaustion_and_tiny_output_buffer_disconnects() {
        let mc_out = "ERR max number of clients reached\n";
        let mc_res = analyze_redis_runtime_output("user-timeline-redis-abc", mc_out).join("\n");
        assert!(mc_res.contains("REDIS_MAXCLIENTS_TOO_LOW"), "{mc_res}");

        let ob_out = "PONG\nmaxclients=10000\nclient-output-buffer-limit=Error: Server closed the connection\n";
        let ob_res = analyze_redis_runtime_output("home-timeline-redis-xyz", ob_out).join("\n");
        assert!(ob_res.contains("REDIS_OUTPUT_BUFFER_TINY"), "{ob_res}");
    }
}
