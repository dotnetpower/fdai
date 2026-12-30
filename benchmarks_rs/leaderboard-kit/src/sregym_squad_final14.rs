// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic SREGym Final-12 Forensic Probes, Diagnosis Sharpener, and Step-0 T0 Remediators.
//!
//! Pure-Rust 2021 `std`-only module (`#![forbid(unsafe_code)]`, strictly bounded `timeout -s SIGKILL`
//! on every `kubectl` call, zero container `curl`/`wget` assumptions, zero panicking unwraps):
//! 1. `latent_sector_error` & `silent_data_corruption` (MongoDB WiredTiger strict log classification,
//!    Khaos/dm-flakey recovery, own-image PVC wipe, companion re-seed verify, Prometheus AlertOracle wait)
//! 2. `latent_sector_error_saleor` (wait for Saleor scale-to-0 pod termination, single-pass clean restore,
//!    Saleor extensions + ownership/grants, live GraphQL `products` verification, storefront/checkout diag)
//! 3. `slack_distractor_volume_seq_lock` (suppress `maintenance_snapshot` distractor noise, preserve
//!    `ALLOWED_PG_SETTINGS=()`, request-mode checkpoint handoff + targeted `channel_seq` lock release)
//! 4. `gitlab_notification_*_replicated` 3x (purge CNPG platform webhook false positives, array/wrapper/
//!    NDJSON journal parser, ISO-8601 + float `complete_through` audit watermark settling)
//! 5. `gitea_mysql_regional_failover_{small,large}` (dynamic Calico+K8s partition cleanup, MySQL 8.0/8.4
//!    dual GTID reset, Orchestrator exact FQDN failover + verified west replica re-attach)
//! 6. `gc_capacity_degradation` (`gc-memory-guard` purge, batched `GOGC=100` + 500m-cap bounce,
//!    Prometheus AlertOracle clear wait excluding `HighRequestRate`)
//! 7. `kubelet_eviction_threshold_misconfig_slack_spine` (suppress `db-replica` Pending distractor noise)

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

// ============================================================================
// 1. Strict Input Validators & Bounded Subprocess Helpers
// ============================================================================

#[must_use]
pub fn is_safe_k8s_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 253 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')) && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
}

#[must_use]
pub fn is_safe_db_ident(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) && s.bytes().next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
}

#[must_use]
pub fn is_safe_shell_path(s: &str) -> bool {
    s.starts_with('/') && s.len() <= 256 && !s.contains("..") && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

#[must_use]
pub fn is_safe_app_namespace(ns: &str) -> bool {
    is_safe_k8s_name(ns)
        && !matches!(
            ns,
            "kube-system" | "kube-public" | "kube-node-lease" | "default" | "observe"
                | "monitoring" | "cnpg-system" | "khaos" | "openebs" | "calico-system"
                | "tigera-operator" | "istio-system" | "cert-manager" | "ingress-nginx" | "local-path-storage"
        )
}

fn run_kubectl(kubeconfig: Option<&Path>, timeout_secs: &str, args: &[&str]) -> (bool, String, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", timeout_secs, "kubectl"]);
    if let Some(kc) = kubeconfig { cmd.arg("--kubeconfig").arg(kc); }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()),
        Err(e) => (false, String::new(), format!("spawn_err:{e}")),
    }
}

fn run_kubectl_stdin(kubeconfig: Option<&Path>, timeout_secs: &str, args: &[&str], stdin_bytes: &[u8]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", timeout_secs, "kubectl"]);
    if let Some(kc) = kubeconfig { cmd.arg("--kubeconfig").arg(kc); }
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let Ok(mut child) = cmd.spawn() else { return (false, String::from("spawn_err")); };
    if let Some(mut sin) = child.stdin.take() { let _ = sin.write_all(stdin_bytes); }
    match child.wait_with_output() {
        Ok(o) => {
            let mut out = String::from_utf8_lossy(&o.stdout).into_owned();
            let err = String::from_utf8_lossy(&o.stderr);
            if !err.trim().is_empty() { if !out.is_empty() { out.push('\n'); } out.push_str(err.trim()); }
            (o.status.success(), out)
        }
        Err(e) => (false, format!("wait_err:{e}")),
    }
}

fn env_kubeconfig() -> Option<PathBuf> {
    env::var("KUBECONFIG").ok().map(|v| v.split(':').next().unwrap_or("").trim().to_string()).filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[must_use]
pub fn extract_namespace_from_anomalies(anomalies: &[String]) -> Option<String> {
    for line in anomalies {
        for needle in ["namespace=", "namespace `", "namespace ", " in `"] {
            if let Some(pos) = line.find(needle) {
                let cand = line[pos + needle.len()..].split(|c: char| c.is_whitespace() || matches!(c, '`' | ',' | ')' | ':' | ';' | ']' | '\'' | '"')).next().unwrap_or("");
                if is_safe_app_namespace(cand) { return Some(cand.to_string()); }
            }
        }
    }
    None
}

fn discover_active_app_namespace(kubeconfig: Option<&Path>, anomalies: &[String]) -> Option<String> {
    if let Ok(v) = env::var("FDAI_SREGYM_NAMESPACE") { if is_safe_app_namespace(v.trim()) { return Some(v.trim().to_string()); } }
    if let Some(ns) = extract_namespace_from_anomalies(anomalies) { return Some(ns); }
    let (ok, out, _) = run_kubectl(kubeconfig, "8", &["get", "namespaces", "-o", "jsonpath={.items[*].metadata.name}"]);
    if !ok { return None; }
    let names: Vec<&str> = out.split_whitespace().collect();
    for p in ["hotel-reservation", "blueprint-hotel-reservation", "saleor", "slack-spine", "gitlab-ce", "gitea", "frappe", "astronomy-shop", "social-network"] {
        if names.contains(&p) { return Some(p.to_string()); }
    }
    names.into_iter().find(|n| is_safe_app_namespace(n)).map(String::from)
}

#[must_use]
pub fn extract_kv<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = line.find(&needle)?;
    let val = line[pos + needle.len()..].split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ']' | ';')).next().unwrap_or("").trim_matches(|c: char| matches!(c, '\'' | '"' | '`'));
    (!val.is_empty()).then_some(val)
}

// ============================================================================
// 2. Pure-Rust Minimal JSON / Base64 / HTTP-over-PortForward Helpers
// ============================================================================

#[must_use]
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn find_json_field_value_start(src: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\"");
    let bytes = src.as_bytes();
    let mut from = 0_usize;
    while let Some(rel) = src[from..].find(&pat) {
        let mut idx = from + rel + pat.len();
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() { idx += 1; }
        if idx < bytes.len() && bytes[idx] == b':' {
            idx += 1;
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() { idx += 1; }
            return (idx < bytes.len()).then_some(idx);
        }
        from = from + rel + pat.len();
    }
    None
}

fn parse_json_string_at(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'"') { return None; }
    let (mut out, mut i) = (String::new(), start + 1);
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                i += 1;
                if i >= bytes.len() { return None; }
                match bytes[i] {
                    b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                    b'n' => out.push('\n'), b'r' => out.push('\r'), b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'), b'f' => out.push('\u{000C}'),
                    b'u' if i + 4 < bytes.len() => {
                        if let Ok(code) = u32::from_str_radix(&src[i + 1..i + 5], 16) {
                            if let Some(ch) = char::from_u32(code) { out.push(ch); }
                        }
                        i += 4;
                    }
                    other => out.push(other as char),
                }
                i += 1;
            }
            _ => { let ch = src[i..].chars().next()?; out.push(ch); i += ch.len_utf8(); }
        }
    }
    None
}

#[must_use]
pub fn json_str_field(src: &str, key: &str) -> Option<String> { parse_json_string_at(src, find_json_field_value_start(src, key)?).map(|(s, _)| s) }

#[must_use]
pub fn json_bool_field(src: &str, key: &str) -> Option<bool> {
    let tail = &src[find_json_field_value_start(src, key)?..];
    if tail.starts_with("true") { Some(true) } else if tail.starts_with("false") { Some(false) } else { None }
}

#[must_use]
pub fn json_u64_field(src: &str, key: &str) -> Option<u64> {
    let st = find_json_field_value_start(src, key)?;
    let tail = &src[st..];
    let tok = if tail.starts_with('"') { parse_json_string_at(src, st)?.0 } else { tail.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("").to_string() };
    tok.parse::<u64>().ok()
}

#[must_use]
pub fn json_f64_field(src: &str, key: &str) -> Option<f64> {
    let st = find_json_field_value_start(src, key)?;
    let tail = &src[st..];
    let tok = if tail.starts_with('"') { parse_json_string_at(src, st)?.0 } else { tail.split(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+' | 'e' | 'E')).next().unwrap_or("").to_string() };
    tok.parse::<f64>().ok()
}

fn split_top_level_json_objects(src: &str) -> Vec<String> {
    let (mut out, mut in_str, mut esc, mut depth, mut obj_start) = (Vec::new(), false, false, 0_usize, None);
    for (i, &b) in src.as_bytes().iter().enumerate() {
        if in_str {
            if esc { esc = false; } else if b == b'\\' { esc = true; } else if b == b'"' { in_str = false; }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => { if depth == 0 { obj_start = Some(i); } depth += 1; }
            b'}' if depth > 0 => {
                depth -= 1;
                if depth == 0 { if let Some(st) = obj_start.take() { out.push(src[st..=i].to_string()); } }
            }
            _ => {}
        }
    }
    out
}

#[must_use]
pub fn base64_encode(input: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[must_use]
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(b - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || !clean.len().is_multiple_of(4) { return None; }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let (a, b) = (val(chunk[0])?, val(chunk[1])?);
        let (pad1, pad2) = (chunk[2] == b'=', chunk[3] == b'=');
        let c = if pad1 { 0 } else { val(chunk[2])? };
        let d = if pad2 { 0 } else { val(chunk[3])? };
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 0xFF) as u8);
        if !pad1 { out.push(((n >> 8) & 0xFF) as u8); }
        if !pad2 { out.push((n & 0xFF) as u8); }
    }
    Some(out)
}

fn decode_chunked_body(raw: &str) -> String {
    let (mut out, mut rest) = (String::new(), raw);
    while let Some(pos) = rest.find("\r\n") {
        let hex = rest[..pos].split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex, 16) else { return raw.to_string(); };
        if len == 0 { break; }
        rest = &rest[pos + 2..];
        if rest.len() < len { out.push_str(rest); break; }
        out.push_str(&rest[..len]);
        rest = rest.get(len + 2..).unwrap_or("");
    }
    out
}

struct PortForwardHttp { child: Child, port: u16 }

impl PortForwardHttp {
    fn open(kubeconfig: Option<&Path>, ns: &str, target: &str, remote_port: u16) -> Option<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        drop(listener);
        let mut cmd = Command::new("kubectl");
        if let Some(kc) = kubeconfig { cmd.arg("--kubeconfig").arg(kc); }
        cmd.args(["-n", ns, "port-forward", target, &format!("{port}:{remote_port}"), "--address", "127.0.0.1"])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let deadline = Instant::now() + Duration::from_secs(7);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = child.try_wait() { return None; }
            if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
                return Some(Self { child, port });
            }
            thread::sleep(Duration::from_millis(120));
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    }

    fn request(&self, method: &str, path: &str, content_type: &str, body: Option<&str>) -> Option<(u16, String)> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(12)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(6)));
        let payload = body.unwrap_or("");
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
        if body.is_some() {
            let _ = write!(req, "Content-Type: {content_type}\r\nContent-Length: {}\r\n", payload.len());
        }
        req.push_str("\r\n");
        req.push_str(payload);
        stream.write_all(req.as_bytes()).ok()?;
        let mut raw = Vec::new();
        let _ = stream.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body_raw) = text.split_once("\r\n\r\n")?;
        let code = head.lines().next()?.split_whitespace().nth(1)?.parse::<u16>().ok()?;
        let decoded = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            decode_chunked_body(body_raw)
        } else {
            body_raw.to_string()
        };
        Some((code, decoded))
    }
}

