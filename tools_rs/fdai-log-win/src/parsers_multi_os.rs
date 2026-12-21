//! Multi-OS & Enterprise On-Premises Infrastructure Streaming Parsers + Deobfuscation Engine.
//!
//! Zero unsafe, zero panics, zero external network dependencies.
//! Covers:
//! - Linux `auth.log`/`secure`, `auditd` (EXECVE/SYSCALL/PROCTITLE hex decoding), `syslog`, `cron`
//! - Apache / Nginx Combined & Common HTTP access logs (feeding both IISHC web stats & L7 detectors)
//! - CEF (`CEF:0|...`) & LEEF (`LEEF:1.0|...`) VPN, Firewall, IDS, PAM, and SIEM exports
//! - Database Audit & Error logs (MSSQL, PostgreSQL, MySQL/MariaDB, Oracle, Redis, MongoDB, Elastic)
//! - VMware ESXi / vCenter (`vobd`, `hostd`, `shell.log`), Hyper-V, Backup (Veeam/Commvault/Rubrik)
//! - Windows DNS Server Debug / Analytical query logs
//! - Kubernetes Audit JSON & HashiCorp Vault Audit JSON enrichment
//! - Pure-Rust PowerShell Base64 / UTF-16LE / Gzip payload deobfuscation (`GAP-115`)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::GzDecoder;
use serde_json::Value;

use crate::evtx_parser::clean_ip;
use crate::model::{LogDomain, OnPremEvent};
use crate::time_util::{extract_fast_timestamp_ms, parse_flexible_timestamp_ms};

/// Attempt to parse a non-Windows text log line into a rich normalized [`OnPremEvent`].
/// Returns `Some(ev)` for CEF, LEEF, Linux `auditd`, Apache/Nginx access, DB audit/error,
/// DNS Debug, ESXi/vCenter, or RFC 3164/5424 Syslog lines; falls back to `None` for generic lines.
#[must_use]
pub fn parse_multi_os_line(
    trimmed: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("CEF:0|") || trimmed.starts_with("CEF:") {
        return parse_cef_line(trimmed, source_file, line_no);
    }
    if trimmed.contains("LEEF:") {
        return parse_leef_line(trimmed, source_file, line_no);
    }
    if trimmed.starts_with("type=") && trimmed.contains("msg=audit(") {
        return parse_linux_auditd_line(trimmed, source_file, line_no);
    }
    if let Some(ev) = parse_windows_firewall_line(trimmed, source_file, filename_hint, line_no) {
        return Some(ev);
    }
    if let Some(ev) = parse_powershell_history_line(trimmed, source_file, filename_hint, line_no) {
        return Some(ev);
    }
    if let Some(ev) = parse_netstat_snapshot_line(trimmed, source_file, filename_hint, line_no) {
        return Some(ev);
    }
    if let Some(ev) = parse_apache_nginx_access_line(trimmed, source_file, line_no) {
        return Some(ev);
    }
    if let Some(ev) = parse_db_audit_or_error_line(trimmed, source_file, filename_hint, line_no) {
        return Some(ev);
    }
    if let Some(ev) = parse_dns_debug_line(trimmed, source_file, filename_hint, line_no) {
        return Some(ev);
    }
    parse_syslog_or_linux_line(trimmed, source_file, filename_hint, line_no)
}

/// Enrich JSON events for Kubernetes Audit, HashiCorp Vault Audit, and Linux/Cloud JSONL logs.
pub fn enrich_json_multi_os(obj: &serde_json::Map<String, Value>, ev: &mut OnPremEvent) {
    // Kubernetes Audit JSON (`kind: "Event"`, `apiVersion: "audit.k8s.io/..."`)
    let api_ver = obj
        .get("apiVersion")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if api_ver.starts_with("audit.k8s.io") || obj.contains_key("objectRef") && obj.contains_key("verb") {
        ev.domain = Some(LogDomain::ContainerCiCd);
        ev.channel = String::from("k8s-audit");
        if let Some(verb) = obj.get("verb").and_then(Value::as_str) {
            ev.http_method = verb.to_string();
        }
        if let Some(uri) = obj.get("requestURI").and_then(Value::as_str) {
            ev.http_uri = uri.to_string();
        }
        if let Some(user) = obj.get("user").and_then(Value::as_object) {
            if let Some(uname) = user.get("username").and_then(Value::as_str) {
                ev.actor = uname.to_string();
            }
        }
        if let Some(ips) = obj.get("sourceIPs").and_then(Value::as_array) {
            if let Some(first_ip) = ips.first().and_then(Value::as_str) {
                ev.source_ip = clean_ip(first_ip);
            }
        }
        if let Some(obj_ref) = obj.get("objectRef").and_then(Value::as_object) {
            let ns = obj_ref
                .get("namespace")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let res = obj_ref
                .get("resource")
                .and_then(Value::as_str)
                .unwrap_or("");
            let name = obj_ref
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("");
            ev.target_object = format!("{ns}/{res}/{name}");
        }
        if let Some(code) = obj
            .get("responseStatus")
            .and_then(Value::as_object)
            .and_then(|r| r.get("code"))
            .and_then(Value::as_u64)
        {
            ev.http_status = Some(code as u16);
        }
        return;
    }

    // HashiCorp Vault Audit JSON (`auth`, `request.operation`, `request.path`)
    if obj.contains_key("request") && (obj.contains_key("auth") || obj.contains_key("response")) {
        if let Some(req) = obj.get("request").and_then(Value::as_object) {
            if let Some(path) = req.get("path").and_then(Value::as_str) {
                ev.domain = Some(LogDomain::VirtualizationBackup);
                ev.channel = String::from("vault-audit");
                ev.target_object = path.to_string();
                if let Some(op) = req.get("operation").and_then(Value::as_str) {
                    ev.http_method = op.to_string();
                }
                if let Some(addr) = req.get("remote_address").and_then(Value::as_str) {
                    ev.source_ip = clean_ip(addr);
                }
                if let Some(auth) = obj.get("auth").and_then(Value::as_object) {
                    if let Some(dn) = auth.get("display_name").and_then(Value::as_str) {
                        ev.actor = dn.to_string();
                    }
                    if let Some(policies) = auth.get("policies").and_then(Value::as_array) {
                        let joined: Vec<&str> =
                            policies.iter().filter_map(Value::as_str).collect();
                        ev.fields
                            .insert(String::from("vault_policies"), joined.join(","));
                    }
                }
            }
        }
    }
}

