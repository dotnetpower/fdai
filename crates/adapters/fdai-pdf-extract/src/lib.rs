// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust permissive PDF extractor, layout/table analyzer, and Azure-compatible exporter.

pub mod export;
pub mod fonts_cmap;
pub mod layout_and_tables;
pub mod pdf_core;
pub mod samples;

use export::{
    build_azure_compat, round4, ExtractionMetrics, PageExtractionRoute, ReviewFlag,
    StructuredDocumentResult, StructuredPage,
};
use layout_and_tables::{analyze_page_layout_and_tables, interpret_page_content_recursive};
use pdf_core::PdfDocument;
use std::time::Instant;

pub const ENGINE_NATIVE_RUST_PDF: &str = "fdai-pdf-extract-native";
pub const SCHEMA_VERSION: &str = "fdai.document_extract.v1";

#[derive(Clone, Debug)]
pub struct PdfExtractOptions {
    pub max_pages: usize,
}

impl Default for PdfExtractOptions {
    fn default() -> Self {
        Self { max_pages: 20 }
    }
}

/// Extract structured text, reading order, columns, tables, bounding boxes, and explicit
/// review flags from a PDF payload using Pure-Rust native parsing.
pub fn extract_pdf_document(
    raw: &[u8],
    options: &PdfExtractOptions,
) -> Result<StructuredDocumentResult, &'static str> {
    let t0 = Instant::now();
    let doc = PdfDocument::parse(raw)?;
    let mut unsupported_filters = doc.unsupported_filters.clone();
    let mut review_flags: Vec<ReviewFlag> = Vec::new();

    if doc.encrypted {
        review_flags.push(ReviewFlag {
            id: String::from("rev-doc-encrypted"),
            page: 1,
            code: String::from("encrypted_pdf"),
            severity: String::from("high"),
            message: String::from(
                "PDF declares /Encrypt security handler; unencrypted native extraction abstained.",
            ),
            bbox: None,
        });
    }

    let max_pages = options.max_pages.clamp(1, 200);
    let mut pages: Vec<StructuredPage> = Vec::new();
    let mut all_tables = Vec::new();

    for page_ref in doc.pages.iter().take(max_pages) {
        let p_t0 = Instant::now();
        let (spans, rulings) =
            interpret_page_content_recursive(&doc, page_ref, &mut unsupported_filters);
        let p_ms = u64::try_from(p_t0.elapsed().as_millis()).unwrap_or(0);

        let (mut page, mut page_tables) = analyze_page_layout_and_tables(
            page_ref.page_number,
            page_ref.media_box,
            spans,
            &rulings,
            p_ms,
            &mut review_flags,
        );
        if doc.encrypted && page.char_count == 0 {
            page.route = PageExtractionRoute::Abstained;
        }
        pages.push(page);
        all_tables.append(&mut page_tables);
    }

    for uf in &unsupported_filters {
        review_flags.push(ReviewFlag {
            id: format!("rev-filter-{}", uf.to_ascii_lowercase()),
            page: 1,
            code: String::from("unsupported_stream_filter"),
            severity: String::from("medium"),
            message: format!("Stream filter `{uf}` is outside supported permissive bounds."),
            bbox: None,
        });
    }

    let total_elapsed_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
    let markdown = compose_document_markdown(&pages, &all_tables);
    let metrics = compute_document_metrics(&pages, &all_tables, &review_flags, total_elapsed_ms);
    let azure_compat = build_azure_compat(ENGINE_NATIVE_RUST_PDF, &markdown, &pages, &all_tables);

    Ok(StructuredDocumentResult {
        schema_version: String::from(SCHEMA_VERSION),
        provider: String::from("local_rust"),
        engine: String::from(ENGINE_NATIVE_RUST_PDF),
        pdf_version: Some(doc.version),
        encrypted: doc.encrypted,
        unsupported_filters,
        metrics,
        markdown,
        pages,
        tables: all_tables,
        review_flags,
        azure_compat,
    })
}

#[must_use]
pub fn compose_document_markdown(
    pages: &[StructuredPage],
    tables: &[export::ExtractedTable],
) -> String {
    let mut out = String::new();
    for (idx, p) in pages.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n---\n\n");
        }
        if pages.len() > 1 {
            out.push_str(&format!("## Page {}\n\n", p.page_number));
        }
        if !p.text.trim().is_empty() {
            out.push_str(p.text.trim());
            out.push('\n');
        }
        for tbl in tables.iter().filter(|t| t.page == p.page_number) {
            let md = tbl.to_markdown();
            if !md.is_empty() {
                out.push('\n');
                out.push_str(&md);
            }
        }
    }
    out.trim().to_string()
}

