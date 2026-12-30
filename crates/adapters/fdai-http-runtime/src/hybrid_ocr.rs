// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hybrid Pure-Rust PDF native parser + pixel-accurate boxed OCR fallback +
//! optional Pure-Rust Candle Table Transformer visual table recovery + benchmark runner.

use crate::local_ocr::{
    probe_local_rust_ocr_cached, LocalOcrConfig, ENGINE_RUST_TESSERACT, PROVIDER_LOCAL_RUST,
};
use crate::local_ocr_boxed::{
    render_pdf_pages_to_pngs, run_local_ocr_boxed_isolated, LocalOcrPageResult,
};
use base64::Engine as _;
use fdai_pdf_extract::export::{
    build_azure_compat, round4, BoundingBox, ExtractedBlock, ExtractedTable, ExtractedTableCell,
    PageExtractionRoute, ReviewFlag, StructuredDocumentResult, StructuredPage,
};
use fdai_pdf_extract::layout_and_tables::{classify_cell_type, is_hangul};
use fdai_pdf_extract::{
    compose_document_markdown, compute_document_metrics, extract_pdf_document, PdfExtractOptions,
    ENGINE_NATIVE_RUST_PDF, SCHEMA_VERSION,
};
use image::GenericImageView;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Instant;

pub const ENGINE_HYBRID_RUST: &str = "fdai-hybrid-rust-pdf-ocr";
pub const ENGINE_HYBRID_VISION: &str = "fdai-hybrid-rust-pdf-ocr-vision";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HybridExtractOptions {
    pub languages: String,
    pub pdf_dpi: i64,
    pub max_pages: usize,
    pub force_ocr: bool,
    pub include_preview: bool,
    #[serde(default)]
    pub use_visual_table_model: bool,
}

