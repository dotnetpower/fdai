// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`code_security_context`).
//! Layer: L6/L7 | Domain: autonomous_synth/code_security_context
//! Goal: speaker=copilot. 새 src/code_security_context.rs 하나에 source snippet line parser와 집중 회귀 테스트 구현. start_line부터 snippet.lines() 각각을 번호와 원문 텍스트 튜플로 반환. 0 시작 줄과 번호 overflow는 Err. 빈 snippet은 빈 배열. 기존 파일 편집, workspace 검사, git commit 금지. 독립 행동 오라클을 실제 실행하고 실패 시 기권, stub 금지.
#![deny(clippy::all)]

#[inline]
pub fn numbered_snippet_lines(
    start_line: usize,
    snippet: &str,
) -> Result<Vec<(usize, String)>, String> {
    if start_line == 0 {
        return Err(String::from("invalid_start_line"));
    }
    let mut out = Vec::new();
    for (idx, line) in snippet.lines().enumerate() {
        let num = start_line
            .checked_add(idx)
            .ok_or_else(|| String::from("line_number_overflow"))?;
        out.push((num, line.to_string()));
    }
    Ok(out)
}

#[inline]
pub fn dedupe_ordered_strings<I, S>(items: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        let trimmed = item.as_ref().trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert_eq!(
            numbered_snippet_lines(1, "a\n\nb").ok().map(|v| v.len()),
            Some(3)
        );
        assert!(numbered_snippet_lines(0, "a").is_err());
        assert_eq!(
            numbered_snippet_lines(17, "first\n\nthird").unwrap(),
            vec![
                (17usize, String::from("first")),
                (18usize, String::new()),
                (19usize, String::from("third"))
            ]
        );
        assert!((numbered_snippet_lines(0, "x")).is_err());
        assert!((numbered_snippet_lines(usize::MAX, "first\nsecond")).is_err());
        assert!(numbered_snippet_lines(1, "").unwrap().is_empty());
    }

    #[test]
    fn test_dedupe_ordered_strings_preserves_first_seen_order() {
        assert_eq!(
            dedupe_ordered_strings([
                "CVE-2026-118662",
                "CVE-2026-118662",
                "   ",
                " CVE-2026-999999 ",
                "CVE-2026-118662",
            ]),
            vec![
                String::from("CVE-2026-118662"),
                String::from("CVE-2026-999999"),
            ]
        );
        assert!(dedupe_ordered_strings(["", "  "]).is_empty());
    }
}
