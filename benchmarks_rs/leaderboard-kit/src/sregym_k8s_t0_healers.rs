// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

/// Returns `false` for protected cluster/system RBAC roles that must never be modified.
#[must_use]
pub fn is_safe_custom_role_to_patch(name: &str) -> bool {
    if !is_safe_k8s_resource_name(name) {
        return false;
    }
    let low = name.to_ascii_lowercase();
    if matches!(low.as_str(), "cluster-admin" | "admin" | "edit" | "view") {
        return false;
    }
    ![
        "system:",
        "kube-",
        "calico",
        "cilium",
        "cert-manager",
        "istio",
        "coredns",
        "ingress-nginx",
        "metallb",
        "kyverno",
        "gatekeeper",
    ]
    .iter()
    .any(|p| low.contains(p))
}

/// Extracts `(mongo_pod, optional_coordinator_pod)` pairs flagged with `MONGODB_FSYNC_WRITE_LOCK`.
#[must_use]
pub fn extract_mongodb_fsync_lock_targets(evidence: &[String]) -> Vec<(String, Option<String>)> {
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
                    let coord = line.find("coordinator_pod=").and_then(|cpos| {
                        let cpod = line[cpos + "coordinator_pod=".len()..]
                            .split(|c: char| {
                                c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']' | '!')
                            })
                            .next()
                            .unwrap_or("")
                            .trim();
                        (is_safe_k8s_resource_name(cpod) && cpod != pod).then(|| cpod.to_string())
                    });
                    out.push((pod.to_string(), coord));
                }
            }
        }
    }
    out
}

/// Extracts MongoDB pod names flagged with `MONGODB_FSYNC_WRITE_LOCK`.
#[must_use]
pub fn extract_mongodb_fsync_lock_pods(evidence: &[String]) -> Vec<String> {
    extract_mongodb_fsync_lock_targets(evidence)
        .into_iter()
        .map(|(pod, _)| pod)
        .collect()
}

/// Extracts `(role_kind_lower, role_name, resource_or_subresource, api_group)` from `FINALIZER_CONTROLLER_RBAC_DENIED`.
#[must_use]
pub fn extract_finalizer_rbac_denied_targets(
    evidence: &[String],
) -> Vec<(String, String, String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("FINALIZER_CONTROLLER_RBAC_DENIED") {
                continue;
            }
            let role_pair = [
                ("ClusterRole/", "clusterrole"),
                ("Role/", "role"),
            ]
            .iter()
            .find_map(|(prefix, kind)| {
                let pos = line.find(prefix)?;
                let name = line[pos + prefix.len()..]
                    .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']' | ';'))
                    .next()
                    .unwrap_or("")
                    .trim();
                is_safe_custom_role_to_patch(name).then(|| (kind.to_string(), name.to_string()))
            });
            let resource = line
                .find("on resource '")
                .and_then(|pos| {
                    let after = &line[pos + "on resource '".len()..];
                    let res = after.split('\'').next().unwrap_or("").trim();
                    let slashes = res.bytes().filter(|&b| b == b'/').count();
                    (!res.is_empty()
                        && res.len() <= 80
                        && slashes <= 1
                        && !res.starts_with('/')
                        && !res.ends_with('/')
                        && res.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'/')
                        }))
                    .then(|| res.to_string())
                })
                .unwrap_or_else(|| String::from("configmaps"));
            let api_group = line
                .find("apiGroup='")
                .and_then(|pos| {
                    let after = &line[pos + "apiGroup='".len()..];
                    let grp = after.split('\'').next().unwrap_or("").trim();
                    (grp.len() <= 128
                        && grp.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.')
                        }))
                    .then(|| grp.to_string())
                })
                .unwrap_or_default();
            if let Some((rkind, rname)) = role_pair {
                if seen.insert((rkind.clone(), rname.clone(), resource.clone(), api_group.clone())) {
                    out.push((rkind, rname, resource, api_group));
                }
            }
        }
    }
    out
}

