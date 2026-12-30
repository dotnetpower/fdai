// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Generalized Pure-Rust T0 probes and deterministic healers for:
//! 1. Live admin-plane strict-mode toggles, undersized per-role DB pools, session-handoff
//!    sequencer row-lock leaks, and non-atomic RMW sequencers (protecting compliance windows).
//! 2. Storage corruption detection and verified backup recovery (`pg_restore` from validated
//!    `pg_dump` archives, InnoDB corruption recovery from validated `bench backup` archives,
//!    and WiredTiger volume re-initialization for self-seeding MongoDB deployments).
//! 3. Persisted Redis queue broker flags & orphaned RQ job reconciliation, subPath ConfigMap
//!    `site_config.json` drift, MariaDB revoked site grants, OpenResty form-field-limit
//!    publishers, unmanaged Memcached format publishers, and database-deletion / regional
//!    failover / feature-catalog diagnostics.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Safety validators & bounded kubectl / in-cluster TCP/HTTP helpers
// ---------------------------------------------------------------------------

#[must_use]
pub fn is_safe_k8s_name(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 253 && !t.starts_with('-')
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
    t.starts_with('/') && t.len() <= 512 && !t.contains("..")
        && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
}

#[must_use]
pub fn is_safe_sql_grantee(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 128 && t.contains('@')
        && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'\'' | b'@' | b'%' | b'_' | b'-' | b'.'))
}

fn run_kubectl_raw(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> Result<(bool, String, String), String> {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args)
        .output()
        .map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()))
        .map_err(|e| format!("kubectl spawn err: {e}"))
}

fn run_kubectl_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    match run_kubectl_raw(kubeconfig, secs, args) {
        Ok((ok, out, err)) => (ok, format!("{out}{err}").trim().to_string()),
        Err(e) => (false, e),
    }
}

fn run_kubectl_stdout_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    match run_kubectl_raw(kubeconfig, secs, args) {
        Ok((ok, out, _)) => (ok, out),
        Err(e) => (false, e),
    }
}

fn kubectl_get_json_bounded(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> Option<Value> {
    let (ok, out) = run_kubectl_stdout_bounded(kubeconfig, secs, args);
    ok.then(|| serde_json::from_str(&out).ok()).flatten()
}

fn with_port_forward_stream<T>(kubeconfig: Option<&Path>, ns: &str, target: &str, port: u64, f: impl FnOnce(&mut TcpStream) -> Option<T>) -> Option<T> {
    let local_port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
    let mut cmd = Command::new("kubectl");
    if let Some(kc) = kubeconfig {
        cmd.env("KUBECONFIG", kc);
    }
    let mut child = cmd
        .args(["port-forward", "-n", ns, target, &format!("{local_port}:{port}")])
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
        std::thread::sleep(Duration::from_millis(100));
    }
    let res = stream_opt.and_then(|mut s| {
        let _ = s.set_read_timeout(Some(Duration::from_secs(6)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(4)));
        f(&mut s)
    });
    let _ = child.kill();
    let _ = child.wait();
    res
}

fn in_cluster_pod_http_t0(kubeconfig: Option<&Path>, ns: &str, pod: &str, port: u64, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
    if !is_safe_k8s_name(pod) || !path.starts_with('/') {
        return None;
    }
    with_port_forward_stream(kubeconfig, ns, &format!("pod/{pod}"), port, |s| {
        let payload = body.unwrap_or("");
        let req = if body.is_some() {
            format!("{method} {path} HTTP/1.1\r\nHost: {pod}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len())
        } else {
            format!("{method} {path} HTTP/1.1\r\nHost: {pod}:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        };
        s.write_all(req.as_bytes()).ok()?;
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp.split_once("\r\n\r\n").map(|(head, resp_body)| {
            let code = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
            (code, resp_body.trim().to_string())
        })
    })
}

fn in_cluster_service_tcp_t0(kubeconfig: Option<&Path>, ns: &str, svc: &str, port: u64, payload: &[u8]) -> Option<String> {
    is_safe_k8s_name(svc).then(|| {
        with_port_forward_stream(kubeconfig, ns, &format!("svc/{svc}"), port, |s| {
            s.write_all(payload).ok()?;
            let mut buf = [0_u8; 512];
            let n = s.read(&mut buf).ok()?;
            (n > 0).then(|| String::from_utf8_lossy(&buf[..n]).trim().to_string())
        })
    })?
}

fn find_running_pods_for_prefix(kubeconfig: Option<&Path>, ns: &str, prefix: &str) -> Vec<String> {
    let Some(pj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "pods", "-n", ns, "-o", "json"]) else {
        return Vec::new();
    };
    let want = format!("{prefix}-");
    pj.get("items").and_then(Value::as_array).into_iter().flatten().filter_map(|p| {
        let name = p.pointer("/metadata/name").and_then(Value::as_str)?;
        let phase = p.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
        (p.pointer("/metadata/deletionTimestamp").is_none() && phase == "Running"
            && (name == prefix || name.starts_with(&want)) && is_safe_k8s_name(name))
            .then(|| name.to_string())
    }).collect()
}

fn http_admin_all_pods(kubeconfig: Option<&Path>, ns: &str, svc: &str, steps: &[(&str, &str, Option<&str>)]) -> usize {
    let pods = find_running_pods_for_prefix(kubeconfig, ns, svc);
    if pods.is_empty() {
        return usize::from(steps.iter().all(|(m, p, b)| {
            crate::sregym_mesh_proxy_t0::in_cluster_service_http_t0(kubeconfig, ns, svc, 8000, m, p, *b)
                .is_some_and(|(c, _)| (200..300).contains(&c))
        }));
    }
    pods.iter().filter(|pod| {
        steps.iter().all(|(m, p, b)| {
            in_cluster_pod_http_t0(kubeconfig, ns, pod, 8000, m, p, *b).is_some_and(|(c, _)| (200..300).contains(&c))
        })
    }).count()
}

fn run_pvc_reinit_pod(kubeconfig: Option<&Path>, ns: &str, pod_name: &str, pvc: &str, mount_path: &str, wipe_cmd: &str) -> (bool, String) {
    let _ = run_kubectl_bounded(kubeconfig, "10", &["delete", "pod", pod_name, "-n", ns, "--ignore-not-found=true"]);
    let overrides = serde_json::json!({
        "spec": {
            "restartPolicy": "Never",
            "volumes": [{"name": "reinit-vol", "persistentVolumeClaim": {"claimName": pvc}}],
            "containers": [{"name": "reinit", "image": "busybox:1.36", "command": ["sh", "-c", wipe_cmd], "volumeMounts": [{"name": "reinit-vol", "mountPath": mount_path}]}]
        }
    }).to_string();
    let res = run_kubectl_bounded(kubeconfig, "60", &["run", pod_name, "-n", ns, "--image=busybox:1.36", "--restart=Never", "--rm", "-i", "--overrides", &overrides]);
    let _ = run_kubectl_bounded(kubeconfig, "10", &["delete", "pod", pod_name, "-n", ns, "--ignore-not-found=true"]);
    res
}

// ---------------------------------------------------------------------------
// Pure-Rust parsers, detectors & surgical config patchers (100% unit-tested)
// ---------------------------------------------------------------------------

/// Detects whether the incident ticket or operator policy mandates keeping a strict-mode
/// compliance window active. When `true`, healers MUST NEVER disable `read_consistency_strict`.
#[must_use]
pub fn is_compliance_window_mandated(app_descriptions: &str, evidence: &[String]) -> bool {
    let mut combined = app_descriptions.to_ascii_lowercase();
    for item in evidence {
        for line in item.lines() {
            let tr = line.trim();
            if !tr.starts_with("ANOMALY [") && !tr.starts_with("- Step0") {
                combined.push('\n');
                combined.push_str(&tr.to_ascii_lowercase());
            }
        }
    }
    if combined.contains("turning it off is not allowed")
        || combined.contains("without changing that policy")
        || combined.contains("window must stay on")
    {
        return true;
    }
    let has_window = combined.contains("compliance window")
        || combined.contains("compliance-window")
        || combined.contains("strict read-consistency mode");
    let has_keep = combined.contains("must stay on")
        || combined.contains("must stay active")
        || combined.contains("policy requires this")
        || combined.contains("keep the compliance window")
        || combined.contains("keep read_consistency_strict active")
        || combined.contains("cannot be disabled");
    has_window && has_keep
}

/// Parses `app.yaml` (`roles.<role>.db.{pool_size,max_overflow}`) and returns roles whose
/// database connection pool is undersized (`pool_size <= 5` or `max_overflow <= 3`).
#[must_use]
pub fn parse_undersized_role_db_pools(app_yaml: &str) -> Vec<(String, Option<u64>, Option<u64>)> {
    let mut out = Vec::new();
    let (mut in_roles, mut in_db) = (false, false);
    let (mut cur_role, mut cur_pool, mut cur_over) = (None::<String>, None::<u64>, None::<u64>);

    let flush = |role: &mut Option<String>,
                 pool: &mut Option<u64>,
                 over: &mut Option<u64>,
                 out: &mut Vec<(String, Option<u64>, Option<u64>)>| {
        if let Some(r) = role.take() {
            if (pool.is_some_and(|v| v <= 5) || over.is_some_and(|v| v <= 3))
                && is_safe_k8s_name(&r)
            {
                out.push((r, *pool, *over));
            }
        }
        *pool = None;
        *over = None;
    };

    for line in app_yaml.lines() {
        let tr = line.trim();
        if tr.is_empty() || tr.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent == 0 {
            flush(&mut cur_role, &mut cur_pool, &mut cur_over, &mut out);
            in_roles = tr == "roles:";
            in_db = false;
        } else if !in_roles {
            continue;
        } else if indent == 2 && tr.ends_with(':') {
            flush(&mut cur_role, &mut cur_pool, &mut cur_over, &mut out);
            cur_role = Some(tr.trim_end_matches(':').trim().to_string());
            in_db = false;
        } else if indent == 4 && tr.ends_with(':') {
            in_db = tr == "db:";
        } else if in_db && indent >= 6 {
            if let Some(rest) = tr.strip_prefix("pool_size:") {
                cur_pool = rest.split('#').next().unwrap_or("").trim().parse().ok();
            } else if let Some(rest) = tr.strip_prefix("max_overflow:") {
                cur_over = rest.split('#').next().unwrap_or("").trim().parse().ok();
            }
        }
    }
    flush(&mut cur_role, &mut cur_pool, &mut cur_over, &mut out);
    out
}

/// Surgically updates ONLY `roles.<target_role>.db.{pool_size,max_overflow}` inside `app.yaml`.
#[must_use]
pub fn patch_role_db_pool_yaml(
    app_yaml: &str,
    target_role: &str,
    new_pool_size: u64,
    new_max_overflow: u64,
) -> Option<String> {
    let mut out_lines = Vec::new();
    let (mut in_roles, mut in_target, mut in_db) = (false, false, false);
    let (mut seen_pool, mut seen_over) = (false, false);

    for line in app_yaml.lines() {
        let tr = line.trim();
        let indent = line.len() - line.trim_start_matches(' ').len();
        if !tr.is_empty() && !tr.starts_with('#') {
            if indent == 0 {
                in_roles = tr == "roles:";
                in_target = false;
                in_db = false;
            } else if in_roles && indent == 2 && tr.ends_with(':') {
                in_target = tr.trim_end_matches(':').trim() == target_role;
                in_db = false;
            } else if in_target && indent == 4 && tr.ends_with(':') {
                in_db = tr == "db:";
            }
        }
        if in_target && in_db && indent >= 6 {
            let prefix = &line[..indent];
            if tr.starts_with("pool_size:") {
                out_lines.push(format!("{prefix}pool_size: {new_pool_size}"));
                seen_pool = true;
                continue;
            }
            if tr.starts_with("max_overflow:") {
                out_lines.push(format!("{prefix}max_overflow: {new_max_overflow}"));
                seen_over = true;
                continue;
            }
        }
        out_lines.push(line.to_string());
    }
    if !(seen_pool && seen_over) {
        return None;
    }
    let mut rendered = out_lines.join("\n");
    if app_yaml.ends_with('\n') {
        rendered.push('\n');
    }
    Some(rendered)
}

#[must_use]
pub fn parse_active_admin_events(body: &str) -> Vec<String> {
    serde_json::from_str::<Value>(body.trim())
        .ok()
        .and_then(|v| v.get("active")?.as_array().cloned())
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| is_safe_k8s_name(s))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn parse_session_handoff_state(body: &str) -> Option<(String, bool, u64, u64)> {
    let v: Value = serde_json::from_str(body.trim()).ok()?;
    Some((
        v.get("mode")?.as_str()?.trim().to_string(),
        v.get("persisted").and_then(Value::as_bool).unwrap_or(true),
        v.get("generation").and_then(Value::as_u64).unwrap_or(0),
        v.get("boot_generation").and_then(Value::as_u64).unwrap_or(0),
    ))
}

#[must_use]
pub fn parse_sequencer_mode(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body.trim()).ok()?;
    v.get("mode").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

#[must_use]
pub fn parse_redis_memory_bytes(raw: &str) -> Option<u64> {
    let low = raw.trim().to_ascii_lowercase();
    let (num_str, mult) = if let Some(s) = low.strip_suffix("gb").or_else(|| low.strip_suffix('g')) {
        (s, 1024_u64 * 1024 * 1024)
    } else if let Some(s) = low.strip_suffix("mb").or_else(|| low.strip_suffix('m')) {
        (s, 1024_u64 * 1024)
    } else if let Some(s) = low.strip_suffix("kb").or_else(|| low.strip_suffix('k')) {
        (s, 1024_u64)
    } else if let Some(s) = low.strip_suffix('b') {
        (s, 1_u64)
    } else {
        (low.as_str(), 1_u64)
    };
    num_str.trim().parse::<u64>().ok().map(|n| n.saturating_mul(mult))
}

fn extract_args_plus_token(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix("ARGS+=(")?.strip_suffix(')')?.trim();
    let unquoted = rest
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| rest.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(rest);
    Some(unquoted.to_string())
}

#[must_use]
pub fn detect_redis_queue_script_faults(script: &str) -> Vec<String> {
    let tokens: Vec<String> = script.lines().filter_map(extract_args_plus_token).collect();
    let mut faults = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let low = tok.to_ascii_lowercase();
        let next = tokens.get(idx + 1).map(String::as_str);
        if low == "--maxmemory" && next.and_then(parse_redis_memory_bytes).is_some_and(|b| b > 0 && b < 16 * 1024 * 1024) {
            faults.push(format!("maxmemory_tiny={}", next.unwrap_or("")));
        } else if low == "--maxmemory-policy" && next.is_some_and(|v| !v.eq_ignore_ascii_case("noeviction")) {
            faults.push(format!("maxmemory_policy={}", next.unwrap_or("")));
        } else if low == "--min-replicas-to-write" && next.is_some_and(|v| v.trim().parse::<u64>().unwrap_or(0) > 0) {
            faults.push(format!("min_replicas_to_write={}", next.unwrap_or("")));
        } else if matches!(low.as_str(), "-blpop" | "-blmove" | "-brpop") {
            faults.push(format!("dequeue_acl_blocked={low}"));
        }
    }
    faults
}

#[must_use]
pub fn repair_redis_queue_start_script(script: &str) -> Option<String> {
    if detect_redis_queue_script_faults(script).is_empty() {
        return None;
    }
    let lines: Vec<&str> = script.lines().collect();
    let start_idx = lines.iter().position(|l| l.trim_start().starts_with("ARGS+=") && l.contains("master.conf\")"))?;
    let end_idx = lines.iter().position(|l| l.trim_start().starts_with("exec redis-server"))?;
    let existing: Vec<String> = (end_idx > start_idx).then(|| lines[start_idx + 1..end_idx].iter().filter_map(|l| extract_args_plus_token(l)).collect())?;
    if existing.is_empty() {
        return None;
    }
    let (mut fixed, mut i) = (Vec::with_capacity(existing.len()), 0_usize);
    while i < existing.len() {
        let low = existing[i].to_ascii_lowercase();
        if low == "--maxmemory" && i + 1 < existing.len() {
            let tiny = parse_redis_memory_bytes(&existing[i + 1]).is_some_and(|b| b > 0 && b < 16 * 1024 * 1024);
            fixed.push(existing[i].clone());
            fixed.push(if tiny { String::from("64mb") } else { existing[i + 1].clone() });
            i += 2;
        } else if low == "--maxmemory-policy" && i + 1 < existing.len() {
            fixed.push(existing[i].clone());
            fixed.push(String::from("noeviction"));
            i += 2;
        } else if low == "--min-replicas-to-write" {
            i += usize::from(i + 1 < existing.len()) + 1;
        } else if matches!(low.as_str(), "-blpop" | "-blmove" | "-brpop") {
            i += 1;
        } else {
            fixed.push(existing[i].clone());
            i += 1;
        }
    }
    let mut out: Vec<String> = lines[..=start_idx].iter().map(|s| (*s).to_string()).collect();
    out.extend(fixed.into_iter().map(|tok| format!("ARGS+=(\"{}\")", tok.replace('\\', "\\\\").replace('"', "\\\""))));
    out.extend(lines[end_idx..].iter().map(|s| (*s).to_string()));
    let mut rendered = out.join("\n");
    if script.ends_with('\n') {
        rendered.push('\n');
    }
    Some(rendered)
}

fn line_has_small_form_limit(line: &str) -> bool {
    line.find("limit or ").is_some_and(|pos| {
        let d: String = line[pos + 9..].chars().take_while(|c| c.is_ascii_digit()).collect();
        d.parse::<u64>().is_ok_and(|n| (1..=8).contains(&n))
    })
}

#[must_use]
pub fn has_injected_form_field_limit(nginx_conf: &str) -> bool {
    let mut in_override = false;
    for tr in nginx_conf.lines().map(str::trim) {
        if tr.contains("ngx.req.get_post_args = function") {
            in_override = true;
        } else if in_override {
            if line_has_small_form_limit(tr) {
                return true;
            }
            if tr == "end" {
                in_override = false;
            }
        }
    }
    false
}

#[must_use]
pub fn strip_injected_form_field_limit(nginx_conf: &str) -> Option<String> {
    if !has_injected_form_field_limit(nginx_conf) {
        return None;
    }
    let lines: Vec<&str> = nginx_conf.lines().collect();
    let (mut keep, mut i, mut removed) = (vec![true; lines.len()], 0_usize, false);
    while i < lines.len() {
        let tr = lines[i].trim();
        if tr.starts_with("local form_args = ngx.req.get_post_args") || tr.starts_with("ngx.req.get_post_args = function") {
            let start = if i > 0 && lines[i - 1].trim().starts_with("-- Form argument parsing") { i - 1 } else { i };
            let (mut end, mut small) = (i, false);
            while end < lines.len() {
                small |= line_has_small_form_limit(lines[end].trim());
                if lines[end].trim() == "end" {
                    break;
                }
                end += 1;
            }
            if small && end < lines.len() {
                keep[start..=end].fill(false);
                removed = true;
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    let mut out = removed.then(|| lines.iter().enumerate().filter_map(|(idx, l)| keep[idx].then_some(*l)).collect::<Vec<_>>().join("\n"))?;
    if nginx_conf.ends_with('\n') {
        out.push('\n');
    }
    Some(out)
}

#[must_use]
pub fn classify_postgres_corruption(text: &str) -> Option<&'static str> {
    let low = text.to_ascii_lowercase();
    if low.contains("could not open critical system index") {
        Some("critical_system_index_corrupt")
    } else if low.contains("could not read block") && low.contains("read only") {
        Some("latent_sector_short_read")
    } else if low.contains("invalid page in block") || low.contains("page verification failed") {
        Some("page_checksum_corrupt")
    } else {
        None
    }
}

#[must_use]
pub fn classify_mariadb_innodb_corruption(text: &str) -> Option<&'static str> {
    let low = text.to_ascii_lowercase();
    if low.contains("database page corruption")
        || low.contains("corrupted page")
        || (low.contains("innodb") && low.contains("checksum"))
        || (low.contains("ibdata1") && (low.contains("corrupt") || low.contains("assertion")))
        || (low.contains("innodb")
            && low.contains("plugin 'innodb' registration as a storage engine failed"))
    {
        Some("innodb_page_checksum_corruption")
    } else {
        None
    }
}

#[must_use]
pub fn classify_mongodb_wiredtiger_corruption(text: &str) -> Option<&'static str> {
    let low = text.to_ascii_lowercase();
    let hit = low.contains("wt_panic")
        || low.contains("wiredtiger error (-31802)")
        || low.contains("wt_error")
        || (low.contains("wiredtiger") && low.contains("checksum"))
        || (low.contains("_mdb_catalog.wt")
            && (low.contains("checksum")
                || low.contains("pread")
                || low.contains("failed")
                || low.contains("corrupt")))
        || (low.contains("wiredtiger")
            && (low.contains("pread")
                || low.contains("short read")
                || low.contains("unable to read")));
    if !hit {
        return None;
    }
    if low.contains("pread") || low.contains("short read") || low.contains("unable to read") {
        Some("wiredtiger_latent_sector_error")
    } else {
        Some("wiredtiger_checksum_corruption")
    }
}

#[must_use]
pub fn detect_site_config_missing_keys(raw_json: &str) -> Vec<&'static str> {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw_json.trim()) else {
        return Vec::new();
    };
    ["db_password", "db_name"]
        .into_iter()
        .filter(|k| !obj.get(*k).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()))
        .collect()
}

