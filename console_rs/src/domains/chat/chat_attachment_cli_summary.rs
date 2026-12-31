// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP helper for ingesting Zero-PII local CLI log analysis summaries (`fdai.log_cli_summary.v1`)
//! into FDAI Console Chat without transferring raw multi-hundred-GB logs or PII.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use fdai_contracts::xlsx_workbook::WorkbookLocale;
use fdai_xlsx_export::log_forensics::{
    render_log_cli_summary_json_to_xlsx, LogForensicsXlsxOptions,
};
use fdai_xlsx_export::XLSX_CONTENT_TYPE;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::domains::chat::validate_same_origin_write_request;
use crate::AppState;

use super::chat_attachment_analyzer::{AttachmentDetectedKind, ChatAttachmentAnalysis};
use super::{enforce_chat_principal_quota, secure_json_response};
use super::chat_attachment_analyzer::sealed_for;
use crate::access_gate::private_data_viewer;
use crate::repos::chat::{read_sealed, share_sealed};

pub(super) const CLI_SUMMARY_SCHEMA_V1: &str = "fdai.log_cli_summary.v1";
/// A summary holds counts and short lists. Up to 32 of them stay in memory for the Excel export.
pub(super) const MAX_CLI_SUMMARY_BYTES: usize = 4 * 1024 * 1024;
const CLI_SUMMARY_XLSX_CACHE_MAX_ENTRIES: usize = 32;
const CLI_SUMMARY_XLSX_CACHE_TTL_SECS: u64 = 1800;
const SHARED_SUMMARY: &str = "cli-summary";

#[derive(Clone, Debug)]
struct StoredCliSummaryExport {
    created_unix_s: u64,
    filename: String,
    raw_json: Vec<u8>,
}

static CLI_SUMMARY_XLSX_STORE: OnceLock<Mutex<BTreeMap<String, StoredCliSummaryExport>>> =
    OnceLock::new();

fn cli_summary_export_store() -> &'static Mutex<BTreeMap<String, StoredCliSummaryExport>> {
    CLI_SUMMARY_XLSX_STORE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn unix_secs_now_cli_export() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(super) fn store_ephemeral_cli_summary_export(token: &str, filename: &str, raw_json: Vec<u8>) {
    let now_s = unix_secs_now_cli_export();
    if let Ok(mut guard) = cli_summary_export_store().lock() {
        guard.retain(|_, v| now_s.saturating_sub(v.created_unix_s) <= CLI_SUMMARY_XLSX_CACHE_TTL_SECS);
        while guard.len() >= CLI_SUMMARY_XLSX_CACHE_MAX_ENTRIES {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.created_unix_s)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            } else {
                break;
            }
        }
        guard.insert(
            token.to_string(),
            StoredCliSummaryExport {
                created_unix_s: now_s,
                filename: filename.to_string(),
                raw_json,
            },
        );
    }
}

pub(super) fn get_ephemeral_cli_summary_export(token: &str) -> Option<(String, Vec<u8>)> {
    let trimmed = token.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let now_s = unix_secs_now_cli_export();
    let mut guard = cli_summary_export_store().lock().ok()?;
    guard.retain(|_, v| now_s.saturating_sub(v.created_unix_s) <= CLI_SUMMARY_XLSX_CACHE_TTL_SECS);
    guard
        .get(trimmed)
        .map(|entry| (entry.filename.clone(), entry.raw_json.clone()))
}

/// The summary for a download that another console may answer.
pub(super) async fn share_cli_summary_export(state: &AppState, token: &str, filename: &str, raw_json: &[u8]) {
    let content = (filename, String::from_utf8_lossy(raw_json));
    share_sealed(&state.db, SHARED_SUMMARY, token, &content, CLI_SUMMARY_XLSX_CACHE_TTL_SECS).await;
}

