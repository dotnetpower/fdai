// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Automatic column type inference, numeric statistics (min/mean/median/max/IQR outliers),
//! and token classifiers for tabular dataset profiling.

use std::collections::BTreeMap;

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, SheetCategory, WorkbookLocale,
};

use super::parse::RawTable;

#[derive(Clone, Debug, Default)]
pub(super) struct NumericStats {
    pub(super) min: Option<f64>,
    pub(super) max: Option<f64>,
    pub(super) mean: Option<f64>,
    pub(super) median: Option<f64>,
    pub(super) sum: Option<f64>,
    pub(super) outlier_count: usize,
}

#[derive(Clone, Debug)]
pub(super) struct ColumnProfile {
    pub(super) index: usize,
    pub(super) header: String,
    pub(super) kind: ColumnKind,
    pub(super) total: ColumnTotal,
    pub(super) percent_scale_100: bool,
    pub(super) measured_count: usize,
    pub(super) missing_count: usize,
    pub(super) distinct_count: usize,
    pub(super) numeric_values: Vec<f64>,
    pub(super) value_counts: BTreeMap<String, usize>,
    pub(super) stats: NumericStats,
}

pub(super) fn profile_table(raw: &RawTable) -> Vec<ColumnProfile> {
    let col_count = raw.headers.len();
    let mut profiles = Vec::with_capacity(col_count);

    for col_idx in 0..col_count {
        let header = raw.headers[col_idx].clone();
        let mut measured_count = 0_usize;
        let mut missing_count = 0_usize;
        let mut value_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut parsed_nums: Vec<f64> = Vec::new();
        let mut all_integers = true;
        let mut currency_prefix_hits = 0_usize;
        let mut percent_suffix_hits = 0_usize;
        let mut datetime_hits = 0_usize;

        for row in &raw.rows {
            let cell = row.get(col_idx).map(|s| s.trim()).unwrap_or("");
            if cell.is_empty() || is_missing_token(cell) {
                missing_count += 1;
                continue;
            }
            measured_count += 1;
            *value_counts.entry(cell.to_string()).or_insert(0) += 1;

            if looks_like_iso_datetime(cell) {
                datetime_hits += 1;
            }
            if let Some((num, had_currency, had_percent, is_int)) = parse_numeric_token(cell) {
                parsed_nums.push(num);
                if had_currency {
                    currency_prefix_hits += 1;
                }
                if had_percent {
                    percent_suffix_hits += 1;
                }
                if !is_int {
                    all_integers = false;
                }
            }
        }

        let distinct_count = value_counts.len();
        let numeric_ratio = if measured_count > 0 {
            parsed_nums.len() as f64 / measured_count as f64
        } else {
            0.0
        };
        let header_lower = header.to_ascii_lowercase();

        let (kind, percent_scale_100) = if measured_count > 0 && numeric_ratio >= 0.85 {
            if currency_prefix_hits * 2 >= parsed_nums.len()
                || header_looks_currency(&header_lower)
            {
                (ColumnKind::CurrencyUsd, false)
            } else if percent_suffix_hits * 2 >= parsed_nums.len()
                || header_looks_percent(&header_lower)
            {
                let max_abs = parsed_nums
                    .iter()
                    .copied()
                    .fold(0.0_f64, |acc, v| acc.max(v.abs()));
                let scale_100 = percent_suffix_hits > 0 || (max_abs > 1.0 && max_abs <= 100.0);
                let normalized_in_unit = parsed_nums.iter().all(|&v| {
                    let nv = if scale_100 { v / 100.0 } else { v };
                    (0.0..=1.0001).contains(&nv)
                });
                if normalized_in_unit {
                    (ColumnKind::DataBar, scale_100)
                } else {
                    (ColumnKind::Percent, scale_100)
                }
            } else if all_integers && !header_looks_identifier(&header_lower) {
                (ColumnKind::Integer, false)
            } else if !header_looks_identifier(&header_lower) {
                (ColumnKind::Decimal, false)
            } else {
                (ColumnKind::Text, false)
            }
        } else if measured_count > 0 && datetime_hits * 10 >= measured_count * 8 {
            (ColumnKind::DateTime, false)
        } else if is_status_column(&header_lower, &value_counts, measured_count) {
            (ColumnKind::StatusBadge, false)
        } else {
            (ColumnKind::Text, false)
        };

        let normalized_nums: Vec<f64> = if matches!(
            kind,
            ColumnKind::Integer
                | ColumnKind::Decimal
                | ColumnKind::CurrencyUsd
                | ColumnKind::Percent
                | ColumnKind::DataBar
        ) {
            parsed_nums
                .iter()
                .map(|&v| if percent_scale_100 { v / 100.0 } else { v })
                .collect()
        } else {
            Vec::new()
        };

        let stats = compute_numeric_stats(&normalized_nums);

        let total = if col_idx == 0 {
            ColumnTotal::Count
        } else {
            match kind {
                ColumnKind::CurrencyUsd | ColumnKind::Integer => ColumnTotal::Sum,
                ColumnKind::Decimal | ColumnKind::Percent | ColumnKind::DataBar => {
                    ColumnTotal::Average
                }
                ColumnKind::Text | ColumnKind::DateTime | ColumnKind::StatusBadge => {
                    ColumnTotal::None
                }
            }
        };

        profiles.push(ColumnProfile {
            index: col_idx,
            header,
            kind,
            total,
            percent_scale_100,
            measured_count,
            missing_count,
            distinct_count,
            numeric_values: normalized_nums,
            value_counts,
            stats,
        });
    }

    profiles
}

