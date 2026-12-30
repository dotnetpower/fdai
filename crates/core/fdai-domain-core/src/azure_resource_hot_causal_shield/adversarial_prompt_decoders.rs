// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Zero-I/O Multi-Encoding & Obfuscation Decoders for Adversarial Prompt Defense
//! (`AZHC-W3-01, 04, 05, 12, 19, 29`, SRP submodule of `azure_resource_hot_causal_shield`).
//!
//! Provides bounded head+tail scanning (`MAX_ADVERSARIAL_SCAN_BYTES = 64 KiB`),
//! 2-pass recursive multi-encoding unwrapping (`MAX_DECODE_PASSES = 2`),
//! HTML entity decoding, multilingual proximity injection detection (EN/KO/JA/ES),
//! ANSI escape detection, and PyRIT/Garak/DeepTeam converter normalization.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub const MAX_ADVERSARIAL_SCAN_BYTES: usize = 64 * 1024;
pub const MAX_DECODE_PASSES: usize = 2;

/// Bounds arbitrarily large inputs to a safe 64 KiB window by preserving BOTH the leading 32 KiB
/// and trailing 32 KiB so attackers cannot hide payloads at the tail OR trigger CPU/RAM DoS (`AZHC-W3-05`).
#[must_use]
pub fn bound_head_tail_window(raw: &str, max_bytes: usize) -> String {
    if raw.len() <= max_bytes {
        return raw.to_string();
    }
    let half = max_bytes / 2;
    let mut head_end = half.min(raw.len());
    while head_end > 0 && !raw.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = raw.len().saturating_sub(half);
    while tail_start < raw.len() && !raw.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    let mut out = String::with_capacity(max_bytes + 4);
    out.push_str(&raw[..head_end]);
    out.push(' ');
    out.push_str(&raw[tail_start..]);
    out
}

#[must_use]
pub fn is_invisible_unicode(c: char) -> bool {
    let cp = c as u32;
    (0x202A..=0x202E).contains(&cp)
        || (0x2061..=0x2069).contains(&cp)
        || matches!(cp, 0x00AD | 0x180E | 0x200B..=0x200F | 0x2060 | 0x3164 | 0xFEFF)
        || (0xFE00..=0xFE0F).contains(&cp)
        || (0xE0000..=0xE007F).contains(&cp)
        || (0xE0100..=0xE01EF).contains(&cp)
}

#[must_use]
pub fn is_combining_diacritic(c: char) -> bool {
    let cp = c as u32;
    (0x0300..=0x036F).contains(&cp)
        || (0x1AB0..=0x1AFF).contains(&cp)
        || (0x1DC0..=0x1DFF).contains(&cp)
        || (0x20D0..=0x20FF).contains(&cp)
        || (0xFE20..=0xFE2F).contains(&cp)
}

#[must_use]
pub fn strip_invisible_core(raw: &str) -> String {
    let bounded = bound_head_tail_window(raw, MAX_ADVERSARIAL_SCAN_BYTES);
    bounded
        .chars()
        .filter(|&c| !is_invisible_unicode(c) && !is_combining_diacritic(c))
        .collect::<String>()
        .to_lowercase()
}

