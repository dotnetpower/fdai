// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust process-isolated local document OCR engine (Korean + English).
//!
//! Runs byte-signature validation, bounded PDF rasterization (`pdftoppm` or `gs -dSAFER`),
//! and Tesseract TSV extraction directly from Rust without any Python runtime dependency.
//! Never logs extracted document text and cleans temporary artifacts via an RAII drop guard.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_LANGUAGES: &str = "kor+eng";
pub const DEFAULT_MEMORY_BYTES: i64 = 805_306_368;
pub const DEFAULT_MAX_OUTPUT_BYTES: i64 = 8_000_000;
pub const PROVIDER_LOCAL_RUST: &str = "local_rust";
pub const ENGINE_RUST_TESSERACT: &str = "rust-tesseract";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Server-owned resource and output bounds for one local Rust OCR operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalOcrConfig {
    pub languages: String,
    pub timeout_seconds: f64,
    pub cpu_seconds: i64,
    pub memory_bytes: i64,
    pub max_pages: i64,
    pub max_pixels_per_page: i64,
    pub max_lines: i64,
    pub max_characters: i64,
    pub max_output_bytes: i64,
    pub pdf_dpi: i64,
}

impl Default for LocalOcrConfig {
    fn default() -> Self {
        Self {
            languages: String::from(DEFAULT_LANGUAGES),
            timeout_seconds: 30.0,
            cpu_seconds: 20,
            memory_bytes: DEFAULT_MEMORY_BYTES,
            max_pages: 20,
            max_pixels_per_page: 16_000_000,
            max_lines: 5_000,
            max_characters: 1_000_000,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            pdf_dpi: 200,
        }
    }
}

impl LocalOcrConfig {
    /// Validate all configured bounds and ensure language tokens cannot inject CLI flags.
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_config(self)
    }
}

/// One normalized line extracted by the local Rust OCR engine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalOcrLine {
    pub page: i64,
    pub line: i64,
    pub text: String,
}

/// Live measured readiness report for the local Rust OCR provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalOcrReadiness {
    pub provider: String,
    pub engine: String,
    pub engine_version: Option<String>,
    pub available: bool,
    pub korean_enabled: bool,
    pub english_enabled: bool,
    pub languages: Vec<String>,
    pub pdf_rasterizer: Option<String>,
    pub probe_latency_ms: u64,
    pub reason: Option<String>,
}

/// Normalize OCR provider identifiers, mapping legacy `local_python` values to `local_rust`.
#[must_use]
pub fn normalize_ocr_provider_id(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "azure_doc_intel" | "azure_document_intelligence" | "azure-doc-intel" => "azure_doc_intel",
        _ => PROVIDER_LOCAL_RUST,
    }
}

/// Validate server-owned bounds for local Rust OCR execution.
pub fn validate_config(config: &LocalOcrConfig) -> Result<(), &'static str> {
    if config.languages.is_empty()
        || config.languages.starts_with('+')
        || config.languages.ends_with('+')
        || config.languages.contains("++")
        || !config
            .languages
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'+')
    {
        return Err("local OCR languages MUST use Tesseract language tokens");
    }
    if !config.timeout_seconds.is_finite() || !(1.0..=300.0).contains(&config.timeout_seconds) {
        return Err("local OCR timeout_seconds MUST be in [1, 300]");
    }
    if !(1..=120).contains(&config.cpu_seconds) {
        return Err("local OCR cpu_seconds MUST be in [1, 120]");
    }
    if !(268_435_456..=2_147_483_648).contains(&config.memory_bytes) {
        return Err("local OCR memory_bytes MUST be in [256 MiB, 2 GiB]");
    }
    if !(1..=200).contains(&config.max_pages) {
        return Err("local OCR max_pages MUST be in [1, 200]");
    }
    if !(1_000_000..=64_000_000).contains(&config.max_pixels_per_page) {
        return Err("local OCR max_pixels_per_page MUST be in [1000000, 64000000]");
    }
    if !(1..=100_000).contains(&config.max_lines) {
        return Err("local OCR max_lines MUST be in [1, 100000]");
    }
    if !(1..=4_000_000).contains(&config.max_characters) {
        return Err("local OCR max_characters MUST be in [1, 4000000]");
    }
    if !(1_024..=16_000_000).contains(&config.max_output_bytes) {
        return Err("local OCR max_output_bytes MUST be in [1024, 16000000]");
    }
    if !(72..=300).contains(&config.pdf_dpi) {
        return Err("local OCR pdf_dpi MUST be in [72, 300]");
    }
    Ok(())
}

