// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Local forensic reports (HTML, Markdown, CSV) and Zero-PII summary JSON (`fdai.log_cli_summary.v1`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use fdai_contracts::xlsx_workbook::WorkbookLocale;
use fdai_domain_core::subscription_security_shield::{
    ForensicEvidenceItem, SpSecretTrackingEntry, StreamingCrossPlaneReport, StreamingEntraReport,
    StreamingM365Report,
};
use fdai_xlsx_export::log_forensics::{
    build_log_forensics_workbook_spec, LogCliSummaryInput, LogCustomSummaryInput,
    LogForensicTimelineRow, LogForensicsXlsxOptions, LogPseudonymizedActorInput,
    LogSpSecretTrackingInput, LogTimeBucketStatsInput, DEFAULT_MAX_TIMELINE_ROWS,
};
use fdai_xlsx_export::{write_xlsx_atomic, WrittenWorkbookReceipt};
use ring::hmac;
use serde::{Deserialize, Serialize};

use crate::index_cache::TimeBucketStats;
use crate::time_util::unix_ms_to_iso_utc;

pub const CLI_SUMMARY_SCHEMA_VERSION: &str = "fdai.log_cli_summary.v1";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomLogSummary {
    pub rows_evaluated: u64,
    pub error_rows: u64,
    pub warning_rows: u64,
    pub threat_matched_rows: u64,
    pub threat_rule_hits: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PseudonymizedActorHit {
    pub actor_hmac: String,
    pub hit_count: u64,
    pub planes: Vec<String>,
}

/// Zero-PII summary contract designed to be safely attached into FDAI Console Chat (`/chat`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZeroPiiCliLogSummary {
    pub schema: String,
    pub generated_at_utc: String,
    pub tool_version: String,
    pub privacy_boundary: String,
    pub raw_file_persisted: bool,
    pub from_utc: Option<String>,
    pub to_utc: Option<String>,
    pub buffer_hours: u32,
    pub files_scanned: usize,
    pub total_rows_seen: u64,
    pub in_window_rows: u64,
    pub prewarm_rows: u64,
    pub skipped_out_of_window_rows: u64,
    #[serde(default)]
    pub malformed_rows: u64,
    pub elapsed_ms: u64,
    pub planes_detected: Vec<String>,
    pub signals_emitted: usize,
    pub max_score_x100: u32,
    pub category_counts: BTreeMap<String, usize>,
    pub daily_summary: BTreeMap<String, TimeBucketStats>,
    pub entra_metrics: BTreeMap<String, u64>,
    pub m365_metrics: BTreeMap<String, u64>,
    pub arm_metrics: BTreeMap<String, u64>,
    pub custom_summary: Option<CustomLogSummary>,
    pub ap16_killchain_detected: bool,
    pub shared_ip_bridges: usize,
    pub shared_actor_bridges: usize,
    pub extended_148_findings_count: usize,
    pub bitemporal_edges_count: usize,
    pub top_pseudonymized_actors: Vec<PseudonymizedActorHit>,
    #[serde(default)]
    pub sp_secret_tracking: Vec<LogSpSecretTrackingInput>,
    pub remediation_checklist: Vec<String>,
}

/// Complete local analysis bundle produced by `run_analyze`.
#[derive(Clone, Debug)]
pub struct FullAnalysisBundle {
    pub summary: ZeroPiiCliLogSummary,
    pub entra: Option<StreamingEntraReport>,
    pub m365: Option<StreamingM365Report>,
    pub cross_plane: StreamingCrossPlaneReport,
    pub custom_forensic: Vec<ForensicEvidenceItem>,
    pub local_ioc_detail: bool,
    pub pseudonym_seed_ms: i64,
}

fn ephemeral_hmac_key(seed_ms: i64, rows: u64) -> hmac::Key {
    let mut key_bytes = [0u8; 32];
    let pid = std::process::id().to_le_bytes();
    let ts = seed_ms.to_le_bytes();
    let rc = rows.to_le_bytes();
    for i in 0..8 {
        key_bytes[i] = ts[i];
        key_bytes[8 + i] = rc[i];
        key_bytes[16 + i] = pid[i % 4] ^ ts[7 - i];
        key_bytes[24 + i] = rc[7 - i] ^ 0xA5;
    }
    hmac::Key::new(hmac::HMAC_SHA256, &key_bytes)
}

#[must_use]
pub fn pseudonymize_token(key: &hmac::Key, prefix: &str, raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::from("none");
    }
    let tag = hmac::sign(key, trimmed.as_bytes());
    let mut hex = String::with_capacity(16);
    for b in &tag.as_ref()[..8] {
        let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
    }
    format!("{prefix}_{hex}")
}

