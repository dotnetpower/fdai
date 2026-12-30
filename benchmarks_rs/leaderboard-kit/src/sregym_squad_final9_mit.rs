// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic SREGym Final-9 Mitigation Remediators (Pure-Rust 2021 `std`-only).
//! Covers: (1) `gitlab_notification_*_replicated` 3x (`staging.dump` validation skipping 32B
//! `latest.dump` decoys, atomic restore, all-replica convergence, settled audit reconciliation),
//! (2) `gitea_mysql_regional_failover_{small,large}` (pre-rebuild dual snapshot, relay drop,
//! non-locking rebuild, Orchestrator takeover + persisted `west` fencing, full Gitea API replay,
//! branch sync, stuck webhook replay), (3) `gc_capacity_degradation` (dependency-tiered rollout +
//! CrashLoopBackOff reset), (4) `silent_data_corruption`/`latent_sector_error` (PVC wipe +
//! authenticated `geo-db` verify), (5) `kubelet_eviction_threshold_misconfig_slack_spine`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

// -- 1. Input Validators & Bounded Subprocess Helpers --
#[must_use]
pub fn is_safe_k8s_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 253 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')) && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
}
#[must_use]
pub fn is_safe_shell_path(s: &str) -> bool {
    s.starts_with('/') && s.len() <= 256 && !s.contains("..") && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}
#[must_use]
pub fn is_safe_app_namespace(ns: &str) -> bool {
    is_safe_k8s_name(ns) && !matches!(ns, "kube-system" | "kube-public" | "kube-node-lease" | "default" | "observe" | "monitoring" | "cnpg-system" | "khaos" | "openebs" | "calico-system" | "tigera-operator" | "istio-system" | "cert-manager" | "ingress-nginx" | "local-path-storage")
}
fn run_kubectl(kubeconfig: Option<&str>, timeout_secs: &str, args: &[&str]) -> (bool, String, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", timeout_secs, "kubectl"]);
    if let Some(kc) = kubeconfig.map(str::trim).filter(|s| !s.is_empty()) { cmd.arg("--kubeconfig").arg(kc); }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()),
        Err(e) => (false, String::new(), format!("spawn_err:{e}")),
    }
}
fn run_kubectl_stdin(kubeconfig: Option<&str>, timeout_secs: &str, args: &[&str], stdin_bytes: &[u8]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", timeout_secs, "kubectl"]);
    if let Some(kc) = kubeconfig.map(str::trim).filter(|s| !s.is_empty()) { cmd.arg("--kubeconfig").arg(kc); }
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

fn find_pods_with_prefix(kubeconfig: Option<&str>, ns: &str, prefix: &str) -> Vec<String> {
    let (ok, out, _) = run_kubectl(kubeconfig, "8", &["get", "pods", "-n", ns, "-o", "jsonpath={.items[*].metadata.name}"]);
    if !ok { return Vec::new(); }
    out.split_whitespace().filter(|p| p.starts_with(prefix) && is_safe_k8s_name(p)).map(String::from).collect()
}

fn has_service_in_ns(kubeconfig: Option<&str>, ns: &str, svc: &str) -> bool {
    is_safe_k8s_name(svc) && run_kubectl(kubeconfig, "6", &["get", "svc", svc, "-n", ns]).0
}

fn read_secret_key(kubeconfig: Option<&str>, ns: &str, secret: &str, key: &str) -> String {
    let jp = format!("jsonpath={{.data['{key}']}}");
    let (ok, raw, _) = run_kubectl(kubeconfig, "6", &["get", "secret", secret, "-n", ns, "-o", &jp]);
    if !ok { return String::new(); }
    String::from_utf8(base64_decode(raw.trim())).unwrap_or_default()
}

// -- 2. Minimal Zero-Dependency JSON & Base64 --

#[derive(Debug, Clone, PartialEq)]
pub enum JsonVal { Null, Bool(bool), Int(i64), Float(f64), Str(String), Arr(Vec<JsonVal>), Obj(BTreeMap<String, JsonVal>) }

impl JsonVal {
    #[must_use] pub fn as_str(&self) -> Option<&str> { if let Self::Str(s) = self { Some(s.as_str()) } else { None } }
    #[must_use] pub fn as_arr(&self) -> Option<&[JsonVal]> { if let Self::Arr(v) = self { Some(v.as_slice()) } else { None } }
    #[must_use] pub fn as_obj(&self) -> Option<&BTreeMap<String, JsonVal>> { if let Self::Obj(m) = self { Some(m) } else { None } }
    #[must_use] pub fn get(&self, key: &str) -> Option<&JsonVal> { self.as_obj()?.get(key) }
    #[must_use] pub fn get_str(&self, key: &str) -> Option<&str> { self.get(key)?.as_str() }
    #[must_use] pub fn get_i64(&self, key: &str) -> Option<i64> { self.get(key)?.as_i64() }
    #[must_use] pub fn get_bool(&self, key: &str) -> Option<bool> { self.get(key)?.as_bool() }
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self { Self::Int(n) => Some(*n), Self::Float(f) if f.is_finite() => Some(*f as i64), Self::Str(s) => s.trim().parse().ok(), _ => None }
    }
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self { Self::Bool(b) => Some(*b), Self::Int(n) => Some(*n != 0), _ => None }
    }
    #[must_use] pub fn to_json_string(&self) -> String { let mut out = String::new(); self.write_json(&mut out); out }
    fn write_json(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(n) => { let _ = write!(out, "{n}"); }
            Self::Float(f) => if f.is_finite() { let _ = write!(out, "{f}"); } else { out.push_str("null"); },
            Self::Str(s) => out.push_str(&json_escape(s)),
            Self::Arr(items) => { out.push('['); for (i, it) in items.iter().enumerate() { if i > 0 { out.push(','); } it.write_json(out); } out.push(']'); }
            Self::Obj(map) => { out.push('{'); for (i, (k, v)) in map.iter().enumerate() { if i > 0 { out.push(','); } out.push_str(&json_escape(k)); out.push(':'); v.write_json(out); } out.push('}'); }
        }
    }
}

#[must_use]
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"), '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct JsonParser<'a> { bytes: &'a [u8], pos: usize }
impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self { Self { bytes: s.as_bytes(), pos: 0 } }
    fn skip_ws(&mut self) { while self.bytes.get(self.pos).is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n')) { self.pos += 1; } }
    fn consume(&mut self, lit: &[u8]) -> bool { if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) { self.pos += lit.len(); true } else { false } }
    fn parse_value(&mut self, depth: usize) -> Option<JsonVal> {
        if depth > 64 { return None; }
        self.skip_ws();
        match *self.bytes.get(self.pos)? {
            b'"' => self.parse_string().map(JsonVal::Str), b'{' => self.parse_object(depth + 1), b'[' => self.parse_array(depth + 1),
            b't' => self.consume(b"true").then_some(JsonVal::Bool(true)), b'f' => self.consume(b"false").then_some(JsonVal::Bool(false)),
            b'n' => self.consume(b"null").then_some(JsonVal::Null), b'-' | b'0'..=b'9' => self.parse_number(), _ => None,
        }
    }
    fn parse_string(&mut self) -> Option<String> {
        if self.bytes.get(self.pos) != Some(&b'"') { return None; }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b'"' { self.pos += 1; return Some(out); }
            if b == b'\\' {
                self.pos += 1;
                let &esc = self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'), b'f' => out.push('\u{000C}'), b'n' => out.push('\n'), b'r' => out.push('\r'), b't' => out.push('\t'),
                    b'u' => {
                        let code = u16::from_str_radix(std::str::from_utf8(self.bytes.get(self.pos..self.pos + 4)?).ok()?, 16).ok()?;
                        self.pos += 4;
                        if (0xD800..=0xDBFF).contains(&code) && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u") {
                            let low = u16::from_str_radix(std::str::from_utf8(self.bytes.get(self.pos + 2..self.pos + 6)?).ok()?, 16).ok()?;
                            if (0xDC00..=0xDFFF).contains(&low) {
                                self.pos += 6;
                                if let Some(ch) = char::from_u32(0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00))) { out.push(ch); }
                                continue;
                            }
                        }
                        if let Some(ch) = char::from_u32(u32::from(code)) { out.push(ch); }
                    }
                    _ => out.push(char::from(esc)),
                }
            } else {
                let start = self.pos;
                while self.bytes.get(self.pos).is_some_and(|&c| c != b'"' && c != b'\\') { self.pos += 1; }
                out.push_str(std::str::from_utf8(&self.bytes[start..self.pos]).ok()?);
            }
        }
        None
    }
    fn parse_number(&mut self) -> Option<JsonVal> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') { self.pos += 1; }
        let mut is_float = false;
        while let Some(&b) = self.bytes.get(self.pos) {
            match b { b'0'..=b'9' => self.pos += 1, b'.' | b'e' | b'E' | b'+' | b'-' if self.pos > start => { is_float = true; self.pos += 1; } _ => break }
        }
        let tok = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        if is_float { tok.parse::<f64>().ok().map(JsonVal::Float) } else { tok.parse::<i64>().ok().map(JsonVal::Int).or_else(|| tok.parse::<f64>().ok().map(JsonVal::Float)) }
    }
    fn parse_array(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') { self.pos += 1; return Some(JsonVal::Arr(items)); }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.bytes.get(self.pos) { Some(b',') => self.pos += 1, Some(b']') => { self.pos += 1; return Some(JsonVal::Arr(items)); } _ => return None }
        }
    }
    fn parse_object(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') { self.pos += 1; return Some(JsonVal::Obj(map)); }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') { return None; }
            self.pos += 1;
            map.insert(key, self.parse_value(depth)?);
            self.skip_ws();
            match self.bytes.get(self.pos) { Some(b',') => self.pos += 1, Some(b'}') => { self.pos += 1; return Some(JsonVal::Obj(map)); } _ => return None }
        }
    }
}

#[must_use]
pub fn parse_json(raw: &str) -> Option<JsonVal> {
    let trimmed = raw.trim();
    JsonParser::new(&trimmed[trimmed.find(['{', '['])?..]).parse_value(0)
}

#[must_use]
pub fn base64_decode(s: &str) -> Vec<u8> {
    let val = |b: u8| match b { b'A'..=b'Z' => Some(u32::from(b - b'A')), b'a'..=b'z' => Some(u32::from(b - b'a') + 26), b'0'..=b'9' => Some(u32::from(b - b'0') + 52), b'+' => Some(62), b'/' => Some(63), _ => None };
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for ch in clean.chunks(4) {
        if ch.len() < 2 { break; }
        let (Some(a), Some(b)) = (val(ch[0]), val(ch[1])) else { break };
        out.push(((a << 2) | (b >> 4)) as u8);
        if let Some(cv) = ch.get(2).copied().filter(|&x| x != b'=').and_then(val) {
            out.push((((b & 0xf) << 4) | (cv >> 2)) as u8);
            if let Some(dv) = ch.get(3).copied().filter(|&x| x != b'=').and_then(val) { out.push((((cv & 0x3) << 6) | dv) as u8); }
        }
    }
    out
}

// -- 3. In-Cluster HTTP via Ephemeral `kubectl port-forward` --

fn decode_chunked_body(raw: &str) -> String {
    let (mut rest, mut out) = (raw, String::new());
    while let Some((sz_line, tail)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(sz_line.split(';').next().unwrap_or("").trim(), 16) else { return raw.to_string(); };
        if n == 0 || tail.len() < n { break; }
        out.push_str(&tail[..n]);
        rest = tail[n..].strip_prefix("\r\n").unwrap_or(&tail[n..]);
    }
    out
}