#[must_use]
pub fn compute_document_metrics(
    pages: &[StructuredPage],
    tables: &[export::ExtractedTable],
    review_flags: &[ReviewFlag],
    total_elapsed_ms: u64,
) -> ExtractionMetrics {
    let pages_processed = pages.len();
    let native_pages = pages
        .iter()
        .filter(|p| p.route == PageExtractionRoute::NativeText)
        .count();
    let ocr_fallback_pages = pages
        .iter()
        .filter(|p| p.route == PageExtractionRoute::OcrFallback)
        .count();
    let abstained_pages = pages
        .iter()
        .filter(|p| p.route == PageExtractionRoute::Abstained)
        .count();
    let line_count: usize = pages.iter().map(|p| p.line_count).sum();
    let char_count: usize = pages.iter().map(|p| p.char_count).sum();
    let denom = pages_processed.max(1) as f64;
    let hangul_ratio = round4(pages.iter().map(|p| p.hangul_ratio).sum::<f64>() / denom);
    let latin_ratio = round4(pages.iter().map(|p| p.latin_ratio).sum::<f64>() / denom);
    let numeric_ratio = round4(pages.iter().map(|p| p.numeric_ratio).sum::<f64>() / denom);
    let unknown_glyph_ratio =
        round4(pages.iter().map(|p| p.unknown_glyph_ratio).sum::<f64>() / denom);
    let mut conf_sum = 0.0_f64;
    let mut conf_cnt = 0usize;
    for p in pages {
        for b in &p.blocks {
            conf_sum += b.confidence;
            conf_cnt += 1;
        }
    }
    let avg_confidence = if conf_cnt > 0 {
        round4(conf_sum / conf_cnt as f64)
    } else {
        0.0
    };

    ExtractionMetrics {
        total_elapsed_ms,
        per_page_ms: round4(total_elapsed_ms as f64 / denom),
        pages_processed,
        native_pages,
        ocr_fallback_pages,
        abstained_pages,
        line_count,
        char_count,
        table_count: tables.len(),
        review_flag_count: review_flags.len(),
        hangul_ratio,
        latin_ratio,
        numeric_ratio,
        unknown_glyph_ratio,
        avg_confidence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ko_en_runbook_pdf_via_tounicode_cmap() {
        let bytes = samples::build_ko_en_runbook_pdf();
        let res = extract_pdf_document(&bytes, &PdfExtractOptions::default());
        assert!(res.is_ok(), "extract_pdf_document failed: {res:?}");
        if let Ok(doc) = res {
            assert!(!doc.encrypted);
            assert_eq!(doc.metrics.pages_processed, 1);
            assert_eq!(doc.metrics.native_pages, 1);
            assert!(doc.markdown.contains("FDAI AKS Incident Runbook"));
            assert!(doc.markdown.contains("운영런북"));
            assert!(doc.markdown.contains("장애대응절차"));
            assert!(doc.metrics.hangul_ratio > 0.05);
            assert_eq!(doc.azure_compat.pages.len(), 1);
        }
    }

    #[test]
    fn detects_ruled_slo_table_and_cell_types() {
        let bytes = samples::build_structured_table_pdf();
        let res = extract_pdf_document(&bytes, &PdfExtractOptions::default());
        assert!(res.is_ok(), "table PDF extraction failed: {res:?}");
        if let Ok(doc) = res {
            assert_eq!(doc.tables.len(), 1, "expected 1 structured table");
            let tbl = &doc.tables[0];
            assert_eq!(tbl.row_count, 4);
            assert_eq!(tbl.column_count, 4);
            assert!(tbl.confidence >= 0.70, "confidence={}", tbl.confidence);
            assert!(doc
                .markdown
                .contains("| Service | Availability | P95 Latency | Incidents |"));
            assert!(tbl
                .cells
                .iter()
                .any(|c| c.cell_type == export::CellType::Percent && c.text.contains("99.98%")));
            assert_eq!(doc.azure_compat.tables.len(), 1);
        }
    }

    #[test]
    fn flags_blank_pdf_for_ocr_fallback_without_silent_failure() {
        let blank_pdf = concat!(
            "%PDF-1.4\n",
            "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
            "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n",
            "4 0 obj\n<< /Length 0 >>\nstream\n\nendstream\nendobj\n",
            "trailer\n<< /Size 5 /Root 1 0 R >>\n%%EOF\n"
        );
        let res = extract_pdf_document(blank_pdf.as_bytes(), &PdfExtractOptions::default());
        assert!(res.is_ok());
        if let Ok(doc) = res {
            assert_eq!(doc.metrics.ocr_fallback_pages, 1);
            assert!(doc.pages[0].needs_ocr_fallback);
            assert!(doc
                .review_flags
                .iter()
                .any(|f| f.code == "blank_or_scanned_page"));
        }
    }

    #[test]
    fn built_in_scanned_png_sample_has_valid_png_signature() {
        let png = samples::build_scanned_incident_png();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
        assert!(png.len() > 200);
    }
}
