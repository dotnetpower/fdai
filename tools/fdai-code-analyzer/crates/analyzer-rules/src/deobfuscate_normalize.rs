// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Project Aegis Core 8.0 — De-Obfuscation, Constant Folding & Trojan Source Anti-Evasion Engine.
//!
//! Neutralizes white-box pre-filter and lexical evasion techniques before Aho-Corasick and SRP rules run:
//! 1. CVE-2021-42574 Trojan Source BiDi (`U+202A..=U+202E`, `U+2066..=U+2069`, `U+061C`, `U+200E`, `U+200F`)
//!    and stealth Zero-Width (`U+200B..=U+200D`, `U+2060`, non-leading `U+FEFF`) detection.
//! 2. Inline block-comment stripping (`eval/*x*/(u)` -> `eval(u)`).
//! 3. Unicode (`\uXXXX`, `\u{XXXX}`) and Hex (`\xXX`) escape decoding (`\u0065val(u)` -> `eval(u)`).
//! 4. Adjacent string literal concatenation folding (`"ev" + "al"`, `'ex' . 'ec'`, `"ev" "al"` -> `"eval"`).
//! 5. `chr(N)` chain folding (`chr(101)+chr(118)+chr(97)+chr(108)` -> `"eval"`).
//! 6. Dynamic reflection / computed-property sink normalization (`globalThis["eval"](x)`, `getattr(__builtins__, "eval")(x)`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

/// Maximum snippet bytes processed per node to keep de-obfuscation strictly O(N) and DoS-proof.
const MAX_DEOBF_INPUT_BYTES: usize = 8_192;

/// Detected Trojan Source stealth character category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrojanSourceFinding {
    pub rule_id: &'static str,
    pub cwe_id: &'static str,
    pub title: &'static str,
    pub codepoint: u32,
}

/// Checks whether `text` contains CVE-2021-42574 BiDi override/isolate controls or stealth zero-width characters.
#[must_use]
pub fn detect_trojan_source(text: &str) -> Option<TrojanSourceFinding> {
    for (idx, ch) in text.char_indices() {
        let cp = ch as u32;
        if matches!(
            cp,
            0x202A..=0x202E | 0x2066..=0x2069 | 0x061C | 0x200E | 0x200F
        ) {
            return Some(TrojanSourceFinding {
                rule_id: "fdai-ql/trojan-source-bidi",
                cwe_id: "CWE-116",
                title: "Trojan Source Unicode BiDi control character detected (CVE-2021-42574)",
                codepoint: cp,
            });
        }
        if matches!(cp, 0x200B..=0x200D | 0x2060) || (cp == 0xFEFF && idx > 0) {
            return Some(TrojanSourceFinding {
                rule_id: "fdai-ql/trojan-source-zero-width",
                cwe_id: "CWE-116",
                title: "Stealth zero-width Unicode character embedded in source code",
                codepoint: cp,
            });
        }
    }
    None
}

/// Result of deterministic snippet de-obfuscation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeobfuscationResult {
    /// Normalized code snippet with escapes decoded, inline comments stripped, and literals folded.
    pub normalized: String,
    /// True if any obfuscation transform actually altered the snippet.
    pub was_obfuscated: bool,
    /// True if Unicode/hex escape sequences appeared in code identifiers or string calls.
    pub had_escape_decoding: bool,
    /// True if inline block comments split tokens (`eval/*...*/(`).
    pub had_inline_comment_split: bool,
    /// True if adjacent string literals or `chr(...)` chains were folded into a single string.
    pub had_string_folding: bool,
}

/// Fast-path check: lightweight O(N) zero-allocation byte scan returning true whenever `raw`
/// contains escapes, inline block comments, `chr`/`fromCharCode`, or >= 2 string quotes with
/// potential adjacent/operator concatenation regardless of whitespace or mixed quotes (`R2A-04`).
#[inline]
#[must_use]
pub fn needs_deobfuscation(raw: &str) -> bool {
    let b = raw.as_bytes();
    if b.len() < 4 || b.len() > MAX_DEOBF_INPUT_BYTES {
        return false;
    }
    if b.contains(&b'\\')
        || raw.contains("/*")
        || raw.contains("chr(")
        || raw.contains("fromCharCode")
    {
        return true;
    }
    let mut quote_count = 0_usize;
    for &ch in b {
        if ch == b'"' || ch == b'\'' || ch == b'`' {
            quote_count += 1;
            if quote_count >= 4 {
                return true;
            }
        }
    }
    false
}

