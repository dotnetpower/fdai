// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ephemeral in-memory External Attack Surface Management (EASM) CSV attachment
//! triage, bilingual Markdown briefing, self-contained HTML report generator,
//! and Typst vector PDF source builder for FDAI Console Command Deck.
//!
//! Security & design invariants:
//! - The file is not stored or logged. The report is kept for 15 minutes, encrypted in the database.
//! - Strict 3-tier terminology: "취약점" reserved strictly for registered CVE/KEV;
//!   exposed surfaces use "노출 · 연계 위험" and heuristics use "사전 점검 신호".
//! - Self-contained HTML uses quiet neutral borders (zero colored left/top rail borders)
//!   and strict HTML entity escaping.
//! - Typst vector PDF output never truncates text with ellipses.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use fdai_contracts::external_attack_surface::{
    AuthorizationScopePolicy, EasmRoiAssessment, EasmTriageReport, EasmTriageSummary,
};
use fdai_contracts::xlsx_workbook::WorkbookLocale;
use fdai_domain_core::subscription_security_shield::external_attack_surface::{
    evaluate_external_surface_observations, parse_easm_inventory_csv, AzureInsideOutInventory,
};
use fdai_xlsx_export::easm_report::render_easm_triage_report_xlsx;
use fdai_xlsx_export::XLSX_CONTENT_TYPE;
use serde::Deserialize;
use serde_json::json;

use crate::domains::evidence::wef_vector_pdf::typst_esc;
use crate::pdf_engine::{compile_typst_to_pdf, VirtualAsset};

use super::chat_attachment_analyzer::{AttachmentDetectedKind, ChatAttachmentAnalysis};
use super::secure_json_response;
use super::chat_attachment_analyzer::sealed_for;
use crate::access_gate::private_data_viewer;
use crate::repos::chat::{read_sealed, share_sealed};
use crate::AppState;

const EASM_EXPORT_TTL_SECS: u64 = 900;
const SHARED_REPORT: &str = "easm-report";
const MAX_EASM_EXPORT_ENTRIES: usize = 64;

/// Verified PNG visual capture attachment for Stage 2/3 EASM Typst PDF embedding and
/// before/after containment re-capture verification receipts.
#[derive(Clone, Debug)]
pub struct EasmVisualCaptureAttachment {
    pub capture_id: String,
    pub target_url: String,
    pub phase_label: String,
    pub http_status: Option<u16>,
    pub dhash64_hex: String,
    pub containment_verified: Option<bool>,
    pub t2_visual_precheck_note: Option<String>,
    pub png_bytes: Vec<u8>,
}

const PNG_MAGIC_HEADER: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Clone, Debug)]
struct StoredEasmExport {
    filename: String,
    report: EasmTriageReport,
    visual_captures: Vec<EasmVisualCaptureAttachment>,
    stored_at_secs: u64,
}

static EASM_EXPORT_STORE: OnceLock<Mutex<BTreeMap<String, StoredEasmExport>>> = OnceLock::new();

fn easm_export_store() -> &'static Mutex<BTreeMap<String, StoredEasmExport>> {
    EASM_EXPORT_STORE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn unix_secs_now_easm_export() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(super) fn store_ephemeral_easm_export(token: &str, filename: &str, report: EasmTriageReport) {
    let now_s = unix_secs_now_easm_export();
    if let Ok(mut guard) = easm_export_store().lock() {
        guard.retain(|_, v| now_s.saturating_sub(v.stored_at_secs) <= EASM_EXPORT_TTL_SECS);
        while guard.len() >= MAX_EASM_EXPORT_ENTRIES {
            if let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, v)| v.stored_at_secs)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest);
            } else {
                break;
            }
        }
        guard.insert(
            token.to_string(),
            StoredEasmExport {
                filename: filename.to_string(),
                report,
                visual_captures: Vec::new(),
                stored_at_secs: now_s,
            },
        );
    }
}

