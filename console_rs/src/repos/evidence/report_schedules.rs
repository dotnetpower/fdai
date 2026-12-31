// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Scheduled Operational & Security Report Email Delivery Repository (`repos::evidence::report_schedules`).
//!
//! Manages recurring report delivery schedules (`daily` / `weekly` / `monthly`) with real
//! Excel (`.xlsx`) and Typst vector PDF (`.pdf`) attachments persisted in PostgreSQL `state_kv`
//! (`settings:evidence:report-schedules:v1`) with an in-memory fallback when PostgreSQL is
//! unconfigured. Never logs or exposes mail secrets or raw PII.

use crate::db::{cell_str, DbHandle};
use crate::domains::evidence::part3_evidence_reports_export_xlsx::build_evidence_report_workbook_spec;
use crate::domains::evidence::security_report_export_xlsx::render_security_report_xlsx;
use crate::domains::evidence::wef_vector_pdf::{
    compose_wef_report_typst, sha256_hex, CreditItem, PdfLang, PdfVariant,
};
use crate::repos::evidence::email_attachment_sender::{
    hydrate_acs_config_from_db, inspect_mail_transport_status, send_email_with_attachments,
    EmailAttachment, EmailDeliveryOutcome, EmailMessage,
};
use crate::repos::evidence::graph_mail::hydrate_graph_mail_config;
use crate::repos::operations::entra_log_monitor::load_latest_entra_snapshot_value;
use fdai_adapter_postgres::pg_quote_literal;
use fdai_contracts::xlsx_workbook::WorkbookLocale;
use fdai_xlsx_export::{render_xlsx_bytes, XLSX_CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const REPORT_SCHEDULES_KV_KEY: &str = "settings:evidence:report-schedules:v1";
pub const REPORT_SCHEDULE_RUNS_KV_KEY: &str = "settings:evidence:report-schedule-runs:v1";
/// Run status when a report had no measured data, so no mail was sent.
pub const STATUS_SKIPPED_UNMEASURED: &str = "skipped_unmeasured";
pub const MAX_REPORT_SCHEDULES: usize = 50;
pub const MAX_SCHEDULE_RECIPIENTS: usize = 20;
pub const MAX_SCHEDULE_RUN_HISTORY: usize = 50;

pub const ALLOWED_REPORT_IDS: [&str; 6] = [
    crate::operations_report::REPORT_ID,
    "security-posture-live",
    "executive-brief-live",
    "audit-governance-live",
    "retention-policy-live",
    "ontology-scope-inventory-live",
];
pub const ALLOWED_WINDOWS: [&str; 4] = ["24h", "7d", "30d", "90d"];
pub const ALLOWED_LANGS: [&str; 2] = ["ko", "en"];
pub const ALLOWED_PDF_VARIANTS: [&str; 2] = ["executive", "detailed"];
pub const ALLOWED_CADENCES: [&str; 3] = ["daily", "weekly", "monthly"];
pub const ALLOWED_TIMEZONES: [&str; 6] = [
    "Asia/Seoul",
    "UTC",
    "Asia/Tokyo",
    "America/New_York",
    "America/Los_Angeles",
    "Europe/London",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportEmailSchedule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub report_id: String,
    pub window: String,
    pub scope: String,
    pub lang: String,
    pub pdf_variant: String,
    /// Only for the operations report: the edition without names.
    #[serde(default)]
    pub hide_names: bool,
    pub attachments: Vec<String>,
    pub recipients: Vec<String>,
    pub cadence: String,
    pub weekday: u8,
    pub day_of_month: u8,
    pub hour: u8,
    pub minute: u8,
    pub timezone: String,
    pub created_by: String,
    pub created_at_utc: String,
    pub updated_at_utc: String,
    pub next_run_epoch_s: i64,
    pub next_run_at_utc: String,
    pub last_run_at_utc: Option<String>,
    pub last_run_status: String,
    pub last_run_transport: Option<String>,
    pub last_run_summary: Option<String>,
    pub last_attachments: Vec<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportScheduleRunReceipt {
    pub run_id: String,
    pub schedule_id: String,
    pub schedule_name: String,
    pub report_id: String,
    pub trigger: String,
    pub triggered_by: String,
    pub executed_at_utc: String,
    pub status: String,
    pub transport: String,
    pub message_id: Option<String>,
    pub recipient_count: usize,
    pub detail: String,
    pub attachments: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CreateReportScheduleInput {
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub report_id: String,
    #[serde(default = "default_window")]
    pub window: String,
    #[serde(default = "default_scope")]
    pub scope: String,
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default = "default_pdf_variant")]
    pub pdf_variant: String,
    /// Only for the operations report: the edition without names.
    #[serde(default)]
    pub hide_names: bool,
    pub attachments: Vec<String>,
    pub recipients: Vec<String>,
    pub cadence: String,
    #[serde(default = "default_weekday")]
    pub weekday: u8,
    #[serde(default = "default_dom")]
    pub day_of_month: u8,
    #[serde(default = "default_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    #[serde(default = "default_tz")]
    pub timezone: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PatchReportScheduleInput {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub report_id: Option<String>,
    pub window: Option<String>,
    pub scope: Option<String>,
    pub lang: Option<String>,
    pub pdf_variant: Option<String>,
    pub hide_names: Option<bool>,
    pub attachments: Option<Vec<String>>,
    pub recipients: Option<Vec<String>>,
    pub cadence: Option<String>,
    pub weekday: Option<u8>,
    pub day_of_month: Option<u8>,
    pub hour: Option<u8>,
    pub minute: Option<u8>,
    pub timezone: Option<String>,
}

fn default_true() -> bool {
    true
}
fn default_window() -> String {
    String::from("7d")
}
fn default_scope() -> String {
    String::from("all")
}
fn default_lang() -> String {
    String::from("ko")
}
fn default_pdf_variant() -> String {
    String::from("detailed")
}
fn default_weekday() -> u8 {
    1
}
fn default_dom() -> u8 {
    1
}
fn default_hour() -> u8 {
    9
}
fn default_tz() -> String {
    String::from("Asia/Seoul")
}

#[derive(Default)]
struct InMemoryScheduleStore {
    schedules: Vec<ReportEmailSchedule>,
    runs: Vec<ReportScheduleRunReceipt>,
}

static MEM_STORE: OnceLock<RwLock<InMemoryScheduleStore>> = OnceLock::new();

fn mem_store() -> &'static RwLock<InMemoryScheduleStore> {
    MEM_STORE.get_or_init(|| RwLock::new(InMemoryScheduleStore::default()))
}

#[must_use]
pub fn now_epoch_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[must_use]
pub fn timezone_offset_secs(tz: &str) -> i64 {
    match tz.trim() {
        "Asia/Seoul" | "Asia/Tokyo" => 9 * 3600,
        "America/New_York" => -5 * 3600,
        "America/Los_Angeles" => -8 * 3600,
        _ => 0,
    }
}

/// Converts Unix timestamp (seconds) to `(year, month, day, hour, minute, second, weekday_sun0)`.
#[must_use]
pub fn epoch_to_utc_parts(epoch_s: i64) -> (i64, u32, u32, u32, u32, u32, u8) {
    let days = epoch_s.div_euclid(86_400);
    let secs_of_day = epoch_s.rem_euclid(86_400);
    let hour = u32::try_from(secs_of_day / 3600).unwrap_or(0);
    let minute = u32::try_from((secs_of_day % 3600) / 60).unwrap_or(0);
    let second = u32::try_from(secs_of_day % 60).unwrap_or(0);
    // 1970-01-01 was Thursday (4)
    let weekday = u8::try_from((days + 4).rem_euclid(7)).unwrap_or(0);
    // Howard Hinnant civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (
        year,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
        hour,
        minute,
        second,
        weekday,
    )
}