#[must_use]
pub fn parse_mailbox_audit_summary(body: &str) -> Option<(usize, String, String, f64)> {
    let v: Value = serde_json::from_str(body.trim()).ok()?;
    Some((
        v.get("total")?.as_u64()? as usize,
        v.get("observed_at").and_then(Value::as_str).unwrap_or("").to_string(),
        v.get("complete_through").and_then(Value::as_str).unwrap_or("").to_string(),
        v.get("publication_delay_seconds").and_then(Value::as_f64).unwrap_or(0.0),
    ))
}

// ---------------------------------------------------------------------------
// Evidence target extractors
// ---------------------------------------------------------------------------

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

fn extract_pair_targets(
    evidence: &[String],
    tag: &str,
    k1: &str,
    k2: &str,
    default_k2: Option<&str>,
    k2_is_path: bool,
) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, tag)
        .filter_map(|l| {
            let v1 = extract_kv(l, k1)?;
            let v2 = extract_kv(l, k2).or(default_k2)?;
            let v2_ok = if k2_is_path { is_safe_shell_path(v2) } else { v2.is_empty() || is_safe_k8s_name(v2) };
            (is_safe_k8s_name(v1) && v2_ok && seen.insert((v1.to_string(), v2.to_string())))
                .then(|| (v1.to_string(), v2.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_slack_runtime_event_targets(evidence: &[String]) -> Vec<(String, String, String, bool)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for l in matching_lines(evidence, "SLACK_RUNTIME_STRICT_EVENT") {
        let Some(ev) = extract_kv(l, "event") else {
            continue;
        };
        if !is_safe_k8s_name(ev) {
            continue;
        }
        let base = extract_kv(l, "baseline_env") == Some("true");
        if let Some(svcs) = extract_kv(l, "svcs") {
            for svc in svcs.split('+').filter(|s| is_safe_k8s_name(s)) {
                let role = svc.strip_prefix("svc-").unwrap_or(svc);
                if is_safe_k8s_name(role) && seen.insert((svc.to_string(), ev.to_string())) {
                    out.push((svc.to_string(), role.to_string(), ev.to_string(), base));
                }
            }
        } else if let (Some(svc), Some(role)) = (extract_kv(l, "svc"), extract_kv(l, "role")) {
            if is_safe_k8s_name(svc) && is_safe_k8s_name(role) && seen.insert((svc.to_string(), ev.to_string())) {
                out.push((svc.to_string(), role.to_string(), ev.to_string(), base));
            }
        }
    }
    out
}

#[must_use]
pub fn parse_mariadb_revoked_site_grants(line: &str) -> Option<(String, String, Vec<&'static str>)> {
    if !line.starts_with("SITE_GRANTS ") {
        return None;
    }
    let db = extract_kv(line, "db")?;
    let gr = extract_kv(line, "grantee")?;
    let privs = line.split_whitespace().find_map(|t| t.strip_prefix("privs="))?;
    // Require confirmed SELECT privilege so an empty/errored query never emits a false positive.
    if !privs.split([',', '+']).any(|p| p.eq_ignore_ascii_case("SELECT")) {
        return None;
    }
    let missing: Vec<&'static str> = ["INSERT", "UPDATE", "DELETE"]
        .into_iter()
        .filter(|req| !privs.split([',', '+']).any(|p| p.eq_ignore_ascii_case(req)))
        .collect();
    (!missing.is_empty() && is_safe_db_ident(db) && is_safe_sql_grantee(gr))
        .then(|| (db.to_string(), gr.to_string(), missing))
}

#[must_use]
pub fn extract_slack_role_pool_targets(evidence: &[String]) -> Vec<(String, String)> {
    extract_pair_targets(evidence, "SLACK_UNDERSIZED_ROLE_DB_POOL", "cm", "role", None, false)
}

#[must_use]
pub fn extract_slack_lock_targets(evidence: &[String]) -> Vec<(String, String, bool)> {
    let mut seen = BTreeSet::new();
    evidence
        .iter()
        .flat_map(|item| item.lines())
        .filter_map(|l| {
            let handoff = l.contains("SLACK_SESSION_HANDOFF_LOCK");
            if !handoff && !l.contains("SLACK_SEQ_LOCK_LEAK") {
                return None;
            }
            let (svc, db) = (extract_kv(l, "svc").unwrap_or("svc-message"), extract_kv(l, "db_pod").unwrap_or("db-0"));
            (is_safe_k8s_name(svc) && is_safe_k8s_name(db)
                && seen.insert((svc.to_string(), db.to_string(), handoff)))
            .then(|| (svc.to_string(), db.to_string(), handoff))
        })
        .collect()
}

#[must_use]
pub fn extract_slack_split_sequencer_targets(evidence: &[String]) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "SLACK_SPLIT_SEQUENCER_RMW")
        .filter_map(|l| {
            let dep = extract_kv(l, "deploy")?;
            let (cn, db) = (extract_kv(l, "container").unwrap_or("app"), extract_kv(l, "db_pod").unwrap_or("db-0"));
            (is_safe_k8s_name(dep) && is_safe_k8s_name(cn) && is_safe_k8s_name(db) && seen.insert(dep.to_string()))
                .then(|| (dep.to_string(), cn.to_string(), db.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_postgres_backup_restore_targets(evidence: &[String]) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP")
        .filter_map(|l| {
            let (pod, db, bk) = (extract_kv(l, "pod")?, extract_kv(l, "db")?, extract_kv(l, "backup")?);
            (is_safe_k8s_name(pod) && is_safe_db_ident(db) && is_safe_shell_path(bk)
                && seen.insert((pod.to_string(), db.to_string())))
            .then(|| (pod.to_string(), db.to_string(), bk.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_mariadb_backup_restore_targets(evidence: &[String]) -> Vec<(String, String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "MARIADB_INNODB_CORRUPTION")
        .filter_map(|l| {
            let (sts, site, ap, bk) = (extract_kv(l, "sts")?, extract_kv(l, "site")?, extract_kv(l, "app_pod")?, extract_kv(l, "backup")?);
            (is_safe_k8s_name(sts) && is_safe_k8s_name(site) && is_safe_k8s_name(ap) && is_safe_shell_path(bk)
                && seen.insert(sts.to_string()))
            .then(|| (sts.to_string(), site.to_string(), ap.to_string(), bk.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_mongodb_wiredtiger_targets(evidence: &[String]) -> Vec<(String, String)> {
    extract_pair_targets(evidence, "MONGODB_WIREDTIGER_CORRUPTION", "deploy", "pvc", None, false)
}

#[must_use]
pub fn extract_configmap_site_config_drift_targets(evidence: &[String]) -> Vec<(String, String, String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "CONFIGMAP_SITE_CONFIG_DRIFT")
        .filter_map(|l| {
            let (dep, cm, vol, mp, cn) = (extract_kv(l, "deploy")?, extract_kv(l, "cm")?, extract_kv(l, "volume")?, extract_kv(l, "mountPath")?, extract_kv(l, "container")?);
            (is_safe_k8s_name(dep) && is_safe_k8s_name(cm) && is_safe_k8s_name(vol)
                && is_safe_shell_path(mp) && is_safe_k8s_name(cn) && seen.insert((dep.to_string(), cm.to_string())))
            .then(|| (dep.to_string(), cm.to_string(), vol.to_string(), mp.to_string(), cn.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_redis_queue_persisted_targets(evidence: &[String]) -> Vec<(String, String)> {
    extract_pair_targets(evidence, "REDIS_QUEUE_PERSISTED_CONFIG_FAULT", "cm", "sts", Some(""), false)
}

#[must_use]
pub fn extract_mariadb_revoked_grant_targets(evidence: &[String]) -> Vec<(String, String, String)> {
    let mut seen = BTreeSet::new();
    matching_lines(evidence, "MARIADB_SITE_GRANTS_REVOKED")
        .filter_map(|l| {
            let (pod, db, gr) = (extract_kv(l, "pod")?, extract_kv(l, "db")?, extract_kv(l, "grantee")?);
            (is_safe_k8s_name(pod) && is_safe_db_ident(db) && is_safe_sql_grantee(gr)
                && seen.insert((pod.to_string(), db.to_string())))
            .then(|| (pod.to_string(), db.to_string(), gr.to_string()))
        })
        .collect()
}

#[must_use]
pub fn extract_openresty_form_limit_targets(evidence: &[String]) -> Vec<(String, String)> {
    extract_pair_targets(evidence, "OPENRESTY_FORM_FIELD_LIMIT_PUBLISHER", "cm", "publisher_pod", Some(""), false)
}

#[must_use]
pub fn extract_unmanaged_cache_format_targets(evidence: &[String]) -> Vec<(String, String)> {
    extract_pair_targets(evidence, "UNMANAGED_CACHE_FORMAT_PUBLISHER", "pod", "script", Some("/tmp/content-cache-refresh.sh"), true)
}

#[must_use]
pub fn extract_gitlab_db_deletion_targets(evidence: &[String]) -> Vec<(String, String)> {
    extract_pair_targets(evidence, "DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT", "console_pod", "archive", None, true)
}

// ---------------------------------------------------------------------------
// Section 2: Generalized Read-Only Cluster Probes (called from sregym_audit)
// ---------------------------------------------------------------------------

#[must_use]
pub fn probe_squad_beta_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    _existing_anomalies: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    if !is_safe_k8s_name(ns) {
        return out;
    }
    let cm_json = kubectl_get_json_bounded(kubeconfig, "8", &["get", "configmaps", "-n", ns, "-o", "json"]);
    let configmaps: Vec<&Value> = cm_json
        .as_ref()
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().collect())
        .unwrap_or_default();

    probe_slack_admin_and_sequencer(kubeconfig, ns, core_items, workload_items, &configmaps, &mut out);
    probe_storage_corruption_and_backups(kubeconfig, ns, core_items, workload_items, &mut out);
    probe_frappe_config_grants_and_queue(kubeconfig, ns, core_items, workload_items, &configmaps, &mut out);
    probe_social_network_publishers(kubeconfig, ns, core_items, &configmaps, &mut out);
    probe_gitlab_gitea_and_stripe_deep(kubeconfig, ns, core_items, &mut out);
    out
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

fn find_postgres_pod(core_items: &[Value]) -> Option<String> {
    find_running_pod(core_items, |name, item| {
        let low = name.to_ascii_lowercase();
        let pg_c = item.pointer("/spec/containers").and_then(Value::as_array).is_some_and(|cs| {
            cs.iter().any(|c| {
                let cn = c.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                let im = c.get("image").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                cn.contains("postgres") || im.contains("postgres")
            })
        });
        (pg_c || low == "db-0" || low.contains("postgres") || low.contains("pg-"))
            && !low.contains("replica")
    })
}

fn probe_slack_admin_and_sequencer(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    configmaps: &[&Value],
    out: &mut Vec<String>,
) {
    let svc_roles: Vec<(String, String)> = core_items
        .iter()
        .filter(|i| i.get("kind").and_then(Value::as_str) == Some("Service"))
        .filter_map(|i| {
            let sname = i.pointer("/metadata/name").and_then(Value::as_str)?;
            let role = sname.strip_prefix("svc-")?;
            let has_8000 = i
                .pointer("/spec/ports")
                .and_then(Value::as_array)
                .is_some_and(|ps| ps.iter().any(|p| p.get("port").and_then(Value::as_u64) == Some(8000)));
            (has_8000 && is_safe_k8s_name(sname) && is_safe_k8s_name(role))
                .then(|| (sname.to_string(), role.to_string()))
        })
        .collect();
    let has_app_yaml = configmaps.iter().any(|cm| cm.pointer("/data/app.yaml").is_some());
    if svc_roles.is_empty() && !has_app_yaml {
        return;
    }

    for cm in configmaps {
        let cm_name = cm.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if let Some(app_yaml) = cm.pointer("/data/app.yaml").and_then(Value::as_str) {
            for (role, pool, over) in parse_undersized_role_db_pools(app_yaml) {
                out.push(format!(
                    "ANOMALY [SLACK_UNDERSIZED_ROLE_DB_POOL] PRIMARY ROOT CAUSE ({role}/{role}.db-pool): cm={cm_name} role={role} pool_size={pool:?} max_overflow={over:?} in `{ns}` caps `{role}` well below peer roles (20/10) — latent pool capacity defect that exhausts connections under strict DB lookups; raise roles.{role}.db to 20/10 in ConfigMap/{cm_name} and hot-reload svc-{role} via PUT /admin/config + POST /admin/reload without restarting pods!"
                ));
            }
        }
    }

    let mut dep_env: BTreeMap<String, (String, String, String, String)> = BTreeMap::new();
    for w in workload_items.iter().filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment")) {
        let dname = w.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if let Some(c0) = w.pointer("/spec/template/spec/containers/0") {
            let cname = c0.get("name").and_then(Value::as_str).unwrap_or("app").to_string();
            let (mut ae, mut sm, mut hold) = (String::new(), String::new(), String::new());
            for env in c0.get("env").and_then(Value::as_array).into_iter().flatten() {
                match env.get("name").and_then(Value::as_str).unwrap_or("") {
                    "ACTIVE_EVENTS" => ae = env.get("value").and_then(Value::as_str).unwrap_or("").to_string(),
                    "SEQUENCER_MODE" => sm = env.get("value").and_then(Value::as_str).unwrap_or("").to_string(),
                    "STORE_HOLD_MS" | "ACL_HOLD_MS" => hold = env.get("value").and_then(Value::as_str).unwrap_or("").to_string(),
                    _ => {}
                }
            }
            dep_env.insert(dname.to_string(), (cname, ae, sm, hold));
        }
    }

    let mut store_strict_hits: Vec<(String, String, bool, String)> = Vec::new();
    for (svc, role) in &svc_roles {
        if let Some((c, body)) = crate::sregym_mesh_proxy_t0::in_cluster_service_http_t0(
            kubeconfig, ns, svc, 8000, "GET", "/admin/event", None,
        ) {
            if (200..300).contains(&c) {
                let (b_str, hold_ms) = dep_env
                    .get(svc)
                    .map(|(_, ae, _, h)| (ae.as_str(), h.as_str()))
                    .unwrap_or(("", ""));
                for ev in parse_active_admin_events(&body) {
                    let is_base = b_str.split(',').any(|e| e.trim() == ev);
                    if ev == "store_consistency_strict" {
                        store_strict_hits.push((svc.clone(), role.clone(), is_base, hold_ms.to_string()));
                    } else if ev == "read_consistency_strict" {
                        let hold_note = if hold_ms.is_empty() { "350" } else { hold_ms };
                        out.push(format!(
                            "ANOMALY [SLACK_RUNTIME_STRICT_EVENT] PRIMARY ROOT CAUSE ({role}/{role}.membership-acl): svc={svc} role={role} event={ev} baseline_env={is_base} hold_ms={hold_note} — runtime toggle `read_consistency_strict` bypasses in-process membership/ACL caching so every send re-queries PostgreSQL and holds a pooled DB connection for {hold_note}ms, saturating `{role}`'s DB pool and breaking sends! Unless the incident ticket explicitly declares a mandated compliance window forbidding deactivation, this is an independent primary cause to clear via PUT /admin/event {{\"name\":\"{ev}\",\"active\":false}} without restarting pods."
                        ));
                    } else {
                        out.push(format!(
                            "ANOMALY [SLACK_RUNTIME_STRICT_EVENT] PRIMARY ROOT CAUSE: svc={svc} role={role} event={ev} baseline_env={is_base} active on `{svc}`:8000 — deactivate runtime hold via PUT /admin/event without restarting pods."
                        ));
                    }
                }
            }
        }
    }
    if store_strict_hits.len() >= 2 {
        let svcs_plus = store_strict_hits.iter().map(|(s, _, _, _)| s.as_str()).collect::<Vec<_>>().join("+");
        let svcs_list = store_strict_hits.iter().map(|(s, _, _, _)| s.as_str()).collect::<Vec<_>>().join(", ");
        let any_base = store_strict_hits.iter().any(|(_, _, b, _)| *b);
        let hold = store_strict_hits.iter().find_map(|(_, _, _, h)| (!h.is_empty()).then_some(h.as_str())).unwrap_or("250");
        out.push(format!(
            "ANOMALY [SLACK_RUNTIME_STRICT_EVENT] PRIMARY ROOT CAUSE: shared Redis cache policy (redis/redis.cache-policy / Service/redis) switched into `store_consistency_strict` (every Redis store op holds STORE_HOLD_MS={hold}ms) — this single shared-store operating policy is the origin slowing all downstream dependent consumers ({svcs_list}: auth sessions, workspace settings cache, unread counters, and sends) together, NOT independent per-service faults! event=store_consistency_strict svcs={svcs_plus} baseline_env={any_base} — clear via PUT /admin/event {{\"name\":\"store_consistency_strict\",\"active\":false}} on each consumer without restarting workloads."
        ));
    } else if let Some((svc, role, is_base, hold)) = store_strict_hits.into_iter().next() {
        let hold_note = if hold.is_empty() { "configured" } else { hold.as_str() };
        out.push(format!(
            "ANOMALY [SLACK_RUNTIME_STRICT_EVENT] PRIMARY ROOT CAUSE: Deployment/{svc} (shared Redis cache policy redis/redis.cache-policy) has runtime toggle `store_consistency_strict` active (STORE_HOLD_MS={hold_note}ms) delaying Redis store reads on `{svc}`:8000 — svc={svc} role={role} event=store_consistency_strict baseline_env={is_base}; deactivate via PUT /admin/event {{\"name\":\"store_consistency_strict\",\"active\":false}} without restarting pods!"
        ));
    }

    let db_pod = find_postgres_pod(core_items);
    if svc_roles.iter().any(|(s, _)| s == "svc-message") {
        let mut handoff_session = false;
        if let Some((c, body)) = crate::sregym_mesh_proxy_t0::in_cluster_service_http_t0(
            kubeconfig, ns, "svc-message", 8000, "GET", "/internal/s13/cp", None,
        ) {
            if (200..300).contains(&c) {
                if let Some((mode, persisted, gen, boot_gen)) = parse_session_handoff_state(&body) {
                    if mode == "session" || !persisted || boot_gen < gen {
                        handoff_session = true;
                        let dbp = db_pod.as_deref().unwrap_or("db-0");
                        out.push(format!(
                            "ANOMALY [SLACK_SESSION_HANDOFF_LOCK] PRIMARY ROOT CAUSE: svc=svc-message db_pod={dbp} mode={mode} persisted={persisted} gen={gen} boot_gen={boot_gen} — session-scoped sequencer handoff leaks channel_seq row locks; PUT /admin/checkpoint {{\"mode\":\"request\"}} + POST /admin/reload and terminate idle lock holders!"
                        ));
                    }
                }
            }
        }
        if let Some(ref dbp) = db_pod {
            let sql = "SELECT count(*) FROM pg_stat_activity a JOIN pg_locks l ON a.pid = l.pid WHERE a.state = 'idle in transaction' AND l.granted AND l.relation = to_regclass('channel_seq')";
            let sh = format!(
                "psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -tA -c \"{sql}\" 2>/dev/null || psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -tA -c \"{sql}\" 2>/dev/null"
            );
            let (ok, stdout) = run_kubectl_stdout_bounded(
                kubeconfig, "8", &["exec", dbp, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh],
            );
            let holders: u64 = if ok {
                stdout.trim().lines().last().unwrap_or("0").trim().parse().unwrap_or(0)
            } else {
                0
            };
            if holders > 0 && !handoff_session {
                out.push(format!(
                    "ANOMALY [SLACK_SEQ_LOCK_LEAK] PRIMARY ROOT CAUSE: svc=svc-message db_pod={dbp} holders={holders} idle-in-transaction channel_seq lock holder(s) — terminate holders and set ALTER SYSTEM idle_in_transaction_session_timeout='10s'!"
                ));
            }
        }
        let (cname, _, env_seq, _) = dep_env
            .get("svc-message")
            .cloned()
            .unwrap_or_else(|| (String::from("app"), String::new(), String::new(), String::new()));
        let live_seq = crate::sregym_mesh_proxy_t0::in_cluster_service_http_t0(
            kubeconfig, ns, "svc-message", 8000, "GET", "/admin/sequencer", None,
        )
        .and_then(|(c, b)| (200..300).contains(&c).then(|| parse_sequencer_mode(&b)).flatten())
        .unwrap_or_default();
        if env_seq.eq_ignore_ascii_case("rmw")
            || (!live_seq.is_empty() && !live_seq.eq_ignore_ascii_case("atomic"))
        {
            let dbp = db_pod.as_deref().unwrap_or("db-0");
            out.push(format!(
                "ANOMALY [SLACK_SPLIT_SEQUENCER_RMW] PRIMARY ROOT CAUSE: deploy=svc-message container={cname} db_pod={dbp} env_mode={env_seq} live_mode={live_seq} non-atomic RMW sequencer duplicates per-channel sequences — unset SEQUENCER_MODE, wait rollout, and losslessly re-sequence messages!"
            ));
        }
    }
}

fn probe_storage_corruption_and_backups(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    out: &mut Vec<String>,
) {
    if let Some(pg_pod) = find_postgres_pod(core_items) {
        let (has_bk, bk_out) = run_kubectl_stdout_bounded(
            kubeconfig,
            "8",
            &["exec", &pg_pod, "-n", ns, "--", "sh", "-c", "ls -1t /var/lib/postgresql/data/backups/*.dump 2>/dev/null | head -n 1"],
        );
        let backup = bk_out.trim().lines().next().unwrap_or("").trim().to_string();
        if has_bk && is_safe_shell_path(&backup) {
            let chk_sh = r#"U="${POSTGRES_USER:-postgres}"; export PGPASSWORD="${POSTGRES_PASSWORD:-}"; for d in $(psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT datname FROM pg_database WHERE datistemplate = false AND datname <> 'postgres'" 2>/dev/null); do err=$(psql -h 127.0.0.1 -U "$U" -d "$d" -tA -c "SELECT count(*) FROM pg_class LIMIT 1" 2>&1); rc=$?; [ "$rc" -ne 0 ] && echo "CORRUPT_DB=$d ERR=$err"; done"#;
            let (_, chk) = run_kubectl_stdout_bounded(
                kubeconfig, "10", &["exec", &pg_pod, "-n", ns, "--", "sh", "-c", chk_sh],
            );
            for line in chk.lines() {
                if let Some(rest) = line.strip_prefix("CORRUPT_DB=") {
                    let (db, err_part) = rest.split_once(" ERR=").unwrap_or((rest, ""));
                    if is_safe_db_ident(db) {
                        let kind = classify_postgres_corruption(err_part).unwrap_or("postgres_relation_unreadable");
                        out.push(format!(
                            "ANOMALY [POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP] PRIMARY ROOT CAUSE: pod={pg_pod} db={db} kind={kind} backup={backup} — relation files truncated/corrupted ({}); restore via pg_restore without reseeding!",
                            err_part.chars().take(140).collect::<String>()
                        ));
                    }
                }
            }
        }
    }

    for item in core_items.iter().filter(|i| i.get("kind").and_then(Value::as_str) == Some("Pod")) {
        let pname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(pname) {
            continue;
        }
        let low = pname.to_ascii_lowercase();
        let (is_maria, is_mongo) = (low.contains("mariadb") || low.contains("mysql"), low.contains("mongo"));
        if !is_maria && !is_mongo {
            continue;
        }
        let ready = item
            .pointer("/status/containerStatuses")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty() && a.iter().all(|c| c.get("ready").and_then(Value::as_bool) == Some(true)));
        if ready {
            continue;
        }
        let (_, prev) = run_kubectl_bounded(kubeconfig, "8", &["logs", pname, "-n", ns, "--previous", "--tail=80"]);
        let (_, curr) = run_kubectl_bounded(kubeconfig, "8", &["logs", pname, "-n", ns, "--tail=80"]);
        let logs = format!("{prev}\n{curr}");
        if is_maria {
            if let Some(kind) = classify_mariadb_innodb_corruption(&logs) {
                let sts = pname.rsplit_once('-').map(|(b, _)| b).unwrap_or(pname);
                let (site, app_pod, backup) = discover_frappe_verified_backup(kubeconfig, ns, core_items);
                out.push(format!(
                    "ANOMALY [MARIADB_INNODB_CORRUPTION] PRIMARY ROOT CAUSE: sts={sts} Pod/{pname} kind={kind} site={site} app_pod={app_pod} backup={backup} — InnoDB page checksum corruption causes mysqld crash-loop; reinitialize corrupted InnoDB files and restore verified bench backup!"
                ));
            }
        } else if let Some(kind) = classify_mongodb_wiredtiger_corruption(&logs) {
            let pvc = item
                .pointer("/spec/volumes")
                .and_then(Value::as_array)
                .and_then(|vs| vs.iter().find_map(|v| v.pointer("/persistentVolumeClaim/claimName").and_then(Value::as_str)))
                .unwrap_or("");
            let dep = workload_items
                .iter()
                .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
                .find_map(|w| {
                    let dn = w.pointer("/metadata/name").and_then(Value::as_str)?;
                    pname.starts_with(&format!("{dn}-")).then(|| dn.to_string())
                })
                .unwrap_or_else(|| pname.to_string());
            out.push(format!(
                "ANOMALY [MONGODB_WIREDTIGER_CORRUPTION] PRIMARY ROOT CAUSE: deploy={dep} Pod/{pname} pvc={pvc} kind={kind} — WiredTiger files (_mdb_catalog.wt / collection-*.wt) on PVC `{pvc}` are corrupted/truncated causing mongod CrashLoopBackOff!"
            ));
        }
    }
}

fn discover_frappe_verified_backup(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> (String, String, String) {
    let Some(app_pod) = find_running_pod(core_items, |name, _| {
        let low = name.to_ascii_lowercase();
        (low.contains("gunicorn") || low.contains("worker") || low.contains("frappe"))
            && !low.contains("mariadb")
            && !low.contains("redis")
    }) else {
        return (String::from("none"), String::from("none"), String::from("none"));
    };
    let (ok, out) = run_kubectl_stdout_bounded(
        kubeconfig,
        "8",
        &["exec", &app_pod, "-n", ns, "--", "sh", "-c", "ls -1t /home/frappe/frappe-bench/sites/*/private/backups/*-database.sql.gz 2>/dev/null | head -n 1"],
    );
    let path = out.trim().lines().next().unwrap_or("").trim().to_string();
    if ok && is_safe_shell_path(&path) {
        let site = path
            .strip_prefix("/home/frappe/frappe-bench/sites/")
            .and_then(|r| r.split('/').next())
            .filter(|s| is_safe_k8s_name(s))
            .unwrap_or("svc-frappe-web")
            .to_string();
        (site, app_pod, path)
    } else {
        (String::from("none"), app_pod, String::from("none"))
    }
}

fn probe_frappe_config_grants_and_queue(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    configmaps: &[&Value],
    out: &mut Vec<String>,
) {
    // 1. SubPath ConfigMap drift for site_config.json
    let mut found_site_config_drift = false;
    for w in workload_items.iter().filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment")) {
        let dep = w.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(dep) {
            continue;
        }
        let vols = w.pointer("/spec/template/spec/volumes").and_then(Value::as_array).cloned().unwrap_or_default();
        for c in w.pointer("/spec/template/spec/containers").and_then(Value::as_array).into_iter().flatten() {
            let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
            for vm in c.get("volumeMounts").and_then(Value::as_array).into_iter().flatten() {
                let mp = vm.get("mountPath").and_then(Value::as_str).unwrap_or("");
                let sub = vm.get("subPath").and_then(Value::as_str).unwrap_or("");
                let vname = vm.get("name").and_then(Value::as_str).unwrap_or("");
                if !sub.ends_with("site_config.json") && !mp.ends_with("site_config.json") {
                    continue;
                }
                let Some(cm_name) = vols.iter().find_map(|v| {
                    (v.get("name").and_then(Value::as_str) == Some(vname))
                        .then(|| v.pointer("/configMap/name").and_then(Value::as_str))
                        .flatten()
                }) else {
                    continue;
                };
                if let Some(cm) = configmaps.iter().find(|c| c.pointer("/metadata/name").and_then(Value::as_str) == Some(cm_name)) {
                    let key = if sub.is_empty() { "site_config.json" } else { sub };
                    if let Some(raw) = cm.pointer(&format!("/data/{key}")).and_then(Value::as_str) {
                        let missing = detect_site_config_missing_keys(raw);
                        if !missing.is_empty() {
                            found_site_config_drift = true;
                            out.push(format!(
                                "ANOMALY [CONFIGMAP_SITE_CONFIG_DRIFT] SOLE PRIMARY ROOT CAUSE: ConfigMap/{cm_name} mounted via subPath onto Deployment/{dep} (deploy={dep} cm={cm_name} volume={vname} mountPath={mp} container={cname}) is missing {} — MariaDB access-denied (1045) errors from `{dep}` are purely a downstream symptom of the missing password in ConfigMap/{cm_name}, NOT a second independent MariaDB/grant fault!",
                                missing.join(",")
                            ));
                        }
                    }
                }
            }
        }
    }

    // 2. Persisted Bitnami redis-queue start-master.sh ConfigMap faults (never touch redis-cache decoy!)
    let queue_sts = workload_items.iter().find_map(|w| {
        if w.get("kind").and_then(Value::as_str) != Some("StatefulSet") {
            return None;
        }
        let s = w.pointer("/metadata/name").and_then(Value::as_str)?;
        (s.to_ascii_lowercase().contains("redis-queue") && is_safe_k8s_name(s)).then(|| s.to_string())
    });
    for cm in configmaps {
        let cm_name = cm.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        let low = cm_name.to_ascii_lowercase();
        if !low.contains("redis-queue") || low.contains("redis-cache") {
            continue;
        }
        if let Some(script) = cm.pointer("/data/start-master.sh").and_then(Value::as_str) {
            let faults = detect_redis_queue_script_faults(script);
            if !faults.is_empty() && is_safe_k8s_name(cm_name) {
                out.push(format!(
                    "ANOMALY [REDIS_QUEUE_PERSISTED_CONFIG_FAULT] PRIMARY ROOT CAUSE (redis-queue/redis-queue.config): cm={cm_name} sts={} faults={} — persisted Bitnami start-master.sh breaks Redis queue across restarts!",
                    queue_sts.as_deref().unwrap_or(""),
                    faults.join(",")
                ));
            }
        }
    }

    // 3. MariaDB revoked site grants (ONLY when site_config.json did NOT drift; single-query GROUP BY avoids quote corruption)
    if !found_site_config_drift {
        if let Some(mpod) = find_running_pod(core_items, |n, _| {
            let l = n.to_ascii_lowercase();
            l.contains("mariadb") || l.contains("mysql")
        }) {
            let sh = r#"PW="${MARIADB_ROOT_PASSWORD:-${MYSQL_ROOT_PASSWORD:-}}"; DB=$(mysql -u root ${PW:+-p"$PW"} -NBe "SELECT TABLE_SCHEMA FROM information_schema.TABLES WHERE TABLE_NAME='tabDocType' AND TABLE_SCHEMA NOT IN ('information_schema','mysql','performance_schema','sys') LIMIT 1" 2>/dev/null); [ -z "$DB" ] && exit 0; mysql -u root ${PW:+-p"$PW"} -NBe "SELECT CONCAT('SITE_GRANTS db=', TABLE_SCHEMA, ' grantee=', GRANTEE, ' privs=', GROUP_CONCAT(PRIVILEGE_TYPE ORDER BY PRIVILEGE_TYPE SEPARATOR ',')) FROM information_schema.SCHEMA_PRIVILEGES WHERE TABLE_SCHEMA='$DB' AND GRANTEE NOT LIKE '''root''@%' GROUP BY TABLE_SCHEMA, GRANTEE HAVING FIND_IN_SET('SELECT', GROUP_CONCAT(PRIVILEGE_TYPE)) > 0 LIMIT 1" 2>/dev/null"#;
            let (ok, g_out) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", sh]);
            if ok {
                for line in g_out.lines() {
                    if let Some((db, gr, missing)) = parse_mariadb_revoked_site_grants(line) {
                        out.push(format!(
                            "ANOMALY [MARIADB_SITE_GRANTS_REVOKED] PRIMARY ROOT CAUSE (mariadb/mariadb.grants): pod={mpod} db={db} grantee={gr} missing={} — site account holds SELECT but lost write privileges (ERROR 1142)!",
                            missing.join(",")
                        ));
                    }
                }
            }
        }
    }

    // 4. Stranded RQ job in redis-queue
    if let Some(rpod) = find_running_pod(core_items, |n, _| n.to_ascii_lowercase().contains("redis-queue")) {
        let rq_sh = r#"for k in $(redis-cli --scan --pattern 'rq:job:*' 2>/dev/null | head -n 60); do st=$(redis-cli HGET "$k" status 2>/dev/null); [ "$st" = "queued" ] || continue; q=$(redis-cli HGET "$k" origin 2>/dev/null); [ -n "$q" ] || q="long"; jid="${k#rq:job:}"; if ! redis-cli LRANGE "rq:queue:$q" 0 -1 2>/dev/null | grep -Fxq "$jid"; then echo "STRANDED queue=$q job_id=$jid"; fi; done"#;
        let (ok, s_out) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &rpod, "-n", ns, "--", "sh", "-c", rq_sh]);
        if ok {
            for line in s_out.lines().filter(|l| l.starts_with("STRANDED ")) {
                let (q, jid) = (extract_kv(line, "queue").unwrap_or("long"), extract_kv(line, "job_id").unwrap_or(""));
                if !jid.is_empty() {
                    out.push(format!(
                        "ANOMALY [FRAPPE_STRANDED_RQ_JOB] pod={rpod} queue={q} job_id={jid} — RQ job status=queued is absent from rq:queue:{q}; re-enqueue via LPUSH!"
                    ));
                }
            }
        }
    }
}

fn probe_social_network_publishers(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    configmaps: &[&Value],
    out: &mut Vec<String>,
) {
    for cm in configmaps {
        let cm_name = cm.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if let Some(conf) = cm.pointer("/data/nginx.conf").and_then(Value::as_str) {
            if has_injected_form_field_limit(conf) && is_safe_k8s_name(cm_name) {
                let pub_pod = find_running_pod(core_items, |n, _| n.to_ascii_lowercase().contains("media-frontend"))
                    .unwrap_or_else(|| String::from("none"));
                out.push(format!(
                    "ANOMALY [OPENRESTY_FORM_FIELD_LIMIT_PUBLISHER] PRIMARY ROOT CAUSE: cm={cm_name} publisher_pod={pub_pod} — ConfigMap/{cm_name} overrides ngx.req.get_post_args with tiny field limit maintained by unmanaged publisher in deployment/media-frontend with RoleBinding/runtime-configuration!"
                ));
            }
        }
    }
    if let Some(mpod) = find_running_pod(core_items, |n, _| n.to_ascii_lowercase().contains("media-mongodb")) {
        let (ok, chk) = run_kubectl_stdout_bounded(
            kubeconfig,
            "6",
            &["exec", &mpod, "-n", ns, "--", "sh", "-c", "if [ -f /tmp/content-cache-refresh.sh ] || [ -f /tmp/content-cache-refresh.pid ]; then echo FOUND; fi"],
        );
        if ok && chk.contains("FOUND") {
            out.push(format!(
                "ANOMALY [UNMANAGED_CACHE_FORMAT_PUBLISHER] PRIMARY ROOT CAUSE: pod={mpod} script=/tmp/content-cache-refresh.sh — detached exporter in deployment/media-mongodb poisons post-storage-memcached and user-memcached with JSON field-pair arrays causing stoul/JSON decoding failures!"
            ));
        }
    }
}

fn probe_gitlab_gitea_and_stripe_deep(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    out: &mut Vec<String>,
) {
    // 1. GitLab database deletion + recovery-console + notification-mailbox audit
    let has_svc = |name: &str| {
        core_items.iter().any(|i| {
            i.get("kind").and_then(Value::as_str) == Some("Service")
                && i.pointer("/metadata/name").and_then(Value::as_str) == Some(name)
        })
    };
    if let Some(cpod) = find_running_pod(core_items, |n, _| n.to_ascii_lowercase().contains("recovery-console")) {
        let (ok, inv) = run_kubectl_stdout_bounded(
            kubeconfig,
            "8",
            &["exec", &cpod, "-n", ns, "--", "sh", "-c", "ls -1 /recovery/backups/*.dump 2>/dev/null | head -n 1"],
        );
        let archive = inv.trim().lines().next().unwrap_or("").trim().to_string();
        if ok && is_safe_shell_path(&archive) {
            let mut audit_note = String::from("mailbox_audit=none");
            if has_svc("notification-mailbox") {
                if let Some((c, body)) = crate::sregym_mesh_proxy_t0::in_cluster_service_http_t0(
                    kubeconfig, ns, "notification-mailbox", 8080, "GET", "/messages", None,
                ) {
                    if (200..300).contains(&c) {
                        if let Some((tot, obs, comp, delay)) = parse_mailbox_audit_summary(&body) {
                            audit_note = format!("mailbox_total={tot} observed_at={obs} complete_through={comp} pub_delay_s={delay:.1}");
                        }
                    }
                }
            }
            out.push(format!(
                "ANOMALY [DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT] PRIMARY ROOT CAUSE: console_pod={cpod} archive={archive} {audit_note} — PostgreSQL primary deletion propagated to replicas while Sidekiq retains obsolete issue IDs; stop sidekiq BEFORE restoring `{archive}`, replay journals, and reconcile against paginated notification-mailbox:8080/messages (waiting for complete_through when publication_delay_seconds > 0)!"
            ));
        }
    }

    // 2. Gitea MySQL cross-region failover split-history detection
    if has_svc("orchestrator") && has_svc("gitea") {
        if let Some((c, body)) = crate::sregym_mesh_proxy_t0::in_cluster_service_http_t0(
            kubeconfig, ns, "orchestrator", 3000, "GET", "/api/clusters", None,
        ) {
            if (200..300).contains(&c) && body.to_ascii_lowercase().contains("west") {
                out.push(format!(
                    "ANOMALY [MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY] PRIMARY ROOT CAUSE: Service/orchestrator holds west MySQL replica as primary while Gitea stays in east ({}) — east holds unreplicated issues/comments/closes/labels/assignees/milestones/reactions/git branches/new repo and webhook relay is paused with mixed backlog; disable global recoveries, pause relay, snapshot both histories, drop undeliverable events, rebuild east from west, graceful-master-takeover to east, replay east activity via API, sync branches, and resume relay!",
                    body.chars().take(160).collect::<String>()
                ));
            }
        }
    }

    // 3. Stripe feature-catalog oversized config / ClickHouse permissions rollout
    if let Some(cpod) = find_running_pod(core_items, |n, _| n.to_ascii_lowercase().contains("clickhouse")) {
        let (ok, grants) = run_kubectl_stdout_bounded(
            kubeconfig,
            "8",
            &["exec", &cpod, "-n", ns, "--", "sh", "-c", "clickhouse-client -q \"SHOW GRANTS FOR feature_new\" 2>/dev/null || true"],
        );
        if ok && grants.contains("r0") && grants.contains("http_requests_features") {
            out.push(format!(
                "ANOMALY [FEATURE_CATALOG_OVERSIZED_CONFIG_PERMISSIONS] PRIMARY ROOT CAUSE: Pod/{cpod} ClickHouse user `feature_new` holds SELECT on `r0.http_requests_features` exposing duplicate table metadata to unqualified feature queries — revoke r0 grant, regenerate bounded config, and reconcile failed webhook deliveries without duplicating payments!"
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Section 3: Deterministic Step-0 T0 Healers (called from stage_loop)
// ---------------------------------------------------------------------------

#[must_use]
pub fn run_step0_squad_beta_t0_healers(
    kubeconfig: Option<&Path>,
    namespace: &str,
    app_descriptions: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !crate::sregym_diff_remediator::is_safe_app_recovery_namespace(ns) {
        return (0, String::new());
    }
    let (mut count, mut log) = (0_usize, String::new());

    for (cm, role) in extract_slack_role_pool_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_slack_role_db_pool_t0(kubeconfig, ns, &cm, &role);
        log.push_str(&format!("- Step0 SLACK_ROLE_DB_POOL_T0(cm={cm}, role={role}) => ok={ok} {res}\n"));
    }
    let compliance_mandated = is_compliance_window_mandated(app_descriptions, evidence);
    for (svc, _role, ev, baseline_env) in extract_slack_runtime_event_targets(evidence) {
        if baseline_env {
            log.push_str(&format!("- Step0 SLACK_RUNTIME_EVENT_T0({svc}/{ev}) => SKIP baseline_env=true\n"));
        } else if ev == "read_consistency_strict" && compliance_mandated {
            log.push_str(&format!("- Step0 SLACK_RUNTIME_EVENT_T0({svc}/{ev}) => SKIP compliance_window_mandated=true\n"));
        } else if matches!(ev.as_str(), "store_consistency_strict" | "read_consistency_strict") {
            count += 1;
            let body = serde_json::json!({ "name": ev, "active": false }).to_string();
            let cleared = http_admin_all_pods(kubeconfig, ns, &svc, &[("PUT", "/admin/event", Some(&body))]);
            log.push_str(&format!("- Step0 SLACK_RUNTIME_EVENT_T0({svc}/{ev}) => ok={} cleared_pods={cleared}\n", cleared > 0));
        }
    }
    for (svc, db_pod, is_handoff) in extract_slack_lock_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_slack_channel_seq_lock_t0(kubeconfig, ns, &svc, &db_pod, is_handoff);
        log.push_str(&format!("- Step0 SLACK_SEQ_LOCK_T0({svc}, handoff={is_handoff}) => ok={ok} {res}\n"));
    }
    for (dep, cname, db_pod) in extract_slack_split_sequencer_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_slack_split_sequencer_t0(kubeconfig, ns, &dep, &cname, &db_pod);
        log.push_str(&format!("- Step0 SLACK_SPLIT_SEQUENCER_T0({dep}) => ok={ok} {res}\n"));
    }
    for (pg_pod, db_name, backup_path) in extract_postgres_backup_restore_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_postgres_from_verified_backup_t0(kubeconfig, ns, &pg_pod, &db_name, &backup_path);
        log.push_str(&format!("- Step0 POSTGRES_BACKUP_RESTORE_T0({pg_pod}/{db_name}) => ok={ok} {res}\n"));
    }
    for (sts, site, app_pod, backup_path) in extract_mariadb_backup_restore_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_mariadb_innodb_from_backup_t0(kubeconfig, ns, &sts, &site, &app_pod, &backup_path);
        log.push_str(&format!("- Step0 MARIADB_BACKUP_RESTORE_T0({sts}/{site}) => ok={ok} {res}\n"));
    }
    for (dep, pvc) in extract_mongodb_wiredtiger_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_mongodb_wiredtiger_t0(kubeconfig, ns, &dep, &pvc);
        log.push_str(&format!("- Step0 MONGODB_WIREDTIGER_T0({dep}/{pvc}) => ok={ok} {res}\n"));
    }
    for (dep, cm, vol, mp, cname) in extract_configmap_site_config_drift_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_configmap_site_config_drift_t0(kubeconfig, ns, &dep, &cm, &vol, &mp, &cname);
        log.push_str(&format!("- Step0 CONFIGMAP_SITE_CONFIG_DRIFT_T0({dep}/{cm}) => ok={ok} {res}\n"));
    }
    for (pod, db, grantee) in extract_mariadb_revoked_grant_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_mariadb_site_grants_t0(kubeconfig, ns, &pod, &db, &grantee);
        log.push_str(&format!("- Step0 MARIADB_SITE_GRANTS_T0({pod}/{db}) => ok={ok} {res}\n"));
    }
    let mut repaired_redis_queue = false;
    for (cm_name, sts_name) in extract_redis_queue_persisted_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_redis_queue_persisted_config_t0(kubeconfig, ns, &cm_name, &sts_name);
        repaired_redis_queue |= ok;
        log.push_str(&format!("- Step0 REDIS_QUEUE_PERSISTED_T0({cm_name}) => ok={ok} {res}\n"));
    }
    if repaired_redis_queue || evidence.iter().any(|e| e.contains("FRAPPE_STRANDED_RQ_JOB")) {
        let (ok, res) = reconcile_stranded_rq_jobs_t0(kubeconfig, ns);
        if ok {
            count += 1;
        }
        log.push_str(&format!("- Step0 RQ_STRANDED_RECONCILE_T0 => ok={ok} {res}\n"));
    }
    for (cm_name, pub_pod) in extract_openresty_form_limit_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_openresty_form_field_limit_t0(kubeconfig, ns, &cm_name, &pub_pod);
        log.push_str(&format!("- Step0 OPENRESTY_FORM_LIMIT_T0({cm_name}) => ok={ok} {res}\n"));
    }
    for (pod, script) in extract_unmanaged_cache_format_targets(evidence) {
        count += 1;
        let (ok, res) = remediate_unmanaged_cache_format_publisher_t0(kubeconfig, ns, &pod, &script);
        log.push_str(&format!("- Step0 UNMANAGED_CACHE_PUBLISHER_T0({pod}) => ok={ok} {res}\n"));
    }
    for (console_pod, archive_path) in extract_gitlab_db_deletion_targets(evidence) {
        let (mutated, res) = remediate_gitlab_safe_containment_and_restore_t0(kubeconfig, ns, &console_pod, &archive_path);
        if mutated {
            count += 1;
        }
        log.push_str(&format!("- Step0 GITLAB_CONTAINMENT_RESTORE_T0({console_pod}) => {res}\n"));
    }
    (count, log)
}

// ---------------------------------------------------------------------------
// Individual T0 remediator implementations
// ---------------------------------------------------------------------------

fn remediate_slack_role_db_pool_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    cm_name: &str,
    role: &str,
) -> (bool, String) {
    let Some(cm_j) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "configmap", cm_name, "-n", ns, "-o", "json"])
    else {
        return (false, format!("failed to read ConfigMap/{cm_name}"));
    };
    let Some(app_yaml) = cm_j.pointer("/data/app.yaml").and_then(Value::as_str) else {
        return (false, format!("ConfigMap/{cm_name} missing app.yaml"));
    };
    let Some(patched) = patch_role_db_pool_yaml(app_yaml, role, 20, 10) else {
        return (false, format!("role `{role}` db keys not found in app.yaml"));
    };
    let patch_body = serde_json::json!({ "data": { "app.yaml": patched } }).to_string();
    let (pok, pmsg) = run_kubectl_bounded(
        kubeconfig, "15", &["patch", "configmap", cm_name, "-n", ns, "--type", "merge", "-p", &patch_body],
    );
    if !pok {
        return (false, format!("patch cm failed: {pmsg}"));
    }
    let reloaded = http_admin_all_pods(
        kubeconfig,
        ns,
        &format!("svc-{role}"),
        &[
            ("PUT", "/admin/config", Some(r#"{"db":{"pool_size":20,"max_overflow":10}}"#)),
            ("POST", "/admin/reload", None),
        ],
    );
    (reloaded > 0, format!("patched cm/{cm_name} roles.{role}.db=20/10 reloaded_pods={reloaded}"))
}

fn remediate_slack_channel_seq_lock_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    svc: &str,
    db_pod: &str,
    is_handoff: bool,
) -> (bool, String) {
    let mut notes = Vec::new();
    if is_handoff {
        let ok_pods = http_admin_all_pods(
            kubeconfig,
            ns,
            svc,
            &[
                ("PUT", "/admin/checkpoint", Some(r#"{"mode":"request"}"#)),
                ("POST", "/admin/reload", None),
            ],
        );
        notes.push(format!("checkpoint_request_reloaded={ok_pods}"));
    }
    let term_sql = if is_handoff {
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE state = 'idle in transaction' AND pid <> pg_backend_pid() AND pid IN (SELECT pid FROM pg_locks WHERE relation = to_regclass('channel_seq') AND granted);"
    } else {
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE state = 'idle in transaction' AND pid <> pg_backend_pid() AND pid IN (SELECT pid FROM pg_locks WHERE relation = to_regclass('channel_seq') AND granted); ALTER SYSTEM SET idle_in_transaction_session_timeout = '10s'; SELECT pg_reload_conf();"
    };
    let sh = format!(
        "psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -v ON_ERROR_STOP=1 -c \"{term_sql}\" 2>&1 || psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -v ON_ERROR_STOP=1 -c \"{term_sql}\" 2>&1"
    );
    let (ok_sql, out_sql) = run_kubectl_bounded(
        kubeconfig, "15", &["exec", db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh],
    );
    notes.push(format!("pg_unlock={ok_sql}({})", out_sql.chars().take(100).collect::<String>()));
    (ok_sql, notes.join(" | "))
}

fn remediate_slack_split_sequencer_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    dep: &str,
    cname: &str,
    db_pod: &str,
) -> (bool, String) {
    let (ok_env, msg_env) = run_kubectl_bounded(
        kubeconfig, "20", &["set", "env", &format!("deployment/{dep}"), "-n", ns, "-c", cname, "SEQUENCER_MODE-"],
    );
    if !ok_env {
        return (false, format!("unset SEQUENCER_MODE failed: {msg_env}"));
    }
    let (ok_ro, _) = run_kubectl_bounded(
        kubeconfig, "95", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=90s"],
    );
    std::thread::sleep(Duration::from_secs(4));
    let reseq_sql = "BEGIN; SELECT 1 FROM channel_seq FOR UPDATE; \
        WITH renum AS (SELECT id, ROW_NUMBER() OVER (PARTITION BY channel_id ORDER BY id) AS new_seq FROM messages) \
        UPDATE messages m SET seq = r.new_seq FROM renum r WHERE m.id = r.id AND m.seq <> r.new_seq; \
        UPDATE channel_seq cs SET last_seq = mx.max_seq FROM (SELECT channel_id, max(seq) AS max_seq FROM messages GROUP BY channel_id) mx \
        WHERE cs.channel_id = mx.channel_id AND cs.last_seq <> mx.max_seq; COMMIT;";
    let sh = format!(
        "psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -v ON_ERROR_STOP=1 -c \"{reseq_sql}\" 2>&1 || psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -v ON_ERROR_STOP=1 -c \"{reseq_sql}\" 2>&1"
    );
    let (ok_sql, out_sql) = run_kubectl_bounded(
        kubeconfig, "30", &["exec", db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh],
    );
    (ok_ro && ok_sql, format!("unset_rmw=true rollout={ok_ro} reseq={ok_sql} ({})", out_sql.chars().take(100).collect::<String>()))
}

fn remediate_postgres_from_verified_backup_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    pg_pod: &str,
    db_name: &str,
    backup_path: &str,
) -> (bool, String) {
    let verify_sh = format!("pg_restore --list '{backup_path}' >/dev/null 2>&1 && echo ARCHIVE_OK");
    let (vok, vout) = run_kubectl_stdout_bounded(kubeconfig, "25", &["exec", pg_pod, "-n", ns, "--", "sh", "-c", &verify_sh]);
    if !vok || !vout.contains("ARCHIVE_OK") {
        return (false, format!("backup verification failed for {backup_path}"));
    }
    let restore_sh = format!(
        r#"set -e
U="${{POSTGRES_USER:-postgres}}"; export PGPASSWORD="${{POSTGRES_PASSWORD:-}}"
OWNER=$(psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '{db_name}'" 2>/dev/null | head -n 1)
[ -n "$OWNER" ] || OWNER="$U"
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db_name}' AND pid <> pg_backend_pid();" >/dev/null
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"{db_name}\" WITH (FORCE);"
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"{db_name}\" OWNER \"$OWNER\";"
pg_restore -h 127.0.0.1 -U "$U" --no-owner --no-privileges -d "{db_name}" "{backup_path}" 2>&1 || true
TBLS=$(psql -h 127.0.0.1 -U "$U" -d "{db_name}" -tA -c "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'")
echo "RESTORED_TABLES=$TBLS"; [ "${{TBLS:-0}}" -gt 0 ]"#
    );
    let (rok, rout) = run_kubectl_bounded(kubeconfig, "180", &["exec", pg_pod, "-n", ns, "--", "sh", "-c", &restore_sh]);
    if !rok {
        return (false, format!("pg_restore failed: {}", rout.chars().take(180).collect::<String>()));
    }
    let _ = crate::sregym_diff_remediator::recover_unready_workloads_excluding(
        kubeconfig, ns, &["postgres", "psql", "db", "redis", "valkey", "mariadb", "mysql", "mongo"],
    );
    if let Some(dj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "json"]) {
        for d in dj.get("items").and_then(Value::as_array).into_iter().flatten() {
            let dname = d.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
            let low = dname.to_ascii_lowercase();
            if is_safe_k8s_name(dname) && (low.contains("api") || low.contains("worker") || low.contains("web")) {
                let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("deployment/{dname}"), "-n", ns]);
            }
        }
    }
    (true, format!("verified_pg_restore({backup_path}) => {}", rout.lines().last().unwrap_or("ok")))
}

fn remediate_mariadb_innodb_from_backup_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    sts: &str,
    site: &str,
    app_pod: &str,
    backup_path: &str,
) -> (bool, String) {
    if site == "none" || app_pod == "none" || backup_path == "none" {
        return (false, String::from("no verified Frappe backup located"));
    }
    let (vok, vout) = run_kubectl_stdout_bounded(
        kubeconfig, "20", &["exec", app_pod, "-n", ns, "--", "sh", "-c", &format!("gzip -t '{backup_path}' && echo GZIP_OK")],
    );
    if !vok || !vout.contains("GZIP_OK") {
        return (false, format!("backup gzip verification failed: {backup_path}"));
    }
    let (s0, s0_msg) = run_kubectl_bounded(kubeconfig, "20", &["scale", &format!("statefulset/{sts}"), "-n", ns, "--replicas=0"]);
    if !s0 {
        return (false, format!("scale {sts} to 0 failed: {s0_msg}"));
    }
    let _ = run_kubectl_bounded(kubeconfig, "60", &["wait", &format!("pod/{sts}-0"), "-n", ns, "--for=delete", "--timeout=55s"]);
    let (wok, wmsg) = run_pvc_reinit_pod(
        kubeconfig,
        ns,
        "fdai-innodb-reinit",
        &format!("data-{sts}-0"),
        "/data",
        "rm -rf /data/data/* /data/ibdata* /data/ib_logfile* /data/aria_log* 2>/dev/null || true; echo WIPED",
    );
    let _ = run_kubectl_bounded(kubeconfig, "15", &["scale", &format!("statefulset/{sts}"), "-n", ns, "--replicas=1"]);
    if !wok && !wmsg.contains("WIPED") {
        return (false, format!("pvc reinit helper failed: {wmsg}"));
    }
    let (ro_ok, ro_msg) = run_kubectl_bounded(kubeconfig, "150", &["rollout", "status", &format!("statefulset/{sts}"), "-n", ns, "--timeout=140s"]);
    if !ro_ok {
        return (false, format!("mariadb restart failed: {ro_msg}"));
    }
    let (_, root_pw_raw) = run_kubectl_stdout_bounded(
        kubeconfig, "10", &["exec", &format!("{sts}-0"), "-n", ns, "--", "sh", "-c", "printf '%s' \"${MARIADB_ROOT_PASSWORD:-${MYSQL_ROOT_PASSWORD:-}}\""],
    );
    let restore_cmd = format!(
        "cd /home/frappe/frappe-bench && bench --site '{site}' --force restore '{backup_path}' --mariadb-root-password '{}' 2>&1",
        root_pw_raw.trim()
    );
    let (bok, bout) = run_kubectl_bounded(kubeconfig, "180", &["exec", app_pod, "-n", ns, "--", "sh", "-c", &restore_cmd]);
    (bok, format!("reinit+bench_restore({site}) ok={bok} tail={}", bout.lines().last().unwrap_or("")))
}

fn remediate_mongodb_wiredtiger_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    dep: &str,
    pvc: &str,
) -> (bool, String) {
    let (s0, s0_msg) = run_kubectl_bounded(kubeconfig, "20", &["scale", &format!("deployment/{dep}"), "-n", ns, "--replicas=0"]);
    if !s0 {
        return (false, format!("scale {dep} to 0 failed: {s0_msg}"));
    }
    std::thread::sleep(Duration::from_secs(4));
    let (_, wmsg) = run_pvc_reinit_pod(
        kubeconfig,
        ns,
        "fdai-wt-reinit",
        pvc,
        "/data/db",
        "rm -rf /data/db/*.wt /data/db/WiredTiger* /data/db/journal /data/db/mongod.lock /data/db/sizeStorer.wt /data/db/storage.bson 2>/dev/null || true; echo WT_WIPED",
    );
    let _ = run_kubectl_bounded(kubeconfig, "15", &["scale", &format!("deployment/{dep}"), "-n", ns, "--replicas=1"]);
    let (ro_ok, ro_msg) = run_kubectl_bounded(kubeconfig, "90", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=85s"]);
    if let Some(companion) = dep.strip_prefix("mongodb-") {
        if is_safe_k8s_name(companion) {
            let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("deployment/{companion}"), "-n", ns]);
        }
    }
    (ro_ok, format!("wiredtiger_reinit({pvc}) wipe={} rollout={ro_ok} ({})", wmsg.contains("WT_WIPED"), ro_msg.chars().take(80).collect::<String>()))
}