/// Attaches verified Stage 2 PNG visual captures (up to 12 thumbnails) to an active ephemeral
/// EASM export token for Typst `VirtualAsset` PDF rendering and re-capture receipts.
pub fn attach_ephemeral_easm_visual_captures(
    token: &str,
    captures: Vec<EasmVisualCaptureAttachment>,
) -> bool {
    let now_s = unix_secs_now_easm_export();
    let Ok(mut guard) = easm_export_store().lock() else {
        return false;
    };
    guard.retain(|_, v| now_s.saturating_sub(v.stored_at_secs) <= EASM_EXPORT_TTL_SECS);
    let Some(entry) = guard.get_mut(token) else {
        return false;
    };
    entry.visual_captures = captures
        .into_iter()
        .filter(|c| c.png_bytes.starts_with(&PNG_MAGIC_HEADER) && c.png_bytes.len() <= 2 * 1024 * 1024)
        .take(12)
        .collect();
    true
}

fn get_ephemeral_easm_export_with_captures(
    token: &str,
) -> Option<(String, EasmTriageReport, Vec<EasmVisualCaptureAttachment>)> {
    let now_s = unix_secs_now_easm_export();
    let mut guard = easm_export_store().lock().ok()?;
    guard.retain(|_, v| now_s.saturating_sub(v.stored_at_secs) <= EASM_EXPORT_TTL_SECS);
    guard.get(token).map(|v| {
        (
            v.filename.clone(),
            v.report.clone(),
            v.visual_captures.clone(),
        )
    })
}

/// The report for a download that another console may answer.
pub(super) async fn share_easm_export(state: &AppState, token: &str, filename: &str, report: &EasmTriageReport) {
    share_sealed(&state.db, SHARED_REPORT, token, &(filename, report), EASM_EXPORT_TTL_SECS).await;
}

async fn easm_export_of(state: &AppState, headers: &HeaderMap, token: &str) -> Option<(String, EasmTriageReport, Vec<EasmVisualCaptureAttachment>)> {
    let token = &sealed_for(&private_data_viewer(state, headers).await, token);
    if let Some(own) = get_ephemeral_easm_export_with_captures(token) {
        return Some(own);
    }
    let (filename, report) = read_sealed(&state.db, SHARED_REPORT, token).await?;
    Some((filename, report, Vec::new()))
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct EasmExportQuery {
    pub lang: Option<String>,
}

fn is_english_lang(raw: Option<&str>) -> bool {
    raw.map(|s| s.trim().to_ascii_lowercase())
        .is_some_and(|l| l.starts_with("en"))
}

/// Zero-PII ephemeral summary of an EASM inventory CSV attachment.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct EasmAttachmentSummary {
    pub(super) report: EasmTriageReport,
    pub(super) export_token: Option<String>,
}

