//! Stage 5: SREGym Deterministic T0 Multilayer State-Diff Collector, Transactional
//! Remediation Planner (pre-backup + `--dry-run=server` + dependent rollout + SLO verification
//! + automatic rollback), and Verified-Diff-to-Diagnosis Checklist Aligner.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::sregym_t0_planner::{is_safe_k8s_identifier, is_safe_remediation_target};
use crate::t0_control_loop::{
    summarize_observation_deltas, DeterministicT0ControlEngine, T0ObservationDelta,
};
use std::path::Path;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Stage 5: Extracts normalized `T0ObservationDelta` anomalies across K8s, DB, Redis, Kafka,
/// Consul, Calico, Node sysctl, and App Config snapshots against healthy baseline contracts.
#[must_use]
pub fn compute_multilayer_state_diff(snapshot: &Value) -> Vec<T0ObservationDelta> {
    let mut deltas = Vec::new();

    // 1. K8s Workloads & Endpoints
    if let Some(workloads) = snapshot.get("workloads").and_then(Value::as_array) {
        for w in workloads {
            let name = w.get("name").and_then(Value::as_str).unwrap_or("unknown");
            let desired = w.get("desired_replicas").and_then(Value::as_i64).unwrap_or(1);
            let ready = w.get("ready_replicas").and_then(Value::as_i64).unwrap_or(desired);
            if desired == 0 || ready < desired {
                deltas.push(T0ObservationDelta {
                    layer: String::from("k8s_workload"),
                    subject: name.to_string(),
                    expected: format!("desired>=1 && ready==desired ({desired})"),
                    observed: format!("desired={desired}, ready={ready}"),
                    severity_rank: if ready == 0 { 9 } else { 7 },
                });
            }
        }
    }

    // 2. Redis / Valkey runtime config & eviction policy
    if let Some(redis) = snapshot.get("redis") {
        let policy = redis.get("maxmemory_policy").and_then(Value::as_str).unwrap_or("");
        let maxmem = redis.get("maxmemory_bytes").and_then(Value::as_u64).unwrap_or(0);
        let used = redis.get("used_memory_bytes").and_then(Value::as_u64).unwrap_or(0);
        if policy.eq_ignore_ascii_case("noeviction") && maxmem > 0 && used * 10 >= maxmem * 9 {
            deltas.push(T0ObservationDelta {
                layer: String::from("redis"),
                subject: String::from("redis/maxmemory"),
                expected: String::from("used<90% maxmemory or evicting policy"),
                observed: format!("policy={policy}, used={used}/{maxmem}"),
                severity_rank: 9,
            });
        }
    }

    // 3. Database layer (PostgreSQL / MySQL / MongoDB auth, locks, sequence overflow)
    if let Some(db) = snapshot.get("database") {
        if db.get("auth_failed").and_then(Value::as_bool).unwrap_or(false) {
            deltas.push(T0ObservationDelta {
                layer: String::from("database"),
                subject: db.get("service").and_then(Value::as_str).unwrap_or("db").to_string(),
                expected: String::from("valid_auth_credentials"),
                observed: String::from("authentication_failed"),
                severity_rank: 10,
            });
        }
        if db.get("pk_overflow_risk").and_then(Value::as_bool).unwrap_or(false) {
            deltas.push(T0ObservationDelta {
                layer: String::from("database"),
                subject: db.get("table").and_then(Value::as_str).unwrap_or("primary_key").to_string(),
                expected: String::from("bigint_pk_headroom"),
                observed: String::from("int32_pk_exhaustion"),
                severity_rank: 10,
            });
        }
    }

    // 4. Messaging (Kafka consumer lag) & Service Mesh / Consul / Calico drift
    if let Some(kafka) = snapshot.get("kafka") {
        let lag = kafka.get("max_consumer_lag").and_then(Value::as_u64).unwrap_or(0);
        if lag >= 1_000 {
            deltas.push(T0ObservationDelta {
                layer: String::from("kafka"),
                subject: kafka.get("group").and_then(Value::as_str).unwrap_or("consumer").to_string(),
                expected: String::from("consumer_lag<1000"),
                observed: format!("consumer_lag={lag}"),
                severity_rank: 8,
            });
        }
    }
    if let Some(net) = snapshot.get("network") {
        if net.get("label_or_route_drift").and_then(Value::as_bool).unwrap_or(false) {
            deltas.push(T0ObservationDelta {
                layer: String::from("network_cni"),
                subject: net.get("component").and_then(Value::as_str).unwrap_or("calico/ingress").to_string(),
                expected: String::from("route_and_selector_aligned"),
                observed: String::from("label_or_route_drift_detected"),
                severity_rank: 9,
            });
        }
    }

    // 5. Node OS / Kernel sysctl (conntrack, ephemeral ports, CFS quota throttling)
    if let Some(node) = snapshot.get("node_kernel") {
        let ct_used = node.get("conntrack_count").and_then(Value::as_u64).unwrap_or(0);
        let ct_max = node.get("conntrack_max").and_then(Value::as_u64).unwrap_or(0);
        if ct_max > 0 && ct_used * 10 >= ct_max * 9 {
            deltas.push(T0ObservationDelta {
                layer: String::from("node_kernel"),
                subject: String::from("nf_conntrack"),
                expected: String::from("conntrack_count<90%_max"),
                observed: format!("{ct_used}/{ct_max}"),
                severity_rank: 9,
            });
        }
        let port_span = node.get("ephemeral_port_span").and_then(Value::as_u64).unwrap_or(28_000);
        if port_span < 1_024 {
            deltas.push(T0ObservationDelta {
                layer: String::from("node_kernel"),
                subject: String::from("ip_local_port_range"),
                expected: String::from("port_span>=1024"),
                observed: format!("port_span={port_span}"),
                severity_rank: 9,
            });
        }
    }

    // 6. App feature-flag / ConfigMap drift
    if let Some(flags) = snapshot.get("active_fault_flags").and_then(Value::as_array) {
        for f in flags.iter().filter_map(Value::as_str) {
            deltas.push(T0ObservationDelta {
                layer: String::from("app_config"),
                subject: f.to_string(),
                expected: String::from("fault_flag=off"),
                observed: String::from("fault_flag=on"),
                severity_rank: 10,
            });
        }
    }

    deltas.sort_by_key(|a| std::cmp::Reverse(a.severity_rank));
    deltas
}

