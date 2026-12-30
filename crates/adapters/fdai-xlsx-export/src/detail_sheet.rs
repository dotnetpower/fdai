// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnSpec, ColumnTotal, DetailSheetSpec, WorkbookLocale,
};
use rust_xlsxwriter::{
    Color, ConditionalFormatDataBar, ConditionalFormatType, FormatAlign, Formula, Table,
    TableColumn, TableFunction, TableStyle, Workbook, Worksheet, XlsxError,
};

use crate::sanitize::{
    col_index_to_excel_letters, estimate_excel_display_width, estimate_wrapped_line_count,
    quote_excel_sheet_name, sanitize_untrusted_text,
};
use crate::theme::{Palette, Theme};

/// Detail sheets at or above this row count automatically switch to constant-memory streaming mode.
pub const CONSTANT_MEMORY_ROW_THRESHOLD: usize = 10_000;

/// Metadata emitted after rendering a detail sheet so Summary formulas and TOC links bind
/// deterministically to exact coordinates.
#[derive(Clone, Debug)]
pub struct RenderedDetailMeta {
    pub id: String,
    pub excel_name: String,
    pub title: String,
    pub description: String,
    pub category: fdai_contracts::xlsx_workbook::SheetCategory,
    pub header_row: u32,
    pub first_data_row: u32,
    pub last_data_row: u32,
    pub row_count: usize,
    pub col_count: usize,
}

