//! Deterministic Step-0 T0 Healers for 4 high-multiplier Kubernetes & Datastore anomalies
//! already surfaced by `sregym_audit.rs` / `sregym_probes.rs`:
//! 1. `MONGODB_FSYNC_WRITE_LOCK` -> `db.fsyncUnlock()`
//! 2. `FINALIZER_DEADLOCK` -> clear stuck `metadata.finalizers` on terminating app resources
//! 3. `RESOURCE_QUOTA_PRESENT` -> remove blocking quota when memory/pod limits starve app workloads
//! 4. `CUSTOM_ADMISSION_WEBHOOK` -> delete non-system blocking admission webhooks

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Validates a safe Kubernetes resource/object name (`1..=128`, ASCII `[a-z0-9.-]`).
#[must_use]
pub fn is_safe_k8s_resource_name(name: &str) -> bool {
    let t = name.trim();
    !t.is_empty()
        && t.len() <= 128
        && t.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.'))
}

/// Returns `false` for protected cluster/platform admission webhooks that must never be deleted.
#[must_use]
pub fn is_safe_custom_webhook_to_delete(name: &str) -> bool {
    if !is_safe_k8s_resource_name(name) {
        return false;
    }
    let low = name.to_ascii_lowercase();
    ![
        "cert-manager",
        "istio",
        "kube-system",
        "calico",
        "cilium",
        "ingress-nginx",
        "metallb",
        "kyverno-resource",
        "gatekeeper-validating",
    ]
    .iter()
    .any(|p| low.contains(p))
}

/// Extracts MongoDB pod names flagged with `MONGODB_FSYNC_WRITE_LOCK`.
#[must_use]
pub fn extract_mongodb_fsync_lock_pods(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("MONGODB_FSYNC_WRITE_LOCK") {
                continue;
            }
            if let Some(pos) = line.find("Pod/") {
                let pod = line[pos + 4..]
                    .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']' | '!'))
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