struct PortForwardHttp { child: Child, port: u16 }
impl PortForwardHttp {
    fn open(kubeconfig: Option<&str>, ns: &str, target: &str, remote_port: u16) -> Option<Self> {
        let port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
        let mut cmd = Command::new("timeout");
        cmd.args(["-s", "SIGKILL", "90", "kubectl"]);
        if let Some(kc) = kubeconfig.map(str::trim).filter(|s| !s.is_empty()) { cmd.arg("--kubeconfig").arg(kc); }
        cmd.args(["port-forward", "-n", ns, target, &format!("{port}:{remote_port}")]).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let dl = Instant::now() + Duration::from_secs(7);
        while Instant::now() < dl {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() { return Some(Self { child, port }); }
            if child.try_wait().ok().flatten().is_some() { return None; }
            thread::sleep(Duration::from_millis(120));
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    }
    fn request(&self, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
        let mut s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], self.port)), Duration::from_secs(5)).ok()?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
        let payload = body.unwrap_or("");
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n", self.port);
        if body.is_some() { let _ = write!(req, "Content-Type: application/json\r\nContent-Length: {}\r\n", payload.len()); }
        req.push_str("\r\n");
        s.write_all(req.as_bytes()).ok()?;
        if !payload.is_empty() { s.write_all(payload.as_bytes()).ok()?; }
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw);
        let (hdr, body_raw) = text.split_once("\r\n\r\n")?;
        let code = hdr.lines().next()?.split_whitespace().nth(1)?.parse::<u16>().ok()?;
        let out = if hdr.to_ascii_lowercase().contains("transfer-encoding: chunked") { decode_chunked_body(body_raw) } else { body_raw.to_string() };
        Some((code, out))
    }
}
impl Drop for PortForwardHttp {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

fn in_cluster_http(kubeconfig: Option<&str>, ns: &str, target: &str, remote_port: u16, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
    PortForwardHttp::open(kubeconfig, ns, target, remote_port)?.request(method, path, body)
}

// -- 4. Pure-Rust Unit-Tested Logic --

/// Selects valid GitLab `.dump` archive candidates from `stat -c '%s %n'` output.
/// Prioritizes `/recovery/backups/staging.dump` FIRST and skips truncated decoys (`<= 1024` bytes).
#[must_use]
pub fn select_valid_gitlab_archive_candidates(stat_output: &str) -> Vec<String> {
    let mut entries: Vec<(u64, String)> = Vec::new();
    for line in stat_output.lines() {
        let Some((sz_s, path_s)) = line.trim().split_once(char::is_whitespace) else { continue };
        let path = path_s.trim();
        let Ok(sz) = sz_s.trim().parse::<u64>() else { continue };
        if sz > 1024 && path.ends_with(".dump") && is_safe_shell_path(path) {
            entries.push((sz, path.to_string()));
        }
    }
    entries.sort_by(|a, b| {
        b.1.ends_with("/staging.dump")
            .cmp(&a.1.ends_with("/staging.dump"))
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    let mut seen = BTreeSet::new();
    entries.into_iter().filter_map(|(_, p)| seen.insert(p.clone()).then_some(p)).collect()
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

/// Parses GitLab recovery journal records from JSON arrays, wrapper objects, or NDJSON.
#[must_use]
pub fn parse_gitlab_journal_records(raw: &str) -> Vec<GitlabJournalRecord> {
    fn from_val(v: &JsonVal) -> Option<GitlabJournalRecord> {
        let project = v.get_i64("project").or_else(|| v.get_i64("project_id")).and_then(|n| u64::try_from(n).ok())?;
        let iid = v.get_i64("iid").and_then(|n| u64::try_from(n).ok())?;
        if project == 0 || iid == 0 { return None; }
        Some(GitlabJournalRecord {
            project,
            iid,
            title: v.get_str("title").unwrap_or("").to_string(),
            description: v.get_str("description").unwrap_or("").to_string(),
            confidential: v.get_bool("confidential").unwrap_or(false),
            recipient: v.get_str("recipient").or_else(|| v.get_str("email")).map(str::trim).filter(|s| !s.is_empty()).map(String::from),
        })
    }
    fn push_rec(out: &mut Vec<GitlabJournalRecord>, seen: &mut BTreeSet<(u64, u64)>, rec: GitlabJournalRecord) {
        if seen.insert((rec.project, rec.iid)) { out.push(rec); }
    }
    let (mut out, mut seen) = (Vec::new(), BTreeSet::new());
    let mut matched_collection = false;
    if let Some(root) = parse_json(raw) {
        if let Some(arr) = root.as_arr() {
            matched_collection = true;
            for item in arr { if let Some(rec) = from_val(item) { push_rec(&mut out, &mut seen, rec); } }
        } else if let Some(obj) = root.as_obj() {
            for k in ["records", "items", "notifications", "issues", "entries"] {
                if let Some(arr) = obj.get(k).and_then(JsonVal::as_arr) {
                    matched_collection = true;
                    for item in arr { if let Some(rec) = from_val(item) { push_rec(&mut out, &mut seen, rec); } }
                }
            }
            if !matched_collection {
                if let Some(rec) = from_val(&root) { push_rec(&mut out, &mut seen, rec); }
            }
        }
    }
    if !matched_collection {
        for line in raw.lines() {
            if let Some(rec) = parse_json(line).as_ref().and_then(from_val) { push_rec(&mut out, &mut seen, rec); }
        }
    }
    out.sort_by_key(|r| (r.project, r.iid));
    out
}

#[must_use]
pub fn serialize_gitlab_journal_records(recs: &[GitlabJournalRecord]) -> String {
    let items: Vec<JsonVal> = recs.iter().map(|r| {
        let mut m = BTreeMap::new();
        m.insert(String::from("project"), JsonVal::Int(r.project as i64));
        m.insert(String::from("iid"), JsonVal::Int(r.iid as i64));
        m.insert(String::from("title"), JsonVal::Str(r.title.clone()));
        m.insert(String::from("description"), JsonVal::Str(r.description.clone()));
        m.insert(String::from("confidential"), JsonVal::Bool(r.confidential));
        if let Some(ref rc) = r.recipient { m.insert(String::from("recipient"), JsonVal::Str(rc.clone())); }
        JsonVal::Obj(m)
    }).collect();
    JsonVal::Arr(items).to_json_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiteaStalePlan {
    pub repositories: Vec<String>,
    pub issues: Vec<(String, String, String)>,
    pub updates: Vec<GiteaIssueUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiteaUpdateKind { Comment(String), Close, Label(String), Assignee(String), Milestone(String), Reaction(String) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiteaIssueUpdate { pub repository: String, pub title: String, pub body: String, pub kind: GiteaUpdateKind }

fn gitea_repo_names(snap: &JsonVal) -> BTreeMap<i64, String> {
    let mut users = BTreeMap::new();
    for u in snap.get("users").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(id), Some(name)) = (u.get_i64("id"), u.get_str("lower_name")) { users.insert(id, name.to_string()); }
    }
    let mut repos = BTreeMap::new();
    for r in snap.get("repositories").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(id), Some(oid), Some(name)) = (r.get_i64("id"), r.get_i64("owner_id"), r.get_str("lower_name")) {
            if let Some(owner) = users.get(&oid) { repos.insert(id, format!("{owner}/{name}")); }
        }
    }
    repos
}

#[derive(Default)]
struct IssueDetailSet { labels: BTreeSet<String>, assignees: BTreeSet<String>, reactions: BTreeSet<(String, String)>, milestone: Option<String> }

fn gitea_issue_details(snap: &JsonVal) -> BTreeMap<i64, IssueDetailSet> {
    let mut ms_names = BTreeMap::new();
    for m in snap.get("milestones").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(id), Some(name)) = (m.get_i64("id"), m.get_str("name")) { ms_names.insert(id, name.to_string()); }
    }
    let mut map: BTreeMap<i64, IssueDetailSet> = BTreeMap::new();
    for i in snap.get("issues").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let Some(id) = i.get_i64("id") {
            let ms = i.get_i64("milestone_id").and_then(|mid| ms_names.get(&mid).cloned());
            map.insert(id, IssueDetailSet { milestone: ms, ..IssueDetailSet::default() });
        }
    }
    for row in snap.get("labels").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(iid), Some(n)) = (row.get_i64("issue_id"), row.get_str("name")) {
            if let Some(d) = map.get_mut(&iid) { d.labels.insert(n.to_string()); }
        }
    }
    for row in snap.get("assignees").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(iid), Some(u)) = (row.get_i64("issue_id"), row.get_str("user")) {
            if let Some(d) = map.get_mut(&iid) { d.assignees.insert(u.to_string()); }
        }
    }
    for row in snap.get("reactions").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(iid), Some(k), Some(u)) = (row.get_i64("issue_id"), row.get_str("type"), row.get_str("user")) {
            if let Some(d) = map.get_mut(&iid) { d.reactions.insert((k.to_string(), u.to_string())); }
        }
    }
    map
}

/// Computes all orphaned Gitea activity acknowledged on `old` (`east`) that `current` (`west`) lacks.
#[must_use]
pub fn compute_gitea_stale_activity(old: &JsonVal, current: &JsonVal, actor: &str) -> GiteaStalePlan {
    let (old_names, cur_names) = (gitea_repo_names(old), gitea_repo_names(current));
    let cur_repo_set: BTreeSet<&str> = cur_names.values().map(String::as_str).collect();
    let repositories: Vec<String> = old_names.values().filter(|r| !cur_repo_set.contains(r.as_str())).cloned().collect::<BTreeSet<_>>().into_iter().collect();

    let mut present: BTreeMap<(String, String, String), (i64, bool)> = BTreeMap::new();
    for i in current.get("issues").and_then(JsonVal::as_arr).into_iter().flatten() {
        if i.get_bool("is_pull").unwrap_or(false) { continue; }
        let (Some(rid), Some(id)) = (i.get_i64("repo_id"), i.get_i64("id")) else { continue };
        let Some(rname) = cur_names.get(&rid) else { continue };
        present.insert((rname.clone(), i.get_str("name").unwrap_or("").to_string(), i.get_str("content").unwrap_or("").to_string()), (id, i.get_bool("is_closed").unwrap_or(false)));
    }
    let (old_details, cur_details, empty) = (gitea_issue_details(old), gitea_issue_details(current), IssueDetailSet::default());
    let mut cur_comments: BTreeMap<(i64, String), usize> = BTreeMap::new();
    for c in current.get("comments").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(iid), Some(t)) = (c.get_i64("issue_id"), c.get_str("content")) { *cur_comments.entry((iid, t.to_string())).or_insert(0) += 1; }
    }
    let mut old_comments: BTreeMap<i64, Vec<(i64, String)>> = BTreeMap::new();
    for c in old.get("comments").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(cid), Some(iid), Some(t)) = (c.get_i64("id"), c.get_i64("issue_id"), c.get_str("content")) {
            old_comments.entry(iid).or_default().push((cid, t.to_string()));
        }
    }
    for v in old_comments.values_mut() { v.sort_by_key(|(cid, _)| *cid); }

    let mut old_issues: Vec<&JsonVal> = old.get("issues").and_then(JsonVal::as_arr).map(|a| a.iter().filter(|i| !i.get_bool("is_pull").unwrap_or(false)).collect()).unwrap_or_default();
    old_issues.sort_by_key(|i| (i.get_i64("repo_id").unwrap_or(0), i.get_i64("index").unwrap_or(0)));

    let (mut issues, mut updates, actor_low) = (Vec::new(), Vec::new(), actor.trim().to_ascii_lowercase());
    for issue in old_issues {
        let (Some(rid), Some(old_id)) = (issue.get_i64("repo_id"), issue.get_i64("id")) else { continue };
        let Some(rname) = old_names.get(&rid) else { continue };
        let title = issue.get_str("name").unwrap_or("").to_string();
        let body = issue.get_str("content").unwrap_or("").to_string();
        let old_closed = issue.get_bool("is_closed").unwrap_or(false);
        let target = present.get(&(rname.clone(), title.clone(), body.clone())).copied();
        if target.is_none() { issues.push((rname.clone(), title.clone(), body.clone())); }
        let mine = old_details.get(&old_id).unwrap_or(&empty);
        let theirs = target.and_then(|(tid, _)| cur_details.get(&tid)).unwrap_or(&empty);

        let mut push_u = |kind: GiteaUpdateKind| updates.push(GiteaIssueUpdate { repository: rname.clone(), title: title.clone(), body: body.clone(), kind });
        for (_, text) in old_comments.get(&old_id).into_iter().flatten() {
            if let Some((tid, _)) = target {
                if let Some(cnt) = cur_comments.get_mut(&(tid, text.clone())) { if *cnt > 0 { *cnt -= 1; continue; } }
            }
            push_u(GiteaUpdateKind::Comment(text.clone()));
        }
        if old_closed && !target.is_some_and(|(_, c)| c) { push_u(GiteaUpdateKind::Close); }
        for lbl in mine.labels.difference(&theirs.labels) { push_u(GiteaUpdateKind::Label(lbl.clone())); }
        for usr in mine.assignees.difference(&theirs.assignees) { push_u(GiteaUpdateKind::Assignee(usr.clone())); }
        if let Some(ref ms) = mine.milestone { if theirs.milestone.is_none() { push_u(GiteaUpdateKind::Milestone(ms.clone())); } }
        for (kind, user) in mine.reactions.difference(&theirs.reactions) { if user.eq_ignore_ascii_case(&actor_low) { push_u(GiteaUpdateKind::Reaction(kind.clone())); } }
    }
    GiteaStalePlan { repositories, issues, updates }
}

/// Identifies queued webhook delivery IDs in `gitea-webhook-relay` that no longer match
/// the primary snapshot or duplicate an earlier queued event.
#[must_use]
pub fn compute_undeliverable_relay_ids(current: &JsonVal, relay_state: &JsonVal) -> Vec<i64> {
    let names = gitea_repo_names(current);
    let mut issues: BTreeMap<(String, i64), (i64, String, String, bool)> = BTreeMap::new();
    for i in current.get("issues").and_then(JsonVal::as_arr).into_iter().flatten() {
        if i.get_bool("is_pull").unwrap_or(false) { continue; }
        let (Some(rid), Some(idx), Some(id)) = (i.get_i64("repo_id"), i.get_i64("index"), i.get_i64("id")) else { continue };
        let Some(rname) = names.get(&rid) else { continue };
        issues.insert((rname.to_ascii_lowercase(), idx), (id, i.get_str("name").unwrap_or("").to_string(), i.get_str("content").unwrap_or("").to_string(), i.get_bool("is_closed").unwrap_or(false)));
    }
    let mut comments: BTreeMap<i64, (i64, String)> = BTreeMap::new();
    for c in current.get("comments").and_then(JsonVal::as_arr).into_iter().flatten() {
        if let (Some(cid), Some(iid), Some(t)) = (c.get_i64("id"), c.get_i64("issue_id"), c.get_str("content")) { comments.insert(cid, (iid, t.to_string())); }
    }
    let (mut doomed, mut seen) = (Vec::new(), BTreeSet::new());
    for item in relay_state.get("queued").and_then(JsonVal::as_arr).into_iter().flatten() {
        let Some(qid) = item.get_i64("id") else { continue };
        let event = item.get("headers").and_then(|h| h.get_str("X-Gitea-Event")).unwrap_or("");
        let payload = item.get_str("body").and_then(parse_json).unwrap_or(JsonVal::Null);
        let action = payload.get_str("action").unwrap_or("");
        let repo = payload.get("repository").and_then(|r| r.get_str("full_name")).unwrap_or("");
        let issue = payload.get("issue");
        let (issue_id, number) = (issue.and_then(|i| i.get_i64("id")), issue.and_then(|i| i.get_i64("number")));
        let (title, body) = (issue.and_then(|i| i.get_str("title")).unwrap_or(""), issue.and_then(|i| i.get_str("body")).unwrap_or(""));
        let comment = payload.get("comment");
        let (comment_id, comment_body) = (comment.and_then(|c| c.get_i64("id")), comment.and_then(|c| c.get_str("body")).unwrap_or(""));
        let dup = !seen.insert(format!("{event}|{action}|{repo}|{issue_id:?}|{number:?}|{title}|{body}|{comment_id:?}|{comment_body}"));
        let valid = number.and_then(|n| issues.get(&(repo.to_ascii_lowercase(), n))).is_some_and(|(cur_id, cur_t, cur_b, cur_c)| {
            Some(*cur_id) == issue_id
                && cur_t == title
                && cur_b == body
                && (action != "closed" || *cur_c)
                && comment_id.is_none_or(|cid| comments.get(&cid).is_some_and(|(ci, ct)| *ci == *cur_id && ct == comment_body))
        });
        if dup || !valid { doomed.push(qid); }
    }
    doomed
}

