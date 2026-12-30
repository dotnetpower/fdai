// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether the numbers of an answer come from the records that were read for it.
//!
//! A number counts as supported when it stands in the records, is one of them rounded or in another
//! unit, or is the sum, the difference or the share of two of them.

/// Small counts are often the length of a list that the answer shows, so they are not checked.
const SMALLEST_CHECKED: f64 = 12.0;
/// Above this, two of the numbers add up to nearly everything and a sum proves nothing.
const MAX_FOR_PAIRS: usize = 80;
pub(super) const UNIT_FACTORS: [f64; 7] = [60.0, 100.0, 1000.0, 1024.0, 3600.0, 1_048_576.0, 1_073_741_824.0];

pub(super) struct Found {
    pub(super) text: String,
    pub(super) value: f64,
    pub(super) decimals: usize,
    /// Part of a date, a time, a name, a version or a source mark, so it states no amount.
    pub(super) label: bool,
    /// Its place in the text, in characters.
    pub(super) start: usize,
    pub(super) end: usize,
}

pub(super) fn scan(text: &str) -> Vec<Found> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut in_code = false;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            in_code = !in_code;
        }
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() {
            let c = chars[i];
            let digit_next = chars.get(i + 1).is_some_and(char::is_ascii_digit);
            // A comma belongs to the number only in front of three digits.
            let thousands = c == ','
                && chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count() == 3;
            if c.is_ascii_digit() || (c == '.' && digit_next) || thousands {
                i += 1;
            } else {
                break;
            }
        }
        let token: String = chars[start..i].iter().filter(|c| **c != ',').collect();
        let before = start.checked_sub(1).map(|b| chars[b]);
        let after = chars.get(i).copied();
        let joined = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '_' | '/' | ':' | '#'));
        let calendar = after.is_some_and(|c| matches!(c, '년' | '월' | '일' | '시' | '분' | '초' | ':' | '-' | '/'));
        // "512MB" and "30s" are amounts, "4s_v5" is a name.
        let unit_only = {
            let rest: String = chars[i..].iter().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
            rest.len() <= 4 && rest.chars().all(|c| c.is_ascii_alphabetic())
        };
        let label = in_code
            || joined(before)
            || calendar
            || !unit_only
            || (before == Some('[') && after == Some(']'));
        if let Ok(value) = token.parse::<f64>() {
            let decimals = token.split_once('.').map_or(0, |(_, d)| d.len());
            found.push(Found { text: token, value, decimals, label, start, end: i });
        }
    }
    found
}

/// Every number in the records, each once, in the order in which it appears.
#[must_use]
pub fn numbers_in(text: &str) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    scan(text)
        .into_iter()
        .map(|f| f.text)
        .filter(|t| seen.insert(t.clone()))
        .collect()
}

/// The amounts in the answer that nothing in the records explains.
#[must_use]
pub fn unsupported_numbers(answer: &str, record_numbers: &[String]) -> Vec<String> {
    let known: Vec<f64> = record_numbers.iter().filter_map(|n| n.parse().ok()).collect();
    if known.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for number in scan(answer) {
        if number.label || (number.decimals == 0 && number.value <= SMALLEST_CHECKED) {
            continue;
        }
        if !is_supported(number.value, number.decimals, &known) && !out.contains(&number.text) {
            out.push(number.text);
        }
    }
    out
}

/// The full dates in a text as `YYYY-MM-DD`, written like that or as `YYYY년 M월 D일`.
#[must_use]
pub fn dates_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            continue;
        }
        let mut digits = String::from(c);
        while let Some(d) = chars.next_if(char::is_ascii_digit) {
            digits.push(d);
        }
        // What stands between two numbers decides whether they belong to one date.
        let mut gap = String::new();
        while let Some(g) = chars.next_if(|g| !g.is_ascii_digit()) {
            if gap.chars().count() < 4 {
                gap.push(g);
            }
        }
        parts.push((digits, gap));
    }
    for w in parts.windows(3) {
        let joined = (w[0].1 == "-" && w[1].1 == "-")
            || (w[0].1.trim_end() == "년" && w[1].1.trim_end() == "월" && w[2].1.starts_with('일'));
        if let (true, 4, Ok(m), Ok(d)) = (joined, w[0].0.len(), w[1].0.parse::<u32>(), w[2].0.parse::<u32>()) {
            let date = format!("{}-{m:02}-{d:02}", w[0].0);
            if (1..=12).contains(&m) && (1..=31).contains(&d) && !out.contains(&date) {
                out.push(date);
            }
        }
    }
    out
}

