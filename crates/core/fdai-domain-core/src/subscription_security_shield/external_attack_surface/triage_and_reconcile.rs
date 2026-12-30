// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic EASM CSV/BYOK normalization, 12-domain attacker-ROI triage,
//! 4-state Outside-In vs Inside-Out Azure ARG reconciliation, perceptual visual
//! deduplication (`dhash64`), and independent containment effect verification.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::external_attack_surface::{
    AuthorizationScopePolicy, EasmDetectionDomain, EasmFindingTier, EasmProviderSource,
    EasmReconciliationState, EasmRoiAssessment, EasmTriageReport, EasmTriageSummary,
    ExternalEffectVerificationReceipt, ExternalSurfaceObservation, EASM_CONTRACT_SCHEMA_VERSION,
};
use serde_json::Value;

use super::scope_gate::validate_authorization_scope;
use crate::subscription_security_shield::entra_signin_detector::parse_rfc4180_csv_row;

pub const MAX_EASM_CSV_ROWS: usize = 250_000;

/// Inside-Out Azure ARG authoritative inventory snapshot for 4-state reconciliation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AzureInsideOutInventory {
    pub managed_public_ips: BTreeSet<String>,
    pub managed_fqdns: BTreeSet<String>,
    pub managed_domains: BTreeSet<String>,
    pub expected_open_ports_by_ip: BTreeMap<String, BTreeSet<u16>>,
}

/// Reference to a captured visual screenshot for perceptual dHash deduplication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisualCaptureRef {
    pub observation_id: String,
    pub host: String,
    pub dhash_64: u64,
}

/// Deduplicated cluster of visually similar pages (e.g., identical default/login templates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisualClusterGroup {
    pub representative_id: String,
    pub representative_dhash: u64,
    pub member_observation_ids: Vec<String>,
}

/// Detects whether tabular CSV/XLSX headers correspond to an EASM external inventory export
/// (Defender EASM, Censys ASM, Shodan, Criminal IP, or generic host/IP/port/URL asset exports).
#[must_use]
pub fn is_easm_inventory_headers(headers: &[String]) -> bool {
    let norm: Vec<String> = headers
        .iter()
        .map(|h| {
            h.trim()
                .trim_start_matches('\u{feff}')
                .to_ascii_lowercase()
                .replace([' ', '-'], "_")
        })
        .collect();

    let has_target = norm.iter().any(|h| {
        matches!(
            h.as_str(),
            "host"
                | "hostname"
                | "domain"
                | "fqdn"
                | "asset"
                | "asset_name"
                | "url"
                | "endpoint"
                | "ip"
                | "ip_address"
                | "ipaddress"
                | "target"
        )
    });
    let has_surface_signal = norm.iter().any(|h| {
        matches!(
            h.as_str(),
            "port"
                | "ports"
                | "open_ports"
                | "service"
                | "protocol"
                | "http_status"
                | "status_code"
                | "title"
                | "page_title"
                | "banner"
                | "server"
                | "cve"
                | "cves"
                | "kev"
                | "tls_version"
                | "ssl_version"
                | "asset_type"
                | "easm_state"
                | "open_port"
        )
    });
    let is_identity_log = norm.iter().any(|h| {
        matches!(
            h.as_str(),
            "userprincipalname"
                | "user_principal_name"
                | "resulttype"
                | "conditionalaccessstatus"
                | "auditdata"
                | "recordtype"
        )
    });
    has_target && has_surface_signal && !is_identity_log
}

fn find_col(headers: &[String], candidates: &[&str]) -> Option<usize> {
    for (idx, h) in headers.iter().enumerate() {
        let key = h
            .trim()
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase()
            .replace([' ', '-'], "_");
        if candidates.iter().any(|c| *c == key) {
            return Some(idx);
        }
    }
    None
}

fn extract_cve_ids(raw: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for tok in raw.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        let up = tok.to_ascii_uppercase();
        if up.starts_with("CVE-") && up.len() >= 13 {
            let parts: Vec<&str> = up.split('-').collect();
            if parts.len() == 3
                && parts[1].len() == 4
                && parts[1].bytes().all(|b| b.is_ascii_digit())
                && parts[2].len() >= 4
                && parts[2].bytes().all(|b| b.is_ascii_digit())
            {
                out.insert(up);
            }
        }
    }
    out.into_iter().collect()
}

fn parse_bool_flag(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "y" | "kev" | "eol"
    )
}

fn extract_host_from_url(url: &str) -> String {
    let s = url.trim();
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let no_creds = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(v6) = no_creds.strip_prefix('[') {
        v6.split(']').next().unwrap_or("").to_ascii_lowercase()
    } else {
        no_creds.split(':').next().unwrap_or("").to_ascii_lowercase()
    }
}