/// Renders one detail worksheet with executive header banner, return-to-Summary hyperlink,
/// frozen table header, typed cells, pastel status badges, conditional data bars, CJK-aware
/// column widths, and Excel Table AutoFilter / Totals.
pub fn render_detail_sheet(
    workbook: &mut Workbook,
    sheet: &DetailSheetSpec,
    excel_name: &str,
    summary_excel_name: &str,
    theme: Theme,
) -> Result<RenderedDetailMeta, XlsxError> {
    let use_constant_memory = sheet.rows.len() >= CONSTANT_MEMORY_ROW_THRESHOLD;
    let worksheet = if use_constant_memory {
        workbook.add_worksheet_with_constant_memory()?
    } else {
        workbook.add_worksheet()
    };

    worksheet.set_name(excel_name)?;
    worksheet.set_tab_color(Theme::tab_color(sheet.category));
    worksheet.set_screen_gridlines(false);

    let col_count = sheet.columns.len();
    let last_col = (col_count.saturating_sub(1)) as u16;
    let col_widths = compute_column_widths(&sheet.columns, &sheet.rows, theme.locale);

    for (idx, width) in col_widths.iter().enumerate() {
        worksheet.set_column_width(idx as u16, *width)?;
    }

    // Row 0: Navigation return bar to Summary
    worksheet.set_row_height(0, 24.0)?;
    let back_label = theme
        .locale
        .pick("<- Back to Summary", "← 요약(Summary)으로 돌아가기");
    let back_formula = format!(
        "HYPERLINK(\"#{}!A1\",\"{}\")",
        quote_excel_sheet_name(summary_excel_name),
        back_label
    );
    let nav_fmt = theme.nav_back_link();
    if !use_constant_memory && last_col > 0 {
        worksheet.merge_range(0, 0, 0, last_col, "", &nav_fmt)?;
    }
    worksheet.write_formula_with_format(
        0,
        0,
        Formula::new(back_formula).set_result(back_label),
        &nav_fmt,
    )?;

    // Row 1: Sheet Banner Title
    worksheet.set_row_height(1, 34.0)?;
    let banner_fmt = theme.detail_banner_title();
    let safe_title = sanitize_untrusted_text(&sheet.title);
    if !use_constant_memory && last_col > 0 {
        worksheet.merge_range(1, 0, 1, last_col, &safe_title, &banner_fmt)?;
    } else {
        worksheet.write_string_with_format(1, 0, &safe_title, &banner_fmt)?;
    }

    // Row 2: Sheet Description Subtitle (dynamically sized so multi-line Korean descriptions never clip)
    let desc_fmt = theme.detail_banner_desc();
    let desc_text = if sheet.description.trim().is_empty() {
        format!(
            "{}: {}",
            theme.locale.pick("Detail records", "상세 데이터"),
            sheet.rows.len()
        )
    } else {
        sanitize_untrusted_text(&sheet.description)
    };
    let total_table_w: f64 = col_widths.iter().sum::<f64>().max(60.0);
    let desc_lines = estimate_wrapped_line_count(&desc_text, total_table_w);
    let desc_height = ((desc_lines as f64) * 16.5 + 14.0).clamp(28.0, 62.0);
    worksheet.set_row_height(2, desc_height)?;
    if !use_constant_memory && last_col > 0 {
        worksheet.merge_range(2, 0, 2, last_col, &desc_text, &desc_fmt)?;
    } else {
        worksheet.write_string_with_format(2, 0, &desc_text, &desc_fmt)?;
    }

    // Row 3: Breathing spacer
    worksheet.set_row_height(3, 10.0)?;

    // Row 4: Table Headers (left-aligned with generous height so Excel AutoFilter dropdown buttons
    // in the right corner never obscure header text).
    let header_row: u32 = 4;
    worksheet.set_row_height(header_row, 32.0)?;
    for (col_idx, col) in sheet.columns.iter().enumerate() {
        let hdr_fmt = theme.table_header(table_header_alignment(col.kind));
        let safe_hdr = sanitize_untrusted_text(&col.header);
        worksheet.write_string_with_format(header_row, col_idx as u16, &safe_hdr, &hdr_fmt)?;
    }

    let first_data_row: u32 = header_row + 1;
    let not_measured_label = theme.locale.pick("Not measured", "미측정");

    // Prebuild common per-column formats to avoid redundant allocations in large loops.
    let even_formats: Vec<_> = sheet
        .columns
        .iter()
        .map(|c| {
            if c.kind == ColumnKind::DataBar {
                theme.data_bar_cell(false, column_number_format(c.kind))
            } else {
                theme.data_cell(
                    false,
                    column_alignment(c.kind),
                    column_number_format(c.kind),
                    c.wrap_text,
                )
            }
        })
        .collect();
    let odd_formats: Vec<_> = sheet
        .columns
        .iter()
        .map(|c| {
            if c.kind == ColumnKind::DataBar {
                theme.data_bar_cell(true, column_number_format(c.kind))
            } else {
                theme.data_cell(
                    true,
                    column_alignment(c.kind),
                    column_number_format(c.kind),
                    c.wrap_text,
                )
            }
        })
        .collect();
    let nm_even = theme.not_measured_cell(false);
    let nm_odd = theme.not_measured_cell(true);

    for (row_offset, row) in sheet.rows.iter().enumerate() {
        let excel_row = first_data_row + (row_offset as u32);
        let zebra = row_offset % 2 == 1;
        let mut max_lines = 1_usize;

        for (col_idx, cell) in row.iter().enumerate() {
            let col_spec = &sheet.columns[col_idx];
            let col_u16 = col_idx as u16;
            let cell_fmt = if zebra {
                &odd_formats[col_idx]
            } else {
                &even_formats[col_idx]
            };

            match cell {
                CellValue::Text(raw) => {
                    let safe = sanitize_untrusted_text(raw);
                    if col_spec.wrap_text {
                        let lines = estimate_wrapped_line_count(&safe, col_widths[col_idx]);
                        max_lines = max_lines.max(lines);
                    }
                    if col_spec.kind == ColumnKind::StatusBadge {
                        let badge_fmt = theme.tone_badge(Theme::infer_status_tone(&safe));
                        worksheet.write_string_with_format(excel_row, col_u16, &safe, &badge_fmt)?;
                    } else {
                        worksheet.write_string_with_format(excel_row, col_u16, &safe, cell_fmt)?;
                    }
                }
                CellValue::Integer(val) => {
                    worksheet.write_number_with_format(excel_row, col_u16, *val as f64, cell_fmt)?;
                }
                CellValue::Float(val) => {
                    if val.is_finite() {
                        worksheet.write_number_with_format(excel_row, col_u16, *val, cell_fmt)?;
                    } else {
                        let nm_fmt = if zebra { &nm_odd } else { &nm_even };
                        worksheet.write_string_with_format(
                            excel_row,
                            col_u16,
                            not_measured_label,
                            nm_fmt,
                        )?;
                    }
                }
                CellValue::Bool(val) => {
                    worksheet.write_boolean_with_format(excel_row, col_u16, *val, cell_fmt)?;
                }
                CellValue::NotMeasured => {
                    let nm_fmt = if zebra { &nm_odd } else { &nm_even };
                    worksheet.write_string_with_format(
                        excel_row,
                        col_u16,
                        not_measured_label,
                        nm_fmt,
                    )?;
                }
                CellValue::Empty => {
                    worksheet.write_blank(excel_row, col_u16, cell_fmt)?;
                }
            }
        }

        let row_height = if max_lines <= 1 {
            26.0
        } else {
            ((max_lines as f64) * 17.5 + 12.0).min(210.0)
        };
        worksheet.set_row_height(excel_row, row_height)?;
    }

    let last_data_row = if sheet.rows.is_empty() {
        first_data_row
    } else {
        first_data_row + (sheet.rows.len() as u32) - 1
    };

    let has_totals = sheet.show_totals_row
        && !sheet.rows.is_empty()
        && sheet.columns.iter().any(|c| c.total != ColumnTotal::None);

    if !use_constant_memory && !sheet.rows.is_empty() {
        // Attach a native Excel Table with TableStyle::None and explicit header formats so users
        // get Excel AutoFilter, sorting, and structured Totals while keeping our editorial Navy
        // header and WCAG AAA badge palette intact.
        let mut table_cols: Vec<TableColumn> = Vec::with_capacity(col_count);
        for (col_idx, col) in sheet.columns.iter().enumerate() {
            let hdr_fmt = theme.table_header(table_header_alignment(col.kind));
            let mut tc = TableColumn::new()
                .set_header(sanitize_untrusted_text(&col.header))
                .set_header_format(&hdr_fmt);
            if has_totals {
                if col_idx == 0 && col.total == ColumnTotal::None {
                    tc = tc.set_total_label(theme.locale.pick("Total", "합계"));
                } else {
                    match col.total {
                        ColumnTotal::None => {}
                        ColumnTotal::Count => {
                            tc = tc.set_total_function(TableFunction::Count);
                        }
                        ColumnTotal::Sum => {
                            tc = tc.set_total_function(TableFunction::Sum);
                        }
                        ColumnTotal::Average => {
                            tc = tc.set_total_function(TableFunction::Average);
                        }
                    }
                }
            }
            table_cols.push(tc);
        }

        let table_last_row = if has_totals {
            last_data_row + 1
        } else {
            last_data_row
        };
        let table = Table::new()
            .set_style(TableStyle::None)
            .set_columns(&table_cols)
            .set_total_row(has_totals);
        worksheet.add_table(header_row, 0, table_last_row, last_col, &table)?;

        if has_totals {
            write_styled_totals_row(
                worksheet,
                last_data_row + 1,
                first_data_row,
                last_data_row,
                &sheet.columns,
                &sheet.rows,
                theme,
            )?;
        }

        // Apply borderless soft editorial Data Bars (alternating Teal Mist & Indigo Mist for
        // adjacent score/coverage columns) fixed to 0..100% scale so bold tabular numbers stay
        // razor-sharp with zero border collision.
        let mut data_bar_ordinal = 0_usize;
        for (col_idx, col) in sheet.columns.iter().enumerate() {
            if col.kind == ColumnKind::DataBar {
                let fill_rgb = if data_bar_ordinal.is_multiple_of(2) {
                    Palette::DATA_BAR_TEAL
                } else {
                    Palette::DATA_BAR_INDIGO
                };
                data_bar_ordinal += 1;
                let data_bar = ConditionalFormatDataBar::new()
                    .set_fill_color(Color::RGB(fill_rgb))
                    .set_border_off(true)
                    .set_solid_fill(true)
                    .set_minimum(ConditionalFormatType::Number, 0.0)
                    .set_maximum(ConditionalFormatType::Number, 1.0);
                worksheet.add_conditional_format(
                    first_data_row,
                    col_idx as u16,
                    last_data_row,
                    col_idx as u16,
                    &data_bar,
                )?;
            }
        }
    } else if !sheet.rows.is_empty() {
        worksheet.autofilter(header_row, 0, last_data_row, last_col)?;
    }

    if sheet.freeze_header {
        worksheet.set_freeze_panes(first_data_row, 0)?;
    }

    // Executive print setup: landscape, fit all columns on 1 page wide, repeat banner & header.
    worksheet.set_landscape();
    worksheet.set_print_fit_to_pages(1, 0);
    worksheet.set_repeat_rows(0, header_row)?;
    worksheet.set_view_normal();

    Ok(RenderedDetailMeta {
        id: sheet.id.clone(),
        excel_name: excel_name.to_string(),
        title: sheet.title.clone(),
        description: sheet.description.clone(),
        category: sheet.category,
        header_row,
        first_data_row,
        last_data_row,
        row_count: sheet.rows.len(),
        col_count,
    })
}

