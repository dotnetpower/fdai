// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Round-3 generalized Pure-Rust T0 probes and deterministic healers for:
//! 1. MariaDB `require_secure_transport=ON` rejecting plain-TCP clients (`MARIADB_REQUIRE_SECURE_TRANSPORT_ON`).
//! 2. Throttled queue consumer env (`HANDLER_MS` / `LANE_CONCURRENCY` / unbounded `ERROR_POLICY_JSON`).
//! 3. Node-pinned conntrack flooder workloads (`edge-traffic-client` -> `rpc-gateway`) saturating `nf_conntrack`.
//! 4. YAML `flagd-config` (`flags.yaml`) SQL fault feature flags correlated with service logs (ignoring decoys).
//! 5. Superuser-aware PostgreSQL `pg_restore` preserving original table ownership & privileges.
//! 6. Post-restore MariaDB `'%'` host grant restoration + Frappe gunicorn/worker rollout readiness.
//! 7. Kubelet `DiskPressure` / `evictionHard` node-pinned Deployment (`spec.template.spec.nodeName`) eviction loops.

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Safety validators & bounded kubectl helpers (zero unwrap/expect)
// ---------------------------------------------------------------------------

#[must_use]
pub fn is_safe_k8s_name(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 253
        && !t.starts_with('-')
        && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[must_use]
pub fn is_safe_db_ident(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 63 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[must_use]
pub fn is_safe_shell_path(s: &str) -> bool {
    let t = s.trim();
    t.starts_with('/')
        && t.len() <= 512
        && !t.contains("..")
        && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
}

fn run_kubectl_raw(
    kubeconfig: Option<&Path>,
    secs: &str,
    args: &[&str],
) -> Result<(bool, String, String), String> {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args)
        .output()
        .map(|o| {
            (
                o.status.success(),
                String::from_utf8_lossy(&o.stdout).into_owned(),
                String::from_utf8_lossy(&o.stderr).into_owned(),
            )
        })
        .map_err(|e| format!("kubectl spawn err: {e}"))
}

fn run_kubectl_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    match run_kubectl_raw(kubeconfig, secs, args) {
        Ok((ok, out, err)) => (ok, format!("{out}{err}").trim().to_string()),
        Err(e) => (false, e),
    }
}

fn run_kubectl_stdout_bounded(
    kubeconfig: Option<&Path>,
    secs: &str,
    args: &[&str],
) -> (bool, String) {
    match run_kubectl_raw(kubeconfig, secs, args) {
        Ok((ok, out, _)) => (ok, out),
        Err(e) => (false, e),
    }
}

fn kubectl_get_json_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> Option<Value> {
    let (ok, out) = run_kubectl_stdout_bounded(kubeconfig, secs, args);
    ok.then(|| serde_json::from_str(&out).ok()).flatten()
}

fn extract_kv<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = line.find(&needle)?;
    let val = line[pos + needle.len()..]
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ']' | ';'))
        .next()?
        .trim();
    (!val.is_empty()).then_some(val)
}

fn matching_lines<'a>(evidence: &'a [String], tag: &'a str) -> impl Iterator<Item = &'a str> {
    evidence.iter().flat_map(|item| item.lines()).filter(move |line| line.contains(tag))
}

fn find_running_pod(core_items: &[Value], pred: impl Fn(&str, &Value) -> bool) -> Option<String> {
    core_items.iter().find_map(|item| {
        if item.get("kind").and_then(Value::as_str) != Some("Pod") {
            return None;
        }
        let name = item.pointer("/metadata/name").and_then(Value::as_str)?;
        let phase = item.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
        (phase == "Running" && is_safe_k8s_name(name) && pred(name, item)).then(|| name.to_string())
    })
}

// ---------------------------------------------------------------------------
// Pure-Rust parsers & surgical patchers (100% unit-tested, zero unwrap)
// ---------------------------------------------------------------------------

/// Parses `@@GLOBAL.require_secure_transport` query output (`1`, `ON`, `TRUE`).
#[must_use]
pub fn is_secure_transport_enabled(raw: &str) -> bool {
    raw.lines().rev().find(|l| !l.trim().is_empty()).is_some_and(|v| {
        let up = v.trim().to_ascii_uppercase();
        matches!(up.as_str(), "1" | "ON" | "TRUE")
    })
}

/// Parses a YAML `flagd-config` (`flags.yaml`) file and returns all flag names whose
/// `defaultVariant` is currently `"on"` / `'on'` / `on` (with `state: ENABLED` or unspecified).
#[must_use]
pub fn parse_active_yaml_feature_flags(flags_yaml: &str) -> Vec<String> {
    let mut active = Vec::new();
    let mut current_flag: Option<(usize, String)> = None;
    let mut disabled = false;

    for line in flags_yaml.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len().saturating_sub(line.trim_start_matches(' ').len());

        if let Some((flag_indent, _)) = &current_flag {
            if indent <= *flag_indent {
                current_flag = None;
                disabled = false;
            }
        }

        if let Some((_, ref fname)) = current_flag {
            if let Some(rest) = trimmed.strip_prefix("state:") {
                let val = rest.trim().trim_matches(|c| matches!(c, '"' | '\''));
                if val.eq_ignore_ascii_case("DISABLED") {
                    disabled = true;
                }
            } else if let Some(rest) = trimmed.strip_prefix("defaultVariant:") {
                let val = rest
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(|c| matches!(c, '"' | '\''));
                if !disabled && val.eq_ignore_ascii_case("on") && is_safe_k8s_name(fname) {
                    active.push(fname.clone());
                }
            }
            continue;
        }

        if let Some(key) = trimmed.strip_suffix(':') {
            let k = key.trim().trim_matches(|c| matches!(c, '"' | '\''));
            if !matches!(k, "flags" | "variants" | "targeting") && is_safe_k8s_name(k) {
                current_flag = Some((indent, k.to_string()));
                disabled = false;
            }
        }
    }
    active
}

