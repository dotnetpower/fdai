//! Ephemeral in-memory attachment analyzer for FDAI Console Chat (`.csv`, `.xlsx`, `.json`, `.jsonl`).
//!
//! Security & privacy invariants:
//! - Zero disk persistence and zero raw-row logging: raw file bytes live ONLY inside the request stack
//!   frame and are dropped immediately after analysis.
//! - Only the result is kept, for a short time. Between consoles it travels through the database,
//!   encrypted with the token that only the uploader got (`repos::chat::share_sealed`).
//! - Zero raw PII in stored/returned summaries: never stores UPNs, emails, IP addresses, tenant IDs,
//!   or raw cell values in the one-time analysis cache.
//! - Zero external XLSX crate bloat: Pure-Rust ZIP Central-Directory + OOXML XML reader using
//!   `flate2::read::DeflateDecoder` with strict ZIP-bomb ceilings (entry cap, uncompressed byte cap,
//!   row/column caps).
//! - Routes Entra ID Sign-in schemas directly into `fdai_domain_core::subscription_security_shield`
//!   (`evaluate_entra_signin_records` / `evaluate_entra_signin_csv`) and profiles general tabular files.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::domains::chat::validate_same_origin_write_request;
use crate::AppState;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::chat_attachment_cli_summary::{
    is_cli_log_summary_json, parse_cli_log_summary_attachment, render_cli_log_summary_markdown,
    share_cli_summary_export,
    store_ephemeral_cli_summary_export, CliLogSummaryAttachment, MAX_CLI_SUMMARY_BYTES,
};
use super::chat_attachment_easm::{
    render_easm_attachment_markdown, share_easm_export, store_ephemeral_easm_export, summarize_easm_csv_attachment,
    EasmAttachmentSummary,
};
use super::chat_attachment_m365::{
    is_m365_audit_json_record, render_m365_audit_markdown, summarize_m365_audit_report,
};
use fdai_domain_core::subscription_security_shield::external_attack_surface::is_easm_inventory_headers;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use fdai_domain_core::subscription_security_shield::entra_signin_detector::{
    evaluate_entra_signin_csv, evaluate_entra_signin_records, parse_entra_signin_record_from_json,
    parse_iso8601_utc_ms, parse_rfc4180_csv_row, parse_risk_event_tokens_str,
    EntraSignInDetectionReport, EntraSignInDetectionSummary, EntraSignInRecord,
    MAX_CSV_ROWS_PARSED,
};
use fdai_domain_core::subscription_security_shield::m365_audit_detector::{
    evaluate_m365_audit_csv, evaluate_m365_audit_records, evaluate_m365_audit_rows,
    is_m365_audit_headers, parse_m365_audit_record_from_json, M365AuditDetectionSummary,
    M365AuditRecord,
};
use flate2::read::DeflateDecoder;
use super::chat_attachment_document::{read_document, AttachedDocument};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{enforce_chat_principal_quota, sanitize_attachment_name, secure_json_response};

pub(super) const MAX_CHAT_ATTACHMENT_BYTES: usize = 160 * 1024 * 1024;
/// A presentation has several files for each slide and picture.
const MAX_XLSX_ZIP_ENTRIES: usize = 4096;
const MAX_XLSX_ENTRY_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const MAX_XLSX_TOTAL_UNCOMPRESSED_BYTES: usize = 256 * 1024 * 1024;
const MAX_XLSX_CELL_BYTES: usize = 256 * 1024 * 1024;
const MAX_XLSX_COLS: usize = 256;
const MAX_XML_ENTITY_BYTES: usize = 16;
const XLSX_FIRST_SHEET: &str = "xl/worksheets/sheet1.xml";
const MAX_GENERAL_TABLE_ROWS: usize = 250_000;
const EPHEMERAL_CACHE_MAX_ENTRIES: usize = 16;
const EPHEMERAL_CACHE_TTL_SECS: u64 = 120;
const SHARED_ANALYSIS: &str = "analysis";

static EPHEMERAL_STORE: OnceLock<Mutex<BTreeMap<String, StoredEphemeralAnalysis>>> =
    OnceLock::new();

#[derive(Clone, Debug)]
struct StoredEphemeralAnalysis {
    created_unix_s: u64,
    analysis: ChatAttachmentAnalysis,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum AttachmentDetectedKind {
    EntraSignInLog,
    M365UnifiedAuditLog,
    ArmActivityLog,
    FdaiCliLogSummary,
    EasmInventoryCsv,
    GeneralTable,
    JsonRecords,
    Document,
}

impl AttachmentDetectedKind {
    pub(super) const fn as_str(&self) -> &'static str {
        match self {
            Self::EntraSignInLog => "entra_signin_log",
            Self::M365UnifiedAuditLog => "m365_unified_audit_log",
            Self::ArmActivityLog => "arm_activity_log",
            Self::FdaiCliLogSummary => "fdai_cli_log_summary",
            Self::EasmInventoryCsv => "easm_inventory_csv",
            Self::GeneralTable => "general_table",
            Self::JsonRecords => "json_records",
            Self::Document => "document",
        }
    }
}