async fn cli_summary_export_of(state: &AppState, headers: &HeaderMap, token: &str) -> Option<(String, Vec<u8>)> {
    let token = &sealed_for(&private_data_viewer(state, headers).await, token);
    if let Some(own) = get_ephemeral_cli_summary_export(token) {
        return Some(own);
    }
    let (filename, json): (String, String) = read_sealed(&state.db, SHARED_SUMMARY, token).await?;
    Some((filename, json.into_bytes()))
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct CliLogSummaryAttachment {
    pub(super) from_utc: String,
    pub(super) to_utc: String,
    pub(super) buffer_hours: u64,
    pub(super) files_scanned: u64,
    pub(super) total_rows_seen: u64,
    pub(super) in_window_rows: u64,
    pub(super) prewarm_rows: u64,
    pub(super) skipped_out_of_window_rows: u64,
    pub(super) malformed_rows: u64,
    pub(super) planes_detected: Vec<String>,
    pub(super) ap16_killchain_detected: bool,
    pub(super) shared_ip_bridges: u64,
    pub(super) shared_actor_bridges: u64,
    pub(super) extended_148_findings_count: u64,
    pub(super) bitemporal_edges_count: u64,
    pub(super) entra_metrics: BTreeMap<String, u64>,
    pub(super) m365_metrics: BTreeMap<String, u64>,
    pub(super) arm_metrics: BTreeMap<String, u64>,
    pub(super) custom_metrics: BTreeMap<String, u64>,
    pub(super) custom_threat_rule_hits: BTreeMap<String, u64>,
    pub(super) top_pseudonymized_actors: Vec<(String, u64, Vec<String>)>,
    pub(super) remediation_checklist: Vec<String>,
    pub(super) export_token: Option<String>,
}

pub(super) fn is_cli_log_summary_json(val: &Value) -> bool {
    val.get("schema")
        .and_then(Value::as_str)
        .is_some_and(|s| s == CLI_SUMMARY_SCHEMA_V1)
}

fn contains_raw_email_token(s: &str) -> bool {
    for tok in s.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>'));
        if let Some((local, domain)) = cleaned.split_once('@') {
            if !local.is_empty()
                && domain.contains('.')
                && domain.len() >= 4
                && !domain.starts_with('.')
                && !domain.ends_with('.')
            {
                return true;
            }
        }
    }
    false
}

fn contains_raw_ipv4_token(s: &str) -> bool {
    for tok in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok()) {
            return true;
        }
    }
    false
}

fn contains_raw_ipv6_token(s: &str) -> bool {
    for tok in s.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>'));
        if cleaned.len() < 4 || cleaned.contains('T') || cleaned.contains('t') {
            continue;
        }
        let colon_count = cleaned.bytes().filter(|&b| b == b':').count();
        if colon_count < 2 {
            continue;
        }
        let looks_hex_v6 = cleaned.bytes().all(|b| b.is_ascii_hexdigit() || b == b':');
        if looks_hex_v6 && (cleaned.contains("::") || colon_count >= 5) {
            return true;
        }
    }
    false
}

