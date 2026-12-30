// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds the items of a Rust file that only a test build compiles.

/// Returns `src` with every `#[cfg(test)]` item replaced by spaces, or `None` when it has none.
/// Lines and columns of the rest stay as they are.
#[must_use]
pub fn without_test_items(src: &str) -> Option<String> {
    if !src.contains("cfg") || !src.contains("test") {
        return None;
    }
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut changed = false;
    let mut seen_code = false;
    let mut i = 0;
    while i < b.len() {
        let next = skip_text(b, i);
        if next > i {
            i = next;
            continue;
        }
        if b[i] != b'#' {
            seen_code |= !b[i].is_ascii_whitespace();
            i += 1;
            continue;
        }
        let whole_file = b.get(i + 1) == Some(&b'!');
        let open = i + 1 + usize::from(whole_file);
        if b.get(open) != Some(&b'[') {
            i += 1;
            continue;
        }
        let end = group_end(b, open);
        if !is_test_only(&b[open + 1..end.saturating_sub(1).max(open + 1)]) {
            i = end;
            continue;
        }
        let stop = if whole_file {
            if seen_code { end } else { b.len() }
        } else {
            item_end(b, end).unwrap_or(end)
        };
        if stop > end {
            for c in &mut out[i..stop] {
                if *c != b'\n' {
                    *c = b' ';
                }
            }
            changed = true;
        }
        i = stop;
    }
    if changed { String::from_utf8(out).ok() } else { None }
}

/// `cfg(test)` and `cfg(all(test, ..))`. Not `any(test, ..)`, which other builds compile too.
fn is_test_only(attribute: &[u8]) -> bool {
    let text: String = attribute.iter().filter(|c| !c.is_ascii_whitespace()).map(|&c| char::from(c)).collect();
    text == "cfg(test)" || text.strip_prefix("cfg(all(test").is_some_and(|r| r.starts_with([',', ')']))
}

