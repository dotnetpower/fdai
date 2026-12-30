// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSpec, KpiValueSource, SheetCategory, Tone, ValueFormat,
    WorkbookSpec,
};
use rust_xlsxwriter::{
    Chart, ChartDataLabel, ChartFormat, ChartLayout, ChartLegendPosition, ChartLine, ChartPoint,
    ChartSolidFill, ChartType, Color, FormatAlign, Formula, Workbook, Worksheet, XlsxError,
};

use crate::detail_sheet::RenderedDetailMeta;
use crate::sanitize::{
    col_index_to_excel_letters, escape_excel_formula_string, estimate_wrapped_line_count,
    quote_excel_sheet_name, sanitize_untrusted_text, HIDDEN_CHART_DATA_SHEET,
};
use crate::theme::{Palette, Theme};

/// 14-column dashboard layout across B..O (cols 1..=14) with col A (0) as left canvas margin.
/// Three KPI card slots of 4 columns each with 1-column gutters:
///   Slot 0: B..E (1..=4), Gutter F (5)
///   Slot 1: G..J (6..=9), Gutter K (10)
///   Slot 2: L..O (11..=14)
const DASH_FIRST_COL: u16 = 1;
const DASH_LAST_COL: u16 = 14;
const CANVAS_RIGHT_MARGIN_COL: u16 = 15;

/// Hidden chart data coordinates for one chart.
struct ChartDataRange {
    cat_col: u16,
    first_series_col: u16,
    series_count: usize,
    first_row: u32,
    last_row: u32,
}