#[must_use]
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let m_i = i64::from(m);
    let d_i = i64::from(d);
    let y_adj = y - if m_i <= 2 { 1 } else { 0 };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m_i > 2 { m_i - 3 } else { m_i + 9 };
    let doy = (153 * mp + 2) / 5 + d_i - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[must_use]
pub fn format_utc_rfc3339(epoch_s: i64) -> String {
    let (y, m, d, hh, mm, ss, _) = epoch_to_utc_parts(epoch_s);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Computes the next scheduled UTC epoch strictly after `after_epoch_s`.
#[must_use]
pub fn compute_next_run_epoch_s(
    cadence: &str,
    weekday: u8,
    day_of_month: u8,
    hour: u8,
    minute: u8,
    timezone: &str,
    after_epoch_s: i64,
) -> i64 {
    let offset = timezone_offset_secs(timezone);
    let local_now = after_epoch_s + offset;
    let (y, m, d, _, _, _, cur_wd) = epoch_to_utc_parts(local_now);
    let today_days = days_from_civil(y, m, d);
    let target_tod = i64::from(hour) * 3600 + i64::from(minute) * 60;

    let candidate_local = match cadence {
        "weekly" => {
            let target_wd = i64::from(weekday % 7);
            let cur_wd_i = i64::from(cur_wd % 7);
            let mut delta_days = (target_wd - cur_wd_i).rem_euclid(7);
            let mut cand = (today_days + delta_days) * 86_400 + target_tod;
            if cand <= local_now {
                delta_days += 7;
                cand = (today_days + delta_days) * 86_400 + target_tod;
            }
            cand
        }
        "monthly" => {
            let dom = day_of_month.clamp(1, 28);
            let this_month_cand = days_from_civil(y, m, u32::from(dom)) * 86_400 + target_tod;
            if this_month_cand > local_now {
                this_month_cand
            } else {
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                days_from_civil(ny, nm, u32::from(dom)) * 86_400 + target_tod
            }
        }
        _ => {
            let today_cand = today_days * 86_400 + target_tod;
            if today_cand > local_now {
                today_cand
            } else {
                (today_days + 1) * 86_400 + target_tod
            }
        }
    };
    candidate_local - offset
}

#[must_use]
pub fn is_valid_schedule_email(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 254
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return false;
    }
    let local_ok = local.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(b, b'.' | b'_' | b'-' | b'+' | b'%')
    });
    let domain_ok = domain
        .split('.')
        .all(|lbl| {
            !lbl.is_empty()
                && lbl.len() <= 63
                && !lbl.starts_with('-')
                && !lbl.ends_with('-')
                && lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    local_ok && domain_ok
}

fn sanitize_scope(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(String::from("all"));
    }
    if s.len() > 128
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b':'))
    {
        return Err(String::from("invalid_scope"));
    }
    Ok(s.to_string())
}

/// PowerPoint exists for the operations report only.
fn validate_and_normalize_attachments(raw: &[String], report_id: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for item in raw {
        let low = item.trim().to_ascii_lowercase();
        let known = matches!(low.as_str(), "xlsx" | "pdf") || (low == "pptx" && report_id == crate::operations_report::REPORT_ID);
        if !known {
            return Err(format!("unsupported_attachment_format:{low}"));
        }
        if !out.contains(&low) {
            out.push(low);
        }
    }
    if out.is_empty() {
        return Err(String::from("at_least_one_attachment_required"));
    }
    Ok(out)
}

fn validate_and_normalize_recipients(raw: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for entry in raw {
        for part in entry.split([',', ';', '\n']) {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !is_valid_schedule_email(trimmed) {
                return Err(String::from("invalid_recipient_email"));
            }
            let norm = trimmed.to_ascii_lowercase();
            if !out.contains(&norm) {
                out.push(norm);
            }
        }
    }
    if out.is_empty() {
        return Err(String::from("at_least_one_recipient_required"));
    }
    if out.len() > MAX_SCHEDULE_RECIPIENTS {
        return Err(String::from("too_many_recipients"));
    }
    Ok(out)
}

pub struct AutoScheduleNameParams<'a> {
    pub report_id: &'a str,
    pub window: &'a str,
    pub lang: &'a str,
    pub cadence: &'a str,
    pub weekday: u8,
    pub day_of_month: u8,
    pub hour: u8,
    pub minute: u8,
    pub attachments: &'a [String],
}

#[must_use]
pub fn build_auto_schedule_name(p: &AutoScheduleNameParams<'_>) -> String {
    let is_en = p.lang.eq_ignore_ascii_case("en");
    let title = report_title_for_locale(p.report_id, is_en);
    let cadence_tag = match p.cadence {
        "daily" => {
            if is_en {
                format!("Daily {:02}:{:02}", p.hour, p.minute)
            } else {
                format!("매일 {:02}:{:02}", p.hour, p.minute)
            }
        }
        "monthly" => {
            let dom = p.day_of_month.clamp(1, 28);
            if is_en {
                format!("Monthly D{dom} {:02}:{:02}", p.hour, p.minute)
            } else {
                format!("매월 {dom}일 {:02}:{:02}", p.hour, p.minute)
            }
        }
        _ => {
            let wd_ko = ["일", "월", "화", "수", "목", "금", "토"];
            let wd_en = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
            let idx = usize::from(p.weekday % 7);
            if is_en {
                format!("Weekly {} {:02}:{:02}", wd_en[idx], p.hour, p.minute)
            } else {
                format!("매주 {} {:02}:{:02}", wd_ko[idx], p.hour, p.minute)
            }
        }
    };
    let win_label = if is_en {
        p.window.to_string()
    } else {
        match p.window {
            "24h" => String::from("24시간"),
            "7d" => String::from("7일"),
            "30d" => String::from("30일"),
            "90d" => String::from("90일"),
            other => other.to_string(),
        }
    };
    let att_label = [("xlsx", "Excel"), ("pdf", "PDF"), ("pptx", "PPT")]
        .iter()
        .filter(|(kind, _)| p.attachments.iter().any(|a| a == kind))
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join("+");
    let att_label = if att_label.is_empty() { "Report" } else { att_label.as_str() };
    let full = format!("[{cadence_tag}] {title} ({win_label} · {att_label})");
    full.chars().take(120).collect()
}