#[must_use]
pub(super) fn summarize_easm_csv_attachment(
    filename: String,
    format: String,
    headers: Vec<String>,
    csv_text: &str,
    now_ms: i64,
    elapsed_ms: u64,
) -> ChatAttachmentAnalysis {
    let observations = parse_easm_inventory_csv(csv_text, now_ms);
    let report = evaluate_external_surface_observations(
        &observations,
        &AzureInsideOutInventory::default(),
        &AuthorizationScopePolicy::default(),
    );

    let mut cats: BTreeMap<String, usize> = BTreeMap::new();
    for item in &report.assessments {
        *cats.entry(item.surface_category.clone()).or_insert(0) += 1;
    }
    let records_evaluated = report.summary.total_observations;
    let max_roi = report
        .assessments
        .first()
        .map_or(0_u32, |a| u32::from(a.attacker_roi_score) * 10);
    let critical_and_high = report.summary.critical_count + report.summary.high_count;

    ChatAttachmentAnalysis {
        filename,
        format,
        detected_kind: AttachmentDetectedKind::EasmInventoryCsv,
        records_evaluated,
        column_names: headers.into_iter().take(32).collect(),
        elapsed_ms,
        entra_summary: None,
        m365_summary: None,
        arm_summary: None,
        cli_summary: None,
        easm_summary: Some(EasmAttachmentSummary {
            report,
            export_token: None,
        }),
        entra_category_counts: cats,
        entra_signals_emitted: critical_and_high,
        entra_max_score_x100: max_roi,
        general_summary: None,
        document: None,
    }
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[must_use]
pub(super) fn render_easm_attachment_markdown(
    analysis: &ChatAttachmentAnalysis,
    easm: &EasmAttachmentSummary,
    english: bool,
) -> String {
    let s: &EasmTriageSummary = &easm.report.summary;
    let mut md = String::new();
    if english {
        md.push_str(&format!(
            "### In-Memory External Attack Surface (EASM) Inventory Triage (`{}`)\n\n",
            analysis.filename
        ));
        md.push_str(&format!(
            "- **Privacy & Safety Boundary**: The file is not stored, and the report is kept encrypted for 15 minutes; Fail-Closed Authorization Scope Gate active (active probing and headless capture require verified customer ownership).\n\
             - **Scope Analyzed**: `{}` observations across `{}` unique hosts (`{}`, `{} ms`)\n\
             - **Severity Breakdown**: Critical `{}` | High `{}` | Medium `{}` | Low `{}`\n\n",
            s.total_observations,
            s.unique_hosts,
            analysis.format.to_ascii_uppercase(),
            analysis.elapsed_ms,
            s.critical_count,
            s.high_count,
            s.medium_count,
            s.low_count
        ));
        md.push_str("| Classification Axis | Count | Interpretation |\n|---|---:|---|\n");
        md.push_str(&format!(
            "| Registered Vulnerabilities (CVE/KEV) | {} | Confirmed registered CVE or CISA KEV exposures |\n",
            s.confirmed_cve_kev_count
        ));
        md.push_str(&format!(
            "| Exposure & Attack-Path Risk | {} | Login/VPN portals ({}), DB/Admin ports ({}), Dev/Default ({}) |\n",
            s.latent_exposure_count,
            s.login_or_vpn_portals,
            s.exposed_db_or_admin_ports,
            s.dev_or_default_surfaces
        ));
        md.push_str(&format!(
            "| Pre-Check Signals | {} | Header gaps and baseline surface observations |\n",
            s.predictive_signal_count
        ));
        md.push_str(&format!(
            "| Scope Gate Status (Allowed / Denied) | {} / {} | Unverified targets remain blocked from active probing |\n\n",
            s.scope_allowed_for_probe, s.scope_denied_count
        ));
    } else {
        md.push_str(&format!(
            "### 첨부 외부 공격표면(EASM) 인벤토리 인메모리 트리아지 (`{}`)\n\n",
            analysis.filename
        ));
        md.push_str(&format!(
            "- **보안·안전 경계**: 원본 파일은 저장하지 않고, 보고서만 암호화해 15분 보관; Fail-Closed 소유권 검증 게이트 적용 (능동 프로브·화면 캡처는 소유권이 확인된 고객 자산에만 허용)\n\
             - **분석 모수**: 총 `{}`건 관측 · 고유 호스트 `{}`개 (`{}`, `{} ms`)\n\
             - **심각도 분포**: Critical `{}` | High `{}` | Medium `{}` | Low `{}`\n\n",
            s.total_observations,
            s.unique_hosts,
            analysis.format.to_ascii_uppercase(),
            analysis.elapsed_ms,
            s.critical_count,
            s.high_count,
            s.medium_count,
            s.low_count
        ));
        md.push_str("| 분류 기준 | 건수 | 설명 |\n|---|---:|---|\n");
        md.push_str(&format!(
            "| 공식 취약점 (CVE/KEV) | {} | 공식 등록 CVE 또는 CISA KEV 노출 |\n",
            s.confirmed_cve_kev_count
        ));
        md.push_str(&format!(
            "| 노출 · 연계 위험 | {} | 로그인·VPN 포털 ({}), DB·관리 포트 ({}), Dev·기본 페이지 ({}) |\n",
            s.latent_exposure_count,
            s.login_or_vpn_portals,
            s.exposed_db_or_admin_ports,
            s.dev_or_default_surfaces
        ));
        md.push_str(&format!(
            "| 사전 점검 신호 | {} | 웹 보안 헤더 미구성 및 기준 범위 관측 |\n",
            s.predictive_signal_count
        ));
        md.push_str(&format!(
            "| 소유권 게이트 (허용 / 차단) | {} / {} | 소유권 미확인 대상은 능동 스캔·캡처에서 자동 차단 |\n\n",
            s.scope_allowed_for_probe, s.scope_denied_count
        ));
    }

    if !easm.report.assessments.is_empty() {
        if english {
            md.push_str("**Top Attacker-ROI Priority Surfaces (max 15):**\n\n| ROI | Severity | Tier | Host / Endpoint | Domain | Rationale |\n|---:|---|---|---|---|---|\n");
        } else {
            md.push_str("**공격자 ROI 우선순위 상위 노출 대상 (최대 15건):**\n\n| ROI | 심각도 | 분류 계층 | 호스트 / 엔드포인트 | 탐지 도메인 | 판단 사유 |\n|---:|---|---|---|---|---|\n");
        }
        for item in easm.report.assessments.iter().take(15) {
            let target = if !item.url.is_empty() {
                item.url.as_str()
            } else if item.port > 0 {
                item.host.as_str()
            } else {
                item.ip.as_str()
            };
            let tier_lbl = if english {
                item.tier.label_en()
            } else {
                item.tier.label_ko()
            };
            let dom_lbl = if english {
                item.domain.label_en()
            } else {
                item.domain.label_ko()
            };
            let reason = if english {
                item.rationale_en.as_str()
            } else {
                item.rationale_ko.as_str()
            };
            md.push_str(&format!(
                "| {} | `{}` | {} | `{}` | {} | {} |\n",
                item.attacker_roi_score,
                item.severity,
                tier_lbl,
                target.replace('|', "/"),
                dom_lbl,
                reason.replace('|', "/")
            ));
        }
    }
    if let Some(ref token) = easm.export_token {
        let lang = if english { "en" } else { "ko" };
        if english {
            md.push_str(&format!(
                "\n**Download the EASM reports (available for 15 minutes):** [HTML](/api/v1/chat/attachments/{token}/easm.html?lang={lang}) | [Vector PDF](/api/v1/chat/attachments/{token}/easm.pdf?lang={lang}) | [Excel (.xlsx)](/api/v1/chat/attachments/{token}/easm.xlsx?lang={lang})\n"
            ));
        } else {
            md.push_str(&format!(
                "\n**EASM 보고서 다운로드 (15분 동안 가능):** [HTML 보고서](/api/v1/chat/attachments/{token}/easm.html?lang={lang}) | [벡터 PDF](/api/v1/chat/attachments/{token}/easm.pdf?lang={lang}) | [Excel (.xlsx)](/api/v1/chat/attachments/{token}/easm.xlsx?lang={lang})\n"
            ));
        }
    }
    md
}

fn sanitize_download_stem(filename: &str) -> String {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("easm-report")
        .split('.')
        .next()
        .unwrap_or("easm-report");
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    if clean.is_empty() {
        String::from("fdai-easm-report")
    } else {
        clean
    }
}

pub(super) async fn api_chat_attachment_export_easm_html(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<EasmExportQuery>,
) -> Response {
    let Some((filename, report, _)) = easm_export_of(&state, &headers, &token).await else {
        return secure_json_response(
            StatusCode::NOT_FOUND,
            json!({
                "ok": false,
                "error": {
                    "status": 404,
                    "code": "easm_export_not_found",
                    "message": "Ephemeral EASM export token not found or expired"
                }
            }),
        );
    };
    let english = is_english_lang(query.lang.as_deref());
    let html = render_easm_self_contained_html_report(&report, english);
    let stem = sanitize_download_stem(&filename);
    let disp = format!("attachment; filename=\"{stem}-easm.html\"");
    let mut resp = (StatusCode::OK, html).into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; img-src data:;"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(val) = HeaderValue::from_str(&disp) {
        h.insert(header::CONTENT_DISPOSITION, val);
    }
    resp
}

