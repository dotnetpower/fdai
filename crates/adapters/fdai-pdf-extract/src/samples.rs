// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Built-in deterministic benchmark sample generators (zero external fixtures required).

use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchmarkSampleDescriptor {
    pub id: String,
    pub label_ko: String,
    pub label_en: String,
    pub description_ko: String,
    pub description_en: String,
    pub filename: String,
    pub media_type: String,
    pub expected_route: String,
    pub size_bytes: usize,
}

#[must_use]
pub fn list_benchmark_samples() -> Vec<BenchmarkSampleDescriptor> {
    vec![
        BenchmarkSampleDescriptor {
            id: String::from("ko-en-runbook-pdf"),
            label_ko: String::from("한글+영문 운영 런북 (PDF)"),
            label_en: String::from("Korean + English Runbook (PDF)"),
            description_ko: String::from(
                "ToUnicode CMap 및 다단락 텍스트가 포함된 Born-Digital PDF (네이티브 파싱 경로)",
            ),
            description_en: String::from(
                "Born-digital PDF with ToUnicode CMap and bilingual paragraphs (native parser path)",
            ),
            filename: String::from("sample-ko-en-runbook.pdf"),
            media_type: String::from("application/pdf"),
            expected_route: String::from("native_text"),
            size_bytes: build_ko_en_runbook_pdf().len(),
        },
        BenchmarkSampleDescriptor {
            id: String::from("structured-table-pdf"),
            label_ko: String::from("SLO 지표 표 보고서 (PDF)"),
            label_en: String::from("SLO Metrics Table Report (PDF)"),
            description_ko: String::from(
                "격자선과 수치/백분율 다열 표가 포함된 보고서 PDF (표 구조 복원 검증)",
            ),
            description_en: String::from(
                "Report PDF containing ruled multi-column numeric/percentage tables (table recovery check)",
            ),
            filename: String::from("sample-slo-table-report.pdf"),
            media_type: String::from("application/pdf"),
            expected_route: String::from("native_text"),
            size_bytes: build_structured_table_pdf().len(),
        },
        BenchmarkSampleDescriptor {
            id: String::from("scanned-image-png"),
            label_ko: String::from("스캔 장애 보고서 이미지 (PNG)"),
            label_en: String::from("Scanned Incident Report (PNG)"),
            description_ko: String::from(
                "텍스트 레이어가 없는 고대비 스캔 PNG 이미지 (로컬 Rust OCR 실행 경로 검증)",
            ),
            description_en: String::from(
                "High-contrast scanned PNG without native text layer (local Rust OCR execution check)",
            ),
            filename: String::from("sample-scanned-incident.png"),
            media_type: String::from("image/png"),
            expected_route: String::from("ocr_fallback"),
            size_bytes: build_scanned_incident_png().len(),
        },
    ]
}

#[must_use]
pub fn build_benchmark_sample_bytes(sample_id: &str) -> Option<(String, String, Vec<u8>)> {
    match sample_id.trim() {
        "ko-en-runbook-pdf" => Some((
            String::from("sample-ko-en-runbook.pdf"),
            String::from("application/pdf"),
            build_ko_en_runbook_pdf(),
        )),
        "structured-table-pdf" => Some((
            String::from("sample-slo-table-report.pdf"),
            String::from("application/pdf"),
            build_structured_table_pdf(),
        )),
        "scanned-image-png" => Some((
            String::from("sample-scanned-incident.png"),
            String::from("image/png"),
            build_scanned_incident_png(),
        )),
        _ => None,
    }
}