/// Parse ArcSight Common Event Format (`CEF:0|Vendor|Product|Version|SigID|Name|Severity|ext...`).
fn parse_cef_line(line: &str, source_file: &str, line_no: u64) -> Option<OnPremEvent> {
    let idx = line.find("CEF:")?;
    let prefix = line[..idx].trim();
    let cef_body = &line[idx..];
    let parts: Vec<&str> = cef_body.splitn(8, '|').collect();
    if parts.len() < 7 {
        return None;
    }
    let vendor = parts.get(1).copied().unwrap_or("").trim();
    let product = parts.get(2).copied().unwrap_or("").trim();
    let sig_id = parts.get(4).copied().unwrap_or("").trim();
    let name = parts.get(5).copied().unwrap_or("").trim();
    let ext = parts.get(7).copied().unwrap_or("");

    let mut kv = parse_kv_pairs(ext);
    let ts_ms = kv
        .get("rt")
        .or_else(|| kv.get("end"))
        .or_else(|| kv.get("start"))
        .and_then(|s| parse_epoch_or_ts_ms(s))
        .or_else(|| extract_fast_timestamp_ms(prefix))
        .or_else(|| extract_fast_timestamp_ms(line))
        .unwrap_or(0);

    let source_ip = kv
        .get("src")
        .or_else(|| kv.get("c6a2"))
        .map(|s| clean_ip(s))
        .unwrap_or_default();
    let dest_host = kv
        .get("dhost")
        .or_else(|| kv.get("dvchost"))
        .or_else(|| kv.get("dst"))
        .cloned()
        .unwrap_or_default();
    let actor = kv
        .get("suser")
        .or_else(|| kv.get("duser"))
        .or_else(|| kv.get("suid"))
        .cloned()
        .unwrap_or_default();
    let req_uri = kv.get("request").cloned().unwrap_or_default();
    let outcome = kv
        .get("act")
        .or_else(|| kv.get("outcome"))
        .cloned()
        .unwrap_or_default();

    kv.insert(String::from("cef_vendor"), vendor.to_string());
    kv.insert(String::from("cef_product"), product.to_string());
    kv.insert(String::from("cef_sig_id"), sig_id.to_string());
    kv.insert(String::from("cef_name"), name.to_string());
    if !outcome.is_empty() {
        kv.insert(String::from("outcome"), outcome);
    }

    let prod_low = format!("{vendor} {product}").to_ascii_lowercase();
    let domain = if prod_low.contains("vault")
        || prod_low.contains("cyberark")
        || prod_low.contains("vmware")
        || prod_low.contains("veeam")
    {
        LogDomain::VirtualizationBackup
    } else if prod_low.contains("sql") || prod_low.contains("oracle") || prod_low.contains("postgres") {
        LogDomain::DatabaseAudit
    } else {
        LogDomain::EdgeNetworkVpn
    };

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(domain),
        channel: format!("CEF:{vendor}/{product}"),
        provider: format!("{vendor} {product}"),
        event_id: sig_id.parse::<u32>().ok(),
        computer: dest_host,
        actor,
        source_ip,
        http_uri: req_uri,
        target_object: name.to_string(),
        raw_excerpt: truncate_str(line, 1200),
        fields: kv,
        ..OnPremEvent::default()
    })
}

/// Parse IBM QRadar Log Event Extended Format (`LEEF:1.0|Vendor|Product|Version|EventID|ext...`).
fn parse_leef_line(line: &str, source_file: &str, line_no: u64) -> Option<OnPremEvent> {
    let idx = line.find("LEEF:")?;
    let prefix = line[..idx].trim();
    let body = &line[idx..];
    let parts: Vec<&str> = body.splitn(6, '|').collect();
    if parts.len() < 5 {
        return None;
    }
    let vendor = parts.get(1).copied().unwrap_or("").trim();
    let product = parts.get(2).copied().unwrap_or("").trim();
    let ev_name = parts.get(4).copied().unwrap_or("").trim();
    let ext = parts.get(5).copied().unwrap_or("");
    let kv = parse_kv_pairs(&ext.replace('\t', " "));

    let ts_ms = kv
        .get("devTime")
        .and_then(|s| parse_epoch_or_ts_ms(s))
        .or_else(|| extract_fast_timestamp_ms(prefix))
        .or_else(|| extract_fast_timestamp_ms(line))
        .unwrap_or(0);

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::EdgeNetworkVpn),
        channel: format!("LEEF:{vendor}/{product}"),
        provider: format!("{vendor} {product}"),
        computer: kv
            .get("dst")
            .or_else(|| kv.get("dstHost"))
            .cloned()
            .unwrap_or_default(),
        actor: kv
            .get("usrName")
            .or_else(|| kv.get("identSrc"))
            .cloned()
            .unwrap_or_default(),
        source_ip: kv
            .get("src")
            .map(|s| clean_ip(s))
            .unwrap_or_default(),
        target_object: ev_name.to_string(),
        raw_excerpt: truncate_str(line, 1200),
        fields: kv,
        ..OnPremEvent::default()
    })
}