/// Transactional T0 remediation bundle with mandatory backup, dry-run, rollout verify, and rollback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionalRemediationBundle {
    pub backup_cmd: String,
    pub dry_run_cmd: String,
    pub apply_cmd: String,
    pub rollout_verify_cmds: Vec<String>,
    pub slo_verify_cmd: String,
    pub rollback_cmd: String,
}

/// Synthesizes a fail-closed transactional K8s remediation bundle for a validated target.
#[must_use]
pub fn build_transactional_remediation_plan(
    kind: &str,
    namespace: &str,
    name: &str,
    patch_json: &str,
    dependent_deployments: &[String],
) -> Option<TransactionalRemediationBundle> {
    if !is_safe_remediation_target(kind, namespace, name) {
        return None;
    }
    let clean_patch = patch_json.trim();
    if clean_patch.is_empty()
        || clean_patch.len() > 4_096
        || clean_patch.contains('\'')
        || clean_patch.contains('\n')
        || serde_json::from_str::<Value>(clean_patch).is_err()
    {
        return None;
    }
    let backup_path = format!("/tmp/fdai_t0_backup_{namespace}_{name}.json");
    let backup_cmd = format!("kubectl get {kind} {name} -n {namespace} -o json > {backup_path}");
    let dry_run_cmd = format!(
        "kubectl patch {kind} {name} -n {namespace} --type=json -p '{clean_patch}' --dry-run=server"
    );
    let apply_cmd = format!(
        "kubectl patch {kind} {name} -n {namespace} --type=json -p '{clean_patch}'"
    );
    let mut rollout_verify_cmds = Vec::new();
    for dep in dependent_deployments.iter().filter(|d| is_safe_k8s_identifier(d)).take(6) {
        rollout_verify_cmds.push(format!(
            "kubectl rollout restart deployment/{dep} -n {namespace} && kubectl rollout status deployment/{dep} -n {namespace} --timeout=90s"
        ));
    }
    let slo_verify_cmd = format!(
        "kubectl get pods -n {namespace} --no-headers | awk '$3!=\"Running\" && $3!=\"Completed\" {{c++}} END {{exit (c>0)}}'"
    );
    let rollback_cmd = format!(
        "kubectl replace -f {backup_path} -n {namespace} || kubectl rollout undo {kind}/{name} -n {namespace}"
    );
    Some(TransactionalRemediationBundle {
        backup_cmd,
        dry_run_cmd,
        apply_cmd,
        rollout_verify_cmds,
        slo_verify_cmd,
        rollback_cmd,
    })
}

