// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads Rust call sites across lines so SQL, shell and TLS findings rest on what the code does.
//!
//! A `format!` that builds SQL is reported when any inserted value is neither quoted, numeric nor
//! fixed text. A name is followed to its definition in the same function; anything that cannot be
//! proven stays a finding.

/// Functions that quote a value or identifier for PostgreSQL.
const SQL_QUOTERS: &[&str] = &[
    "pg_quote_literal",
    "pg_quote_ident",
    "quote_literal",
    "quote_ident",
    "quote_like_contains",
];
/// Calls that switch off certificate checks when they get `true`.
// fdai-ignore: fdai-ql/rust-tls-no-verify reason=names this rule looks for, nothing is called
const TLS_BYPASS_CALLS: [&str; 2] = [
    ".danger_accept_invalid_certs",
    ".danger_accept_invalid_hostnames",
];
/// Functions whose result is hexadecimal text.
const HEX_DIGESTS: &[&str] = &[
    "sha256_hex",
    "sha256_prefixed_hex",
    "deterministic_hex_digest",
];
/// Shared helpers of this codebase that return a number.
const NUMERIC_HELPERS: &[&str] = &["clamp_limit"];
const NUMERIC_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64", "bool",
];
const NUMERIC_SUFFIXES: &[&str] = &[
    ".len()",
    ".count()",
    ".timestamp()",
    ".timestamp_millis()",
    ".as_secs()",
    ".as_millis()",
    ".num_seconds()",
    ".as_u64()",
    ".as_i64()",
    ".as_f64()",
    ".as_bool()",
    ".is_empty()",
    "(Value::as_u64)",
    "(Value::as_i64)",
    "(Value::as_f64)",
    "(Value::as_bool)",
];
/// Conversions that do not change what the text contains.
const TRANSPARENT_SUFFIXES: &[&str] = &[
    ".to_string()",
    ".to_owned()",
    ".as_str()",
    ".clone()",
    ".into()",
    ".unwrap_or_default()",
    ".trim_end()",
    ".trim()",
    ".as_ref()",
    ".iter()",
    ".into_iter()",
    ".copied()",
    ".cloned()",
    ".as_deref()",
    ".await",
    "?",
    ".transpose()",
    ".enumerate()",
];
const MAX_DEPTH: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Code,
    Str,
    Comment,
}

type Span = (usize, usize);

pub(super) struct RustFile<'a> {
    src: &'a str,
    b: &'a [u8],
    kind: Vec<Kind>,
    /// Closure parameters bound to values already proven safe.
    bound: std::cell::RefCell<Vec<String>>,
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

impl<'a> RustFile<'a> {
    pub(super) fn new(src: &'a str) -> Self {
        let b = src.as_bytes();
        Self {
            src,
            b,
            kind: classify(b),
            bound: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn text(&self, span: Span) -> &'a str {
        self.src.get(span.0..span.1).unwrap_or("")
    }

    fn trim(&self, (mut s, mut e): Span) -> Span {
        while s < e && (self.b[s].is_ascii_whitespace() || self.kind[s] == Kind::Comment) {
            s += 1;
        }
        while e > s && (self.b[e - 1].is_ascii_whitespace() || self.kind[e - 1] == Kind::Comment) {
            e -= 1;
        }
        (s, e)
    }

    fn matching(&self, open: usize) -> usize {
        let mut depth = 0usize;
        for i in open..self.b.len() {
            if self.kind[i] != Kind::Code {
                continue;
            }
            match self.b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        self.b.len()
    }

    fn split(&self, span: Span, sep: u8) -> Vec<Span> {
        let mut out = Vec::new();
        let (mut from, end) = span;
        let mut i = from;
        while i < end {
            if self.kind[i] == Kind::Code {
                if matches!(self.b[i], b'(' | b'[' | b'{') {
                    i = self.matching(i);
                } else if self.b[i] == sep {
                    out.push((from, i));
                    from = i + 1;
                }
            }
            i += 1;
        }
        out.push((from, end));
        out.into_iter()
            .map(|p| self.trim(p))
            .filter(|p| p.0 < p.1)
            .collect()
    }

    fn find_code(&self, needle: &str, span: Span) -> Vec<usize> {
        let mut out = Vec::new();
        let mut from = span.0;
        while let Some(rel) = self.src.get(from..span.1).and_then(|s| s.find(needle)) {
            let at = from + rel;
            if self.kind[at] == Kind::Code {
                out.push(at);
            }
            from = at + needle.len();
        }
        out
    }

    fn words(&self, word: &str, span: Span) -> Vec<usize> {
        self.find_code(word, span)
            .into_iter()
            .filter(|&at| {
                (at == 0 || !is_ident(self.b[at - 1]))
                    && self.b.get(at + word.len()).is_none_or(|c| !is_ident(*c))
            })
            .collect()
    }

    /// A real `.danger_accept_invalid_*(true)` call, not a mention inside a string.
    pub(super) fn calls_tls_bypass(&self, line: Span) -> bool {
        TLS_BYPASS_CALLS.iter().any(|call| {
            self.find_code(call, line).into_iter().any(|at| {
                let rest: String = self
                    .text((at + call.len(), (at + call.len() + 40).min(self.b.len())))
                    .split_whitespace()
                    .collect();
                rest.starts_with("(true")
            })
        })
    }

    /// A shell started with `-c` and a command that is not fixed text.
    pub(super) fn runs_dynamic_shell(&self, line: Span) -> bool {
        self.find_code("Command::new(", line).into_iter().any(|at| {
            let open = at + "Command::new".len();
            let program = self.text(self.trim((open + 1, self.matching(open))));
            let shell = program.trim_matches('"').rsplit('/').next().unwrap_or("");
            if !program.starts_with('"') || !matches!(shell, "sh" | "bash" | "zsh" | "dash") {
                return false;
            }
            // The arguments follow in the same function, often on later statements.
            let end = self.enclosing_fn(at).map_or(self.b.len(), |f| f.1);
            let window = (open, self.floor((open + 1_200).min(end)));
            let next_spawn = self
                .find_code("Command::new(", (open, window.1))
                .first()
                .copied()
                .unwrap_or(window.1);
            let args = self.text((open, next_spawn));
            let Some(flag) = [
                "\"-c\"", "\"-lc\"", "\"-ec\"", "\"-ceu\"", "\"-euc\"", "\"-lec\"",
            ]
            .iter()
            .filter_map(|f| args.find(f).map(|p| p + f.len()))
            .min() else {
                return false;
            };
            let command = args[flag..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ')' | ',' | '&' | ']')
            });
            let command = command
                .strip_prefix(".arg(")
                .or_else(|| command.strip_prefix(".args(["))
                .unwrap_or(command);
            let command = command.trim_start_matches(|c: char| c.is_whitespace() || c == '&');
            let fixed = command.starts_with('"')
                || command.starts_with("r\"")
                || command.starts_with("r#")
                || is_constant(
                    command
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .next()
                        .unwrap_or(""),
                );
            !fixed
        })
    }