/// Renders the flagship executive Summary dashboard on an already-created first worksheet,
/// plus a hidden `_ChartData` sheet backing all native Excel charts.
pub fn populate_summary_sheet(
    workbook: &mut Workbook,
    summary_excel_name: &str,
    spec: &WorkbookSpec,
    detail_metas: &[RenderedDetailMeta],
    content_sha256: &str,
    theme: Theme,
) -> Result<(), XlsxError> {
    let chart_ranges = if !spec.summary.charts.is_empty() {
        write_hidden_chart_data_sheet(workbook, &spec.summary.charts)?
    } else {
        Vec::new()
    };

    let detail_by_id: BTreeMap<&str, &RenderedDetailMeta> =
        detail_metas.iter().map(|m| (m.id.as_str(), m)).collect();

    let worksheet = workbook.worksheet_from_name(summary_excel_name)?;
    worksheet.set_tab_color(Theme::tab_color(SheetCategory::Summary));
    worksheet.set_screen_gridlines(false);
    configure_summary_columns(worksheet)?;
    let canvas_fmt = theme.canvas_fill();

    // Row 0: subtle top breathing margin painted with Cool Mist canvas backdrop
    worksheet.set_row_height(0, 8.0)?;
    paint_canvas_band(worksheet, 0, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;

    // Rows 1-2: Deep Slate Executive Hero Banner
    worksheet.set_row_height(1, 34.0)?;
    worksheet.set_row_height(2, 22.0)?;
    paint_canvas_margins(worksheet, 1, &canvas_fmt)?;
    paint_canvas_margins(worksheet, 2, &canvas_fmt)?;
    let safe_title = sanitize_untrusted_text(&spec.meta.title);
    let safe_subtitle = sanitize_untrusted_text(&spec.meta.subtitle);
    let org_badge = sanitize_untrusted_text(&spec.meta.organization);

    worksheet.merge_range(1, DASH_FIRST_COL, 1, 10, &safe_title, &theme.hero_title())?;
    worksheet.merge_range(1, 11, 1, DASH_LAST_COL, &org_badge, &theme.hero_badge_right())?;
    worksheet.merge_range(
        2,
        DASH_FIRST_COL,
        2,
        DASH_LAST_COL,
        &safe_subtitle,
        &theme.hero_subtitle(),
    )?;

    // Row 3: Provenance & Scope Metadata Strip aligned cleanly to the 3 card bands (zero gutter clip)
    worksheet.set_row_height(3, 27.0)?;
    paint_canvas_margins(worksheet, 3, &canvas_fmt)?;
    let meta_val = theme.meta_value();
    let short_sha: String = content_sha256.chars().take(12).collect();

    let scope_cell = format!(
        "{}: {}   |   {}: {}",
        theme.locale.pick("Scope", "대상 범위"),
        sanitize_untrusted_text(&spec.meta.scope),
        theme.locale.pick("Window", "기간"),
        sanitize_untrusted_text(&spec.meta.window),
    );
    let status_cell = format!(
        "{}: {}",
        theme.locale.pick("Status", "측정 상태"),
        spec.meta.measurement_state.label(theme.locale),
    );
    let prov_cell = format!(
        "{}: {}   |   SHA-256: {}",
        theme.locale.pick("Generated", "생성 시각"),
        sanitize_untrusted_text(&spec.meta.generated_at),
        short_sha,
    );

    worksheet.merge_range(3, 1, 3, 4, &scope_cell, &meta_val)?;
    worksheet.write_blank(3, 5, &meta_val)?;
    worksheet.merge_range(3, 6, 3, 9, &status_cell, &meta_val)?;
    worksheet.write_blank(3, 10, &meta_val)?;
    worksheet.merge_range(3, 11, 3, 14, &prov_cell, &meta_val)?;

    let mut cursor_row: u32 = 4;

    // Executive Narrative Callout (elevated white card over Cool Mist canvas)
    if !spec.summary.executive_narrative.trim().is_empty() {
        worksheet.set_row_height(cursor_row, 10.0)?;
        paint_canvas_band(worksheet, cursor_row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;
        cursor_row += 1;

        let narrative = sanitize_untrusted_text(&spec.summary.executive_narrative);
        let lines = estimate_wrapped_line_count(&narrative, 124.0);
        let height = ((lines as f64) * 18.0 + 22.0).clamp(52.0, 188.0);
        worksheet.set_row_height(cursor_row, height)?;
        paint_canvas_margins(worksheet, cursor_row, &canvas_fmt)?;
        worksheet.merge_range(
            cursor_row,
            DASH_FIRST_COL,
            cursor_row,
            DASH_LAST_COL,
            &narrative,
            &theme.narrative_box(),
        )?;
        cursor_row += 1;
    }

    // Section 1: KPI Cards (3 elevated white cards per row with Cool Mist gutters)
    if !spec.summary.kpi_cards.is_empty() {
        cursor_row = write_section_header(
            worksheet,
            cursor_row,
            theme.locale.pick("KEY PERFORMANCE INDICATORS", "핵심 요약 지표 (KPI)"),
            theme
                .locale
                .pick("Formula-linked to detail sheets", "상세 시트 수식 자동 연동"),
            theme,
        )?;

        let card_slots: [(u16, u16); 3] = [(1, 4), (6, 9), (11, 14)];
        for chunk in spec.summary.kpi_cards.chunks(3) {
            let label_row = cursor_row;
            let value_row = cursor_row + 1;
            let delta_row = cursor_row + 2;
            worksheet.set_row_height(label_row, 22.0)?;
            worksheet.set_row_height(value_row, 34.0)?;
            worksheet.set_row_height(delta_row, 22.0)?;

            for r in [label_row, value_row, delta_row] {
                paint_canvas_margins(worksheet, r, &canvas_fmt)?;
                worksheet.write_blank(r, 5, &canvas_fmt)?;
                worksheet.write_blank(r, 10, &canvas_fmt)?;
            }

            for (slot_idx, (c1, c2)) in card_slots.iter().enumerate() {
                if let Some(card) = chunk.get(slot_idx) {
                    write_kpi_card(
                        worksheet,
                        CardBounds {
                            label_row,
                            value_row,
                            delta_row,
                            c1: *c1,
                            c2: *c2,
                        },
                        card,
                        &detail_by_id,
                        theme,
                    )?;
                } else {
                    for r in [label_row, value_row, delta_row] {
                        paint_canvas_band(worksheet, r, *c1, *c2, &canvas_fmt)?;
                    }
                }
            }

            cursor_row += 3;
            worksheet.set_row_height(cursor_row, 8.0)?;
            paint_canvas_band(worksheet, cursor_row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;
            cursor_row += 1;
        }
    }

    // Section 2: Native Excel Charts (2 side-by-side per band, full width if odd final chart)
    let mut page_breaks: Vec<u32> = Vec::new();
    if !spec.summary.charts.is_empty() {
        cursor_row = write_section_header(
            worksheet,
            cursor_row,
            theme.locale.pick("VISUAL ANALYTICS", "시각화 분석 차트"),
            theme
                .locale
                .pick("Interactive native Excel charts", "네이티브 Excel 차트 (편집·필터 연동)"),
            theme,
        )?;

        let total_charts = spec.summary.charts.len();
        let mut idx = 0_usize;
        let mut band_index = 0_usize;
        while idx < total_charts {
            if band_index == 1 {
                // Start Page 2 cleanly right before the second chart band.
                page_breaks.push(cursor_row);
            }
            let band_rows: u32 = 13;
            for offset in 0..band_rows {
                worksheet.set_row_height(cursor_row + offset, 16.5)?;
                paint_canvas_band(
                    worksheet,
                    cursor_row + offset,
                    0,
                    CANVAS_RIGHT_MARGIN_COL,
                    &canvas_fmt,
                )?;
            }
            let remaining = total_charts - idx;
            if remaining >= 2 {
                let left_chart = build_native_chart(
                    &spec.summary.charts[idx],
                    &chart_ranges[idx],
                    515,
                    224,
                    theme,
                )?;
                worksheet.insert_chart_with_offset(cursor_row, 1, &left_chart, 2, 2)?;

                let right_chart = build_native_chart(
                    &spec.summary.charts[idx + 1],
                    &chart_ranges[idx + 1],
                    515,
                    224,
                    theme,
                )?;
                worksheet.insert_chart_with_offset(cursor_row, 8, &right_chart, 4, 2)?;
                idx += 2;
            } else {
                let wide_chart = build_native_chart(
                    &spec.summary.charts[idx],
                    &chart_ranges[idx],
                    1045,
                    228,
                    theme,
                )?;
                worksheet.insert_chart_with_offset(cursor_row, 1, &wide_chart, 2, 2)?;
                idx += 1;
            }
            cursor_row += band_rows;
            worksheet.set_row_height(cursor_row, 6.0)?;
            paint_canvas_band(worksheet, cursor_row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;
            cursor_row += 1;
            band_index += 1;
        }
    }

    // Section 3: Executive Findings & Recommended Actions
    if !spec.summary.highlights.is_empty() {
        cursor_row = write_section_header(
            worksheet,
            cursor_row,
            theme
                .locale
                .pick("EXECUTIVE FINDINGS & RECOMMENDED ACTIONS", "핵심 분석 인사이트 및 권장 조치"),
            theme
                .locale
                .pick("Prioritized from detail evidence", "상세 증적 기반 우선순위 요약"),
            theme,
        )?;

        worksheet.set_row_height(cursor_row, 30.0)?;
        paint_canvas_margins(worksheet, cursor_row, &canvas_fmt)?;
        let hdr_c = theme.table_header(FormatAlign::Center);
        let hdr_l = theme.table_header(FormatAlign::Left);
        worksheet.write_string_with_format(
            cursor_row,
            1,
            theme.locale.pick("Severity", "중요도"),
            &hdr_c,
        )?;
        worksheet.merge_range(
            cursor_row,
            2,
            cursor_row,
            3,
            theme.locale.pick("Domain", "영역"),
            &hdr_l,
        )?;
        worksheet.merge_range(
            cursor_row,
            4,
            cursor_row,
            7,
            theme.locale.pick("Key Finding", "핵심 발견 사항"),
            &hdr_l,
        )?;
        worksheet.merge_range(
            cursor_row,
            8,
            cursor_row,
            10,
            theme.locale.pick("Evidence Detail", "근거 요약"),
            &hdr_l,
        )?;
        worksheet.merge_range(
            cursor_row,
            11,
            cursor_row,
            13,
            theme.locale.pick("Recommended Action", "권장 조치"),
            &hdr_l,
        )?;
        worksheet.write_string_with_format(
            cursor_row,
            14,
            theme.locale.pick("Sheet", "상세 시트"),
            &hdr_c,
        )?;
        cursor_row += 1;

        for (h_idx, item) in spec.summary.highlights.iter().enumerate() {
            let zebra = h_idx % 2 == 1;
            let headline = sanitize_untrusted_text(&item.headline);
            let detail = sanitize_untrusted_text(&item.detail);
            let action = sanitize_untrusted_text(&item.recommended_action);
            let max_lines = estimate_wrapped_line_count(&headline, 36.0)
                .max(estimate_wrapped_line_count(&detail, 27.0))
                .max(estimate_wrapped_line_count(&action, 27.0));
            let row_h = ((max_lines as f64) * 17.5 + 16.0).clamp(36.0, 160.0);
            worksheet.set_row_height(cursor_row, row_h)?;
            paint_canvas_margins(worksheet, cursor_row, &canvas_fmt)?;

            let sev_label = tone_label(item.severity, theme.locale);
            worksheet.write_string_with_format(
                cursor_row,
                1,
                sev_label,
                &theme.tone_badge(item.severity),
            )?;
            let cell_l = theme.data_cell(zebra, FormatAlign::Left, None, true);
            worksheet.merge_range(
                cursor_row,
                2,
                cursor_row,
                3,
                &sanitize_untrusted_text(&item.category),
                &cell_l,
            )?;
            worksheet.merge_range(cursor_row, 4, cursor_row, 7, &headline, &cell_l)?;
            worksheet.merge_range(cursor_row, 8, cursor_row, 10, &detail, &cell_l)?;
            worksheet.merge_range(cursor_row, 11, cursor_row, 13, &action, &cell_l)?;

            if let Some(target_id) = item.target_sheet_id.as_deref() {
                if let Some(meta) = detail_by_id.get(target_id) {
                    let link_text = theme.locale.pick("Open ->", "열기 ->");
                    let link_expr = format!(
                        "HYPERLINK(\"#{}!A1\",\"{}\")",
                        quote_excel_sheet_name(&meta.excel_name),
                        link_text
                    );
                    worksheet.write_formula_with_format(
                        cursor_row,
                        14,
                        Formula::new(link_expr).set_result(link_text),
                        &theme.hyperlink_cell(zebra, FormatAlign::Center),
                    )?;
                } else {
                    worksheet.write_string_with_format(cursor_row, 14, "-", &cell_l)?;
                }
            } else {
                worksheet.write_string_with_format(cursor_row, 14, "-", &cell_l)?;
            }
            cursor_row += 1;
        }
    }

    // Section 4: Interactive Sheet Directory (TOC)
    if spec.summary.include_toc && !detail_metas.is_empty() {
        // Keep the TOC heading paired with its table on a clean page boundary.
        page_breaks.push(cursor_row);
        cursor_row = write_section_header(
            worksheet,
            cursor_row,
            theme.locale.pick("DETAIL WORKSHEET DIRECTORY", "상세 시트 목차 (바로가기)"),
            theme
                .locale
                .pick("Click any sheet link to inspect full records", "시트 링크 클릭 시 상세 데이터로 이동"),
            theme,
        )?;

        worksheet.set_row_height(cursor_row, 30.0)?;
        paint_canvas_margins(worksheet, cursor_row, &canvas_fmt)?;
        let hdr_c = theme.table_header(FormatAlign::Center);
        let hdr_l = theme.table_header(FormatAlign::Left);
        let hdr_r = theme.table_header(FormatAlign::Right);

        worksheet.write_string_with_format(cursor_row, 1, "#", &hdr_c)?;
        worksheet.merge_range(
            cursor_row,
            2,
            cursor_row,
            3,
            theme.locale.pick("Category", "분류"),
            &hdr_c,
        )?;
        worksheet.merge_range(
            cursor_row,
            4,
            cursor_row,
            6,
            theme.locale.pick("Worksheet", "시트명"),
            &hdr_l,
        )?;
        worksheet.merge_range(
            cursor_row,
            7,
            cursor_row,
            11,
            theme.locale.pick("Description", "상세 설명"),
            &hdr_l,
        )?;
        worksheet.merge_range(
            cursor_row,
            12,
            cursor_row,
            13,
            theme.locale.pick("Rows (Live)", "데이터 건수"),
            &hdr_r,
        )?;
        worksheet.write_string_with_format(
            cursor_row,
            14,
            theme.locale.pick("Navigate", "이동"),
            &hdr_c,
        )?;
        cursor_row += 1;

        for (s_idx, meta) in detail_metas.iter().enumerate() {
            let zebra = s_idx % 2 == 1;
            let safe_title = sanitize_untrusted_text(&meta.title);
            let safe_desc = sanitize_untrusted_text(&meta.description);
            let max_lines = estimate_wrapped_line_count(&safe_title, 26.0)
                .max(estimate_wrapped_line_count(&safe_desc, 46.0));
            let row_h = ((max_lines as f64) * 16.5 + 14.0).clamp(32.0, 72.0);
            worksheet.set_row_height(cursor_row, row_h)?;
            paint_canvas_margins(worksheet, cursor_row, &canvas_fmt)?;
            let cell_c = theme.data_cell(zebra, FormatAlign::Center, None, false);
            let cell_l = theme.data_cell(zebra, FormatAlign::Left, None, true);
            let cell_r = theme.data_cell(zebra, FormatAlign::Right, Some("#,##0 "), false);

            worksheet.write_number_with_format(cursor_row, 1, (s_idx + 1) as f64, &cell_c)?;
            worksheet.merge_range(
                cursor_row,
                2,
                cursor_row,
                3,
                category_label(meta.category, theme.locale),
                &theme.tone_badge(category_tone(meta.category)),
            )?;
            worksheet.merge_range(cursor_row, 4, cursor_row, 6, &safe_title, &cell_l)?;
            worksheet.merge_range(cursor_row, 7, cursor_row, 11, &safe_desc, &cell_l)?;

            if meta.row_count > 0 {
                let r1 = meta.first_data_row + 1;
                let r2 = meta.last_data_row + 1;
                let count_expr = format!(
                    "COUNTA({}!A{r1}:A{r2})",
                    quote_excel_sheet_name(&meta.excel_name)
                );
                let formula = Formula::new(count_expr).set_result(format!("{}", meta.row_count));
                worksheet.merge_range(cursor_row, 12, cursor_row, 13, "", &cell_r)?;
                worksheet.write_formula_with_format(cursor_row, 12, formula, &cell_r)?;
            } else {
                worksheet.merge_range(cursor_row, 12, cursor_row, 13, "", &cell_r)?;
                worksheet.write_number_with_format(cursor_row, 12, 0.0, &cell_r)?;
            }

            let open_lbl = theme.locale.pick("Open ->", "열기 ->");
            let nav_expr = format!(
                "HYPERLINK(\"#{}!A1\",\"{}\")",
                quote_excel_sheet_name(&meta.excel_name),
                open_lbl
            );
            worksheet.write_formula_with_format(
                cursor_row,
                14,
                Formula::new(nav_expr).set_result(open_lbl),
                &theme.hyperlink_cell(zebra, FormatAlign::Center),
            )?;
            cursor_row += 1;
        }
    }

    // Footer provenance line
    worksheet.set_row_height(cursor_row, 12.0)?;
    paint_canvas_band(worksheet, cursor_row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;
    cursor_row += 1;
    worksheet.set_row_height(cursor_row, 22.0)?;
    paint_canvas_margins(worksheet, cursor_row, &canvas_fmt)?;
    let footer_text = format!(
        "{} | {} | SHA-256: {}",
        spec.meta.organization,
        theme.locale.pick(
            "Generated deterministically by FDAI Pure-Rust XLSX Engine (not-measured values are never substituted with 0)",
            "FDAI Pure-Rust XLSX 엔진으로 규칙 기반 생성 (미측정 지표는 0으로 대체하지 않음)"
        ),
        content_sha256
    );
    worksheet.merge_range(
        cursor_row,
        DASH_FIRST_COL,
        cursor_row,
        DASH_LAST_COL,
        &footer_text,
        &theme.footer_note(),
    )?;
    cursor_row += 1;
    worksheet.set_row_height(cursor_row, 14.0)?;
    paint_canvas_band(worksheet, cursor_row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;

    // Print setup: Landscape, fit entire Summary canvas cleanly to 1 page wide, with clean section breaks.
    worksheet.set_landscape();
    worksheet.set_print_fit_to_pages(1, 0);
    worksheet.set_margins(0.35, 0.35, 0.35, 0.35, 0.2, 0.2);
    if !page_breaks.is_empty() {
        worksheet.set_page_breaks(&page_breaks)?;
    }

    Ok(())
}

fn paint_canvas_band(
    worksheet: &mut Worksheet,
    row: u32,
    first_col: u16,
    last_col: u16,
    fmt: &rust_xlsxwriter::Format,
) -> Result<(), XlsxError> {
    for col in first_col..=last_col {
        worksheet.write_blank(row, col, fmt)?;
    }
    Ok(())
}

fn paint_canvas_margins(
    worksheet: &mut Worksheet,
    row: u32,
    fmt: &rust_xlsxwriter::Format,
) -> Result<(), XlsxError> {
    worksheet.write_blank(row, 0, fmt)?;
    worksheet.write_blank(row, CANVAS_RIGHT_MARGIN_COL, fmt)?;
    Ok(())
}

fn configure_summary_columns(worksheet: &mut Worksheet) -> Result<(), XlsxError> {
    // Col A: outer left breathing margin
    worksheet.set_column_width(0, 2.5)?;
    // Card 0: B..E (cols 1..=4)
    for col in 1..=4 {
        worksheet.set_column_width(col, 11.4)?;
    }
    // Gutter 1: F (col 5)
    worksheet.set_column_width(5, 2.4)?;
    // Card 1: G..J (cols 6..=9)
    for col in 6..=9 {
        worksheet.set_column_width(col, 11.4)?;
    }
    // Gutter 2: K (col 10)
    worksheet.set_column_width(10, 2.4)?;
    // Card 2: L..O (cols 11..=14)
    for col in 11..=14 {
        worksheet.set_column_width(col, 11.4)?;
    }
    // Col P: outer right breathing margin
    worksheet.set_column_width(CANVAS_RIGHT_MARGIN_COL, 2.5)?;
    Ok(())
}

fn write_section_header(
    worksheet: &mut Worksheet,
    mut row: u32,
    title: &str,
    sub_note: &str,
    theme: Theme,
) -> Result<u32, XlsxError> {
    let canvas_fmt = theme.canvas_fill();
    worksheet.set_row_height(row, 14.0)?;
    paint_canvas_band(worksheet, row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;
    row += 1;
    worksheet.set_row_height(row, 28.0)?;
    paint_canvas_margins(worksheet, row, &canvas_fmt)?;
    worksheet.merge_range(row, DASH_FIRST_COL, row, 9, title, &theme.section_heading())?;
    worksheet.merge_range(row, 10, row, DASH_LAST_COL, sub_note, &theme.section_sub_note())?;
    row += 1;
    worksheet.set_row_height(row, 10.0)?;
    paint_canvas_band(worksheet, row, 0, CANVAS_RIGHT_MARGIN_COL, &canvas_fmt)?;
    row += 1;
    Ok(row)
}

struct CardBounds {
    label_row: u32,
    value_row: u32,
    delta_row: u32,
    c1: u16,
    c2: u16,
}

struct KpiFormulaSpec<'a> {
    meta: Option<&'a RenderedDetailMeta>,
    column: usize,
    func_name: &'a str,
    criteria: Option<&'a str>,
    cached_value: f64,
}

fn write_kpi_card(
    worksheet: &mut Worksheet,
    bounds: CardBounds,
    card: &fdai_contracts::xlsx_workbook::KpiCardSpec,
    detail_by_id: &BTreeMap<&str, &RenderedDetailMeta>,
    theme: Theme,
) -> Result<(), XlsxError> {
    let CardBounds {
        label_row,
        value_row,
        delta_row,
        c1,
        c2,
    } = bounds;
    let label = sanitize_untrusted_text(&card.label);
    worksheet.merge_range(label_row, c1, label_row, c2, &label, &theme.kpi_card_label())?;

    let is_nm = matches!(
        &card.value,
        KpiValueSource::Static {
            value: CellValue::NotMeasured
        }
    ) || card.format == ValueFormat::NotMeasured;
    let val_fmt = theme.kpi_card_value(card.format, is_nm);

    match &card.value {
        KpiValueSource::Static { value } => match value {
            CellValue::Integer(n) => {
                worksheet.merge_range(value_row, c1, value_row, c2, "", &val_fmt)?;
                worksheet.write_number_with_format(value_row, c1, *n as f64, &val_fmt)?;
            }
            CellValue::Float(v) if v.is_finite() => {
                worksheet.merge_range(value_row, c1, value_row, c2, "", &val_fmt)?;
                worksheet.write_number_with_format(value_row, c1, *v, &val_fmt)?;
            }
            CellValue::Text(s) => {
                worksheet.merge_range(
                    value_row,
                    c1,
                    value_row,
                    c2,
                    &sanitize_untrusted_text(s),
                    &val_fmt,
                )?;
            }
            CellValue::NotMeasured | CellValue::Float(_) => {
                let nm = theme.locale.pick("Not measured", "미측정");
                worksheet.merge_range(value_row, c1, value_row, c2, nm, &val_fmt)?;
            }
            CellValue::Bool(b) => {
                worksheet.merge_range(
                    value_row,
                    c1,
                    value_row,
                    c2,
                    if *b { "TRUE" } else { "FALSE" },
                    &val_fmt,
                )?;
            }
            CellValue::Empty => {
                worksheet.merge_range(value_row, c1, value_row, c2, "-", &val_fmt)?;
            }
        },
        KpiValueSource::SheetCount {
            sheet_id,
            column,
            cached_value,
        } => {
            write_sheet_kpi_formula(
                worksheet,
                (value_row, c1, c2),
                KpiFormulaSpec {
                    meta: detail_by_id.get(sheet_id.as_str()).copied(),
                    column: *column,
                    func_name: "COUNTA",
                    criteria: None,
                    cached_value: *cached_value,
                },
                &val_fmt,
            )?;
        }
        KpiValueSource::SheetSum {
            sheet_id,
            column,
            cached_value,
        } => {
            write_sheet_kpi_formula(
                worksheet,
                (value_row, c1, c2),
                KpiFormulaSpec {
                    meta: detail_by_id.get(sheet_id.as_str()).copied(),
                    column: *column,
                    func_name: "SUM",
                    criteria: None,
                    cached_value: *cached_value,
                },
                &val_fmt,
            )?;
        }
        KpiValueSource::SheetAverage {
            sheet_id,
            column,
            cached_value,
        } => {
            write_sheet_kpi_formula(
                worksheet,
                (value_row, c1, c2),
                KpiFormulaSpec {
                    meta: detail_by_id.get(sheet_id.as_str()).copied(),
                    column: *column,
                    func_name: "AVERAGE",
                    criteria: None,
                    cached_value: *cached_value,
                },
                &val_fmt,
            )?;
        }
        KpiValueSource::SheetCountIf {
            sheet_id,
            column,
            criteria,
            cached_value,
        } => {
            write_sheet_kpi_formula(
                worksheet,
                (value_row, c1, c2),
                KpiFormulaSpec {
                    meta: detail_by_id.get(sheet_id.as_str()).copied(),
                    column: *column,
                    func_name: "COUNTIF",
                    criteria: Some(criteria.as_str()),
                    cached_value: *cached_value,
                },
                &val_fmt,
            )?;
        }
    }

    let delta = if card.delta_note.trim().is_empty() {
        String::from(" ")
    } else {
        card.delta_note.clone()
    };
    worksheet.merge_range(
        delta_row,
        c1,
        delta_row,
        c2,
        &delta,
        &theme.kpi_card_delta(card.tone),
    )?;
    Ok(())
}

fn write_sheet_kpi_formula(
    worksheet: &mut Worksheet,
    (row, c1, c2): (u32, u16, u16),
    formula_spec: KpiFormulaSpec<'_>,
    fmt: &rust_xlsxwriter::Format,
) -> Result<(), XlsxError> {
    worksheet.merge_range(row, c1, row, c2, "", fmt)?;
    let Some(meta) = formula_spec.meta else {
        worksheet.write_number_with_format(row, c1, formula_spec.cached_value, fmt)?;
        return Ok(());
    };
    if meta.row_count == 0 {
        worksheet.write_number_with_format(row, c1, 0.0, fmt)?;
        return Ok(());
    }
    let col_letter = col_index_to_excel_letters(formula_spec.column);
    let r1 = meta.first_data_row + 1;
    let r2 = meta.last_data_row + 1;
    let range = format!(
        "{}!{col_letter}{r1}:{col_letter}{r2}",
        quote_excel_sheet_name(&meta.excel_name)
    );
    let expr = if let Some(crit) = formula_spec.criteria {
        format!(
            "{}({range},\"{}\")",
            formula_spec.func_name,
            escape_excel_formula_string(crit)
        )
    } else {
        format!("{}({range})", formula_spec.func_name)
    };
    let cached_str = if (formula_spec.cached_value.fract()).abs() < 1e-9 {
        format!("{}", formula_spec.cached_value as i64)
    } else {
        format!("{:.4}", formula_spec.cached_value)
    };
    worksheet.write_formula_with_format(row, c1, Formula::new(expr).set_result(cached_str), fmt)?;
    Ok(())
}

fn write_hidden_chart_data_sheet(
    workbook: &mut Workbook,
    charts: &[ChartSpec],
) -> Result<Vec<ChartDataRange>, XlsxError> {
    let ws = workbook.add_worksheet();
    ws.set_name(HIDDEN_CHART_DATA_SHEET)?;
    ws.set_hidden(true);

    let mut ranges: Vec<ChartDataRange> = Vec::with_capacity(charts.len());
    let mut base_col: u16 = 0;

    for chart in charts {
        ws.write_string(0, base_col, sanitize_untrusted_text(&chart.title))?;
        for (s_idx, series) in chart.series.iter().enumerate() {
            ws.write_string(0, base_col + 1 + (s_idx as u16), sanitize_untrusted_text(&series.name))?;
        }
        for (row_idx, cat) in chart.categories.iter().enumerate() {
            let r = 1 + (row_idx as u32);
            ws.write_string(r, base_col, sanitize_untrusted_text(cat))?;
            for (s_idx, series) in chart.series.iter().enumerate() {
                let v = series.values.get(row_idx).copied().unwrap_or(0.0);
                ws.write_number(r, base_col + 1 + (s_idx as u16), if v.is_finite() { v } else { 0.0 })?;
            }
        }
        let last_row = chart.categories.len() as u32;
        ranges.push(ChartDataRange {
            cat_col: base_col,
            first_series_col: base_col + 1,
            series_count: chart.series.len(),
            first_row: 1,
            last_row,
        });
        base_col += (chart.series.len() as u16) + 2;
    }

    Ok(ranges)
}

fn build_native_chart(
    spec: &ChartSpec,
    data: &ChartDataRange,
    width_px: u32,
    height_px: u32,
    theme: Theme,
) -> Result<Chart, XlsxError> {
    let chart_type = match spec.kind {
        ChartKind::Column => ChartType::Column,
        ChartKind::Bar => ChartType::Bar,
        ChartKind::Line => ChartType::Line,
        ChartKind::Doughnut => ChartType::Doughnut,
    };

    let mut chart = Chart::new(chart_type);
    chart.set_width(width_px).set_height(height_px);

    let full_title = match spec.subtitle.as_deref() {
        Some(sub) if !sub.trim().is_empty() => format!("{}  ({})", spec.title, sub),
        _ => spec.title.clone(),
    };
    chart.title().set_name(&full_title);
    chart.title().set_font(
        rust_xlsxwriter::ChartFont::new()
            .set_name(theme.font_name)
            .set_size(11.0)
            .set_bold()
            .set_color(Color::RGB(Palette::SLATE_TEXT)),
    );

    chart.chart_area().set_format(
        ChartFormat::new()
            .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(Palette::SURFACE_WHITE)))
            .set_border(ChartLine::new().set_color(Color::RGB(Palette::BORDER_CARD))),
    );

    if spec.kind == ChartKind::Doughnut {
        chart.legend().set_position(ChartLegendPosition::Right);
    } else if spec.series.len() <= 1 {
        chart.legend().set_hidden();
    } else {
        chart.legend().set_position(ChartLegendPosition::Bottom);
    }
    chart.legend().set_font(
        rust_xlsxwriter::ChartFont::new()
            .set_name(theme.font_name)
            .set_size(9.0)
            .set_color(Color::RGB(Palette::SLATE_MUTED)),
    );

    let mut axis_font = rust_xlsxwriter::ChartFont::new();
    axis_font
        .set_name(theme.font_name)
        .set_size(9.0)
        .set_color(Color::RGB(Palette::SLATE_MUTED));
    chart.x_axis().set_font(&axis_font);
    chart.y_axis().set_font(&axis_font);
    if let Some(num_fmt) = Theme::number_format_str(spec.value_format) {
        if spec.kind == ChartKind::Bar {
            chart.x_axis().set_num_format(num_fmt);
        } else if spec.kind != ChartKind::Doughnut {
            chart.y_axis().set_num_format(num_fmt);
        }
    }

    match spec.kind {
        ChartKind::Bar => {
            chart.x_axis().set_major_gridlines_line(
                ChartLine::new().set_color(Color::RGB(Palette::BORDER_HAIRLINE)),
            );
            chart.plot_area().set_layout(
                &ChartLayout::new()
                    .set_offset(0.24, 0.16)
                    .set_dimensions(0.71, 0.70),
            );
        }
        ChartKind::Column | ChartKind::Line => {
            chart.y_axis().set_major_gridlines_line(
                ChartLine::new().set_color(Color::RGB(Palette::BORDER_HAIRLINE)),
            );
            chart.plot_area().set_layout(
                &ChartLayout::new()
                    .set_offset(0.09, 0.20)
                    .set_dimensions(0.86, 0.50),
            );
        }
        ChartKind::Doughnut => {}
    }

    for s_idx in 0..data.series_count {
        let s_col = data.first_series_col + (s_idx as u16);
        let color_u32 = spec
            .series
            .get(s_idx)
            .and_then(|s| s.color_hex.as_deref())
            .and_then(parse_hex_rgb)
            .unwrap_or(Palette::CHART_SERIES[s_idx % Palette::CHART_SERIES.len()]);

        let series = chart.add_series();
        series
            .set_name((HIDDEN_CHART_DATA_SHEET, 0, s_col))
            .set_categories((
                HIDDEN_CHART_DATA_SHEET,
                data.first_row,
                data.cat_col,
                data.last_row,
                data.cat_col,
            ))
            .set_values((
                HIDDEN_CHART_DATA_SHEET,
                data.first_row,
                s_col,
                data.last_row,
                s_col,
            ));

        if spec.kind == ChartKind::Doughnut {
            let points: Vec<ChartPoint> = (0..spec.categories.len())
                .map(|p_idx| {
                    let c = Palette::CHART_SERIES[p_idx % Palette::CHART_SERIES.len()];
                    ChartPoint::new().set_format(
                        ChartFormat::new()
                            .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(c))),
                    )
                })
                .collect();
            series.set_points(&points);
        } else if spec.kind == ChartKind::Line {
            series.set_format(
                ChartFormat::new()
                    .set_line(ChartLine::new().set_color(Color::RGB(color_u32)).set_width(2.25)),
            );
        } else {
            series.set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(color_u32))),
            );
        }

        if spec.show_data_labels {
            let mut dl = ChartDataLabel::new();
            if spec.kind == ChartKind::Doughnut {
                dl.show_percentage();
            } else {
                dl.show_value();
                if let Some(num_fmt) = Theme::number_format_str(spec.value_format) {
                    dl.set_num_format(num_fmt);
                }
            }
            let label_color = if spec.kind == ChartKind::Doughnut {
                Palette::SURFACE_WHITE
            } else {
                Palette::SLATE_TEXT
            };
            dl.set_font(
                rust_xlsxwriter::ChartFont::new()
                    .set_name(theme.font_name)
                    .set_size(9.0)
                    .set_bold()
                    .set_color(Color::RGB(label_color)),
            );
            series.set_data_label(&dl);
        }
    }

    Ok(chart)
}

