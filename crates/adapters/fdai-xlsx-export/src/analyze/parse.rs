// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Format detection and tabular parsers (CSV/TSV RFC 4180, JSON array/multi-table object, JSONL).

use std::collections::BTreeSet;

use serde_json::Value;

use super::profile::{clean_stem, humanize_key, sanitize_sheet_id};
use super::{AnalyzeOptions, InputFormat};
use crate::XlsxExportError;
use fdai_contracts::xlsx_workbook::{WorkbookLocale, MAX_WORKBOOK_DETAIL_SHEETS};

#[derive(Clone, Debug)]
pub(super) struct RawTable {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) headers: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
}

pub(super) fn resolve_format(
    requested: InputFormat,
    source_name: &str,
    trimmed: &str,
) -> InputFormat {
    if requested != InputFormat::Auto {
        return requested;
    }
    let lower = source_name.to_ascii_lowercase();
    if lower.ends_with(".jsonl") || lower.ends_with(".ndjson") {
        return InputFormat::Jsonl;
    }
    if lower.ends_with(".json") {
        return InputFormat::Json;
    }
    if lower.ends_with(".tsv") {
        return InputFormat::Tsv;
    }
    if lower.ends_with(".csv") {
        return InputFormat::Csv;
    }

    if trimmed.starts_with('[') {
        return InputFormat::Json;
    }
    if trimmed.starts_with('{') {
        let non_empty_lines: Vec<&str> = trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if non_empty_lines.len() >= 2
            && non_empty_lines
                .iter()
                .take(3)
                .all(|l| l.starts_with('{') && l.ends_with('}'))
        {
            return InputFormat::Jsonl;
        }
        return InputFormat::Json;
    }
    let first_line = trimmed.lines().next().unwrap_or("");
    if first_line.matches('\t').count() > first_line.matches(',').count() {
        InputFormat::Tsv
    } else {
        InputFormat::Csv
    }
}

pub(super) fn parse_delimited(
    text: &str,
    delimiter: u8,
    opts: &AnalyzeOptions,
) -> Result<RawTable, XlsxExportError> {
    let records = parse_rfc4180_records(text, delimiter);
    if records.is_empty() {
        return Err(XlsxExportError::Validation(String::from(
            "delimited input contains no header row",
        )));
    }
    let raw_headers = &records[0];
    let col_count = records
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(raw_headers.len());
    if col_count == 0 {
        return Err(XlsxExportError::Validation(String::from(
            "delimited input contains zero columns",
        )));
    }

    let mut headers = Vec::with_capacity(col_count);
    for idx in 0..col_count {
        let h = raw_headers
            .get(idx)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("Column {}", idx + 1));
        headers.push(h);
    }

    let mut rows = Vec::with_capacity(records.len().saturating_sub(1));
    for rec in records.into_iter().skip(1) {
        if rec.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let mut padded = Vec::with_capacity(col_count);
        for idx in 0..col_count {
            padded.push(rec.get(idx).cloned().unwrap_or_default());
        }
        rows.push(padded);
    }

    let base_name = opts
        .sheet_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_primary_sheet_name(&opts.source_name, opts.locale));

    Ok(RawTable {
        id: String::from("records"),
        name: base_name,
        headers,
        rows,
    })
}

pub(super) fn parse_rfc4180_records(text: &str, delimiter: u8) -> Vec<Vec<String>> {
    let bytes = text.as_bytes();
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut field = Vec::new();
    let mut in_quotes = false;
    let mut i = 0_usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    field.push(b'"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
                i += 1;
                continue;
            }
            field.push(b);
            i += 1;
        } else if b == b'"' && field.is_empty() {
            in_quotes = true;
            i += 1;
        } else if b == delimiter {
            current_row.push(String::from_utf8_lossy(&field).into_owned());
            field.clear();
            i += 1;
        } else if b == b'\r' {
            current_row.push(String::from_utf8_lossy(&field).into_owned());
            field.clear();
            records.push(std::mem::take(&mut current_row));
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else if b == b'\n' {
            current_row.push(String::from_utf8_lossy(&field).into_owned());
            field.clear();
            records.push(std::mem::take(&mut current_row));
            i += 1;
        } else {
            field.push(b);
            i += 1;
        }
    }

    if !field.is_empty() || !current_row.is_empty() {
        current_row.push(String::from_utf8_lossy(&field).into_owned());
        records.push(current_row);
    }

    records
}

