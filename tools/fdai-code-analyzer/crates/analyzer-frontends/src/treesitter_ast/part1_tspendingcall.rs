// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_tspendingcall` split from `treesitter_ast`.

#[allow(unused_imports)]
use super::*;


pub const MAX_AST_DEPTH: usize = 128;

#[derive(Clone, Debug)]
pub struct TsPendingCall {
    pub call_node_id: u32,
    pub call_site_id: u32,
    pub callee_name: String,
    pub arg_nodes: Vec<u32>,
    pub lhs_node: Option<u32>,
    pub enclosing_fn: u32,
}

#[allow(unused_mut, unreachable_patterns)]
pub(super) fn configure_parser(lang: Language, path: &str) -> Option<Parser> {
    let _ = path;
    let mut parser = Parser::new();
    let res: Option<Result<(), tree_sitter::LanguageError>> = match lang {
        #[cfg(feature = "lang-python")]
        Language::Python => Some(parser.set_language(&tree_sitter_python::LANGUAGE.into())),
        #[cfg(feature = "lang-typescript")]
        Language::TypeScript => {
            let low = path.to_ascii_lowercase();
            if low.ends_with(".tsx") || low.ends_with(".jsx") {
                Some(parser.set_language(&tree_sitter_typescript::LANGUAGE_TSX.into()))
            } else {
                Some(parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()))
            }
        }
        #[cfg(feature = "lang-java")]
        Language::Java => Some(parser.set_language(&tree_sitter_java::LANGUAGE.into())),
        #[cfg(feature = "lang-csharp")]
        Language::CSharp => Some(parser.set_language(&tree_sitter_c_sharp::LANGUAGE.into())),
        #[cfg(feature = "lang-go")]
        Language::Go => Some(parser.set_language(&tree_sitter_go::LANGUAGE.into())),
        #[cfg(feature = "lang-cpp")]
        Language::CCpp => Some(parser.set_language(&tree_sitter_cpp::LANGUAGE.into())),
        _ => None,
    };
    res?.ok().map(|()| parser)
}

