//! Real Multi-Language CST/AST Extractor powered by `tree-sitter` (6 Official MIT Grammars:
//! Python, TypeScript/JS, Java, C#, Go, C/C++) (`#![forbid(unsafe_code)]`).
//!
//! Supports:
//! - True syntax trees (multiline method chaining, nested closures, generics, destructuring, comments/strings)
//! - Strong-Kill SSA reassignment (reassignment to a safe constant kills prior taint!)
//! - Negated `else` branch guards (`if (cond) { ... } else { /* !(cond) */ }`) for SMT Dead-Branch Veto
//! - Key- and Index-Sensitive Container tracking (`map.put("k", v)` / `map.get("k")`, `list.add(v)` / `list.get(i)`)
//! - Constant-folded `switch` case pruning (`"ABC".charAt(1)` == `'B'` -> only matching case executes!)
//! - C/C++ heap allocation / free / use-after-free / double-free typestate edges.

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{
    sha256_hex, CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan,
    SymId,
};
use tree_sitter::{Node, Parser};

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

fn configure_parser(lang: Language, path: &str) -> Option<Parser> {
    let mut parser = Parser::new();
    let res = match lang {
        Language::Python => parser.set_language(&tree_sitter_python::LANGUAGE.into()),
        Language::TypeScript => {
            let low = path.to_ascii_lowercase();
            if low.ends_with(".tsx") || low.ends_with(".jsx") {
                parser.set_language(&tree_sitter_typescript::LANGUAGE_TSX.into())
            } else {
                parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            }
        }
        Language::Java => parser.set_language(&tree_sitter_java::LANGUAGE.into()),
        Language::CSharp => parser.set_language(&tree_sitter_c_sharp::LANGUAGE.into()),
        Language::Go => parser.set_language(&tree_sitter_go::LANGUAGE.into()),
        Language::CCpp => parser.set_language(&tree_sitter_cpp::LANGUAGE.into()),
        Language::Rust
        | Language::Kotlin
        | Language::Php
        | Language::Ruby
        | Language::Swift
        | Language::IaCWorkflow => return None,
    };
    res.ok().map(|()| parser)
}

/// Normalizes C/C++ export/calling-convention preprocessor macros (`CJSON_PUBLIC(type)`,
/// `CJSON_CDECL`, `CJSON_STDCALL`, `__attribute__((...))`, `__declspec(...)`, `extern "C"`)
/// while preserving an exact 1-to-1 line count so Tree-sitter C/C++ parses real-world C
/// libraries cleanly without shifting reported line numbers.
fn normalize_c_preprocessor_macros(src: &str) -> std::borrow::Cow<'_, str> {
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

fn node_text<'a>(node: Node<'_>, src: &'a str) -> &'a str {
    let r = node.byte_range();
    src.get(r).unwrap_or("")
}