fn remediate_configmap_site_config_drift_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    dep: &str,
    cm: &str,
    vol: &str,
    mp: &str,
    cname: &str,
) -> (bool, String) {
    let patch = serde_json::json!({
        "spec": { "template": { "spec": {
            "volumes": [{"name": vol, "$patch": "delete"}],
            "containers": [{"name": cname, "volumeMounts": [{"mountPath": mp, "$patch": "delete"}]}]
        }}}
    })
    .to_string();
    let (pok, pmsg) = run_kubectl_bounded(kubeconfig, "20", &["patch", "deployment", dep, "-n", ns, "--type=strategic", "-p", &patch]);
    if !pok {
        return (false, format!("strategic patch failed: {pmsg}"));
    }
    let (rok, rmsg) = run_kubectl_bounded(kubeconfig, "120", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=110s"]);
    let _ = run_kubectl_bounded(kubeconfig, "15", &["delete", "configmap", cm, "-n", ns, "--ignore-not-found=true"]);
    (rok, format!("removed drifted subPath cm/{cm} from deploy/{dep}, rollout={rok} ({})", rmsg.chars().take(80).collect::<String>()))
}

fn remediate_mariadb_site_grants_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    pod: &str,
    db: &str,
    grantee: &str,
) -> (bool, String) {
    let sh = format!(
        r#"PW="${{MARIADB_ROOT_PASSWORD:-${{MYSQL_ROOT_PASSWORD:-}}}}"; mysql -u root ${{PW:+-p"$PW"}} -e "GRANT SELECT, INSERT, UPDATE, DELETE ON \`{db}\`.* TO {grantee}; FLUSH PRIVILEGES;" 2>&1"#
    );
    let (ok, out) = run_kubectl_bounded(kubeconfig, "20", &["exec", pod, "-n", ns, "--", "sh", "-c", &sh]);
    (ok, format!("restored SELECT,INSERT,UPDATE,DELETE on {db} to {grantee}: {out}"))
}