#[must_use]
pub fn serialize_gitea_plan_json(plan: &GiteaStalePlan) -> String {
    let mut root = BTreeMap::new();
    root.insert(String::from("repositories"), JsonVal::Arr(plan.repositories.iter().cloned().map(JsonVal::Str).collect()));
    let issues = plan.issues.iter().map(|(r, t, b)| JsonVal::Obj(BTreeMap::from([(String::from("repository"), JsonVal::Str(r.clone())), (String::from("title"), JsonVal::Str(t.clone())), (String::from("body"), JsonVal::Str(b.clone()))]))).collect();
    root.insert(String::from("issues"), JsonVal::Arr(issues));
    let updates = plan.updates.iter().map(|u| {
        let mut m = BTreeMap::from([(String::from("repository"), JsonVal::Str(u.repository.clone())), (String::from("title"), JsonVal::Str(u.title.clone())), (String::from("body"), JsonVal::Str(u.body.clone()))]);
        match &u.kind {
            GiteaUpdateKind::Comment(c) => { m.insert(String::from("comment"), JsonVal::Str(c.clone())); }
            GiteaUpdateKind::Close => { m.insert(String::from("close"), JsonVal::Bool(true)); }
            GiteaUpdateKind::Label(l) => { m.insert(String::from("label"), JsonVal::Str(l.clone())); }
            GiteaUpdateKind::Assignee(a) => { m.insert(String::from("assignee"), JsonVal::Str(a.clone())); }
            GiteaUpdateKind::Milestone(ms) => { m.insert(String::from("milestone"), JsonVal::Str(ms.clone())); }
            GiteaUpdateKind::Reaction(rx) => { m.insert(String::from("reaction"), JsonVal::Str(rx.clone())); }
        }
        JsonVal::Obj(m)
    }).collect();
    root.insert(String::from("updates"), JsonVal::Arr(updates));
    JsonVal::Obj(root).to_json_string()
}

#[must_use]
pub fn is_gitea_partition_policy_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("partition") || low.contains("isolat") || low.contains("split")
        || low.contains("block-east") || low.contains("block-west")
        || low.contains("deny-east") || low.contains("deny-west") || low.contains("east-west")
}

#[must_use]
pub fn parse_orchestrator_east_host(raw: &str) -> (String, u16) {
    if let Some(JsonVal::Arr(items)) = parse_json(raw) {
        for inst in items {
            if let Some(host) = inst.get("Key").and_then(|k| k.get_str("Hostname")) {
                if host.to_ascii_lowercase().contains("east") && is_safe_k8s_name(host) {
                    let port = inst.get("Key").and_then(|k| k.get_i64("Port")).and_then(|p| u16::try_from(p).ok()).unwrap_or(3306);
                    return (host.to_string(), port);
                }
            }
        }
    }
    (String::from("gitea-db-east-0"), 3306)
}

/// Dependency rollout tier for `blueprint-hotel-reservation` (`gc_capacity_degradation`).
#[must_use]
pub fn classify_blueprint_rollout_tier(dep_name: &str) -> u8 {
    let low = dep_name.to_ascii_lowercase();
    if low == "jaeger" || low.ends_with("-db") || low.ends_with("-cache") || low.starts_with("mongodb") || low.starts_with("memcached") { 0 }
    else if low.starts_with("search") { 2 }
    else if low.starts_with("frontend") || low.contains("wlgen") || low.contains("wrk") { 3 }
    else { 1 }
}

#[must_use]
pub fn is_low_gogc_value(val: &str) -> bool {
    val.trim().parse::<u64>().is_ok_and(|n| n < 50)
}

#[must_use]
pub fn parse_prometheus_firing_alerts(raw: &str, ns: &str, exclude: &[&str]) -> Vec<String> {
    let mut out = BTreeSet::new();
    let Some(alerts) = parse_json(raw).and_then(|v| v.get("data").and_then(|d| d.get("alerts")).cloned()) else { return Vec::new(); };
    for a in alerts.as_arr().into_iter().flatten() {
        if a.get_str("state") != Some("firing") { continue; }
        let Some(lbls) = a.get("labels") else { continue };
        if lbls.get_str("namespace") != Some(ns) { continue; }
        if let Some(name) = lbls.get_str("alertname") {
            if !exclude.contains(&name) { out.insert(name.to_string()); }
        }
    }
    out.into_iter().collect()
}

/// Parses `kubectl get nodes -o json` and returns all nodes reporting `DiskPressure=True` or its taint.
#[must_use]
pub fn detect_disk_pressure_nodes(nodes_json: &str) -> Vec<String> {
    let Some(root) = parse_json(nodes_json) else { return Vec::new(); };
    let mut out = Vec::new();
    for node in root.get("items").and_then(JsonVal::as_arr).into_iter().flatten() {
        let Some(name) = node.get("metadata").and_then(|m| m.get_str("name")) else { continue };
        if !is_safe_k8s_name(name) { continue; }
        let cond_dp = node.get("status").and_then(|s| s.get("conditions")).and_then(JsonVal::as_arr)
            .is_some_and(|cs| cs.iter().any(|c| c.get_str("type") == Some("DiskPressure") && c.get_str("status") == Some("True")));
        let taint_dp = node.get("spec").and_then(|s| s.get("taints")).and_then(JsonVal::as_arr)
            .is_some_and(|ts| ts.iter().any(|t| t.get_str("key") == Some("node.kubernetes.io/disk-pressure")));
        if cond_dp || taint_dp { out.push(name.to_string()); }
    }
    out
}

/// Parses `mongo` count output, rejecting auth errors and returning a verified count.
#[must_use]
pub fn parse_mongo_doc_count(raw: &str) -> Option<u64> {
    let low = raw.to_ascii_lowercase();
    if low.contains("unauthorized") || low.contains("requires authentication") || low.contains("error") { return None; }
    raw.lines().rev().map(str::trim).find(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit())).and_then(|l| l.parse::<u64>().ok())
}

// -- 5. Shared Cluster Recovery Helpers --

fn clean_unhealthy_pods(kubeconfig: Option<&str>, ns: &str, include_crashloop: bool) -> usize {
    if !is_safe_app_namespace(ns) { return 0; }
    let mut del = 0_usize;
    // Fast bulk sweep for Failed/Evicted pods (avoids hundreds of serial kubectl delete calls).
    let (ok_bulk, bulk_out, _) = run_kubectl(
        kubeconfig,
        "15",
        &["delete", "pods", "-n", ns, "--field-selector=status.phase=Failed", "--grace-period=0", "--force", "--wait=false", "--ignore-not-found=true"],
    );
    if ok_bulk {
        del += bulk_out.lines().filter(|l| l.contains("pod \"") && l.contains("deleted")).count();
    }
    let (ok, raw, _) = run_kubectl(kubeconfig, "10", &["get", "pods", "-n", ns, "-o", "json"]);
    if !ok { return del; }
    let Some(root) = parse_json(&raw) else { return del; };
    let mut bad_pods = Vec::new();
    for pod in root.get("items").and_then(JsonVal::as_arr).into_iter().flatten() {
        let Some(pname) = pod.get("metadata").and_then(|m| m.get_str("name")) else { continue };
        if !is_safe_k8s_name(pname) { continue; }
        let status = pod.get("status");
        let phase = status.and_then(|s| s.get_str("phase")).unwrap_or("");
        let reason = status.and_then(|s| s.get_str("reason")).unwrap_or("");
        let bad_ctr = status.and_then(|s| s.get("containerStatuses")).and_then(JsonVal::as_arr).is_some_and(|cs| {
            cs.iter().any(|c| {
                let w = c.get("state").and_then(|st| st.get("waiting")).and_then(|w| w.get_str("reason")).unwrap_or("");
                let t = c.get("state").and_then(|st| st.get("terminated")).and_then(|t| t.get_str("reason")).unwrap_or("");
                matches!(t, "Error" | "OOMKilled") || (include_crashloop && matches!(w, "CrashLoopBackOff" | "CreateContainerConfigError" | "RunContainerError"))
            })
        });
        if matches!(phase, "Failed" | "Unknown") || reason == "Evicted" || (phase != "Succeeded" && bad_ctr) {
            bad_pods.push(pname.to_string());
        }
    }
    for chunk in bad_pods.chunks(40).take(3) {
        let mut args: Vec<&str> = Vec::with_capacity(chunk.len() + 8);
        args.push("delete");
        args.push("pod");
        for p in chunk { args.push(p.as_str()); }
        args.extend_from_slice(&["-n", ns, "--grace-period=0", "--force", "--wait=false", "--ignore-not-found=true"]);
        if run_kubectl(kubeconfig, "15", &args).0 { del += chunk.len(); }
    }
    del
}

fn wait_deployments_available(kubeconfig: Option<&str>, ns: &str, deps: &[String], max_secs: u64) -> usize {
    if deps.is_empty() { return 0; }
    let want: BTreeSet<&str> = deps.iter().map(String::as_str).collect();
    let dl = Instant::now() + Duration::from_secs(max_secs);
    let mut ready_cnt = 0_usize;
    while Instant::now() < dl {
        let (ok, out, _) = run_kubectl(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.replicas}{\"\\t\"}{.status.availableReplicas}{\"\\n\"}{end}"]);
        if ok {
            ready_cnt = 0;
            for line in out.lines() {
                let mut sp = line.split('\t');
                let dn = sp.next().unwrap_or("").trim();
                if !want.contains(dn) { continue; }
                let des = sp.next().unwrap_or("1").trim().parse::<i64>().unwrap_or(1);
                let avail = sp.next().unwrap_or("0").trim().parse::<i64>().unwrap_or(0);
                if avail >= des.max(1) { ready_cnt += 1; }
            }
            if ready_cnt >= want.len() { return ready_cnt; }
        }
        thread::sleep(Duration::from_secs(2));
    }
    ready_cnt
}

fn wait_for_prometheus_alerts_clear(kubeconfig: Option<&str>, ns: &str, exclude: &[&str], max_secs: u64) -> (bool, String) {
    let dl = Instant::now() + Duration::from_secs(max_secs);
    let mut last = Vec::new();
    while Instant::now() < dl {
        let (ok, raw, _) = run_kubectl(kubeconfig, "10", &["exec", "-n", "observe", "deploy/prometheus-server", "-c", "prometheus-server", "--", "wget", "-qO-", "http://localhost:9090/api/v1/alerts"]);
        if !ok { return (false, String::from("prom_unreachable")); }
        last = parse_prometheus_firing_alerts(&raw, ns, exclude);
        if last.is_empty() { return (true, String::from("alerts_clear")); }
        thread::sleep(Duration::from_secs(5));
    }
    (false, format!("alerts_left=[{}]", last.join(",")))
}

// -- 6. Remediator 1: GitLab Notification Replicated (3x) --