pub fn validate_create_input(
    input: &CreateReportScheduleInput,
    actor: &str,
    now_s: i64,
) -> Result<ReportEmailSchedule, String> {
    let report_id = input.report_id.trim();
    if !ALLOWED_REPORT_IDS.contains(&report_id) {
        return Err(String::from("invalid_report_id"));
    }
    let window = input.window.trim().to_ascii_lowercase();
    if !ALLOWED_WINDOWS.contains(&window.as_str()) {
        return Err(String::from("invalid_window"));
    }
    let scope = sanitize_scope(&input.scope)?;
    let lang = input.lang.trim().to_ascii_lowercase();
    if !ALLOWED_LANGS.contains(&lang.as_str()) {
        return Err(String::from("invalid_lang"));
    }
    let pdf_variant = input.pdf_variant.trim().to_ascii_lowercase();
    if !ALLOWED_PDF_VARIANTS.contains(&pdf_variant.as_str()) {
        return Err(String::from("invalid_pdf_variant"));
    }
    let attachments = validate_and_normalize_attachments(&input.attachments, report_id)?;
    let recipients = validate_and_normalize_recipients(&input.recipients)?;
    let cadence = input.cadence.trim().to_ascii_lowercase();
    if !ALLOWED_CADENCES.contains(&cadence.as_str()) {
        return Err(String::from("invalid_cadence"));
    }
    if input.weekday > 6 {
        return Err(String::from("invalid_weekday"));
    }
    if !(1..=28).contains(&input.day_of_month) {
        return Err(String::from("invalid_day_of_month"));
    }
    if input.hour > 23 {
        return Err(String::from("invalid_hour"));
    }
    if input.minute > 59 {
        return Err(String::from("invalid_minute"));
    }
    let tz = input.timezone.trim();
    if !ALLOWED_TIMEZONES.contains(&tz) {
        return Err(String::from("invalid_timezone"));
    }

    let raw_name = input.name.trim();
    let name = if raw_name.is_empty() {
        build_auto_schedule_name(&AutoScheduleNameParams {
            report_id,
            window: &window,
            lang: &lang,
            cadence: &cadence,
            weekday: input.weekday,
            day_of_month: input.day_of_month,
            hour: input.hour,
            minute: input.minute,
            attachments: &attachments,
        })
    } else {
        if raw_name.chars().count() > 120 || raw_name.chars().any(char::is_control) {
            return Err(String::from("invalid_schedule_name"));
        }
        raw_name.to_string()
    };

    let id_seed = format!("{now_s}:{actor}:{name}:{report_id}:{}", recipients.len());
    let digest = sha256_hex(id_seed.as_bytes());
    let short = digest.get(..12).unwrap_or("sched0000001");
    let id = format!("rep-sched-{short}");
    let now_iso = format_utc_rfc3339(now_s);
    let next_epoch = compute_next_run_epoch_s(
        &cadence,
        input.weekday,
        input.day_of_month,
        input.hour,
        input.minute,
        tz,
        now_s,
    );

    Ok(ReportEmailSchedule {
        id,
        name,
        enabled: input.enabled,
        report_id: report_id.to_string(),
        window,
        scope,
        lang,
        pdf_variant,
        hide_names: input.hide_names,
        attachments,
        recipients,
        cadence,
        weekday: input.weekday,
        day_of_month: input.day_of_month,
        hour: input.hour,
        minute: input.minute,
        timezone: tz.to_string(),
        created_by: actor.to_string(),
        created_at_utc: now_iso.clone(),
        updated_at_utc: now_iso,
        next_run_epoch_s: next_epoch,
        next_run_at_utc: format_utc_rfc3339(next_epoch),
        last_run_at_utc: None,
        last_run_status: String::from("never_run"),
        last_run_transport: None,
        last_run_summary: None,
        last_attachments: Vec::new(),
    })
}

pub fn apply_patch_input(
    existing: &ReportEmailSchedule,
    patch: &PatchReportScheduleInput,
    now_s: i64,
) -> Result<ReportEmailSchedule, String> {
    let mut updated = existing.clone();
    if let Some(ref raw) = patch.name {
        let name = raw.trim();
        if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
            return Err(String::from("invalid_schedule_name"));
        }
        updated.name = name.to_string();
    }
    if let Some(en) = patch.enabled {
        updated.enabled = en;
    }
    if let Some(ref rid) = patch.report_id {
        let t = rid.trim();
        if !ALLOWED_REPORT_IDS.contains(&t) {
            return Err(String::from("invalid_report_id"));
        }
        updated.report_id = t.to_string();
    }
    if let Some(ref win) = patch.window {
        let w = win.trim().to_ascii_lowercase();
        if !ALLOWED_WINDOWS.contains(&w.as_str()) {
            return Err(String::from("invalid_window"));
        }
        updated.window = w;
    }
    if let Some(ref sc) = patch.scope {
        updated.scope = sanitize_scope(sc)?;
    }
    if let Some(ref lg) = patch.lang {
        let l = lg.trim().to_ascii_lowercase();
        if !ALLOWED_LANGS.contains(&l.as_str()) {
            return Err(String::from("invalid_lang"));
        }
        updated.lang = l;
    }
    if let Some(ref pv) = patch.pdf_variant {
        let v = pv.trim().to_ascii_lowercase();
        if !ALLOWED_PDF_VARIANTS.contains(&v.as_str()) {
            return Err(String::from("invalid_pdf_variant"));
        }
        updated.pdf_variant = v;
    }
    if let Some(ref att) = patch.attachments {
        updated.attachments = att.clone();
    }
    // The report can change without its files, so both are checked together.
    updated.attachments = validate_and_normalize_attachments(&updated.attachments, &updated.report_id)?;
    if let Some(hide) = patch.hide_names {
        updated.hide_names = hide;
    }
    if let Some(ref rec) = patch.recipients {
        updated.recipients = validate_and_normalize_recipients(rec)?;
    }
    if let Some(ref cad) = patch.cadence {
        let c = cad.trim().to_ascii_lowercase();
        if !ALLOWED_CADENCES.contains(&c.as_str()) {
            return Err(String::from("invalid_cadence"));
        }
        updated.cadence = c;
    }
    if let Some(wd) = patch.weekday {
        if wd > 6 {
            return Err(String::from("invalid_weekday"));
        }
        updated.weekday = wd;
    }
    if let Some(dom) = patch.day_of_month {
        if !(1..=28).contains(&dom) {
            return Err(String::from("invalid_day_of_month"));
        }
        updated.day_of_month = dom;
    }
    if let Some(h) = patch.hour {
        if h > 23 {
            return Err(String::from("invalid_hour"));
        }
        updated.hour = h;
    }
    if let Some(m) = patch.minute {
        if m > 59 {
            return Err(String::from("invalid_minute"));
        }
        updated.minute = m;
    }
    if let Some(ref tz) = patch.timezone {
        let t = tz.trim();
        if !ALLOWED_TIMEZONES.contains(&t) {
            return Err(String::from("invalid_timezone"));
        }
        updated.timezone = t.to_string();
    }

    updated.updated_at_utc = format_utc_rfc3339(now_s);
    let next_epoch = compute_next_run_epoch_s(
        &updated.cadence,
        updated.weekday,
        updated.day_of_month,
        updated.hour,
        updated.minute,
        &updated.timezone,
        now_s,
    );
    updated.next_run_epoch_s = next_epoch;
    updated.next_run_at_utc = format_utc_rfc3339(next_epoch);
    Ok(updated)
}