pub(super) fn parse_json_tables(
    text: &str,
    opts: &AnalyzeOptions,
) -> Result<Vec<RawTable>, XlsxExportError> {
    let val: Value = serde_json::from_str(text)
        .map_err(|err| XlsxExportError::Validation(format!("invalid JSON dataset: {err}")))?;

    match val {
        Value::Array(items) => {
            let name = opts
                .sheet_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| default_primary_sheet_name(&opts.source_name, opts.locale));
            Ok(vec![json_array_to_table("records", &name, &items)?])
        }
        Value::Object(map) => {
            let mut tables = Vec::new();
            let max_input_sheets = MAX_WORKBOOK_DETAIL_SHEETS.saturating_sub(2);
            for (key, value) in &map {
                if tables.len() >= max_input_sheets {
                    break;
                }
                if let Value::Array(items) = value {
                    if !items.is_empty() {
                        let id = sanitize_sheet_id(key, tables.len());
                        let sheet_name = humanize_key(key);
                        tables.push(json_array_to_table(&id, &sheet_name, items)?);
                    }
                }
            }

            if tables.is_empty() {
                let headers = vec![
                    opts.locale.pick("Field", "항목").to_string(),
                    opts.locale.pick("Value", "값").to_string(),
                ];
                let rows = map
                    .iter()
                    .map(|(k, v)| vec![k.clone(), json_scalar_to_string(v)])
                    .collect();
                let name = opts
                    .sheet_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| default_primary_sheet_name(&opts.source_name, opts.locale));
                tables.push(RawTable {
                    id: String::from("records"),
                    name,
                    headers,
                    rows,
                });
            }
            Ok(tables)
        }
        _ => Err(XlsxExportError::Validation(String::from(
            "JSON input must be an array of objects or an object containing tabular arrays",
        ))),
    }
}

pub(super) fn parse_jsonl_table(
    text: &str,
    opts: &AnalyzeOptions,
) -> Result<RawTable, XlsxExportError> {
    let mut items = Vec::new();
    for (line_idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(trimmed).map_err(|err| {
            XlsxExportError::Validation(format!(
                "invalid JSONL object on line {}: {err}",
                line_idx + 1
            ))
        })?;
        items.push(val);
    }
    let name = opts
        .sheet_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_primary_sheet_name(&opts.source_name, opts.locale));
    json_array_to_table("records", &name, &items)
}

fn json_array_to_table(
    id: &str,
    name: &str,
    items: &[Value],
) -> Result<RawTable, XlsxExportError> {
    if items.is_empty() {
        return Err(XlsxExportError::Validation(format!(
            "JSON array for '{name}' is empty"
        )));
    }

    let mut headers: Vec<String> = Vec::new();
    let mut header_seen: BTreeSet<String> = BTreeSet::new();
    let mut has_object = false;

    for item in items {
        if let Value::Object(obj) = item {
            has_object = true;
            for key in obj.keys() {
                if header_seen.insert(key.clone()) {
                    headers.push(key.clone());
                }
            }
        }
    }

    if !has_object {
        headers.push(String::from("value"));
        let rows = items
            .iter()
            .map(|v| vec![json_scalar_to_string(v)])
            .collect();
        return Ok(RawTable {
            id: id.to_string(),
            name: name.to_string(),
            headers,
            rows,
        });
    }

    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let mut row = Vec::with_capacity(headers.len());
        for header in &headers {
            let cell = item
                .as_object()
                .and_then(|obj| obj.get(header))
                .map(json_scalar_to_string)
                .unwrap_or_default();
            row.push(cell);
        }
        rows.push(row);
    }

    Ok(RawTable {
        id: id.to_string(),
        name: name.to_string(),
        headers,
        rows,
    })
}

fn json_scalar_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .map(json_scalar_to_string)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(_) => v.to_string(),
    }
}

fn default_primary_sheet_name(source_name: &str, locale: WorkbookLocale) -> String {
    let stem = clean_stem(source_name);
    if stem.is_empty() || stem.eq_ignore_ascii_case("stdin") {
        locale.pick("Records", "상세 데이터").to_string()
    } else {
        humanize_key(&stem)
    }
}