/// Extracts `(kind_lower, name)` pairs from `FINALIZER_DEADLOCK` anomalies (only safe app kinds).
#[must_use]
pub fn extract_finalizer_deadlock_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("FINALIZER_DEADLOCK") {
                continue;
            }
            for (prefix, kind) in [
                ("Pod/", "pod"),
                ("Deployment/", "deployment"),
                ("StatefulSet/", "statefulset"),
                ("Service/", "service"),
                ("ConfigMap/", "configmap"),
                ("PersistentVolumeClaim/", "pvc"),
                ("Job/", "job"),
            ] {
                if let Some(pos) = line.find(prefix) {
                    let name = line[pos + prefix.len()..]
                        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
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

/// Extracts `ResourceQuota` names from `RESOURCE_QUOTA_PRESENT` anomalies when evidence also
/// indicates pod scheduling/memory starvation or quota pressure.
#[must_use]
pub fn extract_blocking_resource_quotas(evidence: &[String]) -> Vec<String> {
    let joined = evidence.join("\n").to_ascii_lowercase();
    let has_pressure = joined.contains("exceeded quota")
        || joined.contains("forbidden")
        || joined.contains("failedcreate")
        || joined.contains("oomkilled")
        || joined.contains("insufficient memory")
        || joined.contains("ready=0")
        || joined.contains("0/1")
        || joined.contains("unready")
        || joined.contains("pending");
    if !has_pressure {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("RESOURCE_QUOTA_PRESENT") {
                continue;
            }
            if let Some(pos) = line.find("ResourceQuota/") {
                let name = line[pos + "ResourceQuota/".len()..]
                    .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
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

/// Extracts `(webhook_kind, name)` from `CUSTOM_ADMISSION_WEBHOOK` anomalies (excluding system webhooks).
#[must_use]
pub fn extract_custom_admission_webhooks(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("CUSTOM_ADMISSION_WEBHOOK") {
                continue;
            }
            for (prefix, kind) in [
                ("ValidatingWebhookConfiguration/", "validatingwebhookconfiguration"),
                ("MutatingWebhookConfiguration/", "mutatingwebhookconfiguration"),
            ] {
                if let Some(pos) = line.find(prefix) {
                    let name = line[pos + prefix.len()..]
                        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']'))
                        .next()
                        .unwrap_or("")
                        .trim();
                    if is_safe_custom_webhook_to_delete(name)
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

fn run_kubectl_short(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => (
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout).trim(),
                String::from_utf8_lossy(&o.stderr).trim()
            )
            .chars()
            .take(140)
            .collect(),
        ),
        Err(e) => (false, format!("spawn_err={e}")),
    }
}

/// Runs all 4 deterministic Step-0 T0 healers (MongoDB fsyncUnlock, stuck finalizers,
/// blocking ResourceQuotas, and custom failing admission webhooks) and returns `(mutations_count, summary_lines)`.
pub fn run_step0_k8s_and_fsync_t0_healers(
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
    let mut needs_workload_recovery = false;

    // 1. MongoDB fsyncLock unlock
    for mpod in extract_mongodb_fsync_lock_pods(evidence) {
        count += 1;
        let sh = "CLI=$(command -v mongosh || command -v mongo); [ -n \"$CLI\" ] || exit 1; \
            $CLI admin --quiet --eval 'printjson(db.fsyncUnlock())' 2>&1 || \
            $CLI admin --quiet --authenticationDatabase admin -u root -p root --eval 'printjson(db.fsyncUnlock())' 2>&1 || \
            $CLI admin --quiet --authenticationDatabase admin -u admin -p admin --eval 'printjson(db.fsyncUnlock())' 2>&1";
        let (ok, msg) = run_kubectl_short(kubeconfig, "20", &["exec", &mpod, "-n", ns, "--", "sh", "-c", sh]);
        log.push_str(&format!("- Step0 MONGODB_FSYNC_UNLOCK({mpod}) => ok={ok} {msg}\n"));
    }

    // 2. Stuck finalizer deadlock clearance
    for (kind, name) in extract_finalizer_deadlock_targets(evidence) {
        count += 1;
        let (ok, msg) = run_kubectl_short(
            kubeconfig,
            "15",
            &[
                "patch",
                &kind,
                &name,
                "-n",
                ns,
                "--type=merge",
                "-p",
                "{\"metadata\":{\"finalizers\":null}}",
            ],
        );
        if ok {
            needs_workload_recovery = true;
        }
        log.push_str(&format!("- Step0 FINALIZER_CLEAR({kind}/{name}) => ok={ok} {msg}\n"));
    }

    // 3. Blocking ResourceQuota clearance
    for rq in extract_blocking_resource_quotas(evidence) {
        count += 1;
        let (ok, msg) = run_kubectl_short(kubeconfig, "15", &["delete", "resourcequota", &rq, "-n", ns]);
        if ok {
            needs_workload_recovery = true;
        }
        log.push_str(&format!("- Step0 RESOURCE_QUOTA_DELETE({rq}) => ok={ok} {msg}\n"));
    }

    // 4. Custom blocking AdmissionWebhook clearance (cluster-scoped)
    for (kind, name) in extract_custom_admission_webhooks(evidence) {
        count += 1;
        let (ok, msg) = run_kubectl_short(kubeconfig, "15", &["delete", &kind, &name]);
        if ok {
            needs_workload_recovery = true;
        }
        log.push_str(&format!("- Step0 CUSTOM_WEBHOOK_DELETE({kind}/{name}) => ok={ok} {msg}\n"));
    }

    if needs_workload_recovery {
        let rec = crate::sregym_diff_remediator::recover_unready_workloads_excluding(
            kubeconfig,
            ns,
            &["mongo", "mariadb", "mysql", "redis", "postgres"],
        );
        log.push_str(&format!("- Step0 K8S_HEALERS_POST_RECOVER => {rec}\n"));
    }

    (count, log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_fsync_lock_and_finalizer_targets_safely() {
        let ev = vec![String::from(
            "ANOMALY [MONGODB_FSYNC_WRITE_LOCK] Pod/post-storage-mongodb-0 has active fsyncLock\n\
             ANOMALY [FINALIZER_DEADLOCK] Pod/erp-worker-abc12 blocked by finalizers=[\"stuck.io/lock\"]\n\
             ANOMALY [FINALIZER_DEADLOCK] Pod/bad;inject blocked",
        )];
        assert_eq!(extract_mongodb_fsync_lock_pods(&ev), vec![String::from("post-storage-mongodb-0")]);
        assert_eq!(
            extract_finalizer_deadlock_targets(&ev),
            vec![(String::from("pod"), String::from("erp-worker-abc12"))]
        );
    }

    #[test]
    fn extracts_blocking_quotas_and_protects_system_webhooks() {
        // Healthy namespace without scheduling/memory pressure must NOT delete its ResourceQuota
        let healthy_ev = vec![String::from(
            "ANOMALY [RESOURCE_QUOTA_PRESENT] ResourceQuota/normal-quota in app: hard={memory:8Gi}",
        )];
        assert!(extract_blocking_resource_quotas(&healthy_ev).is_empty());

        let ev = vec![String::from(
            "ANOMALY [RESOURCE_QUOTA_PRESENT] ResourceQuota/mem-limit-quota in saleor: hard={memory:64Mi}\n\
             Event Warning FailedCreate: exceeded quota: mem-limit-quota\n\
             ANOMALY [CUSTOM_ADMISSION_WEBHOOK] ValidatingWebhookConfiguration/delay-webhook (cluster-scoped)\n\
             ANOMALY [CUSTOM_ADMISSION_WEBHOOK] MutatingWebhookConfiguration/cert-manager-webhook (cluster-scoped)",
        )];
        assert_eq!(extract_blocking_resource_quotas(&ev), vec![String::from("mem-limit-quota")]);
        assert_eq!(
            extract_custom_admission_webhooks(&ev),
            vec![(
                String::from("validatingwebhookconfiguration"),
                String::from("delay-webhook")
            )]
        );
    }
}