/// Zero-PII quantitative summary of an ephemeral ARM Activity Log JSON attachment.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct ArmActivityAttachmentSummary {
    pub(super) records_evaluated: usize,
    pub(super) distinct_subscriptions: usize,
    pub(super) ai_accounts_created: usize,
    pub(super) ai_deployments_created: usize,
    pub(super) ai_listkeys_calls: usize,
    pub(super) cross_sub_ai_sprawl_actors: usize,
    pub(super) ai_dataplane_blindspots: usize,
    pub(super) distilled_bitemporal_edges: usize,
    pub(super) ap16_killchain_detected: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct GeneralColumnStat {
    pub(super) name: String,
    pub(super) non_empty: usize,
    pub(super) numeric_count: usize,
    pub(super) numeric_min: Option<f64>,
    pub(super) numeric_max: Option<f64>,
    pub(super) error_like_count: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct GeneralTableSummary {
    pub(super) row_count: usize,
    pub(super) column_count: usize,
    pub(super) column_stats: Vec<GeneralColumnStat>,
    pub(super) error_row_count: usize,
    pub(super) warning_row_count: usize,
    pub(super) threat_matched_rows: usize,
    pub(super) threat_rule_hits: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct ChatAttachmentAnalysis {
    pub(super) filename: String,
    pub(super) format: String,
    pub(super) detected_kind: AttachmentDetectedKind,
    pub(super) records_evaluated: usize,
    pub(super) column_names: Vec<String>,
    pub(super) elapsed_ms: u64,
    pub(super) entra_summary: Option<EntraSignInDetectionSummary>,
    pub(super) m365_summary: Option<M365AuditDetectionSummary>,
    pub(super) arm_summary: Option<ArmActivityAttachmentSummary>,
    pub(super) cli_summary: Option<CliLogSummaryAttachment>,
    pub(super) easm_summary: Option<EasmAttachmentSummary>,
    pub(super) entra_category_counts: BTreeMap<String, usize>,
    pub(super) entra_signals_emitted: usize,
    pub(super) entra_max_score_x100: u32,
    pub(super) general_summary: Option<GeneralTableSummary>,
    pub(super) document: Option<AttachedDocument>,
}

fn unix_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn ephemeral_store() -> &'static Mutex<BTreeMap<String, StoredEphemeralAnalysis>> {
    EPHEMERAL_STORE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The token alone opens an uploaded file's reports, so it must not be guessable from another one.
/// `None` when the system has no randomness to give.
fn allocate_ephemeral_token() -> Option<(u64, String)> {
    use fdai_http_runtime::ring::rand::{SecureRandom as _, SystemRandom};

    let mut random = [0_u8; 16];
    SystemRandom::new().fill(&mut random).ok()?;
    let nonce = fdai_contracts::digest::hex_lower(&random);
    Some((unix_secs_now(), format!("att-{nonce}")))
}

fn store_ephemeral_analysis_with_token(now_s: u64, token: &str, analysis: ChatAttachmentAnalysis) {
    if let Ok(mut guard) = ephemeral_store().lock() {
        guard.retain(|_, v| now_s.saturating_sub(v.created_unix_s) <= EPHEMERAL_CACHE_TTL_SECS);
        while guard.len() >= EPHEMERAL_CACHE_MAX_ENTRIES {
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
            StoredEphemeralAnalysis {
                created_unix_s: now_s,
                analysis,
            },
        );
    }
}

#[cfg(test)]
pub(super) fn store_ephemeral_analysis(analysis: ChatAttachmentAnalysis) -> String {
    let (now_s, token) = allocate_ephemeral_token().expect("system randomness");
    store_ephemeral_analysis_with_token(now_s, &token, analysis);
    token
}

pub(super) fn extract_attachment_token_from_json(val: &Value) -> Option<String> {
    val.get("attachment_analysis_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(str::to_string)
}

pub(super) async fn emit_ephemeral_attachment_sse(
    att: &ChatAttachmentAnalysis,
    prompt: &str,
    english: bool,
    tx: &tokio::sync::mpsc::Sender<axum::response::sse::Event>,
) -> Option<super::UpstreamStreamResult> {
    let att_md = render_attachment_analysis_markdown(att, prompt, english);
    let att_step = json!({
        "step": 2,
        "total": 2,
        "phase": "attachment_analysis",
        "title": if english {
            "Attachment analysis (the file itself is not stored)"
        } else {
            "첨부 파일 분석 (원본 파일은 저장하지 않음)"
        },
        "status": "done",
        "duration_ms": att.elapsed_ms,
        "summary": format!(
            "{} ({}) · {} rows · {}",
            att.filename,
            att.format.to_ascii_uppercase(),
            att.records_evaluated,
            att.detected_kind.as_str()
        )
    });
    let _ = tx
        .send(super::make_sse_event("trajectory", &att_step))
        .await;
    if tx
        .send(super::make_sse_event("delta", &json!({ "text": att_md })))
        .await
        .is_err()
    {
        return None;
    }
    Some(super::UpstreamStreamResult {
        reachable: true,
        status: 200,
        answer: Some(att_md),
        model: Some(String::from("fdai-t0-ephemeral-attachment-analyzer")),
        source: Some(String::from("fdai-ephemeral-memory-only")),
        usage: Some(json!({
            "input_tokens": 0,
            "output_tokens": 0,
            "total_tokens": 0,
            "cost_usd": 0.0,
            "tier": "t0"
        })),
        verification: Some(json!({
            "status": "ephemeral_memory_verified",
            "epistemic_mode": "ephemeral_attachment_analysis",
            "raw_file_persisted": false,
            "detected_kind": att.detected_kind.as_str(),
            "records_evaluated": att.records_evaluated,
            "signals_emitted": att.entra_signals_emitted,
            "retries_used": 0,
            "tier": "t0",
            "fast_path": true,
            "execution_authority": false
        })),
        prompt: None,
        elapsed_ms: att.elapsed_ms,
    })
}

pub(super) fn take_ephemeral_analysis(token: &str) -> Option<ChatAttachmentAnalysis> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let now_s = unix_secs_now();
    let mut guard = ephemeral_store().lock().ok()?;
    guard.retain(|_, v| now_s.saturating_sub(v.created_unix_s) <= EPHEMERAL_CACHE_TTL_SECS);
    guard.remove(trimmed).map(|entry| entry.analysis)
}

/// The result of an upload, used once. The file may have gone to another console than the question.
pub(super) async fn take_attachment_analysis(db: &crate::db::DbHandle, token: &str) -> Option<ChatAttachmentAnalysis> {
    let shared = crate::repos::chat::take_sealed(db, SHARED_ANALYSIS, token).await;
    take_ephemeral_analysis(token).or(shared)
}

/// The turn whose upload has no result any more. Answering without the file would look like an answer
/// about it.
pub(super) fn lost_attachment_answer(english: bool) -> super::UpstreamStreamResult {
    super::UpstreamStreamResult {
        reachable: true,
        status: 200,
        answer: Some(String::from(if english {
            "The result of the attached file is no longer available. It is kept for two minutes and used once. Attach the file again and send the question."
        } else {
            "첨부 파일의 분석 결과를 더는 찾을 수 없습니다. 분석 결과는 2분 동안만 보관하고 한 번만 사용합니다. 파일을 다시 첨부해 질문을 보내 주세요."
        })),
        model: Some(String::from("fdai-t0-ephemeral-attachment-analyzer")),
        source: Some(String::from("fdai-ephemeral-memory-only")),
        usage: None,
        verification: Some(json!({
            "status": "not-measured",
            "epistemic_mode": "ephemeral_attachment_analysis",
            "reason_code": "attachment_result_expired",
            "execution_authority": false
        })),
        prompt: None,
        elapsed_ms: 0,
    }
}

fn read_le_u16(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_le_u32(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// A wanted name that ends with `*` stands for every name with that start.
pub(super) fn extract_zip_entries_bounded(
    zip_bytes: &[u8],
    wanted: &[&str],
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if zip_bytes.len() < 22 || !zip_bytes.starts_with(b"PK") {
        return Err(String::from("invalid XLSX/ZIP signature"));
    }
    let search_start = zip_bytes.len().saturating_sub(65_557);
    let mut eocd_off: Option<usize> = None;
    let mut pos = zip_bytes.len().saturating_sub(22);
    loop {
        if read_le_u32(zip_bytes, pos) == Some(0x0605_4b50) {
            eocd_off = Some(pos);
            break;
        }
        if pos <= search_start {
            break;
        }
        pos -= 1;
    }
    let eocd =
        eocd_off.ok_or_else(|| String::from("XLSX ZIP End-of-Central-Directory not found"))?;
    let total_entries = usize::from(
        read_le_u16(zip_bytes, eocd + 10)
            .ok_or_else(|| String::from("truncated XLSX EOCD entry count"))?,
    );
    if total_entries > MAX_XLSX_ZIP_ENTRIES {
        return Err(format!(
            "XLSX archive exceeds entry ceiling ({total_entries} > {MAX_XLSX_ZIP_ENTRIES})"
        ));
    }
    let cd_size = read_le_u32(zip_bytes, eocd + 12)
        .ok_or_else(|| String::from("truncated XLSX CD size"))? as usize;
    let cd_offset = read_le_u32(zip_bytes, eocd + 16)
        .ok_or_else(|| String::from("truncated XLSX CD offset"))? as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= zip_bytes.len())
        .ok_or_else(|| String::from("invalid XLSX Central Directory bounds"))?;

    let mut cursor = cd_offset;
    let mut out: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut held_sheet: Option<String> = None;
    let mut decoded_total = 0_usize;
    let mut seen = 0_usize;

    while cursor < cd_end && seen < MAX_XLSX_ZIP_ENTRIES {
        if read_le_u32(zip_bytes, cursor) != Some(0x0201_4b50) {
            break;
        }
        seen += 1;
        let method = read_le_u16(zip_bytes, cursor + 10)
            .ok_or_else(|| String::from("truncated CD method"))?;
        let comp_size = read_le_u32(zip_bytes, cursor + 20)
            .ok_or_else(|| String::from("truncated CD comp_size"))?
            as usize;
        let uncomp_size = read_le_u32(zip_bytes, cursor + 24)
            .ok_or_else(|| String::from("truncated CD uncomp_size"))?
            as usize;
        let name_len = usize::from(
            read_le_u16(zip_bytes, cursor + 28)
                .ok_or_else(|| String::from("truncated CD name_len"))?,
        );
        let extra_len = usize::from(
            read_le_u16(zip_bytes, cursor + 30)
                .ok_or_else(|| String::from("truncated CD extra_len"))?,
        );
        let comment_len = usize::from(
            read_le_u16(zip_bytes, cursor + 32)
                .ok_or_else(|| String::from("truncated CD comment_len"))?,
        );
        let local_off = read_le_u32(zip_bytes, cursor + 42)
            .ok_or_else(|| String::from("truncated CD local_off"))?
            as usize;

        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|&e| e <= cd_end)
            .ok_or_else(|| String::from("invalid CD filename range"))?;
        let entry_name = String::from_utf8_lossy(&zip_bytes[name_start..name_end]).to_string();
        cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| String::from("CD cursor overflow"))?;

        let lower = entry_name.to_ascii_lowercase();
        let is_sheet = lower.starts_with("xl/worksheets/sheet") && lower.ends_with(".xml");
        // Only one sheet is read, so holding every sheet would multiply the per-entry ceiling.
        let is_better_sheet = is_sheet
            && held_sheet.as_deref().is_none_or(|held| {
                held != XLSX_FIRST_SHEET
                    && (lower == XLSX_FIRST_SHEET || lower.as_str() < held)
            });
        let is_wanted = |w: &&str| w.strip_suffix('*').map_or(lower == **w, |start| lower.starts_with(start));
        if !is_better_sheet && !wanted.iter().any(is_wanted) {
            continue;
        }
        if uncomp_size > MAX_XLSX_ENTRY_UNCOMPRESSED_BYTES {
            return Err(format!(
                "XLSX entry `{entry_name}` exceeds uncompressed safety ceiling ({MAX_XLSX_ENTRY_UNCOMPRESSED_BYTES} bytes)"
            ));
        }

        if read_le_u32(zip_bytes, local_off) != Some(0x0403_4b50) {
            return Err(format!("invalid local ZIP header for `{entry_name}`"));
        }
        let l_name_len = usize::from(
            read_le_u16(zip_bytes, local_off + 26)
                .ok_or_else(|| String::from("truncated local name_len"))?,
        );
        let l_extra_len = usize::from(
            read_le_u16(zip_bytes, local_off + 28)
                .ok_or_else(|| String::from("truncated local extra_len"))?,
        );
        let data_start = local_off
            .checked_add(30)
            .and_then(|v| v.checked_add(l_name_len))
            .and_then(|v| v.checked_add(l_extra_len))
            .ok_or_else(|| String::from("local data_start overflow"))?;
        let data_end = data_start
            .checked_add(comp_size)
            .filter(|&e| e <= zip_bytes.len())
            .ok_or_else(|| format!("compressed payload out of bounds for `{entry_name}`"))?;
        let comp_slice = &zip_bytes[data_start..data_end];

        let decoded = match method {
            0 => comp_slice.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(comp_slice)
                    .take((MAX_XLSX_ENTRY_UNCOMPRESSED_BYTES as u64) + 1);
                let mut buf = Vec::with_capacity(uncomp_size.min(1024 * 1024));
                decoder
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("failed to inflate XLSX entry `{entry_name}`: {e}"))?;
                if buf.len() > MAX_XLSX_ENTRY_UNCOMPRESSED_BYTES {
                    return Err(format!(
                        "XLSX entry `{entry_name}` exceeded uncompressed bomb limit"
                    ));
                }
                buf
            }
            other => {
                return Err(format!(
                    "unsupported ZIP compression method {other} for `{entry_name}`"
                ));
            }
        };
        decoded_total = decoded_total.saturating_add(decoded.len());
        if decoded_total > MAX_XLSX_TOTAL_UNCOMPRESSED_BYTES {
            return Err(format!(
                "XLSX archive exceeds total uncompressed ceiling ({MAX_XLSX_TOTAL_UNCOMPRESSED_BYTES} bytes)"
            ));
        }
        if is_better_sheet {
            if let Some(previous) = held_sheet.replace(lower.clone()) {
                out.remove(&previous);
            }
        }
        out.insert(lower, decoded);
    }

    Ok(out)
}