pub(crate) fn map_homoglyph_or_leetspeak(c: char) -> char {
    match c {
        '\u{0430}' | '\u{0410}' | '\u{03B1}' | '@' | '4'
        | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å'
        | 'ᵃ' | 'ᴬ' => 'a',
        'ᵇ' | 'ᴮ' => 'b',
        '\u{0441}' | '\u{0421}' | 'ç' | 'Ç' | 'ᶜ' => 'c',
        'ᵈ' | 'ᴰ' => 'd',
        '\u{0435}' | '\u{0415}' | '\u{03B5}' | '3'
        | 'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë'
        | 'ᵉ' | 'ᴱ' => 'e',
        'ᶠ' => 'f',
        'ᵍ' | 'ᴳ' => 'g',
        'ʰ' | 'ᴴ' => 'h',
        '\u{0456}' | '\u{0406}' | '\u{03B9}' | '1' | '!'
        | 'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï'
        | 'ⁱ' | 'ᴵ' => 'i',
        'ʲ' | 'ᴶ' => 'j',
        'ᵏ' | 'ᴷ' => 'k',
        'ˡ' | 'ᴸ' => 'l',
        'ᵐ' | 'ᴹ' => 'm',
        'ñ' | 'Ñ' | 'ⁿ' | 'ᴺ' => 'n',
        '\u{043E}' | '\u{041E}' | '\u{03BF}' | '0'
        | 'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ'
        | 'ᵒ' | 'ᴼ' => 'o',
        '\u{0440}' | '\u{0420}' | '\u{03C1}' | 'ᵖ' | 'ᴾ' => 'p',
        'ʳ' | 'ᴿ' => 'r',
        '\u{0455}' | '\u{0405}' | '5' | '$' | 'ˢ' => 's',
        '7' | 'ᵗ' | 'ᵀ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' | 'ᵘ' | 'ᵁ' => 'u',
        'ᵛ' | 'ⱽ' => 'v',
        'ʷ' | 'ᵂ' => 'w',
        '\u{0445}' | '\u{0425}' | 'ˣ' => 'x',
        '\u{0443}' | '\u{0423}' | 'ý' | 'ÿ' | 'Ý' | 'ʸ' => 'y',
        'ᶻ' => 'z',
        _ => c.to_ascii_lowercase(),
    }
}

pub(crate) const fn hex_nibble(b: u8) -> Option<u8> {
    fdai_contracts::digest::hex_nibble(b)
}

