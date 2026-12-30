// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! L7 Web/WAF/App Service/IIS, Kudu SCM remote execution, Deception Canary/Honeytoken,
//! URL-decoded multi-vector exploitation, IP-rotated probing, and automated 4xx burst detectors.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_domain_core::subscription_security_shield::{evaluate_threat_text, ThreatSurface};
use fdai_http_runtime::serde_json::Value;

use super::time_and_decode::{
    contains_obfuscated_imds_target, decode_url_bounded_2pass, normalize_l7_evasion_payload,
    normalize_telemetry_rows, str_field, ts_ms_field, u64_field,
};
use super::{L7_DENIED_BURST_THRESHOLD, MAX_MULTI_SURFACE_SIGNALS, MAX_TRACKED_ACTORS_PER_BATCH};

fn is_benign_health_probe(ua_low: &str, uri_low: &str) -> bool {
    let benign_ua = ua_low.contains("kube-probe")
        || ua_low.contains("azure-health")
        || ua_low.contains("applicationgateway")
        || ua_low.contains("edge health probe")
        || ua_low.contains("fdai-readiness");
    let benign_path = matches!(uri_low, "/health" | "/healthz" | "/ready" | "/readyz" | "/livez");
    benign_ua || (benign_path && !ua_low.contains("artex") && !ua_low.contains("norma/"))
}

fn is_deception_canary_touch(uri_low: &str, rule_low: &str) -> bool {
    uri_low.contains("honeytoken")
        || uri_low.contains("admin-canary")
        || uri_low.contains("canary-token")
        || uri_low.contains("/.well-known/canary")
        || rule_low.contains("honeytoken")
        || rule_low.contains("x-fdai-canary")
}

fn is_kudu_scm_command_abuse(host_low: &str, uri_low: &str, rule_low: &str) -> bool {
    let kudu_host = host_low.contains(".scm.azurewebsites.net") || rule_low.contains("kudu");
    let kudu_exec_path = uri_low.contains("/api/command")
        || uri_low.contains("/api/vfs")
        || uri_low.contains("/api/zipdeploy")
        || uri_low.contains("/api/wardeploy")
        || uri_low.contains("/debugconsole");
    (kudu_host && kudu_exec_path) || (uri_low.contains("/api/command") && rule_low.contains("scm"))
}

fn classify_l7_attack_vector(uri_low: &str, rule_low: &str, ua_low: &str) -> Option<&'static str> {
    let combined = format!("{uri_low} {rule_low}");
    if contains_obfuscated_imds_target(&combined) || rule_low.contains("ssrf") {
        return Some("ssrf_imds");
    }
    if combined.contains("<!entity")
        || combined.contains("file:///etc/")
        || rule_low.contains("xxe")
    {
        return Some("xxe");
    }
    if combined.contains("union select")
        || combined.contains("or 1=1")
        || combined.contains("sleep(")
        || combined.contains("benchmark(")
        || combined.contains("into outfile")
        || combined.contains("into dumpfile")
        || rule_low.contains("sqli")
        || rule_low.contains("sql injection")
    {
        return Some("sqli");
    }
    if combined.contains("{{7*7}}")
        || combined.contains("${7*7}")
        || combined.contains("<%=")
        || rule_low.contains("ssti")
    {
        return Some("ssti");
    }
    if (combined.contains("/upload") || rule_low.contains("file upload"))
        && (combined.contains(".php")
            || combined.contains(".jsp")
            || combined.contains(".jspx")
            || combined.contains(".aspx")
            || combined.contains(".ashx"))
    {
        return Some("webshell_upload");
    }
    if combined.contains("/.env")
        || combined.contains("/.git/")
        || combined.contains(".js.map")
        || combined.contains("/swagger")
        || combined.contains("/openapi.json")
        || combined.contains("/etc/shadow")
        || combined.contains("../etc/")
    {
        return Some("secret_or_api_recon");
    }
    if ua_low.contains("artex-enrich/")
        || ua_low.contains("norma/")
        || ua_low.contains("sqlmap")
        || ua_low.contains("nikto")
        || ua_low.contains("gobuster")
        || ua_low.contains("ffuf")
        || ua_low.contains("nuclei")
        || ua_low.contains("hydra")
        || ua_low.contains("nmap")
    {
        return Some("agentic_offensive_scanner_ua");
    }
    None
}