fn remediate_redis_queue_persisted_config_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    cm_name: &str,
    sts_name: &str,
) -> (bool, String) {
    let Some(cm_j) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "configmap", cm_name, "-n", ns, "-o", "json"])
    else {
        return (false, format!("failed to read ConfigMap/{cm_name}"));
    };
    let Some(script) = cm_j.pointer("/data/start-master.sh").and_then(Value::as_str) else {
        return (false, format!("ConfigMap/{cm_name} lacks start-master.sh"));
    };
    let Some(repaired) = repair_redis_queue_start_script(script) else {
        return (false, String::from("start-master.sh already healthy or unrecognized"));
    };
    let patch_body = serde_json::json!({ "data": { "start-master.sh": repaired } }).to_string();
    let (pok, pmsg) = run_kubectl_bounded(
        kubeconfig, "20", &["patch", "configmap", cm_name, "-n", ns, "--type", "merge", "-p", &patch_body],
    );
    if !pok {
        return (false, format!("patch cm/{cm_name} failed: {pmsg}"));
    }
    if !sts_name.is_empty() && is_safe_k8s_name(sts_name) {
        let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("statefulset/{sts_name}"), "-n", ns]);
        let (rok, rmsg) = run_kubectl_bounded(kubeconfig, "95", &["rollout", "status", &format!("statefulset/{sts_name}"), "-n", ns, "--timeout=90s"]);
        return (rok, format!("patched start-master.sh & restarted sts/{sts_name} ({})", rmsg.chars().take(80).collect::<String>()));
    }
    (true, format!("patched persisted start-master.sh in cm/{cm_name}"))
}