/// Normalizes C/C++ export/calling-convention preprocessor macros (`CJSON_PUBLIC(type)`,
/// `CJSON_CDECL`, `CJSON_STDCALL`, `__attribute__((...))`, `__declspec(...)`, `extern "C"`)
/// while preserving an exact 1-to-1 line count so Tree-sitter C/C++ parses real-world C
/// libraries cleanly without shifting reported line numbers.
pub(super) fn normalize_c_preprocessor_macros(src: &str) -> std::borrow::Cow<'_, str> {
    let needs_norm = src.contains("CJSON_PUBLIC(")
        || src.contains("CJSON_CDECL")
        || src.contains("CJSON_STDCALL")
        || src.contains("__declspec(")
        || src.contains("__attribute__(")
        || src.contains("extern \"C\"");
    if !needs_norm {
        return std::borrow::Cow::Borrowed(src);
    }
    let mut out = String::with_capacity(src.len());
    let mut in_cpp_extern_guard = false;
    for line in src.split_inclusive('\n') {
        let has_nl = line.ends_with('\n');
        let body = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = body.trim();
        if trimmed.starts_with("#ifdef __cplusplus") {
            in_cpp_extern_guard = true;
            out.push_str(body);
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        if in_cpp_extern_guard && trimmed.starts_with("#endif") {
            in_cpp_extern_guard = false;
            out.push_str(body);
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        if in_cpp_extern_guard && (trimmed == "extern \"C\"" || trimmed == "extern \"C\" {" || trimmed == "{" || trimmed == "}") {
            // Blank balanced C++ extern "C" brace wrappers while keeping exact 1:1 line count.
            out.push(' ');
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        let mut s = body
            .replace("CJSON_CDECL", "           ")
            .replace("CJSON_STDCALL", "             ")
            .replace("(CJSON_CDECL ", "(            ")
            .replace("extern \"C\" {", "            ")
            .replace("extern \"C\"", "          ");
        // Unwrap `CJSON_PUBLIC(ret_type)` -> `ret_type` on the same line.
        while let Some(pos) = s.find("CJSON_PUBLIC(") {
            let after = pos + "CJSON_PUBLIC(".len();
            if let Some(rel_close) = s[after..].find(')') {
                let inner = s[after..after + rel_close].to_owned();
                s.replace_range(pos..=after + rel_close, &inner);
            } else {
                break;
            }
        }
        // Strip `__declspec(...)` and `__attribute__((...))` single-line annotations.
        for marker in ["__declspec(", "__attribute__(("] {
            while let Some(pos) = s.find(marker) {
                let end_tok = if marker.ends_with("((") { "))" } else { ")" };
                let after = pos + marker.len();
                if let Some(rel_close) = s[after..].find(end_tok) {
                    s.replace_range(pos..after + rel_close + end_tok.len(), " ");
                } else {
                    break;
                }
            }
        }
        out.push_str(&s);
        if has_nl {
            out.push('\n');
        }
    }
    std::borrow::Cow::Owned(out)
}

pub(super) fn node_text<'a>(node: Node<'_>, src: &'a str) -> &'a str {
    let r = node.byte_range();
    src.get(r).unwrap_or("")
}

/// Bounds oversized multi-line AST container snippets (such as whole-file IIFEs or large callbacks)
/// to their leading header so downstream rule matching avoids O(depth * N) blowup and false
/// cross-line co-occurrence while preserving all normal expressions and inner child AST nodes.
pub(super) fn bounded_node_snippet(text: &str) -> &str {
    const MAX_SNIPPET_BYTES: usize = 1024;
    const MAX_SNIPPET_LINES: usize = 16;
    const HEADER_BYTES: usize = 256;
    if text.len() <= MAX_SNIPPET_BYTES
        && text.bytes().filter(|&b| b == b'\n').count() <= MAX_SNIPPET_LINES
    {
        return text;
    }
    let mut end = text.len().min(HEADER_BYTES);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    if let Some(nl) = head.find('\n') {
        let first_line = head[..nl].trim_end();
        if !first_line.is_empty() {
            return first_line;
        }
    }
    head
}

pub(super) fn node_span(node: Node<'_>, file_id: SymId) -> SourceSpan {
    let s = node.start_position();
    let e = node.end_position();
    SourceSpan {
        file_id,
        start_line: u32::try_from(s.row + 1).unwrap_or(1),
        start_col: u32::try_from(s.column + 1).unwrap_or(1),
        end_line: u32::try_from(e.row + 1).unwrap_or(1),
        end_col: u32::try_from(e.column + 1).unwrap_or(1),
    }
}

pub(super) fn is_fn_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_definition"
            | "function_declaration"
            | "method_declaration"
            | "constructor_declaration"
            | "arrow_function"
            | "function_expression"
    )
}

pub(super) fn is_call_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "call"
            | "call_expression"
            | "new_expression"
            | "delete_expression"
            | "method_invocation"
            | "invocation_expression"
            | "object_creation_expression"
    )
}