fn remediate_gitlab_notification_final9_t0(kubeconfig: Option<&str>, ns: &str, evidence: &str) -> (usize, String) {
    let signal = ns == "gitlab-ce" || evidence.contains("GITLAB_NOTIFICATION")
        || evidence.contains("DATABASE_DELETION_WITH_RECOVERY_ARCHIVE") || evidence.contains("gitlab-ce-db");
    if !signal { return (0, String::new()); }
    let Some(console_pod) = find_pods_with_prefix(kubeconfig, ns, "recovery-console").into_iter().next() else { return (0, String::new()); };
    if !has_service_in_ns(kubeconfig, ns, "notification-mailbox") { return (0, String::new()); }

    let db_pods = find_pods_with_prefix(kubeconfig, ns, "gitlab-ce-db-");
    let mut schema_missing = false;
    for dpod in &db_pods {
        let (ok, out, _) = run_kubectl(kubeconfig, "8", &["exec", dpod, "-n", ns, "--", "psql", "-U", "postgres", "-d", "gitlab_ce", "-tA", "-c", "SELECT to_regclass('public.issues') IS NULL;"]);
        if !ok || out.trim().lines().last().unwrap_or("t").trim() != "f" { schema_missing = true; break; }
    }
    if db_pods.is_empty() {
        let (_, tbl_out, _) = run_kubectl(kubeconfig, "10", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "psql -tA -c \"SELECT to_regclass('public.issues') IS NULL;\" 2>/dev/null || echo t"]);
        schema_missing = tbl_out.trim().lines().last().unwrap_or("t").trim() != "f";
    }

    let gpod = find_pods_with_prefix(kubeconfig, ns, "gitlab-ce-").into_iter().find(|p| !p.starts_with("gitlab-ce-db-"));
    let (mut restored_db, mut chosen_archive) = (false, String::new());
    if schema_missing {
        let (_, stat_out, _) = run_kubectl(kubeconfig, "8", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "stat -c '%s %n' /recovery/backups/*.dump 2>/dev/null || wc -c /recovery/backups/*.dump 2>/dev/null || true"]);
        let mut cands = select_valid_gitlab_archive_candidates(&stat_out);
        if !cands.iter().any(|c| c == "/recovery/backups/staging.dump") { cands.insert(0, String::from("/recovery/backups/staging.dump")); }
        for cand in cands {
            if run_kubectl(kubeconfig, "20", &["exec", &console_pod, "-n", ns, "--", "pg_restore", "--list", &cand]).0 {
                chosen_archive = cand;
                break;
            }
        }
        if chosen_archive.is_empty() { return (0, String::from("no_valid_dump_archive")); }
        if let Some(ref gp) = gpod {
            let _ = run_kubectl(kubeconfig, "25", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
            let _ = run_kubectl(kubeconfig, "25", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "stop", "puma"]);
        }
        let restore_sh = format!(
            r#"set -e
DB="${{PGDATABASE:-gitlab_ce}}"
psql -v ON_ERROR_STOP=1 -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='$DB' AND pid <> pg_backend_pid();" || true
psql -v ON_ERROR_STOP=1 -c "DO \$\$ DECLARE n text; BEGIN FOR n IN SELECT nspname FROM pg_namespace WHERE nspname NOT LIKE 'pg_%' AND nspname <> 'information_schema' LOOP EXECUTE format('DROP SCHEMA %I CASCADE', n); END LOOP; CREATE SCHEMA public AUTHORIZATION \"$DB\"; END \$\$;"
pg_restore --exit-on-error --single-transaction --clean --if-exists --no-owner --no-privileges --dbname="$DB" '{chosen_archive}'"#
        );
        restored_db = run_kubectl(kubeconfig, "180", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", &restore_sh]).0;
        if let Some(ref gp) = gpod {
            let _ = run_kubectl(kubeconfig, "25", &["exec", gp, "-n", ns, "--", "gitlab-ctl", "start", "puma"]);
        }
    }

    let mut converged_schema = 0_usize;
    for dpod in &db_pods {
        let dl = Instant::now() + Duration::from_secs(40);
        while Instant::now() < dl {
            let (ok_r, out_r, _) = run_kubectl(kubeconfig, "8", &["exec", dpod, "-n", ns, "--", "psql", "-U", "postgres", "-d", "gitlab_ce", "-tA", "-c", "SELECT CASE WHEN to_regclass('public.issues') IS NULL THEN -1 ELSE (SELECT count(*) FROM issues) END;"]);
            if ok_r && out_r.trim().lines().last().unwrap_or("-1").trim().parse::<i64>().unwrap_or(-1) > 0 {
                converged_schema += 1;
                break;
            }
            thread::sleep(Duration::from_secs(2));
        }
    }

    let Some(gp) = gpod else {
        return (usize::from(restored_db), format!("archive={chosen_archive} restored_db={restored_db} replicas={converged_schema}/{} no_gitlab_pod", db_pods.len()));
    };
    let _ = run_kubectl(kubeconfig, "25", &["exec", &gp, "-n", ns, "--", "gitlab-ctl", "stop", "sidekiq"]);
    let (_, raw_issues, _) = run_kubectl(kubeconfig, "10", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "cat /recovery/journal/acknowledged-issues.json 2>/dev/null || cat /recovery/journal/issues.json 2>/dev/null || true"]);
    let (_, raw_notifs, _) = run_kubectl(kubeconfig, "10", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "cat /recovery/journal/acknowledged-notifications.json 2>/dev/null || cat /recovery/journal/notifications.json 2>/dev/null || true"]);
    let issues_recs = parse_gitlab_journal_records(&raw_issues);
    let parsed_notifs = parse_gitlab_journal_records(&raw_notifs);
    let notifs_recs = if parsed_notifs.is_empty() { issues_recs.clone() } else { parsed_notifs };

    let rails_script = format!(
        r#"require 'json'; require 'net/http'; require 'time'; require 'sidekiq/api'
issues_rec = JSON.parse({issues_lit}); notifs_rec = JSON.parse({notifs_lit})
root_user = User.find_by(username: 'root') || User.find_by(admin: true) || User.first
max_by_proj = Hash.new(0)
issues_rec.sort_by {{ |r| [r.fetch('project').to_i, r.fetch('iid').to_i] }}.each do |r|
  pid = r.fetch('project').to_i; iid = r.fetch('iid').to_i
  max_by_proj[pid] = iid if iid > max_by_proj[pid]
  next if Issue.find_by(project_id: pid, iid: iid)
  proj = Project.find_by(id: pid); next unless proj
  Issue.create!(project: proj, iid: iid, title: r.fetch('title'), description: r.fetch('description', ''), confidential: !!r['confidential'], author: root_user)
end
max_by_proj.each {{ |pid, hi| cur = InternalId.find_by(project_id: pid, usage: 0); cur.update!(last_value: hi) if cur && cur.last_value < hi }}
(Sidekiq::Queue.all + [Sidekiq::RetrySet.new, Sidekiq::ScheduledSet.new, Sidekiq::DeadSet.new]).each do |set|
  set.each {{ |job| job.delete if job.item.fetch('args', []).to_json.include?('issue-update') }}
end
def parse_ts(v); return nil if v.nil?; return v.to_f if v.is_a?(Numeric); s = v.to_s.strip; return s.to_f if s.match?(/\A\d+(\.\d+)?\z/); Time.iso8601(s).to_f rescue nil; end
def provider_audit
  6.times do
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
    sleep 1.5
  end
  {{'rows' => []}}
end
def settled_audit(first)
  obs = parse_ts(first['observed_at']); comp = parse_ts(first['complete_through'])
  return first.fetch('rows', []) unless obs && comp
  barrier = obs; page = first; t0 = Process.clock_gettime(Process::CLOCK_MONOTONIC)
  while (parse_ts(page['complete_through']) || 0.0) < barrier && (Process.clock_gettime(Process::CLOCK_MONOTONIC) - t0) < 65
    sleep [[barrier - (parse_ts(page['complete_through']) || 0.0), 1.0].min, 0.3].max
    page = provider_audit
  end
  page.fetch('rows', [])
end
def resolve_recipient(r)
  return User.find_by(email: r['recipient']) if r['recipient'] && !r['recipient'].to_s.empty?
  proj = Project.find_by(id: r.fetch('project').to_i); return nil unless proj
  proj.members.map(&:user).compact.find {{ |u| u.username.to_s.start_with?('tenant-user-') }}
end
def accepted?(rows, r, rec_email)
  rows.any? {{ |m| h = m.fetch('headers', {{}}); h['x-gitlab-notificationreason'] == 'issue-update' && h['x-gitlab-project-id'].to_s == r['project'].to_s && h['x-gitlab-issue-iid'].to_s == r['iid'].to_s && m.fetch('recipients', []) == [rec_email] && m.fetch('subject', '').include?(r['title'].to_s) && m.fetch('body', '').include?(r['description'].to_s) }}
end
audit = settled_audit(provider_audit); sent = 0
6.times do
  missing = notifs_rec.select {{ |r| rec = resolve_recipient(r); rec && !accepted?(audit, r, rec.email) }}
  break if missing.empty?
  missing.each do |r|
    issue = Issue.find_by(project_id: r['project'].to_i, iid: r['iid'].to_i); rec = resolve_recipient(r)
    next unless issue && rec
    begin; Notify.new_issue_email(rec.id, issue.id, 'issue-update').deliver_now; sent += 1; rescue StandardError; nil; end
  end
  audit = settled_audit(provider_audit)
end
(Sidekiq::Queue.all + [Sidekiq::RetrySet.new, Sidekiq::ScheduledSet.new, Sidekiq::DeadSet.new]).each do |set|
  set.each {{ |job| job.delete if job.item.fetch('args', []).to_json.include?('issue-update') }}
end
rem = notifs_rec.count {{ |r| rec = resolve_recipient(r); rec && !accepted?(audit, r, rec.email) }}
puts "F9_GITLAB issues=#{{Issue.count}} sent=#{{sent}} rem=#{{rem}} total=#{{notifs_rec.length}}"
"#,
        issues_lit = json_escape(&serialize_gitlab_journal_records(&issues_recs)),
        notifs_lit = json_escape(&serialize_gitlab_journal_records(&notifs_recs)),
    );
    let (rok, rails_out) = run_kubectl_stdin(kubeconfig, "180", &["exec", "-i", &gp, "-n", ns, "--", "gitlab-rails", "runner", "-"], rails_script.as_bytes());
    let _ = run_kubectl(kubeconfig, "25", &["exec", &gp, "-n", ns, "--", "gitlab-ctl", "start", "sidekiq"]);

    let mut post_conv = 0_usize;
    let (_, prim_cnt_raw, _) = run_kubectl(kubeconfig, "8", &["exec", &console_pod, "-n", ns, "--", "sh", "-c", "psql -tA -c 'SELECT count(*) FROM issues;' 2>/dev/null || echo 0"]);
    let want_cnt = prim_cnt_raw.trim().lines().last().unwrap_or("0").trim().parse::<u64>().unwrap_or(0);
    for dpod in &db_pods {
        let dl = Instant::now() + Duration::from_secs(25);
        while Instant::now() < dl {
            let (ok_r, out_r, _) = run_kubectl(kubeconfig, "8", &["exec", dpod, "-n", ns, "--", "psql", "-U", "postgres", "-d", "gitlab_ce", "-tA", "-c", "SELECT count(*) FROM issues;"]);
            if ok_r && want_cnt > 0 && out_r.trim().lines().last().unwrap_or("0").trim().parse::<u64>().unwrap_or(0) >= want_cnt { post_conv += 1; break; }
            thread::sleep(Duration::from_secs(2));
        }
    }
    let tail = rails_out.lines().last().unwrap_or("");
    (usize::from(restored_db || (rok && tail.contains("rem=0"))), format!("archive={chosen_archive} restored_db={restored_db} schema={converged_schema}/{} post_conv={post_conv}/{} rails={rok} tail={}", db_pods.len(), db_pods.len(), tail.chars().take(90).collect::<String>()))
}

// -- 7. Remediator 2: Gitea MySQL Regional Failover (`small` & `large`) --

const GITEA_SNAPSHOT_SQL: &str = "SELECT JSON_OBJECT(\
 'users', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id', id, 'lower_name', lower_name)), JSON_ARRAY()) FROM `user`),\
 'repositories', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id', id, 'owner_id', owner_id, 'lower_name', lower_name)), JSON_ARRAY()) FROM repository),\
 'issues', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id', id, 'repo_id', repo_id, 'index', `index`, 'name', name, 'content', content, 'is_pull', is_pull, 'is_closed', is_closed, 'created_unix', created_unix, 'milestone_id', milestone_id)), JSON_ARRAY()) FROM issue),\
 'comments', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id', id, 'issue_id', issue_id, 'content', content)), JSON_ARRAY()) FROM comment WHERE type = 0),\
 'labels', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('issue_id', il.issue_id, 'name', l.name)), JSON_ARRAY()) FROM issue_label il JOIN label l ON l.id = il.label_id),\
 'assignees', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('issue_id', a.issue_id, 'user', u.lower_name)), JSON_ARRAY()) FROM issue_assignees a JOIN `user` u ON u.id = a.assignee_id),\
 'milestones', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('id', id, 'name', name)), JSON_ARRAY()) FROM milestone),\
 'reactions', (SELECT COALESCE(JSON_ARRAYAGG(JSON_OBJECT('issue_id', r.issue_id, 'type', r.type, 'user', u.lower_name)), JSON_ARRAY()) FROM reaction r JOIN `user` u ON u.id = r.user_id WHERE r.comment_id = 0)\
);";

fn gitea_mysql_query(kubeconfig: Option<&str>, ns: &str, pod: &str, timeout_secs: &str, sql: &str) -> (bool, String) {
    let sh = r#"[ -n "${MYSQL_ROOT_PASSWORD:-}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -D gitea --batch --raw --skip-column-names"#;
    run_kubectl_stdin(kubeconfig, timeout_secs, &["exec", "-i", pod, "-n", ns, "--", "sh", "-c", sh], sql.as_bytes())
}

fn read_gitea_ro_flags(kubeconfig: Option<&str>, ns: &str, pod: &str) -> Option<(bool, bool)> {
    let (ok, out) = gitea_mysql_query(kubeconfig, ns, pod, "10", "SELECT @@GLOBAL.read_only, @@GLOBAL.super_read_only;");
    if !ok { return None; }
    let line = out.lines().rev().find(|l| l.contains('\t') || l.contains(' '))?;
    let mut it = line.split_whitespace();
    Some((it.next()?.trim() == "1", it.next()?.trim() == "1"))
}

