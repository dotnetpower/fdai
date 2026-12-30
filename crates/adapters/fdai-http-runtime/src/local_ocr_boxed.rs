// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! High-accuracy Pure-Rust OCR preprocessing, exact Tesseract TSV bounding-box parsing,
//! multi-PSM candidate selection, Korean OCR text normalization, and PDF page PNG rendering.
//!
//! Keeps `local_ocr.rs` backwards-compatible while providing pixel-accurate bounding boxes,
//! real page preview images, and image enhancement before Tesseract recognition.

use crate::local_ocr::{normalize_text, LocalOcrConfig, DEFAULT_MAX_OUTPUT_BYTES};
use image::{imageops::FilterType, DynamicImage, GenericImageView, GrayImage, Luma};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static BOXED_TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// One OCR word with exact pixel coordinates in the original image coordinate space.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalOcrWord {
    pub text: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub confidence: f64,
}

/// One OCR text line with exact pixel coordinates in the *original* image coordinate space.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalOcrBoxedLine {
    pub page: i64,
    pub line: i64,
    pub text: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub confidence: f64,
    #[serde(default)]
    pub words: Vec<LocalOcrWord>,
}

/// Complete boxed OCR result for one page, including original pixel dimensions and optional PNG preview.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalOcrPageResult {
    pub page: i64,
    pub image_width: u32,
    pub image_height: u32,
    pub psm_used: u8,
    pub preprocessed: bool,
    pub avg_confidence: f64,
    pub preview_png_bytes: Option<Vec<u8>>,
    pub lines: Vec<LocalOcrBoxedLine>,
}

/// Coordinate mapping from preprocessed PNG back to original image pixels.
#[derive(Clone, Copy, Debug)]
pub struct PreprocessTransform {
    pub orig_w: u32,
    pub orig_h: u32,
    pub scale: f64,
    pub pad: u32,
}

impl PreprocessTransform {
    fn unmap_box(&self, left: f64, top: f64, width: f64, height: f64) -> (f64, f64, f64, f64) {
        let pad_f = f64::from(self.pad);
        let s = self.scale.max(0.01);
        let x0 = ((left - pad_f) / s).clamp(0.0, f64::from(self.orig_w));
        let y0 = ((top - pad_f) / s).clamp(0.0, f64::from(self.orig_h));
        let x1 = ((left + width - pad_f) / s).clamp(x0, f64::from(self.orig_w));
        let y1 = ((top + height - pad_f) / s).clamp(y0, f64::from(self.orig_h));
        (x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }
}

/// Normalize Korean/English OCR output (strip OCR XML markup, remove spurious `?` between Hangul syllables).
#[must_use]
pub fn clean_korean_ocr_text(input: &str) -> String {
    let base = normalize_text(input)
        .replace("<par/>", " ")
        .replace("<par />", " ")
        .replace("<par>", " ")
        .replace("_x000D_", " ")
        .replace("<word start>", "")
        .replace("<word end>", "")
        .replace("<sent/>", "")
        .replace("<word/>", "");

    let chars: Vec<char> = base.chars().collect();
    let mut out = String::with_capacity(base.len());
    for i in 0..chars.len() {
        let ch = chars[i];
        if ch == '?'
            && i > 0
            && i + 1 < chars.len()
            && is_hangul_syllable(chars[i - 1])
            && is_hangul_syllable(chars[i + 1])
        {
            continue;
        }
        out.push(ch);
    }
    normalize_text(&out)
}

fn is_hangul_syllable(ch: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&ch)
}