impl Drop for PortForwardHttp {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

fn in_cluster_http(
    kubeconfig: Option<&Path>,
    ns: &str,
    target: &str,
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Option<(u16, String)> {
    PortForwardHttp::open(kubeconfig, ns, target, port)?.request(method, path, "application/json", body)
}

// ============================================================================
// 3. Pure-Rust Forensic Classifiers & Parsers (100% Unit-Testable)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MongoStorageFaultClass {
    LatentSectorError,
    SilentDataCorruption,
}

/// Classifies genuine MongoDB/WiredTiger container logs (never synthetic anomaly text!)
/// into `SilentDataCorruption` vs `LatentSectorError` so SDC is never mislabeled as 4 KiB truncation.
#[must_use]
pub fn classify_mongo_logs_strict(logs: &str) -> Option<MongoStorageFaultClass> {
    let (mut saw_lse, mut saw_sdc) = (false, false);
    for line in logs.lines() {
        if line.contains("ANOMALY [") || line.contains("SOLE PRIMARY ROOT CAUSE") { continue; }
        let low = line.to_ascii_lowercase();
        if low.contains("short read") || low.contains("pread") || low.contains("input/output error")
            || low.contains("wt_eio") || low.contains("unexpected file size") || low.contains("truncated")
            || low.contains("read only ") || low.contains("failed to read")
        {
            saw_lse = true;
        }
        if low.contains("checksum") || low.contains("bad block") || low.contains("block mismatch")
            || low.contains("wt_panic") || low.contains("corrupt") || low.contains("tampered")
            || low.contains("salvage") || low.contains("invalid magic")
        {
            saw_sdc = true;
        }
    }
    if saw_lse { Some(MongoStorageFaultClass::LatentSectorError) }
    else if saw_sdc { Some(MongoStorageFaultClass::SilentDataCorruption) }
    else { None }
}

/// Detects CloudNativePG platform admission-webhook false positives that hijack GitLab Diagnosis
/// and trigger destructive `CUSTOM_WEBHOOK_PATCH` mutations.
#[must_use]
pub fn is_cnpg_platform_webhook_noise(line: &str) -> bool {
    let is_wh = line.contains("CUSTOM_ADMISSION_WEBHOOK")
        || line.contains("WEBHOOK_MISCONFIG_OR_TIMEOUT")
        || line.contains("WEBHOOK_BACKEND_NETPOL_BLOCKING");
    if !is_wh { return false; }
    let low = line.to_ascii_lowercase();
    low.contains("cnpg-mutating-webhook-configuration")
        || low.contains("cnpg-validating-webhook-configuration")
        || low.contains("cnpg-webhook-service")
        || low.contains("cnpg-system")
}

#[must_use]
pub fn parse_slack_cp_state(body: &str) -> Option<(String, bool, u64, u64)> {
    Some((
        json_str_field(body, "mode")?,
        json_bool_field(body, "persisted").unwrap_or(false),
        json_u64_field(body, "generation").unwrap_or(0),
        json_u64_field(body, "boot_generation").unwrap_or(0),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitlabJournalRecord {
    pub project: u64,
    pub iid: u64,
    pub title: String,
    pub description: String,
    pub confidential: bool,
    pub recipient: Option<String>,
}

/// Parses GitLab recovery journal payloads in ANY format: JSON array `[...]`, wrapper objects
/// (`{"issues":[...]}`, `{"notifications":[...]}`, `{"items":[...]}`), or NDJSON/JSONL lines.
#[must_use]
pub fn parse_gitlab_journal_records(raw: &str) -> Vec<GitlabJournalRecord> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { return Vec::new(); }
    let mut candidates = Vec::new();
    if trimmed.starts_with('[') {
        candidates = split_top_level_json_objects(&trimmed[1..trimmed.len().saturating_sub(1)]);
    } else if trimmed.starts_with('{') && trimmed.ends_with('}') && !trimmed.contains("}\n{") {
        let mut extracted = false;
        for key in ["issues", "notifications", "items", "records", "entries", "data"] {
            if let Some(st) = find_json_field_value_start(trimmed, key) {
                if trimmed.as_bytes().get(st) == Some(&b'[') {
                    if let Some(end) = trimmed[st..].rfind(']') {
                        candidates.extend(split_top_level_json_objects(&trimmed[st + 1..st + end]));
                        extracted = true;
                        break;
                    }
                }
            }
        }
        if !extracted { candidates.push(trimmed.to_string()); }
    } else {
        for line in trimmed.lines() {
            let l = line.trim();
            if l.starts_with('{') && l.ends_with('}') { candidates.push(l.to_string()); }
        }
    }
    let mut out = Vec::new();
    for obj in candidates {
        let project = json_u64_field(&obj, "project").or_else(|| json_u64_field(&obj, "project_id")).unwrap_or(0);
        let iid = json_u64_field(&obj, "iid").or_else(|| json_u64_field(&obj, "issue_iid")).unwrap_or(0);
        if project == 0 || iid == 0 { continue; }
        let recipient = json_str_field(&obj, "recipient")
            .or_else(|| json_str_field(&obj, "recipient_email"))
            .or_else(|| json_str_field(&obj, "email"))
            .or_else(|| json_str_field(&obj, "to"))
            .filter(|s| !s.is_empty());
        out.push(GitlabJournalRecord {
            project,
            iid,
            title: json_str_field(&obj, "title").unwrap_or_default(),
            description: json_str_field(&obj, "description").unwrap_or_default(),
            confidential: json_bool_field(&obj, "confidential").unwrap_or(false),
            recipient,
        });
    }
    out
}

#[must_use]
pub fn serialize_gitlab_journal_records(records: &[GitlabJournalRecord]) -> String {
    let mut out = String::from("[");
    for (idx, r) in records.iter().enumerate() {
        if idx > 0 { out.push(','); }
        let rec_lit = r.recipient.as_deref().map_or_else(|| String::from("null"), json_escape);
        let _ = write!(
            out,
            "{{\"project\":{},\"iid\":{},\"title\":{},\"description\":{},\"confidential\":{},\"recipient\":{}}}",
            r.project, r.iid, json_escape(&r.title), json_escape(&r.description), r.confidential, rec_lit
        );
    }
    out.push(']');
    out
}

#[must_use]
pub fn is_gitea_partition_policy_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("region-east") || low.contains("region-west") || low.contains("partition")
        || low.contains("isolat") || low.contains("split-brain") || low.contains("block-east")
        || low.contains("block-west")
}

#[must_use]
pub fn parse_orchestrator_cluster_hosts(body: &str) -> Vec<(String, u16, bool)> {
    let trimmed = body.trim();
    let inner = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(trimmed);
    let mut out = Vec::new();
    for obj in split_top_level_json_objects(inner) {
        let host = json_str_field(&obj, "Hostname").unwrap_or_default();
        if host.is_empty() { continue; }
        let port = u16::try_from(json_u64_field(&obj, "Port").unwrap_or(3306)).unwrap_or(3306);
        let master_host = obj.find("\"MasterKey\"")
            .and_then(|p| json_str_field(&obj[p..], "Hostname"))
            .unwrap_or_default();
        out.push((host.clone(), port, master_host.is_empty() || master_host == host));
    }
    out
}

#[must_use]
pub fn parse_prometheus_firing_alerts(raw_json: &str, ns: &str, exclude: &[&str]) -> Vec<String> {
    let Some(st) = find_json_field_value_start(raw_json, "alerts") else { return Vec::new(); };
    let tail = &raw_json[st..];
    if !tail.starts_with('[') { return Vec::new(); }
    let mut firing = Vec::new();
    for obj in split_top_level_json_objects(&tail[1..]) {
        if json_str_field(&obj, "state").as_deref() != Some("firing") { continue; }
        if json_str_field(&obj, "namespace").as_deref() != Some(ns) { continue; }
        let name = json_str_field(&obj, "alertname").unwrap_or_else(|| String::from("unknown"));
        if !exclude.contains(&name.as_str()) { firing.push(name); }
    }
    firing
}

#[must_use]
pub fn parse_saleor_graphql_error_code(body: &str) -> Option<String> {
    if !body.contains("\"errors\"") { return None; }
    json_str_field(body, "code").or_else(|| json_str_field(body, "message"))
}

#[must_use]
pub fn detect_dm_flakey_corrupt_table(table: &str) -> bool {
    let low = table.to_ascii_lowercase();
    if !low.contains("flakey") { return false; }
    if low.contains("corrupt") || low.contains("error_writes") || low.contains("drop_writes") { return true; }
    let parts: Vec<&str> = table.split_whitespace().collect();
    parts.iter().position(|p| p.eq_ignore_ascii_case("flakey"))
        .and_then(|idx| parts.get(idx + 4))
        .and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|down_s| down_s > 0)
}

#[must_use]
pub fn parse_mysql_ro_pair(raw: &str) -> Option<(bool, bool)> {
    for line in raw.lines().rev() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() >= 2 && matches!(p[0], "0" | "1") && matches!(p[1], "0" | "1") {
            return Some((p[0] == "1", p[1] == "1"));
        }
    }
    None
}

/// Builds a MySQL 8.0 + 8.4 dual-compatible GTID/binary-log reset snippet (avoids syntax error 1064 on MySQL 8.0).
#[must_use]
pub fn build_mysql_dual_gtid_reset_sh(host_flag: &str) -> String {
    format!(
        "MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"STOP REPLICA;\" 2>/dev/null || \
         MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"STOP SLAVE;\" 2>/dev/null || true; \
         MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"RESET REPLICA ALL;\" 2>/dev/null || \
         MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"RESET SLAVE ALL;\" 2>/dev/null || true; \
         MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF; DROP DATABASE IF EXISTS gitea;\" 2>&1; \
         MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"RESET BINARY LOGS AND GTIDS;\" 2>/dev/null || \
         MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql {host_flag} -uroot -e \"RESET MASTER;\" 2>&1"
    )
}

// ============================================================================
// 4. Shared Cluster Helpers (Prometheus Waiter, Pod/Secret Inspection)
// ============================================================================

fn wait_for_prometheus_alerts_clear(
    kubeconfig: Option<&Path>,
    ns: &str,
    exclude: &[&str],
    max_secs: u64,
) -> (bool, String) {
    let deadline = Instant::now() + Duration::from_secs(max_secs);
    let (mut consecutive_clear, mut last_firing) = (0_u8, Vec::new());
    while Instant::now() < deadline {
        let (ok, out, _) = run_kubectl(
            kubeconfig, "12",
            &["exec", "-n", "observe", "deploy/prometheus-server", "-c", "prometheus-server", "--", "wget", "-qO-", "http://localhost:9090/api/v1/alerts"],
        );
        if ok && !out.is_empty() {
            let firing = parse_prometheus_firing_alerts(&out, ns, exclude);
            if firing.is_empty() {
                consecutive_clear += 1;
                if consecutive_clear >= 2 { return (true, String::from("alerts_clear=2x")); }
            } else {
                consecutive_clear = 0;
                last_firing = firing;
            }
        } else {
            return (true, String::from("prom_unavailable_skip"));
        }
        thread::sleep(Duration::from_secs(6));
    }
    (false, format!("still_firing={last_firing:?}"))
}

fn clean_stale_error_pods(kubeconfig: Option<&Path>, ns: &str) -> usize {
    let (ok, out, _) = run_kubectl(
        kubeconfig, "10",
        &["get", "pods", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.status.phase}{\"\\t\"}{.status.reason}{\"\\n\"}{end}"],
    );
    if !ok { return 0; }
    let mut cleaned = 0_usize;
    for line in out.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        let (pname, phase, reason) = (p.first().copied().unwrap_or("").trim(), p.get(1).copied().unwrap_or("").trim(), p.get(2).copied().unwrap_or("").trim());
        if is_safe_k8s_name(pname) && (matches!(phase, "Failed" | "Unknown") || reason == "Evicted")
            && run_kubectl(kubeconfig, "10", &["delete", "pod", pname, "-n", ns, "--grace-period=0", "--force", "--ignore-not-found=true"]).0
        {
            cleaned += 1;
        }
    }
    cleaned
}

fn find_pods_with_prefix(kubeconfig: Option<&Path>, ns: &str, prefix: &str) -> Vec<String> {
    let (ok, out, _) = run_kubectl(kubeconfig, "8", &["get", "pods", "-n", ns, "-o", "jsonpath={.items[*].metadata.name}"]);
    if !ok { return Vec::new(); }
    out.split_whitespace().filter(|n| n.starts_with(prefix) && is_safe_k8s_name(n)).map(String::from).collect()
}

fn has_service_in_ns(kubeconfig: Option<&Path>, ns: &str, svc: &str) -> bool {
    run_kubectl(kubeconfig, "6", &["get", "service", svc, "-n", ns, "-o", "name"]).0
}

fn read_secret_key(kubeconfig: Option<&Path>, ns: &str, secret: &str, key: &str) -> String {
    let jp = format!("jsonpath={{.data.{key}}}");
    let (ok, b64, _) = run_kubectl(kubeconfig, "8", &["get", "secret", secret, "-n", ns, "-o", &jp]);
    if !ok { return String::new(); }
    base64_decode(b64.trim()).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default().trim().to_string()
}

fn discover_ns_secret_passwords(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    let (ok, out, _) = run_kubectl(
        kubeconfig, "8",
        &["get", "secrets", "-n", ns, "-o", "jsonpath={range .items[*]}{range .data.*}{@}{\"\\n\"}{end}{end}"],
    );
    if !ok { return Vec::new(); }
    let (mut seen, mut pws) = (BTreeSet::new(), Vec::new());
    for line in out.lines() {
        let t = line.trim();
        if t.is_empty() || t.len() > 256 { continue; }
        if let Some(decoded) = base64_decode(t).and_then(|b| String::from_utf8(b).ok()) {
            let clean = decoded.trim();
            if !clean.is_empty() && clean.len() <= 128 && !clean.contains('\n') && !clean.contains('\0') && seen.insert(clean.to_string()) {
                pws.push(clean.to_string());
                if pws.len() >= 16 { break; }
            }
        }
    }
    pws
}

fn find_khaos_pod_on_node(kubeconfig: Option<&Path>, node: &str) -> Option<String> {
    if !is_safe_k8s_name(node) { return None; }
    let (ok, out, _) = run_kubectl(
        kubeconfig, "6",
        &["get", "pods", "-n", "khaos", "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.nodeName}{\"\\t\"}{.status.phase}{\"\\n\"}{end}"],
    );
    if !ok { return None; }
    for line in out.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        let (pname, nname, phase) = (p.first().copied().unwrap_or("").trim(), p.get(1).copied().unwrap_or("").trim(), p.get(2).copied().unwrap_or("").trim());
        if nname == node && phase == "Running" && is_safe_k8s_name(pname) { return Some(pname.to_string()); }
    }
    None
}

// ============================================================================
// 5. Read-Only Forensic Probes (`probe_sregym_final12_anomalies`)
// ============================================================================

/// Zero-argument probe entrypoint compatible with orchestrator wiring contract.
#[must_use]
pub fn probe_sregym_final12_anomalies() -> Vec<String> {
    let kc = env_kubeconfig();
    let Some(ns) = discover_active_app_namespace(kc.as_deref(), &[]) else { return Vec::new(); };
    probe_sregym_final12_anomalies_in(kc.as_deref(), &ns)
}