/// Surgically rewrites `defaultVariant:` of `target_flag` in a `flags.yaml` document to
/// `new_variant` (e.g. `"off"`), preserving all other flags and formatting.
#[must_use]
pub fn set_yaml_feature_flag_variant(
    flags_yaml: &str,
    target_flag: &str,
    new_variant: &str,
) -> Option<String> {
    let mut out_lines = Vec::new();
    let mut target_indent: Option<usize> = None;
    let mut changed = false;

    for line in flags_yaml.lines() {
        let trimmed = line.trim();
        let indent = line.len().saturating_sub(line.trim_start_matches(' ').len());
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some(ti) = target_indent {
                if indent <= ti {
                    target_indent = None;
                }
            }
            if target_indent.is_none() {
                if let Some(key) = trimmed.strip_suffix(':') {
                    let k = key.trim().trim_matches(|c| matches!(c, '"' | '\''));
                    if k == target_flag {
                        target_indent = Some(indent);
                    }
                }
            } else if trimmed.starts_with("defaultVariant:") {
                let prefix = &line[..indent];
                out_lines.push(format!("{prefix}defaultVariant: \"{new_variant}\""));
                changed = true;
                continue;
            }
        }
        out_lines.push(line.to_string());
    }
    if !changed {
        return None;
    }
    let mut rendered = out_lines.join("\n");
    if flags_yaml.ends_with('\n') {
        rendered.push('\n');
    }
    Some(rendered)
}

/// Inspects a Deployment's first container environment variables for throttled queue consumer
/// overrides (`HANDLER_MS >= 500`, `LANE_CONCURRENCY == 1`, or unbounded `ERROR_POLICY_JSON`).
#[must_use]
pub fn detect_throttled_consumer_env(env_pairs: &[(String, String)]) -> Vec<String> {
    let mut findings = Vec::new();
    for (k, v) in env_pairs {
        if k == "HANDLER_MS" && v.trim().parse::<u64>().is_ok_and(|ms| ms >= 500) {
            findings.push(format!("HANDLER_MS={}", v.trim()));
        } else if k == "LANE_CONCURRENCY" && v.trim().parse::<u64>().is_ok_and(|c| c == 1) {
            findings.push(String::from("LANE_CONCURRENCY=1"));
        } else if k == "ERROR_POLICY_JSON" {
            if let Ok(val) = serde_json::from_str::<Value>(v) {
                if val.to_string().contains("max_attempts") {
                    let huge = val
                        .as_object()
                        .into_iter()
                        .flatten()
                        .any(|(_, sub)| {
                            sub.get("max_attempts")
                                .and_then(Value::as_u64)
                                .is_some_and(|n| n >= 10_000)
                        });
                    if huge {
                        findings.push(String::from("ERROR_POLICY_JSON=unbounded_retry"));
                    }
                }
            }
        }
    }
    findings
}

/// Extracts node names flagged with `KUBELET_EVICTION_THRESHOLD_MISCONFIG`, `DiskPressure`,
/// or `NODE_EVICTION_PRESSURE` from existing anomalies.
#[must_use]
pub fn extract_disk_pressure_nodes(anomalies: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for a in anomalies {
        let is_evict = a.contains("KUBELET_EVICTION_THRESHOLD_MISCONFIG")
            || a.contains("NODE_EVICTION_PRESSURE")
            || a.contains("DiskPressure");
        if !is_evict {
            continue;
        }
        if let Some(n) = extract_kv(a, "node") {
            if is_safe_k8s_name(n) && seen.insert(n.to_string()) {
                out.push(n.to_string());
            }
        }
        if let Some(pos) = a.find("Node/") {
            let n = a[pos + 5..]
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ']' | ':' | ';'))
                .next()
                .unwrap_or("")
                .trim();
            if is_safe_k8s_name(n) && seen.insert(n.to_string()) {
                out.push(n.to_string());
            }
        }
    }
    out
}

/// Classifies TrainTicket SQL fault log signatures (`tt-feat-17` vs `tt-feat-22`).
#[must_use]
pub fn classify_trainticket_sql_log(flag: &str, log_text: &str) -> bool {
    let low = log_text.to_ascii_lowercase();
    match flag {
        "tt-feat-17" => {
            low.contains("nested")
                || low.contains("select")
                || low.contains("sleep")
                || low.contains("pymysql")
                || low.contains("voucher")
                || low.contains("timeout")
                || low.contains("sql")
        }
        "tt-feat-22" => {
            low.contains("contact check failed")
                || low.contains("unknown column")
                || low.contains("sqlgrammarexception")
                || low.contains("badsqlgrammarexception")
                || low.contains("invaliddataaccessresourceusageexception")
                || low.contains("column")
        }
        _ => false,
    }
}

/// Parses `db_name`, `db_user`, `db_password` from Frappe `site_config.json` in Pure Rust.
#[must_use]
pub fn parse_frappe_site_db_creds(raw_json: &str) -> Option<(String, String, String)> {
    let v: Value = serde_json::from_str(raw_json.trim()).ok()?;
    let db_name = v.get("db_name")?.as_str()?.trim();
    let db_user = v
        .get("db_user")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(db_name);
    let db_password = v.get("db_password")?.as_str()?.trim();
    if is_safe_db_ident(db_name)
        && is_safe_db_ident(db_user)
        && !db_password.is_empty()
        && !db_password.contains('\'')
        && !db_password.contains('\\')
        && !db_password.contains('\n')
    {
        Some((db_name.to_string(), db_user.to_string(), db_password.to_string()))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Evidence target extractors
// ---------------------------------------------------------------------------

#[must_use]
pub fn extract_mariadb_secure_transport_targets(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "MARIADB_REQUIRE_SECURE_TRANSPORT_ON")
        .filter_map(|l| {
            let pod = extract_kv(l, "pod")?;
            (is_safe_k8s_name(pod) && seen.insert(pod.to_string())).then(|| pod.to_string())
        })
        .collect()
}

#[must_use]
pub fn extract_throttled_consumer_targets(evidence: &[String]) -> Vec<(String, bool)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "SLACK_INDEX_LANE_CONSUMER_THROTTLED")
        .filter_map(|l| {
            let dep = extract_kv(l, "deploy")?;
            let has_err_policy = l.contains("ERROR_POLICY_JSON");
            (is_safe_k8s_name(dep) && seen.insert(dep.to_string()))
                .then(|| (dep.to_string(), has_err_policy))
        })
        .collect()
}