/// Parse Linux `auditd` records (`type=EXECVE`, `type=SYSCALL`, `type=PROCTITLE`, `type=CONFIG_CHANGE`, etc.).
fn parse_linux_auditd_line(line: &str, source_file: &str, line_no: u64) -> Option<OnPremEvent> {
    let mut kv = parse_kv_pairs(line);
    let rec_type = kv.get("type").cloned().unwrap_or_default();
    let ts_ms = extract_audit_epoch_ms(line).unwrap_or(0);

    // Reconstruct EXECVE a0/a1/a2... arguments or hex-encoded proctitle!
    let mut cmd_parts: Vec<String> = Vec::new();
    if let Some(pt) = kv.get("proctitle").cloned() {
        let decoded = decode_audit_hex_string(&pt);
        if !decoded.is_empty() {
            cmd_parts.push(decoded);
        }
    }
    if cmd_parts.is_empty() {
        for idx in 0..32 {
            let key = format!("a{idx}");
            if let Some(arg) = kv.get(&key) {
                let clean = arg.trim_matches('"');
                if !clean.is_empty() {
                    cmd_parts.push(clean.to_string());
                }
            }
        }
    }
    let command_line = if !cmd_parts.is_empty() {
        cmd_parts.join(" ")
    } else if let Some(cmd) = kv.get("cmd") {
        decode_audit_hex_string(cmd)
    } else {
        String::new()
    };

    let exe = kv
        .get("exe")
        .or_else(|| kv.get("comm"))
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_default();
    let actor = kv
        .get("acct")
        .or_else(|| kv.get("auid"))
        .or_else(|| kv.get("uid"))
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_default();
    let source_ip = kv
        .get("addr")
        .filter(|s| *s != "?" && *s != "-")
        .map(|s| clean_ip(s))
        .unwrap_or_default();
    let target = kv
        .get("name")
        .or_else(|| kv.get("cwd"))
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_default();
    let host = kv
        .get("node")
        .or_else(|| kv.get("hostname"))
        .filter(|s| *s != "?")
        .cloned()
        .unwrap_or_default();

    kv.insert(String::from("audit_type"), rec_type.clone());

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::LinuxSystem),
        channel: format!("linux-auditd/{rec_type}"),
        provider: String::from("auditd"),
        computer: host,
        actor,
        source_ip,
        process_name: exe,
        command_line,
        target_object: target,
        raw_excerpt: truncate_str(line, 1200),
        fields: kv,
        ..OnPremEvent::default()
    })
}

/// Parse Apache / Nginx Combined or Common HTTP access log lines.
/// Example: `198.51.100.7 - admin [15/Dec/2026:12:34:56 +0900] "POST /cmd.php?id=1 HTTP/1.1" 200 4096 "http://ref" "Mozilla/5.0"`
fn parse_apache_nginx_access_line(
    line: &str,
    source_file: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    let bracket_start = line.find('[')?;
    let bracket_end = line[bracket_start + 1..].find(']')? + bracket_start + 1;
    let after_bracket = line[bracket_end + 1..].trim_start();
    if !after_bracket.starts_with('"') {
        return None;
    }
    let req_end = after_bracket[1..].find('"')? + 1;
    let req_str = &after_bracket[1..req_end];
    let mut req_parts = req_str.split_whitespace();
    let method = req_parts.next()?;
    if !matches!(
        method,
        "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "OPTIONS" | "PATCH" | "CONNECT" | "TRACE"
            | "PROPFIND" | "MKCOL" | "RPC_IN_DATA" | "RPC_OUT_DATA"
    ) {
        return None;
    }
    let raw_target = req_parts.next().unwrap_or("/");
    let (uri, query) = match raw_target.split_once('?') {
        Some((u, q)) => (u.to_string(), q.to_string()),
        None => (raw_target.to_string(), String::new()),
    };

    let prefix_tokens: Vec<&str> = line[..bracket_start].split_whitespace().collect();
    if prefix_tokens.is_empty() {
        return None;
    }
    let client_ip = clean_ip(prefix_tokens[0]);
    let actor = prefix_tokens
        .get(2)
        .copied()
        .filter(|u| *u != "-")
        .unwrap_or("")
        .to_string();

    let ts_raw = &line[bracket_start + 1..bracket_end];
    let ts_ms = parse_clf_timestamp_ms(ts_raw).unwrap_or(0);

    let tail = after_bracket[req_end + 1..].trim_start();
    let mut tail_parts = tail.split_whitespace();
    let status = tail_parts.next().and_then(|s| s.parse::<u16>().ok());
    let sc_bytes = tail_parts.next().and_then(|s| s.parse::<u64>().ok());

    // Extract optional quoted referer & user-agent
    let mut quoted: Vec<&str> = Vec::new();
    let mut rest = tail;
    while let Some(q1) = rest.find('"') {
        let after = &rest[q1 + 1..];
        if let Some(q2) = after.find('"') {
            quoted.push(&after[..q2]);
            rest = &after[q2 + 1..];
        } else {
            break;
        }
    }
    let referer = quoted
        .first()
        .copied()
        .filter(|s| *s != "-")
        .unwrap_or("")
        .to_string();
    let user_agent = quoted
        .get(1)
        .copied()
        .filter(|s| *s != "-")
        .unwrap_or("")
        .to_string();

    let mut extra = BTreeMap::new();
    if !referer.is_empty() {
        extra.insert(String::from("referer"), referer);
    }

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::IisW3c),
        channel: String::from("Apache/Nginx"),
        provider: String::from("WebAccess"),
        actor,
        source_ip: client_ip,
        http_method: method.to_string(),
        http_uri: uri,
        http_query: query,
        http_status: status,
        user_agent,
        sc_bytes,
        raw_excerpt: truncate_str(line, 1200),
        fields: extra,
        ..OnPremEvent::default()
    })
}