/// Pure-Rust image enhancement for OCR accuracy:
/// - Converts to grayscale
/// - Applies percentile contrast stretch (2%..98%)
/// - Upscales small images (< 1400px width) via Lanczos3 (2x-3x)
/// - Mild unsharp masking to sharpen glyph edges without breaking thin Hangul strokes
/// - Adds clean white border padding so Tesseract edge text is never clipped
fn preprocess_image_for_ocr(raw_bytes: &[u8]) -> Option<(Vec<u8>, PreprocessTransform)> {
    let img: DynamicImage = image::load_from_memory(raw_bytes).ok()?;
    let (orig_w, orig_h) = img.dimensions();
    if orig_w == 0 || orig_h == 0 {
        return None;
    }

    let gray = img.to_luma8();

    // 1. Percentile contrast normalization (2%..98%) to boost faded scans without clipping clean ink.
    let mut hist = [0u32; 256];
    for p in gray.pixels() {
        hist[usize::from(p.0[0])] = hist[usize::from(p.0[0])].saturating_add(1);
    }
    let total = orig_w.saturating_mul(orig_h).max(1);
    let lo_cut = (total / 50).max(1);
    let hi_cut = total.saturating_sub(lo_cut);
    let mut acc = 0u32;
    let mut p_lo = 0u8;
    let mut p_hi = 255u8;
    for (v, &cnt) in hist.iter().enumerate() {
        acc = acc.saturating_add(cnt);
        if acc >= lo_cut && p_lo == 0 {
            p_lo = v as u8;
        }
        if acc >= hi_cut {
            p_hi = v as u8;
            break;
        }
    }
    let span = f64::from(p_hi.saturating_sub(p_lo)).max(1.0);
    let mut stretched = GrayImage::new(orig_w, orig_h);
    let mut dark_pixels = 0u32;
    for (x, y, p) in gray.enumerate_pixels() {
        let v = p.0[0];
        let norm = if span >= 24.0 && (p_lo > 8 || p_hi < 245) {
            (((f64::from(v) - f64::from(p_lo)) / span) * 255.0).clamp(0.0, 255.0) as u8
        } else {
            v
        };
        if norm < 128 {
            dark_pixels = dark_pixels.saturating_add(1);
        }
        stretched.put_pixel(x, y, Luma([norm]));
    }

    // Invert dark-mode screenshots (white text on dark background) so Tesseract sees black-on-white.
    if dark_pixels > (total * 6) / 10 {
        for p in stretched.pixels_mut() {
            p.0[0] = 255u8.saturating_sub(p.0[0]);
        }
    }

    // 2. Upscale low-resolution images so character x-height reaches Tesseract's optimal 32-48px band.
    let scale_u32: u32 = if orig_w < 750 || orig_h < 350 {
        3
    } else if orig_w < 1400 {
        2
    } else {
        1
    };
    let scaled_w = orig_w.saturating_mul(scale_u32).min(4200);
    let scaled_h = orig_h.saturating_mul(scale_u32).min(5600);
    let eff_scale = f64::from(scaled_w) / f64::from(orig_w);

    let upscaled = if scaled_w != orig_w || scaled_h != orig_h {
        image::imageops::resize(&stretched, scaled_w, scaled_h, FilterType::CatmullRom)
    } else {
        stretched
    };

    // 3. Mild 3x3 unsharp enhancement to make bitmap/anti-aliased strokes crisp for LSTM recognition.
    let sharpened = mild_sharpen(&upscaled);

    // 4. Add 28px crisp white border padding (Tesseract LSTM accuracy drops significantly on tight crops).
    let pad: u32 = 28;
    let out_w = sharpened.width().saturating_add(pad * 2);
    let out_h = sharpened.height().saturating_add(pad * 2);
    let mut padded = GrayImage::from_pixel(out_w, out_h, Luma([255u8]));
    image::imageops::overlay(&mut padded, &sharpened, i64::from(pad), i64::from(pad));

    let mut png_buf = Cursor::new(Vec::new());
    DynamicImage::ImageLuma8(padded)
        .write_to(&mut png_buf, image::ImageFormat::Png)
        .ok()?;

    Some((
        png_buf.into_inner(),
        PreprocessTransform {
            orig_w,
            orig_h,
            scale: eff_scale,
            pad,
        },
    ))
}

fn mild_sharpen(src: &GrayImage) -> GrayImage {
    let (w, h) = src.dimensions();
    if w < 3 || h < 3 {
        return src.clone();
    }
    let mut dst = src.clone();
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let c = i32::from(src.get_pixel(x, y).0[0]);
            let l = i32::from(src.get_pixel(x - 1, y).0[0]);
            let r = i32::from(src.get_pixel(x + 1, y).0[0]);
            let u = i32::from(src.get_pixel(x, y - 1).0[0]);
            let d = i32::from(src.get_pixel(x, y + 1).0[0]);
            let avg = (l + r + u + d) / 4;
            let val = (c + (c - avg) / 2).clamp(0, 255) as u8;
            dst.put_pixel(x, y, Luma([val]));
        }
    }
    dst
}