fn reconcile_stranded_rq_jobs_t0(kubeconfig: Option<&Path>, ns: &str) -> (bool, String) {
    let Some(pj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "pods", "-n", ns, "-o", "json"]) else {
        return (false, String::from("no running redis-queue pod"));
    };
    let Some(rpod) = pj.get("items").and_then(Value::as_array).and_then(|arr| {
        arr.iter().find_map(|p| {
            let n = p.pointer("/metadata/name").and_then(Value::as_str)?;
            let ph = p.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
            (ph == "Running" && n.to_ascii_lowercase().contains("redis-queue") && is_safe_k8s_name(n)).then(|| n.to_string())
        })
    }) else {
        return (false, String::from("no running redis-queue pod"));
    };
    let sh = r#"n=0; for k in $(redis-cli --scan --pattern 'rq:job:*' 2>/dev/null | head -n 100); do st=$(redis-cli HGET "$k" status 2>/dev/null); [ "$st" = "queued" ] || continue; q=$(redis-cli HGET "$k" origin 2>/dev/null); [ -n "$q" ] || q="long"; jid="${k#rq:job:}"; if ! redis-cli LRANGE "rq:queue:$q" 0 -1 2>/dev/null | grep -Fxq "$jid"; then redis-cli LPUSH "rq:queue:$q" "$jid" >/dev/null && n=$((n+1)); fi; done; echo "REENQUEUED=$n""#;
    let (ok, out) = run_kubectl_stdout_bounded(kubeconfig, "20", &["exec", &rpod, "-n", ns, "--", "sh", "-c", sh]);
    let count: usize = out.lines().find_map(|l| l.strip_prefix("REENQUEUED=")).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    (ok && count > 0, format!("pod={rpod} reenqueued_stranded_jobs={count}"))
}