/// Parse MSSQL, PostgreSQL, MySQL/MariaDB, Oracle, Redis, MongoDB, Elasticsearch logs.
fn parse_db_audit_or_error_line(
    line: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    let low = line.to_ascii_lowercase();
    let is_db_hint = filename_hint.contains("sql")
        || filename_hint.contains("postgres")
        || filename_hint.contains("mysql")
        || filename_hint.contains("maria")
        || filename_hint.contains("oracle")
        || filename_hint.contains("redis")
        || filename_hint.contains("mongo")
        || filename_hint.contains("elastic")
        || filename_hint.contains("errorlog");

    let is_db_sig = low.contains("login failed for user")
        || fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::contains_any_digest(
            &low,
            &[
                fdai_domain_core::indicator_digest!("xp_cmdshell"),
                fdai_domain_core::indicator_digest!("sp_oacreate"),
            ],
        )
        || low.contains("xp_dirtree")
        || low.contains("alter server audit")
        || low.contains("from program")
        || low.contains("into outfile")
        || low.contains("into dumpfile")
        || low.contains("as sysdba")
        || low.contains("dbms_scheduler")
        || low.contains("slaveof ")
        || low.contains("replicaof ")
        || low.contains("config set dir")
        || low.contains("module load")
        || low.contains("pg_hba.conf")
        || low.contains("alter role")
        || low.contains("access denied for user")
        || low.contains("openquery(")
        || (is_db_hint && (low.contains("statement:") || low.contains("error:") || low.contains("fatal:") || low.contains("logon") || low.contains("spid")));

    if !is_db_sig {
        return None;
    }

    let ts_ms = extract_fast_timestamp_ms(line).unwrap_or(0);
    let source_ip = extract_first_ipv4(line).unwrap_or_default();
    let actor = extract_quoted_after(&low, line, "for user ")
        .or_else(|| extract_quoted_after(&low, line, "user="))
        .unwrap_or_default();

    let engine = if low.contains("postgres") || low.contains("pg_hba") || low.contains("from program") {
        "PostgreSQL"
    } else if low.contains("mysql") || low.contains("mariadb") || low.contains("into outfile") {
        "MySQL/MariaDB"
    } else if low.contains("sysdba") || low.contains("dbms_scheduler") || low.contains("tns-") {
        "OracleDB"
    } else if low.contains("slaveof") || low.contains("replicaof") || low.contains("redis") {
        "Redis"
    } else if low.contains("mongo") {
        "MongoDB"
    } else if low.contains("elastic") {
        "Elasticsearch"
    } else {
        "MSSQL"
    };

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::DatabaseAudit),
        channel: format!("DB-{engine}"),
        provider: engine.to_string(),
        actor,
        source_ip,
        command_line: truncate_str(line, 1200),
        raw_excerpt: truncate_str(line, 1200),
        ..OnPremEvent::default()
    })
}

/// Parse Windows DNS Server Debug / Analytical query lines.
/// Example: `12/15/2026 02:14:01 AM 0A1C PACKET  00000123 UDP Rcv 10.0.0.55 ... Q [0001 D   NOERROR] TXT (12)a9f8e7d6c5b4(4)evil(3)com(0)`
fn parse_dns_debug_line(
    line: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    let is_dns = filename_hint.contains("dns")
        || (line.contains("PACKET") && (line.contains("UDP Rcv") || line.contains("TCP Rcv")));
    if !is_dns || !(line.contains("Rcv ") || line.contains("Snd ") || line.contains("QUERY")) {
        return None;
    }
    let ts_ms = extract_fast_timestamp_ms(line).unwrap_or(0);
    let source_ip = extract_first_ipv4(line).unwrap_or_default();
    let domain_query = decode_dns_wire_labels(line).unwrap_or_default();
    let mut extra = BTreeMap::new();
    if !domain_query.is_empty() {
        extra.insert(String::from("dns_query"), domain_query.clone());
    }
    for qtype in ["TXT", "NULL", "CNAME", "AAAA", "MX", "SRV", "ANY"] {
        if line.contains(&format!("] {qtype} ")) || line.contains(&format!(" {qtype} (")) {
            extra.insert(String::from("dns_qtype"), qtype.to_string());
            break;
        }
    }
    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::EdgeNetworkVpn),
        channel: String::from("DNS-Debug"),
        provider: String::from("Windows-DNS-Server"),
        source_ip,
        target_object: domain_query,
        raw_excerpt: truncate_str(line, 1200),
        fields: extra,
        ..OnPremEvent::default()
    })
}