fn write_styled_totals_row(
    worksheet: &mut Worksheet,
    total_row: u32,
    first_data_row: u32,
    last_data_row: u32,
    columns: &[ColumnSpec],
    rows: &[Vec<CellValue>],
    theme: Theme,
) -> Result<(), XlsxError> {
    worksheet.set_row_height(total_row, 27.0)?;
    let r1 = first_data_row + 1;
    let r2 = last_data_row + 1;

    for (col_idx, col) in columns.iter().enumerate() {
        let col_u16 = col_idx as u16;
        let col_letter = col_index_to_excel_letters(col_idx);
        let align = column_alignment(col.kind);
        let num_fmt = match col.total {
            ColumnTotal::Count => Some("#,##0"),
            _ => column_number_format(col.kind),
        };
        let fmt = theme.total_row_cell(align, num_fmt);

        if col_idx == 0 && col.total == ColumnTotal::None {
            let label = theme.locale.pick("Total / Summary", "합계 / 요약");
            worksheet.write_string_with_format(total_row, col_u16, label, &fmt)?;
            continue;
        }

        match col.total {
            ColumnTotal::None => {
                worksheet.write_blank(total_row, col_u16, &fmt)?;
            }
            ColumnTotal::Count => {
                let cached = count_non_empty(rows, col_idx);
                let expr = format!("SUBTOTAL(103,{col_letter}{r1}:{col_letter}{r2})");
                worksheet.write_formula_with_format(
                    total_row,
                    col_u16,
                    Formula::new(expr).set_result(format!("{cached}")),
                    &fmt,
                )?;
            }
            ColumnTotal::Sum => {
                let cached = sum_numeric(rows, col_idx);
                let expr = format!("SUBTOTAL(109,{col_letter}{r1}:{col_letter}{r2})");
                worksheet.write_formula_with_format(
                    total_row,
                    col_u16,
                    Formula::new(expr).set_result(format!("{cached:.4}")),
                    &fmt,
                )?;
            }
            ColumnTotal::Average => {
                let cached = avg_numeric(rows, col_idx);
                let expr = format!("SUBTOTAL(101,{col_letter}{r1}:{col_letter}{r2})");
                worksheet.write_formula_with_format(
                    total_row,
                    col_u16,
                    Formula::new(expr).set_result(format!("{cached:.4}")),
                    &fmt,
                )?;
            }
        }
    }
    Ok(())
}