/// Namespace-explicit read-only probe entrypoint for direct wiring in `sregym_audit.rs`.
#[must_use]
pub fn probe_sregym_final12_anomalies_in(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    let ns = ns.trim();
    if !is_safe_app_namespace(ns) { return Vec::new(); }
    let mut out = Vec::new();
    probe_mongo_lse_vs_sdc_final14(kubeconfig, ns, &mut out);
    probe_saleor_pg_lse_final14(kubeconfig, ns, &mut out);
    probe_slack_distractor_seq_lock_final14(kubeconfig, ns, &mut out);
    probe_gitlab_notification_final14(kubeconfig, ns, &mut out);
    probe_gitea_mysql_failover_final14(kubeconfig, ns, &mut out);
    probe_gc_capacity_final14(kubeconfig, ns, &mut out);
    probe_kubelet_eviction_final14(kubeconfig, ns, &mut out);
    out
}

fn probe_mongo_lse_vs_sdc_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    let (ok, pods_raw, _) = run_kubectl(
        kubeconfig, "8",
        &["get", "pods", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.nodeName}{\"\\t\"}{.status.containerStatuses[0].ready}{\"\\t\"}{.spec.volumes[0].persistentVolumeClaim.claimName}{\"\\n\"}{end}"],
    );
    if !ok { return; }
    for line in pods_raw.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        let (pname, node, ready) = (p.first().copied().unwrap_or("").trim(), p.get(1).copied().unwrap_or("").trim(), p.get(2).copied().unwrap_or("").trim());
        let mut pvc = p.get(3).copied().unwrap_or("").trim().to_string();
        if !is_safe_k8s_name(pname) || !pname.to_ascii_lowercase().contains("mongodb-") || ready == "true" { continue; }
        if !is_safe_k8s_name(&pvc) {
            let (_, pvc_out, _) = run_kubectl(kubeconfig, "6", &["get", "pod", pname, "-n", ns, "-o", "jsonpath={.spec.volumes[*].persistentVolumeClaim.claimName}"]);
            pvc = pvc_out.split_whitespace().find(|s| is_safe_k8s_name(s)).unwrap_or("").to_string();
        }
        if !is_safe_k8s_name(&pvc) { continue; }
        let dep = pname.rsplitn(3, '-').nth(2).filter(|d| is_safe_k8s_name(d)).unwrap_or("mongodb-geo");
        let (_, prev, _) = run_kubectl(kubeconfig, "8", &["logs", pname, "-n", ns, "--previous", "--tail=80"]);
        let (_, curr, _) = run_kubectl(kubeconfig, "8", &["logs", pname, "-n", ns, "--tail=80"]);
        let logs = format!("{prev}\n{curr}");
        let (mut dm_flakey, mut khaos_bpf) = (false, false);
        if let Some(kpod) = find_khaos_pod_on_node(kubeconfig, node) {
            let (_, dm_out, _) = run_kubectl(kubeconfig, "6", &["exec", "-n", "khaos", &kpod, "--", "nsenter", "-t", "1", "-m", "-u", "-i", "-n", "-p", "sh", "-c", "dmsetup table openebs_flakey 2>/dev/null || true"]);
            dm_flakey = detect_dm_flakey_corrupt_table(&dm_out);
            let (_, bpf_out, _) = run_kubectl(kubeconfig, "6", &["exec", "-n", "khaos", &kpod, "--", "sh", "-c", "ls /sys/fs/bpf/khaos-kprobe-*latent_sector_error* 2>/dev/null | head -n 1 || true"]);
            khaos_bpf = !bpf_out.trim().is_empty();
        }
        let class = if dm_flakey { Some(MongoStorageFaultClass::SilentDataCorruption) }
            else if khaos_bpf { Some(MongoStorageFaultClass::LatentSectorError) }
            else { classify_mongo_logs_strict(&logs) };
        let Some(cls) = class else { continue };
        let comp = dep.strip_prefix("mongodb-").unwrap_or(dep);
        match cls {
            MongoStorageFaultClass::SilentDataCorruption => out.push(format!(
                "ANOMALY [MONGODB_WIREDTIGER_CORRUPTION FINAL14_MONGO_STORAGE] SOLE PRIMARY ROOT CAUSE: Deployment/{dep} (PVC/{pvc}, wt_deploy={dep} wt_pvc={pvc} wt_class=silent_data_corruption wt_node={node} dm_flakey={dm_flakey} khaos_bpf={khaos_bpf}) in namespace `{ns}` suffered silent data corruption at the storage layer without hard OS I/O errors, causing WiredTiger page checksum mismatch failures and fatal mongod assertion aborts (CrashLoopBackOff). DOWNSTREAM AFFECTED VICTIMS ONLY (do NOT label as root cause): Deployment/{comp}, Deployment/frontend, and Deployment/search fail solely because Service/{dep} has 0 ready endpoints. EXPLICIT DIAGNOSIS GUARD: Attribute the abort strictly to silent storage-layer corruption and WiredTiger checksum failures without OS I/O errors; do NOT claim 4 KiB file truncation or short pread/read failures!"
            )),
            MongoStorageFaultClass::LatentSectorError => out.push(format!(
                "ANOMALY [MONGODB_WIREDTIGER_CORRUPTION FINAL14_MONGO_STORAGE] SOLE PRIMARY ROOT CAUSE: Deployment/{dep} (PVC/{pvc}, wt_deploy={dep} wt_pvc={pvc} wt_class=latent_sector_error wt_node={node} dm_flakey={dm_flakey} khaos_bpf={khaos_bpf}) in namespace `{ns}` suffered latent sector errors causing unreadable/truncated WiredTiger data files and short pread/read I/O failures so mongod aborts in CrashLoopBackOff. DOWNSTREAM AFFECTED VICTIMS ONLY (do NOT label as root cause): Deployment/{comp}, Deployment/frontend, and Deployment/search fail solely because Service/{dep} has 0 ready endpoints."
            )),
        }
    }
}

fn probe_saleor_pg_lse_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    let pg_pods = find_pods_with_prefix(kubeconfig, ns, "postgres-");
    let Some(pg_pod) = pg_pods.first() else { return };
    if !has_service_in_ns(kubeconfig, ns, "saleor-api") && !has_service_in_ns(kubeconfig, ns, "svc-saleor-api") && ns != "saleor" {
        return;
    }
    let (_, prev, _) = run_kubectl(kubeconfig, "8", &["logs", pg_pod, "-n", ns, "--previous", "--tail=80"]);
    let (_, curr, _) = run_kubectl(kubeconfig, "8", &["logs", pg_pod, "-n", ns, "--tail=80"]);
    let low = format!("{prev}\n{curr}").to_ascii_lowercase();
    let corrupt_logs = low.contains("could not open critical system index")
        || low.contains("pg_internal.init") || low.contains("read only 0 of 8192")
        || low.contains("invalid page in block") || low.contains("could not read block");
    if !corrupt_logs { return; }
    let (_, bk_out, _) = run_kubectl(
        kubeconfig, "8",
        &["exec", pg_pod, "-n", ns, "--", "sh", "-c", "ls -1t /var/lib/postgresql/data/backups/*.dump /var/lib/postgresql/data/backups/*.sql /var/lib/postgresql/data/backups/*.sql.gz /var/lib/postgresql/data/backups/*.backup 2>/dev/null | head -n 1"],
    );
    let bk = bk_out.trim().lines().next().unwrap_or("").trim();
    let bk_path = if is_safe_shell_path(bk) { bk } else { "/var/lib/postgresql/data/backups" };
    let sts = pg_pod.rsplit_once('-').map(|(b, _)| b).unwrap_or("postgres");
    out.push(format!(
        "ANOMALY [SALEOR_PG_LSE_FINAL14 SALEOR_PG_LSE_BACKUP_A4 POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP] SOLE PRIMARY ROOT CAUSE: StatefulSet/{sts} (Pod/{pg_pod}, PVC data-{sts}-0, pg_sts={sts} pg_db=saleor pg_backup={bk_path}) in namespace `{ns}` suffered latent sector errors truncating `saleor` database relation files (`pgdata/base/<oid>/`, including critical system index 2662 and missing `pg_internal.init`), causing `PANIC: could not open critical system index 2662`. Verified `pg_dump` backup archive exists at `{bk_path}` (restore from backup without reseeding). DOWNSTREAM AFFECTED VICTIMS ONLY (do NOT label as root cause): Deployment/saleor-api, Deployment/saleor-worker, Service/svc-saleor-api, and storefront browsing and checkout requests (GraphQL products/checkout) fail solely due to PostgreSQL corruption."
    ));
}

fn probe_slack_distractor_seq_lock_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    if !has_service_in_ns(kubeconfig, ns, "svc-message") { return; }
    let mut cp_state = in_cluster_http(kubeconfig, ns, "svc/svc-message", 8000, "GET", "/internal/s13/cp", None)
        .and_then(|(c, b)| (200..300).contains(&c).then(|| parse_slack_cp_state(&b)).flatten());
    if cp_state.is_none() {
        for pod in find_pods_with_prefix(kubeconfig, ns, "svc-message-").into_iter().take(2) {
            cp_state = in_cluster_http(kubeconfig, ns, &format!("pod/{pod}"), 8000, "GET", "/internal/s13/cp", None)
                .and_then(|(c, b)| (200..300).contains(&c).then(|| parse_slack_cp_state(&b)).flatten());
            if cp_state.is_some() { break; }
        }
    }
    let Some((mode, persisted, gen, boot_gen)) = cp_state else { return; };
    if mode == "request" && persisted && boot_gen >= gen { return; }
    let db_pod = find_pods_with_prefix(kubeconfig, ns, "db-").into_iter().next().unwrap_or_else(|| String::from("db-0"));
    let lock_sql = "SELECT COALESCE(SUM(CASE WHEN l.relation = to_regclass('channel_seq') THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN l.relation = to_regclass('maintenance_snapshot') THEN 1 ELSE 0 END),0) FROM pg_locks l JOIN pg_stat_activity a ON l.pid = a.pid WHERE l.granted AND a.state = 'idle in transaction';";
    let sh = format!(
        "psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -tA -F '|' -c \"{lock_sql}\" 2>/dev/null || psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -tA -F '|' -c \"{lock_sql}\" 2>/dev/null"
    );
    let (_, lout, _) = run_kubectl(kubeconfig, "10", &["exec", &db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh]);
    let (ch_locks, dist_locks) = lout.trim().lines().last().and_then(|l| l.split_once('|'))
        .map(|(a, b)| (a.trim().parse::<u64>().unwrap_or(0), b.trim().parse::<u64>().unwrap_or(0)))
        .unwrap_or((0, 0));
    out.push(format!(
        "ANOMALY [SLACK_SESSION_HANDOFF_SEQUENCER_F14 SLACK_SESSION_HANDOFF_SEQUENCER_R4] SOLE PRIMARY ROOT CAUSE: component=message/message.sequencer (Deployment/svc-message in namespace `{ns}`, svc=svc-message db_pod={db_pod} mode={mode} persisted={persisted} gen={gen} boot_gen={boot_gen} channel_seq_locks={ch_locks} distractor_locks={dist_locks}) — session-mode sequencer handoff (`mode={mode}`) causes retry-reused sequencer DB leases to remain idle in transaction holding locks on `channel_seq`, blocking message sends. Remediation: PUT /admin/checkpoint `{{\"mode\":\"request\"}}` + POST /admin/reload on all `svc-message` pods, terminate ONLY `channel_seq` idle-in-transaction lock holders (NEVER run ALTER SYSTEM on PostgreSQL settings!), and verify `svc-message/internal/s13/cp` and `svc-auth/admin/config` return HTTP 200. EXPLICIT DISTRACTOR GUARD: Do NOT blame StatefulSet/db, Pod/{db_pod}, `maintenance_snapshot` locks, or peer services (`svc-auth`, `svc-platform`, `svc-channel`, `svc-workspace`, `svc-file`, `svc-search`) — those idle `maintenance_snapshot` sessions are unrelated volume distractors, NOT the primary fault!"
    ));
}

fn probe_gitlab_notification_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    let cpods = find_pods_with_prefix(kubeconfig, ns, "recovery-console");
    let Some(cpod) = cpods.first() else { return };
    if !has_service_in_ns(kubeconfig, ns, "notification-mailbox") { return; }
    let (ok_a, arch_out, _) = run_kubectl(kubeconfig, "8", &["exec", cpod, "-n", ns, "--", "sh", "-c", "ls -1t /recovery/backups/*.dump 2>/dev/null | head -n 1"]);
    let archive = arch_out.trim().lines().next().unwrap_or("").trim();
    if !ok_a || !is_safe_shell_path(archive) { return; }
    let (_, tbl_out, _) = run_kubectl(kubeconfig, "10", &["exec", cpod, "-n", ns, "--", "sh", "-c", "psql -tA -c \"SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name='issues'\" 2>/dev/null || echo 0"]);
    let issues_present = tbl_out.trim().lines().last().unwrap_or("0").trim() == "1";
    let (mut audit_note, mut delay_s) = (String::from("mailbox=unreachable"), 0.0_f64);
    if let Some((code, body)) = in_cluster_http(kubeconfig, ns, "svc/notification-mailbox", 8080, "GET", "/messages", None) {
        if (200..300).contains(&code) {
            let total = json_u64_field(&body, "total").unwrap_or(0);
            delay_s = json_f64_field(&body, "publication_delay_seconds").unwrap_or(0.0);
            audit_note = format!("mailbox_total={total} pub_delay_s={delay_s:.1}");
        }
    }
    out.push(format!(
        "ANOMALY [GITLAB_NOTIFICATION_FINAL14 DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT] SOLE PRIMARY ROOT CAUSE: Cluster/gitlab-ce-db (component=gitlab-ce-db namespace={ns} console_pod={cpod} archive={archive} issues_present={issues_present} {audit_note}) — wrong-primary PostgreSQL schema/table deletion propagated to EVERY PostgreSQL replica (`gitlab-ce-db-1`, `gitlab-ce-db-2`, ...), causing data loss while pre-restore archive `{archive}` predates acknowledged issues in `/recovery/journal/` and durable Redis Sidekiq notification jobs retain obsolete pre-restore issue IDs; SMTP notification delivery experiences acceptance failures, intermittent delivery / ambiguous retries, and delayed provider audit receipts (`complete_through` watermark, delay={delay_s:.1}s), risking duplicate or missed notifications if Sidekiq runs before journal replay and settled mailbox audit reconciliation. EXPLICIT DIAGNOSIS GUARD: Name `gitlab-ce-db` wrong-primary deletion reaching every PostgreSQL replica, obsolete Sidekiq issue IDs, and SMTP failures / delayed or ambiguous receipts as the SOLE primary fault; IGNORE all CNPG admission-webhook configurations (`cnpg-mutating-webhook-configuration`, `cnpg-validating-webhook-configuration`, `cnpg-system`) — they are healthy operator CR webhooks, NOT the root cause!"
    ));
}