fn check_value_zero_pii(val: &Value, path: &str) -> Result<(), String> {
    match val {
        Value::String(s) => {
            if contains_raw_email_token(s) {
                return Err(format!(
                    "Zero-PII guard rejected CLI summary: raw email/UPN detected at `{path}`"
                ));
            }
            if contains_raw_ipv4_token(s) {
                return Err(format!(
                    "Zero-PII guard rejected CLI summary: raw IPv4 address detected at `{path}`"
                ));
            }
            if contains_raw_ipv6_token(s) {
                return Err(format!(
                    "Zero-PII guard rejected CLI summary: raw IPv6 address detected at `{path}`"
                ));
            }
            Ok(())
        }
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                check_value_zero_pii(item, &format!("{path}[{idx}]"))?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map {
                if k == "tool_version" || k == "schema" {
                    continue;
                }
                check_value_zero_pii(v, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn extract_u64_map(val: &Value, key: &str) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    if let Some(obj) = val.get(key).and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(n) = v.as_u64() {
                out.insert(k.clone(), n);
            }
        }
    }
    out
}

pub(super) fn parse_cli_log_summary_attachment(
    filename: String,
    val: &Value,
    elapsed_ms: u64,
) -> Result<ChatAttachmentAnalysis, String> {
    if val.get("privacy_boundary").and_then(Value::as_str) != Some("zero_pii_local_cli_summary") {
        return Err(String::from(
            "CLI summary rejected: missing privacy_boundary=\"zero_pii_local_cli_summary\"",
        ));
    }
    if val.get("raw_file_persisted").and_then(Value::as_bool) != Some(false) {
        return Err(String::from(
            "CLI summary rejected: raw_file_persisted must be false",
        ));
    }
    check_value_zero_pii(val, "$")?;

    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(obj) = val.get("category_counts").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(n) = v.as_u64() {
                category_counts.insert(k.clone(), usize::try_from(n).unwrap_or(usize::MAX));
            }
        }
    }
    let planes_detected: Vec<String> = val
        .get("planes_detected")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .take(16)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let top_pseudonymized_actors: Vec<(String, u64, Vec<String>)> = val
        .get("top_pseudonymized_actors")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(20)
                .filter_map(|item| {
                    let hmac_id = item.get("actor_hmac")?.as_str()?.to_string();
                    let hits = item.get("hit_count")?.as_u64().unwrap_or(0);
                    let pls = item
                        .get("planes")
                        .and_then(Value::as_array)
                        .map(|p| {
                            p.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    Some((hmac_id, hits, pls))
                })
                .collect()
        })
        .unwrap_or_default();

    let remediation_checklist: Vec<String> = val
        .get("remediation_checklist")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .take(24)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let total_rows_seen = val.get("total_rows_seen").and_then(Value::as_u64).unwrap_or(0);
    let in_window_rows = val.get("in_window_rows").and_then(Value::as_u64).unwrap_or(0);
    let signals_emitted = usize::try_from(
        val.get("signals_emitted").and_then(Value::as_u64).unwrap_or(0),
    )
    .unwrap_or(usize::MAX);
    let max_score = u32::try_from(
        val.get("max_score_x100").and_then(Value::as_u64).unwrap_or(0),
    )
    .unwrap_or(u32::MAX);

    let cli_summary = CliLogSummaryAttachment {
        from_utc: val
            .get("from_utc")
            .and_then(Value::as_str)
            .unwrap_or("ALL")
            .to_string(),
        to_utc: val
            .get("to_utc")
            .and_then(Value::as_str)
            .unwrap_or("ALL")
            .to_string(),
        buffer_hours: val.get("buffer_hours").and_then(Value::as_u64).unwrap_or(12),
        files_scanned: val.get("files_scanned").and_then(Value::as_u64).unwrap_or(1),
        total_rows_seen,
        in_window_rows,
        prewarm_rows: val.get("prewarm_rows").and_then(Value::as_u64).unwrap_or(0),
        skipped_out_of_window_rows: val
            .get("skipped_out_of_window_rows")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        malformed_rows: val
            .get("malformed_rows")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        planes_detected,
        ap16_killchain_detected: val
            .get("ap16_killchain_detected")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        shared_ip_bridges: val.get("shared_ip_bridges").and_then(Value::as_u64).unwrap_or(0),
        shared_actor_bridges: val
            .get("shared_actor_bridges")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        extended_148_findings_count: val
            .get("extended_148_findings_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        bitemporal_edges_count: val
            .get("bitemporal_edges_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        entra_metrics: extract_u64_map(val, "entra_metrics"),
        m365_metrics: extract_u64_map(val, "m365_metrics"),
        arm_metrics: extract_u64_map(val, "arm_metrics"),
        custom_metrics: {
            let mut m = BTreeMap::new();
            if let Some(cs) = val.get("custom_summary").and_then(Value::as_object) {
                for k in ["rows_evaluated", "error_rows", "warning_rows", "threat_matched_rows"] {
                    if let Some(n) = cs.get(k).and_then(Value::as_u64) {
                        m.insert(k.to_string(), n);
                    }
                }
            }
            m
        },
        custom_threat_rule_hits: val
            .get("custom_summary")
            .map(|cs| extract_u64_map(cs, "threat_rule_hits"))
            .unwrap_or_default(),
        top_pseudonymized_actors,
        remediation_checklist,
        export_token: None,
    };

    Ok(ChatAttachmentAnalysis {
        filename,
        format: String::from("json"),
        detected_kind: AttachmentDetectedKind::FdaiCliLogSummary,
        records_evaluated: usize::try_from(in_window_rows.max(total_rows_seen)).unwrap_or(usize::MAX),
        column_names: vec![
            String::from("schema"),
            String::from("planes_detected"),
            String::from("category_counts"),
            String::from("remediation_checklist"),
        ],
        elapsed_ms,
        entra_summary: None,
        m365_summary: None,
        arm_summary: None,
        cli_summary: Some(cli_summary),
        easm_summary: None,
        entra_category_counts: category_counts,
        entra_signals_emitted: signals_emitted,
        entra_max_score_x100: max_score,
        general_summary: None,
        document: None,
    })
}

pub(super) fn render_cli_log_summary_markdown(
    analysis: &ChatAttachmentAnalysis,
    s: &CliLogSummaryAttachment,
    english: bool,
) -> String {
    let mut md = String::new();
    let planes = if s.planes_detected.is_empty() {
        String::from("none")
    } else {
        s.planes_detected.join(", ")
    };
    let is_critical = s.ap16_killchain_detected || analysis.entra_max_score_x100 >= 900;

    if english {
        md.push_str(&format!(
            "### Local CLI Streaming Log Summary Briefing (`{}`)\n\n",
            analysis.filename
        ));
        md.push_str(&format!(
            "- **Privacy boundary**: Zero-PII CLI bridge verified (`schema=fdai.log_cli_summary.v1`, `raw_file_persisted=false`, zero raw UPN/IP accepted)\n\
             - **Window & Scale**: `{}` ~ `{}` (pre-warm buffer `{}h`) · **{}** total rows across **{}** file(s) (**{}** in-window, **{}** pre-warm, **{}** skipped)\n\
             - **Planes & Kill-Chain**: `{}` · **{}** security signals (max score `{}`) · Cross-Plane `AP-16`: **{}** (shared IP bridges `{}`, shared actor bridges `{}`, Extended-148 `{}`, bitemporal edges `{}`)\n\
             - **Overall verdict**: {}\n\n",
            s.from_utc,
            s.to_utc,
            s.buffer_hours,
            s.total_rows_seen,
            s.files_scanned,
            s.in_window_rows,
            s.prewarm_rows,
            s.skipped_out_of_window_rows,
            planes,
            analysis.entra_signals_emitted,
            analysis.entra_max_score_x100,
            if s.ap16_killchain_detected { "DETECTED" } else { "None" },
            s.shared_ip_bridges,
            s.shared_actor_bridges,
            s.extended_148_findings_count,
            s.bitemporal_edges_count,
            if is_critical {
                "**CRITICAL multi-plane compromise / kill-chain indicators detected — immediate containment recommended**"
            } else if analysis.entra_signals_emitted > 0 {
                "**Suspicious activity detected — prioritized triage recommended**"
            } else {
                "**No high-confidence attack pattern detected in this window**"
            }
        ));
    } else {
        md.push_str(&format!(
            "### 로컬 CLI 대용량 스트리밍 로그 요약 브리핑 (`{}`)\n\n",
            analysis.filename
        ));
        md.push_str(&format!(
            "- **보안·프라이버시 경계**: Zero-PII CLI 요약 계약 검증 완료 (`schema=fdai.log_cli_summary.v1`, `raw_file_persisted=false`, 원시 UPN/IP 비포함)\n\
             - **분석 기간·규모**: `{}` ~ `{}` (경계 버퍼 `{}h`) · 총 **{}행** ({}개 파일 · 기간 내 **{}행**, 프리워밍 **{}행**, 범위 외 스킵 **{}행**)\n\
             - **감지 플레인·교차 킬체인**: `{}` · 보안 시그널 **{}건** (최고 점수 `{}`) · `AP-16` 교차 킬체인: **{}** (공유 IP 브리지 `{}`, 공유 행위자 브리지 `{}`, 확장 148 탐지 `{}`, 양시점 엣지 `{}`)\n\
             - **종합 판정**: {}\n\n",
            s.from_utc,
            s.to_utc,
            s.buffer_hours,
            s.total_rows_seen,
            s.files_scanned,
            s.in_window_rows,
            s.prewarm_rows,
            s.skipped_out_of_window_rows,
            planes,
            analysis.entra_signals_emitted,
            analysis.entra_max_score_x100,
            if s.ap16_killchain_detected { "탐지됨" } else { "미탐지" },
            s.shared_ip_bridges,
            s.shared_actor_bridges,
            s.extended_148_findings_count,
            s.bitemporal_edges_count,
            if is_critical {
                "**긴급(Critical) 다중 플레인 침해·킬체인 징후 탐지 — 즉시 격리·조치 권장 사항**"
            } else if analysis.entra_signals_emitted > 0 {
                "**의심 보안 활동 탐지 — 우선 트리아지 권장 사항**"
            } else {
                "**선택 구간에서 고신뢰 공격 패턴 미탐지**"
            }
        ));
    }

    if !analysis.entra_category_counts.is_empty() {
        md.push_str(if english {
            "| Threat Category | Signal Count |\n|---|---:|\n"
        } else {
            "| 위협 카테고리 | 탐지 건수 |\n|---|---:|\n"
        });
        for (cat, cnt) in &analysis.entra_category_counts {
            md.push_str(&format!("| `{cat}` | {cnt} |\n"));
        }
        md.push('\n');
    }

    if s.malformed_rows > 0 {
        md.push_str(&format!(
            "- **{}**: {}\n\n",
            if english { "Malformed lines skipped" } else { "손상 행 건너뜀" },
            s.malformed_rows
        ));
    }
    for (title_ko, title_en, metrics) in [
        ("Entra Sign-in 세부 지표", "Entra Sign-in Metrics", &s.entra_metrics),
        ("M365 통합 감사 세부 지표", "M365 Unified Audit Metrics", &s.m365_metrics),
        ("Azure ARM 활동 세부 지표", "Azure ARM Activity Metrics", &s.arm_metrics),
        ("사용자 정의 로그 세부 지표", "Custom Log Metrics", &s.custom_metrics),
        ("사용자 정의 위협 시그니처 히트", "Custom Threat Rule Hits", &s.custom_threat_rule_hits),
    ] {
        if !metrics.is_empty() {
            md.push_str(&format!(
                "**{}**\n| {} | {} |\n|---|---:|\n",
                if english { title_en } else { title_ko },
                if english { "Metric" } else { "지표" },
                if english { "Count" } else { "건수" }
            ));
            for (k, v) in metrics {
                md.push_str(&format!("| `{k}` | {v} |\n"));
            }
            md.push('\n');
        }
    }

    if !s.top_pseudonymized_actors.is_empty() {
        md.push_str(if english {
            "| Pseudonymized Actor (HMAC) | Hits | Planes |\n|---|---:|---|\n"
        } else {
            "| 익명 행위자 (HMAC) | 탐지 횟수 | 관여 플레인 |\n|---|---:|---|\n"
        });
        for (hmac_id, hits, pls) in s.top_pseudonymized_actors.iter().take(10) {
            md.push_str(&format!("| `{hmac_id}` | {hits} | `{}` |\n", pls.join(", ")));
        }
        md.push('\n');
    }

    if !s.remediation_checklist.is_empty() {
        md.push_str(if english {
            "**Immediate Containment Checklist (Read-Only Advisory · HIL approval required for mutations):**\n"
        } else {
            "**즉시 대응 체크리스트 (조회 전용 권장 사항 · 실제 변경은 HIL 승인 필요):**\n"
        });
        for item in &s.remediation_checklist {
            md.push_str(&format!("- [ ] {item}\n"));
        }
        md.push('\n');
    }

    if let Some(ref token) = s.export_token {
        let ko_href = format!("/api/v1/chat/attachments/{token}/export.xlsx?lang=ko");
        let en_href = format!("/api/v1/chat/attachments/{token}/export.xlsx?lang=en");
        if english {
            md.push_str(&format!(
                "**Executive Excel (.xlsx) Report**: [Download Executive Excel (.xlsx)]({en_href}) · [한국어 (.xlsx)]({ko_href}) *(Zero-PII · the summary is kept encrypted for 30 minutes)*\n\n"
            ));
        } else {
            md.push_str(&format!(
                "**Executive Excel (.xlsx) 보고서**: [Executive Excel (.xlsx) 다운로드 (한국어)]({ko_href}) · [English (.xlsx)]({en_href}) *(Zero-PII · 요약은 암호화해 30분 보관)*\n\n"
            ));
        }
    }

    md.push_str(if english {
        "_Tip: Inspect exact raw UPN/IP/line pointers inside your offline HTML/XLSX report generated by `fdai-log --local-ioc-detail`, while using this Console Chat for executive reporting and Conditional Access / remediation playbooks._\n"
    } else {
        "_안내: 원시 계정(UPN)·IP·행 번호 포인터는 로컬 PC에서 `fdai-log --local-ioc-detail`로 생성한 오프라인 HTML/XLSX 리포트에서 확인하고, 이 콘솔 채팅에서는 경영진 보고서·온톨로지 영향 범위·조건부 액세스 대응 플레이북 초안을 이어서 작성할 수 있습니다._\n"
    });
    md
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct CliSummaryXlsxQuery {
    pub(super) lang: Option<String>,
}

fn parse_xlsx_locale(lang: Option<&str>) -> WorkbookLocale {
    match lang.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("en" | "en-us") => WorkbookLocale::En,
        _ => WorkbookLocale::Ko,
    }
}

fn sanitize_xlsx_download_filename(raw_filename: &str, locale: WorkbookLocale) -> String {
    let base = raw_filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("fdai-log-summary");
    let stem = base
        .strip_suffix(".json")
        .or_else(|| base.strip_suffix(".JSON"))
        .unwrap_or(base);
    let mut clean: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    clean = clean.trim_matches('-').chars().take(64).collect();
    if clean.is_empty() {
        clean = String::from("fdai-log-summary");
    }
    let lang_suffix = match locale {
        WorkbookLocale::Ko => "ko",
        WorkbookLocale::En => "en",
    };
    format!("{clean}-executive-{lang_suffix}.xlsx")
}

fn build_xlsx_binary_response(
    raw_filename: &str,
    xlsx_bytes: Vec<u8>,
    locale: WorkbookLocale,
) -> Response {
    let download_name = sanitize_xlsx_download_filename(raw_filename, locale);
    let disposition = format!("attachment; filename=\"{download_name}\"");
    let mut resp = (StatusCode::OK, xlsx_bytes).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(XLSX_CONTENT_TYPE),
    );
    if let Ok(val) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::HeaderName::from_static("x-fdai-xlsx-engine"),
        HeaderValue::from_static("rust-xlsxwriter"),
    );
    headers.insert(
        header::HeaderName::from_static("x-fdai-privacy-boundary"),
        HeaderValue::from_static("zero_pii_local_cli_summary"),
    );
    headers.insert(
        header::HeaderName::from_static("x-fdai-raw-file-persisted"),
        HeaderValue::from_static("encrypted-30m"),
    );
    resp
}