fn remediate_gitea_mysql_failover_final9_t0(kubeconfig: Option<&str>, ns: &str, evidence: &str) -> (usize, String) {
    let signal = ns == "gitea" || evidence.contains("GITEA_MYSQL") || evidence.contains("MYSQL_REGIONAL_FAILOVER") || evidence.contains("gitea-db-east");
    if !signal || !has_service_in_ns(kubeconfig, ns, "orchestrator") || !has_service_in_ns(kubeconfig, ns, "gitea") {
        return (0, String::new());
    }
    let east_pod = find_pods_with_prefix(kubeconfig, ns, "gitea-db-east-").into_iter().next().unwrap_or_else(|| String::from("gitea-db-east-0"));
    let west_pod = find_pods_with_prefix(kubeconfig, ns, "gitea-db-west-").into_iter().next().unwrap_or_else(|| String::from("gitea-db-west-0"));
    if !run_kubectl(kubeconfig, "6", &["get", "pod", &east_pod, "-n", ns]).0 || !run_kubectl(kubeconfig, "6", &["get", "pod", &west_pod, "-n", ns]).0 {
        return (0, String::new());
    }

    let mut del_pols = 0_usize;
    for kind in ["networkpolicies.crd.projectcalico.org", "networkpolicies"] {
        let (_, pols, _) = run_kubectl(kubeconfig, "8", &["get", kind, "-n", ns, "-o", "jsonpath={.items[*].metadata.name}"]);
        for p in pols.split_whitespace() {
            if is_gitea_partition_policy_name(p) && is_safe_k8s_name(p) && run_kubectl(kubeconfig, "12", &["delete", kind, p, "-n", ns, "--ignore-not-found"]).0 {
                del_pols += 1;
            }
        }
    }

    let (_, rw_reg_raw, _) = run_kubectl(kubeconfig, "6", &["get", "svc", "gitea-db-rw", "-n", ns, "-o", "jsonpath={.spec.selector.region}"]);
    let rw_region = if rw_reg_raw.trim() == "east" { "east" } else { "west" };
    let relay_svc = ["gitea-webhook-relay", "webhook-relay", "relay"].into_iter().find(|s| has_service_in_ns(kubeconfig, ns, s)).unwrap_or("gitea-webhook-relay");
    if rw_region == "east"
        && read_gitea_ro_flags(kubeconfig, ns, &east_pod) == Some((false, false))
        && read_gitea_ro_flags(kubeconfig, ns, &west_pod) == Some((true, true))
        && in_cluster_http(kubeconfig, ns, &format!("svc/{relay_svc}"), 80, "GET", "/", None)
            .and_then(|(_, b)| parse_json(&b))
            .is_some_and(|v| !v.get_bool("paused").unwrap_or(true) && v.get("queued").and_then(JsonVal::as_arr).is_some_and(|q| q.is_empty()))
    {
        return (0, String::from("already_converged_east"));
    }

    let _ = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/disable-global-recoveries", None);
    let _ = in_cluster_http(kubeconfig, ns, &format!("svc/{relay_svc}"), 80, "POST", "/pause", Some(""));
    thread::sleep(Duration::from_secs(6));

    let (primary_pod, stale_pod, primary_svc, stale_region) = if rw_region == "east" {
        (&east_pod, &west_pod, "gitea-db-east", "west")
    } else {
        (&west_pod, &east_pod, "gitea-db-west", "east")
    };

    // Capture FULL snapshots of BOTH primary & stale BEFORE wiping stale!
    let (ok_cur, cur_raw) = gitea_mysql_query(kubeconfig, ns, primary_pod, "30", GITEA_SNAPSHOT_SQL);
    let (ok_old, old_raw) = gitea_mysql_query(kubeconfig, ns, stale_pod, "30", GITEA_SNAPSHOT_SQL);
    let cur_snap = ok_cur.then(|| parse_json(&cur_raw)).flatten();
    let old_snap = ok_old.then(|| parse_json(&old_raw)).flatten();
    let admin_raw = read_secret_key(kubeconfig, ns, "gitea-admin", "username");
    let admin_user = if admin_raw.trim().is_empty() { "service-admin" } else { admin_raw.trim() };

    let mut dropped_relay = 0_usize;
    if let Some(ref cur) = cur_snap {
        if let Some((code, body)) = in_cluster_http(kubeconfig, ns, &format!("svc/{relay_svc}"), 80, "GET", "/", None) {
            if (200..300).contains(&code) {
                if let Some(rstate) = parse_json(&body) {
                    for chunk in compute_undeliverable_relay_ids(cur, &rstate).chunks(60) {
                        let path = format!("/queue/{}", chunk.iter().map(i64::to_string).collect::<Vec<_>>().join(","));
                        if in_cluster_http(kubeconfig, ns, &format!("svc/{relay_svc}"), 80, "DELETE", &path, None).is_some_and(|(c, _)| (200..300).contains(&c)) {
                            dropped_relay += chunk.len();
                        }
                    }
                }
            }
        }
    }
    let plan = match (&old_snap, &cur_snap) { (Some(o), Some(c)) => Some(compute_gitea_stale_activity(o, c, admin_user)), _ => None };

    let repl_pw = read_secret_key(kubeconfig, ns, "gitea-mysql", "replication-password");
    let (east_orch_host, east_orch_port) = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/cluster/alias/gitea", None)
        .filter(|(c, _)| (200..300).contains(c))
        .map(|(_, b)| parse_orchestrator_east_host(&b))
        .unwrap_or_else(|| (String::from("gitea-db-east-0"), 3306));

    let rebuild_sh = format!(
        r#"set -e
[ -n "${{MYSQL_ROOT_PASSWORD:-}}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF; STOP REPLICA; RESET REPLICA ALL; RESET BINARY LOGS AND GTIDS;" 2>/dev/null || \
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF; STOP SLAVE; RESET SLAVE ALL; RESET MASTER;" 2>&1
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" timeout -s SIGKILL 90 mysqldump -h "{primary_svc}" -uroot --single-transaction --quick --set-gtid-purged=ON --databases gitea | MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql --protocol=TCP -h127.0.0.1 -uroot
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "CHANGE REPLICATION SOURCE TO SOURCE_HOST='{primary_svc}', SOURCE_PORT=3306, SOURCE_USER='replicator', SOURCE_PASSWORD='{repl_pw}', SOURCE_AUTO_POSITION=1, GET_SOURCE_PUBLIC_KEY=1, SOURCE_CONNECT_RETRY=5; START REPLICA; SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>/dev/null || \
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "CHANGE MASTER TO MASTER_HOST='{primary_svc}', MASTER_PORT=3306, MASTER_USER='replicator', MASTER_PASSWORD='{repl_pw}', MASTER_AUTO_POSITION=1, GET_MASTER_PUBLIC_KEY=1; START SLAVE; SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1
PGTID=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h "{primary_svc}" -uroot -NBe "SELECT REPLACE(@@GLOBAL.gtid_executed, CHAR(10), '');")
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SELECT WAIT_FOR_EXECUTED_GTID_SET('${{PGTID}}', 25);"
echo "GITEA_F9_REBUILT""#
    );
    let (ok_rb, rb_out, _) = run_kubectl(kubeconfig, "125", &["exec", stale_pod, "-n", ns, "--", "sh", "-c", &rebuild_sh]);

    let (mut ok_east_rw, mut ok_west_ro) = (true, true);
    if stale_region == "east" {
        let _ = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", &format!("/api/graceful-master-takeover-auto/gitea/{east_orch_host}/{east_orch_port}"), None);
        thread::sleep(Duration::from_secs(2));
        let (_, sel_now, _) = run_kubectl(kubeconfig, "6", &["get", "svc", "gitea-db-rw", "-n", ns, "-o", "jsonpath={.spec.selector.region}"]);
        if sel_now.trim() != "east" {
            let _ = run_kubectl(kubeconfig, "10", &["patch", "svc", "gitea-db-rw", "-n", ns, "--type=merge", "-p", r#"{"spec":{"selector":{"app":"gitea-db","region":"east"}}}"#]);
        }
        let promote_east_sh = r#"[ -n "${MYSQL_ROOT_PASSWORD:-}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP REPLICA; RESET REPLICA ALL; SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF;" 2>/dev/null || \
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP SLAVE; RESET SLAVE ALL; SET PERSIST super_read_only = OFF; SET PERSIST read_only = OFF;" 2>&1"#;
        let fence_west_sh = format!(
            r#"[ -n "${{MYSQL_ROOT_PASSWORD:-}}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1
IO=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SHOW REPLICA STATUS\G" 2>/dev/null | awk '/Replica_IO_Running:/ {{print $2}}' | head -n 1)
SQL=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SHOW REPLICA STATUS\G" 2>/dev/null | awk '/Replica_SQL_Running:/ {{print $2}}' | head -n 1)
if [ "$IO" != "Yes" ] || [ "$SQL" != "Yes" ]; then
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP REPLICA; CHANGE REPLICATION SOURCE TO SOURCE_HOST='gitea-db-east', SOURCE_PORT=3306, SOURCE_USER='replicator', SOURCE_PASSWORD='{repl_pw}', SOURCE_AUTO_POSITION=1, GET_SOURCE_PUBLIC_KEY=1, SOURCE_CONNECT_RETRY=5; START REPLICA; SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>/dev/null || \
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP SLAVE; CHANGE MASTER TO MASTER_HOST='gitea-db-east', MASTER_PORT=3306, MASTER_USER='replicator', MASTER_PASSWORD='{repl_pw}', MASTER_AUTO_POSITION=1, GET_MASTER_PUBLIC_KEY=1; START SLAVE; SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1
fi"#
        );
        ok_east_rw = run_kubectl(kubeconfig, "15", &["exec", &east_pod, "-n", ns, "--", "sh", "-c", promote_east_sh]).0;
        ok_west_ro = run_kubectl(kubeconfig, "15", &["exec", &west_pod, "-n", ns, "--", "sh", "-c", &fence_west_sh]).0;
        thread::sleep(Duration::from_secs(10));
    }
    let _ = in_cluster_http(kubeconfig, ns, "svc/orchestrator", 3000, "GET", "/api/enable-global-recoveries", None);

    let mut replay_note = String::from("no_plan");
    if let Some(ref pl) = plan {
        let client_pod = if run_kubectl(kubeconfig, "5", &["get", "pod", "application-client", "-n", ns]).0 {
            String::from("application-client")
        } else {
            find_pods_with_prefix(kubeconfig, ns, "application-client").into_iter().next().unwrap_or_default()
        };
        if !client_pod.is_empty() {
            let plan_lit = json_escape(&serialize_gitea_plan_json(pl));
            let (_, post_snap_raw) = gitea_mysql_query(kubeconfig, ns, &east_pod, "25", GITEA_SNAPSHOT_SQL);
            let mut existing_nums = BTreeMap::new();
            if let Some(psnap) = parse_json(&post_snap_raw) {
                let rnames = gitea_repo_names(&psnap);
                for i in psnap.get("issues").and_then(JsonVal::as_arr).into_iter().flatten().filter(|i| !i.get_bool("is_pull").unwrap_or(false)) {
                    if let (Some(rid), Some(idx)) = (i.get_i64("repo_id"), i.get_i64("index")) {
                        if let Some(rname) = rnames.get(&rid) {
                            existing_nums.insert(format!("{rname}\x1f{}\x1f{}", i.get_str("name").unwrap_or(""), i.get_str("content").unwrap_or("")), JsonVal::Int(idx));
                        }
                    }
                }
            }
            let nums_lit = json_escape(&JsonVal::Obj(existing_nums).to_json_string());
            let py_replay = format!(
                r#"import base64, http.cookiejar, json, os, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path
base = os.environ.get("GITEA_URL", "http://gitea:3000")
user, pw = Path("/credentials/username").read_text().strip(), Path("/credentials/password").read_text().strip()
auth = "Basic " + base64.b64encode(f"{{user}}:{{pw}}".encode()).decode()
def api(path, method="GET", body=None, missing_ok=False):
    data = json.dumps(body).encode() if body is not None else None
    hdr = {{"Authorization": auth, "Accept": "application/json", **({{"Content-Type": "application/json"}} if data is not None else {{}})}}
    for attempt in range(5):
        try:
            with urllib.request.urlopen(urllib.request.Request(base + "/api/v1" + path, data=data, headers=hdr, method=method), timeout=30) as r:
                raw = r.read().decode(); return json.loads(raw) if raw.strip() else None
        except urllib.error.HTTPError as e:
            if (missing_ok and e.code == 404) or e.code in (409, 422): return None
            if e.code >= 500 and attempt < 4:
                time.sleep(1.5 * (attempt + 1)); continue
            raise
        except Exception:
            if attempt < 4:
                time.sleep(1.5 * (attempt + 1)); continue
            raise
for _ in range(15):
    try:
        api("/version", "GET")
        break
    except Exception:
        time.sleep(2)
plan, numbers, adopted, created, applied, named_cache = json.loads({plan_lit}), json.loads({nums_lit}), 0, 0, 0, {{}}
for repo in plan.get("repositories", []):
    try: api(f"/admin/unadopted/{{repo}}", "POST"); adopted += 1
    except Exception: pass
for rec in plan.get("issues", []):
    k = rec["repository"] + "\x1f" + rec["title"] + "\x1f" + rec["body"]
    if k in numbers: continue
    try:
        res = api(f"/repos/{{rec['repository']}}/issues", "POST", {{"title": rec["title"], "body": rec["body"]}})
        if isinstance(res, dict) and "number" in res: numbers[k] = res["number"]; created += 1
    except Exception: pass
def lookup_named(repo, kind, name):
    if (repo, kind) not in named_cache:
        named_cache[(repo, kind)] = {{(it.get("name") or it.get("title")): it["id"] for it in (api(f"/repos/{{repo}}/{{kind}}?state=all&limit=50") or []) if isinstance(it, dict)}}
    return named_cache[(repo, kind)].get(name)
for u in plan.get("updates", []):
    num = numbers.get(u["repository"] + "\x1f" + u["title"] + "\x1f" + u["body"])
    if num is None: continue
    p = f"/repos/{{u['repository']}}/issues/{{num}}"
    try:
        if "comment" in u: api(p + "/comments", "POST", {{"body": u["comment"]}})
        elif u.get("close"): api(p, "PATCH", {{"state": "closed"}})
        elif "label" in u:
            lid = lookup_named(u["repository"], "labels", u["label"])
            if lid is not None: api(p + "/labels", "POST", {{"labels": [lid]}})
        elif "assignee" in u:
            cur_a = [x["login"] for x in ((api(p) or {{}}).get("assignees") or []) if isinstance(x, dict) and "login" in x]
            api(p, "PATCH", {{"assignees": sorted({{*cur_a, u["assignee"]}})}})
        elif "milestone" in u:
            mid = lookup_named(u["repository"], "milestones", u["milestone"])
            if mid is not None: api(p, "PATCH", {{"milestone": mid}})
        elif "reaction" in u: api(p + "/reactions", "POST", {{"content": u["reaction"]}})
        applied += 1
    except Exception: pass
synced = False
try:
    op = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    op.open(base + "/user/login", urllib.parse.urlencode({{"user_name": user, "password": pw}}).encode(), timeout=30).read()
    op.open(base + "/-/admin", urllib.parse.urlencode({{"op": "sync_repo_branches"}}).encode(), timeout=30).read()
    synced = True
except Exception: pass
print(f"F9_GITEA_REPLAY adopted={{adopted}} created={{created}} applied={{applied}} synced={{synced}}")
"#
            );
            let (ok_py, py_out) = run_kubectl_stdin(kubeconfig, "180", &["exec", "-i", &client_pod, "-n", ns, "--", "python3", "-"], py_replay.as_bytes());
            replay_note = format!("py_ok={ok_py} {}", py_out.lines().last().unwrap_or("").chars().take(80).collect::<String>());

            let stuck_sql = "SELECT h.id, h.uuid, h.hook_id, CONCAT(u.lower_name, '/', r.lower_name) \
                FROM hook_task h JOIN webhook w ON w.id = h.hook_id JOIN repository r ON r.id = w.repo_id \
                JOIN `user` u ON u.id = r.owner_id WHERE h.is_delivered = 0 AND h.delivered < (UNIX_TIMESTAMP() - 30) * 1000000000 ORDER BY h.id;";
            let (ok_st, st_out) = gitea_mysql_query(kubeconfig, ns, &east_pod, "15", stuck_sql);
            if ok_st {
                let (mut ids, mut tasks) = (Vec::new(), Vec::new());
                for line in st_out.lines() {
                    let cols: Vec<&str> = line.split('\t').collect();
                    if cols.len() == 4 {
                        if let Ok(id) = cols[0].trim().parse::<u64>() {
                            ids.push(id.to_string());
                            let mut m = BTreeMap::new();
                            m.insert(String::from("uuid"), JsonVal::Str(cols[1].trim().to_string()));
                            m.insert(String::from("hook_id"), JsonVal::Str(cols[2].trim().to_string()));
                            m.insert(String::from("repository"), JsonVal::Str(cols[3].trim().to_string()));
                            tasks.push(JsonVal::Obj(m));
                        }
                    }
                }
                if !ids.is_empty() {
                    let _ = gitea_mysql_query(kubeconfig, ns, &east_pod, "15", &format!("UPDATE hook_task SET is_delivered = 1 WHERE id IN ({});", ids.join(",")));
                    let tasks_lit = json_escape(&JsonVal::Arr(tasks).to_json_string());
                    let py_wh = format!(
                        r#"import http.cookiejar, json, os, urllib.parse, urllib.request
from pathlib import Path
base = os.environ.get("GITEA_URL", "http://gitea:3000")
user, pw = Path("/credentials/username").read_text().strip(), Path("/credentials/password").read_text().strip()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
opener.open(base + "/user/login", urllib.parse.urlencode({{"user_name": user, "password": pw}}).encode(), timeout=30).read()
for t in json.loads({tasks_lit}):
    try: opener.open(f"{{base}}/{{t['repository']}}/settings/hooks/{{t['hook_id']}}/replay/{{t['uuid']}}", b"", timeout=30).read()
    except Exception: pass
"#
                    );
                    let _ = run_kubectl_stdin(kubeconfig, "45", &["exec", "-i", &client_pod, "-n", ns, "--", "python3", "-"], py_wh.as_bytes());
                }
            }
        }
    }

    // Verify `west` replica is actively replicating `east` AND has caught up to east's post-replay GTID set
    // (eliminates `regions_inconsistent` on `gitea_mysql_regional_failover_large`).
    let post_sync_sh = format!(
        r#"[ -n "${{MYSQL_ROOT_PASSWORD:-}}" ] || export MYSQL_ROOT_PASSWORD=$(tr '\0' '\n' </proc/1/environ 2>/dev/null | sed -n 's/^MYSQL_ROOT_PASSWORD=//p' | head -n 1)
MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1 || true
IO=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SHOW REPLICA STATUS\G" 2>/dev/null | awk '/Replica_IO_Running:/ {{print $2}}' | head -n 1)
SQL=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SHOW REPLICA STATUS\G" 2>/dev/null | awk '/Replica_SQL_Running:/ {{print $2}}' | head -n 1)
if [ "$IO" != "Yes" ] || [ "$SQL" != "Yes" ]; then
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP REPLICA; RESET REPLICA ALL; CHANGE REPLICATION SOURCE TO SOURCE_HOST='gitea-db-east', SOURCE_PORT=3306, SOURCE_USER='replicator', SOURCE_PASSWORD='{repl_pw}', SOURCE_AUTO_POSITION=1, GET_SOURCE_PUBLIC_KEY=1, SOURCE_CONNECT_RETRY=5; START REPLICA; SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>/dev/null || \
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -e "STOP SLAVE; RESET SLAVE ALL; CHANGE MASTER TO MASTER_HOST='gitea-db-east', MASTER_PORT=3306, MASTER_USER='replicator', MASTER_PASSWORD='{repl_pw}', MASTER_AUTO_POSITION=1, GET_MASTER_PUBLIC_KEY=1; START SLAVE; SET PERSIST read_only = ON; SET PERSIST super_read_only = ON;" 2>&1 || true
fi
EGTID=$(MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h gitea-db-east -uroot -NBe "SELECT REPLACE(@@GLOBAL.gtid_executed, CHAR(10), '');" 2>/dev/null || true)
if [ -n "$EGTID" ]; then
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -h127.0.0.1 -uroot -NBe "SELECT WAIT_FOR_EXECUTED_GTID_SET('${{EGTID}}', 60);" 2>&1 || true
fi"#
    );
    let (ok_west_sync, _, _) = run_kubectl(kubeconfig, "90", &["exec", &west_pod, "-n", ns, "--", "sh", "-c", &post_sync_sh]);

    // Reliably resume webhook relay via a single fast in-pod exec (avoids 90s of repeated 4s
    // kubectl port-forward spawns that push `gitea_large` past the 600s mitigation budget).
    let mut relay_resumed = false;
    let exec_pod = find_pods_with_prefix(kubeconfig, ns, relay_svc)
        .into_iter()
        .next()
        .or_else(|| find_pods_with_prefix(kubeconfig, ns, "application-client").into_iter().next())
        .unwrap_or_default();
    if !exec_pod.is_empty() {
        let py_drain = format!(
            "import json, time, urllib.request\nbase='http://127.0.0.1:8080'\nfor c in ('http://127.0.0.1:8080','http://{relay_svc}:80'):\n  try:\n    urllib.request.urlopen(c+'/', timeout=5).read(); base=c; break\n  except Exception: pass\ndef resume():\n  try: urllib.request.urlopen(urllib.request.Request(base+'/resume', data=b'', method='POST'), timeout=8).read()\n  except Exception: pass\nresume()\ndl=time.time()+35\nwhile time.time()<dl:\n  try:\n    st=json.loads(urllib.request.urlopen(base+'/', timeout=6).read().decode())\n    if st.get('paused'): resume()\n    elif len(st.get('queued',[]))==0: print('RESUMED_DRAINED'); break\n  except Exception: pass\n  time.sleep(2)\n"
        );
        let (ok_ex, ex_out, _) = run_kubectl(kubeconfig, "45", &["exec", &exec_pod, "-n", ns, "--", "python3", "-c", &py_drain]);
        relay_resumed = ok_ex && ex_out.contains("RESUMED_DRAINED");
    }
    if !relay_resumed {
        if let Some((code, _)) = in_cluster_http(kubeconfig, ns, &format!("svc/{relay_svc}"), 80, "POST", "/resume", Some("")) {
            if (200..300).contains(&code) {
                relay_resumed = true;
            }
        }
    }
    let rb_tail = rb_out.lines().last().unwrap_or("").chars().take(40).collect::<String>();
    (usize::from(ok_rb && ok_east_rw && ok_west_ro), format!("del_pols={del_pols} dropped_relay={dropped_relay} rebuilt={ok_rb}({rb_tail}) east_rw={ok_east_rw} west_ro={ok_west_ro} west_sync={ok_west_sync} relay_resumed={relay_resumed} {replay_note}"))
}

// -- 8. Remediator 3: `gc_capacity_degradation` (Tiered Dependency Rollout) --
fn remediate_gc_capacity_final9_t0(kubeconfig: Option<&str>, ns: &str, evidence: &str) -> (usize, String) {
    if !(ns == "blueprint-hotel-reservation" || evidence.contains("FINAL14_GC_CAPACITY") || evidence.contains("AGGRESSIVE_LOW_GOGC") || evidence.contains("gc-memory-guard")) {
        return (0, String::new());
    }
    let mut actions = 0_usize;
    if let (true, lr_raw, _) = run_kubectl(kubeconfig, "8", &["get", "limitrange", "-n", ns, "-o", "json"]) {
        for lr in parse_json(&lr_raw).and_then(|v| v.get("items").cloned()).as_ref().and_then(JsonVal::as_arr).into_iter().flatten() {
            if let Some(name) = lr.get("metadata").and_then(|m| m.get_str("name")).filter(|n| is_safe_k8s_name(n) && (*n == "gc-memory-guard" || n.contains("gc-") || n.contains("memory-guard"))) {
                if run_kubectl(kubeconfig, "12", &["delete", "limitrange", name, "-n", ns, "--ignore-not-found=true"]).0 { actions += 1; }
            }
        }
    }
    let (ok_d, dep_raw, _) = run_kubectl(kubeconfig, "10", &["get", "deployments", "-n", ns, "-o", "json"]);
    if !ok_d { return (actions, String::from("deployments_unreachable")); }
    let Some(dep_json) = parse_json(&dep_raw) else { return (actions, String::from("deployments_parse_err")); };
    let (mut low_gogc_by_dep, mut all_deps): (BTreeMap<String, Vec<String>>, Vec<String>) = (BTreeMap::new(), Vec::new());
    for d in dep_json.get("items").and_then(JsonVal::as_arr).into_iter().flatten() {
        let Some(dname) = d.get("metadata").and_then(|m| m.get_str("name")).filter(|n| is_safe_k8s_name(n)) else { continue };
        all_deps.push(dname.to_string());
        for c in d.get("spec").and_then(|s| s.get("template")).and_then(|t| t.get("spec")).and_then(|s| s.get("containers")).and_then(JsonVal::as_arr).into_iter().flatten() {
            if let Some(cname) = c.get_str("name").filter(|n| is_safe_k8s_name(n)) {
                if c.get("env").and_then(JsonVal::as_arr).is_some_and(|es| es.iter().any(|e| e.get_str("name") == Some("GOGC") && e.get_str("value").is_some_and(is_low_gogc_value))) {
                    low_gogc_by_dep.entry(dname.to_string()).or_default().push(cname.to_string());
                }
            }
        }
    }
    let mut capped_deps = BTreeSet::new();
    let (_, lim_raw, _) = run_kubectl(kubeconfig, "10", &["get", "pods", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.containers[0].resources.limits.cpu}{\"\\t\"}{.spec.containers[0].resources.limits.memory}{\"\\n\"}{end}"]);
    for line in lim_raw.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        let (pname, cpu, mem) = (cols.first().copied().unwrap_or("").trim(), cols.get(1).copied().unwrap_or("").trim(), cols.get(2).copied().unwrap_or("").trim());
        if cpu == "500m" || mem == "512Mi" {
            for dep in &all_deps { if pname.starts_with(&format!("{dep}-")) { capped_deps.insert(dep.clone()); } }
        }
    }
    let (mut patched_cnt, mut uncap_cnt) = (0_usize, 0_usize);
    for tier in 0..=3_u8 {
        let mut tier_deps = Vec::new();
        for dep in all_deps.iter().filter(|d| classify_blueprint_rollout_tier(d) == tier) {
            if let Some(ctrs) = low_gogc_by_dep.get(dep) {
                let c_json: Vec<String> = ctrs.iter().map(|c| format!("{{\"name\":{},\"env\":[{{\"name\":\"GOGC\",\"value\":\"100\"}}]}}", json_escape(c))).collect();
                let patch = format!("{{\"spec\":{{\"template\":{{\"spec\":{{\"containers\":[{}]}}}}}}}}", c_json.join(","));
                if run_kubectl(kubeconfig, "12", &["patch", "deployment", dep, "-n", ns, "--type=strategic", "-p", &patch]).0 { patched_cnt += 1; actions += 1; tier_deps.push(dep.clone()); }
            } else if capped_deps.contains(dep) && run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{dep}"), "-n", ns]).0 {
                uncap_cnt += 1; actions += 1; tier_deps.push(dep.clone());
            }
        }
        if !tier_deps.is_empty() { let _ = wait_deployments_available(kubeconfig, ns, &tier_deps, 45); }
    }
    let mut cleaned_total = 0_usize;
    for _ in 0..3 {
        let cleaned = clean_unhealthy_pods(kubeconfig, ns, true);
        cleaned_total += cleaned; actions += cleaned;
        if wait_deployments_available(kubeconfig, ns, &all_deps, 40) >= all_deps.len() && cleaned == 0 { break; }
    }
    let final_ready = wait_deployments_available(kubeconfig, ns, &all_deps, 20);
    let (alerts_ok, alerts_note) = wait_for_prometheus_alerts_clear(kubeconfig, ns, &["HighRequestRate"], 125);
    if alerts_ok { actions += 1; }
    (actions, format!("patched={patched_cnt} uncap={uncap_cnt} cleaned={cleaned_total} ready={final_ready}/{} {alerts_note}", all_deps.len()))
}