async fn read_kv_json(db: &DbHandle, key: &str) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    let q_key = pg_quote_literal(key);
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {q_key} LIMIT 1");
    let res = db.query_single_readonly(&sql).await.ok()?;
    let row = res.rows.first()?;
    let text = cell_str(row, 0);
    serde_json::from_str::<Value>(&text).ok()
}

pub async fn load_schedules(db: &DbHandle) -> (Vec<ReportEmailSchedule>, &'static str) {
    if let Some(val) = read_kv_json(db, REPORT_SCHEDULES_KV_KEY).await {
        if let Some(items) = val.get("items") {
            if let Ok(parsed) = serde_json::from_value::<Vec<ReportEmailSchedule>>(items.clone()) {
                return (parsed, "postgres-audited");
            }
        }
    }
    let mem = mem_store()
        .read()
        .map(|g| g.schedules.clone())
        .unwrap_or_default();
    let storage = if db.settings_mutations_allowed() {
        "postgres-audited"
    } else {
        "memory-ephemeral"
    };
    (mem, storage)
}

pub async fn load_run_history(db: &DbHandle) -> Vec<ReportScheduleRunReceipt> {
    if let Some(val) = read_kv_json(db, REPORT_SCHEDULE_RUNS_KV_KEY).await {
        if let Some(items) = val.get("items") {
            if let Ok(parsed) =
                serde_json::from_value::<Vec<ReportScheduleRunReceipt>>(items.clone())
            {
                return parsed;
            }
        }
    }
    mem_store()
        .read()
        .map(|g| g.runs.clone())
        .unwrap_or_default()
}

pub async fn save_schedules(
    db: &DbHandle,
    schedules: &[ReportEmailSchedule],
    actor: &str,
    action_kind: &str,
    idem_key: &str,
) -> Result<&'static str, String> {
    if let Ok(mut guard) = mem_store().write() {
        guard.schedules = schedules.to_vec();
    }
    if db.settings_mutations_allowed() {
        let payload = json!({
            "schema_version": "fdai.evidence.report_schedules.v1",
            "updated_at_utc": format_utc_rfc3339(now_epoch_s()),
            "items": schedules,
        });
        db.execute_audited_kv_mutation(
            REPORT_SCHEDULES_KV_KEY,
            &payload.to_string(),
            actor,
            action_kind,
            idem_key,
        )
        .await?;
        Ok("postgres-audited")
    } else {
        Ok("memory-ephemeral")
    }
}

pub async fn append_run_receipt(
    db: &DbHandle,
    receipt: ReportScheduleRunReceipt,
    actor: &str,
) -> Result<(), String> {
    let mut history = load_run_history(db).await;
    history.insert(0, receipt.clone());
    history.truncate(MAX_SCHEDULE_RUN_HISTORY);
    if let Ok(mut guard) = mem_store().write() {
        guard.runs = history.clone();
    }
    if db.settings_mutations_allowed() {
        let payload = json!({
            "schema_version": "fdai.evidence.report_schedule_runs.v1",
            "updated_at_utc": format_utc_rfc3339(now_epoch_s()),
            "items": history,
        });
        let idem = format!("sched-run-{}", receipt.run_id);
        let _ = db
            .execute_audited_kv_mutation(
                REPORT_SCHEDULE_RUNS_KV_KEY,
                &payload.to_string(),
                actor,
                "evidence.report_schedule.run",
                &idem,
            )
            .await;
    }
    Ok(())
}

#[must_use]
pub fn report_title_for_locale(report_id: &str, is_en: bool) -> &'static str {
    match (report_id, is_en) {
        (crate::operations_report::REPORT_ID, false) => "운영·보안 보고서",
        (crate::operations_report::REPORT_ID, true) => "Operations and Security Report",
        ("security-posture-live", false) => "보안 · Entra 로그인·감사 종합 분석 보고서",
        ("security-posture-live", true) => "Security & Entra Log Forensics Report",
        ("audit-governance-live", false) => "운영 이력 · 위변조 점검 보고서",
        ("audit-governance-live", true) => "Operations History & Integrity Report",
        ("retention-policy-live", false) => "운영 데이터 보관 정책 보고서",
        ("retention-policy-live", true) => "Operational Data Retention Policy Report",
        ("ontology-scope-inventory-live", false) => "연결 구독 · 리소스 그룹 범위 보고서",
        ("ontology-scope-inventory-live", true) => "Connected Subscription & Scope Report",
        (_, false) => "FDAI 자율 운영 현황 보고서",
        (_, true) => "FDAI Autonomous Operations Executive Report",
    }
}

/// Where the operations report comes from: Core, with the sign-in of the person who sends it now. A scheduled
/// mail has no person; Core then knows the Console by the token that every
/// installation keeps in its Key Vault.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReportSource<'a> {
    pub operator_url: &'a str,
    pub by: crate::operations_report::Reader<'a>,
    /// Whether the Console runs behind its sign-in. It then looks names up with its own identity.
    pub trust_easy_auth: bool,
}