/// Parse Tesseract TSV output preserving exact pixel bounding boxes (`left`, `top`, `width`, `height`)
/// and word confidence (`conf` in 0..100 -> normalized 0.0..1.0).
pub fn parse_tesseract_tsv_boxed(
    tsv: &str,
    page_number: i64,
    config: &LocalOcrConfig,
    transform: Option<PreprocessTransform>,
    existing_lines: usize,
    existing_chars: usize,
) -> Result<(Vec<LocalOcrBoxedLine>, usize), &'static str> {
    struct LineAccum {
        words: Vec<String>,
        word_boxes: Vec<LocalOcrWord>,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
        conf_sum: f64,
        conf_cnt: usize,
    }

    let mut grouped: BTreeMap<(i64, i64, i64), LineAccum> = BTreeMap::new();

    for (idx, row) in tsv.lines().enumerate() {
        if idx == 0 && row.starts_with("level\t") {
            continue;
        }
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let raw_text = cols[11..].join(" ");
        let text = clean_korean_ocr_text(&raw_text);
        if text.is_empty() {
            continue;
        }
        let block_num = cols[2].trim().parse::<i64>().unwrap_or(0);
        let par_num = cols[3].trim().parse::<i64>().unwrap_or(0);
        let line_num = cols[4].trim().parse::<i64>().unwrap_or(0);
        let left = cols[6].trim().parse::<f64>().unwrap_or(0.0);
        let top = cols[7].trim().parse::<f64>().unwrap_or(0.0);
        let width = cols[8].trim().parse::<f64>().unwrap_or(0.0).max(0.0);
        let height = cols[9].trim().parse::<f64>().unwrap_or(0.0).max(0.0);
        let conf_raw = cols[10].trim().parse::<f64>().unwrap_or(-1.0);

        let entry = grouped
            .entry((block_num, par_num, line_num))
            .or_insert_with(|| LineAccum {
                words: Vec::new(),
                word_boxes: Vec::new(),
                min_x: f64::INFINITY,
                min_y: f64::INFINITY,
                max_x: f64::NEG_INFINITY,
                max_y: f64::NEG_INFINITY,
                conf_sum: 0.0,
                conf_cnt: 0,
            });
        entry.words.push(text.clone());
        let word_conf = if conf_raw >= 0.0 {
            ((conf_raw / 100.0).clamp(0.0, 1.0) * 1000.0).round() / 1000.0
        } else {
            0.0
        };
        if width > 0.0 && height > 0.0 {
            let (wl, wt, ww, wh) = match transform {
                Some(tr) => tr.unmap_box(left, top, width, height),
                None => (left, top, width, height),
            };
            entry.word_boxes.push(LocalOcrWord {
                text,
                left: wl,
                top: wt,
                width: ww,
                height: wh,
                confidence: word_conf,
            });
            entry.min_x = entry.min_x.min(left);
            entry.min_y = entry.min_y.min(top);
            entry.max_x = entry.max_x.max(left + width);
            entry.max_y = entry.max_y.max(top + height);
        }
        if conf_raw >= 0.0 {
            entry.conf_sum += (conf_raw / 100.0).clamp(0.0, 1.0);
            entry.conf_cnt += 1;
        }
    }

    let max_lines = usize::try_from(config.max_lines).unwrap_or(0);
    let max_chars = usize::try_from(config.max_characters).unwrap_or(0);
    let mut total_chars = existing_chars;
    let mut lines = Vec::new();

    for (i, acc) in grouped.into_values().enumerate() {
        let text = clean_korean_ocr_text(&acc.words.join(" "));
        if text.is_empty() {
            continue;
        }
        let line_char_count = text.chars().count();
        total_chars = total_chars.saturating_add(line_char_count);
        if existing_lines.saturating_add(lines.len()) >= max_lines || total_chars > max_chars {
            return Err("local OCR output exceeded configured bounds");
        }
        let (raw_l, raw_t, raw_w, raw_h) = if acc.min_x.is_finite() && acc.max_x > acc.min_x {
            (
                acc.min_x,
                acc.min_y,
                (acc.max_x - acc.min_x).max(1.0),
                (acc.max_y - acc.min_y).max(1.0),
            )
        } else {
            (0.0, 0.0, 1.0, 1.0)
        };
        let (left, top, width, height) = match transform {
            Some(tr) => tr.unmap_box(raw_l, raw_t, raw_w, raw_h),
            None => (raw_l, raw_t, raw_w, raw_h),
        };
        let confidence = if acc.conf_cnt > 0 {
            ((acc.conf_sum / acc.conf_cnt as f64) * 1000.0).round() / 1000.0
        } else {
            0.0
        };
        lines.push(LocalOcrBoxedLine {
            page: page_number,
            line: i64::try_from(i.saturating_add(1)).unwrap_or(i64::MAX),
            text,
            left,
            top,
            width,
            height,
            confidence,
            words: acc.word_boxes,
        });
    }

    Ok((lines, total_chars))
}

