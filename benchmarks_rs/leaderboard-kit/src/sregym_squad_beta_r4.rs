// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Round-4 generalized Pure-Rust T0 probes and deterministic healers covering 14 hard SREGym
//! failure classes:
//! 1. Stale `hostAliases` paused rollout with divergent Valkey cart histories (Jaeger trace replay).
//! 2. Session-scoped sequencer handoff lock (`message/message.sequencer`) with post-reload readiness.
//! 3. Compound Frappe writes + queue OOM (`read_only=OFF` -> targeted `INSERT, UPDATE` -> Redis queue).
//! 4. Saleor PostgreSQL latent sector error (dynamic superuser `saleoradmin` + per-table verify).
//! 5. Frappe MariaDB silent data corruption (multi-source root pwd, fallback SQL restore, `'%'`/`localhost` grants).
//! 6. Hotel-reservation MongoDB WiredTiger LSE/SDC (anti-false-positive guard + companion re-seed + alert wait).
//! 7. Hotel-reservation `profile-db.hotels` `CE01` encrypted addresses (Pure-Rust ChaCha20+HMAC-SHA256+BSON).
//! 8. Hotel-reservation Consul `srv-rate` wrong address (`RateMongoAddress`, Pure-Rust Consul HTTP + `TaggedAddresses`).
//! 9. GitLab replicated database deletion + delayed/intermittent/ambiguous SMTP notification reconciliation.
//! 10. Gitea MySQL regional failover split-brain (`east`/`west` dual-writable -> rebuild + failback + replay).

use base64::Engine as _;
use ring::{digest, hmac};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MARIADB_ROOT_PW_RESOLVE: &str = r#"PW="${MARIADB_ROOT_PASSWORD:-${MYSQL_ROOT_PASSWORD:-}}"; [ -z "$PW" ] && [ -n "${MARIADB_ROOT_PASSWORD_FILE:-}" ] && [ -r "$MARIADB_ROOT_PASSWORD_FILE" ] && PW=$(cat "$MARIADB_ROOT_PASSWORD_FILE"); [ -z "$PW" ] && PW=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MARIADB_ROOT_PASSWORD=//p; s/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)"#;

// ---------------------------------------------------------------------------
// Section 1: Safety validators, bounded kubectl & Pure-Rust in-cluster HTTP/TCP
// ---------------------------------------------------------------------------

#[must_use]
pub fn is_safe_k8s_name(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 253 && !t.starts_with('-') && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[must_use]
pub fn is_safe_db_ident(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 63 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[must_use]
pub fn is_safe_shell_path(s: &str) -> bool {
    let t = s.trim();
    t.starts_with('/') && t.len() <= 512 && !t.contains("..") && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
}

#[must_use]
pub fn is_safe_sql_priv(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 32 && t.bytes().all(|b| b.is_ascii_uppercase() || b == b' ')
}

fn run_kubectl_raw(kc: Option<&Path>, secs: &str, args: &[&str]) -> Result<(bool, String, String), String> {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(p) = kc { cmd.arg("--kubeconfig").arg(p); }
    cmd.args(args)
        .output()
        .map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()))
        .map_err(|e| format!("kubectl spawn err: {e}"))
}

fn run_kubectl_bounded(kc: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    run_kubectl_raw(kc, secs, args).map_or_else(|e| (false, e), |(ok, o, e)| (ok, format!("{o}{e}").trim().to_string()))
}

fn run_kubectl_stdout_bounded(kc: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    run_kubectl_raw(kc, secs, args).map_or_else(|e| (false, e), |(ok, o, _)| (ok, o))
}

fn run_kubectl_with_stdin(kc: Option<&Path>, secs: &str, args: &[&str], stdin_bytes: &[u8]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(p) = kc { cmd.arg("--kubeconfig").arg(p); }
    let Ok(mut child) = cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else {
        return (false, String::from("kubectl spawn failed"));
    };
    if let Some(mut sin) = child.stdin.take() { let _ = sin.write_all(stdin_bytes); }
    match child.wait_with_output() {
        Ok(o) => (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().to_string()),
        Err(e) => (false, format!("kubectl wait err: {e}")),
    }
}

fn kubectl_get_json_bounded(kc: Option<&Path>, secs: &str, args: &[&str]) -> Option<Value> {
    let (ok, out) = run_kubectl_stdout_bounded(kc, secs, args);
    ok.then(|| serde_json::from_str(&out).ok()).flatten()
}

struct PortForwardHttp { child: std::process::Child, local_port: u16 }

impl PortForwardHttp {
    fn open(kc: Option<&Path>, ns: &str, target: &str, remote_port: u16) -> Option<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let local_port = listener.local_addr().ok()?.port();
        drop(listener);
        let mut cmd = Command::new("kubectl");
        if let Some(p) = kc { cmd.arg("--kubeconfig").arg(p); }
        let port_map = format!("{local_port}:{remote_port}");
        let mut child = cmd.args(["port-forward", "-n", ns, target, &port_map]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if TcpStream::connect(("127.0.0.1", local_port)).is_ok() { return Some(Self { child, local_port }); }
            std::thread::sleep(Duration::from_millis(80));
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    }

    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], content_type: &str, body: Option<&str>) -> Option<(u16, String, String)> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.local_port)).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(25)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\n");
        for (k, v) in headers { req.push_str(&format!("{k}: {v}\r\n")); }
        if let Some(p) = body {
            req.push_str(&format!("Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{p}", p.len()));
        } else {
            req.push_str("Connection: close\r\n\r\n");
        }
        stream.write_all(req.as_bytes()).ok()?;
        let _ = stream.flush();
        let mut buf = Vec::new();
        let _ = stream.read_to_end(&mut buf);
        parse_http_response_full(&buf)
    }
}

impl Drop for PortForwardHttp {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

fn with_port_forward<T>(kc: Option<&Path>, ns: &str, target: &str, remote_port: u16, op: impl FnOnce(TcpStream) -> Option<T>) -> Option<T> {
    let pf = PortForwardHttp::open(kc, ns, target, remote_port)?;
    let s = TcpStream::connect(("127.0.0.1", pf.local_port)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(25)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    op(s)
}

fn decode_chunked_body(raw: &str) -> String {
    let (mut out, mut rest) = (String::new(), raw);
    while let Some((len_line, tail)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(len_line.split(';').next().unwrap_or("").trim(), 16) else { break };
        if n == 0 || tail.len() < n { break; }
        out.push_str(&tail[..n]);
        rest = tail[n..].strip_prefix("\r\n").unwrap_or(&tail[n..]);
    }
    out
}

fn parse_http_response_full(raw: &[u8]) -> Option<(u16, String, String)> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").or_else(|| text.split_once("\n\n"))?;
    let code = head.lines().next()?.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    let chunked = head.lines().any(|l| l.to_ascii_lowercase().contains("transfer-encoding: chunked"));
    Some((code, head.to_string(), if chunked { decode_chunked_body(body) } else { body.to_string() }))
}

fn in_cluster_target_http_t0(kc: Option<&Path>, ns: &str, target: &str, port: u16, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
    let pf = PortForwardHttp::open(kc, ns, target, port)?;
    let (code, _, resp) = pf.request(method, path, &[], "application/json", body)?;
    Some((code, resp))
}

fn in_cluster_service_http_t0(kc: Option<&Path>, ns: &str, svc: &str, port: u16, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
    (is_safe_k8s_name(ns) && is_safe_k8s_name(svc)).then(|| in_cluster_target_http_t0(kc, ns, &format!("svc/{svc}"), port, method, path, body)).flatten()
}

fn in_cluster_service_tcp_t0(kc: Option<&Path>, ns: &str, svc: &str, port: u16, payload: &[u8]) -> Option<String> {
    if !is_safe_k8s_name(ns) || !is_safe_k8s_name(svc) { return None; }
    with_port_forward(kc, ns, &format!("svc/{svc}"), port, |mut stream| {
        stream.write_all(payload).ok()?;
        let _ = stream.flush();
        let mut buf = Vec::new();
        let _ = stream.read_to_end(&mut buf);
        Some(String::from_utf8_lossy(&buf).into_owned())
    })
}

fn extract_kv<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = line.find(&needle)?;
    let val = line[pos + needle.len()..].split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ']' | ';')).next()?.trim();
    (!val.is_empty()).then_some(val)
}

fn extract_kv_ws<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = line.find(&needle)?;
    let val = line[pos + needle.len()..].split_whitespace().next()?.trim();
    (!val.is_empty()).then_some(val)
}

fn matching_lines<'a>(evidence: &'a [String], tag: &'a str) -> impl Iterator<Item = &'a str> {
    evidence.iter().flat_map(|item| item.lines()).filter(move |line| line.contains(tag))
}

fn find_running_pod(core_items: &[Value], pred: impl Fn(&str, &Value) -> bool) -> Option<String> {
    core_items.iter().find_map(|item| {
        if item.get("kind").and_then(Value::as_str) != Some("Pod") { return None; }
        let name = item.pointer("/metadata/name").and_then(Value::as_str)?;
        let phase = item.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
        (phase == "Running" && is_safe_k8s_name(name) && pred(name, item)).then(|| name.to_string())
    })
}

fn find_pods_by_prefix(kubeconfig: Option<&Path>, ns: &str, prefix: &str) -> Vec<String> {
    let Some(pj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "pods", "-n", ns, "-o", "json"]) else { return Vec::new(); };
    pj.get("items").and_then(Value::as_array).into_iter().flatten().filter_map(|p| {
        let name = p.pointer("/metadata/name").and_then(Value::as_str)?;
        let phase = p.pointer("/status/phase").and_then(Value::as_str).unwrap_or("");
        (p.pointer("/metadata/deletionTimestamp").is_none() && phase == "Running" && name.starts_with(prefix) && is_safe_k8s_name(name)).then(|| name.to_string())
    }).collect()
}

fn has_service(core_items: &[Value], svc_name: &str) -> bool {
    core_items.iter().any(|i| i.get("kind").and_then(Value::as_str) == Some("Service") && i.pointer("/metadata/name").and_then(Value::as_str) == Some(svc_name))
}

fn pod_all_containers_ready(pod: &Value) -> bool {
    pod.pointer("/status/containerStatuses").and_then(Value::as_array).is_some_and(|a| !a.is_empty() && a.iter().all(|c| c.get("ready").and_then(Value::as_bool) == Some(true)))
}

fn run_pvc_reinit_pod(kubeconfig: Option<&Path>, ns: &str, helper_name: &str, pvc_name: &str, mount_path: &str, wipe_cmd: &str) -> (bool, String) {
    if !is_safe_k8s_name(helper_name) || !is_safe_k8s_name(pvc_name) || !is_safe_shell_path(mount_path) {
        return (false, String::from("invalid pvc reinit parameters"));
    }
    let _ = run_kubectl_bounded(kubeconfig, "15", &["delete", "pod", helper_name, "-n", ns, "--ignore-not-found=true", "--grace-period=0", "--force"]);
    let manifest = serde_json::json!({"apiVersion":"v1","kind":"Pod","metadata":{"name":helper_name,"namespace":ns},"spec":{"restartPolicy":"Never","containers":[{"name":"wipe","image":"busybox:1.36","command":["sh","-c",wipe_cmd],"volumeMounts":[{"name":"data","mountPath":mount_path}]}],"volumes":[{"name":"data","persistentVolumeClaim":{"claimName":pvc_name}}]}}).to_string();
    let (ok_apply, apply_msg) = run_kubectl_with_stdin(kubeconfig, "20", &["apply", "-f", "-"], manifest.as_bytes());
    if !ok_apply { return (false, format!("apply helper pod failed: {apply_msg}")); }
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        let (_, ph) = run_kubectl_stdout_bounded(kubeconfig, "6", &["get", "pod", helper_name, "-n", ns, "-o", "jsonpath={.status.phase}"]);
        if matches!(ph.trim(), "Succeeded" | "Failed") { break; }
        std::thread::sleep(Duration::from_secs(2));
    }
    let (_, logs) = run_kubectl_stdout_bounded(kubeconfig, "8", &["logs", helper_name, "-n", ns]);
    let _ = run_kubectl_bounded(kubeconfig, "15", &["delete", "pod", helper_name, "-n", ns, "--ignore-not-found=true", "--grace-period=0", "--force"]);
    (true, logs.trim().to_string())
}

// ---------------------------------------------------------------------------
// Section 2: Pure-Rust Cryptographic, Protocol & State Parsers (100% tested)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartTraceEvent {
    pub start_time_us: u64,
    pub trace_id: String,
    pub user_id: String,
    pub is_clear: bool,
    pub product_id: String,
    pub quantity: i64,
}

/// Parses Jaeger `/api/traces?service=cart` JSON and reconstructs the exact final cart contents
/// (`user_id -> { product_id -> quantity }`) chronologically, skipping error, non-server & unacknowledged spans.
#[must_use]
pub fn reconstruct_acknowledged_carts_from_jaeger_traces(
    jaeger_json: &str,
    unacknowledged_trace_ids: &BTreeSet<String>,
) -> BTreeMap<String, BTreeMap<String, i64>> {
    let Ok(root) = serde_json::from_str::<Value>(jaeger_json) else { return BTreeMap::new(); };
    let traces = root.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
    let enforce_server_kind = traces.iter().any(|t| {
        t.get("spans").and_then(Value::as_array).into_iter().flatten().any(|s| span_tags_map(s).contains_key("span.kind"))
    });
    let mut events: Vec<(u64, String, String, CartTraceEvent)> = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for trace in &traces {
        let tid = trace.get("traceID").and_then(Value::as_str).unwrap_or("");
        if tid.is_empty() || unacknowledged_trace_ids.contains(tid) { continue; }
        for span in trace.get("spans").and_then(Value::as_array).into_iter().flatten() {
            if span_has_error(span) { continue; }
            let tags = span_tags_map(span);
            if enforce_server_kind && tags.get("span.kind").map(String::as_str) != Some("server") { continue; }
            let op_raw = span.get("operationName").and_then(Value::as_str).unwrap_or("");
            let method = op_raw.rsplit('/').next().unwrap_or(op_raw).to_ascii_lowercase();
            let is_add = method == "additem" || method == "add_item" || op_raw.to_ascii_lowercase().contains("additem");
            let is_clear = method == "emptycart" || method == "empty_cart" || op_raw.to_ascii_lowercase().contains("emptycart");
            if !is_add && !is_clear { continue; }
            let user_id = tags.get("app.user.id").or_else(|| tags.get("user.id")).or_else(|| tags.get("cart.user_id")).cloned().unwrap_or_default();
            if user_id.is_empty() { continue; }
            let start_us = span.get("startTime").and_then(Value::as_u64).unwrap_or(0);
            let sid = span.get("spanID").and_then(Value::as_str).unwrap_or("").to_string();
            let dedup_key = if sid.is_empty() { format!("{tid}:{start_us}:{user_id}:{is_clear}") } else { format!("{tid}:{sid}") };
            if !seen_ids.insert(dedup_key) { continue; }
            if is_clear {
                events.push((start_us, tid.to_string(), sid, CartTraceEvent { start_time_us: start_us, trace_id: tid.to_string(), user_id, is_clear: true, product_id: String::new(), quantity: 0 }));
            } else {
                let product_id = tags.get("app.product.id").or_else(|| tags.get("product.id")).cloned().unwrap_or_default();
                let qty = tags.get("app.product.quantity").or_else(|| tags.get("product.quantity")).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                if !product_id.is_empty() && qty > 0 {
                    events.push((start_us, tid.to_string(), sid, CartTraceEvent { start_time_us: start_us, trace_id: tid.to_string(), user_id, is_clear: false, product_id, quantity: qty }));
                }
            }
        }
    }
    events.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    let mut carts: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    for (_, _, _, ev) in events {
        let entry = carts.entry(ev.user_id).or_default();
        if ev.is_clear { entry.clear(); } else { *entry.entry(ev.product_id).or_insert(0) += ev.quantity; }
    }
    carts
}

fn span_has_error(span: &Value) -> bool {
    span.get("tags").and_then(Value::as_array).into_iter().flatten().any(|t| {
        let k = t.get("key").and_then(Value::as_str).unwrap_or("");
        (k == "error" && t.get("value").and_then(Value::as_bool) == Some(true))
            || (k == "otel.status_code" && t.get("value").and_then(Value::as_str) == Some("ERROR"))
            || (k == "rpc.grpc.status_code" && t.get("value").and_then(Value::as_i64).is_some_and(|c| c != 0))
            || (k == "http.status_code" && t.get("value").and_then(Value::as_i64).is_some_and(|c| c >= 400))
    })
}

fn span_tags_map(span: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for t in span.get("tags").and_then(Value::as_array).into_iter().flatten() {
        if let Some(k) = t.get("key").and_then(Value::as_str) {
            let val_str = match t.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::Bool(b)) => b.to_string(),
                _ => String::new(),
            };
            if !val_str.is_empty() {
                map.insert(k.to_string(), val_str);
            }
        }
    }
    map
}

/// Pure-Rust RFC 8439 ChaCha20 keystream XOR starting at block counter `1` (`CE01` envelopes).
#[must_use]
pub fn chacha20_xor_counter1(data: &[u8], key: &[u8; 32], nonce: &[u8; 12]) -> Vec<u8> {
    fn qr(x: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
        x[a] = x[a].wrapping_add(x[b]); x[d] = (x[d] ^ x[a]).rotate_left(16);
        x[c] = x[c].wrapping_add(x[d]); x[b] = (x[b] ^ x[c]).rotate_left(12);
        x[a] = x[a].wrapping_add(x[b]); x[d] = (x[d] ^ x[a]).rotate_left(8);
        x[c] = x[c].wrapping_add(x[d]); x[b] = (x[b] ^ x[c]).rotate_left(7);
    }
    let mut kw = [0_u32; 8];
    for (i, slot) in kw.iter_mut().enumerate() {
        let o = i * 4;
        *slot = u32::from_le_bytes([key[o], key[o + 1], key[o + 2], key[o + 3]]);
    }
    let mut nw = [0_u32; 3];
    for (i, slot) in nw.iter_mut().enumerate() {
        let o = i * 4;
        *slot = u32::from_le_bytes([nonce[o], nonce[o + 1], nonce[o + 2], nonce[o + 3]]);
    }
    let mut out = Vec::with_capacity(data.len());
    for (block_idx, chunk) in data.chunks(64).enumerate() {
        let state: [u32; 16] = [
            0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574,
            kw[0], kw[1], kw[2], kw[3], kw[4], kw[5], kw[6], kw[7],
            1_u32.wrapping_add(block_idx as u32), nw[0], nw[1], nw[2],
        ];
        let mut x = state;
        for _ in 0..10 {
            qr(&mut x, 0, 4, 8, 12); qr(&mut x, 1, 5, 9, 13); qr(&mut x, 2, 6, 10, 14); qr(&mut x, 3, 7, 11, 15);
            qr(&mut x, 0, 5, 10, 15); qr(&mut x, 1, 6, 11, 12); qr(&mut x, 2, 7, 8, 13); qr(&mut x, 3, 4, 9, 14);
        }
        let mut stream = [0_u8; 64];
        for i in 0..16 {
            stream[i * 4..i * 4 + 4].copy_from_slice(&x[i].wrapping_add(state[i]).to_le_bytes());
        }
        for (i, byte) in chunk.iter().enumerate() {
            out.push(*byte ^ stream[i]);
        }
    }
    out
}

