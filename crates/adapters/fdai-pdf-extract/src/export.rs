// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Structured document result and Azure Document Intelligence-compatible export contracts.

use serde::{Deserialize, Serialize};

/// Normalized page-coordinate bounding box in `[0.0, 1.0]` relative to page width/height
/// alongside original PDF point coordinates.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub norm_x0: f64,
    pub norm_y0: f64,
    pub norm_x1: f64,
    pub norm_y1: f64,
}

impl BoundingBox {
    #[must_use]
    pub fn from_page_points(x0: f64, y0: f64, x1: f64, y1: f64, page_w: f64, page_h: f64) -> Self {
        let pw = page_w.max(1.0);
        let ph = page_h.max(1.0);
        // PDF origin is bottom-left; normalize into top-left display coordinates for browser overlays.
        let nx0 = (x0.min(x1) / pw).clamp(0.0, 1.0);
        let nx1 = (x0.max(x1) / pw).clamp(0.0, 1.0);
        let ny0 = (1.0 - (y0.max(y1) / ph)).clamp(0.0, 1.0);
        let ny1 = (1.0 - (y0.min(y1) / ph)).clamp(0.0, 1.0);
        Self {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
            norm_x0: round4(nx0),
            norm_y0: round4(ny0),
            norm_x1: round4(nx1),
            norm_y1: round4(ny1),
        }
    }