fn count_non_empty(rows: &[Vec<CellValue>], col_idx: usize) -> usize {
    rows.iter()
        .filter(|r| !matches!(r.get(col_idx), None | Some(CellValue::Empty)))
        .count()
}

fn sum_numeric(rows: &[Vec<CellValue>], col_idx: usize) -> f64 {
    rows.iter()
        .filter_map(|r| match r.get(col_idx) {
            Some(CellValue::Integer(v)) => Some(*v as f64),
            Some(CellValue::Float(v)) if v.is_finite() => Some(*v),
            _ => None,
        })
        .sum()
}

fn avg_numeric(rows: &[Vec<CellValue>], col_idx: usize) -> f64 {
    let mut sum = 0.0_f64;
    let mut count = 0_usize;
    for r in rows {
        match r.get(col_idx) {
            Some(CellValue::Integer(v)) => {
                sum += *v as f64;
                count += 1;
            }
            Some(CellValue::Float(v)) if v.is_finite() => {
                sum += *v;
                count += 1;
            }
            _ => {}
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / (count as f64)
    }
}

/// Left-align table headers on Excel Tables so the AutoFilter dropdown chevron in the cell's
/// bottom-right corner never overlaps trailing header characters.
fn table_header_alignment(kind: ColumnKind) -> FormatAlign {
    match kind {
        ColumnKind::StatusBadge => FormatAlign::Center,
        _ => FormatAlign::Left,
    }
}

fn column_alignment(kind: ColumnKind) -> FormatAlign {
    match kind {
        ColumnKind::Integer
        | ColumnKind::Decimal
        | ColumnKind::CurrencyUsd
        | ColumnKind::Percent
        | ColumnKind::DataBar => FormatAlign::Right,
        ColumnKind::StatusBadge | ColumnKind::DateTime => FormatAlign::Center,
        ColumnKind::Text => FormatAlign::Left,
    }
}

fn column_number_format(kind: ColumnKind) -> Option<&'static str> {
    match kind {
        ColumnKind::Integer => Some("#,##0 "),
        ColumnKind::Decimal => Some("#,##0.0 "),
        ColumnKind::CurrencyUsd => Some("$#,##0 "),
        ColumnKind::Percent => Some("0.00% "),
        ColumnKind::DataBar => Some("0.0% "),
        ColumnKind::Text | ColumnKind::DateTime | ColumnKind::StatusBadge => None,
    }
}