/// The end of the module, function, `impl` or `use` that starts after the attribute at `i`.
/// `None` for a field, a match arm or a statement, whose extent is not worth guessing.
fn item_end(b: &[u8], mut i: usize) -> Option<usize> {
    let mut words: Vec<&[u8]> = Vec::new();
    while i < b.len() {
        let next = skip_text(b, i);
        if next > i {
            i = next;
            continue;
        }
        match b[i] {
            b'#' if b.get(i + 1) == Some(&b'[') => i = group_end(b, i + 1),
            b'(' | b'[' => i = group_end(b, i),
            b'{' => {
                let end = group_end(b, i);
                let kind = words.iter().find(|w| matches!(**w, b"mod" | b"fn" | b"impl" | b"use" | b"let" | b"static" | b"match" | b"if"))?;
                match *kind {
                    b"mod" | b"fn" | b"impl" => return Some(end),
                    b"use" => i = end,
                    _ => return None,
                }
            }
            b';' => return words.iter().any(|w| matches!(*w, b"mod" | b"use")).then_some(i + 1),
            // `fn f<I: Iterator<Item = u8>>`, but not `const X: u8 = 1`.
            b'=' if words.iter().any(|w| matches!(*w, b"fn" | b"impl")) => i += 1,
            b'}' | b'=' => return None,
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                if words.len() < 6 {
                    words.push(&b[start..i]);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// The place after the bracket that closes the one at `open`.
fn group_end(b: &[u8], open: usize) -> usize {
    let mut depth = 0_usize;
    let mut i = open;
    while i < b.len() {
        let next = skip_text(b, i);
        if next > i {
            i = next;
            continue;
        }
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// Steps over the comment, string or character that starts at `i`; `i` itself when none does.
fn skip_text(b: &[u8], i: usize) -> usize {
    let at = |n: usize| b.get(i + n).copied().unwrap_or(0);
    let find = |from: usize, what: &[u8]| {
        b.get(from..).and_then(|r| r.windows(what.len()).position(|w| w == what)).map_or(b.len(), |p| from + p + what.len())
    };
    match at(0) {
        b'/' if at(1) == b'/' => find(i, b"\n").saturating_sub(1).max(i + 1),
        b'/' if at(1) == b'*' => {
            let (mut depth, mut j) = (1_usize, i + 2);
            while j < b.len() && depth > 0 {
                match (b[j], b.get(j + 1)) {
                    (b'/', Some(b'*')) => (depth, j) = (depth + 1, j + 2),
                    (b'*', Some(b'/')) => (depth, j) = (depth - 1, j + 2),
                    _ => j += 1,
                }
            }
            j
        }
        b'r' if matches!(at(1), b'"' | b'#') && (i == 0 || !is_name(b[i - 1]) || matches!(b[i - 1], b'b' | b'c')) => {
            let hashes = b[i + 1..].iter().take_while(|c| **c == b'#').count();
            if at(1 + hashes) != b'"' {
                return i; // `r#type`
            }
            let mut close = vec![b'"'];
            close.resize(1 + hashes, b'#');
            find(i + 2 + hashes, &close)
        }
        b'"' => quoted_end(b, i, b'"'),
        // A character, not a lifetime.
        b'\'' if at(1) == b'\\' => quoted_end(b, i, b'\''),
        b'\'' => {
            let width = match at(1) {
                0..=0x7f => 1,
                0x80..=0xdf => 2,
                0xe0..=0xef => 3,
                _ => 4,
            };
            if at(1 + width) == b'\'' { i + 2 + width } else { i }
        }
        _ => i,
    }
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn quoted_end(b: &[u8], open: usize, quote: u8) -> usize {
    let mut i = open + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

#[cfg(test)]
mod checks {
    use super::*;

    fn left(src: &str) -> String {
        let out = without_test_items(src).unwrap_or_else(|| src.to_owned());
        assert_eq!(out.len(), src.len());
        assert_eq!(out.lines().count(), src.lines().count());
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn only_the_test_item_goes() {
        let src = "fn a() {}\n#[cfg(test)]\n#[allow(dead_code)]\nmod tests {\n    // } \"\n    const S: &str = \"}\";\n    const R: &str = r#\"}\"}\"#;\n    fn c() -> char { '}' }\n    fn l<'a>(x: &'a str) -> &'a str { x }\n}\nfn below() {}\n";
        assert_eq!(left(src), "fn a() {} fn below() {}");
        assert_eq!(left("#[cfg(test)]\nmod more;\nmod kept;"), "mod kept;");
        assert_eq!(left("#[cfg(test)]\nuse a::{b, c};\nuse d;"), "use d;");
        assert_eq!(left("#[cfg(all(test, unix))]\npub(crate) fn t(a: [u8; 2]) -> [u8; 2] { a }\nfn k() {}"), "fn k() {}");
        assert_eq!(left("#[cfg(test)] fn t<I: Iterator<Item = u8>>(i: I) {} fn k() {}"), "fn k() {}");
        assert_eq!(left("//! Notes.\n#![cfg(test)]\nfn t() {}\n"), "//! Notes.");
    }

    #[test]
    fn code_that_ships_stays() {
        for src in [
            "#[cfg(not(test))] mod live { fn a() {} }",
            "#[cfg(any(test, feature = \"x\"))] mod live { fn a() {} }",
            "// #[cfg(test)]\nmod live { fn a() {} }",
            "/* #[cfg(test)] */ mod live { fn a() {} }",
            "const S: &str = \"#[cfg(test)]\"; mod live { fn a() {} }",
            "const S: &str = r##\"\"# #[cfg(test)]\"##; mod live { fn a() {} }",
            "struct S { #[cfg(test)] probe: u8, live: u8 } fn a() {}",
            "fn a() { match x { #[cfg(test)] 1 => {} _ => run() } }",
            "fn a() { #[cfg(test)] let x = { 1 }; run() }",
            "fn a() {} #![cfg(test)] fn b() {}",
        ] {
            assert_eq!(without_test_items(src), None, "{src}");
        }
    }
}