pub(super) fn parse_typed_cell(raw: &str, profile: &ColumnProfile) -> CellValue {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return match profile.kind {
            ColumnKind::Text | ColumnKind::DateTime | ColumnKind::StatusBadge => CellValue::Empty,
            _ => CellValue::NotMeasured,
        };
    }
    if is_missing_token(trimmed) {
        return CellValue::NotMeasured;
    }

    match profile.kind {
        ColumnKind::Integer => {
            if let Some((num, _, _, _)) = parse_numeric_token(trimmed) {
                CellValue::Integer(num.round() as i64)
            } else {
                CellValue::Text(trimmed.to_string())
            }
        }
        ColumnKind::Decimal | ColumnKind::CurrencyUsd => {
            if let Some((num, _, _, _)) = parse_numeric_token(trimmed) {
                CellValue::Float(num)
            } else {
                CellValue::Text(trimmed.to_string())
            }
        }
        ColumnKind::Percent | ColumnKind::DataBar => {
            if let Some((num, _, _, _)) = parse_numeric_token(trimmed) {
                let val = if profile.percent_scale_100 {
                    num / 100.0
                } else {
                    num
                };
                CellValue::Float(val)
            } else {
                CellValue::Text(trimmed.to_string())
            }
        }
        ColumnKind::Text | ColumnKind::DateTime | ColumnKind::StatusBadge => {
            CellValue::Text(trimmed.to_string())
        }
    }
}

pub(super) fn select_best_category_column(profiles: &[ColumnProfile]) -> Option<&ColumnProfile> {
    let mut best: Option<(&ColumnProfile, usize)> = None;
    for p in profiles {
        if !matches!(p.kind, ColumnKind::Text | ColumnKind::StatusBadge) {
            continue;
        }
        if p.distinct_count < 2 || p.distinct_count > 16 {
            continue;
        }
        let score = if p.kind == ColumnKind::Text && p.distinct_count <= 10 {
            100 - p.distinct_count
        } else if p.kind == ColumnKind::Text {
            60
        } else {
            40
        };
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((p, score));
        }
    }
    best.map(|(p, _)| p)
}

