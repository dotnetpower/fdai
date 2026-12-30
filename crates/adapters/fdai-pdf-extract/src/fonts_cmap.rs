// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Font CMap (`/ToUnicode`), `/Encoding` (`/Differences`), Adobe Glyph List (AGL) fallback,
//! and explicit per-glyph provenance tracking (`GlyphSource`).

use crate::pdf_core::{parse_hex_string, PdfDocument, PdfVal};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Exact provenance of each decoded character so heuristic/unknown characters
/// are never silently conflated with authoritative `/ToUnicode` declarations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlyphSource {
    ToUnicode,
    Encoding,
    AglTable,
    Heuristic,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct DecodedChar {
    pub text: String,
    pub source: GlyphSource,
    /// Glyph advance width in 1/1000 em units (from `/Widths`, CID `/W`, or fallback).
    pub width_1000: f64,
}

#[derive(Clone, Debug, Default)]
pub struct FontMapper {
    pub base_font: String,
    pub is_identity_two_byte: bool,
    pub to_unicode_1byte: BTreeMap<u8, String>,
    pub to_unicode_2byte: BTreeMap<u16, String>,
    pub differences: BTreeMap<u8, String>,
    pub base_encoding: String,
    pub widths_1byte: BTreeMap<u8, f64>,
    pub widths_2byte: BTreeMap<u16, f64>,
    pub default_width_1000: f64,
}