#[must_use]
pub fn build_pseudonymized_top_actors(
    timeline: &[ForensicEvidenceItem],
    now_ms: i64,
    total_rows: u64,
) -> Vec<PseudonymizedActorHit> {
    let key = ephemeral_hmac_key(now_ms, total_rows);
    let mut agg: BTreeMap<String, (u64, std::collections::BTreeSet<String>)> = BTreeMap::new();
    for item in timeline {
        if item.actor.trim().is_empty() {
            continue;
        }
        let pseudo = pseudonymize_token(&key, "actor", &item.actor);
        let entry = agg.entry(pseudo).or_default();
        entry.0 = entry.0.saturating_add(1);
        entry.1.insert(item.plane.clone());
    }
    let mut list: Vec<PseudonymizedActorHit> = agg
        .into_iter()
        .map(|(actor_hmac, (hit_count, planes))| PseudonymizedActorHit {
            actor_hmac,
            hit_count,
            planes: planes.into_iter().collect(),
        })
        .collect();
    list.sort_by_key(|a| std::cmp::Reverse(a.hit_count));
    list.truncate(20);
    list
}

#[must_use]
pub fn build_pseudonymized_top_actors_from_totals(
    actor_totals: &BTreeMap<String, (u64, u8)>,
    timeline: &[ForensicEvidenceItem],
    seed_ms: i64,
    total_rows: u64,
) -> Vec<PseudonymizedActorHit> {
    if actor_totals.is_empty() {
        return build_pseudonymized_top_actors(timeline, seed_ms, total_rows);
    }
    let key = ephemeral_hmac_key(seed_ms, total_rows);
    let mut agg: BTreeMap<String, (u64, u8)> = BTreeMap::new();
    for (raw_actor, &(cnt, mask)) in actor_totals {
        if raw_actor.trim().is_empty() || cnt == 0 {
            continue;
        }
        let pseudo = pseudonymize_token(&key, "actor", raw_actor);
        let entry = agg.entry(pseudo).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(cnt);
        entry.1 |= mask;
    }
    let mut list: Vec<PseudonymizedActorHit> = agg
        .into_iter()
        .map(|(actor_hmac, (hit_count, mask))| {
            let mut planes = Vec::new();
            if (mask & 0b001) != 0 {
                planes.push(String::from("entra_signin"));
            }
            if (mask & 0b010) != 0 {
                planes.push(String::from("m365_audit"));
            }
            if (mask & 0b100) != 0 {
                planes.push(String::from("arm_activity"));
            }
            PseudonymizedActorHit {
                actor_hmac,
                hit_count,
                planes,
            }
        })
        .collect();
    list.sort_by(|a, b| b.hit_count.cmp(&a.hit_count).then_with(|| a.actor_hmac.cmp(&b.actor_hmac)));
    list.truncate(20);
    list
}

fn mask_if_needed(key: &hmac::Key, prefix: &str, raw: &str, reveal_local_iocs: bool) -> String {
    if raw.trim().is_empty() {
        return String::from("-");
    }
    if reveal_local_iocs {
        raw.to_string()
    } else {
        pseudonymize_token(key, prefix, raw)
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn escape_csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Strip local directory prefixes in Zero-PII report mode so `/home/alice@corp.com/...` never leaks.
fn sanitize_source_display(raw: &str, local_ioc_detail: bool) -> String {
    if local_ioc_detail {
        return raw.to_string();
    }
    if let Some((arch, member)) = raw.split_once("::") {
        let base_arch = Path::new(arch)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| String::from("archive"));
        let base_member = member.rsplit('/').next().unwrap_or(member);
        format!("{base_arch}::{base_member}")
    } else {
        Path::new(raw)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| String::from("log"))
    }
}

fn contains_raw_email(s: &str) -> bool {
    for raw_tok in s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | '`'
                    | ','
                    | ';'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '='
                    | '/'
                    | '\\'
                    | '|'
            )
    }) {
        let cleaned = raw_tok.trim_matches(|c: char| {
            matches!(c, '.' | ':' | '!' | '?' | ',' | ';' | ')' | ']' | '}' | '"' | '\'' | '`')
        });
        let cleaned = cleaned
            .strip_prefix("mailto:")
            .or_else(|| cleaned.strip_prefix("MAILTO:"))
            .unwrap_or(cleaned);
        if let Some((local, domain)) = cleaned.split_once('@') {
            if !local.is_empty()
                && domain.len() >= 3
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !domain.contains("..")
                && domain
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            {
                return true;
            }
        }
    }
    false
}

fn contains_raw_ipv4(s: &str) -> bool {
    for tok in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
        {
            return true;
        }
    }
    false
}