/// Parse RFC 3164 / RFC 5424 Syslog covering Linux `auth.log`/`secure`/`cron`/`syslog`,
/// VMware ESXi (`vobd`/`hostd`/`shell.log`), VPN/Firewall appliances, and BMC/IPMI.
fn parse_syslog_or_linux_line(
    line: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    let stripped = if line.starts_with('<') {
        line.find('>').map_or(line, |i| &line[i + 1..]).trim_start()
    } else {
        line
    };

    // Match either RFC 5424 (`2026-12-15T... host app[pid]: msg`) or RFC 3164 (`Dec 15 02:14:01 host app[pid]: msg`)
    let (ts_ms, host, app, msg) = if let Some(parsed) = parse_rfc5424_prefix(stripped) {
        parsed
    } else {
        parse_rfc3164_prefix(stripped)?
    };

    let app_low = app.to_ascii_lowercase();
    let msg_low = msg.to_ascii_lowercase();

    let domain = if app_low.contains("hostd")
        || app_low.contains("vobd")
        || app_low.contains("vpxa")
        || app_low.contains("esx")
        || filename_hint.contains("vobd")
        || filename_hint.contains("hostd")
        || msg_low.contains("esxcli")
        || msg_low.contains("vim-cmd")
        || msg_low.contains("veeam")
        || msg_low.contains("commvault")
        || msg_low.contains("rubrik")
        || msg_low.contains("idrac")
        || msg_low.contains("ipmi")
        || msg_low.contains("ilo")
    {
        LogDomain::VirtualizationBackup
    } else if app_low.contains("forti")
        || app_low.contains("pan")
        || app_low.contains("asa")
        || app_low.contains("vpn")
        || app_low.contains("radius")
        || app_low.contains("ivanti")
        || app_low.contains("citrix")
        || app_low.contains("sonicwall")
        || app_low.contains("checkpoint")
        || app_low.contains("juniper")
        || app_low.contains("f5")
        || app_low.contains("iptables")
        || app_low.contains("firewall")
        || app_low.contains("dhcpd")
    {
        LogDomain::EdgeNetworkVpn
    } else if app_low.contains("kube") || app_low.contains("docker") || app_low.contains("containerd") {
        LogDomain::ContainerCiCd
    } else {
        LogDomain::LinuxSystem
    };

    let source_ip = extract_ip_after_keyword(msg, &["from ", "rhost=", "src=", "srcip=", "client="])
        .or_else(|| extract_first_ipv4(msg))
        .unwrap_or_default();
    let actor = extract_linux_actor(msg, &app_low).unwrap_or_default();
    let cmd = extract_linux_command(msg).unwrap_or_default();

    let mut extra = BTreeMap::new();
    extra.insert(String::from("syslog_app"), app.clone());

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(domain),
        channel: format!("syslog/{app}"),
        provider: app,
        computer: host,
        actor,
        source_ip,
        command_line: cmd,
        target_object: truncate_str(msg, 240),
        raw_excerpt: truncate_str(line, 1200),
        fields: extra,
        ..OnPremEvent::default()
    })
}

/// Parse Windows Defender Firewall (`pfirewall.log`) space-delimited W3C lines:
/// `YYYY-MM-DD HH:MM:SS ACTION PROTOCOL SRC-IP DST-IP SRC-PORT DST-PORT SIZE ...`
fn parse_windows_firewall_line(
    line: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if line.starts_with('#') {
        return None;
    }
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 8 {
        return None;
    }
    let action = parts[2];
    let proto = parts[3];
    if !matches!(action, "ALLOW" | "DROP" | "OPEN" | "CLOSE" | "INFO-EVENTS-LOST")
        || !matches!(proto, "TCP" | "UDP" | "ICMP" | "ICMPv6" | "2" | "6" | "17")
    {
        return None;
    }
    let ts_candidate = format!("{} {}", parts[0], parts[1]);
    let ts_ms = parse_flexible_timestamp_ms(&ts_candidate).unwrap_or(0);
    if ts_ms == 0 && !filename_hint.contains("firewall") {
        return None;
    }
    let src_ip = clean_ip(parts[4]);
    let dst_ip = clean_ip(parts[5]);
    let src_port = parts[6];
    let dst_port = parts[7];

    let mut extra = BTreeMap::new();
    extra.insert(String::from("action"), action.to_string());
    extra.insert(String::from("protocol"), proto.to_string());
    extra.insert(String::from("dst_ip"), dst_ip.clone());
    extra.insert(String::from("src_port"), src_port.to_string());
    extra.insert(String::from("dst_port"), dst_port.to_string());
    extra.insert(String::from("dpt"), dst_port.to_string());

    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::EdgeNetworkVpn),
        channel: String::from("Windows-Firewall"),
        provider: String::from("Windows-Defender-Firewall"),
        source_ip: src_ip,
        target_object: format!("{dst_ip}:{dst_port}/{proto} ({action})"),
        raw_excerpt: truncate_str(line, 1200),
        fields: extra,
        ..OnPremEvent::default()
    })
}

/// Parse Windows PowerShell `ConsoleHost_history.txt` and `PowerShell_transcript*.txt` artifacts
/// so every recorded interactive command passes through PowerShell & FDAI 241-rule detection.
fn parse_powershell_history_line(
    line: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    let is_ps_hist = filename_hint.contains("consolehost_history")
        || filename_hint.contains("psreadline")
        || filename_hint.contains("powershell_transcript")
        || filename_hint.contains("ps_history");
    if !is_ps_hist {
        return None;
    }
    if line.starts_with('*') && line.ends_with('*') {
        return None;
    }
    let actor = filename_hint
        .split("_consolehost_history")
        .next()
        .filter(|s| !s.is_empty() && !s.contains('/') && !s.contains('\\'))
        .unwrap_or("")
        .to_string();
    let ts_ms = extract_fast_timestamp_ms(line).unwrap_or(0);
    Some(OnPremEvent {
        timestamp_ms: ts_ms,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::WindowsEvent),
        channel: String::from("PowerShell-History"),
        provider: String::from("PSReadLine"),
        event_id: Some(4104),
        actor,
        process_name: String::from("powershell.exe"),
        command_line: truncate_str(line, 2000),
        raw_excerpt: truncate_str(line, 1200),
        ..OnPremEvent::default()
    })
}