fn parse_hex_rgb(raw: &str) -> Option<u32> {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        u32::from_str_radix(trimmed, 16).ok()
    } else {
        None
    }
}

fn tone_label(tone: Tone, locale: fdai_contracts::xlsx_workbook::WorkbookLocale) -> &'static str {
    match tone {
        Tone::Critical => locale.pick("Critical", "치명"),
        Tone::Warning => locale.pick("Warning", "주의"),
        Tone::Positive => locale.pick("Healthy", "양호"),
        Tone::Info => locale.pick("Info", "정보"),
        Tone::Neutral => locale.pick("Note", "참고"),
    }
}

fn category_label(
    cat: SheetCategory,
    locale: fdai_contracts::xlsx_workbook::WorkbookLocale,
) -> &'static str {
    match cat {
        SheetCategory::Summary => locale.pick("Summary", "요약"),
        SheetCategory::Operations => locale.pick("Operations", "운영 · 안정성"),
        SheetCategory::Security => locale.pick("Security", "보안 · 노출"),
        SheetCategory::Cost => locale.pick("FinOps", "비용 최적화"),
        SheetCategory::Governance => locale.pick("Governance", "거버넌스 · 감사"),
        SheetCategory::Inventory => locale.pick("Inventory", "구독 · 자산"),
    }
}

fn category_tone(cat: SheetCategory) -> Tone {
    match cat {
        SheetCategory::Summary => Tone::Neutral,
        SheetCategory::Operations => Tone::Info,
        SheetCategory::Security => Tone::Critical,
        SheetCategory::Cost => Tone::Positive,
        SheetCategory::Governance => Tone::Warning,
        SheetCategory::Inventory => Tone::Neutral,
    }
}