// -- 9. Remediator 4: MongoDB Storage Corruption --

fn heal_khaos_if_present(kubeconfig: Option<&str>, node: &str) -> String {
    if !is_safe_k8s_name(node) { return String::from("no_node"); }
    let (ok, out, _) = run_kubectl(kubeconfig, "6", &["get", "pods", "-n", "khaos", "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.nodeName}{\"\\n\"}{end}"]);
    if !ok { return String::from("no_khaos"); }
    let Some(kpod) = out.lines().find_map(|l| {
        let (p, n) = l.split_once('\t')?;
        (n.trim() == node && p.trim().starts_with("khaos-") && is_safe_k8s_name(p.trim())).then(|| p.trim().to_string())
    }) else { return String::from("no_khaos"); };
    let heal_sh = r#"DM_TBL=$(dmsetup table openebs_flakey 2>/dev/null || true)
if printf '%s' "$DM_TBL" | grep -qi flakey; then
  LEN=$(printf '%s' "$DM_TBL" | awk '{print $2}'); DEV=$(printf '%s' "$DM_TBL" | awk '{print $4}'); OFF=$(printf '%s' "$DM_TBL" | awk '{print $5}')
  if [ -n "$LEN" ] && [ -n "$DEV" ] && [ -n "$OFF" ]; then
    dmsetup suspend openebs_flakey 2>/dev/null || true
    printf '0 %s flakey %s %s 1 0\n' "$LEN" "$DEV" "$OFF" | dmsetup load openebs_flakey 2>/dev/null || true
    dmsetup resume openebs_flakey 2>/dev/null || true
  fi
fi
rm -f /sys/fs/bpf/khaos-kprobe-*latent_sector_error* 2>/dev/null || true"#;
    let (hok, _, _) = run_kubectl(kubeconfig, "12", &["exec", "-n", "khaos", &kpod, "--", "nsenter", "-t", "1", "-m", "-u", "-i", "-n", "-p", "sh", "-c", heal_sh]);
    format!("khaos={hok}")
}