pub(super) async fn api_chat_attachment_export_xlsx(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<CliSummaryXlsxQuery>,
) -> Response {
    let Some((filename, raw_json)) = cli_summary_export_of(&state, &headers, &token).await else {
        return secure_json_response(
            StatusCode::NOT_FOUND,
            json!({
                "ok": false,
                "error": {
                    "status": 404,
                    "code": "cli_summary_export_not_found",
                    "message": "Zero-PII CLI summary export token not found or expired"
                }
            }),
        );
    };
    let locale = parse_xlsx_locale(query.lang.as_deref());
    let rendered = tokio::task::spawn_blocking(move || {
        let opts = LogForensicsXlsxOptions {
            locale,
            local_ioc_detail: false,
            ..LogForensicsXlsxOptions::default()
        };
        render_log_cli_summary_json_to_xlsx(&raw_json, &opts)
    })
    .await;

    match rendered {
        Ok(Ok((_spec, xlsx_bytes))) => build_xlsx_binary_response(&filename, xlsx_bytes, locale),
        Ok(Err(err)) => secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": {
                    "status": 400,
                    "code": "cli_summary_xlsx_export_failed",
                    "message": err.to_string()
                }
            }),
        ),
        Err(_) => secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "ok": false,
                "error": {
                    "status": 500,
                    "code": "cli_summary_xlsx_worker_failed",
                    "message": "Executive Excel renderer worker interrupted"
                }
            }),
        ),
    }
}