fn compute_numeric_stats(values: &[f64]) -> NumericStats {
    if values.is_empty() {
        return NumericStats::default();
    }
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return NumericStats::default();
    }
    sorted.sort_by(|a, b| a.total_cmp(b));

    let n = sorted.len();
    let min = sorted[0];
    let max = sorted[n - 1];
    let sum: f64 = sorted.iter().sum();
    let mean = sum / n as f64;
    let median = percentile_sorted(&sorted, 0.50);

    let outlier_count = if n >= 6 {
        let q1 = percentile_sorted(&sorted, 0.25);
        let q3 = percentile_sorted(&sorted, 0.75);
        let iqr = q3 - q1;
        if iqr > f64::EPSILON {
            let lower = q1 - 1.5 * iqr;
            let upper = q3 + 1.5 * iqr;
            sorted.iter().filter(|&&v| v < lower || v > upper).count()
        } else {
            0
        }
    } else {
        0
    };

    NumericStats {
        min: Some(min),
        max: Some(max),
        mean: Some(mean),
        median: Some(median),
        sum: Some(sum),
        outlier_count,
    }
}

fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let rank = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    let frac = rank - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

pub(super) fn parse_numeric_token(raw: &str) -> Option<(f64, bool, bool, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut s = trimmed;
    let mut had_currency = false;
    let mut had_percent = false;

    if let Some(rest) = s.strip_prefix('$') {
        had_currency = true;
        s = rest.trim();
    } else if let Some(rest) = s.strip_prefix("USD ") {
        had_currency = true;
        s = rest.trim();
    }
    if let Some(rest) = s.strip_suffix('%') {
        had_percent = true;
        s = rest.trim();
    }
    let cleaned = s.replace(',', "");
    if cleaned.is_empty() {
        return None;
    }
    let val: f64 = cleaned.parse().ok()?;
    if !val.is_finite() {
        return None;
    }
    let is_int = !cleaned.contains('.') && !cleaned.contains('e') && !cleaned.contains('E');
    Some((val, had_currency, had_percent, is_int))
}

pub(super) fn is_missing_token(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "null"
            | "none"
            | "n/a"
            | "na"
            | "-"
            | "—"
            | "not measured"
            | "not_measured"
            | "not-measured"
            | "unmeasured"
            | "미측정"
            | "미수집"
    )
}