/// Dates whose day is in the records, but in another year: `(date in the answer, date in the records)`.
#[must_use]
pub fn dates_with_a_wrong_year(answer: &str, record_dates: &[String]) -> Vec<(String, String)> {
    dates_in(answer)
        .into_iter()
        .filter(|date| !record_dates.contains(date))
        .filter_map(|date| {
            let known = record_dates.iter().find(|k| k.len() == 10 && k[4..] == date[4..])?;
            Some((date, known.clone()))
        })
        .collect()
}

/// Whether `shown`, written with this many decimals, stands for `candidate`.
pub(super) fn same_value(candidate: f64, shown: f64, decimals: usize) -> bool {
    if decimals == 0 && candidate.fract() == 0.0 {
        return (candidate - shown).abs() < 1e-9;
    }
    // Rounding may go up or down, so one unit in the last shown place is accepted.
    let places = i32::try_from(decimals.min(9)).unwrap_or(9);
    (candidate - shown).abs() < 10f64.powi(-places) * 1.000_001
}

fn is_supported(value: f64, decimals: usize, known: &[f64]) -> bool {
    let same = |candidate: f64| same_value(candidate, value, decimals);
    if known.iter().any(|k| {
        same(*k) || UNIT_FACTORS.iter().any(|f| same(k * f) || same(k / f)) || same(100.0 - k)
    }) {
        return true;
    }
    if known.len() > MAX_FOR_PAIRS {
        let total: f64 = known.iter().sum();
        return same(total);
    }
    known.iter().enumerate().any(|(i, a)| {
        known[i + 1..].iter().any(|b| {
            same(a + b)
                || same((a - b).abs())
                || (*b != 0.0 && (same(a / b * 100.0) || same(a / b)))
                || (*a != 0.0 && (same(b / a * 100.0) || same(b / a)))
                || same((a + b) / 2.0)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records() -> Vec<String> {
        numbers_in("vm total 14, stopped 9, cpu 37.482 avg, memory 1,536 MB, 2026-12-26 14:05, disk 120")
    }

    #[test]
    fn a_number_from_the_records_is_supported() {
        for answer in [
            "VM은 14대이고 CPU는 평균 37.5%입니다.",
            "메모리는 1.5 GB입니다.",
            "정지된 VM은 전체의 64.3%입니다.",
            "디스크와 VM을 합하면 134개입니다.",
            "2026년 12월 31일 23:59에 vm-prod-99와 `Standard_D64s_v5`를 봤습니다 [27].",
            "1. 첫째\n2. 둘째, 모두 3건",
        ] {
            assert_eq!(unsupported_numbers(answer, &records()), Vec::<String>::new(), "{answer}");
        }
    }

    #[test]
    fn a_date_in_the_wrong_year_is_found() {
        let known = dates_in("opened 2026-12-25 23:24:20 KST | closed 2026-12-26 14:49:18 KST");
        assert_eq!(known, ["2026-12-25", "2026-12-26"]);
        assert_eq!(
            dates_with_a_wrong_year("2025년 12월 25일에 열렸고 2026년 12월 26일에 닫혔습니다. 다음 점검은 2027-01-02입니다.", &known),
            [(String::from("2025-12-25"), String::from("2026-12-25"))]
        );
    }

    #[test]
    fn an_invented_amount_is_found() {
        assert_eq!(unsupported_numbers("비용은 48,213원이고 CPU는 91.7%입니다.", &records()), ["48213", "91.7"]);
        assert!(unsupported_numbers("비용은 48,213원", &[]).is_empty(), "nothing to compare with");
    }
}