/// Generates the real `.xlsx` and/or `.pdf` report artifacts for a schedule and dispatches
/// them via the configured enterprise mail transport (ACS Email / Microsoft Graph / SMTP).
pub async fn execute_schedule_delivery(
    db: &DbHandle,
    from: &ReportSource<'_>,
    schedule: &ReportEmailSchedule,
    trigger: &str,
    triggered_by: &str,
) -> Result<(ReportScheduleRunReceipt, EmailDeliveryOutcome), String> {
    hydrate_acs_config_from_db(db).await;
    // A failed read keeps the last known settings; the settings screen reports the failure.
    let _ = hydrate_graph_mail_config(db).await;
    let is_en = schedule.lang.eq_ignore_ascii_case("en");
    if schedule.report_id == crate::operations_report::REPORT_ID {
        return deliver_operations_report(db, from, schedule, trigger, triggered_by, is_en).await;
    }
    let locale = if is_en {
        WorkbookLocale::En
    } else {
        WorkbookLocale::Ko
    };
    let pdf_lang = if is_en { PdfLang::En } else { PdfLang::Ko };
    let pdf_variant = if schedule.pdf_variant.eq_ignore_ascii_case("executive") {
        PdfVariant::Executive
    } else {
        PdfVariant::Detailed
    };

    let mut payload = crate::repos::evidence::fetch_reports_detailed(
        db,
        Some(&schedule.window),
        Some(&schedule.scope),
        Some(&schedule.report_id),
    )
    .await;
    let measured = payload
        .get("measurement_status")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "measured");
    if !measured {
        return skip_unmeasured_delivery(db, schedule, trigger, triggered_by, &payload, is_en).await;
    }

    let is_security = schedule.report_id == "security-posture-live";
    let site_pngs = if is_security {
        let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let capture_dir = super::site_login_probe::default_capture_dir(&cwd);
        let snap = super::site_login_probe::load_latest_site_login_captures(db, &capture_dir).await;
        let pngs =
            super::site_login_probe::load_captured_site_pngs(db, &snap, &capture_dir).await;
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(String::from("site_login_captures"), snap);
        }
        pngs
    } else {
        Vec::new()
    };

    let entra_snapshot = load_latest_entra_snapshot_value(db, &schedule.window).await;
    let canonical_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let content_sha = format!("sha256:{}", sha256_hex(&canonical_bytes));
    let safe_win: String = schedule
        .window
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let file_prefix = if is_security {
        "fdai-security-entra-report"
    } else {
        "fdai-operations-report"
    };

    let mut email_attachments: Vec<EmailAttachment> = Vec::new();

    if schedule.attachments.iter().any(|a| a == "xlsx") {
        let payload_clone = payload.clone();
        let entra_clone = entra_snapshot.clone();
        let sha_clone = content_sha.clone();
        let xlsx_bytes = tokio::task::spawn_blocking(move || {
            if is_security {
                render_security_report_xlsx(
                    &payload_clone,
                    &entra_clone,
                    locale,
                    false,
                    &sha_clone,
                )
            } else {
                let spec = build_evidence_report_workbook_spec(
                    &payload_clone,
                    locale,
                    false,
                    &sha_clone,
                );
                render_xlsx_bytes(&spec)
                    .map(|r| r.bytes)
                    .map_err(|e| e.to_string())
            }
        })
        .await
        .map_err(|e| format!("xlsx_join_error:{e}"))??;

        email_attachments.push(EmailAttachment {
            filename: format!("{file_prefix}-{safe_win}-{}.xlsx", schedule.lang),
            content_type: XLSX_CONTENT_TYPE.to_string(),
            bytes: xlsx_bytes,
        });
    }

    if schedule.attachments.iter().any(|a| a == "pdf") {
        let payload_clone = payload.clone();
        let entra_clone = entra_snapshot.clone();
        let sha_clone = content_sha.clone();
        let credits: Vec<CreditItem> = crate::pdf_engine::editorial_credits()
            .into_iter()
            .map(|c| CreditItem {
                slot: c.slot,
                file: c.file,
                photographer: c.photographer,
                title: c.title,
                url: c.url,
                license: c.license,
            })
            .collect();
        let pdf_bytes = tokio::task::spawn_blocking(move || {
            let composed = if is_security {
                crate::domains::evidence::wef_vector_pdf::compose_security_report_typst_with_captures(
                    &payload_clone,
                    &entra_clone,
                    pdf_variant,
                    pdf_lang,
                    false,
                    &sha_clone,
                    site_pngs,
                )
            } else {
                compose_wef_report_typst(
                    &payload_clone,
                    pdf_variant,
                    pdf_lang,
                    false,
                    &credits,
                    &sha_clone,
                )
            };
            let vassets: Vec<crate::pdf_engine::VirtualAsset> = composed
                .virtual_svgs
                .into_iter()
                .map(|(path, bytes)| crate::pdf_engine::VirtualAsset { path, bytes })
                .collect();
            crate::pdf_engine::compile_typst_to_pdf(&composed.typst_source, &vassets)
        })
        .await
        .map_err(|e| format!("pdf_join_error:{e}"))??;

        let variant_slug = match pdf_variant {
            PdfVariant::Executive => "executive",
            PdfVariant::Detailed => "detailed",
        };
        email_attachments.push(EmailAttachment {
            filename: format!(
                "{file_prefix}-{variant_slug}-{safe_win}-{}.pdf",
                schedule.lang
            ),
            content_type: String::from("application/pdf"),
            bytes: pdf_bytes,
        });
    }

    let title = report_title_for_locale(&schedule.report_id, is_en);
    let subject = format!("[FDAI] {} ({}, {})", title, schedule.window, schedule.name);
    let mode_tag = if is_en {
        "Live Measured"
    } else {
        "실제 운영 데이터"
    };
    let att_names: Vec<String> = email_attachments
        .iter()
        .map(|a| format!("{} ({} KB)", a.filename, a.bytes.len().div_ceil(1024)))
        .collect();
    let now_s = now_epoch_s();
    let executed_at_utc = format_utc_rfc3339(now_s);

    let text_body = if is_en {
        format!(
            "FDAI Scheduled Report Delivery\n\
             Schedule: {}\n\
             Report: {}\n\
             Window / Scope: {} / {}\n\
             Data Basis: {}\n\
             Generated At (UTC): {}\n\
             Integrity Digest: {}\n\
             Attachments:\n- {}\n\n\
             Zero-PII and read-only boundary enforced. No autonomous cloud mutations were performed.",
            schedule.name,
            title,
            schedule.window,
            schedule.scope,
            mode_tag,
            executed_at_utc,
            content_sha,
            att_names.join("\n- ")
        )
    } else {
        format!(
            "FDAI 정기 운영 · 보안 보고서 발송 안내\n\
             일정명: {}\n\
             보고서: {}\n\
             기간 / 범위: {} / {}\n\
             데이터 구분: {}\n\
             생성 시각 (UTC): {}\n\
             무결성 확인 코드: {}\n\
             첨부 파일:\n- {}\n\n\
             Zero-PII 및 읽기 전용 조회 경계가 적용되었습니다. 자동 변경 실행은 포함되지 않습니다.",
            schedule.name,
            title,
            schedule.window,
            schedule.scope,
            mode_tag,
            executed_at_utc,
            content_sha,
            att_names.join("\n- ")
        )
    };

    let html_att_items: String = email_attachments
        .iter()
        .map(|a| {
            format!(
                "<li><code>{}</code> ({} KB)</li>",
                escape_html_basic(&a.filename),
                a.bytes.len().div_ceil(1024)
            )
        })
        .collect();
    let html_body = format!(
        "<!doctype html><html><body style=\"font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;color:#0f172a;line-height:1.55\">\
         <h2 style=\"margin:0 0 8px 0;font-size:18px\">{}</h2>\
         <p style=\"margin:0 0 12px 0;color:#475569;font-size:13px\">{} | {} / {} | {}</p>\
         <table style=\"border-collapse:collapse;font-size:13px;margin-bottom:14px\">\
         <tr><td style=\"padding:4px 12px 4px 0;color:#64748b\">Schedule</td><td><strong>{}</strong></td></tr>\
         <tr><td style=\"padding:4px 12px 4px 0;color:#64748b\">Generated (UTC)</td><td><code>{}</code></td></tr>\
         <tr><td style=\"padding:4px 12px 4px 0;color:#64748b\">SHA-256</td><td><code>{}</code></td></tr>\
         </table>\
         <p style=\"margin:0 0 6px 0;font-weight:600;font-size:13px\">Attachments</p>\
         <ul style=\"margin:0 0 14px 18px;padding:0;font-size:13px\">{}</ul>\
         <p style=\"font-size:12px;color:#64748b\">FDAI Console · Zero-PII & Read-Only Snapshot</p>\
         </body></html>",
        escape_html_basic(title),
        escape_html_basic(mode_tag),
        escape_html_basic(&schedule.window),
        escape_html_basic(&schedule.scope),
        escape_html_basic(&schedule.lang.to_ascii_uppercase()),
        escape_html_basic(&schedule.name),
        escape_html_basic(&executed_at_utc),
        escape_html_basic(&content_sha),
        html_att_items,
    );

    let email_msg = EmailMessage {
        recipients: schedule.recipients.clone(),
        subject,
        text_body,
        html_body,
        attachments: email_attachments,
    };

    let outcome = send_email_with_attachments(&email_msg).await;
    record_delivery(db, schedule, trigger, triggered_by, now_s, outcome).await
}