pub(super) fn decode_xml_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut i = 0_usize;
    let bytes = raw.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'&' {
            // The longest accepted entity is short. An unbounded search is quadratic on `&&&&...`.
            let window = &bytes[i..bytes.len().min(i + MAX_XML_ENTITY_BYTES)];
            if let Some(rel_end) = window.iter().position(|b| *b == b';') {
                let entity = &raw[i + 1..i + rel_end];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    s if s.starts_with("#x") || s.starts_with("#X") => {
                        u32::from_str_radix(&s[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    s if s.starts_with('#') => s[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += rel_end + 1;
                    continue;
                }
            }
        }
        if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn parse_shared_strings_xml(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = 0_usize;
    while let Some(si_rel) = xml[cursor..].find("<si") {
        let si_start = cursor + si_rel;
        let Some(tag_end_rel) = xml[si_start..].find('>') else {
            break;
        };
        let body_start = si_start + tag_end_rel + 1;
        let Some(si_close_rel) = xml[body_start..].find("</si>") else {
            break;
        };
        let si_body = &xml[body_start..body_start + si_close_rel];
        let mut combined = String::new();
        let mut tc = 0_usize;
        while let Some(t_rel) = si_body[tc..].find("<t") {
            let t_start = tc + t_rel;
            let after_t = si_body.as_bytes().get(t_start + 2).copied();
            if !matches!(after_t, Some(b'>' | b' ' | b'/')) {
                tc = t_start + 2;
                continue;
            }
            let Some(t_gt_rel) = si_body[t_start..].find('>') else {
                break;
            };
            if si_body[t_start..t_start + t_gt_rel].ends_with('/') {
                tc = t_start + t_gt_rel + 1;
                continue;
            }
            let val_start = t_start + t_gt_rel + 1;
            let Some(t_close_rel) = si_body[val_start..].find("</t>") else {
                break;
            };
            combined.push_str(&decode_xml_entities(
                &si_body[val_start..val_start + t_close_rel],
            ));
            tc = val_start + t_close_rel + 4;
        }
        out.push(combined);
        cursor = body_start + si_close_rel + 5;
    }
    out
}

fn xml_attr<'a>(open_tag: &'a str, name: &str) -> Option<&'a str> {
    let dq_pat = format!("{name}=\"");
    if let Some(pos) = open_tag.find(&dq_pat) {
        let start = pos + dq_pat.len();
        let end = open_tag[start..].find('"')?;
        return Some(&open_tag[start..start + end]);
    }
    let sq_pat = format!("{name}='");
    if let Some(pos) = open_tag.find(&sq_pat) {
        let start = pos + sq_pat.len();
        let end = open_tag[start..].find('\'')?;
        return Some(&open_tag[start..start + end]);
    }
    None
}

fn excel_col_index(cell_ref: &str) -> Option<usize> {
    let mut acc: usize = 0;
    let mut seen = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            seen = true;
            let digit = usize::from(b.to_ascii_uppercase() - b'A') + 1;
            acc = acc.checked_mul(26)?.checked_add(digit)?;
        } else {
            break;
        }
    }
    seen.then(|| acc.saturating_sub(1))
}

fn extract_tag_inner<'a>(body: &'a str, tag: &str) -> Option<&'a str> {
    let open_pfx = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let pos = body.find(&open_pfx)?;
    let gt = body[pos..].find('>')?;
    if body[pos..pos + gt].ends_with('/') {
        return Some("");
    }
    let start = pos + gt + 1;
    let end = body[start..].find(&close_tag)?;
    Some(&body[start..start + end])
}