pub(super) async fn api_chat_cli_summary_post_export_xlsx(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CliSummaryXlsxQuery>,
    body: Bytes,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "error": code, "execution_authority": false }),
        );
    }
    if let Some(resp) = enforce_chat_principal_quota(&state, &headers).await {
        return resp;
    }
    if body.is_empty() {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": {
                    "status": 400,
                    "code": "empty_cli_summary",
                    "message": "fdai.log_cli_summary.v1 payload is empty"
                }
            }),
        );
    }
    let filename = headers
        .get("x-fdai-filename")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| String::from("fdai-log-summary.json"));
    let locale = parse_xlsx_locale(query.lang.as_deref());
    let rendered = tokio::task::spawn_blocking(move || {
        let opts = LogForensicsXlsxOptions {
            locale,
            local_ioc_detail: false,
            ..LogForensicsXlsxOptions::default()
        };
        render_log_cli_summary_json_to_xlsx(&body, &opts)
    })
    .await;

    match rendered {
        Ok(Ok((_spec, xlsx_bytes))) => build_xlsx_binary_response(&filename, xlsx_bytes, locale),
        Ok(Err(err)) => secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": {
                    "status": 400,
                    "code": "cli_summary_xlsx_export_failed",
                    "message": err.to_string()
                }
            }),
        ),
        Err(_) => secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "ok": false,
                "error": {
                    "status": 500,
                    "code": "cli_summary_xlsx_worker_failed",
                    "message": "Executive Excel renderer worker interrupted"
                }
            }),
        ),
    }
}