/// A report without measured data is not sent. The run history and the schedule keep the reason, so the
/// operator sees why no mail came. Nothing is put in place of the missing data.
async fn skip_unmeasured_delivery(
    db: &DbHandle,
    schedule: &ReportEmailSchedule,
    trigger: &str,
    triggered_by: &str,
    payload: &Value,
    is_en: bool,
) -> Result<(ReportScheduleRunReceipt, EmailDeliveryOutcome), String> {
    let cause = if !db.is_configured() {
        if is_en {
            "the database is not connected"
        } else {
            "데이터베이스가 연결되지 않았습니다"
        }
    } else if is_en {
        "the report data could not be read"
    } else {
        "보고서 데이터를 읽지 못했습니다"
    };
    let reason = payload
        .get("reason")
        .and_then(Value::as_str)
        .map(|r| format!(" ({r})"))
        .unwrap_or_default();
    let detail = if is_en {
        format!("Not sent: {cause}{reason}. There is no measured data for this report.")
    } else {
        format!("보내지 않았습니다. {cause}{reason}. 이 보고서에 쓸 측정값이 없습니다.")
    };
    record_skipped(db, schedule, trigger, triggered_by, detail).await
}

async fn record_skipped(
    db: &DbHandle,
    schedule: &ReportEmailSchedule,
    trigger: &str,
    triggered_by: &str,
    detail: String,
) -> Result<(ReportScheduleRunReceipt, EmailDeliveryOutcome), String> {
    let outcome = EmailDeliveryOutcome {
        status: String::from(STATUS_SKIPPED_UNMEASURED),
        transport: String::from("none"),
        message_id: None,
        detail,
        attachments_summary: Vec::new(),
    };
    record_delivery(db, schedule, trigger, triggered_by, now_epoch_s(), outcome).await
}

/// Why the operations report was not mailed, and what helps.
fn operations_report_missing(f: &crate::operations_report::Failure, trigger: &str, is_en: bool) -> String {
    use crate::domains::operations::CoreUnavailable;
    use crate::operations_report::Failure;
    let (en, ko) = match f {
        Failure::Core(CoreUnavailable::Refused) if trigger == "scheduler" => (
            "FDAI Core did not accept the scheduled report. Update the Console and Core to the same version. Until then, use \"Send now\" or download the report on the screen.",
            "FDAI Core가 예약 보고서의 요청을 받아들이지 않았습니다. Console과 Core를 같은 버전으로 업데이트하세요. 그 전에는 '지금 발송'을 쓰거나 화면에서 내려받을 수 있습니다.",
        ),
        Failure::Core(CoreUnavailable::Refused) => ("Your sign-in cannot read the investigation.", "지금 로그인으로는 조사 자료를 읽을 수 없습니다."),
        Failure::Core(CoreUnavailable::Unsupported) => ("This version of FDAI Core has no investigation yet.", "지금 버전의 FDAI Core에는 조사 자료가 없습니다."),
        Failure::Core(_) => ("FDAI Core did not answer.", "FDAI Core가 응답하지 않았습니다."),
        _ => ("The files could not be made.", "파일을 만들지 못했습니다."),
    };
    if is_en { format!("Not sent. {en}") } else { format!("보내지 않았습니다. {ko}") }
}

/// Mails the operations report. All its files come from the same facts, as on the screen.
async fn deliver_operations_report(
    db: &DbHandle,
    from: &ReportSource<'_>,
    schedule: &ReportEmailSchedule,
    trigger: &str,
    triggered_by: &str,
    is_en: bool,
) -> Result<(ReportScheduleRunReceipt, EmailDeliveryOutcome), String> {
    use crate::operations_report::{build, investigation, people, role_names, subscription_names, Choice, Period};
    use fdai_report_studio::model::{Audience, Locale};
    let ((mut names, scopes), roles) = tokio::join!(subscription_names(db), role_names(db));
    let mut subscriptions = std::collections::BTreeSet::new();
    if schedule.scope != "all" {
        let Some(id) = scopes.get(&schedule.scope).or_else(|| names.get_key_value(&schedule.scope).map(|(id, _)| id)) else {
            let detail = if is_en { "Not sent. The chosen subscription is no longer connected." } else { "보내지 않았습니다. 고른 구독이 더 이상 연결되어 있지 않습니다." };
            return record_skipped(db, schedule, trigger, triggered_by, detail.into()).await;
        };
        subscriptions.insert(id.clone());
    }
    names.extend(roles);
    let choice = Choice {
        locale: if is_en { Locale::En } else { Locale::Ko },
        audience: if schedule.pdf_variant == "executive" { Audience::Executive } else { Audience::Security },
        period: Period::parse(Some(&schedule.window), None, None).unwrap_or(Period::LastDays(7)),
        subscriptions,
        hide_names: schedule.hide_names,
        offset: match schedule.timezone.as_str() {
            "Asia/Seoul" => (540, "KST"),
            "Asia/Tokyo" => (540, "JST"),
            _ => (0, "UTC"),
        },
    };
    let made = async {
        let found = investigation(from.operator_url, from.by).await?;
        let people = people(from.trust_easy_auth, &found, &choice).await;
        let made = std::sync::Arc::new(build(&found, &choice, names, people, now_epoch_s())?);
        made.files().await?;
        Ok(made)
    }
    .await;
    let made = match made {
        Ok(r) => r,
        Err(f) => return record_skipped(db, schedule, trigger, triggered_by, operations_report_missing(&f, trigger, is_en)).await,
    };
    let files = made.files().await.map_err(|f| f.code().to_string())?;
    let outcome = send_email_with_attachments(&operations_report_mail(schedule, &choice, &made, files, is_en)).await;
    record_delivery(db, schedule, trigger, triggered_by, now_epoch_s(), outcome).await
}

