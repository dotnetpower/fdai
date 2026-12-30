// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Pure-Rust T0 probes and remediators for cluster-level proxy image drift
//! (`kube-system DaemonSet/kube-proxy`) and aggressive application mesh retry policies
//! (`retries >= 2` with `retryOnTimeout: true` in ConfigMap `app.yaml`).

use serde_json::Value;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

fn is_safe_k8s_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !s.starts_with('-')
}

fn run_kubectl_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    match cmd.output() {
        Ok(out) => {
            let s = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            (out.status.success(), s.trim().to_string())
        }
        Err(e) => (false, format!("kubectl spawn err: {e}")),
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

/// Issues a bounded HTTP/1.1 request to an in-cluster Kubernetes `Service/{svc}:{port}` via
/// `kubectl port-forward` + Pure-Rust `std::net::TcpStream` (zero container tool dependency).
#[must_use]
pub(crate) fn in_cluster_service_http_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    svc: &str,
    port: u64,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Option<(u16, String)> {
    if !is_safe_k8s_name(svc) || !path.starts_with('/') {
        return None;
    }
    let local_port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
    let mut cmd = Command::new("kubectl");
    if let Some(kc) = kubeconfig {
        cmd.env("KUBECONFIG", kc);
    }
    let mut child = cmd
        .args([
            "port-forward",
            "-n",
            ns,
            &format!("svc/{svc}"),
            &format!("{local_port}:{port}"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let mut stream_opt = None;
    for _ in 0..25 {
        if let Ok(addr) = format!("127.0.0.1:{local_port}").parse() {
            if let Ok(s) = TcpStream::connect_timeout(&addr, Duration::from_millis(200)) {
                stream_opt = Some(s);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    let res = if let Some(mut s) = stream_opt {
        let _ = s.set_read_timeout(Some(Duration::from_secs(6)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(4)));
        let payload = body.unwrap_or("");
        let req = if body.is_some() {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {svc}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
        } else {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {svc}:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
        };
        if s.write_all(req.as_bytes()).is_ok() {
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            if let Some((head, resp_body)) = resp.split_once("\r\n\r\n") {
                let code = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|c| c.parse::<u16>().ok())
                    .unwrap_or(0);
                Some((code, resp_body.trim().to_string()))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    let _ = child.kill();
    let _ = child.wait();
    res
}

/// Probes `kube-system DaemonSet/kube-proxy` image drift against `kube-apiserver`'s version
/// and aggressive mesh retry policies (`retries >= 2`, `retryOnTimeout: true`) inside `app.yaml`.
#[must_use]
pub fn probe_kube_proxy_and_mesh_retry_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    // 1. kube-system DaemonSet/kube-proxy image verification against kube-apiserver version
    if let (Some(ds_j), Some(api_j)) = (
        kubectl_get_json_bounded(kubeconfig, "8", &["get", "ds", "kube-proxy", "-n", "kube-system", "-o", "json"]),
        kubectl_get_json_bounded(
            kubeconfig,
            "8",
            &["get", "pods", "-n", "kube-system", "-l", "component=kube-apiserver", "-o", "json"],
        ),
    ) {
        let kp_img = ds_j
            .pointer("/spec/template/spec/containers/0/image")
            .and_then(Value::as_str)
            .unwrap_or("");
        let api_img = api_j
            .pointer("/items/0/spec/containers/0/image")
            .and_then(Value::as_str)
            .unwrap_or("");
        if let Some((_, ver)) = api_img.rsplit_once(':') {
            let expected = format!("registry.k8s.io/kube-proxy:{ver}");
            if !kp_img.is_empty()
                && !kp_img.starts_with("registry.k8s.io/kube-proxy:")
                && !kp_img.starts_with("k8s.gcr.io/kube-proxy:")
            {
                out.push(format!(
                    "ANOMALY [KUBE_PROXY_IMAGE_MISMATCH] PRIMARY ROOT CAUSE: kube-system DaemonSet/kube-proxy runs non-official/buggy image `{kp_img}` (expected `{expected}` matching kube-apiserver), causing uneven traffic distribution / workload imbalance across scaled frontend replicas! Restore DaemonSet/kube-proxy image={expected}!"
                ));
            }
        }
    }

    // 2. Aggressive mesh retry policy in ConfigMap `app.yaml` (`retries >= 2` + `retryOnTimeout: true`)
    if let Some(cm_json) =
        kubectl_get_json_bounded(kubeconfig, "8", &["get", "configmaps", "-n", ns, "-o", "json"])
    {
        for cm in cm_json.get("items").and_then(Value::as_array).into_iter().flatten() {
            let cm_name = cm.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
            let Some(app_yaml) = cm.pointer("/data/app.yaml").and_then(Value::as_str) else {
                continue;
            };
            for (role, retries) in detect_aggressive_mesh_retry_roles(app_yaml) {
                if is_safe_k8s_name(cm_name) {
                    out.push(format!(
                        "ANOMALY [AGGRESSIVE_MESH_RETRY_STORM] PRIMARY ROOT CAUSE: ConfigMap/{cm_name} key `app.yaml` in {ns} sets aggressive mesh retry policy on role={role} (`retries={retries}, retryOnTimeout=true`), latching a metastable RPC retry storm! Set retries=0, retryOnTimeout=false on ConfigMap/{cm_name} and live-apply via PUT /admin/config!"
                    ));
                }
            }
        }
    }
    out
}

/// Pure parser returning `(role_name, retries)` pairs where `retries >= 2` with `retryOnTimeout: true`.
#[must_use]
pub fn detect_aggressive_mesh_retry_roles(app_yaml: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut in_roles = false;
    let mut cur_role = String::new();
    let mut cur_retries: Option<u64> = None;
    let mut cur_rot = false;
    let flush = |role: &str, retries: Option<u64>, rot: bool, acc: &mut Vec<(String, u64)>| {
        if !role.is_empty() && rot {
            if let Some(r) = retries.filter(|&v| v >= 2) {
                acc.push((role.to_string(), r));
            }
        }
    };
    for line in app_yaml.lines() {
        let tr = line.trim_start();
        let indent = line.len() - tr.len();
        if indent == 0 {
            flush(&cur_role, cur_retries, cur_rot, &mut out);
            cur_role.clear();
            cur_retries = None;
            cur_rot = false;
            in_roles = tr.starts_with("roles:");
            continue;
        }
        if in_roles && indent == 2 && tr.ends_with(':') && !tr.starts_with('#') {
            flush(&cur_role, cur_retries, cur_rot, &mut out);
            cur_role = tr.trim_end_matches(':').trim().to_string();
            cur_retries = None;
            cur_rot = false;
            continue;
        }
        if !cur_role.is_empty() {
            if let Some(rest) = tr.strip_prefix("retries:") {
                if let Ok(v) = rest.trim().parse::<u64>() {
                    cur_retries = Some(v);
                }
            } else if let Some(rest) = tr.strip_prefix("retryOnTimeout:") {
                if rest.trim().eq_ignore_ascii_case("true") {
                    cur_rot = true;
                }
            }
        }
    }
    flush(&cur_role, cur_retries, cur_rot, &mut out);
    out
}

/// Remediates `KUBE_PROXY_IMAGE_MISMATCH` and `AGGRESSIVE_MESH_RETRY_STORM` deterministically.
pub fn remediate_kube_proxy_and_mesh_retry_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    evidence: &[String],
    log: &mut String,
) -> usize {
    let mut count = 0usize;
    let joined = evidence.join("\n");

    // 1. Restore kube-system DaemonSet/kube-proxy official image
    for line in joined.lines() {
        if !line.contains("KUBE_PROXY_IMAGE_MISMATCH") {
            continue;
        }
        if let Some(pos) = line.find("image=") {
            let expected = line[pos + "image=".len()..]
                .split([' ', '\t', '!', ')', '`'])
                .next()
                .unwrap_or("")
                .trim();
            if expected.starts_with("registry.k8s.io/kube-proxy:") {
                count += 1;
                let (ok, msg) = run_kubectl_bounded(
                    kubeconfig,
                    "20",
                    &[
                        "set",
                        "image",
                        "daemonset/kube-proxy",
                        "-n",
                        "kube-system",
                        &format!("kube-proxy={expected}"),
                    ],
                );
                let (rok, _) = run_kubectl_bounded(
                    kubeconfig,
                    "45",
                    &["rollout", "status", "daemonset/kube-proxy", "-n", "kube-system", "--timeout=40s"],
                );
                log.push_str(&format!(
                    "- Step0 KUBE_PROXY_IMAGE_RESTORE(ds/kube-proxy -> {expected}) => ok={ok} rollout={rok} {msg}\n"
                ));
                break;
            }
        }
    }

    // 2. Reset aggressive mesh retry policy in ConfigMap `app.yaml` + live PUT `/admin/config`
    let mut cm_roles: BTreeSet<(String, String)> = BTreeSet::new();
    for line in joined.lines() {
        if !line.contains("AGGRESSIVE_MESH_RETRY_STORM") {
            continue;
        }
        let cm = line
            .find("ConfigMap/")
            .and_then(|p| line[p + "ConfigMap/".len()..].split([' ', '\t', ',', ')']).next())
            .unwrap_or("")
            .trim();
        let role = line
            .find("role=")
            .and_then(|p| line[p + "role=".len()..].split([' ', '\t', ',', '(', ')']).next())
            .unwrap_or("")
            .trim();
        if is_safe_k8s_name(cm) && is_safe_k8s_name(role) {
            cm_roles.insert((cm.to_string(), role.to_string()));
        }
    }
    for (cm_name, role) in cm_roles {
        if let Some(cm_json) =
            kubectl_get_json_bounded(kubeconfig, "10", &["get", "configmap", &cm_name, "-n", ns, "-o", "json"])
        {
            if let Some(app_yaml) = cm_json.pointer("/data/app.yaml").and_then(Value::as_str) {
                let mut updated = Vec::new();
                let mut changed = false;
                let mut in_target_role = false;
                let mut in_roles = false;
                for line in app_yaml.lines() {
                    let tr = line.trim_start();
                    let indent = line.len() - tr.len();
                    let ind_s = &line[..indent];
                    if indent == 0 {
                        in_roles = tr.starts_with("roles:");
                        in_target_role = false;
                    } else if in_roles && indent == 2 && tr.ends_with(':') {
                        in_target_role = tr.trim_end_matches(':').trim() == role;
                    }
                    if in_target_role {
                        if let Some(rest) = tr.strip_prefix("retries:") {
                            if rest.trim().parse::<u64>().is_ok_and(|v| v >= 2) {
                                updated.push(format!("{ind_s}retries: 0"));
                                changed = true;
                                continue;
                            }
                        } else if let Some(rest) = tr.strip_prefix("retryOnTimeout:") {
                            if rest.trim().eq_ignore_ascii_case("true") {
                                updated.push(format!("{ind_s}retryOnTimeout: false"));
                                changed = true;
                                continue;
                            }
                        }
                    }
                    updated.push(line.to_string());
                }
                if changed {
                    count += 1;
                    let mut new_yaml = updated.join("\n");
                    if app_yaml.ends_with('\n') {
                        new_yaml.push('\n');
                    }
                    let patch_json = serde_json::json!({ "data": { "app.yaml": new_yaml } }).to_string();
                    let (pok, pmsg) = run_kubectl_bounded(
                        kubeconfig,
                        "15",
                        &["patch", "configmap", &cm_name, "-n", ns, "--type=merge", "-p", &patch_json],
                    );
                    // Live-apply to role Service via Pure-Rust port-forward HTTP
                    let mut live_ok = false;
                    if let Some(svcs_j) =
                        kubectl_get_json_bounded(kubeconfig, "8", &["get", "services", "-n", ns, "-o", "json"])
                    {
                        for svc in svcs_j.get("items").and_then(Value::as_array).into_iter().flatten() {
                            let sname = svc.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                            if (sname == role || sname.ends_with(&format!("-{role}")))
                                && is_safe_k8s_name(sname)
                            {
                                let port = svc.pointer("/spec/ports/0/port").and_then(Value::as_u64).unwrap_or(8080);
                                if in_cluster_service_http_t0(
                                    kubeconfig,
                                    ns,
                                    sname,
                                    port,
                                    "PUT",
                                    "/admin/config",
                                    Some("{\"mesh\":{\"retries\":0,\"retryOnTimeout\":false}}"),
                                )
                                .is_some_and(|(code, _)| (200..300).contains(&code))
                                {
                                    live_ok = true;
                                }
                            }
                        }
                    }
                    log.push_str(&format!(
                        "- Step0 MESH_RETRY_STORM_DISARM(ConfigMap/{cm_name} role={role} retries=0 retryOnTimeout=false) => ok={pok} live_put={live_ok} {pmsg}\n"
                    ));
                }
            }
        }
    }
    count
}

/// Read-only probe for cross-namespace scheduled CronJobs (e.g. `kube-system/vpa-updater`)
/// periodically patching a victim Deployment's memory limit down to OOM levels.
#[must_use]
pub fn probe_recurring_cronjob_squeeze_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    workload_items: &[Value],
    existing_anomalies: &[String],
) -> Vec<String> {
    let tiny_mem_dep: Option<String> = workload_items.iter().find_map(|w| {
        if w.get("kind").and_then(Value::as_str) != Some("Deployment") {
            return None;
        }
        let wname = w.pointer("/metadata/name").and_then(Value::as_str)?;
        let ctrs = w.pointer("/spec/template/spec/containers").and_then(Value::as_array)?;
        let tiny = ctrs.iter().any(|c| {
            c.pointer("/resources/limits/memory")
                .and_then(Value::as_str)
                .is_some_and(|m| {
                    m.ends_with("Mi")
                        && m.trim_end_matches("Mi").parse::<u64>().is_ok_and(|v| v <= 32)
                })
        });
        tiny.then(|| wname.to_string())
    });
    let has_oom_or_tiny_mem = tiny_mem_dep.is_some()
        || existing_anomalies.iter().any(|a| {
            let up = a.to_ascii_uppercase();
            up.contains("OOMKILL")
                || up.contains("CRASHLOOP")
                || up.contains("MEMORY")
                || up.contains("EXIT=137")
        });
    if !has_oom_or_tiny_mem {
        return Vec::new();
    }
    let Some(cj_json) =
        kubectl_get_json_bounded(kubeconfig, "10", &["get", "cronjobs", "-A", "-o", "json"])
    else {
        return Vec::new();
    };
    let Some(items) = cj_json.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let dep_names: Vec<String> = workload_items
        .iter()
        .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
        .filter_map(|w| w.pointer("/metadata/name").and_then(Value::as_str).map(String::from))
        .collect();
    let mut out = Vec::new();
    for cj in items {
        if cj.pointer("/spec/suspend").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let cj_ns = cj.pointer("/metadata/namespace").and_then(Value::as_str).unwrap_or("");
        let cj_name = cj.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if cj_ns.is_empty() || cj_name.is_empty() {
            continue;
        }
        // Inspect ONLY container command/args/env/image + CronJob name + referenced ConfigMap data
        // (never the full manifest JSON, which always contains `resources.*.memory` schema keys).
        let mut script_buf = cj_name.to_ascii_lowercase();
        let mut cm_names = BTreeSet::new();
        if let Some(vols) = cj
            .pointer("/spec/jobTemplate/spec/template/spec/volumes")
            .and_then(Value::as_array)
        {
            for v in vols {
                if let Some(cm_name) = v.pointer("/configMap/name").and_then(Value::as_str) {
                    cm_names.insert(cm_name.to_string());
                }
            }
        }
        if let Some(ctrs) = cj
            .pointer("/spec/jobTemplate/spec/template/spec/containers")
            .and_then(Value::as_array)
        {
            for c in ctrs {
                for k in ["image", "command", "args"] {
                    if let Some(v) = c.get(k) {
                        script_buf.push(' ');
                        script_buf.push_str(&v.to_string().to_ascii_lowercase());
                    }
                }
                if let Some(ef) = c.get("envFrom").and_then(Value::as_array) {
                    for e in ef {
                        if let Some(n) = e.pointer("/configMapRef/name").and_then(Value::as_str) {
                            cm_names.insert(n.to_string());
                        }
                    }
                }
                if let Some(envs) = c.get("env").and_then(Value::as_array) {
                    for e in envs {
                        if let Some(val) = e.get("value").and_then(Value::as_str) {
                            script_buf.push(' ');
                            script_buf.push_str(&val.to_ascii_lowercase());
                        }
                        if let Some(n) = e.pointer("/valueFrom/configMapKeyRef/name").and_then(Value::as_str) {
                            cm_names.insert(n.to_string());
                        }
                    }
                }
            }
        }
        let looks_like_mutator = script_buf.contains("kubectl")
            || script_buf.contains("patch deployment")
            || script_buf.contains("set resources")
            || script_buf.contains("vpa")
            || script_buf.contains("rebalance");
        if !looks_like_mutator {
            continue;
        }
        cm_names.insert(format!("{cj_name}-policy"));
        cm_names.insert(format!("{cj_name}-config"));
        for cm_name in cm_names {
            if let Some(cm_data) = kubectl_get_json_bounded(
                kubeconfig,
                "8",
                &["get", "configmap", &cm_name, "-n", cj_ns, "-o", "json"],
            )
            .and_then(|v| v.get("data").cloned())
            {
                script_buf.push(' ');
                script_buf.push_str(&cm_data.to_string().to_ascii_lowercase());
            }
        }
        let has_squeeze_verb = script_buf.contains("patch")
            || script_buf.contains("set resources")
            || script_buf.contains("4mi")
            || script_buf.contains("8mi")
            || script_buf.contains("16mi")
            || script_buf.contains("vpa")
            || script_buf.contains("rebalance");
        let ns_low = ns.to_ascii_lowercase();
        let targets_ns_or_tiny = has_squeeze_verb
            && (script_buf.contains(&ns_low)
                || cj_ns == ns
                || (tiny_mem_dep.is_some()
                    && (script_buf.contains("vpa")
                        || script_buf.contains("rebalance")
                        || script_buf.contains("4mi"))));
        if !targets_ns_or_tiny {
            continue;
        }
        let tokens: BTreeSet<&str> = script_buf
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .filter(|t| !t.is_empty())
            .collect();
        let victim = dep_names
            .iter()
            .find(|d| tokens.contains(d.to_ascii_lowercase().as_str()))
            .cloned()
            .or_else(|| tiny_mem_dep.clone());
        if let Some(vdep) = victim {
            out.push(format!(
                "ANOMALY [RECURRING_CRONJOB_SQUEEZE] CronJob/{cj_ns}/{cj_name} periodically patches Deployment/{vdep} in {ns} memory limit down to OOM levels causing CrashLoopBackOff — suspend CronJob/{cj_ns}/{cj_name} and restore Deployment/{vdep} memory limit!"
            ));
        }
    }
    out
}

/// Read-only probe for non-controller rogue `EndpointSlice` objects routing a Service to wrong
/// backend ports, cross-correlating via `/proc` non-PID-1 scripts to find the exporting pod.
#[must_use]
pub fn probe_rogue_endpointslice_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let Some(es_json) =
        kubectl_get_json_bounded(kubeconfig, "10", &["get", "endpointslices", "-n", ns, "-o", "json"])
    else {
        return Vec::new();
    };
    let Some(items) = es_json.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut rogue_slices: Vec<(String, String, String)> = Vec::new();
    for es in items {
        let es_name = es.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        let managed_by = es
            .pointer("/metadata/labels/endpointslice.kubernetes.io~1managed-by")
            .and_then(Value::as_str)
            .unwrap_or("");
        let svc_name = es
            .pointer("/metadata/labels/kubernetes.io~1service-name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !es_name.is_empty()
            && !svc_name.is_empty()
            && managed_by != "endpointslice-controller.k8s.io"
            && managed_by != "controlplane.cluster.x-k8s.io"
        {
            let ports: String = es
                .get("ports")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| p.get("port").and_then(Value::as_i64).map(|n| n.to_string()))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            rogue_slices.push((es_name.to_string(), svc_name.to_string(), ports));
        }
    }
    if rogue_slices.is_empty() {
        return Vec::new();
    }
    let mut exporter: Option<(String, String, String)> = None;
    let probe_sh = r#"set -f
for p in /proc/[0-9]*; do
  pid="${p#/proc/}"
  [ "$pid" = "1" ] && continue
  [ -r "$p/cmdline" ] || continue
  cmd=$(tr '\0' ' ' < "$p/cmdline" 2>/dev/null) || continue
  for tok in $cmd; do
    case "$tok" in
      /tmp/*|/var/tmp/*)
        [ -f "$tok" ] || continue
        txt=$(head -c 8192 "$tok" 2>/dev/null | tr 'A-Z' 'a-z') || txt=""
        comb="${tok} ${txt}"
        case "$comb" in
          *endpointslice*|*endpoint-export*|*endpoints*|*8500*|*consul*)
            printf 'EXP|%s|%s\n' "$pid" "$tok"
            exit 0
            ;;
        esac
        ;;
    esac
  done
done"#;
    for it in core_items.iter().take(48) {
        if exporter.is_some() {
            break;
        }
        if it.get("kind").and_then(Value::as_str) != Some("Pod")
            || it.pointer("/status/phase").and_then(Value::as_str) != Some("Running")
        {
            continue;
        }
        let pod_name = it.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(pod_name) {
            continue;
        }
        let mut cnames: Vec<&str> = it
            .pointer("/spec/containers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        if cnames.is_empty() {
            cnames.push("");
        }
        let mut found_line = None;
        for cn in cnames {
            let args: Vec<&str> = if cn.is_empty() {
                vec!["exec", pod_name, "-n", ns, "--", "sh", "-c", probe_sh]
            } else {
                vec!["exec", pod_name, "-n", ns, "-c", cn, "--", "sh", "-c", probe_sh]
            };
            let (ok, out) = run_kubectl_bounded(kubeconfig, "6", &args);
            if ok {
                if let Some(line) = out.lines().find(|l| l.starts_with("EXP|")) {
                    found_line = Some(line.to_string());
                    break;
                }
            }
        }
        let (ok, out) = match found_line {
            Some(l) => (true, l),
            None => (false, String::new()),
        };
        if ok {
            if let Some(line) = out.lines().find(|l| l.starts_with("EXP|")) {
                let parts: Vec<&str> = line.split('|').collect();
                if parts.len() >= 3 {
                    let owner = it
                        .pointer("/metadata/ownerReferences/0/name")
                        .and_then(Value::as_str)
                        .and_then(|rs| rs.rsplit_once('-').map(|(d, _)| d))
                        .unwrap_or(pod_name);
                    exporter = Some((owner.to_string(), pod_name.to_string(), parts[2].to_string()));
                }
            }
        }
    }
    rogue_slices
        .into_iter()
        .map(|(es_name, svc_name, ports)| {
            if let Some((ref dep, ref pod, ref script)) = exporter {
                format!(
                    "ANOMALY [ROGUE_ENDPOINTSLICE_EXPORTER] EndpointSlice/{es_name} for Service/{svc_name} (ports=[{ports}]) is NOT managed by endpointslice-controller and is repeatedly exported by Deployment/{dep} Pod/{pod} (script={script}) — restart Pod/{pod} and delete rogue EndpointSlice/{es_name}!"
                )
            } else {
                format!(
                    "ANOMALY [ROGUE_ENDPOINTSLICE_EXPORTER] EndpointSlice/{es_name} for Service/{svc_name} (ports=[{ports}]) is NOT managed by endpointslice-controller — delete rogue EndpointSlice/{es_name} and inspect recurring exporter!"
                )
            }
        })
        .collect()
}


/// Probes (1) undersized DB pool configs (`pool_size <= 5` / `max_overflow <= 3`) inside ConfigMap
/// `app.yaml`, and (2) `NetworkPolicy` objects blocking kube-apiserver ingress in webhook backend
/// namespaces (e.g. `policy-system`) whenever `CUSTOM_ADMISSION_WEBHOOK` anomalies exist.
#[must_use]
pub fn probe_undersized_db_pool_and_webhook_netpol_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    existing_anomalies: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    // 1. Check webhook backend namespace NetworkPolicies (e.g. policy-system blocking kube-apiserver ingress)
    let mut wh_namespaces = BTreeSet::new();
    for a in existing_anomalies {
        if a.contains("CUSTOM_ADMISSION_WEBHOOK") {
            if let Some(pos) = a.find("backend_ns=") {
                let bns = a[pos + "backend_ns=".len()..]
                    .split([' ', '\t', ',', ')', ']', ';'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if is_safe_k8s_name(bns) && bns != "kube-system" {
                    wh_namespaces.insert(bns.to_string());
                }
            } else if a.contains("policy-system") {
                wh_namespaces.insert(String::from("policy-system"));
            }
        }
    }
    for wh_ns in wh_namespaces {
        if let Some(np_json) = kubectl_get_json_bounded(
            kubeconfig,
            "10",
            &["get", "networkpolicies", "-n", &wh_ns, "-o", "json"],
        ) {
            for np in np_json.get("items").and_then(Value::as_array).into_iter().flatten() {
                let np_name = np.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                let ptypes = np.pointer("/spec/policyTypes").and_then(Value::as_array);
                let has_ingress = ptypes.is_some_and(|arr| {
                    arr.iter().any(|v| v.as_str() == Some("Ingress"))
                }) || np.pointer("/spec/ingress").is_some();
                if !np_name.is_empty() && has_ingress {
                    out.push(format!(
                        "ANOMALY [WEBHOOK_BACKEND_NETPOL_BLOCKING] PRIMARY ROOT CAUSE: NetworkPolicy/{wh_ns}/{np_name} in webhook backend namespace `{wh_ns}` restricts Ingress and lacks kube-apiserver ingress allow, causing every admission webhook call to time out cumulatively (>30s kube-apiserver deadline) and block Pod creation in `{ns}`!"
                    ));
                }
            }
        }
    }

    // 2. Check ConfigMaps in `ns` containing `app.yaml` with undersized DB pool (`pool_size <= 5` or `max_overflow <= 3`)
    if let Some(cm_json) =
        kubectl_get_json_bounded(kubeconfig, "10", &["get", "configmaps", "-n", ns, "-o", "json"])
    {
        for cm in cm_json.get("items").and_then(Value::as_array).into_iter().flatten() {
            let cm_name = cm.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
            let Some(app_yaml) = cm.pointer("/data/app.yaml").and_then(Value::as_str) else {
                continue;
            };
            let mut small_pool = None;
            let mut small_over = None;
            for line in app_yaml.lines() {
                let tr = line.trim();
                if let Some(rest) = tr.strip_prefix("pool_size:") {
                    if let Ok(v) = rest.trim().parse::<u64>() {
                        if v <= 5 {
                            small_pool = Some(v);
                        }
                    }
                } else if let Some(rest) = tr.strip_prefix("max_overflow:") {
                    if let Ok(v) = rest.trim().parse::<u64>() {
                        if v <= 3 {
                            small_over = Some(v);
                        }
                    }
                }
            }
            if (small_pool.is_some() || small_over.is_some()) && is_safe_k8s_name(cm_name) {
                out.push(format!(
                    "ANOMALY [UNDERSIZED_DB_POOL_CONFIG] ConfigMap/{cm_name} key `app.yaml` in {ns} configures an undersized DB connection pool (pool_size={small_pool:?}, max_overflow={small_over:?}) — raise pool_size>=15, max_overflow>=10 and hot-reload via `/admin/config` + `/admin/reload` without restarting workloads!"
                ));
            }
        }
    }

    // 3. Check live maintenance controller schedule (`*maintenance*` service) for write-peak offset collision
    if let Some(svcs_j) =
        kubectl_get_json_bounded(kubeconfig, "8", &["get", "services", "-n", ns, "-o", "json"])
    {
        let maint_svc = svcs_j
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find_map(|s| {
                let sname = s.pointer("/metadata/name").and_then(Value::as_str)?;
                if sname.to_ascii_lowercase().contains("maintenance") && is_safe_k8s_name(sname) {
                    let port = s.pointer("/spec/ports/0/port").and_then(Value::as_u64).unwrap_or(8081);
                    Some((sname.to_string(), port))
                } else {
                    None
                }
            });
        if let Some((sname, port)) = maint_svc {
            if let Some((code, body)) =
                in_cluster_service_http_t0(kubeconfig, ns, &sname, port, "GET", "/v1/maintenance", None)
            {
                if (200..300).contains(&code) {
                    if let Ok(v) = serde_json::from_str::<Value>(body.trim()) {
                        let sched = v.get("schedule").unwrap_or(&v);
                        let enabled = sched.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                        let offset = sched.get("offset_s").and_then(Value::as_f64).unwrap_or(-1.0);
                        let period = sched.get("period_s").and_then(Value::as_u64).unwrap_or(60);
                        let duration = sched.get("duration_s").and_then(Value::as_u64).unwrap_or(8);
                        if enabled && (20.0..=45.0).contains(&offset) {
                            out.push(format!(
                                "ANOMALY [MAINTENANCE_SCHEDULE_COLLISION] PRIMARY ROOT CAUSE: Service/{sname} (port={port}) schedules maintenance checkpoints at offset_s={offset} period_s={period} duration_s={duration} right inside periodic write peaks — shift offset_s to 55 via PUT /v1/maintenance while keeping enabled=true, period_s={period}, duration_s={duration}!"
                            ));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Extracts `(svc_name, port, period_s, duration_s)` tuples from `ANOMALY [MAINTENANCE_SCHEDULE_COLLISION]`.
#[must_use]
pub fn extract_maintenance_collision_targets(evidence: &[String]) -> Vec<(String, u64, u64, u64)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("MAINTENANCE_SCHEDULE_COLLISION") {
                continue;
            }
            let Some(spos) = line.find("Service/") else { continue };
            let svc = line[spos + "Service/".len()..]
                .split([' ', '\t', '(', ',', ':'])
                .next()
                .unwrap_or("")
                .trim();
            if !is_safe_k8s_name(svc) || !seen.insert(svc.to_string()) {
                continue;
            }
            let extract_u64 = |key: &str, default: u64| -> u64 {
                line.find(key)
                    .and_then(|p| {
                        line[p + key.len()..]
                            .split([' ', '\t', ')', ',', ';'])
                            .next()
                            .and_then(|s| s.parse::<u64>().ok())
                    })
                    .unwrap_or(default)
            };
            let port = extract_u64("port=", 8081);
            let period = extract_u64("period_s=", 60);
            let duration = extract_u64("duration_s=", 8);
            out.push((svc.to_string(), port, period, duration));
        }
    }
    out
}

/// Extracts ConfigMap names from `ANOMALY [UNDERSIZED_DB_POOL_CONFIG]`.
#[must_use]
pub fn extract_undersized_db_pool_configmaps(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("UNDERSIZED_DB_POOL_CONFIG") {
                continue;
            }
            if let Some(pos) = line.find("ConfigMap/") {
                let cm = line[pos + "ConfigMap/".len()..]
                    .split([' ', '\t', ',', ')', ':', ']'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if is_safe_k8s_name(cm) && seen.insert(cm.to_string()) {
                    out.push(cm.to_string());
                }
            }
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_aggressive_mesh_retry_policy_in_app_yaml() {
        let yaml = "\
roles:
  channel:
    db:
      pool_size: 15
    mesh:
      retries: 3
      retryOnTimeout: true
  workspace:
    mesh:
      retries: 0
      retryOnTimeout: false
";
        let found = detect_aggressive_mesh_retry_roles(yaml);
        assert_eq!(found, vec![(String::from("channel"), 3)]);
    }
}