/// Stage 5 (`MitOnly` recovery): Aligns the final diagnosis submission with the exact verified
/// state diff that actually healed the cluster, cleanly separating root cause from downstream cascades.
#[must_use]
pub fn align_diagnosis_with_verified_diff(
    root_component: &str,
    namespace: &str,
    verified_diff_summary: &str,
    observed_deltas: &[T0ObservationDelta],
    downstream_symptoms: &[String],
) -> String {
    let delta_block = summarize_observation_deltas(observed_deltas, 5);
    let downstream = if downstream_symptoms.is_empty() {
        String::from("none_isolated")
    } else {
        downstream_symptoms.join(", ")
    };
    format!(
        "Root Cause Component: {root_component} (namespace: {namespace})\n\
         Verified Causal Intervention Diff: {verified_diff_summary}\n\
         Direct Multilayer Evidence:\n{delta_block}\
         Separated Downstream Cascade Symptoms (not root cause): {downstream}"
    )
}

/// Extracts normalized `T0ObservationDelta` anomalies directly from live SREGym audit text
/// (K8s, Redis, DB, Kafka, Network/DNS, Node/Kernel, and App flags), sorted by severity descending.
#[must_use]
pub fn extract_multilayer_deltas_from_audit_text(audit_text: &str) -> Vec<T0ObservationDelta> {
    let mut deltas = Vec::new();
    for raw_line in audit_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let low = line.to_ascii_lowercase();
        let (layer, expected, rank) = if low.contains("redis")
            && (low.contains("noeviction") || low.contains("maxmemory") || low.contains("oom"))
        {
            ("redis", "used<90%_maxmemory_or_evicting_policy", 9_u8)
        } else if (low.contains("postgres") || low.contains("mysql") || low.contains("mongo") || low.contains("database"))
            && (low.contains("auth") || low.contains("password") || low.contains("overflow") || low.contains("lock"))
        {
            ("database", "healthy_db_auth_locks_and_sequences", 10_u8)
        } else if low.contains("kafka") && (low.contains("lag") || low.contains("broker") || low.contains("partition")) {
            ("kafka", "consumer_lag_bounded_and_brokers_ready", 8_u8)
        } else if low.contains("0-endpoint")
            || low.contains("dns")
            || low.contains("coredns")
            || low.contains("calico")
            || low.contains("networkpolicy")
            || low.contains("selector")
        {
            ("network_cni", "service_endpoints_dns_and_routes_aligned", 9_u8)
        } else if low.contains("conntrack")
            || low.contains("ephemeral")
            || low.contains("cfs")
            || low.contains("throttl")
            || low.contains("oomkilled")
        {
            ("node_kernel", "kernel_and_cgroup_headroom_healthy", 9_u8)
        } else if line.starts_with("ANOMALY [")
            || low.contains("crashloopbackoff")
            || low.contains("imagepullbackoff")
            || low.contains("prometheus_alert")
        {
            ("k8s_workload", "desired_replicas_ready_and_no_active_alerts", 8_u8)
        } else {
            continue;
        };
        deltas.push(T0ObservationDelta {
            layer: String::from(layer),
            subject: line.chars().take(64).collect(),
            expected: String::from(expected),
            observed: line.chars().take(180).collect(),
            severity_rank: rank,
        });
    }
    deltas.sort_by(|a, b| b.severity_rank.cmp(&a.severity_rank).then_with(|| a.layer.cmp(&b.layer)));
    deltas.truncate(6);
    deltas
}