#[must_use]
pub(super) fn excel_serial_to_iso8601_utc(serial: f64) -> Option<String> {
    if !serial.is_finite() || !(25_569.0..=90_000.0).contains(&serial) {
        return None;
    }
    let unix_secs = ((serial - 25_569.0) * 86_400.0).round() as i64;
    if unix_secs < 0 {
        return None;
    }
    let days = unix_secs.div_euclid(86_400);
    let rem = unix_secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    Some(format!(
        "{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

/// One shared string can be referenced by millions of cells, so the parsed size is bounded separately
/// from the size of the archive.
fn parse_worksheet_xml(
    sheet_xml: &str,
    shared_strings: &[String],
    max_cell_bytes: usize,
) -> Result<Vec<Vec<String>>, String> {
    let mut cell_bytes = 0_usize;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cursor = 0_usize;
    while let Some(row_rel) = sheet_xml[cursor..].find("<row") {
        if rows.len() > MAX_CSV_ROWS_PARSED {
            break;
        }
        let row_start = cursor + row_rel;
        let next_b = sheet_xml.as_bytes().get(row_start + 4).copied();
        if !matches!(next_b, Some(b'>' | b' ' | b'/')) {
            cursor = row_start + 4;
            continue;
        }
        let Some(row_gt) = sheet_xml[row_start..].find('>') else {
            break;
        };
        if sheet_xml[row_start..row_start + row_gt].ends_with('/') {
            cursor = row_start + row_gt + 1;
            continue;
        }
        let body_start = row_start + row_gt + 1;
        let Some(row_close_rel) = sheet_xml[body_start..].find("</row>") else {
            break;
        };
        let row_body = &sheet_xml[body_start..body_start + row_close_rel];
        let mut cells: Vec<String> = Vec::new();
        let mut cc = 0_usize;
        let mut sequential_col = 0_usize;

        while let Some(c_rel) = row_body[cc..].find("<c") {
            let c_start = cc + c_rel;
            let after_c = row_body.as_bytes().get(c_start + 2).copied();
            if !matches!(after_c, Some(b'>' | b' ' | b'/')) {
                cc = c_start + 2;
                continue;
            }
            let Some(c_gt) = row_body[c_start..].find('>') else {
                break;
            };
            let open_tag = &row_body[c_start..c_start + c_gt + 1];
            let col_idx = xml_attr(open_tag, "r")
                .and_then(excel_col_index)
                .unwrap_or(sequential_col);
            sequential_col = col_idx.saturating_add(1);

            if open_tag.ends_with("/>") {
                cc = c_start + c_gt + 1;
                continue;
            }
            let cell_body_start = c_start + c_gt + 1;
            let Some(c_close_rel) = row_body[cell_body_start..].find("</c>") else {
                break;
            };
            let cell_body = &row_body[cell_body_start..cell_body_start + c_close_rel];
            let cell_type = xml_attr(open_tag, "t").unwrap_or("");
            let value = match cell_type {
                "s" => extract_tag_inner(cell_body, "v")
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .and_then(|idx| shared_strings.get(idx))
                    .cloned()
                    .unwrap_or_default(),
                "inlineStr" => {
                    let mut combined = String::new();
                    let mut tc = 0_usize;
                    while let Some(t_rel) = cell_body[tc..].find("<t") {
                        let ts = tc + t_rel;
                        let Some(tgt) = cell_body[ts..].find('>') else {
                            break;
                        };
                        let vs = ts + tgt + 1;
                        let Some(te) = cell_body[vs..].find("</t>") else {
                            break;
                        };
                        combined.push_str(&decode_xml_entities(&cell_body[vs..vs + te]));
                        tc = vs + te + 4;
                    }
                    combined
                }
                "b" => match extract_tag_inner(cell_body, "v").map(str::trim) {
                    Some("1") => String::from("True"),
                    Some("0") => String::from("False"),
                    _ => String::new(),
                },
                _ => extract_tag_inner(cell_body, "v")
                    .map(decode_xml_entities)
                    .unwrap_or_default(),
            };

            if col_idx < MAX_XLSX_COLS {
                let new_slots = (col_idx + 1).saturating_sub(cells.len());
                cell_bytes = cell_bytes
                    .saturating_add(value.len())
                    .saturating_add(new_slots * std::mem::size_of::<String>());
                if cell_bytes > max_cell_bytes {
                    return Err(format!(
                        "XLSX worksheet exceeds expanded cell ceiling ({max_cell_bytes} bytes)"
                    ));
                }
                if cells.len() <= col_idx {
                    cells.resize(col_idx + 1, String::new());
                }
                cells[col_idx] = value;
            }
            cc = cell_body_start + c_close_rel + 4;
        }
        if cells.iter().any(|c| !c.trim().is_empty()) {
            rows.push(cells);
        }
        cursor = body_start + row_close_rel + 6;
    }
    Ok(rows)
}

pub(super) fn extract_xlsx_first_sheet_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let entries = extract_zip_entries_bounded(bytes, &["xl/sharedstrings.xml"])?;
    let shared_strings = entries
        .get("xl/sharedstrings.xml")
        .map(|b| parse_shared_strings_xml(&String::from_utf8_lossy(b)))
        .unwrap_or_default();
    let sheet_bytes = entries
        .get(XLSX_FIRST_SHEET)
        .or_else(|| {
            entries
                .iter()
                .find(|(k, _)| k.starts_with("xl/worksheets/sheet") && k.ends_with(".xml"))
                .map(|(_, v)| v)
        })
        .ok_or_else(|| {
            String::from("XLSX workbook contains no worksheet XML (`xl/worksheets/sheet*.xml`)")
        })?;
    let sheet_xml = String::from_utf8_lossy(sheet_bytes);
    parse_worksheet_xml(&sheet_xml, &shared_strings, MAX_XLSX_CELL_BYTES)
}

fn is_entra_signin_headers(headers: &[String]) -> bool {
    if headers.iter().any(|h| {
        h.trim()
            .trim_start_matches('\u{feff}')
            .eq_ignore_ascii_case("auditdata")
    }) {
        return false;
    }
    let mut hits = 0_usize;
    let mut has_strong_entra = false;
    for h in headers {
        let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
        match low.as_str() {
            "status.errorcode"
            | "riskeventtypes_v2"
            | "risklevelduringsignin"
            | "conditionalaccessstatus"
            | "sign-in error code"
            | "riskstate"
            | "resulttype" => {
                has_strong_entra = true;
                hits += 1;
            }
            "userprincipalname"
            | "ipaddress"
            | "createddatetime"
            | "clientappused"
            | "location.countryorregion"
            | "location.geocoordinates.latitude"
            | "devicedetail.ismanaged"
            | "date (utc)"
            | "ip address" => {
                hits += 1;
            }
            _ => {}
        }
    }
    has_strong_entra && hits >= 2
}

fn cell_str(row: &[String], idx: Option<usize>) -> &str {
    idx.and_then(|i| row.get(i))
        .map(String::as_str)
        .unwrap_or("")
        .trim()
}

fn rows_to_entra_records(
    headers: &[String],
    data_rows: &[Vec<String>],
    default_ts_ms: i64,
) -> Vec<EntraSignInRecord> {
    let find = |cands: &[&str]| -> Option<usize> {
        for (i, h) in headers.iter().enumerate() {
            let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
            if cands.iter().any(|c| *c == low) {
                return Some(i);
            }
        }
        None
    };
    let idx_dt = find(&["createddatetime", "timegenerated", "date (utc)"]);
    let idx_upn = find(&["userprincipalname", "username"]);
    let idx_sp = find(&["serviceprincipalname"]);
    let idx_ip = find(&["ipaddress", "ip address"]);
    let idx_err = find(&[
        "status.errorcode",
        "resulttype",
        "sign-in error code",
        "errorcode",
    ]);
    let idx_ca = find(&["conditionalaccessstatus", "conditional access"]);
    let idx_rstate = find(&["riskstate", "risk state"]);
    let idx_rlvl = find(&["risklevelduringsignin", "risk level (sign-in)"]);
    let idx_ragg = find(&["risklevelaggregated", "risk level (aggregated)"]);
    let idx_rdet = find(&["riskdetail", "risk detail"]);
    let idx_rev = find(&["riskeventtypes"]);
    let idx_rev2 = find(&["riskeventtypes_v2", "risk event types"]);
    let idx_cc = find(&["location.countryorregion", "country"]);
    let idx_lat = find(&["location.geocoordinates.latitude", "latitude"]);
    let idx_lon = find(&["location.geocoordinates.longitude", "longitude"]);
    let idx_ua = find(&["useragent", "user agent"]);
    let idx_client = find(&["clientappused", "client app"]);
    let idx_app = find(&["appdisplayname", "application"]);

    let mut out = Vec::with_capacity(data_rows.len());
    for row in data_rows.iter().take(MAX_CSV_ROWS_PARSED) {
        let raw_dt = cell_str(row, idx_dt);
        let ts = parse_iso8601_utc_ms(raw_dt)
            .or_else(|| {
                raw_dt
                    .parse::<f64>()
                    .ok()
                    .and_then(excel_serial_to_iso8601_utc)
                    .and_then(|iso| parse_iso8601_utc_ms(&iso))
            })
            .unwrap_or(default_ts_ms);
        let upn = {
            let u = cell_str(row, idx_upn);
            if !u.is_empty() {
                u.to_string()
            } else {
                cell_str(row, idx_sp).to_string()
            }
        };
        let err_raw = cell_str(row, idx_err);
        let error_code = err_raw.parse::<i64>().ok().or_else(|| {
            err_raw
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| v.round() as i64)
        });
        let mut risk_set = BTreeSet::new();
        for tok in parse_risk_event_tokens_str(cell_str(row, idx_rev2)) {
            risk_set.insert(tok);
        }
        for tok in parse_risk_event_tokens_str(cell_str(row, idx_rev)) {
            risk_set.insert(tok);
        }
        let lat_opt = cell_str(row, idx_lat)
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite());
        let lon_opt = cell_str(row, idx_lon)
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite());
        let (latitude, longitude) = match (lat_opt, lon_opt) {
            (Some(la), Some(lo)) if !(la == 0.0 && lo == 0.0) => (Some(la), Some(lo)),
            _ => (None, None),
        };
        let risk_lvl = {
            let s = cell_str(row, idx_rlvl);
            if !s.is_empty() && !s.eq_ignore_ascii_case("none") {
                s.to_ascii_lowercase()
            } else {
                cell_str(row, idx_ragg).to_ascii_lowercase()
            }
        };
        out.push(EntraSignInRecord {
            timestamp_ms: ts,
            user_principal_name: upn,
            ip_address: cell_str(row, idx_ip).to_string(),
            error_code,
            explicit_failure: false,
            conditional_access_status: cell_str(row, idx_ca).to_ascii_lowercase(),
            risk_state: cell_str(row, idx_rstate).to_ascii_lowercase(),
            risk_level_during_signin: risk_lvl,
            risk_detail: cell_str(row, idx_rdet).to_ascii_lowercase(),
            risk_event_types: risk_set.into_iter().collect(),
            country_or_region: cell_str(row, idx_cc).to_ascii_uppercase(),
            latitude,
            longitude,
            user_agent: cell_str(row, idx_ua).to_string(),
            client_app_used: cell_str(row, idx_client).to_string(),
            app_display_name: cell_str(row, idx_app).to_string(),
            is_managed: None,
            is_compliant: None,
            ..Default::default()
        });
    }
    out
}

fn summarize_entra_report(
    filename: String,
    format: String,
    column_names: Vec<String>,
    report: EntraSignInDetectionReport,
    elapsed_ms: u64,
) -> ChatAttachmentAnalysis {
    let mut cats: BTreeMap<String, usize> = BTreeMap::new();
    let mut max_score = 0_u32;
    for sig in &report.signals {
        max_score = max_score.max(sig.anomaly_score_x100);
        let bucket = if sig.signal_id.starts_with("entra-ip-spray") {
            "ip_password_spray"
        } else if sig.signal_id.starts_with("entra-impossible-travel") {
            "impossible_travel"
        } else if sig.signal_id.starts_with("entra-mfa-fatigue") {
            "mfa_fatigue"
        } else if sig.signal_id.starts_with("entra-breakout") {
            "post_denial_breakout"
        } else if sig.signal_id.starts_with("entra-risk") {
            "identity_protection_risk"
        } else if sig.signal_id.starts_with("entra-user-bruteforce") {
            "user_bruteforce"
        } else if sig.signal_id.starts_with("entra-ca-block") {
            "conditional_access_block_burst"
        } else {
            "other_entra_anomaly"
        };
        *cats.entry(String::from(bucket)).or_insert(0) += 1;
    }
    let records_evaluated = report.summary.records_evaluated;
    let signals_emitted = report.signals.len();
    ChatAttachmentAnalysis {
        filename,
        format,
        detected_kind: AttachmentDetectedKind::EntraSignInLog,
        records_evaluated,
        column_names: column_names.into_iter().take(32).collect(),
        elapsed_ms,
        entra_summary: Some(report.summary),
        m365_summary: None,
        arm_summary: None,
        cli_summary: None,
        easm_summary: None,
        entra_category_counts: cats,
        entra_signals_emitted: signals_emitted,
        entra_max_score_x100: max_score,
        general_summary: None,
        document: None,
    }
}

fn merge_extended_148_signals(
    analysis: &mut ChatAttachmentAnalysis,
    bundle: &fdai_domain_core::subscription_security_shield::ExtendedTelemetryBundle,
) {
    let ext_report =
        fdai_domain_core::subscription_security_shield::evaluate_extended_148_threats(bundle);
    if ext_report.findings.is_empty() {
        return;
    }
    let ext_signals =
        fdai_domain_core::subscription_security_shield::extended_findings_to_activity_signals(
            &ext_report,
        );
    for (finding, sig) in ext_report.findings.iter().zip(ext_signals.iter()) {
        analysis.entra_signals_emitted = analysis.entra_signals_emitted.saturating_add(1);
        analysis.entra_max_score_x100 = analysis.entra_max_score_x100.max(sig.anomaly_score_x100);
        *analysis
            .entra_category_counts
            .entry(format!("extended_148:{}", finding.detector_id))
            .or_insert(0) += 1;
    }
}