/// The mail with the chosen files. Its text comes from the same facts as the files.
pub(crate) fn operations_report_mail(
    schedule: &ReportEmailSchedule,
    choice: &crate::operations_report::Choice,
    made: &crate::operations_report::Report,
    files: &crate::operations_report::Files,
    is_en: bool,
) -> EmailMessage {
    let attachments: Vec<EmailAttachment> = [
        ("xlsx", XLSX_CONTENT_TYPE, &files.xlsx),
        ("pdf", "application/pdf", &files.pdf),
        ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation", &files.pptx),
    ]
    .into_iter()
    .filter(|(kind, _, _)| schedule.attachments.iter().any(|a| a == kind))
    .map(|(kind, content_type, bytes)| EmailAttachment {
        filename: crate::domains::evidence::operations_report_api::file_name(made.id(), choice, kind),
        content_type: content_type.to_string(),
        bytes: bytes.clone(),
    })
    .collect();
    let title = report_title_for_locale(&schedule.report_id, is_en);
    let about = made.preview();
    let about = |key: &str| about["report"][key].as_str().unwrap_or_default().to_string();
    let list = attachments.iter().map(|a| a.filename.as_str()).collect::<Vec<_>>();
    let files_word = if is_en { "Attached files" } else { "첨부 파일" };
    let text_body = format!("{title}\n{}\n\n{}\n\n{files_word}\n- {}\n", about("subtitle"), about("lead"), list.join("\n- "));
    let html_body = format!(
        "<!doctype html><html><body style=\"font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;color:#0b1733;line-height:1.6\">\
         <h2 style=\"margin:0 0 6px;font-size:18px\">{}</h2><p style=\"margin:0 0 16px;color:#5b6785;font-size:13px\">{}</p>\
         <p style=\"margin:0 0 16px;font-size:14px\">{}</p><p style=\"margin:0 0 4px;font-weight:600;font-size:13px\">{files_word}</p>\
         <ul style=\"margin:0;padding-left:18px;font-size:13px\">{}</ul></body></html>",
        escape_html_basic(title),
        escape_html_basic(&about("subtitle")),
        escape_html_basic(&about("lead")),
        list.iter().map(|f| format!("<li>{}</li>", escape_html_basic(f))).collect::<String>(),
    );
    EmailMessage {
        recipients: schedule.recipients.clone(),
        subject: format!("[FDAI] {title} ({})", made.id()),
        text_body,
        html_body,
        attachments,
    }
}

async fn record_delivery(
    db: &DbHandle,
    schedule: &ReportEmailSchedule,
    trigger: &str,
    triggered_by: &str,
    now_s: i64,
    outcome: EmailDeliveryOutcome,
) -> Result<(ReportScheduleRunReceipt, EmailDeliveryOutcome), String> {
    let run_id_hash = sha256_hex(format!("{}:{}:{}", schedule.id, now_s, trigger).as_bytes());
    let run_id = format!("run-{}", run_id_hash.get(..12).unwrap_or("000000000001"));

    let receipt = ReportScheduleRunReceipt {
        run_id,
        schedule_id: schedule.id.clone(),
        schedule_name: schedule.name.clone(),
        report_id: schedule.report_id.clone(),
        trigger: trigger.to_string(),
        triggered_by: triggered_by.to_string(),
        executed_at_utc: format_utc_rfc3339(now_s),
        status: outcome.status.clone(),
        transport: outcome.transport.clone(),
        message_id: outcome.message_id.clone(),
        recipient_count: if outcome.status == STATUS_SKIPPED_UNMEASURED {
            0
        } else {
            schedule.recipients.len()
        },
        detail: outcome.detail.clone(),
        attachments: outcome.attachments_summary.clone(),
    };

    append_run_receipt(db, receipt.clone(), triggered_by).await?;
    Ok((receipt, outcome))
}

fn escape_html_basic(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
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

/// Evaluates all enabled schedules and executes any due items (`next_run_epoch_s <= now_s`).
pub async fn run_due_schedules_once(db: &DbHandle, operator_url: &str, trust_easy_auth: bool) -> usize {
    let now_s = now_epoch_s();
    // Another Console may have sent a report since this one last read the schedules, so its memory is no
    // basis for a delivery.
    if db.settings_mutations_allowed() && read_kv_json(db, REPORT_SCHEDULES_KV_KEY).await.is_none() {
        return 0;
    }
    let (mut schedules, _) = load_schedules(db).await;
    let mut executed = 0_usize;

    for at in 0..schedules.len() {
        let sched = &mut schedules[at];
        if !sched.enabled || sched.next_run_epoch_s > now_s {
            continue;
        }
        // Another Console may have taken over during a slow delivery. Nobody gets a report twice.
        if !crate::shared_work::is_mine() {
            break;
        }
        if let Ok((receipt, _)) =
            execute_schedule_delivery(db, &ReportSource { operator_url, by: crate::operations_report::Reader::Schedule, trust_easy_auth }, sched, "scheduler", "system:report-scheduler").await
        {
            sched.last_run_at_utc = Some(receipt.executed_at_utc.clone());
            sched.last_run_status = receipt.status.clone();
            sched.last_run_transport = Some(receipt.transport.clone());
            sched.last_run_summary = Some(receipt.detail.clone());
            sched.last_attachments = receipt.attachments.clone();
            let next_epoch = compute_next_run_epoch_s(
                &sched.cadence,
                sched.weekday,
                sched.day_of_month,
                sched.hour,
                sched.minute,
                &sched.timezone,
                now_s,
            );
            sched.next_run_epoch_s = next_epoch;
            sched.next_run_at_utc = format_utc_rfc3339(next_epoch);
            sched.updated_at_utc = format_utc_rfc3339(now_s);
            executed += 1;
            // Saved after each delivery, so that a Console that takes over does not send this one again.
            let idem = format!("sched-tick-{now_s}-{}", schedules[at].id);
            if let Err(reason) = save_schedules(db, &schedules, "system:report-scheduler", "evidence.report_schedule.tick", &idem).await {
                eprintln!("report schedule: the next time was not saved: {reason}");
            }
        }
    }
    executed
}

/// Spawns the periodic background worker that dispatches due scheduled report emails.
pub fn spawn_report_schedule_worker(db: DbHandle, operator_url: String, trust_easy_auth: bool) {
    let disabled = fdai_contracts::runtime_settings::var("FDAI_REPORT_SCHEDULER_DISABLED")
        .ok()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"));
    if disabled {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        // Skip immediate tick at boot so startup stays instant.
        interval.tick().await;
        loop {
            interval.tick().await;
            let _ = run_due_schedules_once(&db, &operator_url, trust_easy_auth).await;
        }
    });
}