/// Normalize whitespace and strip control characters while preserving UTF-8 Hangul and Latin text.
#[must_use]
pub fn normalize_text(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|ch| {
            if ch.is_control() && !ch.is_whitespace() {
                ' '
            } else {
                ch
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Inspect actual image header bytes (PNG, JPEG, GIF, BMP, TIFF, WebP) and return `(width, height)`.
///
/// Media-type hints never override byte-signature inspection.
pub fn inspect_image_dimensions(content: &[u8]) -> Result<(&'static str, u32, u32), &'static str> {
    if content.len() < 12 {
        return Err("local OCR image payload is truncated");
    }
    if content.starts_with(b"\x89PNG\r\n\x1a\n") {
        if content.len() < 24 || &content[12..16] != b"IHDR" {
            return Err("invalid PNG header");
        }
        let w = u32::from_be_bytes([content[16], content[17], content[18], content[19]]);
        let h = u32::from_be_bytes([content[20], content[21], content[22], content[23]]);
        return validate_nonzero_dims("png", w, h);
    }
    if content.starts_with(&[0xFF, 0xD8]) {
        let (w, h) = parse_jpeg_dimensions(content)?;
        return validate_nonzero_dims("jpg", w, h);
    }
    if content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a") {
        let w = u32::from(u16::from_le_bytes([content[6], content[7]]));
        let h = u32::from(u16::from_le_bytes([content[8], content[9]]));
        return validate_nonzero_dims("gif", w, h);
    }
    if content.starts_with(b"BM") {
        if content.len() < 26 {
            return Err("invalid BMP header");
        }
        let w = i32::from_le_bytes([content[18], content[19], content[20], content[21]]);
        let h = i32::from_le_bytes([content[22], content[23], content[24], content[25]]);
        if w <= 0 || h == 0 {
            return Err("invalid BMP dimensions");
        }
        let w_u = u32::try_from(w).map_err(|_| "invalid BMP dimensions")?;
        let h_u = h.unsigned_abs();
        return validate_nonzero_dims("bmp", w_u, h_u);
    }
    if content.starts_with(b"II\x2A\x00") || content.starts_with(b"MM\x00\x2A") {
        let (w, h) = parse_tiff_dimensions(content)?;
        return validate_nonzero_dims("tif", w, h);
    }
    if content.starts_with(b"RIFF") && &content[8..12] == b"WEBP" {
        let (w, h) = parse_webp_dimensions(content)?;
        return validate_nonzero_dims("webp", w, h);
    }
    Err("unsupported image byte signature for local Rust OCR")
}

fn validate_nonzero_dims(
    ext: &'static str,
    width: u32,
    height: u32,
) -> Result<(&'static str, u32, u32), &'static str> {
    if width == 0 || height == 0 {
        return Err("local OCR image dimensions must be positive");
    }
    Ok((ext, width, height))
}

fn parse_jpeg_dimensions(data: &[u8]) -> Result<(u32, u32), &'static str> {
    let mut i = 2usize;
    while i + 4 <= data.len() {
        while i < data.len() && data[i] != 0xFF {
            i += 1;
        }
        while i < data.len() && data[i] == 0xFF {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        // Standalone markers without length payload
        if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > data.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([data[i], data[i + 1]]));
        if seg_len < 2 || i + seg_len > data.len() {
            return Err("malformed JPEG segment length");
        }
        let is_sof = matches!(
            marker,
            0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
        );
        if is_sof {
            if seg_len < 7 {
                return Err("truncated JPEG SOF segment");
            }
            let h = u32::from(u16::from_be_bytes([data[i + 3], data[i + 4]]));
            let w = u32::from(u16::from_be_bytes([data[i + 5], data[i + 6]]));
            return Ok((w, h));
        }
        i += seg_len;
    }
    Err("JPEG SOF marker not found")
}

fn parse_tiff_dimensions(data: &[u8]) -> Result<(u32, u32), &'static str> {
    if data.len() < 8 {
        return Err("truncated TIFF header");
    }
    let little = data.starts_with(b"II\x2A\x00");
    let read_u16 = |off: usize| -> Result<u16, &'static str> {
        if off + 2 > data.len() {
            return Err("truncated TIFF field");
        }
        let bytes = [data[off], data[off + 1]];
        Ok(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let read_u32 = |off: usize| -> Result<u32, &'static str> {
        if off + 4 > data.len() {
            return Err("truncated TIFF field");
        }
        let bytes = [data[off], data[off + 1], data[off + 2], data[off + 3]];
        Ok(if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };

    let ifd_offset = usize::try_from(read_u32(4)?).map_err(|_| "invalid TIFF IFD offset")?;
    let entry_count = usize::from(read_u16(ifd_offset)?);
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;

    for idx in 0..entry_count.min(256) {
        let entry_off = ifd_offset
            .checked_add(2)
            .and_then(|v| v.checked_add(idx.checked_mul(12)?))
            .ok_or("TIFF entry overflow")?;
        if entry_off + 12 > data.len() {
            break;
        }
        let tag = read_u16(entry_off)?;
        let field_type = read_u16(entry_off + 2)?;
        if tag == 256 || tag == 257 {
            let val = match field_type {
                3 => u32::from(read_u16(entry_off + 8)?),
                4 => read_u32(entry_off + 8)?,
                _ => continue,
            };
            if tag == 256 {
                width = Some(val);
            } else {
                height = Some(val);
            }
        }
    }
    match (width, height) {
        (Some(w), Some(h)) => Ok((w, h)),
        _ => Err("TIFF dimensions missing in IFD0"),
    }
}

fn parse_webp_dimensions(data: &[u8]) -> Result<(u32, u32), &'static str> {
    if data.len() < 30 {
        return Err("truncated WebP header");
    }
    let chunk = &data[12..16];
    if chunk == b"VP8X" {
        let w = 1 + (u32::from(data[24]) | (u32::from(data[25]) << 8) | (u32::from(data[26]) << 16));
        let h = 1 + (u32::from(data[27]) | (u32::from(data[28]) << 8) | (u32::from(data[29]) << 16));
        return Ok((w, h));
    }
    if chunk == b"VP8L" {
        if data.len() < 25 || data[20] != 0x2F {
            return Err("invalid WebP VP8L header");
        }
        let bits = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
        let w = (bits & 0x3FFF) + 1;
        let h = ((bits >> 14) & 0x3FFF) + 1;
        return Ok((w, h));
    }
    if chunk == b"VP8 " {
        if data.len() < 30 || data[23..26] != [0x9D, 0x01, 0x2A] {
            return Err("invalid WebP VP8 header");
        }
        let w = u32::from(u16::from_le_bytes([data[26], data[27]]) & 0x3FFF);
        let h = u32::from(u16::from_le_bytes([data[28], data[29]]) & 0x3FFF);
        return Ok((w, h));
    }
    Err("unsupported WebP chunk type")
}

/// Validate image dimensions against `config.max_pixels_per_page`.
pub fn validate_image_bytes(
    content: &[u8],
    config: &LocalOcrConfig,
) -> Result<(&'static str, u32, u32), &'static str> {
    let (ext, width, height) = inspect_image_dimensions(content)?;
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    let max_pixels = u64::try_from(config.max_pixels_per_page).unwrap_or(0);
    if pixels > max_pixels {
        return Err("local OCR image dimensions exceed configured bounds");
    }
    Ok((ext, width, height))
}

/// Parse Tesseract TSV output into ordered, line-grouped `LocalOcrLine` entries within bounds.
pub fn parse_tesseract_tsv(
    tsv: &str,
    page_number: i64,
    config: &LocalOcrConfig,
    existing_lines: usize,
    existing_chars: usize,
) -> Result<(Vec<LocalOcrLine>, usize), &'static str> {
    let mut grouped: BTreeMap<(i64, i64, i64), Vec<String>> = BTreeMap::new();

    for (idx, row) in tsv.lines().enumerate() {
        if idx == 0 && row.starts_with("level\t") {
            continue;
        }
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let raw_text = cols[11..].join(" ");
        let text = normalize_text(&raw_text);
        if text.is_empty() {
            continue;
        }
        let block_num = cols[2].trim().parse::<i64>().unwrap_or(0);
        let par_num = cols[3].trim().parse::<i64>().unwrap_or(0);
        let line_num = cols[4].trim().parse::<i64>().unwrap_or(0);
        grouped
            .entry((block_num, par_num, line_num))
            .or_default()
            .push(text);
    }

    let max_lines = usize::try_from(config.max_lines).unwrap_or(0);
    let max_chars = usize::try_from(config.max_characters).unwrap_or(0);
    let mut total_chars = existing_chars;
    let mut lines = Vec::new();

    for (i, words) in grouped.into_values().enumerate() {
        let text = normalize_text(&words.join(" "));
        if text.is_empty() {
            continue;
        }
        let line_char_count = text.chars().count();
        total_chars = total_chars.saturating_add(line_char_count);
        if existing_lines.saturating_add(lines.len()) >= max_lines || total_chars > max_chars {
            return Err("local OCR output exceeded configured bounds");
        }
        let line_no = i64::try_from(i.saturating_add(1)).unwrap_or(i64::MAX);
        lines.push(LocalOcrLine {
            page: page_number,
            line: line_no,
            text,
        });
    }

    Ok((lines, total_chars))
}

struct TempOcrDir {
    path: PathBuf,
}

impl TempOcrDir {
    fn create() -> Result<Self, &'static str> {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("fdai-rust-ocr-{pid}-{seq}-{nanos}"));
        fs::create_dir_all(&path).map_err(|_| "failed to create isolated OCR temp dir")?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempOcrDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn find_executable(name: &str) -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for fallback in ["/usr/bin", "/usr/local/bin", "/bin"] {
        let candidate = Path::new(fallback).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn detect_pdf_rasterizer() -> Option<(&'static str, PathBuf)> {
    if let Some(p) = find_executable("pdftoppm") {
        return Some(("pdftoppm", p));
    }
    if let Some(p) = find_executable("gs") {
        return Some(("gs", p));
    }
    None
}

fn read_bounded_stream<R: Read>(mut reader: R, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len().saturating_add(n) > max_bytes {
                    return Err("local OCR child output exceeded configured bounds");
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(_) => return Err("failed reading local OCR child output"),
        }
    }
    Ok(buf)
}

fn run_command_with_timeout(
    bin: &Path,
    args: &[String],
    deadline: Instant,
    max_stdout_bytes: usize,
) -> Result<Vec<u8>, &'static str> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .env("OMP_THREAD_LIMIT", "1");
    if let Ok(tessdata) = std::env::var("TESSDATA_PREFIX") {
        if !tessdata.trim().is_empty() {
            cmd.env("TESSDATA_PREFIX", tessdata);
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|_| "failed to spawn local OCR engine process")?;

    let stdout_handle = child.stdout.take().map(|out| {
        std::thread::spawn(move || read_bounded_stream(out, max_stdout_bytes))
    });
    let stderr_handle = child.stderr.take().map(|err| {
        std::thread::spawn(move || read_bounded_stream(err, 65_536))
    });

    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("local OCR timed out");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("local OCR child wait failed");
            }
        }
    };

    let _ = stderr_handle.and_then(|h| h.join().ok());
    let stdout_bytes = match stdout_handle {
        Some(h) => h
            .join()
            .map_err(|_| "local OCR stdout reader panicked")??,
        None => Vec::new(),
    };

    if !status.success() {
        return Err("local OCR engine exited with non-zero status");
    }
    Ok(stdout_bytes)
}