/// Parses an EASM inventory CSV (bounded to `MAX_EASM_CSV_ROWS`) into normalized
/// `ExternalSurfaceObservation` records.
#[must_use]
pub fn parse_easm_inventory_csv(csv_text: &str, observed_at_ms: i64) -> Vec<ExternalSurfaceObservation> {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Vec::new();
    };
    let headers = parse_rfc4180_csv_row(header_line);
    if headers.is_empty() {
        return Vec::new();
    }

    let c_host = find_col(&headers, &["host", "hostname", "domain", "fqdn", "asset", "asset_name", "target"]);
    let c_ip = find_col(&headers, &["ip", "ip_address", "ipaddress", "ipv4"]);
    let c_port = find_col(&headers, &["port", "open_port", "ports", "open_ports"]);
    let c_proto = find_col(&headers, &["protocol", "service", "scheme"]);
    let c_url = find_col(&headers, &["url", "endpoint", "uri"]);
    let c_status = find_col(&headers, &["http_status", "status_code", "status"]);
    let c_title = find_col(&headers, &["page_title", "title", "html_title"]);
    let c_banner = find_col(&headers, &["server_banner", "banner", "server", "product", "software"]);
    let c_tls = find_col(&headers, &["tls_version", "ssl_version", "tls"]);
    let c_cert = find_col(&headers, &["cert_days_remaining", "ssl_days_left", "cert_days"]);
    let c_cve = find_col(&headers, &["cve", "cves", "cve_ids", "vulnerabilities"]);
    let c_kev = find_col(&headers, &["kev", "kev_listed", "cisa_kev"]);
    let c_eol = find_col(&headers, &["eol", "eol_product", "end_of_life"]);
    let c_tags = find_col(&headers, &["tags", "labels", "category", "asset_type", "findings"]);
    let c_headers = find_col(&headers, &["missing_security_headers", "missing_headers"]);
    let c_res = find_col(&headers, &["azure_resource_id", "resource_id"]);
    let c_sub = find_col(&headers, &["subscription_id"]);

    let cell = |row: &[String], idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };

    let mut out = Vec::new();
    for (row_idx, line) in lines.take(MAX_EASM_CSV_ROWS).enumerate() {
        let row = parse_rfc4180_csv_row(line);
        if row.is_empty() {
            continue;
        }
        let url = cell(&row, c_url);
        let mut host = cell(&row, c_host).to_ascii_lowercase();
        if host.is_empty() && !url.is_empty() {
            host = extract_host_from_url(&url);
        }
        let ip = cell(&row, c_ip);
        if host.is_empty() && ip.is_empty() && url.is_empty() {
            continue;
        }
        let port_raw = cell(&row, c_port);
        let mut parsed_ports: Vec<u16> = Vec::new();
        for tok in port_raw.split([',', ';', ' ', '/', '|']) {
            if let Ok(p) = tok.trim().parse::<u16>() {
                if !parsed_ports.contains(&p) {
                    parsed_ports.push(p);
                    if parsed_ports.len() >= 32 {
                        break;
                    }
                }
            }
        }
        if parsed_ports.is_empty() {
            parsed_ports.push(if url.starts_with("https://") {
                443
            } else if url.starts_with("http://") {
                80
            } else {
                0
            });
        }
        let raw_proto = cell(&row, c_proto).to_ascii_lowercase();
        let http_status = cell(&row, c_status).parse::<u16>().ok();
        let cert_days_remaining = cell(&row, c_cert).parse::<i32>().ok();
        let cve_raw = cell(&row, c_cve);
        let tags_raw = cell(&row, c_tags);
        let mut cve_ids = extract_cve_ids(&cve_raw);
        if cve_ids.is_empty() {
            cve_ids = extract_cve_ids(&tags_raw);
        }
        let kev_listed = parse_bool_flag(&cell(&row, c_kev))
            || tags_raw.to_ascii_lowercase().contains("kev");
        let eol_product = parse_bool_flag(&cell(&row, c_eol))
            || tags_raw.to_ascii_lowercase().contains("eol");
        let tags: Vec<String> = tags_raw
            .split([',', ';', '|'])
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let missing_security_headers: Vec<String> = cell(&row, c_headers)
            .split([',', ';', '|'])
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let azure_resource_id = {
            let v = cell(&row, c_res);
            (!v.is_empty()).then_some(v)
        };
        let subscription_id = {
            let v = cell(&row, c_sub);
            (!v.is_empty()).then_some(v)
        };
        let page_title = cell(&row, c_title);
        let server_banner = cell(&row, c_banner);
        let tls_version = cell(&row, c_tls);

        for (p_idx, port) in parsed_ports.into_iter().enumerate() {
            if out.len() >= MAX_EASM_CSV_ROWS {
                break;
            }
            let protocol = if !raw_proto.is_empty() && p_idx == 0 {
                raw_proto.clone()
            } else if port == 443 || (port == 0 && url.starts_with("https://")) {
                String::from("https")
            } else if port == 80 || (port == 0 && url.starts_with("http://")) {
                String::from("http")
            } else {
                String::from("tcp")
            };
            let normalized_url = if !url.is_empty() && p_idx == 0 {
                url.clone()
            } else if matches!(protocol.as_str(), "http" | "https") && !host.is_empty() {
                if (protocol == "https" && port == 443) || (protocol == "http" && port == 80) || port == 0 {
                    format!("{protocol}://{host}")
                } else {
                    format!("{protocol}://{host}:{port}")
                }
            } else {
                String::new()
            };
            let obs_id = if p_idx == 0 {
                format!("easm-csv-{}", row_idx + 1)
            } else {
                format!("easm-csv-{}-p{port}", row_idx + 1)
            };
            out.push(ExternalSurfaceObservation {
                observation_id: obs_id,
                source: EasmProviderSource::CsvAttachment,
                host: host.clone(),
                ip: ip.clone(),
                port,
                protocol,
                url: normalized_url,
                http_status: if p_idx == 0 { http_status } else { None },
                page_title: if p_idx == 0 { page_title.clone() } else { String::new() },
                server_banner: server_banner.clone(),
                tls_version: tls_version.clone(),
                cert_days_remaining,
                missing_security_headers: missing_security_headers.clone(),
                cve_ids: cve_ids.clone(),
                kev_listed,
                eol_product,
                tags: tags.clone(),
                observed_at_ms,
                azure_resource_id: azure_resource_id.clone(),
                subscription_id: subscription_id.clone(),
            });
        }
    }
    out
}