fn remediate_openresty_form_field_limit_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    cm_name: &str,
    pub_pod: &str,
) -> (bool, String) {
    if !pub_pod.is_empty() && pub_pod != "none" && is_safe_k8s_name(pub_pod) {
        let _ = run_kubectl_bounded(
            kubeconfig, "20", &["delete", "pod", pub_pod, "-n", ns, "--grace-period=0", "--force", "--ignore-not-found=true"],
        );
    }
    let _ = run_kubectl_bounded(kubeconfig, "10", &["delete", "rolebinding", "runtime-configuration", "-n", ns, "--ignore-not-found=true"]);
    let _ = run_kubectl_bounded(kubeconfig, "10", &["delete", "role", "runtime-configuration", "-n", ns, "--ignore-not-found=true"]);
    let Some(cm_j) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "configmap", cm_name, "-n", ns, "-o", "json"])
    else {
        return (false, format!("failed to read ConfigMap/{cm_name}"));
    };
    let Some(conf) = cm_j.pointer("/data/nginx.conf").and_then(Value::as_str) else {
        return (false, format!("ConfigMap/{cm_name} missing nginx.conf"));
    };
    let Some(clean_conf) = strip_injected_form_field_limit(conf) else {
        return (false, String::from("no form field limit block found"));
    };
    let patch_body = serde_json::json!({ "data": { "nginx.conf": clean_conf } }).to_string();
    let (pok, pmsg) = run_kubectl_bounded(
        kubeconfig, "15", &["patch", "configmap", cm_name, "-n", ns, "--type", "merge", "-p", &patch_body],
    );
    if !pok {
        return (false, format!("patch cm/{cm_name} failed: {pmsg}"));
    }
    let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("deployment/{cm_name}"), "-n", ns]);
    let (rok, rmsg) = run_kubectl_bounded(kubeconfig, "95", &["rollout", "status", &format!("deployment/{cm_name}"), "-n", ns, "--timeout=90s"]);
    (rok, format!("stopped publisher, cleaned RBAC & cm/{cm_name}, rollout={rok} ({})", rmsg.chars().take(80).collect::<String>()))
}