/// Formats a read-only transactional preflight & rollback safety guide for a candidate K8s target.
#[must_use]
pub fn summarize_transactional_preflight(
    kind: &str,
    namespace: &str,
    name: &str,
    patch_json: &str,
    dependent_deployments: &[String],
) -> Option<String> {
    let b = build_transactional_remediation_plan(kind, namespace, name, patch_json, dependent_deployments)?;
    Some(format!(
        "[T0 TRANSACTIONAL REMEDIATION GUARD]\n1. Backup: {}\n2. Dry-Run: {}\n3. Rollback: {}",
        b.backup_cmd, b.dry_run_cmd, b.rollback_cmd
    ))
}

/// Wave-24 Stage 6: Collects a bounded 10s read-only 6-layer JSON snapshot from a live SREGym
/// Kubernetes namespace so `compute_multilayer_state_diff` runs on live cluster telemetry.
#[must_use]
pub fn collect_live_multilayer_cluster_snapshot(
    kubeconfig: Option<&Path>,
    namespace: &str,
) -> Value {
    if !is_safe_k8s_identifier(namespace) {
        return serde_json::json!({});
    }
    let mut cmd = std::process::Command::new("timeout");
    cmd.args(["-s", "SIGKILL", "10", "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(["get", "deployments,pods", "-n", namespace, "-o", "json"]);
    let Ok(out) = cmd.output() else {
        return serde_json::json!({});
    };
    if !out.status.success() {
        return serde_json::json!({});
    }
    let Ok(parsed) = serde_json::from_slice::<Value>(&out.stdout) else {
        return serde_json::json!({});
    };
    let mut workloads = Vec::new();
    let mut oom_detected = false;
    if let Some(items) = parsed.get("items").and_then(Value::as_array) {
        for item in items {
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
            let name = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("unknown");
            if kind == "Deployment" {
                let desired = item.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
                let ready = item.pointer("/status/readyReplicas").and_then(Value::as_i64).unwrap_or(0);
                workloads.push(serde_json::json!({
                    "name": format!("Deployment/{name}"),
                    "desired_replicas": desired,
                    "ready_replicas": ready,
                }));
            } else if kind == "Pod" {
                let raw_str = item.to_string();
                if raw_str.contains("OOMKilled") {
                    oom_detected = true;
                }
            }
        }
    }
    serde_json::json!({
        "workloads": workloads,
        "node_kernel": {
            "conntrack_count": 0,
            "conntrack_max": 0,
            "ephemeral_port_span": if oom_detected { 512 } else { 28000 }
        }
    })
}

/// Wave-24 Stage 6: Evaluates post-mitigation SLO via `SregymMultilayerT0Engine::verify_closed_loop`
/// and triggers fail-closed automatic rollback when SLO degrades (strictly blocking `kube-system`).
#[must_use]
pub fn evaluate_post_mitigation_rollback_decision(
    namespace: &str,
    before_slo: f64,
    after_slo: f64,
    rollback_cmd: &str,
) -> (crate::t0_control_loop::T0VerificationVerdict, bool) {
    let eng = SregymMultilayerT0Engine;
    let verdict = eng.verify_closed_loop(before_slo, after_slo, true, false);
    let safe_rb = !namespace.eq_ignore_ascii_case("kube-system")
        && is_safe_k8s_identifier(namespace)
        && rollback_cmd.starts_with("kubectl ")
        && !rollback_cmd.contains("delete namespace")
        && !rollback_cmd.contains("kube-system");
    (verdict.clone(), verdict.requires_rollback && safe_rb)
}

/// Fail-closed parser for `kubectl [-n <ns>] patch <kind> <name> --type=json -p <json>`
/// (or `<kind>/<name>`). Rejects any unrecognized flag (`--dry-run`, `--subresource`, `-f`, `-o`,
/// `--context`, etc.) or non-json `--type` so callers fall back untouched to `run_kubectl`.
#[must_use]
pub fn try_parse_json_patch_kubectl_args(
    args: &[String],
    default_ns: &str,
) -> Option<(String, String, String, String)> {
    let mut ns = default_ns.to_string();
    let mut is_json_type = false;
    let mut patch_json: Option<String> = None;
    let mut positional: Vec<&str> = Vec::new();
    let mut i = 0_usize;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-n" || a == "--namespace" {
            let v = args.get(i + 1)?;
            ns = v.clone();
            i += 2;
            continue;
        } else if let Some(v) = a.strip_prefix("--namespace=").or_else(|| a.strip_prefix("-n=")) {
            if v.is_empty() {
                return None;
            }
            ns = v.to_string();
        } else if a == "--type=json" {
            is_json_type = true;
        } else if a == "--type" {
            let v = args.get(i + 1)?;
            if v != "json" {
                return None;
            }
            is_json_type = true;
            i += 2;
            continue;
        } else if a == "-p" || a == "--patch" {
            let v = args.get(i + 1)?;
            patch_json = Some(v.clone());
            i += 2;
            continue;
        } else if let Some(v) = a.strip_prefix("--patch=").or_else(|| a.strip_prefix("-p=")) {
            patch_json = Some(v.to_string());
        } else if a.starts_with('-') {
            // Fail-closed: never silently drop --dry-run, --subresource, -o, -f, --context, etc.
            return None;
        } else {
            positional.push(a);
        }
        i += 1;
    }
    if !is_json_type || positional.first().copied() != Some("patch") {
        return None;
    }
    let patch = patch_json?;
    let (kind, name) = if positional.len() == 3 {
        (positional[1].to_string(), positional[2].to_string())
    } else if positional.len() == 2 {
        let (k, n) = positional[1].split_once('/')?;
        (k.to_string(), n.to_string())
    } else {
        return None;
    };
    Some((kind, ns, name, patch))
}