fn compute_column_widths(
    columns: &[ColumnSpec],
    rows: &[Vec<CellValue>],
    locale: WorkbookLocale,
) -> Vec<f64> {
    let nm_width = estimate_excel_display_width(locale.pick("Not measured", "미측정"));
    columns
        .iter()
        .enumerate()
        .map(|(col_idx, col)| {
            // Reserve generous right padding for Excel's AutoFilter chevron + 10.5pt CJK metrics.
            let mut best = estimate_excel_display_width(&col.header) + 9.0;
            // Sample up to 2,000 rows for fast deterministic column sizing on very large sheets.
            for row in rows.iter().take(2_000) {
                if let Some(cell) = row.get(col_idx) {
                    let w = match cell {
                        CellValue::Text(s) => {
                            let extra = if col.kind == ColumnKind::StatusBadge {
                                7.5
                            } else {
                                4.5
                            };
                            estimate_excel_display_width(s) + extra
                        }
                        CellValue::Integer(n) => (n.to_string().len() as f64) * 1.4 + 5.5,
                        CellValue::Float(v) => format!("{v:.2}").len() as f64 * 1.4 + 7.5,
                        CellValue::Bool(_) => 10.0,
                        CellValue::NotMeasured => nm_width + 5.0,
                        CellValue::Empty => 0.0,
                    };
                    if w > best {
                        best = w;
                    }
                }
            }
            let min_w = col.min_width.unwrap_or(13.0);
            let max_w = col.max_width.unwrap_or(if col.wrap_text { 50.0 } else { 42.0 });
            best.clamp(min_w, max_w)
        })
        .collect()
}