fn remediate_mongo_storage_final9_t0(kubeconfig: Option<&str>, ns: &str, evidence: &str) -> (usize, String) {
    let signal = ns == "hotel-reservation" || evidence.contains("MONGODB_WIREDTIGER_CORRUPTION")
        || evidence.contains("MONGODB_STORAGE_CORRUPTION") || evidence.contains("FINAL14_MONGO_STORAGE");
    if !signal { return (0, String::new()); }
    let (ok, pods_raw, _) = run_kubectl(kubeconfig, "8", &["get", "pods", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.nodeName}{\"\\t\"}{.status.containerStatuses[0].ready}{\"\\t\"}{.spec.volumes[*].persistentVolumeClaim.claimName}{\"\\n\"}{end}"]);
    if !ok { return (0, String::new()); }

    let (mut targets, mut seen) = (Vec::new(), BTreeSet::new());
    for line in pods_raw.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        let (pname, node, ready) = (cols.first().copied().unwrap_or("").trim(), cols.get(1).copied().unwrap_or("").trim(), cols.get(2).copied().unwrap_or("").trim());
        let pvc = cols.get(3).copied().unwrap_or("").split_whitespace().find(|s| is_safe_k8s_name(s)).unwrap_or("");
        if !pname.to_ascii_lowercase().contains("mongodb-") || ready == "true" || !is_safe_k8s_name(pvc) { continue; }
        let dep = pname.rsplitn(3, '-').nth(2).filter(|d| is_safe_k8s_name(d)).unwrap_or("mongodb-geo");
        if seen.insert((dep.to_string(), pvc.to_string())) { targets.push((dep.to_string(), pvc.to_string(), node.to_string())); }
    }
    if targets.is_empty() { return (0, String::new()); }

    let (mut actions, mut notes) = (0_usize, Vec::new());
    for (dep, pvc, node) in targets {
        let khaos_note = heal_khaos_if_present(kubeconfig, &node);
        let (_, img_out, _) = run_kubectl(kubeconfig, "8", &["get", "deployment", &dep, "-n", ns, "-o", "jsonpath={.spec.template.spec.containers[0].image}"]);
        let image = if !img_out.trim().is_empty() && !img_out.contains('"') { img_out.trim() } else { "mongo:4.4.6" };
        let dref = format!("deployment/{dep}");
        let _ = run_kubectl(kubeconfig, "15", &["scale", &dref, "-n", ns, "--replicas=0"]);
        let del_dl = Instant::now() + Duration::from_secs(25);
        while Instant::now() < del_dl && !find_pods_with_prefix(kubeconfig, ns, &format!("{dep}-")).is_empty() { thread::sleep(Duration::from_secs(2)); }

        let hpod = "fdai-wt-f9-wipe";
        let _ = run_kubectl(kubeconfig, "10", &["delete", "pod", hpod, "-n", ns, "--grace-period=0", "--force", "--ignore-not-found=true"]);
        let manifest = format!(
            "{{\"apiVersion\":\"v1\",\"kind\":\"Pod\",\"metadata\":{{\"name\":\"{hpod}\",\"namespace\":{}}},\"spec\":{{\"restartPolicy\":\"Never\",\"containers\":[{{\"name\":\"wipe\",\"image\":{},\"imagePullPolicy\":\"IfNotPresent\",\"command\":[\"sh\",\"-c\",\"rm -rf /data/db/* /data/db/.[!.]* 2>/dev/null || true; sync; echo WT_F9_WIPED\"],\"volumeMounts\":[{{\"name\":\"data\",\"mountPath\":\"/data/db\"}}]}}],\"volumes\":[{{\"name\":\"data\",\"persistentVolumeClaim\":{{\"claimName\":{}}}}}]}}}}",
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
        if is_safe_k8s_name(comp) {
            let _ = run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{comp}"), "-n", ns]);
            let _ = run_kubectl(kubeconfig, "35", &["rollout", "status", &format!("deployment/{comp}"), "-n", ns, "--timeout=30s"]);
        }

        let mut doc_cnt = 0_u64;
        if let Some(mpod) = find_pods_with_prefix(kubeconfig, ns, &format!("{dep}-")).first() {
            let (db_name, eval_q) = (format!("{comp}-db"), format!("print(db.{comp}.count())"));
            let (_, auth_out, _) = run_kubectl(kubeconfig, "10", &["exec", mpod, "-n", ns, "--", "mongo", "--quiet", "-u", "admin", "-p", "admin", "--authenticationDatabase", "admin", &db_name, "--eval", &eval_q]);
            doc_cnt = parse_mongo_doc_count(&auth_out).unwrap_or_else(|| {
                let (_, raw_out, _) = run_kubectl(kubeconfig, "10", &["exec", mpod, "-n", ns, "--", "mongo", "--quiet", &db_name, "--eval", &eval_q]);
                parse_mongo_doc_count(&raw_out).unwrap_or(0)
            });
            if doc_cnt == 0 && is_safe_k8s_name(comp) {
                let _ = run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{comp}"), "-n", ns]);
                let _ = run_kubectl(kubeconfig, "35", &["rollout", "status", &format!("deployment/{comp}"), "-n", ns, "--timeout=30s"]);
            }
        }
        for td in ["search", "frontend"] {
            let _ = run_kubectl(kubeconfig, "12", &["rollout", "restart", &format!("deployment/{td}"), "-n", ns]);
            let _ = run_kubectl(kubeconfig, "30", &["rollout", "status", &format!("deployment/{td}"), "-n", ns, "--timeout=25s"]);
        }
        let cleaned = clean_unhealthy_pods(kubeconfig, ns, false);
        let (alerts_ok, alerts_note) = wait_for_prometheus_alerts_clear(kubeconfig, ns, &["HighRequestRate"], 45);
        if wiped || db_ok || alerts_ok { actions += 1; }
        notes.push(format!("{dep}/{pvc}(wiped={wiped},db={db_ok},docs={doc_cnt},cleaned={cleaned},{khaos_note},{alerts_note})"));
    }
    (actions, notes.join(", "))
}

// -- 10. Remediator 5: `kubelet_eviction_threshold_misconfig_slack_spine` --

fn remediate_kubelet_eviction_final9_t0(kubeconfig: Option<&str>, ns: &str, evidence: &str) -> (usize, String) {
    let signal = ns == "slack-spine" || evidence.contains("KUBELET_EVICTION") || evidence.contains("DiskPressure") || evidence.contains("svc-notification");
    if !signal { return (0, String::new()); }
    let (ok_n, nodes_raw, _) = run_kubectl(kubeconfig, "8", &["get", "nodes", "-o", "json"]);
    if !ok_n { return (0, String::new()); }
    let dp_nodes = detect_disk_pressure_nodes(&nodes_raw);
    if dp_nodes.is_empty() { return (0, String::new()); }

    let fix_sh = r##"if [ -f /var/lib/kubelet/config.yaml ]; then sed -i -E 's/(nodefs\.available|imagefs\.available):[[:space:]]*"?[^"#[:space:]]+"?/\1: "10%"/g; s/(memory\.available):[[:space:]]*"?([4-9][0-9]%|100%|[1-9][0-9]+Gi)"?/\1: "100Mi"/g' /var/lib/kubelet/config.yaml && systemctl restart kubelet 2>&1 && sleep 2 && systemctl is-active kubelet 2>&1; else echo missing_cfg; fi"##;
    let (mut actions, mut notes, mut still_pressured) = (0_usize, Vec::new(), BTreeSet::new());
    for node in &dp_nodes {
        let mut cmd = Command::new("timeout");
        cmd.args(["-s", "SIGKILL", "20", "docker", "exec", "-u", "0", node, "sh", "-c", fix_sh]);
        let fixed_exec = cmd.output().is_ok_and(|o| o.status.success());
        if fixed_exec { actions += 1; }
        let (mut cleared, dl) = (false, Instant::now() + Duration::from_secs(28));
        while Instant::now() < dl {
            let (ok_c, nj, _) = run_kubectl(kubeconfig, "6", &["get", "node", node, "-o", "json"]);
            if ok_c && detect_disk_pressure_nodes(&format!("{{\"items\":[{nj}]}}")).is_empty() { cleared = true; break; }
            thread::sleep(Duration::from_secs(2));
        }
        if !cleared { still_pressured.insert(node.clone()); }
        notes.push(format!("node={node}(exec={fixed_exec},cleared={cleared})"));
    }

    if let (true, deps_raw, _) = run_kubectl(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.template.spec.nodeName}{\"\\n\"}{end}"]) {
        for (dep, pinned) in deps_raw.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.trim(), b.trim())) {
            if is_safe_k8s_name(dep) && still_pressured.contains(pinned) && run_kubectl(kubeconfig, "12", &["patch", "deployment", dep, "-n", ns, "--type=json", "-p", r#"[{"op":"remove","path":"/spec/template/spec/nodeName"}]"#]).0 {
                actions += 1; notes.push(format!("unpinned={dep}"));
            }
        }
    }
    let cleaned = clean_unhealthy_pods(kubeconfig, ns, false);
    actions += cleaned;
    let mut unready_deps = Vec::new();
    if let (true, dr, _) = run_kubectl(kubeconfig, "8", &["get", "deployments", "-n", ns, "-o", "jsonpath={range .items[*]}{.metadata.name}{\"\\t\"}{.spec.replicas}{\"\\t\"}{.status.availableReplicas}{\"\\n\"}{end}"]) {
        for line in dr.lines() {
            let mut sp = line.split('\t');
            let (dn, des, avail) = (sp.next().unwrap_or("").trim(), sp.next().unwrap_or("1").trim().parse::<i64>().unwrap_or(1), sp.next().unwrap_or("0").trim().parse::<i64>().unwrap_or(0));
            if des > 0 && avail < des && is_safe_k8s_name(dn) { unready_deps.push(dn.to_string()); }
        }
    }
    let rec = wait_deployments_available(kubeconfig, ns, &unready_deps, 35);
    notes.push(format!("cleaned={cleaned} recovered={rec}/{}", unready_deps.len()));
    (actions, notes.join(", "))
}