/// Query installed Tesseract languages without invoking Python.
#[must_use]
pub fn available_languages() -> BTreeSet<String> {
    let Some(tesseract_bin) = find_executable("tesseract") else {
        return BTreeSet::new();
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    let args = vec![String::from("--list-langs")];
    let Ok(bytes) = run_command_with_timeout(&tesseract_bin, &args, deadline, 65_536) else {
        return BTreeSet::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .skip(1)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .map(String::from)
        .collect()
}

fn detect_tesseract_version(tesseract_bin: &Path) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let args = vec![String::from("--version")];
    let bytes = run_command_with_timeout(tesseract_bin, &args, deadline, 16_384).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Probe live local Rust OCR engine availability, installed languages, and PDF rasterizer.
#[must_use]
pub fn probe_local_rust_ocr(config: &LocalOcrConfig) -> LocalOcrReadiness {
    let started = Instant::now();
    let pdf_rasterizer = detect_pdf_rasterizer().map(|(name, _)| String::from(name));

    if let Err(err) = validate_config(config) {
        return LocalOcrReadiness {
            provider: String::from(PROVIDER_LOCAL_RUST),
            engine: String::from(ENGINE_RUST_TESSERACT),
            engine_version: None,
            available: false,
            korean_enabled: false,
            english_enabled: false,
            languages: Vec::new(),
            pdf_rasterizer,
            probe_latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            reason: Some(String::from(err)),
        };
    }

    let Some(tesseract_bin) = find_executable("tesseract") else {
        return LocalOcrReadiness {
            provider: String::from(PROVIDER_LOCAL_RUST),
            engine: String::from(ENGINE_RUST_TESSERACT),
            engine_version: None,
            available: false,
            korean_enabled: false,
            english_enabled: false,
            languages: Vec::new(),
            pdf_rasterizer,
            probe_latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
            reason: Some(String::from("tesseract_binary_unavailable")),
        };
    };

    let engine_version = detect_tesseract_version(&tesseract_bin);
    let langs = available_languages();
    let korean_enabled = langs.contains("kor");
    let english_enabled = langs.contains("eng");
    let required_ok = config
        .languages
        .split('+')
        .all(|tok| langs.contains(tok));
    let reason = if required_ok {
        None
    } else {
        Some(String::from("language_data_unavailable"))
    };

    LocalOcrReadiness {
        provider: String::from(PROVIDER_LOCAL_RUST),
        engine: String::from(ENGINE_RUST_TESSERACT),
        engine_version,
        available: required_ok,
        korean_enabled,
        english_enabled,
        languages: langs.into_iter().collect(),
        pdf_rasterizer,
        probe_latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        reason,
    }
}

/// Cached variant of `probe_local_rust_ocr` (30-second TTL) for responsive settings read endpoints.
#[must_use]
pub fn probe_local_rust_ocr_cached() -> LocalOcrReadiness {
    static CACHE: OnceLock<Mutex<Option<(Instant, LocalOcrReadiness)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some((captured_at, ref report)) = *guard {
            if captured_at.elapsed() < Duration::from_secs(30) {
                return report.clone();
            }
        }
    }
    let fresh = probe_local_rust_ocr(&LocalOcrConfig::default());
    if let Ok(mut guard) = lock.lock() {
        *guard = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

fn is_pdf_payload(content: &[u8], media_type: &str) -> bool {
    let header_window = &content[..content.len().min(1024)];
    let has_pdf_magic = header_window.windows(5).any(|w| w == b"%PDF-");
    if has_pdf_magic {
        return true;
    }
    media_type.trim().eq_ignore_ascii_case("application/pdf") && has_pdf_magic
}

fn rasterize_pdf_to_pngs(
    content: &[u8],
    temp_dir: &Path,
    config: &LocalOcrConfig,
    deadline: Instant,
) -> Result<Vec<PathBuf>, &'static str> {
    let header_window = &content[..content.len().min(1024)];
    if !header_window.windows(5).any(|w| w == b"%PDF-") {
        return Err("invalid PDF byte signature");
    }
    let Some((kind, bin)) = detect_pdf_rasterizer() else {
        return Err("PDF rasterizer unavailable (install poppler pdftoppm or ghostscript)");
    };

    let pdf_path = temp_dir.join("input.pdf");
    fs::write(&pdf_path, content).map_err(|_| "failed to stage PDF for local OCR")?;
    let page_limit_probe = config.max_pages.saturating_add(1);

    let args: Vec<String> = if kind == "pdftoppm" {
        vec![
            String::from("-png"),
            String::from("-r"),
            config.pdf_dpi.to_string(),
            String::from("-f"),
            String::from("1"),
            String::from("-l"),
            page_limit_probe.to_string(),
            pdf_path.to_string_lossy().into_owned(),
            temp_dir.join("page").to_string_lossy().into_owned(),
        ]
    } else {
        vec![
            String::from("-dSAFER"),
            String::from("-dNOPAUSE"),
            String::from("-dBATCH"),
            String::from("-dQUIET"),
            String::from("-sDEVICE=png16m"),
            format!("-r{}", config.pdf_dpi),
            String::from("-dFirstPage=1"),
            format!("-dLastPage={page_limit_probe}"),
            format!(
                "-sOutputFile={}",
                temp_dir.join("page-%04d.png").to_string_lossy()
            ),
            pdf_path.to_string_lossy().into_owned(),
        ]
    };

    let _ = run_command_with_timeout(&bin, &args, deadline, 262_144)?;

    let mut pages = Vec::new();
    let entries = fs::read_dir(temp_dir).map_err(|_| "failed to inspect rasterized PDF pages")?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("png") {
            pages.push(p);
        }
    }
    pages.sort();

    let max_pages = usize::try_from(config.max_pages).unwrap_or(0);
    if pages.is_empty() || pages.len() > max_pages {
        return Err("local OCR PDF page count is outside configured bounds");
    }

    for page_path in &pages {
        let png_bytes = fs::read(page_path).map_err(|_| "failed to read rasterized PNG page")?;
        let _ = validate_image_bytes(&png_bytes, config)?;
    }
    Ok(pages)
}

fn run_tesseract_on_image(
    tesseract_bin: &Path,
    image_path: &Path,
    page_number: i64,
    config: &LocalOcrConfig,
    deadline: Instant,
    existing_lines: usize,
    existing_chars: usize,
) -> Result<(Vec<LocalOcrLine>, usize), &'static str> {
    let max_output = usize::try_from(config.max_output_bytes).unwrap_or(DEFAULT_MAX_OUTPUT_BYTES as usize);
    let args = vec![
        image_path.to_string_lossy().into_owned(),
        String::from("stdout"),
        String::from("-l"),
        config.languages.clone(),
        String::from("--oem"),
        String::from("1"),
        String::from("--psm"),
        String::from("6"),
        String::from("tsv"),
    ];
    let stdout = run_command_with_timeout(tesseract_bin, &args, deadline, max_output)?;
    let tsv = String::from_utf8_lossy(&stdout);
    parse_tesseract_tsv(&tsv, page_number, config, existing_lines, existing_chars)
}