fn sanitize_markdown_cell(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .trim_start_matches('\u{feff}')
        .chars()
        .filter(|&c| !c.is_control() && c != '|' && c != '`')
        .take(max_chars)
        .collect()
}

fn parse_delimited_row(line: &str, delim: char) -> Vec<String> {
    if delim == ',' {
        return parse_rfc4180_csv_row(line);
    }
    line.trim_end_matches('\r')
        .split(delim)
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect()
}

fn profile_general_table(headers: &[String], rows: &[Vec<String>]) -> GeneralTableSummary {
    let col_count = headers.len().min(64);
    let mut stats: Vec<GeneralColumnStat> = headers
        .iter()
        .take(col_count)
        .map(|h| GeneralColumnStat {
            name: sanitize_markdown_cell(h, 64),
            ..GeneralColumnStat::default()
        })
        .collect();
    let mut error_rows = 0_usize;
    let mut warn_rows = 0_usize;
    let mut row_count = 0_usize;
    let mut threat_matched_rows = 0_usize;
    let mut threat_rule_hits: BTreeMap<String, usize> = BTreeMap::new();

    for row in rows.iter().take(MAX_GENERAL_TABLE_ROWS) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        row_count += 1;
        let mut row_err = false;
        let mut row_warn = false;
        if row_count <= 4_000 {
            let joined = row.join(" ");
            let hits = fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                fdai_domain_core::subscription_security_shield::ThreatSurface::Any,
                &joined,
            );
            if !hits.is_empty() {
                threat_matched_rows += 1;
                for m in hits.iter().take(3) {
                    let key = format!("{} ({})", m.rule.id, m.rule.title);
                    *threat_rule_hits.entry(key).or_insert(0) += 1;
                }
            }
        }
        for (i, st) in stats.iter_mut().enumerate() {
            let val = row.get(i).map(String::as_str).unwrap_or("").trim();
            if val.is_empty() {
                continue;
            }
            st.non_empty += 1;
            if let Ok(n) = val.parse::<f64>() {
                if n.is_finite() {
                    st.numeric_count += 1;
                    st.numeric_min = Some(st.numeric_min.map_or(n, |cur| cur.min(n)));
                    st.numeric_max = Some(st.numeric_max.map_or(n, |cur| cur.max(n)));
                }
            }
            let low = val.to_ascii_lowercase();
            if low.contains("error")
                || low.contains("fail")
                || low.contains("critical")
                || low.contains("denied")
                || low.contains("blocked")
            {
                st.error_like_count += 1;
                row_err = true;
            } else if low.contains("warn") || low.contains("high") || low.contains("timeout") {
                row_warn = true;
            }
        }
        if row_err {
            error_rows += 1;
        } else if row_warn {
            warn_rows += 1;
        }
    }

    GeneralTableSummary {
        row_count,
        column_count: headers.len(),
        column_stats: stats,
        error_row_count: error_rows,
        warning_row_count: warn_rows,
        threat_matched_rows,
        threat_rule_hits,
    }
}