#[must_use]
pub fn build_ko_en_runbook_pdf() -> Vec<u8> {
    // 14 Hangul syllables encoded as 1-byte codes 0x01..=0x0E with an embedded
    // PDF 1.4 Type3 vector font + authoritative /ToUnicode CMap so every PDF
    // rasterizer (gs, pdftoppm, browsers) renders crisp Korean glyphs without
    // external system font dependencies while exercising real CMap decoding.
    const KOREAN_GLYPHS: [(u8, char); 14] = [
        (0x01, '운'),
        (0x02, '영'),
        (0x03, '런'),
        (0x04, '북'),
        (0x05, '장'),
        (0x06, '애'),
        (0x07, '대'),
        (0x08, '응'),
        (0x09, '절'),
        (0x0A, '차'),
        (0x0B, '승'),
        (0x0C, '인'),
        (0x0D, '필'),
        (0x0E, '수'),
    ];

    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         1 begincodespacerange\n<00> <FF>\nendcodespacerange\n\
         14 beginbfchar\n",
    );
    for (code, ch) in KOREAN_GLYPHS {
        cmap.push_str(&format!("<{code:02X}> <{:04X}>\n", ch as u32));
    }
    cmap.push_str("endbfchar\nendcmap\nend end\n");

    let content = concat!(
        "0 0 0 RG 0 0 0 rg\n",
        "BT /F1 18 Tf 48 730 Td (FDAI AKS Incident Runbook v2.4) Tj ET\n",
        "BT /F2 14 Tf 48 698 Td <01020304> Tj ET\n",
        "BT /F1 11 Tf 48 666 Td (Scope: prod-core-kr / aks-prod-02 / SLO 99.95%) Tj ET\n",
        "BT /F2 13 Tf 48 640 Td <05060708090A> Tj ET\n",
        "BT /F1 11 Tf 48 614 Td (1. Verify node pool CPU saturation and pending pods before scale-out.) Tj ET\n",
        "BT /F1 11 Tf 48 594 Td (2. Check blast radius, dry-run diff, and idempotency lock key.) Tj ET\n",
        "BT /F2 13 Tf 48 566 Td <0B0C0D0E> Tj ET\n",
        "BT /F1 11 Tf 48 540 Td (3. Verify post-action health via independent authoritative telemetry.) Tj ET\n"
    );
    let flated = zlib_compress(content.as_bytes());

    // Objects 8..=21 hold Type3 /CharProcs streams for /g01..=/g0E.
    let mut char_procs_entries = String::new();
    let mut diff_entries = String::from("1");
    let mut widths_entries = String::new();
    let mut glyph_objs: Vec<Vec<u8>> = Vec::with_capacity(KOREAN_GLYPHS.len());
    for (idx, (code, ch)) in KOREAN_GLYPHS.iter().enumerate() {
        let obj_num = 8 + idx;
        char_procs_entries.push_str(&format!(" /g{code:02X} {obj_num} 0 R"));
        diff_entries.push_str(&format!(" /g{code:02X}"));
        if !widths_entries.is_empty() {
            widths_entries.push(' ');
        }
        widths_entries.push_str("960");
        let stream = build_hangul_type3_charproc(*ch);
        glyph_objs.push(make_stream_obj(
            format!("<< /Length {} >>", stream.len()).as_bytes(),
            stream.as_bytes(),
        ));
    }

    let type3_font_dict = format!(
        "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1000 1000] \
         /FontMatrix [0.001 0 0 0.001 0 0] \
         /CharProcs <<{char_procs_entries} >> \
         /Encoding << /Type /Encoding /Differences [{diff_entries}] >> \
         /FirstChar 1 /LastChar 14 /Widths [{widths_entries}] \
         /ToUnicode 7 0 R >>"
    );

    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>".to_vec(),
        make_stream_obj(
            format!("<< /Length {} /Filter /FlateDecode >>", flated.len()).as_bytes(),
            &flated,
        ),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        type3_font_dict.into_bytes(),
        make_stream_obj(
            format!("<< /Length {} >>", cmap.len()).as_bytes(),
            cmap.as_bytes(),
        ),
    ];
    objects.extend(glyph_objs);
    assemble_pdf_objects(&objects)
}

/// Generate a crisp PDF Type3 vector glyph stream for a Hangul syllable (U+AC00..=U+D7A3)
/// by decomposing Unicode choseong/jungseong/jongseong into geometric sans-serif strokes.
fn build_hangul_type3_charproc(ch: char) -> String {
    let mut s = String::from("960 0 0 0 960 920 d1\n64 w 0 J 0 j\n");
    let code = ch as u32;
    if !(0xAC00..=0xD7A3).contains(&code) {
        s.push_str("120 120 720 680 re S\n");
        return s;
    }
    let idx = code - 0xAC00;
    let cho = idx / (21 * 28);
    let jung = (idx % (21 * 28)) / 28;
    let jong = idx % 28;
    let has_jong = jong != 0;

    // Horizontal vowels: ㅗ(8), ㅛ(12), ㅜ(13), ㅠ(17), ㅡ(18)
    let is_horiz = matches!(jung, 8 | 12 | 13 | 17 | 18);

    if is_horiz {
        if has_jong {
            draw_hangul_consonant(&mut s, cho, 230.0, 560.0, 730.0, 860.0);
            draw_hangul_vowel(&mut s, jung, 100.0, 360.0, 860.0, 490.0);
            draw_hangul_jongseong(&mut s, jong, 200.0, 70.0, 760.0, 300.0);
        } else {
            draw_hangul_consonant(&mut s, cho, 200.0, 460.0, 760.0, 850.0);
            draw_hangul_vowel(&mut s, jung, 100.0, 140.0, 860.0, 380.0);
        }
    } else if has_jong {
        draw_hangul_consonant(&mut s, cho, 110.0, 430.0, 510.0, 840.0);
        draw_hangul_vowel(&mut s, jung, 560.0, 400.0, 870.0, 870.0);
        draw_hangul_jongseong(&mut s, jong, 160.0, 70.0, 840.0, 320.0);
    } else {
        draw_hangul_consonant(&mut s, cho, 100.0, 180.0, 510.0, 830.0);
        draw_hangul_vowel(&mut s, jung, 560.0, 100.0, 880.0, 870.0);
    }
    s
}