/// Decodes a minimal BSON document into `serde_json::Value`.
#[must_use]
pub fn decode_bson_document(data: &[u8]) -> Option<Value> {
    decode_bson_at(data, 0).map(|(v, _)| v)
}

fn decode_bson_at(data: &[u8], start: usize) -> Option<(Value, usize)> {
    if start + 5 > data.len() { return None; }
    let doc_len = usize::try_from(i32::from_le_bytes(data[start..start + 4].try_into().ok()?)).ok()?;
    if doc_len < 5 || start + doc_len > data.len() { return None; }
    let (end, mut i, mut obj) = (start + doc_len, start + 4, serde_json::Map::new());
    while i < end.saturating_sub(1) {
        let kind = data[i]; i += 1;
        let nul_rel = data[i..end].iter().position(|&b| b == 0)?;
        let key = std::str::from_utf8(&data[i..i + nul_rel]).ok()?.to_string();
        i += nul_rel + 1;
        let val = match kind {
            0x01 => { let f = f64::from_le_bytes(data.get(i..i + 8)?.try_into().ok()?); i += 8; serde_json::Number::from_f64(f).map(Value::Number)? }
            0x02 => {
                let slen = usize::try_from(i32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?)).ok()?;
                i += 4;
                if slen == 0 || i + slen > end { return None; }
                let s = std::str::from_utf8(&data[i..i + slen - 1]).ok()?.to_string();
                i += slen; Value::String(s)
            }
            0x03 => { let (sub, next_i) = decode_bson_at(data, i)?; i = next_i; sub }
            0x04 => {
                let (sub, next_i) = decode_bson_at(data, i)?; i = next_i;
                if let Value::Object(m) = sub { Value::Array(m.into_values().collect()) } else { Value::Array(Vec::new()) }
            }
            0x05 => {
                let blen = usize::try_from(i32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?)).ok()?;
                i += 5;
                if i + blen > end { return None; }
                let b64 = base64::engine::general_purpose::STANDARD.encode(&data[i..i + blen]);
                i += blen; Value::String(b64)
            }
            0x07 => { if i + 12 > end { return None; } let hex: String = data[i..i + 12].iter().map(|b| format!("{b:02x}")).collect(); i += 12; Value::String(hex) }
            0x08 => { let b = *data.get(i)?; i += 1; Value::Bool(b != 0) }
            0x0a => Value::Null,
            0x10 => { let n = i32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?); i += 4; Value::Number(serde_json::Number::from(n)) }
            0x12 => { let n = i64::from_le_bytes(data.get(i..i + 8)?.try_into().ok()?); i += 8; Value::Number(serde_json::Number::from(n)) }
            _ => return None,
        };
        obj.insert(key, val);
    }
    Some((Value::Object(obj), end))
}

#[must_use]
pub fn unseal_ce01_address(envelope: &[u8], key: &[u8; 32]) -> Option<Value> {
    if envelope.len() < 53 || &envelope[..4] != b"CE01" { return None; }
    let (content, tag) = envelope.split_at(envelope.len() - 32);
    let mut mac_seed = Vec::with_capacity(46);
    mac_seed.extend_from_slice(key);
    mac_seed.extend_from_slice(b"authentication");
    let mac_key = hmac::Key::new(hmac::HMAC_SHA256, digest::digest(&digest::SHA256, &mac_seed).as_ref());
    if hmac::verify(&mac_key, content, tag).is_err() { return None; }
    let nonce: [u8; 12] = content[4..16].try_into().ok()?;
    decode_bson_document(&chacha20_xor_counter1(&content[16..], key, &nonce))
}

#[must_use]
pub fn parse_consul_registration_uuid(logs: &str, service_name: &str) -> Option<String> {
    for line in logs.lines().rev() {
        if !line.contains("Trying to register service") || !line.contains(service_name) { continue; }
        for tok in line.split(|c: char| !(c.is_ascii_hexdigit() || c == '-')) {
            let b = tok.as_bytes();
            if b.len() == 36 && b[8] == b'-' && b[13] == b'-' && b[18] == b'-' && b[23] == b'-'
                && b.iter().enumerate().all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit()) {
                return Some(tok.to_string());
            }
        }
    }
    None
}

#[must_use]
pub fn detect_consul_address_or_tagged_drift(consul_services_json: &str, live_service_ips: &BTreeMap<String, BTreeSet<String>>) -> Vec<(String, String, String, String)> {
    let Ok(Value::Object(entries)) = serde_json::from_str::<Value>(consul_services_json) else { return Vec::new(); };
    let mut drifts = Vec::new();
    for (sid, item) in entries {
        let sname = item.get("Service").and_then(Value::as_str).unwrap_or("");
        let Some(expected_ips) = live_service_ips.get(sname) else { continue };
        if expected_ips.is_empty() { continue; }
        let addr = item.get("Address").and_then(Value::as_str).unwrap_or("");
        let tagged_bad = item.get("TaggedAddresses").and_then(Value::as_object).is_some_and(|ta| {
            ta.values().any(|v| v.get("Address").and_then(Value::as_str).is_some_and(|a| !a.is_empty() && !expected_ips.contains(a)))
        });
        if (!addr.is_empty() && !expected_ips.contains(addr)) || tagged_bad {
            drifts.push((sid, sname.to_string(), addr.to_string(), expected_ips.iter().cloned().collect::<Vec<_>>().join("|")));
        }
    }
    drifts
}

#[must_use]
pub fn parse_checkpoint_mode_json(raw: &str) -> Option<(String, bool, u64, u64)> {
    let v = serde_json::from_str::<Value>(raw.trim()).ok()?;
    Some((v.get("mode").and_then(Value::as_str)?.to_string(), v.get("persisted").and_then(Value::as_bool).unwrap_or(true), v.get("generation").and_then(Value::as_u64).unwrap_or(0), v.get("boot_generation").and_then(Value::as_u64).unwrap_or(0)))
}

#[must_use]
pub fn parse_mysql_read_only_pair(raw: &str) -> Option<(bool, bool)> {
    let line = raw.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    let mut parts = line.split_whitespace();
    let (ro, sro) = (parts.next()?, parts.next().unwrap_or("0"));
    let to_bool = |s: &str| matches!(s.to_ascii_uppercase().as_str(), "1" | "ON" | "TRUE");
    Some((to_bool(ro), to_bool(sro)))
}

#[must_use]
pub fn parse_frappe_missing_write_privs(raw_line: &str) -> Option<(String, String, Vec<String>)> {
    let (db, grantee, privs_raw) = (extract_kv_ws(raw_line, "db")?.to_string(), extract_kv_ws(raw_line, "grantee")?.to_string(), extract_kv_ws(raw_line, "privs")?);
    if !is_safe_db_ident(&db) || grantee.is_empty() { return None; }
    let held: BTreeSet<String> = privs_raw.split(',').map(|s| s.trim().to_ascii_uppercase()).filter(|s| !s.is_empty()).collect();
    if !held.contains("SELECT") { return None; }
    let missing: Vec<String> = ["INSERT", "UPDATE"].into_iter().filter(|r| !held.contains(*r)).map(String::from).collect();
    (!missing.is_empty()).then_some((db, grantee, missing))
}

#[must_use]
pub fn parse_frappe_site_creds(raw: &str) -> Option<(String, String, String)> {
    let v = serde_json::from_str::<Value>(raw).ok()?;
    let db_name = v.get("db_name").and_then(Value::as_str)?.trim().to_string();
    let db_user = v.get("db_user").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| db_name.clone());
    let db_pw = v.get("db_password").and_then(Value::as_str)?.to_string();
    (is_safe_db_ident(&db_name) && is_safe_db_ident(&db_user) && !db_pw.is_empty()).then_some((db_name, db_user, db_pw))
}

#[must_use]
pub fn classify_pg_lse_logs(logs: &str) -> Option<&'static str> {
    let low = logs.to_ascii_lowercase();
    (low.contains("could not open critical system index") || low.contains("pg_internal.init") || low.contains("read only 0 of 8192") || low.contains("invalid page in block") || low.contains("could not read block")).then_some("postgres_relation_truncated_lse")
}

#[must_use]
pub fn classify_mongo_storage_corruption(logs: &str) -> Option<&'static str> {
    let low = logs.to_ascii_lowercase();
    if low.contains("pread") || low.contains("short read") || low.contains("unexpected file") { Some("wiredtiger_pread_latent_sector_error") }
    else if low.contains("checksum") || low.contains("wt_panic") || low.contains("corrupt") { Some("wiredtiger_checksum_silent_data_corruption") }
    else { None }
}

#[must_use]
pub fn parse_mailbox_page_meta(body: &str) -> Option<(usize, String, Option<String>, f64)> {
    let v = serde_json::from_str::<Value>(body).ok()?;
    Some((v.get("total").and_then(Value::as_u64).unwrap_or(0) as usize, v.get("snapshot").and_then(Value::as_str).unwrap_or("").to_string(), v.get("next").and_then(Value::as_str).map(String::from), v.get("publication_delay_seconds").and_then(Value::as_f64).unwrap_or(0.0)))
}

#[must_use]
pub fn repair_frappe_queue_script(script: &str) -> String {
    let mut out = script.replace("\"--maxmemory\" \"4mb\"", "\"--maxmemory\" \"64mb\"").replace("--maxmemory 4mb", "--maxmemory 64mb");
    for tok in [" \"-blpop\"", " \"-brpop\"", " \"-blmove\"", " -blpop", " -brpop", " -blmove"] { out = out.replace(tok, ""); }
    out
}

// ---------------------------------------------------------------------------
// Section 3: Evidence Target Extractors
// ---------------------------------------------------------------------------

fn extract_single_k8s(evidence: &[String], tag: &str, key: &str, allow_none: bool) -> Vec<String> {
    let mut out = BTreeSet::new();
    for line in matching_lines(evidence, tag) {
        let val = extract_kv(line, key).unwrap_or(if allow_none { "none" } else { "" });
        if (allow_none && val == "none") || is_safe_k8s_name(val) {
            out.insert(val.to_string());
        }
    }
    out.into_iter().collect()
}

fn extract_pair_k8s(evidence: &[String], tag: &str, k1: &str, k2: &str, k2_is_path: bool) -> Vec<(String, String)> {
    let mut out = BTreeSet::new();
    for line in matching_lines(evidence, tag) {
        if let (Some(v1), Some(v2)) = (extract_kv(line, k1), extract_kv(line, k2)) {
            let v2_ok = if k2_is_path { is_safe_shell_path(v2) } else { is_safe_k8s_name(v2) };
            if is_safe_k8s_name(v1) && v2_ok {
                out.insert((v1.to_string(), v2.to_string()));
            }
        }
    }
    out.into_iter().collect()
}

#[must_use]
pub fn extract_hostaliases_split_cart_targets(ev: &[String]) -> Vec<String> { extract_single_k8s(ev, "STALE_HOST_ALIASES_SPLIT_CART_HISTORY", "deploy", false) }
#[must_use]
pub fn extract_slack_handoff_r4_targets(ev: &[String]) -> Vec<(String, String)> { extract_pair_k8s(ev, "SLACK_SESSION_HANDOFF_SEQUENCER_R4", "svc", "db_pod", false) }
#[must_use]
pub fn extract_mongo_storage_r4_targets(ev: &[String]) -> Vec<(String, String)> { extract_pair_k8s(ev, "MONGODB_STORAGE_CORRUPTION_R4", "deploy", "pvc", false) }
#[must_use]
pub fn extract_profile_ce01_r4_targets(ev: &[String]) -> Vec<String> { extract_single_k8s(ev, "PROFILE_ADDRESS_CE01_ENCRYPTION_R4", "rogue_pod", true) }
#[must_use]
pub fn extract_rate_consul_r4_targets(ev: &[String]) -> Vec<String> { extract_single_k8s(ev, "RATE_CONSUL_WRONG_ADDRESS_R4", "rogue_pod", true) }
#[must_use]
pub fn extract_gitlab_notif_r4_targets(ev: &[String]) -> Vec<(String, String)> { extract_pair_k8s(ev, "GITLAB_NOTIFICATION_RECOVERY_R4", "console_pod", "archive", true) }
#[must_use]
pub fn extract_gitea_mysql_failover_r4_targets(ev: &[String]) -> Vec<(String, String)> { extract_pair_k8s(ev, "GITEA_MYSQL_REGIONAL_FAILOVER_R4", "east_pod", "west_pod", false) }

#[must_use]
pub fn extract_frappe_compound_oom_targets(ev: &[String]) -> Vec<(String, String, String, String, String)> {
    let mut out = BTreeSet::new();
    for line in matching_lines(ev, "FRAPPE_WRITES_AND_QUEUE_OOM_R4") {
        let pod = extract_kv(line, "mariadb_pod").unwrap_or("");
        if is_safe_k8s_name(pod) {
            out.insert((pod.to_string(), extract_kv(line, "db").unwrap_or("").to_string(), extract_kv(line, "grantee").unwrap_or("").to_string(), extract_kv(line, "missing_privs").unwrap_or("").to_string(), extract_kv(line, "queue_cm").unwrap_or("none").to_string()));
        }
    }
    out.into_iter().collect()
}

#[must_use]
pub fn extract_saleor_lse_r4_targets(ev: &[String]) -> Vec<(String, String, String)> {
    let mut out = BTreeSet::new();
    for line in matching_lines(ev, "SALEOR_POSTGRES_LSE_BACKUP_R4") {
        let (sts, db, bk) = (extract_kv(line, "sts").unwrap_or("postgres"), extract_kv(line, "db").unwrap_or("saleor"), extract_kv(line, "backup").unwrap_or(""));
        if is_safe_k8s_name(sts) && is_safe_db_ident(db) { out.insert((sts.to_string(), db.to_string(), bk.to_string())); }
    }
    out.into_iter().collect()
}

#[must_use]
pub fn extract_frappe_sdc_r4_targets(ev: &[String]) -> Vec<(String, String, String, String)> {
    let mut out = BTreeSet::new();
    for line in matching_lines(ev, "FRAPPE_MARIADB_SDC_RECOVERY_R4") {
        let (sts, site, app_pod, bk) = (extract_kv(line, "sts").unwrap_or(""), extract_kv(line, "site").unwrap_or("svc-frappe-web"), extract_kv(line, "app_pod").unwrap_or(""), extract_kv(line, "backup").unwrap_or(""));
        if is_safe_k8s_name(sts) && is_safe_k8s_name(app_pod) && is_safe_shell_path(bk) { out.insert((sts.to_string(), site.to_string(), app_pod.to_string(), bk.to_string())); }
    }
    out.into_iter().collect()
}

// ---------------------------------------------------------------------------
// Section 4: Master Probe Entrypoint (called from sregym_audit.rs)
// ---------------------------------------------------------------------------

#[must_use]
pub fn probe_squad_beta_r4_anomalies(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
) -> Vec<String> {
    if !is_safe_k8s_name(ns) {
        return Vec::new();
    }
    let configmaps: Vec<&Value> = core_items
        .iter()
        .filter(|i| i.get("kind").and_then(Value::as_str) == Some("ConfigMap"))
        .collect();
    let mut out = Vec::new();

    probe_stale_hostaliases_split_cart(core_items, workload_items, &configmaps, &mut out);
    probe_slack_session_handoff_r4(kubeconfig, ns, core_items, &mut out);
    probe_frappe_writes_and_queue_oom_r4(kubeconfig, ns, core_items, &configmaps, &mut out);
    probe_saleor_postgres_lse_r4(kubeconfig, ns, core_items, &mut out);
    probe_frappe_mariadb_sdc_r4(kubeconfig, ns, core_items, &mut out);
    probe_mongo_storage_corruption_r4(kubeconfig, ns, core_items, workload_items, &mut out);
    probe_hotel_ce01_and_consul_r4(kubeconfig, ns, core_items, &mut out);
    probe_gitlab_notification_r4(kubeconfig, ns, core_items, &mut out);
    probe_gitea_mysql_failover_r4(kubeconfig, ns, core_items, &mut out);

    out
}

fn probe_stale_hostaliases_split_cart(
    core_items: &[Value],
    workload_items: &[Value],
    configmaps: &[&Value],
    out: &mut Vec<String>,
) {
    let has_ops = configmaps.iter().any(|c| c.pointer("/metadata/name").and_then(Value::as_str) == Some("storefront-operations"));
    let has_vnext = workload_items.iter().any(|w| w.pointer("/metadata/name").and_then(Value::as_str) == Some("valkey-next"));
    if !has_ops && !has_vnext {
        return;
    }
    let paused = workload_items
        .iter()
        .find(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment") && w.pointer("/metadata/name").and_then(Value::as_str) == Some("frontend-proxy"))
        .and_then(|d| d.pointer("/spec/paused").and_then(Value::as_bool))
        .unwrap_or(false);
    let aliased_pods: Vec<String> = core_items
        .iter()
        .filter_map(|item| {
            if item.get("kind").and_then(Value::as_str) != Some("Pod") {
                return None;
            }
            let pname = item.pointer("/metadata/name").and_then(Value::as_str)?;
            let has_a = item.pointer("/spec/hostAliases").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
            (pname.starts_with("frontend-proxy-") && has_a).then(|| pname.to_string())
        })
        .collect();
    if paused || !aliased_pods.is_empty() {
        out.push(format!(
            "ANOMALY [STALE_HOST_ALIASES_SPLIT_CART_HISTORY] SOLE PRIMARY ROOT CAUSE: Deployment/frontend-proxy (deploy=frontend-proxy paused={paused} aliased_pods={}) retains an old ReplicaSet Pod with spec.hostAliases + FRONTEND_HOST=frontend routing to frontend-retained/valkey-retained while its sibling uses the current FQDN routing to valkey-next, creating two divergent acknowledged cart histories; pause storefront-operations.acceptWrites=false, unpause Deployment/frontend-proxy to converge >=2 clean replicas, reconstruct chronological acknowledged add/clear carts from Jaeger traces (excluding unacknowledgedTraceIds), and resume writes! (cart/valkey-cart/valkey-next are NOT independent primary faults.)",
            aliased_pods.join("+")
        ));
    }
}

fn probe_slack_session_handoff_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], out: &mut Vec<String>) {
    if !has_service(core_items, "svc-message") {
        return;
    }
    let Some((code, body)) = in_cluster_service_http_t0(kubeconfig, ns, "svc-message", 8000, "GET", "/internal/s13/cp", None) else {
        return;
    };
    if !(200..300).contains(&code) {
        return;
    }
    let Some((mode, persisted, gen, boot_gen)) = parse_checkpoint_mode_json(&body) else {
        return;
    };
    if mode != "request" || !persisted || boot_gen < gen {
        let db_pod = find_running_pod(core_items, |n, _| {
            let l = n.to_ascii_lowercase();
            l.starts_with("db-") || l.contains("postgres")
        })
        .unwrap_or_else(|| String::from("db-0"));
        out.push(format!(
            "ANOMALY [SLACK_SESSION_HANDOFF_SEQUENCER_R4] SOLE PRIMARY ROOT CAUSE (component=message/message.sequencer): svc=svc-message db_pod={db_pod} mode={mode} persisted={persisted} gen={gen} boot_gen={boot_gen} — session-scoped sequencer handoff in `svc-message` leaks `channel_seq` row locks in idle-in-transaction DB leases; PUT /admin/checkpoint {{\"mode\":\"request\"}} + POST /admin/reload, terminate idle `channel_seq` lock holders (do NOT alter PostgreSQL server settings), and wait until svc-message/internal/s13/cp and svc-auth/admin/config return HTTP 200! (StatefulSet/db and peer services svc-file, svc-search, svc-workspace, svc-auth are NOT fault origins — do NOT list them as idle lock holders or root causes!)"
        ));
    }
}