/// Parses L7 Web/WAF/App Service/IIS logs with 2-pass URL decoding, obfuscated IMDS detection,
/// Kudu SCM remote execution detection, Deception Canary/Honeytoken immediate attribution,
/// multi-vector web exploitation, IP-rotated bursts, and ISO-8601/ms low-jitter cadence.
#[must_use]
pub fn parse_l7_web_and_waf_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut signals = Vec::new();
    let mut actor_failed_counts: BTreeMap<String, (usize, String, Vec<i64>)> = BTreeMap::new();
    let mut actor_vectors: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    let mut target_rotated_ips: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut target_failed_cohort: BTreeMap<String, (BTreeSet<String>, Vec<i64>)> = BTreeMap::new();

    for (idx, row) in rows.iter().enumerate() {
        let actor = str_field(row, &["clientIp", "clientIP_s", "CIp", "actor", "callerIp"]);
        let ua = str_field(row, &["userAgent", "userAgent_s", "CsUserAgent", "ua"]);
        let uri_raw = str_field(row, &["requestUri", "requestUri_s", "CsUriStem", "path"]);
        let host = str_field(row, &["host", "Host", "CsHost"]);
        let rule = str_field(row, &["ruleMatch", "Message", "RuleId", "ruleId_s", "action"]);
        let target = {
            let t = str_field(row, &["resourceId", "_ResourceId", "target", "host"]);
            if t.is_empty() { "l7-web-surface" } else { t }
        };
        let status = u64_field(row, &["statusCode", "HttpStatus", "httpStatus_d", "ScStatus"]);
        let ts = ts_ms_field(row, default_ts_ms);

        let ua_low = ua.to_ascii_lowercase();
        let uri_decoded = decode_url_bounded_2pass(uri_raw, 2048);
        let uri_low = normalize_l7_evasion_payload(&uri_decoded.to_ascii_lowercase());
        let host_low = host.to_ascii_lowercase();
        let rule_low = normalize_l7_evasion_payload(&rule.to_ascii_lowercase());
        if is_benign_health_probe(&ua_low, &uri_low) {
            continue;
        }

        let actor_id = if actor.is_empty() { "unknown-l7-client" } else { actor };
        let is_tor_or_anon = row
            .get("isTorExitNode")
            .or_else(|| row.get("anonymousIp"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || rule_low.contains("tor")
            || rule_low.contains("anonymous proxy");

        if is_deception_canary_touch(&uri_low, &rule_low) {
            signals.push(SecurityActivitySignal {
                signal_id: format!("l7-canary-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_id.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::CanaryHoneytokenTouched,
                anomaly_score_x100: 999,
                detail: format!(
                    "Deception canary/honeytoken surface touched on `{}`",
                    uri_decoded.chars().take(96).collect::<String>()
                ),
            });
            continue;
        }

        if is_kudu_scm_command_abuse(&host_low, &uri_low, &rule_low) {
            signals.push(SecurityActivitySignal {
                signal_id: format!("l7-kudu-scm-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_id.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 505,
                detail: format!(
                    "Kudu/SCM remote command or VFS deployment execution detected (`{}`)",
                    uri_decoded.chars().take(96).collect::<String>()
                ),
            });
            continue;
        }

        if let Some(vec_kind) = classify_l7_attack_vector(&uri_low, &rule_low, &ua_low) {
            if actor_vectors.len() < MAX_TRACKED_ACTORS_PER_BATCH {
                actor_vectors
                    .entry(actor_id.to_string())
                    .or_default()
                    .insert(vec_kind);
            }
            if target_rotated_ips.len() < MAX_TRACKED_ACTORS_PER_BATCH {
                target_rotated_ips
                    .entry(target.to_string())
                    .or_default()
                    .insert(actor_id.to_string());
            }
            let score = match vec_kind {
                "ssrf_imds" | "webshell_upload" => 495,
                "agentic_offensive_scanner_ua" | "xxe" => 470,
                _ => 430,
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("l7-{vec_kind}-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_id.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: score,
                detail: format!(
                    "L7 agentic web probe `{vec_kind}` status={status} tor_or_anon={is_tor_or_anon} uri=`{}`",
                    uri_decoded.chars().take(96).collect::<String>()
                ),
            });
        } else {
            let row_text = format!("{uri_decoded} {rule} {ua} {host}");
            let sig_matches = evaluate_threat_text(ThreatSurface::L7WafHttp, &row_text);
            if !sig_matches.is_empty() {
                if actor_vectors.len() < MAX_TRACKED_ACTORS_PER_BATCH {
                    actor_vectors
                        .entry(actor_id.to_string())
                        .or_default()
                        .insert(sig_matches[0].rule.id);
                }
                if target_rotated_ips.len() < MAX_TRACKED_ACTORS_PER_BATCH {
                    target_rotated_ips
                        .entry(target.to_string())
                        .or_default()
                        .insert(actor_id.to_string());
                }
                for (mi, m) in sig_matches.iter().take(2).enumerate() {
                    signals.push(m.to_activity_signal(
                        format!("l7-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                        ts,
                        actor_id,
                        target,
                    ));
                }
            } else if status >= 400 || is_tor_or_anon {
                if actor_failed_counts.len() < MAX_TRACKED_ACTORS_PER_BATCH
                    || actor_failed_counts.contains_key(actor_id)
                {
                    let entry = actor_failed_counts
                        .entry(actor_id.to_string())
                        .or_insert_with(|| (0, target.to_string(), Vec::new()));
                    entry.0 = entry.0.saturating_add(1);
                    if entry.2.len() < 128 {
                        entry.2.push(ts);
                    }
                }
                if target_failed_cohort.len() < MAX_TRACKED_ACTORS_PER_BATCH
                    || target_failed_cohort.contains_key(target)
                {
                    let cohort = target_failed_cohort
                        .entry(target.to_string())
                        .or_default();
                    if cohort.0.len() < 128 {
                        cohort.0.insert(actor_id.to_string());
                    }
                    if cohort.1.len() < 128 {
                        cohort.1.push(ts);
                    }
                }
            }
        }
        if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
            break;
        }
    }

    for (actor_id, (count, target, mut timestamps)) in actor_failed_counts {
        if count >= L7_DENIED_BURST_THRESHOLD {
            let emit_n = count.min(64);
            for k in 0..emit_n {
                let ts_k = timestamps.get(k).copied().unwrap_or(default_ts_ms);
                signals.push(SecurityActivitySignal {
                    signal_id: format!("l7-burst-{actor_id}-{k}-{ts_k}"),
                    event_time_ms: ts_k,
                    actor_id: actor_id.clone(),
                    target_node_id: target.clone(),
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    anomaly_score_x100: if k == 0 { 440 } else { 220 },
                    detail: format!(
                        "L7 automated HTTP 4xx/5xx enumeration burst ({count} failed requests, sample {}/{emit_n})",
                        k + 1
                    ),
                });
            }
        }
        if timestamps.len() >= 16 {
            timestamps.sort_unstable();
            let iats: Vec<u64> = timestamps
                .windows(2)
                .map(|w| u64::try_from(w[1].saturating_sub(w[0])).unwrap_or(0))
                .collect();
            if let Some(cad_sig) = crate::subscription_shield_collector::detect_agentic_pii_harvest_cadence(
                &actor_id,
                &target,
                &iats,
                0,
                default_ts_ms,
            ) {
                signals.push(cad_sig);
            }
        }
    }

    for (actor_id, vecs) in actor_vectors {
        if vecs.len() >= 2 {
            let joined: Vec<&str> = vecs.into_iter().collect();
            signals.push(SecurityActivitySignal {
                signal_id: format!("l7-multivec-{actor_id}-{default_ts_ms}"),
                event_time_ms: default_ts_ms,
                actor_id,
                target_node_id: String::from("l7-web-surface"),
                kind: ActivitySignalKind::AgenticPiiHarvestCadence,
                anomaly_score_x100: 505,
                detail: format!(
                    "Multi-vector agentic web exploitation sequence detected: [{}]",
                    joined.join(", ")
                ),
            });
        }
    }

    for (tidx, (target, ips)) in target_rotated_ips.into_iter().enumerate() {
        if ips.len() >= 3 {
            signals.push(SecurityActivitySignal {
                signal_id: format!("l7-ip-rotation-{tidx}-{default_ts_ms}"),
                event_time_ms: default_ts_ms,
                actor_id: format!("rotated-cohort({}-ips)", ips.len()),
                target_node_id: target,
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 480,
                detail: format!(
                    "Distributed proxy/VPN/Tor IP-rotated agentic probing ({} distinct IPs)",
                    ips.len()
                ),
            });
        }
    }

    for (cidx, (target, (ips, timestamps))) in target_failed_cohort.into_iter().enumerate() {
        if ips.len() >= 3 && timestamps.len() >= L7_DENIED_BURST_THRESHOLD {
            let emit_n = timestamps.len().min(32);
            for (k, &ts_k) in timestamps.iter().take(emit_n).enumerate() {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("l7-dist-4xx-{cidx}-{k}-{ts_k}"),
                    event_time_ms: ts_k,
                    actor_id: format!("distributed-4xx-cohort({}-ips)", ips.len()),
                    target_node_id: target.clone(),
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    anomaly_score_x100: if k == 0 { 475 } else { 230 },
                    detail: format!(
                        "Distributed proxy/Tor 4xx enumeration burst ({} distinct IPs, {} failures, sample {}/{emit_n})",
                        ips.len(),
                        timestamps.len(),
                        k + 1
                    ),
                });
            }
        }
    }

    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}