struct BoxedTempDir {
    path: PathBuf,
}

impl BoxedTempDir {
    fn create() -> Result<Self, &'static str> {
        let seq = BOXED_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("fdai-boxed-ocr-{pid}-{seq}-{nanos}"));
        fs::create_dir_all(&path).map_err(|_| "failed to create isolated OCR temp dir")?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for BoxedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Render PDF pages to bounded PNG bytes (`page_number -> (width, height, png_bytes)`)
/// using available `pdftoppm` or `gs -dSAFER`, for 1:1 Compare Desk previews and Table Transformer vision input.
pub fn render_pdf_pages_to_pngs(
    pdf_bytes: &[u8],
    dpi: i64,
    max_pages: usize,
) -> Result<Vec<(usize, u32, u32, Vec<u8>)>, &'static str> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err("invalid PDF header");
    }
    let Some((kind, bin)) = detect_rasterizer() else {
        return Err("PDF rasterizer unavailable");
    };
    let temp = BoxedTempDir::create()?;
    let pdf_path = temp.path().join("input.pdf");
    fs::write(&pdf_path, pdf_bytes).map_err(|_| "failed to stage PDF for rendering")?;
    let bounded_dpi = dpi.clamp(72, 300);
    let last_page = max_pages.clamp(1, 25);

    let args: Vec<String> = if kind == "pdftoppm" {
        vec![
            String::from("-png"),
            String::from("-r"),
            bounded_dpi.to_string(),
            String::from("-f"),
            String::from("1"),
            String::from("-l"),
            last_page.to_string(),
            pdf_path.to_string_lossy().into_owned(),
            temp.path().join("page").to_string_lossy().into_owned(),
        ]
    } else {
        let mut gs_args = vec![
            String::from("-dSAFER"),
            String::from("-dNOPAUSE"),
            String::from("-dBATCH"),
            String::from("-dQUIET"),
            String::from("-dPDFSTOPONERROR=false"),
            String::from("-sDEVICE=png16m"),
            format!("-r{bounded_dpi}"),
            String::from("-dFirstPage=1"),
            format!("-dLastPage={last_page}"),
        ];
        append_gs_korean_font_args(temp.path(), &mut gs_args);
        gs_args.push(format!(
            "-sOutputFile={}",
            temp.path().join("page-%04d.png").to_string_lossy()
        ));
        gs_args.push(pdf_path.to_string_lossy().into_owned());
        gs_args
    };

    let deadline = Instant::now() + Duration::from_secs(25);
    let _ = run_cmd_bounded(&bin, &args, deadline, 262_144)?;

    let mut page_paths: Vec<PathBuf> = fs::read_dir(temp.path())
        .map_err(|_| "failed to read rendered pages")?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
        .collect();
    page_paths.sort();

    let mut out = Vec::new();
    for (idx, p) in page_paths.into_iter().take(last_page).enumerate() {
        let bytes = fs::read(&p).map_err(|_| "failed to read rendered PNG")?;
        let (w, h) = parse_png_dims(&bytes).unwrap_or((612, 792));
        out.push((idx + 1, w, h, bytes));
    }
    Ok(out)
}