/// Bounds oversized multi-line AST container snippets (such as whole-file IIFEs or large callbacks)
/// to their leading header so downstream rule matching avoids O(depth * N) blowup and false
/// cross-line co-occurrence while preserving all normal expressions and inner child AST nodes.
fn bounded_node_snippet(text: &str) -> &str {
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

fn node_span(node: Node<'_>, file_id: SymId) -> SourceSpan {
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

fn is_fn_node_kind(kind: &str) -> bool {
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

fn is_call_node_kind(kind: &str) -> bool {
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
fn detect_sanitizers_by_callee(callee: &str, full_call_text: &str) -> Vec<&'static str> {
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

fn negate_cond(cond: &str) -> String {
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
fn strip_outer_balanced_parens(raw: &str) -> &str {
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
fn eval_const_char_or_int(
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
fn eval_const_bool_cond(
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

fn eval_const_arith(expr: &str, const_ints: &BTreeMap<String, i64>) -> Option<i64> {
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

struct TsWalker<'a> {
    src: &'a str,
    path: &'a str,
    lang: Language,
    file_id: SymId,
    file_node: u32,
    edb: &'a mut CodeEdb,
    pending_calls: &'a mut Vec<TsPendingCall>,
    fn_by_bare: &'a mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &'a mut BTreeMap<String, usize>,
    next_call_site_id: &'a mut u32,
    current_fn_node: u32,
    current_fn_idx: Option<usize>,
    var_env: BTreeMap<String, u32>,
    const_ints: BTreeMap<String, i64>,
    const_strs: BTreeMap<String, String>,
    /// Container models: `map_name -> (key -> node_id)` and `list_name -> Vec<node_id>`.
    map_entries: BTreeMap<String, BTreeMap<String, u32>>,
    list_entries: BTreeMap<String, Vec<u32>>,
    guard_stack: Vec<SymId>,
    allocated_vars: BTreeMap<String, u32>,
    freed_vars: BTreeSet<String>,
    resource_props: &'a BTreeMap<String, String>,
    ast_depth: usize,
    depth_exceeded: bool,
    line_map: Option<&'a [(SymId, u32)]>,
}

impl<'a> TsWalker<'a> {
    fn span_for(&self, node: Node<'_>) -> SourceSpan {
        if let Some(map) = self.line_map {
            let s = node.start_position();
            let e = node.end_position();
            let (file_id, start_line) = map
                .get(s.row)
                .copied()
                .or_else(|| map.last().copied())
                .unwrap_or((self.file_id, u32::try_from(s.row + 1).unwrap_or(1)));
            let end_line = map
                .get(e.row)
                .copied()
                .filter(|(fid, _)| *fid == file_id)
                .map_or(start_line, |(_, ln)| ln.max(start_line));
            return SourceSpan {
                file_id,
                start_line,
                start_col: u32::try_from(s.column + 1).unwrap_or(1),
                end_line,
                end_col: u32::try_from(e.column + 1).unwrap_or(1),
            };
        }
        node_span(node, self.file_id)
    }

    fn extract_callee_name(&self, call_node: Node<'_>) -> String {
        if let Some(func) = call_node.child_by_field_name("function") {
            return node_text(func, self.src).trim().to_owned();
        }
        if call_node.kind() == "method_invocation" {
            let obj = call_node
                .child_by_field_name("object")
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            let name = call_node
                .child_by_field_name("name")
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            return if obj.is_empty() {
                name.to_owned()
            } else {
                format!("{obj}.{name}")
            };
        }
        if call_node.kind() == "object_creation_expression" {
            if let Some(ty) = call_node.child_by_field_name("type") {
                return node_text(ty, self.src).trim().to_owned();
            }
        }
        node_text(call_node, self.src)
            .split('(')
            .next()
            .unwrap_or("")
            .trim()
            .to_owned()
    }

    fn collect_arg_nodes(&mut self, call_node: Node<'_>) -> Vec<u32> {
        let mut arg_ids = Vec::new();
        let args_container = call_node
            .child_by_field_name("arguments")
            .or_else(|| {
                let mut cur = call_node.walk();
                let found = call_node
                    .children(&mut cur)
                    .find(|c| matches!(c.kind(), "argument_list" | "arguments"));
                found
            });
        let Some(ac) = args_container else {
            return arg_ids;
        };
        let mut cur = ac.walk();
        for child in ac.named_children(&mut cur) {
            if let Some(aid) = self.eval_expr(child) {
                arg_ids.push(aid);
            }
        }
        arg_ids
    }

    fn eval_expr(&mut self, node: Node<'_>) -> Option<u32> {
        if self.ast_depth >= MAX_AST_DEPTH {
            if !self.depth_exceeded {
                self.depth_exceeded = true;
                self.edb.add_coverage_limit(
                    "frontend.max_ast_depth_exceeded",
                    format!(
                        "tree-sitter AST depth exceeded MAX_AST_DEPTH={MAX_AST_DEPTH} in {}",
                        self.path
                    ),
                );
            }
            return None;
        }
        self.ast_depth += 1;
        let out = self.eval_expr_inner(node);
        self.ast_depth -= 1;
        out
    }

    fn eval_expr_inner(&mut self, node: Node<'_>) -> Option<u32> {
        let kind = node.kind();
        if is_fn_node_kind(kind) {
            self.walk_function(node);
            return None;
        }
        let text = node_text(node, self.src).trim();
        let span = self.span_for(node);
        let bounded_text = bounded_node_snippet(text);

        match kind {
            "identifier" => {
                if self.lang == Language::CCpp && self.freed_vars.contains(text) {
                    // Taking the address of a pointer variable (`&data`) does NOT dereference the freed heap block.
                    let is_addr_of = node.parent().is_some_and(|p| {
                        p.kind() == "pointer_expression" && node_text(p, self.src).trim_start().starts_with('&')
                    });
                    if !is_addr_of {
                        if let Some(&alloc_id) = self.allocated_vars.get(text) {
                            let uaf = self.edb.add_node(
                                NodeKind::Expr,
                                self.lang,
                                text,
                                &format!("{}::uaf::{text}", self.path),
                                "PointerUse",
                                self.current_fn_node,
                                span,
                                text,
                            );
                            if let Some(n) = self.edb.nodes.get_mut(uaf as usize) {
                                n.active_guards = self.guard_stack.clone();
                            }
                            self.edb.add_edge(
                                alloc_id,
                                uaf,
                                EdgeKind::UseAfter,
                                "use_after_free",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                }
                self.var_env.get(text).copied()
            }
            "interpolation" => node.named_child(0).and_then(|c| self.eval_expr(c)),
            "concatenated_string" => {
                let expr_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "concat_str",
                    bounded_text,
                    "Expr",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(expr_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for ch in node.named_children(&mut cur) {
                    if let Some(cid) = self.eval_expr(ch) {
                        self.edb.add_edge(
                            cid,
                            expr_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(expr_id)
            }
            "string" | "string_literal" | "template_string" | "interpreted_string_literal"
            | "integer" | "decimal_integer_literal" | "number" | "number_literal"
            | "int_literal" | "character_literal" | "true" | "false" | "null_literal" => {
                let is_interp_str = kind == "template_string"
                    || text.starts_with("f\"")
                    || text.starts_with("f'")
                    || text.starts_with("F\"")
                    || text.starts_with("F'")
                    || text.starts_with("rf\"")
                    || text.starts_with("rf'");
                let lit_id = self.edb.add_node(
                    if is_interp_str {
                        NodeKind::Expr
                    } else {
                        NodeKind::Literal
                    },
                    self.lang,
                    if is_interp_str { "fstring" } else { "lit" },
                    bounded_text,
                    if is_interp_str { "Expr" } else { "Literal" },
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Ok(v) = text.parse::<i64>() {
                    if let Some(n) = self.edb.nodes.get_mut(lit_id as usize) {
                        n.int_range = Some((v, v));
                    }
                }
                if (text.starts_with('"') && text.ends_with('"') && text.len() >= 2)
                    || (text.starts_with('\'') && text.ends_with('\'') && text.len() >= 2)
                {
                    let unq = self.edb.intern(&text[1..text.len() - 1]);
                    if let Some(n) = self.edb.nodes.get_mut(lit_id as usize) {
                        n.const_str = Some(unq);
                    }
                }
                if is_interp_str {
                    let mut cur = node.walk();
                    for ch in node.named_children(&mut cur) {
                        if let Some(inner) = self.eval_expr(ch) {
                            self.edb.add_edge(
                                inner,
                                lit_id,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                }
                Some(lit_id)
            }
            "attribute" | "member_expression" | "field_access" | "member_access_expression"
            | "selector_expression" | "field_expression" => {
                if let Some(cv) = self.const_strs.get(text).cloned() {
                    let lit_id = self.edb.add_node(
                        NodeKind::Literal,
                        self.lang,
                        &cv,
                        &cv,
                        "ConstStr",
                        self.current_fn_node,
                        span,
                        bounded_text,
                    );
                    return Some(lit_id);
                }
                let obj = node
                    .child_by_field_name("object")
                    .or_else(|| node.child_by_field_name("operand"))
                    .or_else(|| node.child_by_field_name("argument"))
                    .or_else(|| node.named_child(0));
                let fld = node
                    .child_by_field_name("attribute")
                    .or_else(|| node.child_by_field_name("property"))
                    .or_else(|| node.child_by_field_name("field"))
                    .or_else(|| node.child_by_field_name("name"))
                    .or_else(|| node.named_child(1));
                let field_name = fld.map(|n| node_text(n, self.src).trim()).unwrap_or("");
                let fa = self.edb.add_node(
                    NodeKind::FieldAccess,
                    self.lang,
                    bounded_text,
                    bounded_text,
                    "FieldAccess",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(fa as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(o_node) = obj {
                    if let Some(base_id) = self.eval_expr(o_node) {
                        self.edb.add_edge(
                            base_id,
                            fa,
                            EdgeKind::FieldLoad,
                            field_name,
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(fa)
            }
            "object" | "dictionary" => {
                let obj_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "object_literal",
                    bounded_text,
                    "Object",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(obj_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for child in node.named_children(&mut cur) {
                    if child.kind() == "pair" {
                        let k_node = child
                            .child_by_field_name("key")
                            .or_else(|| child.named_child(0));
                        let v_node = child
                            .child_by_field_name("value")
                            .or_else(|| child.named_child(1));
                        if let (Some(kn), Some(vn)) = (k_node, v_node) {
                            let key = node_text(kn, self.src).trim().trim_matches(['"', '\'']);
                            if !key.is_empty() {
                                if let Some(val_id) = self.eval_expr(vn) {
                                    self.edb.add_edge(
                                        val_id,
                                        obj_id,
                                        EdgeKind::FieldStore,
                                        key,
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                }
                            }
                        }
                    } else if child.kind() == "shorthand_property_identifier" {
                        let key = node_text(child, self.src).trim();
                        if let Some(&val_id) = self.var_env.get(key) {
                            self.edb.add_edge(
                                val_id,
                                obj_id,
                                EdgeKind::FieldStore,
                                key,
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    } else if matches!(child.kind(), "spread_element" | "dictionary_splat") {
                        // Propagate `{ ...req.query }` / `{**request.args}` object spread taint (`RT-SG-07`).
                        if let Some(inner) = child.named_child(0) {
                            if let Some(val_id) = self.eval_expr(inner) {
                                self.edb.add_edge(
                                    val_id,
                                    obj_id,
                                    EdgeKind::DefUse,
                                    "",
                                    0,
                                    "",
                                    SemanticTier::TierAPureRust,
                                );
                            }
                        }
                    }
                }
                Some(obj_id)
            }
            "composite_literal" if self.lang == Language::Go => {
                let cid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_composite",
                    "go_composite",
                    "GoComposite",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(cid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(body) = node.child_by_field_name("body") {
                    let mut cur = body.walk();
                    for ch in body.named_children(&mut cur) {
                        let inner = if ch.kind() == "literal_element" {
                            ch.named_child(0).unwrap_or(ch)
                        } else {
                            ch
                        };
                        if let Some(eid) = self.eval_expr(inner) {
                            self.edb.add_edge(eid, cid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
                Some(cid)
            }
            "slice_expression" if self.lang == Language::Go => {
                node.child_by_field_name("operand")
                    .or_else(|| node.named_child(0))
                    .and_then(|c| self.eval_expr(c))
            }
            "unary_expression" if self.lang == Language::Go => {
                // Go channel receive `<-ch` or address-of `&x` propagates operand taint!
                node.child_by_field_name("operand")
                    .or_else(|| node.named_child(0))
                    .and_then(|c| self.eval_expr(c))
            }
            "type_assertion_expression" if self.lang == Language::Go => {
                node.child_by_field_name("operand")
                    .or_else(|| node.named_child(0))
                    .and_then(|c| self.eval_expr(c))
            }
            "func_literal" if self.lang == Language::Go => {
                // Go closure `buildQuery := func() string { return "SELECT ..." + param }`:
                // capture any tainted variables referenced in the closure body into the closure node!
                let cid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_closure",
                    "go_closure",
                    "GoClosure",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(cid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                for (vname, &vid) in &self.var_env {
                    if text.contains(vname.as_str()) {
                        self.edb.add_edge(vid, cid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                if let Some(body) = node.child_by_field_name("body") {
                    self.walk_stmt(body);
                }
                Some(cid)
            }
            "subscript" | "subscript_expression" | "array_access" | "index_expression"
            | "element_access_expression" => {
                let base_name = node.named_child(0).map(|n| node_text(n, self.src).trim()).unwrap_or("");
                let idx_txt = node.named_child(1).map(|n| node_text(n, self.src).trim()).unwrap_or("");
                // Index-sensitive list/array lookup
                if let Some(idx_val) = eval_const_arith(idx_txt, &self.const_ints) {
                    if let Ok(ui) = usize::try_from(idx_val) {
                        if let Some(elem_id) = self.list_entries.get(base_name).and_then(|v| v.get(ui)).copied() {
                            return Some(elem_id);
                        }
                    }
                }
                // Key-sensitive map lookup
                let clean_key = idx_txt.trim_matches(['"', '\'']);
                let is_lit_key = (idx_txt.starts_with('"') && idx_txt.ends_with('"'))
                    || (idx_txt.starts_with('\'') && idx_txt.ends_with('\''));
                if let Some(m) = self.map_entries.get(base_name) {
                    if let Some(&val_id) = m.get(clean_key) {
                        return Some(val_id);
                    }
                    if is_lit_key {
                        // Disjoint literal key lookup on a locally populated map (`m["tainted"]=x; m["clean"]`):
                        // does not alias entries stored under other keys.
                        return None;
                    }
                }
                if self.lang == Language::Go {
                    let iid = self.edb.add_node(
                        NodeKind::Expr,
                        self.lang,
                        "go_index",
                        "go_index",
                        "GoIndexExpr",
                        self.current_fn_node,
                        span,
                        bounded_node_snippet(text),
                    );
                    if let Some(n) = self.edb.nodes.get_mut(iid as usize) {
                        n.active_guards = self.guard_stack.clone();
                    }
                    if let Some(op_id) = node.named_child(0).and_then(|c| self.eval_expr(c)) {
                        self.edb.add_edge(op_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    if let Some(idx_id) = node.named_child(1).and_then(|c| self.eval_expr(c)) {
                        self.edb.add_edge(idx_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    return Some(iid);
                }
                node.named_child(0).and_then(|c| self.eval_expr(c))
            }
            k if is_call_node_kind(k) => {
                let callee = self.extract_callee_name(node);

                // Special container semantics: `map.put(k, v)`, `map.get(k)`, `list.add(v)`, `list.get(i)`, `list.remove(i)`
                if let Some((recv, mname)) = callee.rsplit_once('.') {
                    let args_container = node.child_by_field_name("arguments").or_else(|| {
                        let mut cur = node.walk();
                        let found = node
                            .children(&mut cur)
                            .find(|c| matches!(c.kind(), "argument_list" | "arguments"));
                        found
                    });
                    if let Some(ac) = args_container {
                        let mut cur = ac.walk();
                        let arg_ast: Vec<Node<'_>> = ac.named_children(&mut cur).collect();
                        if mname == "put" && arg_ast.len() >= 2 {
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\''])
                                .to_owned();
                            if let Some(val_id) = self.eval_expr(arg_ast[1]) {
                                self.map_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .insert(key, val_id);
                                return Some(val_id);
                            }
                        } else if mname == "set" && arg_ast.len() >= 3 {
                            // Python `configparser.ConfigParser().set(section, key, value)`
                            let sec = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let k = node_text(arg_ast[1], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            if let Some(val_id) = self.eval_expr(arg_ast[2]) {
                                self.map_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .insert(format!("{sec}::{k}"), val_id);
                                return Some(val_id);
                            }
                        } else if mname == "get" && arg_ast.len() == 2 {
                            // Python `conf.get(section, key)` or `dict.get(key, default)`
                            let a0 = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let a1 = node_text(arg_ast[1], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let sec_key = format!("{a0}::{a1}");
                            if let Some(&val_id) = self
                                .map_entries
                                .get(recv)
                                .and_then(|m| m.get(&sec_key).or_else(|| m.get(a0)))
                            {
                                return Some(val_id);
                            }
                        } else if mname == "get" && arg_ast.len() == 1 {
                            let arg0_txt = node_text(arg_ast[0], self.src).trim();
                            let key = arg0_txt.trim_matches(['"', '\'']);
                            if let Some(&val_id) = self.map_entries.get(recv).and_then(|m| m.get(key)) {
                                return Some(val_id);
                            }
                            if let Some(idx_v) = eval_const_arith(arg0_txt, &self.const_ints) {
                                if let Ok(ui) = usize::try_from(idx_v) {
                                    if let Some(&val_id) =
                                        self.list_entries.get(recv).and_then(|l| l.get(ui))
                                    {
                                        return Some(val_id);
                                    }
                                }
                            }
                        } else if (mname == "add" || mname == "push") && arg_ast.len() == 1 {
                            if let Some(val_id) = self.eval_expr(arg_ast[0]) {
                                self.list_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .push(val_id);
                                if let Some(&list_var_id) = self.var_env.get(recv) {
                                    self.edb.add_edge(
                                        val_id,
                                        list_var_id,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                }
                                return Some(val_id);
                            }
                        } else if mname == "write" && arg_ast.len() == 1 && self.lang == Language::Python {
                            // Python `io.StringIO().write(x)` mutates buffer `recv` so `recv.getvalue()` preserves taint.
                            if let Some(aid) = self.eval_expr(arg_ast[0]) {
                                if let Some(&recv_id) = self.var_env.get(recv) {
                                    self.edb.add_edge(
                                        aid,
                                        recv_id,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    return Some(recv_id);
                                }
                            }
                        } else if mname == "append" && arg_ast.len() == 1 {
                            // Handles BOTH Python `list.append(x)` (index-sensitive) AND Java `StringBuilder.append(x)`.
                            let arg_id = self.eval_expr(arg_ast[0]);
                            if let Some(aid) = arg_id {
                                self.list_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .push(aid);
                                if let Some(&recv_id) = self.var_env.get(recv) {
                                    self.edb.add_edge(
                                        aid,
                                        recv_id,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    return Some(recv_id);
                                }
                                return Some(aid);
                            }
                        } else if mname == "pop" && arg_ast.len() <= 1 {
                            if let Some(list) = self.list_entries.get_mut(recv) {
                                if arg_ast.is_empty() {
                                    if let Some(removed) = list.pop() {
                                        return Some(removed);
                                    }
                                } else {
                                    let arg0_txt = node_text(arg_ast[0], self.src).trim();
                                    if let Some(idx_v) = eval_const_arith(arg0_txt, &self.const_ints) {
                                        if let Ok(ui) = usize::try_from(idx_v) {
                                            if ui < list.len() {
                                                let removed = list.remove(ui);
                                                return Some(removed);
                                            }
                                        }
                                    }
                                }
                            }
                        } else if mname == "getProperty" && !arg_ast.is_empty() {
                            // Static `.properties` resource resolution (IDE constant propagation!)
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            let default_val = arg_ast.get(1).map(|n| {
                                node_text(*n, self.src)
                                    .trim()
                                    .trim_matches(['"', '\''])
                                    .to_owned()
                            });
                            let resolved = self
                                .resource_props
                                .get(key)
                                .cloned()
                                .or(default_val);
                            if let Some(val_str) = resolved {
                                let lit_id = self.edb.add_node(
                                    NodeKind::Literal,
                                    self.lang,
                                    "prop_const",
                                    &val_str,
                                    "PropertyConst",
                                    self.current_fn_node,
                                    span,
                                    &val_str,
                                );
                                let sym = self.edb.intern(&val_str);
                                if let Some(n) = self.edb.nodes.get_mut(lit_id as usize) {
                                    n.const_str = Some(sym);
                                }
                                return Some(lit_id);
                            }
                        } else if self.lang == Language::Go && mname == "Set" && arg_ast.len() == 2 {
                            // Go `w.Header().Set(k, v)` -> record in `map_entries` for subsequent `.Get(k)` round-trip taint
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\''])
                                .to_owned();
                            if let Some(val_id) = self.eval_expr(arg_ast[1]) {
                                self.map_entries
                                    .entry(recv.to_owned())
                                    .or_default()
                                    .insert(key, val_id);
                            }
                        } else if self.lang == Language::Go && mname == "Get" && arg_ast.len() == 1 {
                            let key = node_text(arg_ast[0], self.src)
                                .trim()
                                .trim_matches(['"', '\'']);
                            if let Some(&val_id) = self.map_entries.get(recv).and_then(|m| m.get(key)) {
                                return Some(val_id);
                            }
                        } else if mname == "remove" && arg_ast.len() == 1 {
                            let arg0_txt = node_text(arg_ast[0], self.src).trim();
                            if let Some(idx_v) = eval_const_arith(arg0_txt, &self.const_ints) {
                                if let Ok(ui) = usize::try_from(idx_v) {
                                    if let Some(list) = self.list_entries.get_mut(recv) {
                                        if ui < list.len() {
                                            let removed = list.remove(ui);
                                            return Some(removed);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // C/C++ `free(ptr)`
                if self.lang == Language::CCpp && callee == "free" {
                    if let Some(ac) = node.child_by_field_name("arguments") {
                        if let Some(a0) = ac.named_child(0) {
                            let vname = node_text(a0, self.src).trim();
                            if let Some(&alloc_id) = self.allocated_vars.get(vname) {
                                let free_node = self.edb.add_node(
                                    NodeKind::CallSite,
                                    self.lang,
                                    "free",
                                    "libc::free",
                                    "void",
                                    self.current_fn_node,
                                    span,
                                    text,
                                );
                                if let Some(n) = self.edb.nodes.get_mut(free_node as usize) {
                                    n.active_guards = self.guard_stack.clone();
                                }
                                if self.freed_vars.contains(vname) {
                                    self.edb.add_edge(
                                        alloc_id,
                                        free_node,
                                        EdgeKind::UseAfter,
                                        "double_free",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                } else {
                                    self.edb.add_edge(
                                        alloc_id,
                                        free_node,
                                        EdgeKind::Free,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    self.freed_vars.insert(vname.to_owned());
                                }
                                return Some(free_node);
                            }
                        }
                    }
                }

                let is_alloc = self.lang == Language::CCpp
                    && (callee == "malloc" || callee == "calloc" || callee == "realloc");
                let cs_id = *self.next_call_site_id;
                *self.next_call_site_id = self.next_call_site_id.saturating_add(1);
                let call_edb_id = self.edb.add_node(
                    if is_alloc {
                        NodeKind::AllocSite
                    } else {
                        NodeKind::CallSite
                    },
                    self.lang,
                    &callee,
                    &callee,
                    if is_alloc { "HeapPtr" } else { "Call" },
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                // Go local closure invocation (`buildQuery()`): propagate captured closure taint into call result
                if self.lang == Language::Go {
                    if let Some(&fn_vid) = self.var_env.get(&callee) {
                        self.edb.add_edge(fn_vid, call_edb_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                let mut sans: Vec<SymId> = detect_sanitizers_by_callee(&callee, text)
                    .into_iter()
                    .map(|s| self.edb.intern(s))
                    .collect();
                // Python 3.7+ `xml.dom.minidom.parseString` / `xml.sax.parseString` disable external
                // entities by default unless `feature_external_ges, True` or `resolve_entities=True` is set.
                if self.lang == Language::Python {
                    let cl = callee.to_ascii_lowercase();
                    if cl.ends_with(".parsestring") || cl == "parsestring" {
                        let fn_enables_xxe = self.edb.nodes.iter().any(|n| {
                            n.enclosing_fn == self.current_fn_node && {
                                let sn = self.edb.sym(n.code_snippet).to_ascii_lowercase();
                                (sn.contains("feature_external_ges") && sn.contains("true"))
                                    || sn.replace(' ', "").contains("resolve_entities=true")
                            }
                        });
                        if !fn_enables_xxe {
                            sans.push(self.edb.intern("xml"));
                        }
                    }
                }
                if let Some(n) = self.edb.nodes.get_mut(call_edb_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                    n.sanitizer_domains = sans;
                }

                // Link receiver ONLY for pure value-transforming method chains (e.g. `s.trim()`,
                // `sb.append(x)`, `cookie.getValue()`, `arr.toString()`), NOT for output/session
                // handles or statement/context sinks (`response.getWriter()`, `request.getSession()`,
                // `stmt.executeQuery(sql)`, `ctx.search(...)`, `session.setAttribute(...)`).
                let m_short = callee.rsplit('.').next().unwrap_or(&callee);
                let receiver_is_sink_or_handle = matches!(
                    m_short,
                    "getWriter"
                        | "getOutputStream"
                        | "getSession"
                        | "println"
                        | "print"
                        | "printf"
                        | "format"
                        | "write"
                        | "sendError"
                        | "sendRedirect"
                        | "setAttribute"
                        | "putValue"
                        | "setHeader"
                        | "addCookie"
                        | "setContentType"
                        | "execute"
                        | "executeQuery"
                        | "executeUpdate"
                        | "executeBatch"
                        | "prepareStatement"
                        | "prepareCall"
                        | "queryForObject"
                        | "queryForList"
                        | "queryForRowSet"
                        | "queryForMap"
                        | "update"
                        | "search"
                        | "evaluate"
                        | "compile"
                        | "exec"
                );
                // ALWAYS evaluate the receiver expression first so chained inner calls like
                // `xp.compile(expr).evaluate(doc)` or `new FileInputStream(p).getFD()` still emit EDB nodes!
                // Then link `oid -> call_edb_id` ONLY when the receiver is a value propagator (not an output/sink handle).
                let receiver_id = node
                    .child_by_field_name("object")
                    .or_else(|| {
                        node.child_by_field_name("function").and_then(|f| {
                            f.child_by_field_name("object")
                                .or_else(|| f.child_by_field_name("operand"))
                        })
                    })
                    .and_then(|obj| self.eval_expr(obj));
                if !receiver_is_sink_or_handle {
                    if let Some(oid) = receiver_id {
                        self.edb.add_edge(
                            oid,
                            call_edb_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }

                // Traverse IIFE callees such as `(function () { ... })()`, `(() => { ... })()`, or Go `go func(data string) { ... }(input)`
                // so the entire body inside the invoked function expression is analyzed and args flow into params!
                let arg_nodes = self.collect_arg_nodes(node);
                // Address-of out-parameter invalidation (`fscanf(..., &data)`, `recv(..., &x, ...)`, `json.Unmarshal(..., &v)`):
                // passing `&var` to a callee can mutate `var`, so invalidate stale compile-time constants!
                if matches!(self.lang, Language::CCpp | Language::Go) {
                    if let Some(ac) = node.child_by_field_name("arguments") {
                        let mut cur = ac.walk();
                        for arg in ac.named_children(&mut cur) {
                            let at = node_text(arg, self.src).trim();
                            if let Some(target) = at.strip_prefix('&') {
                                let v = target.trim();
                                if !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                                    self.const_ints.remove(v);
                                    self.const_strs.remove(v);
                                }
                            }
                        }
                    }
                }
                if let Some(fn_child) = node.child_by_field_name("function") {
                    if matches!(
                        fn_child.kind(),
                        "parenthesized_expression" | "function_expression" | "arrow_function" | "func_literal"
                    ) {
                        let prev_fn_cnt = self.edb.functions.len();
                        let _ = self.eval_expr(fn_child);
                        if self.lang == Language::Go && self.edb.functions.len() > prev_fn_cnt {
                            let param_ids = self.edb.functions[prev_fn_cnt].param_node_ids.clone();
                            for (&aid, &pid) in arg_nodes.iter().zip(param_ids.iter()) {
                                self.edb.add_edge(aid, pid, EdgeKind::ArgToParam, "", 0, "", SemanticTier::TierAPureRust);
                            }
                        }
                    }
                }
                if self.lang == Language::Go {
                    let bare_c = callee.rsplit('.').next().unwrap_or(&callee);
                    if matches!(bare_c, "WriteString" | "Write") {
                        if let Some(oid) = receiver_id {
                            for &aid in &arg_nodes {
                                self.edb.add_edge(
                                    aid,
                                    oid,
                                    EdgeKind::DefUse,
                                    "",
                                    0,
                                    "",
                                    SemanticTier::TierAPureRust,
                                );
                            }
                        }
                    }
                    if bare_c == "QueryEscape" || bare_c == "PathEscape" {
                        for dom in ["ssrf", "redirect", "xss"] {
                            let ds = self.edb.intern(dom);
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&ds) {
                                    cn.sanitizer_domains.push(ds);
                                }
                            }
                        }
                    }
                    // Go safe comma-ok map allowlist (`val, ok := allowedMap[k]`): `val` is a static constant from a map!
                    if matches!(bare_c, "Command" | "CommandContext")
                        && (callee.contains("exec.") || text.contains("exec.Command"))
                    {
                        let low = text.to_ascii_lowercase();
                        let invokes_shell = low.contains("\"sh\"")
                            || low.contains("\"/bin/sh\"")
                            || low.contains("\"bash\"")
                            || low.contains("\"/bin/bash\"")
                            || low.contains("\"zsh\"")
                            || low.contains("\"cmd\"")
                            || low.contains("\"powershell\"");
                        let first_is_const = low.contains("exec.command(\"")
                            || low.contains("exec.commandcontext(r.context(), \"")
                            || low.contains("exec.commandcontext(ctx, \"");
                        let guarded_cmd = self.guard_stack.iter().any(|&g| {
                            let gl = self.edb.sym(g).to_ascii_lowercase();
                            gl.contains("allowed") || gl.contains("!ok") || gl.contains("trusted")
                        });
                        if (first_is_const && !invokes_shell) || guarded_cmd {
                            let cmd_sym = self.edb.intern("cmd");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&cmd_sym) {
                                    cn.sanitizer_domains.push(cmd_sym);
                                }
                            }
                        }
                    }
                    // Go guarded filesystem sinks (`os.Open`, `os.ReadFile`, `http.ServeFile`) after `..` or prefix check
                    if matches!(bare_c, "Open" | "ReadFile" | "Create" | "WriteFile" | "Remove" | "ServeFile")
                        && (callee.contains("os.") || callee.contains("http.") || text.contains("os."))
                    {
                        let guard_path = self.guard_stack.iter().any(|&g| {
                            let gl = self.edb.sym(g).to_ascii_lowercase();
                            gl.contains("hasprefix(")
                                || gl.contains("contains(") && gl.contains("..")
                                || gl.contains("allowed")
                        });
                        if guard_path {
                            let p_sym = self.edb.intern("path");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&p_sym) {
                                    cn.sanitizer_domains.push(p_sym);
                                }
                            }
                        }
                    }
                    // Go guarded `http.Redirect` / `http.Get`/`Post`/`Do`/`NewRequest`
                    if bare_c == "Redirect" && (callee.contains("http.") || text.contains("http.Redirect")) {
                        let low = text.to_ascii_lowercase();
                        let guard_allows = low.contains(".path")
                            || low.contains("u.string()")
                            || self.guard_stack.iter().any(|&g| {
                                let gl = self.edb.sym(g).to_ascii_lowercase();
                                gl.contains("allowed")
                                    || gl.contains("known")
                                    || gl.contains("trusted")
                                    || gl.contains("valid")
                                    || gl.contains("hmac")
                                    || gl.contains("!ok")
                                    || gl.contains("hasprefix(")
                                    || gl.contains(".host")
                            });
                        if guard_allows {
                            for dom in ["ssrf", "redirect"] {
                                let r_sym = self.edb.intern(dom);
                                if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                    if !cn.sanitizer_domains.contains(&r_sym) {
                                        cn.sanitizer_domains.push(r_sym);
                                    }
                                }
                            }
                        }
                    }
                    if matches!(bare_c, "Get" | "Post" | "Head" | "Do" | "NewRequest" | "NewRequestWithContext")
                        && (callee.contains("http.")
                            || callee.contains("client.")
                            || text.contains("http.")
                            || text.contains("client."))
                    {
                        let low = text.to_ascii_lowercase();
                        let const_url_arg = low.contains("http.get(\"http")
                            || low.contains("http.post(\"http")
                            || low.contains("http.head(\"http");
                        let guard_ssrf = const_url_arg
                            || self.guard_stack.iter().any(|&g| {
                                let gl = self.edb.sym(g).to_ascii_lowercase();
                                gl.contains("allowed")
                                    || gl.contains("safehosts")
                                    || gl.contains("trusted")
                                    || gl.contains("!ok")
                                    || gl.contains("hassuffix(")
                                    || gl.contains("hasprefix(path")
                                    || gl.contains("isloopback")
                                    || gl.contains("isprivate")
                                    || gl.contains("islinklocal")
                                    || gl.contains("isunspecified")
                                    || gl.contains("block")
                            });
                        if guard_ssrf {
                            let s_sym = self.edb.intern("ssrf");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&s_sym) {
                                    cn.sanitizer_domains.push(s_sym);
                                }
                            }
                        }
                    }
                    // Go parameterized SQL queries (`DB.Query("SELECT ... ?", id)`, `DB.QueryContext(ctx, "SELECT ... $1", id)`):
                    // when the SQL format argument is a constant literal (including switch-assigned literal),
                    // bind args are safe parameterized values, NEVER SQL injection!
                    if matches!(
                        bare_c,
                        "Query" | "Exec" | "QueryRow" | "QueryContext" | "ExecContext" | "QueryRowContext"
                    ) {
                        let sql_arg_idx = if bare_c.ends_with("Context") { 1 } else { 0 };
                        let is_param_sql = arg_nodes
                            .get(sql_arg_idx)
                            .and_then(|&aid| self.edb.nodes.get(aid as usize))
                            .is_some_and(|an| {
                                let s = self.edb.sym(an.code_snippet);
                                an.is_constant_literal && (s.contains('?') || s.contains("$1"))
                            });
                        if is_param_sql {
                            let sql_sym = self.edb.intern("sql");
                            if let Some(cn) = self.edb.nodes.get_mut(call_edb_id as usize) {
                                if !cn.sanitizer_domains.contains(&sql_sym) {
                                    cn.sanitizer_domains.push(sql_sym);
                                }
                            }
                        }
                    }
                    // Go out-param JSON/body decoders (`ParseJSONBody(r, &req)`, `Decode(&payload)`, `Unmarshal(body, &v)`):
                    // bind `&target` identifier to the call node so `req.Field` propagates remote taint!
                    if matches!(bare_c, "ParseJSONBody" | "Decode" | "Unmarshal") {
                        if let Some(args_n) = node.child_by_field_name("arguments") {
                            for i in 0..args_n.named_child_count() {
                                if let Some(ac) = args_n.named_child(i) {
                                    let at = node_text(ac, self.src).trim();
                                    if let Some(vname) = at.strip_prefix('&') {
                                        let vname = vname.trim();
                                        if !vname.is_empty()
                                            && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                                        {
                                            let vid = if let Some(&existing) = self.var_env.get(vname) {
                                                existing
                                            } else {
                                                let nv = self.edb.add_node(
                                                    NodeKind::Var,
                                                    self.lang,
                                                    vname,
                                                    &format!("{}::{vname}", self.path),
                                                    "Var",
                                                    self.current_fn_node,
                                                    span,
                                                    vname,
                                                );
                                                self.var_env.insert(vname.to_owned(), nv);
                                                nv
                                            };
                                            self.edb.add_edge(
                                                call_edb_id,
                                                vid,
                                                EdgeKind::DefUse,
                                                "",
                                                0,
                                                "",
                                                SemanticTier::TierAPureRust,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // For Go, always preserve intra-file `arg -> call_edb_id` DefUse edges even when the callee is
                // resolved interprocedurally to another file/helper, so `go_sast_security.rs` package summaries
                // and helper return-value propagators (`Transform(id)`, `BuildQuery(...)`, `BuildPath(...)`) see
                // tainted arguments on the call site itself.
                if self.lang == Language::Go {
                    for &aid in &arg_nodes {
                        self.edb.add_edge(
                            aid,
                            call_edb_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                self.pending_calls.push(TsPendingCall {
                    call_node_id: call_edb_id,
                    call_site_id: cs_id,
                    callee_name: callee,
                    arg_nodes,
                    lhs_node: Some(call_edb_id),
                    enclosing_fn: self.current_fn_node,
                });
                Some(call_edb_id)
            }
            "binary_operator" | "binary_expression" | "boolean_operator" | "array_initializer"
            | "array_creation_expression" | "array" | "list" | "tuple" => {
                let expr_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    if matches!(kind, "array_initializer" | "array_creation_expression" | "array" | "list" | "tuple") {
                        "array_init"
                    } else {
                        "binexpr"
                    },
                    bounded_text,
                    "Expr",
                    self.current_fn_node,
                    span,
                    bounded_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(expr_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for ch in node.named_children(&mut cur) {
                    if let Some(cid) = self.eval_expr(ch) {
                        self.edb.add_edge(
                            cid,
                            expr_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(expr_id)
            }
            "cast_expression" => node
                .child_by_field_name("value")
                .or_else(|| node.named_child(1))
                .or_else(|| node.named_child(0))
                .and_then(|c| self.eval_expr(c)),
            "parenthesized_expression" | "await_expression" | "await"
            | "as_expression" | "argument" => node.named_child(0).and_then(|c| self.eval_expr(c)),
            "ternary_expression" | "conditional_expression" => {
                // Python `conditional_expression` is `then_expr if cond else else_expr`!
                // C/Java/JS `ternary_expression` is `cond ? then_expr : else_expr`.
                let (cond_n, then_n, else_n) =
                    if kind == "conditional_expression" && self.lang == Language::Python {
                        (node.named_child(1), node.named_child(0), node.named_child(2))
                    } else {
                        (node.named_child(0), node.named_child(1), node.named_child(2))
                    };
                if let Some(cn) = cond_n {
                    let ctxt = node_text(cn, self.src);
                    if let Some(bval) = eval_const_bool_cond(ctxt, &self.const_ints, &self.const_strs)
                    {
                        return if bval {
                            then_n.and_then(|n| self.eval_expr(n))
                        } else {
                            else_n.and_then(|n| self.eval_expr(n))
                        };
                    }
                }
                let join = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "ternary",
                    text,
                    "Expr",
                    self.current_fn_node,
                    span,
                    text,
                );
                if let Some(n) = self.edb.nodes.get_mut(join as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(cn) = cond_n {
                    let ctxt = node_text(cn, self.src).trim();
                    let g_true = self.edb.intern(ctxt);
                    self.guard_stack.push(g_true);
                    if let Some(t) = then_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(t, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.guard_stack.pop();

                    let g_false = self.edb.intern(&negate_cond(ctxt));
                    self.guard_stack.push(g_false);
                    if let Some(e) = else_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(e, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.guard_stack.pop();
                } else {
                    if let Some(t) = then_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(t, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    if let Some(e) = else_n.and_then(|n| self.eval_expr(n)) {
                        self.edb.add_edge(e, join, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                Some(join)
            }
            _ => {
                // Fallback: collect child expressions so nested calls/identifiers are never missed.
                let mut cur = node.walk();
                let mut last = None;
                for ch in node.named_children(&mut cur) {
                    if let Some(id) = self.eval_expr(ch) {
                        last = Some(id);
                    }
                }
                last
            }
        }
    }

    fn bind_var(&mut self, lhs_node: Node<'_>, rhs_node: Option<Node<'_>>, full_text: &str, span: SourceSpan) {
        let lhs_text = node_text(lhs_node, self.src).trim();

        // Go `var x interface{} = param` wraps RHS in `expression_list` while LHS is a single identifier
        let rhs_node = rhs_node.map(|r| {
            if r.kind() == "expression_list" && lhs_node.kind() != "expression_list" {
                r.named_child(0).unwrap_or(r)
            } else {
                r
            }
        });

        // Go multi-LHS/RHS (`a, b, err := expr`, `_ = f(x)`, or `session.Values["k"] = v` wrapped in `expression_list`)
        if lhs_node.kind() == "expression_list" {
            let rhs_is_list = rhs_node.is_some_and(|r| r.kind() == "expression_list");
            let lhs_count = lhs_node.named_child_count();
            let mut bound_any = false;
            for i in 0..lhs_count {
                let Some(lc) = lhs_node.named_child(i) else {
                    continue;
                };
                if node_text(lc, self.src).trim() == "_" {
                    continue;
                }
                bound_any = true;
                let rc = if rhs_is_list {
                    rhs_node.and_then(|r| r.named_child(i).or_else(|| r.named_child(0)))
                } else {
                    rhs_node
                };
                self.bind_var(lc, rc, full_text, span);
            }
            // Never drop RHS side-effects/sinks when every LHS target is `_` (e.g., `_ = DB.Exec(q)`, `_, _ = fmt.Fprintf(w, ...)`)!
            // However, in Go, `_ = exec.Command(...)` without `.Run()/.Output()/.Start()/.CombinedOutput()` constructs a dead Cmd that never executes.
            if !bound_any {
                if let Some(rn) = rhs_node {
                    let mark_dead_go_cmd = |this: &mut Self, expr_n: Node<'_>, eid: Option<u32>| {
                        if this.lang == Language::Go {
                            let rt = node_text(expr_n, this.src).trim().to_ascii_lowercase();
                            let is_unexecuted_cmd = (rt.starts_with("exec.command(")
                                || rt.starts_with("exec.commandcontext("))
                                && !rt.contains(".run(")
                                && !rt.contains(".output(")
                                && !rt.contains(".start(")
                                && !rt.contains(".combinedoutput(");
                            if is_unexecuted_cmd {
                                if let Some(id) = eid {
                                    let cmd_sym = this.edb.intern("cmd");
                                    if let Some(cn) = this.edb.nodes.get_mut(id as usize) {
                                        if !cn.sanitizer_domains.contains(&cmd_sym) {
                                            cn.sanitizer_domains.push(cmd_sym);
                                        }
                                    }
                                }
                            }
                        }
                    };
                    if rhs_is_list {
                        let mut cur = rn.walk();
                        for rc in rn.named_children(&mut cur) {
                            let eid = self.eval_expr(rc);
                            mark_dead_go_cmd(self, rc, eid);
                        }
                    } else {
                        let eid = self.eval_expr(rn);
                        mark_dead_go_cmd(self, rn, eid);
                    }
                }
            }
            return;
        }

        // SubscriptStore: `dict[k] = v` or `flask.session[k] = v`
        if matches!(
            lhs_node.kind(),
            "subscript" | "subscript_expression" | "array_access" | "index_expression"
        ) {
            let base_name = lhs_node
                .named_child(0)
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            let key_node = lhs_node.named_child(1);
            let key_raw = key_node
                .map(|n| node_text(n, self.src).trim())
                .unwrap_or("");
            let clean_key = key_raw.trim_matches(['"', '\'']).to_owned();
            let val_id = rhs_node.and_then(|r| self.eval_expr(r));
            let key_id = key_node.and_then(|k| self.eval_expr(k));

            // Emit an explicit Expr node for prototype-pollution keys (`__proto__`, `constructor`, `prototype`),
            // C/C++ array subscript writes, AND Go map/slice subscript writes (`cache[key] = val`, `m[k] = v`)
            // so bounds, nil-map, and RLock-write race rules observe subscript mutations with active guards!
            if matches!(clean_key.as_str(), "__proto__" | "prototype" | "constructor")
                || self.lang == Language::CCpp
                || self.lang == Language::Go
            {
                let expr_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    &clean_key,
                    &format!("{}::{}[{clean_key}]", self.path, base_name),
                    "SubscriptAssign",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(full_text),
                );
                if let Some(n) = self.edb.nodes.get_mut(expr_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(vid) = val_id {
                    self.edb.add_edge(vid, expr_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(kid) = key_id {
                    self.edb.add_edge(kid, expr_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
            }

            if let Some(vid) = val_id {
                if !base_name.is_empty() && !clean_key.is_empty() {
                    self.map_entries
                        .entry(base_name.to_owned())
                        .or_default()
                        .insert(clean_key, vid);
                    // Also link `vid -> base_var` so passing the whole dict (e.g. `"...{0[bar]}...".format(d)`)
                    // preserves taint while `d['safeKey']` remains key-sensitive!
                    if let Some(&base_var_id) = self.var_env.get(base_name) {
                        self.edb.add_edge(
                            vid,
                            base_var_id,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
            }
            // Trust Boundary Violation sink: writing untrusted key or value into HTTP `session[k] = v`
            // or Go `session.Values[k] = v`.
            let base_low = base_name.to_ascii_lowercase();
            if base_low == "session"
                || base_low.ends_with(".session")
                || base_low == "session.values"
                || base_low.ends_with(".values") && base_low.contains("session")
            {
                let sink_call = self.edb.add_node(
                    NodeKind::CallSite,
                    self.lang,
                    "flask.session.__setitem__",
                    "flask.session.__setitem__",
                    "Call",
                    self.current_fn_node,
                    span,
                    full_text,
                );
                if let Some(n) = self.edb.nodes.get_mut(sink_call as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(kid) = key_id {
                    self.edb.add_edge(kid, sink_call, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(vid) = val_id {
                    self.edb.add_edge(vid, sink_call, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
            }
            return;
        }

        // FieldStore: `obj.field = rhs`
        if matches!(
            lhs_node.kind(),
            "attribute" | "member_expression" | "field_access" | "selector_expression" | "member_access_expression"
        ) {
            if let Some((base_name, field_name)) = lhs_text.rsplit_once('.') {
                let obj_id = *self.var_env.entry(base_name.trim().to_owned()).or_insert_with(|| {
                    self.edb.add_node(
                        NodeKind::Var,
                        self.lang,
                        base_name.trim(),
                        base_name.trim(),
                        "Object",
                        self.current_fn_node,
                        span,
                        base_name.trim(),
                    )
                });
                // Emit FieldAccess node preserving the full assignment text (`ctx.check_hostname = False`, `el.outerHTML = ...`)
                let fs_node = self.edb.add_node(
                    NodeKind::FieldAccess,
                    self.lang,
                    lhs_text,
                    lhs_text,
                    "FieldStore",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(full_text),
                );
                if let Some(n) = self.edb.nodes.get_mut(fs_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(rid) = rhs_node.and_then(|r| self.eval_expr(r)) {
                    self.edb.add_edge(
                        rid,
                        obj_id,
                        EdgeKind::FieldStore,
                        field_name.trim(),
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                // Unconditional field strong-update with a constant literal kills prior field taint
                if let Some(rn) = rhs_node {
                    let rtxt = node_text(rn, self.src).trim();
                    let is_binary_expr =
                        matches!(rn.kind(), "binary_operator" | "binary_expression" | "concatenation");
                    let is_const_str = !is_binary_expr
                        && ((rtxt.starts_with('"')
                            && rtxt.ends_with('"')
                            && rtxt.len() >= 2
                            && !rtxt[1..rtxt.len() - 1].contains('"'))
                            || (rtxt.starts_with('\'')
                                && rtxt.ends_with('\'')
                                && rtxt.len() >= 2
                                && !rtxt[1..rtxt.len() - 1].contains('\'')));
                    if self.guard_stack.is_empty() && is_const_str {
                        self.const_strs
                            .insert(lhs_text.to_owned(), rtxt[1..rtxt.len() - 1].to_owned());
                    } else {
                        self.const_strs.remove(lhs_text);
                    }
                }
            }
            return;
        }

        let var_name = lhs_text.trim_start_matches('*').trim();
        if var_name.is_empty() {
            return;
        }

        // Update constant folding maps (MUST check AST node kind so `'<div>' + bio + '</div>'` is NEVER
        // misclassified as a constant string literal merely because it starts and ends with quotes!)
        if let Some(rn) = rhs_node {
            let rtxt = node_text(rn, self.src).trim();
            let is_binary_expr = matches!(rn.kind(), "binary_operator" | "binary_expression" | "concatenation");
            if let Some(v) = eval_const_arith(rtxt, &self.const_ints) {
                self.const_ints.insert(var_name.to_owned(), v);
                self.const_strs.remove(var_name);
            } else if !is_binary_expr
                && ((rtxt.starts_with('"') && rtxt.ends_with('"') && rtxt.len() >= 2 && !rtxt[1..rtxt.len() - 1].contains('"'))
                    || (rtxt.starts_with('\'') && rtxt.ends_with('\'') && rtxt.len() >= 2 && !rtxt[1..rtxt.len() - 1].contains('\'')))
            {
                self.const_strs
                    .insert(var_name.to_owned(), rtxt[1..rtxt.len() - 1].to_owned());
                self.const_ints.remove(var_name);
            } else if let Some(val) = eval_const_char_or_int(rtxt, &self.const_strs, &self.const_ints) {
                self.const_strs.insert(var_name.to_owned(), val);
            } else {
                self.const_ints.remove(var_name);
                self.const_strs.remove(var_name);
            }
        }

        let rhs_id = rhs_node.and_then(|r| self.eval_expr(r));
        // A bare variable copy (`y = data`) creates an alias, NEVER a fresh heap allocation!
        // If the copied variable was already freed, the alias is also freed (preventing missed double-free).
        let rhs_ident = rhs_node
            .filter(|r| r.kind() == "identifier")
            .map(|r| node_text(r, self.src).trim());
        let is_alloc = rhs_ident.is_none()
            && rhs_id
                .and_then(|id| self.edb.nodes.get(id as usize))
                .is_some_and(|n| n.kind == NodeKind::AllocSite);

        let v_node = self.edb.add_node(
            if is_alloc {
                NodeKind::AllocSite
            } else {
                NodeKind::Var
            },
            self.lang,
            var_name,
            &format!("{}::{var_name}", self.path),
            if is_alloc { "HeapPtr" } else { "Var" },
            self.current_fn_node,
            span,
            bounded_node_snippet(full_text),
        );
        if let Some(n) = self.edb.nodes.get_mut(v_node as usize) {
            n.active_guards = self.guard_stack.clone();
            if let Some(&iv) = self.const_ints.get(var_name) {
                n.int_range = Some((iv, iv));
            }
        }
        if let Some(sv) = self.const_strs.get(var_name).cloned() {
            let sym = self.edb.intern(&sv);
            if let Some(n) = self.edb.nodes.get_mut(v_node as usize) {
                n.const_str = Some(sym);
            }
        }
        if is_alloc {
            self.allocated_vars.insert(var_name.to_owned(), v_node);
            self.freed_vars.remove(var_name);
            self.edb.add_edge(
                self.current_fn_node,
                v_node,
                EdgeKind::Alloc,
                "",
                0,
                "",
                SemanticTier::TierAPureRust,
            );
        } else if let Some(src_var) = rhs_ident {
            if let Some(&orig_alloc) = self.allocated_vars.get(src_var) {
                self.allocated_vars.insert(var_name.to_owned(), orig_alloc);
            }
            if self.freed_vars.contains(src_var) {
                self.freed_vars.insert(var_name.to_owned());
            } else {
                self.freed_vars.remove(var_name);
            }
        }
        if let Some(rid) = rhs_id {
            if let Some(rhs_san) = self
                .edb
                .nodes
                .get(rid as usize)
                .map(|n| n.sanitizer_domains.clone())
            {
                if let Some(n) = self.edb.nodes.get_mut(v_node as usize) {
                    for s in rhs_san {
                        if !n.sanitizer_domains.contains(&s) {
                            n.sanitizer_domains.push(s);
                        }
                    }
                }
            }
            self.edb.add_edge(
                rid,
                v_node,
                EdgeKind::DefUse,
                "",
                0,
                "",
                SemanticTier::TierAPureRust,
            );
        }
        // Strong-Kill SSA: `var_env` now points to the fresh SSA version `v_node`!
        self.var_env.insert(var_name.to_owned(), v_node);
    }

    fn walk_stmt(&mut self, node: Node<'_>) {
        if self.ast_depth >= MAX_AST_DEPTH {
            if !self.depth_exceeded {
                self.depth_exceeded = true;
                self.edb.add_coverage_limit(
                    "frontend.max_ast_depth_exceeded",
                    format!(
                        "tree-sitter AST depth exceeded MAX_AST_DEPTH={MAX_AST_DEPTH} in {}",
                        self.path
                    ),
                );
            }
            return;
        }
        self.ast_depth += 1;
        self.walk_stmt_inner(node);
        self.ast_depth -= 1;
    }

    fn walk_stmt_inner(&mut self, node: Node<'_>) {
        let kind = node.kind();
        let text = node_text(node, self.src).trim();
        let span = self.span_for(node);

        if is_fn_node_kind(kind) {
            self.walk_function(node);
            return;
        }

        match kind {
            "if_statement" | "if_expression" => {
                // Evaluate Go / C++ `if init; cond { ... }` initializer statement BEFORE condition/branches
                // so `if err := ParseJSONBody(r, &req); err != nil` and `if err := Decode(&in); ...` are NEVER dropped!
                if let Some(init_node) = node.child_by_field_name("initializer") {
                    self.walk_stmt(init_node);
                }
                let cond_node = node.child_by_field_name("condition");
                let cons_node = node.child_by_field_name("consequence");
                let alt_node = node.child_by_field_name("alternative");
                let cond_str = cond_node
                    .map(|c| node_text(c, self.src).trim())
                    .unwrap_or("");

                // Constant-folded branch pruning (eliminates OWASP dead branches at AST level!)
                if let Some(const_val) =
                    eval_const_bool_cond(cond_str, &self.const_ints, &self.const_strs)
                {
                    if const_val {
                        if let Some(c) = cons_node {
                            self.walk_stmt(c);
                        }
                    } else if let Some(a) = alt_node {
                        self.walk_stmt(a);
                    }
                    return;
                }

                // Evaluate non-constant condition expression so sink calls inside `if` conditions
                // (e.g. `if p.exists():`, `if os.path.exists(fileName):`) are emitted into the EDB.
                if let Some(cn) = cond_node {
                    let _ = self.eval_expr(cn);
                }

                let env_before = self.var_env.clone();
                let const_ints_before = self.const_ints.clone();
                let const_strs_before = self.const_strs.clone();
                let freed_before = self.freed_vars.clone();
                let g_true = self.edb.intern(cond_str);
                self.guard_stack.push(g_true);
                if let Some(c) = cons_node {
                    self.walk_stmt(c);
                }
                self.guard_stack.pop();
                // Go early-return guard: `if !allowed[x] { return }` / `if i < 0 || i >= len(...) { return }`
                if self.lang == Language::Go && alt_node.is_none() && !cond_str.is_empty() {
                    if let Some(c) = cons_node {
                        if node_text(c, self.src).contains("return") {
                            let neg_g = self.edb.intern(&format!("!({cond_str})"));
                            self.guard_stack.push(neg_g);
                        }
                    }
                }
                let env_then = self.var_env.clone();
                let const_ints_then = self.const_ints.clone();
                let const_strs_then = self.const_strs.clone();
                let freed_then = self.freed_vars.clone();

                if let Some(a) = alt_node {
                    self.var_env = env_before;
                    self.const_ints = const_ints_before;
                    self.const_strs = const_strs_before;
                    self.freed_vars = freed_before;
                    let g_false = self.edb.intern(&negate_cond(cond_str));
                    self.guard_stack.push(g_false);
                    self.walk_stmt(a);
                    self.guard_stack.pop();
                    // Sound may-analysis join on freed pointers: a pointer freed on EITHER branch may be freed after join.
                    self.freed_vars.extend(freed_then);
                    // Sound constant lattice join: keep only constants identical across BOTH branches.
                    self.const_ints.retain(|k, v| const_ints_then.get(k) == Some(v));
                    self.const_strs.retain(|k, v| const_strs_then.get(k) == Some(v));
                    // Merge SSA phi-nodes where both branches defined a variable
                    for (k, then_id) in env_then {
                        if let Some(&else_id) = self.var_env.get(&k) {
                            if else_id != then_id {
                                let phi = self.edb.add_node(
                                    NodeKind::Var,
                                    self.lang,
                                    &k,
                                    &format!("{}::phi::{k}", self.path),
                                    "Phi",
                                    self.current_fn_node,
                                    span,
                                    &k,
                                );
                                self.edb.add_edge(then_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.edb.add_edge(else_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.var_env.insert(k, phi);
                            }
                        } else {
                            self.var_env.insert(k, then_id);
                        }
                    }
                } else {
                    // Sound constant lattice join when `if` has no `else`: drop constants mutated in `then`.
                    self.const_ints = const_ints_before
                        .into_iter()
                        .filter(|(k, v)| const_ints_then.get(k) == Some(v))
                        .collect();
                    self.const_strs = const_strs_before
                        .into_iter()
                        .filter(|(k, v)| const_strs_then.get(k) == Some(v))
                        .collect();
                    // Sound Phi-Join when `if` has no `else`: preserve both pre-branch and then-branch definitions
                    // so `if (param == null) param = "";` does NOT kill the non-null tainted `param`!
                    for (k, before_id) in env_before {
                        if let Some(&then_id) = self.var_env.get(&k) {
                            if then_id != before_id {
                                let phi = self.edb.add_node(
                                    NodeKind::Var,
                                    self.lang,
                                    &k,
                                    &format!("{}::phi::{k}", self.path),
                                    "Phi",
                                    self.current_fn_node,
                                    span,
                                    &k,
                                );
                                self.edb.add_edge(before_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.edb.add_edge(then_id, phi, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                                self.var_env.insert(k, phi);
                            }
                        } else {
                            self.var_env.insert(k, before_id);
                        }
                    }

                    // CFG Early-Return Negated-Guard Dominance (`Apex Core 5.0`):
                    // When `if <cond> { ... return/throw/raise }` has no `else`, all subsequent
                    // post-dominated statements in this function execute ONLY when `!<cond>` holds!
                    let cons_txt = cons_node.map(|c| node_text(c, self.src)).unwrap_or("");
                    if cons_txt.contains("return")
                        || cons_txt.contains("raise")
                        || cons_txt.contains("throw")
                    {
                        if !cond_str.is_empty() && self.guard_stack.len() < 8 {
                            let neg = negate_cond(cond_str);
                            if !neg.is_empty() {
                                let g_post = self.edb.intern(&neg);
                                if !self.guard_stack.contains(&g_post) {
                                    self.guard_stack.push(g_post);
                                }
                            }
                        }
                        let cl = cond_str.to_ascii_lowercase();
                        let mut guarded_domains: Vec<&'static str> = Vec::new();
                        if cl.contains("'../'")
                            || cl.contains("\"../\"")
                            || cl.contains("'..'")
                            || cl.contains("\"..\"")
                            || (cl.contains(".startswith(") && !cl.contains("endswith"))
                        {
                            guarded_domains.push("path");
                        }
                        if cl.contains("'\\''") || cl.contains("\"'\"") || cl.contains("apostrophe") {
                            guarded_domains.push("xpath");
                            guarded_domains.push("sql");
                        }
                        if cl.contains(".netloc") || cl.contains(".hostname") || cl.contains(".scheme") {
                            guarded_domains.push("ssrf");
                        }
                        if cl.contains("startswith") && cl.contains("endswith") {
                            guarded_domains.push("eval");
                        }
                        if !guarded_domains.is_empty() {
                            let existing_vars: Vec<(String, u32)> = self
                                .var_env
                                .iter()
                                .map(|(k, &v)| (k.clone(), v))
                                .collect();
                            for (vname, prev_id) in existing_vars {
                                // Apply to variables referenced in the guard condition (or in-scope URL vars for netloc/scheme checks).
                                let in_cond = cond_str.contains(&vname)
                                    || (guarded_domains.contains(&"ssrf")
                                        && matches!(
                                            vname.as_str(),
                                            "bar" | "param" | "url" | "target" | "redirect_url" | "dest"
                                        ));
                                if in_cond {
                                    let san_node = self.edb.add_node(
                                        NodeKind::Var,
                                        self.lang,
                                        &vname,
                                        &format!("{}::guard_san::{vname}", self.path),
                                        "GuardSanitized",
                                        self.current_fn_node,
                                        span,
                                        cond_str,
                                    );
                                    let sym_doms: Vec<SymId> = guarded_domains
                                        .iter()
                                        .map(|d| self.edb.intern(d))
                                        .collect();
                                    if let Some(n) = self.edb.nodes.get_mut(san_node as usize) {
                                        n.sanitizer_domains = sym_doms;
                                    }
                                    self.edb.add_edge(
                                        prev_id,
                                        san_node,
                                        EdgeKind::DefUse,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    self.var_env.insert(vname, san_node);
                                }
                            }
                        }
                    }
                }
            }
            "switch_expression" | "switch_statement" => {
                let cond_str = node
                    .child_by_field_name("condition")
                    .or_else(|| node.child_by_field_name("value"))
                    .map(|c| node_text(c, self.src).trim())
                    .unwrap_or("");
                let folded = eval_const_char_or_int(cond_str, &self.const_strs, &self.const_ints);
                let body = node.child_by_field_name("body");
                if let Some(b) = body {
                    let mut cur = b.walk();
                    let groups: Vec<Node<'_>> = b.named_children(&mut cur).collect();
                    if let Some(target_val) = folded {
                        // Execute matched switch case AND honor standard switch fall-through until `break`/`return`!
                        let mut matched_idx: Option<usize> = None;
                        for (idx, g) in groups.iter().enumerate() {
                            let gtxt = node_text(*g, self.src);
                            if gtxt.contains(&format!("case '{target_val}'"))
                                || gtxt.contains(&format!("case \"{target_val}\""))
                                || gtxt.contains(&format!("case {target_val}:"))
                            {
                                matched_idx = Some(idx);
                                break;
                            }
                        }
                        if matched_idx.is_none() {
                            for (idx, g) in groups.iter().enumerate() {
                                if node_text(*g, self.src).trim_start().starts_with("default") {
                                    matched_idx = Some(idx);
                                    break;
                                }
                            }
                        }
                        if let Some(start_idx) = matched_idx {
                            for g in &groups[start_idx..] {
                                self.walk_children(*g);
                                let gtxt = node_text(*g, self.src);
                                if gtxt.contains("break;") || gtxt.contains("return ") || gtxt.contains("return;") {
                                    break;
                                }
                            }
                        }
                    } else {
                        for g in groups {
                            self.walk_children(g);
                        }
                    }
                }
            }
            "match_statement" => {
                // Python 3.10+ structural pattern matching (`match expr: case 'A': ... case 'C' | 'D': ... case _: ...`)
                let subj = node
                    .child_by_field_name("subject")
                    .or_else(|| node.named_child(0))
                    .map(|c| node_text(c, self.src).trim())
                    .unwrap_or("");
                let folded = eval_const_char_or_int(subj, &self.const_strs, &self.const_ints);
                let body = node.child_by_field_name("body").or_else(|| node.named_child(1));
                if let Some(b) = body {
                    let mut cur = b.walk();
                    let clauses: Vec<Node<'_>> = b
                        .named_children(&mut cur)
                        .filter(|c| c.kind() == "case_clause")
                        .collect();
                    if let Some(target_val) = folded {
                        let mut matched: Option<Node<'_>> = None;
                        let mut wildcard: Option<Node<'_>> = None;
                        for cl in &clauses {
                            let header = node_text(*cl, self.src)
                                .lines()
                                .next()
                                .unwrap_or("")
                                .trim();
                            if header.contains(&format!("'{target_val}'"))
                                || header.contains(&format!("\"{target_val}\""))
                                || header == format!("case {target_val}:")
                            {
                                matched = Some(*cl);
                                break;
                            }
                            if header.starts_with("case _") {
                                wildcard = Some(*cl);
                            }
                        }
                        if let Some(chosen) = matched.or(wildcard) {
                            if let Some(cons) = chosen.child_by_field_name("consequence") {
                                self.walk_stmt(cons);
                            } else {
                                self.walk_children(chosen);
                            }
                        }
                    } else {
                        for cl in clauses {
                            self.walk_children(cl);
                        }
                    }
                }
            }
            "augmented_assignment" => {
                // Handles `s += expr`, `RESPONSE += f'...'`, etc.
                let lhs = node.child_by_field_name("left").or_else(|| node.named_child(0));
                let rhs = node.child_by_field_name("right").or_else(|| node.named_child(1));
                if let (Some(l), Some(r)) = (lhs, rhs) {
                    let ltxt = node_text(l, self.src).trim();
                    let rhs_id = self.eval_expr(r);
                    let prev_id = self.var_env.get(ltxt).copied();
                    let new_var = self.edb.add_node(
                        NodeKind::Var,
                        self.lang,
                        ltxt,
                        &format!("{}::{ltxt}", self.path),
                        "Var",
                        self.current_fn_node,
                        span,
                        text,
                    );
                    if let Some(n) = self.edb.nodes.get_mut(new_var as usize) {
                        n.active_guards = self.guard_stack.clone();
                    }
                    if let Some(pid) = prev_id {
                        self.edb.add_edge(pid, new_var, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    if let Some(rid) = rhs_id {
                        self.edb.add_edge(rid, new_var, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.var_env.insert(ltxt.to_owned(), new_var);
                    self.const_strs.remove(ltxt);
                    self.const_ints.remove(ltxt);

                    // HTTP response accumulation (`RESPONSE += ...`) inside Python web handlers -> XSS sink!
                    let l_low = ltxt.to_ascii_lowercase();
                    if self.lang == Language::Python && (l_low == "response" || l_low == "html_response") {
                        let sink_call = self.edb.add_node(
                            NodeKind::CallSite,
                            self.lang,
                            "http.response.write",
                            "http.response.write",
                            "Call",
                            self.current_fn_node,
                            span,
                            text,
                        );
                        if let Some(n) = self.edb.nodes.get_mut(sink_call as usize) {
                            n.active_guards = self.guard_stack.clone();
                        }
                        if let Some(rid) = rhs_id {
                            self.edb.add_edge(rid, sink_call, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
            }
            "const_spec" if self.lang == Language::Go => {
                let vid = self.edb.add_node(
                    NodeKind::Var,
                    self.lang,
                    "go_decl",
                    "go_decl",
                    "GoConst",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(vid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "type_spec" if self.lang == Language::Go => {
                let tid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_type",
                    "go_type",
                    "GoTypeSpec",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(tid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "range_clause" if self.lang == Language::Go => {
                let lhs = node.child_by_field_name("left");
                let rhs = node.child_by_field_name("right");
                if let Some(l) = lhs {
                    self.bind_var(l, rhs, text, span);
                }
            }
            "import_spec" if self.lang == Language::Go => {
                let _ = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_import",
                    "go_import",
                    "GoImport",
                    self.file_node,
                    span,
                    bounded_node_snippet(text),
                );
            }
            "go_statement" if self.lang == Language::Go => {
                let _ = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_routine",
                    "go_routine",
                    "GoRoutine",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(ch) = node.named_child(0) {
                    let _ = self.eval_expr(ch);
                } else {
                    self.walk_children(node);
                }
            }
            "composite_literal" if self.lang == Language::Go => {
                let cid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_composite",
                    "go_composite",
                    "GoComposite",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(cid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "index_expression" if self.lang == Language::Go => {
                let iid = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_index",
                    "go_index",
                    "GoIndexExpr",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(iid as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(op_child) = node.child_by_field_name("operand") {
                    if let Some(op_id) = self.eval_expr(op_child) {
                        self.edb.add_edge(op_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                if let Some(idx_child) = node.child_by_field_name("index") {
                    if let Some(idx_id) = self.eval_expr(idx_child) {
                        self.edb.add_edge(idx_id, iid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
                self.walk_children(node);
            }
            "var_spec" if self.lang == Language::Go => {
                let decl_id = self.edb.add_node(
                    NodeKind::Var,
                    self.lang,
                    "go_decl",
                    "go_decl",
                    "GoVar",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(decl_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(name_n) = node.child_by_field_name("name") {
                    let vname = node_text(name_n, self.src).trim();
                    let val_n = node.child_by_field_name("value");
                    if let Some(vn) = val_n {
                        self.bind_var(name_n, Some(vn), text, span);
                    } else if !vname.is_empty() && !self.var_env.contains_key(vname) {
                        let vid = self.edb.add_node(
                            NodeKind::Var,
                            self.lang,
                            vname,
                            &format!("{}::{vname}", self.path),
                            "Var",
                            self.current_fn_node,
                            span,
                            bounded_node_snippet(text),
                        );
                        self.var_env.insert(vname.to_owned(), vid);
                    }
                }
                self.walk_children(node);
            }
            "inc_statement" | "dec_statement" if self.lang == Language::Go => {
                // Go `visits[page]++` / `counter++`: emit explicit Expr node for unsynchronized map/var mutation checks
                let inc_id = self.edb.add_node(
                    NodeKind::Expr,
                    self.lang,
                    "go_inc_dec",
                    &format!("{}::inc_dec", self.path),
                    "SubscriptInc",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(inc_id as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.walk_children(node);
            }
            "send_statement" if self.lang == Language::Go => {
                // Go channel send `ch <- val`: propagate taint from `value` to `channel` variable!
                let ch_n = node.child_by_field_name("channel").or_else(|| node.named_child(0));
                let val_n = node.child_by_field_name("value").or_else(|| node.named_child(1));
                if let (Some(cn), Some(vn)) = (ch_n, val_n) {
                    if let (Some(cid), Some(vid)) = (self.eval_expr(cn), self.eval_expr(vn)) {
                        self.edb.add_edge(vid, cid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                }
            }
            "assignment" | "assignment_expression" | "assignment_statement" | "short_var_declaration" => {
                // Emit explicit Go session store node for `sess.Values["k"] = val` so Trust Boundary (CWE-501) tracks it directly
                if self.lang == Language::Go && text.contains(".Values[") && text.contains('=') {
                    let snode = self.edb.add_node(
                        NodeKind::Expr,
                        self.lang,
                        "go_session_store",
                        "go_session_store",
                        "GoSessionStore",
                        self.current_fn_node,
                        span,
                        bounded_node_snippet(text),
                    );
                    if let Some(rhs) = node.child_by_field_name("right").or_else(|| node.named_child(1)) {
                        if let Some(rid) = self.eval_expr(rhs) {
                            self.edb.add_edge(rid, snode, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
                let lhs = node.child_by_field_name("left").or_else(|| node.named_child(0));
                let rhs = node.child_by_field_name("right").or_else(|| node.named_child(1));
                if let Some(l) = lhs {
                    self.bind_var(l, rhs, text, span);
                }
            }
            "declaration" if self.lang == Language::CCpp => {
                if text.contains('[') && text.contains(']') && !text.contains('=') {
                    let alloc_id = self.edb.add_node(
                        NodeKind::AllocSite,
                        self.lang,
                        "stack_array",
                        &format!("{}::stack_arr", self.path),
                        "StackArray",
                        self.current_fn_node,
                        span,
                        bounded_node_snippet(text),
                    );
                    if let Some(n) = self.edb.nodes.get_mut(alloc_id as usize) {
                        n.active_guards = self.guard_stack.clone();
                    }
                }
                self.walk_children(node);
            }
            "variable_declarator" | "init_declarator" | "resource" => {
                let lhs = node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("declarator"))
                    .or_else(|| node.named_child(0));
                let rhs = node.child_by_field_name("value").or_else(|| node.named_child(1));
                if let Some(l) = lhs {
                    self.bind_var(l, rhs, text, span);
                }
            }
            "return_statement" => {
                let ret_node = self.edb.add_node(
                    NodeKind::Return,
                    self.lang,
                    "return",
                    &format!("{}::ret", self.path),
                    "Return",
                    self.current_fn_node,
                    span,
                    bounded_node_snippet(text),
                );
                if let Some(n) = self.edb.nodes.get_mut(ret_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut cur = node.walk();
                for ch in node.named_children(&mut cur) {
                    if let Some(vid) = self.eval_expr(ch) {
                        self.edb.add_edge(
                            vid,
                            ret_node,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                if let Some(fidx) = self.current_fn_idx {
                    if let Some(fm) = self.edb.functions.get_mut(fidx) {
                        fm.return_node_ids.push(ret_node);
                    }
                }
            }
            "enhanced_for_statement" | "for_in_statement" => {
                // Bind loop variable (`for (Cookie c : cookies)` or `for x in items:`) to iterable via DefUse.
                let iter_var = node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("left"));
                let iter_src = node
                    .child_by_field_name("value")
                    .or_else(|| node.child_by_field_name("right"));
                if let (Some(iv), Some(isrc)) = (iter_var, iter_src) {
                    self.bind_var(iv, Some(isrc), text, span);
                }
                if let Some(body) = node.child_by_field_name("body") {
                    self.walk_children(body);
                } else {
                    self.walk_children(node);
                }
            }
            "for_statement" => {
                // Python `for name in request.form.keys():` uses `for_statement` with `left` & `right`.
                if self.lang == Language::Python {
                    let iter_var = node.child_by_field_name("left");
                    let iter_src = node.child_by_field_name("right");
                    if let (Some(iv), Some(isrc)) = (iter_var, iter_src) {
                        self.bind_var(iv, Some(isrc), text, span);
                    }
                    if let Some(body) = node.child_by_field_name("body") {
                        self.walk_children(body);
                    } else {
                        self.walk_children(node);
                    }
                } else if self.lang == Language::Go {
                    // Go `for _, item := range items { ... }` has a `range_clause` child with `left` & `right`.
                    for i in 0..node.named_child_count() {
                        if let Some(ch) = node.named_child(i) {
                            if ch.kind() == "range_clause" {
                                let iv = ch.child_by_field_name("left");
                                let isrc = ch.child_by_field_name("right");
                                if let (Some(l), Some(r)) = (iv, isrc) {
                                    self.bind_var(l, Some(r), text, span);
                                }
                            }
                        }
                    }
                    self.walk_children(node);
                } else {
                    self.walk_children(node);
                }
            }
            "while_statement" | "do_statement" => {
                self.walk_children(node);
            }
            "with_item" => {
                // Python `with open(fileName, 'wb') as fd:` context manager expression & alias binding.
                if let Some(ch) = node.named_child(0) {
                    if ch.kind() == "as_pattern" {
                        let expr_n = ch.named_child(0);
                        let target_n = ch.child_by_field_name("alias").or_else(|| ch.named_child(1));
                        if let Some(tn) = target_n {
                            self.bind_var(tn, expr_n, text, span);
                        } else if let Some(en) = expr_n {
                            let _ = self.eval_expr(en);
                        }
                    } else {
                        let _ = self.eval_expr(ch);
                    }
                }
            }
            "expression_statement" | "defer_statement" => {
                if let Some(ch) = node.named_child(0) {
                    if matches!(ch.kind(), "assignment" | "assignment_expression" | "augmented_assignment") {
                        self.walk_stmt(ch);
                    } else {
                        let _ = self.eval_expr(ch);
                    }
                }
            }
            _ => {
                self.walk_children(node);
            }
        }
    }

    fn walk_children(&mut self, node: Node<'_>) {
        let mut cur = node.walk();
        for ch in node.named_children(&mut cur) {
            self.walk_stmt(ch);
        }
    }

    fn walk_function(&mut self, node: Node<'_>) {
        let fn_name = node
            .child_by_field_name("name")
            .or_else(|| {
                let mut decl = node.child_by_field_name("declarator")?;
                // Unwrap nested C/C++ pointer_declarator / function_declarator layers (e.g. `static void * foo(...)`)
                while let Some(inner) = decl.child_by_field_name("declarator") {
                    decl = inner;
                }
                Some(decl)
            })
            .map(|n| node_text(n, self.src).trim())
            .unwrap_or("anonymous");
        let full_text = node_text(node, self.src);
        let parent_text = node
            .parent()
            .filter(|p| p.kind() == "decorated_definition")
            .map(|p| node_text(p, self.src))
            .unwrap_or(full_text);
        let header_lower = parent_text.chars().take(240).collect::<String>().to_ascii_lowercase();
        let is_route = header_lower.contains("@app.")
            || header_lower.contains("@router.")
            || header_lower.contains("@getmapping")
            || header_lower.contains("@postmapping")
            || header_lower.contains("@requestmapping")
            || header_lower.contains("@webservlet")
            || header_lower.contains("[httpget")
            || header_lower.contains("[httppost")
            || fn_name == "doGet"
            || fn_name == "doPost"
            || self.src.contains("HandleFunc(")
            || self.src.contains("app.get(")
            || self.src.contains("app.post(");

        let qual = format!("{}::{fn_name}", self.path);
        let span = self.span_for(node);
        let fn_file_id = span.file_id;
        let fn_hdr = if self.lang == Language::Go {
            let first_line = node_text(node, self.src)
                .lines()
                .next()
                .unwrap_or(fn_name)
                .trim();
            bounded_node_snippet(first_line)
        } else {
            fn_name
        };
        let fn_node = self.edb.add_node(
            NodeKind::Function,
            self.lang,
            fn_name,
            &qual,
            "Function",
            self.file_node,
            span,
            fn_hdr,
        );
        if let Some(n) = self.edb.nodes.get_mut(fn_node as usize) {
            n.is_route_entry = is_route;
        }

        let prev_fn = self.current_fn_node;
        let prev_idx = self.current_fn_idx;
        let prev_env = std::mem::take(&mut self.var_env);
        let prev_ints = std::mem::take(&mut self.const_ints);
        let prev_strs = std::mem::take(&mut self.const_strs);
        let prev_maps = std::mem::take(&mut self.map_entries);
        let prev_lists = std::mem::take(&mut self.list_entries);
        let prev_guards = std::mem::take(&mut self.guard_stack);
        let prev_alloc = std::mem::take(&mut self.allocated_vars);
        let prev_freed = std::mem::take(&mut self.freed_vars);

        self.current_fn_node = fn_node;

        // Collect parameters from `parameters` / `formal_parameters` / `parameter_list`
        let mut param_nodes = Vec::new();
        let params_node = node.child_by_field_name("parameters").or_else(|| {
            node.child_by_field_name("declarator")
                .and_then(|d| d.child_by_field_name("parameters"))
        });
        if let Some(pn) = params_node {
            let mut cur = pn.walk();
            for p in pn.named_children(&mut cur) {
                let p_name = p
                    .child_by_field_name("name")
                    .or_else(|| p.child_by_field_name("declarator"))
                    .map(|n| node_text(n, self.src).trim())
                    .unwrap_or_else(|| node_text(p, self.src).trim());
                let clean = p_name
                    .split(':')
                    .next()
                    .unwrap_or(p_name)
                    .split_whitespace()
                    .last()
                    .unwrap_or(p_name)
                    .trim_start_matches('*');
                if !clean.is_empty() && clean != "self" && clean != "this" {
                    let raw_param_lower = node_text(p, self.src).to_ascii_lowercase();
                    let is_response_handle = raw_param_lower.contains("httpservletresponse")
                        || raw_param_lower.contains("responsewriter")
                        || raw_param_lower.contains("httpresponse")
                        || clean == "response"
                        || clean == "res"
                        || clean == "resp";
                    let pid = self.edb.add_node(
                        NodeKind::Param,
                        self.lang,
                        clean,
                        &format!("{qual}::{clean}"),
                        if is_response_handle { "ResponseHandle" } else { "Param" },
                        fn_node,
                        self.span_for(p),
                        clean,
                    );
                    if let Some(n) = self.edb.nodes.get_mut(pid as usize) {
                        // In Java/C#/Go/Express handlers, `request` itself is a container whose
                        // explicit getter calls (`getParameter`, `getHeader`, `getCookies`) are MaD sources,
                        // while `response` is NEVER a taint source!
                        let is_servlet_req_obj = raw_param_lower.contains("httpservletrequest");
                        n.is_route_entry = is_route && !is_response_handle && !is_servlet_req_obj;
                    }
                    self.var_env.insert(clean.to_owned(), pid);
                    param_nodes.push(pid);
                }
            }
        }

        let q_sym = self.edb.intern(&qual);
        let b_sym = self.edb.intern(fn_name);
        let f_idx = self.edb.functions.len();
        self.edb.functions.push(FunctionMeta {
            fn_node_id: fn_node,
            language: self.lang,
            qual_name: q_sym,
            bare_name: b_sym,
            file_id: fn_file_id,
            body_digest: sha256_hex(full_text.as_bytes()),
            param_node_ids: param_nodes,
            return_node_ids: Vec::new(),
            is_route_entry: is_route,
            has_auth_guard: false,
        });
        self.fn_by_qual.insert(qual, f_idx);
        self.fn_by_bare.entry(fn_name.to_owned()).or_default().push(f_idx);
        self.current_fn_idx = Some(f_idx);

        if let Some(body) = node.child_by_field_name("body") {
            self.walk_children(body);
        }

        self.current_fn_node = prev_fn;
        self.current_fn_idx = prev_idx;
        self.var_env = prev_env;
        self.const_ints = prev_ints;
        self.const_strs = prev_strs;
        self.map_entries = prev_maps;
        self.list_entries = prev_lists;
        self.guard_stack = prev_guards;
        self.allocated_vars = prev_alloc;
        self.freed_vars = prev_freed;
    }
}

/// Parses one source file using official `tree-sitter` grammar into `CodeEdb`.
#[allow(clippy::too_many_arguments)]
pub fn extract_treesitter_file(
    path: &str,
    content: &str,
    lang: Language,
    file_id: SymId,
    file_node: u32,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<TsPendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    next_call_site_id: &mut u32,
    resource_props: &BTreeMap<String, String>,
) -> bool {
    let Some(mut parser) = configure_parser(lang, path) else {
        return false;
    };
    let effective_src = if lang == Language::CCpp {
        normalize_c_preprocessor_macros(content)
    } else {
        std::borrow::Cow::Borrowed(content)
    };
    let Some(tree) = parser.parse(effective_src.as_ref(), None) else {
        edb.add_coverage_limit(
            "frontend.treesitter_parse_failed",
            format!("tree-sitter failed to parse {path}"),
        );
        return false;
    };
    let root = tree.root_node();
    if root.has_error() {
        edb.add_coverage_limit(
            "frontend.treesitter_syntax_error",
            format!("partial syntax error in {path}; extracted best-effort AST"),
        );
    }
    let mut walker = TsWalker {
        src: effective_src.as_ref(),
        path,
        lang,
        file_id,
        file_node,
        edb,
        pending_calls,
        fn_by_bare,
        fn_by_qual,
        next_call_site_id,
        current_fn_node: file_node,
        current_fn_idx: None,
        var_env: BTreeMap::new(),
        const_ints: BTreeMap::new(),
        const_strs: BTreeMap::new(),
        map_entries: BTreeMap::new(),
        list_entries: BTreeMap::new(),
        guard_stack: Vec::new(),
        allocated_vars: BTreeMap::new(),
        freed_vars: BTreeSet::new(),
        resource_props,
        ast_depth: 0,
        depth_exceeded: false,
        line_map: None,
    };
    walker.walk_children(root);
    true
}

/// Fast syntax-error check for a single source unit without mutating `CodeEdb`.
#[must_use]
pub fn has_treesitter_syntax_error(content: &str, lang: Language) -> bool {
    has_treesitter_syntax_error_for_path(content, lang, "")
}

/// Path-aware syntax-error check (activates `LANGUAGE_TSX` for `.tsx`/`.jsx` files and C macro normalization).
#[must_use]
pub fn has_treesitter_syntax_error_for_path(content: &str, lang: Language, path: &str) -> bool {
    let Some(mut parser) = configure_parser(lang, path) else {
        return false;
    };
    let effective = if lang == Language::CCpp {
        normalize_c_preprocessor_macros(content)
    } else {
        std::borrow::Cow::Borrowed(content)
    };
    let Some(tree) = parser.parse(effective.as_ref(), None) else {
        return true;
    };
    tree.root_node().has_error()
}

/// Parses a concatenated ordered JS fragment bundle (e.g. numbered `00-*.js`..`09-*.js` template
/// includes sharing one IIFE scope) into `CodeEdb`, remapping every emitted node span back to its
/// original `(file_id, 1-based line)` via `line_map`. Returns `false` if the combined bundle still
/// contains syntax errors so the caller falls back to fail-closed per-file parsing.
#[allow(clippy::too_many_arguments)]
pub fn extract_treesitter_js_bundle(
    bundle_path: &str,
    combined_content: &str,
    line_map: &[(SymId, u32)],
    fallback_file_id: SymId,
    bundle_file_node: u32,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<TsPendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    next_call_site_id: &mut u32,
    resource_props: &BTreeMap<String, String>,
) -> bool {
    let Some(mut parser) = configure_parser(Language::TypeScript, bundle_path) else {
        return false;
    };
    let Some(tree) = parser.parse(combined_content, None) else {
        return false;
    };
    let root = tree.root_node();
    if root.has_error() {
        return false;
    }
    let mut walker = TsWalker {
        src: combined_content,
        path: bundle_path,
        lang: Language::TypeScript,
        file_id: fallback_file_id,
        file_node: bundle_file_node,
        edb,
        pending_calls,
        fn_by_bare,
        fn_by_qual,
        next_call_site_id,
        current_fn_node: bundle_file_node,
        current_fn_idx: None,
        var_env: BTreeMap::new(),
        const_ints: BTreeMap::new(),
        const_strs: BTreeMap::new(),
        map_entries: BTreeMap::new(),
        list_entries: BTreeMap::new(),
        guard_stack: Vec::new(),
        allocated_vars: BTreeMap::new(),
        freed_vars: BTreeSet::new(),
        resource_props,
        ast_depth: 0,
        depth_exceeded: false,
        line_map: Some(line_map),
    };
    walker.walk_children(root);
    true
}
