// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Document OCR performance benchmark endpoints under Settings > Integrations.
//!
//! Strictly non-persistent (`persisted: false`) and read-only (`execution_authority: false`),
//! enforcing bounded payload size (<= 16 MiB), RAII temp cleanup, and zero document-text logging.

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::hybrid_ocr::{run_ocr_benchmark, HybridExtractOptions};
use fdai_http_runtime::local_ocr::{probe_local_rust_ocr_cached, LocalOcrConfig};
use serde::Deserialize;
use serde_json::json;

use super::part1_diagnostic_http_client::settings_json_response;
use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use crate::AppState;

const MAX_BENCHMARK_UPLOAD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct OcrBenchmarkRequest {
    #[serde(default)]
    pub(super) sample_id: Option<String>,
    #[serde(default)]
    pub(super) filename: Option<String>,
    #[serde(default)]
    pub(super) media_type: Option<String>,
    #[serde(default)]
    pub(super) content_base64: Option<String>,
    #[serde(default)]
    pub(super) mode: Option<String>,
    #[serde(default)]
    pub(super) languages: Option<String>,
    #[serde(default)]
    pub(super) pdf_dpi: Option<i64>,
    #[serde(default)]
    pub(super) max_pages: Option<usize>,
    #[serde(default)]
    pub(super) force_ocr: Option<bool>,
    #[serde(default)]
    pub(super) use_visual_table_model: Option<bool>,
}

pub(super) async fn api_settings_integrations_ocr_samples() -> Response {
    let samples = fdai_pdf_extract::samples::list_benchmark_samples();
    let probe = tokio::task::spawn_blocking(probe_local_rust_ocr_cached)
        .await
        .unwrap_or_default();
    let table_vision = fdai_http_runtime::fdai_table_vision::probe_table_vision_readiness();
    let azure_configured = fdai_contracts::runtime_settings::var("FDAI_AZURE_DOC_INTEL_ENDPOINT")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "local-rust-ocr",
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_state": "measured",
            "execution_authority": false,
            "persisted": false,
            "secrets_exposed": false,
            "local_ocr": probe,
            "table_vision": table_vision,
            "azure_doc_intel_configured": azure_configured,
            "max_upload_bytes": MAX_BENCHMARK_UPLOAD_BYTES,
            "samples": samples
        }),
    )
}

