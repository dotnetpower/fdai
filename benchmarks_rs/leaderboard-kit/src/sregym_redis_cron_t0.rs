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

/// Parses `MUTATOR|<pid>|<script_path>` lines emitted by the read-only `/proc` forensic scan.
#[must_use]
pub fn parse_unmanaged_mutator_probe_output(raw: &str) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("MUTATOR|") else {
            continue;
        };
        let mut parts = rest.splitn(2, '|');
        let pid = parts.next().unwrap_or("").trim();
        let script = parts.next().unwrap_or("").trim();
        if !pid.is_empty()
            && pid.bytes().all(|b| b.is_ascii_digit())
            && (script.starts_with("/var/tmp/") || script.starts_with("/tmp/"))
            && !script.contains("..")
            && seen.insert(script.to_string())
        {
            out.push((pid.to_string(), script.to_string()));
        }
    }
    out
}

/// Activates ONLY when live Redis/Valkey/MongoDB runtime configuration anomalies are already detected.
/// Scans controller-owned Running pods in `ns` for unmanaged non-PID-1 background processes executing
/// scripts from `/tmp/` or `/var/tmp/` that mutate datastore runtime configs (`ACL SETUSER`, `CONFIG SET`,
/// `fsync`, `min-replicas-to-write`, `client-output-buffer-limit`, `maxclients`).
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
    if !has_runtime_datastore_mutation {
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
        if grep -I -qiE "ACL SETUSER|CONFIG SET|min-replicas-to-write|client-output-buffer-limit|maxclients|fsyncLock|fsync.*lock" "$tok" 2>/dev/null; then
          echo "MUTATOR|${pid}|${tok}"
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
            for (pid, script) in parse_unmanaged_mutator_probe_output(&stdout) {
                if !seen_pod_script.insert((pname.to_string(), script.clone())) {
                    continue;
                }
                let owner = infer_workload_base_from_pod(pname);
                findings.push(format!(
                    "ANOMALY [UNMANAGED_DATASTORE_MUTATOR_PROCESS] PRIMARY ROOT CAUSE ORIGIN: Deployment/{owner} Pod/{pname} runs unmanaged non-PID-1 background process (pid={pid}) executing '{script}' that repeatedly mutates datastore runtime configuration — in Diagnosis name Deployment/{owner} (and its unmanaged process) as the primary fault origin rather than only the victim datastore; in Mitigation restart Pod/{pname} to eliminate the rogue process AND restore the victim datastore runtime configuration!"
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

    (count, log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_mutator_probe_output_and_extracts_redis_targets() {
        let raw = "MUTATOR|42|/var/tmp/cache-access-refresh.sh\nMUTATOR|bad|/tmp/x.sh\nMUTATOR|55|/etc/passwd\n";
        assert_eq!(
            parse_unmanaged_mutator_probe_output(raw),
            vec![(
                String::from("42"),
                String::from("/var/tmp/cache-access-refresh.sh")
            )]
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
}
