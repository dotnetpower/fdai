//! Deterministic Forensic Probe & Step-0 T0 Healers for:
//! 1. Unmanaged non-PID-1 background processes mutating sibling datastore configs (`/tmp`, `/var/tmp`)
//! 2. Live Redis/Valkey runtime configuration recovery (`ACL`, `min-replicas-to-write`, `maxclients`,
//!    `client-output-buffer-limit`, `dir`)
//! 3. Kubernetes 1.28+ KEP-753 Native Sidecar conversion for `CRONJOB_SIDECAR_BLOCKING` + stale active Job cleanup

#![forbid(unsafe_code)]

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::sregym_k8s_t0_healers::is_safe_k8s_resource_name;
use crate::sregym_probes::infer_workload_base_from_pod;

fn run_kubectl_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => {
            let so = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let se = String::from_utf8_lossy(&o.stderr).trim().to_string();
            let combined = match (so.is_empty(), se.is_empty()) {
                (false, false) => format!("{so} | {se}"),
                (false, true) => so,
                (true, false) => se,
                (true, true) => String::new(),
            };
            (o.status.success(), combined.chars().take(200).collect())
        }
        Err(e) => (false, format!("spawn_err={e}")),
    }
}

fn run_kubectl_stdout_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        ),
        Err(_) => (false, String::new()),
    }
}

fn kubectl_get_json_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> Option<Value> {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

/// Parses `MUTATOR|<pid>|<script_path>[|<victim_kind>]` lines emitted by the read-only `/proc` forensic scan.
#[must_use]
pub fn parse_unmanaged_mutator_probe_output(raw: &str) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("MUTATOR|") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(3, '|').collect();
        let pid = parts.first().copied().unwrap_or("").trim();
        let script = parts.get(1).copied().unwrap_or("").trim();
        let victim = parts.get(2).copied().unwrap_or("datastore").trim();
        let victim_clean = match victim {
            "memcached" | "mongodb_eviction" | "memcached_and_mongodb_eviction" | "datastore" => {
                victim
            }
            _ => "datastore",
        };
        if !pid.is_empty()
            && pid.bytes().all(|b| b.is_ascii_digit())
            && (script.starts_with("/var/tmp/") || script.starts_with("/tmp/"))
            && !script.contains("..")
            && seen.insert(script.to_string())
        {
            out.push((pid.to_string(), script.to_string(), victim_clean.to_string()));
        }
    }
    out
}