pub(super) async fn api_settings_integrations_ocr_benchmark(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<OcrBenchmarkRequest>,
) -> Response {
    // Rasterizing and recognizing a 16 MiB document is expensive, so a read-only role cannot start it.
    if let Err((status, code)) = verify_mutation_auth(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return settings_json_response(
            status,
            json!({ "error": code, "execution_authority": false, "persisted": false }),
        );
    }
    let (filename, media_type, bytes) = if let Some(sid) = req
        .sample_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match fdai_pdf_extract::samples::build_benchmark_sample_bytes(sid) {
            Some((fname, mime, raw_bytes)) => {
                // For scanned-image-png, prefer rasterizing the real Helvetica SLO PDF into a crisp
                // high-resolution scanned PNG when Ghostscript/pdftoppm is available, so OCR accuracy
                // and exact pixel bbox overlay are benchmarked on real typography rather than 5x7 blocks.
                if sid == "scanned-image-png" {
                    let pdf = fdai_pdf_extract::samples::build_structured_table_pdf();
                    if let Ok(rendered) =
                        fdai_http_runtime::local_ocr_boxed::render_pdf_pages_to_pngs(&pdf, 200, 1)
                    {
                        if let Some((_, _, _, png_bytes)) = rendered.into_iter().next() {
                            (fname, mime, png_bytes)
                        } else {
                            (fname, mime, raw_bytes)
                        }
                    } else {
                        (fname, mime, raw_bytes)
                    }
                } else {
                    (fname, mime, raw_bytes)
                }
            }
            None => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "unknown_sample_id",
                        "message": "sample_id must be one of: ko-en-runbook-pdf, structured-table-pdf, scanned-image-png"
                    }),
                );
            }
        }
    } else {
        let Some(raw_b64) = req
            .content_base64
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "missing_document_input",
                    "message": "Provide either sample_id or content_base64."
                }),
            );
        };
        let stripped = raw_b64
            .split_once(";base64,")
            .map_or(raw_b64, |(_, tail)| tail);
        let Ok(decoded) = fdai_http_runtime::base64::engine::general_purpose::STANDARD
            .decode(stripped.trim())
        else {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_base64",
                    "message": "content_base64 must be valid standard base64."
                }),
            );
        };
        if decoded.is_empty() || decoded.len() > MAX_BENCHMARK_UPLOAD_BYTES {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "payload_out_of_bounds",
                    "message": "Document payload must be between 1 byte and 16 MiB."
                }),
            );
        }
        let clean_name = req
            .filename
            .as_deref()
            .unwrap_or("uploaded-document.pdf")
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("uploaded-document.pdf")
            .trim()
            .to_string();
        if clean_name.is_empty()
            || clean_name.len() > 200
            || clean_name.contains("..")
            || clean_name.chars().any(char::is_control)
        {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_filename",
                    "message": "Filename must not contain path traversal or control characters."
                }),
            );
        }
        let inferred_mime = infer_media_type(&clean_name, req.media_type.as_deref(), &decoded);
        if !matches!(
            inferred_mime.as_str(),
            "application/pdf" | "image/png" | "image/jpeg" | "image/tiff" | "image/bmp"
        ) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "unsupported_media_type",
                    "message": "Supported formats are PDF, PNG, JPEG, TIFF, and BMP."
                }),
            );
        }
        (clean_name, inferred_mime, decoded)
    };

    let languages = req
        .languages
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("kor+eng")
        .to_string();
    let pdf_dpi = req.pdf_dpi.unwrap_or(200).clamp(72, 300);
    let max_pages = req.max_pages.unwrap_or(5).clamp(1, 20);
    let force_ocr = req.force_ocr.unwrap_or(false);
    let use_visual_table_model = req.use_visual_table_model.unwrap_or(false);
    let mode = req
        .mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("compare")
        .to_string();

    let mut cfg_check = LocalOcrConfig::default();
    cfg_check.languages = languages.clone();
    cfg_check.pdf_dpi = pdf_dpi;
    cfg_check.max_pages = i64::try_from(max_pages).unwrap_or(5);
    if let Err(err) = cfg_check.validate() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_ocr_options",
                "message": err
            }),
        );
    }

    let opts = HybridExtractOptions {
        languages,
        pdf_dpi,
        max_pages,
        force_ocr,
        include_preview: true,
        use_visual_table_model,
    };

    let report_res = tokio::task::spawn_blocking(move || {
        run_ocr_benchmark(&filename, &media_type, &bytes, &mode, &opts)
    })
    .await;

    match report_res {
        Ok(report) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "local-rust-ocr",
                "domain": "settings",
                "panel": "settings-integrations",
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": false,
                "secrets_exposed": false,
                "report": report
            }),
        ),
        Err(_) => settings_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "error": "ocr_benchmark_worker_failed",
                "message": "Document OCR benchmark task terminated unexpectedly."
            }),
        ),
    }
}

fn infer_media_type(filename: &str, declared: Option<&str>, bytes: &[u8]) -> String {
    if bytes.starts_with(b"%PDF-") {
        return String::from("application/pdf");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return String::from("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return String::from("image/jpeg");
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return String::from("image/tiff");
    }
    if bytes.starts_with(b"BM") {
        return String::from("image/bmp");
    }
    if let Some(d) = declared.map(str::trim).filter(|s| !s.is_empty()) {
        return d.to_ascii_lowercase();
    }
    let low = filename.to_ascii_lowercase();
    if low.ends_with(".pdf") {
        String::from("application/pdf")
    } else if low.ends_with(".png") {
        String::from("image/png")
    } else if low.ends_with(".jpg") || low.ends_with(".jpeg") {
        String::from("image/jpeg")
    } else if low.ends_with(".tif") || low.ends_with(".tiff") {
        String::from("image/tiff")
    } else if low.ends_with(".bmp") {
        String::from("image/bmp")
    } else {
        String::from("application/octet-stream")
    }
}