/// Parse point-in-time `netstat -ano` triage snapshots to spot suspicious C2 ports / listeners.
fn parse_netstat_snapshot_line(
    line: &str,
    source_file: &str,
    filename_hint: &str,
    line_no: u64,
) -> Option<OnPremEvent> {
    if !filename_hint.contains("netstat") {
        return None;
    }
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let proto = parts[0];
    if !matches!(proto, "TCP" | "UDP") {
        return None;
    }
    let local_ep = parts[1];
    let remote_ep = parts[2];
    let (state, pid) = if parts.len() >= 5 {
        (parts[3], parts[4])
    } else {
        ("STATELESS", parts[3])
    };
    let (remote_ip, remote_port) = remote_ep
        .rsplit_once(':')
        .map(|(ip, p)| (clean_ip(ip), p))
        .unwrap_or_else(|| (clean_ip(remote_ep), "0"));

    let mut extra = BTreeMap::new();
    extra.insert(String::from("protocol"), proto.to_string());
    extra.insert(String::from("local_endpoint"), local_ep.to_string());
    extra.insert(String::from("dst_port"), remote_port.to_string());
    extra.insert(String::from("dpt"), remote_port.to_string());
    extra.insert(String::from("state"), state.to_string());
    extra.insert(String::from("pid"), pid.to_string());

    Some(OnPremEvent {
        timestamp_ms: 0,
        source_file: source_file.to_string(),
        source_pointer: format!("line:{line_no}"),
        domain: Some(LogDomain::EdgeNetworkVpn),
        channel: String::from("Netstat-Snapshot"),
        provider: String::from("netstat"),
        source_ip: remote_ip,
        target_object: format!("{local_ep} -> {remote_ep} [{state}] PID={pid}"),
        raw_excerpt: truncate_str(line, 1200),
        fields: extra,
        ..OnPremEvent::default()
    })
}

// =============================================================================
// PowerShell / Web Base64 + UTF-16LE + Gzip Automatic Deobfuscation (`GAP-115`)
// =============================================================================

/// Extract and decode Base64 (UTF-16LE PowerShell `-enc`, UTF-8, and Gzip-compressed Base64)
/// payloads from command lines, PowerShell script blocks, or web queries so obfuscated C2/Mimikatz
/// payloads are re-scanned deterministically by all 241 FDAI signatures and on-prem detectors.
#[must_use]
pub fn decode_obfuscated_payloads(text: &str) -> Vec<String> {
    if text.len() < 24 {
        return Vec::new();
    }
    let low = text.to_ascii_lowercase();
    let has_b64_cue = low.contains("-enc")
        || low.contains("-e ")
        || low.contains("encodedcommand")
        || low.contains("base64")
        || low.contains("gzipstream");
    if !has_b64_cue {
        return Vec::new();
    }

    let mut decoded_results: Vec<String> = Vec::new();
    for token in extract_base64_candidates(text) {
        if decoded_results.len() >= 4 {
            break;
        }
        let Some(raw) = decode_base64_bytes(token) else {
            continue;
        };
        if raw.len() < 6 {
            continue;
        }
        // Try Gzip decompression if magic header 0x1F 0x8B is present
        if raw.len() >= 10 && raw[0] == 0x1f && raw[1] == 0x8b {
            let mut gz = GzDecoder::new(&raw[..]);
            let mut buf = Vec::new();
            let mut limited = (&mut gz).take(64 * 1024);
            if limited.read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                if let Some(s) = bytes_to_readable_text(&buf) {
                    decoded_results.push(s);
                    continue;
                }
            }
        }
        if let Some(s) = bytes_to_readable_text(&raw) {
            decoded_results.push(s);
        }
    }
    decoded_results
}

fn extract_base64_candidates(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && !is_b64_char(bytes[i]) {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && is_b64_char(bytes[i]) {
            i += 1;
        }
        let len = i - start;
        if (24..=16_384).contains(&len) {
            let slice = &text[start..i];
            // Skip plain hex strings or single-case English paths
            let has_upper = slice.bytes().any(|b| b.is_ascii_uppercase());
            let has_lower = slice.bytes().any(|b| b.is_ascii_lowercase());
            let has_digit_or_sym = slice
                .bytes()
                .any(|b| b.is_ascii_digit() || b == b'+' || b == b'/' || b == b'=');
            if has_upper && (has_lower || has_digit_or_sym) {
                out.push(slice);
                if out.len() >= 6 {
                    break;
                }
            }
        }
    }
    out
}