pub(super) fn analyze_ephemeral_attachment(
    raw_filename: &str,
    bytes: &[u8],
    now_ms: i64,
) -> Result<ChatAttachmentAnalysis, String> {
    if bytes.is_empty() {
        return Err(String::from("uploaded attachment is empty"));
    }
    if bytes.len() > MAX_CHAT_ATTACHMENT_BYTES {
        return Err(format!(
            "attachment exceeds maximum in-memory analysis limit ({} MiB)",
            MAX_CHAT_ATTACHMENT_BYTES / (1024 * 1024)
        ));
    }
    let started = Instant::now();
    let filename = sanitize_attachment_name(raw_filename);
    let safe_name = if filename.is_empty() {
        String::from("attachment")
    } else {
        filename
    };
    let ext = safe_name
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if let Some(read) = read_document(&safe_name, &ext, bytes) {
        let document = read?;
        return Ok(ChatAttachmentAnalysis {
            filename: safe_name,
            format: ext,
            detected_kind: AttachmentDetectedKind::Document,
            records_evaluated: document.total_parts,
            column_names: Vec::new(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            entra_summary: None,
            m365_summary: None,
            arm_summary: None,
            cli_summary: None,
            easm_summary: None,
            entra_category_counts: BTreeMap::new(),
            entra_signals_emitted: 0,
            entra_max_score_x100: 0,
            general_summary: None,
            document: Some(document),
        });
    }

    if ext == "xlsx" || bytes.starts_with(b"PK\x03\x04") {
        let rows = extract_xlsx_first_sheet_rows(bytes)?;
        if rows.is_empty() {
            return Err(String::from("XLSX first worksheet is empty"));
        }
        let headers = rows[0].clone();
        let data_rows = &rows[1..];
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        if is_entra_signin_headers(&headers) {
            let records = rows_to_entra_records(&headers, data_rows, now_ms);
            let report = evaluate_entra_signin_records(&records, now_ms);
            let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(elapsed);
            let mut analysis = summarize_entra_report(
                safe_name,
                String::from("xlsx"),
                headers,
                report,
                elapsed,
            );
            let ext_bundle =
                fdai_domain_core::subscription_security_shield::ExtendedTelemetryBundle {
                    now_ms,
                    entra_signins: records,
                    ..Default::default()
                };
            merge_extended_148_signals(&mut analysis, &ext_bundle);
            return Ok(analysis);
        }
        if is_m365_audit_headers(&headers) {
            let report = evaluate_m365_audit_rows(&headers, data_rows, now_ms);
            let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(elapsed);
            return Ok(summarize_m365_audit_report(
                safe_name,
                String::from("xlsx"),
                headers,
                report,
                elapsed,
            ));
        }
        let gen = profile_general_table(&headers, data_rows);
        return Ok(ChatAttachmentAnalysis {
            filename: safe_name,
            format: String::from("xlsx"),
            detected_kind: AttachmentDetectedKind::GeneralTable,
            records_evaluated: gen.row_count,
            column_names: headers.into_iter().take(32).collect(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            entra_summary: None,
            m365_summary: None,
            arm_summary: None,
            cli_summary: None,
            easm_summary: None,
            entra_category_counts: BTreeMap::new(),
            entra_signals_emitted: 0,
            entra_max_score_x100: 0,
            general_summary: Some(gen),
            document: None,
        });
    }

    let text = std::str::from_utf8(bytes).map_err(|_| {
        String::from("unsupported binary file (expected .csv, .xlsx, .json, or .jsonl)")
    })?;
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();

    if ext == "json" || ext == "jsonl" || trimmed.starts_with('{') || trimmed.starts_with('[') {
        let mut json_rows: Vec<Value> = Vec::new();
        if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
            if is_cli_log_summary_json(&parsed) {
                if bytes.len() > MAX_CLI_SUMMARY_BYTES {
                    return Err(String::from("log summary exceeds the 4 MiB limit"));
                }
                return parse_cli_log_summary_attachment(
                    safe_name,
                    &parsed,
                    u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
                );
            }
            if let Some(arr) = parsed.as_array() {
                json_rows.extend(arr.iter().take(MAX_CSV_ROWS_PARSED).cloned());
            } else if let Some(arr) = parsed
                .get("value")
                .or_else(|| parsed.get("signInLogs"))
                .or_else(|| parsed.get("records"))
                .or_else(|| parsed.get("rows"))
                .and_then(Value::as_array)
            {
                json_rows.extend(arr.iter().take(MAX_CSV_ROWS_PARSED).cloned());
            } else if parsed.is_object() {
                json_rows.push(parsed);
            }
        } else {
            for line in trimmed.lines().take(MAX_CSV_ROWS_PARSED) {
                let l = line.trim();
                if l.is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<Value>(l) {
                    json_rows.push(v);
                }
            }
        }
        if json_rows.is_empty() {
            return Err(String::from(
                "JSON/JSONL attachment contains no parseable records",
            ));
        }
        let headers: Vec<String> = json_rows
            .first()
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        let has_nested_status = json_rows
            .first()
            .is_some_and(|r| r.pointer("/status/errorCode").is_some());
        let fmt_json = if ext == "jsonl" {
            String::from("jsonl")
        } else {
            String::from("json")
        };
        if is_entra_signin_headers(&headers) || has_nested_status {
            let records: Vec<EntraSignInRecord> = json_rows
                .iter()
                .map(|r| parse_entra_signin_record_from_json(r, now_ms))
                .collect();
            let report = evaluate_entra_signin_records(&records, now_ms);
            let mut analysis = summarize_entra_report(
                safe_name,
                fmt_json,
                headers,
                report,
                u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            );
            let ext_bundle =
                fdai_domain_core::subscription_security_shield::ExtendedTelemetryBundle {
                    now_ms,
                    entra_signins: records,
                    ..Default::default()
                };
            merge_extended_148_signals(&mut analysis, &ext_bundle);
            return Ok(analysis);
        }
        if is_m365_audit_headers(&headers)
            || json_rows.first().is_some_and(is_m365_audit_json_record)
        {
            let records: Vec<M365AuditRecord> = json_rows
                .iter()
                .map(|r| parse_m365_audit_record_from_json(r, now_ms))
                .collect();
            let report = evaluate_m365_audit_records(&records, now_ms);
            let mut analysis = summarize_m365_audit_report(
                safe_name,
                fmt_json,
                headers,
                report,
                u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            );
            let ext_bundle =
                fdai_domain_core::subscription_security_shield::ExtendedTelemetryBundle {
                    now_ms,
                    m365_audits: records,
                    ..Default::default()
                };
            merge_extended_148_signals(&mut analysis, &ext_bundle);
            return Ok(analysis);
        }
        let looks_like_arm_activity = json_rows.first().is_some_and(|r| {
            (r.get("operationName").is_some() || r.get("OperationNameValue").is_some())
                && (r.get("resourceId").is_some()
                    || r.get("_ResourceId").is_some()
                    || r.get("subscriptionId").is_some())
        });
        if looks_like_arm_activity {
            let arm_records = fdai_domain_core::subscription_security_shield::parse_arm_activity_records_from_json(
                &Value::Array(json_rows),
                now_ms,
            );
            let corr = fdai_domain_core::subscription_security_shield::evaluate_cross_plane_correlation(
                &[],
                &[],
                &arm_records,
                &[],
                &[],
                &[],
                now_ms,
            );
            let ontology = fdai_domain_core::subscription_security_shield::distill_security_events_to_ontology(
                &[],
                &[],
                &arm_records,
                &[],
                &corr,
                &fdai_domain_core::subscription_security_shield::SecurityConfounderContext::default(),
                now_ms,
            );
            let ext_bundle = fdai_domain_core::subscription_security_shield::ExtendedTelemetryBundle {
                now_ms,
                arm_activities: arm_records.clone(),
                ..Default::default()
            };
            let ext_report = fdai_domain_core::subscription_security_shield::evaluate_extended_148_threats(
                &ext_bundle,
            );
            let ext_edges = fdai_domain_core::subscription_security_shield::promote_extended_findings_to_bitemporal_edges(
                &ext_report,
                now_ms,
            );
            let ext_signals = fdai_domain_core::subscription_security_shield::extended_findings_to_activity_signals(
                &ext_report,
            );
            let subs: BTreeSet<&str> = arm_records
                .iter()
                .map(|r| r.subscription_id.as_str())
                .filter(|s| !s.is_empty())
                .collect();
            let ai_accounts_created = arm_records
                .iter()
                .filter(|r| r.operation.contains("cognitiveservices/accounts/write"))
                .count();
            let ai_deployments_created = arm_records
                .iter()
                .filter(|r| r.operation.contains("cognitiveservices/accounts/deployments/write"))
                .count();
            let ai_listkeys_calls = arm_records
                .iter()
                .filter(|r| r.operation.contains("cognitiveservices/accounts/listkeys"))
                .count();
            let max_score = corr
                .signals
                .iter()
                .chain(ext_signals.iter())
                .map(|s| s.anomaly_score_x100)
                .max()
                .unwrap_or(0);
            return Ok(ChatAttachmentAnalysis {
                filename: safe_name,
                format: fmt_json,
                detected_kind: AttachmentDetectedKind::ArmActivityLog,
                records_evaluated: arm_records.len(),
                column_names: headers.into_iter().take(32).collect(),
                elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
                entra_summary: None,
                m365_summary: None,
                arm_summary: Some(ArmActivityAttachmentSummary {
                    records_evaluated: arm_records.len(),
                    distinct_subscriptions: subs.len(),
                    ai_accounts_created,
                    ai_deployments_created,
                    ai_listkeys_calls,
                    cross_sub_ai_sprawl_actors: corr.cross_sub_ai_sprawl_actors,
                    ai_dataplane_blindspots: corr.ai_dataplane_blindspot_resources.len()
                        + ext_report.blindspot_targets.len(),
                    distilled_bitemporal_edges: ontology.bitemporal_edges.len() + ext_edges.len(),
                    ap16_killchain_detected: corr.ap16_killchain_detected,
                }),
                cli_summary: None,
                easm_summary: None,
                entra_category_counts: BTreeMap::new(),
                entra_signals_emitted: corr.signals.len() + ext_signals.len(),
                entra_max_score_x100: max_score,
                general_summary: None,
                document: None,
            });
        }
        let table_rows: Vec<Vec<String>> = json_rows
            .iter()
            .take(50_000)
            .map(|r| {
                headers
                    .iter()
                    .map(|k| match r.get(k) {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Number(n)) => n.to_string(),
                        Some(Value::Bool(b)) => b.to_string(),
                        Some(v @ (Value::Object(_) | Value::Array(_))) => {
                            v.to_string().chars().take(1_024).collect()
                        }
                        _ => String::new(),
                    })
                    .collect()
            })
            .collect();
        let gen = profile_general_table(&headers, &table_rows);
        return Ok(ChatAttachmentAnalysis {
            filename: safe_name,
            format: if ext == "jsonl" {
                String::from("jsonl")
            } else {
                String::from("json")
            },
            detected_kind: AttachmentDetectedKind::JsonRecords,
            records_evaluated: json_rows.len(),
            column_names: headers.into_iter().take(32).collect(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            entra_summary: None,
            m365_summary: None,
            arm_summary: None,
            cli_summary: None,
            easm_summary: None,
            entra_category_counts: BTreeMap::new(),
            entra_signals_emitted: 0,
            entra_max_score_x100: 0,
            general_summary: Some(gen),
            document: None,
        });
    }

    let first_line = trimmed
        .lines()
        .next()
        .ok_or_else(|| String::from("CSV/TSV attachment has no header row"))?;
    let delim = if ext == "tsv" || (!first_line.contains(',') && first_line.contains('\t')) {
        '\t'
    } else {
        ','
    };
    let fmt_label = if delim == '\t' {
        String::from("tsv")
    } else {
        String::from("csv")
    };
    let headers = parse_delimited_row(first_line, delim);
    if headers.len() < 2 {
        return Err(String::from("CSV/TSV header row has fewer than 2 columns"));
    }
    if is_entra_signin_headers(&headers) {
        let data_rows: Vec<Vec<String>> = trimmed
            .lines()
            .skip(1)
            .take(MAX_CSV_ROWS_PARSED)
            .filter(|l| !l.trim().is_empty())
            .map(|l| parse_delimited_row(l, delim))
            .collect();
        let recs = rows_to_entra_records(&headers, &data_rows, now_ms);
        let report = if delim == ',' {
            evaluate_entra_signin_csv(trimmed, now_ms)
        } else {
            evaluate_entra_signin_records(&recs, now_ms)
        };
        let mut analysis = summarize_entra_report(
            safe_name,
            fmt_label,
            headers,
            report,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        );
        let ext_bundle =
            fdai_domain_core::subscription_security_shield::ExtendedTelemetryBundle {
                now_ms,
                entra_signins: recs,
                ..Default::default()
            };
        merge_extended_148_signals(&mut analysis, &ext_bundle);
        return Ok(analysis);
    }
    if is_m365_audit_headers(&headers) {
        let report = if delim == ',' {
            evaluate_m365_audit_csv(trimmed, now_ms)
        } else {
            let data_rows: Vec<Vec<String>> = trimmed
                .lines()
                .skip(1)
                .take(MAX_CSV_ROWS_PARSED)
                .filter(|l| !l.trim().is_empty())
                .map(|l| parse_delimited_row(l, delim))
                .collect();
            evaluate_m365_audit_rows(&headers, &data_rows, now_ms)
        };
        return Ok(summarize_m365_audit_report(
            safe_name,
            fmt_label,
            headers,
            report,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        ));
    }
    if delim == ',' && is_easm_inventory_headers(&headers) {
        return Ok(summarize_easm_csv_attachment(
            safe_name,
            fmt_label,
            headers,
            trimmed,
            now_ms,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        ));
    }

    let data_rows: Vec<Vec<String>> = trimmed
        .lines()
        .skip(1)
        .take(MAX_GENERAL_TABLE_ROWS)
        .filter(|l| !l.trim().is_empty())
        .map(|l| parse_delimited_row(l, delim))
        .collect();
    let gen = profile_general_table(&headers, &data_rows);
    Ok(ChatAttachmentAnalysis {
        filename: safe_name,
        format: fmt_label,
        detected_kind: AttachmentDetectedKind::GeneralTable,
        records_evaluated: gen.row_count,
        column_names: headers.into_iter().take(32).collect(),
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        entra_summary: None,
        m365_summary: None,
        arm_summary: None,
        cli_summary: None,
        easm_summary: None,
        entra_category_counts: BTreeMap::new(),
        entra_signals_emitted: 0,
        entra_max_score_x100: 0,
        general_summary: Some(gen),
        document: None,
    })
}

#[must_use]
pub(super) fn render_attachment_analysis_markdown(
    analysis: &ChatAttachmentAnalysis,
    user_prompt: &str,
    english: bool,
) -> String {
    let mut md = String::new();
    if let Some(ref s) = analysis.entra_summary {
        let critical_total =
            s.high_risk_compromises + s.spray_ips_compromised + s.post_denial_breakout_users;
        if english {
            md.push_str(&format!(
                "### In-Memory Azure Entra ID Sign-in Log Analysis (`{}`)\n\n",
                analysis.filename
            ));
            md.push_str(&format!(
                "- **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most, without raw customer identifiers\n- **Dataset**: `{}` rows (`{}` format, analyzed in `{} ms`)\n- **Overall verdict**: {} ({} prioritized security signals emitted, max score `{}`)\n\n",
                s.records_evaluated,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                if critical_total > 0 {
                    "**CRITICAL compromise indicators detected — immediate triage recommended**"
                } else if analysis.entra_signals_emitted > 0 {
                    "**Suspicious identity activity detected — review recommended**"
                } else {
                    "**No high-confidence attack pattern detected in this batch**"
                },
                analysis.entra_signals_emitted,
                analysis.entra_max_score_x100
            ));
            md.push_str(
                "| Detection Dimension | Observed Count | Interpretation |\n|---|---:|---|\n",
            );
            md.push_str(&format!(
                "| Successful sign-ins (`0`) | {} | Baseline authenticated traffic |\n",
                s.success_count
            ));
            md.push_str(&format!("| Benign device/session/MFA-prompt noise suppressed (`50155`/`70044`/`50074`) | {} | Filtered out to prevent false-positive floods |\n", s.benign_noise_suppressed));
            md.push_str(&format!("| Credential / lockout failures (`50126`/`50053`/`50034`) | {} | Active brute-force / spray failure volume |\n", s.credential_failure_count));
            md.push_str(&format!("| High-risk Identity Protection events (compromised successes) | {} ({}) | `atRisk`/`high`, `maliciousIPAddress`, `anonymizedIPAddress`, `unlikelyTravel` |\n", s.high_risk_events, s.high_risk_compromises));
            md.push_str(&format!("| IP-fanout Password Spray IPs (with success / NAT dampened) | {} ({} / {}) | Distinct failed accounts per IP with corporate NAT confounder control |\n", s.spray_ips_detected, s.spray_ips_compromised, s.nat_proxy_dampened_ips));
            md.push_str(&format!("| Distributed IP-Rotated Password Spray Waves | {} | Cross-IP low-and-slow credential spray across >= 4 IPs and >= 6 accounts within 60m |\n", s.distributed_spray_waves));
            md.push_str(&format!("| Impossible Travel users (pairs) | {} ({}) | Haversine >= 500km, >= 800km/h or simultaneous distant sessions |\n", s.impossible_travel_users, s.impossible_travel_pairs));
            md.push_str(&format!("| MFA Fatigue users (`500121` >= 3 in 30m) | {} | Repeated strong-auth denials |\n", s.mfa_fatigue_users));
            md.push_str(&format!("| Post-Denial Breakout users (`>= 5` cred fails -> success in 15m) | {} | Direct `INV-12` compromise transition indicator |\n", s.post_denial_breakout_users));
            md.push_str(&format!("| Account-targeted brute-force actors (`>= 15` cred fails) | {} | High-volume single-account targeting |\n\n", s.user_bruteforce_actors));
            md.push_str(
                "**Recommended next actions (Read-Only Advisory · HIL required for mutations):**\n",
            );
            md.push_str("1. Revoke refresh tokens and require MFA re-registration for accounts involved in **High-risk Compromises**, **Spray-with-Success**, and **Post-Denial Breakout**.\n");
            md.push_str("2. Block non-NAT Password Spray source IPs via Conditional Access Named Locations and verify Smart Lockout thresholds.\n");
            md.push_str("3. Enable Entra ID Risk-Based Conditional Access (`High` sign-in risk -> Block or Require MFA) and Number Matching to neutralize MFA Fatigue.\n");
        } else {
            md.push_str(&format!(
                "### 첨부 Azure Entra ID Sign-in 로그 인메모리 분석 결과 (`{}`)\n\n",
                analysis.filename
            ));
            md.push_str(&format!(
                "- **보안·프라이버시 경계**: **원본 파일은 저장하지 않습니다.** 분석 결과만 암호화해 최대 2분 보관하며, 원시 고객 식별자는 넣지 않습니다\n- **분석 규모**: 총 **{}행** (`{}` 포맷 · 소요 **{} ms**)\n- **종합 판정**: {} (우선순위 보안 시그널 **{}건** 도출 · 최고 위험 점수 `{}`)\n\n",
                s.records_evaluated,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                if critical_total > 0 {
                    "**긴급(Critical) 계정 침해 징후 탐지 — 즉시 대응 필요**"
                } else if analysis.entra_signals_emitted > 0 {
                    "**의심 신원 접근 패턴 탐지 — 우선 검토 권장**"
                } else {
                    "**고신뢰 공격 패턴 미탐지 (정상 범위)**"
                },
                analysis.entra_signals_emitted,
                analysis.entra_max_score_x100
            ));
            md.push_str("| 탐지 항목 | 실측 건수 | 해석 |\n|---|---:|---|\n");
            md.push_str(&format!(
                "| 정상 로그인 성공 (`0`) | {} | 기준 인증 트래픽 |\n",
                s.success_count
            ));
            md.push_str(&format!("| 정상 기기·세션·MFA 프롬프트 노이즈 억제 (`50155`/`70044`/`50074`) | {} | 오탐 폭주 방지를 위해 자동 분리 |\n", s.benign_noise_suppressed));
            md.push_str(&format!("| 자격증명·계정잠금 오류 (`50126`/`50053`/`50034`) | {} | 브루트포스·스프레이 핵심 실패 모수 |\n", s.credential_failure_count));
            md.push_str(&format!("| 고위험 Identity Protection 이벤트 (성공 동반 침해) | {} (**{}**) | `atRisk`/`high`, `maliciousIPAddress`, `anonymizedIPAddress`, `unlikelyTravel` |\n", s.high_risk_events, s.high_risk_compromises));
            md.push_str(&format!("| IP 팬아웃 Password Spray IP (성공 동반 / 사내 NAT 완화) | {} (**{}** / {}) | IP당 다수 고유 계정 실패 집계 + 사내 공용 NAT 오탐 제어 |\n", s.spray_ips_detected, s.spray_ips_compromised, s.nat_proxy_dampened_ips));
            md.push_str(&format!("| 분산 IP 회전 Password Spray 파동 | {} | 60분 내 4개 이상 IP에서 6개 이상 계정으로 분산 시도된 저빈도 스프레이 |\n", s.distributed_spray_waves));
            md.push_str(&format!("| Impossible Travel 사용자 (이동 쌍) | {} ({}) | Haversine ≥ 500km, ≥ 800km/h 또는 동시 원거리 세션 |\n", s.impossible_travel_users, s.impossible_travel_pairs));
            md.push_str(&format!("| MFA 피로 공격 의심 사용자 (`500121` 30분 내 ≥ 3회) | {} | 반복적 다단계 인증 거부 버스트 |\n", s.mfa_fatigue_users));
            md.push_str(&format!("| 실패 후 단시간 성공 돌파 (`Post-Denial Breakout`) | **{}** | 15분 내 자격증명 오류 ≥ 5회 직후 성공 (`INV-12` 직결) |\n", s.post_denial_breakout_users));
            md.push_str(&format!("| 계정 집중 브루트포스 대상 (`≥ 15`회 자격증명 실패) | {} | 단일 계정 집중 시도 |\n\n", s.user_bruteforce_actors));
            md.push_str("**권장 후속 조치 (조회 전용 권고 · 실제 변경은 HIL 승인 필요):**\n");
            md.push_str("1. **고위험 로그인 성공**, **Spray 성공 동반**, **Post-Denial Breakout** 계정에 대해 우선적으로 리프레시 토큰 폐기 및 MFA 재등록 여부를 확인하세요.\n");
            md.push_str("2. 사내 NAT로 분류되지 않은 Password Spray 출발지 IP는 Conditional Access Named Locations 차단 목록 반영을 검토하세요.\n");
            md.push_str("3. 위험 기반 조건부 액세스(High 위험 차단/MFA 강제) 및 숫자 일치(Number Matching) 정책이 전 사용자에 적용되었는지 점검하세요.\n");
        }
    } else if let Some(ref m365) = analysis.m365_summary {
        md.push_str(&render_m365_audit_markdown(analysis, m365, english));
    } else if let Some(ref cli) = analysis.cli_summary {
        md.push_str(&render_cli_log_summary_markdown(analysis, cli, english));
    } else if let Some(ref easm) = analysis.easm_summary {
        md.push_str(&render_easm_attachment_markdown(analysis, easm, english));
    } else if let Some(ref arm) = analysis.arm_summary {
        if english {
            md.push_str(&format!(
                "### In-Memory Azure ARM Activity Log & Ontology Distillation Analysis (`{}`)\n\n\
                 - **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most, without raw PII\n\
                 - **Dataset**: `{}` events across `{}` subscriptions (`{}`, `{} ms`)\n\
                 - **AI Control-Plane Summary**: accounts_created=`{}`, model_deployments=`{}`, listKeys=`{}`, cross_sub_sprawl_actors=`{}`, dataplane_blindspots=`{}`, bitemporal_edges_distilled=`{}`, AP-16=`{}`\n",
                analysis.filename,
                arm.records_evaluated,
                arm.distinct_subscriptions,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                arm.ai_accounts_created,
                arm.ai_deployments_created,
                arm.ai_listkeys_calls,
                arm.cross_sub_ai_sprawl_actors,
                arm.ai_dataplane_blindspots,
                arm.distilled_bitemporal_edges,
                arm.ap16_killchain_detected
            ));
        } else {
            md.push_str(&format!(
                "### 메모리 전용 Azure ARM 활동 로그 · 온톨로지 증류 분석 (`{}`)\n\n\
                 - **개인정보 격리**: 원본 파일은 저장하지 않고, 분석 결과만 암호화해 최대 2분 보관 (원본 PII 미포함)\n\
                 - **분석 범위**: `{}`건 이벤트 · `{}`개 구독 (`{}`, `{} ms`)\n\
                 - **AI 제어면·온톨로지 요약**: AI 계정 생성=`{}`건, 모델 배포=`{}`건, `listKeys`=`{}`건, 크로스-구독 AI Sprawl 행위자=`{}`명, 데이터플레인 진단 공백=`{}`건, 양시점 증류 엣지=`{}`건, AP-16 킬체인=`{}`\n",
                analysis.filename,
                arm.records_evaluated,
                arm.distinct_subscriptions,
                analysis.format.to_ascii_uppercase(),
                analysis.elapsed_ms,
                arm.ai_accounts_created,
                arm.ai_deployments_created,
                arm.ai_listkeys_calls,
                arm.cross_sub_ai_sprawl_actors,
                arm.ai_dataplane_blindspots,
                arm.distilled_bitemporal_edges,
                arm.ap16_killchain_detected
            ));
        }
    } else if let Some(ref g) = analysis.general_summary {
        if english {
            md.push_str(&format!(
                "### In-Memory Tabular File Analysis (`{}`)\n\n- **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most\n- **Format**: `{}` · **Rows**: `{}` · **Columns**: `{}` · **Elapsed**: `{} ms`\n- **Error-like rows**: `{}` · **Warning-like rows**: `{}`\n\n",
                analysis.filename,
                analysis.format.to_ascii_uppercase(),
                g.row_count,
                g.column_count,
                analysis.elapsed_ms,
                g.error_row_count,
                g.warning_row_count
            ));
            md.push_str("| Column | Non-Empty | Numeric (Min..Max) | Error-Like Cells |\n|---|---:|---|---:|\n");
            for c in g.column_stats.iter().take(20) {
                let num_range = match (c.numeric_min, c.numeric_max) {
                    (Some(lo), Some(hi)) if c.numeric_count > 0 => {
                        format!("{} ({:.2}..{:.2})", c.numeric_count, lo, hi)
                    }
                    _ => String::from("-"),
                };
                md.push_str(&format!(
                    "| `{}` | {} | {} | {} |\n",
                    c.name, c.non_empty, num_range, c.error_like_count
                ));
            }
            if g.threat_matched_rows > 0 {
                md.push_str(&format!(
                    "\n#### Authoritative Threat Signature Scan ({} matched rows, {} rules active)\n\n| Rule ID & Signature | Matched Rows |\n|---|---:|\n",
                    g.threat_matched_rows,
                    fdai_domain_core::subscription_security_shield::total_threat_rule_count()
                ));
                for (rule_label, cnt) in g.threat_rule_hits.iter().take(15) {
                    md.push_str(&format!("| `{rule_label}` | {cnt} |\n"));
                }
            }
        } else {
            md.push_str(&format!(
                "### 첨부 표 파일 인메모리 분석 결과 (`{}`)\n\n- **보안·프라이버시 경계**: **원본 파일은 저장하지 않습니다.** 분석 결과만 암호화해 최대 2분 보관합니다\n- **포맷**: `{}` · **행 수**: **{}행** · **컬럼 수**: **{}개** · **소요 시간**: `{} ms`\n- **오류/실패 키워드 포함 행**: **{}건** · **경고/높음 키워드 포함 행**: **{}건**\n\n",
                analysis.filename,
                analysis.format.to_ascii_uppercase(),
                g.row_count,
                g.column_count,
                analysis.elapsed_ms,
                g.error_row_count,
                g.warning_row_count
            ));
            md.push_str("| 컬럼명 | 유효 셀 수 | 숫자 분포 (최소..최대) | 오류·실패성 셀 |\n|---|---:|---|---:|\n");
            for c in g.column_stats.iter().take(20) {
                let num_range = match (c.numeric_min, c.numeric_max) {
                    (Some(lo), Some(hi)) if c.numeric_count > 0 => {
                        format!("{} ({:.2}..{:.2})", c.numeric_count, lo, hi)
                    }
                    _ => String::from("-"),
                };
                md.push_str(&format!(
                    "| `{}` | {} | {} | {} |\n",
                    c.name, c.non_empty, num_range, c.error_like_count
                ));
            }
            if g.threat_matched_rows > 0 {
                md.push_str(&format!(
                    "\n#### 권위 보안 위협 시그니처 스캔 결과 (탐지 **{}행** · 내장 규칙 **{}종** 적용)\n\n| 규칙 ID · 위협 시그니처 | 탐지 행 수 |\n|---|---:|\n",
                    g.threat_matched_rows,
                    fdai_domain_core::subscription_security_shield::total_threat_rule_count()
                ));
                for (rule_label, cnt) in g.threat_rule_hits.iter().take(15) {
                    md.push_str(&format!("| `{rule_label}` | {cnt} |\n"));
                }
            }
        }
    }
    if !user_prompt.trim().is_empty() {
        let q_preview: String = user_prompt.trim().chars().take(120).collect();
        if english {
            md.push_str(&format!(
                "\n> Analyzed strictly against your prompt: *{}*\n",
                q_preview
            ));
        } else {
            md.push_str(&format!(
                "\n> 요청 질문(*{}*) 기준으로 첨부 파일의 실측 통계와 위협 패턴을 분석했습니다.\n",
                q_preview
            ));
        }
    }
    md
}

fn percent_decode_header_filename(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(val) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub(super) async fn api_chat_analyze_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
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
                "error": { "status": 400, "code": "empty_attachment", "message": "attachment payload is empty" }
            }),
        );
    }
    let raw_name = headers
        .get("x-fdai-filename")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode_header_filename)
        .unwrap_or_else(|| String::from("attachment.csv"));
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));

    let body_for_analysis = body.clone();
    let analyzed = tokio::task::spawn_blocking(move || {
        analyze_ephemeral_attachment(&raw_name, &body_for_analysis, now_ms)
    })
    .await;

    match analyzed {
        Ok(Ok(mut analysis)) => {
            let Some((now_s, token)) = allocate_ephemeral_token() else {
                return secure_json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({
                        "ok": false,
                        "error": { "status": 500, "code": "attachment_token_failed", "message": "could not create a download token" }
                    }),
                );
            };
            let is_cli_summary =
                analysis.detected_kind == AttachmentDetectedKind::FdaiCliLogSummary;
            let is_easm_csv = analysis.detected_kind == AttachmentDetectedKind::EasmInventoryCsv;
            let xlsx_export_url = if is_cli_summary {
                if let Some(ref mut cs) = analysis.cli_summary {
                    cs.export_token = Some(token.clone());
                }
                share_cli_summary_export(&state, &token, &analysis.filename, &body).await;
                store_ephemeral_cli_summary_export(&token, &analysis.filename, body.to_vec());
                Some(format!("/api/v1/chat/attachments/{token}/export.xlsx"))
            } else if is_easm_csv {
                if let Some(ref mut es) = analysis.easm_summary {
                    es.export_token = Some(token.clone());
                    share_easm_export(&state, &token, &analysis.filename, &es.report).await;
                    store_ephemeral_easm_export(&token, &analysis.filename, es.report.clone());
                }
                Some(format!("/api/v1/chat/attachments/{token}/easm.xlsx"))
            } else {
                None
            };
            let easm_export_urls = if is_easm_csv {
                Some(json!({
                    "html": format!("/api/v1/chat/attachments/{token}/easm.html"),
                    "pdf": format!("/api/v1/chat/attachments/{token}/easm.pdf"),
                    "xlsx": format!("/api/v1/chat/attachments/{token}/easm.xlsx"),
                }))
            } else {
                None
            };
            let meta = json!({
                "ok": true,
                "ephemeral_memory_only": !(state.db.is_configured() && state.db.mutations_allowed()),
                "raw_file_persisted": false,
                "filename": analysis.filename,
                "format": analysis.format,
                "detected_kind": analysis.detected_kind.as_str(),
                "records_evaluated": analysis.records_evaluated,
                "column_count": analysis.column_names.len(),
                "category_counts": analysis.entra_category_counts,
                "elapsed_ms": analysis.elapsed_ms,
                "signals_emitted": analysis.entra_signals_emitted,
                "xlsx_export_supported": is_cli_summary || is_easm_csv,
                "xlsx_export_url": xlsx_export_url,
                "easm_export_urls": easm_export_urls,
            });
            // One copy only: a second one here could be used again after another console used the first.
            if !crate::repos::chat::share_sealed(&state.db, SHARED_ANALYSIS, &token, &analysis, EPHEMERAL_CACHE_TTL_SECS).await {
                store_ephemeral_analysis_with_token(now_s, &token, analysis);
            }
            let mut resp_obj = meta;
            if let Some(map) = resp_obj.as_object_mut() {
                map.insert(String::from("analysis_token"), Value::String(token));
            }
            secure_json_response(StatusCode::OK, resp_obj)
        }
        Ok(Err(msg)) => secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": { "status": 400, "code": "attachment_analysis_failed", "message": msg }
            }),
        ),
        Err(_) => secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "ok": false,
                "error": { "status": 500, "code": "attachment_worker_failed", "message": "attachment analyzer worker interrupted" }
            }),
        ),
    }
}

#[cfg(test)]
#[path = "chat_attachment_analyzer_tests.rs"]
mod tests;