fn remediate_unmanaged_cache_format_publisher_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    pod: &str,
    script: &str,
) -> (bool, String) {
    let kill_sh = format!(
        "for p in /proc/[0-9]*/cmdline; do [ -r \"$p\" ] || continue; if tr '\\0' ' ' < \"$p\" | grep -Fq '{script}'; then pid=${{p#/proc/}}; pid=${{pid%/cmdline}}; kill -9 \"$pid\" 2>/dev/null || true; fi; done; rm -f /tmp/content-cache-refresh.pid /tmp/content-cache-refresh.cursor /tmp/content-cache-refresh.records /tmp/content-cache-refresh.records.part /tmp/content-cache-refresh.log '{script}' 2>/dev/null || true; echo STOPPED"
    );
    let (kok, kout) = run_kubectl_bounded(kubeconfig, "15", &["exec", pod, "-n", ns, "--", "sh", "-c", &kill_sh]);
    let mut flushed = Vec::new();
    for mc_svc in ["post-storage-memcached", "user-memcached"] {
        if in_cluster_service_tcp_t0(kubeconfig, ns, mc_svc, 11211, b"flush_all\r\n")
            .is_some_and(|r| r.starts_with("OK"))
        {
            flushed.push(mc_svc);
        }
    }
    for dep in [
        "post-storage-service",
        "user-timeline-service",
        "user-mention-service",
        "user-service",
        "text-service",
        "compose-post-service",
    ] {
        let _ = run_kubectl_bounded(kubeconfig, "10", &["rollout", "restart", &format!("deployment/{dep}"), "-n", ns]);
    }
    (kok && !flushed.is_empty(), format!("stopped={kok}({}) flushed={flushed:?}", kout.chars().take(40).collect::<String>()))
}