fn push_line(out: &mut String, x0: f64, y0: f64, x1: f64, y1: f64) {
    out.push_str(&format!("{x0:.0} {y0:.0} m {x1:.0} {y1:.0} l S\n"));
}

fn push_oval(out: &mut String, x0: f64, y0: f64, x1: f64, y1: f64) {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let rx = (x1 - x0) * 0.5;
    let ry = (y1 - y0) * 0.5;
    let kx = rx * 0.55228;
    let ky = ry * 0.55228;
    out.push_str(&format!(
        "{:.0} {:.0} m {:.0} {:.0} {:.0} {:.0} {:.0} {:.0} c \
         {:.0} {:.0} {:.0} {:.0} {:.0} {:.0} c \
         {:.0} {:.0} {:.0} {:.0} {:.0} {:.0} c \
         {:.0} {:.0} {:.0} {:.0} {:.0} {:.0} c h S\n",
        cx + rx,
        cy,
        cx + rx,
        cy + ky,
        cx + kx,
        cy + ry,
        cx,
        cy + ry,
        cx - kx,
        cy + ry,
        cx - rx,
        cy + ky,
        cx - rx,
        cy,
        cx - rx,
        cy - ky,
        cx - kx,
        cy - ry,
        cx,
        cy - ry,
        cx + kx,
        cy - ry,
        cx + rx,
        cy - ky,
        cx + rx,
        cy,
    ));
}

fn draw_hangul_consonant(out: &mut String, cho: u32, x0: f64, y0: f64, x1: f64, y1: f64) {
    let xm = (x0 + x1) * 0.5;
    let ym = (y0 + y1) * 0.5;
    let w = x1 - x0;
    let h = y1 - y0;
    match cho {
        0 | 1 => {
            // ㄱ / ㄲ
            out.push_str(&format!("{x0:.0} {y1:.0} m {x1:.0} {y1:.0} l {x1:.0} {y0:.0} l S\n"));
        }
        2 => {
            // ㄴ
            out.push_str(&format!("{x0:.0} {y1:.0} m {x0:.0} {y0:.0} l {x1:.0} {y0:.0} l S\n"));
        }
        3 | 4 => {
            // ㄷ / ㄸ
            out.push_str(&format!(
                "{x1:.0} {y1:.0} m {x0:.0} {y1:.0} l {x0:.0} {y0:.0} l {x1:.0} {y0:.0} l S\n"
            ));
        }
        5 => {
            // ㄹ
            out.push_str(&format!(
                "{x0:.0} {y1:.0} m {x1:.0} {y1:.0} l {x1:.0} {ym:.0} l {x0:.0} {ym:.0} l {x0:.0} {y0:.0} l {x1:.0} {y0:.0} l S\n"
            ));
        }
        6 => {
            // ㅁ
            out.push_str(&format!("{x0:.0} {y0:.0} {w:.0} {h:.0} re S\n"));
        }
        7 | 8 => {
            // ㅂ / ㅃ
            push_line(out, x0, y1, x0, y0);
            push_line(out, x1, y1, x1, y0);
            push_line(out, x0, ym, x1, ym);
            push_line(out, x0, y0, x1, y0);
        }
        9 | 10 => {
            // ㅅ / ㅆ
            push_line(out, xm, y1, x0, y0);
            push_line(out, xm, y0 + h * 0.62, x1, y0);
        }
        11 => {
            // ㅇ
            push_oval(out, x0 + w * 0.06, y0 + h * 0.06, x1 - w * 0.06, y1 - h * 0.06);
        }
        12 | 13 => {
            // ㅈ / ㅉ
            push_line(out, x0, y1, x1, y1);
            push_line(out, xm, y1, x0, y0);
            push_line(out, xm, y0 + h * 0.56, x1, y0);
        }
        14 => {
            // ㅊ
            let y_bar = y1 - h * 0.22;
            push_line(out, xm - w * 0.20, y1, xm + w * 0.20, y1);
            push_line(out, x0, y_bar, x1, y_bar);
            push_line(out, xm, y_bar, x0, y0);
            push_line(out, xm, y0 + h * 0.45, x1, y0);
        }
        15 => {
            // ㅋ
            out.push_str(&format!("{x0:.0} {y1:.0} m {x1:.0} {y1:.0} l {x1:.0} {y0:.0} l S\n"));
            push_line(out, x0, ym, x1, ym);
        }
        16 => {
            // ㅌ
            out.push_str(&format!(
                "{x1:.0} {y1:.0} m {x0:.0} {y1:.0} l {x0:.0} {y0:.0} l {x1:.0} {y0:.0} l S\n"
            ));
            push_line(out, x0, ym, x1, ym);
        }
        17 => {
            // ㅍ
            push_line(out, x0, y1, x1, y1);
            push_line(out, x0, y0, x1, y0);
            push_line(out, x0 + w * 0.28, y1, x0 + w * 0.28, y0);
            push_line(out, x0 + w * 0.72, y1, x0 + w * 0.72, y0);
        }
        _ => {
            // ㅎ
            let y_bar = y1 - h * 0.22;
            push_line(out, xm - w * 0.18, y1, xm + w * 0.18, y1);
            push_line(out, x0, y_bar, x1, y_bar);
            push_oval(out, x0 + w * 0.14, y0, x1 - w * 0.14, y_bar - h * 0.14);
        }
    }
}

