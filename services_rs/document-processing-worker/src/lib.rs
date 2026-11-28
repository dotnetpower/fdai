pub mod migrated;
pub mod sse_guard;
pub mod strangler_oracle;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("document-processing-worker"),
        entrypoint: String::from("fdai-document-processing-worker"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
}

const MAX_OCR_HTTP_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    use fdai_http_runtime::axum::http::StatusCode;
    use fdai_http_runtime::axum::routing::{get, post};
    use fdai_http_runtime::axum::Json;
    use fdai_http_runtime::base64::Engine as _;
    use fdai_http_runtime::serde_json::{json, Value};

    fdai_http_runtime::axum::Router::new()
        .route(
            "/migrated/routes",
            get(|| async {
                let r = build_service_http_router();
                let routes: Vec<Value> = r
                    .routes
                    .iter()
                    .map(|(p, ms)| json!({"path": p, "methods": ms}))
                    .collect();
                Json(json!({
                    "bindings": r.total_method_bindings(),
                    "routes": routes
                }))
            }),
        )
        .route(
            "/ocr/readiness",
            get(|| async {
                let report = tokio::task::spawn_blocking(|| {
                    fdai_http_runtime::local_ocr::probe_local_rust_ocr(
                        &fdai_http_runtime::local_ocr::LocalOcrConfig::default(),
                    )
                })
                .await
                .unwrap_or_default();
                let status = if report.available {
                    StatusCode::OK
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                };
                (status, Json(json!(report)))
            }),
        )
        .route(
            "/ocr/extract",
            post(|Json(body): Json<Value>| async move {
                let media_type = body
                    .get("media_type")
                    .and_then(Value::as_str)
                    .unwrap_or("application/pdf")
                    .trim()
                    .to_string();
                let Some(encoded) = body.get("content_base64").and_then(Value::as_str) else {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({
                            "error": "missing_content_base64",
                            "message": "content_base64 field is required"
                        })),
                    );
                };
                let Ok(bytes) = fdai_http_runtime::base64::engine::general_purpose::STANDARD
                    .decode(encoded.trim())
                else {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({
                            "error": "invalid_base64",
                            "message": "content_base64 must be valid base64"
                        })),
                    );
                };
                if bytes.is_empty() || bytes.len() > MAX_OCR_HTTP_PAYLOAD_BYTES {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({
                            "error": "payload_out_of_bounds",
                            "message": "OCR payload must be between 1 byte and 16 MiB"
                        })),
                    );
                }
                let mut config = fdai_http_runtime::local_ocr::LocalOcrConfig::default();
                if let Some(langs) = body.get("languages").and_then(Value::as_str) {
                    let trimmed = langs.trim();
                    if !trimmed.is_empty() {
                        config.languages = String::from(trimmed);
                    }
                }
                if let Err(err) = config.validate() {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({
                            "error": "invalid_ocr_config",
                            "message": err
                        })),
                    );
                }
                let started = std::time::Instant::now();
                let result = tokio::task::spawn_blocking(move || {
                    fdai_http_runtime::local_ocr::run_local_ocr_isolated(
                        &bytes,
                        &media_type,
                        &config,
                    )
                })
                .await;
                match result {
                    Ok(Ok(lines)) => {
                        let char_count: usize =
                            lines.iter().map(|l| l.text.chars().count()).sum();
                        let elapsed_ms =
                            u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                        (
                            StatusCode::OK,
                            Json(json!({
                                "provider": fdai_http_runtime::local_ocr::PROVIDER_LOCAL_RUST,
                                "engine": fdai_http_runtime::local_ocr::ENGINE_RUST_TESSERACT,
                                "line_count": lines.len(),
                                "char_count": char_count,
                                "elapsed_ms": elapsed_ms,
                                "lines": lines
                            })),
                        )
                    }
                    Ok(Err(err)) => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(json!({
                            "error": "ocr_extraction_failed",
                            "message": err
                        })),
                    ),
                    Err(_) => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({
                            "error": "ocr_worker_task_failed",
                            "message": "local Rust OCR worker task failed"
                        })),
                    ),
                }
            }),
        )
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("document-processing-worker") }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    #[test]
    fn descriptor_and_sse_drop_cancellation_safety_hold() {
        assert_eq!(build_service_descriptor().validate(), Ok(()));
        let _ = build_service_http_router();
        let leases = Arc::new(AtomicUsize::new(0));
        { let _g = sse_guard::SseLeaseDropGuard::acquire(Arc::clone(&leases)); assert_eq!(leases.load(Ordering::SeqCst), 1); }
        assert_eq!(leases.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn local_rust_ocr_adapter_probes_and_extracts() {
        let adapter = migrated::adapters::local_ocr::LocalRustOcr::default();
        let configured = adapter.readiness();
        assert!(configured.contains("local_rust"));
        let live = adapter.probe_readiness().await;
        assert!(live.contains("local_rust"));
        assert!(live.contains("rust-tesseract"));

        let parsed: fdai_http_runtime::serde_json::Value =
            fdai_http_runtime::serde_json::from_str(&live).unwrap_or_default();
        if parsed.get("available").and_then(|v| v.as_bool()) == Some(true)
            && parsed.get("pdf_rasterizer").and_then(|v| v.as_str()).is_some()
        {
            let stream = "BT /F1 28 Tf 48 140 Td (FDAI WORKER RUST OCR OK) Tj ET\n";
            let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
            let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
            let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 640 220] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n";
            let obj4 = format!(
                "4 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
                stream.len(),
                stream
            );
            let obj5 = "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n";
            let mut pdf = Vec::from(b"%PDF-1.4\n".as_slice());
            let mut offsets = Vec::new();
            for obj in [obj1, obj2, obj3, &obj4, obj5] {
                offsets.push(pdf.len());
                pdf.extend_from_slice(obj.as_bytes());
            }
            let xref_offset = pdf.len();
            pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
            for off in offsets {
                pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
            }
            pdf.extend_from_slice(
                format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n")
                    .as_bytes(),
            );
            let extracted = adapter
                .extract(String::from("application/pdf"), pdf)
                .await;
            assert!(extracted.is_ok(), "worker Rust OCR failed: {extracted:?}");
            if let Ok(lines) = extracted {
                let joined = lines.join(" ");
                assert!(
                    joined.contains("FDAI") && joined.contains("RUST") && joined.contains("OCR"),
                    "unexpected OCR output: {joined}"
                );
            }
        }
    }
}