fn looks_like_iso_datetime(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

fn header_looks_currency(h: &str) -> bool {
    [
        "usd", "cost", "price", "spend", "saving", "budget", "revenue", "amount", "fee", "비용",
        "절감", "금액", "예산", "단가",
    ]
    .iter()
    .any(|kw| h.contains(kw))
}

fn header_looks_percent(h: &str) -> bool {
    [
        "pct",
        "percent",
        "rate",
        "ratio",
        "score",
        "util",
        "availability",
        "sla",
        "coverage",
        "completion",
        "share",
        "비율",
        "점수",
        "가용성",
        "완료율",
        "사용률",
        "점유율",
        "커버리지",
    ]
    .iter()
    .any(|kw| h.contains(kw))
}

fn header_looks_identifier(h: &str) -> bool {
    h == "id"
        || h.ends_with("_id")
        || h.ends_with("-id")
        || h.contains("port")
        || h.contains("zip")
        || h.contains("code")
}

fn is_status_column(
    header_lower: &str,
    counts: &BTreeMap<String, usize>,
    measured: usize,
) -> bool {
    if measured == 0 || counts.is_empty() || counts.len() > 10 {
        return false;
    }
    let header_match = [
        "status",
        "severity",
        "state",
        "level",
        "risk",
        "impact",
        "grade",
        "tier",
        "health",
        "result",
        "상태",
        "심각도",
        "등급",
        "위험",
        "결과",
    ]
    .iter()
    .any(|kw| header_lower.contains(kw));
    if header_match {
        return true;
    }
    let tone_hits = counts
        .keys()
        .filter(|k| is_critical_token(k) || is_warning_token(k) || is_positive_token(k))
        .count();
    tone_hits >= 2
}

pub(super) fn is_critical_token(token: &str) -> bool {
    let l = token.trim().to_ascii_lowercase();
    [
        "critical",
        "high",
        "error",
        "fail",
        "failed",
        "down",
        "blocked",
        "breach",
        "denied",
        "치명",
        "심각",
        "높음",
        "장애",
        "실패",
        "차단",
        "위험",
    ]
    .iter()
    .any(|kw| l.contains(kw))
}

pub(super) fn is_warning_token(token: &str) -> bool {
    let l = token.trim().to_ascii_lowercase();
    [
        "warn",
        "warning",
        "medium",
        "degraded",
        "pending",
        "review",
        "partial",
        "주의",
        "경고",
        "보통",
        "대기",
        "지연",
    ]
    .iter()
    .any(|kw| l.contains(kw))
}

pub(super) fn is_positive_token(token: &str) -> bool {
    let l = token.trim().to_ascii_lowercase();
    [
        "ok",
        "pass",
        "passed",
        "healthy",
        "normal",
        "compliant",
        "verified",
        "succeeded",
        "active",
        "정상",
        "준수",
        "통과",
        "완료",
        "양호",
    ]
    .iter()
    .any(|kw| l.contains(kw))
}

pub(super) fn find_highest_risk_token(counts: &BTreeMap<String, usize>) -> Option<(String, usize)> {
    counts
        .iter()
        .filter(|(k, _)| is_critical_token(k))
        .max_by_key(|(_, &c)| c)
        .or_else(|| {
            counts
                .iter()
                .filter(|(k, _)| is_warning_token(k))
                .max_by_key(|(_, &c)| c)
        })
        .or_else(|| counts.iter().max_by_key(|(_, &c)| c))
        .map(|(k, &c)| (k.clone(), c))
}

pub(super) fn column_kind_label(kind: ColumnKind, locale: WorkbookLocale) -> &'static str {
    match kind {
        ColumnKind::Text => locale.pick("Text", "텍스트"),
        ColumnKind::Integer => locale.pick("Integer", "정수"),
        ColumnKind::Decimal => locale.pick("Decimal", "실수"),
        ColumnKind::CurrencyUsd => locale.pick("Currency (USD)", "금액 (USD)"),
        ColumnKind::Percent => locale.pick("Percent", "백분율"),
        ColumnKind::DateTime => locale.pick("DateTime", "일시"),
        ColumnKind::StatusBadge => locale.pick("Status", "상태"),
        ColumnKind::DataBar => locale.pick("Ratio (Bar)", "비율 (바)"),
    }
}

pub(super) fn infer_sheet_category(name: &str, profiles: &[ColumnProfile]) -> SheetCategory {
    let l = name.to_ascii_lowercase();
    if l.contains("cost") || l.contains("finops") || l.contains("billing") || l.contains("비용") {
        return SheetCategory::Cost;
    }
    if l.contains("sec") || l.contains("vuln") || l.contains("cve") || l.contains("보안") {
        return SheetCategory::Security;
    }
    if l.contains("gov") || l.contains("rule") || l.contains("policy") || l.contains("거버넌스")
    {
        return SheetCategory::Governance;
    }
    if l.contains("asset") || l.contains("inventory") || l.contains("resource") || l.contains("자산")
    {
        return SheetCategory::Inventory;
    }
    if profiles.iter().any(|p| p.kind == ColumnKind::CurrencyUsd) {
        SheetCategory::Cost
    } else {
        SheetCategory::Operations
    }
}

pub(super) fn clean_stem(path_like: &str) -> String {
    let file_part = path_like.rsplit(['/', '\\']).next().unwrap_or(path_like);
    match file_part.rfind('.') {
        Some(idx) if idx > 0 => file_part[..idx].to_string(),
        _ => file_part.to_string(),
    }
}

pub(super) fn humanize_key(raw: &str) -> String {
    let spaced = raw.replace(['_', '-'], " ");
    let mut out = String::new();
    for (idx, word) in spaced.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        String::from("Data")
    } else {
        out
    }
}

pub(super) fn sanitize_sheet_id(raw: &str, idx: usize) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        format!("sheet_{}", idx + 1)
    } else {
        trimmed
    }
}