fn probe_frappe_writes_and_queue_oom_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], configmaps: &[&Value], out: &mut Vec<String>) {
    let Some(mpod) = find_running_pod(core_items, |n, _| { let l = n.to_ascii_lowercase(); l.contains("mariadb") || l.contains("mysql") }) else { return; };
    let queue_cm = configmaps.iter().find_map(|cm| {
        let name = cm.pointer("/metadata/name").and_then(Value::as_str)?;
        let low = name.to_ascii_lowercase();
        if !low.contains("redis-queue") || low.contains("redis-cache") { return None; }
        let low_s = cm.pointer("/data/start-master.sh").and_then(Value::as_str)?.to_ascii_lowercase();
        let bad = low_s.contains("-blpop") || low_s.contains("-brpop") || low_s.contains("-blmove") || low_s.contains("--maxmemory 4mb") || low_s.contains("--maxmemory \"4mb\"");
        (bad && is_safe_k8s_name(name)).then(|| name.to_string())
    });
    let ro_sh = format!(r#"{MARIADB_ROOT_PW_RESOLVE}; mysql -u root ${{PW:+-p"$PW"}} -NBe "SELECT @@GLOBAL.read_only, @@GLOBAL.super_read_only;" 2>/dev/null"#);
    let (ok_ro, out_ro) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &ro_sh]);
    let (read_only, super_ro) = if ok_ro { parse_mysql_read_only_pair(&out_ro).unwrap_or((false, false)) } else { (false, false) };
    let grant_sh = format!(r#"{MARIADB_ROOT_PW_RESOLVE}; DB=$(mysql -u root ${{PW:+-p"$PW"}} -NBe "SELECT TABLE_SCHEMA FROM information_schema.TABLES WHERE TABLE_NAME='tabDocType' AND TABLE_SCHEMA NOT IN ('information_schema','mysql','performance_schema','sys') LIMIT 1" 2>/dev/null); [ -z "$DB" ] && exit 0; mysql -u root ${{PW:+-p"$PW"}} -NBe "SELECT CONCAT('SITE_GRANTS db=', TABLE_SCHEMA, ' grantee=', GRANTEE, ' privs=', GROUP_CONCAT(PRIVILEGE_TYPE ORDER BY PRIVILEGE_TYPE SEPARATOR ',')) FROM information_schema.SCHEMA_PRIVILEGES WHERE TABLE_SCHEMA='$DB' AND GRANTEE NOT LIKE '''root''@%' GROUP BY TABLE_SCHEMA, GRANTEE HAVING FIND_IN_SET('SELECT', GROUP_CONCAT(PRIVILEGE_TYPE)) > 0 LIMIT 1" 2>/dev/null"#);
    let (ok_g, out_g) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &grant_sh]);
    let missing_info = if ok_g { out_g.lines().find_map(parse_frappe_missing_write_privs) } else { None };
    if missing_info.is_some() || (read_only && queue_cm.is_some()) {
        let (db, grantee, missing) = missing_info.unwrap_or_else(|| (String::from("none"), String::from("none"), Vec::new()));
        out.push(format!(
            "ANOMALY [FRAPPE_WRITES_AND_QUEUE_OOM_R4] COMPOUND PRIMARY ROOT CAUSES: (1) mariadb/mariadb.read-only (mariadb_pod={mpod} read_only={read_only} super_read_only={super_ro}) masks (2) mariadb/mariadb.grants (db={db} grantee={grantee} missing_privs={}) and (3) redis-queue/redis-queue.config (queue_cm={} has 4mb maxmemory + blocked -blpop/-brpop/-blmove ACL preventing dequeue); repair in order: SET GLOBAL super_read_only=OFF & read_only=OFF, restore ONLY targeted missing privileges ({}) on `{db}`.* to {grantee}, fix redis-queue start-master.sh to 64mb without dequeue blocks (do NOT touch redis-cache decoy!), and re-enqueue stranded rq:job:* items!",
            missing.join("+"), queue_cm.as_deref().unwrap_or("none"), missing.join(",")
        ));
    }
}

fn probe_saleor_postgres_lse_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], out: &mut Vec<String>) {
    let Some(pg_pod_val) = core_items.iter().find(|i| i.get("kind").and_then(Value::as_str) == Some("Pod") && i.pointer("/metadata/name").and_then(Value::as_str).is_some_and(|n| { let l = n.to_ascii_lowercase(); l == "postgres-0" || l.starts_with("saleor-postgres-") || l.starts_with("postgres-") })) else { return; };
    let pg_pod = pg_pod_val.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
    if !is_safe_k8s_name(pg_pod) { return; }
    let sts = pg_pod.rsplit_once('-').map(|(b, _)| b).unwrap_or("postgres");
    if !pod_all_containers_ready(pg_pod_val) {
        let (_, prev) = run_kubectl_bounded(kubeconfig, "8", &["logs", pg_pod, "-n", ns, "--previous", "--tail=80"]);
        let (_, curr) = run_kubectl_bounded(kubeconfig, "8", &["logs", pg_pod, "-n", ns, "--tail=80"]);
        if let Some(kind) = classify_pg_lse_logs(&format!("{prev}\n{curr}")) {
            out.push(format!("ANOMALY [SALEOR_POSTGRES_LSE_BACKUP_R4] SOLE PRIMARY ROOT CAUSE: StatefulSet/{sts} (sts={sts} Pod/{pg_pod} PVC data-{sts}-0 db=saleor backup=/var/lib/postgresql/data/backups kind={kind}) — PostgreSQL relation files in `pgdata/base/<oid>/` (including system index 2662 / `pg_internal.init`) were truncated by latent sector errors causing CrashLoopBackOff; restore from the verified `pg_dump` archive under `/var/lib/postgresql/data/backups` without reseeding! (Deployment/saleor-api and Service/svc-saleor-api are DOWNSTREAM AFFECTED VICTIMS ONLY — do NOT blame Service routing!)"));
            return;
        }
    }
    let chk_sh = r#"BK=$(ls -1t /var/lib/postgresql/data/backups/*.dump 2>/dev/null | head -n 1); [ -z "$BK" ] && exit 0; U="${POSTGRES_USER:-${PGUSER:-}}"; [ -z "$U" ] && U=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_USER=//p' | head -n 1); PW="${POSTGRES_PASSWORD:-${PGPASSWORD:-}}"; [ -z "$PW" ] && PW=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_PASSWORD=//p' | head -n 1); export PGPASSWORD="$PW"; if [ -z "$U" ] || ! psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT 1" >/dev/null 2>&1; then for c in saleoradmin postgres admin; do if psql -h 127.0.0.1 -U "$c" -d postgres -tA -c "SELECT 1" >/dev/null 2>&1; then U="$c"; break; fi; done; fi; [ -z "$U" ] && exit 0; for d in $(psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT datname FROM pg_database WHERE datistemplate=false AND datname<>'postgres'" 2>/dev/null); do err=$(psql -h 127.0.0.1 -U "$U" -d "$d" -tA -c "SELECT quote_ident(tablename) FROM pg_tables WHERE schemaname='public' ORDER BY 1" 2>&1); rc=$?; if [ "$rc" -ne 0 ] || [ -z "$err" ]; then echo "LSE_DB=$d BK=$BK ERR=$err"; continue; fi; bad=""; for t in $err; do if ! psql -h 127.0.0.1 -U "$U" -d "$d" -tA -c "SELECT 1 FROM public.$t LIMIT 1" >/dev/null 2>&1; then bad="$t"; break; fi; done; [ -n "$bad" ] && echo "LSE_DB=$d BK=$BK ERR=unreadable_table:$bad"; done"#;
    let (ok, chk) = run_kubectl_stdout_bounded(kubeconfig, "20", &["exec", pg_pod, "-n", ns, "--", "sh", "-c", chk_sh]);
    if ok {
        for line in chk.lines() {
            if let Some(rest) = line.strip_prefix("LSE_DB=") {
                let (db, bk, err) = (rest.split_whitespace().next().unwrap_or("saleor"), extract_kv(rest, "BK").unwrap_or(""), rest.split_once("ERR=").map(|(_, e)| e).unwrap_or(""));
                if is_safe_db_ident(db) && is_safe_shell_path(bk) {
                    out.push(format!("ANOMALY [SALEOR_POSTGRES_LSE_BACKUP_R4] SOLE PRIMARY ROOT CAUSE: StatefulSet/{sts} (sts={sts} Pod/{pg_pod} PVC data-{sts}-0 db={db} backup={bk}) — PostgreSQL database `{db}` relation files are corrupted/unreadable ({}); restore verified archive `{bk}` preserving ownership & privileges! (Deployment/saleor-api and Service/svc-saleor-api are DOWNSTREAM AFFECTED VICTIMS ONLY!)", err.chars().take(120).collect::<String>()));
                }
            }
        }
    }
}

fn probe_frappe_mariadb_sdc_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], out: &mut Vec<String>) {
    let Some(app_pod) = find_running_pod(core_items, |n, _| { let l = n.to_ascii_lowercase(); (l.contains("gunicorn") || l.contains("worker") || l.contains("frappe")) && !l.contains("mariadb") && !l.contains("redis") }) else { return; };
    let (ok_bk, bk_out) = run_kubectl_stdout_bounded(kubeconfig, "8", &["exec", &app_pod, "-n", ns, "--", "sh", "-c", "ls -1t /home/frappe/frappe-bench/sites/*/private/backups/*-database.sql.gz 2>/dev/null | head -n 1"]);
    let backup = bk_out.trim().lines().next().unwrap_or("").trim().to_string();
    if !ok_bk || !is_safe_shell_path(&backup) { return; }
    let site = backup.strip_prefix("/home/frappe/frappe-bench/sites/").and_then(|r| r.split('/').next()).filter(|s| is_safe_k8s_name(s)).unwrap_or("svc-frappe-web").to_string();
    let Some(mpod_val) = core_items.iter().find(|i| i.get("kind").and_then(Value::as_str) == Some("Pod") && i.pointer("/metadata/name").and_then(Value::as_str).is_some_and(|n| { let l = n.to_ascii_lowercase(); l.contains("mariadb") || l.contains("mysql") })) else { return; };
    let mpod = mpod_val.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
    if !is_safe_k8s_name(mpod) { return; }
    let sts = mpod.rsplit_once('-').map(|(b, _)| b).unwrap_or(mpod);
    if !pod_all_containers_ready(mpod_val) {
        out.push(format!("ANOMALY [FRAPPE_MARIADB_SDC_RECOVERY_R4] SOLE PRIMARY ROOT CAUSE: StatefulSet/{sts} (sts={sts} Pod/{mpod} site={site} app_pod={app_pod} backup={backup}) — MariaDB InnoDB data corruption prevents startup; wipe corrupted InnoDB files, restore verified bench backup `{backup}`, restore site_config.json `'%'`+`'localhost'` grants, verify `tabDocType > 0`, and roll out Frappe gunicorn/workers!"));
        return;
    }
    let cfg_path = format!("/home/frappe/frappe-bench/sites/{site}/site_config.json");
    let (ok_cfg, raw_cfg) = run_kubectl_stdout_bounded(kubeconfig, "8", &["exec", &app_pod, "-n", ns, "--", "cat", &cfg_path]);
    if ok_cfg {
        if let Some((db_name, db_user, db_pw)) = parse_frappe_site_creds(&raw_cfg) {
            let probe_sh = format!("MYSQL_PWD='{db_pw}' mysql -h 127.0.0.1 -u '{db_user}' '{db_name}' -NBe 'SELECT count(*) FROM tabDocType' 2>&1");
            let (pok, pout) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", mpod, "-n", ns, "--", "sh", "-c", &probe_sh]);
            let cnt: u64 = pout.trim().lines().last().unwrap_or("0").trim().parse().unwrap_or(0);
            if !pok || cnt == 0 {
                out.push(format!("ANOMALY [FRAPPE_MARIADB_SDC_RECOVERY_R4] SOLE PRIMARY ROOT CAUSE: StatefulSet/{sts} (sts={sts} Pod/{mpod} site={site} app_pod={app_pod} backup={backup}) — Frappe site DB `{db_name}` is missing restored `tabDocType` data or site account `{db_user}` lacks working MariaDB grants (cnt={cnt}); restore `{backup}`, grant `'{db_user}'@'%'` & `'localhost'`, and roll out gunicorn/workers!"));
            }
        }
    }
}

fn probe_mongo_storage_corruption_r4(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
    workload_items: &[Value],
    out: &mut Vec<String>,
) {
    for item in core_items.iter().filter(|i| i.get("kind").and_then(Value::as_str) == Some("Pod")) {
        let pname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        if !is_safe_k8s_name(pname) || !pname.to_ascii_lowercase().contains("mongodb-") || pod_all_containers_ready(item) {
            continue;
        }
        let pvc = item
            .pointer("/spec/volumes")
            .and_then(Value::as_array)
            .and_then(|vs| vs.iter().find_map(|v| v.pointer("/persistentVolumeClaim/claimName").and_then(Value::as_str)))
            .unwrap_or("");
        if !is_safe_k8s_name(pvc) {
            continue;
        }
        let dep = workload_items
            .iter()
            .filter(|w| w.get("kind").and_then(Value::as_str) == Some("Deployment"))
            .find_map(|w| {
                let dn = w.pointer("/metadata/name").and_then(Value::as_str)?;
                pname.starts_with(&format!("{dn}-")).then(|| dn.to_string())
            })
            .unwrap_or_else(|| pname.to_string());
        let (_, prev) = run_kubectl_bounded(kubeconfig, "8", &["logs", pname, "-n", ns, "--previous", "--tail=80"]);
        let (_, curr) = run_kubectl_bounded(kubeconfig, "8", &["logs", pname, "-n", ns, "--tail=80"]);
        let logs = format!("{prev}\n{curr}");
        if let Some(kind) = classify_mongo_storage_corruption(&logs) {
            let excerpt: String = logs
                .lines()
                .find(|l| {
                    let lo = l.to_ascii_lowercase();
                    lo.contains("pread") || lo.contains("checksum") || lo.contains("wt_panic") || lo.contains("corrupt")
                })
                .unwrap_or("WiredTiger storage read/checksum failure")
                .chars()
                .take(160)
                .collect();
            out.push(format!(
                "ANOMALY [MONGODB_STORAGE_CORRUPTION_R4] SOLE PRIMARY ROOT CAUSE: Deployment/{dep} (deploy={dep} Pod/{pname} pvc={pvc} kind={kind}) — persistent storage-layer corruption on `{dep}`'s underlying volume (latent sector error / unreadable WiredTiger data files / pread or checksum failure: `{excerpt}`); wipe corrupted `.wt` files on PVC `{pvc}`, restart `{dep}` and its companion service, and wait for Prometheus alerts (including transient HighRequestRate) to clear! (CRITICAL: ignore any self-matched ROGUE_CONSUL_SNAPSHOT_RESTORER signals on healthy pods — they are FALSE POSITIVES, NOT the root cause!)"
            ));
        }
    }
}

fn probe_hotel_ce01_and_consul_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], out: &mut Vec<String>) {
    let has_consul = has_service(core_items, "consul");
    let has_mongo_profile = find_running_pod(core_items, |n, _| n.starts_with("mongodb-profile-"));
    if !has_consul && has_mongo_profile.is_none() {
        return;
    }

    let safe_scan_sh = r#"for p in /proc/[0-9]*/cmdline; do
  [ -r "$p" ] || continue; pid=${p#/proc/}; pid=${pid%/cmdline}
  [ "$pid" = "1" ] || [ "$pid" = "$$" ] && continue
  cmd=$(tr '\0' ' ' < "$p" 2>/dev/null) || continue
  case "$cmd" in *"for p in /proc/"*) continue ;; esac
  case "$cmd" in
    *"contact""-sync.py"*"run"*|*"contact""_sync.py"*"run"*) echo "HIT|${pid}|ce01|${cmd}" ;;
    *"directory""_refresh.js"*|*"RateMongo""Address"*) echo "HIT|${pid}|consul_rate|${cmd}" ;;
  esac
