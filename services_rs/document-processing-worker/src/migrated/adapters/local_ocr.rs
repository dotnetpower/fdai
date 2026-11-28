//! Pure-Rust local Korean + English OCR adapter for `document-processing-worker`.
//!
//! Delegates to `fdai_http_runtime::local_ocr` (zero Python runtime).

pub use fdai_http_runtime::local_ocr::{
    LocalOcrConfig, LocalOcrLine, LocalOcrReadiness, DEFAULT_LANGUAGES, DEFAULT_MAX_OUTPUT_BYTES,
    DEFAULT_MEMORY_BYTES, ENGINE_RUST_TESSERACT, PROVIDER_LOCAL_RUST,
};

#[derive(Clone, Debug, PartialEq)]
pub struct LocalKoreanOcr {
    pub initialized: bool,
    pub config: LocalOcrConfig,
}

/// Canonical Pure-Rust alias for `LocalKoreanOcr`.
pub type LocalRustOcr = LocalKoreanOcr;

impl Default for LocalKoreanOcr {
    fn default() -> Self {
        Self {
            initialized: true,
            config: LocalOcrConfig::default(),
        }
    }
}

impl LocalKoreanOcr {
    #[must_use]
    pub fn new(config: LocalOcrConfig) -> Self {
        Self {
            initialized: true,
            config,
        }
    }

    #[must_use]
    pub fn readiness(&self) -> String {
        if !self.initialized {
            return String::new();
        }
        fdai_http_runtime::serde_json::json!({
            "adapter": "local-rust-ocr",
            "provider": PROVIDER_LOCAL_RUST,
            "engine": ENGINE_RUST_TESSERACT,
            "languages": self.config.languages,
            "status": "configured"
        })
        .to_string()
    }

    pub async fn probe_readiness(&self) -> String {
        if !self.initialized {
            return String::new();
        }
        let cfg = self.config.clone();
        let report = tokio::task::spawn_blocking(move || {
            fdai_http_runtime::local_ocr::probe_local_rust_ocr(&cfg)
        })
        .await
        .unwrap_or_else(|_| LocalOcrReadiness {
            provider: String::from(PROVIDER_LOCAL_RUST),
            engine: String::from(ENGINE_RUST_TESSERACT),
            available: false,
            reason: Some(String::from("probe_task_failed")),
            ..LocalOcrReadiness::default()
        });
        fdai_http_runtime::serde_json::to_string(&report).unwrap_or_default()
    }

    pub async fn extract(
        &self,
        media_type: String,
        content: Vec<u8>,
    ) -> Result<Vec<String>, &'static str> {
        if !self.initialized {
            return Err("component_not_initialized");
        }
        let cfg = self.config.clone();
        let lines = tokio::task::spawn_blocking(move || {
            fdai_http_runtime::local_ocr::run_local_ocr_isolated(&content, &media_type, &cfg)
        })
        .await
        .map_err(|_| "local OCR worker task failed")??;
        Ok(lines
            .into_iter()
            .filter_map(|line| {
                let text = fdai_http_runtime::local_ocr::normalize_text(&line.text);
                if text.is_empty() {
                    None
                } else {
                    Some(format!("page:{}:line:{} {text}", line.page, line.line))
                }
            })
            .collect())
    }
}

pub fn run_local_ocr_isolated(
    content: Vec<u8>,
    media_type: String,
    config: LocalOcrConfig,
) -> Result<Vec<LocalOcrLine>, &'static str> {
    fdai_http_runtime::local_ocr::run_local_ocr_isolated(&content, &media_type, &config)
}

pub fn ocr_worker(connection: String, config: LocalOcrConfig) -> Result<(), &'static str> {
    if connection.is_empty() {
        return Err("missing_required_input");
    }
    config.validate()
}

pub fn extract_sync(
    content: Vec<u8>,
    media_type: String,
    config: LocalOcrConfig,
) -> Result<Vec<LocalOcrLine>, &'static str> {
    fdai_http_runtime::local_ocr::run_local_ocr_isolated(&content, &media_type, &config)
}

pub fn validate_image(image: String, config: LocalOcrConfig) -> Result<(), &'static str> {
    if image.is_empty() {
        return Err("missing_required_input");
    }
    let bytes = std::fs::read(&image).map_err(|_| "failed to read image file")?;
    let _ = fdai_http_runtime::local_ocr::validate_image_bytes(&bytes, &config)?;
    Ok(())
}

#[must_use]
pub fn available_languages() -> std::collections::BTreeSet<String> {
    fdai_http_runtime::local_ocr::available_languages()
}

#[must_use]
pub fn normalize_text(value: String) -> String {
    fdai_http_runtime::local_ocr::normalize_text(&value)
}

pub fn exchange_payload(
    _connection: String,
    _content: Vec<u8>,
    _media_type: String,
    _maximum: i64,
    _result: String,
) {
}

pub fn apply_resource_limits(_config: LocalOcrConfig) {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

pub fn stop(_process: String) {}