impl Default for HybridExtractOptions {
    fn default() -> Self {
        Self {
            languages: String::from(crate::local_ocr::DEFAULT_LANGUAGES),
            pdf_dpi: 200,
            max_pages: 10,
            force_ocr: false,
            include_preview: true,
            use_visual_table_model: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderBenchmarkEntry {
    pub provider: String,
    pub status: String,
    pub engine: String,
    pub available: bool,
    pub reason: Option<String>,
    pub result: Option<StructuredDocumentResult>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcrBenchmarkReport {
    pub schema_version: String,
    pub filename: String,
    pub media_type: String,
    pub payload_bytes: usize,
    pub mode: String,
    pub languages: String,
    pub pdf_dpi: i64,
    pub max_pages: usize,
    pub primary_provider: String,
    pub table_vision_used: bool,
    pub providers: Vec<ProviderBenchmarkEntry>,
}

/// Run the hybrid PDF/image extraction pipeline for operational ingestion or benchmarking.
pub fn run_hybrid_document_extract(
    content: &[u8],
    media_type: &str,
    options: &HybridExtractOptions,
) -> Result<StructuredDocumentResult, &'static str> {
    if content.is_empty() {
        return Err("document content is empty");
    }
    let is_pdf = content.starts_with(b"%PDF-")
        || media_type.trim().eq_ignore_ascii_case("application/pdf");

    if is_pdf {
        run_hybrid_pdf(content, options)
    } else {
        run_image_ocr(content, media_type, options)
    }
}

fn run_hybrid_pdf(
    content: &[u8],
    options: &HybridExtractOptions,
) -> Result<StructuredDocumentResult, &'static str> {
    let t0 = Instant::now();
    let max_pages = options.max_pages.clamp(1, 50);
    let pdf_opts = PdfExtractOptions { max_pages };
    let mut doc = extract_pdf_document(content, &pdf_opts)?;

    // Render real PDF page PNGs when preview or visual table model is requested so the
    // Compare Desk displays 1:1 original pages beneath exact normalized bounding boxes.
    let rendered_pngs: BTreeMap<usize, (u32, u32, Vec<u8>)> =
        if !doc.encrypted && (options.include_preview || options.use_visual_table_model) {
            let render_dpi = if options.use_visual_table_model {
                options.pdf_dpi.clamp(150, 220)
            } else {
                130
            };
            render_pdf_pages_to_pngs(content, render_dpi, max_pages)
                .unwrap_or_default()
                .into_iter()
                .map(|(p, w, h, b)| (p, (w, h, b)))
                .collect()
        } else {
            BTreeMap::new()
        };

    if options.include_preview {
        for page in &mut doc.pages {
            if let Some((_, _, png_bytes)) = rendered_pngs.get(&page.page_number) {
                if png_bytes.len() <= 2 * 1024 * 1024 {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
                    page.preview_data_url = Some(format!("data:image/png;base64,{b64}"));
                }
            }
        }
    }

    let needs_any_ocr = !doc.encrypted
        && (options.force_ocr
            || doc.pages.is_empty()
            || doc.pages.iter().any(|p| p.needs_ocr_fallback));

    let mut used_ocr = false;
    if needs_any_ocr {
        let mut ocr_cfg = LocalOcrConfig::default();
        ocr_cfg.languages = options.languages.clone();
        ocr_cfg.pdf_dpi = options.pdf_dpi.clamp(72, 300);
        ocr_cfg.max_pages = i64::try_from(max_pages).unwrap_or(10);
        if ocr_cfg.validate().is_ok() {
            match run_local_ocr_boxed_isolated(
                content,
                "application/pdf",
                &ocr_cfg,
                options.include_preview,
            ) {
                Ok(ocr_pages) => {
                    used_ocr = true;
                    merge_boxed_ocr_into_pdf_pages(
                        &mut doc.pages,
                        &mut doc.review_flags,
                        &ocr_pages,
                        options.force_ocr,
                    );
                }
                Err(err) => {
                    doc.review_flags.push(ReviewFlag {
                        id: String::from("rev-ocr-fallback-unavailable"),
                        page: 1,
                        code: String::from("ocr_fallback_failed"),
                        severity: String::from("high"),
                        message: format!("Local OCR fallback failed: {err}"),
                        bbox: None,
                    });
                }
            }
        }
    }

    let mut used_vision_tables = false;
    if options.use_visual_table_model
        && !doc.encrypted
        && fdai_table_vision::probe_table_vision_readiness().detection_available
    {
        for page in &doc.pages {
            let page_already_has_table = doc.tables.iter().any(|t| t.page == page.page_number);
            if page_already_has_table && !options.force_ocr {
                continue;
            }
            if let Some((_, _, png_bytes)) = rendered_pngs.get(&page.page_number) {
                let mut visual_tables = recover_tables_with_vision_model(page, png_bytes, None);
                if !visual_tables.is_empty() {
                    used_vision_tables = true;
                    doc.tables.append(&mut visual_tables);
                }
            }
        }
    }

    let total_elapsed_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
    doc.engine = if used_vision_tables {
        String::from(ENGINE_HYBRID_VISION)
    } else if used_ocr
        && doc
            .pages
            .iter()
            .any(|p| p.route == PageExtractionRoute::NativeText)
    {
        String::from(ENGINE_HYBRID_RUST)
    } else if used_ocr {
        String::from(ENGINE_RUST_TESSERACT)
    } else {
        String::from(ENGINE_NATIVE_RUST_PDF)
    };
    doc.markdown = compose_document_markdown(&doc.pages, &doc.tables);
    doc.metrics =
        compute_document_metrics(&doc.pages, &doc.tables, &doc.review_flags, total_elapsed_ms);
    doc.azure_compat = build_azure_compat(&doc.engine, &doc.markdown, &doc.pages, &doc.tables);
    Ok(doc)
}

fn merge_boxed_ocr_into_pdf_pages(
    pages: &mut Vec<StructuredPage>,
    review_flags: &mut Vec<ReviewFlag>,
    ocr_pages: &[LocalOcrPageResult],
    force_ocr: bool,
) {
    let mut by_page: BTreeMap<usize, &LocalOcrPageResult> = BTreeMap::new();
    for op in ocr_pages {
        let p = usize::try_from(op.page.max(1)).unwrap_or(1);
        by_page.insert(p, op);
    }

    if pages.is_empty() && !by_page.is_empty() {
        for (pnum, op) in by_page {
            pages.push(build_boxed_ocr_page(pnum, op, None));
        }
        return;
    }

    for page in pages.iter_mut() {
        if !force_ocr && !page.needs_ocr_fallback {
            continue;
        }
        if let Some(op) = by_page.get(&page.page_number) {
            if !op.lines.is_empty() {
                let existing_preview = page.preview_data_url.clone();
                let replacement = build_boxed_ocr_page(page.page_number, op, existing_preview);
                *page = replacement;
                review_flags.retain(|f| {
                    !(f.page == page.page_number && f.code == "blank_or_scanned_page")
                });
            }
        }
    }
}

fn run_image_ocr(
    content: &[u8],
    media_type: &str,
    options: &HybridExtractOptions,
) -> Result<StructuredDocumentResult, &'static str> {
    let t0 = Instant::now();
    let mut ocr_cfg = LocalOcrConfig::default();
    ocr_cfg.languages = options.languages.clone();
    ocr_cfg.max_pages = 1;
    ocr_cfg.validate()?;

    let ocr_pages =
        run_local_ocr_boxed_isolated(content, media_type, &ocr_cfg, options.include_preview)?;
    let Some(first_page) = ocr_pages.first() else {
        return Err("local OCR returned no pages");
    };

    let preview_url = if options.include_preview && content.len() <= 3 * 1024 * 1024 {
        let mime = canonical_image_mime(content, media_type);
        let b64 = base64::engine::general_purpose::STANDARD.encode(content);
        Some(format!("data:{mime};base64,{b64}"))
    } else {
        None
    };

    let mut page = build_boxed_ocr_page(1, first_page, preview_url);
    let mut tables = Vec::new();
    let mut used_vision = false;
    if options.use_visual_table_model
        && fdai_table_vision::probe_table_vision_readiness().detection_available
    {
        let word_tokens = collect_ocr_word_tokens(first_page);
        let mut visual_tables = recover_tables_with_vision_model(&page, content, Some(&word_tokens));
        if !visual_tables.is_empty() {
            used_vision = true;
            tables.append(&mut visual_tables);
        }
    }

    let elapsed_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
    page.elapsed_ms = elapsed_ms;

    let mut review_flags = Vec::new();
    if page.char_count == 0 {
        review_flags.push(ReviewFlag {
            id: String::from("rev-img-empty"),
            page: 1,
            code: String::from("ocr_no_text_detected"),
            severity: String::from("medium"),
            message: String::from(
                "No readable characters were recognized in the raster image by local OCR.",
            ),
            bbox: None,
        });
    } else if first_page.avg_confidence < 0.72 {
        review_flags.push(ReviewFlag {
            id: String::from("rev-img-lowconf"),
            page: 1,
            code: String::from("low_ocr_confidence"),
            severity: String::from("medium"),
            message: format!(
                "Average OCR confidence on page 1 is {:.0}% (PSM {}); verify text against preview.",
                first_page.avg_confidence * 100.0,
                first_page.psm_used
            ),
            bbox: None,
        });
    }

    let engine = if used_vision {
        ENGINE_HYBRID_VISION
    } else {
        ENGINE_RUST_TESSERACT
    };
    let pages = vec![page];
    let markdown = compose_document_markdown(&pages, &tables);
    let metrics = compute_document_metrics(&pages, &tables, &review_flags, elapsed_ms);
    let azure_compat = build_azure_compat(engine, &markdown, &pages, &tables);

    Ok(StructuredDocumentResult {
        schema_version: String::from(SCHEMA_VERSION),
        provider: String::from(PROVIDER_LOCAL_RUST),
        engine: String::from(engine),
        pdf_version: None,
        encrypted: false,
        unsupported_filters: Vec::new(),
        metrics,
        markdown,
        pages,
        tables,
        review_flags,
        azure_compat,
    })
}

fn build_boxed_ocr_page(
    page_number: usize,
    ocr_page: &LocalOcrPageResult,
    fallback_preview_url: Option<String>,
) -> StructuredPage {
    let width = f64::from(ocr_page.image_width.max(1));
    let height = f64::from(ocr_page.image_height.max(1));

    let preview_data_url = fallback_preview_url.or_else(|| {
        ocr_page.preview_png_bytes.as_ref().map(|png| {
            let b64 = base64::engine::general_purpose::STANDARD.encode(png);
            format!("data:image/png;base64,{b64}")
        })
    });

    let mut text_lines = Vec::with_capacity(ocr_page.lines.len());
    let mut blocks = Vec::with_capacity(ocr_page.lines.len());
    let mut total_chars = 0usize;
    let mut hangul_chars = 0usize;
    let mut latin_chars = 0usize;
    let mut numeric_chars = 0usize;

    for (idx, ln) in ocr_page.lines.iter().enumerate() {
        let trimmed = ln.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        for ch in trimmed.chars() {
            if ch.is_whitespace() {
                continue;
            }
            total_chars += 1;
            if is_hangul(ch) {
                hangul_chars += 1;
            } else if ch.is_ascii_alphabetic() {
                latin_chars += 1;
            } else if ch.is_ascii_digit() {
                numeric_chars += 1;
            }
        }
        text_lines.push(trimmed.to_string());
        blocks.push(ExtractedBlock {
            id: format!("p{page_number}-ocr-{}", idx + 1),
            page: page_number,
            kind: String::from("ocr_line"),
            text: trimmed.to_string(),
            bbox: BoundingBox::from_top_left_pixels(
                ln.left,
                ln.top,
                ln.left + ln.width,
                ln.top + ln.height,
                width,
                height,
            ),
            source_route: PageExtractionRoute::OcrFallback,
            confidence: round4(ln.confidence.clamp(0.0, 1.0)),
        });
    }

    let denom = total_chars.max(1) as f64;
    let text = text_lines.join("\n");
    StructuredPage {
        page_number,
        width: round4(width),
        height: round4(height),
        column_count: 1,
        route: PageExtractionRoute::OcrFallback,
        line_count: text_lines.len(),
        char_count: text.chars().count(),
        unknown_glyph_ratio: 0.0,
        hangul_ratio: round4((hangul_chars as f64 / denom).clamp(0.0, 1.0)),
        latin_ratio: round4((latin_chars as f64 / denom).clamp(0.0, 1.0)),
        numeric_ratio: round4((numeric_chars as f64 / denom).clamp(0.0, 1.0)),
        reading_order_score: if text_lines.is_empty() { 0.0 } else { 0.94 },
        needs_ocr_fallback: false,
        elapsed_ms: 0,
        preview_data_url,
        text,
        blocks,
    }
}

struct NormWordToken {
    text: String,
    cx: f64,
    cy: f64,
}

fn collect_ocr_word_tokens(ocr_page: &LocalOcrPageResult) -> Vec<NormWordToken> {
    let w = f64::from(ocr_page.image_width.max(1));
    let h = f64::from(ocr_page.image_height.max(1));
    let mut out = Vec::new();
    for ln in &ocr_page.lines {
        for wd in &ln.words {
            out.push(NormWordToken {
                text: wd.text.clone(),
                cx: ((wd.left + wd.width * 0.5) / w).clamp(0.0, 1.0),
                cy: ((wd.top + wd.height * 0.5) / h).clamp(0.0, 1.0),
            });
        }
    }
    out
}

/// Use Pure-Rust Candle Table Transformer (detection + structure recognition) to recover
/// borderless or complex tables from rendered page images and bind word/block tokens into cells.
fn recover_tables_with_vision_model(
    page: &StructuredPage,
    image_bytes: &[u8],
    ocr_words: Option<&[NormWordToken]>,
) -> Vec<ExtractedTable> {
    let Ok(dyn_img) = image::load_from_memory(image_bytes) else {
        return Vec::new();
    };
    let (img_w, img_h) = dyn_img.dimensions();
    let rgb = dyn_img.to_rgb8();
    let Ok(table_dets) =
        fdai_table_vision::detect_tables_rgb(rgb.as_raw(), img_w as usize, img_h as usize, 0.72)
    else {
        return Vec::new();
    };

    let mut recovered = Vec::new();
    let w_f = f64::from(img_w.max(1));
    let h_f = f64::from(img_h.max(1));

    for (ti, det) in table_dets.iter().take(4).enumerate() {
        let [tx0, ty0, tx1, ty1] = det.box_xyxy;
        let pad = 12.0_f32;
        let cx0 = (tx0 - pad).max(0.0) as u32;
        let cy0 = (ty0 - pad).max(0.0) as u32;
        let cx1 = (tx1 + pad).min(img_w as f32) as u32;
        let cy1 = (ty1 + pad).min(img_h as f32) as u32;
        if cx1 <= cx0 + 20 || cy1 <= cy0 + 20 {
            continue;
        }
        let crop_w = cx1 - cx0;
        let crop_h = cy1 - cy0;
        let cropped = dyn_img.crop_imm(cx0, cy0, crop_w, crop_h).to_rgb8();
        let Ok(struct_dets) = fdai_table_vision::recognize_table_structure_rgb(
            cropped.as_raw(),
            crop_w as usize,
            crop_h as usize,
            0.60,
        ) else {
            continue;
        };

        let mut rows: Vec<(f64, f64, bool)> = Vec::new();
        let mut cols: Vec<(f64, f64)> = Vec::new();
        let mut header_y_max = f64::NEG_INFINITY;

        for sd in &struct_dets {
            let gy0 = (f64::from(cy0) + f64::from(sd.box_xyxy[1])) / h_f;
            let gy1 = (f64::from(cy0) + f64::from(sd.box_xyxy[3])) / h_f;
            let gx0 = (f64::from(cx0) + f64::from(sd.box_xyxy[0])) / w_f;
            let gx1 = (f64::from(cx0) + f64::from(sd.box_xyxy[2])) / w_f;
            match sd.label.as_str() {
                "table row" => rows.push((gy0, gy1, false)),
                "table column" => cols.push((gx0, gx1)),
                "table column header" => header_y_max = header_y_max.max(gy1),
                _ => {}
            }
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        cols.sort_by(|a, b| a.0.total_cmp(&b.0));
        if rows.len() < 2 || cols.len() < 2 {
            continue;
        }
        for r in &mut rows {
            if (r.0 + r.1) * 0.5 <= header_y_max {
                r.2 = true;
            }
        }

        let mut cells = Vec::new();
        let mut non_empty = 0usize;
        for (ri, &(ry0, ry1, is_hdr)) in rows.iter().enumerate() {
            for (ci, &(col_x0, col_x1)) in cols.iter().enumerate() {
                let mut cell_texts: Vec<&str> = Vec::new();
                if let Some(words) = ocr_words {
                    let mut matched: Vec<&NormWordToken> = words
                        .iter()
                        .filter(|w| {
                            w.cx >= col_x0 - 0.008
                                && w.cx <= col_x1 + 0.008
                                && w.cy >= ry0 - 0.006
                                && w.cy <= ry1 + 0.006
                        })
                        .collect();
                    matched.sort_by(|a, b| a.cx.total_cmp(&b.cx));
                    for w in matched {
                        cell_texts.push(w.text.as_str());
                    }
                } else {
                    for blk in &page.blocks {
                        let bx = (blk.bbox.norm_x0 + blk.bbox.norm_x1) * 0.5;
                        let by = (blk.bbox.norm_y0 + blk.bbox.norm_y1) * 0.5;
                        if bx >= col_x0 - 0.01
                            && bx <= col_x1 + 0.01
                            && by >= ry0 - 0.008
                            && by <= ry1 + 0.008
                        {
                            cell_texts.push(blk.text.as_str());
                        }
                    }
                }
                let joined = cell_texts.join(" ").trim().to_string();
                let ctype = classify_cell_type(&joined);
                if !joined.is_empty() {
                    non_empty += 1;
                }
                cells.push(ExtractedTableCell {
                    row_index: ri,
                    column_index: ci,
                    row_span: 1,
                    col_span: 1,
                    is_header: is_hdr || ri == 0,
                    text: joined,
                    cell_type: ctype,
                    bbox: BoundingBox::from_top_left_pixels(
                        col_x0 * w_f,
                        ry0 * h_f,
                        col_x1 * w_f,
                        ry1 * h_f,
                        w_f,
                        h_f,
                    ),
                });
            }
        }

        let fill_ratio = round4(
            (non_empty as f64 / (rows.len() * cols.len()).max(1) as f64).clamp(0.0, 1.0),
        );
        let conf = round4(f64::from(det.score).clamp(0.0, 0.99));
        recovered.push(ExtractedTable {
            id: format!("p{}-vt{}", page.page_number, ti + 1),
            page: page.page_number,
            row_count: rows.len(),
            column_count: cols.len(),
            fill_ratio,
            ruling_support: 0,
            alignment_homogeneity: 0.95,
            confidence: conf,
            needs_review: conf < 0.78 || fill_ratio < 0.45,
            bbox: BoundingBox::from_top_left_pixels(
                f64::from(tx0),
                f64::from(ty0),
                f64::from(tx1),
                f64::from(ty1),
                w_f,
                h_f,
            ),
            cells,
        });
    }

    recovered
}

/// Run a structured benchmark across `local_rust`, `azure_doc_intel`, or `compare` modes.
#[must_use]
pub fn run_ocr_benchmark(
    filename: &str,
    media_type: &str,
    content: &[u8],
    mode: &str,
    options: &HybridExtractOptions,
) -> OcrBenchmarkReport {
    let normalized_mode = match mode.trim().to_ascii_lowercase().as_str() {
        "azure_doc_intel" => "azure_doc_intel",
        "compare" => "compare",
        _ => PROVIDER_LOCAL_RUST,
    };

    let mut providers = Vec::new();
    let run_local = normalized_mode == PROVIDER_LOCAL_RUST || normalized_mode == "compare";
    let run_azure = normalized_mode == "azure_doc_intel" || normalized_mode == "compare";

    if run_local {
        let probe = probe_local_rust_ocr_cached();
        match run_hybrid_document_extract(content, media_type, options) {
            Ok(result) => {
                providers.push(ProviderBenchmarkEntry {
                    provider: String::from(PROVIDER_LOCAL_RUST),
                    status: String::from("measured"),
                    engine: result.engine.clone(),
                    available: true,
                    reason: None,
                    result: Some(result),
                });
            }
            Err(err) => {
                providers.push(ProviderBenchmarkEntry {
                    provider: String::from(PROVIDER_LOCAL_RUST),
                    status: String::from("failed"),
                    engine: probe.engine,
                    available: probe.available,
                    reason: Some(err.to_string()),
                    result: None,
                });
            }
        }
    }

    if run_azure {
        let endpoint = fdai_contracts::runtime_settings::var("FDAI_AZURE_DOC_INTEL_ENDPOINT")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let (status, available, reason) = if endpoint.is_some() {
            (
                String::from("requires_live_approval"),
                true,
                Some(String::from(
                    "Azure Document Intelligence endpoint is configured; live external call requires explicit cloud execution approval.",
                )),
            )
        } else {
            (
                String::from("not_configured"),
                false,
                Some(String::from(
                    "Azure Document Intelligence resource is not provisioned (FDAI_AZURE_DOC_INTEL_ENDPOINT is unset). Switch provider via protected plan approval to enable comparison.",
                )),
            )
        };
        providers.push(ProviderBenchmarkEntry {
            provider: String::from("azure_doc_intel"),
            status,
            engine: String::from("azure-document-intelligence-2024-11-30"),
            available,
            reason,
            result: None,
        });
    }

    OcrBenchmarkReport {
        schema_version: String::from("fdai.ocr_benchmark.v1"),
        filename: filename.to_string(),
        media_type: media_type.to_string(),
        payload_bytes: content.len(),
        mode: normalized_mode.to_string(),
        languages: options.languages.clone(),
        pdf_dpi: options.pdf_dpi,
        max_pages: options.max_pages,
        primary_provider: if normalized_mode == "azure_doc_intel" {
            String::from("azure_doc_intel")
        } else {
            String::from(PROVIDER_LOCAL_RUST)
        },
        table_vision_used: options.use_visual_table_model
            && fdai_table_vision::probe_table_vision_readiness().detection_available,
        providers,
    }
}

fn canonical_image_mime(content: &[u8], declared: &str) -> &'static str {
    if content.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if content.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if content.starts_with(b"II*\0") || content.starts_with(b"MM\0*") {
        "image/tiff"
    } else if declared.trim().eq_ignore_ascii_case("image/jpeg") {
        "image/jpeg"
    } else {
        "image/png"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_benchmark_runs_with_real_bboxes_and_pdf_preview() {
        for sample_id in [
            "ko-en-runbook-pdf",
            "structured-table-pdf",
            "scanned-image-png",
        ] {
            let Some((fname, mime, bytes)) =
                fdai_pdf_extract::samples::build_benchmark_sample_bytes(sample_id)
            else {
                assert!(false, "missing sample {sample_id}");
                return;
            };
            let report = run_ocr_benchmark(
                &fname,
                &mime,
                &bytes,
                "compare",
                &HybridExtractOptions::default(),
            );
            assert_eq!(report.providers.len(), 2);
            let local = &report.providers[0];
            assert_eq!(local.provider, PROVIDER_LOCAL_RUST);
            if sample_id != "scanned-image-png" || local.available {
                assert_eq!(
                    local.status, "measured",
                    "sample={sample_id} reason={:?}",
                    local.reason
                );
                if let Some(doc) = &local.result {
                    assert!(!doc.pages.is_empty());
                    if sample_id == "scanned-image-png" {
                        assert!(doc.pages[0]
                            .blocks
                            .iter()
                            .any(|b| b.bbox.norm_x1 < 0.90 && b.bbox.norm_x0 > 0.02));
                    }
                }
            }
        }
    }
}