/// Run enhanced, pixel-accurate boxed OCR over a PDF or raster image payload.
/// Uses Pure-Rust preprocessing (contrast normalization, 2x-3x upscale, mild sharpen, padding)
/// plus multi-PSM scoring (`psm 6` vs `psm 3` / `psm 11`) and exact unmapped pixel boxes.
pub fn run_local_ocr_boxed_isolated(
    content: &[u8],
    media_type: &str,
    config: &LocalOcrConfig,
    include_preview: bool,
) -> Result<Vec<LocalOcrPageResult>, &'static str> {
    config.validate()?;
    if content.is_empty() {
        return Err("local OCR content is empty");
    }
    let Some(tesseract_bin) = find_bin("tesseract") else {
        return Err("tesseract binary is unavailable");
    };
    let deadline = Instant::now() + Duration::from_secs_f64(config.timeout_seconds);
    let temp = BoxedTempDir::create()?;

    let is_pdf = content.starts_with(b"%PDF-")
        || media_type.trim().eq_ignore_ascii_case("application/pdf");

    let page_inputs: Vec<(usize, u32, u32, Vec<u8>)> = if is_pdf {
        render_pdf_pages_to_pngs(
            content,
            config.pdf_dpi,
            usize::try_from(config.max_pages).unwrap_or(10),
        )?
    } else {
        let (w, h) = image::load_from_memory(content)
            .map(|im| im.dimensions())
            .unwrap_or((680, 260));
        vec![(1, w, h, content.to_vec())]
    };

    let mut results = Vec::with_capacity(page_inputs.len());
    let mut existing_lines = 0usize;
    let mut existing_chars = 0usize;

    for (page_no, orig_w, orig_h, raw_png) in page_inputs {
        let (stage_bytes, transform, was_preprocessed) =
            match preprocess_image_for_ocr(&raw_png) {
                Some((enhanced, tr)) => (enhanced, Some(tr), true),
                None => (raw_png.clone(), None, false),
            };
        let img_path = temp.path().join(format!("ocr-p{page_no:04}.png"));
        fs::write(&img_path, &stage_bytes).map_err(|_| "failed to stage preprocessed OCR image")?;

        let psm_ctx = PsmRunContext {
            tesseract_bin: &tesseract_bin,
            img_path: &img_path,
            page_number: i64::try_from(page_no).unwrap_or(1),
            config,
            transform,
            deadline,
            existing_lines,
            existing_chars,
        };
        let (mut best_lines, mut best_chars, mut best_psm, mut best_conf) =
            run_single_psm(&psm_ctx, 6)?;
        let mut best_score = score_ocr_candidate(&best_lines, best_conf);

        if best_conf < 0.86 || best_lines.is_empty() {
            for alt_psm in [3u8, 11u8] {
                if Instant::now() >= deadline {
                    break;
                }
                if let Ok((cand_lines, cand_chars, _, cand_conf)) = run_single_psm(&psm_ctx, alt_psm)
                {
                    let cand_score = score_ocr_candidate(&cand_lines, cand_conf);
                    if cand_score > best_score {
                        best_lines = cand_lines;
                        best_chars = cand_chars;
                        best_psm = alt_psm;
                        best_conf = cand_conf;
                        best_score = cand_score;
                    }
                }
            }
        }

        existing_lines = existing_lines.saturating_add(best_lines.len());
        existing_chars = best_chars;

        let preview = if include_preview && raw_png.len() <= 3 * 1024 * 1024 {
            Some(raw_png)
        } else {
            None
        };

        results.push(LocalOcrPageResult {
            page: i64::try_from(page_no).unwrap_or(1),
            image_width: orig_w,
            image_height: orig_h,
            psm_used: best_psm,
            preprocessed: was_preprocessed,
            avg_confidence: best_conf,
            preview_png_bytes: preview,
            lines: best_lines,
        });
    }

    Ok(results)
}

struct PsmRunContext<'a> {
    tesseract_bin: &'a Path,
    img_path: &'a Path,
    page_number: i64,
    config: &'a LocalOcrConfig,
    transform: Option<PreprocessTransform>,
    deadline: Instant,
    existing_lines: usize,
    existing_chars: usize,
}