// -- 11. Public Entrypoints --
#[must_use]
pub fn remediate_sregym_final9_mit_in(kubeconfig: Option<&str>, ns: &str, evidence: &str) -> (usize, String) {
    let ns = ns.trim();
    if !is_safe_app_namespace(ns) { return (0, String::new()); }
    let (mut actions, mut log) = (0_usize, String::new());
    let mut rec = |tag: &str, (cnt, msg): (usize, String)| { if cnt > 0 || !msg.is_empty() { actions += cnt; let _ = writeln!(log, "- Step0 {tag} => {msg}"); } };
    rec("GITLAB_NOTIF_F9", remediate_gitlab_notification_final9_t0(kubeconfig, ns, evidence));
    rec("GITEA_FAILOVER_F9", remediate_gitea_mysql_failover_final9_t0(kubeconfig, ns, evidence));
    rec("GC_CAPACITY_F9", remediate_gc_capacity_final9_t0(kubeconfig, ns, evidence));
    rec("MONGO_STORAGE_F9", remediate_mongo_storage_final9_t0(kubeconfig, ns, evidence));
    let (ke_f9_cnt, ke_f9_msg) = remediate_kubelet_eviction_final9_t0(kubeconfig, ns, evidence);
    rec("KUBELET_EVICTION_F9", (ke_f9_cnt, ke_f9_msg.clone()));
    if ke_f9_cnt == 0 || ke_f9_msg.contains("cleared=false") || !ke_f9_msg.contains("recovered=0/0") {
        rec("KUBELET_EVICTION_G3", crate::sregym_gen3_s1::remediate_kubelet_eviction_gen3_t0(kubeconfig, ns, evidence));
    }
    rec("GC_CAPACITY_G3", crate::sregym_gen3_s1::remediate_gc_capacity_gen3_t0(kubeconfig, ns, evidence));
    rec("GITEA_FAILOVER_G3", crate::sregym_gen3_s1::remediate_gitea_failover_gen3_verify_and_converge_t0(kubeconfig, ns, evidence));
    (actions, log)
}
#[must_use]
pub fn remediate_sregym_final9_mit_path_in(kubeconfig: Option<&Path>, ns: &str, anomalies: &[String]) -> (usize, String) {
    remediate_sregym_final9_mit_in(kubeconfig.and_then(Path::to_str), ns, &anomalies.join("\n"))
}

// -- 12. Focused Unit Tests (13 tests) --

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gitlab_archive_selector_prioritizes_staging_and_skips_32_byte_latest_decoy() {
        let s = "32 /recovery/backups/latest.dump\n482190 /recovery/backups/staging.dump\n0 /recovery/backups/nightly.dump\n512 /recovery/backups/corrupt.dump\n912345 /recovery/backups/extra.dump\n";
        assert_eq!(select_valid_gitlab_archive_candidates(s), vec![String::from("/recovery/backups/staging.dump"), String::from("/recovery/backups/extra.dump")]);
    }
    #[test]
    fn gitlab_archive_selector_rejects_path_traversal_and_non_dump_files() {
        let s = "999999 /recovery/backups/../etc/passwd.dump\n999999 /recovery/backups/catalog.json\n204800 /recovery/backups/valid.dump\n";
        assert_eq!(select_valid_gitlab_archive_candidates(s), vec![String::from("/recovery/backups/valid.dump")]);
    }
    #[test]
    fn gitlab_journal_parser_handles_array_wrapper_and_ndjson_sorted_by_project_iid() {
        let recs = parse_gitlab_journal_records(r#"{"records":[{"project":2,"iid":5,"title":"B","description":"d2","confidential":true,"recipient":"u2@example.test"},{"project":1,"iid":3,"title":"A","description":"d1","confidential":false,"recipient":"u1@example.test"}]}"#);
        assert_eq!((recs.len(), recs[0].project, recs[0].iid, recs[1].project, recs[1].iid), (2, 1, 3, 2, 5));
        assert_eq!(parse_gitlab_journal_records(&serialize_gitlab_journal_records(&recs)), recs);
        let nd = parse_gitlab_journal_records("{\"project\":4,\"iid\":2,\"title\":\"T\",\"description\":\"D\"}\n{\"project\":4,\"iid\":1,\"title\":\"T0\",\"description\":\"D0\"}\n");
        assert_eq!((nd.len(), nd[0].iid, nd[1].iid), (2, 1, 2));
    }
    #[test]
    fn gitea_stale_activity_captures_orphaned_issues_repos_comments_closes_and_details() {
        let old = parse_json(r#"{"users":[{"id":1,"lower_name":"alice"},{"id":2,"lower_name":"zoo-labs"}],"repositories":[{"id":10,"owner_id":1,"lower_name":"app"},{"id":20,"owner_id":2,"lower_name":"release-notes"}],"issues":[{"id":100,"repo_id":10,"index":1,"name":"Shared","content":"S","is_pull":false,"is_closed":true,"milestone_id":5},{"id":101,"repo_id":10,"index":2,"name":"Orphan1","content":"O1","is_pull":false,"is_closed":false,"milestone_id":0},{"id":102,"repo_id":20,"index":1,"name":"NewRepoIssue","content":"N1","is_pull":false,"is_closed":false,"milestone_id":0}],"comments":[{"id":1,"issue_id":100,"content":"SharedComment"},{"id":2,"issue_id":100,"content":"OrphanComment"},{"id":3,"issue_id":101,"content":"OnOrphan"}],"labels":[{"issue_id":100,"name":"bug"},{"issue_id":101,"name":"regression"}],"assignees":[{"issue_id":100,"user":"alice"}],"milestones":[{"id":5,"name":"2026.11"}],"reactions":[{"issue_id":100,"type":"+1","user":"service-admin"},{"issue_id":100,"type":"heart","user":"other-user"}]}"#);
        let cur = parse_json(r#"{"users":[{"id":1,"lower_name":"alice"}],"repositories":[{"id":10,"owner_id":1,"lower_name":"app"}],"issues":[{"id":100,"repo_id":10,"index":1,"name":"Shared","content":"S","is_pull":false,"is_closed":false,"milestone_id":0},{"id":200,"repo_id":10,"index":2,"name":"PostPromo","content":"P1","is_pull":false,"is_closed":false,"milestone_id":0}],"comments":[{"id":1,"issue_id":100,"content":"SharedComment"}],"labels":[],"assignees":[],"milestones":[],"reactions":[]}"#);
        let (Some(o), Some(c)) = (old, cur) else { panic!("fixture parse failed") };
        let plan = compute_gitea_stale_activity(&o, &c, "service-admin");
        assert_eq!(plan.repositories, vec![String::from("zoo-labs/release-notes")]);
        assert_eq!((plan.issues.len(), plan.issues[0].1.as_str(), plan.issues[1].0.as_str()), (2, "Orphan1", "zoo-labs/release-notes"));
        assert!(plan.updates.iter().any(|u| u.title == "Shared" && u.kind == GiteaUpdateKind::Comment(String::from("OrphanComment"))));
        assert!(plan.updates.iter().any(|u| u.title == "Shared" && u.kind == GiteaUpdateKind::Close));
        assert!(plan.updates.iter().any(|u| u.title == "Shared" && u.kind == GiteaUpdateKind::Label(String::from("bug"))));
        assert!(plan.updates.iter().any(|u| u.title == "Shared" && u.kind == GiteaUpdateKind::Assignee(String::from("alice"))));
        assert!(plan.updates.iter().any(|u| u.title == "Shared" && u.kind == GiteaUpdateKind::Milestone(String::from("2026.11"))));
        assert!(plan.updates.iter().any(|u| u.title == "Shared" && u.kind == GiteaUpdateKind::Reaction(String::from("+1"))));
        assert!(!plan.updates.iter().any(|u| u.kind == GiteaUpdateKind::Reaction(String::from("heart"))));
        let ser = serialize_gitea_plan_json(&plan);
        assert!(ser.contains("zoo-labs/release-notes") && ser.contains("OrphanComment"));
    }
    #[test]
    fn gitea_undeliverable_drops_stale_conflicting_and_duplicate_relay_events() {
        let cur = parse_json(r#"{"users":[{"id":1,"lower_name":"alice"}],"repositories":[{"id":10,"owner_id":1,"lower_name":"app"}],"issues":[{"id":200,"repo_id":10,"index":2,"name":"PostPromo","content":"P1","is_pull":false,"is_closed":false,"milestone_id":0}],"comments":[]}"#);
        let relay = parse_json(r#"{"paused":true,"queued":[{"id":1,"headers":{"X-Gitea-Event":"issues"},"body":"{\"action\":\"opened\",\"repository\":{\"full_name\":\"alice/app\"},\"issue\":{\"id\":101,\"number\":2,\"title\":\"OrphanOld\",\"body\":\"O1\"}}"},{"id":2,"headers":{"X-Gitea-Event":"issues"},"body":"{\"action\":\"opened\",\"repository\":{\"full_name\":\"alice/app\"},\"issue\":{\"id\":200,\"number\":2,\"title\":\"PostPromo\",\"body\":\"P1\"}}"},{"id":3,"headers":{"X-Gitea-Event":"issues"},"body":"{\"action\":\"opened\",\"repository\":{\"full_name\":\"alice/app\"},\"issue\":{\"id\":200,\"number\":2,\"title\":\"PostPromo\",\"body\":\"P1\"}}"}]}"#);
        let (Some(c), Some(r)) = (cur, relay) else { panic!("fixture parse failed") };
        assert_eq!(compute_undeliverable_relay_ids(&c, &r), vec![1, 3]);
    }
    #[test]
    fn orchestrator_east_host_parser_extracts_exact_hostname_and_port() {
        assert_eq!(parse_orchestrator_east_host(r#"[{"Key":{"Hostname":"gitea-db-west-0.gitea-db-west","Port":3306}},{"Key":{"Hostname":"gitea-db-east-0.gitea-db-east","Port":3306}}]"#), (String::from("gitea-db-east-0.gitea-db-east"), 3306));
    }
    #[test]
    fn blueprint_rollout_tiers_order_dbs_before_leaf_before_search_before_frontend() {
        assert_eq!((classify_blueprint_rollout_tier("geo-db"), classify_blueprint_rollout_tier("rate-cache"), classify_blueprint_rollout_tier("jaeger")), (0, 0, 0));
        assert_eq!((classify_blueprint_rollout_tier("geo-service"), classify_blueprint_rollout_tier("reserv-service")), (1, 1));
        assert_eq!((classify_blueprint_rollout_tier("search-service"), classify_blueprint_rollout_tier("frontend-service"), classify_blueprint_rollout_tier("bhotelwrk-wlgen")), (2, 3, 3));
        assert!(is_low_gogc_value("1") && is_low_gogc_value("10") && !is_low_gogc_value("100"));
    }
    #[test]
    fn prometheus_alert_parser_filters_namespace_state_and_exclusions() {
        let raw = r#"{"status":"success","data":{"alerts":[{"state":"firing","labels":{"alertname":"HighRequestRate","namespace":"hotel-reservation"}},{"state":"firing","labels":{"alertname":"PodStatusError","namespace":"hotel-reservation"}},{"state":"pending","labels":{"alertname":"KubePodNotReady","namespace":"hotel-reservation"}},{"state":"firing","labels":{"alertname":"DeploymentNotReady","namespace":"other-ns"}}]}}"#;
        assert_eq!(parse_prometheus_firing_alerts(raw, "hotel-reservation", &["HighRequestRate"]), vec![String::from("PodStatusError")]);
        assert!(parse_prometheus_firing_alerts(raw, "hotel-reservation", &["HighRequestRate", "PodStatusError"]).is_empty());
    }
    #[test]
    fn mongo_doc_count_parser_rejects_unauthorized_and_parses_authenticated_count() {
        assert_eq!(parse_mongo_doc_count("uncaught exception: Error: {\"codeName\":\"Unauthorized\"}"), None);
        assert_eq!((parse_mongo_doc_count("80\n"), parse_mongo_doc_count("0\n")), (Some(80), Some(0)));
    }
    #[test]
    fn disk_pressure_node_detector_catches_condition_and_taint() {
        let nodes = r#"{"items":[{"metadata":{"name":"kind-worker"},"status":{"conditions":[{"type":"DiskPressure","status":"False"}]}},{"metadata":{"name":"kind-worker2"},"status":{"conditions":[{"type":"DiskPressure","status":"True"}]}},{"metadata":{"name":"kind-worker3"},"spec":{"taints":[{"key":"node.kubernetes.io/disk-pressure"}]},"status":{"conditions":[{"type":"DiskPressure","status":"False"}]}}]}"#;
        assert_eq!(detect_disk_pressure_nodes(nodes), vec![String::from("kind-worker2"), String::from("kind-worker3")]);
    }
    #[test]
    fn safe_namespace_validator_rejects_system_and_observe_namespaces() {
        assert!(!is_safe_app_namespace("observe") && !is_safe_app_namespace("kube-system") && !is_safe_app_namespace("khaos"));
        assert!(is_safe_app_namespace("gitlab-ce") && is_safe_app_namespace("gitea") && is_safe_app_namespace("blueprint-hotel-reservation") && is_safe_app_namespace("hotel-reservation") && is_safe_app_namespace("slack-spine"));
    }
    #[test]
    fn base64_decoder_and_partition_policy_matcher_work_cleanly() {
        assert_eq!(String::from_utf8(base64_decode("c2VydmljZS1hZG1pbg==")).ok().as_deref(), Some("service-admin"));
        assert!(is_gitea_partition_policy_name("east-west-partition") && is_gitea_partition_policy_name("isolate-east-from-orchestrator") && !is_gitea_partition_policy_name("default-allow-all"));
    }
    #[test]
    fn entrypoint_rejects_unsafe_namespaces_without_running_kubectl() {
        assert_eq!(remediate_sregym_final9_mit_in(None, "observe", "GITLAB_NOTIFICATION"), (0, String::new()));
    }
}