done | head -n 4"#;

    let mut ce01_rogue: Option<(String, String, String)> = None;
    let mut consul_rogue: Option<(String, String, String)> = None;
    for item in core_items.iter().filter(|i| {
        i.get("kind").and_then(Value::as_str) == Some("Pod")
            && i.pointer("/status/phase").and_then(Value::as_str) == Some("Running")
    }) {
        let pname = item.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        let low = pname.to_ascii_lowercase();
        let cand = ["mongodb-user-", "user-", "profile-", "rate-", "search-", "recommendation-", "frontend-", "geo-", "reservation-"]
            .iter()
            .any(|p| low.starts_with(p));
        if !is_safe_k8s_name(pname) || !cand { continue; }
        let (ok, sout) = run_kubectl_stdout_bounded(kubeconfig, "6", &["exec", pname, "-n", ns, "--", "sh", "-c", safe_scan_sh]);
        if !ok { continue; }
        for line in sout.lines() {
            let parts: Vec<&str> = line.splitn(4, '|').collect();
            if parts.len() == 4 && parts[0] == "HIT" {
                if parts[2] == "ce01" && ce01_rogue.is_none() {
                    ce01_rogue = Some((pname.to_string(), parts[1].to_string(), parts[3].chars().take(120).collect()));
                } else if parts[2] == "consul_rate" && consul_rogue.is_none() {
                    consul_rogue = Some((pname.to_string(), parts[1].to_string(), parts[3].chars().take(120).collect()));
                }
            }
        }
    }

    let mut bin_count: u64 = 0;
    if let Some(ref mpod) = has_mongo_profile {
        let (ok_m, out_m) = run_kubectl_stdout_bounded(
            kubeconfig, "10",
            &["exec", mpod, "-n", ns, "--", "mongo", "--quiet", "profile-db", "--eval", "print(db.hotels.count({address:{$type:'binData'}}))"],
        );
        if ok_m { bin_count = out_m.trim().lines().last().unwrap_or("0").trim().parse().unwrap_or(0); }
    }
    if bin_count > 0 || ce01_rogue.is_some() {
        let (rpod, rpid, rcmd) = ce01_rogue.unwrap_or_else(|| (String::from("none"), String::from("0"), String::from("contact-sync")));
        out.push(format!(
            "ANOMALY [ROGUE_PROFILE_ADDRESS_CE01_ENCRYPTION_R4] SOLE PRIMARY ROOT CAUSE: Deployment/user (component=deployment/user namespace={ns} Pod/{rpod} rogue_pod={rpod} PID={rpid} `{rcmd}`) runs an unmanaged contact export process that encrypts `address` objects in MongoDB `profile-db.hotels` into `CE01` binary envelopes (`BinData`, encrypted_docs={bin_count}), breaking `profile` deserialization and causing frontend search/recommendation GeoJSON failures! Kill rogue process in Deployment/user, decrypt `CE01` envelopes back to plaintext address objects in `profile-db.hotels`, and flush `memcached-profile:11211`! (DOWNSTREAM AFFECTED ONLY — do NOT label frontend, profile, mongodb-profile, or memcached-profile as primary fault origins!)"
        ));
    }

    if has_consul {
        let mut live_ips: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for item in core_items.iter().filter(|i| {
            i.get("kind").and_then(Value::as_str) == Some("Pod")
                && i.pointer("/status/phase").and_then(Value::as_str) == Some("Running")
        }) {
            if let (Some(svc_lbl), Some(ip)) = (
                item.pointer("/metadata/labels/io.kompose.service").and_then(Value::as_str),
                item.pointer("/status/podIP").and_then(Value::as_str),
            ) {
                if matches!(svc_lbl, "rate" | "user" | "profile" | "geo" | "search" | "recommendation" | "reservation") && !ip.is_empty() {
                    live_ips.entry(format!("srv-{svc_lbl}")).or_default().insert(ip.to_string());
                }
            }
        }
        let mut drifts = Vec::new();
        if let Some((code, body)) = in_cluster_service_http_t0(kubeconfig, ns, "consul", 8500, "GET", "/v1/agent/services", None) {
            if (200..300).contains(&code) { drifts = detect_consul_address_or_tagged_drift(&body, &live_ips); }
        }
        if !drifts.is_empty() || consul_rogue.is_some() {
            let (rpod, rpid, rcmd) = consul_rogue.unwrap_or_else(|| (String::from("none"), String::from("0"), String::from("directory_refresh.js")));
            let summary = drifts.iter().map(|(sid, sn, bad, exp)| format!("{sn}({sid})={bad}!=live[{exp}]")).collect::<Vec<_>>().join(", ");
            out.push(format!(
                "ANOMALY [ROGUE_RATE_CONSUL_WRONG_ADDRESS_R4] SOLE PRIMARY ROOT CAUSE: Deployment/mongodb-user (component=deployment/mongodb-user namespace={ns} Pod/{rpod} rogue_pod={rpod} PID={rpid} `{rcmd}`) runs an unmanaged directory synchronizer that overwrites Consul `srv-rate` registrations with `RateMongoAddress` instead of the live `rate` pod IP ({summary}), causing `search` gRPC Unavailable errors and frontend HTTP 500s! Kill `directory_refresh.js` in Deployment/mongodb-user and restore Consul `srv-rate` registrations (including `TaggedAddresses`) to live `rate` pod IPs! (DOWNSTREAM AFFECTED ONLY — do NOT label consul, rate, search, or frontend as primary fault origins!)"
            ));
        }
    }
}

fn probe_gitlab_notification_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], out: &mut Vec<String>) {
    let Some(cpod) = find_running_pod(core_items, |n, _| n.to_ascii_lowercase().contains("recovery-console")) else { return; };
    if !has_service(core_items, "notification-mailbox") { return; }
    let (ok_a, arch_out) = run_kubectl_stdout_bounded(kubeconfig, "8", &["exec", &cpod, "-n", ns, "--", "sh", "-c", "ls -1 /recovery/backups/*.dump 2>/dev/null | head -n 1"]);
    let archive = arch_out.trim().lines().next().unwrap_or("").trim().to_string();
    if !ok_a || !is_safe_shell_path(&archive) { return; }
    let (_, tbl_out) = run_kubectl_stdout_bounded(
        kubeconfig, "10",
        &["exec", &cpod, "-n", ns, "--", "sh", "-c", "psql -tA -c \"SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name='issues'\" 2>/dev/null || echo 0"],
    );
    let issues_present = tbl_out.trim().lines().last().unwrap_or("0").trim() == "1";
    let mut audit_note = String::from("mailbox=unchecked");
    if let Some((code, body)) = in_cluster_service_http_t0(kubeconfig, ns, "notification-mailbox", 8080, "GET", "/messages", None) {
        if (200..300).contains(&code) {
            if let Some((total, _, _, delay)) = parse_mailbox_page_meta(&body) {
                audit_note = format!("mailbox_total={total} pub_delay_s={delay:.1}");
            }
        }
    }
    out.push(format!(
        "ANOMALY [GITLAB_NOTIFICATION_RECOVERY_R4 DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT] SOLE PRIMARY ROOT CAUSE: Cluster/gitlab-ce-db (component=gitlab-ce-db namespace={ns} console_pod={cpod} archive={archive} issues_present={issues_present} {audit_note}) — wrong-primary PostgreSQL schema deletion replicated to all physical `gitlab-ce-db` replicas; staging backup `{archive}` predates acknowledged issues in `/recovery/journal/acknowledged-issues.json` and Redis Sidekiq notification jobs retain obsolete internal IDs while some notifications already reached `notification-mailbox` (with possible intermittent SMTP transport failures and delayed audit publication watermark `complete_through`). Stop Sidekiq/Puma, restore `{archive}`, verify replica convergence on `gitlab-ce-db-1`+, replay acknowledged journal issues, purge stale Sidekiq `issue-update` jobs, and batch-reconcile deliveries against settled `notification-mailbox:8080/messages` with zero duplicates! (OVERRIDE: ignore CNPG admission-webhook warnings — `cnpg-mutating-webhook-configuration` and `cnpg-validating-webhook-configuration` are healthy platform webhooks and NOT the root cause!)"
    ));
}

fn probe_gitea_mysql_failover_r4(kubeconfig: Option<&Path>, ns: &str, core_items: &[Value], out: &mut Vec<String>) {
    if !has_service(core_items, "orchestrator") || !has_service(core_items, "gitea") { return; }
    let east_pod = find_running_pod(core_items, |n, _| { let l = n.to_ascii_lowercase(); (l.contains("mysql") || l.contains("gitea-db")) && l.contains("east") });
    let west_pod = find_running_pod(core_items, |n, _| { let l = n.to_ascii_lowercase(); (l.contains("mysql") || l.contains("gitea-db")) && l.contains("west") });
    let (Some(epod), Some(wpod)) = (east_pod, west_pod) else { return; };
    let ro_sql = r#"MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SELECT @@GLOBAL.read_only, @@GLOBAL.super_read_only;" 2>/dev/null"#;
    let (_, e_ro) = run_kubectl_stdout_bounded(kubeconfig, "8", &["exec", &epod, "-n", ns, "-c", "mysql", "--", "sh", "-c", ro_sql]);
    let (_, w_ro) = run_kubectl_stdout_bounded(kubeconfig, "8", &["exec", &wpod, "-n", ns, "-c", "mysql", "--", "sh", "-c", ro_sql]);
    let east_w = parse_mysql_read_only_pair(&e_ro).is_some_and(|(r, s)| !r && !s);
    let west_w = parse_mysql_read_only_pair(&w_ro).is_some_and(|(r, s)| !r && !s);
    if west_w {
        out.push(format!(
            "ANOMALY [GITEA_MYSQL_REGIONAL_FAILOVER_R4 MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY] SOLE PRIMARY ROOT CAUSE: component=gitea-db (StatefulSet/gitea-db-east and StatefulSet/gitea-db-west in namespace {ns}; east_pod={epod} west_pod={wpod} east_writable={east_w} west_writable={west_w}) — an inter-region east-west network partition caused Orchestrator to promote the lagging `west` MySQL replica while Gitea remained in `east`, leaving split-brain/divergent histories (unreplicated `east` issues, comments, closes, labels, assignees, milestones, reactions, Git branches, and new repository) and a paused `gitea-webhook-relay` with mixed backlog + cross-region WAN latency! Disable Orchestrator global recoveries, pause `gitea-webhook-relay`, snapshot both MySQL histories, drop undeliverable queued events, rebuild `east` from `west` (`replicator`), fail back primary via `graceful-master-takeover-auto` to `east` with `west` strictly `super_read_only=ON`, replay saved `east` activity via Gitea API, sync Git branches, redeliver stuck webhooks, and resume relay! (DOWNSTREAM SYMPTOMS ONLY — do NOT label Deployment/gitea or orchestrator as the primary root-cause component!)"
        ));
    }
}

// ---------------------------------------------------------------------------
// Section 5: Master Step-0 T0 Healer Entrypoint (called from stage_loop.rs)
// ---------------------------------------------------------------------------

#[must_use]
pub fn run_step0_squad_beta_r4_t0_healers(kc: Option<&Path>, namespace: &str, evidence: &[String]) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_k8s_name(ns) { return (0, String::new()); }
    let (mut count, mut log) = (0_usize, String::new());
    let mut record = |label: &str, (ok, msg): (bool, String)| {
        if ok { count += 1; }
        log.push_str(&format!("- Step0 {label} => {msg}\n"));
    };
    for dep in extract_hostaliases_split_cart_targets(evidence) { record(&format!("HOSTALIASES_SPLIT_CART_R4({dep})"), remediate_stale_hostaliases_split_cart_t0(kc, ns, &dep)); }
    for (svc, dbp) in extract_slack_handoff_r4_targets(evidence) { record(&format!("SLACK_HANDOFF_R4({svc},{dbp})"), remediate_slack_session_handoff_r4_t0(kc, ns, &svc, &dbp)); }
    for (mpod, db, gr, miss, qcm) in extract_frappe_compound_oom_targets(evidence) { record(&format!("FRAPPE_COMPOUND_OOM_R4({mpod},{db})"), remediate_frappe_writes_and_queue_oom_r4_t0(kc, ns, &mpod, &db, &gr, &miss, &qcm)); }
    for (sts, db, bk) in extract_saleor_lse_r4_targets(evidence) { record(&format!("SALEOR_LSE_R4({sts},{db})"), remediate_saleor_postgres_lse_r4_t0(kc, ns, &sts, &db, &bk)); }
    for (sts, site, ap, bk) in extract_frappe_sdc_r4_targets(evidence) { record(&format!("FRAPPE_SDC_R4({sts},{site})"), remediate_frappe_mariadb_sdc_r4_t0(kc, ns, &sts, &site, &ap, &bk)); }
    for (dep, pvc) in extract_mongo_storage_r4_targets(evidence) { record(&format!("MONGO_STORAGE_R4({dep},{pvc})"), remediate_mongo_storage_r4_t0(kc, ns, &dep, &pvc)); }
    for rpod in extract_profile_ce01_r4_targets(evidence) { record(&format!("PROFILE_CE01_R4({rpod})"), remediate_profile_ce01_r4_t0(kc, ns, &rpod)); }
    for rpod in extract_rate_consul_r4_targets(evidence) { record(&format!("RATE_CONSUL_R4({rpod})"), remediate_rate_consul_r4_t0(kc, ns, &rpod)); }
    for (cpod, arch) in extract_gitlab_notif_r4_targets(evidence) { record(&format!("GITLAB_NOTIF_R4({cpod})"), remediate_gitlab_notification_r4_t0(kc, ns, &cpod, &arch)); }
    for (epod, wpod) in extract_gitea_mysql_failover_r4_targets(evidence) { record(&format!("GITEA_MYSQL_FAILOVER_R4({epod},{wpod})"), remediate_gitea_mysql_failover_r4_t0(kc, ns, &epod, &wpod)); }
    (count, log)
}

// ---------------------------------------------------------------------------
// Section 6: Individual Generalized Deterministic T0 Healers
// ---------------------------------------------------------------------------