pub(super) async fn api_chat_attachment_export_easm_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<EasmExportQuery>,
) -> Response {
    let Some((filename, report, visual_captures)) = easm_export_of(&state, &headers, &token).await else {
        return secure_json_response(
            StatusCode::NOT_FOUND,
            json!({
                "ok": false,
                "error": {
                    "status": 404,
                    "code": "easm_export_not_found",
                    "message": "Ephemeral EASM export token not found or expired"
                }
            }),
        );
    };
    let english = is_english_lang(query.lang.as_deref());
    let rendered = tokio::task::spawn_blocking(move || {
        let (typst_src, virtual_assets) =
            build_easm_typst_report_with_visual_assets(&report, &visual_captures, english);
        compile_typst_to_pdf(&typst_src, &virtual_assets)
    })
    .await;
    match rendered {
        Ok(Ok(pdf_bytes)) => {
            let stem = sanitize_download_stem(&filename);
            let disp = format!("attachment; filename=\"{stem}-easm.pdf\"");
            let mut resp = (StatusCode::OK, pdf_bytes).into_response();
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/pdf"),
            );
            h.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            if let Ok(val) = HeaderValue::from_str(&disp) {
                h.insert(header::CONTENT_DISPOSITION, val);
            }
            resp
        }
        Ok(Err(err)) => secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "ok": false,
                "error": {
                    "status": 500,
                    "code": "easm_pdf_render_failed",
                    "message": err
                }
            }),
        ),
        Err(_) => secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "ok": false,
                "error": {
                    "status": 500,
                    "code": "easm_pdf_worker_failed",
                    "message": "Typst EASM PDF renderer worker interrupted"
                }
            }),
        ),
    }
}