fn draw_hangul_jongseong(out: &mut String, jong: u32, x0: f64, y0: f64, x1: f64, y1: f64) {
    let cho_equiv = match jong {
        1 | 2 => 0,     // ㄱ
        4 => 2,         // ㄴ
        7 => 3,         // ㄷ
        8 => 5,         // ㄹ
        16 => 6,        // ㅁ
        17 => 7,        // ㅂ
        19 | 20 => 9,   // ㅅ
        21 => 11,       // ㅇ
        22 => 12,       // ㅈ
        23 => 14,       // ㅊ
        24 => 15,       // ㅋ
        25 => 16,       // ㅌ
        26 => 17,       // ㅍ
        _ => 18,        // ㅎ
    };
    draw_hangul_consonant(out, cho_equiv, x0, y0, x1, y1);
}

fn draw_hangul_vowel(out: &mut String, jung: u32, x0: f64, y0: f64, x1: f64, y1: f64) {
    let xm = (x0 + x1) * 0.5;
    let ym = (y0 + y1) * 0.5;
    let w = x1 - x0;
    let h = y1 - y0;
    match jung {
        0 => {
            // ㅏ
            let xv = x0 + w * 0.35;
            push_line(out, xv, y0, xv, y1);
            push_line(out, xv, ym, x1, ym);
        }
        1 => {
            // ㅐ
            let xv1 = x0 + w * 0.25;
            let xv2 = x0 + w * 0.80;
            push_line(out, xv1, y0, xv1, y1);
            push_line(out, xv2, y0, xv2, y1);
            push_line(out, xv1, ym, xv2, ym);
        }
        4 => {
            // ㅓ
            let xv = x0 + w * 0.68;
            push_line(out, xv, y0, xv, y1);
            push_line(out, x0, ym, xv, ym);
        }
        5 => {
            // ㅔ
            let xv1 = x0 + w * 0.45;
            let xv2 = x0 + w * 0.86;
            push_line(out, x0, ym, xv1, ym);
            push_line(out, xv1, y0, xv1, y1);
            push_line(out, xv2, y0, xv2, y1);
        }
        6 => {
            // ㅕ
            let xv = x0 + w * 0.68;
            push_line(out, xv, y0, xv, y1);
            push_line(out, x0, ym + h * 0.16, xv, ym + h * 0.16);
            push_line(out, x0, ym - h * 0.16, xv, ym - h * 0.16);
        }
        8 => {
            // ㅗ
            let yb = y0 + h * 0.25;
            push_line(out, x0, yb, x1, yb);
            push_line(out, xm, yb, xm, y1);
        }
        13 => {
            // ㅜ
            let yt = y1 - h * 0.20;
            push_line(out, x0, yt, x1, yt);
            push_line(out, xm, yt, xm, y0);
        }
        18 => {
            // ㅡ
            push_line(out, x0, ym, x1, ym);
        }
        _ => {
            // ㅣ and fallback
            push_line(out, xm, y0, xm, y1);
        }
    }
}