/// Normalizes a Tier-2 BYOK external EASM JSON object (Microsoft Defender EASM, Censys ASM,
/// Shodan, or Criminal IP) into canonical `ExternalSurfaceObservation` records.
#[must_use]
pub fn normalize_byok_easm_json(
    source: EasmProviderSource,
    payload: &Value,
    observed_at_ms: i64,
) -> Vec<ExternalSurfaceObservation> {
    let items: Vec<&Value> = if let Some(arr) = payload.as_array() {
        arr.iter().collect()
    } else if let Some(arr) = payload.get("value").and_then(Value::as_array) {
        arr.iter().collect()
    } else if let Some(arr) = payload.get("results").and_then(Value::as_array) {
        arr.iter().collect()
    } else if let Some(arr) = payload.get("matches").and_then(Value::as_array) {
        arr.iter().collect()
    } else if payload.is_object() {
        vec![payload]
    } else {
        Vec::new()
    };

    let get_str = |v: &Value, keys: &[&str]| -> String {
        for k in keys {
            if let Some(s) = v.get(*k).and_then(Value::as_str) {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
        String::new()
    };

    let mut out = Vec::new();
    for (idx, item) in items.into_iter().take(MAX_EASM_CSV_ROWS).enumerate() {
        let url = get_str(item, &["url", "endpoint", "uri"]);
        let mut host = get_str(item, &["host", "hostname", "name", "domain", "fqdn"]).to_ascii_lowercase();
        if host.is_empty() && !url.is_empty() {
            host = extract_host_from_url(&url);
        }
        let ip = get_str(item, &["ip", "ip_str", "ipAddress", "ip_address"]);
        if host.is_empty() && ip.is_empty() {
            continue;
        }
        let port = item
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or(0);
        let protocol = {
            let p = get_str(item, &["protocol", "transport", "service"]);
            if p.is_empty() { String::from("tcp") } else { p.to_ascii_lowercase() }
        };
        let http_status = item
            .get("http_status")
            .or_else(|| item.get("status_code"))
            .and_then(Value::as_u64)
            .and_then(|s| u16::try_from(s).ok());
        let page_title = get_str(item, &["page_title", "title"]);
        let server_banner = get_str(item, &["server_banner", "banner", "product", "server"]);
        let tls_version = get_str(item, &["tls_version", "ssl_version"]);
        let cert_days_remaining = item
            .get("cert_days_remaining")
            .and_then(Value::as_i64)
            .and_then(|d| i32::try_from(d).ok());

        let mut cve_set = BTreeSet::new();
        if let Some(arr) = item.get("cves").or_else(|| item.get("cve_ids")).and_then(Value::as_array) {
            for c in arr {
                if let Some(s) = c.as_str() {
                    for id in extract_cve_ids(s) {
                        cve_set.insert(id);
                    }
                }
            }
        }
        if let Some(obj) = item.get("vulns").and_then(Value::as_object) {
            for k in obj.keys() {
                for id in extract_cve_ids(k) {
                    cve_set.insert(id);
                }
            }
        }
        let kev_listed = item
            .get("kev_listed")
            .or_else(|| item.get("kev"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let eol_product = item
            .get("eol_product")
            .or_else(|| item.get("eol"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let tags: Vec<String> = item
            .get("tags")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        out.push(ExternalSurfaceObservation {
            observation_id: format!("byok-{}-{}", idx + 1, port),
            source,
            host,
            ip,
            port,
            protocol,
            url,
            http_status,
            page_title,
            server_banner,
            tls_version,
            cert_days_remaining,
            missing_security_headers: Vec::new(),
            cve_ids: cve_set.into_iter().collect(),
            kev_listed,
            eol_product,
            tags,
            observed_at_ms,
            azure_resource_id: item
                .get("azure_resource_id")
                .and_then(Value::as_str)
                .map(String::from),
            subscription_id: item
                .get("subscription_id")
                .and_then(Value::as_str)
                .map(String::from),
        });
    }
    out
}

/// Reconciles one Outside-In observation against Inside-Out Azure ARG inventory into the 4 canonical states.
#[must_use]
pub fn reconcile_observation_state(
    obs: &ExternalSurfaceObservation,
    inventory: &AzureInsideOutInventory,
) -> EasmReconciliationState {
    let ip_managed = !obs.ip.is_empty() && inventory.managed_public_ips.contains(obs.ip.trim());
    let host_low = obs.host.trim().trim_end_matches('.').to_ascii_lowercase();
    let fqdn_managed = !host_low.is_empty() && inventory.managed_fqdns.contains(&host_low);
    let owned_domain = !host_low.is_empty()
        && inventory.managed_domains.iter().any(|d| {
            let dl = d.trim().trim_end_matches('.').to_ascii_lowercase();
            host_low == dl
                || host_low
                    .strip_suffix(&dl)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        });

    if ip_managed || fqdn_managed || obs.azure_resource_id.is_some() {
        if let Some(expected_ports) = inventory.expected_open_ports_by_ip.get(obs.ip.trim()) {
            if obs.port != 0 && !expected_ports.contains(&obs.port) {
                return EasmReconciliationState::ManagedDrift;
            }
        }
        return EasmReconciliationState::ManagedConfirmed;
    }

    if owned_domain {
        EasmReconciliationState::UnmanagedShadowIt
    } else {
        EasmReconciliationState::ExternalThirdParty
    }
}

fn is_db_or_internal_port(port: u16) -> bool {
    matches!(
        port,
        1433 | 1521 | 2375 | 2376 | 3306 | 5432 | 5672 | 6379 | 9092 | 9200 | 9300 | 11211 | 27017
    )
}

fn is_remote_admin_port(port: u16) -> bool {
    matches!(port, 22 | 23 | 445 | 3389 | 5900 | 5985 | 5986)
}

fn is_iot_ot_port(port: u16) -> bool {
    matches!(port, 102 | 502 | 1883 | 8883 | 20000 | 47808)
}

fn has_ascii_word(hay: &str, token: &str) -> bool {
    let bytes = hay.as_bytes();
    let tlen = token.len();
    if tlen == 0 || bytes.len() < tlen {
        return false;
    }
    let mut start = 0_usize;
    while let Some(rel) = hay[start..].find(token) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after_idx = idx + tlen;
        let after_ok = after_idx == bytes.len() || !bytes[after_idx].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn has_path_segment(hay: &str, path_prefix: &str) -> bool {
    let bytes = hay.as_bytes();
    let plen = path_prefix.len();
    if plen == 0 || bytes.len() < plen {
        return false;
    }
    let mut start = 0_usize;
    while let Some(rel) = hay[start..].find(path_prefix) {
        let idx = start + rel;
        let after_idx = idx + plen;
        let after_ok = after_idx == bytes.len()
            || matches!(
                bytes[after_idx],
                b'/' | b'?' | b'#' | b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\'' | b')' | b',' | b';'
            );
        if after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn has_token_prefix(hay: &str, prefix: &str) -> bool {
    let bytes = hay.as_bytes();
    let plen = prefix.len();
    if plen == 0 || bytes.len() < plen {
        return false;
    }
    let mut start = 0_usize;
    while let Some(rel) = hay[start..].find(prefix) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        if before_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn looks_like_login_or_vpn(hay: &str) -> bool {
    let phrase_hit = [
        "fortinet",
        "fortigate",
        "globalprotect",
        "anyconnect",
        "ivanti",
        "pulse secure",
        "citrix",
        "netscaler",
        "sonicwall",
        "rdweb",
        "webmail",
        "admin login",
    ]
    .iter()
    .any(|kw| hay.contains(kw));
    if phrase_hit {
        return true;
    }
    if ["vpn", "sso"].iter().any(|w| has_ascii_word(hay, w)) {
        return true;
    }
    [
        "/remote/login",
        "/owa",
        "/ecp",
        "/adfs",
        "/login",
        "/signin",
        "/sign-in",
        "/auth",
    ]
    .iter()
    .any(|p| has_path_segment(hay, p))
}

fn looks_like_devops_or_default(hay: &str) -> bool {
    let phrase_hit = [
        "jenkins",
        "gitlab",
        "grafana",
        "kibana",
        "prometheus",
        "swagger",
        "openapi",
        "graphql",
        "actuator",
        "phpinfo",
        "welcome to nginx",
        "apache2 ubuntu default",
        "iis windows server",
        "tomcat",
        "/.git",
        "index of /",
    ]
    .iter()
    .any(|kw| hay.contains(kw));
    if phrase_hit {
        return true;
    }
    has_path_segment(hay, "/.env")
        || hay.contains("/.env.")
        || has_ascii_word(hay, "staging")
        || has_token_prefix(hay, "dev-")
        || has_token_prefix(hay, "test-")
}

fn looks_like_secret_leak(hay: &str) -> bool {
    has_path_segment(hay, "/.env")
        || hay.contains("/.env.")
        || [
            "/.git/config",
            "/.aws/credentials",
            "credentials.json",
            "credentials.yml",
            "credentials.yaml",
            "credentials.xml",
            "credentials.txt",
            "google_application_credentials",
            "exposed_credentials",
            "credentials_leak",
            "leaked credentials",
            "api_key",
            "aws_access_key",
            "id_rsa",
            "secret_leak",
        ]
        .iter()
        .any(|kw| hay.contains(kw))
}

fn looks_like_cloud_storage_exposure(hay: &str) -> bool {
    [
        ".blob.core.windows.net",
        ".file.core.windows.net",
        ".dfs.core.windows.net",
        ".s3.amazonaws.com",
        "storage.googleapis.com",
        "public_blob",
        "anonymous_container",
    ]
    .iter()
    .any(|kw| hay.contains(kw))
}

/// Evaluates external surface observations deterministically (T0/T1) across the 12-domain taxonomy,
/// computes attacker ROI scores, reconciles against Inside-Out Azure inventory, and enforces
/// Fail-Closed authorization scope gating.
#[must_use]
pub fn evaluate_external_surface_observations(
    observations: &[ExternalSurfaceObservation],
    inventory: &AzureInsideOutInventory,
    scope_policy: &AuthorizationScopePolicy,
) -> EasmTriageReport {
    let mut summary = EasmTriageSummary {
        total_observations: observations.len(),
        ..Default::default()
    };
    let mut hosts = BTreeSet::new();
    let mut assessments = Vec::with_capacity(observations.len());

    for obs in observations {
        if !obs.host.is_empty() {
            hosts.insert(obs.host.to_ascii_lowercase());
        } else if !obs.ip.is_empty() {
            hosts.insert(obs.ip.clone());
        }

        let recon = reconcile_observation_state(obs, inventory);
        match recon {
            EasmReconciliationState::ManagedConfirmed => summary.managed_confirmed_count += 1,
            EasmReconciliationState::ManagedDrift => summary.managed_drift_count += 1,
            EasmReconciliationState::UnmanagedShadowIt => summary.shadow_it_count += 1,
            EasmReconciliationState::ExternalThirdParty => summary.third_party_count += 1,
        }

        let scope_decision = validate_authorization_scope(&obs.host, &obs.ip, scope_policy);
        let scope_allowed = scope_decision.is_allowed();
        if scope_allowed {
            summary.scope_allowed_for_probe += 1;
        } else {
            summary.scope_denied_count += 1;
        }

        let hay = format!(
            "{} {} {} {} {}",
            obs.host,
            obs.url,
            obs.page_title,
            obs.server_banner,
            obs.tags.join(" ")
        )
        .to_ascii_lowercase();

        let (domain, tier, base_roi, surface_cat, rec_action, visual_rec, reason_en, reason_ko): (
            EasmDetectionDomain,
            EasmFindingTier,
            u8,
            &'static str,
            Option<&'static str>,
            bool,
            String,
            String,
        ) = if !obs.cve_ids.is_empty() || obs.kev_listed {
            summary.confirmed_cve_kev_count += 1;
            let roi: u8 = if obs.kev_listed { 99 } else { 86 };
            (
                EasmDetectionDomain::SoftwareCveKevEol,
                EasmFindingTier::ConfirmedCveKev,
                roi,
                "registered_cve_kev",
                Some("remediate.restrict-network-access"),
                matches!(obs.protocol.as_str(), "http" | "https"),
                format!(
                    "Registered CVE/KEV exposure detected (kev={}, cves={})",
                    obs.kev_listed,
                    obs.cve_ids.join(", ")
                ),
                format!(
                    "공식 등록 취약점(CVE/KEV) 노출 감지 (KEV={}, CVE={})",
                    obs.kev_listed,
                    obs.cve_ids.join(", ")
                ),
            )
        } else if looks_like_secret_leak(&hay) {
            summary.latent_exposure_count += 1;
            (
                EasmDetectionDomain::SecretOsintLeak,
                EasmFindingTier::LatentExposureRisk,
                92,
                "secret_or_config_leak",
                Some("remediate.disable-public-access"),
                true,
                String::from("Publicly reachable configuration or credential artifact path"),
                String::from("외부에서 접근 가능한 설정·자격증명 파일 노출 위험"),
            )
        } else if is_db_or_internal_port(obs.port) {
            summary.latent_exposure_count += 1;
            summary.exposed_db_or_admin_ports += 1;
            (
                EasmDetectionDomain::DatabaseStorageInternal,
                EasmFindingTier::LatentExposureRisk,
                90,
                "exposed_database_or_internal_port",
                Some("remediate.restrict-network-access"),
                false,
                format!("Internet-exposed database/internal service port {}", obs.port),
                format!("외부에 직접 노출된 DB·내부 서비스 포트 {}", obs.port),
            )
        } else if is_remote_admin_port(obs.port) {
            summary.latent_exposure_count += 1;
            summary.exposed_db_or_admin_ports += 1;
            (
                EasmDetectionDomain::RemoteAccessLoginVpn,
                EasmFindingTier::LatentExposureRisk,
                88,
                "exposed_remote_admin_port",
                Some("remediate.restrict-network-access"),
                false,
                format!("Internet-exposed remote administration port {}", obs.port),
                format!("외부에 직접 노출된 원격 관리 포트 {}", obs.port),
            )
        } else if looks_like_login_or_vpn(&hay) {
            summary.latent_exposure_count += 1;
            summary.login_or_vpn_portals += 1;
            (
                EasmDetectionDomain::RemoteAccessLoginVpn,
                EasmFindingTier::LatentExposureRisk,
                84,
                "login_or_vpn_portal",
                Some("remediate.block-ca-named-location"),
                true,
                String::from("Public login or VPN portal with high credential-spray attacker ROI"),
                String::from("패스워드 스프레이·AI 공격 ROI가 높은 외부 로그인·VPN 포털 노출"),
            )
        } else if looks_like_cloud_storage_exposure(&hay) {
            summary.latent_exposure_count += 1;
            (
                EasmDetectionDomain::CloudMisconfig,
                EasmFindingTier::LatentExposureRisk,
                85,
                "cloud_storage_exposure",
                Some("remediate.disable-public-access"),
                false,
                String::from("Public cloud storage or workload endpoint exposure"),
                String::from("공개 클라우드 스토리지 또는 워크로드 엔드포인트 노출"),
            )
        } else if looks_like_devops_or_default(&hay) {
            summary.latent_exposure_count += 1;
            summary.dev_or_default_surfaces += 1;
            (
                EasmDetectionDomain::DevOpsApiDefault,
                EasmFindingTier::LatentExposureRisk,
                76,
                "devops_api_or_default_page",
                Some("remediate.restrict-network-access"),
                true,
                String::from("Exposed DevOps console, API schema, staging host, or default web page"),
                String::from("DevOps 콘솔·API 명세·테스트 호스트 또는 기본 페이지 노출"),
            )
        } else if is_iot_ot_port(obs.port) {
            summary.latent_exposure_count += 1;
            (
                EasmDetectionDomain::IotOtIcs,
                EasmFindingTier::LatentExposureRisk,
                82,
                "exposed_iot_ot_protocol",
                Some("remediate.restrict-network-access"),
                false,
                format!("Exposed IoT/OT industrial protocol port {}", obs.port),
                format!("외부 노출된 IoT·OT 산업 프로토콜 포트 {}", obs.port),
            )
        } else if obs.eol_product {
            summary.latent_exposure_count += 1;
            (
                EasmDetectionDomain::SoftwareCveKevEol,
                EasmFindingTier::LatentExposureRisk,
                74,
                "eol_exposed_software",
                Some("remediate.restrict-network-access"),
                false,
                String::from("End-of-life (EOL) software product exposed externally"),
                String::from("지원 종료(EOL) 소프트웨어 외부 노출 위험"),
            )
        } else if obs.tls_version.to_ascii_lowercase().contains("1.0")
            || obs.tls_version.to_ascii_lowercase().contains("1.1")
            || obs.cert_days_remaining.is_some_and(|d| d <= 14)
        {
            summary.latent_exposure_count += 1;
            (
                EasmDetectionDomain::SslTlsCrypto,
                EasmFindingTier::LatentExposureRisk,
                62,
                "weak_tls_or_expiring_cert",
                Some("remediate.set-tls-policy"),
                false,
                String::from("Deprecated TLS protocol or expiring/expired certificate"),
                String::from("구버전 TLS 프로토콜 또는 만료 임박/만료 인증서"),
            )
        } else if !obs.missing_security_headers.is_empty() {
            summary.predictive_signal_count += 1;
            (
                EasmDetectionDomain::WebHeadersPrivacy,
                EasmFindingTier::PredictivePreCheckSignal,
                48,
                "missing_web_security_headers",
                None,
                false,
                format!(
                    "Missing security headers: {}",
                    obs.missing_security_headers.join(", ")
                ),
                format!(
                    "웹 보안 헤더 미구성 사전 점검 신호: {}",
                    obs.missing_security_headers.join(", ")
                ),
            )
        } else if recon == EasmReconciliationState::UnmanagedShadowIt {
            summary.latent_exposure_count += 1;
            (
                EasmDetectionDomain::AssetShadowIt,
                EasmFindingTier::LatentExposureRisk,
                68,
                "unmanaged_shadow_it_asset",
                None,
                matches!(obs.protocol.as_str(), "http" | "https"),
                String::from("Owned-domain asset absent from Azure ARG authoritative inventory"),
                String::from("소유 도메인 자산이나 Azure ARG 관리 인벤토리에 미등록된 Shadow IT"),
            )
        } else {
            summary.predictive_signal_count += 1;
            (
                EasmDetectionDomain::AssetShadowIt,
                EasmFindingTier::PredictivePreCheckSignal,
                30,
                "observed_external_surface",
                None,
                false,
                String::from("Observed external surface within baseline"),
                String::from("기준 범위 내 관측된 외부 엔드포인트"),
            )
        };

        let bonus: u8 = match recon {
            EasmReconciliationState::ManagedDrift => 8,
            EasmReconciliationState::UnmanagedShadowIt => 6,
            EasmReconciliationState::ManagedConfirmed
            | EasmReconciliationState::ExternalThirdParty => 0,
        };
        let roi_score = base_roi.saturating_add(bonus).min(100);
        let severity = if roi_score >= 85 {
            summary.critical_count += 1;
            "critical"
        } else if roi_score >= 70 {
            summary.high_count += 1;
            "high"
        } else if roi_score >= 45 {
            summary.medium_count += 1;
            "medium"
        } else {
            summary.low_count += 1;
            "low"
        };

        let visual_capture_recommended = visual_rec && scope_allowed && roi_score >= 65;
        if visual_capture_recommended {
            summary.visual_capture_candidates += 1;
        }

        assessments.push(EasmRoiAssessment {
            observation_id: obs.observation_id.clone(),
            host: obs.host.clone(),
            ip: obs.ip.clone(),
            port: obs.port,
            url: obs.url.clone(),
            domain,
            tier,
            reconciliation_state: recon,
            attacker_roi_score: roi_score,
            severity: String::from(severity),
            surface_category: String::from(surface_cat),
            visual_capture_recommended,
            scope_allowed,
            rationale_en: reason_en,
            rationale_ko: reason_ko,
            recommended_action_type: rec_action.map(String::from),
            cve_ids: obs.cve_ids.clone(),
            kev_listed: obs.kev_listed,
        });
    }

    assessments.sort_by(|a, b| {
        b.attacker_roi_score
            .cmp(&a.attacker_roi_score)
            .then_with(|| a.host.cmp(&b.host))
            .then_with(|| a.port.cmp(&b.port))
    });
    summary.unique_hosts = hosts.len();

    EasmTriageReport {
        schema_version: String::from(EASM_CONTRACT_SCHEMA_VERSION),
        summary,
        assessments,
    }
}

/// Computes a 64-bit difference hash (`dHash`) from a 9x8 grayscale thumbnail (`72` luminance bytes)
/// for deterministic perceptual deduplication of headless page screenshots.
#[must_use]
pub fn compute_dhash_64(luma_9x8: &[u8; 72]) -> u64 {
    let mut hash = 0_u64;
    let mut bit = 0_u32;
    for row in 0..8 {
        let base = row * 9;
        for col in 0..8 {
            if luma_9x8[base + col] > luma_9x8[base + col + 1] {
                hash |= 1_u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

/// Returns the Hamming bit distance between two 64-bit perceptual hashes.
#[must_use]
pub const fn hamming_distance_64(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Clusters visual captures whose 64-bit dHash Hamming distance is within `max_hamming` (typical: `6..=8`)
/// so identical default/WAF/login pages are reviewed once instead of flooding operators.
#[must_use]
pub fn cluster_visual_captures_by_hamming(
    captures: &[VisualCaptureRef],
    max_hamming: u32,
) -> Vec<VisualClusterGroup> {
    let mut clusters: Vec<VisualClusterGroup> = Vec::new();
    for cap in captures {
        if let Some(group) = clusters
            .iter_mut()
            .find(|g| hamming_distance_64(g.representative_dhash, cap.dhash_64) <= max_hamming)
        {
            group.member_observation_ids.push(cap.observation_id.clone());
        } else {
            clusters.push(VisualClusterGroup {
                representative_id: cap.observation_id.clone(),
                representative_dhash: cap.dhash_64,
                member_observation_ids: vec![cap.observation_id.clone()],
            });
        }
    }
    clusters
}

/// Independently verifies that a remediation action actually closed or restricted an exposed
/// external endpoint (Heimdall post-effect observation: reachable/200 -> unreachable or 403/404).
#[must_use]
pub fn verify_external_containment_effect(
    action_run_id: &str,
    target_url: &str,
    before_reachable: bool,
    before_http_status: Option<u16>,
    after_reachable: bool,
    after_http_status: Option<u16>,
    before_dhash64: Option<u64>,
    after_dhash64: Option<u64>,
    observed_at_ms: i64,
) -> ExternalEffectVerificationReceipt {
    let closed_network = before_reachable && !after_reachable;
    let restricted_http = matches!(before_http_status, Some(200..=399))
        && matches!(after_http_status, Some(401 | 403 | 404 | 410 | 451));
    let containment_verified = closed_network || restricted_http;
    let detail = if closed_network {
        String::from("External endpoint became unreachable after remediation")
    } else if restricted_http {
        format!(
            "External HTTP access restricted ({before_http_status:?} -> {after_http_status:?})"
        )
    } else {
        format!(
            "Containment not verified: before=(reachable={before_reachable}, status={before_http_status:?}), after=(reachable={after_reachable}, status={after_http_status:?})"
        )
    };

    ExternalEffectVerificationReceipt {
        action_run_id: String::from(action_run_id),
        target_url: String::from(target_url),
        before_http_status,
        after_http_status,
        before_reachable,
        after_reachable,
        before_dhash64,
        after_dhash64,
        containment_verified,
        observed_at_ms,
        detail,
    }
}

/// Extracts the first globally routable IPv4 address from free-form text, excluding
/// RFC 1918 private, loopback, link-local, CGNAT (`100.64.0.0/10`), multicast, and broadcast ranges.
#[must_use]
pub fn extract_public_ipv4_from_text(text: &str) -> Option<String> {
    for raw in text.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        if raw.len() < 7 || raw.len() > 15 {
            continue;
        }
        let Ok(ip) = raw.parse::<core::net::Ipv4Addr>() else {
            continue;
        };
        let oct = ip.octets();
        let is_cgnat = oct[0] == 100 && (64..=127).contains(&oct[1]);
        if !ip.is_private()
            && !ip.is_loopback()
            && !ip.is_link_local()
            && !ip.is_multicast()
            && !ip.is_unspecified()
            && !ip.is_broadcast()
            && !is_cgnat
        {
            return Some(ip.to_string());
        }
    }
    None
}

/// Extracts the first valid public FQDN from free-form posture/ARM text while rejecting
/// Azure ARM provider namespaces (`Microsoft.Network`, `Microsoft.Storage`, etc.) and common file extensions.
#[must_use]
pub fn extract_public_fqdn_from_text(text: &str) -> Option<String> {
    const NON_DNS_SUFFIXES: &[&str] = &[
        "json", "yaml", "yml", "toml", "ini", "cfg", "xml", "csv", "txt", "log", "md", "html",
        "htm", "css", "js", "mjs", "cjs", "ts", "tsx", "jsx", "rs", "py", "sh", "tf", "pdf",
        "xlsx", "png", "jpg", "jpeg", "svg", "webp", "exe", "dll", "so", "zip", "gz", "tar",
        "bak", "env", "lock",
    ];
    for raw in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        let cand = raw.trim_matches('.');
        if cand.len() < 4 || cand.len() > 180 || !cand.contains('.') {
            continue;
        }
        if cand.parse::<core::net::Ipv4Addr>().is_ok() {
            continue;
        }
        let low = cand.to_ascii_lowercase();
        if low.starts_with("microsoft.") {
            continue;
        }
        let parts: Vec<&str> = low.split('.').collect();
        if parts.len() < 2 {
            continue;
        }
        let Some(&tld) = parts.last() else {
            continue;
        };
        if tld.len() < 2
            || tld.len() > 24
            || !tld.bytes().all(|b| b.is_ascii_alphabetic())
            || NON_DNS_SUFFIXES.contains(&tld)
        {
            continue;
        }
        if parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 63
                && !p.starts_with('-')
                && !p.ends_with('-')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            return Some(low);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_endpoint_extractors_reject_arm_namespaces_private_ips_and_filenames() {
        let arm_only = "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Network/publicIPAddresses/pip-web-01 config.json 10.0.1.4 100.64.10.2";
        assert_eq!(extract_public_fqdn_from_text(arm_only), None);
        assert_eq!(extract_public_ipv4_from_text(arm_only), None);

        let arm_with_public = "/subscriptions/sub-1/providers/Microsoft.Web/sites/portal-01 host=portal.contoso.com ip=52.168.10.20 report.yaml";
        assert_eq!(
            extract_public_fqdn_from_text(arm_with_public).as_deref(),
            Some("portal.contoso.com")
        );
        assert_eq!(
            extract_public_ipv4_from_text(arm_with_public).as_deref(),
            Some("52.168.10.20")
        );
    }
    use serde_json::json;

    #[test]
    fn easm_csv_triage_reconciles_4_states_and_ranks_attacker_roi() {
        let csv = concat!(
            "host,ip,port,protocol,url,http_status,title,banner,cve,kev,tags\n",
            "vpn.contoso.example,203.0.113.10,443,https,https://vpn.contoso.example/remote/login,200,Fortinet SSL VPN,FortiOS,CVE-2024-21762,true,vpn\n",
            "db-drift.contoso.example,203.0.113.11,5432,tcp,, , ,PostgreSQL 15,,false,db\n",
            "dev-shadow.contoso.example,198.51.100.55,8080,http,http://dev-shadow.contoso.example:8080,200,Jenkins Dashboard,Jetty,,false,staging\n",
            "partner.vendor.invalid,192.0.2.88,443,https,https://partner.vendor.invalid/login,200,Partner Login,nginx,,false,login\n"
        );
        let headers = parse_rfc4180_csv_row(csv.lines().next().expect("header"));
        assert!(is_easm_inventory_headers(&headers));

        let obs = parse_easm_inventory_csv(csv, 1_760_000_000_000);
        assert_eq!(obs.len(), 4);

        let mut inv = AzureInsideOutInventory::default();
        inv.managed_public_ips.insert(String::from("203.0.113.10"));
        inv.managed_public_ips.insert(String::from("203.0.113.11"));
        inv.managed_domains.insert(String::from("contoso.example"));
        inv.expected_open_ports_by_ip
            .insert(String::from("203.0.113.11"), BTreeSet::from([443]));

        let policy = AuthorizationScopePolicy {
            verified_domains: vec![String::from("contoso.example")],
            azure_arg_public_ips: vec![String::from("203.0.113.10"), String::from("203.0.113.11")],
            ..Default::default()
        };

        let report = evaluate_external_surface_observations(&obs, &inv, &policy);
        assert_eq!(report.summary.total_observations, 4);
        assert_eq!(report.summary.confirmed_cve_kev_count, 1);
        assert_eq!(report.summary.managed_confirmed_count, 1);
        assert_eq!(report.summary.managed_drift_count, 1);
        assert_eq!(report.summary.shadow_it_count, 1);
        assert_eq!(report.summary.third_party_count, 1);
        assert_eq!(report.summary.scope_allowed_for_probe, 3);
        assert_eq!(report.summary.scope_denied_count, 1);
        assert_eq!(report.assessments[0].host, "vpn.contoso.example");
        assert_eq!(report.assessments[0].tier, EasmFindingTier::ConfirmedCveKev);
        assert!(report.assessments[0].visual_capture_recommended);
        let partner = report
            .assessments
            .iter()
            .find(|a| a.host == "partner.vendor.invalid")
            .expect("partner row");
        assert!(!partner.scope_allowed);
        assert!(!partner.visual_capture_recommended);
    }

    #[test]
    fn byok_normalizer_dhash_clustering_and_effect_verification_work_deterministically() {
        let byok = json!({
            "results": [
                {
                    "host": "api.contoso.example",
                    "ip": "203.0.113.20",
                    "port": 443,
                    "protocol": "https",
                    "url": "https://api.contoso.example/swagger",
                    "http_status": 200,
                    "title": "Swagger UI",
                    "cves": ["CVE-2024-3094"]
                }
            ]
        });
        let obs = normalize_byok_easm_json(EasmProviderSource::CensysAsm, &byok, 1_760_000_000_000);
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0].cve_ids, vec![String::from("CVE-2024-3094")]);

        let img_a = [100_u8; 72];
        let mut img_b = [100_u8; 72];
        img_b[0] = 200;
        let ha = compute_dhash_64(&img_a);
        let hb = compute_dhash_64(&img_b);
        assert_eq!(hamming_distance_64(ha, hb), 1);
        let clusters = cluster_visual_captures_by_hamming(
            &[
                VisualCaptureRef { observation_id: String::from("o1"), host: String::from("a.example"), dhash_64: ha },
                VisualCaptureRef { observation_id: String::from("o2"), host: String::from("b.example"), dhash_64: hb },
                VisualCaptureRef { observation_id: String::from("o3"), host: String::from("c.example"), dhash_64: !ha },
            ],
            6,
        );
        assert_eq!(clusters.len(), 2);

        let closed = verify_external_containment_effect(
            "run-1",
            "https://vpn.contoso.example/remote/login",
            true,
            Some(200),
            true,
            Some(403),
            Some(ha),
            Some(!ha),
            1_760_000_005_000,
        );
        assert!(closed.containment_verified);
        let still_open = verify_external_containment_effect(
            "run-2",
            "https://vpn.contoso.example/remote/login",
            true,
            Some(200),
            true,
            Some(200),
            Some(ha),
            Some(ha),
            1_760_000_005_000,
        );
        assert!(!still_open.containment_verified);
    }

    #[test]
    fn easm_csv_multi_port_cell_expands_hidden_db_and_admin_ports() {
        let csv = "host,ip,open_ports,title\napp.contoso.example,203.0.113.30,\"80, 443, 5432, 3389\",App Portal\n";
        let obs = parse_easm_inventory_csv(csv, 1_760_000_000_000);
        assert_eq!(obs.len(), 4);
        assert!(obs.iter().any(|o| o.port == 5432));
        assert!(obs.iter().any(|o| o.port == 3389));
        let report = evaluate_external_surface_observations(
            &obs,
            &AzureInsideOutInventory::default(),
            &AuthorizationScopePolicy::default(),
        );
        assert_eq!(report.summary.exposed_db_or_admin_ports, 2);
        assert_eq!(report.assessments[0].port, 5432);
    }

    #[test]
    fn round4_easm_domain_heuristics_eliminate_sso_owasp_cors_credentials_and_latest_fps() {
        // Login/VPN: `processor`, `crossorigin`, `/owasp`, `/authors` must NOT FP as SSO/OWA/Auth!
        assert!(!looks_like_login_or_vpn("intel processor crossorigin-resource-policy"));
        assert!(!looks_like_login_or_vpn("https://docs.contoso.example/owasp/top10"));
        assert!(!looks_like_login_or_vpn("https://blog.contoso.example/authors/alice"));
        assert!(looks_like_login_or_vpn("https://sso.contoso.example/auth/callback"));
        assert!(looks_like_login_or_vpn("https://mail.contoso.example/owa/auth/logon.aspx"));

        // Secret leak: CORS `Access-Control-Allow-Credentials` and `/.envelope` must NOT FP!
        assert!(!looks_like_secret_leak("access-control-allow-credentials: true"));
        assert!(!looks_like_secret_leak("https://api.contoso.example/.envelope"));
        assert!(looks_like_secret_leak("https://api.contoso.example/.env.production"));
        assert!(looks_like_secret_leak("https://api.contoso.example/.aws/credentials"));
        assert!(looks_like_secret_leak("exposed credentials.json backup"));

        // DevOps/Default: `latest-release`, `fastest-cdn` must NOT FP on `test-`, while `dev-api` matches!
        assert!(!looks_like_devops_or_default("https://cdn.contoso.example/latest-release/app.js"));
        assert!(!looks_like_devops_or_default("fastest-cdn.contoso.example"));
        assert!(looks_like_devops_or_default("dev-shadow.contoso.example"));
        assert!(looks_like_devops_or_default("test-portal.contoso.example"));
    }
}