pub(super) async fn api_chat_attachment_export_easm_xlsx(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<EasmExportQuery>,
) -> Response {
    let Some((filename, report, _)) = easm_export_of(&state, &headers, &token).await else {
        return secure_json_response(
            StatusCode::NOT_FOUND,
            json!({
                "ok": false,
                "error": {
                    "status": 404,
                    "code": "easm_export_not_found",
                    "message": "Ephemeral EASM export token not found or expired"
                }
            }),
        );
    };
    let locale = if is_english_lang(query.lang.as_deref()) {
        WorkbookLocale::En
    } else {
        WorkbookLocale::Ko
    };
    let rendered =
        tokio::task::spawn_blocking(move || render_easm_triage_report_xlsx(&report, locale)).await;
    match rendered {
        Ok(Ok(book)) => {
            let stem = sanitize_download_stem(&filename);
            let disp = format!("attachment; filename=\"{stem}-easm.xlsx\"");
            let mut resp = (StatusCode::OK, book.bytes).into_response();
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(XLSX_CONTENT_TYPE),
            );
            h.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            if let Ok(val) = HeaderValue::from_str(&disp) {
                h.insert(header::CONTENT_DISPOSITION, val);
            }
            resp
        }
        Ok(Err(err)) => secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": {
                    "status": 400,
                    "code": "easm_xlsx_export_failed",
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
                    "code": "easm_xlsx_worker_failed",
                    "message": "EASM Excel renderer worker interrupted"
                }
            }),
        ),
    }
}

/// Renders a standalone, offline-safe HTML EASM triage report with quiet neutral borders
/// (no colored left/top accent rails), strict HTML escaping, and zero external CDN references.
#[must_use]
pub fn render_easm_self_contained_html_report(report: &EasmTriageReport, english: bool) -> String {
    let title = if english {
        "FDAI External Attack Surface Triage Report"
    } else {
        "FDAI 외부 공격표면(EASM) 트리아지 보고서"
    };
    let s = &report.summary;
    let mut rows = String::new();
    for item in report.assessments.iter().take(200) {
        append_html_row(&mut rows, item, english);
    }
    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title}</title>\
