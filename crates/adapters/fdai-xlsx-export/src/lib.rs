// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Pure-Rust executive Excel (`.xlsx`) exporter shared by FDAI Console (`console_rs`) and
//! `fdaictl` (`fdai-deployment-cli`).

pub mod analyze;
pub mod detail_sheet;
pub mod easm_report;
pub mod log_forensics;
pub mod sample;
pub mod sanitize;
pub mod summary_sheet;
pub mod theme;

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use fdai_contracts::digest::sha256_hex_raw;
use fdai_contracts::xlsx_workbook::WorkbookSpec;
use rust_xlsxwriter::{DocProperties, Workbook, XlsxError};
use serde::Serialize;

use crate::detail_sheet::{render_detail_sheet, RenderedDetailMeta};
use crate::sanitize::allocate_unique_sheet_name;
use crate::summary_sheet::populate_summary_sheet;
use crate::theme::Theme;

/// Canonical MIME content type for `.xlsx` downloads.
pub const XLSX_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[derive(Debug)]
pub enum XlsxExportError {
    Validation(String),
    Render(String),
    Io(String),
    AlreadyExists(PathBuf),
}

impl fmt::Display for XlsxExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(msg) => write!(f, "invalid workbook specification: {msg}"),
            Self::Render(msg) => write!(f, "xlsx rendering failed: {msg}"),
            Self::Io(msg) => write!(f, "xlsx file I/O failed: {msg}"),
            Self::AlreadyExists(path) => write!(
                f,
                "output path '{}' already exists (pass --force to overwrite)",
                path.display()
            ),
        }
    }
}

impl std::error::Error for XlsxExportError {}

impl From<XlsxError> for XlsxExportError {
    fn from(value: XlsxError) -> Self {
        Self::Render(value.to_string())
    }
}

/// In-memory rendered workbook payload (zero disk persistence for HTTP streaming).
#[derive(Clone, Debug)]
pub struct RenderedWorkbook {
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub sheet_names: Vec<String>,
    pub total_detail_rows: usize,
    pub chart_count: usize,
}

/// Machine-readable receipt emitted by `fdaictl` after writing an `.xlsx` file atomically.
#[derive(Clone, Debug, Serialize)]
pub struct WrittenWorkbookReceipt {
    pub schema_version: String,
    pub path: String,
    pub bytes_written: usize,
    pub sha256: String,
    pub locale: String,
    pub measurement_state: String,
    pub sheet_names: Vec<String>,
    pub total_detail_rows: usize,
    pub chart_count: usize,
}

/// Renders a validated [`WorkbookSpec`] entirely in memory into `.xlsx` bytes.
pub fn render_xlsx_bytes(spec: &WorkbookSpec) -> Result<RenderedWorkbook, XlsxExportError> {
    spec.validate().map_err(XlsxExportError::Validation)?;

    let content_sha256 = match spec.meta.source_digest.as_deref() {
        Some(existing) if !existing.trim().is_empty() => existing.trim().to_string(),
        _ => {
            let serialized = serde_json::to_vec(spec)
                .map_err(|err| XlsxExportError::Render(format!("spec serialization failed: {err}")))?;
            sha256_hex_raw(&serialized)
        }
    };

    let theme = Theme::for_locale(spec.meta.locale);
    let mut workbook = Workbook::new();
    let props = DocProperties::new()
        .set_title(&spec.meta.title)
        .set_subject(&spec.meta.subtitle)
        .set_author(&spec.meta.organization)
        .set_company(&spec.meta.organization);
    workbook.set_properties(&props);

    let mut used_sheet_names: BTreeSet<String> = BTreeSet::new();
    let raw_summary_name = spec
        .summary
        .sheet_name
        .as_deref()
        .unwrap_or("Summary");
    let summary_excel_name =
        allocate_unique_sheet_name(raw_summary_name, &mut used_sheet_names, "Summary");

    // Reserve Sheet 0 as Summary so it is always the first visible tab upon opening Excel.
    {
        let summary_ws = workbook.add_worksheet();
        summary_ws.set_name(&summary_excel_name)?;
    }

    let mut detail_metas: Vec<RenderedDetailMeta> = Vec::with_capacity(spec.sheets.len());
    let mut sheet_names: Vec<String> = vec![summary_excel_name.clone()];
    let mut total_detail_rows: usize = 0;

    for (idx, detail) in spec.sheets.iter().enumerate() {
        let fallback = format!("Sheet_{:02}", idx + 1);
        let excel_name = allocate_unique_sheet_name(&detail.name, &mut used_sheet_names, &fallback);
        let meta = render_detail_sheet(
            &mut workbook,
            detail,
            &excel_name,
            &summary_excel_name,
            theme,
        )?;
        total_detail_rows += meta.row_count;
        sheet_names.push(excel_name);
        detail_metas.push(meta);
    }

    populate_summary_sheet(
        &mut workbook,
        &summary_excel_name,
        spec,
        &detail_metas,
        &content_sha256,
        theme,
    )?;

    let bytes = workbook.save_to_buffer()?;
    let file_sha256 = sha256_hex_raw(&bytes);

    Ok(RenderedWorkbook {
        bytes,
        sha256: file_sha256,
        sheet_names,
        total_detail_rows,
        chart_count: spec.summary.charts.len(),
    })
}

