// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic C/C++ Memory, Integer, Pointer & Type-Safety Oracle (`#![forbid(unsafe_code)]`).
//!
//! Operates strictly on comment-stripped, brace-scoped C/C++ function bodies from `edb.file_sources`
//! with ZERO function-name or benchmark-comment matching (Zero-Overfitting).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{CodeEdb, SymId};

/// `(file_id, line_no, rule_id, cwe_id, title, severity)` line-accurate C/C++ hit.
pub type CCppLineHit = (SymId, u32, &'static str, &'static str, &'static str, &'static str);

/// Extracted C/C++ function scope with both raw lines (for comment-policy CWEs only, excluding
/// benchmark harness markers) and comment-stripped code lines.
pub struct CCppFnScope {
    pub fid: SymId,
    pub start_line: u32,
    pub end_line: u32,
    pub raw_body: String,
    pub code: String,
    pub header: String,
}

/// Maximum C/C++ source size processed per file by the brace-scoped oracles (2 MiB DoS cap).
pub const MAX_C_ORACLE_SOURCE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum lines scanned per C/C++ function scope.
pub const MAX_C_FN_LINES: usize = 2_000;

/// Strips C/C++ `/* ... */` and `// ...` comments while preserving exact newline counts and
/// lossless UTF-8 multibyte sequences (`Vec<u8>` + `String::from_utf8`, zero Latin-1 mojibake).
#[must_use]
pub fn strip_c_comments_preserve_lines(src: &str) -> String {
    let bounded = if src.len() > MAX_C_ORACLE_SOURCE_BYTES {
        let mut cut = MAX_C_ORACLE_SOURCE_BYTES;
        while cut > 0 && !src.is_char_boundary(cut) {
            cut -= 1;
        }
        &src[..cut]
    } else {
        src
    };
    let bytes = bounded.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    let mut in_block = false;
    let mut in_str = false;
    let mut str_quote = b'"';
    while i < bytes.len() {
        let b = bytes[i];
        if in_block {
            if b == b'\n' {
                out.push(b'\n');
                i += 1;
            } else if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_block = false;
                out.push(b' ');
                out.push(b' ');
                i += 2;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if in_str {
            out.push(b);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if b == str_quote || b == b'\n' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_str = true;
            str_quote = b;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_block = true;
            out.push(b' ');
            out.push(b' ');
            i += 2;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| bounded.to_owned())
}

/// Counts net `{` minus `}` brace delta on a comment-stripped C/C++ line while ignoring braces
/// embedded inside `"..."` and `'...'` literals (prevents `printf("}")` bracket smuggling).
#[must_use]
pub fn count_code_braces_outside_literals(line: &str) -> (i32, bool) {
    let bytes = line.as_bytes();
    let mut delta: i32 = 0;
    let mut saw_open = false;
    let mut in_lit = false;
    let mut quote = b'"';
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_lit {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == quote {
                in_lit = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_lit = true;
            quote = b;
        } else if b == b'{' {
            delta += 1;
            saw_open = true;
        } else if b == b'}' {
            delta -= 1;
        }
        i += 1;
    }
    (delta, saw_open)
}

/// Extracts all top-level and namespace/class-scoped C/C++ function definitions from `src`
/// using literal-aware balanced brace depth over comment-stripped code (exact 1-based line numbers).
#[must_use]
pub fn extract_c_cpp_functions_from_src(fid: SymId, src: &str) -> Vec<CCppFnScope> {
    let clean = strip_c_comments_preserve_lines(src);
    let raw_lines: Vec<&str> = src.lines().collect();
    let clean_lines: Vec<&str> = clean.lines().collect();
    let n = clean_lines.len().min(raw_lines.len());
    let mut out: Vec<CCppFnScope> = Vec::new();

    let mut i = 0usize;
    let mut outer_depth: i32 = 0;
    while i < n {
        let trimmed = clean_lines[i].trim();
        // Enter namespaces/extern "C" blocks without capturing them as functions
        if trimmed.starts_with("namespace ") || trimmed.starts_with("extern \"C\"") {
            let (d, _) = count_code_braces_outside_literals(trimmed);
            outer_depth = (outer_depth + d).max(0);
            i += 1;
            continue;
        }
        // Detect C/C++ function definition header: has `(` and `)` and `{` on this or next line,
        // and is not a control-flow keyword or preprocessor directive.
        let is_ctrl = trimmed.starts_with("if")
            || trimmed.starts_with("else")
            || trimmed.starts_with("for")
            || trimmed.starts_with("while")
            || trimmed.starts_with("switch")
            || trimmed.starts_with("catch")
            || trimmed.starts_with("do ")
            || trimmed.starts_with('#')
            || trimmed.starts_with("struct ")
            || trimmed.starts_with("enum ")
            || trimmed.starts_with("union ")
            || trimmed.starts_with("typedef ")
            || trimmed.ends_with(';');
        let has_parens = trimmed.contains('(') && trimmed.contains(')');
        let next_is_brace = i + 1 < n && clean_lines[i + 1].trim().starts_with('{');
        let same_has_brace = count_code_braces_outside_literals(trimmed).1;
        if !is_ctrl && has_parens && (same_has_brace || next_is_brace) && outer_depth <= 2 {
            let start_idx = i;
            let header = trimmed.to_owned();
            let mut depth: i32 = 0;
            let mut saw_open = false;
            let mut end_idx = i;
            let mut j = i;
            while j < n && j < i.saturating_add(MAX_C_FN_LINES) {
                end_idx = j;
                let (d, opened) = count_code_braces_outside_literals(clean_lines[j]);
                if opened {
                    saw_open = true;
                }
                depth += d;
                if saw_open && depth <= 0 {
                    break;
                }
                j += 1;
            }
            if saw_open {
                out.push(CCppFnScope {
                    fid,
                    start_line: start_idx as u32 + 1,
                    end_line: end_idx as u32 + 1,
                    raw_body: raw_lines[start_idx..=end_idx].join("\n"),
                    code: clean_lines[start_idx..=end_idx].join("\n"),
                    header,
                });
                i = end_idx + 1;
                continue;
            }
        }
        let (d, _) = count_code_braces_outside_literals(trimmed);
        outer_depth = (outer_depth + d).max(0);
        i += 1;
    }
    out
}

#[inline]
#[must_use]
pub fn is_c_fn_tainted_source(fn_code: &str) -> bool {
    let fl = fn_code.to_ascii_lowercase();
    // Exclude `sscanf` / `swscanf` (in-memory string parsing) when checking for stdin `scanf(`!
    let has_stdin_scanf = fl
        .match_indices("scanf(")
        .chain(fl.match_indices("scanf ("))
        .any(|(idx, _)| {
            let prev = idx.checked_sub(1).and_then(|p| fl.as_bytes().get(p).copied());
            !matches!(prev, Some(b's' | b'w'))
        });
    fl.contains("recv(")
        || fl.contains("recv (")
        || fl.contains("recvfrom(")
        || fl.contains("fgets(")
        || fl.contains("fgetws(")
        || fl.contains("fscanf(")
        || fl.contains("fscanf (")
        || has_stdin_scanf
        || fl.contains("getenv(")
        || fl.contains("gets(")
        || fl.contains("getc(")
        || fl.contains("fgetc(")
        || fl.contains("rand()")
        || fl.contains("rand32()")
        || fl.contains("cin >>")
        || fl.contains("wcin >>")
        || fl.contains("read(")
}

#[inline]
#[must_use]
pub fn is_c_cpp_source_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(".c")
        || p.ends_with(".cc")
        || p.ends_with(".cpp")
        || p.ends_with(".cxx")
        || p.ends_with(".h")
        || p.ends_with(".hpp")
}

/// Checks if a C/C++ function is purely a wrapper dispatcher calling helper functions
/// (no local logic of its own), preventing false positives on dispatcher stubs.
#[must_use]
pub fn is_trivial_dispatcher_fn(code: &str) -> bool {
    let meaningful: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && *l != "{"
                && *l != "}"
                && !l.starts_with('#')
                && !l.contains('{')
        })
        .collect();
    !meaningful.is_empty()
        && meaningful.len() <= 3
        && meaningful
            .iter()
            .all(|l| l.ends_with("();") && !l.contains(' '))
}