    fn floor(&self, mut i: usize) -> usize {
        while !self.src.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    /// The first value inserted into SQL text without quoting, for a `format!` starting in `line`.
    pub(super) fn unquoted_sql_value(&self, line: Span) -> Option<String> {
        self.find_code("format!(", line).into_iter().find_map(|at| {
            let open = at + "format!".len();
            let literal = self.format_literal(open)?;
            looks_like_sql(self.text(literal))
                .then(|| self.unsafe_insert(open, 0))
                .flatten()
        })
    }

    fn format_literal(&self, open: usize) -> Option<Span> {
        let args = self.split((open + 1, self.matching(open)), b',');
        args.first()
            .copied()
            .filter(|a| self.kind[a.0] == Kind::Str)
    }

    /// Checks every placeholder of the `format!(` whose bracket is at `open`.
    fn unsafe_insert(&self, open: usize, depth: usize) -> Option<String> {
        let args = self.split((open + 1, self.matching(open)), b',');
        let Some(literal) = args.first().filter(|a| self.kind[a.0] == Kind::Str) else {
            return Some(String::from("format! without a literal"));
        };
        let mut positional = 0usize;
        for hole in placeholders(self.text(*literal)) {
            let (name, spec) = hole.split_once(':').unwrap_or((hole, ""));
            let name = name.trim();
            let span = if name.is_empty() {
                positional += 1;
                args.get(positional).copied()
            } else if let Ok(index) = name.parse::<usize>() {
                args.get(index + 1).copied()
            } else {
                args.iter().skip(1).find_map(|a| {
                    let (left, right) = self.text(*a).split_once('=')?;
                    (left.trim() == name).then_some((a.1 - right.len(), a.1))
                })
            };
            let safe = match span {
                // `{:.6}` is used for floating-point numbers.
                _ if spec.starts_with('.') => true,
                Some(span) => self.is_safe(span, depth + 1),
                None => is_constant(name) || self.name_is_safe(name, open, depth + 1),
            };
            if !safe {
                let shown = span.map_or(name, |s| self.text(s));
                return Some(
                    shown
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(60)
                        .collect(),
                );
            }
        }
        None
    }

    fn is_safe(&self, span: Span, depth: usize) -> bool {
        let mut span = self.trim(span);
        while span.0 < span.1 && matches!(self.b[span.0], b'&' | b'*') {
            span.0 += 1;
        }
        let span = self.trim(span);
        let text = self.text(span);
        if text.is_empty() || depth > MAX_DEPTH {
            return false;
        }
        if self.kind[span.0] == Kind::Str {
            let end = (span.0..span.1)
                .find(|&i| self.kind[i] != Kind::Str)
                .unwrap_or(span.1);
            return self.is_transparent_tail((end, span.1));
        }
        if self.b[span.0].is_ascii_digit()
            || matches!(
                text,
                "String::new()" | "Vec::new()" | "true" | "false" | "None"
            )
            || text.starts_with("Vec::with_capacity(")
        {
            return true;
        }
        if let Some((_, ty)) = text.rsplit_once(" as ") {
            if NUMERIC_TYPES.contains(&ty.trim()) {
                return true;
            }
        }
        if self.is_condition(span) {
            return true;
        }
        if let Some(parts) = self.operands(span) {
            return parts.into_iter().all(|p| self.is_safe(p, depth + 1));
        }
        if NUMERIC_SUFFIXES.iter().any(|s| text.ends_with(s))
            || NUMERIC_TYPES
                .iter()
                .any(|t| text.contains(&format!(".parse::<{t}>()")))
        {
            return true;
        }
        if let Some(rest) = TRANSPARENT_SUFFIXES
            .iter()
            .find_map(|s| text.strip_suffix(s))
        {
            return self.is_safe((span.0, span.0 + rest.len()), depth + 1);
        }
        if text.starts_with("if ") {
            return self.branches_are_safe(span, depth);
        }
        if text.starts_with("match ") {
            return self.arms_are_safe(span, depth);
        }
        if self.b[span.0] == b'{' && self.matching(span.0) + 1 == span.1 {
            return self.tail_is_safe((span.0 + 1, span.1 - 1), depth);
        }
        if self.b[span.0] == b'(' && self.matching(span.0) + 1 == span.1 {
            let parts = self.split((span.0 + 1, span.1 - 1), b',');
            return parts.into_iter().all(|p| self.is_safe(p, depth + 1));
        }
        if text.ends_with(')') {
            return self.call_is_safe(span, depth);
        }
        if (self.b[span.0] == b'[' || text.starts_with("vec![")) && text.ends_with(']') {
            let open = span.0 + text.find('[').unwrap_or(0);
            return self
                .split((open + 1, span.1 - 1), b',')
                .into_iter()
                .all(|e| self.is_safe(e, depth + 1));
        }
        let last = text.rsplit("::").next().unwrap_or(text);
        if is_constant(last) {
            return true;
        }
        // `Grade::Verified` is an enum value, not text.
        if text.contains("::")
            && last.starts_with(|c: char| c.is_ascii_uppercase())
            && last.bytes().all(is_ident)
        {
            return true;
        }
        if let Some((owner, field)) = text.rsplit_once('.') {
            return owner.bytes().all(|c| is_ident(c) || c == b'.')
                && self.field_is_safe(field, depth);
        }
        text.bytes().all(is_ident) && self.name_is_safe(text, span.0, depth)
    }

    /// `a == b`, `a && b` or `a || b` at the top level is a boolean.
    fn is_condition(&self, span: Span) -> bool {
        if self.b[span.0] == b'|' || self.text(span).starts_with("move ") {
            return false;
        }
        let mut i = span.0;
        while i < span.1 {
            if self.kind[i] == Kind::Code {
                if matches!(self.b[i], b'(' | b'[' | b'{') {
                    i = self.matching(i);
                } else if [" && ", " || ", " == ", " != "]
                    .iter()
                    .any(|op| self.b[i..].starts_with(op.as_bytes()))
                {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// The two or more operands of a top-level `a + b`, `a - b`, `a * b` or `a / b`.
    fn operands(&self, span: Span) -> Option<Vec<Span>> {
        let mut out = Vec::new();
        let (mut from, end) = span;
        let mut i = from;
        while i < end {
            if self.kind[i] == Kind::Code {
                if matches!(self.b[i], b'(' | b'[' | b'{') {
                    i = self.matching(i);
                } else if matches!(self.b[i], b'+' | b'-' | b'*' | b'/')
                    && i > span.0
                    && self.b[i - 1] == b' '
                    && self.b.get(i + 1) == Some(&b' ')
                {
                    out.push((from, i));
                    from = i + 1;
                } else if matches!(self.b[i], b'|' | b'=' | b';') {
                    return None;
                }
            }
            i += 1;
        }
        out.push((from, end));
        (out.len() > 1).then_some(out)
    }

    fn is_transparent_tail(&self, span: Span) -> bool {
        let mut rest = self.text(self.trim(span));
        while let Some(shorter) = TRANSPARENT_SUFFIXES
            .iter()
            .find_map(|s| rest.strip_suffix(s))
        {
            rest = shorter;
        }
        rest.is_empty()
    }

    fn call_is_safe(&self, span: Span, depth: usize) -> bool {
        // The bracket that closes the expression, and what it is called on.
        let mut open = span.0;
        while open < span.1 {
            if self.kind[open] == Kind::Code && matches!(self.b[open], b'(' | b'[' | b'{') {
                let close = self.matching(open);
                if close + 1 >= span.1 {
                    break;
                }
                open = close;
            }
            open += 1;
        }
        if open >= span.1 {
            return false;
        }
        let args = (open + 1, span.1 - 1);
        let head = self.text(self.trim((span.0, open)));
        let head = head.split("::<").next().unwrap_or(head).trim_end();
        let method_dot = head.rfind('.');
        let callee = head.rsplit(['.', ':']).next().unwrap_or(head).trim();
        let receiver = method_dot.map(|d| (span.0, span.0 + d));
        let bare = method_dot.is_none();
        if head == "format!" {
            return self.unsafe_insert(open, depth).is_none();
        }
        if bare && (self.is_quoter(callee) || HEX_DIGESTS.contains(&callee)) {
            return true;
        }
        if bare
            && NUMERIC_TYPES
                .iter()
                .any(|t| head.strip_prefix(t).is_some_and(|m| m.starts_with("::")))
        {
            return true;
        }
        if bare && matches!(head, "String::from" | "Some" | "Ok" | "Cow::Borrowed") {
            return self
                .split(args, b',')
                .into_iter()
                .all(|a| self.is_safe(a, depth + 1));
        }
        // `self.name()` is a function of this file, not a method on a value.
        let own = method_dot.is_some_and(|d| head[..d].trim() == "self");
        match (callee, receiver.filter(|_| !own)) {
            ("clamp" | "saturating_add" | "saturating_sub" | "saturating_mul", Some(_)) => true,
            ("min" | "max", Some(r)) => {
                self.is_safe(r, depth + 1) || self.b.get(args.0).is_some_and(u8::is_ascii_digit)
            }
            ("unwrap_or" | "chain", Some(r)) => {
                self.is_safe(r, depth + 1) && self.is_safe(args, depth + 1)
            }
            ("ok_or" | "ok_or_else" | "map_err", Some(r)) => self.is_safe(r, depth + 1),
            ("filter", Some(r)) if self.text(r).trim_end().ends_with(".chars()") => {
                let test = self.text(args);
                test.contains("is_ascii_alphanumeric()")
                    && !test.contains(['\\', '"'])
                    && !test.contains("'\''")
            }
            ("then_some", Some(_)) => self.is_safe(args, depth + 1),
            ("then", Some(_)) => self.closure_is_safe(args, None, depth),
            (
                "join" | "filter" | "take" | "skip" | "collect" | "chunks" | "split"
                | "strip_suffix" | "strip_prefix",
                Some(r),
            ) => self.is_safe(r, depth + 1),
            ("unwrap_or_else", Some(r)) => {
                self.is_safe(r, depth + 1) && self.closure_is_safe(args, None, depth)
            }
            ("map" | "filter_map" | "flat_map" | "and_then", Some(r)) => {
                self.closure_is_safe(args, Some(r), depth)
            }
            ("map_or" | "map_or_else", Some(r)) => {
                let parts = self.split_args(args);
                parts.len() == 2
                    && (self.closure_is_safe(parts[0], None, depth)
                        || self.is_safe(parts[0], depth + 1))
                    && self.closure_is_safe(parts[1], Some(r), depth)
            }
            (_, None) if self.defines_fn(callee) => {
                self.local_fn_is_safe(callee, &self.split_args(args), depth)
            }
            (_, None) if self.local_closure(callee, span.0).is_some() => self
                .local_closure(callee, span.0)
                .is_some_and(|body| self.closure_is_safe(body, None, depth)),
            // Checked where it is defined, see `unsafe_sql_helper`.
            (_, None) if returns_sql_text(callee) => true,
            (_, None) if NUMERIC_HELPERS.contains(&callee) => true,
            // A helper from another file that receives only fixed or quoted values.
            (_, None) => {
                callee
                    .bytes()
                    .next()
                    .is_some_and(|c| c.is_ascii_lowercase())
                    && self
                        .split_args(args)
                        .into_iter()
                        .all(|a| self.is_safe(a, depth + 1))
            }
            _ => false,
        }
    }

    /// Splits arguments at commas, keeping `|a, b| ..` together.
    fn split_args(&self, span: Span) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        for part in self.split(span, b',') {
            match out.last_mut() {
                Some(last) if self.text(*last).matches('|').count() == 1 => last.1 = part.1,
                _ => out.push(part),
            }
        }
        out
    }

    /// Checks what a closure returns. Its parameters are safe when `receiver` is.
    fn closure_is_safe(&self, span: Span, receiver: Option<Span>, depth: usize) -> bool {
        let span = self.trim(span);
        let text = self.text(span);
        let named = text.rsplit("::").next().unwrap_or(text);
        let trusted = (returns_sql_text(named) && !self.defines_fn(named))
            || text
                .strip_suffix("::to_string")
                .is_some_and(|t| NUMERIC_TYPES.contains(&t));
        if self.is_quoter(named) || trusted || text == "String::new" {
            return true;
        }
        let start = text
            .strip_prefix("move ")
            .map_or(0, |t| text.len() - t.len());
        if text.as_bytes().get(start) != Some(&b'|') {
            return named.bytes().all(is_ident) && self.local_fn_is_safe(named, &[], depth);
        }
        let Some(end) = text[start + 1..].find('|') else {
            return false;
        };
        let before = self.bound.borrow().len();
        if receiver.is_some_and(|r| self.is_safe(r, depth + 1)) {
            let params = &text[start + 1..start + 1 + end];
            let names = params
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|n| !n.is_empty());
            self.bound.borrow_mut().extend(names.map(str::to_string));
        }
        for param in text[start + 1..start + 1 + end].split(',') {
            if let Some((name, _)) = param.split_once(':').filter(|(_, ty)| is_plain_type(ty)) {
                self.bound.borrow_mut().push(name.trim().to_string());
            }
        }
        let mut from = span.0 + start + end + 2;
        if self.text((from, span.1)).trim_start().starts_with("->") {
            from = self.block_start(from);
        }
        let safe = self.is_safe((from, span.1), depth + 1);
        self.bound.borrow_mut().truncate(before);
        safe
    }

    /// Knows the shared quoting helpers, `use .. as` aliases, and local wrappers around them.
    fn is_quoter(&self, name: &str) -> bool {
        if SQL_QUOTERS.contains(&name) {
            return true;
        }
        SQL_QUOTERS
            .iter()
            .any(|q| self.src.contains(&format!("{q} as {name}")))
    }

    /// The value of `let name = |..| ..` before `at` in the same function.
    fn local_closure(&self, name: &str, at: usize) -> Option<Span> {
        let function = self.enclosing_fn(at)?;
        let start = *self
            .find_code(&format!("let {name} = |"), (function.0, at))
            .last()?
            + 7
            + name.len();
        Some((start, self.value_end(start)))
    }

    fn defines_fn(&self, name: &str) -> bool {
        self.find_code(&format!("fn {name}"), (0, self.b.len()))
            .into_iter()
            .any(|at| matches!(self.b.get(at + 3 + name.len()), Some(b'(' | b'<')))
    }

    /// Checks what a function of this file returns for the given arguments.
    fn local_fn_is_safe(&self, name: &str, args: &[Span], depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let safe_args: Vec<bool> = args.iter().map(|a| self.is_safe(*a, depth + 1)).collect();
        let params = self.param_names(name);
        // Names bound by the caller's closures mean nothing inside another function.
        let outer = self.bound.take();
        self.bound.replace(
            params
                .into_iter()
                .zip(safe_args)
                .filter(|(_, safe)| *safe)
                .map(|(n, _)| n)
                .collect(),
        );
        let safe = self.fn_value_is_safe(name, depth);
        self.bound.replace(outer);
        safe
    }

    fn param_names(&self, name: &str) -> Vec<String> {
        let start = self
            .find_code(&format!("fn {name}"), (0, self.b.len()))
            .into_iter()
            .find(|at| matches!(self.b.get(at + 3 + name.len()), Some(b'(' | b'<')));
        let Some(open) = start.and_then(|at| (at..self.b.len()).find(|&i| self.b[i] == b'('))
        else {
            return Vec::new();
        };
        self.split((open + 1, self.matching(open)), b',')
            .into_iter()
            .filter_map(|p| self.text(p).split_once(':'))
            .map(|(n, _)| n.trim().trim_start_matches("mut ").to_string())
            .collect()
    }

    /// A `*_sql` or `*_clause` helper defined on this line that inserts a value without quoting.
    /// Other files trust these names, so the helper itself has to hold.
    pub(super) fn unsafe_sql_helper(&self, line: Span) -> Option<String> {
        self.find_code("fn ", line).into_iter().find_map(|at| {
            let name: String = self
                .text((at + 3, line.1))
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let body = self.block_start(at);
            let returns = self
                .text((at, body))
                .rsplit("->")
                .next()
                .unwrap_or("")
                .trim();
            let inner = returns.split_once('<').map_or(returns, |(_, inner)| inner);
            let returns_text = [returns, inner]
                .iter()
                .any(|t| t.trim_start_matches('(').starts_with("String"));
            // A statement inside that is already reported on its own line says more.
            let reported = || {
                self.unquoted_sql_value((body, self.matching(body)))
                    .is_some()
            };
            (returns_sql_text(&name)
                && returns_text
                && !reported()
                && !self.fn_value_is_safe(&name, 0))
            .then(|| format!("fn {name}"))
        })
    }

    fn fn_value_is_safe(&self, name: &str, depth: usize) -> bool {
        if depth > MAX_DEPTH || name.is_empty() {
            return false;
        }
        let Some(at) = self
            .find_code(&format!("fn {name}"), (0, self.b.len()))
            .into_iter()
            .find(|at| matches!(self.b.get(at + 3 + name.len()), Some(b'(' | b'<')))
        else {
            return false;
        };
        let Some(open) = (at..self.b.len()).find(|&i| self.b[i] == b'(') else {
            return false;
        };
        let close = self.matching(open);
        let Some(body) = (close..self.b.len())
            .find(|&i| self.kind[i] == Kind::Code && matches!(self.b[i], b'{' | b';'))
        else {
            return false;
        };
        let returns = self
            .text((close + 1, body))
            .trim()
            .trim_start_matches("->")
            .trim();
        if is_plain_type(returns) {
            return true;
        }
        self.b[body] == b'{' && {
            let inner = (body + 1, self.matching(body));
            let early = self.words("return", inner).into_iter().all(|r| {
                // A match arm ends its `return` with a comma.
                let value = self
                    .split((r + 6, self.value_end(r + 6)), b',')
                    .first()
                    .copied();
                value.is_none_or(|v| self.text(v).starts_with("Err(") || self.is_safe(v, depth + 1))
            });
            early && self.tail_is_safe(inner, depth + 1)
        }
    }

    fn tail_is_safe(&self, span: Span, depth: usize) -> bool {
        let last = self.split(span, b';').last().copied();
        let ends_open = self.text(self.trim(span)).ends_with(';');
        !ends_open
            && last.is_some_and(|mut tail| {
                // `for .. {}` and `if .. {}` statements carry no `;`; step over them to the last value.
                loop {
                    let text = self.text(tail);
                    let statement = ["for ", "while ", "if "]
                        .iter()
                        .any(|k| text.starts_with(k));
                    if !statement {
                        break;
                    }
                    let open = self.block_start(tail.0);
                    if open >= tail.1 {
                        break;
                    }
                    let rest = self.trim((self.matching(open) + 1, tail.1));
                    if rest.0 >= rest.1 || self.text(rest).starts_with("else") {
                        break;
                    }
                    tail = rest;
                }
                self.is_safe(tail, depth + 1)
            })
    }

    fn branches_are_safe(&self, span: Span, depth: usize) -> bool {
        let mut i = span.0;
        let mut blocks = 0;
        while i < span.1 {
            if self.kind[i] == Kind::Code && self.b[i] == b'{' {
                let end = self.matching(i).min(span.1);
                if !self.tail_is_safe((i + 1, end), depth + 1) {
                    return false;
                }
                blocks += 1;
                i = end;
            }
            i += 1;
        }
        blocks > 1
    }

    fn arms_are_safe(&self, span: Span, depth: usize) -> bool {
        let Some(open) =
            (span.0..span.1).find(|&i| self.kind[i] == Kind::Code && self.b[i] == b'{')
        else {
            return false;
        };
        let inner = (open + 1, self.matching(open).min(span.1));
        let mut i = inner.0;
        let mut arms = 0;
        while i < inner.1 {
            if self.kind[i] == Kind::Code {
                if matches!(self.b[i], b'(' | b'[' | b'{') {
                    i = self.matching(i);
                } else if self.b[i] == b'=' && self.b.get(i + 1) == Some(&b'>') {
                    let start = self.trim((i + 2, inner.1)).0;
                    let end = if self.b.get(start) == Some(&b'{') {
                        self.matching(start) + 1
                    } else {
                        self.split((start, inner.1), b',')
                            .first()
                            .map_or(inner.1, |s| s.1)
                    };
                    let arm = self.text((start, end));
                    if !arm.starts_with("return") && !self.is_safe((start, end), depth + 1) {
                        return false;
                    }
                    arms += 1;
                    i = end;
                    continue;
                }
            }
            i += 1;
        }
        arms > 0
    }

    /// The start and end of the function around `at`.
    fn enclosing_fn(&self, at: usize) -> Option<Span> {
        self.words("fn", (0, at)).into_iter().rev().find_map(|f| {
            let body =
                (f..self.b.len()).find(|&i| self.kind[i] == Kind::Code && self.b[i] == b'{')?;
            let end = self.matching(body);
            (body < at && at < end).then_some((f, end))
        })
    }

    fn name_is_safe(&self, name: &str, at: usize, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        if self.bound.borrow().iter().any(|n| n == name) {
            return true;
        }
        let function = self.enclosing_fn(at).unwrap_or((0, self.b.len()));
        let uses = self.words(name, (function.0, at));
        // The nearest binding before the use; everything added after it counts too.
        let Some((from, value)) = uses
            .iter()
            .enumerate()
            .rev()
            .find_map(|(n, &w)| self.bound_value(w, name).map(|value| (n, value)))
        else {
            return self.param_is_plain(name, function)
                || self.callers_are_safe(name, function, depth);
        };
        match value {
            Binding::Plain => return true,
            Binding::Unknown => return self.closure_callers_are_safe(name, uses[from], depth),
            Binding::Later => {}
            Binding::Value(span) => {
                if !self.is_safe(span, depth + 1) {
                    return false;
                }
            }
        }
        uses[from + 1..].iter().all(|&w| {
            let rest = self.text((w + name.len(), at)).trim_start();
            let start = at - rest.len();
            let added = if let Some(args) = [".push_str(", ".push("]
                .iter()
                .find(|m| rest.starts_with(**m))
            {
                start + args.len()
            } else if rest.starts_with(".extend(") || rest.starts_with(".insert") {
                return false;
            } else if (rest.starts_with('=') && !rest.starts_with("==") && !rest.starts_with("=>"))
                || rest.starts_with("+=")
            {
                start + rest.find('=').unwrap_or(0) + 1
            } else {
                return true;
            };
            self.is_safe((added, self.value_end(added)), depth + 1)
        })
    }

    /// What `name` at `w` is bound to, when that spot is a `let`, `if let`, `for` or closure binding.
    fn bound_value(&self, w: usize, name: &str) -> Option<Binding> {
        let floor = self.floor(w.saturating_sub(200));
        let head = self.text((floor, w));
        let cut = head.rfind([';', '}', '=']).map_or(0, |i| i + 1);
        let head = &head[cut..];
        let after = w + name.len();
        let keyword = |k: &str| {
            head.rfind(k)
                .filter(|&i| i == 0 || !is_ident(head.as_bytes()[i - 1]))
                .map(|i| &head[i + k.len()..])
        };
        let is_pattern = |p: &str| {
            p.bytes()
                .all(|c| is_ident(c) || c.is_ascii_whitespace() || b"(),&:{".contains(&c))
        };
        if keyword("let ").is_some_and(is_pattern) {
            let mut i = after;
            while i < self.b.len()
                && !(self.kind[i] == Kind::Code && matches!(self.b[i], b'=' | b';'))
            {
                i += 1;
            }
            if let Some((owner, fields)) = keyword("let ").and_then(|p| p.split_once('{')) {
                // `let Source { time_column: at, .. } = source`
                let last = fields.rsplit(',').next().unwrap_or("").trim();
                let field = last.strip_suffix(':').unwrap_or(name);
                if self.struct_field_is_plain(owner.trim(), field) {
                    return Some(Binding::Plain);
                }
            }
            // A tuple pattern carries its type after the closing bracket.
            let ty = self.text((after, i));
            let ty = ty
                .rsplit_once("): ")
                .map_or(ty, |(_, ty)| ty)
                .trim()
                .trim_start_matches(':')
                .trim();
            if is_plain_type(ty) {
                return Some(Binding::Plain);
            }
            if self.b.get(i) != Some(&b'=') {
                return Some(Binding::Later);
            }
            let conditional = head.contains("if let ") || head.contains("while let ");
            let end = if conditional {
                self.block_start(i + 1)
            } else {
                self.let_end(i + 1)
            };
            return Some(Binding::Value((i + 1, end)));
        }
        if keyword("for ").is_some_and(is_pattern) {
            let rest = self.text((after, self.block_start(after)));
            let at = rest.find(" in ")?;
            // `for (index, item) in items.iter().enumerate()`
            if head.trim_end().ends_with("for (")
                && rest.starts_with(',')
                && rest.trim_end().ends_with(".enumerate()")
            {
                return Some(Binding::Plain);
            }
            return Some(Binding::Value((after + at + 4, after + rest.len())));
        }
        // `|name|`, `|(a, name)|` or a `Some(name) =>` arm with an unknown source.
        let closure = head.rfind('|').is_some_and(|i| {
            head[i + 1..]
                .bytes()
                .all(|c| is_ident(c) || b"(,& ".contains(&c))
                && self
                    .text((after, self.floor((after + 60).min(self.b.len()))))
                    .trim_start()
                    .starts_with(['|', ',', ')', ':'])
                && !head[..i].ends_with('|')
        });
        let rest = self
            .text((after, self.floor((after + 12).min(self.b.len()))))
            .trim_start_matches(')')
            .trim_start();
        let arm = head.trim_end().ends_with('(') && rest.starts_with("=>");
        (closure || arm).then_some(Binding::Unknown)
    }

    fn block_start(&self, from: usize) -> usize {
        let mut i = from;
        while i < self.b.len() {
            if self.kind[i] == Kind::Code {
                match self.b[i] {
                    b'{' => return i,
                    b'(' | b'[' => i = self.matching(i),
                    _ => {}
                }
            }
            i += 1;
        }
        self.b.len()
    }

    /// The end of a `let` value, before any `else { .. }` that leaves the function.
    fn let_end(&self, from: usize) -> usize {
        let end = self.value_end(from);
        let text = self.text((from, end));
        let is_if = text.trim_start().starts_with("if ") || text.trim_start().starts_with("match ");
        match text.rfind(" else {") {
            Some(at) if !is_if && self.matching(from + at + 6) + 1 >= end => from + at,
            _ => end,
        }
    }

    fn value_end(&self, start: usize) -> usize {
        let mut i = start;
        while i < self.b.len() {
            if self.kind[i] == Kind::Code {
                match self.b[i] {
                    b'(' | b'[' | b'{' => i = self.matching(i),
                    b')' | b']' | b'}' | b';' => return i,
                    _ => {}
                }
            }
            i += 1;
        }
        self.b.len()
    }

    fn struct_field_is_plain(&self, owner: &str, field: &str) -> bool {
        let start = self
            .find_code(&format!("struct {owner} {{"), (0, self.b.len()))
            .first()
            .copied();
        let Some(open) = start.map(|at| at + owner.len() + 8) else {
            return false;
        };
        self.split((open + 1, self.matching(open)), b',')
            .into_iter()
            .any(|f| {
                self.text(f)
                    .split_once(": ")
                    .is_some_and(|(n, ty)| n.ends_with(field) && is_plain_type(ty))
            })
    }

    /// A field declared in this file whose every declaration is numeric, or whose every value set
    /// here is fixed text.
    fn field_is_safe(&self, field: &str, depth: usize) -> bool {
        if field.is_empty() || !field.bytes().all(is_ident) {
            return false;
        }
        let whole = (0, self.b.len());
        let mut declared = false;
        let mut plain = true;
        let mut set = 0usize;
        for at in self.words(field, whole) {
            let rest = self.text((at + field.len(), whole.1));
            if at > 0 && self.b[at - 1] == b'.' {
                // `x.field = value` after construction.
                if rest.trim_start().starts_with("= ") {
                    return false;
                }
                continue;
            }
            let Some(value) = rest.strip_prefix(": ") else {
                continue;
            };
            let from = whole.1 - value.len();
            let end = self
                .split((from, self.value_end(from)), b',')
                .first()
                .map_or(from, |s| s.1);
            let line_start = self.src[..at].rfind('\n').map_or(0, |n| n + 1);
            let declares = self.src[line_start..at].trim_start().starts_with("pub")
                || is_type(self.text((from, end)));
            if declares {
                declared = true;
                plain &= is_plain_type(self.text((from, end)));
            } else {
                set += 1;
            }
        }
        if declared && plain {
            return true;
        }
        // `Self { field }` takes a local of the same name.
        let shorthand: Vec<usize> = self
            .find_code("Self {", whole)
            .into_iter()
            .flat_map(|at| self.words(field, (at, self.matching(at + 5))))
            .filter(|&at| {
                self.text((at + field.len(), whole.1))
                    .trim_start()
                    .starts_with([',', '}'])
            })
            .collect();
        declared
            && set == 0
            && !shorthand.is_empty()
            && shorthand
                .iter()
                .all(|&at| self.name_is_safe(field, at, depth + 1))
    }

    /// A private function's parameter, when every call in this file passes a safe value.
    fn callers_are_safe(&self, name: &str, function: Span, depth: usize) -> bool {
        let line_start = self.src[..function.0].rfind('\n').map_or(0, |n| n + 1);
        if self.src[line_start..function.0].contains("pub") {
            return false;
        }
        let head = self.text((function.0 + 3, function.1));
        let fn_name: String = head
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let Some(open) = (function.0..function.1).find(|&i| self.b[i] == b'(') else {
            return false;
        };
        let params = self.split((open + 1, self.matching(open)), b',');
        let Some(index) = params.iter().position(|p| {
            self.text(*p)
                .split_once(':')
                .is_some_and(|(n, _)| n.trim().trim_start_matches("mut ") == name)
        }) else {
            return false;
        };
        let mut calls = 0;
        for at in self.words(&fn_name, (0, self.b.len())) {
            if at == function.0 + 3 {
                continue;
            }
            let call = at + fn_name.len();
            if self.b.get(call) != Some(&b'(') {
                return false;
            }
            let args = self.split_args((call + 1, self.matching(call)));
            if !args.get(index).is_some_and(|a| self.is_safe(*a, depth + 1)) {
                return false;
            }
            calls += 1;
        }
        calls > 0
    }

    /// The same for a parameter of `let build = |name| ..`.
    fn closure_callers_are_safe(&self, name: &str, at: usize, depth: usize) -> bool {
        let Some(function) = self.enclosing_fn(at) else {
            return false;
        };
        let Some(start) = self.find_code("let ", (function.0, at)).last().copied() else {
            return false;
        };
        let Some((closure, params)) = self
            .text((start + 4, self.floor((at + 200).min(function.1))))
            .split_once(" = |")
        else {
            return false;
        };
        let params = params.split('|').next().unwrap_or("");
        let named = |p: &str| p.split(':').next().unwrap_or("").trim() == name;
        let Some(index) = params
            .split(',')
            .position(named)
            .filter(|_| closure.bytes().all(is_ident))
        else {
            return false;
        };
        let calls = self.find_code(&format!("{closure}("), (at, function.1));
        !calls.is_empty()
            && calls.into_iter().all(|c| {
                let open = c + closure.len();
                let args = self.split_args((open + 1, self.matching(open)));
                args.get(index).is_some_and(|a| self.is_safe(*a, depth + 1))
            })
    }

    fn param_is_plain(&self, name: &str, function: Span) -> bool {
        let Some(open) = (function.0..function.1).find(|&i| self.b[i] == b'(') else {
            return false;
        };
        self.split((open + 1, self.matching(open)), b',')
            .into_iter()
            .any(|p| {
                self.text(p).split_once(':').is_some_and(|(n, ty)| {
                    n.trim().trim_start_matches("mut ") == name && is_plain_type(ty.trim())
                })
            })
    }
}

enum Binding {
    Value(Span),
    /// A numeric or `&'static str` annotation settles it.
    Plain,
    /// Declared now, assigned later.
    Later,
    Unknown,
}

/// Names that say the function returns SQL text, by the convention of this codebase.
fn returns_sql_text(name: &str) -> bool {
    name.ends_with("_sql") || name.ends_with("_clause")
}

/// Numbers, `&'static str`, and options, tuples or lists made only of them.
fn is_plain_type(ty: &str) -> bool {
    let ty = ty.replace("&'static str", "i64");
    let mut words = ty
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .peekable();
    words.peek().is_some()
        && words.all(|w| NUMERIC_TYPES.contains(&w) || matches!(w, "Option" | "Vec"))
}

/// Text after `name: ` that reads as a type rather than a value.
fn is_type(text: &str) -> bool {
    is_plain_type(text)
        || matches!(
            text.trim(),
            "String" | "&str" | "Option<String>" | "&'a str" | "Vec<String>"
        )
}

fn is_constant(name: &str) -> bool {
    name.len() > 1
        && name.bytes().any(|c| c.is_ascii_uppercase())
        && name
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

/// SQL structure, not an English sentence that starts with "Select" or "Update".
fn looks_like_sql(literal: &str) -> bool {
    let body = literal
        .trim_start_matches(['r', '#', '"'])
        .trim_start_matches(|c: char| c.is_whitespace() || c == '\\');
    let first: String = body.chars().take_while(char::is_ascii_alphabetic).collect();
    let uniform = first.chars().all(|c| c.is_ascii_uppercase())
        || first.chars().all(|c| c.is_ascii_lowercase());
    if !uniform {
        return false;
    }
    let words: Vec<String> = body
        .split_whitespace()
        .map(|w| {
            w.trim_matches(['\\', '(', ')', ',', '"', ';'])
                .to_ascii_uppercase()
        })
        .collect();
    let has = |w: &str| words.iter().any(|x| x == w);
    match first.to_ascii_uppercase().as_str() {
        "SELECT" => has("FROM") || has("WHERE") || words.get(1).is_some_and(|w| w.contains('(')),
        "INSERT" => has("INTO"),
        "UPDATE" => has("SET"),
        "DELETE" => has("FROM"),
        "WITH" => has("AS") && has("SELECT"),
        _ => false,
    }
}

/// The contents of each `{..}` in a format string, skipping `{{` and `}}`.
fn placeholders(literal: &str) -> Vec<&str> {
    let b = literal.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            if b.get(i + 1) == Some(&b'{') {
                i += 2;
                continue;
            }
            let Some(end) = literal[i..].find('}') else {
                break;
            };
            out.push(&literal[i + 1..i + end]);
            i += end;
        }
        i += 1;
    }
    out
}

fn classify(b: &[u8]) -> Vec<Kind> {
    let mut kind = vec![Kind::Code; b.len()];
    let mut i = 0;
    while i < b.len() {
        let start = i;
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                kind[start..i].fill(Kind::Comment);
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut depth = 1;
                i += 2;
                while i < b.len() && depth > 0 {
                    if b[i..].starts_with(b"/*") {
                        depth += 1;
                        i += 2;
                    } else if b[i..].starts_with(b"*/") {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                i = i.min(b.len());
                kind[start..i].fill(Kind::Comment);
            }
            b'r' if (i == 0 || !is_ident(b[i - 1]) || b[i - 1] == b'b')
                && raw_string_hashes(&b[i..]).is_some() =>
            {
                let hashes = raw_string_hashes(&b[i..]).unwrap_or(0);
                i += hashes + 2;
                while i < b.len()
                    && !(b[i] == b'"'
                        && b[i + 1..]
                            .iter()
                            .take(hashes)
                            .filter(|c| **c == b'#')
                            .count()
                            == hashes)
                {
                    i += 1;
                }
                i = (i + 1 + hashes).min(b.len());
                kind[start..i].fill(Kind::Str);
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                kind[start..i].fill(Kind::Str);
            }
            // A character literal, not a lifetime.
            b'\'' => {
                let escaped = b.get(i + 1) == Some(&b'\\');
                let close = (i + 2..(i + 12).min(b.len()))
                    .find(|&j| b[j] == b'\'' && !(escaped && j == i + 2));
                let one_char = close.is_some_and(|j| {
                    escaped
                        || std::str::from_utf8(&b[i + 1..j]).is_ok_and(|s| s.chars().count() == 1)
                });
                if let (Some(close), true) = (close, one_char) {
                    i = close + 1;
                    kind[start..i].fill(Kind::Str);
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    kind
}

/// The number of `#` in `r##"`, when `b` starts a raw string.
fn raw_string_hashes(b: &[u8]) -> Option<usize> {
    let hashes = b.get(1..)?.iter().take_while(|c| **c == b'#').count();
    (b.get(1 + hashes) == Some(&b'"')).then_some(hashes)
}