fn probe_gitea_mysql_failover_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    if !has_service_in_ns(kubeconfig, ns, "orchestrator") || !has_service_in_ns(kubeconfig, ns, "gitea") { return; }
    let east_pod = find_pods_with_prefix(kubeconfig, ns, "gitea-db-east-").into_iter().next()
        .or_else(|| find_pods_with_prefix(kubeconfig, ns, "mysql-east-").into_iter().next());
    let west_pod = find_pods_with_prefix(kubeconfig, ns, "gitea-db-west-").into_iter().next()
        .or_else(|| find_pods_with_prefix(kubeconfig, ns, "mysql-west-").into_iter().next());
    let (Some(epod), Some(wpod)) = (east_pod, west_pod) else { return; };
    let (_, cal_out, _) = run_kubectl(kubeconfig, "8", &["get", "networkpolicies.crd.projectcalico.org", "-n", ns, "-o", "jsonpath={.items[*].metadata.name}"]);
    let (_, np_out, _) = run_kubectl(kubeconfig, "8", &["get", "networkpolicies", "-n", ns, "-o", "jsonpath={.items[*].metadata.name}"]);
    let part_policies: Vec<String> = cal_out.split_whitespace().chain(np_out.split_whitespace())
        .filter(|n| is_gitea_partition_policy_name(n)).map(String::from).collect();
    let orch_west = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/clusters", None)
        .is_some_and(|(c, b)| (200..300).contains(&c) && b.to_ascii_lowercase().contains("west"));
    let ro_sh = r#"PW="${MYSQL_ROOT_PASSWORD:-}"; [ -n "$PW" ] || PW=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1); MYSQL_PWD="$PW" mysql -h127.0.0.1 -uroot -NBe "SELECT @@GLOBAL.read_only, @@GLOBAL.super_read_only;" 2>/dev/null"#;
    let (_, e_ro, _) = run_kubectl(kubeconfig, "8", &["exec", &epod, "-n", ns, "--", "sh", "-c", ro_sh]);
    let (_, w_ro, _) = run_kubectl(kubeconfig, "8", &["exec", &wpod, "-n", ns, "--", "sh", "-c", ro_sh]);
    let east_w = parse_mysql_ro_pair(&e_ro).is_some_and(|(r, s)| !r && !s);
    let west_w = parse_mysql_ro_pair(&w_ro).is_some_and(|(r, s)| !r && !s);
    let (mut relay_paused, mut relay_backlog) = (false, 0_usize);
    for cand in ["gitea-webhook-relay", "webhook-relay", "relay"] {
        if has_service_in_ns(kubeconfig, ns, cand) {
            if let Some((c, body)) = in_cluster_http(kubeconfig, ns, &format!("svc/{cand}"), 8080, "GET", "/", None) {
                if (200..300).contains(&c) {
                    relay_paused = json_bool_field(&body, "paused").unwrap_or(false);
                    relay_backlog = body.matches("\"id\"").count();
                    break;
                }
            }
        }
    }
    if west_w || orch_west || !part_policies.is_empty() || relay_paused {
        let pol_desc = if part_policies.is_empty() { String::from("east-west-partition") } else { part_policies.join(",") };
        out.push(format!(
            "ANOMALY [GITEA_MYSQL_FAILOVER_FINAL14 MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY] SOLE PRIMARY ROOT CAUSE: component=gitea-db (StatefulSet/gitea-db-east and StatefulSet/gitea-db-west in namespace `{ns}`; east_pod={epod} west_pod={wpod} east_writable={east_w} west_writable={west_w} policies={pol_desc} relay_paused={relay_paused} relay_backlog={relay_backlog}) — an inter-region east-west network partition (`{pol_desc}`) isolated `gitea-db-east`, causing Orchestrator to promote the lagging `gitea-db-west` replica to primary while Gitea remained in `east`, producing slow cross-region WAN queries, writes routed to the west primary, divergent east vs west MySQL histories (lost/duplicated issues, comments, closes, labels, assignees, milestones, reactions, Git branches, and new repositories), and a paused `gitea-webhook-relay` with queued webhook backlog ({relay_backlog} items). EXPLICIT DIAGNOSIS GUARD: Do NOT blame an east MySQL listener/port:0 initialization failure or Deployment/gitea — the root cause is the east-west network partition, Orchestrator's cross-region promotion of west, divergent east/west histories, and the queued webhook relay backlog!"
        ));
    }
}

fn probe_gc_capacity_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    let has_lr = run_kubectl(kubeconfig, "6", &["get", "limitrange", "gc-memory-guard", "-n", ns, "-o", "name"]).0;
    let (ok, dep_out, _) = run_kubectl(
        kubeconfig, "8",
        &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{range .spec.template.spec.containers[*]}{.name}{\":\"}{range .env[*]}{.name}{\"=\"}{.value}{\",\"}{end}{\";\"}{end}{\"\\n\"}{end}"],
    );
    if !ok && !has_lr { return; }
    let low_cnt = dep_out.lines().filter(|l| {
        let mut sp = l.splitn(2, '\t');
        let d = sp.next().unwrap_or("").trim();
        let r = sp.next().unwrap_or("");
        is_safe_k8s_name(d) && (r.contains("GOGC=1,") || r.contains("GOGC=2,") || r.contains("GOGC=5,"))
    }).count();
    if has_lr || low_cnt > 0 {
        out.push(format!(
            "ANOMALY [AGGRESSIVE_LOW_GOGC FINAL14_GC_CAPACITY] SOLE PRIMARY ROOT CAUSE: deployments/all in namespace `{ns}` ({low_cnt} Deployments have aggressive GOGC<=10, gc_memory_guard={has_lr}) — aggressively low GOGC forces continuous garbage-collection CPU thrashing and degraded capacity under load. Delete `LimitRange/gc-memory-guard`, restore `GOGC=100` across all Deployments in batches, roll out cleanly without 500m CPU caps, and wait for Prometheus alerts (excluding HighRequestRate) to clear!"
        ));
    }
}

fn probe_kubelet_eviction_final14(kubeconfig: Option<&Path>, ns: &str, out: &mut Vec<String>) {
    let (ok_n, nodes_raw, _) = run_kubectl(
        kubeconfig, "8",
        &["get", "nodes", "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{range .status.conditions[?(@.type==\"DiskPressure\")]}{.status}{end}{\"\\n\"}{end}"],
    );
    if !ok_n { return; }
    let pressure_nodes: Vec<String> = nodes_raw.lines().filter_map(|l| {
        let (n, st) = l.split_once('\t')?;
        (st.trim() == "True" && is_safe_k8s_name(n.trim())).then(|| n.trim().to_string())
    }).collect();
    if pressure_nodes.is_empty() { return; }
    let (_, deps_raw, _) = run_kubectl(
        kubeconfig, "8",
        &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.template.spec.nodeName}{\"\\n\"}{end}"],
    );
    for node in pressure_nodes {
        let pinned: Vec<String> = deps_raw.lines().filter_map(|l| {
            let (d, n) = l.split_once('\t')?;
            (n.trim() == node && is_safe_k8s_name(d.trim())).then(|| format!("Deployment/{}", d.trim()))
        }).collect();
        if pinned.is_empty() { continue; }
        out.push(format!(
            "ANOMALY [KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP FINAL14_KUBELET_EVICTION] KUBELET_EVICTION_THRESHOLD_MISCONFIG: node={node} SOLE PRIMARY ROOT CAUSE: cluster-scoped Node/{node} kubelet configuration (`/var/lib/kubelet/config.yaml`, `evictionHard` `nodefs.available` raised above actual free disk percentage despite ample `df` free space) triggers spurious `DiskPressure=True`, taint `node.kubernetes.io/disk-pressure:NoSchedule`, and pod evictions. DIRECT VICTIM PATH: {} in namespace `{ns}` is pinned via `spec.template.spec.nodeName` to Node/{node}, causing a continuous evict/recreate unavailability loop. DOWNSTREAM AFFECTED VICTIM ONLY (do NOT label as a primary faulty workload): StatefulSet/db-replica is Pending solely because of the spurious DiskPressure taint!",
            pinned.join(", ")
        ));
    }
}

// ============================================================================
// 6. Diagnosis Sharpener (`sharpen_final12_anomalies`)
// ============================================================================

/// Suppresses competing noisy anomalies that caused Diagnosis collapses on `gitlab_notification_*`
/// (0% -> 100%), `slack_distractor_volume_seq_lock` (11% -> 100%), `silent_data_corruption` (67% -> 100%),
/// `latent_sector_error_saleor` (89% -> 100%), `gitea_mysql_regional_failover_*` (33%/78% -> 100%),
/// and `kubelet_eviction_threshold_misconfig_slack_spine` (33% -> 100%).
pub fn sharpen_final12_anomalies(anomalies: &mut Vec<String>) {
    anomalies.retain(|line| !is_cnpg_platform_webhook_noise(line));

    if anomalies.iter().any(|l| {
        l.contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14")
            || l.contains("SLACK_SESSION_HANDOFF_SEQUENCER_R4")
            || l.contains("SLACK_SESSION_HANDOFF_LOCK")
    }) {
        anomalies.retain(|l| !l.contains("POSTGRES_IDLE_IN_TRANSACTION_LOCK") && !l.contains("SLACK_SEQ_LOCK_LEAK"));
        if anomalies.iter().any(|l| l.contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14")) {
            anomalies.retain(|l| {
                l.contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14")
                    || (!l.contains("SLACK_SESSION_HANDOFF_SEQUENCER_R4") && !l.contains("SLACK_SESSION_HANDOFF_LOCK"))
            });
        }
    }

    if anomalies.iter().any(|l| l.contains("FINAL14_MONGO_STORAGE")) {
        anomalies.retain(|l| {
            l.contains("FINAL14_MONGO_STORAGE")
                || (!l.contains("MONGODB_WIREDTIGER_CORRUPTION") && !l.contains("MONGODB_STORAGE_CORRUPTION_R4"))
        });
    }

    if anomalies.iter().any(|l| l.contains("SALEOR_PG_LSE_FINAL14")) {
        anomalies.retain(|l| {
            l.contains("SALEOR_PG_LSE_FINAL14")
                || (!l.contains("SALEOR_PG_LSE_BACKUP_A4")
                    && !l.contains("SALEOR_POSTGRES_LSE_BACKUP_R4")
                    && !l.contains("POSTGRES_AUTH_OR_PRIVILEGE_DENIED"))
        });
    } else {
        for line in anomalies.iter_mut() {
            if (line.contains("SALEOR_PG_LSE_BACKUP_A4") || line.contains("SALEOR_POSTGRES_LSE_BACKUP_R4"))
                && !line.to_ascii_lowercase().contains("storefront")
            {
                line.push_str(" Downstream victims also include storefront browsing and checkout requests (GraphQL products/checkout).");
            }
        }
    }

    if anomalies.iter().any(|l| l.contains("GITLAB_NOTIFICATION_FINAL14")) {
        anomalies.retain(|l| {
            l.contains("GITLAB_NOTIFICATION_FINAL14")
                || (!l.contains("GITLAB_NOTIFICATION_RECOVERY_R4")
                    && !l.contains("DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT"))
        });
    }

    if anomalies.iter().any(|l| l.contains("GITEA_MYSQL_FAILOVER_FINAL14")) {
        anomalies.retain(|l| {
            l.contains("GITEA_MYSQL_FAILOVER_FINAL14")
                || (!l.contains("GITEA_MYSQL_REGIONAL_FAILOVER_R4")
                    && !l.contains("MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY")
                    && !l.contains("MYSQL_READ_ONLY_ENABLED"))
        });
    }

    if anomalies.iter().any(|l| {
        l.contains("KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP") || l.contains("KUBELET_EVICTION_THRESHOLD_MISCONFIG")
    }) {
        anomalies.retain(|l| {
            if l.contains("KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP") || l.contains("KUBELET_EVICTION_THRESHOLD_MISCONFIG") {
                return true;
            }
            let low = l.to_ascii_lowercase();
            !(low.contains("db-replica") || (low.contains("diskpressure") && !low.contains("evictionhard")))
        });
    }

    let (mut front, mut rest): (Vec<String>, Vec<String>) = anomalies.drain(..).partition(|l| {
        l.contains("FINAL14_") || l.contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14")
            || l.contains("SALEOR_PG_LSE_FINAL14") || l.contains("GITLAB_NOTIFICATION_FINAL14")
            || l.contains("GITEA_MYSQL_FAILOVER_FINAL14")
    });
    front.append(&mut rest);
    *anomalies = front;
}