    #[must_use]
    pub fn from_top_left_pixels(
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        img_w: f64,
        img_h: f64,
    ) -> Self {
        let iw = img_w.max(1.0);
        let ih = img_h.max(1.0);
        Self {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
            norm_x0: round4((x0.min(x1) / iw).clamp(0.0, 1.0)),
            norm_y0: round4((y0.min(y1) / ih).clamp(0.0, 1.0)),
            norm_x1: round4((x0.max(x1) / iw).clamp(0.0, 1.0)),
            norm_y1: round4((y0.max(y1) / ih).clamp(0.0, 1.0)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageExtractionRoute {
    NativeText,
    OcrFallback,
    AzureDocIntel,
    Abstained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellType {
    Empty,
    CountPercent,
    Percent,
    Interval,
    Number,
    Text,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtractedBlock {
    pub id: String,
    pub page: usize,
    pub kind: String,
    pub text: String,
    pub bbox: BoundingBox,
    pub source_route: PageExtractionRoute,
    pub confidence: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtractedTableCell {
    pub row_index: usize,
    pub column_index: usize,
    #[serde(default = "default_span_one")]
    pub row_span: usize,
    #[serde(default = "default_span_one")]
    pub col_span: usize,
    pub is_header: bool,
    pub text: String,
    pub cell_type: CellType,
    pub bbox: BoundingBox,
}

fn default_span_one() -> usize {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtractedTable {
    pub id: String,
    pub page: usize,
    pub row_count: usize,
    pub column_count: usize,
    pub fill_ratio: f64,
    pub ruling_support: usize,
    pub alignment_homogeneity: f64,
    pub confidence: f64,
    pub needs_review: bool,
    pub bbox: BoundingBox,
    pub cells: Vec<ExtractedTableCell>,
}

impl ExtractedTable {
    #[must_use]
    pub fn to_markdown(&self) -> String {
        if self.row_count == 0 || self.column_count == 0 {
            return String::new();
        }
        let mut grid = vec![vec![String::new(); self.column_count]; self.row_count];
        for cell in &self.cells {
            if let Some(row) = grid.get_mut(cell.row_index) {
                if let Some(slot) = row.get_mut(cell.column_index) {
                    *slot = cell.text.replace('|', "\\|").replace('\n', " ");
                }
            }
        }
        let mut out = String::new();
        for (ri, row) in grid.iter().enumerate() {
            out.push('|');
            for col in row {
                out.push(' ');
                out.push_str(col);
                out.push_str(" |");
            }
            out.push('\n');
            if ri == 0 {
                out.push('|');
                for _ in 0..self.column_count {
                    out.push_str(" --- |");
                }
                out.push('\n');
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewFlag {
    pub id: String,
    pub page: usize,
    pub code: String,
    pub severity: String,
    pub message: String,
    pub bbox: Option<BoundingBox>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StructuredPage {
    pub page_number: usize,
    pub width: f64,
    pub height: f64,
    pub column_count: usize,
    pub route: PageExtractionRoute,
    pub line_count: usize,
    pub char_count: usize,
    pub unknown_glyph_ratio: f64,
    pub hangul_ratio: f64,
    pub latin_ratio: f64,
    pub numeric_ratio: f64,
    pub reading_order_score: f64,
    pub needs_ocr_fallback: bool,
    pub elapsed_ms: u64,
    pub preview_data_url: Option<String>,
    pub text: String,
    pub blocks: Vec<ExtractedBlock>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExtractionMetrics {
    pub total_elapsed_ms: u64,
    pub per_page_ms: f64,
    pub pages_processed: usize,
    pub native_pages: usize,
    pub ocr_fallback_pages: usize,
    pub abstained_pages: usize,
    pub line_count: usize,
    pub char_count: usize,
    pub table_count: usize,
    pub review_flag_count: usize,
    pub hangul_ratio: f64,
    pub latin_ratio: f64,
    pub numeric_ratio: f64,
    pub unknown_glyph_ratio: f64,
    pub avg_confidence: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StructuredDocumentResult {
    pub schema_version: String,
    pub provider: String,
    pub engine: String,
    pub pdf_version: Option<String>,
    pub encrypted: bool,
    pub unsupported_filters: Vec<String>,
    pub metrics: ExtractionMetrics,
    pub markdown: String,
    pub pages: Vec<StructuredPage>,
    pub tables: Vec<ExtractedTable>,
    pub review_flags: Vec<ReviewFlag>,
    pub azure_compat: AzureAnalyzeResultCompat,
}

/// Azure Document Intelligence `analyzeResult`-compatible projection so switching
/// between `local_rust` and `azure_doc_intel` preserves downstream RAG/ontology schemas.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureAnalyzeResultCompat {
    pub api_version: String,
    pub model_id: String,
    pub content_format: String,
    pub content: String,
    pub pages: Vec<AzureCompatPage>,
    pub paragraphs: Vec<AzureCompatParagraph>,
    pub tables: Vec<AzureCompatTable>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureCompatPage {
    pub page_number: usize,
    pub width: f64,
    pub height: f64,
    pub unit: String,
    pub line_count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureCompatParagraph {
    pub role: String,
    pub content: String,
    pub page_number: usize,
    pub polygon: [f64; 8],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureCompatTable {
    pub row_count: usize,
    pub column_count: usize,
    pub page_number: usize,
    pub cells: Vec<AzureCompatTableCell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureCompatTableCell {
    pub kind: String,
    pub row_index: usize,
    pub column_index: usize,
    pub content: String,
}

#[must_use]
pub fn build_azure_compat(
    model_id: &str,
    markdown: &str,
    pages: &[StructuredPage],
    tables: &[ExtractedTable],
) -> AzureAnalyzeResultCompat {
    let az_pages = pages
        .iter()
        .map(|p| AzureCompatPage {
            page_number: p.page_number,
            width: p.width,
            height: p.height,
            unit: String::from("point"),
            line_count: p.line_count,
        })
        .collect();

    let mut paragraphs = Vec::new();
    for p in pages {
        for blk in &p.blocks {
            paragraphs.push(AzureCompatParagraph {
                role: blk.kind.clone(),
                content: blk.text.clone(),
                page_number: p.page_number,
                polygon: [
                    blk.bbox.x0,
                    blk.bbox.y0,
                    blk.bbox.x1,
                    blk.bbox.y0,
                    blk.bbox.x1,
                    blk.bbox.y1,
                    blk.bbox.x0,
                    blk.bbox.y1,
                ],
            });
        }
    }

    let az_tables = tables
        .iter()
        .map(|t| AzureCompatTable {
            row_count: t.row_count,
            column_count: t.column_count,
            page_number: t.page,
            cells: t
                .cells
                .iter()
                .map(|c| AzureCompatTableCell {
                    kind: if c.is_header {
                        String::from("columnHeader")
                    } else {
                        String::from("content")
                    },
                    row_index: c.row_index,
                    column_index: c.column_index,
                    content: c.text.clone(),
                })
                .collect(),
        })
        .collect();

    AzureAnalyzeResultCompat {
        api_version: String::from("2024-11-30"),
        model_id: model_id.to_string(),
        content_format: String::from("markdown"),
        content: markdown.to_string(),
        pages: az_pages,
        paragraphs,
        tables: az_tables,
    }
}

#[must_use]
pub fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