fn run_single_psm(
    ctx: &PsmRunContext<'_>,
    psm: u8,
) -> Result<(Vec<LocalOcrBoxedLine>, usize, u8, f64), &'static str> {
    let max_output = usize::try_from(ctx.config.max_output_bytes)
        .unwrap_or(DEFAULT_MAX_OUTPUT_BYTES as usize);
    let args = vec![
        ctx.img_path.to_string_lossy().into_owned(),
        String::from("stdout"),
        String::from("-l"),
        ctx.config.languages.clone(),
        String::from("--oem"),
        String::from("1"),
        String::from("--psm"),
        psm.to_string(),
        String::from("-c"),
        String::from("preserve_interword_spaces=1"),
        String::from("tsv"),
    ];
    let stdout = run_cmd_bounded(ctx.tesseract_bin, &args, ctx.deadline, max_output)?;
    let tsv = String::from_utf8_lossy(&stdout);
    let (lines, total_chars) = parse_tesseract_tsv_boxed(
        &tsv,
        ctx.page_number,
        ctx.config,
        ctx.transform,
        ctx.existing_lines,
        ctx.existing_chars,
    )?;
    let avg_conf = if lines.is_empty() {
        0.0
    } else {
        let sum: f64 = lines.iter().map(|l| l.confidence).sum();
        ((sum / lines.len() as f64) * 1000.0).round() / 1000.0
    };
    Ok((lines, total_chars, psm, avg_conf))
}

fn score_ocr_candidate(lines: &[LocalOcrBoxedLine], avg_conf: f64) -> f64 {
    let chars: usize = lines
        .iter()
        .map(|l| l.text.chars().filter(|c| !c.is_whitespace()).count())
        .sum();
    if chars == 0 {
        return 0.0;
    }
    let alnum: usize = lines
        .iter()
        .map(|l| {
            l.text
                .chars()
                .filter(|c| c.is_alphanumeric() || is_hangul_syllable(*c))
                .count()
        })
        .sum();
    let alnum_ratio = (alnum as f64 / chars as f64).clamp(0.1, 1.0);
    avg_conf * alnum_ratio * (chars as f64).sqrt()
}

fn parse_png_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    None
}

fn find_bin(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn detect_rasterizer() -> Option<(&'static str, PathBuf)> {
    if let Some(p) = find_bin("pdftoppm") {
        return Some(("pdftoppm", p));
    }
    if let Some(p) = find_bin("gs") {
        return Some(("gs", p));
    }
    None
}

fn find_korean_truetype_font() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let user_fonts = PathBuf::from(home).join(".local/share/fonts");
        candidates.push(user_fonts.join("malgun.ttf"));
        candidates.push(user_fonts.join("NanumGothic.ttf"));
        candidates.push(user_fonts.join("NotoSansKR-Regular.ttf"));
    }
    candidates.extend([
        PathBuf::from("/usr/share/fonts/truetype/nanum/NanumGothic.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc"),
        PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"),
        PathBuf::from("/usr/share/fonts/truetype/unifont/unifont.ttf"),
    ]);
    candidates.into_iter().find(|p| p.is_file())
}

fn append_gs_korean_font_args(temp_dir: &Path, gs_args: &mut Vec<String>) {
    let mut font_dirs: Vec<String> = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let user_fonts = PathBuf::from(home).join(".local/share/fonts");
        if user_fonts.is_dir() {
            font_dirs.push(user_fonts.to_string_lossy().into_owned());
        }
    }
    for sys_dir in [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
    ] {
        if Path::new(sys_dir).is_dir() {
            font_dirs.push(String::from(sys_dir));
        }
    }
    if !font_dirs.is_empty() {
        gs_args.push(format!("-sFONTPATH={}", font_dirs.join(":")));
    }

    let Some(ko_font) = find_korean_truetype_font() else {
        return;
    };
    let escaped_path = ko_font
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    let mut cidfmap = String::new();
    for cid_name in [
        "Adobe-Korea1",
        "HYGoThic-Medium",
        "HYSMyeongJo-Medium",
        "MalgunGothic",
        "Batang",
        "Dotum",
        "Gulim",
        "NanumGothic",
        "NotoSansKR",
    ] {
        cidfmap.push_str(&format!(
            "/{cid_name} << /FileType /TrueType /Path ({escaped_path}) /SubfontID 0 /CSI [(Korea1) 2] >> ;\n"
        ));
    }
    let cidfmap_path = temp_dir.join("cidfmap");
    if fs::write(&cidfmap_path, cidfmap.as_bytes()).is_ok() {
        gs_args.push(format!("-I{}", temp_dir.to_string_lossy()));
    }
}