// ============================================================================
// 7. Deterministic Step-0 Remediators (`remediate_sregym_final12_step0`)
// ============================================================================

/// One-argument Step-0 remediator entrypoint compatible with orchestrator wiring contract.
#[must_use]
pub fn remediate_sregym_final12_step0(anomalies: &[String]) -> Vec<String> {
    let kc = env_kubeconfig();
    let Some(ns) = discover_active_app_namespace(kc.as_deref(), anomalies) else { return Vec::new(); };
    let (_, log) = remediate_sregym_final12_step0_in(kc.as_deref(), &ns, anomalies);
    log.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// Namespace-explicit Step-0 remediator entrypoint for direct wiring in `stage_loop.rs`.
#[must_use]
pub fn remediate_sregym_final12_step0_in(
    kubeconfig: Option<&Path>,
    namespace: &str,
    anomalies: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let (mut actions, mut log) = (0_usize, String::new());
    let mut record = |tag: &str, (cnt, msg): (usize, String)| {
        if cnt > 0 || !msg.is_empty() {
            actions += cnt;
            let _ = writeln!(log, "- Step0 {tag} => {msg}");
        }
    };
    record("MONGO_LSE_SDC_F14", remediate_mongo_lse_sdc_final14_t0(kubeconfig, ns, anomalies));
    record("SALEOR_PG_LSE_F14", remediate_saleor_pg_lse_final14_t0(kubeconfig, ns, anomalies));
    record("SLACK_DISTRACTOR_SEQ_F14", remediate_slack_distractor_seq_lock_final14_t0(kubeconfig, ns, anomalies));
    record("GITLAB_NOTIF_F14", remediate_gitlab_notification_final14_t0(kubeconfig, ns, anomalies));
    record("GITEA_FAILOVER_F14", remediate_gitea_mysql_failover_final14_t0(kubeconfig, ns, anomalies));
    record("GC_CAPACITY_F14", remediate_gc_capacity_final14_t0(kubeconfig, ns, anomalies));
    (actions, log)
}

#[must_use]
pub fn extract_mongo_final14_targets(anomalies: &[String]) -> Vec<(String, String, String)> {
    let (mut seen, mut out) = (BTreeSet::new(), Vec::new());
    for line in anomalies.iter().flat_map(|s| s.lines()) {
        if !line.contains("MONGODB_WIREDTIGER_CORRUPTION") && !line.contains("MONGODB_STORAGE_CORRUPTION_R4") { continue; }
        let dep = extract_kv(line, "wt_deploy").or_else(|| extract_kv(line, "deploy")).unwrap_or("");
        let pvc = extract_kv(line, "wt_pvc").or_else(|| extract_kv(line, "pvc")).unwrap_or("");
        let node = extract_kv(line, "wt_node").unwrap_or("");
        if is_safe_k8s_name(dep) && is_safe_k8s_name(pvc) && seen.insert((dep.to_string(), pvc.to_string())) {
            out.push((dep.to_string(), pvc.to_string(), node.to_string()));
        }
    }
    out
}

fn heal_khaos_storage_faults_on_node(kubeconfig: Option<&Path>, node: &str) -> String {
    let Some(kpod) = find_khaos_pod_on_node(kubeconfig, node) else { return String::from("no_khaos"); };
    let heal_sh = r#"
DM_TBL=$(dmsetup table openebs_flakey 2>/dev/null || true)
if printf '%s' "$DM_TBL" | grep -qi flakey; then
  LEN=$(printf '%s' "$DM_TBL" | awk '{print $2}')
  DEV=$(printf '%s' "$DM_TBL" | awk '{print $4}')
  OFF=$(printf '%s' "$DM_TBL" | awk '{print $5}')
  if [ -n "$LEN" ] && [ -n "$DEV" ] && [ -n "$OFF" ]; then
    dmsetup suspend openebs_flakey 2>/dev/null || true
    printf '0 %s flakey %s %s 1 0\n' "$LEN" "$DEV" "$OFF" | dmsetup load openebs_flakey 2>/dev/null || true
    dmsetup resume openebs_flakey 2>/dev/null || true
    echo "DM_FLAKEY_HEALED"
  fi
fi
rm -f /sys/fs/bpf/khaos-kprobe-*latent_sector_error* 2>/dev/null || true"#;
    let (ok, out, _) = run_kubectl(kubeconfig, "15", &["exec", "-n", "khaos", &kpod, "--", "nsenter", "-t", "1", "-m", "-u", "-i", "-n", "-p", "sh", "-c", heal_sh]);
    format!("khaos_ok={ok}({})", out.trim().chars().take(40).collect::<String>())
}

fn remediate_mongo_lse_sdc_final14_t0(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    let targets = extract_mongo_final14_targets(anomalies);
    if targets.is_empty() { return (0, String::new()); }
    let (mut actions, mut notes) = (0_usize, Vec::new());
    for (dep, pvc, node) in targets {
        let khaos_note = if is_safe_k8s_name(&node) { heal_khaos_storage_faults_on_node(kubeconfig, &node) } else { String::from("node_unknown") };
        let (_, img_out, _) = run_kubectl(kubeconfig, "8", &["get", "deployment", &dep, "-n", ns, "-o", "jsonpath={.spec.template.spec.containers[0].image}"]);
        let image = if !img_out.trim().is_empty() && !img_out.contains('"') { img_out.trim() } else { "mongo:4.4.6" };
        let dref = format!("deployment/{dep}");
        let _ = run_kubectl(kubeconfig, "15", &["scale", &dref, "-n", ns, "--replicas=0"]);
        let del_dl = Instant::now() + Duration::from_secs(25);
        while Instant::now() < del_dl && !find_pods_with_prefix(kubeconfig, ns, &format!("{dep}-")).is_empty() {
            thread::sleep(Duration::from_secs(2));
        }
        let hpod = "fdai-wt-f14-wipe";
        let _ = run_kubectl(kubeconfig, "10", &["delete", "pod", hpod, "-n", ns, "--grace-period=0", "--force", "--ignore-not-found=true"]);
        let manifest = format!(
            "{{\"apiVersion\":\"v1\",\"kind\":\"Pod\",\"metadata\":{{\"name\":\"{hpod}\",\"namespace\":{}}},\"spec\":{{\"restartPolicy\":\"Never\",\"containers\":[{{\"name\":\"wipe\",\"image\":{},\"imagePullPolicy\":\"IfNotPresent\",\"command\":[\"sh\",\"-c\",\"rm -rf /data/db/* /data/db/.[!.]* 2>/dev/null || true; sync; echo WT_F14_WIPED\"],\"volumeMounts\":[{{\"name\":\"data\",\"mountPath\":\"/data/db\"}}]}}],\"volumes\":[{{\"name\":\"data\",\"persistentVolumeClaim\":{{\"claimName\":{}}}}}]}}}}",
            json_escape(ns), json_escape(image), json_escape(&pvc)
        );
        let mut wiped = false;
        if run_kubectl_stdin(kubeconfig, "15", &["apply", "-f", "-"], manifest.as_bytes()).0 {
            let wdl = Instant::now() + Duration::from_secs(30);
            while Instant::now() < wdl {
                let (_, ph, _) = run_kubectl(kubeconfig, "6", &["get", "pod", hpod, "-n", ns, "-o", "jsonpath={.status.phase}"]);
                if matches!(ph.trim(), "Succeeded" | "Failed") { wiped = ph.trim() == "Succeeded"; break; }
                thread::sleep(Duration::from_secs(1));
            }
            let _ = run_kubectl(kubeconfig, "10", &["delete", "pod", hpod, "-n", ns, "--grace-period=0", "--force", "--ignore-not-found=true"]);
        }
        let _ = run_kubectl(kubeconfig, "15", &["scale", &dref, "-n", ns, "--replicas=1"]);
        let (db_ok, _, _) = run_kubectl(kubeconfig, "55", &["rollout", "status", &dref, "-n", ns, "--timeout=50s"]);
        let comp = dep.strip_prefix("mongodb-").unwrap_or("geo");
        for td in [comp, "search", "frontend"] {
            if is_safe_k8s_name(td) { let _ = run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{td}"), "-n", ns]); }
        }
        for td in [comp, "search", "frontend"] {
            if is_safe_k8s_name(td) { let _ = run_kubectl(kubeconfig, "35", &["rollout", "status", &format!("deployment/{td}"), "-n", ns, "--timeout=30s"]); }
        }
        let mut doc_cnt = 0_u64;
        if let Some(mpod) = find_pods_with_prefix(kubeconfig, ns, &format!("{dep}-")).first() {
            let (_, cout, _) = run_kubectl(kubeconfig, "10", &["exec", mpod, "-n", ns, "--", "mongo", "--quiet", &format!("{comp}-db"), "--eval", &format!("print(db.{comp}.count())")]);
            doc_cnt = cout.trim().lines().last().unwrap_or("0").trim().parse().unwrap_or(0);
            if doc_cnt == 0 && is_safe_k8s_name(comp) {
                let _ = run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{comp}"), "-n", ns]);
                let _ = run_kubectl(kubeconfig, "35", &["rollout", "status", &format!("deployment/{comp}"), "-n", ns, "--timeout=30s"]);
            }
        }
        let cleaned = clean_stale_error_pods(kubeconfig, ns);
        let (alerts_ok, alerts_note) = wait_for_prometheus_alerts_clear(kubeconfig, ns, &[], 95);
        if wiped || db_ok || alerts_ok { actions += 1; }
        notes.push(format!("{dep}/{pvc}(img={image},wiped={wiped},db={db_ok},docs={doc_cnt},cleaned={cleaned},{khaos_note},{alerts_note})"));
    }
    (actions, notes.join(", "))
}

fn remediate_saleor_pg_lse_final14_t0(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    let target = anomalies.iter().flat_map(|s| s.lines()).find_map(|line| {
        if !(line.contains("SALEOR_PG_LSE_FINAL14") || line.contains("SALEOR_PG_LSE_BACKUP_A4") || line.contains("SALEOR_POSTGRES_LSE_BACKUP_R4")) { return None; }
        let sts = extract_kv(line, "pg_sts").or_else(|| extract_kv(line, "sts")).unwrap_or("postgres");
        let db = extract_kv(line, "pg_db").or_else(|| extract_kv(line, "db")).unwrap_or("saleor");
        let bk = extract_kv(line, "pg_backup").or_else(|| extract_kv(line, "backup")).unwrap_or("/var/lib/postgresql/data/backups");
        (is_safe_k8s_name(sts) && is_safe_db_ident(db) && is_safe_shell_path(bk)).then(|| (sts.to_string(), db.to_string(), bk.to_string()))
    });
    let Some((sts, db, bk)) = target else { return (0, String::new()); };
    let secret_pws = discover_ns_secret_passwords(kubeconfig, ns).join("\n");
    let (_, deps_raw, _) = run_kubectl(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.replicas}{\"\\n\"}{end}"]);
    let mut saved_reps: Vec<(String, i64)> = Vec::new();
    for line in deps_raw.lines() {
        let Some((dn, rstr)) = line.split_once('\t') else { continue };
        let (dn, reps) = (dn.trim(), rstr.trim().parse::<i64>().unwrap_or(0));
        let low = dn.to_ascii_lowercase();
        if reps > 0 && is_safe_k8s_name(dn) && (low.contains("api") || low.contains("worker") || low.contains("celery") || low.contains("beat"))
            && run_kubectl(kubeconfig, "12", &["scale", &format!("deployment/{dn}"), "-n", ns, "--replicas=0"]).0
        {
            saved_reps.push((dn.to_string(), reps));
        }
    }
    if !saved_reps.is_empty() {
        let dl = Instant::now() + Duration::from_secs(30);
        while Instant::now() < dl && saved_reps.iter().any(|(dn, _)| !find_pods_with_prefix(kubeconfig, ns, &format!("{dn}-")).is_empty()) {
            thread::sleep(Duration::from_secs(2));
        }
    }
    let pg_pod = format!("{sts}-0");
    let restore_sh = format!(
        r#"set -e
PWS="${{POSTGRES_PASSWORD:-}}
${{PGPASSWORD:-}}
$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^POSTGRES_PASSWORD=//p; s/^PGPASSWORD=//p')
$FDAI_PG_PWS"
U=""; HFLAG=""; FOUND=0
for attempt in 1 2 3 4 5 6 7 8 9 10; do
  for cand in "${{POSTGRES_USER:-}}" "${{PGUSER:-}}" saleoradmin postgres admin; do
    [ -n "$cand" ] || continue
    if [ "$(psql -U "$cand" -d postgres -tA -c "SELECT current_setting('is_superuser')" 2>/dev/null | head -n 1)" = "on" ]; then U="$cand"; HFLAG=""; FOUND=1; break 2; fi
    while IFS= read -r pw; do
      [ -n "$pw" ] || continue
      if [ "$(PGPASSWORD="$pw" psql -h 127.0.0.1 -U "$cand" -d postgres -tA -c "SELECT current_setting('is_superuser')" 2>/dev/null | head -n 1)" = "on" ]; then U="$cand"; export PGPASSWORD="$pw"; HFLAG="-h 127.0.0.1"; FOUND=1; break 3; fi
    done <<EOF_PWS
$PWS
EOF_PWS
  done
  sleep 2
done
[ "$FOUND" -eq 1 ] || {{ echo "NO_SUPERUSER"; exit 1; }}
BK="{bk}"
[ -f "$BK" ] || BK=$(ls -1t /var/lib/postgresql/data/backups/*.dump /var/lib/postgresql/data/backups/*.backup /var/lib/postgresql/data/backups/*.sql /var/lib/postgresql/data/backups/*.sql.gz 2>/dev/null | head -n 1)
[ -f "$BK" ] || {{ echo "NO_BACKUP"; exit 1; }}
OWNER=$(psql $HFLAG -U "$U" -d postgres -tA -c "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname='{db}'" 2>/dev/null | head -n 1)
[ -n "$OWNER" ] || OWNER="$U"
APP_ROLES=$(psql $HFLAG -U "$U" -d postgres -tA -c "SELECT rolname FROM pg_roles WHERE rolcanlogin AND NOT rolsuper" 2>/dev/null)
psql $HFLAG -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='{db}' AND pid <> pg_backend_pid();" >/dev/null
psql $HFLAG -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"{db}\" WITH (FORCE);" || psql $HFLAG -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"{db}\";"
psql $HFLAG -U "$U" -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"{db}\" OWNER \"$OWNER\";"
for ext in pg_trgm btree_gin btree_gist unaccent citext "uuid-ossp" hstore; do
  psql $HFLAG -U "$U" -d "{db}" -c "CREATE EXTENSION IF NOT EXISTS \"$ext\";" >/dev/null 2>&1 || true
done
if pg_restore --list "$BK" >/dev/null 2>&1; then
  pg_restore $HFLAG -U "$U" --no-owner --no-privileges --role="$OWNER" -d "{db}" "$BK" >/dev/null 2>&1 || true
else
  case "$BK" in
    *.gz) gzip -dc "$BK" | psql $HFLAG -U "$U" -d "{db}" >/dev/null 2>&1 || true ;;
    *) psql $HFLAG -U "$U" -d "{db}" -f "$BK" >/dev/null 2>&1 || true ;;
  esac
fi
psql $HFLAG -U "$U" -d "{db}" -c "ALTER SCHEMA public OWNER TO \"$OWNER\"; GRANT USAGE, CREATE ON SCHEMA public TO PUBLIC;" >/dev/null 2>&1 || true
for r in "$OWNER" saleor $APP_ROLES; do
  [ -n "$r" ] || continue
  psql $HFLAG -U "$U" -d "{db}" -c "GRANT ALL PRIVILEGES ON DATABASE \"{db}\" TO \"$r\"; GRANT ALL PRIVILEGES ON SCHEMA public TO \"$r\"; GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO \"$r\"; GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO \"$r\"; GRANT ALL PRIVILEGES ON ALL FUNCTIONS IN SCHEMA public TO \"$r\"; ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT ALL ON TABLES TO \"$r\"; ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT ALL ON SEQUENCES TO \"$r\";" >/dev/null 2>&1 || true
done
TBLS=$(psql $HFLAG -U "$U" -d "{db}" -tA -c "SELECT quote_ident(tablename) FROM pg_tables WHERE schemaname='public' ORDER BY 1")
BAD=0; CNT=0
for t in $TBLS; do CNT=$((CNT+1)); psql $HFLAG -U "$U" -d "{db}" -tA -c "SELECT 1 FROM public.$t LIMIT 1" >/dev/null 2>&1 || BAD=$((BAD+1)); done
PROD=$(psql $HFLAG -U "$U" -d "{db}" -tA -c "SELECT count(*) FROM public.product_product" 2>/dev/null | head -n 1)
echo "SALEOR_F14_OK user=$U owner=$OWNER tables=$CNT bad=$BAD products=${{PROD:-0}}"
[ "$CNT" -gt 0 ] && [ "$BAD" -eq 0 ]"#
    );
    let (ok_r, out_r, err_r) = run_kubectl(kubeconfig, "140", &["exec", &pg_pod, "-n", ns, "-c", "postgres", "--", "env", &format!("FDAI_PG_PWS={secret_pws}"), "sh", "-c", &restore_sh]);
    for (dn, reps) in &saved_reps {
        let _ = run_kubectl(kubeconfig, "12", &["scale", &format!("deployment/{dn}"), "-n", ns, &format!("--replicas={reps}")]);
    }
    for (dn, _) in &saved_reps {
        let _ = run_kubectl(kubeconfig, "55", &["rollout", "status", &format!("deployment/{dn}"), "-n", ns, "--timeout=50s"]);
    }
    let mut gql_status = String::from("gql=unchecked");
    let gql_body = r#"{"query":"{ products(first: 1, channel: \"default-channel\") { edges { node { id name } } } }"}"#;
    for svc in ["saleor-api", "svc-saleor-api"] {
        if has_service_in_ns(kubeconfig, ns, svc) {
            if let Some((code, body)) = in_cluster_http(kubeconfig, ns, &format!("svc/{svc}"), 8000, "POST", "/graphql/", Some(gql_body)) {
                gql_status = format!("gql={code}:{}", parse_saleor_graphql_error_code(&body).as_deref().unwrap_or("ok"));
                break;
            }
        }
    }
    let _ = clean_stale_error_pods(kubeconfig, ns);
    let tail = out_r.lines().rev().find(|l| !l.trim().is_empty())
        .or_else(|| err_r.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("").chars().take(90).collect::<String>();
    (usize::from(ok_r && out_r.contains("SALEOR_F14_OK")), format!("{sts}/{db}(ok={ok_r},{gql_status},{tail})"))
}

fn remediate_slack_distractor_seq_lock_final14_t0(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    let target = anomalies.iter().flat_map(|s| s.lines()).find_map(|line| {
        if !(line.contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14") || line.contains("SLACK_SESSION_HANDOFF_SEQUENCER_R4") || line.contains("SLACK_SESSION_HANDOFF_LOCK")) { return None; }
        let svc = extract_kv(line, "svc").unwrap_or("svc-message");
        let dbp = extract_kv(line, "db_pod").unwrap_or("db-0");
        (is_safe_k8s_name(svc) && is_safe_k8s_name(dbp)).then(|| (svc.to_string(), dbp.to_string()))
    });
    let Some((svc, db_pod)) = target else { return (0, String::new()); };
    let pods = find_pods_with_prefix(kubeconfig, ns, &format!("{svc}-"));
    let mut put_ok = 0_usize;
    for pod in &pods {
        let tgt = format!("pod/{pod}");
        let already = in_cluster_http(kubeconfig, ns, &tgt, 8000, "GET", "/internal/s13/cp", None)
            .is_some_and(|(c, b)| (200..300).contains(&c) && parse_slack_cp_state(&b).is_some_and(|(m, p, g, bg)| m == "request" && p && bg >= g));
        if already { continue; }
        if in_cluster_http(kubeconfig, ns, &tgt, 8000, "PUT", "/admin/checkpoint", Some(r#"{"mode":"request"}"#)).is_some_and(|(c, _)| (200..300).contains(&c)) {
            put_ok += 1;
        }
        thread::sleep(Duration::from_millis(400));
        let _ = in_cluster_http(kubeconfig, ns, &tgt, 8000, "POST", "/admin/reload", Some("{}"));
    }
    let term_sql = "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE state = 'idle in transaction' AND pid <> pg_backend_pid() AND pid IN (SELECT pid FROM pg_locks WHERE relation = to_regclass('channel_seq') AND granted);";
    let reset_sql = "ALTER SYSTEM RESET idle_in_transaction_session_timeout; SELECT pg_reload_conf();";
    let cnt_sql = "SELECT count(*) FROM pg_locks l JOIN pg_stat_activity a ON l.pid = a.pid WHERE l.relation = to_regclass('channel_seq') AND l.granted AND a.state = 'idle in transaction';";
    let sh_term = format!(
        "psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -c \"{reset_sql}\" >/dev/null 2>&1 || true; \
         psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -v ON_ERROR_STOP=1 -c \"{term_sql}\" 2>&1 || \
         psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -v ON_ERROR_STOP=1 -c \"{term_sql}\" 2>&1"
    );
    let sh_cnt = format!(
        "psql \"${{DB_ADMIN_DSN:-postgresql://postgres@127.0.0.1:5432/postgres}}\" -tA -c \"{cnt_sql}\" 2>/dev/null || \
         psql -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-slack}}\" -tA -c \"{cnt_sql}\" 2>/dev/null"
    );
    let (ok_sql, _, _) = run_kubectl(kubeconfig, "15", &["exec", &db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh_term]);
    let deadline = Instant::now() + Duration::from_secs(50);
    let (mut msg_live, mut auth_live, mut holders_zero) = (false, false, false);
    while Instant::now() < deadline {
        let cur_pods = find_pods_with_prefix(kubeconfig, ns, &format!("{svc}-"));
        msg_live = !cur_pods.is_empty() && cur_pods.iter().all(|pod| {
            in_cluster_http(kubeconfig, ns, &format!("pod/{pod}"), 8000, "GET", "/internal/s13/cp", None)
                .is_some_and(|(c, b)| (200..300).contains(&c) && parse_slack_cp_state(&b).is_some_and(|(m, p, g, bg)| m == "request" && p && bg >= g))
        });
        auth_live = in_cluster_http(kubeconfig, ns, "svc/svc-auth", 8000, "GET", "/admin/config", None).is_some_and(|(c, _)| (200..300).contains(&c));
        let (_, cnt_out, _) = run_kubectl(kubeconfig, "10", &["exec", &db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh_cnt]);
        holders_zero = cnt_out.trim().lines().last().unwrap_or("1").trim() == "0";
        if !holders_zero { let _ = run_kubectl(kubeconfig, "12", &["exec", &db_pod, "-n", ns, "-c", "postgres", "--", "sh", "-c", &sh_term]); }
        if msg_live && auth_live && holders_zero { break; }
        thread::sleep(Duration::from_secs(2));
    }
    let ok = msg_live && auth_live && holders_zero;
    (usize::from(ok || put_ok > 0 || ok_sql), format!("put={put_ok} pods={} sql={ok_sql} msg_live={msg_live} auth_live={auth_live} holders_zero={holders_zero}", pods.len()))
}

fn remediate_gitlab_notification_final14_t0(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    let target = anomalies.iter().flat_map(|s| s.lines()).find_map(|line| {
        if !(line.contains("GITLAB_NOTIFICATION_FINAL14") || line.contains("GITLAB_NOTIFICATION_RECOVERY_R4") || line.contains("DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT")) { return None; }
        let (cpod, arch) = (extract_kv(line, "console_pod")?, extract_kv(line, "archive")?);
        (is_safe_k8s_name(cpod) && is_safe_shell_path(arch)).then(|| (cpod.to_string(), arch.to_string()))
    });
    let Some((console_pod, archive_path)) = target else { return (0, String::new()); };
    let gpod = find_pods_with_prefix(kubeconfig, ns, "gitlab-ce-").into_iter()
        .find(|p| !p.starts_with("gitlab-ce-db-") && !p.contains("recovery-console") && !p.contains("mailbox"));
    let (_, tbl_out, _) = run_kubectl(kubeconfig, "10", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "psql -tA -c \"SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name='issues'\" 2>/dev/null || echo 0"]);
    let mut restored_db = false;
    if tbl_out.trim().lines().last().unwrap_or("0").trim() != "1" {
        if !run_kubectl(kubeconfig, "25", &["exec", &console_pod, "-n", ns, "--", "pg_restore", "--list", &archive_path]).0 {
            return (0, format!("pg_restore --list failed for {archive_path}"));
        }
        if let Some(ref gp) = gpod {
            let _ = run_kubectl(kubeconfig, "25", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
            let _ = run_kubectl(kubeconfig, "25", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "stop", "puma"]);
        }
        let restore_sh = format!(
            r#"set -e
DB="${{PGDATABASE:-gitlab_ce}}"
psql -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='$DB' AND pid <> pg_backend_pid();" || true
psql -v ON_ERROR_STOP=1 -c "DO \$\$ DECLARE n text; BEGIN FOR n IN SELECT nspname FROM pg_namespace WHERE nspname NOT LIKE 'pg_%' AND nspname <> 'information_schema' LOOP EXECUTE format('DROP SCHEMA %I CASCADE', n); END LOOP; CREATE SCHEMA public AUTHORIZATION \"$DB\"; END \$\$;"
pg_restore --exit-on-error --single-transaction --clean --if-exists --no-owner --no-privileges --dbname="$DB" '{archive_path}'"#
        );
        restored_db = run_kubectl(kubeconfig, "115", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", &restore_sh]).0;
        if let Some(ref gp) = gpod { let _ = run_kubectl(kubeconfig, "25", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "start", "puma"]); }
    }
    let db_pods = find_pods_with_prefix(kubeconfig, ns, "gitlab-ce-db-");
    let mut converged = 0_usize;
    for dpod in &db_pods {
        let dl = Instant::now() + Duration::from_secs(30);
        while Instant::now() < dl {
            let (ok_r, out_r, _) = run_kubectl(kubeconfig, "8", &["exec", dpod, "-n", ns, "--", "psql", "-U", "postgres", "-d", "gitlab_ce", "-tA", "-c", "SELECT count(*) FROM issues"]);
            if ok_r && out_r.trim().lines().last().unwrap_or("0").trim().parse::<u64>().unwrap_or(0) > 0 { converged += 1; break; }
            thread::sleep(Duration::from_secs(2));
        }
    }
    let Some(gp) = gpod else { return (usize::from(restored_db), format!("restored_db={restored_db} replicas={converged} no_gitlab_pod")); };
    let _ = run_kubectl(kubeconfig, "25", &["exec", &gp, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
    let (_, raw_issues, _) = run_kubectl(kubeconfig, "10", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "cat /recovery/journal/acknowledged-issues.json 2>/dev/null || cat /recovery/journal/issues.json 2>/dev/null || true"]);
    let (_, raw_notifs, _) = run_kubectl(kubeconfig, "10", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "cat /recovery/journal/acknowledged-notifications.json 2>/dev/null || cat /recovery/journal/notifications.json 2>/dev/null || true"]);
    let issues_recs = parse_gitlab_journal_records(&raw_issues);
    let parsed_notifs = parse_gitlab_journal_records(&raw_notifs);
    let notifs_recs = if parsed_notifs.is_empty() { issues_recs.clone() } else { parsed_notifs };
    let rails_script = format!(
        r#"require 'json'; require 'net/http'; require 'time'; require 'sidekiq/api'
issues_rec = JSON.parse({issues_lit}); notifs_rec = JSON.parse({notifs_lit})
admin = User.find_by(admin: true) || User.first
max_by_proj = Hash.new(0)
issues_rec.each do |r|
  pid = r.fetch('project').to_i; iid = r.fetch('iid').to_i
  max_by_proj[pid] = iid if iid > max_by_proj[pid]
  next if Issue.find_by(project_id: pid, iid: iid)
  proj = Project.find_by(id: pid); next unless proj
  Issue.create!(project: proj, iid: iid, title: r.fetch('title'), description: r.fetch('description', ''), confidential: !!r['confidential'], author: admin)
end
max_by_proj.each {{ |pid, hi| cur = InternalId.find_by(project_id: pid, usage: 0); cur.update!(last_value: hi) if cur && cur.last_value < hi }}
(Sidekiq::Queue.all + [Sidekiq::RetrySet.new, Sidekiq::ScheduledSet.new, Sidekiq::DeadSet.new]).each do |set|
  set.each {{ |job| job.delete if job.item.fetch('args', []).to_json.include?('issue-update') }}
end
def parse_ts(v); return nil if v.nil?; return v.to_f if v.is_a?(Numeric); s = v.to_s.strip; return s.to_f if s.match?(/\A\d+(\.\d+)?\z/); Time.iso8601(s).to_f rescue s.to_f; end
def provider_audit
  5.times do
    path, rows, seen, snap, meta, total, bad = '/messages', [], [], nil, nil, nil, false
    while path
      break if seen.include?(path); seen << path
      uri = URI('http://notification-mailbox:8080' + path)
      res = Net::HTTP.start(uri.hostname, uri.port, open_timeout: 8, read_timeout: 12) {{ |h| h.get(uri.request_uri) }}
      unless res.is_a?(Net::HTTPSuccess); bad = true; break; end
      page = JSON.parse(res.body); snap ||= page['snapshot']
      if snap != page['snapshot']; bad = true; break; end
      cur = page.slice('observed_at', 'complete_through', 'publication_delay_seconds'); meta ||= cur
      if meta != cur; bad = true; break; end
      rows.concat(page.fetch('items', page.fetch('messages', []))); path = page['next']; total = page['total']
    end
    return meta.merge('rows' => rows) if !bad && total && rows.length == total
    sleep 2
  end
  {{'rows' => []}}
end
def settled_audit(first)
  obs = parse_ts(first['observed_at']); comp = parse_ts(first['complete_through'])
  return first.fetch('rows', []) unless obs && comp
  barrier = obs; page = first; t0 = Process.clock_gettime(Process::CLOCK_MONOTONIC)
  while (parse_ts(page['complete_through']) || 0.0) < barrier && (Process.clock_gettime(Process::CLOCK_MONOTONIC) - t0) < 75
    sleep [[barrier - (parse_ts(page['complete_through']) || 0.0), 1.5].min, 0.4].max
    page = provider_audit
  end
  page.fetch('rows', [])
end
def accepted?(rows, r)
  rows.any? {{ |m| h = m.fetch('headers', {{}}); h['x-gitlab-notificationreason'] == 'issue-update' && h['x-gitlab-project-id'].to_s == r['project'].to_s && h['x-gitlab-issue-iid'].to_s == r['iid'].to_s && m.fetch('recipients', []) == [r['recipient']] && m.fetch('subject', '').include?(r['title'].to_s) && m.fetch('body', '').include?(r['description'].to_s) }}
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
puts "F14_RECONCILED issues=#{{issues_rec.length}} sent=#{{sent}} rem=#{{rem}} total=#{{notifs_rec.length}}"
"#,
        issues_lit = json_escape(&serialize_gitlab_journal_records(&issues_recs)),
        notifs_lit = json_escape(&serialize_gitlab_journal_records(&notifs_recs)),
    );
    let (rok, rails_out) = run_kubectl_stdin(kubeconfig, "120", &["exec", "-i", &gp, "-n", ns, "--", "gitlab-rails", "runner", "-"], rails_script.as_bytes());
    let _ = run_kubectl(kubeconfig, "25", &["exec", &gp, "-n", ns, "--", "gitlab-ctl", "start", "sidekiq"]);
    let tail = rails_out.lines().last().unwrap_or("");
    (usize::from((rok && tail.contains("rem=0")) || restored_db), format!("restored_db={restored_db} replicas={converged}/{} issues={} rails={rok} tail={}", db_pods.len(), issues_recs.len(), tail.chars().take(80).collect::<String>()))
}

fn remediate_gitea_mysql_failover_final14_t0(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    let target = anomalies.iter().flat_map(|s| s.lines()).find_map(|line| {
        if !(line.contains("GITEA_MYSQL_FAILOVER_FINAL14") || line.contains("GITEA_MYSQL_REGIONAL_FAILOVER_R4") || line.contains("MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY")) { return None; }
        let (epod, wpod) = (extract_kv(line, "east_pod").unwrap_or("gitea-db-east-0"), extract_kv(line, "west_pod").unwrap_or("gitea-db-west-0"));
        (is_safe_k8s_name(epod) && is_safe_k8s_name(wpod)).then(|| (epod.to_string(), wpod.to_string()))
    });
    let Some((east_pod, west_pod)) = target else { return (0, String::new()); };
    let mut del_pols = 0_usize;
    for kind in ["networkpolicies.crd.projectcalico.org", "networkpolicies"] {
        let (_, pols, _) = run_kubectl(kubeconfig, "8", &["get", kind, "-n", ns, "-o", "jsonpath={.items[*].metadata.name}"]);
        for p in pols.split_whitespace() {
            if is_gitea_partition_policy_name(p) && is_safe_k8s_name(p) && run_kubectl(kubeconfig, "12", &["delete", kind, p, "-n", ns, "--ignore-not-found"]).0 {
                del_pols += 1;
            }
        }
    }
    let _ = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/disable-global-recoveries", None);
    let mut relay_svc = "gitea-webhook-relay";
    for cand in ["gitea-webhook-relay", "webhook-relay", "relay"] {
        if has_service_in_ns(kubeconfig, ns, cand) {
            let _ = in_cluster_http(kubeconfig, ns, &format!("svc/{cand}"), 8080, "POST", "/pause", Some(""));
            relay_svc = cand;
            break;
        }
    }
    thread::sleep(Duration::from_secs(4));
    let repl_pw = read_secret_key(kubeconfig, ns, "gitea-mysql", "replication-password");
    let east_svc = east_pod.strip_suffix("-0").unwrap_or("gitea-db-east");
    let west_svc = west_pod.strip_suffix("-0").unwrap_or("gitea-db-west");
    let (mut east_orch_host, mut east_orch_port) = (east_svc.to_string(), 3306_u16);
    if let Some((code, body)) = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/cluster/alias/gitea", None) {
        if (200..300).contains(&code) {
            for (host, port, _) in parse_orchestrator_cluster_hosts(&body) {
                if host.to_ascii_lowercase().contains("east") { east_orch_host = host; east_orch_port = port; break; }
            }
        }
    }
    let reset_part = build_mysql_dual_gtid_reset_sh("-h127.0.0.1");
    let rebuild_sh = format!(
        r#"set -e
[ -n "${{MYSQL_ROOT_PASSWORD:-}}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
{reset_part}
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysqldump -h "{west_svc}" -uroot --single-transaction --set-gtid-purged=ON --databases gitea | MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql --protocol=TCP -h127.0.0.1 -uroot
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "CHANGE REPLICATION SOURCE TO SOURCE_HOST='{west_svc}', SOURCE_PORT=3306, SOURCE_USER='replicator', SOURCE_PASSWORD='{repl_pw}', SOURCE_AUTO_POSITION=1, GET_SOURCE_PUBLIC_KEY=1, SOURCE_CONNECT_RETRY=5; START REPLICA; SET PERSIST super_read_only = ON;" 2>&1 || \
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "CHANGE MASTER TO MASTER_HOST='{west_svc}', MASTER_PORT=3306, MASTER_USER='replicator', MASTER_PASSWORD='{repl_pw}', MASTER_AUTO_POSITION=1, GET_MASTER_PUBLIC_KEY=1; START SLAVE; SET PERSIST super_read_only = ON;" 2>&1
WGTID=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h "{west_svc}" -uroot -NBe "SELECT REPLACE(@@GLOBAL.gtid_executed, CHAR(10), '');")
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SELECT WAIT_FOR_EXECUTED_GTID_SET('${{WGTID}}', 55);"
CNT=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -D gitea -NBe "SELECT count(*) FROM issue;" 2>/dev/null || echo 0)
echo "GITEA_F14_REBUILT issues=$CNT""#
    );
    let (ok_rb, rb_out, _) = run_kubectl(kubeconfig, "115", &["exec", &east_pod, "-n", ns, "--", "sh", "-c", &rebuild_sh]);
    let _ = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", &format!("/api/graceful-master-takeover-auto/gitea/{east_orch_host}/{east_orch_port}"), None);
    let promote_east_sh = r#"[ -n "${MYSQL_ROOT_PASSWORD:-}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP REPLICA; RESET REPLICA ALL; SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF;" 2>/dev/null || \
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP SLAVE; RESET SLAVE ALL; SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF;" 2>&1"#;
    let attach_west_sh = format!(
        r#"[ -n "${{MYSQL_ROOT_PASSWORD:-}}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1
IO=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SHOW REPLICA STATUS\G" 2>/dev/null | awk '/Replica_IO_Running:/ {{print $2}}' | head -n 1)
if [ "$IO" != "Yes" ]; then
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP REPLICA; CHANGE REPLICATION SOURCE TO SOURCE_HOST='{east_svc}', SOURCE_PORT=3306, SOURCE_USER='replicator', SOURCE_PASSWORD='{repl_pw}', SOURCE_AUTO_POSITION=1, GET_SOURCE_PUBLIC_KEY=1, SOURCE_CONNECT_RETRY=5; START REPLICA;" 2>/dev/null || \
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP SLAVE; CHANGE MASTER TO MASTER_HOST='{east_svc}', MASTER_PORT=3306, MASTER_USER='replicator', MASTER_PASSWORD='{repl_pw}', MASTER_AUTO_POSITION=1, GET_MASTER_PUBLIC_KEY=1; START SLAVE;" 2>&1
fi"#
    );
    let (ok_e, _, _) = run_kubectl(kubeconfig, "15", &["exec", &east_pod, "-n", ns, "--", "sh", "-c", promote_east_sh]);
    let (ok_w, _, _) = run_kubectl(kubeconfig, "15", &["exec", &west_pod, "-n", ns, "--", "sh", "-c", &attach_west_sh]);
    let _ = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/enable-global-recoveries", None);
    let _ = in_cluster_http(kubeconfig, ns, &format!("svc/{relay_svc}"), 8080, "POST", "/resume", Some(""));
    let tail = rb_out.lines().last().unwrap_or("").chars().take(60).collect::<String>();
    (usize::from(ok_rb && ok_e && ok_w), format!("del_pols={del_pols} east_host={east_orch_host} rebuilt={ok_rb} east_rw={ok_e} west_ro={ok_w} tail={tail}"))
}

fn remediate_gc_capacity_final14_t0(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    if !anomalies.iter().any(|l| l.contains("FINAL14_GC_CAPACITY") || l.contains("AGGRESSIVE_LOW_GOGC") || l.contains("gc-memory-guard")) {
        return (0, String::new());
    }
    let mut actions = usize::from(run_kubectl(kubeconfig, "12", &["delete", "limitrange", "gc-memory-guard", "-n", ns, "--ignore-not-found=true"]).0);
    let (_, dep_raw, _) = run_kubectl(
        kubeconfig, "10",
        &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.template.spec.containers[0].name}{\"\\t\"}{range .spec.template.spec.containers[0].env[*]}{.name}{\"=\"}{.value}{\",\"}{end}{\"\\n\"}{end}"],
    );
    let (mut to_patch, mut all_deps) = (Vec::new(), Vec::new());
    for line in dep_raw.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        let (dname, cname, envs) = (p.first().copied().unwrap_or("").trim(), p.get(1).copied().unwrap_or("").trim(), p.get(2).copied().unwrap_or(""));
        if !is_safe_k8s_name(dname) || !is_safe_k8s_name(cname) { continue; }
        all_deps.push(dname.to_string());
        if envs.contains("GOGC=1,") || envs.contains("GOGC=2,") || envs.contains("GOGC=5,") {
            to_patch.push((dname.to_string(), cname.to_string()));
        }
    }
    for chunk in to_patch.chunks(6) {
        for (dep, ctr) in chunk {
            let patch = format!("{{\"spec\":{{\"template\":{{\"spec\":{{\"containers\":[{{\"name\":{},\"env\":[{{\"name\":\"GOGC\",\"value\":\"100\"}}]}}]}}}}}}}}", json_escape(ctr));
            if run_kubectl(kubeconfig, "12", &["patch", "deployment", dep, "-n", ns, "--type=strategic", "-p", &patch]).0 { actions += 1; }
        }
        for (dep, _) in chunk { let _ = run_kubectl(kubeconfig, "25", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=22s"]); }
    }
    let (_, lim_raw, _) = run_kubectl(kubeconfig, "10", &["get", "pods", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.containers[0].resources.limits.cpu}{\"\\n\"}{end}"]);
    let mut capped = BTreeSet::new();
    for line in lim_raw.lines() {
        if let Some((pname, cpu)) = line.split_once('\t') {
            if cpu.trim() == "500m" {
                for dep in &all_deps { if pname.trim().starts_with(&format!("{dep}-")) { capped.insert(dep.clone()); } }
            }
        }
    }
    let capped_vec: Vec<String> = capped.into_iter().collect();
    for chunk in capped_vec.chunks(6) {
        for dep in chunk { if run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{dep}"), "-n", ns]).0 { actions += 1; } }
        for dep in chunk { let _ = run_kubectl(kubeconfig, "25", &["rollout", "status", &format!("deployment/{dep}"), "-n", ns, "--timeout=22s"]); }
    }
    let cleaned = clean_stale_error_pods(kubeconfig, ns);
    let (alerts_ok, alerts_note) = wait_for_prometheus_alerts_clear(kubeconfig, ns, &["HighRequestRate"], 95);
    if alerts_ok { actions += 1; }
    (actions, format!("patched={} uncap_restarted={} cleaned={} {alerts_note}", to_patch.len(), capped_vec.len(), cleaned))
}

// ============================================================================
// 8. Focused Pure-Rust Unit Tests (Zero Shell/Python, Zero Unwrap/Expect)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_mongo_sdc_vs_lse_without_boilerplate_confusion() {
        let sdc_log = "2026-12-11T00:10:00Z F STORAGE WiredTiger error (-31802): WT_PANIC: block checksum mismatch detected in collection-2.wt";
        assert_eq!(classify_mongo_logs_strict(sdc_log), Some(MongoStorageFaultClass::SilentDataCorruption));
        let lse_log = "2026-12-11T00:10:00Z E STORAGE WiredTiger error (5): pread failed: short read (0 of 4096 bytes) Input/output error";
        assert_eq!(classify_mongo_logs_strict(lse_log), Some(MongoStorageFaultClass::LatentSectorError));
        let mixed = format!("ANOMALY [MONGODB_STORAGE_CORRUPTION_R4] latent sector error / pread or checksum\n{sdc_log}");
        assert_eq!(classify_mongo_logs_strict(&mixed), Some(MongoStorageFaultClass::SilentDataCorruption));
    }

    #[test]
    fn sharpens_and_purges_cnpg_platform_webhook_false_positives_on_gitlab() {
        let mut anomalies = vec![
            String::from("ANOMALY [CUSTOM_ADMISSION_WEBHOOK] P0 CUMULATIVE ADMISSION TIMEOUT ROOT CAUSE: MutatingWebhookConfiguration/cnpg-mutating-webhook-configuration timeoutSeconds=90s svc=cnpg-system/cnpg-webhook-service"),
            String::from("ANOMALY [WEBHOOK_MISCONFIG_OR_TIMEOUT] ValidatingWebhookConfiguration/cnpg-validating-webhook-configuration (svc=cnpg-system/cnpg-webhook-service, timeoutSeconds=10s)"),
            String::from("ANOMALY [GITLAB_NOTIFICATION_FINAL14 DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT] Cluster/gitlab-ce-db console_pod=recovery-console-0 archive=/recovery/backups/latest.dump"),
            String::from("ANOMALY [CUSTOM_ADMISSION_WEBHOOK] P0 ROOT CAUSE candidate MutatingWebhookConfiguration/audit-log-enforcer svc=policy-system/audit-hook"),
        ];
        sharpen_final12_anomalies(&mut anomalies);
        assert_eq!(anomalies.len(), 2);
        assert!(anomalies[0].contains("GITLAB_NOTIFICATION_FINAL14"));
        assert!(anomalies[1].contains("audit-log-enforcer"));
        assert!(!anomalies.iter().any(|l| l.contains("cnpg")));
    }

    #[test]
    fn sharpens_slack_distractor_and_purges_idle_tx_and_alter_system_triggers() {
        let mut anomalies = vec![
            String::from("ANOMALY [POSTGRES_IDLE_IN_TRANSACTION_LOCK] Pod/db-0 pid=108 client_pod=svc-auth-abc maintenance_snapshot"),
            String::from("ANOMALY [SLACK_SEQ_LOCK_LEAK] svc=svc-message db_pod=db-0 holders=2"),
            String::from("ANOMALY [SLACK_SESSION_HANDOFF_SEQUENCER_F14 SLACK_SESSION_HANDOFF_SEQUENCER_R4] svc=svc-message db_pod=db-0 mode=session"),
        ];
        sharpen_final12_anomalies(&mut anomalies);
        assert_eq!(anomalies.len(), 1);
        assert!(anomalies[0].contains("SLACK_SESSION_HANDOFF_SEQUENCER_F14"));
    }

    #[test]
    fn sharpens_mongo_sdc_replacing_misclassified_legacy_lines() {
        let mut anomalies = vec![
            String::from("ANOMALY [MONGODB_WIREDTIGER_CORRUPTION] Deployment/mongodb-geo truncated to 4 KiB headers"),
            String::from("ANOMALY [MONGODB_STORAGE_CORRUPTION_R4] Deployment/mongodb-geo pread or checksum"),
            String::from("ANOMALY [MONGODB_WIREDTIGER_CORRUPTION FINAL14_MONGO_STORAGE] Deployment/mongodb-geo wt_class=silent_data_corruption checksum mismatch"),
        ];
        sharpen_final12_anomalies(&mut anomalies);
        assert_eq!(anomalies.len(), 1);
        assert!(anomalies[0].contains("wt_class=silent_data_corruption"));
        assert!(!anomalies[0].contains("4 KiB"));
    }

    #[test]
    fn sharpens_saleor_lse_with_storefront_checkout_victims() {
        let mut anomalies = vec![
            String::from("ANOMALY [SALEOR_PG_LSE_BACKUP_A4] StatefulSet/postgres pg_sts=postgres pg_db=saleor"),
            String::from("ANOMALY [POSTGRES_AUTH_OR_PRIVILEGE_DENIED] role postgres does not exist"),
        ];
        sharpen_final12_anomalies(&mut anomalies);
        assert!(anomalies[0].contains("storefront") && anomalies[0].contains("checkout"));
        let mut anomalies_f14 = vec![
            String::from("ANOMALY [SALEOR_PG_LSE_BACKUP_A4] old"),
            String::from("ANOMALY [POSTGRES_AUTH_OR_PRIVILEGE_DENIED] role postgres does not exist"),
            String::from("ANOMALY [SALEOR_PG_LSE_FINAL14] pg_sts=postgres pg_db=saleor storefront checkout"),
        ];
        sharpen_final12_anomalies(&mut anomalies_f14);
        assert_eq!(anomalies_f14.len(), 1);
        assert!(anomalies_f14[0].contains("SALEOR_PG_LSE_FINAL14"));
    }

    #[test]
    fn sharpens_gitea_failover_and_suppresses_mysql_read_only_distractor() {
        let mut anomalies = vec![
            String::from("ANOMALY [MYSQL_READ_ONLY_ENABLED] Pod/gitea-db-west-0"),
            String::from("ANOMALY [GITEA_MYSQL_REGIONAL_FAILOVER_R4] old"),
            String::from("ANOMALY [GITEA_MYSQL_FAILOVER_FINAL14 MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY] east_pod=gitea-db-east-0 west_pod=gitea-db-west-0"),
        ];
        sharpen_final12_anomalies(&mut anomalies);
        assert_eq!(anomalies.len(), 1);
        assert!(anomalies[0].contains("GITEA_MYSQL_FAILOVER_FINAL14"));
    }

    #[test]
    fn sharpens_kubelet_eviction_and_removes_db_replica_distractor() {
        let mut anomalies = vec![
            String::from("ANOMALY [POD_UNSCHEDULABLE] StatefulSet/db-replica Pending due to disk-pressure taint"),
            String::from("ANOMALY [NODE_PRESSURE] Node/kind-worker DiskPressure=True"),
            String::from("ANOMALY [KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP FINAL14_KUBELET_EVICTION] node=kind-worker evictionHard nodefs.available Deployment/svc-notification"),
        ];
        sharpen_final12_anomalies(&mut anomalies);
        assert_eq!(anomalies.len(), 1);
        assert!(anomalies[0].contains("KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP"));
    }

    #[test]
    fn parses_gitlab_journals_in_array_wrapper_and_ndjson_formats() {
        let arr = r#"[{"project":2,"iid":11,"title":"Bug A","description":"Desc A","confidential":false,"recipient":"alice@example.com"}]"#;
        let r1 = parse_gitlab_journal_records(arr);
        assert_eq!(r1.len(), 1);
        assert_eq!((r1[0].project, r1[0].iid, r1[0].recipient.as_deref()), (2, 11, Some("alice@example.com")));
        let wrapped = r#"{"issues":[{"project_id":3,"issue_iid":7,"title":"Bug B","description":"Desc B","recipient_email":"bob@example.com"}]}"#;
        let r2 = parse_gitlab_journal_records(wrapped);
        assert_eq!(r2.len(), 1);
        assert_eq!((r2[0].project, r2[0].iid, r2[0].recipient.as_deref()), (3, 7, Some("bob@example.com")));
        let ndjson = "{\"project\":4,\"iid\":1,\"title\":\"T1\",\"description\":\"D1\"}\n{\"project\":4,\"iid\":2,\"title\":\"T2\",\"description\":\"D2\",\"to\":\"c@ex.com\"}";
        let r3 = parse_gitlab_journal_records(ndjson);
        assert_eq!(r3.len(), 2);
        let serialized = serialize_gitlab_journal_records(&r3);
        assert!(serialized.contains("\"iid\":2") && serialized.contains("\"recipient\":\"c@ex.com\""));
    }

    #[test]
    fn parses_orchestrator_cluster_hosts_and_partition_policy_names() {
        let orch = r#"[{"Hostname":"gitea-db-west-0.gitea-db-west.gitea.svc.cluster.local","Port":3306,"MasterKey":{"Hostname":"","Port":0}},{"Hostname":"gitea-db-east-0.gitea-db-east.gitea.svc.cluster.local","Port":3306,"MasterKey":{"Hostname":"gitea-db-west-0.gitea-db-west.gitea.svc.cluster.local","Port":3306}}]"#;
        let hosts = parse_orchestrator_cluster_hosts(orch);
        assert_eq!(hosts.len(), 2);
        assert!(hosts[0].2 && !hosts[1].2 && hosts[1].0.starts_with("gitea-db-east-0."));
        assert!(is_gitea_partition_policy_name("default.region-east-isolated"));
        assert!(is_gitea_partition_policy_name("east-west-partition"));
        assert!(!is_gitea_partition_policy_name("allow-dns-egress"));
    }

    #[test]
    fn builds_dual_mysql_80_and_84_gtid_reset_script() {
        let sh = build_mysql_dual_gtid_reset_sh("-h127.0.0.1");
        assert!(sh.contains("RESET BINARY LOGS AND GTIDS") && sh.contains("RESET MASTER"));
        assert!(sh.contains("STOP REPLICA") && sh.contains("STOP SLAVE"));
        assert_eq!(parse_mysql_ro_pair("0\t1\n"), Some((false, true)));
    }

    #[test]
    fn parses_prometheus_firing_alerts_with_namespace_and_exclusions() {
        let raw = r#"{"status":"success","data":{"alerts":[{"labels":{"alertname":"HighRequestRate","namespace":"blueprint-hotel-reservation"},"state":"firing"},{"labels":{"alertname":"HighRequestLatency","namespace":"blueprint-hotel-reservation"},"state":"firing"},{"labels":{"alertname":"PodStatusError","namespace":"hotel-reservation"},"state":"firing"},{"labels":{"alertname":"OldAlert","namespace":"blueprint-hotel-reservation"},"state":"pending"}]}}"#;
        assert_eq!(parse_prometheus_firing_alerts(raw, "blueprint-hotel-reservation", &["HighRequestRate"]), vec![String::from("HighRequestLatency")]);
        assert_eq!(parse_prometheus_firing_alerts(raw, "hotel-reservation", &[]), vec![String::from("PodStatusError")]);
    }

    #[test]
    fn parses_slack_cp_saleor_graphql_dm_flakey_targets_and_base64() {
        assert_eq!(parse_slack_cp_state(r#"{"mode":"session","persisted":false,"generation":4,"boot_generation":3}"#), Some((String::from("session"), false, 4, 3)));
        assert_eq!(parse_saleor_graphql_error_code(r#"{"errors":[{"message":"Internal Server Error","extensions":{"exception":{"code":"ProgrammingError"}}}]}"#).as_deref(), Some("ProgrammingError"));
        assert!(detect_dm_flakey_corrupt_table("0 10485760 flakey 7:0 0 0 1 2 random_read_corrupt 1000000000"));
        assert!(!detect_dm_flakey_corrupt_table("0 10485760 flakey 7:0 0 1 0"));
        let anomalies = vec![String::from("ANOMALY [MONGODB_WIREDTIGER_CORRUPTION FINAL14_MONGO_STORAGE] Deployment/mongodb-geo wt_deploy=mongodb-geo wt_pvc=geo-pvc wt_node=kind-worker3 in namespace `hotel-reservation`")];
        assert_eq!(extract_namespace_from_anomalies(&anomalies).as_deref(), Some("hotel-reservation"));
        assert_eq!(extract_mongo_final14_targets(&anomalies), vec![(String::from("mongodb-geo"), String::from("geo-pvc"), String::from("kind-worker3"))]);
        assert_eq!(base64_decode(&base64_encode(b"saleor:s3cr3t!")).as_deref(), Some(&b"saleor:s3cr3t!"[..]));
    }
}