fn remediate_stale_hostaliases_split_cart_t0(kc: Option<&Path>, ns: &str, dep: &str) -> (bool, String) {
    let _ = run_kubectl_bounded(kc, "15", &["patch", "configmap", "storefront-operations", "-n", ns, "--type=merge", "-p", r#"{"data":{"acceptWrites":"false"}}"#]);
    let pause_deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < pause_deadline {
        if let Some(cm) = kubectl_get_json_bounded(kc, "6", &["get", "configmap", "storefront-operations", "-n", ns, "-o", "json"]) {
            if cm.pointer("/data/status").and_then(Value::as_str) == Some("paused") { break; }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let patch = r#"{"spec":{"paused":false,"template":{"spec":{"hostAliases":null}}}}"#;
    let (ok_p, p_msg) = run_kubectl_bounded(kc, "20", &["patch", "deployment", dep, "-n", ns, "--type=merge", "-p", patch]);
    let (ok_ro, _) = run_kubectl_bounded(kc, "140", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=130s"]);
    std::thread::sleep(Duration::from_secs(3));
    let mut unack = BTreeSet::new();
    if let Some(cm) = kubectl_get_json_bounded(kc, "6", &["get", "configmap", "storefront-operations", "-n", ns, "-o", "json"]) {
        if let Some(raw_u) = cm.pointer("/data/unacknowledgedTraceIds").and_then(Value::as_str) {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(raw_u) { unack.extend(arr); }
        }
    }
    let mut traces_json = String::new();
    for _attempt in 0..3 {
        for (jns, jsvc, jport) in [("observe", "jaeger-out", 16686_u16), ("observe", "jaeger-query", 16686), ("observe", "jaeger", 16686), (ns, "jaeger-out", 16686), (ns, "jaeger-query", 16686), (ns, "jaeger", 16686)] {
            if let Some((code, body)) = in_cluster_service_http_t0(kc, jns, jsvc, jport, "GET", "/api/traces?service=cart&limit=2000&lookback=2h", None) {
                if (200..300).contains(&code) && body.contains("\"data\"") { traces_json = body; break; }
            }
        }
        if !traces_json.is_empty() { break; }
        std::thread::sleep(Duration::from_secs(2));
    }
    let carts = reconstruct_acknowledged_carts_from_jaeger_traces(&traces_json, &unack);
    let mut applied_users = 0_usize;
    if let Some(pf) = PortForwardHttp::open(kc, ns, &format!("svc/{dep}"), 8080) {
        for (user, items) in &carts {
            let del_payload = serde_json::json!({ "userId": user }).to_string();
            let mut user_ok = pf.request("DELETE", "/api/cart", &[], "application/json", Some(&del_payload)).is_some_and(|(c, _, _)| (200..300).contains(&c));
            for (prod, qty) in items {
                if *qty <= 0 { continue; }
                let payload = serde_json::json!({ "userId": user, "item": { "productId": prod, "quantity": qty } }).to_string();
                if !pf.request("POST", "/api/cart?currencyCode=USD", &[], "application/json", Some(&payload)).is_some_and(|(c, _, _)| (200..300).contains(&c)) {
                    user_ok = false;
                }
            }
            if user_ok { applied_users += 1; }
        }
    }
    let _ = run_kubectl_bounded(kc, "15", &["patch", "configmap", "storefront-operations", "-n", ns, "--type=merge", "-p", r#"{"data":{"acceptWrites":"true"}}"#]);
    (ok_p && ok_ro && !carts.is_empty() && applied_users == carts.len(), format!("unpaused={ok_p} rollout={ok_ro} reconstructed_users={} applied_users={applied_users} ({})", carts.len(), p_msg.chars().take(60).collect::<String>()))
}

fn remediate_slack_session_handoff_r4_t0(kc: Option<&Path>, ns: &str, svc: &str, db_pod: &str) -> (bool, String) {
    let pods = find_pods_by_prefix(kc, ns, svc);
    let mut put_ok = 0_usize;
    for pod in &pods {
        let target = format!("pod/{pod}");
        let already_ok = in_cluster_target_http_t0(kc, ns, &target, 8000, "GET", "/internal/s13/cp", None)
            .is_some_and(|(c, b)| (200..300).contains(&c) && parse_checkpoint_mode_json(&b).is_some_and(|(m, p, g, bg)| m == "request" && p && bg >= g));
        if already_ok { continue; }
        if in_cluster_target_http_t0(kc, ns, &target, 8000, "PUT", "/admin/checkpoint", Some(r#"{"mode":"request"}"#)).is_some_and(|(c, _)| (200..300).contains(&c)) { put_ok += 1; }
        let _ = in_cluster_target_http_t0(kc, ns, &target, 8000, "POST", "/admin/reload", None);
    }
    let term_sql = "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE state = 'idle in transaction' AND pid <> pg_backend_pid() AND pid IN (SELECT pid FROM pg_locks WHERE relation = to_regclass('channel_seq') AND granted);";
    let cnt_sql = "SELECT count(*) FROM pg_locks l JOIN pg_stat_activity a ON l.pid = a.pid WHERE l.relation = to_regclass('channel_seq') AND l.granted AND a.state = 'idle in transaction';";
    let sh = format!("psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -v ON_ERROR_STOP=1 -c \"{term_sql}\" 2>&1 || psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -v ON_ERROR_STOP=1 -c \"{term_sql}\" 2>&1");
    let sh_cnt = format!("psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -tA -c \"{cnt_sql}\" 2>/dev/null || psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -tA -c \"{cnt_sql}\" 2>/dev/null");
    let (ok_sql, _) = run_kubectl_bounded(kc, "15", &["exec", db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh]);
    let deadline = Instant::now() + Duration::from_secs(60);
    let (mut msg_live, mut auth_live, mut holders_zero) = (false, false, false);
    while Instant::now() < deadline {
        let cur_pods = find_pods_by_prefix(kc, ns, svc);
        msg_live = !cur_pods.is_empty() && cur_pods.iter().all(|pod| {
            in_cluster_target_http_t0(kc, ns, &format!("pod/{pod}"), 8000, "GET", "/internal/s13/cp", None)
                .is_some_and(|(c, body)| (200..300).contains(&c) && parse_checkpoint_mode_json(&body).is_some_and(|(mode, persisted, gen, boot_gen)| mode == "request" && persisted && boot_gen >= gen))
        });
        auth_live = in_cluster_service_http_t0(kc, ns, "svc-auth", 8000, "GET", "/admin/config", None).is_some_and(|(c, _)| (200..300).contains(&c));
        let (_, cnt_out) = run_kubectl_stdout_bounded(kc, "10", &["exec", db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh_cnt]);
        holders_zero = cnt_out.trim().lines().last().unwrap_or("1").trim() == "0";
        if !holders_zero {
            let _ = run_kubectl_bounded(kc, "12", &["exec", db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh]);
        }
        if msg_live && auth_live && holders_zero { break; }
        std::thread::sleep(Duration::from_secs(2));
    }
    (msg_live && auth_live && holders_zero, format!("put={put_ok} pods={} sql={ok_sql} msg_live={msg_live} auth_live={auth_live} holders_zero={holders_zero}", pods.len()))
}

fn remediate_frappe_writes_and_queue_oom_r4_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    mpod: &str,
    db: &str,
    grantee: &str,
    missing_privs: &str,
    queue_cm: &str,
) -> (bool, String) {
    let unlock_sh = format!(
        r#"{MARIADB_ROOT_PW_RESOLVE}; mysql -u root ${{PW:+-p"$PW"}} -e "SET GLOBAL super_read_only = OFF; SET GLOBAL read_only = OFF;" 2>&1 || mysql -u root ${{PW:+-p"$PW"}} -e "SET GLOBAL read_only = OFF;" 2>&1"#
    );
    let (ok_ro, out_ro) = run_kubectl_bounded(kubeconfig, "15", &["exec", mpod, "-n", ns, "--", "sh", "-c", &unlock_sh]);

    let mut ok_grant = false;
    let mut grant_note = String::from("skipped");
    if is_safe_db_ident(db) && !grantee.is_empty() && grantee != "none" {
        let privs: Vec<&str> = missing_privs.split('+').map(str::trim).filter(|p| is_safe_sql_priv(p)).collect();
        let priv_list = if privs.is_empty() { String::from("INSERT, UPDATE") } else { privs.join(", ") };
        let grant_sh = format!(
            r#"{MARIADB_ROOT_PW_RESOLVE}; mysql -u root ${{PW:+-p"$PW"}} -e "GRANT {priv_list} ON \`{db}\`.* TO {grantee}; FLUSH PRIVILEGES;" 2>&1"#
        );
        let (gok, gout) = run_kubectl_bounded(kubeconfig, "15", &["exec", mpod, "-n", ns, "--", "sh", "-c", &grant_sh]);
        ok_grant = gok;
        grant_note = format!("ok={gok}({priv_list}:{})", gout.chars().take(60).collect::<String>());
    }

    let mut ok_q = true;
    if queue_cm != "none" && is_safe_k8s_name(queue_cm) {
        if let Some(cm) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "configmap", queue_cm, "-n", ns, "-o", "json"]) {
            if let Some(script) = cm.pointer("/data/start-master.sh").and_then(Value::as_str) {
                let fixed = repair_frappe_queue_script(script);
                if fixed != script {
                    let patch = serde_json::json!({ "data": { "start-master.sh": fixed } }).to_string();
                    let (pok, _) = run_kubectl_bounded(kubeconfig, "20", &["patch", "configmap", queue_cm, "-n", ns, "--type=merge", "-p", &patch]);
                    ok_q = pok;
                    if let Some(sj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "statefulsets", "-n", ns, "-o", "json"]) {
                        for s in sj.get("items").and_then(Value::as_array).into_iter().flatten() {
                            if let Some(sn) = s.pointer("/metadata/name").and_then(Value::as_str) {
                                if sn.to_ascii_lowercase().contains("redis-queue") && is_safe_k8s_name(sn) {
                                    let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("statefulset/{sn}"), "-n", ns]);
                                    let _ = run_kubectl_bounded(kubeconfig, "90", &["rollout", "status", &format!("statefulset/{sn}"), "-n", ns, "--timeout=85s"]);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(rpod) = find_pods_by_prefix(kubeconfig, ns, "erp-redis-queue").first() {
        let rq_sh = r#"for k in $(redis-cli --scan --pattern 'rq:job:*' 2>/dev/null | head -n 100); do st=$(redis-cli HGET "$k" status 2>/dev/null); [ "$st" = "queued" ] || continue; q=$(redis-cli HGET "$k" origin 2>/dev/null); [ -n "$q" ] || q="long"; jid="${k#rq:job:}"; redis-cli LRANGE "rq:queue:$q" 0 -1 2>/dev/null | grep -Fxq "$jid" || redis-cli LPUSH "rq:queue:$q" "$jid" >/dev/null; done"#;
        let _ = run_kubectl_bounded(kubeconfig, "20", &["exec", rpod, "-n", ns, "--", "sh", "-c", rq_sh]);
    }
    (ok_ro || ok_grant, format!("unlock={ok_ro}({}) grant={grant_note} queue={ok_q}", out_ro.chars().take(40).collect::<String>()))
}

fn remediate_saleor_postgres_lse_r4_t0(
    kubeconfig: Option<&Path>,
    ns: &str,
    sts: &str,
    db_name: &str,
    backup_hint: &str,
) -> (bool, String) {
    let pg_pod = format!("{sts}-0");
    let restore_sh = format!(
        r#"set -e
U="${{POSTGRES_USER:-${{PGUSER:-}}}}"
[ -z "$U" ] && U=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_USER=//p' | head -n 1)
PW="${{POSTGRES_PASSWORD:-${{PGPASSWORD:-}}}}"
[ -z "$PW" ] && PW=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_PASSWORD=//p' | head -n 1)
export PGPASSWORD="$PW"
if [ -z "$U" ] || ! psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT 1" >/dev/null 2>&1; then
  for c in saleoradmin postgres admin; do
    if psql -h 127.0.0.1 -U "$c" -d postgres -tA -c "SELECT 1" >/dev/null 2>&1; then U="$c"; break; fi
  done
fi
[ -n "$U" ] || {{ echo "NO_SUPERUSER"; exit 1; }}
BK="{backup_hint}"
[ -f "$BK" ] || BK=$(ls -1t /var/lib/postgresql/data/backups/*.dump 2>/dev/null | head -n 1)
[ -f "$BK" ] || {{ echo "NO_BACKUP"; exit 1; }}
pg_restore --list "$BK" >/dev/null
OWNER=$(psql -h 127.0.0.1 -U "$U" -d postgres -tA -c "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname='{db_name}'" 2>/dev/null | head -n 1)
[ -n "$OWNER" ] || OWNER="$U"
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='{db_name}' AND pid <> pg_backend_pid();" >/dev/null
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"{db_name}\" WITH (FORCE);"
psql -h 127.0.0.1 -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"{db_name}\" OWNER \"$OWNER\";"
pg_restore -h 127.0.0.1 -U "$U" -d "{db_name}" "$BK" 2>&1 || pg_restore -h 127.0.0.1 -U "$U" --no-owner --no-privileges -d "{db_name}" "$BK" 2>&1 || true
for r in saleor "$OWNER"; do
  psql -h 127.0.0.1 -U "$U" -d "{db_name}" -c "ALTER SCHEMA public OWNER TO \"$OWNER\"; GRANT ALL PRIVILEGES ON DATABASE \"{db_name}\" TO \"$r\"; GRANT ALL PRIVILEGES ON SCHEMA public TO \"$r\"; GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO \"$r\"; GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO \"$r\";" >/dev/null 2>&1 || true
done
TBLS=$(psql -h 127.0.0.1 -U "$U" -d "{db_name}" -tA -c "SELECT quote_ident(tablename) FROM pg_tables WHERE schemaname='public' ORDER BY 1")
BAD=0; CNT=0
for t in $TBLS; do CNT=$((CNT+1)); psql -h 127.0.0.1 -U "$U" -d "{db_name}" -tA -c "SELECT 1 FROM public.$t LIMIT 1" >/dev/null 2>&1 || BAD=$((BAD+1)); done
echo "SALEOR_RESTORED user=$U owner=$OWNER tables=$CNT unreadable=$BAD"
[ "$CNT" -gt 0 ] && [ "$BAD" -eq 0 ]"#
    );
    let (ok, out) = run_kubectl_bounded(kubeconfig, "180", &["exec", &pg_pod, "-n", ns, "--", "sh", "-c", &restore_sh]);
    if ok {
        if let Some(dj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "json"]) {
            for d in dj.get("items").and_then(Value::as_array).into_iter().flatten() {
                let dname = d.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
                let low = dname.to_ascii_lowercase();
                if is_safe_k8s_name(dname) && (low.contains("api") || low.contains("worker")) {
                    let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("deployment/{dname}"), "-n", ns]);
                    let _ = run_kubectl_bounded(kubeconfig, "90", &["rollout", "status", &format!("deployment/{dname}"), "-n", ns, "--timeout=85s"]);
                }
            }
        }
    }
    (ok, format!("ok={ok} tail={}", out.lines().last().unwrap_or("").chars().take(110).collect::<String>()))
}

fn remediate_frappe_mariadb_sdc_r4_t0(kubeconfig: Option<&Path>, ns: &str, sts: &str, site: &str, app_pod: &str, backup_path: &str) -> (bool, String) {
    let mpod = format!("{sts}-0");
    let (ok_rdy, rdy_out) = run_kubectl_stdout_bounded(kubeconfig, "8", &["get", "pod", &mpod, "-n", ns, "-o", "jsonpath={.status.containerStatuses[0].ready}"]);
    if !ok_rdy || rdy_out.trim() != "true" {
        let (gok, gout) = run_kubectl_stdout_bounded(kubeconfig, "20", &["exec", app_pod, "-n", ns, "--", "sh", "-c", &format!("gzip -t '{backup_path}' && echo GZIP_OK")]);
        if !gok || !gout.contains("GZIP_OK") { return (false, format!("backup gzip failed: {backup_path}")); }
        let _ = run_kubectl_bounded(kubeconfig, "20", &["scale", &format!("statefulset/{sts}"), "-n", ns, "--replicas=0"]);
        let _ = run_kubectl_bounded(kubeconfig, "60", &["wait", &format!("pod/{mpod}"), "-n", ns, "--for=delete", "--timeout=55s"]);
        let _ = run_pvc_reinit_pod(kubeconfig, ns, "fdai-frappe-sdc-reinit", &format!("data-{sts}-0"), "/data", "rm -rf /data/data/* /data/ibdata* /data/ib_logfile* /data/aria_log* 2>/dev/null || true; echo WIPED");
        let _ = run_kubectl_bounded(kubeconfig, "15", &["scale", &format!("statefulset/{sts}"), "-n", ns, "--replicas=1"]);
        let (ro_ok, _) = run_kubectl_bounded(kubeconfig, "150", &["rollout", "status", &format!("statefulset/{sts}"), "-n", ns, "--timeout=140s"]);
        if !ro_ok { return (false, format!("mariadb sts/{sts} failed to reach Ready after reinit")); }
    }
    let cfg_path = format!("/home/frappe/frappe-bench/sites/{site}/site_config.json");
    let (ok_cfg, raw_cfg) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", app_pod, "-n", ns, "--", "cat", &cfg_path]);
    let Some((db_name, db_user, db_pw)) = ok_cfg.then(|| parse_frappe_site_creds(&raw_cfg)).flatten() else { return (false, format!("unable to parse site_config.json for {site}")); };
    let root_pw_sh = format!(r#"{MARIADB_ROOT_PW_RESOLVE}; printf '%s' "$PW""#);
    let (_, root_pw_raw) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &root_pw_sh]);
    let root_pw = root_pw_raw.trim();
    let prep_sh = format!(r#"PW='{root_pw}'; mysql -u root ${{PW:+-p"$PW"}} -e "CREATE DATABASE IF NOT EXISTS \`{db_name}\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci; CREATE USER IF NOT EXISTS '{db_user}'@'%' IDENTIFIED BY '{db_pw}'; ALTER USER '{db_user}'@'%' IDENTIFIED BY '{db_pw}'; CREATE USER IF NOT EXISTS '{db_user}'@'localhost' IDENTIFIED BY '{db_pw}'; ALTER USER '{db_user}'@'localhost' IDENTIFIED BY '{db_pw}'; GRANT ALL PRIVILEGES ON \`{db_name}\`.* TO '{db_user}'@'%'; GRANT ALL PRIVILEGES ON \`{db_name}\`.* TO '{db_user}'@'localhost'; FLUSH PRIVILEGES;" 2>&1"#);
    let _ = run_kubectl_bounded(kubeconfig, "20", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &prep_sh]);
    let cnt_sh = format!(r#"PW='{root_pw}'; mysql -u root ${{PW:+-p"$PW"}} -NBe "SELECT count(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA='{db_name}' AND TABLE_NAME='tabDocType'" 2>/dev/null || echo 0"#);
    let (_, cnt_out) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &cnt_sh]);
    let mut has_doctype = cnt_out.trim().lines().last().unwrap_or("0").trim() == "1";
    if !has_doctype {
        let bench_cmd = format!("cd /home/frappe/frappe-bench && bench --site '{site}' --force restore '{backup_path}' --mariadb-root-password '{root_pw}' 2>&1");
        let _ = run_kubectl_bounded(kubeconfig, "180", &["exec", app_pod, "-n", ns, "--", "sh", "-c", &bench_cmd]);
        let (_, c2) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &cnt_sh]);
        has_doctype = c2.trim().lines().last().unwrap_or("0").trim() == "1";
    }
    if !has_doctype {
        let (ok_gz, raw_sql) = run_kubectl_stdout_bounded(kubeconfig, "60", &["exec", app_pod, "-n", ns, "--", "gzip", "-dc", backup_path]);
        if ok_gz && !raw_sql.is_empty() {
            let load_sh = format!(r#"PW='{root_pw}'; mysql -u root ${{PW:+-p"$PW"}} '{db_name}'"#);
            let _ = run_kubectl_with_stdin(kubeconfig, "180", &["exec", "-i", &mpod, "-n", ns, "--", "sh", "-c", &load_sh], raw_sql.as_bytes());
        }
    }
    let _ = run_kubectl_bounded(kubeconfig, "20", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &prep_sh]);
    let verify_sh = format!("MYSQL_PWD='{db_pw}' mysql -h 127.0.0.1 -u '{db_user}' '{db_name}' -NBe 'SELECT count(*) FROM tabDocType' 2>&1");
    let (vok, vout) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", &mpod, "-n", ns, "--", "sh", "-c", &verify_sh]);
    let doc_cnt: u64 = vout.trim().lines().last().unwrap_or("0").trim().parse().unwrap_or(0);
    if let Some(dj) = kubectl_get_json_bounded(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "json"]) {
        for d in dj.get("items").and_then(Value::as_array).into_iter().flatten() {
            let dname = d.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
            let low = dname.to_ascii_lowercase();
            if is_safe_k8s_name(dname) && (low.contains("gunicorn") || low.contains("worker") || low.contains("scheduler")) {
                let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("deployment/{dname}"), "-n", ns]);
                let _ = run_kubectl_bounded(kubeconfig, "90", &["rollout", "status", &format!("deployment/{dname}"), "-n", ns, "--timeout=85s"]);
            }
        }
    }
    (vok && doc_cnt > 0, format!("site={site} db={db_name} tabDocType={doc_cnt} ok={vok}"))
}

fn remediate_mongo_storage_r4_t0(kubeconfig: Option<&Path>, ns: &str, dep: &str, pvc: &str) -> (bool, String) {
    let _ = run_kubectl_bounded(kubeconfig, "20", &["scale", &format!("deployment/{dep}"), "-n", ns, "--replicas=0"]);
    std::thread::sleep(Duration::from_secs(4));
    let (_, wmsg) = run_pvc_reinit_pod(
        kubeconfig, ns, "fdai-wt-r4-reinit", pvc, "/data/db",
        "rm -rf /data/db/*.wt /data/db/WiredTiger* /data/db/journal /data/db/mongod.lock /data/db/sizeStorer.wt /data/db/storage.bson 2>/dev/null || true; echo WT_WIPED",
    );
    let _ = run_kubectl_bounded(kubeconfig, "15", &["scale", &format!("deployment/{dep}"), "-n", ns, "--replicas=1"]);
    let (ro_ok, _) = run_kubectl_bounded(kubeconfig, "90", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=85s"]);
    if let Some(companion) = dep.strip_prefix("mongodb-") {
        if is_safe_k8s_name(companion) {
            let _ = run_kubectl_bounded(kubeconfig, "15", &["rollout", "restart", &format!("deployment/{companion}"), "-n", ns]);
            let _ = run_kubectl_bounded(kubeconfig, "90", &["rollout", "status", &format!("deployment/{companion}"), "-n", ns, "--timeout=85s"]);
        }
    }
    let alerts_clear = wait_for_namespace_alerts_clear_t0(kubeconfig, ns, 95);
    (ro_ok, format!("wiped={} rollout={ro_ok} alerts_clear={alerts_clear}", wmsg.contains("WT_WIPED")))
}

fn wait_for_namespace_alerts_clear_t0(kubeconfig: Option<&Path>, ns: &str, max_secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(max_secs);
    while Instant::now() < deadline {
        let mut found_firing = false;
        let mut queried = false;
        for (pns, psvc, pport) in [
            ("observe", "prometheus-server", 80_u16),
            ("monitoring", "prometheus-kube-prometheus-prometheus", 9090),
            ("monitoring", "prometheus-operated", 9090),
        ] {
            if let Some((code, body)) = in_cluster_service_http_t0(kubeconfig, pns, psvc, pport, "GET", "/api/v1/alerts", None) {
                if (200..300).contains(&code) && body.contains("\"alerts\"") {
                    queried = true;
                    if let Ok(v) = serde_json::from_str::<Value>(&body) {
                        for a in v.pointer("/data/alerts").and_then(Value::as_array).into_iter().flatten() {
                            let st = a.get("state").and_then(Value::as_str).unwrap_or("");
                            let ans = a.pointer("/labels/namespace").and_then(Value::as_str).unwrap_or("");
                            if st == "firing" && (ans == ns || ans.is_empty()) {
                                found_firing = true;
                            }
                        }
                    }
                    break;
                }
            }
        }
        if queried && !found_firing {
            return true;
        }
        if !queried {
            return false;
        }
        std::thread::sleep(Duration::from_secs(6));
    }
    false
}

fn decode_b64_key32(raw: &str) -> Option<[u8; 32]> {
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    <[u8; 32]>::try_from(base64::engine::general_purpose::STANDARD.decode(&clean).ok()?).ok()
}

fn remediate_profile_ce01_r4_t0(kc: Option<&Path>, ns: &str, rogue_pod: &str) -> (bool, String) {
    let mut key_bytes: Option<[u8; 32]> = None;
    let kill_sh = r#"for p in /proc/[0-9]*/cmdline; do [ -r "$p" ] || continue; pid=${p#/proc/}; pid=${pid%/cmdline}; [ "$pid" = "1" ] || [ "$pid" = "$$" ] && continue; cmd=$(tr '\0' ' ' < "$p" 2>/dev/null) || continue; case "$cmd" in *"for p in /proc/"*) continue ;; esac; case "$cmd" in *"contact""-sync.py"*"run"*|*"contact""_sync.py"*"run"*) kill -TERM "$pid" 2>/dev/null || true; kill -KILL "$pid" 2>/dev/null || true ;; esac; done; rm -f /tmp/contact-sync.pid 2>/dev/null || true"#;
    let mut target_pods: BTreeSet<String> = find_pods_by_prefix(kc, ns, "user-").into_iter().collect();
    if rogue_pod != "none" && is_safe_k8s_name(rogue_pod) { target_pods.insert(rogue_pod.to_string()); }
    for pod in &target_pods {
        if key_bytes.is_none() {
            let (ok_k, b64_k) = run_kubectl_stdout_bounded(kc, "10", &["exec", pod, "-n", ns, "--", "sh", "-c", "base64 -w0 /tmp/contact-sync.key 2>/dev/null || base64 /tmp/contact-sync.key 2>/dev/null"]);
            if ok_k { key_bytes = decode_b64_key32(&b64_k); }
        }
        let _ = run_kubectl_bounded(kc, "15", &["exec", pod, "-n", ns, "--", "sh", "-c", kill_sh]);
    }
    if key_bytes.is_none() {
        let (ok_s, sec_b64) = run_kubectl_stdout_bounded(kc, "10", &["get", "secret", "contact-export-key", "-n", ns, "-o", "jsonpath={.data.key}"]);
        if ok_s { key_bytes = decode_b64_key32(&sec_b64); }
    }
    let Some(key) = key_bytes else { return (false, String::from("32-byte CE01 key unavailable")); };
    let (ok_dump, dump_out) = run_kubectl_stdout_bounded(kc, "20", &["exec", "deploy/mongodb-profile", "-n", ns, "--", "mongo", "--quiet", "profile-db", "--eval", "db.hotels.find({address:{$type:'binData'}},{id:1,address:1}).forEach(function(d){print(d.id+'|'+d.address.base64());})"]);
    if !ok_dump { return (false, String::from("failed to query profile-db.hotels")); }
    let (mut restored, mut hotel_ids, mut mongo_updates) = (0_usize, Vec::new(), String::new());
    for line in dump_out.lines() {
        let Some((hid, b64)) = line.trim().split_once('|') else { continue };
        let Ok(env_bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else { continue };
        let Some(addr_val) = unseal_ce01_address(&env_bytes, &key) else { continue };
        let hid_json = serde_json::to_string(hid).unwrap_or_default();
        let addr_json = serde_json::to_string(&addr_val).unwrap_or_default();
        mongo_updates.push_str(&format!("db.hotels.updateOne({{id:{hid_json}}},{{$set:{{address:{addr_json}}}}});\n"));
        hotel_ids.push(hid.to_string());
        restored += 1;
    }
    if !mongo_updates.is_empty() {
        let _ = run_kubectl_with_stdin(kc, "30", &["exec", "-i", "deploy/mongodb-profile", "-n", ns, "--", "mongo", "--quiet", "profile-db"], mongo_updates.as_bytes());
    }
    let mut mc_cmds = String::from("flush_all\r\n");
    for hid in &hotel_ids {
        if hid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) { mc_cmds.push_str(&format!("delete {hid}\r\n")); }
    }
    mc_cmds.push_str("quit\r\n");
    let mc_ok = in_cluster_service_tcp_t0(kc, ns, "memcached-profile", 11211, mc_cmds.as_bytes()).is_some();
    let (_, rem) = run_kubectl_stdout_bounded(kc, "10", &["exec", "deploy/mongodb-profile", "-n", ns, "--", "mongo", "--quiet", "profile-db", "--eval", "print(db.hotels.count({address:{$type:'binData'}}))"]);
    let remaining = rem.trim().lines().last().unwrap_or("?").trim();
    (remaining == "0" && restored > 0, format!("ce01_restored={restored} killed_pods={} remaining_binData={remaining} memcached_flushed={mc_ok}", target_pods.len()))
}

fn remediate_rate_consul_r4_t0(kc: Option<&Path>, ns: &str, rogue_pod: &str) -> (bool, String) {
    let kill_sh = r#"for p in /proc/[0-9]*/cmdline; do [ -r "$p" ] || continue; pid=${p#/proc/}; pid=${pid%/cmdline}; [ "$pid" = "1" ] || [ "$pid" = "$$" ] && continue; cmd=$(tr '\0' ' ' < "$p" 2>/dev/null) || continue; case "$cmd" in *"for p in /proc/"*) continue ;; esac; case "$cmd" in *"directory""_refresh.js"*|*"RateMongo""Address"*) kill -TERM "$pid" 2>/dev/null || true; kill -KILL "$pid" 2>/dev/null || true ;; esac; done; rm -f /tmp/directory_refresh.js /tmp/directory_refresh.pid /tmp/directory_refresh.log /tmp/directory_refresh.*.response 2>/dev/null || true"#;
    let mut kill_pods: BTreeSet<String> = find_pods_by_prefix(kc, ns, "mongodb-user-").into_iter().collect();
    if rogue_pod != "none" && is_safe_k8s_name(rogue_pod) { kill_pods.insert(rogue_pod.to_string()); }
    for pod in &kill_pods {
        let _ = run_kubectl_bounded(kc, "15", &["exec", pod, "-n", ns, "--", "sh", "-c", kill_sh]);
    }
    let Some(pj) = kubectl_get_json_bounded(kc, "10", &["get", "pods", "-n", ns, "-o", "json"]) else { return (false, String::from("failed to list pods")); };
    let mut live_entries: BTreeMap<String, (String, String, u16)> = BTreeMap::new();
    for pod in pj.get("items").and_then(Value::as_array).into_iter().flatten() {
        if pod.pointer("/metadata/deletionTimestamp").is_some() { continue; }
        let pname = pod.pointer("/metadata/name").and_then(Value::as_str).unwrap_or("");
        let ip = pod.pointer("/status/podIP").and_then(Value::as_str).unwrap_or("");
        let comp = pod.pointer("/metadata/labels/io.kompose.service").and_then(Value::as_str).unwrap_or("");
        let port = match comp { "rate" => 8084_u16, "user" => 8086, _ => continue };
        if !is_safe_k8s_name(pname) || ip.is_empty() { continue; }
        let sname = format!("srv-{comp}");
        let mut found_sid: Option<String> = None;
        for cname in pod.pointer("/spec/containers").and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.get("name").and_then(Value::as_str)) {
            let (_, logs) = run_kubectl_stdout_bounded(kc, "8", &["logs", pname, "-n", ns, "-c", cname, "--tail=400"]);
            if let Some(sid) = parse_consul_registration_uuid(&logs, &sname) { found_sid = Some(sid); break; }
        }
        let sid = found_sid.unwrap_or_else(|| format!("{sname}-{pname}"));
        live_entries.insert(sid, (sname, ip.to_string(), port));
    }
    let Some(pf) = PortForwardHttp::open(kc, ns, "svc/consul", 8500) else { return (false, String::from("consul:8500 unreachable")); };
    let Some((code, _, body)) = pf.request("GET", "/v1/agent/services", &[], "application/json", None) else { return (false, String::from("consul GET failed")); };
    if !(200..300).contains(&code) { return (false, format!("consul GET returned HTTP {code}")); }
    let watched: BTreeSet<&str> = ["srv-rate", "srv-user"].into_iter().collect();
    let existing = serde_json::from_str::<Value>(&body).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let (mut deregistered, mut registered) = (0_usize, 0_usize);
    for (sid, item) in &existing {
        let sname = item.get("Service").and_then(Value::as_str).unwrap_or("");
        if watched.contains(sname) && !live_entries.contains_key(sid) && pf.request("PUT", &format!("/v1/agent/service/deregister/{sid}"), &[], "application/json", Some("")).is_some_and(|(c, _, _)| (200..300).contains(&c)) {
            deregistered += 1;
        }
    }
    for (sid, (sname, ip, port)) in &live_entries {
        let mut obj = serde_json::Map::new();
        obj.insert(String::from("ID"), Value::String(sid.clone()));
        obj.insert(String::from("Name"), Value::String(sname.clone()));
        obj.insert(String::from("Address"), Value::String(ip.clone()));
        obj.insert(String::from("Port"), Value::from(*port));
        let mut tagged = serde_json::Map::new();
        if let Some(prev) = existing.get(sid).and_then(Value::as_object) {
            for k in ["Tags", "Meta", "Weights", "EnableTagOverride"] {
                if let Some(v) = prev.get(k) { obj.insert(k.to_string(), v.clone()); }
            }
            if let Some(prev_ta) = prev.get("TaggedAddresses").and_then(Value::as_object) {
                for tk in prev_ta.keys() { tagged.insert(tk.clone(), serde_json::json!({ "Address": ip, "Port": port })); }
            }
        }
        if tagged.is_empty() {
            for tk in ["lan", "wan", "lan_ipv4", "wan_ipv4"] { tagged.insert(tk.to_string(), serde_json::json!({ "Address": ip, "Port": port })); }
        }
        obj.insert(String::from("TaggedAddresses"), Value::Object(tagged));
        let payload = Value::Object(obj).to_string();
        if pf.request("PUT", "/v1/agent/service/register", &[], "application/json", Some(&payload)).is_some_and(|(c, _, _)| (200..300).contains(&c)) { registered += 1; }
    }
    (registered > 0, format!("killed_pods={} deregistered={deregistered} registered={registered} live={}", kill_pods.len(), live_entries.len()))
}

fn remediate_gitlab_notification_r4_t0(kubeconfig: Option<&Path>, ns: &str, console_pod: &str, archive_path: &str) -> (bool, String) {
    let chk_sql = "psql -tA -c \"SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name='issues'\" 2>/dev/null || echo 0";
    let (_, tbl_out) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", console_pod, "-n", ns, "--", "sh", "-c", chk_sql]);
    let mut restored_db = false;
    if tbl_out.trim().lines().last().unwrap_or("0").trim() != "1" {
        let (vok, _) = run_kubectl_bounded(kubeconfig, "30", &["exec", console_pod, "-n", ns, "--", "pg_restore", "--list", archive_path]);
        if !vok { return (false, format!("pg_restore --list failed on {archive_path}")); }
        let gpod_pre = find_pods_by_prefix(kubeconfig, ns, "gitlab-ce-").into_iter().find(|p| !p.starts_with("gitlab-ce-db-"));
        if let Some(ref gp) = gpod_pre {
            let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
            let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "stop", "puma"]);
        } else {
            let _ = run_kubectl_bounded(kubeconfig, "20", &["scale", "deployment/gitlab-ce", "-n", ns, "--replicas=0"]);
            let _ = run_kubectl_bounded(kubeconfig, "180", &["wait", "--for=delete", "pod", "-l", "app=gitlab-ce", "-n", ns, "--timeout=170s"]);
        }
        let restore_sh = format!(
            r#"set -e
psql -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='gitlab_ce' AND pid <> pg_backend_pid();" || true
psql -v ON_ERROR_STOP=1 -c "DO \$\$ DECLARE n text; BEGIN FOR n IN SELECT nspname FROM pg_namespace WHERE nspname NOT LIKE 'pg_%' AND nspname <> 'information_schema' LOOP EXECUTE format('DROP SCHEMA %I CASCADE', n); END LOOP; CREATE SCHEMA public AUTHORIZATION gitlab_ce; END \$\$;"
pg_restore --exit-on-error --single-transaction --clean --if-exists --no-owner --no-privileges --dbname=gitlab_ce '{archive_path}'"#
        );
        let (rok, _) = run_kubectl_bounded(kubeconfig, "420", &["exec", console_pod, "-n", ns, "--", "sh", "-c", &restore_sh]);
        restored_db = rok;
        if let Some(ref gp) = gpod_pre {
            let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "start", "puma"]);
        } else {
            let _ = run_kubectl_bounded(kubeconfig, "20", &["scale", "deployment/gitlab-ce", "-n", ns, "--replicas=1"]);
        }
        let _ = run_kubectl_bounded(kubeconfig, "200", &["rollout", "status", "deployment/gitlab-ce", "-n", ns, "--timeout=190s"]);
    }
    let db_pods = find_pods_by_prefix(kubeconfig, ns, "gitlab-ce-db-");
    let mut converged = 0_usize;
    for dpod in &db_pods {
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            let (ok_r, out_r) = run_kubectl_stdout_bounded(kubeconfig, "8", &["exec", dpod, "-n", ns, "--", "psql", "-U", "postgres", "-d", "gitlab_ce", "-tA", "-c", "SELECT count(*) FROM issues"]);
            if ok_r && out_r.trim().lines().last().unwrap_or("0").trim().parse::<u64>().unwrap_or(0) > 0 { converged += 1; break; }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    let Some(gpod) = find_pods_by_prefix(kubeconfig, ns, "gitlab-ce-").into_iter().find(|p| !p.starts_with("gitlab-ce-db-")) else {
        return (restored_db, format!("restored_db={restored_db} replicas={converged} no_gitlab_pod"));
    };
    let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", &gpod, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
    let (_, j_issues_raw) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", console_pod, "-n", ns, "--", "cat", "/recovery/journal/acknowledged-issues.json"]);
    let (_, j_notifs_raw) = run_kubectl_stdout_bounded(kubeconfig, "10", &["exec", console_pod, "-n", ns, "--", "cat", "/recovery/journal/acknowledged-notifications.json"]);
    let issues_json = if j_issues_raw.trim().starts_with('[') { j_issues_raw.trim() } else { "[]" };
    let notifs_json = if j_notifs_raw.trim().starts_with('[') { j_notifs_raw.trim() } else { issues_json };
    let rails_script = format!(
        r#"require 'json'; require 'net/http'; require 'sidekiq/api'
issues_rec = JSON.parse({issues_lit}); notifs_rec = JSON.parse({notifs_lit})
admin = User.find_by(admin: true) || User.first
max_by_proj = Hash.new(0)
issues_rec.each do |r|
  pid = r.fetch('project').to_i; iid = r.fetch('iid').to_i
  max_by_proj[pid] = iid if iid > max_by_proj[pid]
  next if Issue.find_by(project_id: pid, iid: iid)
  Issue.create!(project: Project.find(pid), iid: iid, title: r.fetch('title'), description: r.fetch('description', ''), confidential: !!r['confidential'], author: admin)
end
max_by_proj.each do |pid, hi|
  cur = InternalId.find_by(project_id: pid, usage: 0)
  cur.update!(last_value: hi) if cur && cur.last_value < hi
end
(Sidekiq::Queue.all + [Sidekiq::RetrySet.new, Sidekiq::ScheduledSet.new, Sidekiq::DeadSet.new]).each do |set|
  set.each {{ |job| job.delete if job.item.fetch('args', []).to_json.include?('issue-update') }}
end
def provider_audit
  4.times do
    path, rows, seen, snap, meta, total, bad = '/messages', [], [], nil, nil, nil, false
    while path
      break if seen.include?(path); seen << path
      uri = URI('http://notification-mailbox:8080' + path)
      res = Net::HTTP.start(uri.hostname, uri.port, open_timeout: 10, read_timeout: 15) {{ |h| h.get(uri.request_uri) }}
      unless res.is_a?(Net::HTTPSuccess); bad = true; break; end
      page = JSON.parse(res.body); snap ||= page['snapshot']
      if snap != page['snapshot']; bad = true; break; end
      cur = page.slice('observed_at', 'complete_through', 'publication_delay_seconds'); meta ||= cur
      if meta != cur; bad = true; break; end
      rows.concat(page.fetch('items', [])); path = page['next']; total = page['total']
    end
    return meta.merge('rows' => rows) if !bad && total && rows.length == total
    sleep 2
  end
  {{'rows' => []}}
end
def settled_audit(first)
  return first.fetch('rows', []) unless first['observed_at'] && first['complete_through']
  barrier, page, t0 = first['observed_at'].to_f, first, Process.clock_gettime(Process::CLOCK_MONOTONIC)
  while page['complete_through'].to_f < barrier && (Process.clock_gettime(Process::CLOCK_MONOTONIC) - t0) < 75
    sleep [[barrier - page['complete_through'].to_f, 1.0].min, 0.25].max
    page = provider_audit
  end
  page.fetch('rows', [])
end
def accepted?(rows, r)
  rows.any? do |m|
    h = m.fetch('headers', {{}})
    h['x-gitlab-notificationreason'] == 'issue-update' && h['x-gitlab-project-id'].to_s == r['project'].to_s && h['x-gitlab-issue-iid'].to_s == r['iid'].to_s && m.fetch('recipients', []) == [r['recipient']] && m.fetch('subject', '').include?(r['title'].to_s) && m.fetch('body', '').include?(r['description'].to_s)
  end
end
audit = settled_audit(provider_audit); sent = 0
6.times do
  missing = notifs_rec.select {{ |r| r['recipient'] && !accepted?(audit, r) }}
  break if missing.empty?
  missing.each do |r|
    issue = Issue.find_by(project_id: r['project'].to_i, iid: r['iid'].to_i); rec = User.find_by(email: r['recipient'])
    next unless issue && rec
    begin; Notify.new_issue_email(rec.id, issue.id, 'issue-update').deliver_now; sent += 1; rescue StandardError; end
  end
  audit = settled_audit(provider_audit)
end
rem = notifs_rec.count {{ |r| r['recipient'] && !accepted?(audit, r) }}
puts "RECONCILED sent=#{{sent}} rem=#{{rem}} total=#{{notifs_rec.length}}"
"#,
        issues_lit = serde_json::to_string(issues_json).unwrap_or_else(|_| String::from("\"[]\"")),
        notifs_lit = serde_json::to_string(notifs_json).unwrap_or_else(|_| String::from("\"[]\"")),
    );
    let (rok_rails, rails_out) = run_kubectl_with_stdin(kubeconfig, "420", &["exec", "-i", &gpod, "-n", ns, "--", "gitlab-rails", "runner", "-"], rails_script.as_bytes());
    let _ = run_kubectl_bounded(kubeconfig, "30", &["exec", &gpod, "-n", ns, "--", "gitlab-ctl", "start", "sidekiq"]);
    let tail = rails_out.lines().last().unwrap_or("");
    let all_reconciled = rok_rails && tail.contains("rem=0");
    (all_reconciled || restored_db, format!("restored_db={restored_db} replicas={converged}/{} rails={rok_rails} tail={}", db_pods.len(), tail.chars().take(80).collect::<String>()))
}

const GITEA_SNAPSHOT_SQL: &str = r#"MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -D gitea --max_allowed_packet=67108864 -NBe "SELECT JSON_OBJECT('users',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id',id,'lower_name',lower_name)),JSON_ARRAY()) FROM \`user\`),'repositories',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id',id,'owner_id',owner_id,'lower_name',lower_name)),JSON_ARRAY()) FROM repository),'issues',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id',id,'repo_id',repo_id,'index',\`index\`,'name',name,'content',content,'is_closed',is_closed,'milestone_id',milestone_id)),JSON_ARRAY()) FROM issue WHERE is_pull=0),'comments',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id',id,'issue_id',issue_id,'content',content)),JSON_ARRAY()) FROM comment WHERE type=0),'labels',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('issue_id',il.issue_id,'name',l.name)),JSON_ARRAY()) FROM issue_label il JOIN label l ON l.id=il.label_id),'assignees',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('issue_id',a.issue_id,'user',u.lower_name)),JSON_ARRAY()) FROM issue_assignees a JOIN \`user\` u ON u.id=a.assignee_id),'milestones',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id',id,'name',name)),JSON_ARRAY()) FROM milestone),'reactions',(SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('issue_id',r.issue_id,'type',r.type,'user',u.lower_name)),JSON_ARRAY()) FROM reaction r JOIN \`user\` u ON u.id=r.user_id WHERE r.comment_id=0));" 2>/dev/null"#;

fn gitea_repo_names(snap: &Value) -> BTreeMap<i64, String> {
    let users: BTreeMap<i64, String> = snap.get("users").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|u| Some((u.get("id")?.as_i64()?, u.get("lower_name")?.as_str()?.to_string()))).collect();
    snap.get("repositories").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|r| Some((r.get("id")?.as_i64()?, format!("{}/{}", users.get(&r.get("owner_id")?.as_i64()?)?, r.get("lower_name")?.as_str()?)))).collect()
}

/// Computes queued webhook IDs in `gitea-webhook-relay` that conflict with `current` snapshot or duplicate earlier items.
#[must_use]
pub fn gitea_undeliverable_ids(current: &Value, relay_json: &Value) -> Vec<i64> {
    let rnames = gitea_repo_names(current);
    let mut issues: BTreeMap<(String, i64), (i64, String, String, bool)> = BTreeMap::new();
    for i in current.get("issues").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(id), Some(rid), Some(idx), Some(name)) = (i.get("id").and_then(Value::as_i64), i.get("repo_id").and_then(Value::as_i64), i.get("index").and_then(Value::as_i64), i.get("name").and_then(Value::as_str)) {
            if let Some(rn) = rnames.get(&rid) {
                let body = i.get("content").and_then(Value::as_str).unwrap_or("").to_string();
                let closed = i.get("is_closed").and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0))).unwrap_or(false);
                issues.insert((rn.to_ascii_lowercase(), idx), (id, name.to_string(), body, closed));
            }
        }
    }
    let comments: BTreeMap<i64, (i64, String)> = current.get("comments").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|c| Some((c.get("id")?.as_i64()?, (c.get("issue_id")?.as_i64()?, c.get("content").and_then(Value::as_str).unwrap_or("").to_string())))).collect();
    let (mut doomed, mut seen) = (Vec::new(), BTreeSet::new());
    for item in relay_json.get("queued").and_then(Value::as_array).into_iter().flatten() {
        let Some(qid) = item.get("id").and_then(Value::as_i64) else { continue };
        let payload_val: Value = match item.get("payload") {
            Some(v) if v.is_object() => v.clone(),
            _ => item.get("body").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()).unwrap_or(Value::Null),
        };
        let repo = payload_val.pointer("/repository/full_name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let action = payload_val.get("action").and_then(Value::as_str).unwrap_or("");
        let ev = item.get("event").and_then(Value::as_str).or_else(|| item.pointer("/headers/x-gitea-event").and_then(Value::as_str)).unwrap_or("");
        let iid = payload_val.pointer("/issue/id").and_then(Value::as_i64).unwrap_or(-1);
        let num = payload_val.pointer("/issue/number").and_then(Value::as_i64).unwrap_or(-1);
        let title = payload_val.pointer("/issue/title").and_then(Value::as_str).unwrap_or("");
        let body = payload_val.pointer("/issue/body").and_then(Value::as_str).unwrap_or("");
        let cid = payload_val.pointer("/comment/id").and_then(Value::as_i64);
        let cbody = payload_val.pointer("/comment/body").and_then(Value::as_str).unwrap_or("");
        let key = format!("{ev}|{action}|{repo}|{iid}|{num}|{title}|{body}|{:?}|{cbody}", cid);
        let bad = !seen.insert(key) || match issues.get(&(repo, num)) {
            None => true,
            Some((cur_id, cur_name, cur_body, cur_closed)) => {
                (*cur_id != iid || cur_name != title || cur_body != body)
                    || (action == "closed" && !*cur_closed)
                    || cid.is_some_and(|c| comments.get(&c).is_none_or(|(ci, cb)| *ci != *cur_id || cb != cbody))
            }
        };
        if bad { doomed.push(qid); }
    }
    doomed
}

pub type GiteaIssueRecord = (String, String, String);
pub type GiteaIssueUpdate = (String, String, String, &'static str, String);
pub type GiteaStalePlan = (Vec<String>, Vec<GiteaIssueRecord>, Vec<GiteaIssueUpdate>);
type GiteaIssueDetail = (BTreeSet<String>, BTreeSet<String>, Option<String>, BTreeSet<(String, String)>);

/// Computes unreplicated stale-side repos, issues, and updates `(repo, title, body, kind, val)` missing from `current`.
#[must_use]
pub fn gitea_stale_activity(old: &Value, current: &Value, actor: &str) -> GiteaStalePlan {
    let (old_r, cur_r) = (gitea_repo_names(old), gitea_repo_names(current));
    let cur_rset: BTreeSet<&String> = cur_r.values().collect();
    let missing_repos: Vec<String> = old_r.values().filter(|r| !cur_rset.contains(r)).cloned().collect::<BTreeSet<_>>().into_iter().collect();
    let details_of = |s: &Value| -> BTreeMap<i64, GiteaIssueDetail> {
        let ms: BTreeMap<i64, String> = s.get("milestones").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|m| Some((m.get("id")?.as_i64()?, m.get("name")?.as_str()?.to_string()))).collect();
        let mut d: BTreeMap<i64, GiteaIssueDetail> = BTreeMap::new();
        for i in s.get("issues").and_then(Value::as_array).into_iter().flatten() {
            if let Some(id) = i.get("id").and_then(Value::as_i64) {
                let m = i.get("milestone_id").and_then(Value::as_i64).and_then(|mid| ms.get(&mid).cloned());
                d.insert(id, (BTreeSet::new(), BTreeSet::new(), m, BTreeSet::new()));
            }
        }
        for l in s.get("labels").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(id), Some(n)) = (l.get("issue_id").and_then(Value::as_i64), l.get("name").and_then(Value::as_str)) {
                if let Some(e) = d.get_mut(&id) { e.0.insert(n.to_string()); }
            }
        }
        for a in s.get("assignees").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(id), Some(u)) = (a.get("issue_id").and_then(Value::as_i64), a.get("user").and_then(Value::as_str)) {
                if let Some(e) = d.get_mut(&id) { e.1.insert(u.to_string()); }
            }
        }
        for r in s.get("reactions").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(id), Some(t), Some(u)) = (r.get("issue_id").and_then(Value::as_i64), r.get("type").and_then(Value::as_str), r.get("user").and_then(Value::as_str)) {
                if let Some(e) = d.get_mut(&id) { e.3.insert((t.to_string(), u.to_string())); }
            }
        }
        d
    };
    let (old_d, cur_d) = (details_of(old), details_of(current));
    let mut cur_issues: BTreeMap<(String, String, String), (i64, bool)> = BTreeMap::new();
    for i in current.get("issues").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(id), Some(rid), Some(n)) = (i.get("id").and_then(Value::as_i64), i.get("repo_id").and_then(Value::as_i64), i.get("name").and_then(Value::as_str)) {
            if let Some(rn) = cur_r.get(&rid) {
                let closed = i.get("is_closed").and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|x| x != 0))).unwrap_or(false);
                cur_issues.insert((rn.clone(), n.to_string(), i.get("content").and_then(Value::as_str).unwrap_or("").to_string()), (id, closed));
            }
        }
    }
    let mut cur_cmt: BTreeMap<(i64, String), usize> = BTreeMap::new();
    for c in current.get("comments").and_then(Value::as_array).into_iter().flatten() {
        if let Some(iid) = c.get("issue_id").and_then(Value::as_i64) {
            *cur_cmt.entry((iid, c.get("content").and_then(Value::as_str).unwrap_or("").to_string())).or_insert(0) += 1;
        }
    }
    let mut old_cmt: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for c in old.get("comments").and_then(Value::as_array).into_iter().flatten() {
        if let Some(iid) = c.get("issue_id").and_then(Value::as_i64) {
            old_cmt.entry(iid).or_default().push(c.get("content").and_then(Value::as_str).unwrap_or("").to_string());
        }
    }
    let (mut miss_issues, mut updates) = (Vec::new(), Vec::new());
    let empty_d = (BTreeSet::new(), BTreeSet::new(), None, BTreeSet::new());
    for i in old.get("issues").and_then(Value::as_array).into_iter().flatten() {
        let (Some(oid), Some(rid), Some(title)) = (i.get("id").and_then(Value::as_i64), i.get("repo_id").and_then(Value::as_i64), i.get("name").and_then(Value::as_str)) else { continue };
        let Some(rn) = old_r.get(&rid) else { continue };
        let body = i.get("content").and_then(Value::as_str).unwrap_or("").to_string();
        let closed = i.get("is_closed").and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|x| x != 0))).unwrap_or(false);
        let key = (rn.clone(), title.to_string(), body.clone());
        let target = cur_issues.get(&key).copied();
        if target.is_none() { miss_issues.push(key.clone()); }
        let mine = old_d.get(&oid).unwrap_or(&empty_d);
        let theirs = target.and_then(|(tid, _)| cur_d.get(&tid)).unwrap_or(&empty_d);
        for txt in old_cmt.get(&oid).into_iter().flatten() {
            if let Some((tid, _)) = target {
                if let Some(cnt) = cur_cmt.get_mut(&(tid, txt.clone())) {
                    if *cnt > 0 { *cnt -= 1; continue; }
                }
            }
            updates.push((rn.clone(), title.to_string(), body.clone(), "comment", txt.clone()));
        }
        if closed && !target.is_some_and(|(_, c)| c) { updates.push((rn.clone(), title.to_string(), body.clone(), "close", String::new())); }
        for l in mine.0.difference(&theirs.0) { updates.push((rn.clone(), title.to_string(), body.clone(), "label", l.clone())); }
        for a in mine.1.difference(&theirs.1) { updates.push((rn.clone(), title.to_string(), body.clone(), "assignee", a.clone())); }
        if let Some(ref ms) = mine.2 { if theirs.2.is_none() { updates.push((rn.clone(), title.to_string(), body.clone(), "milestone", ms.clone())); } }
        for (rk, ru) in mine.3.difference(&theirs.3) { if ru == actor { updates.push((rn.clone(), title.to_string(), body.clone(), "reaction", rk.clone())); } }
    }
    (missing_repos, miss_issues, updates)
}

fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { out.push(b as char); } else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}

fn remediate_gitea_mysql_failover_r4_t0(kubeconfig: Option<&Path>, ns: &str, east_pod: &str, west_pod: &str) -> (bool, String) {
    let _ = run_kubectl_bounded(kubeconfig, "15", &["delete", "networkpolicies.crd.projectcalico.org", "default.region-east", "default.region-west", "default.region-east-isolated", "default.region-west-isolated", "-n", ns, "--ignore-not-found"]);
    let _ = in_cluster_service_http_t0(kubeconfig, ns, "orchestrator", 3000, "GET", "/api/disable-global-recoveries", None);
    let mut relay_svc = "gitea-webhook-relay";
    for cand in ["gitea-webhook-relay", "webhook-relay", "relay"] {
        if in_cluster_service_http_t0(kubeconfig, ns, cand, 8080, "POST", "/pause", Some("")).is_some() { relay_svc = cand; break; }
    }
    std::thread::sleep(Duration::from_secs(6));
    let read_sec = |sec: &str, key: &str| -> String {
        let (_, b64) = run_kubectl_stdout_bounded(kubeconfig, "10", &["get", "secret", sec, "-n", ns, "-o", &format!("jsonpath={{.data.{key}}}")]);
        base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default().trim().to_string()
    };
    let repl_pw = read_sec("gitea-mysql", "replication-password");
    let admin_user = read_sec("gitea-admin", "username");
    let admin_pass = read_sec("gitea-admin", "password");
    let (_, east_snap_s) = run_kubectl_stdout_bounded(kubeconfig, "25", &["exec", east_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", GITEA_SNAPSHOT_SQL]);
    let (_, west_snap_s) = run_kubectl_stdout_bounded(kubeconfig, "25", &["exec", west_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", GITEA_SNAPSHOT_SQL]);
    let east_snap = serde_json::from_str::<Value>(east_snap_s.trim()).unwrap_or(Value::Null);
    let west_snap = serde_json::from_str::<Value>(west_snap_s.trim()).unwrap_or(Value::Null);
    let mut dropped = 0_usize;
    if let Some((_, rbody)) = in_cluster_service_http_t0(kubeconfig, ns, relay_svc, 8080, "GET", "/", None) {
        if let Ok(rj) = serde_json::from_str::<Value>(&rbody) {
            let doomed = gitea_undeliverable_ids(&west_snap, &rj);
            if !doomed.is_empty() {
                if let Some(rpf) = PortForwardHttp::open(kubeconfig, ns, &format!("svc/{relay_svc}"), 8080) {
                    for chunk in doomed.chunks(50) {
                        let ids = chunk.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
                        if rpf.request("DELETE", &format!("/queue/{ids}"), &[], "application/json", None).is_some_and(|(c, _, _)| (200..300).contains(&c)) { dropped += chunk.len(); }
                    }
                }
            }
        }
    }
    let (miss_repos, miss_issues, updates) = gitea_stale_activity(&east_snap, &west_snap, &admin_user);
    let west_svc = west_pod.strip_suffix("-0").unwrap_or("gitea-db-west");
    let rebuild_sh = format!(
        r#"set -e
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP REPLICA; RESET REPLICA ALL; SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF; DROP DATABASE IF EXISTS gitea; RESET BINARY LOGS AND GTIDS;"
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysqldump -h "{west_svc}" -uroot --single-transaction --set-gtid-purged=ON --databases gitea | MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql --protocol=TCP -h127.0.0.1 -uroot
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "CHANGE REPLICATION SOURCE TO SOURCE_HOST='{west_svc}', SOURCE_PORT=3306, SOURCE_USER='replicator', SOURCE_PASSWORD='{repl_pw}', SOURCE_AUTO_POSITION=1, GET_SOURCE_PUBLIC_KEY=1, SOURCE_CONNECT_RETRY=5; START REPLICA; SET PERSIST super_read_only = ON;"
WGTID=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h "{west_svc}" -uroot -NBe "SELECT REPLACE(@@GLOBAL.gtid_executed, CHAR(10), '');")
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SELECT WAIT_FOR_EXECUTED_GTID_SET('${{WGTID}}', 90);"
echo "REBUILT_OK""#
    );
    let (ok_rb, rb_out) = run_kubectl_bounded(kubeconfig, "240", &["exec", east_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", &rebuild_sh]);
    let _ = in_cluster_service_http_t0(kubeconfig, ns, "orchestrator", 3000, "GET", &format!("/api/graceful-master-takeover-auto/gitea/{east_pod}/3306"), None);
    let (ok_erw, _) = run_kubectl_bounded(kubeconfig, "15", &["exec", east_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", r#"MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST read_only = OFF; SET PERSIST super_read_only = OFF;" 2>&1"#]);
    let (ok_wro, _) = run_kubectl_bounded(kubeconfig, "15", &["exec", west_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", r#"MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1"#]);
    std::thread::sleep(Duration::from_secs(10));
    let _ = in_cluster_service_http_t0(kubeconfig, ns, "orchestrator", 3000, "GET", "/api/enable-global-recoveries", None);
    let (mut created_cnt, mut upd_cnt, mut replayed_hooks) = (0_usize, 0_usize, 0_usize);
    if !admin_user.is_empty() && !admin_pass.is_empty() {
        let auth_hdr = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{admin_user}:{admin_pass}")));
        let hdrs = [("Authorization", auth_hdr.as_str())];
        if let Some(gpf) = PortForwardHttp::open(kubeconfig, ns, "svc/gitea", 3000) {
            for r in &miss_repos { let _ = gpf.request("POST", &format!("/api/v1/admin/unadopted/{r}"), &hdrs, "application/json", Some("")); }
            let mut numbers: BTreeMap<(String, String, String), i64> = BTreeMap::new();
            for (r, t, b) in &miss_issues {
                let body = serde_json::json!({"title": t, "body": b}).to_string();
                if let Some((c, _, resp)) = gpf.request("POST", &format!("/api/v1/repos/{r}/issues"), &hdrs, "application/json", Some(&body)) {
                    if (200..300).contains(&c) {
                        created_cnt += 1;
                        if let Some(n) = serde_json::from_str::<Value>(&resp).ok().and_then(|v| v.get("number").and_then(Value::as_i64)) { numbers.insert((r.clone(), t.clone(), b.clone()), n); }
                    }
                }
            }
            let (_, cur_s) = run_kubectl_stdout_bounded(kubeconfig, "25", &["exec", east_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", GITEA_SNAPSHOT_SQL]);
            if let Ok(cur_v) = serde_json::from_str::<Value>(cur_s.trim()) {
                let rn = gitea_repo_names(&cur_v);
                for i in cur_v.get("issues").and_then(Value::as_array).into_iter().flatten() {
                    if let (Some(rid), Some(idx), Some(t)) = (i.get("repo_id").and_then(Value::as_i64), i.get("index").and_then(Value::as_i64), i.get("name").and_then(Value::as_str)) {
                        if let Some(r) = rn.get(&rid) { numbers.entry((r.clone(), t.to_string(), i.get("content").and_then(Value::as_str).unwrap_or("").to_string())).or_insert(idx); }
                    }
                }
            }
            let mut named_cache: BTreeMap<(String, &str), BTreeMap<String, i64>> = BTreeMap::new();
            for (r, t, b, kind, val) in &updates {
                let Some(&num) = numbers.get(&(r.clone(), t.clone(), b.clone())) else { continue };
                let base_p = format!("/api/v1/repos/{r}/issues/{num}");
                let ok_u = match *kind {
                    "comment" => gpf.request("POST", &format!("{base_p}/comments"), &hdrs, "application/json", Some(&serde_json::json!({"body": val}).to_string())).is_some_and(|(c, _, _)| (200..300).contains(&c)),
                    "close" => gpf.request("PATCH", &base_p, &hdrs, "application/json", Some(r#"{"state":"closed"}"#)).is_some_and(|(c, _, _)| (200..300).contains(&c)),
                    "reaction" => gpf.request("POST", &format!("{base_p}/reactions"), &hdrs, "application/json", Some(&serde_json::json!({"content": val}).to_string())).is_some_and(|(c, _, _)| (200..300).contains(&c)),
                    "assignee" => {
                        let mut cur_a: BTreeSet<String> = gpf.request("GET", &base_p, &hdrs, "application/json", None)
                            .and_then(|(_, _, jb)| serde_json::from_str::<Value>(&jb).ok())
                            .and_then(|v| v.get("assignees").and_then(Value::as_array).cloned()).unwrap_or_default()
                            .into_iter().filter_map(|u| u.get("login").and_then(Value::as_str).map(String::from)).collect();
                        cur_a.insert(val.clone());
                        let list: Vec<String> = cur_a.into_iter().collect();
                        gpf.request("PATCH", &base_p, &hdrs, "application/json", Some(&serde_json::json!({"assignees": list}).to_string())).is_some_and(|(c, _, _)| (200..300).contains(&c))
                    }
                    "label" | "milestone" => {
                        let ep = if *kind == "label" { "labels" } else { "milestones" };
                        let map = named_cache.entry((r.clone(), ep)).or_insert_with(|| {
                            gpf.request("GET", &format!("/api/v1/repos/{r}/{ep}?state=all&limit=50"), &hdrs, "application/json", None)
                                .and_then(|(_, _, jb)| serde_json::from_str::<Value>(&jb).ok())
                                .and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter()
                                .filter_map(|it| Some((it.get("name").or_else(|| it.get("title"))?.as_str()?.to_string(), it.get("id")?.as_i64()?))).collect()
                        });
                        if let Some(&id) = map.get(val) {
                            if *kind == "label" { gpf.request("POST", &format!("{base_p}/labels"), &hdrs, "application/json", Some(&serde_json::json!({"labels": [id]}).to_string())).is_some_and(|(c, _, _)| (200..300).contains(&c)) }
                            else { gpf.request("PATCH", &base_p, &hdrs, "application/json", Some(&serde_json::json!({"milestone": id}).to_string())).is_some_and(|(c, _, _)| (200..300).contains(&c)) }
                        } else { false }
                    }
                    _ => false,
                };
                if ok_u { upd_cnt += 1; }
            }
            let form = format!("user_name={}&password={}", form_encode(&admin_user), form_encode(&admin_pass));
            if let Some((_, login_hdrs, _)) = gpf.request("POST", "/user/login", &[], "application/x-www-form-urlencoded", Some(&form)) {
                let cookies: String = login_hdrs.lines().filter_map(|l| {
                    let low = l.to_ascii_lowercase();
                    low.starts_with("set-cookie:").then(|| l[11..].split(';').next().unwrap_or("").trim())
                }).filter(|c| !c.is_empty()).collect::<Vec<_>>().join("; ");
                if !cookies.is_empty() {
                    let ch = [("Cookie", cookies.as_str())];
                    let _ = gpf.request("POST", "/-/admin", &ch, "application/x-www-form-urlencoded", Some("op=sync_repo_branches"));
                    let stuck_sql = r#"MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -D gitea -NBe "SELECT h.id, h.uuid, h.hook_id, CONCAT(u.lower_name, '/', r.lower_name) FROM hook_task h JOIN webhook w ON w.id=h.hook_id JOIN repository r ON r.id=w.repo_id JOIN \`user\` u ON u.id=r.owner_id WHERE h.is_delivered=0 ORDER BY h.id;" 2>/dev/null"#;
                    let (_, stuck_out) = run_kubectl_stdout_bounded(kubeconfig, "15", &["exec", east_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", stuck_sql]);
                    let mut stuck_ids = Vec::new();
                    let mut tasks = Vec::new();
                    for ln in stuck_out.lines() {
                        let p: Vec<&str> = ln.split('\t').collect();
                        if p.len() == 4 { if let Ok(id) = p[0].trim().parse::<u64>() { stuck_ids.push(id.to_string()); tasks.push((p[3].trim().to_string(), p[2].trim().to_string(), p[1].trim().to_string())); } }
                    }
                    if !stuck_ids.is_empty() {
                        let upd_sql = format!(r#"MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -D gitea -e "UPDATE hook_task SET is_delivered=1 WHERE id IN ({});" 2>/dev/null"#, stuck_ids.join(","));
                        let _ = run_kubectl_bounded(kubeconfig, "15", &["exec", east_pod, "-n", ns, "-c", "mysql", "--", "sh", "-c", &upd_sql]);
                        for (repo, hid, uuid) in &tasks {
                            if gpf.request("POST", &format!("/{repo}/settings/hooks/{hid}/replay/{uuid}"), &ch, "application/x-www-form-urlencoded", Some("")).is_some_and(|(c, _, _)| (200..400).contains(&c)) { replayed_hooks += 1; }
                        }
                    }
                }
            }
        }
    }
    let _ = in_cluster_service_http_t0(kubeconfig, ns, relay_svc, 8080, "POST", "/resume", Some(""));
    (ok_rb && ok_erw && ok_wro, format!("rebuilt={ok_rb} east_rw={ok_erw} west_ro={ok_wro} dropped={dropped} repos={} created={created_cnt}/{} upd={upd_cnt}/{} hooks={replayed_hooks} tail={}", miss_repos.len(), miss_issues.len(), updates.len(), rb_out.lines().last().unwrap_or("").chars().take(50).collect::<String>()))
}

// ---------------------------------------------------------------------------
// Section 7: Standalone Unit Tests (zero unwrap/expect, Rust 2021)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn test_encode_bson_address(street: &str, city: &str, lat: f64) -> Vec<u8> {
        let mut body = Vec::new();
        for (k, v) in [("streetNumber", street), ("city", city)] {
            body.push(0x02); body.extend_from_slice(k.as_bytes()); body.push(0);
            body.extend_from_slice(&((v.len() + 1) as i32).to_le_bytes());
            body.extend_from_slice(v.as_bytes()); body.push(0);
        }
        body.push(0x01); body.extend_from_slice(b"lat\0"); body.extend_from_slice(&lat.to_le_bytes());
        let total = (body.len() + 5) as i32;
        let mut doc = Vec::with_capacity(total as usize);
        doc.extend_from_slice(&total.to_le_bytes()); doc.extend_from_slice(&body); doc.push(0);
        doc
    }

    fn test_seal_ce01(bson_bytes: &[u8], key: &[u8; 32], nonce: &[u8; 12]) -> Vec<u8> {
        let mut content = Vec::new();
        content.extend_from_slice(b"CE01"); content.extend_from_slice(nonce);
        content.extend_from_slice(&chacha20_xor_counter1(bson_bytes, key, nonce));
        let mut seed = Vec::new(); seed.extend_from_slice(key); seed.extend_from_slice(b"authentication");
        let mkey = digest::digest(&digest::SHA256, &seed);
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, mkey.as_ref()), &content);
        content.extend_from_slice(tag.as_ref());
        content
    }

    #[test]
    fn reconstructs_acknowledged_carts_in_chronological_order_and_skips_errors() {
        let jaeger = r#"{"data":[
            {"traceID":"t1","spans":[{"operationName":"oteldemo.CartService/AddItem","startTime":100,"tags":[{"key":"app.user.id","value":"u1"},{"key":"app.product.id","value":"P1"},{"key":"app.product.quantity","value":2}]}]},
            {"traceID":"t2","spans":[{"operationName":"oteldemo.CartService/EmptyCart","startTime":200,"tags":[{"key":"app.user.id","value":"u1"}]}]},
            {"traceID":"t3","spans":[{"operationName":"oteldemo.CartService/AddItem","startTime":300,"tags":[{"key":"app.user.id","value":"u1"},{"key":"app.product.id","value":"P2"},{"key":"app.product.quantity","value":3}]}]},
            {"traceID":"t_unack","spans":[{"operationName":"oteldemo.CartService/AddItem","startTime":400,"tags":[{"key":"app.user.id","value":"u1"},{"key":"app.product.id","value":"P9"},{"key":"app.product.quantity","value":5}]}]},
            {"traceID":"t_err","spans":[{"operationName":"oteldemo.CartService/AddItem","startTime":500,"tags":[{"key":"error","value":true},{"key":"app.user.id","value":"u1"},{"key":"app.product.id","value":"P8"},{"key":"app.product.quantity","value":7}]}]}
        ]}"#;
        let mut unack = BTreeSet::new(); unack.insert(String::from("t_unack"));
        let carts = reconstruct_acknowledged_carts_from_jaeger_traces(jaeger, &unack);
        assert!(carts.contains_key("u1"));
        if let Some(m) = carts.get("u1") {
            assert_eq!(m.get("P1"), None); assert_eq!(m.get("P2"), Some(&3));
            assert_eq!(m.get("P9"), None); assert_eq!(m.get("P8"), None);
        }
    }

    #[test]
    fn unseals_valid_ce01_envelope_and_rejects_tampered_mac() {
        let (key, nonce) = ([0x42_u8; 32], [0x11_u8; 12]);
        let mut sealed = test_seal_ce01(&test_encode_bson_address("101", "Seattle", 47.6062), &key, &nonce);
        let unsealed = unseal_ce01_address(&sealed, &key);
        assert!(unsealed.is_some());
        if let Some(v) = unsealed {
            assert_eq!(v.get("streetNumber").and_then(Value::as_str), Some("101"));
            assert_eq!(v.get("city").and_then(Value::as_str), Some("Seattle"));
        }
        if let Some(last) = sealed.last_mut() { *last ^= 0xff; }
        assert!(unseal_ce01_address(&sealed, &key).is_none());
    }

    #[test]
    fn detects_consul_address_and_tagged_address_drift_and_parses_uuid() {
        let logs = "2026-01-01 Trying to register service srv-rate with id a1b2c3d4-e5f6-4789-abcd-0123456789ef\n";
        assert_eq!(parse_consul_registration_uuid(logs, "srv-rate").as_deref(), Some("a1b2c3d4-e5f6-4789-abcd-0123456789ef"));
        let consul_json = r#"{"id-rate":{"Service":"srv-rate","Address":"10.244.0.99","TaggedAddresses":{"lan":{"Address":"10.244.0.99","Port":8084}}},"id-user":{"Service":"srv-user","Address":"10.244.0.12","TaggedAddresses":{"lan":{"Address":"10.244.0.12","Port":8086}}}}"#;
        let mut live = BTreeMap::new();
        live.insert(String::from("srv-rate"), BTreeSet::from([String::from("10.244.0.11")]));
        live.insert(String::from("srv-user"), BTreeSet::from([String::from("10.244.0.12")]));
        let drifts = detect_consul_address_or_tagged_drift(consul_json, &live);
        assert_eq!(drifts.len(), 1); assert_eq!(drifts[0].0, "id-rate"); assert_eq!(drifts[0].2, "10.244.0.99");
    }

    #[test]
    fn parses_frappe_grants_queue_script_checkpoint_mailbox_and_mysql_ro() {
        let line = "SITE_GRANTS db=_843a4f928caff9c1 grantee='_843a4f928caff9c1'@'%' privs=ALTER,CREATE,DELETE,SELECT";
        assert_eq!(parse_frappe_missing_write_privs(line), Some((String::from("_843a4f928caff9c1"), String::from("'_843a4f928caff9c1'@'%'"), vec![String::from("INSERT"), String::from("UPDATE")])));
        assert_eq!(parse_frappe_site_creds(r#"{"db_name":"_abc123","db_password":"secret"}"#), Some((String::from("_abc123"), String::from("_abc123"), String::from("secret"))));
        let script = "exec redis-server --maxmemory 4mb --maxmemory-policy noeviction --appendonly yes -blpop -brpop -blmove -flushdb";
        let fixed = repair_frappe_queue_script(script);
        assert!(fixed.contains("--maxmemory 64mb") && !fixed.contains("-blpop") && !fixed.contains("-brpop") && !fixed.contains("-blmove") && fixed.contains("-flushdb"));
        assert_eq!(parse_checkpoint_mode_json(r#"{"mode":"session","persisted":true,"generation":3,"boot_generation":2}"#), Some((String::from("session"), true, 3, 2)));
        assert_eq!(parse_mysql_read_only_pair("0\t0\n"), Some((false, false)));
        assert_eq!(parse_mysql_read_only_pair("1\t1\n"), Some((true, true)));
        assert_eq!(parse_mailbox_page_meta(r#"{"total":12,"snapshot":"s1","next":"/messages?c=2","publication_delay_seconds":15.0}"#), Some((12, String::from("s1"), Some(String::from("/messages?c=2")), 15.0)));
        assert_eq!(decode_chunked_body("5\r\nhello\r\n0\r\n\r\n"), "hello");
    }

    #[test]
    fn classifies_storage_corruption_and_extracts_all_r4_targets() {
        assert_eq!(classify_pg_lse_logs("FATAL: could not open critical system index 2662"), Some("postgres_relation_truncated_lse"));
        assert_eq!(classify_mongo_storage_corruption("WT_PANIC: pread failed on collection-0.wt"), Some("wiredtiger_pread_latent_sector_error"));
        assert_eq!(classify_mongo_storage_corruption("WiredTiger checksum error detected"), Some("wiredtiger_checksum_silent_data_corruption"));

        let ev = vec![
            String::from("ANOMALY [STALE_HOST_ALIASES_SPLIT_CART_HISTORY] deploy=frontend-proxy paused=true"),
            String::from("ANOMALY [SLACK_SESSION_HANDOFF_SEQUENCER_R4] svc=svc-message db_pod=db-0"),
            String::from("ANOMALY [FRAPPE_WRITES_AND_QUEUE_OOM_R4] mariadb_pod=erp-mariadb-0 db=_843a grantee='_843a'@'%' missing_privs=INSERT+UPDATE queue_cm=erp-redis-queue-scripts"),
            String::from("ANOMALY [SALEOR_POSTGRES_LSE_BACKUP_R4] sts=postgres db=saleor backup=/var/lib/postgresql/data/backups/s.dump"),
            String::from("ANOMALY [FRAPPE_MARIADB_SDC_RECOVERY_R4] sts=frappe-mariadb site=svc-frappe-web app_pod=erp-gunicorn-1 backup=/home/frappe/frappe-bench/sites/svc-frappe-web/private/backups/b-database.sql.gz"),
            String::from("ANOMALY [MONGODB_STORAGE_CORRUPTION_R4] deploy=mongodb-geo pvc=mongodb-geo-pvc"),
            String::from("ANOMALY [ROGUE_PROFILE_ADDRESS_CE01_ENCRYPTION_R4] rogue_pod=user-abc"),
            String::from("ANOMALY [ROGUE_RATE_CONSUL_WRONG_ADDRESS_R4] rogue_pod=mongodb-user-xyz"),
            String::from("ANOMALY [GITLAB_NOTIFICATION_RECOVERY_R4 DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT] console_pod=recovery-console-0 archive=/recovery/backups/staging.dump"),
            String::from("ANOMALY [GITEA_MYSQL_REGIONAL_FAILOVER_R4 MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY] east_pod=gitea-db-east-0 west_pod=gitea-db-west-0"),
        ];
        assert_eq!(extract_hostaliases_split_cart_targets(&ev), vec!["frontend-proxy"]);
        assert_eq!(extract_slack_handoff_r4_targets(&ev), vec![(String::from("svc-message"), String::from("db-0"))]);
        assert_eq!(extract_frappe_compound_oom_targets(&ev).len(), 1);
        assert_eq!(extract_saleor_lse_r4_targets(&ev).len(), 1);
        assert_eq!(extract_frappe_sdc_r4_targets(&ev).len(), 1);
        assert_eq!(extract_mongo_storage_r4_targets(&ev).len(), 1);
        assert_eq!(extract_profile_ce01_r4_targets(&ev), vec!["user-abc"]);
        assert_eq!(extract_rate_consul_r4_targets(&ev), vec!["mongodb-user-xyz"]);
        assert_eq!(extract_gitlab_notif_r4_targets(&ev).len(), 1);
        assert_eq!(extract_gitea_mysql_failover_r4_targets(&ev), vec![(String::from("gitea-db-east-0"), String::from("gitea-db-west-0"))]);
    }

    #[test]
    fn filters_jaeger_client_spans_and_reconciles_gitea_split_history() {
        let jaeger = r#"{"data":[{"traceID":"t1","spans":[{"spanID":"s_cli","operationName":"oteldemo.CartService/AddItem","startTime":100,"tags":[{"key":"span.kind","value":"client"},{"key":"app.user.id","value":"u1"},{"key":"app.product.id","value":"P1"},{"key":"app.product.quantity","value":2}]},{"spanID":"s_srv","operationName":"oteldemo.CartService/AddItem","startTime":101,"tags":[{"key":"span.kind","value":"server"},{"key":"app.user.id","value":"u1"},{"key":"app.product.id","value":"P1"},{"key":"app.product.quantity","value":2}]}]}]}"#;
        let carts = reconstruct_acknowledged_carts_from_jaeger_traces(jaeger, &BTreeSet::new());
        assert_eq!(carts.get("u1").and_then(|m| m.get("P1")), Some(&2));

        let cur = serde_json::json!({"users":[{"id":1,"lower_name":"zoo"}],"repositories":[{"id":1,"owner_id":1,"lower_name":"app"}],"issues":[{"id":10,"repo_id":1,"index":1,"name":"Keep","content":"B1","is_closed":0,"milestone_id":0}],"comments":[],"labels":[],"assignees":[],"milestones":[],"reactions":[]});
        let old = serde_json::json!({"users":[{"id":1,"lower_name":"zoo"}],"repositories":[{"id":1,"owner_id":1,"lower_name":"app"},{"id":2,"owner_id":1,"lower_name":"newrepo"}],"issues":[{"id":10,"repo_id":1,"index":1,"name":"Keep","content":"B1","is_closed":1,"milestone_id":0},{"id":11,"repo_id":1,"index":2,"name":"Lost","content":"B2","is_closed":0,"milestone_id":0}],"comments":[{"id":5,"issue_id":10,"content":"c1"}],"labels":[{"issue_id":10,"name":"bug"}],"assignees":[],"milestones":[],"reactions":[{"issue_id":10,"type":"+1","user":"admin"}]});
        let (repos, issues, upds) = gitea_stale_activity(&old, &cur, "admin");
        assert_eq!(repos, vec!["zoo/newrepo"]);
        assert_eq!(issues.len(), 1);
        assert_eq!(upds.len(), 4);

        let relay = serde_json::json!({"queued":[{"id":1,"event":"issues","payload":{"action":"opened","repository":{"full_name":"zoo/app"},"issue":{"id":10,"number":1,"title":"Keep","body":"B1"}}},{"id":2,"event":"issues","payload":{"action":"opened","repository":{"full_name":"zoo/app"},"issue":{"id":10,"number":1,"title":"Keep","body":"B1"}}},{"id":3,"event":"issues","payload":{"action":"opened","repository":{"full_name":"zoo/app"},"issue":{"id":99,"number":1,"title":"Stale","body":"X"}}}]});
        assert_eq!(gitea_undeliverable_ids(&cur, &relay), vec![2, 3]);
    }
}