fn strip_inline_block_comments(input: &str) -> (String, bool) {
    if !input.contains("/*") {
        return (input.to_owned(), false);
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0_usize;
    let mut changed = false;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            if let Some(rel_end) = input[i + 2..].find("*/") {
                i = i + 2 + rel_end + 2;
                changed = true;
                continue;
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    (out, changed)
}

fn decode_hex_nibble(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'a'..=b'f' => Some(u32::from(b - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(b - b'A') + 10),
        _ => None,
    }
}

fn decode_unicode_and_hex_escapes(input: &str) -> (String, bool) {
    if !input.contains('\\') {
        return (input.to_owned(), false);
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0_usize;
    let mut changed = false;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            // `\uXXXX`
            if bytes[i + 1] == b'u' && i + 5 < bytes.len() {
                if bytes[i + 2] == b'{' {
                    if let Some(close_rel) = input[i + 3..].find('}') {
                        let hex = &input[i + 3..i + 3 + close_rel];
                        if !hex.is_empty() && hex.len() <= 6 {
                            if let Ok(cp) = u32::from_str_radix(hex, 16) {
                                if let Some(ch) = char::from_u32(cp) {
                                    if ch.is_ascii_graphic() || ch == ' ' {
                                        out.push(ch);
                                        i = i + 3 + close_rel + 1;
                                        changed = true;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                } else if let (Some(h0), Some(h1), Some(h2), Some(h3)) = (
                    decode_hex_nibble(bytes[i + 2]),
                    decode_hex_nibble(bytes[i + 3]),
                    decode_hex_nibble(bytes[i + 4]),
                    decode_hex_nibble(bytes[i + 5]),
                ) {
                    let cp = (h0 << 12) | (h1 << 8) | (h2 << 4) | h3;
                    if let Some(ch) = char::from_u32(cp) {
                        if ch.is_ascii_graphic() || ch == ' ' {
                            out.push(ch);
                            i += 6;
                            changed = true;
                            continue;
                        }
                    }
                }
            }
            // `\xXX`
            if bytes[i + 1] == b'x' && i + 3 < bytes.len() {
                if let (Some(h0), Some(h1)) = (
                    decode_hex_nibble(bytes[i + 2]),
                    decode_hex_nibble(bytes[i + 3]),
                ) {
                    let cp = (h0 << 4) | h1;
                    if let Some(ch) = char::from_u32(cp) {
                        if ch.is_ascii_graphic() || ch == ' ' {
                            out.push(ch);
                            i += 4;
                            changed = true;
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    (out, changed)
}

fn fold_chr_calls(input: &str) -> (String, bool) {
    if !input.contains("chr(") && !input.contains("fromCharCode(") {
        return (input.to_owned(), false);
    }
    let mut cur = input.to_owned();
    let mut changed = false;

    // Replace `chr(NNN)` with quoted single ASCII char `"c"`, advancing past non-literal `chr(expr)` (`R2A-04`)!
    let mut search_from = 0_usize;
    while search_from < cur.len() {
        let Some(rel_pos) = cur[search_from..].find("chr(") else {
            break;
        };
        let pos = search_from + rel_pos;
        let rest = &cur[pos + 4..];
        let Some(end_rel) = rest.find(')') else {
            break;
        };
        let num_str = rest[..end_rel].trim();
        let parsed = if let Some(hex) = num_str
            .strip_prefix("0x")
            .or_else(|| num_str.strip_prefix("0X"))
        {
            u32::from_str_radix(hex, 16).ok()
        } else {
            num_str.parse::<u32>().ok()
        };
        let Some(ch) = parsed
            .and_then(char::from_u32)
            .filter(|c| c.is_ascii_graphic() || *c == ' ')
        else {
            search_from = pos + 4;
            continue;
        };
        let replacement = format!("\"{ch}\"");
        cur.replace_range(pos..pos + 4 + end_rel + 1, &replacement);
        search_from = pos + replacement.len();
        changed = true;
    }

    // Replace `String.fromCharCode(101, 118, 97, 108)` -> `"eval"`, advancing past dynamic calls!
    let mut fc_from = 0_usize;
    while fc_from < cur.len() {
        let Some(rel_pos) = cur[fc_from..].find("fromCharCode(") else {
            break;
        };
        let pos = fc_from + rel_pos;
        let rest = &cur[pos + 13..];
        let Some(end_rel) = rest.find(')') else {
            break;
        };
        let inner = &rest[..end_rel];
        let mut decoded = String::new();
        let mut all_ok = !inner.trim().is_empty();
        for tok in inner.split(',') {
            let t = tok.trim();
            let parsed = if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                t.parse::<u32>().ok()
            };
            if let Some(ch) = parsed
                .and_then(char::from_u32)
                .filter(|c| c.is_ascii_graphic() || *c == ' ')
            {
                decoded.push(ch);
            } else {
                all_ok = false;
                break;
            }
        }
        if !all_ok || decoded.is_empty() {
            fc_from = pos + 13;
            continue;
        }
        let start = if pos >= 7 && &cur[pos - 7..pos] == "String." {
            pos - 7
        } else {
            pos
        };
        let repl = format!("\"{decoded}\"");
        cur.replace_range(start..pos + 13 + end_rel + 1, &repl);
        fc_from = start + repl.len();
        changed = true;
    }

    (cur, changed)
}

#[inline]
fn is_unescaped_quote(bytes: &[u8], idx: usize) -> bool {
    let mut bs = 0_usize;
    let mut p = idx;
    while p > 0 && bytes[p - 1] == b'\\' {
        bs += 1;
        p -= 1;
    }
    (bs & 1) == 0
}

/// Single-pass O(N) left-to-right quote-agnostic adjacent string literal folding (`R2A-04` + `R4-02`):
/// folds arbitrarily long chains (even 100+ `"" + "" + ... + "AK" + "IA..."`) in ONE linear pass
/// with ZERO fixed iteration cap!
fn fold_adjacent_string_concats(input: &str) -> (String, bool) {
    let bytes = input.as_bytes();
    let mut spans: Vec<(usize, usize, u8)> = Vec::new();
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'"' || b == b'\'' || b == b'`') && is_unescaped_quote(bytes, i) {
            let q = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == q && is_unescaped_quote(bytes, i) {
                    let is_interp_bt = q == b'`' && input[start + 1..i].contains("${");
                    if !is_interp_bt {
                        spans.push((start, i, q));
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    if spans.len() < 2 {
        return (input.to_owned(), false);
    }

    let mut out = String::with_capacity(input.len());
    let mut cursor = 0_usize;
    let mut changed = false;
    let mut idx = 0_usize;
    while idx < spans.len() {
        let (s_first, e_first, q_first) = spans[idx];
        let mut group_end_idx = idx;
        while group_end_idx + 1 < spans.len() {
            let (_, e_cur, _) = spans[group_end_idx];
            let (s_nxt, _, _) = spans[group_end_idx + 1];
            let gap = &bytes[e_cur + 1..s_nxt];
            let mut has_op = false;
            let mut valid_gap = true;
            for &gb in gap {
                if gb.is_ascii_whitespace() {
                    continue;
                }
                if (gb == b'+' || gb == b'.') && !has_op {
                    has_op = true;
                } else {
                    valid_gap = false;
                    break;
                }
            }
            if valid_gap && (has_op || !gap.is_empty()) {
                group_end_idx += 1;
            } else {
                break;
            }
        }
        if group_end_idx > idx {
            out.push_str(&input[cursor..s_first]);
            out.push(q_first as char);
            for &(si, ei, _) in &spans[idx..=group_end_idx] {
                out.push_str(&input[si + 1..ei]);
            }
            out.push(q_first as char);
            cursor = spans[group_end_idx].1 + 1;
            changed = true;
        } else {
            out.push_str(&input[cursor..=e_first]);
            cursor = e_first + 1;
        }
        idx = group_end_idx + 1;
    }
    out.push_str(&input[cursor..]);
    (out, changed)
}

/// Deterministically de-obfuscates a code snippet (zero-panic, strictly bounded).
#[must_use]
pub fn deobfuscate_code_snippet(raw: &str) -> DeobfuscationResult {
    if !needs_deobfuscation(raw) {
        return DeobfuscationResult {
            normalized: String::new(),
            was_obfuscated: false,
            had_escape_decoding: false,
            had_inline_comment_split: false,
            had_string_folding: false,
        };
    }
    let (s1, c1) = strip_inline_block_comments(raw);
    let (s2, c2) = decode_unicode_and_hex_escapes(&s1);
    let (s3, c3) = fold_chr_calls(&s2);
    let (s4, c4) = fold_adjacent_string_concats(&s3);
    let was_obf = c1 || c2 || c3 || c4;
    DeobfuscationResult {
        normalized: if was_obf { s4 } else { String::new() },
        was_obfuscated: was_obf,
        had_escape_decoding: c2,
        had_inline_comment_split: c1,
        had_string_folding: c3 || c4,
    }
}

/// `exec(` anywhere but on a regular expression literal, as in `/^a:/g.exec(text)`, which only matches.
fn calls_exec(compact: &str) -> bool {
    compact.match_indices("exec(").any(|(at, _)| !ends_with_regex_literal(&compact[..at]))
}

/// The text ends with `/pattern/flags.`, where the first slash cannot be a division.
fn ends_with_regex_literal(text: &str) -> bool {
    let Some(pattern) = text
        .strip_suffix('.')
        .and_then(|t| t.trim_end_matches(|c| "dgimsuvy".contains(c)).strip_suffix('/'))
    else {
        return false;
    };
    pattern.match_indices('/').any(|(open, _)| {
        let before = &pattern[..open];
        let body = &pattern[open + 1..];
        (before.is_empty() || before.ends_with(['=', '(', ',', ':', '[', '!', '&', '|', '?', '{', ';']))
            && !body.starts_with(['*', '/'])
            && !body.is_empty()
    })
}

/// Detects dynamic-dispatch / reflection / obfuscated code execution patterns on the normalized snippet
/// that attempt to evade direct `eval(` / `exec(` / `system(` AST sinks (`WB-05` & `WB-11`).
#[must_use]
pub fn detect_dynamic_evasion_sink(
    raw: &str,
    normalized: &str,
    deobf: &DeobfuscationResult,
) -> Option<(&'static str, &'static str, &'static str)> {
    let target = if normalized.is_empty() { raw } else { normalized };
    let low = target.to_ascii_lowercase();
    let compact: String = low.chars().filter(|c| !c.is_ascii_whitespace()).collect();

    // 1. Computed property dynamic eval/exec across `"`, `'`, and backtick `` ` `` indexing PLUS
    //    indirect `.call(` / `.apply(` / `.bind(` dispatch (`R2A-04` + `R3-04`)!
    const COMPUTED_KEYS: &[&str] = &[
        "[\"eval\"]",
        "['eval']",
        "[`eval`]",
        "[\"exec\"]",
        "['exec']",
        "[`exec`]",
        "[\"function\"]",
        "['function']",
        "[`function`]",
        "[\"system\"]",
        "['system']",
        "[`system`]",
        "[\"popen\"]",
        "['popen']",
        "[`popen`]",
    ];
    let computed_code_exec = COMPUTED_KEYS.iter().any(|k| {
        compact.contains(&format!("{k}("))
            || compact.contains(&format!("{k}.call("))
            || compact.contains(&format!("{k}.apply("))
            || compact.contains(&format!("{k}.bind("))
    });
    if computed_code_exec {
        return Some((
            "fdai-ql/obfuscated-dynamic-code-exec",
            "CWE-94",
            "Dynamic computed-property code/command execution evading static sink",
        ));
    }

    // 2. Python `getattr(obj, "eval"|"exec"|"__import__" [, default])(...)` or `__builtins__["eval"](...)` (`R2A-04` arity-independent!)
    let py_dynamic_exec = (compact.contains("getattr(")
        && (compact.contains(",\"eval\")")
            || compact.contains(",\"eval\",")
            || compact.contains(",'eval')")
            || compact.contains(",'eval',")
            || compact.contains(",\"exec\")")
            || compact.contains(",\"exec\",")
            || compact.contains(",'exec')")
            || compact.contains(",'exec',")
            || compact.contains(",\"system\")")
            || compact.contains(",\"system\",")
            || compact.contains(",'system')")
            || compact.contains(",'system',")
            || compact.contains(",\"popen\")")
            || compact.contains(",\"popen\",")
            || compact.contains(",'popen')")
            || compact.contains(",'popen',")
            || compact.contains(",\"__import__\")")
            || compact.contains(",\"__import__\",")
            || compact.contains(",'__import__')")
            || compact.contains(",'__import__',")))
        || compact.contains("__builtins__[\"eval\"]")
        || compact.contains("__builtins__['eval']")
        || compact.contains("__builtins__[\"exec\"]")
        || compact.contains("__builtins__['exec']");
    if py_dynamic_exec {
        return Some((
            "fdai-ql/python-dynamic-reflection-exec",
            "CWE-94",
            "Python reflection/builtins dynamic lookup invoking code or command execution",
        ));
    }

    // 3. JS `Reflect.apply(eval|Function, ...)`, `Reflect.construct(Function, ...)`,
    //    `[].constructor.constructor(...)`, or `Function (...)` (`R2A-04` + `R3-04` + `R4-02`)!
    //    NEVER exempt by substring `function("return1")` — only when the ENTIRE expression is a constant!
    let trimmed_expr = compact.trim_end_matches(';');
    let is_sole_const_fn = trimmed_expr == "newfunction(\"return1\")"
        || trimmed_expr == "function(\"return1\")"
        || trimmed_expr == "newfunction('return1')"
        || trimmed_expr == "function('return1')";
    let has_js_fn_ctor =
        !is_sole_const_fn && target.contains("Function") && crate::js_source_judge::calls_function_constructor(target);
    if compact.contains("reflect.apply(eval,")
        || compact.contains("reflect.apply(function,")
        || compact.contains("reflect.construct(function,")
        || compact.contains("constructor.constructor(")
        || has_js_fn_ctor
    {
        return Some((
            "fdai-ql/js-reflection-code-exec",
            "CWE-94",
            "JavaScript reflection or Function constructor dynamic code execution",
        ));
    }

    // 4. Obfuscated direct dangerous sink uncovered ONLY after de-obfuscation (e.g., `\u0065val(x)`, `eval/*x*/(x)`)
    if deobf.was_obfuscated
        && (compact.contains("eval(")
            || calls_exec(&compact)
            || compact.contains("system(")
            || compact.contains("popen(")
            || compact.contains("cursor.execute(")
            || compact.contains("runtime.getruntime().exec("))
    {
        return Some((
            "fdai-ql/obfuscated-dangerous-call",
            "CWE-94",
            "Obfuscated dangerous execution/query sink uncovered via de-obfuscation",
        ));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_trojan_source_bidi_and_zero_width() {
        let bidi = "let access = \"user\u{202E} /* admin */\";";
        let f = detect_trojan_source(bidi);
        assert!(f.is_some());
        assert_eq!(f.map(|x| x.rule_id), Some("fdai-ql/trojan-source-bidi"));

        let zw = "fn check\u{200B}_auth() {}";
        let f2 = detect_trojan_source(zw);
        assert!(f2.is_some());
        assert_eq!(f2.map(|x| x.rule_id), Some("fdai-ql/trojan-source-zero-width"));

        assert!(detect_trojan_source("fn clean_auth(x: &str) -> bool { !x.is_empty() }").is_none());
    }

    #[test]
    fn deobfuscates_unicode_hex_comments_concat_and_chr() {
        let d1 = deobfuscate_code_snippet(r"\u0065val(user_input)");
        assert!(d1.was_obfuscated && d1.had_escape_decoding);
        assert_eq!(d1.normalized, "eval(user_input)");
        assert!(detect_dynamic_evasion_sink(r"\u0065val(user_input)", &d1.normalized, &d1).is_some());

        let d2 = deobfuscate_code_snippet("eval/*bypass*/(req.body)");
        assert!(d2.was_obfuscated && d2.had_inline_comment_split);
        assert_eq!(d2.normalized, "eval(req.body)");

        let d3 = deobfuscate_code_snippet(r#"globalThis["ev" + "al"](payload)"#);
        assert!(d3.was_obfuscated && d3.had_string_folding);
        assert_eq!(d3.normalized, r#"globalThis["eval"](payload)"#);
        assert!(detect_dynamic_evasion_sink(r#"globalThis["ev" + "al"](payload)"#, &d3.normalized, &d3).is_some());

        let d4 = deobfuscate_code_snippet("getattr(__builtins__, chr(101)+chr(118)+chr(97)+chr(108))(cmd)");
        assert!(d4.was_obfuscated);
        assert_eq!(d4.normalized, r#"getattr(__builtins__, "eval")(cmd)"#);
        assert!(detect_dynamic_evasion_sink("getattr(__builtins__, chr(101)+chr(118)+chr(97)+chr(108))(cmd)", &d4.normalized, &d4).is_some());
    }

    #[test]
    fn matching_a_regular_expression_is_not_an_obfuscated_call() {
        let found = |raw: &str| {
            let d = deobfuscate_code_snippet(raw);
            assert!(d.was_obfuscated, "{raw}");
            detect_dynamic_evasion_sink(raw, &d.normalized, &d).is_some()
        };
        assert!(!found(r"const m = /^\u0061:/g.exec(text)"));
        for raw in ["\\u0065xec(cmd)", "child_process.\\u0065xec(cmd)", "a/b.\\u0065xec(cmd)"] {
            assert!(found(raw), "{raw}");
        }
    }
}