<style>body{{font-family:-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif;margin:24px;color:#1f2328;background:#ffffff;line-height:1.5}}\
.card{{border:1px solid #d0d7de;border-radius:8px;padding:16px;margin-bottom:16px;background:#ffffff}}\
.kpi-grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px;margin-bottom:16px}}\
.kpi{{border:1px solid #d0d7de;border-radius:6px;padding:12px}}\
.kpi-label{{font-size:12px;color:#57606a}}.kpi-val{{font-size:22px;font-weight:600;margin-top:4px}}\
table{{width:100%;border-collapse:collapse;font-size:13px}}th,td{{border:1px solid #d0d7de;padding:8px;text-align:left;vertical-align:top;word-break:break-word}}th{{background:#f6f8fa}}\
.badge{{display:inline-block;padding:2px 8px;border-radius:999px;font-size:11px;border:1px solid #d0d7de;background:#f6f8fa}}\
</style></head><body>\
<div class=\"card\"><h1>{title}</h1><p>Schema: <code>{schema}</code></p></div>\
<div class=\"kpi-grid\">\
<div class=\"kpi\"><div class=\"kpi-label\">{lbl_total}</div><div class=\"kpi-val\">{total}</div></div>\
<div class=\"kpi\"><div class=\"kpi-label\">{lbl_cve}</div><div class=\"kpi-val\">{cve}</div></div>\
<div class=\"kpi\"><div class=\"kpi-label\">{lbl_latent}</div><div class=\"kpi-val\">{latent}</div></div>\
<div class=\"kpi\"><div class=\"kpi-label\">{lbl_pred}</div><div class=\"kpi-val\">{pred}</div></div>\
</div>\
<div class=\"card\"><table><thead><tr><th>ROI</th><th>{h_sev}</th><th>{h_tier}</th><th>{h_target}</th><th>{h_domain}</th><th>{h_reason}</th></tr></thead><tbody>{rows}</tbody></table></div>\
</body></html>",
        lang = if english { "en" } else { "ko" },
        title = escape_html(title),
        schema = escape_html(&report.schema_version),
        lbl_total = if english { "Observations" } else { "총 관측 수" },
        total = s.total_observations,
        lbl_cve = if english { "Registered CVE/KEV" } else { "공식 취약점 (CVE/KEV)" },
        cve = s.confirmed_cve_kev_count,
        lbl_latent = if english { "Exposure & Attack-Path Risk" } else { "노출 · 연계 위험" },
        latent = s.latent_exposure_count,
        lbl_pred = if english { "Pre-Check Signals" } else { "사전 점검 신호" },
        pred = s.predictive_signal_count,
        h_sev = if english { "Severity" } else { "심각도" },
        h_tier = if english { "Tier" } else { "분류 계층" },
        h_target = if english { "Target" } else { "대상" },
        h_domain = if english { "Domain" } else { "도메인" },
        h_reason = if english { "Rationale" } else { "판단 사유" },
        rows = rows
    )
}

fn append_html_row(out: &mut String, item: &EasmRoiAssessment, english: bool) {
    let target = if !item.url.is_empty() {
        item.url.as_str()
    } else if !item.host.is_empty() {
        item.host.as_str()
    } else {
        item.ip.as_str()
    };
    let tier = if english {
        item.tier.label_en()
    } else {
        item.tier.label_ko()
    };
    let dom = if english {
        item.domain.label_en()
    } else {
        item.domain.label_ko()
    };
    let reason = if english {
        item.rationale_en.as_str()
    } else {
        item.rationale_ko.as_str()
    };
    out.push_str(&format!(
        "<tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
        item.attacker_roi_score,
        escape_html(&item.severity),
        escape_html(tier),
        escape_html(target),
        escape_html(dom),
        escape_html(reason)
    ));
}

/// Builds a Typst vector PDF source document without any ellipsis truncation.
#[must_use]
pub fn build_easm_typst_report_source(report: &EasmTriageReport, english: bool) -> String {
    let title = if english {
        "FDAI External Attack Surface Triage Report"
    } else {
        "FDAI 외부 공격표면(EASM) 트리아지 보고서"
    };
    let s = &report.summary;
    let mut src = format!(
        "#set page(margin: 18mm)\n#set text(size: 9pt)\n= {title}\n\n\
        *Total*: {} | *Registered CVE/KEV*: {} | *Exposure Risk*: {} | *Pre-Check Signals*: {}\n\n\
        #table(\n  columns: (auto, auto, 1fr, 1fr, 2fr),\n  [*ROI*], [*Severity*], [*Target*], [*Domain*], [*Rationale*],\n",
        s.total_observations,
        s.confirmed_cve_kev_count,
        s.latent_exposure_count,
        s.predictive_signal_count
    );
    for item in report.assessments.iter().take(100) {
        let target = if !item.url.is_empty() {
            item.url.as_str()
        } else if !item.host.is_empty() {
            item.host.as_str()
        } else {
            item.ip.as_str()
        };
        let dom = if english {
            item.domain.label_en()
        } else {
            item.domain.label_ko()
        };
        let reason = if english {
            item.rationale_en.as_str()
        } else {
            item.rationale_ko.as_str()
        };
        src.push_str(&format!(
            "  [{}], [{}], [{}], [{}], [{}],\n",
            item.attacker_roi_score,
            typst_esc(&item.severity),
            typst_esc(target),
            typst_esc(dom),
            typst_esc(reason)
        ));
    }
    src.push_str(")\n");
    src
}

/// Builds a Typst vector PDF source and matching `VirtualAsset` PNG thumbnails for Stage 2/3
/// visual probe captures and post-remediation re-capture verification receipts, preserving
/// strict T0/T1 fact vs T2 pre-check separation and zero ellipsis truncation.
#[must_use]
pub fn build_easm_typst_report_with_visual_assets(
    report: &EasmTriageReport,
    captures: &[EasmVisualCaptureAttachment],
    english: bool,
) -> (String, Vec<VirtualAsset>) {
    let mut src = build_easm_typst_report_source(report, english);
    let mut assets: Vec<VirtualAsset> = Vec::new();
    let valid_captures: Vec<&EasmVisualCaptureAttachment> = captures
        .iter()
        .filter(|c| c.png_bytes.starts_with(&PNG_MAGIC_HEADER) && c.png_bytes.len() <= 2 * 1024 * 1024)
        .take(12)
        .collect();
    if valid_captures.is_empty() {
        return (src, assets);
    }

    let heading = if english {
        "Stage 2 Visual Probe Captures and Re-Capture Verification Receipts"
    } else {
        "2단계 시각 프로브 캡처 및 차단 전/후 재캡처 검증 영수증"
    };
    src.push_str(&format!(
        "\n== {heading}\n\n#table(\n  columns: (auto, 1.4fr, 1.4fr, 1.2fr),\n  [*Phase*], [*T0/T1 Fact (Target / HTTP / dHash64)*], [*T2 Visual Pre-Check Signal*], [*Capture Thumbnail*],\n"
    ));

    for (idx, cap) in valid_captures.iter().enumerate() {
        let vpath = format!("captures/thumb-{idx}.png");
        assets.push(VirtualAsset {
            path: vpath.clone(),
            bytes: cap.png_bytes.clone(),
        });
        let status_label = cap
            .http_status
            .map_or_else(|| String::from("unreachable"), |s| format!("HTTP {s}"));
        let verify_label = match cap.containment_verified {
            Some(true) => {
                if english {
                    " | Effect Verified: Blocked"
                } else {
                    " | 효과 검증 완료: 차단 확인"
                }
            }
            Some(false) => {
                if english {
                    " | Effect Pending: Still Reachable"
                } else {
                    " | 효과 미확인: 여전히 도달 가능"
                }
            }
            None => "",
        };
        let t0_fact = format!(
            "[{}] {} | {} | dHash64={}{}",
            cap.capture_id, cap.target_url, status_label, cap.dhash64_hex, verify_label
        );
        let t2_note = cap.t2_visual_precheck_note.as_deref().unwrap_or(if english {
            "No T2 visual pre-check signal attached"
        } else {
            "첨부된 T2 시각 사전 점검 신호 없음"
        });
        let no_ellipsis = |raw: &str| raw.replace('\u{2026}', " ").replace("...", " ");
        src.push_str(&format!(
            "  [{}], [{}], [{}], [#image(\"{vpath}\", width: 100%)],\n",
            typst_esc(&no_ellipsis(&cap.phase_label)),
            typst_esc(&no_ellipsis(&t0_fact)),
            typst_esc(&no_ellipsis(t2_note)),
        ));
    }
    src.push_str(")\n");
    (src, assets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easm_chat_attachment_renders_escaped_html_typst_without_ellipses() {
        let csv = concat!(
            "host,ip,port,protocol,url,http_status,title,banner,cve,kev,tags\n",
            "vpn.contoso.example,203.0.113.10,443,https,https://vpn.contoso.example/remote/login,200,\"<script>alert(1)</script> VPN\",FortiOS,CVE-2024-21762,true,vpn\n",
            "portal.contoso.example,203.0.113.12,443,https,https://portal.contoso.example/login,200,Admin Login,nginx,,false,login\n"
        );
        let headers: Vec<String> = csv
            .lines()
            .next()
            .expect("header")
            .split(',')
            .map(String::from)
            .collect();
        let analysis = summarize_easm_csv_attachment(
            String::from("easm_export.csv"),
            String::from("csv"),
            headers,
            csv,
            1_760_000_000_000,
            4,
        );
        assert_eq!(analysis.detected_kind, AttachmentDetectedKind::EasmInventoryCsv);
        let easm = analysis.easm_summary.as_ref().expect("easm summary");
        let md_ko = render_easm_attachment_markdown(&analysis, easm, false);
        assert!(md_ko.contains("공식 취약점 (CVE/KEV)"));
        assert!(md_ko.contains("노출 · 연계 위험"));
        assert!(md_ko.contains("사전 점검 신호"));

        let html = render_easm_self_contained_html_report(&easm.report, false);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("border-left:"));
        assert!(!html.contains("border-top:"));

        let typst = build_easm_typst_report_source(&easm.report, false);
        assert!(!typst.contains('\u{2026}'));
        assert!(!typst.contains("..."));
    }

    #[test]
    fn text_from_a_scanned_server_cannot_break_or_hide_the_pdf_report() {
        let hostile = [
            "`",
            "```",
            "a // b",
            "///",
            "/* a",
            "a */",
            "*b",
            "_i",
            "<l>",
            "@r",
            "$m",
            "\\",
            "#panic()",
            "]",
            "https://x.example/a_b`c",
        ];
        for text in hostile {
            let capture = EasmVisualCaptureAttachment {
                capture_id: String::from("c1"),
                target_url: text.to_owned(),
                phase_label: text.to_owned(),
                http_status: Some(200),
                dhash64_hex: String::from("00"),
                containment_verified: None,
                t2_visual_precheck_note: Some(text.to_owned()),
                png_bytes: include_bytes!("../../../assets/brand/fdai-logo.png").to_vec(),
            };
            let (src, assets) = build_easm_typst_report_with_visual_assets(
                &EasmTriageReport::default(),
                &[capture],
                true,
            );
            assert!(!assets.is_empty());
            let unescaped = src.replace("\\/", "");
            assert!(
                !unescaped.contains("//") && !unescaped.contains("/*"),
                "{text} starts a comment"
            );
            let pdf = compile_typst_to_pdf(&src, &assets);
            assert!(pdf.is_ok(), "{text}: {:?}", pdf.err());
        }
    }
}