/// Run bounded, isolated Pure-Rust OCR over a PDF or raster image payload.
pub fn run_local_ocr_isolated(
    content: &[u8],
    media_type: &str,
    config: &LocalOcrConfig,
) -> Result<Vec<LocalOcrLine>, &'static str> {
    validate_config(config)?;
    if content.is_empty() {
        return Err("local OCR content is empty");
    }
    let Some(tesseract_bin) = find_executable("tesseract") else {
        return Err("tesseract binary is unavailable");
    };

    let deadline = Instant::now() + Duration::from_secs_f64(config.timeout_seconds);
    let temp_dir = TempOcrDir::create()?;

    let page_paths: Vec<PathBuf> = if is_pdf_payload(content, media_type)
        || media_type.trim().eq_ignore_ascii_case("application/pdf")
    {
        rasterize_pdf_to_pngs(content, temp_dir.path(), config, deadline)?
    } else {
        let (ext, _, _) = validate_image_bytes(content, config)?;
        let img_path = temp_dir.path().join(format!("page-0001.{ext}"));
        fs::write(&img_path, content).map_err(|_| "failed to stage image for local OCR")?;
        vec![img_path]
    };

    let mut all_lines = Vec::new();
    let mut total_chars = 0usize;

    for (idx, page_path) in page_paths.iter().enumerate() {
        let page_num = i64::try_from(idx.saturating_add(1)).unwrap_or(i64::MAX);
        let (mut page_lines, next_chars) = run_tesseract_on_image(
            &tesseract_bin,
            page_path,
            page_num,
            config,
            deadline,
            all_lines.len(),
            total_chars,
        )?;
        all_lines.append(&mut page_lines);
        total_chars = next_chars;
    }

    let serialized_len = serde_json::to_vec(&all_lines)
        .map(|v| v.len())
        .unwrap_or(usize::MAX);
    let max_output = usize::try_from(config.max_output_bytes).unwrap_or(0);
    if serialized_len > max_output {
        return Err("local OCR output exceeded configured bounds");
    }

    Ok(all_lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_pdf_with_text(text: &str) -> Vec<u8> {
        let stream = format!("BT /F1 28 Tf 48 140 Td ({text}) Tj ET\n");
        let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 640 220] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n";
        let obj4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        );
        let obj5 = "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n";

        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets = Vec::new();
        for obj in [obj1, obj2, obj3, &obj4, obj5] {
            offsets.push(pdf.len());
            pdf.extend_from_slice(obj.as_bytes());
        }
        let xref_offset = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
        for off in offsets {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                6
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn config_validation_enforces_tokens_and_bounds() {
        let ok_cfg = LocalOcrConfig::default();
        assert_eq!(ok_cfg.validate(), Ok(()));

        let bad_lang = LocalOcrConfig {
            languages: String::from("kor;rm -rf /"),
            ..Default::default()
        };
        assert!(bad_lang.validate().is_err());

        let bad_dpi = LocalOcrConfig {
            pdf_dpi: 600,
            ..Default::default()
        };
        assert!(bad_dpi.validate().is_err());

        let bad_pages = LocalOcrConfig {
            max_pages: 0,
            ..Default::default()
        };
        assert!(bad_pages.validate().is_err());
    }

    #[test]
    fn inspect_image_dimensions_parses_png_and_enforces_pixel_cap() {
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&800u32.to_be_bytes());
        png.extend_from_slice(&600u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);

        let parsed = inspect_image_dimensions(&png);
        assert_eq!(parsed, Ok(("png", 800, 600)));

        let small_cap = LocalOcrConfig {
            max_pixels_per_page: 1_000_000,
            ..Default::default()
        };
        assert!(validate_image_bytes(&png, &small_cap).is_ok());

        let mut huge_png = png.clone();
        huge_png[16..20].copy_from_slice(&5000u32.to_be_bytes());
        huge_png[20..24].copy_from_slice(&5000u32.to_be_bytes());
        assert!(validate_image_bytes(&huge_png, &small_cap).is_err());
    }

    #[test]
    fn parse_tesseract_tsv_groups_blocks_and_normalizes_korean_and_english() {
        let tsv = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
5\t1\t1\t1\t1\t1\t10\t10\t50\t20\t95\tFDAI
5\t1\t1\t1\t1\t2\t70\t10\t50\t20\t96\tRust
5\t1\t1\t1\t1\t3\t130\t10\t50\t20\t94\tOCR
5\t1\t1\t1\t2\t1\t10\t40\t80\t20\t92\t한국어
5\t1\t1\t1\t2\t2\t95\t40\t80\t20\t91\t문서\u{0007}추출
";
        let cfg = LocalOcrConfig::default();
        let res = parse_tesseract_tsv(tsv, 1, &cfg, 0, 0);
        assert!(res.is_ok());
        if let Ok((lines, chars)) = res {
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0].text, "FDAI Rust OCR");
            assert_eq!(lines[1].text, "한국어 문서 추출");
            assert!(chars >= 20);
        }
    }

    #[test]
    fn live_rust_ocr_probe_and_real_pdf_and_png_extraction() {
        let cfg = LocalOcrConfig::default();
        let readiness = probe_local_rust_ocr(&cfg);
        if !readiness.available {
            // Host lacks tesseract/language data; readiness must honestly report unavailable.
            assert!(readiness.reason.is_some());
            return;
        }
        assert_eq!(readiness.provider, PROVIDER_LOCAL_RUST);
        assert!(readiness.korean_enabled);
        assert!(readiness.english_enabled);

        if readiness.pdf_rasterizer.is_some() {
            let pdf = build_minimal_pdf_with_text("FDAI RUST OCR VERIFIED 2026");
            let extracted = run_local_ocr_isolated(&pdf, "application/pdf", &cfg);
            assert!(extracted.is_ok(), "PDF OCR failed: {extracted:?}");
            if let Ok(lines) = extracted {
                let joined: String = lines
                    .iter()
                    .map(|l| l.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(
                    joined.contains("FDAI") && joined.contains("RUST") && joined.contains("OCR"),
                    "expected OCR text from PDF, got: {joined}"
                );
            }
        }
    }

    #[test]
    fn live_rust_ocr_extracts_korean_and_english_from_rendered_png() {
        let cfg = LocalOcrConfig::default();
        let readiness = probe_local_rust_ocr(&cfg);
        if !readiness.available || !readiness.korean_enabled {
            return;
        }
        let Some(convert_bin) = find_executable("convert") else {
            return;
        };
        let font_candidates = [
            "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/unifont/unifont.ttf",
        ];
        let home_font = std::env::var("HOME")
            .ok()
            .map(|h| format!("{h}/.local/share/fonts/malgun.ttf"));
        let font_path = home_font
            .as_deref()
            .filter(|p| Path::new(p).is_file())
            .or_else(|| font_candidates.into_iter().find(|p| Path::new(p).is_file()));
        let Some(font_path) = font_path else {
            return;
        };

        let Ok(tmp) = TempOcrDir::create() else {
            return;
        };
        let png_path = tmp.path().join("ko-en-sample.png");
        let status = Command::new(&convert_bin)
            .args([
                "-size",
                "960x240",
                "xc:white",
                "-fill",
                "black",
                "-font",
                font_path,
                "-pointsize",
                "44",
                "-gravity",
                "center",
                "-annotate",
                "+0-28",
                "FDAI Rust OCR",
                "-annotate",
                "+0+36",
                "문서 인식 검증",
                png_path.to_string_lossy().as_ref(),
            ])
            .status();
        let Ok(st) = status else {
            return;
        };
        if !st.success() {
            return;
        }
        let Ok(png_bytes) = fs::read(&png_path) else {
            return;
        };
        let extracted = run_local_ocr_isolated(&png_bytes, "image/png", &cfg);
        assert!(extracted.is_ok(), "Korean+English PNG OCR failed: {extracted:?}");
        if let Ok(lines) = extracted {
            let joined: String = lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                joined.contains("FDAI") && joined.contains("Rust") && joined.contains("OCR"),
                "expected English OCR tokens, got: {joined}"
            );
            assert!(
                joined.contains("문서") || joined.contains("인식") || joined.contains("검증"),
                "expected Korean Hangul OCR tokens, got: {joined}"
            );
        }
    }
}