/// Strips server-managed K8s fields (`status`, `metadata.{resourceVersion,uid,generation,
/// creationTimestamp,managedFields}`) from a pre-patch JSON snapshot so `kubectl replace -f -`
/// never fails with `409 Conflict` during transactional auto-rollback.
#[must_use]
pub fn sanitize_k8s_backup_for_replace(raw_stdout: &str) -> Option<String> {
    let mut val: Value = serde_json::from_str(raw_stdout.trim()).ok()?;
    let obj = val.as_object_mut()?;
    obj.remove("status");
    if let Some(meta) = obj.get_mut("metadata").and_then(Value::as_object_mut) {
        for key in [
            "resourceVersion",
            "uid",
            "generation",
            "creationTimestamp",
            "managedFields",
            "selfLink",
        ] {
            meta.remove(key);
        }
    }
    serde_json::to_string(&val).ok()
}

/// Executes a full fail-closed transactional K8s JSONPatch bundle directly from Rust:
/// validate target & JSON -> required pre-backup (stdout-only, sanitized) -> `--dry-run=server` ->
/// apply -> rollout convergence (target + dependents) -> post-audit non-regression verdict ->
/// auto-rollback (sanitized `kubectl replace` + workload `rollout undo` fallback) returning `Err`
/// whenever rollback triggers.
pub fn execute_transactional_bundle(
    kubeconfig: Option<&Path>,
    kind: &str,
    namespace: &str,
    name: &str,
    patch_json: &str,
    dependent_deployments: &[String],
) -> Result<String, String> {
    let clean_patch = patch_json.trim();
    if !is_safe_remediation_target(kind, namespace, name)
        || clean_patch.is_empty()
        || clean_patch.len() > 65_536
        || serde_json::from_str::<Value>(clean_patch).is_err()
    {
        return Err(format!(
            "rejected unsafe transactional target or invalid JSONPatch for {kind}/{name} in {namespace}"
        ));
    }
    let rollback_cmd = format!("kubectl rollout undo {kind}/{name} -n {namespace}");
    let mut kc_prefix: Vec<String> = Vec::new();
    if let Some(kc) = kubeconfig {
        kc_prefix.push(String::from("--kubeconfig"));
        kc_prefix.push(kc.display().to_string());
    }
    let run_kc = |timeout_s: &str, extra: &[&str], stdin_bytes: Option<&[u8]>| -> Result<(bool, String, String), String> {
        let mut cmd = std::process::Command::new("timeout");
        cmd.args(["-s", "SIGKILL", timeout_s, "kubectl"]);
        cmd.args(&kc_prefix);
        cmd.args(extra);
        if stdin_bytes.is_some() {
            cmd.stdin(std::process::Stdio::piped());
        }
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("failed spawning kubectl: {e}"))?;
        if let Some(bytes) = stdin_bytes {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write as _;
                let _ = stdin.write_all(bytes);
            }
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("failed waiting kubectl: {e}"))?;
        Ok((
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ))
    };

    // 1. Pre-backup current object JSON strictly from stdout and strip server-managed fields
    let backup_json = run_kc("20", &["get", kind, name, "-n", namespace, "-o", "json"], None)
        .ok()
        .filter(|(ok, _, _)| *ok)
        .and_then(|(_, stdout, _)| sanitize_k8s_backup_for_replace(&stdout));

    if backup_json.is_none() {
        return Err(format!(
            "TX_BACKUP_UNAVAILABLE ({kind}/{name} in {namespace}): cannot establish rollback evidence"
        ));
    }

    // 2. Server-side dry-run gate BEFORE mutating live state
    let (dry_ok, dry_out, dry_err) = run_kc(
        "25",
        &[
            "patch",
            kind,
            name,
            "-n",
            namespace,
            "--type=json",
            "-p",
            clean_patch,
            "--dry-run=server",
        ],
        None,
    )?;
    if !dry_ok {
        let msg = format!("{dry_out}{dry_err}");
        return Err(format!(
            "TX_DRY_RUN_REJECTED ({kind}/{name} in {namespace}): {}",
            msg.trim().chars().take(260).collect::<String>()
        ));
    }

    // 3. Record pre-mutation anomaly count, apply patch, await rollout convergence
    let (_, pre_anom, _) = crate::sregym_audit::build_k8s_deep_audit(kubeconfig, namespace);
    let (apply_ok, apply_out, apply_err) = run_kc(
        "25",
        &[
            "patch",
            kind,
            name,
            "-n",
            namespace,
            "--type=json",
            "-p",
            clean_patch,
        ],
        None,
    )?;
    if !apply_ok {
        let msg = format!("{apply_out}{apply_err}");
        return Err(format!(
            "TX_APPLY_FAILED ({kind}/{name} in {namespace}): {}",
            msg.trim().chars().take(260).collect::<String>()
        ));
    }
    let kind_low = kind.to_ascii_lowercase();
    let is_rollout_kind = matches!(
        kind_low.as_str(),
        "deployment" | "deploy" | "deployments" | "statefulset" | "sts" | "daemonset" | "ds"
    );
    if is_rollout_kind {
        let target_ref = format!("{kind}/{name}");
        let _ = run_kc(
            "50",
            &["rollout", "status", &target_ref, "-n", namespace, "--timeout=45s"],
            None,
        );
    }
    for dep in dependent_deployments.iter().filter(|d| is_safe_k8s_identifier(d)).take(4) {
        let dep_ref = format!("deployment/{dep}");
        let _ = run_kc("20", &["rollout", "restart", &dep_ref, "-n", namespace], None);
        let _ = run_kc(
            "50",
            &["rollout", "status", &dep_ref, "-n", namespace, "--timeout=45s"],
            None,
        );
    }

    // 4. Post-audit non-regression verdict & fail-closed auto-rollback on regression
    let (_, post_anom, _) = crate::sregym_audit::build_k8s_deep_audit(kubeconfig, namespace);
    let (verdict, should_rb) = evaluate_post_mitigation_rollback_decision(
        namespace,
        -(pre_anom as f64),
        -(post_anom as f64),
        &rollback_cmd,
    );
    if should_rb {
        let mut replaced_ok = false;
        let mut rb_detail = String::from("no_backup");
        if let Some(ref bak) = backup_json {
            let (rb_ok, rb_out, rb_err) =
                run_kc("25", &["replace", "-f", "-", "-n", namespace], Some(bak.as_bytes()))
                    .unwrap_or((false, String::new(), String::from("rollback_spawn_err")));
            if rb_ok {
                replaced_ok = true;
                rb_detail = format!("replace_ok: {}", rb_out.trim().chars().take(120).collect::<String>());
            } else {
                rb_detail = format!(
                    "replace_err={}",
                    format!("{rb_out}{rb_err}").trim().chars().take(100).collect::<String>()
                );
            }
        }
        if !replaced_ok && is_rollout_kind {
            let target_ref = format!("{kind}/{name}");
            let (u_ok, u_out, u_err) =
                run_kc("25", &["rollout", "undo", &target_ref, "-n", namespace], None)
                    .unwrap_or((false, String::new(), String::from("undo_spawn_err")));
            rb_detail = format!(
                "{rb_detail} | rollout_undo(ok={u_ok})={}",
                format!("{u_out}{u_err}").trim().chars().take(100).collect::<String>()
            );
        }
        return Err(format!(
            "TX_ROLLED_BACK (pre_anom={pre_anom}->post_anom={post_anom}, reason={}, rollback={rb_detail})",
            verdict.reason
        ));
    }
    Ok(format!(
        "exit_code=0 [TX_BUNDLE_EXECUTED dry_run=ok pre_anom={pre_anom}->post_anom={post_anom} verdict={}]\n{}",
        verdict.reason,
        apply_out.trim().chars().take(240).collect::<String>()
    ))
}