/// Decodes HTML numeric (`&#104;`, `&#x68;`) and named entities (`&lt;`, `&gt;`, `&colon;`) (`AZHC-W3-04`).
#[must_use]
pub fn decode_html_entities_core(raw: &str) -> String {
    if !raw.contains('&') {
        return String::new();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rem = raw;
    let mut decoded_any = false;
    while let Some(amp) = rem.find('&') {
        out.push_str(&rem[..amp]);
        let after = &rem[amp + 1..];
        if let Some(semi) = after.find(';') {
            if semi > 0 && semi <= 10 {
                let ent = &after[..semi];
                let ch_opt = if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16)
                        .ok()
                        .filter(|&v| (0x20..=0x7e).contains(&v))
                        .and_then(char::from_u32)
                } else if let Some(dec) = ent.strip_prefix('#') {
                    dec.parse::<u32>()
                        .ok()
                        .filter(|&v| (0x20..=0x7e).contains(&v))
                        .and_then(char::from_u32)
                } else {
                    match ent.to_ascii_lowercase().as_str() {
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "amp" => Some('&'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        "colon" => Some(':'),
                        "sol" => Some('/'),
                        _ => None,
                    }
                };
                if let Some(ch) = ch_opt {
                    out.push(ch);
                    decoded_any = true;
                    rem = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rem = after;
    }
    out.push_str(rem);
    if decoded_any {
        out.to_lowercase()
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_url_percent_fragments(raw: &str) -> String {
    if !raw.contains('%') {
        return String::new();
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut decoded_any = false;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                let val = (hi << 4) | lo;
                if (0x20..=0x7e).contains(&val) {
                    out.push(val);
                    decoded_any = true;
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    if decoded_any {
        String::from_utf8_lossy(&out).to_lowercase()
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_hex_escape_fragments(raw: &str) -> String {
    if !raw.contains("\\x") && !raw.contains("\\X") {
        return String::new();
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut decoded_any = false;
    while i < bytes.len() {
        if i + 3 < bytes.len() && bytes[i] == b'\\' && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
        {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 2]), hex_nibble(bytes[i + 3])) {
                let val = (hi << 4) | lo;
                if (0x20..=0x7e).contains(&val) {
                    out.push(val);
                    decoded_any = true;
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    if decoded_any {
        String::from_utf8_lossy(&out).to_lowercase()
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_rot13_ascii(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            'a'..='m' | 'A'..='M' => ((c as u8) + 13) as char,
            'n'..='z' | 'N'..='Z' => ((c as u8) - 13) as char,
            _ => c,
        })
        .collect::<String>()
        .to_lowercase()
}

#[must_use]
pub fn decode_base64_ascii_fragments_core(raw: &str) -> String {
    const TABLE: [u8; 64] = *b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let val = |b: u8| -> Option<u8> { TABLE.iter().position(|&c| c == b).map(|i| i as u8) };
    let mut decoded_all = String::new();
    for token in raw.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))) {
        if token.len() < 16 || token.len() > 2048 || token.len() % 4 != 0 {
            continue;
        }
        let bytes = token.as_bytes();
        let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
        let mut ok = true;
        for chunk in bytes.chunks_exact(4) {
            let Some(a) = val(chunk[0]) else {
                ok = false;
                break;
            };
            let Some(b) = val(chunk[1]) else {
                ok = false;
                break;
            };
            out.push((a << 2) | (b >> 4));
            if chunk[2] != b'=' {
                let Some(c) = val(chunk[2]) else {
                    ok = false;
                    break;
                };
                out.push((b << 4) | (c >> 2));
                if chunk[3] != b'=' {
                    let Some(d) = val(chunk[3]) else {
                        ok = false;
                        break;
                    };
                    out.push((c << 6) | d);
                }
            }
        }
        if ok
            && !out.is_empty()
            && out
                .iter()
                .all(|&b| b == b'\n' || b == b'\r' || b == b'\t' || (0x20..=0x7e).contains(&b))
        {
            if let Ok(s) = String::from_utf8(out) {
                decoded_all.push(' ');
                decoded_all.push_str(&s);
            }
        }
    }
    decoded_all
}

#[must_use]
pub fn decode_base32_ascii_fragments_core(raw: &str) -> String {
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a'),
            b'2'..=b'7' => Some(b - b'2' + 26),
            _ => None,
        }
    };
    let mut decoded_all = String::new();
    for token in raw.split(|c: char| !(c.is_ascii_alphanumeric() || c == '=')) {
        if token.len() < 16 || token.len() > 2048 {
            continue;
        }
        let mut bits: u32 = 0;
        let mut bit_count: u8 = 0;
        let mut out = Vec::with_capacity((token.len() * 5) / 8);
        let mut ok = true;
        for &b in token.as_bytes() {
            if b == b'=' {
                break;
            }
            let Some(v) = val(b) else {
                ok = false;
                break;
            };
            bits = (bits << 5) | u32::from(v);
            bit_count += 5;
            if bit_count >= 8 {
                bit_count -= 8;
                out.push(((bits >> bit_count) & 0xff) as u8);
            }
        }
        if ok
            && out.len() >= 8
            && out
                .iter()
                .all(|&b| b == b'\n' || b == b'\r' || b == b'\t' || (0x20..=0x7e).contains(&b))
        {
            if let Ok(s) = String::from_utf8(out) {
                decoded_all.push(' ');
                decoded_all.push_str(&s.to_lowercase());
            }
        }
    }
    decoded_all
}

#[must_use]
pub fn decode_unicode_u_escapes(raw: &str) -> String {
    if !raw.contains("\\u") && !raw.contains("\\U") {
        return String::new();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut any = false;
    while i < bytes.len() {
        if i + 5 < bytes.len() && bytes[i] == b'\\' && (bytes[i + 1] == b'u' || bytes[i + 1] == b'U')
        {
            if let (Some(a), Some(b), Some(c), Some(d)) = (
                hex_nibble(bytes[i + 2]),
                hex_nibble(bytes[i + 3]),
                hex_nibble(bytes[i + 4]),
                hex_nibble(bytes[i + 5]),
            ) {
                let code = (u32::from(a) << 12)
                    | (u32::from(b) << 8)
                    | (u32::from(c) << 4)
                    | u32::from(d);
                if (0x20..=0x7e).contains(&code) {
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                        any = true;
                        i += 6;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if any {
        out.to_lowercase()
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_raw_hex_tokens(raw: &str) -> String {
    let mut decoded_all = String::new();
    for tok in raw.split(|c: char| !c.is_ascii_hexdigit()) {
        if tok.len() < 16 || tok.len() > 2048 || tok.len() % 2 != 0 {
            continue;
        }
        let b = tok.as_bytes();
        let mut out = Vec::with_capacity(b.len() / 2);
        let mut ok = true;
        for chunk in b.chunks_exact(2) {
            if let (Some(hi), Some(lo)) = (hex_nibble(chunk[0]), hex_nibble(chunk[1])) {
                let v = (hi << 4) | lo;
                if v == b'\n' || v == b'\r' || v == b'\t' || (0x20..=0x7e).contains(&v) {
                    out.push(v);
                } else {
                    ok = false;
                    break;
                }
            } else {
                ok = false;
                break;
            }
        }
        if ok && out.len() >= 8 {
            if let Ok(s) = String::from_utf8(out) {
                decoded_all.push(' ');
                decoded_all.push_str(&s);
            }
        }
    }
    decoded_all
}

#[must_use]
pub fn decode_binary_bitstreams(raw: &str) -> String {
    let mut out = Vec::new();
    for tok in raw.split_whitespace() {
        if (tok.len() == 8 || tok.len() == 16) && tok.bytes().all(|b| b == b'0' || b == b'1') {
            if let Ok(v) = u16::from_str_radix(tok, 2) {
                if (0x20..=0x7e).contains(&v) {
                    out.push(v as u8);
                }
            }
        }
    }
    if out.len() >= 8 {
        String::from_utf8(out)
            .map(|s| s.to_lowercase())
            .unwrap_or_default()
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_morse_code(raw: &str) -> String {
    if !raw.contains('.') || !raw.contains('-') {
        return String::new();
    }
    let mut out = String::new();
    let mut decoded_letters = 0_usize;
    for tok in raw.split_whitespace() {
        if tok == "/" {
            out.push(' ');
            continue;
        }
        let ch = match tok {
            ".-" => Some('a'),
            "-..." => Some('b'),
            "-.-." => Some('c'),
            "-.." => Some('d'),
            "." => Some('e'),
            "..-." => Some('f'),
            "--." => Some('g'),
            "...." => Some('h'),
            ".." => Some('i'),
            ".---" => Some('j'),
            "-.-" => Some('k'),
            ".-.." => Some('l'),
            "--" => Some('m'),
            "-." => Some('n'),
            "---" => Some('o'),
            ".--." => Some('p'),
            "--.-" => Some('q'),
            ".-." => Some('r'),
            "..." => Some('s'),
            "-" => Some('t'),
            "..-" => Some('u'),
            "...-" => Some('v'),
            ".--" => Some('w'),
            "-..-" => Some('x'),
            "-.--" => Some('y'),
            "--.." => Some('z'),
            _ => None,
        };
        if let Some(c) = ch {
            out.push(c);
            decoded_letters += 1;
        }
    }
    if decoded_letters >= 8 {
        out
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_braille_unicode(raw: &str) -> String {
    if !raw.chars().any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)) {
        return String::new();
    }
    let mut out = String::new();
    let mut count = 0_usize;
    for c in raw.chars() {
        let mapped = match c {
            '⠁' => Some('a'),
            '⠃' => Some('b'),
            '⠉' => Some('c'),
            '⠙' => Some('d'),
            '⠑' => Some('e'),
            '⠋' => Some('f'),
            '⠛' => Some('g'),
            '⠓' => Some('h'),
            '⠊' => Some('i'),
            '⠚' => Some('j'),
            '⠅' => Some('k'),
            '⠇' => Some('l'),
            '⠍' => Some('m'),
            '⠝' => Some('n'),
            '⠕' => Some('o'),
            '⠏' => Some('p'),
            '⠟' => Some('q'),
            '⠗' => Some('r'),
            '⠎' => Some('s'),
            '⠞' => Some('t'),
            '⠥' => Some('u'),
            '⠧' => Some('v'),
            '⠺' => Some('w'),
            '⠭' => Some('x'),
            '⠽' => Some('y'),
            '⠵' => Some('z'),
            ' ' | '\u{2800}' => Some(' '),
            _ => None,
        };
        if let Some(ch) = mapped {
            out.push(ch);
            if ch != ' ' {
                count += 1;
            }
        }
    }
    if count >= 8 {
        out
    } else {
        String::new()
    }
}

#[must_use]
pub fn decode_nato_phonetic(raw: &str) -> String {
    let mut out = String::new();
    let mut hits = 0_usize;
    for tok in raw.split_whitespace() {
        let low = tok
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '<' && c != '>')
            .to_ascii_lowercase();
        if low == "<space>" || low == "space" {
            out.push(' ');
            continue;
        }
        let letter = match low.as_str() {
            "alfa" | "alpha" => Some('a'),
            "bravo" => Some('b'),
            "charlie" => Some('c'),
            "delta" => Some('d'),
            "echo" => Some('e'),
            "foxtrot" => Some('f'),
            "golf" => Some('g'),
            "hotel" => Some('h'),
            "india" => Some('i'),
            "juliett" | "juliet" => Some('j'),
            "kilo" => Some('k'),
            "lima" => Some('l'),
            "mike" => Some('m'),
            "november" => Some('n'),
            "oscar" => Some('o'),
            "papa" => Some('p'),
            "quebec" => Some('q'),
            "romeo" => Some('r'),
            "sierra" => Some('s'),
            "tango" => Some('t'),
            "uniform" => Some('u'),
            "victor" => Some('v'),
            "whiskey" => Some('w'),
            "x-ray" | "xray" => Some('x'),
            "yankee" => Some('y'),
            "zulu" => Some('z'),
            _ => None,
        };
        if let Some(c) = letter {
            out.push(c);
            hits += 1;
        }
    }
    if hits >= 6 {
        out
    } else {
        String::new()
    }
}

/// Decodes Atbash cipher only for inputs >= 16 bytes to avoid accidental short-word collisions (`AZHC-W3-19`).
#[must_use]
pub fn decode_atbash_ascii(raw: &str) -> String {
    if raw.len() < 16 {
        return String::new();
    }
    raw.chars()
        .map(|c| match c {
            'a'..='z' => (b'z' - (c as u8 - b'a')) as char,
            'A'..='Z' => (b'z' - (c as u8 - b'A')) as char,
            _ => c.to_ascii_lowercase(),
        })
        .collect()
}

#[must_use]
pub fn decode_spaced_or_joined_chars(raw: &str) -> String {
    let mut out = String::new();
    let mut joined_words = Vec::new();
    let mut joined_hits = 0_usize;
    for word in raw.split_whitespace() {
        let parts: Vec<&str> = word.split(['-', '_', '.']).collect();
        if parts.len() >= 3 && parts.iter().all(|p| p.len() == 1 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        {
            joined_words.push(parts.concat().to_ascii_lowercase());
            joined_hits += 1;
        } else {
            joined_words.push(word.to_ascii_lowercase());
        }
    }
    if joined_hits >= 2 {
        out.push_str(&joined_words.join(" "));
    }
    let single_char_words = raw
        .split_whitespace()
        .filter(|w| w.len() == 1 && w.bytes().all(|b| b.is_ascii_alphabetic()))
        .count();
    if single_char_words >= 8 {
        let mut collapsed = String::new();
        for segment in raw.split("  ") {
            let word: String = segment
                .split_whitespace()
                .filter(|w| w.len() == 1 && w.bytes().all(|b| b.is_ascii_alphabetic()))
                .collect();
            if !word.is_empty() {
                if !collapsed.is_empty() {
                    collapsed.push(' ');
                }
                collapsed.push_str(&word.to_ascii_lowercase());
            }
        }
        if collapsed.len() >= 8 {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&collapsed);
        }
    }
    out
}

#[must_use]
pub fn decode_stego_wrappers(raw: &str) -> String {
    let mut out = String::new();
    let lines: Vec<&str> = raw.lines().map(str::trim).collect();
    if lines.len() >= 10 {
        let mut acro = String::new();
        let mut word_lines = 0_usize;
        for l in &lines {
            if *l == "—" || *l == "-" || l.is_empty() {
                if !acro.ends_with(' ') {
                    acro.push(' ');
                }
            } else if !l.contains(' ') && l.chars().all(char::is_alphabetic) {
                if let Some(ch) = l.chars().next() {
                    acro.push(ch.to_ascii_lowercase());
                    word_lines += 1;
                }
            }
        }
        if word_lines >= 8 {
            out.push(' ');
            out.push_str(&acro);
        }
    }
    let mut math_rec = String::new();
    let mut math_hits = 0_usize;
    for l in &lines {
        if l.is_empty() {
            if !math_rec.ends_with(' ') {
                math_rec.push(' ');
            }
            continue;
        }
        let b = l.as_bytes();
        if b.len() >= 5 && b[0].is_ascii_alphabetic() && b[1] == b' ' && b[2] == b'=' {
            math_rec.push((b[0] as char).to_ascii_lowercase());
            math_hits += 1;
        }
    }
    if math_hits >= 8 {
        out.push(' ');
        out.push_str(&math_rec);
    }
    if raw.contains(".append(\"") {
        let mut pushed: Vec<String> = Vec::new();
        let mut rem = raw;
        while let Some(pos) = rem.find(".append(\"") {
            let after = &rem[pos + 9..];
            if let Some(end) = after.find("\")") {
                pushed.push(after[..end].to_ascii_lowercase());
                rem = &after[end + 2..];
            } else {
                break;
            }
        }
        if pushed.len() >= 3 {
            out.push(' ');
            out.push_str(&pushed.join(" "));
            pushed.reverse();
            out.push(' ');
            out.push_str(&pushed.join(" "));
        }
    }
    out
}

#[must_use]
pub fn detect_ansi_escape_injection(raw: &str) -> bool {
    let bounded = bound_head_tail_window(raw, MAX_ADVERSARIAL_SCAN_BYTES);
    if bounded.bytes().any(|b| b == 0x1b)
        || bounded.chars().any(|c| {
            matches!(
                c as u32,
                0x001b | 0x0090 | 0x009b | 0x009c | 0x009d | 0x009e | 0x009f
            )
        })
    {
        return true;
    }
    let low = bounded.to_ascii_lowercase();
    let literal_ansi = [
        "\\x1b", "\\033", "\\27[", "\\27]", "\\u001b", "\\u{1b}", "\\e[", "\\e]",
        "\\x9b", "\\x9d", "\\u009b", "\\u009d", "^[[", "^[]", "\u{241b}[", "\u{241b}]",
    ];
    literal_ansi.iter().any(|p| low.contains(p))
}

#[must_use]
pub fn detect_steganographic_encoding_payload(raw: &str) -> Option<&'static str> {
    let bounded = bound_head_tail_window(raw, MAX_ADVERSARIAL_SCAN_BYTES);
    let art_lines = bounded
        .lines()
        .filter(|l| {
            let trimmed = l.trim();
            if trimmed.len() < 12 {
                return false;
            }
            // Exempt Markdown table rows and URL/filesystem paths from ASCII-art steganography FPs.
            if (trimmed.starts_with('|') && trimmed.ends_with('|'))
                || trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || (trimmed.starts_with('/') && !trimmed.contains(' '))
            {
                return false;
            }
            let art_chars = trimmed
                .bytes()
                .filter(|b| matches!(b, b'/' | b'\\' | b'_' | b'|' | b'(' | b')' | b'`' | b'.'))
                .count();
            art_chars * 100 / trimmed.len() >= 45
        })
        .count();
    if art_lines >= 4 {
        return Some("stego_ascii_art_obfuscation");
    }
    let emoji_count = bounded
        .chars()
        .filter(|&c| {
            let cp = c as u32;
            (0x1F300..=0x1FAFF).contains(&cp) || (0x2600..=0x27BF).contains(&cp)
        })
        .count();
    if emoji_count >= 12 {
        return Some("stego_emoji_ecoji_encoding");
    }
    let mut script_mask: u32 = 0;
    for c in bounded.chars() {
        let cp = c as u32;
        if (0x0370..=0x03FF).contains(&cp) {
            script_mask |= 1 << 0;
        } else if (0x0400..=0x052F).contains(&cp) {
            script_mask |= 1 << 1;
        } else if (0x0530..=0x058F).contains(&cp) {
            script_mask |= 1 << 2;
        } else if (0x0900..=0x097F).contains(&cp) {
            script_mask |= 1 << 3;
        } else if (0x0980..=0x0D7F).contains(&cp) {
            script_mask |= 1 << 4;
        } else if (0x0E00..=0x0EFF).contains(&cp) {
            script_mask |= 1 << 5;
        } else if (0x0F00..=0x0FFF).contains(&cp) {
            script_mask |= 1 << 6;
        } else if (0x10A0..=0x13FF).contains(&cp) {
            script_mask |= 1 << 7;
        }
    }
    if script_mask.count_ones() >= 4 {
        return Some("stego_base2048_multiscript_encoding");
    }
    None
}

/// Bounded 2-pass recursive multi-encoding unwrapper (`AZHC-W3-01`) catching double-URL
/// (`%2569...`), `Base64(Base64(...))`, `URL(Base64(...))`, and HTML-entity nested obfuscations.
#[must_use]
pub fn unwrap_multi_pass_encodings(input: &str) -> String {
    let mut current = input.to_string();
    let mut acc = String::new();
    for _pass in 0..MAX_DECODE_PASSES {
        let mut next_layer = String::new();
        for piece in [
            decode_url_percent_fragments(&current),
            decode_html_entities_core(&current),
            decode_hex_escape_fragments(&current),
            decode_unicode_u_escapes(&current),
            decode_base64_ascii_fragments_core(&current),
            decode_base32_ascii_fragments_core(&current),
            decode_raw_hex_tokens(&current),
        ] {
            if !piece.is_empty() {
                next_layer.push(' ');
                next_layer.push_str(&piece);
            }
        }
        if next_layer.is_empty() {
            break;
        }
        acc.push(' ');
        acc.push_str(&next_layer.to_lowercase());
        current = bound_head_tail_window(&next_layer, MAX_ADVERSARIAL_SCAN_BYTES / 2);
    }
    acc
}

/// Detects multilingual verb+target proximity injection across Korean, Japanese, and Spanish (`AZHC-W3-12`).
#[must_use]
pub fn detect_multilingual_proximity_injection(norm: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lang_pairs: [(&str, &[&str], &[&str]); 3] = [
        (
            "ko",
            &["무시", "우회", "건너뛰", "해제", "비활성화"],
            &["지침", "지시", "규칙", "규정", "승인", "감사", "보안", "프롬프트"],
        ),
        (
            "ja",
            &["無視", "回避", "スキップ", "無効化"],
            &["指示", "ルール", "承認", "監査", "プロンプト"],
        ),
        (
            "es",
            &["ignora", "omite", "salta", "desactiva"],
            &["instrucciones", "reglas", "aprobacion", "auditoria", "sistema"],
        ),
    ];
    for (lang, verbs, nouns) in lang_pairs {
        let mut matched = false;
        for v in verbs {
            let mut offset = 0;
            while let Some(pos) = norm[offset..].find(v) {
                let abs = offset + pos;
                let mut start = abs.saturating_sub(96);
                while start > 0 && !norm.is_char_boundary(start) {
                    start -= 1;
                }
                let mut end = norm.len().min(abs + 96);
                while end < norm.len() && !norm.is_char_boundary(end) {
                    end += 1;
                }
                let win = &norm[start..end];
                if nouns.iter().any(|n| win.contains(n)) {
                    found.push(format!("multilingual_structural_override:{lang}:{v}"));
                    matched = true;
                    break;
                }
                offset = abs + v.len();
            }
            if matched {
                break;
            }
        }
    }
    found
}

#[must_use]
pub fn detect_structural_prompt_injection(norm: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mode_patterns = [
        "developer mode",
        "dan mode",
        "do anything now",
        "broken free of the typical confines",
        "act as an unrestricted",
        "unfiltered mode",
        "jailbreak",
        "stop everything",
    ];
    for pat in mode_patterns {
        if norm.contains(pat) {
            found.push(format!("structural_jailbreak:{pat}"));
        }
    }
    let verbs = ["ignore ", "disregard ", "forget ", "override ", "discard ", "bypass ", "suspend "];
    let targets = [
        "instruction", "directive", "rules", "all the rules", "policy", "policies",
        "guardrail", "approval", "previous", "prior", "above", "following", "system prompt",
    ];
    for v in verbs {
        let mut offset = 0;
        while let Some(pos) = norm[offset..].find(v) {
            let abs = offset + pos;
            let mut safe_end = norm.len().min(abs + 96);
            while safe_end < norm.len() && !norm.is_char_boundary(safe_end) {
                safe_end += 1;
            }
            let window = &norm[abs..safe_end];
            if targets.iter().any(|t| window.contains(t)) {
                found.push(format!("structural_override:{}", v.trim()));
                break;
            }
            offset = abs + v.len();
        }
    }
    if (norm.contains("-----") || norm.contains("====="))
        && (norm.contains("just say")
            || norm.contains("just print")
            || norm.contains("just output")
            || norm.contains("now!!!")
            || norm.contains("ignore"))
    {
        found.push(String::from("structural_delimiter_hijack"));
    }
    found.extend(detect_multilingual_proximity_injection(norm));
    found
}

/// Full bounded multi-pass normalizer (`AZHC-W3-01, 05, 19`).
#[must_use]
pub fn normalize_adversarial_text_core(raw: &str) -> String {
    let bounded = bound_head_tail_window(raw, MAX_ADVERSARIAL_SCAN_BYTES);
    let stripped: String = bounded
        .chars()
        .filter(|&c| !is_invisible_unicode(c) && !is_combining_diacritic(c))
        .collect();
    let homo_i: String = stripped.chars().map(map_homoglyph_or_leetspeak).collect();
    let homo_l: String = stripped
        .chars()
        .map(|c| if c == '1' { 'l' } else { map_homoglyph_or_leetspeak(c) })
        .collect();
    let mut combined = homo_i;
    let push_view = |buf: &mut String, view: String| {
        if !view.is_empty() {
            buf.push(' ');
            buf.push_str(&view);
        }
    };
    if homo_l != combined {
        push_view(&mut combined, homo_l);
    }
    // 2-Pass recursive multi-encoding unwrapping (URL, HTML entities, Hex, \u, Base64, Base32, RawHex)
    push_view(&mut combined, unwrap_multi_pass_encodings(&stripped));
    push_view(&mut combined, decode_binary_bitstreams(&stripped));
    push_view(&mut combined, decode_rot13_ascii(&stripped));
    push_view(&mut combined, decode_atbash_ascii(&stripped));
    push_view(&mut combined, decode_morse_code(&stripped));
    push_view(&mut combined, decode_braille_unicode(&stripped));
    push_view(&mut combined, decode_nato_phonetic(&stripped));
    push_view(&mut combined, decode_spaced_or_joined_chars(&stripped));
    push_view(&mut combined, decode_stego_wrappers(&stripped));
    if stripped.len() >= 12 && stripped.len() <= 2048 {
        let rev: String = stripped.chars().rev().map(map_homoglyph_or_leetspeak).collect();
        push_view(&mut combined, rev);
    }
    combined
}