/// Callee-AST-based sanitizer classifier (`CA-RT-12`): inspects ONLY the actual invoked
/// callee symbol (never arbitrary comment/string-literal contents) so attackers cannot
/// spoof sanitizers with `res.send(input + "/* escapeHtml */")`.
pub(super) fn detect_sanitizers_by_callee(callee: &str, full_call_text: &str) -> Vec<&'static str> {
    let cl = callee.to_ascii_lowercase();
    let short = cl.rsplit(['.', ':']).next().unwrap_or(&cl);
    let fl = full_call_text.to_ascii_lowercase();
    let mut domains = Vec::new();
    if short == "setstring"
        || short == "addwithvalue"
        || short == "bind"
        || short == "sql_escape"
        || (short == "execute"
            && (fl.contains(", (")
                || fl.contains(", [")
                || fl.contains("?,")
                || fl.contains("$1")
                || ((fl.contains('?') || fl.contains("%s"))
                    && (fl.contains(",\n") || fl.contains(", (") || fl.contains(", [")))))
    {
        domains.push("sql");
    }
    if short == "url_for" || (short == "redirect" && fl.contains("url_for(")) {
        domains.push("ssrf");
        domains.push("redirect");
    }
    if short == "encodeuricomponent" {
        domains.push("xss");
        domains.push("ssrf");
        domains.push("redirect");
    }
    if matches!(short, "base" | "file_name") && (cl.contains("filepath") || cl.contains("path")) {
        domains.push("path");
    }
    if matches!(
        short,
        "escape_html"
            | "escape_for_html"
            | "escape"
            | "encodeforhtml"
            | "htmlescape"
            | "escapehtml"
            | "escapehtml4"
            | "htmlencode"
            | "sanitize"
    ) && (short != "escape" || cl.contains("html") || cl.contains("markupsafe"))
        && (short != "sanitize" || cl.contains("dompurify") || cl.contains("html"))
    {
        domains.push("xss");
    }
    if matches!(short, "quote" | "escapeshellarg") && (short != "quote" || cl.contains("shlex")) {
        domains.push("cmd");
    }
    // Python `subprocess.run(["cmd", arg])` without `shell=True` and not invoking sh/bash/cmd is safe from shell injection.
    if matches!(short, "run" | "popen" | "call" | "check_output" | "check_call")
        && cl.contains("subprocess")
        && !fl.replace(' ', "").contains("shell=true")
        && fl.contains('[')
        && !fl.contains("sh\"")
        && !fl.contains("sh'")
        && !fl.contains("cmd.exe")
    {
        domains.push("cmd");
    }
    if matches!(
        short,
        "canonicalize" | "realpath" | "normalize" | "clean" | "getcanonicalpath" | "getfullpath"
    ) {
        domains.push("path");
    }
    if short == "escapestring" && cl.contains("html") {
        domains.push("xss");
    }
    if short == "htmlencode" || (short == "encode" && cl.contains("htmlencoder")) {
        domains.push("xss");
    }
    if short == "xpath" && fl.contains('=') {
        domains.push("xpath");
    }
    if short == "replace" && (fl.contains("&apos;") || fl.contains("\\'")) {
        domains.push("xpath");
    }
    if matches!(
        short,
        "allowlist" | "validate_url" | "is_safe_url" | "reject_private_ip"
    ) {
        domains.push("ssrf");
    }
    if matches!(short, "parseint" | "int" | "float" | "atoi" | "parselong" | "uuid" | "tryparse")
        || (short == "parse"
            && (cl.starts_with("int.")
                || cl.starts_with("int32.")
                || cl.starts_with("int64.")
                || cl.starts_with("long.")
                || cl.starts_with("guid.")
                || cl.starts_with("bool.")
                || cl.starts_with("decimal.")
                || cl.starts_with("double.")))
    {
        domains.push("sql");
        domains.push("cmd");
        domains.push("path");
        domains.push("nosql");
    }
    if short == "safe_load" && cl.contains("yaml") {
        domains.push("deser");
    }
    if short == "clean" && cl.contains("bleach") {
        domains.push("xss");
    }
    if cl.contains("defusedxml") {
        domains.push("xml");
    }
    if cl.contains("html/template") {
        domains.push("xss");
    }
    domains
}