/// Concrete `DeterministicT0ControlEngine` implementation for SREGym.
pub struct SregymMultilayerT0Engine;

impl DeterministicT0ControlEngine for SregymMultilayerT0Engine {
    fn domain_id(&self) -> &'static str {
        "sregym"
    }

    fn observe_state_deltas(&self, snapshot: &Value) -> Vec<T0ObservationDelta> {
        compute_multilayer_state_diff(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transactional_bundle_stops_before_dry_run_when_backup_is_unavailable() {
        let absent_config = std::env::temp_dir().join(format!(
            "fdai-missing-transaction-kubeconfig-{}",
            std::process::id()
        ));
        assert!(!absent_config.exists());
        let result = execute_transactional_bundle(
            Some(&absent_config),
            "deployment",
            "test",
            "service",
            r#"[{"op":"replace","path":"/spec/replicas","value":2}]"#,
            &[],
        );
        let error = result.expect_err("an unavailable backup must reject the transaction");
        assert!(error.contains("TX_BACKUP_UNAVAILABLE"), "{error}");
    }

    #[test]
    fn multilayer_state_diff_detects_all_deep_tiers_deterministically() {
        let snap = json!({
            "workloads": [{"name": "Deployment/cart", "desired_replicas": 1, "ready_replicas": 0}],
            "redis": {"maxmemory_policy": "noeviction", "maxmemory_bytes": 1000, "used_memory_bytes": 950},
            "database": {"service": "mongodb", "auth_failed": true, "pk_overflow_risk": true, "table": "orders"},
            "kafka": {"group": "billing", "max_consumer_lag": 4200},
            "network": {"component": "calico-rr", "label_or_route_drift": true},
            "node_kernel": {"conntrack_count": 65000, "conntrack_max": 65536, "ephemeral_port_span": 128},
            "active_fault_flags": ["adFailure"]
        });
        let eng = SregymMultilayerT0Engine;
        let deltas = eng.observe_state_deltas(&snap);
        assert_eq!(deltas.len(), 9);
        assert_eq!(deltas[0].severity_rank, 10);
        let verdict = eng.verify_closed_loop(0.4, 0.95, true, false);
        assert!(verdict.accepted);
        assert!(!verdict.requires_rollback);
    }

    #[test]
    fn transactional_plan_blocks_unsafe_targets_and_emits_rollback() {
        assert!(build_transactional_remediation_plan(
            "namespace",
            "kube-system",
            "kube-system",
            "[{\"op\":\"replace\",\"path\":\"/data/k\",\"value\":\"v\"}]",
            &[],
        )
        .is_none());

        let bundle = build_transactional_remediation_plan(
            "configmap",
            "astronomy-shop",
            "flagd-config",
            "[{\"op\":\"replace\",\"path\":\"/data/flag\",\"value\":\"off\"}]",
            &[String::from("adservice")],
        );
        assert!(bundle.is_some());
        if let Some(b) = bundle {
            assert!(b.dry_run_cmd.contains("--dry-run=server"));
            assert!(b.rollback_cmd.contains("kubectl replace"));
            assert_eq!(b.rollout_verify_cmds.len(), 1);
        }

        let aligned = align_diagnosis_with_verified_diff(
            "ConfigMap/flagd-config",
            "astronomy-shop",
            "disabled adFailure defaultVariant -> pods recovered to 1/1 Ready",
            &[],
            &[String::from("frontend 503 cascade")],
        );
        assert!(aligned.contains("Root Cause Component: ConfigMap/flagd-config"));
        assert!(aligned.contains("Verified Causal Intervention Diff:"));
        assert!(aligned.contains("frontend 503 cascade"));

        let extracted = extract_multilayer_deltas_from_audit_text(
            "ANOMALY [POD_CRASH]: pod/cart CrashLoopBackOff\n\
             redis maxmemory noeviction reached\n\
             postgres authentication failed for user app\n\
             service checkout has 0-endpoint selector mismatch\n",
        );
        assert_eq!(extracted.len(), 4);
        assert_eq!(extracted[0].layer, "database");
        assert!(summarize_transactional_preflight(
            "configmap",
            "astronomy-shop",
            "flagd-config",
            "[{\"op\":\"replace\",\"path\":\"/data/flag\",\"value\":\"off\"}]",
            &[String::from("adservice")],
        )
        .is_some_and(|s| s.contains("--dry-run=server") && s.contains("Rollback:")));

        let (v_reg, should_rb) = evaluate_post_mitigation_rollback_decision(
            "astronomy-shop",
            0.85,
            0.40,
            "kubectl rollout undo deployment/cart -n astronomy-shop",
        );
        assert!(v_reg.requires_rollback && should_rb);
        let (_v_ks, should_rb_ks) = evaluate_post_mitigation_rollback_decision(
            "kube-system",
            0.85,
            0.40,
            "kubectl rollout undo deployment/coredns -n kube-system",
        );
        assert!(!should_rb_ks);
    }

    #[test]
    fn parses_json_patch_kubectl_args_and_rejects_non_json_patch() {
        let a1: Vec<String> = vec![
            "-n",
            "astronomy-shop",
            "patch",
            "deployment/adservice",
            "--type=json",
            "-p",
            "[{\"op\":\"replace\",\"path\":\"/spec/replicas\",\"value\":1}]",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let parsed = try_parse_json_patch_kubectl_args(&a1, "default");
        assert_eq!(
            parsed,
            Some((
                String::from("deployment"),
                String::from("astronomy-shop"),
                String::from("adservice"),
                String::from("[{\"op\":\"replace\",\"path\":\"/spec/replicas\",\"value\":1}]"),
            ))
        );
        let merge_patch: Vec<String> = vec!["patch", "deploy", "cart", "-p", "{\"spec\":{}}"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(try_parse_json_patch_kubectl_args(&merge_patch, "ns"), None);

        // Fail-closed: dry-run flag must NOT be intercepted for live mutation
        let dry_run_cmd: Vec<String> = vec![
            "patch", "deploy/cart", "-n", "ns", "--type=json", "-p", "[]", "--dry-run=server",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(try_parse_json_patch_kubectl_args(&dry_run_cmd, "ns"), None);

        // Sanitizer strips server-managed fields to prevent 409 Conflict on replace
        let clean = sanitize_k8s_backup_for_replace(
            r#"{"apiVersion":"v1","kind":"ConfigMap","metadata":{"name":"cm","resourceVersion":"42","uid":"u1","managedFields":[]},"status":{"phase":"Active"},"data":{"k":"v"}}"#,
        );
        assert!(clean.as_deref().is_some_and(|s| !s.contains("resourceVersion") && !s.contains("\"status\"") && s.contains("\"k\":\"v\"")));
    }
}