pub async fn build_schedules_overview_payload(db: &DbHandle) -> Value {
    hydrate_acs_config_from_db(db).await;
    // A failed read keeps the last known settings; the settings screen reports the failure.
    let _ = hydrate_graph_mail_config(db).await;
    let (schedules, storage) = load_schedules(db).await;
    let runs = load_run_history(db).await;
    let transport = inspect_mail_transport_status();
    json!({
        "schema_version": "fdai.evidence.report_schedules.v1",
        "domain": "evidence",
        "panel": "reports",
        "measurement_status": "measured",
        "storage": storage,
        "execution_authority": false,
        "mail_transport": transport,
        "count": schedules.len(),
        "items": schedules,
        "recent_runs": runs,
        "allowed_report_ids": ALLOWED_REPORT_IDS,
        "allowed_timezones": ALLOWED_TIMEZONES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_validation_blocks_injection_and_malformed_addresses() {
        assert!(is_valid_schedule_email("secops@example.com"));
        assert!(is_valid_schedule_email("cloud.admin+alerts@sub.example.co.kr"));
        assert!(!is_valid_schedule_email("bad\r\nBcc:evil@example.com"));
        assert!(!is_valid_schedule_email("no-at-symbol.example.com"));
        assert!(!is_valid_schedule_email("user@localhost"));
        assert!(!is_valid_schedule_email(""));
    }

    #[test]
    fn next_run_calculator_advances_daily_weekly_and_monthly_deterministically() {
        // 2026-12-16T00:00:00Z (Wednesday) -> Asia/Seoul is 09:00:00 KST
        let base_s = days_from_civil(2026, 12, 16) * 86_400;
        // Daily at 09:30 KST (= 00:30 UTC same day)
        let daily = compute_next_run_epoch_s("daily", 1, 1, 9, 30, "Asia/Seoul", base_s);
        assert_eq!(format_utc_rfc3339(daily), "2026-12-16T00:30:00Z");

        // Daily at 08:30 KST (already passed -> next day 2026-12-16T23:30:00Z)
        let daily_next = compute_next_run_epoch_s("daily", 1, 1, 8, 30, "Asia/Seoul", base_s);
        assert_eq!(format_utc_rfc3339(daily_next), "2026-12-16T23:30:00Z");

        // Weekly Monday (1) 09:00 UTC -> 2026-12-21T09:00:00Z
        let weekly = compute_next_run_epoch_s("weekly", 1, 1, 9, 0, "UTC", base_s);
        assert_eq!(format_utc_rfc3339(weekly), "2026-12-21T09:00:00Z");

        // Monthly 1st 09:00 UTC -> 2027-01-01T09:00:00Z
        let monthly = compute_next_run_epoch_s("monthly", 1, 1, 9, 0, "UTC", base_s);
        assert_eq!(format_utc_rfc3339(monthly), "2027-01-01T09:00:00Z");
    }

    #[test]
    fn create_input_validation_normalizes_and_rejects_bad_fields() -> Result<(), String> {
        let valid = CreateReportScheduleInput {
            name: String::from("주간 보안 · Entra 보고서"),
            enabled: true,
            report_id: String::from("security-posture-live"),
            window: String::from("7d"),
            scope: String::from("all"),
            lang: String::from("ko"),
            pdf_variant: String::from("detailed"), hide_names: false,
            attachments: vec![String::from("xlsx"), String::from("pdf"), String::from("xlsx")],
            recipients: vec![String::from("SecOps@Example.COM, ciso@example.com")],
            cadence: String::from("weekly"),
            weekday: 1,
            day_of_month: 1,
            hour: 9,
            minute: 0,
            timezone: String::from("Asia/Seoul"),
        };
        let created = validate_create_input(&valid, "operator-1", 1_797_379_200)?;
        assert_eq!(created.attachments, vec!["xlsx", "pdf"]);
        assert_eq!(created.recipients, vec!["secops@example.com", "ciso@example.com"]);
        assert!(created.id.starts_with("rep-sched-"));

        let mut auto_named = valid.clone();
        auto_named.name = String::new();
        auto_named.cadence = String::from("daily");
        let auto_created = validate_create_input(&auto_named, "operator-1", 1_797_379_200)?;
        assert!(auto_created.name.starts_with("[매일 09:00]"));
        assert!(auto_created.name.contains("Excel+PDF"));

        let mut auto_en = valid.clone();
        auto_en.name = String::new();
        auto_en.lang = String::from("en");
        auto_en.cadence = String::from("monthly");
        auto_en.day_of_month = 15;
        let auto_en_created = validate_create_input(&auto_en, "operator-1", 1_797_379_200)?;
        assert!(auto_en_created.name.starts_with("[Monthly D15 09:00]"));

        let mut bad = valid;
        bad.attachments = vec![];
        assert!(validate_create_input(&bad, "operator-1", 1_797_379_200).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_schedule_without_measured_data_sends_no_mail_and_says_why() -> Result<(), String> {
        let db = DbHandle::from_dsn_opt(None, false);
        for (lang, expected) in [("ko", "데이터베이스가 연결되지 않았습니다"), ("en", "the database is not connected")] {
            let schedule = validate_create_input(
                &CreateReportScheduleInput {
                    name: format!("daily-{lang}"),
                    enabled: true,
                    report_id: String::from("security-posture-live"),
                    window: String::from("7d"),
                    scope: String::from("all"),
                    lang: String::from(lang),
                    pdf_variant: String::from("detailed"), hide_names: false,
                    attachments: vec![String::from("xlsx"), String::from("pdf")],
                    recipients: vec![String::from("secops@example.com")],
                    cadence: String::from("daily"),
                    weekday: 1,
                    day_of_month: 1,
                    hour: 9,
                    minute: 0,
                    timezone: String::from("UTC"),
                },
                "operator-1",
                1_797_379_200,
            )?;
            let (receipt, outcome) =
                execute_schedule_delivery(&db, &ReportSource::default(), &schedule, "scheduler", "test").await?;
            assert_eq!(receipt.status, STATUS_SKIPPED_UNMEASURED);
            assert!(receipt.detail.contains(expected), "{}", receipt.detail);
            assert_eq!(receipt.transport, "none");
            assert_eq!(receipt.recipient_count, 0);
            // No file exists that somebody could take for a report.
            assert!(receipt.attachments.is_empty() && outcome.attachments_summary.is_empty());
            assert!(load_run_history(&db).await.iter().any(|r| r.run_id == receipt.run_id));
        }
        Ok(())
    }
}