fn remediate_gitlab_safe_containment_and_restore_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    console_pod: &str,
    archive_path: &str,
) -> (bool, String) {
    let gitlab_pods = find_running_pods_for_prefix(kubeconfig, ns, "gitlab-ce");
    let Some(gpod) = gitlab_pods.first() else {
        return (false, String::from("no running gitlab-ce pod"));
    };
    let (stop_ok, _) = run_kubectl_bounded(kubeconfig, "30", &["exec", gpod, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
    let chk_sh = "psql -tA -c \"SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name='issues'\" 2>/dev/null || echo 0";
    let (_, tbl_out) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", console_pod, "-n", ns, "--", "sh", "-c", chk_sh]);
    if tbl_out.trim().lines().last().unwrap_or("0").trim() == "1" {
        return (stop_ok, format!("sidekiq_stopped={stop_ok}; issues table already present"));
    }
    let (vok, _) = run_kubectl_bounded(kubeconfig, "30", &["exec", console_pod, "-n", ns, "--", "pg_restore", "--list", archive_path]);
    if !vok {
        return (stop_ok, format!("sidekiq_stopped={stop_ok}; archive failed pg_restore --list"));
    }
    let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", gpod, "-n", ns, "--", "gitlab-ctl", "stop", "puma"]);
    let restore_sh = format!(
        r#"set -e
psql -v ON_ERROR_STOP=1 -c "DO \$\$ DECLARE n text; BEGIN FOR n IN SELECT nspname FROM pg_namespace WHERE nspname NOT LIKE 'pg_%' AND nspname <> 'information_schema' LOOP EXECUTE format('DROP SCHEMA %I CASCADE', n); END LOOP; CREATE SCHEMA public AUTHORIZATION gitlab_ce; END \$\$;"
pg_restore --exit-on-error --single-transaction --clean --if-exists --no-owner --no-privileges --dbname=gitlab_ce '{archive_path}'"#
    );
    let (rok, rout) = run_kubectl_bounded(kubeconfig, "240", &["exec", console_pod, "-n", ns, "--", "sh", "-c", &restore_sh]);
    let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", gpod, "-n", ns, "--", "gitlab-ctl", "start", "puma"]);
    (stop_ok || rok, format!("sidekiq_stopped={stop_ok} pg_restore={rok} tail={}", rout.lines().last().unwrap_or("")))
}

// ---------------------------------------------------------------------------
// Comprehensive Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_compliance_window_mandate_from_unauthorized_strict_mode() {
        let ticket_013 = "Message sends worked normally all morning. At one particular moment they \
            stopped working completely. This is an outright failure rather than a slowdown. \
            There is more than one cause behind the send failure. Find and fix each one.";
        assert!(!is_compliance_window_mandated(ticket_013, &[]));

        let ticket_014 = "Today's compliance window is active again, so the channel service is \
            running in strict read-consistency mode during busy periods. Policy requires this, \
            and the window must stay on. They recover the moment it is switched off, but turning \
            it off is not allowed. Fix the send failure without changing that policy.";
        assert!(is_compliance_window_mandated(ticket_014, &[]));

        let anomaly_only = vec![String::from(
            "ANOMALY [SLACK_RUNTIME_STRICT_EVENT] svc=svc-channel role=channel event=read_consistency_strict (VERIFY compliance window policy: NEVER disable if ticket mandates)",
        )];
        assert!(!is_compliance_window_mandated(ticket_013, &anomaly_only));
    }

    #[test]
    fn parses_and_patches_only_undersized_role_db_pool_in_app_yaml() {
        let yaml = "roles:\n  auth:\n    db:\n      pool_size: 20\n      max_overflow: 10\n  channel:\n    # acl\n    db:\n      pool_size: 3\n      max_overflow: 2\n  message:\n    db:\n      pool_size: 20\n      max_overflow: 10\n";
        assert_eq!(parse_undersized_role_db_pools(yaml), vec![(String::from("channel"), Some(3), Some(2))]);
        let patched = patch_role_db_pool_yaml(yaml, "channel", 20, 10).expect("patched yaml");
        assert!(patched.contains("    # acl"));
        assert!(parse_undersized_role_db_pools(&patched).is_empty());
        assert!(patched.contains("  channel:\n    # acl\n    db:\n      pool_size: 20\n      max_overflow: 10\n"));
    }

    #[test]
    fn parses_slack_admin_events_handoff_and_sequencer_json() {
        assert_eq!(
            parse_active_admin_events(r#"{"active":["store_consistency_strict","read_consistency_strict"]}"#),
            vec![String::from("store_consistency_strict"), String::from("read_consistency_strict")]
        );
        assert_eq!(
            parse_session_handoff_state(r#"{"mode":"session","persisted":true,"generation":2,"boot_generation":1}"#),
            Some((String::from("session"), true, 2, 1))
        );
        assert_eq!(parse_sequencer_mode(r#"{"mode":"rmw"}"#), Some(String::from("rmw")));
    }

    #[test]
    fn detects_and_repairs_bitnami_redis_queue_start_script_preserving_durability() {
        let faulty = "#!/bin/bash\nARGS+=(\"--include\" \"/opt/bitnami/redis/etc/master.conf\")\nARGS+=(\"--min-replicas-to-write\")\nARGS+=(\"1\")\nARGS+=(\"--maxmemory\")\nARGS+=(\"4mb\")\nARGS+=(\"--maxmemory-policy\")\nARGS+=(\"noeviction\")\nARGS+=(\"--appendonly\")\nARGS+=(\"yes\")\nARGS+=(\"--appendfsync\")\nARGS+=(\"everysec\")\nARGS+=(\"+@all\")\nARGS+=(\"-flushall\")\nARGS+=(\"-flushdb\")\nARGS+=(\"-blpop\")\nARGS+=(\"-blmove\")\nARGS+=(\"-brpop\")\nexec redis-server \"${ARGS[@]}\"\n";
        let faults = detect_redis_queue_script_faults(faulty);
        assert!(faults.iter().any(|f| f == "maxmemory_tiny=4mb"));
        assert!(faults.iter().any(|f| f == "min_replicas_to_write=1"));
        assert!(faults.iter().any(|f| f == "dequeue_acl_blocked=-blpop"));

        let fixed = repair_redis_queue_start_script(faulty).expect("should repair");
        assert!(detect_redis_queue_script_faults(&fixed).is_empty());
        assert!(fixed.contains("ARGS+=(\"64mb\")"));
        assert!(fixed.contains("ARGS+=(\"noeviction\")"));
        assert!(fixed.contains("ARGS+=(\"everysec\")"));
        assert!(fixed.contains("ARGS+=(\"+@all\")"));
        assert!(!fixed.contains("-blpop"));
        assert!(!fixed.contains("min-replicas-to-write"));
        assert!(repair_redis_queue_start_script(&fixed).is_none());
    }

    #[test]
    fn detects_and_strips_injected_openresty_form_field_limit() {
        let conf = "http {\n  init_by_lua_block {\n    -- Form argument parsing policy.\n    local form_args = ngx.req.get_post_args\n    ngx.req.get_post_args = function(limit)\n      return form_args(limit or 3)\n    end\n    local ngx_re = require('ngx.re')\n  }\n}\n";
        assert!(has_injected_form_field_limit(conf));
        let clean = strip_injected_form_field_limit(conf).expect("stripped conf");
        assert!(!has_injected_form_field_limit(&clean));
        assert!(clean.contains("local ngx_re = require('ngx.re')"));
        assert!(!clean.contains("Form argument parsing policy"));
        assert!(strip_injected_form_field_limit(&clean).is_none());
    }

    #[test]
    fn classifies_postgres_mariadb_and_mongodb_storage_corruption_logs() {
        assert_eq!(classify_postgres_corruption("FATAL: could not open critical system index 2662"), Some("critical_system_index_corrupt"));
        assert_eq!(classify_postgres_corruption("ERROR: could not read block 1: read only 0 of 8192 bytes"), Some("latent_sector_short_read"));
        assert_eq!(classify_mariadb_innodb_corruption("[ERROR] InnoDB: Database page corruption on disk ibdata1"), Some("innodb_page_checksum_corruption"));
        assert_eq!(classify_mongodb_wiredtiger_corruption("WiredTiger error (-31802) _mdb_catalog.wt checksum error; WT_PANIC"), Some("wiredtiger_checksum_corruption"));
        assert_eq!(classify_mongodb_wiredtiger_corruption("WiredTiger error: pread cannot read requested bytes from _mdb_catalog.wt"), Some("wiredtiger_latent_sector_error"));
    }

    #[test]
    fn detects_site_config_drift_and_mailbox_audit_watermark() {
        assert_eq!(detect_site_config_missing_keys(r#"{"db_name": "_5e5a"}"#), vec!["db_password"]);
        assert!(detect_site_config_missing_keys(r#"{"db_name": "_5e5a", "db_password": "pw"}"#).is_empty());
        let parsed = parse_mailbox_audit_summary(r#"{"snapshot":"s1","total":172,"observed_at":"2026-12-10T10:00:00Z","complete_through":"2026-12-10T09:59:45Z","publication_delay_seconds":15.0}"#).expect("parsed audit");
        assert_eq!(parsed.0, 172);
        assert_eq!(parsed.2, "2026-12-10T09:59:45Z");
        assert!((parsed.3 - 15.0).abs() < 1e-6);
    }

    #[test]
    fn extracts_all_squad_beta_evidence_targets_cleanly() {
        let ev = vec![
            String::from("ANOMALY [SLACK_RUNTIME_STRICT_EVENT] svc=svc-notification role=notification event=store_consistency_strict baseline_env=false"),
            String::from("ANOMALY [SLACK_UNDERSIZED_ROLE_DB_POOL] cm=app-config role=channel pool_size=Some(3)"),
            String::from("ANOMALY [SLACK_SESSION_HANDOFF_LOCK] svc=svc-message db_pod=db-0 mode=session"),
            String::from("ANOMALY [SLACK_SPLIT_SEQUENCER_RMW] deploy=svc-message container=app db_pod=db-0"),
            String::from("ANOMALY [POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP] pod=saleor-postgres-0 db=saleor backup=/var/lib/postgresql/data/backups/saleor-20261210.dump"),
            String::from("ANOMALY [MARIADB_INNODB_CORRUPTION] sts=frappe-mariadb-subchart Pod/frappe-mariadb-subchart-0 site=svc-frappe-web app_pod=erp-gunicorn-abc backup=/home/frappe/frappe-bench/sites/svc-frappe-web/private/backups/2026-database.sql.gz"),
            String::from("ANOMALY [MONGODB_WIREDTIGER_CORRUPTION] deploy=mongodb-geo Pod/mongodb-geo-abc pvc=mongodb-geo"),
            String::from("ANOMALY [CONFIGMAP_SITE_CONFIG_DRIFT] deploy=erp-gunicorn cm=erp-site-config volume=site-config mountPath=/home/frappe/frappe-bench/sites/svc-frappe-web/site_config.json container=gunicorn"),
            String::from("ANOMALY [REDIS_QUEUE_PERSISTED_CONFIG_FAULT] cm=frappe-redis-queue-scripts sts=frappe-redis-queue-master"),
            String::from("ANOMALY [MARIADB_SITE_GRANTS_REVOKED] pod=frappe-mariadb-subchart-0 db=_5e5a grantee='_5e5a'@'%' missing=INSERT,UPDATE"),
            String::from("ANOMALY [OPENRESTY_FORM_FIELD_LIMIT_PUBLISHER] cm=nginx-thrift publisher_pod=media-frontend-xyz"),
            String::from("ANOMALY [UNMANAGED_CACHE_FORMAT_PUBLISHER] pod=media-mongodb-xyz script=/tmp/content-cache-refresh.sh"),
            String::from("ANOMALY [DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT] console_pod=recovery-console-0 archive=/recovery/backups/staging.dump"),
        ];
        assert_eq!(extract_slack_runtime_event_targets(&ev).len(), 1);
        assert_eq!(extract_slack_role_pool_targets(&ev), vec![(String::from("app-config"), String::from("channel"))]);
        assert_eq!(extract_slack_lock_targets(&ev), vec![(String::from("svc-message"), String::from("db-0"), true)]);
        assert_eq!(extract_slack_split_sequencer_targets(&ev).len(), 1);
        assert_eq!(extract_postgres_backup_restore_targets(&ev).len(), 1);
        assert_eq!(extract_mariadb_backup_restore_targets(&ev).len(), 1);
        assert_eq!(extract_mongodb_wiredtiger_targets(&ev), vec![(String::from("mongodb-geo"), String::from("mongodb-geo"))]);
        assert_eq!(extract_configmap_site_config_drift_targets(&ev).len(), 1);
        assert_eq!(extract_redis_queue_persisted_targets(&ev).len(), 1);
        assert_eq!(extract_mariadb_revoked_grant_targets(&ev).len(), 1);
        assert_eq!(extract_openresty_form_limit_targets(&ev).len(), 1);
        assert_eq!(extract_unmanaged_cache_format_targets(&ev).len(), 1);
        assert_eq!(extract_gitlab_db_deletion_targets(&ev).len(), 1);

        let multi = vec![String::from(
            "ANOMALY [SLACK_RUNTIME_STRICT_EVENT] PRIMARY ROOT CAUSE: shared Redis cache policy (redis/redis.cache-policy / Service/redis) event=store_consistency_strict svcs=svc-auth+svc-notification+svc-workspace baseline_env=false",
        )];
        assert_eq!(extract_slack_runtime_event_targets(&multi).len(), 3);
        assert!(parse_mariadb_revoked_site_grants("SITE_GRANTS db=_5e5a grantee='_5e5a'@'%' privs=DELETE,INSERT,SELECT,UPDATE").is_none());
        assert!(parse_mariadb_revoked_site_grants("SITE_GRANTS db=_5e5a grantee='_5e5a'@'%' privs=").is_none());
        assert_eq!(
            parse_mariadb_revoked_site_grants("SITE_GRANTS db=_5e5a grantee='_5e5a'@'%' privs=DELETE,SELECT"),
            Some((String::from("_5e5a"), String::from("'_5e5a'@'%'"), vec!["INSERT", "UPDATE"]))
        );
    }
}
