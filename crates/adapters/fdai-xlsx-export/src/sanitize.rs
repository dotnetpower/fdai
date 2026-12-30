// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

/// Excel worksheet names cannot exceed 31 characters.
pub const MAX_EXCEL_SHEET_NAME_CHARS: usize = 31;

/// Hidden worksheet reserved for backing native charts on Summary.
pub const HIDDEN_CHART_DATA_SHEET: &str = "_ChartData";

/// Neutralizes untrusted cell strings against spreadsheet formula injection when exported or
/// re-opened across spreadsheet tools.
#[must_use]
pub fn sanitize_untrusted_text(raw: &str) -> String {
    let trimmed_start = raw.trim_start_matches([' ', '\u{000b}', '\u{000c}']);
    let dangerous_prefix = trimmed_start
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch, '=' | '+' | '-' | '@' | '\t' | '\r'));
    if dangerous_prefix {
        format!("'{raw}")
    } else {
        raw.to_string()
    }
}

/// Converts a 0-based Excel column index to its A1-style column letters (0 -> "A", 26 -> "AA").
#[must_use]
pub fn col_index_to_excel_letters(mut col: usize) -> String {
    let mut chars: Vec<char> = Vec::new();
    loop {
        let rem = (col % 26) as u8;
        chars.push((b'A' + rem) as char);
        if col < 26 {
            break;
        }
        col = (col / 26) - 1;
    }
    chars.reverse();
    chars.into_iter().collect()
}

/// Escapes and quotes an Excel sheet name for use inside formulas and internal hyperlinks.
#[must_use]
pub fn quote_excel_sheet_name(name: &str) -> String {
    let escaped = name.replace('\'', "''");
    format!("'{escaped}'")
}

/// Escapes double quotes inside Excel formula string literals.
#[must_use]
pub fn escape_excel_formula_string(raw: &str) -> String {
    raw.replace('"', "\"\"")
}

/// Produces a unique, Excel-compliant sheet name (<= 31 chars, no forbidden characters, no
/// case-insensitive collisions with existing sheets or reserved names).
#[must_use]
pub fn allocate_unique_sheet_name(raw: &str, used_lower: &mut BTreeSet<String>, fallback: &str) -> String {
    let mut cleaned: String = raw
        .chars()
        .map(|ch| match ch {
            '\\' | '/' | '?' | '*' | '[' | ']' | ':' => '_',
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect();
    cleaned = cleaned.trim().trim_matches('\'').to_string();
    if cleaned.is_empty()
        || cleaned.eq_ignore_ascii_case("history")
        || cleaned.eq_ignore_ascii_case(HIDDEN_CHART_DATA_SHEET)
    {
        cleaned = fallback.to_string();
    }

    let base = truncate_chars(&cleaned, MAX_EXCEL_SHEET_NAME_CHARS);
    if used_lower.insert(base.to_lowercase()) {
        return base;
    }

    for suffix_num in 2_u32..1000 {
        let suffix = format!("_{suffix_num}");
        let max_prefix = MAX_EXCEL_SHEET_NAME_CHARS.saturating_sub(suffix.chars().count());
        let candidate = format!("{}{suffix}", truncate_chars(&cleaned, max_prefix));
        if used_lower.insert(candidate.to_lowercase()) {
            return candidate;
        }
    }

    let fallback_unique = truncate_chars(fallback, MAX_EXCEL_SHEET_NAME_CHARS);
    used_lower.insert(fallback_unique.to_lowercase());
    fallback_unique
}

/// Estimates Excel column character width accounting for wider CJK / Hangul glyphs so Korean
/// headers and cell text do not clip or collapse into `###`.
#[must_use]
pub fn estimate_excel_display_width(text: &str) -> f64 {
    text.lines()
        .map(|line| {
            line.chars()
                .map(|ch| if is_wide_glyph(ch) { 1.85 } else { 1.05 })
                .sum::<f64>()
        })
        .fold(0.0_f64, f64::max)
}

/// Estimates how many visual lines a wrapped string will consume inside a cell of `col_width`.
#[must_use]
pub fn estimate_wrapped_line_count(text: &str, col_width: f64) -> usize {
    let usable = (col_width - 2.0).max(8.0);
    let mut total_lines = 0_usize;
    for line in text.lines() {
        let line_w = estimate_excel_display_width(line);
        let wrapped = (line_w / usable).ceil() as usize;
        total_lines += wrapped.max(1);
    }
    total_lines.max(1)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    input.chars().take(max_chars).collect()
}

fn is_wide_glyph(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x11FF
            | 0x2E80..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_injection_prefixes_are_neutralized() {
        assert_eq!(sanitize_untrusted_text("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(sanitize_untrusted_text("+1+1"), "'+1+1");
        assert_eq!(sanitize_untrusted_text("-2+3"), "'-2+3");
        assert_eq!(sanitize_untrusted_text("@SUM(A1:A2)"), "'@SUM(A1:A2)");
        assert_eq!(sanitize_untrusted_text("Normal text"), "Normal text");
    }

    #[test]
    fn sheet_names_are_sanitized_clamped_and_deduplicated() {
        let mut used = BTreeSet::new();
        let a = allocate_unique_sheet_name("01:Cost/Risk*[Summary]?VeryLongSheetNameExceeding31", &mut used, "Sheet");
        assert!(a.chars().count() <= MAX_EXCEL_SHEET_NAME_CHARS);
        assert!(!a.contains(':'));
        assert!(!a.contains('/'));
        assert!(!a.contains('*'));

        let b = allocate_unique_sheet_name("01:Cost/Risk*[Summary]?VeryLongSheetNameExceeding31", &mut used, "Sheet");
        assert_ne!(a.to_lowercase(), b.to_lowercase());
        assert!(b.chars().count() <= MAX_EXCEL_SHEET_NAME_CHARS);
    }

    #[test]
    fn excel_column_letters_convert_accurately() {
        assert_eq!(col_index_to_excel_letters(0), "A");
        assert_eq!(col_index_to_excel_letters(25), "Z");
        assert_eq!(col_index_to_excel_letters(26), "AA");
        assert_eq!(col_index_to_excel_letters(27), "AB");
    }

    #[test]
    fn korean_width_estimator_gives_wider_budget_than_ascii() {
        let en = estimate_excel_display_width("Status");
        let ko = estimate_excel_display_width("보안상태점검");
        assert!(ko > en * 1.5);
    }
}