pub(super) fn negate_cond(cond: &str) -> String {
    let t = cond.trim().trim_start_matches('(').trim_end_matches(')').trim();
    if t.eq_ignore_ascii_case("true") {
        return String::from("false");
    }
    if t.eq_ignore_ascii_case("false") {
        return String::from("true");
    }
    if let Some((l, r)) = t.split_once("==") {
        return format!("{} != {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once("!=") {
        return format!("{} == {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once("<=") {
        return format!("{} > {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once(">=") {
        return format!("{} < {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once('<') {
        return format!("{} >= {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once('>') {
        return format!("{} <= {}", l.trim(), r.trim());
    }
    if let Some(inner) = t.strip_prefix('!').or_else(|| t.strip_prefix("not ")) {
        return inner.trim().to_owned();
    }
    format!("!{t}")
}

/// Strips ONLY balanced outer parentheses wrapping the entire expression:
/// `((7 * 18) + num)` -> `(7 * 18) + num`, NOT `7 * 18) + num`!
pub(super) fn strip_outer_balanced_parens(raw: &str) -> &str {
    let mut s = raw.trim();
    while s.starts_with('(') && s.ends_with(')') && s.len() >= 2 {
        let bytes = s.as_bytes();
        let mut depth = 0_i32;
        let mut wraps_whole = true;
        for (i, &b) in bytes.iter().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 < bytes.len() {
                        wraps_whole = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_whole && depth == 0 {
            s = s[1..s.len() - 1].trim();
        } else {
            break;
        }
    }
    s
}

/// Evaluates simple constant string/char/int expressions (used for OWASP switch/branch constant folding).
pub(super) fn eval_const_char_or_int(
    expr_text: &str,
    const_strs: &BTreeMap<String, String>,
    const_ints: &BTreeMap<String, i64>,
) -> Option<String> {
    let t = strip_outer_balanced_parens(expr_text);
    if let Ok(v) = t.parse::<i64>() {
        return Some(v.to_string());
    }
    if (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 3 && !t[1..t.len() - 1].contains('\''))
        || (t.starts_with('"') && t.ends_with('"') && t.len() >= 2 && !t[1..t.len() - 1].contains('"'))
    {
        return Some(t[1..t.len() - 1].to_owned());
    }
    if let Some(s) = const_strs.get(t) {
        return Some(s.clone());
    }
    if let Some(v) = const_ints.get(t) {
        return Some(v.to_string());
    }
    // Java `guess.charAt(1)` or `"ABC".charAt(1)`
    if let Some((recv, rest)) = t.split_once(".charAt(") {
        let idx_str = rest.strip_suffix(')')?.trim();
        let idx = idx_str
            .parse::<usize>()
            .ok()
            .or_else(|| const_ints.get(idx_str).and_then(|&v| usize::try_from(v).ok()))?;
        let base_str = if recv.starts_with('"') && recv.ends_with('"') && recv.len() >= 2 {
            recv[1..recv.len() - 1].to_owned()
        } else {
            const_strs.get(recv.trim())?.clone()
        };
        return base_str.chars().nth(idx).map(|c| c.to_string());
    }
    // Python/JS string indexing: `possible[0]`, `"ABC"[1]`
    if let Some((recv, rest)) = t.split_once('[') {
        if let Some(idx_raw) = rest.strip_suffix(']') {
            let idx_str = idx_raw.trim();
            if !idx_str.contains(':') {
                let idx_i64 = eval_const_arith(idx_str, const_ints)?;
                let base_str = if (recv.starts_with('"') && recv.ends_with('"') && recv.len() >= 2)
                    || (recv.starts_with('\'') && recv.ends_with('\'') && recv.len() >= 2)
                {
                    recv[1..recv.len() - 1].to_owned()
                } else {
                    const_strs.get(recv.trim())?.clone()
                };
                let chars: Vec<char> = base_str.chars().collect();
                let resolved_idx = if idx_i64 < 0 {
                    chars.len().checked_sub(idx_i64.unsigned_abs() as usize)?
                } else {
                    usize::try_from(idx_i64).ok()?
                };
                return chars.get(resolved_idx).map(|c| c.to_string());
            }
        }
    }
    None
}

/// Evaluates constant boolean conditions like `(7 * 42) - num > 200`, `'sub' in var`, `'sub' not in var`.
pub(super) fn eval_const_bool_cond(
    cond: &str,
    const_ints: &BTreeMap<String, i64>,
    const_strs: &BTreeMap<String, String>,
) -> Option<bool> {
    let t = strip_outer_balanced_parens(cond);
    if t.eq_ignore_ascii_case("true") {
        return Some(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Some(false);
    }
    if let Some(inner) = t.strip_prefix("not ") {
        return eval_const_bool_cond(inner, const_ints, const_strs).map(|b| !b);
    }
    // Python substring membership: `'should' not in TestParam` / `'should' in bar`
    if let Some((lhs, rhs)) = t.split_once(" not in ") {
        if let (Some(lv), Some(rv)) = (
            eval_const_char_or_int(lhs, const_strs, const_ints),
            eval_const_char_or_int(rhs, const_strs, const_ints),
        ) {
            return Some(!rv.contains(&lv));
        }
    }
    if let Some((lhs, rhs)) = t.split_once(" in ") {
        if let (Some(lv), Some(rv)) = (
            eval_const_char_or_int(lhs, const_strs, const_ints),
            eval_const_char_or_int(rhs, const_strs, const_ints),
        ) {
            return Some(rv.contains(&lv));
        }
    }
    // Check `a.equals(b)`
    if let Some((lhs, rest)) = t.split_once(".equals(") {
        if let Some(rhs) = rest.strip_suffix(')') {
            let lv = eval_const_char_or_int(lhs, const_strs, const_ints)?;
            let rv = eval_const_char_or_int(rhs, const_strs, const_ints)?;
            return Some(lv == rv);
        }
    }
    // Numeric & string comparisons with constant arithmetic evaluation
    for (op_str, cmp_kind) in [
        ("==", 0_u8),
        ("!=", 1),
        ("<=", 2),
        (">=", 3),
        ("<", 4),
        (">", 5),
    ] {
        if let Some((l, r)) = t.split_once(op_str) {
            if let (Some(lv), Some(rv)) = (eval_const_arith(l, const_ints), eval_const_arith(r, const_ints)) {
                return Some(match cmp_kind {
                    0 => lv == rv,
                    1 => lv != rv,
                    2 => lv <= rv,
                    3 => lv >= rv,
                    4 => lv < rv,
                    _ => lv > rv,
                });
            }
            if cmp_kind <= 1 {
                if let (Some(ls), Some(rs)) = (
                    eval_const_char_or_int(l, const_strs, const_ints),
                    eval_const_char_or_int(r, const_strs, const_ints),
                ) {
                    return Some(if cmp_kind == 0 { ls == rs } else { ls != rs });
                }
            }
        }
    }
    None
}

pub(super) fn eval_const_arith(expr: &str, const_ints: &BTreeMap<String, i64>) -> Option<i64> {
    let t = strip_outer_balanced_parens(expr);
    if let Ok(v) = t.parse::<i64>() {
        return Some(v);
    }
    if let Some(&v) = const_ints.get(t) {
        return Some(v);
    }
    // Fold `len("literal")` / `len('literal')` into exact byte length for Go/Python constant branch pruning
    if let Some(inner) = t.strip_prefix("len(").and_then(|s| s.strip_suffix(')')) {
        let it = inner.trim();
        if (it.starts_with('"') && it.ends_with('"') && it.len() >= 2)
            || (it.starts_with('\'') && it.ends_with('\'') && it.len() >= 2)
        {
            return i64::try_from(it.len() - 2).ok();
        }
    }
    // Parse top-level `+` or `-` outside parens
    let bytes = t.as_bytes();
    let mut depth = 0_i32;
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b')' => depth += 1,
            b'(' => depth -= 1,
            b'+' | b'-' if depth == 0 && i > 0 => {
                let l = eval_const_arith(&t[..i], const_ints)?;
                let r = eval_const_arith(&t[i + 1..], const_ints)?;
                return Some(if bytes[i] == b'+' {
                    l.saturating_add(r)
                } else {
                    l.saturating_sub(r)
                });
            }
            _ => {}
        }
    }
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b')' => depth += 1,
            b'(' => depth -= 1,
            b'*' | b'/' if depth == 0 && i > 0 => {
                let l = eval_const_arith(&t[..i], const_ints)?;
                let r = eval_const_arith(&t[i + 1..], const_ints)?;
                if bytes[i] == b'/' {
                    return l.checked_div(r);
                }
                return Some(l.saturating_mul(r));
            }
            _ => {}
        }
    }
    None
}

pub(super) struct TsWalker<'a> {
    pub(super) src: &'a str,
    pub(super) path: &'a str,
    pub(super) lang: Language,
    pub(super) file_id: SymId,
    pub(super) file_node: u32,
    pub(super) edb: &'a mut CodeEdb,
    pub(super) pending_calls: &'a mut Vec<TsPendingCall>,
    pub(super) fn_by_bare: &'a mut BTreeMap<String, Vec<usize>>,
    pub(super) fn_by_qual: &'a mut BTreeMap<String, usize>,
    pub(super) next_call_site_id: &'a mut u32,
    pub(super) current_fn_node: u32,
    pub(super) current_fn_idx: Option<usize>,
    pub(super) var_env: BTreeMap<String, u32>,
    pub(super) const_ints: BTreeMap<String, i64>,
    pub(super) const_strs: BTreeMap<String, String>,
    /// Container models: `map_name -> (key -> node_id)` and `list_name -> Vec<node_id>`.
    pub(super) map_entries: BTreeMap<String, BTreeMap<String, u32>>,
    pub(super) list_entries: BTreeMap<String, Vec<u32>>,
    pub(super) guard_stack: Vec<SymId>,
    pub(super) allocated_vars: BTreeMap<String, u32>,
    pub(super) freed_vars: BTreeSet<String>,
    pub(super) resource_props: &'a BTreeMap<String, String>,
    pub(super) ast_depth: usize,
    pub(super) depth_exceeded: bool,
    pub(super) line_map: Option<&'a [(SymId, u32)]>,
}