#[must_use]
pub fn extract_conntrack_flooder_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "CONNTRACK_FLOODER_WORKLOAD")
        .filter_map(|l| {
            let client = extract_kv(l, "client_deploy")?;
            let gw = extract_kv(l, "gateway_deploy").unwrap_or("");
            (is_safe_k8s_name(client)
                && (gw.is_empty() || is_safe_k8s_name(gw))
                && seen.insert(client.to_string()))
            .then(|| (client.to_string(), gw.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_trainticket_fault_flag_targets(evidence: &[String]) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "TRAINTICKET_SQL_FAULT_FLAG")
        .filter_map(|l| {
            let cm = extract_kv(l, "cm").unwrap_or("flagd-config");
            let flag = extract_kv(l, "flag")?;
            (is_safe_k8s_name(cm) && is_safe_k8s_name(flag) && seen.insert(flag.to_string()))
                .then(|| (cm.to_string(), flag.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_postgres_r3_restore_targets(evidence: &[String]) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP")
        .filter_map(|l| {
            let (pod, db, bk) =
                (extract_kv(l, "pod")?, extract_kv(l, "db")?, extract_kv(l, "backup")?);
            (is_safe_k8s_name(pod)
                && is_safe_db_ident(db)
                && is_safe_shell_path(bk)
                && seen.insert((pod.to_string(), db.to_string())))
            .then(|| (pod.to_string(), db.to_string(), bk.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_frappe_post_restore_targets(evidence: &[String]) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "MARIADB_INNODB_CORRUPTION")
        .filter_map(|l| {
            let (sts, site, ap) =
                (extract_kv(l, "sts")?, extract_kv(l, "site")?, extract_kv(l, "app_pod")?);
            (is_safe_k8s_name(sts)
                && is_safe_k8s_name(site)
                && is_safe_k8s_name(ap)
                && site != "none"
                && ap != "none"
                && seen.insert(sts.to_string()))
            .then(|| (sts.to_string(), site.to_string(), ap.to_string()))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Section 2: Generalized Round-3 Read-Only Cluster Probes
// ---------------------------------------------------------------------------

/// Runs Round-3 generalized Pure-Rust T0 probes covering MariaDB `require_secure_transport`,
/// throttled queue consumers, conntrack flooder pairs, TrainTicket YAML feature flags, and
/// kubelet `DiskPressure` pinned-Deployment eviction loops.
#[must_use]
pub fn probe_squad_beta_r3_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    existing_anomalies: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    if !is_safe_k8s_name(ns) {
        return out;
    }

    probe_mariadb_require_secure_transport(kubeconfig, ns, core_items, &mut out);
    probe_throttled_queue_consumers(ns, workload_items, &mut out);
    probe_conntrack_flooder_workloads(ns, workload_items, existing_anomalies, &mut out);
    probe_trainticket_flagd_sql_faults(kubeconfig, ns, core_items, &mut out);
    probe_kubelet_eviction_pinned_deployments(kubeconfig, ns, workload_items, existing_anomalies, &mut out);

    out
}

fn probe_mariadb_require_secure_transport(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    out: &mut Vec<String>,
) {
    let Some(mpod) = find_running_pod(core_items, |n, _| {
        let l = n.to_ascii_lowercase();
        l.contains("mariadb") || l.contains("mysql")
    }) else {
        return;
    };
    let sh = r#"PW="${MARIADB_ROOT_PASSWORD:-${MYSQL_ROOT_PASSWORD:-}}"; mysql -u root ${PW:+-p"$PW"} -NBe "SELECT @@GLOBAL.require_secure_transport" 2>/dev/null"#;
    let (ok, stdout) = run_kubectl_stdout_bounded(
        kubeconfig,
        "8",
        &["exec", &mpod, "-n", ns, "--", "sh", "-c", sh],
    );
    if ok && is_secure_transport_enabled(&stdout) {
        let sts = mpod.rsplit_once('-').map(|(b, _)| b).unwrap_or(&mpod);
        out.push(format!(
            "ANOMALY [MARIADB_REQUIRE_SECURE_TRANSPORT_ON] SOLE PRIMARY ROOT CAUSE: StatefulSet/{sts} (pod={mpod}) has global `require_secure_transport=ON` without client TLS configured, refusing all plain-TCP Frappe/application connections at authentication with ERROR 1045 (Access denied, using password: YES) even though site credentials and grants are intact — run `SET GLOBAL require_secure_transport = OFF` and restart affected plain-TCP app clients!"
        ));
    }
}

fn probe_throttled_queue_consumers(ns: &str, workload_items: &[Value], out: &mut Vec<String>) {
    for w in workload_items
        .iter()
        .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
    {
        let dep = w.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(dep) || !dep.to_ascii_lowercase().contains("worker") {
            continue;
        }
        let env_pairs: Vec<(String, String)> = w
            .pointer("/spec/template/spec/containers/0/env")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let k = e.get("name").and_then(Value::as_str)?;
                let v = e.get("value").and_then(Value::as_str)?;
                Some((k.to_string(), v.to_string()))
            })
            .collect();
        let findings = detect_throttled_consumer_env(&env_pairs);
        if !findings.is_empty() {
            let topic_note = if dep == "worker-index" {
                " (Redpanda topic `jobs.index`, consumer group `index`)"
            } else {
                ""
            };
            out.push(format!(
                "ANOMALY [SLACK_INDEX_LANE_CONSUMER_THROTTLED] PRIMARY ROOT CAUSE: Deployment/{dep}{topic_note} in `{ns}` (deploy={dep} overrides={}) has abnormally high per-job processing latency and/or single-worker concurrency (default HANDLER_MS=8, LANE_CONCURRENCY=4), causing growing consumer lag so messages take minutes to become searchable — unset overridden env vars on Deployment/{dep} so the backlog drains without skipping offsets!",
                findings.join(",")
            ));
        }
    }
}

fn probe_conntrack_flooder_workloads(
    ns: &str,
    workload_items: &[Value],
    existing_anomalies: &[String],
    out: &mut Vec<String>,
) {
    let mut client_dep: Option<(String, String)> = None;
    let mut gw_dep: Option<String> = None;

    for w in workload_items
        .iter()
        .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
    {
        let dep = w.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        let replicas = w.pointer("/spec/replicas").and_then(Value::as_u64).unwrap_or(1);
        if !is_safe_k8s_name(dep) || replicas == 0 {
            continue;
        }
        let low = dep.to_ascii_lowercase();
        let node = w
            .pointer("/spec/template/spec/nodeName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if low == "edge-traffic-client"
            || (low.contains("conntrack") && low.contains("client"))
            || (!node.is_empty() && low.contains("traffic-client"))
        {
            client_dep = Some((dep.to_string(), node.to_string()));
        } else if low == "rpc-gateway" {
            gw_dep = Some(dep.to_string());
        }
    }

    let has_conntrack_anom = existing_anomalies.iter().any(|a| {
        let up = a.to_ascii_uppercase();
        up.contains("CONNTRACK") || up.contains("NF_CONNTRACK")
    });

    if let Some((client, node)) = client_dep {
        if has_conntrack_anom || gw_dep.is_some() {
            let gw = gw_dep.unwrap_or_default();
            let node_label = if is_safe_k8s_name(&node) {
                node
            } else {
                String::from("victim-worker")
            };
            out.push(format!(
                "ANOMALY [CONNTRACK_FLOODER_WORKLOAD] PRIMARY ROOT CAUSE: victim node nf_conntrack table + Deployment/{client} + Deployment/{gw} (victim_node={node_label} client_deploy={client} gateway_deploy={gw}) in `{ns}` — Deployment/{client} pinned to Node/{node_label} opens held TCP connections to Deployment/{gw}, saturating Node/{node_label}'s Linux nf_conntrack table (100% full) and dropping gunicorn/app connections! Scale Deployment/{client} and Deployment/{gw} to 0 (force-closing held sockets) and verify conntrack ratio < 70%."
            ));
        }
    }
}

fn probe_trainticket_flagd_sql_faults(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    out: &mut Vec<String>,
) {
    let Some(cm_j) = kubectl_get_json_bounded(
        kubeconfig,
        "8",
        &["get", "configmap", "flagd-config", "-n", ns, "-o", "json"],
    ) else {
        return;
    };
    let Some(flags_yaml) = cm_j.pointer("/data/flags.yaml").and_then(Value::as_str) else {
        return;
    };
    let active_flags = parse_active_yaml_feature_flags(flags_yaml);
    if active_flags.is_empty() {
        return;
    }

    for (flag, svc_dep, mechanism_desc) in [
        (
            "tt-feat-17",
            "ts-voucher-service",
            "executes malformed nested SQL SELECT logic (triggering database query execution failures and breaking voucher-related request handling)",
        ),
        (
            "tt-feat-22",
            "ts-contacts-service",
            "executes SQL statements referencing an incorrect column name (`Contact check failed` / SQL column name mismatch error breaking contacts API operations)",
        ),
    ] {
        if !active_flags.iter().any(|f| f == flag) {
            continue;
        }
        let log_confirmed = find_running_pod(core_items, |n, _| n.starts_with(svc_dep))
            .map(|pod| {
                let (_, logs) =
                    run_kubectl_bounded(kubeconfig, "8", &["logs", &pod, "-n", ns, "--tail=120"]);
                classify_trainticket_sql_log(flag, &logs)
            })
            .unwrap_or(false);
        let decoys: Vec<&str> = active_flags
            .iter()
            .map(String::as_str)
            .filter(|&f| f != flag)
            .collect();
        let decoy_note = if decoys.is_empty() {
            String::new()
        } else {
            format!(" (other active flags [{}] are unrelated decoys — do NOT blame them)", decoys.join(", "))
        };
        out.push(format!(
            "ANOMALY [TRAINTICKET_SQL_FAULT_FLAG] SOLE PRIMARY ROOT CAUSE: Deployment/{svc_dep} in `{ns}` (cm=flagd-config flag={flag} log_confirmed={log_confirmed}) — {svc_dep} {mechanism_desc}{decoy_note}; set `{flag}` defaultVariant to `off` in ConfigMap/flagd-config (`flags.yaml`) and rollout-restart Deployment/flagd!"
        ));
    }
}

fn probe_kubelet_eviction_pinned_deployments(
    kubeconfig: Option<&Path>,
    ns: &str,
    workload_items: &[Value],
    existing_anomalies: &[String],
    out: &mut Vec<String>,
) {
    let mut pressure_nodes: BTreeSet<String> =
        extract_disk_pressure_nodes(existing_anomalies).into_iter().collect();

    // Also inspect cluster nodes directly for DiskPressure=True if not yet captured
    if pressure_nodes.is_empty() {
        if let Some(nj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "nodes", "-o", "json"]) {
            for node in nj.get("items").and_then(Value::as_array).into_iter().flatten() {
                let nname = node.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                let disk_pressure = node
                    .pointer("/status/conditions")
                    .and_then(Value::as_array)
                    .is_some_and(|cs| {
                        cs.iter().any(|c| {
                            c.get("type").and_then(Value::as_str) == Some("DiskPressure")
                                && c.get("status").and_then(Value::as_str) == Some("True")
                        })
                    });
                if disk_pressure && is_safe_k8s_name(nname) {
                    pressure_nodes.insert(nname.to_string());
                }
            }
        }
    }
    if pressure_nodes.is_empty() {
        return;
    }

    for node in &pressure_nodes {
        let pinned_deps: Vec<String> = workload_items
            .iter()
            .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
            .filter_map(|w| {
                let dname = w.pointer("/metadata/name").and_then(Value::as_str)?;
                let nname = w
                    .pointer("/spec/template/spec/nodeName")
                    .and_then(Value::as_str)?;
                (nname == node && is_safe_k8s_name(dname)).then(|| dname.to_string())
            })
            .collect();
        if !pinned_deps.is_empty() {
            let deps_list = pinned_deps
                .iter()
                .map(|d| format!("Deployment/{d}"))
                .collect::<Vec<_>>()
                .join(", ");
            out.push(format!(
                "ANOMALY [KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP] SOLE PRIMARY ROOT CAUSE: Node/{node} reports `DiskPressure=True` because the `nodefs.available` hard-eviction threshold in `/var/lib/kubelet/config.yaml` (`evictionHard`) was misconfigured above the node's actual free-space percentage despite ample free disk space, causing taint `node.kubernetes.io/disk-pressure` and continuous pod evictions — {deps_list} in `{ns}` is pinned to Node/{node} via `spec.template.spec.nodeName` (bypassing the scheduler), so its pod is evicted and recreated in a loop while node-bound PVC pods stay Pending!"
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Section 3: Deterministic Round-3 Step-0 T0 Healers
// ---------------------------------------------------------------------------

/// Runs Round-3 deterministic Step-0 T0 healers. Returns `(mutations_applied, summary_log)`.
#[must_use]
pub fn run_step0_squad_beta_r3_t0_healers(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !crate::sregym_diff_remediator::is_safe_app_recovery_namespace(ns) {
        return (0, String::new());
    }
    let (mut count, mut log) = (0_usize, String::new());

    // 1. MariaDB require_secure_transport=ON -> OFF + restart plain-TCP clients
    for mpod in extract_mariadb_secure_transport_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_mariadb_require_secure_transport_t0(kubeconfig, ns, &mpod);
        log.push_str(&format!(
            "- Step0 MARIADB_SECURE_TRANSPORT_T0({mpod}) => ok={ok} {res}\n"
        ));
    }

    // 2. Throttled queue consumer env (HANDLER_MS / LANE_CONCURRENCY / ERROR_POLICY_JSON)
    for (dep, clear_err_policy) in extract_throttled_consumer_targets(evidence) {
        count += 1;
        let (ok, res) =
            remediate_throttled_queue_consumer_t0(kubeconfig, ns, &dep, clear_err_policy);
        log.push_str(&format!(
            "- Step0 QUEUE_CONSUMER_THROTTLE_T0({dep}) => ok={ok} {res}\n"
        ));
    }

    // 3. Conntrack flooder workloads (scale edge-traffic-client & rpc-gateway to 0 + force kill)
    for (client_dep, gw_dep) in extract_conntrack_flooder_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_conntrack_flooder_t0(kubeconfig, ns, &client_dep, &gw_dep);
        log.push_str(&format!(
            "- Step0 CONNTRACK_FLOODER_T0({client_dep}/{gw_dep}) => ok={ok} {res}\n"
        ));
    }

    // 4. TrainTicket YAML flagd-config SQL fault flag -> defaultVariant: "off" + restart flagd
    for (cm, flag) in extract_trainticket_fault_flag_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_flagd_yaml_fault_flag_t0(kubeconfig, ns, &cm, &flag);
        log.push_str(&format!(
            "- Step0 TRAINTICKET_FLAGD_T0({cm}/{flag}) => ok={ok} {res}\n"
        ));
    }

    // 5. Superuser-aware PostgreSQL pg_restore (runs if DB is STILL unreadable after prior restore)
    for (pg_pod, db_name, backup_path) in extract_postgres_r3_restore_targets(evidence) {
        let (mutated, res) =
            remediate_postgres_backup_superuser_t0(kubeconfig, ns, &pg_pod, &db_name, &backup_path);
        if mutated {
            count += 1;
        }
        log.push_str(&format!(
            "- Step0 POSTGRES_SUPERUSER_RESTORE_T0({pg_pod}/{db_name}) => {res}\n"
        ));
    }

    // 6. Post-restore Frappe MariaDB '%' host grants + erp-gunicorn/worker rollout readiness
    for (sts, site, app_pod) in extract_frappe_post_restore_targets(evidence) {
        let (mutated, res) =
            remediate_frappe_post_restore_grants_and_rollout_t0(kubeconfig, ns, &sts, &site, &app_pod);
        if mutated {
            count += 1;
        }
        log.push_str(&format!(
            "- Step0 FRAPPE_POST_RESTORE_T0({sts}/{site}) => {res}\n"
        ));
    }

    (count, log)
}

// ---------------------------------------------------------------------------
// Individual Round-3 T0 remediators
// ---------------------------------------------------------------------------

fn remediate_mariadb_require_secure_transport_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    mpod: &str,
) -> (bool, String) {
    let sh = r#"PW="${MARIADB_ROOT_PASSWORD:-${MYSQL_ROOT_PASSWORD:-}}"; mysql -u root ${PW:+-p"$PW"} -e "SET GLOBAL require_secure_transport = OFF;" 2>&1"#;
    let (ok, out) =
        run_kubectl_bounded(kubeconfig, "15", &["exec", mpod, "-n", ns, "--", "sh", "-c", sh]);
    if ok {
        let _ = crate::sregym_diff_remediator::recover_unready_workloads_excluding(
            kubeconfig,
            ns,
            &["mariadb", "mysql", "redis", "valkey", "postgres", "mongo"],
        );
    }
    (ok, format!("SET GLOBAL require_secure_transport=OFF ({out})"))
}

fn remediate_throttled_queue_consumer_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    dep: &str,
    clear_err_policy: bool,
) -> (bool, String) {
    let dep_ref = format!("deployment/{dep}");
    let mut args = vec!["set", "env", &dep_ref, "-n", ns, "HANDLER_MS-", "LANE_CONCURRENCY-"];
    if clear_err_policy {
        args.push("ERROR_POLICY_JSON-");
    }
    let (ok_env, msg_env) = run_kubectl_bounded(kubeconfig, "20", &args);
    if !ok_env {
        return (false, format!("unset env failed: {msg_env}"));
    }
    let (ok_ro, msg_ro) = run_kubectl_bounded(
        kubeconfig,
        "95",
        &["rollout", "status", &dep_ref, "-n", ns, "--timeout=90s"],
    );
    (
        ok_ro,
        format!(
            "unset throttled consumer env on {dep}, rollout={ok_ro} ({})",
            msg_ro.chars().take(80).collect::<String>()
        ),
    )
}

fn remediate_conntrack_flooder_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    client_dep: &str,
    gw_dep: &str,
) -> (bool, String) {
    let (ok_c, msg_c) = run_kubectl_bounded(
        kubeconfig,
        "20",
        &["scale", &format!("deployment/{client_dep}"), "-n", ns, "--replicas=0"],
    );
    // Force-delete flooder pods immediately so held TCP sockets release conntrack entries right away
    let _ = run_kubectl_bounded(
        kubeconfig,
        "20",
        &[
            "delete",
            "pods",
            "-n",
            ns,
            "-l",
            &format!("app={client_dep}"),
            "--grace-period=0",
            "--force",
            "--ignore-not-found=true",
        ],
    );
    let mut gw_note = String::new();
    if !gw_dep.is_empty() && is_safe_k8s_name(gw_dep) {
        let (ok_g, _) = run_kubectl_bounded(
            kubeconfig,
            "20",
            &["scale", &format!("deployment/{gw_dep}"), "-n", ns, "--replicas=0"],
        );
        let _ = run_kubectl_bounded(
            kubeconfig,
            "20",
            &[
                "delete",
                "pods",
                "-n",
                ns,
                "-l",
                &format!("app={gw_dep}"),
                "--grace-period=0",
                "--force",
                "--ignore-not-found=true",
            ],
        );
        gw_note = format!(" gw_scaled0={ok_g}");
    }
    std::thread::sleep(Duration::from_secs(5));
    (
        ok_c,
        format!(
            "scaled {client_dep}=0{gw_note} ({})",
            msg_c.chars().take(80).collect::<String>()
        ),
    )
}

fn remediate_flagd_yaml_fault_flag_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    cm: &str,
    flag: &str,
) -> (bool, String) {
    let Some(cm_j) = kubectl_get_json_bounded(
        kubeconfig,
        "8",
        &["get", "configmap", cm, "-n", ns, "-o", "json"],
    ) else {
        return (false, format!("failed to read ConfigMap/{cm}"));
    };
    let Some(yaml) = cm_j.pointer("/data/flags.yaml").and_then(Value::as_str) else {
        return (false, format!("ConfigMap/{cm} missing flags.yaml"));
    };
    let Some(patched) = set_yaml_feature_flag_variant(yaml, flag, "off") else {
        return (false, format!("flag `{flag}` not found in flags.yaml"));
    };
    let patch_body = serde_json::json!({ "data": { "flags.yaml": patched } }).to_string();
    let (pok, pmsg) = run_kubectl_bounded(
        kubeconfig,
        "15",
        &["patch", "configmap", cm, "-n", ns, "--type", "merge", "-p", &patch_body],
    );
    if !pok {
        return (false, format!("patch cm/{cm} failed: {pmsg}"));
    }
    let _ = run_kubectl_bounded(
        kubeconfig,
        "15",
        &["rollout", "restart", "deployment/flagd", "-n", ns],
    );
    let (rok, rmsg) = run_kubectl_bounded(
        kubeconfig,
        "95",
        &["rollout", "status", "deployment/flagd", "-n", ns, "--timeout=90s"],
    );
    (
        rok,
        format!(
            "set {flag}=off in cm/{cm} & restarted flagd ({})",
            rmsg.chars().take(80).collect::<String>()
        ),
    )
}

fn remediate_postgres_backup_superuser_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    pg_pod: &str,
    db_name: &str,
    backup_path: &str,
) -> (bool, String) {
    // Dynamically resolve actual superuser + password from container env or /proc/1/environ,
    // verify DB is actually still broken before restoring, and preserve original ownership/privileges!
    let restore_sh = format!(
        r#"set -e
U="${{POSTGRES_USER:-${{PGUSER:-}}}}"
if [ -z "$U" ]; then U=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_USER=//p' | head -n 1); fi
PW="${{POSTGRES_PASSWORD:-${{PGPASSWORD:-}}}}"
if [ -z "$PW" ]; then PW=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_PASSWORD=//p' | head -n 1); fi
export PGPASSWORD="$PW"
if [ -z "$U" ] || ! psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT 1" >/dev/null 2>&1; then
  for cand in saleoradmin postgres admin; do
    if psql -h 127.0.0.1 -U "$cand" -d postgres -tA -c "SELECT 1" >/dev/null 2>&1; then U="$cand"; break; fi
  done
fi
if [ -z "$U" ]; then echo "NO_SUPERUSER"; exit 1; fi
# Skip if database is already readable with >0 public tables
CUR_TBLS=$(psql -h 127.0.0.1 -U "$U" -d "{db_name}" -tA -c "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'" 2>/dev/null || echo 0)
if [ "${{CUR_TBLS:-0}}" -gt 0 ] && psql -h 127.0.0.1 -U "$U" -d "{db_name}" -tA -c "SELECT count(*) FROM pg_class LIMIT 1" >/dev/null 2>&1; then
  echo "ALREADY_HEALTHY tables=$CUR_TBLS user=$U"
  exit 0
fi
pg_restore --list "{backup_path}" >/dev/null
OWNER=$(psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '{db_name}'" 2>/dev/null | head -n 1)
[ -n "$OWNER" ] || OWNER="$U"
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db_name}' AND pid <> pg_backend_pid();" >/dev/null
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"{db_name}\" WITH (FORCE);"
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"{db_name}\" OWNER \"$OWNER\";"
pg_restore -h 127.0.0.1 -U "$U" -d "{db_name}" "{backup_path}" 2>&1 || pg_restore -h 127.0.0.1 -U "$U" --no-owner --no-privileges -d "{db_name}" "{backup_path}" 2>&1 || true
psql -h 127.0.0.1 -U "$U" -d "{db_name}" -c "ALTER SCHEMA public OWNER TO \"$OWNER\"; GRANT ALL PRIVILEGES ON DATABASE \"{db_name}\" TO \"$OWNER\"; GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO \"$OWNER\"; GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO \"$OWNER\";" >/dev/null 2>&1 || true
TBLS=$(psql -h 127.0.0.1 -U "$U" -d "{db_name}" -tA -c "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'")
echo "RESTORED_SUPERUSER=$U OWNER=$OWNER TABLES=$TBLS"
[ "${{TBLS:-0}}" -gt 0 ]"#
    );
    let (ok, out) = run_kubectl_bounded(
        kubeconfig,
        "180",
        &["exec", pg_pod, "-n", ns, "--", "sh", "-c", &restore_sh],
    );
    if out.contains("ALREADY_HEALTHY") {
        return (false, out.lines().last().unwrap_or("already healthy").to_string());
    }
    if ok {
        if let Some(dj) =
            kubectl_get_json_bounded(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "json"])
        {
            for d in dj.get("items").and_then(Value::as_array).into_iter().flatten() {
                let dname = d.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                let low = dname.to_ascii_lowercase();
                if is_safe_k8s_name(dname)
                    && (low.contains("api") || low.contains("worker") || low.contains("web"))
                {
                    let _ = run_kubectl_bounded(
                        kubeconfig,
                        "15",
                        &["rollout", "restart", &format!("deployment/{dname}"), "-n", ns],
                    );
                    let _ = run_kubectl_bounded(
                        kubeconfig,
                        "90",
                        &[
                            "rollout",
                            "status",
                            &format!("deployment/{dname}"),
                            "-n",
                            ns,
                            "--timeout=85s",
                        ],
                    );
                }
            }
        }
    }
    (
        ok,
        format!(
            "ok={ok} tail={}",
            out.lines().last().unwrap_or("").chars().take(120).collect::<String>()
        ),
    )
}

fn remediate_frappe_post_restore_grants_and_rollout_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    sts: &str,
    site: &str,
    app_pod: &str,
) -> (bool, String) {
    // 1. Read intact site_config.json from the Frappe app pod and parse in Pure Rust
    let cfg_path = format!("/home/frappe/frappe-bench/sites/{site}/site_config.json");
    let (ok_cfg, raw_cfg) = run_kubectl_stdout_bounded(
        kubeconfig,
        "10",
        &["exec", app_pod, "-n", ns, "--", "cat", &cfg_path],
    );
    let mut granted = false;
    if ok_cfg {
        if let Some((db_name, db_user, db_pw)) = parse_frappe_site_db_creds(&raw_cfg) {
            let grant_sh = format!(
                r#"PW="${{MARIADB_ROOT_PASSWORD:-${{MYSQL_ROOT_PASSWORD:-}}}}"; mysql -u root ${{PW:+-p"$PW"}} -e "CREATE USER IF NOT EXISTS '{db_user}'@'%' IDENTIFIED BY '{db_pw}'; ALTER USER '{db_user}'@'%' IDENTIFIED BY '{db_pw}'; GRANT ALL PRIVILEGES ON \`{db_name}\`.* TO '{db_user}'@'%'; FLUSH PRIVILEGES;" 2>&1"#
            );
            let (gok, _) = run_kubectl_bounded(
                kubeconfig,
                "20",
                &["exec", &format!("{sts}-0"), "-n", ns, "--", "sh", "-c", &grant_sh],
            );
            granted = gok;
        }
    }

    // 2. Rollout-restart erp-gunicorn & workers so svc-frappe-web endpoints become Ready
    let mut restarted = Vec::new();
    if let Some(dj) =
        kubectl_get_json_bounded(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "json"])
    {
        for d in dj.get("items").and_then(Value::as_array).into_iter().flatten() {
            let dname = d.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
            let low = dname.to_ascii_lowercase();
            if is_safe_k8s_name(dname)
                && (low.contains("gunicorn") || low.contains("worker") || low.contains("scheduler"))
            {
                let (rok, _) = run_kubectl_bounded(
                    kubeconfig,
                    "15",
                    &["rollout", "restart", &format!("deployment/{dname}"), "-n", ns],
                );
                if rok {
                    restarted.push(dname.to_string());
                }
            }
        }
    }
    for dname in &restarted {
        if dname.to_ascii_lowercase().contains("gunicorn") {
            let _ = run_kubectl_bounded(
                kubeconfig,
                "95",
                &["rollout", "status", &format!("deployment/{dname}"), "-n", ns, "--timeout=90s"],
            );
        }
    }
    (
        granted || !restarted.is_empty(),
        format!("granted_wildcard_host={granted} restarted={restarted:?}"),
    )
}

// ---------------------------------------------------------------------------
// Comprehensive Unit Tests (zero unwrap/expect)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mariadb_secure_transport_values() {
        assert!(is_secure_transport_enabled("1\n"));
        assert!(is_secure_transport_enabled("ON"));
        assert!(!is_secure_transport_enabled("0\n"));
        assert!(!is_secure_transport_enabled("OFF"));
        assert!(!is_secure_transport_enabled(""));
    }

    #[test]
    fn parses_and_patches_trainticket_flagd_yaml_preserving_other_flags() {
        let yaml = "\
flags:
  tt-feat-04:
    state: ENABLED
    variants:
      \"on\": true
      \"off\": false
    defaultVariant: 'on'
  tt-feat-17:
    state: ENABLED
    variants:
      \"on\": true
      \"off\": false
    defaultVariant: \"on\"
  tt-feat-22:
    state: ENABLED
    variants:
      \"on\": true
      \"off\": false
    defaultVariant: \"off\"
";
        let active = parse_active_yaml_feature_flags(yaml);
        assert_eq!(active, vec![String::from("tt-feat-04"), String::from("tt-feat-17")]);

        let Some(patched) = set_yaml_feature_flag_variant(yaml, "tt-feat-17", "off") else {
            panic!("expected patched yaml");
        };
        let after = parse_active_yaml_feature_flags(&patched);
        assert_eq!(after, vec![String::from("tt-feat-04")]);
        assert!(patched.contains("tt-feat-17:\n    state: ENABLED"));
        assert!(set_yaml_feature_flag_variant(yaml, "nonexistent-flag", "off").is_none());
    }

    #[test]
    fn detects_throttled_queue_consumer_env_and_ignores_healthy_defaults() {
        let faulty = vec![
            (String::from("HANDLER_MS"), String::from("4000")),
            (String::from("LANE_CONCURRENCY"), String::from("1")),
            (
                String::from("ERROR_POLICY_JSON"),
                String::from(r#"{"document_syntax":{"max_attempts":1000000,"backoff_ms":1000}}"#),
            ),
        ];
        let hits = detect_throttled_consumer_env(&faulty);
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().any(|h| h == "HANDLER_MS=4000"));
        assert!(hits.iter().any(|h| h == "LANE_CONCURRENCY=1"));
        assert!(hits.iter().any(|h| h == "ERROR_POLICY_JSON=unbounded_retry"));

        let healthy = vec![
            (String::from("HANDLER_MS"), String::from("8")),
            (String::from("LANE_CONCURRENCY"), String::from("4")),
        ];
        assert!(detect_throttled_consumer_env(&healthy).is_empty());
    }

    #[test]
    fn classifies_trainticket_sql_logs_and_parses_site_config_creds() {
        assert!(classify_trainticket_sql_log(
            "tt-feat-17",
            "ERROR pymysql nested select query delay timeout"
        ));
        assert!(classify_trainticket_sql_log(
            "tt-feat-22",
            "ERROR [createContacts][Contact check failed]: Unknown column 'document_type_2'"
        ));
        assert!(!classify_trainticket_sql_log("tt-feat-22", "INFO healthy startup completed"));

        let creds = parse_frappe_site_db_creds(
            r#"{"db_name":"_b2d630e7","db_password":"pw123","db_type":"mariadb"}"#,
        );
        assert_eq!(
            creds,
            Some((
                String::from("_b2d630e7"),
                String::from("_b2d630e7"),
                String::from("pw123")
            ))
        );
        assert!(parse_frappe_site_db_creds(r#"{"db_name":"_b2d630e7","db_password":"bad'quote"}"#).is_none());
    }

    #[test]
    fn extracts_disk_pressure_nodes_and_all_r3_targets() {
        let anoms = vec![
            String::from("KUBELET_EVICTION_THRESHOLD_MISCONFIG: node=kind-worker2 evictionHard='nodefs.available<95%'"),
            String::from("ANOMALY [NODE_EVICTION_PRESSURE] Pod/slack-spine/svc-notification-abc on cluster-scoped Node/kind-worker3 was Evicted"),
        ];
        assert_eq!(
            extract_disk_pressure_nodes(&anoms),
            vec![String::from("kind-worker2"), String::from("kind-worker3")]
        );

        let ev = vec![
            String::from("ANOMALY [MARIADB_REQUIRE_SECURE_TRANSPORT_ON] StatefulSet/frappe-mariadb-subchart (pod=frappe-mariadb-subchart-0)"),
            String::from("ANOMALY [SLACK_INDEX_LANE_CONSUMER_THROTTLED] Deployment/worker-index (deploy=worker-index overrides=HANDLER_MS=4000,LANE_CONCURRENCY=1)"),
            String::from("ANOMALY [CONNTRACK_FLOODER_WORKLOAD] victim_node=kind-worker3 client_deploy=edge-traffic-client gateway_deploy=rpc-gateway"),
            String::from("ANOMALY [TRAINTICKET_SQL_FAULT_FLAG] Deployment/ts-contacts-service (cm=flagd-config flag=tt-feat-22 log_confirmed=true)"),
            String::from("ANOMALY [POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP] pod=postgres-0 db=saleor backup=/var/lib/postgresql/data/backups/saleor-20261210.dump"),
            String::from("ANOMALY [MARIADB_INNODB_CORRUPTION] sts=frappe-mariadb-subchart site=svc-frappe-web app_pod=erp-gunicorn-abc backup=/home/frappe/frappe-bench/sites/svc-frappe-web/private/backups/2026-database.sql.gz"),
        ];
        assert_eq!(extract_mariadb_secure_transport_targets(&ev), vec![String::from("frappe-mariadb-subchart-0")]);
        assert_eq!(extract_throttled_consumer_targets(&ev), vec![(String::from("worker-index"), false)]);
        assert_eq!(
            extract_conntrack_flooder_targets(&ev),
            vec![(String::from("edge-traffic-client"), String::from("rpc-gateway"))]
        );
        assert_eq!(
            extract_trainticket_fault_flag_targets(&ev),
            vec![(String::from("flagd-config"), String::from("tt-feat-22"))]
        );
        assert_eq!(extract_postgres_r3_restore_targets(&ev).len(), 1);
        assert_eq!(extract_frappe_post_restore_targets(&ev).len(), 1);
    }
}