#[must_use]
pub fn build_structured_table_pdf() -> Vec<u8> {
    let content = concat!(
        "BT /F1 16 Tf 48 736 Td (FDAI Quarterly SLO & Latency Benchmark) Tj ET\n",
        "BT /F1 10 Tf 48 712 Td (Service-level availability, p95 latency, and error budget metrics) Tj ET\n",
        "44 686 520 1 re f\n",
        "44 662 520 1 re f\n",
        "44 638 520 1 re f\n",
        "44 614 520 1 re f\n",
        "44 590 520 1 re f\n",
        "44 590 1 96 re f\n",
        "564 590 1 96 re f\n",
        "BT /F1 11 Tf 52 670 Td (Service) Tj ET\n",
        "BT /F1 11 Tf 210 670 Td (Availability) Tj ET\n",
        "BT /F1 11 Tf 340 670 Td (P95 Latency) Tj ET\n",
        "BT /F1 11 Tf 460 670 Td (Incidents) Tj ET\n",
        "BT /F1 10 Tf 52 646 Td (aks-prod-02) Tj ET\n",
        "BT /F1 10 Tf 210 646 Td (99.98%) Tj ET\n",
        "BT /F1 10 Tf 340 646 Td (142ms) Tj ET\n",
        "BT /F1 10 Tf 460 646 Td (2) Tj ET\n",
        "BT /F1 10 Tf 52 622 Td (api-gateway-kr) Tj ET\n",
        "BT /F1 10 Tf 210 622 Td (99.95%) Tj ET\n",
        "BT /F1 10 Tf 340 622 Td (89ms) Tj ET\n",
        "BT /F1 10 Tf 460 622 Td (1) Tj ET\n",
        "BT /F1 10 Tf 52 598 Td (postgres-primary) Tj ET\n",
        "BT /F1 10 Tf 210 598 Td (99.99%) Tj ET\n",
        "BT /F1 10 Tf 340 598 Td (18ms) Tj ET\n",
        "BT /F1 10 Tf 460 598 Td (0) Tj ET\n",
        "BT /F1 10 Tf 48 552 Td (Conclusion: All core workloads met quarterly SLO targets with zero severity-1 breaches.) Tj ET\n"
    );
    let flated = zlib_compress(content.as_bytes());
    assemble_pdf_objects(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_vec(),
        make_stream_obj(
            format!("<< /Length {} /Filter /FlateDecode >>", flated.len()).as_bytes(),
            &flated,
        ),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ])
}

#[must_use]
pub fn build_scanned_incident_png() -> Vec<u8> {
    let width: usize = 680;
    let height: usize = 260;
    let mut pixels = vec![255u8; width * height];

    let lines = [
        "FDAI OCR BENCHMARK",
        "AKS PROD 02 CPU 94",
        "SLO 99.95 LATENCY 185MS",
        "STATUS HEALTHY VERIFIED",
    ];
    let scale = 4usize;
    for (li, text) in lines.iter().enumerate() {
        let base_y = 28 + li * 54;
        let mut cur_x = 32usize;
        for ch in text.chars() {
            draw_bitmap_char(&mut pixels, width, height, cur_x, base_y, ch, scale);
            cur_x += 6 * scale + 3;
        }
    }
    encode_grayscale_png(width as u32, height as u32, &pixels)
}

fn draw_bitmap_char(
    pixels: &mut [u8],
    img_w: usize,
    img_h: usize,
    x0: usize,
    y0: usize,
    ch: char,
    scale: usize,
) {
    let glyph = bitmap_5x7(ch);
    for (ry, row_bits) in glyph.iter().enumerate() {
        for rx in 0..5usize {
            if (row_bits >> (4 - rx)) & 1 == 1 {
                for sy in 0..scale {
                    for sx in 0..scale {
                        let px = x0 + rx * scale + sx;
                        let py = y0 + ry * scale + sy;
                        if px < img_w && py < img_h {
                            pixels[py * img_w + px] = 18;
                        }
                    }
                }
            }
        }
    }
}

fn bitmap_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x11, 0x0E],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06],
        _ => [0x00; 7],
    }
}

fn encode_grayscale_png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut raw_scanlines = Vec::with_capacity((width as usize + 1) * height as usize);
    for row in pixels.chunks_exact(width as usize) {
        raw_scanlines.push(0u8);
        raw_scanlines.extend_from_slice(row);
    }
    let idat = zlib_compress(&raw_scanlines);

    let mut png = Vec::new();
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &idat);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn push_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(0);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for &b in kind.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if crc & 1 == 1 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_default()
}

fn make_stream_obj(dict: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(dict.len() + data.len() + 24);
    out.extend_from_slice(dict);
    out.extend_from_slice(b"\nstream\n");
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

fn assemble_pdf_objects(objs: &[Vec<u8>]) -> Vec<u8> {
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objs.len());
    for (idx, body) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    pdf
}