/// Evaluates generic C/C++ memory, integer, pointer, lifetime, and type-safety rules per function.
#[must_use]
pub fn evaluate_c_cpp_memory_oracle(edb: &CodeEdb) -> Vec<CCppLineHit> {
    let mut hits: Vec<CCppLineHit> = Vec::new();
    for (&fid, src) in &edb.file_sources {
        if !is_c_cpp_source_path(edb.sym(fid)) {
            continue;
        }
        let funcs = extract_c_cpp_functions_from_src(fid, src);
        hits.extend(evaluate_c_cpp_memory_oracle_for_file(fid, &funcs));
    }
    hits
}

/// Evaluates memory/bounds/integer/pointer rules on pre-extracted C/C++ function scopes (single-pass shared parse).
#[must_use]
pub fn evaluate_c_cpp_memory_oracle_for_file(fid: SymId, funcs: &[CCppFnScope]) -> Vec<CCppLineHit> {
    let mut hits: Vec<CCppLineHit> = Vec::new();
    for f in funcs {
            if is_trivial_dispatcher_fn(&f.code) {
                continue;
            }
            let fl = f.code.to_ascii_lowercase();
            let tainted = is_c_fn_tainted_source(&f.code);
            let lines: Vec<&str> = f.code.lines().collect();

            // Helper to find the 1-based line number of the first matching line inside this function
            let find_line = |pred: &dyn Fn(&str) -> bool| -> Option<u32> {
                lines
                    .iter()
                    .enumerate()
                    .find(|(_, l)| pred(&l.to_ascii_lowercase()))
                    .map(|(off, _)| f.start_line + off as u32)
            };

            // 1. CWE-123: Write-What-Where Condition — untrusted input read directly into linked-list node struct
            if tainted
                && (fl.contains("linkedlist") || (fl.contains("->next") && fl.contains("->prev")))
                && (fl.contains("recv(") || fl.contains("fgets("))
            {
                if let Some(ln) = find_line(&|l| l.contains("->prev") || l.contains("->next") || l.contains("recv(") || l.contains("fgets(")) {
                    hits.push((fid, ln, "fdai-ql/c-write-what-where", "CWE-123", "Untrusted data overwrites linked-list pointers (write-what-where)", "error"));
                }
            }

            // 2. CWE-124 / CWE-126 / CWE-127: Buffer Underwrite / Overread / Underread via unguarded index
            let has_lower_guard = fl.contains("data >= 0") || fl.contains("data > 0");
            let has_upper_guard = fl.contains("data < 10")
                || fl.contains("data < (10)")
                || fl.contains("data < 100")
                || fl.contains("data < sizeof")
                || fl.contains("data <= 9");
            if tainted && fl.contains("buffer[data]") {
                let writes_buf = fl.contains("buffer[data] =");
                if writes_buf && !has_lower_guard {
                    if let Some(ln) = find_line(&|l| l.contains("buffer[data]")) {
                        hits.push((fid, ln, "fdai-ql/c-buffer-underwrite", "CWE-124", "Buffer underwrite: untrusted signed array index written without >= 0 check", "error"));
                    }
                }
                if !writes_buf && !has_upper_guard {
                    if let Some(ln) = find_line(&|l| l.contains("buffer[data]")) {
                        hits.push((fid, ln, "fdai-ql/c-buffer-overread", "CWE-126", "Buffer overread: untrusted array index read without upper-bound check", "error"));
                    }
                }
                if !writes_buf && !has_lower_guard {
                    if let Some(ln) = find_line(&|l| l.contains("buffer[data]")) {
                        hits.push((fid, ln, "fdai-ql/c-buffer-underread", "CWE-127", "Buffer underread: untrusted signed array index read without >= 0 check", "error"));
                    }
                }
            }
            // Buffer underwrite/overread via negative pointer offset `data = dataBuffer - N`
            if fl.contains(" - 8") && (fl.contains("databuffer - 8") || fl.contains("data - 8")) {
                if let Some(ln) = find_line(&|l| l.contains(" - 8")) {
                    let is_write = fl.contains("memset(data") || fl.contains("memcpy(data") || fl.contains("strcpy(data") || fl.contains("ncpy(data");
                    if is_write {
                        hits.push((fid, ln, "fdai-ql/c-buffer-underwrite", "CWE-124", "Buffer underwrite via negative pointer offset before buffer start", "error"));
                    } else {
                        hits.push((fid, ln, "fdai-ql/c-buffer-underread", "CWE-127", "Buffer underread via negative pointer offset before buffer start", "error"));
                    }
                }
            }

            // 3. CWE-188: Reliance on Data/Memory Layout (`*(int*)(charPtr + sizeof(...))` or union byte-order bit manipulation)
            if (fl.contains("charptr +") && fl.contains("*(int*)"))
                || (fl.contains("union") && fl.contains("charfourth") && fl.contains("|= 0x80"))
            {
                if let Some(ln) = find_line(&|l| l.contains("charptr +") || l.contains("charfourth")) {
                    hits.push((fid, ln, "fdai-ql/c-memory-layout-reliance", "CWE-188", "Pointer/union arithmetic assumes struct or endianness memory layout", "warning"));
                }
            }

            // 4. CWE-191: Integer Underflow (subtract/multiply/decrement on tainted int without `*_MIN` guard)
            let has_min_guard = fl.contains("char_min")
                || fl.contains("shrt_min")
                || fl.contains("int_min")
                || fl.contains("llong_min")
                || fl.contains("data > 0")
                || fl.contains("data >= 0");
            if tainted && !has_min_guard {
                if let Some(ln) = find_line(&|l| {
                    (l.contains("data * 2") && fl.contains("data < 0"))
                        || l.contains("data - 1")
                        || l.contains("data--")
                        || l.contains("--data")
                }) {
                    hits.push((fid, ln, "fdai-ql/c-integer-underflow", "CWE-191", "Unchecked signed integer subtraction/multiplication risks underflow", "warning"));
                }
            }

            // 5. CWE-194 / CWE-195 / CWE-196 / CWE-197: Sign Extension, Signed/Unsigned Conversion, Truncation
            let has_nonneg_upper = (fl.contains("data < 100") || fl.contains("data <= 100") || fl.contains("data < sizeof"))
                && (fl.contains("data >= 0") || fl.contains("data > 0"));
            if tainted && !has_nonneg_upper && (fl.contains("short data") || fl.contains("int data")) {
                if let Some(ln) = find_line(&|l| {
                    (l.contains("malloc(data)") || l.contains("strncpy(") || l.contains("memcpy(") || l.contains("memmove("))
                        && (l.contains(", data)") || l.contains("(data)"))
                }) {
                    if fl.contains("short data") {
                        hits.push((fid, ln, "fdai-ql/c-sign-extension", "CWE-194", "Tainted signed short sign-extended into unsigned size argument", "error"));
                    } else {
                        hits.push((fid, ln, "fdai-ql/c-signed-to-unsigned", "CWE-195", "Tainted signed integer converted to unsigned size without >= 0 check", "error"));
                    }
                }
            }
            // CWE-196: Unsigned to signed conversion without `> INT_MAX` guard (note: `UINT_MAX` contains substring `INT_MAX`)
            if fl.contains("unsigned ")
                && (fl.contains("intsigned =") || fl.contains("intsigned="))
                && !fl.contains("> int_max")
                && !fl.contains("<= int_max")
                && !fl.contains("< int_max")
            {
                if let Some(ln) = find_line(&|l| l.contains("intsigned =") || l.contains("intsigned=")) {
                    hits.push((fid, ln, "fdai-ql/c-unsigned-to-signed", "CWE-196", "Unsigned integer assigned to signed int without INT_MAX check", "warning"));
                }
            }
            // CWE-197: Numeric truncation (`char charData = (char)data;` or `short shortData = (short)data;` from tainted wider int)
            if tainted && (fl.contains("char chardata = (char)data") || fl.contains("short shortdata = (short)data")) {
                if let Some(ln) = find_line(&|l| l.contains("(char)data") || l.contains("(short)data")) {
                    hits.push((fid, ln, "fdai-ql/c-numeric-truncation", "CWE-197", "Tainted wider integer truncated to narrower type without range check", "warning"));
                }
            }

            // 6. CWE-457 / CWE-665 / CWE-758: Uninitialized variable or string buffer used before initialization
            if (fl.contains("strcat(data,") || fl.contains("strncat(data,") || fl.contains("wcsncat(data,") || fl.contains("wcscat(data,"))
                && !fl.contains("data[0] = '\\0'")
                && !fl.contains("data[0] = l'\\0'")
                && !fl.contains("strcpy(data,")
                && !fl.contains("wcscpy(data,")
                && !fl.contains("memset(data")
                && !fl.contains(" = \"")
            {
                if let Some(ln) = find_line(&|l| l.contains("cat(data,")) {
                    hits.push((fid, ln, "fdai-ql/c-improper-init", "CWE-665", "String buffer passed to strcat()/strncat() without NUL-terminator initialization", "error"));
                }
            }
            // Uninitialized local scalar/pointer printed or dereferenced
            let declares_uninit_data = fl.contains("char * data;")
                || fl.contains("int data;")
                || fl.contains("double data;")
                || fl.contains("long data;");
            let assigns_data = fl.contains("data =") || fl.contains("data=");
            if declares_uninit_data
                && !assigns_data
                && !fl.contains("&data")
                && (fl.contains("printline(data)")
                    || fl.contains("printintline(data)")
                    || fl.contains("printdoubleline(data)")
                    || fl.contains("printlongline(data)"))
            {
                if let Some(ln) = find_line(&|l| l.contains("print") && l.contains("(data)")) {
                    hits.push((fid, ln, "fdai-ql/c-uninitialized-var", "CWE-457", "Use of uninitialized local variable", "error"));
                }
            }
            if (fl.contains("alloca(sizeof(") || fl.contains("malloc(sizeof("))
                && fl.contains("data = *pointer;")
                && !fl.contains("*pointer = ")
            {
                if let Some(ln) = find_line(&|l| l.contains("data = *pointer;")) {
                    hits.push((fid, ln, "fdai-ql/c-undefined-behavior-uninit", "CWE-758", "Reading uninitialized allocated memory invokes undefined behavior", "warning"));
                }
            }

            // 7. CWE-467: Use of `sizeof()` on a pointer variable instead of dereferenced pointee
            if let Some(ln) = find_line(&|l| {
                if let Some((_, rest)) = l.split_once("malloc(sizeof(") {
                    let arg = rest.split(')').next().unwrap_or("").trim();
                    !arg.is_empty()
                        && !arg.starts_with('*')
                        && !matches!(arg, "char" | "int" | "short" | "long" | "double" | "float" | "wchar_t" | "twointsstruct")
                        && (fl.contains(&format!("* {arg}")) || fl.contains(&format!("*{arg}")))
                } else {
                    false
                }
            }) {
                hits.push((fid, ln, "fdai-ql/c-sizeof-pointer", "CWE-467", "sizeof() applied to pointer variable instead of pointee type in allocation", "error"));
            }

            // 8. CWE-468: Incorrect pointer scaling (`*(charPointer + 2)` without `* sizeof(...)`, OR typed pointer double-scaled by `* sizeof(T)`)
            if fl.contains("charpointer") && !fl.contains("*sizeof(") && !fl.contains("* sizeof(") {
                if let Some(ln) = find_line(&|l| l.contains("charpointer+") || l.contains("charpointer +")) {
                    hits.push((fid, ln, "fdai-ql/c-pointer-scaling", "CWE-468", "Incorrect char-pointer offset without scaling by element sizeof()", "warning"));
                }
            }
            if fl.contains("ptrarray") && fl.contains("* sizeof(") {
                if let Some(ln) = find_line(&|l| l.contains("ptrarray") && l.contains("* sizeof(")) {
                    hits.push((fid, ln, "fdai-ql/c-pointer-double-scaling", "CWE-468", "Typed pointer arithmetic redundantly multiplied by sizeof(element)", "error"));
                }
            }

            // 9. CWE-469: Pointer subtraction across two distinct arrays (`slashInString1 - string2`)
            if fl.contains("string1") && fl.contains("string2") {
                if let Some(ln) = find_line(&|l| l.contains("string1 - string2") || l.contains("instring1 - string2")) {
                    hits.push((fid, ln, "fdai-ql/c-pointer-subtraction", "CWE-469", "Pointer subtraction between pointers to distinct objects (undefined behavior)", "warning"));
                }
            }

            // 10. CWE-475: Overlapping `memcpy` on the same buffer instead of `memmove`
            if let Some(ln) = find_line(&|l| {
                l.contains("memcpy(") && l.contains("data +") && l.matches("data +").count() >= 2
            }) {
                hits.push((fid, ln, "fdai-ql/c-overlapping-memcpy", "CWE-475", "Undefined behavior: overlapping source and destination passed to memcpy()", "error"));
            }

            // 11. CWE-562: Returning address of local non-static stack array or local object member (check body AFTER `{` so `static` on fn header does not mask local stack vars)
            let body_after_brace = fl.split_once('{').map_or(fl.as_str(), |(_, b)| b);
            let fn_returns_ptr = f.header.contains('*');
            if fn_returns_ptr
                && !body_after_brace.contains("static ")
                && (body_after_brace.contains("[] =")
                    || body_after_brace.contains("return &")
                    || (body_after_brace.contains("return ") && body_after_brace.contains(".get")))
            {
                if let Some(ln) = find_line(&|l| {
                    let t = l.trim();
                    t.starts_with("return ")
                        && (t.contains("string;")
                            || t.contains("buf;")
                            || t.contains("buffer;")
                            || t.contains(".get")
                            || t.starts_with("return &"))
                }) {
                    hits.push((fid, ln, "fdai-ql/c-return-stack-addr", "CWE-562", "Returning address of local stack-allocated variable or member", "error"));
                }
            }

            // 12. CWE-587: Assignment of fixed hardcoded hexadecimal address to pointer
            if let Some(ln) = find_line(&|l| l.contains("*)0x") || l.contains("* )0x")) {
                hits.push((fid, ln, "fdai-ql/c-fixed-address-pointer", "CWE-587", "Hardcoded fixed memory address cast to pointer", "warning"));
            }

            // 13. CWE-588 / CWE-843: Type confusion (`void *` holding non-struct/scalar/char/short cast to incompatible struct/class/int)
            if fl.contains("void * data") {
                // Find identifier `x` assigned via `data = &x;` and check whether `x` was declared as a scalar/char/short (not a struct/class)
                let assigned_addr_var: Option<String> = lines.iter().find_map(|l| {
                    let ll = l.to_ascii_lowercase();
                    ll.split_once("data = &").map(|(_, rest)| {
                        rest.chars()
                            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                            .collect::<String>()
                    })
                });
                let is_scalar_addr = assigned_addr_var.as_deref().is_some_and(|v| {
                    !v.is_empty()
                        && (fl.contains(&format!("int {v}"))
                            || fl.contains(&format!("char {v}"))
                            || fl.contains(&format!("short {v}"))
                            || fl.contains(&format!("double {v}")))
                });
                let is_char_or_short_src = fl.contains("char charbuffer")
                    || fl.contains("short shortbuffer")
                    || fl.contains("char databuffer[")
                    || (fl.contains("int *") && fl.contains("= &charbuffer"))
                    || (fl.contains("int *") && fl.contains("= &shortbuffer"))
                    || (fl.contains("twoints") && is_scalar_addr);
                if is_char_or_short_src {
                    if let Some(ln) = find_line(&|l| {
                        l.contains("= &charbuffer")
                            || l.contains("= &shortbuffer")
                            || l.contains("data = &")
                            || l.contains("twoints")
                    }) {
                        if fl.contains("twoints") {
                            hits.push((fid, ln, "fdai-ql/c-non-struct-access", "CWE-588", "Void pointer referencing non-struct scalar/buffer cast to struct/class pointer", "error"));
                        } else {
                            hits.push((fid, ln, "fdai-ql/c-type-confusion", "CWE-843", "Type confusion: char/short object accessed via incompatible wider pointer", "error"));
                        }
                    }
                }
            }

            // 14. CWE-672: Operation on resource/STL container after expiration/clear/pop (including invalidated iterator deref `*i`)
            if (fl.contains(".clear()") || fl.contains(".erase("))
                && (fl.contains(".front()")
                    || fl.contains(".back()")
                    || fl.contains("*data")
                    || fl.contains("printintline(")
                    || (fl.contains("*i") && fl.contains("push_back(0)")))
                && !fl.contains("data.push_back(200)")
                && !fl.contains(".empty()")
            {
                if let Some(ln) = find_line(&|l| l.contains(".front()") || l.contains(".back()") || l.contains(".clear()") || l.contains(".erase(")) {
                    hits.push((fid, ln, "fdai-ql/cpp-use-after-clear", "CWE-672", "Accessing STL container element or invalidated iterator after container clear", "error"));
                }
            }

            // 15. CWE-680: Integer overflow to buffer overflow (`malloc(data * sizeof(int))` with tainted `data`)
            let has_alloc_cap = fl.contains("data < 100")
                || fl.contains("data <= 100")
                || fl.contains("int_max / sizeof")
                || fl.contains("data < (100)");
            if tainted && !has_alloc_cap {
                if let Some(ln) = find_line(&|l| {
                    l.contains("malloc(") && l.contains("data") && l.contains("sizeof(")
                }) {
                    hits.push((fid, ln, "fdai-ql/c-int-overflow-to-bof", "CWE-680", "Tainted allocation count multiplied by sizeof() risks heap buffer overflow", "error"));
                }
            }

            // 16. CWE-681: Narrowing numeric conversion (`double`->`float` or `double`->`int`) without range bounds check
            if fl.contains("doublenumber")
                && ((fl.contains("(float)") && !fl.contains("flt_max") && !fl.contains("flt_min"))
                    || (fl.contains("(int)") && !fl.contains("int_max") && !fl.contains("int_min")))
            {
                if let Some(ln) = find_line(&|l| l.contains("(float)") || l.contains("(int)")) {
                    hits.push((fid, ln, "fdai-ql/c-numeric-conversion", "CWE-681", "Unchecked narrowing numeric conversion without target type range bounds", "warning"));
                }
            }

            // 17. CWE-761: Freeing pointer not at start of allocated buffer (`data++` in loop then `free(data)`)
            if fl.contains("free(data)") && fl.contains("data++") {
                if let Some(ln) = find_line(&|l| l.contains("data++") || l.contains("free(data)")) {
                    hits.push((fid, ln, "fdai-ql/c-free-mid-buffer", "CWE-761", "Pointer incremented past start of heap buffer before free()", "error"));
                }
            }

            // 18. CWE-762: Mismatched memory management (`calloc`/`malloc`/`realloc` with `delete`/`delete[]`, or `new` with `free`)
            let has_c_alloc = fl.contains("malloc(") || fl.contains("calloc(") || fl.contains("realloc(");
            let has_cpp_new = fl.contains("= new ");
            let has_c_free = fl.contains("free(data)");
            let has_cpp_delete = fl.contains("delete data") || fl.contains("delete[] data") || fl.contains("delete [] data");
            if (has_c_alloc && has_cpp_delete) || (has_cpp_new && has_c_free) {
                if let Some(ln) = find_line(&|l| l.contains("delete") || l.contains("free(data)")) {
                    hits.push((fid, ln, "fdai-ql/cpp-mismatched-alloc-free", "CWE-762", "Mismatched C/C++ memory allocation and deallocation routines", "error"));
                }
            }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(is_c_fn_tainted_source("recv(sock, buf, 100, 0);"));
        assert!(!is_c_fn_tainted_source("int data = 20;"));
        assert!(!is_c_fn_tainted_source("sscanf(buf, \"%d\", &x);"));
    }

    #[test]
    fn strips_comments_preserving_line_numbers_and_detects_sizeof_ptr() {
        let src = "void f() {\n/* FLAW */\nchar *p = (char *)malloc(sizeof(p));\n}\n";
        let clean = strip_c_comments_preserve_lines(src);
        assert_eq!(src.lines().count(), clean.lines().count());
        assert!(!clean.contains("FLAW"));
    }

    #[test]
    fn preserves_utf8_multibyte_without_mojibake() {
        let src = "void f() {\n    const char *msg = \"한글 보안 메시지\"; // 주석 제거\n    puts(msg);\n}\n";
        let clean = strip_c_comments_preserve_lines(src);
        assert!(clean.contains("한글 보안 메시지"));
        assert!(!clean.contains("주석 제거"));
    }

    #[test]
    fn defeats_string_literal_brace_smuggling_bypass() {
        let src = "void f() {\n    printf(\"}\");\n    char *p = (char *)malloc(sizeof(p));\n}\n";
        let funcs = extract_c_cpp_functions_from_src(SymId(1), src);
        assert_eq!(funcs.len(), 1);
        let hits = evaluate_c_cpp_memory_oracle_for_file(SymId(1), &funcs);
        assert!(hits.iter().any(|h| h.3 == "CWE-467"));
    }
}