/// Renders a [`WorkbookSpec`] and writes it atomically to `out_path` (temp file in target
/// directory followed by atomic rename). Fails closed if `out_path` exists and `overwrite == false`.
pub fn write_xlsx_atomic(
    spec: &WorkbookSpec,
    out_path: &Path,
    overwrite: bool,
) -> Result<WrittenWorkbookReceipt, XlsxExportError> {
    if out_path.exists() && !overwrite {
        return Err(XlsxExportError::AlreadyExists(out_path.to_path_buf()));
    }

    let rendered = render_xlsx_bytes(spec)?;

    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|err| {
        XlsxExportError::Io(format!(
            "failed to create output directory '{}': {err}",
            parent.display()
        ))
    })?;

    let file_name = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workbook.xlsx");
    let pid = std::process::id();
    let short_hash: String = rendered.sha256.chars().take(8).collect();
    let tmp_path = parent.join(format!(".{file_name}.{pid}.{short_hash}.tmp"));

    if let Err(err) = fs::write(&tmp_path, &rendered.bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(XlsxExportError::Io(format!(
            "failed to write temporary workbook '{}': {err}",
            tmp_path.display()
        )));
    }

    if let Err(err) = fs::rename(&tmp_path, out_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(XlsxExportError::Io(format!(
            "failed to finalize workbook '{}': {err}",
            out_path.display()
        )));
    }

    let locale_code = match spec.meta.locale {
        fdai_contracts::xlsx_workbook::WorkbookLocale::En => "en",
        fdai_contracts::xlsx_workbook::WorkbookLocale::Ko => "ko",
    };

    Ok(WrittenWorkbookReceipt {
        schema_version: String::from("fdai.xlsx-export-receipt.v1"),
        path: out_path.display().to_string(),
        bytes_written: rendered.bytes.len(),
        sha256: rendered.sha256,
        locale: String::from(locale_code),
        measurement_state: String::from(spec.meta.measurement_state.canonical_token()),
        sheet_names: rendered.sheet_names,
        total_detail_rows: rendered.total_detail_rows,
        chart_count: rendered.chart_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::xlsx_workbook::WorkbookLocale;
    use flate2::read::DeflateDecoder;
    use std::collections::BTreeMap;
    use std::io::Read;

    /// Minimal ZIP entry reader to inspect actual generated OOXML XML parts in unit tests.
    fn extract_zip_entries(bytes: &[u8]) -> BTreeMap<String, String> {
        let mut entries = BTreeMap::new();
        let mut pos = 0_usize;
        while pos + 30 <= bytes.len() {
            if &bytes[pos..pos + 4] != b"PK\x03\x04" {
                break;
            }
            let flags = u16::from_le_bytes([bytes[pos + 6], bytes[pos + 7]]);
            let method = u16::from_le_bytes([bytes[pos + 8], bytes[pos + 9]]);
            let comp_size = u32::from_le_bytes([
                bytes[pos + 18],
                bytes[pos + 19],
                bytes[pos + 20],
                bytes[pos + 21],
            ]) as usize;
            let name_len = u16::from_le_bytes([bytes[pos + 26], bytes[pos + 27]]) as usize;
            let extra_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
            let name_start = pos + 30;
            let data_start = name_start + name_len + extra_len;
            if data_start > bytes.len() {
                break;
            }
            let name = String::from_utf8_lossy(&bytes[name_start..name_start + name_len]).to_string();

            // When bit 3 (data descriptor) is set, locate next PK header cleanly.
            let data_end = if (flags & 0x0008) != 0 && comp_size == 0 {
                let mut scan = data_start;
                while scan + 4 <= bytes.len() {
                    if &bytes[scan..scan + 4] == b"PK\x07\x08" {
                        break;
                    }
                    scan += 1;
                }
                scan
            } else {
                (data_start + comp_size).min(bytes.len())
            };

            let slice = &bytes[data_start..data_end];
            let decoded = match method {
                0 => String::from_utf8_lossy(slice).to_string(),
                8 => {
                    let mut dec = DeflateDecoder::new(slice);
                    let mut buf = Vec::new();
                    let _ = dec.read_to_end(&mut buf);
                    String::from_utf8_lossy(&buf).to_string()
                }
                _ => String::new(),
            };
            entries.insert(name, decoded);

            pos = if (flags & 0x0008) != 0 && comp_size == 0 {
                (data_end + 16).min(bytes.len())
            } else {
                data_end
            };
        }
        entries
    }

    #[test]
    fn sample_korean_and_english_workbooks_render_charts_formulas_tables_and_links() {
        for locale in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let spec = sample::build_executive_sample_spec(locale);
            let rendered = match render_xlsx_bytes(&spec) {
                Ok(r) => r,
                Err(err) => {
                    assert!(err.to_string().is_empty(), "unexpected render error: {err}");
                    return;
                }
            };

            assert!(rendered.bytes.starts_with(b"PK\x03\x04"));
            assert_eq!(rendered.sheet_names.len(), 5);
            assert_eq!(rendered.sheet_names[0], "Summary");
            assert_eq!(rendered.chart_count, 3);
            assert!(rendered.total_detail_rows >= 30);

            let entries = extract_zip_entries(&rendered.bytes);
            assert!(entries.contains_key("xl/workbook.xml"));
            assert!(entries.contains_key("xl/charts/chart1.xml"));
            assert!(entries.contains_key("xl/charts/chart2.xml"));
            assert!(entries.contains_key("xl/charts/chart3.xml"));
            assert!(entries.contains_key("xl/tables/table1.xml"));

            let wb_xml = entries.get("xl/workbook.xml").cloned().unwrap_or_default();
            assert!(wb_xml.contains("Summary"));
            assert!(wb_xml.contains("01_Incidents_Risks"));
            assert!(wb_xml.contains("_ChartData"));

            let summary_xml = entries
                .get("xl/worksheets/sheet1.xml")
                .cloned()
                .unwrap_or_default();
            assert!(summary_xml.contains("showGridLines=\"0\""));
            assert!(summary_xml.contains("COUNTA('01_Incidents_Risks'!A6:A17)"));
            assert!(summary_xml.contains("SUM('02_FinOps_Savings'!F6:F11)"));
            assert!(summary_xml.contains("HYPERLINK("));
        }
    }

    #[test]
    fn formula_injection_in_detail_cell_is_neutralized_in_output() {
        let mut spec = sample::build_executive_sample_spec(WorkbookLocale::En);
        spec.sheets[0].rows[0][4] =
            fdai_contracts::xlsx_workbook::CellValue::text("=HYPERLINK(\"http://evil\",\"click\")");
        let rendered = render_xlsx_bytes(&spec);
        assert!(rendered.is_ok());
        if let Ok(r) = rendered {
            let entries = extract_zip_entries(&r.bytes);
            let sst = entries
                .get("xl/sharedStrings.xml")
                .cloned()
                .unwrap_or_default();
            assert!(sst.contains("'=HYPERLINK("));
        }
    }
}