#[inline]
const fn is_b64_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=' || b == b'-' || b == b'_'
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Pure-Rust zero-dependency Base64 decoder (standard + URL-safe, lenient padding).
#[must_use]
pub fn decode_base64_bytes(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() < 4 {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let mut buf = [0u8; 4];
    let mut n = 0usize;
    let mut pad = 0usize;
    for &b in &clean {
        if b == b'=' {
            pad += 1;
            buf[n] = 0;
            n += 1;
        } else {
            let v = b64_val(b)?;
            if pad > 0 {
                return None;
            }
            buf[n] = v;
            n += 1;
        }
        if n == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad == 0 {
                out.push((buf[2] << 6) | buf[3]);
            }
            n = 0;
            pad = 0;
        }
    }
    if n >= 2 {
        out.push((buf[0] << 2) | (buf[1] >> 4));
        if n == 3 {
            out.push((buf[1] << 4) | (buf[2] >> 2));
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn bytes_to_readable_text(raw: &[u8]) -> Option<String> {
    // Detect PowerShell UTF-16LE (high ratio of 0x00 in odd byte positions)
    if raw.len() >= 8 && raw.len().is_multiple_of(2) {
        let pairs = raw.len() / 2;
        let (chunks, _) = raw.as_chunks::<2>();
        let zero_hi = chunks
            .iter()
            .filter(|c| c[1] == 0 && (c[0].is_ascii_graphic() || c[0].is_ascii_whitespace()))
            .count();
        if zero_hi * 10 >= pairs * 7 {
            let units: Vec<u16> = chunks
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let s = String::from_utf16_lossy(&units);
            let trimmed = s.trim();
            if trimmed.len() >= 6 {
                return Some(truncate_str(trimmed, 4096));
            }
        }
    }
    // Otherwise check UTF-8 / ASCII printability
    let printable = raw
        .iter()
        .filter(|&&b| b.is_ascii_graphic() || b.is_ascii_whitespace())
        .count();
    if printable * 10 >= raw.len() * 8 {
        let s = String::from_utf8_lossy(raw);
        let trimmed = s.trim();
        if trimmed.len() >= 6 {
            return Some(truncate_str(trimmed, 4096));
        }
    }
    None
}

// =============================================================================
// Internal Parsing Helpers
// =============================================================================

fn parse_kv_pairs(s: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && map.len() < 48 {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' || i == k_start {
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        let key = &s[k_start..i];
        i += 1; // skip '='
        let val = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let v = &s[v_start..i];
            if i < bytes.len() {
                i += 1;
            }
            v
        } else {
            let v_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &s[v_start..i]
        };
        if !key.is_empty() && !val.is_empty() {
            map.insert(key.to_string(), val.to_string());
        }
    }
    map
}

fn parse_epoch_or_ts_ms(s: &str) -> Option<i64> {
    let t = s.trim();
    if let Ok(num) = t.parse::<i64>() {
        if num > 1_000_000_000_000 {
            return Some(num);
        }
        if num > 1_000_000_000 {
            return Some(num.saturating_mul(1000));
        }
    }
    parse_flexible_timestamp_ms(t)
}

fn extract_audit_epoch_ms(line: &str) -> Option<i64> {
    let start = line.find("audit(")? + 6;
    let rest = &line[start..];
    let end = rest.find(':')?;
    let sec_str = &rest[..end];
    if let Some((sec, frac)) = sec_str.split_once('.') {
        let s = sec.parse::<i64>().ok()?;
        let ms = frac.get(..3).unwrap_or(frac).parse::<i64>().unwrap_or(0);
        Some(s.saturating_mul(1000).saturating_add(ms))
    } else {
        sec_str.parse::<i64>().ok().map(|s| s.saturating_mul(1000))
    }
}

fn decode_audit_hex_string(raw: &str) -> String {
    let s = raw.trim().trim_matches('"');
    if s.len() >= 4 && s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut bytes = Vec::with_capacity(s.len() / 2);
        let b = s.as_bytes();
        let mut i = 0;
        while i + 1 < b.len() {
            if let Ok(val) = u8::from_str_radix(&s[i..i + 2], 16) {
                bytes.push(if val == 0 { b' ' } else { val });
            }
            i += 2;
        }
        return String::from_utf8_lossy(&bytes).trim().to_string();
    }
    s.to_string()
}

fn parse_clf_timestamp_ms(s: &str) -> Option<i64> {
    // e.g. `15/Dec/2026:12:34:56 +0900`
    let (dt, tz_part) = s.split_once(' ').unwrap_or((s, "+0000"));
    let mut parts = dt.splitn(4, [':', '/']);
    let day = parts.next()?.parse::<u32>().ok()?;
    let mon = month_abbrev_to_num(parts.next()?)?;
    let year = parts.next()?.parse::<i32>().ok()?;
    let time = parts.next()?;
    let iso = format!("{year:04}-{mon:02}-{day:02}T{time}");
    let base = parse_flexible_timestamp_ms(&iso)?;
    let tz = tz_part.trim();
    if tz.len() == 5 && (tz.starts_with('+') || tz.starts_with('-')) {
        let sign = if tz.starts_with('-') { -1i64 } else { 1i64 };
        let hh = tz[1..3].parse::<i64>().unwrap_or(0);
        let mm = tz[3..5].parse::<i64>().unwrap_or(0);
        let offset_ms = sign * (hh * 60 + mm) * 60_000;
        return Some(base.saturating_sub(offset_ms));
    }
    Some(base)
}

fn parse_rfc5424_prefix(line: &str) -> Option<(i64, String, String, &str)> {
    // Optional version prefix `1 ` before ISO timestamp
    let s = line
        .strip_prefix("1 ")
        .or_else(|| line.strip_prefix("1\t"))
        .unwrap_or(line);
    if s.len() < 24 || !s.as_bytes()[0..4].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut toks = s.splitn(4, ' ');
    let ts_tok = toks.next()?;
    let ts_ms = parse_flexible_timestamp_ms(ts_tok)?;
    let host = toks.next()?.to_string();
    let app_raw = toks.next()?;
    let rest = toks.next().unwrap_or("");
    let app = app_raw
        .trim_end_matches(':')
        .split('[')
        .next()
        .unwrap_or(app_raw)
        .to_string();
    Some((ts_ms, host, app, rest))
}

fn parse_rfc3164_prefix(line: &str) -> Option<(i64, String, String, &str)> {
    // Example: `Dec 15 02:14:01 web01 sshd[1234]: Failed password for root from 203.0.113.5 port 55221 ssh2`
    if line.len() < 20 {
        return None;
    }
    let mon = month_abbrev_to_num(line.get(..3)?)?;
    if line.as_bytes().get(3) != Some(&b' ') {
        return None;
    }
    let after_mon = line[4..].trim_start();
    let mut toks = after_mon.splitn(4, ' ');
    let day = toks.next()?.parse::<u32>().ok()?;
    let time_str = toks.next()?;
    if !time_str.contains(':') {
        return None;
    }
    let host = toks.next()?.to_string();
    let tail = toks.next()?;
    let (app_part, msg) = tail.split_once(':')?;
    let app = app_part
        .trim()
        .split('[')
        .next()
        .unwrap_or(app_part.trim())
        .to_string();
    // Use current year (2026) when RFC 3164 omits year
    let iso = format!("2026-{mon:02}-{day:02}T{time_str}Z");
    let ts_ms = parse_flexible_timestamp_ms(&iso).unwrap_or(0);
    Some((ts_ms, host, app, msg.trim()))
}

fn month_abbrev_to_num(m: &str) -> Option<u32> {
    match m {
        "Jan" | "JAN" => Some(1),
        "Feb" | "FEB" => Some(2),
        "Mar" | "MAR" => Some(3),
        "Apr" | "APR" => Some(4),
        "May" | "MAY" => Some(5),
        "Jun" | "JUN" => Some(6),
        "Jul" | "JUL" => Some(7),
        "Aug" | "AUG" => Some(8),
        "Sep" | "SEP" => Some(9),
        "Oct" | "OCT" => Some(10),
        "Nov" | "NOV" => Some(11),
        "Dec" | "DEC" => Some(12),
        _ => None,
    }
}

fn extract_ip_after_keyword(msg: &str, keys: &[&str]) -> Option<String> {
    let low = msg.to_ascii_lowercase();
    for k in keys {
        if let Some(pos) = low.find(k) {
            let after = &msg[pos + k.len()..];
            let tok = after
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '\'' | '"'))
                .next()
                .unwrap_or("");
            let ip = clean_ip(tok);
            if ip.contains('.') || ip.contains(':') {
                return Some(ip);
            }
        }
    }
    None
}