fn contains_raw_ipv6(s: &str) -> bool {
    for raw_tok in s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | '`'
                    | ','
                    | ';'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '='
                    | '/'
                    | '\\'
                    | '|'
                    | '?'
                    | '!'
            )
    }) {
        let trimmed = raw_tok.trim_matches('.');
        let base = trimmed.split('%').next().unwrap_or(trimmed);
        let cand = if base.ends_with(':') && !base.ends_with("::") {
            base.trim_end_matches(':')
        } else {
            base
        };
        if cand.len() < 3 || cand.matches(':').count() < 2 {
            continue;
        }
        let colon_count = cand.matches(':').count();
        if colon_count == 2 && !cand.contains("::") {
            let parts: Vec<&str> = cand.split(':').collect();
            if parts.len() == 3
                && parts
                    .iter()
                    .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
            {
                continue;
            }
        }
        if cand.parse::<std::net::Ipv6Addr>().is_ok() {
            return true;
        }
    }
    false
}

fn check_json_zero_pii(val: &serde_json::Value, path: &str) -> Result<(), String> {
    match val {
        serde_json::Value::String(s) => {
            if contains_raw_email(s) {
                return Err(format!("Zero-PII outbound guard blocked raw email at `{path}`"));
            }
            if contains_raw_ipv4(s) {
                return Err(format!("Zero-PII outbound guard blocked raw IPv4 at `{path}`"));
            }
            if contains_raw_ipv6(s) {
                return Err(format!("Zero-PII outbound guard blocked raw IPv6 at `{path}`"));
            }
            Ok(())
        }
        serde_json::Value::Array(arr) => {
            for (i, v) in arr.iter().enumerate() {
                check_json_zero_pii(v, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                if k == "tool_version" || k == "schema" {
                    continue;
                }
                check_json_zero_pii(v, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Render Markdown report (safe-by-default masked unless `local_ioc_detail = true`).
#[must_use]
pub fn render_markdown_report(bundle: &FullAnalysisBundle) -> String {
    let s = &bundle.summary;
    let key = ephemeral_hmac_key(bundle.pseudonym_seed_ms, s.total_rows_seen);
    let mut md = String::new();
    md.push_str("# FDAI Streaming Security Log Analysis Report\n\n");
    md.push_str(&format!(
        "- **Generated (UTC)**: `{}` (`fdai-log {}`)\n- **Mode**: {}\n- **Time Window**: `{}` ~ `{}` (boundary buffer: `{}h`)\n- **Volume**: `{}` rows seen across `{}` file(s) (`{}` in-window, `{}` pre-warm, `{}` skipped out-of-window, elapsed `{} ms`)\n- **Planes Detected**: `{}`\n- **Findings**: `{}` security signals (max score `{}`), Cross-Plane `AP-16` kill-chain: `{}` (`{}` shared IP bridges, `{}` shared actor bridges, `{}` extended-148 findings)\n\n",
        s.generated_at_utc,
        s.tool_version,
        if bundle.local_ioc_detail {
            "Local Forensic Detail (OFFLINE — raw IOCs included, DO NOT upload externally)"
        } else {
            "Zero-PII Pseudonymized Local Report"
        },
        s.from_utc.as_deref().unwrap_or("ALL"),
        s.to_utc.as_deref().unwrap_or("ALL"),
        s.buffer_hours,
        s.total_rows_seen,
        s.files_scanned,
        s.in_window_rows,
        s.prewarm_rows,
        s.skipped_out_of_window_rows,
        s.elapsed_ms,
        if s.planes_detected.is_empty() {
            String::from("none")
        } else {
            s.planes_detected.join(", ")
        },
        s.signals_emitted,
        s.max_score_x100,
        if s.ap16_killchain_detected { "DETECTED" } else { "none" },
        s.shared_ip_bridges,
        s.shared_actor_bridges,
        s.extended_148_findings_count
    ));

    if !s.category_counts.is_empty() {
        md.push_str("## Detection Category Breakdown\n\n| Category | Count |\n|---|---:|\n");
        for (cat, cnt) in &s.category_counts {
            md.push_str(&format!("| `{cat}` | {cnt} |\n"));
        }
        md.push('\n');
    }

    if !s.remediation_checklist.is_empty() {
        md.push_str("## Immediate Containment & Remediation Checklist\n\n");
        for item in &s.remediation_checklist {
            md.push_str(&format!("- [ ] {item}\n"));
        }
        md.push('\n');
    }

    let mut combined: Vec<&ForensicEvidenceItem> = bundle
        .cross_plane
        .forensic_timeline
        .iter()
        .chain(bundle.custom_forensic.iter())
        .collect();
    combined.sort_by_key(|i| i.timestamp_ms);

    if !combined.is_empty() {
        md.push_str("## Chronological Forensic Timeline\n\n");
        md.push_str("| UTC Time | Plane | Severity | Category | Actor | IP | Source | Detail |\n|---|---|---|---|---|---|---|---|\n");
        for item in combined.into_iter().take(200) {
            let actor = mask_if_needed(&key, "actor", &item.actor, bundle.local_ioc_detail);
            let ip = mask_if_needed(&key, "ip", &item.ip_address, bundle.local_ioc_detail);
            let src = sanitize_source_display(&item.source_file, bundle.local_ioc_detail);
            let detail = item.detail.replace('|', "/").replace('\n', " ");
            md.push_str(&format!(
                "| `{}` | `{}` | **{}** | `{}` | `{}` | `{}` | `{}:{}` | {} |\n",
                unix_ms_to_iso_utc(item.timestamp_ms),
                item.plane,
                item.severity,
                item.category,
                actor,
                ip,
                src,
                item.source_line,
                detail
            ));
        }
        md.push('\n');
    }
    md
}

/// Render a single self-contained interactive HTML report (zero external CDN, inline SVG + JS).
#[must_use]
pub fn render_html_report(bundle: &FullAnalysisBundle) -> String {
    let s = &bundle.summary;
    let key = ephemeral_hmac_key(bundle.pseudonym_seed_ms, s.total_rows_seen);
    let mut combined: Vec<&ForensicEvidenceItem> = bundle
        .cross_plane
        .forensic_timeline
        .iter()
        .chain(bundle.custom_forensic.iter())
        .collect();
    combined.sort_by_key(|i| i.timestamp_ms);

    // Inline SVG daily bar chart
    let max_day_rows = s
        .daily_summary
        .values()
        .map(|b| b.total_rows)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut svg_bars = String::new();
    let bar_w = 28_usize;
    let gap = 10_usize;
    let svg_w = (s.daily_summary.len().max(1) * (bar_w + gap) + 40).max(320);
    for (idx, (day, b)) in s.daily_summary.iter().enumerate() {
        let x = 20 + idx * (bar_w + gap);
        let h = ((b.total_rows as f64 / max_day_rows as f64) * 110.0).round() as usize;
        let y = 125_usize.saturating_sub(h);
        let fill = if b.anomaly_candidate_rows > 0 {
            "#d9534f"
        } else {
            "#4f7cac"
        };
        let label = day.get(5..10).unwrap_or(day);
        svg_bars.push_str(&format!(
            "<rect x='{x}' y='{y}' width='{bar_w}' height='{h}' rx='4' fill='{fill}'><title>{day}: {} rows, {} anomalies</title></rect><text x='{}' y='142' font-size='10' text-anchor='middle' fill='currentColor'>{label}</text>",
            b.total_rows,
            b.anomaly_candidate_rows,
            x + bar_w / 2
        ));
    }

    let mut rows_html = String::new();
    for item in combined.into_iter().take(500) {
        let actor = escape_html(&mask_if_needed(
            &key,
            "actor",
            &item.actor,
            bundle.local_ioc_detail,
        ));
        let ip = escape_html(&mask_if_needed(
            &key,
            "ip",
            &item.ip_address,
            bundle.local_ioc_detail,
        ));
        rows_html.push_str(&format!(
            "<tr data-sev='{}' data-plane='{}'><td><code>{}</code></td><td><span class='badge'>{}</span></td><td><span class='sev sev-{}'>{}</span></td><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td><td><code>{}:{}</code></td><td>{}</td></tr>\n",
            escape_html(&item.severity),
            escape_html(&item.plane),
            escape_html(&unix_ms_to_iso_utc(item.timestamp_ms)),
            escape_html(&item.plane),
            escape_html(&item.severity),
            escape_html(&item.severity),
            escape_html(&item.category),
            actor,
            ip,
            escape_html(&sanitize_source_display(&item.source_file, bundle.local_ioc_detail)),
            item.source_line,
            escape_html(&item.detail),
        ));
    }

    let mut checklist_html = String::new();
    for item in &s.remediation_checklist {
        checklist_html.push_str(&format!("<li>{}</li>\n", escape_html(item)));
    }
    if checklist_html.is_empty() {
        checklist_html.push_str("<li>No immediate high-confidence containment actions triggered in this window.</li>");
    }

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>FDAI Streaming Security Log Analysis Report</title>
<style>
:root {{ --bg:#f8fafc; --card:#ffffff; --fg:#0f172a; --muted:#475569; --border:#d8dee6; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg:#0b1220; --card:#111a2e; --fg:#e2e8f0; --muted:#94a3b8; --border:#25324a; }} }}
body {{ margin:0; padding:24px; font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif; background:var(--bg); color:var(--fg); line-height:1.5; }}
.wrap {{ max-width:1280px; margin:0 auto; display:grid; gap:16px; }}
.card {{ background:var(--card); border:1px solid var(--border); border-radius:10px; padding:16px 18px; }}
.grid {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(190px,1fr)); gap:12px; }}
.kpi-val {{ font-size:24px; font-weight:700; margin-top:4px; }}
.muted {{ color:var(--muted); font-size:13px; }}
.badge {{ display:inline-block; padding:2px 8px; border:1px solid var(--border); border-radius:999px; font-size:11.5px; }}
.sev {{ display:inline-block; padding:2px 8px; border-radius:999px; font-size:11.5px; font-weight:600; }}
.sev-critical {{ background:#fee2e2; color:#991b1b; }}
.sev-high {{ background:#ffedd5; color:#9a3412; }}
.sev-medium {{ background:#fef3c7; color:#92400e; }}
.toolbar {{ display:flex; gap:8px; flex-wrap:wrap; margin-bottom:10px; }}
input,select {{ border:1px solid var(--border); border-radius:6px; padding:6px 10px; background:var(--card); color:var(--fg); font-size:13px; }}
table {{ width:100%; border-collapse:collapse; font-size:12.5px; }}
th,td {{ text-align:left; padding:8px; border-bottom:1px solid var(--border); vertical-align:top; }}
code {{ font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:11.5px; }}
</style>
</head>
<body>
<div class="wrap">
  <div class="card">
    <h1 style="margin:0 0 6px 0;font-size:20px;">FDAI Streaming Security Log Analysis Report</h1>
    <div class="muted">Generated: {gen} · Window: {from_u} ~ {to_u} (buffer {buf}h) · Privacy: {priv_mode}</div>
  </div>
  <div class="grid">
    <div class="card"><div class="muted">Rows Scanned (In-Window)</div><div class="kpi-val">{in_win} / {total}</div></div>
    <div class="card"><div class="muted">Security Signals Emitted</div><div class="kpi-val">{sigs}</div></div>
    <div class="card"><div class="muted">Cross-Plane Bridges (IP / Actor)</div><div class="kpi-val">{ip_b} / {ac_b}</div></div>
    <div class="card"><div class="muted">AP-16 Kill-Chain / Max Score</div><div class="kpi-val">{ap16} · {max_s}</div></div>
  </div>
  <div class="card">
    <h2 style="margin:0 0 10px 0;font-size:16px;">Daily Log Volume &amp; Anomaly Distribution</h2>
    <div style="overflow-x:auto;"><svg width="{svg_w}" height="150" role="img" aria-label="Daily log histogram">{svg_bars}</svg></div>
  </div>
  <div class="card">
    <h2 style="margin:0 0 8px 0;font-size:16px;">Immediate Containment Checklist</h2>
    <ul style="margin:0;padding-left:20px;">{checklist_html}</ul>
  </div>
  <div class="card">
    <h2 style="margin:0 0 10px 0;font-size:16px;">Chronological Forensic Timeline</h2>
    <div class="toolbar">
      <input id="q" type="search" placeholder="Filter actor, IP, category, detail..." aria-label="Filter timeline">
      <select id="sev" aria-label="Severity filter"><option value="">All severities</option><option value="critical">critical</option><option value="high">high</option><option value="medium">medium</option></select>
      <select id="plane" aria-label="Plane filter"><option value="">All planes</option><option value="entra_signin">entra_signin</option><option value="m365_audit">m365_audit</option><option value="arm_activity">arm_activity</option><option value="custom_log">custom_log</option></select>
    </div>
    <div style="overflow-x:auto;">
      <table>
        <thead><tr><th>UTC Time</th><th>Plane</th><th>Severity</th><th>Category</th><th>Actor</th><th>IP</th><th>Source</th><th>Detail</th></tr></thead>
        <tbody id="tb">{rows_html}</tbody>
      </table>
    </div>
  </div>
</div>
<script>
(function(){{
  const q=document.getElementById('q'), sev=document.getElementById('sev'), pl=document.getElementById('plane'), rows=[...document.querySelectorAll('#tb tr')];
  function apply(){{
    const qt=(q.value||'').toLowerCase(), sv=sev.value, pv=pl.value;
    for(const r of rows){{
      const ok=(!sv||r.dataset.sev===sv)&&(!pv||r.dataset.plane===pv)&&(!qt||r.textContent.toLowerCase().includes(qt));
      r.style.display=ok?'':'none';
    }}
  }}
  q.addEventListener('input',apply); sev.addEventListener('change',apply); pl.addEventListener('change',apply);
}})();
</script>
</body>
</html>"#,
        gen = escape_html(&s.generated_at_utc),
        from_u = escape_html(s.from_utc.as_deref().unwrap_or("ALL")),
        to_u = escape_html(s.to_utc.as_deref().unwrap_or("ALL")),
        buf = s.buffer_hours,
        priv_mode = if bundle.local_ioc_detail {
            "Local Forensic Detail (Offline Only)"
        } else {
            "Zero-PII Pseudonymized"
        },
        in_win = s.in_window_rows,
        total = s.total_rows_seen,
        sigs = s.signals_emitted,
        ip_b = s.shared_ip_bridges,
        ac_b = s.shared_actor_bridges,
        ap16 = if s.ap16_killchain_detected { "DETECTED" } else { "None" },
        max_s = s.max_score_x100,
        svg_w = svg_w,
        svg_bars = svg_bars,
        checklist_html = checklist_html,
        rows_html = rows_html,
    )
}

#[must_use]
pub fn render_csv_timeline(bundle: &FullAnalysisBundle) -> String {
    let key = ephemeral_hmac_key(bundle.pseudonym_seed_ms, bundle.summary.total_rows_seen);
    let mut out = String::from("utc_time,plane,severity,score_x100,category,actor,ip_address,source_file,source_line,detail\n");
    let mut combined: Vec<&ForensicEvidenceItem> = bundle
        .cross_plane
        .forensic_timeline
        .iter()
        .chain(bundle.custom_forensic.iter())
        .collect();
    combined.sort_by_key(|i| i.timestamp_ms);
    for item in combined {
        let actor = mask_if_needed(&key, "actor", &item.actor, bundle.local_ioc_detail);
        let ip = mask_if_needed(&key, "ip", &item.ip_address, bundle.local_ioc_detail);
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            escape_csv_cell(&unix_ms_to_iso_utc(item.timestamp_ms)),
            escape_csv_cell(&item.plane),
            escape_csv_cell(&item.severity),
            item.score_x100,
            escape_csv_cell(&item.category),
            escape_csv_cell(&actor),
            escape_csv_cell(&ip),
            escape_csv_cell(&sanitize_source_display(&item.source_file, bundle.local_ioc_detail)),
            item.source_line,
            escape_csv_cell(&item.detail),
        ));
    }
    out
}

pub fn write_zero_pii_summary_json(path: &Path, summary: &ZeroPiiCliLogSummary) -> Result<(), String> {
    let val = serde_json::to_value(summary)
        .map_err(|e| format!("failed to convert Zero-PII summary JSON: {e}"))?;
    check_json_zero_pii(&val, "$")?;
    let json = serde_json::to_string_pretty(&val)
        .map_err(|e| format!("failed to serialize Zero-PII summary JSON: {e}"))?;
    fs::write(path, json).map_err(|e| format!("failed to write `{}`: {e}", path.display()))
}

pub fn parse_report_locale(raw: &str) -> Result<WorkbookLocale, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ko" | "kr" | "ko-kr" => Ok(WorkbookLocale::Ko),
        "en" | "en-us" => Ok(WorkbookLocale::En),
        other => Err(format!(
            "invalid --lang `{other}` (supported: ko, en)"
        )),
    }
}

fn sanitize_text_for_zero_pii(key: &hmac::Key, raw: &str, reveal_local_iocs: bool) -> String {
    if reveal_local_iocs || raw.trim().is_empty() {
        return raw.to_string();
    }
    if !contains_raw_email(raw) && !contains_raw_ipv4(raw) && !contains_raw_ipv6(raw) {
        return raw.to_string();
    }
    let mut out = Vec::new();
    for tok in raw.split_whitespace() {
        if contains_raw_email(tok) {
            out.push(pseudonymize_token(key, "actor", tok));
        } else if contains_raw_ipv4(tok) || contains_raw_ipv6(tok) {
            out.push(pseudonymize_token(key, "ip", tok));
        } else {
            out.push(tok.to_string());
        }
    }
    out.join(" ")
}

#[must_use]
pub fn build_log_cli_summary_input(summary: &ZeroPiiCliLogSummary) -> LogCliSummaryInput {
    let daily_summary = summary
        .daily_summary
        .iter()
        .map(|(day, stats)| {
            (
                day.clone(),
                LogTimeBucketStatsInput {
                    total_rows: stats.total_rows,
                    benign_noise_rows: stats.benign_noise_rows,
                    anomaly_candidate_rows: stats.anomaly_candidate_rows,
                    planes: stats.planes.clone(),
                    hints: stats.hints.clone(),
                },
            )
        })
        .collect();
    let custom_summary = summary.custom_summary.as_ref().map(|cs| LogCustomSummaryInput {
        rows_evaluated: cs.rows_evaluated,
        error_rows: cs.error_rows,
        warning_rows: cs.warning_rows,
        threat_matched_rows: cs.threat_matched_rows,
        threat_rule_hits: cs.threat_rule_hits.clone(),
    });
    let top_pseudonymized_actors = summary
        .top_pseudonymized_actors
        .iter()
        .map(|a| LogPseudonymizedActorInput {
            actor_hmac: a.actor_hmac.clone(),
            hit_count: a.hit_count,
            planes: a.planes.clone(),
        })
        .collect();

    LogCliSummaryInput {
        schema: summary.schema.clone(),
        generated_at_utc: summary.generated_at_utc.clone(),
        tool_version: summary.tool_version.clone(),
        privacy_boundary: summary.privacy_boundary.clone(),
        raw_file_persisted: summary.raw_file_persisted,
        from_utc: summary.from_utc.clone(),
        to_utc: summary.to_utc.clone(),
        buffer_hours: summary.buffer_hours,
        files_scanned: summary.files_scanned,
        total_rows_seen: summary.total_rows_seen,
        in_window_rows: summary.in_window_rows,
        prewarm_rows: summary.prewarm_rows,
        skipped_out_of_window_rows: summary.skipped_out_of_window_rows,
        malformed_rows: summary.malformed_rows,
        elapsed_ms: summary.elapsed_ms,
        planes_detected: summary.planes_detected.clone(),
        signals_emitted: summary.signals_emitted,
        max_score_x100: summary.max_score_x100,
        category_counts: summary.category_counts.clone(),
        daily_summary,
        entra_metrics: summary.entra_metrics.clone(),
        m365_metrics: summary.m365_metrics.clone(),
        arm_metrics: summary.arm_metrics.clone(),
        custom_summary,
        ap16_killchain_detected: summary.ap16_killchain_detected,
        shared_ip_bridges: summary.shared_ip_bridges,
        shared_actor_bridges: summary.shared_actor_bridges,
        extended_148_findings_count: summary.extended_148_findings_count,
        bitemporal_edges_count: summary.bitemporal_edges_count,
        top_pseudonymized_actors,
        sp_secret_tracking: summary.sp_secret_tracking.clone(),
        remediation_checklist: summary.remediation_checklist.clone(),
    }
}

/// Converts cross-plane `SpSecretTrackingEntry` rows into Zero-PII (or offline IOC) Excel inputs (F2).
#[must_use]
pub fn build_sp_secret_tracking_rows(
    entries: &[SpSecretTrackingEntry],
    seed_ms: i64,
    total_rows: u64,
    local_ioc_detail: bool,
) -> Vec<LogSpSecretTrackingInput> {
    let key = ephemeral_hmac_key(seed_ms, total_rows);
    entries
        .iter()
        .map(|e| {
            let sp_id = if local_ioc_detail {
                e.sp_id.clone()
            } else if contains_raw_email(&e.sp_id)
                || contains_raw_ipv4(&e.sp_id)
                || contains_raw_ipv6(&e.sp_id)
            {
                pseudonymize_token(&key, "sp", &e.sp_id)
            } else {
                sanitize_text_for_zero_pii(&key, &e.sp_id, false)
            };
            let raw_key_ref = if !e.key_id.trim().is_empty() {
                e.key_id.trim()
            } else {
                e.thumbprint.trim()
            };
            let key_id = if raw_key_ref.is_empty() {
                String::new()
            } else if local_ioc_detail {
                raw_key_ref.to_string()
            } else {
                pseudonymize_token(&key, "kid", raw_key_ref)
            };
            let added_by = if e.added_by.trim().is_empty() {
                String::new()
            } else {
                mask_if_needed(&key, "actor", &e.added_by, local_ioc_detail)
            };
            LogSpSecretTrackingInput {
                sp_id,
                sp_name: sanitize_text_for_zero_pii(&key, &e.sp_name, local_ioc_detail),
                credential_kind: e.credential_kind.clone(),
                key_id,
                secret_display_name: sanitize_text_for_zero_pii(
                    &key,
                    &e.secret_display_name,
                    local_ioc_detail,
                ),
                added_by,
                added_at_utc: e.added_at_ms.map(unix_ms_to_iso_utc).unwrap_or_default(),
                removed_at_utc: e.removed_at_ms.map(unix_ms_to_iso_utc).unwrap_or_default(),
                sign_in_success_count: e.sign_in_success_count,
                invalid_secret_7000215_count: e.invalid_secret_7000215_count,
                expired_secret_7000222_count: e.expired_secret_7000222_count,
                invalid_cert_count: e.invalid_cert_count,
                distinct_ip_count: e.distinct_ip_count,
                multi_ip_replay_detected: e.multi_ip_replay_detected,
                key_reuse_detected: e.key_reuse_detected,
                ephemeral_detected: e.ephemeral_detected,
                owner_to_cred_detected: e.owner_to_cred_detected,
                risk_tier: e.risk_tier.clone(),
            }
        })
        .collect()
}

#[must_use]
pub fn build_log_forensic_timeline_rows(bundle: &FullAnalysisBundle) -> Vec<LogForensicTimelineRow> {
    let key = ephemeral_hmac_key(bundle.pseudonym_seed_ms, bundle.summary.total_rows_seen);
    let mut combined: Vec<&ForensicEvidenceItem> = bundle
        .cross_plane
        .forensic_timeline
        .iter()
        .chain(bundle.custom_forensic.iter())
        .collect();
    combined.sort_by_key(|i| i.timestamp_ms);

    combined
        .into_iter()
        .map(|item| {
            let source_file = sanitize_source_display(&item.source_file, bundle.local_ioc_detail);
            let source_location = if item.source_line > 0 {
                format!("{source_file}:{}", item.source_line)
            } else {
                source_file
            };
            LogForensicTimelineRow {
                timestamp_utc: unix_ms_to_iso_utc(item.timestamp_ms),
                plane: item.plane.clone(),
                severity: item.severity.clone(),
                category: item.category.clone(),
                score_x100: item.score_x100,
                actor: mask_if_needed(&key, "actor", &item.actor, bundle.local_ioc_detail),
                ip_address: mask_if_needed(&key, "ip", &item.ip_address, bundle.local_ioc_detail),
                country: item.country.clone(),
                app_or_workload: item.app_or_workload.clone(),
                target_resource: sanitize_text_for_zero_pii(
                    &key,
                    &item.target_resource,
                    bundle.local_ioc_detail,
                ),
                source_location,
                detail: sanitize_text_for_zero_pii(&key, &item.detail, bundle.local_ioc_detail),
            }
        })
        .collect()
}

pub fn write_xlsx_report(
    path: &Path,
    bundle: &FullAnalysisBundle,
    locale: WorkbookLocale,
) -> Result<WrittenWorkbookReceipt, String> {
    let summary_input = build_log_cli_summary_input(&bundle.summary);
    let timeline_rows = build_log_forensic_timeline_rows(bundle);
    let opts = LogForensicsXlsxOptions {
        locale,
        local_ioc_detail: bundle.local_ioc_detail,
        timeline_rows,
        max_timeline_rows: DEFAULT_MAX_TIMELINE_ROWS,
        ..LogForensicsXlsxOptions::default()
    };
    let spec = build_log_forensics_workbook_spec(&summary_input, &opts)
        .map_err(|e| format!("failed to build Executive Excel workbook spec: {e}"))?;
    write_xlsx_atomic(&spec, path, true)
        .map_err(|e| format!("failed to write Executive Excel report `{}`: {e}", path.display()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn zero_pii_email_and_ipv6_guards_block_punctuation_prefixed_and_short_forms() {
        assert!(contains_raw_email("user alice@contoso.com."));
        assert!(contains_raw_email("user=mailto:bob@example.org?"));
        assert!(!contains_raw_email("safe summary without email"));

        assert!(contains_raw_ipv6("ip=2001:db8::1"));
        assert!(contains_raw_ipv6("loopback ::1"));
        assert!(contains_raw_ipv6("link fe80::1%eth0"));
        assert!(contains_raw_ipv6("mapped ::ffff:192.0.2.1"));
        assert!(!contains_raw_ipv6("2026-10-01T12:34:56Z"));
    }

    #[test]
    fn sp_secret_tracking_rows_enforce_zero_pii_masking_by_default() {
        let entries = vec![SpSecretTrackingEntry {
            sp_id: String::from("sp-owner@contoso.invalid"),
            sp_name: String::from("Billing Sync from 203.0.113.5"),
            key_id: String::from("11112222-3333-4444-5555-666677778888"),
            credential_kind: String::from("secret"),
            added_by: String::from("admin@contoso.invalid"),
            added_at_ms: Some(1_765_000_000_000),
            secret_display_name: String::from("temp-key-for-admin@contoso.invalid"),
            invalid_secret_7000215_count: 3,
            expired_secret_7000222_count: 1,
            distinct_ip_count: 4,
            multi_ip_replay_detected: true,
            risk_tier: String::from("critical"),
            ..Default::default()
        }];
        let masked = build_sp_secret_tracking_rows(&entries, 1_765_000_000_000, 100, false);
        assert_eq!(masked.len(), 1);
        assert!(!contains_raw_email(&masked[0].sp_id));
        assert!(!contains_raw_email(&masked[0].added_by));
        assert!(!contains_raw_email(&masked[0].secret_display_name));
        assert!(!contains_raw_ipv4(&masked[0].sp_name));
        assert!(masked[0].key_id.starts_with("kid_"));
    }
}