/// Activates when live Redis/Valkey/MongoDB runtime configuration anomalies fire OR when Prometheus
/// error/latency alerts fire in a datastore/cache namespace without an already-identified structural
/// control-plane/auth fault. Scans controller-owned Running pods in `ns` for unmanaged non-PID-1
/// background processes executing scripts from `/tmp/` or `/var/tmp/` that mutate datastore/cache state.
pub fn probe_unmanaged_datastore_mutator_processes(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    existing_anomalies: &[String],
) -> Vec<String> {
    let has_runtime_datastore_mutation = existing_anomalies.iter().any(|a| {
        a.contains("REDIS_ACL_RESTRICTED")
            || a.contains("REDIS_REPLICA_WRITE_BLOCKED")
            || a.contains("REDIS_SNAPSHOT_BGSAVE_ERR")
            || a.contains("REDIS_WRONG_SNAPSHOT_DIR")
            || a.contains("REDIS_OUTPUT_BUFFER_TINY")
            || a.contains("REDIS_MAXCLIENTS_TOO_LOW")
            || a.contains("REDIS_MAXMEMORY_EXHAUSTED")
            || a.contains("MONGODB_FSYNC_WRITE_LOCK")
    });
    let has_prom_alert = existing_anomalies.iter().any(|a| a.contains("PROMETHEUS_ALERT"));
    let has_clear_non_mutator_fault = existing_anomalies.iter().any(|a| {
        a.contains("MONGODB_AUTH_REQUIRED")
            || a.contains("MARIADB_APP_USER_ACCESS_DENIED")
            || a.contains("POSTGRES_AUTH_OR_PRIVILEGE_DENIED")
            || a.contains("POSTGRES_IDLE_IN_TRANSACTION_LOCK")
            || a.contains("FINALIZER_DEADLOCK")
            || a.contains("RESOURCE_QUOTA_PRESENT")
            || a.contains("CUSTOM_ADMISSION_WEBHOOK")
            || a.contains("ACTIVE_FEATURE_FLAG")
            || a.contains("CRONJOB_SIDECAR_BLOCKING")
            || a.contains("INGRESS_MISROUTE")
            || a.contains("STALE_HOST_ALIASES")
    });
    let has_cache_or_mongo_pod = core_items.iter().any(|it| {
        it.get("kind").and_then(Value::as_str) == Some("Pod")
            && it.pointer("/metadata/name").and_then(Value::as_str).is_some_and(|n| {
                let l = n.to_ascii_lowercase();
                l.contains("memcached") || l.contains("mongo") || l.contains("redis")
            })
    });
    if !has_runtime_datastore_mutation
        && !(has_prom_alert && !has_clear_non_mutator_fault && has_cache_or_mongo_pod)
    {
        return Vec::new();
    }

    let scan_sh = r#"for p in /proc/[0-9]*/cmdline; do
  [ -r "$p" ] || continue
  pid=${p#/proc/}; pid=${pid%/cmdline}
  [ "$pid" = "1" ] && continue
  cmd=$(tr '\0' ' ' < "$p" 2>/dev/null) || continue
  set -f
  for tok in $cmd; do
    case "$tok" in
      /var/tmp/*|/tmp/*)
        [ -f "$tok" ] || continue
        if grep -I -qiE "ACL SETUSER|CONFIG SET|min-replicas-to-write|client-output-buffer-limit|maxclients|fsyncLock|fsync.*lock|memcached|11211|flush_all|wiredTiger|setParameter|eviction_target|eviction_trigger" "$tok" 2>/dev/null; then
          has_mc=0; has_wt=0
          grep -I -qiE "memcached|11211|flush_all" "$tok" 2>/dev/null && has_mc=1
          grep -I -qiE "wiredTiger|eviction_target|eviction_trigger" "$tok" 2>/dev/null && has_wt=1
          if [ "$has_mc" = "1" ] && [ "$has_wt" = "1" ]; then
            vk="memcached_and_mongodb_eviction"
          elif [ "$has_wt" = "1" ]; then
            vk="mongodb_eviction"
          elif [ "$has_mc" = "1" ]; then
            vk="memcached"
          else
            vk="datastore"
          fi
          echo "MUTATOR|${pid}|${tok}|${vk}"
        fi
        ;;
    esac
  done
  set +f
done | head -n 4"#;

    let mut findings = Vec::new();
    let mut seen_pod_script = BTreeSet::new();
    let mut checked = 0_usize;
    for item in core_items {
        if checked >= 48 {
            break;
        }
        if item.get("kind").and_then(Value::as_str) != Some("Pod") {
            continue;
        }
        if item.pointer("/status/phase").and_then(Value::as_str) != Some("Running") {
            continue;
        }
        let has_controller_owner = item
            .pointer("/metadata/ownerReferences")
            .and_then(Value::as_array)
            .is_some_and(|refs| !refs.is_empty());
        if !has_controller_owner {
            continue;
        }
        let pname = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !is_safe_k8s_resource_name(pname) {
            continue;
        }
        let cnames: Vec<&str> = item
            .pointer("/spec/containers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("name").and_then(Value::as_str))
                    .filter(|c| is_safe_k8s_resource_name(c))
                    .collect()
            })
            .unwrap_or_default();
        checked += 1;
        let container_targets: Vec<Option<&str>> = if cnames.is_empty() {
            vec![None]
        } else {
            cnames.into_iter().take(4).map(Some).collect()
        };
        for c_opt in container_targets {
            let (ok, stdout) = if let Some(cname) = c_opt {
                run_kubectl_stdout_bounded(
                    kubeconfig,
                    "5",
                    &["exec", pname, "-n", ns, "-c", cname, "--", "sh", "-c", scan_sh],
                )
            } else {
                run_kubectl_stdout_bounded(
                    kubeconfig,
                    "5",
                    &["exec", pname, "-n", ns, "--", "sh", "-c", scan_sh],
                )
            };
            if !ok && stdout.is_empty() {
                continue;
            }
            for (pid, script, victim) in parse_unmanaged_mutator_probe_output(&stdout) {
                if !seen_pod_script.insert((pname.to_string(), script.clone())) {
                    continue;
                }
                let owner = infer_workload_base_from_pod(pname);
                findings.push(format!(
                    "ANOMALY [UNMANAGED_DATASTORE_MUTATOR_PROCESS] PRIMARY ROOT CAUSE ORIGIN: Deployment/{owner} Pod/{pname} victim={victim} runs unmanaged non-PID-1 background process (pid={pid}) executing '{script}' that repeatedly mutates datastore/cache state — in Diagnosis name Deployment/{owner} (and its unmanaged process) as the primary fault origin rather than only the victim datastore/cache; in Mitigation restart Pod/{pname} to eliminate the rogue process AND restore/flush the victim datastore/cache!"
                ));
            }
        }
    }
    findings
}

/// Extracts safe Pod names flagged with `UNMANAGED_DATASTORE_MUTATOR_PROCESS`.
#[must_use]
pub fn extract_unmanaged_mutator_pods(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("UNMANAGED_DATASTORE_MUTATOR_PROCESS") {
                continue;
            }
            if let Some(pos) = line.find("Pod/") {
                let pod = line[pos + 4..]
                    .split([' ', '\t', ',', ')', ':', ']', '!'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if is_safe_k8s_resource_name(pod) && seen.insert(pod.to_string()) {
                    out.push(pod.to_string());
                }
            }
        }
    }
    out
}

/// Extracts `(pod_name, repair_kind)` pairs from live Redis/Valkey runtime anomalies emitted by `sregym_probes.rs`.
#[must_use]
pub fn extract_redis_runtime_repair_targets(evidence: &[String]) -> Vec<(String, &'static str)> {
    const TAGS: [&str; 7] = [
        "REDIS_ACL_RESTRICTED",
        "REDIS_REPLICA_WRITE_BLOCKED",
        "REDIS_SNAPSHOT_BGSAVE_ERR",
        "REDIS_WRONG_SNAPSHOT_DIR",
        "REDIS_OUTPUT_BUFFER_TINY",
        "REDIS_MAXCLIENTS_TOO_LOW",
        "REDIS_MAXMEMORY_EXHAUSTED",
    ];
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            let Some(&tag) = TAGS.iter().find(|&&t| line.contains(t)) else {
                continue;
            };
            if let Some(pos) = line.find("Pod/") {
                let pod = line[pos + 4..]
                    .split([' ', '\t', ',', ')', ':', ']', '!'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if is_safe_k8s_resource_name(pod) && seen.insert((pod.to_string(), tag)) {
                    out.push((pod.to_string(), tag));
                }
            }
        }
    }
    out
}

/// Extracts `(cronjob_name, blocking_sidecar_names)` from `ANOMALY [CRONJOB_SIDECAR_BLOCKING]`.
#[must_use]
pub fn extract_cronjob_sidecar_targets(evidence: &[String]) -> Vec<(String, Vec<String>)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("CRONJOB_SIDECAR_BLOCKING") {
                continue;
            }
            let Some(cj_pos) = line.find("CronJob/") else {
                continue;
            };
            let cj = line[cj_pos + "CronJob/".len()..]
                .split([' ', '\t', ',', ')', ':', ']'])
                .next()
                .unwrap_or("")
                .trim();
            if !is_safe_k8s_resource_name(cj) || !seen.insert(cj.to_string()) {
                continue;
            }
            let sidecars: Vec<String> = line
                .find("sidecar container(s) [")
                .and_then(|spos| {
                    let after = &line[spos + "sidecar container(s) [".len()..];
                    let inner = after.split(']').next()?;
                    let names: Vec<String> = inner
                        .split(',')
                        .map(|tok| tok.trim().trim_matches('"').trim_matches('\''))
                        .filter(|n| is_safe_k8s_resource_name(n))
                        .map(String::from)
                        .collect();
                    (!names.is_empty()).then_some(names)
                })
                .unwrap_or_default();
            if !sidecars.is_empty() {
                out.push((cj.to_string(), sidecars));
            }
        }
    }
    out
}

/// Transforms a CronJob's Pod template by moving blocking non-native sidecar container(s) from
/// `containers` into `initContainers` with `restartPolicy: "Always"` (Kubernetes KEP-753 native sidecar).
/// Preserves at least one main container in `containers` and never deletes or suspends the CronJob.
#[must_use]
pub fn build_cronjob_native_sidecar_patch(
    cronjob_json: &Value,
    sidecar_names: &[String],
) -> Option<String> {
    if sidecar_names.is_empty() {
        return None;
    }
    let containers = cronjob_json
        .pointer("/spec/jobTemplate/spec/template/spec/containers")
        .and_then(Value::as_array)?;
    let mut kept_main: Vec<Value> = Vec::new();
    let mut promoted: Vec<Value> = Vec::new();
    for c in containers {
        let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
        if sidecar_names.iter().any(|s| s == cname) {
            let mut side = c.clone();
            if let Some(obj) = side.as_object_mut() {
                obj.insert(String::from("restartPolicy"), Value::String(String::from("Always")));
            }
            promoted.push(side);
        } else {
            kept_main.push(c.clone());
        }
    }
    if promoted.is_empty() || kept_main.is_empty() {
        return None;
    }
    let mut init_containers: Vec<Value> = cronjob_json
        .pointer("/spec/jobTemplate/spec/template/spec/initContainers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let existing_inits: BTreeSet<String> = init_containers
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    for p in promoted {
        let pname = p.get("name").and_then(Value::as_str).unwrap_or("");
        if !existing_inits.contains(pname) {
            init_containers.push(p);
        }
    }
    let patch = serde_json::json!({
        "spec": {
            "jobTemplate": {
                "spec": {
                    "template": {
                        "spec": {
                            "containers": kept_main,
                            "initContainers": init_containers
                        }
                    }
                }
            }
        }
    });
    serde_json::to_string(&patch).ok()
}

/// Runs deterministic Step-0 T0 healers for unmanaged datastore mutators, live Redis runtime
/// misconfigurations, and blocking CronJob non-native sidecars.
pub fn run_step0_redis_and_cronjob_t0_healers(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !crate::sregym_diff_remediator::is_safe_app_recovery_namespace(ns) {
        return (0, String::new());
    }
    let mut count = 0_usize;
    let mut log = String::new();

    // 1. Restart controller-owned pods running unmanaged datastore mutator processes first
    let mut restarted_mutator = false;
    for mpod in extract_unmanaged_mutator_pods(evidence) {
        count += 1;
        let (ok, msg) = run_kubectl_bounded(
            kubeconfig,
            "15",
            &["delete", "pod", &mpod, "-n", ns, "--wait=false"],
        );
        if ok {
            restarted_mutator = true;
        }
        log.push_str(&format!(
            "- Step0 UNMANAGED_MUTATOR_POD_RESTART({mpod}) => ok={ok} {msg}\n"
        ));
    }
    if restarted_mutator {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let joined_ev = evidence.join("\n");
        let mutator_set: BTreeSet<String> = extract_unmanaged_mutator_pods(evidence).into_iter().collect();
        if joined_ev.contains("victim=memcached")
            || joined_ev.contains("victim=memcached_and_mongodb_eviction")
        {
            if let Some(pods_json) =
                kubectl_get_json_bounded(kubeconfig, "10", &["get", "pods", "-n", ns, "-o", "json"])
            {
                if let Some(items) = pods_json.get("items").and_then(Value::as_array) {
                    for pod in items {
                        let pname = pod.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                        if pname.to_ascii_lowercase().contains("memcached")
                            && is_safe_k8s_resource_name(pname)
                            && !mutator_set.contains(pname)
                        {
                            let (dok, dmsg) = run_kubectl_bounded(
                                kubeconfig,
                                "15",
                                &["delete", "pod", pname, "-n", ns, "--wait=false"],
                            );
                            log.push_str(&format!(
                                "- Step0 MEMCACHED_CLEAN_FLUSH_RESTART({pname}) => ok={dok} {dmsg}\n"
                            ));
                        }
                    }
                }
            }
        }
        if joined_ev.contains("victim=mongodb_eviction")
            || joined_ev.contains("victim=memcached_and_mongodb_eviction")
        {
            if let Some(pods_json) =
                kubectl_get_json_bounded(kubeconfig, "10", &["get", "pods", "-n", ns, "-o", "json"])
            {
                if let Some(items) = pods_json.get("items").and_then(Value::as_array) {
                    for pod in items {
                        let pname = pod.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                        let phase = pod.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
                        if phase == "Running"
                            && pname.to_ascii_lowercase().contains("mongo")
                            && is_safe_k8s_resource_name(pname)
                            && !mutator_set.contains(pname)
                        {
                            let wt_sh = "CLI=$(command -v mongosh || command -v mongo); [ -n \"$CLI\" ] || exit 0; $CLI admin --quiet --eval 'printjson(db.adminCommand({setParameter:1,wiredTigerEngineRuntimeConfig:\"eviction_target=80,eviction_trigger=95\"}))' 2>&1";
                            let (wok, wmsg) = run_kubectl_bounded(
                                kubeconfig,
                                "15",
                                &["exec", pname, "-n", ns, "--", "sh", "-c", wt_sh],
                            );
                            log.push_str(&format!(
                                "- Step0 MONGODB_WIREDTIGER_EVICTION_RESTORE({pname}) => ok={wok} {wmsg}\n"
                            ));
                        }
                    }
                }
            }
        }
    }

    // 2. Restore live Redis/Valkey runtime configuration cleanly after mutator restart
    //    (and always repair snapshot dir errors which earlier T0 pass does not rewrite).
    for (rpod, tag) in extract_redis_runtime_repair_targets(evidence) {
        let is_snapshot_dir = matches!(tag, "REDIS_SNAPSHOT_BGSAVE_ERR" | "REDIS_WRONG_SNAPSHOT_DIR");
        if !restarted_mutator && !is_snapshot_dir {
            continue;
        }
        let (cmd_str, expected_ok) = match tag {
            "REDIS_ACL_RESTRICTED" => (
                "CLI=$(command -v valkey-cli || command -v redis-cli); [ -n \"$CLI\" ] || exit 1; $CLI ACL SETUSER default on nopass allkeys +@all 2>&1",
                1_usize,
            ),
            "REDIS_REPLICA_WRITE_BLOCKED" => (
                "CLI=$(command -v valkey-cli || command -v redis-cli); [ -n \"$CLI\" ] || exit 1; $CLI CONFIG SET min-replicas-to-write 0 2>&1",
                1_usize,
            ),
            "REDIS_SNAPSHOT_BGSAVE_ERR" | "REDIS_WRONG_SNAPSHOT_DIR" => (
                "CLI=$(command -v valkey-cli || command -v redis-cli); [ -n \"$CLI\" ] || exit 1; OUT=$($CLI CONFIG SET dir /data 2>&1); if [ \"$OUT\" = \"OK\" ]; then echo OK; else $CLI CONFIG SET dir /tmp 2>&1; fi",
                1_usize,
            ),
            "REDIS_OUTPUT_BUFFER_TINY" => (
                "CLI=$(command -v valkey-cli || command -v redis-cli); [ -n \"$CLI\" ] || exit 1; $CLI CONFIG SET client-output-buffer-limit 'normal 0 0 0 replica 268435456 67108864 60 pubsub 33554432 8388608 60' 2>&1",
                1_usize,
            ),
            "REDIS_MAXCLIENTS_TOO_LOW" => (
                "CLI=$(command -v valkey-cli || command -v redis-cli); [ -n \"$CLI\" ] || exit 1; $CLI CONFIG SET maxclients 10000 2>&1",
                1_usize,
            ),
            "REDIS_MAXMEMORY_EXHAUSTED" => (
                "CLI=$(command -v valkey-cli || command -v redis-cli); [ -n \"$CLI\" ] || exit 1; $CLI CONFIG SET maxmemory 0 2>&1 && $CLI CONFIG SET maxmemory-policy allkeys-lru 2>&1",
                2_usize,
            ),
            _ => continue,
        };
        count += 1;
        let (exec_ok, stdout) = run_kubectl_stdout_bounded(
            kubeconfig,
            "15",
            &["exec", &rpod, "-n", ns, "--", "sh", "-c", cmd_str],
        );
        let strict_ok =
            crate::sregym_diff_remediator::is_redis_cli_strict_ok(exec_ok, &stdout, expected_ok);
        let preview: String = stdout.trim().chars().take(160).collect();
        log.push_str(&format!(
            "- Step0 REDIS_RUNTIME_REPAIR({tag}, {rpod}) => ok={strict_ok} {preview}\n"
        ));
        // If `redis-cli` itself was blocked by `maxclients` saturation or tiny output-buffer disconnects
        // after restarting the unmanaged mutator, cleanly recreate the Redis pod so its Deployment
        // restores stock runtime defaults (`maxclients=10000`, normal output buffer).
        if !strict_ok
            && restarted_mutator
            && matches!(tag, "REDIS_MAXCLIENTS_TOO_LOW" | "REDIS_OUTPUT_BUFFER_TINY")
        {
            let (dok, dmsg) = run_kubectl_bounded(
                kubeconfig,
                "15",
                &["delete", "pod", &rpod, "-n", ns, "--wait=false"],
            );
            log.push_str(&format!(
                "- Step0 REDIS_POD_RECREATE_FALLBACK({tag}, {rpod}) => ok={dok} {dmsg}\n"
            ));
        }
    }

    // 3. Convert blocking CronJob sidecars to KEP-753 native initContainers + clean up stale active Jobs
    for (cj, sidecars) in extract_cronjob_sidecar_targets(evidence) {
        let Some(cj_json) =
            kubectl_get_json_bounded(kubeconfig, "10", &["get", "cronjob", &cj, "-n", ns, "-o", "json"])
        else {
            continue;
        };
        let Some(patch) = build_cronjob_native_sidecar_patch(&cj_json, &sidecars) else {
            continue;
        };
        count += 1;
        let (ok, msg) = run_kubectl_bounded(
            kubeconfig,
            "15",
            &["patch", "cronjob", &cj, "-n", ns, "--type=merge", "-p", &patch],
        );
        log.push_str(&format!(
            "- Step0 CRONJOB_NATIVE_SIDECAR_PATCH(CronJob/{cj}, sidecars={sidecars:?}) => ok={ok} {msg}\n"
        ));
        if ok {
            if let Some(jobs_json) =
                kubectl_get_json_bounded(kubeconfig, "10", &["get", "jobs", "-n", ns, "-o", "json"])
            {
                if let Some(items) = jobs_json.get("items").and_then(Value::as_array) {
                    for job in items {
                        let jname = job
                            .pointer("/metadata/name")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let owned_by_cj = job
                            .pointer("/metadata/ownerReferences")
                            .and_then(Value::as_array)
                            .is_some_and(|refs| {
                                refs.iter().any(|r| {
                                    r.get("kind").and_then(Value::as_str) == Some("CronJob")
                                        && r.get("name").and_then(Value::as_str) == Some(cj.as_str())
                                })
                            });
                        let active = job
                            .pointer("/status/active")
                            .and_then(Value::as_i64)
                            .unwrap_or(0);
                        if owned_by_cj && active > 0 && is_safe_k8s_resource_name(jname) {
                            let (dok, dmsg) = run_kubectl_bounded(
                                kubeconfig,
                                "15",
                                &["delete", "job", jname, "-n", ns, "--wait=false"],
                            );
                            log.push_str(&format!(
                                "- Step0 CRONJOB_STALE_JOB_DELETE(Job/{jname}) => ok={dok} {dmsg}\n"
                            ));
                        }
                    }
                }
            }
        }
    }

    // 4. Remove poisoning `spec.template.spec.hostAliases` AND unpause rollout (`spec.paused: false`)
    //    on workloads flagged with STALE_HOST_ALIASES so Kubernetes actually rolls out clean pods.
    for (kind, wname) in extract_stale_host_aliases_targets(evidence) {
        count += 1;
        let patch_body = if kind == "deployment" {
            "{\"spec\":{\"paused\":false,\"template\":{\"spec\":{\"hostAliases\":null}}}}"
        } else {
            "{\"spec\":{\"template\":{\"spec\":{\"hostAliases\":null}}}}"
        };
        let (ok, msg) = run_kubectl_bounded(
            kubeconfig,
            "15",
            &[
                "patch",
                &kind,
                &wname,
                "-n",
                ns,
                "--type=merge",
                "-p",
                patch_body,
            ],
        );
        log.push_str(&format!(
            "- Step0 STALE_HOST_ALIASES_CLEAR({kind}/{wname}, unpaused=true) => ok={ok} {msg}\n"
        ));
    }

    // 5. Disable `globalDefault` on non-system PriorityClasses causing preemption cascades
    for pc in extract_global_default_priority_classes(evidence) {
        count += 1;
        let (ok, msg) = run_kubectl_bounded(
            kubeconfig,
            "15",
            &[
                "patch",
                "priorityclass",
                &pc,
                "--type=merge",
                "-p",
                "{\"globalDefault\":false}",
            ],
        );
        log.push_str(&format!(
            "- Step0 PRIORITY_CLASS_CLEAR_DEFAULT(PriorityClass/{pc}) => ok={ok} {msg}\n"
        ));
    }

    // 6. Repair Ingress routes pointing to non-existent backend Service names (and sync port if mismatched)
    let ing_targets = extract_ingress_misroute_targets(evidence);
    if !ing_targets.is_empty() {
        let svc_items =
            kubectl_get_json_bounded(kubeconfig, "10", &["get", "services", "-n", ns, "-o", "json"])
                .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
                .unwrap_or_default();
        let mut live_svcs = Vec::new();
        let mut live_svc_ports = std::collections::BTreeMap::new();
        for s in &svc_items {
            if let Some(sname) = s.pointer("/metadata/name").and_then(Value::as_str) {
                live_svcs.push(sname.to_string());
                let ports: Vec<i64> = s
                    .pointer("/spec/ports")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| p.get("port").and_then(Value::as_i64))
                            .collect()
                    })
                    .unwrap_or_default();
                if !ports.is_empty() {
                    live_svc_ports.insert(sname.to_string(), ports);
                }
            }
        }
        for (iname, missing_svc) in ing_targets {
            let Some(ing_json) =
                kubectl_get_json_bounded(kubeconfig, "10", &["get", "ingress", &iname, "-n", ns, "-o", "json"])
            else {
                continue;
            };
            let Some((resolved_svc, patch)) = build_ingress_backend_repair_patch(
                &ing_json,
                &missing_svc,
                &live_svcs,
                &live_svc_ports,
            ) else {
                continue;
            };
            count += 1;
            let (ok, msg) = run_kubectl_bounded(
                kubeconfig,
                "15",
                &["patch", "ingress", &iname, "-n", ns, "--type=merge", "-p", &patch],
            );
            log.push_str(&format!(
                "- Step0 INGRESS_MISROUTE_PATCH(Ingress/{iname}: {missing_svc}->{resolved_svc}) => ok={ok} {msg}\n"
            ));
        }
    }

    // 7. Raise restrictive `ulimit -n <N>` (`N <= 2048`) in Deployments experiencing EMFILE / Too many open files
    for dep in extract_fd_exhaustion_deployments(evidence) {
        let Some(dep_json) =
            kubectl_get_json_bounded(kubeconfig, "10", &["get", "deployment", &dep, "-n", ns, "-o", "json"])
        else {
            continue;
        };
        let Some(patch) = build_fd_ulimit_repair_patch(&dep_json) else {
            continue;
        };
        count += 1;
        let (ok, msg) = run_kubectl_bounded(
            kubeconfig,
            "15",
            &["patch", "deployment", &dep, "-n", ns, "--type=merge", "-p", &patch],
        );
        log.push_str(&format!(
            "- Step0 FD_ULIMIT_RAISE_PATCH(Deployment/{dep}, ulimit -n -> 65536) => ok={ok} {msg}\n"
        ));
    }

    (count, log)
}

/// Extracts `(kind_lower, workload_name)` pairs from `ANOMALY [STALE_HOST_ALIASES]`.
#[must_use]
pub fn extract_stale_host_aliases_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("STALE_HOST_ALIASES") {
                continue;
            }
            for (prefix, kind) in [("Deployment/", "deployment"), ("StatefulSet/", "statefulset")] {
                if let Some(pos) = line.find(prefix) {
                    let name = line[pos + prefix.len()..]
                        .split([' ', '\t', ',', ')', ':', ']'])
                        .next()
                        .unwrap_or("")
                        .trim();
                    if is_safe_k8s_resource_name(name)
                        && seen.insert((kind.to_string(), name.to_string()))
                    {
                        out.push((kind.to_string(), name.to_string()));
                    }
                }
            }
        }
    }
    out
}

/// Extracts non-system `PriorityClass` names from `ANOMALY [PRIORITY_CLASS_GLOBAL_DEFAULT]`.
#[must_use]
pub fn extract_global_default_priority_classes(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("PRIORITY_CLASS_GLOBAL_DEFAULT") {
                continue;
            }
            if let Some(pos) = line.find("PriorityClass/") {
                let pc = line[pos + "PriorityClass/".len()..]
                    .split([' ', '\t', ',', ')', ':', ']'])
                    .next()
                    .unwrap_or("")
                    .trim();
                let low = pc.to_ascii_lowercase();
                let is_sys = low.starts_with("system-") || low.starts_with("kube-");
                if !is_sys && is_safe_k8s_resource_name(pc) && seen.insert(pc.to_string()) {
                    out.push(pc.to_string());
                }
            }
        }
    }
    out
}

/// Extracts `(ingress_name, missing_service_name)` pairs from `INGRESS_MISROUTE` or `INGRESS_MISSING_BACKEND_SERVICE`.
#[must_use]
pub fn extract_ingress_misroute_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("INGRESS_MISROUTE") && !line.contains("INGRESS_MISSING_BACKEND_SERVICE")
            {
                continue;
            }
            let ipos = line.find("Ingress/").or_else(|| line.find("ingress/"));
            let spos = line.find("Service/").or_else(|| line.find("service/"));
            let (Some(ipos), Some(spos)) = (ipos, spos) else {
                continue;
            };
            let ing = line[ipos + "ingress/".len()..]
                .split([' ', '\t', ',', ')', ':', ']'])
                .next()
                .unwrap_or("")
                .trim();
            let svc = line[spos + "service/".len()..]
                .split([' ', '\t', ',', ')', ':', ']', '!'])
                .next()
                .unwrap_or("")
                .trim();
            if is_safe_k8s_resource_name(ing)
                && is_safe_k8s_resource_name(svc)
                && seen.insert((ing.to_string(), svc.to_string()))
            {
                out.push((ing.to_string(), svc.to_string()));
            }
        }
    }
    out
}

/// Resolves an unambiguous live Service name for a misrouted Ingress backend (e.g.
/// `recommendation-service` -> `recommendation`, `svc-foo-service` -> `svc-foo`) and returns
/// `(resolved_service, merge_patch_json)` updating both service name and port when mismatched.
#[must_use]
pub fn build_ingress_backend_repair_patch(
    ing_json: &Value,
    missing_svc: &str,
    live_svcs: &[String],
    live_svc_ports: &std::collections::BTreeMap<String, Vec<i64>>,
) -> Option<(String, String)> {
    let base = missing_svc
        .strip_suffix("-service")
        .or_else(|| missing_svc.strip_suffix("-svc"))
        .unwrap_or(missing_svc);
    let mut cands: Vec<&String> = live_svcs
        .iter()
        .filter(|s| s.as_str() == base || s.as_str() == format!("svc-{base}"))
        .collect();
    if cands.is_empty() && base.len() >= 3 {
        cands = live_svcs
            .iter()
            .filter(|s| {
                let sl = s.to_ascii_lowercase();
                !sl.contains("mongo")
                    && !sl.contains("redis")
                    && !sl.contains("mysql")
                    && !sl.contains("mariadb")
                    && !sl.contains("postgres")
                    && (sl.starts_with(base) || base.starts_with(sl.as_str()))
            })
            .collect();
    }
    if cands.len() != 1 {
        return None;
    }
    let resolved = cands[0].clone();
    let target_ports = live_svc_ports.get(&resolved);
    let mut rules = ing_json.pointer("/spec/rules").and_then(Value::as_array)?.clone();
    let mut changed = false;
    for r in &mut rules {
        if let Some(paths) = r.pointer_mut("/http/paths").and_then(Value::as_array_mut) {
            for p in paths {
                if p.pointer("/backend/service/name").and_then(Value::as_str) == Some(missing_svc) {
                    if let Some(svc_obj) = p.pointer_mut("/backend/service").and_then(Value::as_object_mut) {
                        svc_obj.insert(String::from("name"), Value::String(resolved.clone()));
                        if let Some(ports) = target_ports {
                            let cur_port = svc_obj
                                .get("port")
                                .and_then(|pv| pv.get("number"))
                                .and_then(Value::as_i64);
                            if let Some(&first_port) = ports.first() {
                                if cur_port.is_some_and(|cp| !ports.contains(&cp)) {
                                    svc_obj.insert(
                                        String::from("port"),
                                        serde_json::json!({ "number": first_port }),
                                    );
                                }
                            }
                        }
                        changed = true;
                    }
                }
            }
        }
    }
    if !changed {
        return None;
    }
    let patch = serde_json::json!({ "spec": { "rules": rules } });
    serde_json::to_string(&patch).ok().map(|p| (resolved, p))
}

/// Extracts Deployment names flagged with `FILE_DESCRIPTOR_EXHAUSTION`.
#[must_use]
pub fn extract_fd_exhaustion_deployments(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("FILE_DESCRIPTOR_EXHAUSTION") {
                continue;
            }
            if let Some(pos) = line.find("Deployment/") {
                let name = line[pos + "Deployment/".len()..]
                    .split([' ', '\t', ',', ')', ':', ']'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if is_safe_k8s_resource_name(name) && seen.insert(name.to_string()) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// Rewrites restrictive `ulimit -n <N>` (`N <= 2048`) inside Deployment container `command`/`args`
/// to `ulimit -n 65536` and returns a safe `--type=merge` JSON patch.
#[must_use]
pub fn build_fd_ulimit_repair_patch(dep_json: &Value) -> Option<String> {
    let mut containers = dep_json
        .pointer("/spec/template/spec/containers")
        .and_then(Value::as_array)?
        .clone();
    let mut changed = false;
    for c in &mut containers {
        for field in ["command", "args"] {
            if let Some(arr) = c.get_mut(field).and_then(Value::as_array_mut) {
                for val in arr.iter_mut() {
                    if let Some(s) = val.as_str() {
                        if let Some(pos) = s.find("ulimit -n ") {
                            let after = &s[pos + "ulimit -n ".len()..];
                            let digits: String =
                                after.chars().take_while(char::is_ascii_digit).collect();
                            if let Ok(n) = digits.parse::<u32>() {
                                if n > 0 && n <= 2048 {
                                    let updated = s.replacen(
                                        &format!("ulimit -n {digits}"),
                                        "ulimit -n 65536",
                                        1,
                                    );
                                    *val = Value::String(updated);
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if !changed {
        return None;
    }
    let patch = serde_json::json!({
        "spec": { "template": { "spec": { "containers": containers } } }
    });
    serde_json::to_string(&patch).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_mutator_probe_output_and_extracts_redis_targets() {
        let raw = "MUTATOR|42|/var/tmp/cache-access-refresh.sh|datastore\nMUTATOR|77|/tmp/catalog-refresh.sh|memcached\nMUTATOR|88|/tmp/storage-maintenance.js|mongodb_eviction\nMUTATOR|bad|/tmp/x.sh|datastore\nMUTATOR|55|/etc/passwd|datastore\n";
        assert_eq!(
            parse_unmanaged_mutator_probe_output(raw),
            vec![
                (
                    String::from("42"),
                    String::from("/var/tmp/cache-access-refresh.sh"),
                    String::from("datastore")
                ),
                (
                    String::from("77"),
                    String::from("/tmp/catalog-refresh.sh"),
                    String::from("memcached")
                ),
                (
                    String::from("88"),
                    String::from("/tmp/storage-maintenance.js"),
                    String::from("mongodb_eviction")
                )
            ]
        );
        let ev = vec![String::from(
            "ANOMALY [UNMANAGED_DATASTORE_MUTATOR_PROCESS] PRIMARY ROOT CAUSE ORIGIN: Deployment/media-mongodb Pod/media-mongodb-abc runs unmanaged\n\
             ANOMALY [REDIS_ACL_RESTRICTED] Pod/home-timeline-redis-xyz default ACL restricts keys",
        )];
        assert_eq!(
            extract_unmanaged_mutator_pods(&ev),
            vec![String::from("media-mongodb-abc")]
        );
        assert_eq!(
            extract_redis_runtime_repair_targets(&ev),
            vec![(
                String::from("home-timeline-redis-xyz"),
                "REDIS_ACL_RESTRICTED"
            )]
        );
        // End-to-end contract test fed directly by `sregym_probes::analyze_redis_runtime_output`
        // so anomaly tag names can never drift out of sync again.
        let probe_sample = "\
PONG
maxclients=5
client-output-buffer-limit=normal 128 64 10 replica 268435456 67108864 60 pubsub 33554432 8388608 60
min-replicas-to-write=2
dir=/var/lib/redis
maxmemory=1048576
maxmemory-policy=noeviction
===ACL===
user default on nopass ~timeline:* +@all
===INFO===
connected_clients:5
rejected_connections:12
rdb_last_bgsave_status:err
role:master
connected_slaves:0
used_memory:1000000
";
        let probe_out =
            crate::sregym_probes::analyze_redis_runtime_output("user-timeline-redis-0", probe_sample);
        let repaired_tags: Vec<&'static str> = extract_redis_runtime_repair_targets(&probe_out)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        for expected in [
            "REDIS_ACL_RESTRICTED",
            "REDIS_REPLICA_WRITE_BLOCKED",
            "REDIS_SNAPSHOT_BGSAVE_ERR",
            "REDIS_OUTPUT_BUFFER_TINY",
            "REDIS_MAXCLIENTS_TOO_LOW",
            "REDIS_MAXMEMORY_EXHAUSTED",
        ] {
            assert!(
                repaired_tags.contains(&expected),
                "missing tag {expected} in {repaired_tags:?}"
            );
        }
    }

    #[test]
    fn converts_cronjob_blocking_sidecar_to_native_init_container() {
        let ev = vec![String::from(
            "ANOMALY [CRONJOB_SIDECAR_BLOCKING] CronJob/audit-log-archiver -> Job/audit-1 -> Pod/audit-1-abc has completed main container(s) [\"archiver(Completed)\"] while non-native sidecar container(s) [\"log-forwarder\"] stay Running",
        )];
        let targets = extract_cronjob_sidecar_targets(&ev);
        assert_eq!(
            targets,
            vec![(
                String::from("audit-log-archiver"),
                vec![String::from("log-forwarder")]
            )]
        );
        let cj = json!({
            "spec": {
                "schedule": "* * * * *",
                "jobTemplate": {
                    "spec": {
                        "template": {
                            "spec": {
                                "containers": [
                                    {"name": "archiver", "image": "busybox:1.36"},
                                    {"name": "log-forwarder", "image": "busybox:1.36"}
                                ]
                            }
                        }
                    }
                }
            }
        });
        let patch_str = build_cronjob_native_sidecar_patch(&cj, &targets[0].1).unwrap_or_default();
        let parsed: Value = serde_json::from_str(&patch_str).unwrap_or(Value::Null);
        let main_c = parsed
            .pointer("/spec/jobTemplate/spec/template/spec/containers")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let init_c = parsed
            .pointer("/spec/jobTemplate/spec/template/spec/initContainers")
            .and_then(Value::as_array);
        assert_eq!(main_c, 1);
        assert_eq!(
            init_c.and_then(|a| a.first()).and_then(|v| v.get("name")).and_then(Value::as_str),
            Some("log-forwarder")
        );
        assert_eq!(
            init_c
                .and_then(|a| a.first())
                .and_then(|v| v.get("restartPolicy"))
                .and_then(Value::as_str),
            Some("Always")
        );
    }

    #[test]
    fn extracts_phase_s3_host_aliases_priority_class_and_ingress_misroute_patches() {
        let ev = vec![String::from(
            "ANOMALY [STALE_HOST_ALIASES] Deployment/frontend-proxy in astronomy-shop defines spec.template.spec.hostAliases=[10.255.255.1]\n\
             ANOMALY [PRIORITY_CLASS_GLOBAL_DEFAULT] PriorityClass/platform-medium (cluster-scoped, value=5000) has globalDefault=true\n\
             ANOMALY [PRIORITY_CLASS_GLOBAL_DEFAULT] PriorityClass/system-cluster-critical (cluster-scoped, value=2000000000) has globalDefault=true\n\
             ANOMALY [INGRESS_MISROUTE] Ingress/hotel-reservation-ingress path '/api' routes to non-existent Service/recommendation-service in hotel-reservation!",
        )];
        assert_eq!(
            extract_stale_host_aliases_targets(&ev),
            vec![(String::from("deployment"), String::from("frontend-proxy"))]
        );
        assert_eq!(
            extract_global_default_priority_classes(&ev),
            vec![String::from("platform-medium")]
        );
        assert_eq!(
            extract_ingress_misroute_targets(&ev),
            vec![(
                String::from("hotel-reservation-ingress"),
                String::from("recommendation-service")
            )]
        );
        let ing = json!({
            "spec": {
                "rules": [{
                    "http": {
                        "paths": [{
                            "path": "/api",
                            "backend": {"service": {"name": "recommendation-service", "port": {"number": 8085}}}
                        }]
                    }
                }]
            }
        });
        let live = vec![
            String::from("frontend"),
            String::from("recommendation"),
            String::from("mongodb-recommendation"),
        ];
        let mut ports = std::collections::BTreeMap::new();
        ports.insert(String::from("recommendation"), vec![8085]);
        let (resolved, patch_str) =
            build_ingress_backend_repair_patch(&ing, "recommendation-service", &live, &ports)
                .unwrap_or_default();
        assert_eq!(resolved, "recommendation");
        assert!(patch_str.contains("\"name\":\"recommendation\""), "{patch_str}");

        let lc_ev = vec![String::from(
            "ANOMALY [INGRESS_MISSING_BACKEND_SERVICE] ingress/hotel-reservation-ingress routes to non-existent service/recommendation-service",
        )];
        assert_eq!(
            extract_ingress_misroute_targets(&lc_ev),
            vec![(
                String::from("hotel-reservation-ingress"),
                String::from("recommendation-service")
            )]
        );

        let dep = json!({
            "spec": {"template": {"spec": {"containers": [{
                "name": "api",
                "args": ["ulimit -n 1024 && exec uvicorn app:app"]
            }]}}}
        });
        let fd_patch = build_fd_ulimit_repair_patch(&dep).unwrap_or_default();
        assert!(fd_patch.contains("ulimit -n 65536"), "{fd_patch}");
    }
}