fn extract_first_ipv4(text: &str) -> Option<String> {
    for tok in text.split(|c: char| {
        c.is_whitespace() || matches!(c, '[' | ']' | '(' | ')' | ',' | ';' | '\'' | '"' | '<' | '>')
    }) {
        let stripped = tok
            .trim_start_matches("ip=")
            .trim_start_matches("src=")
            .trim_start_matches("addr=");
        let cand = clean_ip(stripped);
        let parts: Vec<&str> = cand.split('.').collect();
        if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.parse::<u8>().is_ok()) {
            return Some(cand);
        }
    }
    None
}

fn extract_linux_actor(msg: &str, app_low: &str) -> Option<String> {
    let low = msg.to_ascii_lowercase();
    if app_low == "sudo" {
        // Format: `alice : TTY=pts/0 ; PWD=/root ; USER=root ; COMMAND=/bin/bash`
        if let Some((user_part, _)) = msg.split_once(" : ") {
            let u = user_part.trim();
            if !u.is_empty() && !u.contains(' ') {
                return Some(u.to_string());
            }
        }
    }
    for cue in ["for invalid user ", "for user ", "for ", "user=", "acct="] {
        if let Some(pos) = low.find(cue) {
            let rest = &msg[pos + cue.len()..];
            let tok = rest
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '\'' | '"' | '(' | ')'))
                .next()
                .unwrap_or("");
            if !tok.is_empty() && tok != "from" && tok != "port" {
                return Some(tok.to_string());
            }
        }
    }
    None
}

fn extract_linux_command(msg: &str) -> Option<String> {
    if let Some(pos) = msg.find("COMMAND=") {
        return Some(msg[pos + 8..].trim().to_string());
    }
    if let Some(pos) = msg.find("CMD (") {
        let rest = &msg[pos + 5..];
        if let Some(end) = rest.rfind(')') {
            return Some(rest[..end].trim().to_string());
        }
    }
    None
}

fn extract_quoted_after(low: &str, orig: &str, marker: &str) -> Option<String> {
    let pos = low.find(marker)?;
    let rest = orig.get(pos + marker.len()..)?.trim_start();
    if let Some(stripped) = rest.strip_prefix('\'') {
        let end = stripped.find('\'')?;
        return Some(stripped[..end].to_string());
    }
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        return Some(stripped[..end].to_string());
    }
    let tok = rest.split_whitespace().next()?;
    Some(tok.trim_end_matches([',', ';', '.']).to_string())
}

fn decode_dns_wire_labels(line: &str) -> Option<String> {
    // Windows DNS debug format: `(12)a9f8e7d6c5b4(4)evil(3)com(0)`
    let start = line.find('(')?;
    let tail = &line[start..];
    let mut labels = Vec::new();
    let mut rest = tail;
    while let Some(after_open) = rest.strip_prefix('(') {
        let Some((len_str, after_close)) = after_open.split_once(')') else {
            break;
        };
        let Ok(len) = len_str.parse::<usize>() else {
            break;
        };
        if len == 0 {
            break;
        }
        if after_close.len() < len {
            break;
        }
        labels.push(&after_close[..len]);
        rest = &after_close[len..];
    }
    if labels.len() >= 2 {
        Some(labels.join("."))
    } else {
        None
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}