impl FontMapper {
    #[must_use]
    pub fn from_font_dict(
        doc: &PdfDocument,
        font_dict: &BTreeMap<String, PdfVal>,
        unsupported_filters: &mut Vec<String>,
    ) -> Self {
        let base_font = font_dict
            .get("BaseFont")
            .and_then(|v| doc.resolve(v).as_name())
            .unwrap_or("Helvetica")
            .to_string();

        let subtype = font_dict
            .get("Subtype")
            .and_then(|v| doc.resolve(v).as_name())
            .unwrap_or("");
        let enc_name = font_dict
            .get("Encoding")
            .and_then(|v| doc.resolve(v).as_name())
            .unwrap_or("");
        let is_identity_two_byte = subtype == "Type0"
            || enc_name.starts_with("Identity-")
            || enc_name.contains("UCS2");

        let mut mapper = Self {
            base_font,
            is_identity_two_byte,
            base_encoding: enc_name.to_string(),
            default_width_1000: if is_identity_two_byte { 1000.0 } else { 520.0 },
            ..Self::default()
        };

        // Parse simple font /FirstChar + /Widths metric table.
        if let (Some(first_char), Some(widths_arr)) = (
            font_dict
                .get("FirstChar")
                .and_then(|v| doc.resolve(v).as_i64())
                .and_then(|v| u8::try_from(v).ok()),
            font_dict
                .get("Widths")
                .and_then(|v| doc.resolve(v).as_array()),
        ) {
            for (offset, item) in widths_arr.iter().enumerate() {
                if let (Ok(off_u8), Some(w)) = (u8::try_from(offset), item.as_f64()) {
                    if let Some(code) = first_char.checked_add(off_u8) {
                        if w > 0.0 && w <= 2500.0 {
                            mapper.widths_1byte.insert(code, w);
                        }
                    }
                }
            }
        }

        // Parse Type0 /DescendantFonts CIDFont /DW and /W metric arrays.
        if let Some(desc_arr) = font_dict
            .get("DescendantFonts")
            .and_then(|v| doc.resolve(v).as_array())
        {
            if let Some(cid_dict) = desc_arr.first().and_then(|v| doc.resolve_dict(v)) {
                if let Some(dw) = cid_dict.get("DW").and_then(|v| doc.resolve(v).as_f64()) {
                    if dw > 0.0 && dw <= 2500.0 {
                        mapper.default_width_1000 = dw;
                    }
                }
                if let Some(w_arr) = cid_dict.get("W").and_then(|v| doc.resolve(v).as_array()) {
                    parse_cid_w_array(doc, w_arr, &mut mapper.widths_2byte);
                }
            }
        }

        // Parse /ToUnicode CMap if present.
        if let Some(tu_val) = font_dict.get("ToUnicode") {
            if let Ok(cmap_bytes) = doc.decode_stream_val(tu_val, unsupported_filters) {
                parse_tounicode_cmap(&cmap_bytes, &mut mapper);
            }
        }

        // Parse /Encoding dictionary /Differences if present.
        if let Some(enc_val) = font_dict.get("Encoding") {
            if let Some(enc_dict) = doc.resolve_dict(enc_val) {
                if let Some(base) = enc_dict.get("BaseEncoding").and_then(PdfVal::as_name) {
                    mapper.base_encoding = base.to_string();
                }
                if let Some(diffs) = enc_dict.get("Differences").and_then(|v| doc.resolve(v).as_array()) {
                    let mut code: u8 = 0;
                    for item in diffs {
                        match item {
                            PdfVal::Int(n) => {
                                if let Ok(c) = u8::try_from(*n) {
                                    code = c;
                                }
                            }
                            PdfVal::Name(gname) => {
                                mapper.differences.insert(code, gname.clone());
                                code = code.wrapping_add(1);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        mapper
    }

    #[must_use]
    pub fn decode_bytes(&self, bytes: &[u8]) -> Vec<DecodedChar> {
        let mut out = Vec::new();
        let use_two_byte = self.is_identity_two_byte || !self.to_unicode_2byte.is_empty();

        if use_two_byte && bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
            for pair in bytes.as_chunks::<2>().0 {
                let code = u16::from_be_bytes([pair[0], pair[1]]);
                let fallback_w = if self.default_width_1000 > 0.0 {
                    self.default_width_1000
                } else {
                    960.0
                };
                let width_1000 = self.widths_2byte.get(&code).copied().unwrap_or(fallback_w);
                if let Some(mapped) = self.to_unicode_2byte.get(&code) {
                    out.push(DecodedChar {
                        text: mapped.clone(),
                        source: GlyphSource::ToUnicode,
                        width_1000,
                    });
                } else if let Some(ch) = char::from_u32(u32::from(code)) {
                    if !ch.is_control() {
                        out.push(DecodedChar {
                            text: ch.to_string(),
                            source: GlyphSource::Heuristic,
                            width_1000,
                        });
                    } else {
                        out.push(DecodedChar {
                            text: String::from("\u{FFFD}"),
                            source: GlyphSource::Unknown,
                            width_1000,
                        });
                    }
                } else {
                    out.push(DecodedChar {
                        text: String::from("\u{FFFD}"),
                        source: GlyphSource::Unknown,
                        width_1000,
                    });
                }
            }
            return out;
        }

        for &b in bytes {
            let width_1000 = self
                .widths_1byte
                .get(&b)
                .copied()
                .unwrap_or_else(|| default_single_byte_width(b));
            if let Some(mapped) = self.to_unicode_1byte.get(&b) {
                out.push(DecodedChar {
                    text: mapped.clone(),
                    source: GlyphSource::ToUnicode,
                    width_1000,
                });
                continue;
            }
            if let Some(gname) = self.differences.get(&b) {
                if let Some(resolved) = resolve_agl_glyph_name(gname) {
                    out.push(DecodedChar {
                        text: resolved,
                        source: GlyphSource::AglTable,
                        width_1000,
                    });
                } else {
                    out.push(DecodedChar {
                        text: String::from("\u{FFFD}"),
                        source: GlyphSource::Unknown,
                        width_1000,
                    });
                }
                continue;
            }
            if (0x20..=0x7E).contains(&b) {
                out.push(DecodedChar {
                    text: char::from(b).to_string(),
                    source: GlyphSource::Encoding,
                    width_1000,
                });
            } else if let Some(ch) = winansi_high_byte(b) {
                out.push(DecodedChar {
                    text: ch.to_string(),
                    source: GlyphSource::Encoding,
                    width_1000,
                });
            } else if b == b'\t' || b == b'\n' || b == b'\r' {
                out.push(DecodedChar {
                    text: String::from(" "),
                    source: GlyphSource::Encoding,
                    width_1000: 278.0,
                });
            } else {
                out.push(DecodedChar {
                    text: String::from("\u{FFFD}"),
                    source: GlyphSource::Unknown,
                    width_1000,
                });
            }
        }
        out
    }
}

fn parse_cid_w_array(doc: &PdfDocument, arr: &[PdfVal], out: &mut BTreeMap<u16, f64>) {
    let mut i = 0usize;
    while i + 1 < arr.len() {
        let Some(c_first) = arr[i].as_i64().and_then(|v| u16::try_from(v).ok()) else {
            i += 1;
            continue;
        };
        let next = doc.resolve(&arr[i + 1]);
        if let Some(sub_arr) = next.as_array() {
            for (off, wv) in sub_arr.iter().enumerate() {
                if let (Ok(off_u16), Some(w)) = (u16::try_from(off), wv.as_f64()) {
                    if let Some(cid) = c_first.checked_add(off_u16) {
                        if w > 0.0 && w <= 2500.0 {
                            out.insert(cid, w);
                        }
                    }
                }
            }
            i += 2;
        } else if i + 2 < arr.len() {
            if let (Some(c_last), Some(w)) = (
                next.as_i64().and_then(|v| u16::try_from(v).ok()),
                arr[i + 2].as_f64(),
            ) {
                if w > 0.0 && w <= 2500.0 {
                    let span = c_last.saturating_sub(c_first).min(1024);
                    for d in 0..=span {
                        out.insert(c_first.saturating_add(d), w);
                    }
                }
            }
            i += 3;
        } else {
            break;
        }
    }
}

fn default_single_byte_width(b: u8) -> f64 {
    match b {
        b' ' => 278.0,
        b'i' | b'l' | b'I' | b'.' | b',' | b':' | b';' | b'!' | b'|' | b'\'' => 278.0,
        b't' | b'f' | b'j' | b'r' | b'(' | b')' | b'[' | b']' | b'-' => 333.0,
        b'm' | b'w' | b'M' | b'W' | b'%' | b'@' => 833.0,
        b'A'..=b'Z' => 667.0,
        b'0'..=b'9' => 556.0,
        _ => 520.0,
    }
}

fn parse_tounicode_cmap(cmap: &[u8], mapper: &mut FontMapper) {
    let text = String::from_utf8_lossy(cmap);
    let mut in_bfchar = false;
    let mut in_bfrange = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.ends_with("beginbfchar") {
            in_bfchar = true;
            continue;
        }
        if line.starts_with("endbfchar") {
            in_bfchar = false;
            continue;
        }
        if line.ends_with("beginbfrange") {
            in_bfrange = true;
            continue;
        }
        if line.starts_with("endbfrange") {
            in_bfrange = false;
            continue;
        }
        if in_bfchar {
            let hexes = extract_hex_tokens(line.as_bytes());
            if hexes.len() >= 2 {
                insert_cmap_mapping(&hexes[0], &hexes[1], mapper);
            }
        } else if in_bfrange {
            let hexes = extract_hex_tokens(line.as_bytes());
            if hexes.len() >= 3 {
                let start_code = bytes_to_u32(&hexes[0]);
                let end_code = bytes_to_u32(&hexes[1]);
                let span = end_code.saturating_sub(start_code).min(512);
                if line.contains('[') {
                    // Explicit array of destination hex strings
                    for i in 0..=span {
                        let Some(dst) = hexes.get(2 + i as usize) else {
                            break;
                        };
                        let src_bytes = u32_to_code_bytes(start_code + i, hexes[0].len());
                        insert_cmap_mapping(&src_bytes, dst, mapper);
                    }
                } else {
                    let mut dst_base = bytes_to_u32(&hexes[2]);
                    for i in 0..=span {
                        let src_bytes = u32_to_code_bytes(start_code + i, hexes[0].len());
                        let dst_bytes = u32_to_code_bytes(dst_base, hexes[2].len().max(2));
                        insert_cmap_mapping(&src_bytes, &dst_bytes, mapper);
                        dst_base = dst_base.saturating_add(1);
                    }
                }
            }
        }
    }
}

fn extract_hex_tokens(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        if bytes[pos] == b'<' && bytes.get(pos + 1) != Some(&b'<') {
            out.push(parse_hex_string(bytes, &mut pos));
        } else {
            pos += 1;
        }
    }
    out
}

fn insert_cmap_mapping(src: &[u8], dst: &[u8], mapper: &mut FontMapper) {
    let decoded = decode_utf16be_bytes(dst);
    if decoded.is_empty() {
        return;
    }
    if src.len() == 1 {
        mapper.to_unicode_1byte.insert(src[0], decoded);
    } else if src.len() == 2 {
        let code = u16::from_be_bytes([src[0], src[1]]);
        mapper.to_unicode_2byte.insert(code, decoded);
    }
}

fn decode_utf16be_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.len() == 1 {
        return char::from(bytes[0]).to_string();
    }
    let u16s: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_be_bytes([p[0], p[1]]))
        .collect();
    char::decode_utf16(u16s)
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}

fn bytes_to_u32(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .take(4)
        .fold(0u32, |acc, &b| (acc << 8) | u32::from(b))
}

fn u32_to_code_bytes(val: u32, len: usize) -> Vec<u8> {
    if len <= 1 {
        vec![(val & 0xFF) as u8]
    } else {
        vec![((val >> 8) & 0xFF) as u8, (val & 0xFF) as u8]
    }
}

fn resolve_agl_glyph_name(name: &str) -> Option<String> {
    if let Some(hex) = name.strip_prefix("uni") {
        if hex.len() == 4 {
            if let Ok(cp) = u32::from_str_radix(hex, 16) {
                return char::from_u32(cp).map(|c| c.to_string());
            }
        }
    }
    let ch = match name {
        "space" => " ",
        "exclam" => "!",
        "quotedbl" => "\"",
        "numbersign" => "#",
        "dollar" => "$",
        "percent" => "%",
        "ampersand" => "&",
        "quotesingle" | "quoteright" => "'",
        "parenleft" => "(",
        "parenright" => ")",
        "asterisk" => "*",
        "plus" => "+",
        "comma" => ",",
        "hyphen" | "minus" | "endash" | "emdash" => "-",
        "period" => ".",
        "slash" => "/",
        "colon" => ":",
        "semicolon" => ";",
        "less" => "<",
        "equal" => "=",
        "greater" => ">",
        "question" => "?",
        "at" => "@",
        "bracketleft" => "[",
        "backslash" => "\\",
        "bracketright" => "]",
        "underscore" => "_",
        "bullet" => "•",
        "plusminus" => "±",
        "multiply" => "×",
        "divide" => "÷",
        "lessequal" => "≤",
        "greaterequal" => "≥",
        "notequal" => "≠",
        "degree" => "°",
        "mu" => "μ",
        "fi" => "fi",
        "fl" => "fl",
        "ffi" => "ffi",
        "ffl" => "ffl",
        "zero" => "0",
        "one" => "1",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        single if single.len() == 1 => single,
        _ => return None,
    };
    Some(ch.to_string())
}

fn winansi_high_byte(b: u8) -> Option<char> {
    let ch = match b {
        0x80 => '€',
        0x85 => '…',
        0x91 | 0x92 => '\'',
        0x93 | 0x94 => '"',
        0x95 => '•',
        0x96 | 0x97 => '-',
        0xA0 => ' ',
        0xA2 => '¢',
        0xA3 => '£',
        0xA5 => '¥',
        0xA7 => '§',
        0xA9 => '©',
        0xAE => '®',
        0xB0 => '°',
        0xB1 => '±',
        0xB5 => 'µ',
        0xB7 => '·',
        0xD7 => '×',
        0xF7 => '÷',
        0xC0..=0xFF => char::from(b),
        _ => return None,
    };
    Some(ch)
}