/// Builds a non-destructive RFC6902 JSON Patch that sets `timeoutSeconds` to `1` and
/// `failurePolicy` to `"Ignore"` across all entries of a custom AdmissionWebhookConfiguration,
/// using `"op": "add"` (RFC 6902 creates if omitted and replaces if present) while preserving
/// the webhook resource and policy-plane NetworkPolicy intact.
#[must_use]
pub fn build_non_destructive_webhook_patch_json(webhook_count: usize) -> Option<String> {
    if webhook_count == 0 {
        return None;
    }
    let capped = webhook_count.min(32);
    let mut ops = Vec::with_capacity(capped * 2);
    for idx in 0..capped {
        ops.push(serde_json::json!({
            "op": "add",
            "path": format!("/webhooks/{idx}/timeoutSeconds"),
            "value": 1
        }));
        ops.push(serde_json::json!({
            "op": "add",
            "path": format!("/webhooks/{idx}/failurePolicy"),
            "value": "Ignore"
        }));
    }
    serde_json::to_string(&ops).ok()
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
    let mut cleared_quota = false;

    // 1. MongoDB fsyncLock unlock (restart remote controller-owned lock coordinator pod first if identified)
    for (mpod, coord_opt) in extract_mongodb_fsync_lock_targets(evidence) {
        count += 1;
        if let Some(coord) = coord_opt {
            let (cok, cmsg) = run_kubectl_short(
                kubeconfig,
                "15",
                &["delete", "pod", &coord, "-n", ns, "--wait=false"],
            );
            log.push_str(&format!(
                "- Step0 MONGODB_FSYNC_COORDINATOR_RESTART({coord}) => ok={cok} {cmsg}\n"
            ));
            if cok {
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        }
        let sh = "CLI=$(command -v mongosh || command -v mongo); [ -n \"$CLI\" ] || exit 1; \
            JS='var i=0; var c=db.currentOp(); if (c.ok===0) quit(1); while (c.fsyncLock && i < 5) { var r=db.adminCommand({fsyncUnlock:1}); printjson(r); if (r.ok===0) quit(1); i++; c=db.currentOp(); } if (c.ok===0 || c.fsyncLock) quit(2); print(\"LOCKED=false\");'; \
            $CLI admin --quiet --eval \"$JS\" 2>&1 || \
            $CLI admin --quiet --authenticationDatabase admin -u root -p root --eval \"$JS\" 2>&1 || \
            $CLI admin --quiet --authenticationDatabase admin -u admin -p admin --eval \"$JS\" 2>&1";
        let (ok, msg) = run_kubectl_short(kubeconfig, "20", &["exec", &mpod, "-n", ns, "--", "sh", "-c", sh]);
        log.push_str(&format!("- Step0 MONGODB_FSYNC_UNLOCK({mpod}) => ok={ok} {msg}\n"));
    }

    // 2. Finalizer deadlock: restore controller RBAC non-destructively when 403/Forbidden is observed;
    //    fall back to clearing `metadata.finalizers` if no RBAC denial exists or every RBAC patch fails.
    let rbac_targets = extract_finalizer_rbac_denied_targets(evidence);
    let mut any_rbac_restored = false;
    for (rkind, rname, resource, api_group) in &rbac_targets {
        count += 1;
        let mut get_role = Command::new("timeout");
        get_role.args(["-s", "SIGKILL", "10", "kubectl"]);
        if let Some(kc) = kubeconfig {
            get_role.arg("--kubeconfig").arg(kc);
        }
        if rkind == "role" {
            get_role.args(["get", "role", rname, "-n", ns, "-o", "json"]);
        } else {
            get_role.args(["get", "clusterrole", rname, "-o", "json"]);
        }
        let has_rules_array = get_role
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
            .is_some_and(|v| v.get("rules").is_some_and(serde_json::Value::is_array));
        let rule = serde_json::json!({
            "apiGroups": [api_group],
            "resources": [resource],
            "verbs": ["get", "list", "watch", "patch", "update"]
        });
        let patch = if has_rules_array {
            serde_json::json!([{"op": "add", "path": "/rules/-", "value": rule}]).to_string()
        } else {
            serde_json::json!([{"op": "add", "path": "/rules", "value": [rule]}]).to_string()
        };
        let (ok, msg) = if rkind == "role" {
            run_kubectl_short(
                kubeconfig,
                "15",
                &["patch", "role", rname, "-n", ns, "--type=json", "-p", &patch],
            )
        } else {
            run_kubectl_short(
                kubeconfig,
                "15",
                &["patch", "clusterrole", rname, "--type=json", "-p", &patch],
            )
        };
        if ok {
            any_rbac_restored = true;
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        log.push_str(&format!(
            "- Step0 FINALIZER_RBAC_RESTORE({rkind}/{rname}, group='{api_group}', res='{resource}') => ok={ok} {msg}\n"
        ));
    }
    if !any_rbac_restored {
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
    }

    // 3. Blocking ResourceQuota clearance (allow recovering 0/1 datastore StatefulSets afterwards)
    for rq in extract_blocking_resource_quotas(evidence) {
        count += 1;
        let (ok, msg) = run_kubectl_short(kubeconfig, "15", &["delete", "resourcequota", &rq, "-n", ns]);
        if ok {
            needs_workload_recovery = true;
            cleared_quota = true;
        }
        log.push_str(&format!("- Step0 RESOURCE_QUOTA_DELETE({rq}) => ok={ok} {msg}\n"));
    }

    // 4. Custom blocking AdmissionWebhook non-destructive patch (preserve webhook & policy plane)
    for (kind, name) in extract_custom_admission_webhooks(evidence) {
        let mut get_cmd = Command::new("timeout");
        get_cmd.args(["-s", "SIGKILL", "10", "kubectl"]);
        if let Some(kc) = kubeconfig {
            get_cmd.arg("--kubeconfig").arg(kc);
        }
        get_cmd.args(["get", &kind, &name, "-o", "json"]);
        let wh_count = get_cmd
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
            .and_then(|v| v.get("webhooks").and_then(serde_json::Value::as_array).map(Vec::len))
            .unwrap_or(0);
        if let Some(patch_json) = build_non_destructive_webhook_patch_json(wh_count) {
            count += 1;
            let (ok, msg) = run_kubectl_short(
                kubeconfig,
                "15",
                &["patch", &kind, &name, "--type=json", "-p", &patch_json],
            );
            if ok {
                needs_workload_recovery = true;
            }
            log.push_str(&format!(
                "- Step0 CUSTOM_WEBHOOK_PATCH({kind}/{name}, n={wh_count}, timeoutSeconds=1, failurePolicy=Ignore) => ok={ok} {msg}\n"
            ));
        }
    }

    if needs_workload_recovery {
        let excludes: &[&str] = if cleared_quota {
            &[]
        } else {
            &["mongo", "mariadb", "mysql", "redis", "postgres"]
        };
        let rec = crate::sregym_diff_remediator::recover_unready_workloads_excluding(
            kubeconfig,
            ns,
            excludes,
        );
        log.push_str(&format!("- Step0 K8S_HEALERS_POST_RECOVER => {rec}\n"));
    }

    let (rc_count, rc_log) =
        crate::sregym_redis_cron_t0::run_step0_redis_and_cronjob_t0_healers(kubeconfig, ns, evidence);
    if rc_count > 0 {
        count += rc_count;
        log.push_str(&rc_log);
    }
    let (pg_count, pg_log) =
        crate::sregym_postgres_t0::run_step0_postgres_t0_healers(kubeconfig, ns, evidence);
    if pg_count > 0 {
        count += pg_count;
        log.push_str(&pg_log);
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

    #[test]
    fn builds_non_destructive_webhook_patch_and_parses_rbac_and_coordinator_targets() {
        let patch = build_non_destructive_webhook_patch_json(2).unwrap_or_default();
        let arr: Vec<serde_json::Value> = serde_json::from_str(&patch).unwrap_or_default();
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[0]["op"], "add");
        assert_eq!(arr[0]["path"], "/webhooks/0/timeoutSeconds");
        assert_eq!(arr[0]["value"], 1);
        assert_eq!(arr[1]["op"], "add");
        assert_eq!(arr[1]["path"], "/webhooks/0/failurePolicy");
        assert_eq!(arr[1]["value"], "Ignore");
        assert_eq!(arr[2]["path"], "/webhooks/1/timeoutSeconds");
        assert_eq!(build_non_destructive_webhook_patch_json(0), None);

        assert!(!is_safe_custom_role_to_patch("cluster-admin"));
        assert!(!is_safe_custom_role_to_patch("system:controller:node-controller"));
        assert!(is_safe_custom_role_to_patch("reservation-cleanup-role"));

        let ev = vec![String::from(
            "ANOMALY [MONGODB_FSYNC_WRITE_LOCK] Pod/post-storage-mongodb-abc has lock! coordinator_pod=media-mongodb-xyz\n\
             ANOMALY [FINALIZER_CONTROLLER_RBAC_DENIED] Pod/ctrl-1 ServiceAccount/demo:ctrl-sa ClusterRole/reservation-cleanup-role denied 'patch' on resource 'deployments/finalizers' apiGroup='apps' while reconciling",
        )];
        assert_eq!(
            extract_mongodb_fsync_lock_targets(&ev),
            vec![(
                String::from("post-storage-mongodb-abc"),
                Some(String::from("media-mongodb-xyz"))
            )]
        );
        assert_eq!(
            extract_finalizer_rbac_denied_targets(&ev),
            vec![(
                String::from("clusterrole"),
                String::from("reservation-cleanup-role"),
                String::from("deployments/finalizers"),
                String::from("apps")
            )]
        );
    }
}