fn run_cmd_bounded(
    bin: &Path,
    args: &[String],
    deadline: Instant,
    max_output: usize,
) -> Result<Vec<u8>, &'static str> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "failed to spawn OCR helper process")?;

    let mut stdout_reader = child.stdout.take();
    let read_handle = std::thread::spawn(move || -> Vec<u8> {
        let mut buf = Vec::new();
        if let Some(ref mut out) = stdout_reader {
            let mut limited = std::io::Read::take(out, (max_output as u64).saturating_add(1));
            let _ = std::io::Read::read_to_end(&mut limited, &mut buf);
        }
        buf
    });

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = read_handle.join().unwrap_or_default();
                if bytes.len() > max_output {
                    return Err("OCR output exceeded max_output_bytes");
                }
                if !status.success() {
                    return Err("OCR helper exited with non-zero status");
                }
                return Ok(bytes);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("OCR helper timed out");
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            Err(_) => {
                let _ = child.kill();
                return Err("failed waiting for OCR helper");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exact_tsv_pixel_bboxes_and_unmaps_transform() {
        let tsv = concat!(
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n",
            "5\t1\t1\t1\t1\t1\t128\t88\t120\t36\t96.0\tFDAI\n",
            "5\t1\t1\t1\t1\t2\t268\t88\t90\t36\t92.0\tOCR\n"
        );
        let tr = PreprocessTransform {
            orig_w: 680,
            orig_h: 260,
            scale: 2.0,
            pad: 28,
        };
        let (lines, _) = parse_tesseract_tsv_boxed(
            tsv,
            1,
            &LocalOcrConfig::default(),
            Some(tr),
            0,
            0,
        )
        .unwrap_or_default();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "FDAI OCR");
        assert!((lines[0].left - 50.0).abs() < 0.01);
        assert!((lines[0].top - 30.0).abs() < 0.01);
        assert!((lines[0].width - 115.0).abs() < 0.01);
        assert!((lines[0].height - 18.0).abs() < 0.01);
        assert!(lines[0].confidence >= 0.93);
    }

    #[test]
    fn cleans_korean_ocr_artifacts() {
        assert_eq!(
            clean_korean_ocr_text("<par/>사회?경제적  영향<word/>"),
            "사회경제적 영향"
        );
    }

    #[test]
    fn renders_all_lines_of_ko_en_runbook_pdf_without_font_abort() {
        if detect_rasterizer().is_none() {
            return;
        }
        let pdf = fdai_pdf_extract::samples::build_ko_en_runbook_pdf();
        let pages = render_pdf_pages_to_pngs(&pdf, 150, 1);
        assert!(pages.is_ok(), "render_pdf_pages_to_pngs failed: {pages:?}");
        if let Ok(rendered) = pages {
            assert_eq!(rendered.len(), 1);
            let (_, w, h, png_bytes) = &rendered[0];
            assert!(*w > 400 && *h > 500);
            let img = image::load_from_memory(png_bytes);
            assert!(img.is_ok(), "rendered PNG decode failed");
            if let Ok(dyn_img) = img {
                let gray = dyn_img.to_luma8();
                // Sample 3 vertical bands corresponding to:
                // band 1: line 1 English title + line 2 Korean ("운영런북")
                // band 2: line 4 Korean ("장애대응절차") + lines 5-6 English
                // band 3: line 7 Korean ("승인필수") + line 8 English
                let bands = [
                    ((gray.height() as f64 * 0.09) as u32, (gray.height() as f64 * 0.14) as u32),
                    ((gray.height() as f64 * 0.16) as u32, (gray.height() as f64 * 0.22) as u32),
                    ((gray.height() as f64 * 0.25) as u32, (gray.height() as f64 * 0.34) as u32),
                ];
                for (band_idx, (y0, y1)) in bands.into_iter().enumerate() {
                    let mut dark_pixels = 0usize;
                    for y in y0..y1.min(gray.height()) {
                        for x in 0..gray.width() {
                            if gray.get_pixel(x, y)[0] < 180 {
                                dark_pixels += 1;
                            }
                        }
                    }
                    assert!(
                        dark_pixels > 40,
                        "rendered PDF band {band_idx} (y={y0}..{y1}) had only {dark_pixels} dark pixels — font rendering aborted"
                    );
                }
            }
        }
    }
}
