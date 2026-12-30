// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Decides whether an `innerHTML`/`outerHTML` assignment can receive unescaped data.
//!
//! The line rule only sees that a sink exists. This module reads the assigned expression across
//! lines, follows names to their definitions in the same file, and reports the first part that is
//! neither fixed text nor escaped. Anything it cannot prove stays a finding.

/// Functions that return text safe to place in HTML. A definition in the same file must really
/// escape, see [`JsFile::is_escaper`].
const ESCAPERS: &[&str] = &[
    "esc",
    "escd",
    "esct",
    "esctip",
    "eschtml",
    "escattr",
    "escxml",
    "escapehtml",
    "escapexml",
    "escapeattr",
    "escapeattribute",
    "escapeattrvalue",
    "escapeforhtml",
    "escapeshellhtml",
    "sanitizehtml",
    "xmltext",
];
/// Calls whose result is a number, a date or another value without HTML characters.
const INERT_CALLS: &[&str] = &[
    "Number",
    "parseInt",
    "parseFloat",
    "Boolean",
    "toFixed",
    "indexOf",
    "charCodeAt",
    "getTime",
    "getFullYear",
    "getMonth",
    "getDate",
    "getHours",
    "getMinutes",
    "getSeconds",
    "toISOString",
    "includes",
    "startsWith",
    "endsWith",
    "some",
    "every",
    "isArray",
    "isFinite",
    "isNaN",
    "has",
];
/// Methods that keep the safety of the value they are called on.
const PASS_THROUGH: &[&str] = &[
    "toString",
    "toLocaleString",
    "trim",
    "toUpperCase",
    "toLowerCase",
    "slice",
    "substring",
    "filter",
    "sort",
    "reverse",
    "flat",
    "values",
    "at",
    "repeat",
    "split",
    "toLocaleDateString",
    "toLocaleTimeString",
];
const NO_RETURN: &str = "function without a return value";
const MAX_DEPTH: usize = 40;
const MAX_STEPS: usize = 20_000;

/// How far a value can be trusted, from best to worst.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    /// Fixed text or a number: safe anywhere.
    Inert,
    /// Escaped JSON: safe in HTML and inside an inline event handler.
    EscapedJson,
    /// HTML-escaped: safe in text and quoted attributes, not in an inline event handler.
    Escaped,
    /// Not proven safe; carries the expression to report.
    Unsafe(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Code,
    Str,
    Template,
    Comment,
    Regex,
}

type Span = (usize, usize);

struct Scope {
    body: Span,
    params: Option<Span>,
}

pub(super) struct JsFile<'a> {
    src: &'a str,
    b: &'a [u8],
    kind: Vec<Kind>,
    /// For each opening bracket, the matching closing one (or the end of the file).
    close: std::collections::BTreeMap<usize, usize>,
    scopes: Vec<Scope>,
    steps: std::cell::Cell<usize>,
}

struct Eval {
    depth: usize,
    /// Parameters whose argument is known: (function body start, name, level).
    bound: Vec<(usize, String, Level)>,
    /// Names being resolved, so `html += x` does not recurse forever.
    active: Vec<(usize, String)>,
}

/// Names that say a function returns finished HTML, by the convention of this codebase.
fn returns_html(name: &str) -> bool {
    ["Html", "HTML", "Svg", "SVG", "Markup"]
        .iter()
        .any(|s| name.ends_with(s))
        && !["parse", "from", "read", "set"]
            .iter()
            .any(|s| name.starts_with(s))
}

/// `ICONS`, `PANEL_DOMAIN_MAP`: upper-case names of fixed tables.
fn is_constant(name: &str) -> bool {
    name.len() > 2
        && name
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

impl<'a> JsFile<'a> {
    pub(super) fn new(src: &'a str) -> Self {
        let b = src.as_bytes();
        let kind = classify(b);
        let mut close = std::collections::BTreeMap::new();
        let mut stack: Vec<usize> = Vec::new();
        for (i, c) in b.iter().enumerate() {
            if kind[i] != Kind::Code {
                continue;
            }
            match c {
                b'(' | b'[' | b'{' => stack.push(i),
                b')' | b']' | b'}' => {
                    let want = match c {
                        b')' => b'(',
                        b']' => b'[',
                        _ => b'{',
                    };
                    if let Some(at) = stack.iter().rposition(|&o| b[o] == want) {
                        close.insert(stack[at], i);
                        stack.truncate(at);
                    }
                }
                _ => {}
            }
        }
        for open in stack {
            close.insert(open, b.len());
        }
        let mut file = Self {
            src,
            b,
            kind,
            close,
            scopes: Vec::new(),
            steps: std::cell::Cell::new(0),
        };
        file.scopes = file.find_scopes();
        file
    }

    /// Returns the first unsafe expression assigned to an HTML sink in `line`, if any.
    /// `line` is a byte range of the source.
    pub(super) fn unsafe_html_assignment(&self, line: Span) -> Option<String> {
        self.steps.set(0);
        for sink in [".innerHTML", ".outerHTML"] {
            let mut from = line.0;
            while let Some(at) = self.src.get(from..line.1).and_then(|s| s.find(sink)) {
                let start = from + at;
                from = start + sink.len();
                if self.kind[start] != Kind::Code {
                    continue;
                }
                let Some(rhs) = self.assigned_value(from) else {
                    continue;
                };
                let mut ev = Eval {
                    depth: 0,
                    bound: Vec::new(),
                    active: Vec::new(),
                };
                if let Level::Unsafe(why) = self.eval((rhs, self.expr_end(rhs)), &mut ev) {
                    return Some(why);
                }
            }
        }
        None
    }

    /// A `*Html`, `*Svg` or `*Markup` helper defined in `line` that inserts unescaped data. Other
    /// files trust these names, so the helper itself has to hold.
    pub(super) fn unsafe_html_helper(&self, line: Span) -> Option<String> {
        self.steps.set(0);
        self.names_in(line)
            .into_iter()
            .filter(|n| returns_html(n) && !self.is_escaper(n))
            .find_map(|name| {
                let (_, body) = self.function_named(&name)?;
                let declared = self.words(&name, line).into_iter().any(|at| {
                    let before = self.trim((line.0, at));
                    let after = self.skip_ws(at + name.len(), self.b.len());
                    self.text(before).ends_with("function")
                        || (["const", "let", "var"]
                            .iter()
                            .any(|k| self.text(before).ends_with(k))
                            && self.b.get(after) == Some(&b'='))
                });
                let mut ev = Eval {
                    depth: 0,
                    bound: Vec::new(),
                    active: vec![(body.0, name.clone())],
                };
                match declared.then(|| self.eval_body(body, &mut ev)) {
                    // A render function that writes to the page itself has nothing to return.
                    // One that returns an element builds no HTML text.
                    Some(Level::Unsafe(why))
                        if why != NO_RETURN && !why.starts_with("document.createElement") =>
                    {
                        Some(format!("{name}() -> {why}"))
                    }
                    _ => None,
                }
            })
    }

    /// Start of the value when `at` is followed by `=` or `+=`, but not by a comparison.
    fn assigned_value(&self, at: usize) -> Option<usize> {
        let mut i = self.skip_ws(at, self.b.len());
        if self.b.get(i) == Some(&b'+') {
            i += 1;
        }
        (self.b.get(i) == Some(&b'=') && !matches!(self.b.get(i + 1), Some(b'=' | b'>')))
            .then(|| self.skip_ws(i + 1, self.b.len()))
    }

    fn skip_ws(&self, mut i: usize, end: usize) -> usize {
        while i < end && (self.b[i].is_ascii_whitespace() || self.kind[i] == Kind::Comment) {
            i += 1;
        }
        i
    }

    fn trim(&self, (s, mut e): Span) -> Span {
        let s = self.skip_ws(s, e);
        while e > s && (self.b[e - 1].is_ascii_whitespace() || self.kind[e - 1] == Kind::Comment) {
            e -= 1;
        }
        (s, e)
    }

    fn text(&self, (s, e): Span) -> &'a str {
        self.src.get(s..e).unwrap_or("")
    }

    fn unsafe_at(&self, span: Span) -> Level {
        let one_line = self
            .text(self.trim(span))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        Level::Unsafe(one_line.chars().take(60).collect())
    }

    fn expr_end(&self, start: usize) -> usize {
        let mut i = start;
        while i < self.b.len() {
            if self.kind[i] == Kind::Code {
                match self.b[i] {
                    b'(' | b'[' | b'{' => {
                        i = self.close.get(&i).copied().unwrap_or(self.b.len());
                        if i >= self.b.len() {
                            return self.b.len();
                        }
                    }
                    b')' | b']' | b'}' | b';' | b',' => return i,
                    b'\n' if self.statement_ends(start, i) => return i,
                    _ => {}
                }
            }
            i += 1;
        }
        i
    }

    fn statement_ends(&self, start: usize, newline: usize) -> bool {
        let before = self.trim((start, newline));
        if before.0 == before.1 {
            return false;
        }
        let last = self.b[before.1 - 1];
        let open = self.kind[before.1 - 1] == Kind::Code && b"=+-*/%?:&|<>!.(".contains(&last);
        let next = self.skip_ws(newline, self.b.len());
        let goes_on = self
            .b
            .get(next)
            .is_some_and(|c| (b"+-*/%?:.&|=<>)],".contains(c)) && self.kind[next] == Kind::Code);
        !open && !goes_on
    }

    /// Offsets in `span` that are outside every bracket, in order.
    fn top_level(&self, (s, e): Span) -> Vec<usize> {
        let mut out = Vec::new();
        let mut i = s;
        while i < e {
            if self.kind[i] == Kind::Code {
                if matches!(self.b[i], b'(' | b'[' | b'{') {
                    out.push(i);
                    i = self.close.get(&i).copied().unwrap_or(e).max(i);
                    if i < e {
                        out.push(i);
                    }
                } else {
                    out.push(i);
                }
            }
            i += 1;
        }
        out
    }

    fn is_op(&self, i: usize, op: &str) -> bool {
        self.b[i..].starts_with(op.as_bytes())
    }

    fn split(&self, span: Span, sep: u8) -> Vec<Span> {
        let mut out = Vec::new();
        let mut from = span.0;
        for i in self.top_level(span) {
            if self.b[i] == sep {
                out.push((from, i));
                from = i + 1;
            }
        }
        out.push((from, span.1));
        out.into_iter()
            .map(|p| self.trim(p))
            .filter(|p| p.0 < p.1)
            .collect()
    }

    fn join(&self, spans: &[Span], ev: &mut Eval) -> Level {
        let mut worst = Level::Inert;
        for span in spans {
            worst = worst.max(self.eval(*span, ev));
            if matches!(worst, Level::Unsafe(_)) {
                break;
            }
        }
        worst
    }

    fn eval(&self, span: Span, ev: &mut Eval) -> Level {
        let span = self.trim(span);
        if span.0 >= span.1 {
            return Level::Inert;
        }
        self.steps.set(self.steps.get() + 1);
        if ev.depth >= MAX_DEPTH || self.steps.get() > MAX_STEPS {
            return self.unsafe_at(span);
        }
        ev.depth += 1;
        let level = self.eval_inner(span, ev);
        ev.depth -= 1;
        level
    }

    fn eval_inner(&self, span: Span, ev: &mut Eval) -> Level {
        let (s, e) = span;
        let top = self.top_level(span);
        // `a ? b : c`: only the results matter, not the condition.
        if let Some(&q) = top.iter().find(|&&i| {
            self.b[i] == b'?'
                && !matches!(self.b.get(i + 1), Some(b'.' | b'?'))
                && (i == 0 || self.b[i - 1] != b'?')
        }) {
            let mut nested = 0usize;
            for &i in top.iter().filter(|&&i| i > q) {
                match self.b[i] {
                    b'?' if !matches!(self.b.get(i + 1), Some(b'.' | b'?'))
                        && self.b[i - 1] != b'?' =>
                    {
                        nested += 1
                    }
                    b':' if nested == 0 => return self.join(&[(q + 1, i), (i + 1, e)], ev),
                    b':' => nested -= 1,
                    _ => {}
                }
            }
            return self.unsafe_at(span);
        }
        for op in ["||", "??"] {
            if let Some(&i) = top.iter().find(|&&i| self.is_op(i, op)) {
                return self.join(&[(s, i), (i + 2, e)], ev);
            }
        }
        // `a && b` is `b`, or a falsy value that prints as a harmless word.
        if let Some(&i) = top.iter().rfind(|&&i| self.is_op(i, "&&") && i + 2 < e) {
            return self.eval((i + 2, e), ev);
        }
        if top.iter().any(|&i| {
            ["===", "!==", "==", "!=", ">=", "<=", " > ", " < "]
                .iter()
                .any(|op| self.is_op(i, op))
        }) {
            return Level::Inert;
        }
        if self.b[s] == b'!' {
            return Level::Inert;
        }
        let plus: Vec<usize> = top
            .iter()
            .copied()
            .filter(|&i| {
                self.b[i] == b'+'
                    && i > s
                    && self.b[i - 1] != b'+'
                    && self.b.get(i + 1) != Some(&b'+')
            })
            .collect();
        if !plus.is_empty() {
            let mut parts = Vec::new();
            let mut from = s;
            for i in plus {
                parts.push((from, i));
                from = i + 1;
            }
            parts.push((from, e));
            return self.eval_concat(&parts, ev);
        }
        // `-value` is a number whatever `value` holds.
        if self.b[s] == b'-' {
            return Level::Inert;
        }
        // Arithmetic yields a number.
        if top.iter().any(|&i| {
            i > s
                && [" - ", " * ", " / ", " % "]
                    .iter()
                    .any(|op| self.is_op(i, op))
        }) {
            return Level::Inert;
        }
        self.eval_postfix(span, ev)
    }

    /// Joins `'<a title="' + x + '">'`, tracking which HTML position each part lands in.
    fn eval_concat(&self, parts: &[Span], ev: &mut Eval) -> Level {
        let mut worst = Level::Inert;
        let mut html = String::new();
        for part in parts {
            let part = self.trim(*part);
            if part.0 < part.1 && self.kind[part.0] == Kind::Str {
                html.push_str(self.text(part).trim_matches(['"', '\'']));
                continue;
            }
            let level = self.eval(part, ev);
            worst = worst.max(self.in_context(level, &html, part));
            if matches!(worst, Level::Unsafe(_)) {
                return worst;
            }
            html.push('x');
        }
        worst
    }

    /// HTML escaping does not protect code: the browser decodes an `onclick` value before running it.
    fn in_context(&self, level: Level, html_before: &str, span: Span) -> Level {
        if level == Level::Escaped && inside_event_handler(html_before) {
            return match self.unsafe_at(span) {
                Level::Unsafe(e) => Level::Unsafe(format!("inline event handler: {e}")),
                other => other,
            };
        }
        level
    }

    fn eval_template(&self, (s, e): Span, ev: &mut Eval) -> Level {
        let mut worst = Level::Inert;
        let mut html = String::new();
        let mut i = s + 1;
        let mut text_from = i;
        while i < e {
            if self.kind[i] == Kind::Code && self.b[i] == b'{' {
                html.push_str(self.text((text_from, i - 1)));
                let end = self.close.get(&i).copied().unwrap_or(e).min(e);
                let hole = (i + 1, end);
                let level = self.eval(hole, ev);
                worst = worst.max(self.in_context(level, &html, hole));
                if matches!(worst, Level::Unsafe(_)) {
                    return worst;
                }
                html.push('x');
                i = end + 1;
                text_from = i;
                continue;
            }
            i += 1;
        }
        worst
    }

    fn eval_postfix(&self, span: Span, ev: &mut Eval) -> Level {
        let (s, e) = span;
        let first = self.b[s];
        // A whole string, template, number, group, array or object.
        match self.kind[s] {
            Kind::Str => {
                let end = (s..e).find(|&i| self.kind[i] != Kind::Str).unwrap_or(e);
                return if end == e {
                    Level::Inert
                } else {
                    self.eval_chain(span, end, Level::Inert, ev)
                };
            }
            Kind::Template => {
                let end = self.template_end(s, e);
                let level = self.eval_template((s, end), ev);
                return if end >= e {
                    level
                } else {
                    self.eval_chain(span, end, level, ev)
                };
            }
            Kind::Regex | Kind::Comment => return self.unsafe_at(span),
            Kind::Code => {}
        }
        // JSX: React escapes the values, and the result is an element. `<T>value` does not end in `>`.
        if first == b'<' && self.b[e - 1] == b'>' {
            return Level::Inert;
        }
        if first.is_ascii_digit()
            || (first == b'-' && self.b.get(s + 1).is_some_and(u8::is_ascii_digit))
        {
            return Level::Inert;
        }
        if matches!(first, b'(' | b'[' | b'{') {
            let end = self.close.get(&s).copied().unwrap_or(e).min(e);
            let inner = (s + 1, end);
            let level = match first {
                b'(' => self.eval(inner, ev),
                b'[' => self.join(&self.split(inner, b','), ev),
                _ => self.eval_object(inner, ev),
            };
            return if end + 1 >= e {
                level
            } else {
                self.eval_chain(span, end + 1, level, ev)
            };
        }
        let mut end = s;
        while end < e && is_ident(self.b[end]) {
            end += 1;
        }
        let name = self.text((s, end));
        match name {
            "" => return self.unsafe_at(span),
            "true" | "false" | "null" | "undefined" | "typeof" | "void" => return Level::Inert,
            "await" | "yield" | "async" => return self.unsafe_at(span),
            "new" => {
                // Dates print without HTML characters; other objects are unknown.
                let rest = self.trim((end, e));
                return if self.text(rest).starts_with("Date(") {
                    Level::Inert
                } else {
                    self.unsafe_at(span)
                };
            }
            _ => {}
        }
        // Follow the name only when the chain does not already settle the answer.
        self.eval_named(span, name, end, ev)
    }

    fn template_end(&self, s: usize, e: usize) -> usize {
        let mut i = s + 1;
        while i < e {
            if self.kind[i] == Kind::Code && self.b[i] == b'{' {
                i = self.close.get(&i).copied().unwrap_or(e);
            } else if self.kind[i] == Kind::Template && self.b[i] == b'`' && !self.escaped(i) {
                return i + 1;
            }
            i += 1;
        }
        e
    }

    fn escaped(&self, i: usize) -> bool {
        self.b[..i]
            .iter()
            .rev()
            .take_while(|&&c| c == b'\\')
            .count()
            % 2
            == 1
    }

    fn eval_object(&self, inner: Span, ev: &mut Eval) -> Level {
        let mut worst = Level::Inert;
        for entry in self.split(inner, b',') {
            let colon = self
                .top_level(entry)
                .into_iter()
                .find(|&i| self.b[i] == b':');
            let value = colon.map_or(entry, |c| (c + 1, entry.1));
            worst = worst.max(self.eval(value, ev));
        }
        worst
    }

    /// Splits `.name`, `[index]` and `(args)` steps after `from`.
    fn steps_of(&self, span: Span, from: usize) -> Option<Vec<(String, Option<Span>)>> {
        let mut out: Vec<(String, Option<Span>)> = Vec::new();
        let mut i = from;
        while i < span.1 {
            i = self.skip_ws(i, span.1);
            if i >= span.1 {
                break;
            }
            match self.b[i] {
                b'?' if self.b.get(i + 1) == Some(&b'.') => {
                    i += 1;
                    if matches!(self.b.get(i + 1), Some(b'(' | b'[')) {
                        i += 1;
                    }
                }
                b'.' => {
                    let start = self.skip_ws(i + 1, span.1);
                    let mut end = start;
                    while end < span.1 && is_ident(self.b[end]) {
                        end += 1;
                    }
                    if end == start {
                        return None;
                    }
                    out.push((self.text((start, end)).to_string(), None));
                    i = end;
                }
                b'[' => {
                    let end = self.close.get(&i).copied()?;
                    out.push((String::from("[]"), None));
                    i = end + 1;
                }
                b'(' => {
                    let end = self.close.get(&i).copied()?;
                    match out.last_mut() {
                        Some(last) if last.1.is_none() => last.1 = Some((i + 1, end)),
                        _ => out.push((String::from("()"), Some((i + 1, end)))),
                    }
                    i = end + 1;
                }
                _ => return None,
            }
        }
        Some(out)
    }

    fn eval_named(&self, span: Span, name: &str, after: usize, ev: &mut Eval) -> Level {
        let next = self.skip_ws(after, span.1);
        if self.is_op(next.min(self.b.len()), "=>") {
            return self.unsafe_at(span);
        }
        let called = next < span.1 && self.b[next] == b'(';
        if called {
            let close = self.close.get(&next).copied().unwrap_or(span.1);
            let args = self.split((next + 1, close), b',');
            let level = self.eval_call(span, name, &args, ev);
            return if close + 1 >= span.1 {
                level
            } else {
                self.eval_chain(span, close + 1, level, ev)
            };
        }
        if after >= span.1 {
            return self.resolve(name, span, ev);
        }
        let Some(steps) = self.steps_of(span, after) else {
            return self.unsafe_at(span);
        };
        // `Fdai.esc(x)`, `Math.round(x)`, `el.innerHTML`: decided without knowing the object.
        if let Some(at) = steps
            .iter()
            .rposition(|(n, args)| args.is_some() && self.is_escaper(n))
        {
            if steps[at + 1..]
                .iter()
                .all(|(n, _)| PASS_THROUGH.contains(&n.as_str()))
            {
                return self.escaped_level(steps[at].1);
            }
        }
        if let Some((n, Some(args))) = steps.last() {
            // `window.fdaiV1I18n.t(ko, en)` returns one of its arguments.
            if n == "t" && self.text(span).contains("I18n.t(") {
                return self.join(&self.split(*args, b','), ev);
            }
        }
        if name == "Math" || name == "Date" {
            return Level::Inert;
        }
        if let Some((last, args)) = steps.last() {
            if args.is_none() && last == "innerHTML" {
                return Level::Escaped;
            }
        }
        if name == "DOMPurify" && steps.first().is_some_and(|(n, _)| n == "sanitize") {
            return Level::Escaped;
        }
        if name == "Object" {
            if let Some((method, Some(args))) = steps.first() {
                if matches!(method.as_str(), "values" | "entries" | "keys") {
                    let base = self.eval(*args, ev);
                    return self.apply_steps(span, &steps[1..], base, ev);
                }
            }
            return self.unsafe_at(span);
        }
        let settled = steps.iter().any(|(n, args)| {
            matches!(n.as_str(), "length" | "size")
                || n == "map"
                || (args.is_some() && INERT_CALLS.contains(&n.as_str()))
        });
        let base = match self.resolve(name, (span.0, after), ev) {
            Level::Unsafe(_) if !settled => return self.unsafe_at(span),
            level => level,
        };
        self.apply_steps(span, &steps, base, ev)
    }

    fn eval_chain(&self, span: Span, from: usize, base: Level, ev: &mut Eval) -> Level {
        match self.steps_of(span, from) {
            Some(steps) => self.apply_steps(span, &steps, base, ev),
            None => self.unsafe_at(span),
        }
    }

    fn apply_steps(
        &self,
        span: Span,
        steps: &[(String, Option<Span>)],
        base: Level,
        ev: &mut Eval,
    ) -> Level {
        let mut level = base;
        for (name, args) in steps {
            let args_split = args.map(|a| self.split(a, b',')).unwrap_or_default();
            level = match (name.as_str(), args.is_some()) {
                ("length" | "size", false) => Level::Inert,
                (n, true) if INERT_CALLS.contains(&n) => Level::Inert,
                ("map" | "flatMap", true) => match args_split.first() {
                    Some(callback) => self.eval_callback(*callback, level, ev),
                    None => self.unsafe_at(span),
                },
                ("join" | "concat" | "padStart" | "padEnd", true) => {
                    level.max(self.join(&args_split, ev))
                }
                ("replace" | "replaceAll", true) => level.max(self.eval_replace(&args_split, ev)),
                (n, true) if PASS_THROUGH.contains(&n) => level,
                // A property of a value whose every part is known.
                (_, false) => level,
                _ => return self.unsafe_at(span),
            };
        }
        match level {
            Level::Unsafe(e) if e.is_empty() => self.unsafe_at(span),
            other => other,
        }
    }

    /// `esc(x).replace(/\n/g, '<br>')` stays safe; undoing the escaping or building a link does not.
    fn eval_replace(&self, args: &[Span], ev: &mut Eval) -> Level {
        let [pattern, with] = args else {
            return Level::Unsafe(String::new());
        };
        let with_text = self.text(*with).to_ascii_lowercase();
        if self.text(*pattern).contains('&')
            || ["href=", "src=", " on", "style="]
                .iter()
                .any(|a| with_text.contains(a) && with_text.contains('$'))
        {
            return self.unsafe_at(*with);
        }
        self.eval(*with, ev)
    }

    fn escaped_level(&self, args: Option<Span>) -> Level {
        let text = args.map(|a| self.text(self.trim(a))).unwrap_or("");
        if text.starts_with("JSON.stringify(") {
            Level::EscapedJson
        } else {
            Level::Escaped
        }
    }

    fn eval_call(&self, span: Span, name: &str, args: &[Span], ev: &mut Eval) -> Level {
        if self.is_escaper(name) {
            return self.escaped_level(args.first().copied());
        }
        if INERT_CALLS.contains(&name) {
            return Level::Inert;
        }
        match name {
            "encodeURIComponent" | "encodeURI" => return Level::Escaped,
            "String" => return self.join(args, ev),
            _ => {}
        }
        let Some((params, body)) = self.function_named(name) else {
            return match name {
                // The interface translation returns one of its arguments.
                "tUi" => self.join(args, ev),
                // Checked where it is defined, see `unsafe_html_helper`.
                _ if returns_html(name) => Level::Escaped,
                _ => self.unsafe_at(span),
            };
        };
        if ev.active.iter().any(|(at, n)| *at == body.0 && n == name) {
            return Level::Inert;
        }
        let bound_before = ev.bound.len();
        for (i, param) in self.split(params, b',').into_iter().enumerate() {
            let ident: String = self
                .text(param)
                .chars()
                .take_while(|c| c.is_ascii() && is_ident(*c as u8))
                .collect();
            if !ident.is_empty() {
                let level = args.get(i).map_or(Level::Inert, |a| self.eval(*a, ev));
                ev.bound.push((body.0, ident, level));
            }
        }
        ev.active.push((body.0, name.to_string()));
        let level = self.eval_body(body, ev);
        ev.active.pop();
        ev.bound.truncate(bound_before);
        level
    }

    fn eval_callback(&self, callback: Span, item: Level, ev: &mut Eval) -> Level {
        let Some(scope) = self.scopes.iter().find(|sc| {
            sc.params
                .is_some_and(|p| p.0 >= callback.0 && p.1 <= callback.1)
                && self.trim(sc.body).1 <= callback.1
        }) else {
            // `.map(esc)` or `.map(renderRow)`.
            let name = self.text(callback);
            if name.bytes().all(is_ident) {
                if self.is_escaper(name) {
                    return Level::Escaped;
                }
                if let Some((_, body)) = self.function_named(name) {
                    return self.eval_body(body, ev);
                }
            }
            return self.unsafe_at(callback);
        };
        let before = ev.bound.len();
        if !matches!(item, Level::Unsafe(_)) {
            for name in self.names_in(scope.params.unwrap_or((0, 0))) {
                ev.bound.push((scope.body.0, name, item.clone()));
            }
        }
        let level = self.eval_body(scope.body, ev);
        ev.bound.truncate(before);
        level
    }

    /// Joins every `return` of a block body, or evaluates an expression body.
    fn eval_body(&self, body: Span, ev: &mut Eval) -> Level {
        if self.b.get(body.0) != Some(&b'{') {
            return self.eval(body, ev);
        }
        let mut worst = Level::Inert;
        let mut found = false;
        for at in self.words("return", body) {
            let inner_fn = self.scopes.iter().any(|sc| {
                sc.params.is_some() && sc.body.0 > body.0 && sc.body.0 <= at && at < sc.body.1
            });
            if inner_fn {
                continue;
            }
            found = true;
            let start = at + "return".len();
            worst = worst.max(self.eval((start, self.expr_end(start)), ev));
        }
        if found {
            worst
        } else {
            Level::Unsafe(String::from(NO_RETURN))
        }
    }

    fn words(&self, word: &str, (s, e): Span) -> Vec<usize> {
        let mut out = Vec::new();
        let mut from = s;
        while let Some(rel) = self.src.get(from..e).and_then(|t| t.find(word)) {
            let at = from + rel;
            from = at + word.len();
            let left = at == 0 || !(is_ident(self.b[at - 1]) || self.b[at - 1] == b'.');
            let right = self.b.get(from).is_none_or(|c| !is_ident(*c));
            if left && right && self.kind[at] == Kind::Code {
                out.push(at);
            }
        }
        out
    }

    fn names_in(&self, span: Span) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = span.0;
        while i < span.1 {
            if self.kind[i] == Kind::Code && is_ident(self.b[i]) && !self.b[i].is_ascii_digit() {
                let start = i;
                while i < span.1 && is_ident(self.b[i]) {
                    i += 1;
                }
                out.push(self.text((start, i)).to_string());
            } else {
                i += 1;
            }
        }
        out
    }

    /// A known escaper name counts only if its definition here, when there is one, escapes.
    fn is_escaper(&self, name: &str) -> bool {
        if !ESCAPERS.contains(&name.to_ascii_lowercase().as_str()) {
            return false;
        }
        let Some((_, body)) = self.function_named(name) else {
            return true;
        };
        let text = self.text(body);
        text.contains("&lt;")
            || text.contains("&#60;")
            || (text.contains("textContent") && text.contains("innerHTML"))
            || self
                .names_in(body)
                .iter()
                .any(|n| n != name && ESCAPERS.contains(&n.to_ascii_lowercase().as_str()))
    }

    /// Finds `function name(..) {..}`, `name = (..) => ..` or `name = function (..) {..}`.
    fn function_named(&self, name: &str) -> Option<(Span, Span)> {
        for at in self.words(name, (0, self.b.len())) {
            let after = self.skip_ws(at + name.len(), self.b.len());
            let before = self.trim((0, at));
            let declared = self.text((before.1.saturating_sub(8), before.1)) == "function";
            let from = if declared {
                after
            } else if self.b.get(after) == Some(&b'=')
                && !matches!(self.b.get(after + 1), Some(b'=' | b'>'))
            {
                self.skip_ws(after + 1, self.b.len())
            } else {
                continue;
            };
            let end = if declared {
                self.b.len()
            } else {
                self.expr_end(from)
            };
            let scope = self.scopes.iter().find(|sc| {
                // `name = rows.map((r) => ..)` holds a value, not a function.
                sc.params.is_some_and(|p| {
                    let head = if p.0 >= from {
                        self.text((from, p.0))
                    } else {
                        "."
                    };
                    !head.contains(['.', ';', '{', '}', '=', '\'', '"', '`']) && head.len() <= 80
                }) && sc.body.1 <= end + 1
            });
            if let Some(scope) = scope {
                return Some((scope.params.unwrap_or((0, 0)), scope.body));
            }
        }
        None
    }

    /// Follows a name through the enclosing scopes to its definitions.
    fn resolve(&self, name: &str, at: Span, ev: &mut Eval) -> Level {
        if ["true", "false", "null", "undefined"].contains(&name) {
            return Level::Inert;
        }
        let mut enclosing: Vec<&Scope> = self
            .scopes
            .iter()
            .filter(|sc| sc.body.0 <= at.0 && at.0 < sc.body.1)
            .collect();
        enclosing.sort_by_key(|sc| sc.body.1 - sc.body.0);
        let whole = Scope {
            body: (0, self.b.len()),
            params: None,
        };
        enclosing.push(&whole);
        for scope in enclosing {
            if let Some((_, _, level)) = ev
                .bound
                .iter()
                .rev()
                .find(|(body, n, _)| *body == scope.body.0 && n == name)
            {
                return level.clone();
            }
            if let Some(params) = scope.params {
                let list = self.split(params, b',');
                if self.names_in(params).iter().any(|n| n == name) {
                    let index = list.len() > 1
                        && self.text(list[1]) == name
                        && self.is_iteration_callback(params);
                    return if index {
                        Level::Inert
                    } else {
                        self.unsafe_at(at)
                    };
                }
            }
            let declared: Vec<usize> = self
                .words(name, scope.body)
                .into_iter()
                .filter(|&w| self.directly_in(w, scope) && self.is_declaration(w))
                .collect();
            if declared.is_empty() {
                continue;
            }
            let key = (scope.body.0, name.to_string());
            if ev.active.contains(&key) {
                return Level::Inert;
            }
            ev.active.push(key);
            let level = self.definitions(name, &declared, scope.body, at, ev);
            ev.active.pop();
            return level;
        }
        // Constant tables such as `ICONS` ship with the page and can live in another script.
        if is_constant(name) {
            Level::Inert
        } else {
            self.unsafe_at(at)
        }
    }

    fn is_iteration_callback(&self, params: Span) -> bool {
        let head = self.text(self.trim((params.0.saturating_sub(120), params.0)));
        let head = head
            .trim_end_matches('(')
            .trim_end()
            .trim_end_matches("function")
            .trim_end();
        [".map", ".forEach", ".flatMap", ".filter", ".map(async"]
            .iter()
            .any(|m| head.trim_end_matches('(').ends_with(m))
    }

    /// True when no scope nested inside `scope` also contains `at`.
    fn directly_in(&self, at: usize, scope: &Scope) -> bool {
        !self.scopes.iter().any(|sc| {
            sc.body.0 > scope.body.0
                && sc.body.1 <= scope.body.1
                && sc.body.0 <= at
                && at < sc.body.1
        })
    }

    fn is_declaration(&self, at: usize) -> bool {
        // Walk back over `a = 1, b = 2` and destructuring to the keyword that starts the statement.
        let line_start = self.b[..at]
            .iter()
            .rposition(|&c| matches!(c, b';' | b'\n'))
            .map_or(0, |i| i + 1);
        let head = self.text((line_start, at));
        let keyword = ["const ", "let ", "var "]
            .iter()
            .filter_map(|k| head.rfind(k).map(|p| p + k.len()))
            .max();
        let Some(from) = keyword else { return false };
        let between = &head[from..];
        between.trim().is_empty()
            || (between.trim_start().starts_with(['{', '[']) && !between.contains('='))
            || between.trim_end().ends_with(',') && !between.contains(['(', '{', '['])
    }

    fn definitions(
        &self,
        name: &str,
        declared: &[usize],
        scope: Span,
        at: Span,
        ev: &mut Eval,
    ) -> Level {
        let mut worst = Level::Inert;
        let mut known = false;
        for word in self.words(name, scope) {
            let after = self.skip_ws(word + name.len(), scope.1);
            let next = self.b.get(after).copied().unwrap_or(b' ');
            if let Some(value) = self.assigned_value(after) {
                let span = (value, self.expr_end(value));
                let text: String = self.text(span).split_whitespace().collect();
                if text == "{}" || text == "[]" {
                    continue;
                }
                known = true;
                worst = worst.max(self.eval(span, ev));
            } else if next == b'.' || next == b'[' {
                // `rows.push(x)`, `map.key = x`, `map[key] = x` add content.
                let end = if next == b'[' {
                    self.close.get(&after).copied().unwrap_or(scope.1) + 1
                } else {
                    let mut end = after + 1;
                    while end < scope.1 && is_ident(self.b[end]) {
                        end += 1;
                    }
                    end
                };
                let member = self.text((after + 1, end.min(scope.1)));
                if matches!(member, "push" | "unshift") && self.b.get(end) == Some(&b'(') {
                    known = true;
                    let close = self.close.get(&end).copied().unwrap_or(scope.1);
                    worst = worst.max(self.join(&self.split((end + 1, close), b','), ev));
                } else if member != "length" {
                    if let Some(value) = self.assigned_value(end) {
                        known = true;
                        worst = worst.max(self.eval((value, self.expr_end(value)), ev));
                    }
                }
            } else if declared.contains(&word) && matches!(next, b'}' | b']' | b',' | b':') {
                // `const { a, b } = source` or `const a = 1, b = 2`: use the source when it is known.
                let source = self.destructured_source(word, scope);
                known = true;
                worst =
                    worst.max(source.map_or_else(|| self.unsafe_at(at), |src| self.eval(src, ev)));
            } else if declared.contains(&word) && next != b';' {
                // `for (const x of xs)`, `for (const k in o)`.
                let rest = self.text((after, (after + 3).min(scope.1)));
                known = true;
                if rest.starts_with("of ") {
                    worst = worst.max(self.eval((after + 3, self.expr_end(after + 3)), ev));
                } else {
                    worst = worst.max(self.unsafe_at(at));
                }
            }
            if let Level::Unsafe(_) = worst {
                return worst;
            }
        }
        // An empty list or map that nothing fills here may be filled by a function that receives it.
        if known {
            worst
        } else {
            self.unsafe_at(at)
        }
    }

    fn destructured_source(&self, word: usize, scope: Span) -> Option<Span> {
        let open = (scope.0..word).rev().find(|&i| {
            self.kind[i] == Kind::Code
                && matches!(self.b[i], b'{' | b'[')
                && self.close.get(&i).is_some_and(|&c| c > word)
        })?;
        let value = self.assigned_value(self.close.get(&open).copied()? + 1)?;
        Some((value, self.expr_end(value)))
    }

    fn find_scopes(&self) -> Vec<Scope> {
        let mut out = Vec::new();
        for (&open, &close) in &self.close {
            if self.b[open] != b'{' || self.kind[open] != Kind::Code {
                continue;
            }
            if open > 0 && self.kind[open - 1] == Kind::Template {
                continue;
            }
            let before = self.trim((open.saturating_sub(4_000), open)).1;
            let mut params = None;
            if before > 0 && self.b[before - 1] == b')' && self.kind[before - 1] == Kind::Code {
                if let Some((&po, _)) = self
                    .close
                    .range(..before)
                    .rev()
                    .find(|(_, &c)| c == before - 1)
                {
                    let head = self.text(self.trim((po.saturating_sub(40), po)));
                    let word = head
                        .rsplit(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
                        .next()
                        .unwrap_or("");
                    if !matches!(word, "if" | "for" | "while" | "switch" | "with") {
                        params = Some((po + 1, before - 1));
                    }
                }
            } else if before >= 2 && self.text((before - 2, before)) == "=>" {
                continue; // Added below with its parameters.
            }
            out.push(Scope {
                body: (open, (close + 1).min(self.b.len())),
                params,
            });
        }
        for i in 1..self.b.len().saturating_sub(1) {
            if self.b[i] != b'=' || self.b[i + 1] != b'>' || self.kind[i] != Kind::Code {
                continue;
            }
            let end = self.trim((i.saturating_sub(4_000), i)).1;
            if end == 0 {
                continue;
            }
            let params = if self.b[end - 1] == b')' {
                match self.close.range(..end).rev().find(|(_, &c)| c == end - 1) {
                    Some((&open, _)) => (open + 1, end - 1),
                    None => continue,
                }
            } else {
                let start = self.b[..end]
                    .iter()
                    .rposition(|c| !is_ident(*c))
                    .map_or(0, |p| p + 1);
                (start, end)
            };
            let start = self.skip_ws(i + 2, self.b.len());
            let body_end = if self.b.get(start) == Some(&b'{') {
                self.close
                    .get(&start)
                    .map_or(self.b.len(), |c| (c + 1).min(self.b.len()))
            } else {
                self.expr_end(start)
            };
            out.push(Scope {
                body: (start, body_end),
                params: Some(params),
            });
        }
        out
    }
}

/// True when the text so far leaves an `onclick="..."` style attribute open.
fn inside_event_handler(html: &str) -> bool {
    let low = html.to_ascii_lowercase();
    let bytes = low.as_bytes();
    let mut from = 0;
    let mut open = false;
    while let Some(rel) = low[from..].find(" on") {
        let name = from + rel + 3;
        let mut i = name;
        while i < bytes.len() && bytes[i].is_ascii_lowercase() {
            i += 1;
        }
        from = name;
        if i > name && bytes.get(i) == Some(&b'=') {
            // In a JS string the quote may be written `\"`.
            let quote_at = if bytes.get(i + 1) == Some(&b'\\') {
                i + 2
            } else {
                i + 1
            };
            match bytes.get(quote_at) {
                Some(&q @ (b'"' | b'\'')) => {
                    open = !bytes[quote_at + 1..].contains(&q);
                    if open {
                        return true;
                    }
                }
                _ => open = !low[i..].contains('>'),
            }
        }
    }
    open
}

/// Marks each byte as code, string, template text, comment or regular expression.
fn classify(b: &[u8]) -> Vec<Kind> {
    let mut kind = vec![Kind::Code; b.len()];
    // Brace depth at which each open template hole ends.
    let mut holes: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    let mut in_template = false;
    let mut last_code = b';';
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if in_template {
            if c == b'\\' {
                kind[i] = Kind::Template;
                if let Some(k) = kind.get_mut(i + 1) {
                    *k = Kind::Template;
                }
                i += 2;
                continue;
            }
            if c == b'$' && b.get(i + 1) == Some(&b'{') {
                kind[i] = Kind::Template;
                depth += 1;
                holes.push(depth);
                in_template = false;
                last_code = b'{';
                i += 2;
                continue;
            }
            kind[i] = Kind::Template;
            if c == b'`' {
                in_template = false;
                last_code = b'`';
            }
            i += 1;
            continue;
        }
        let comment = c == b'/' && matches!(b.get(i + 1), Some(b'/' | b'*'));
        if comment {
            let block = b[i + 1] == b'*';
            let start = i;
            i += 2;
            while i < b.len()
                && !(if block {
                    b[i - 1] == b'*' && b[i] == b'/' && i > start + 2
                } else {
                    b[i] == b'\n'
                })
            {
                i += 1;
            }
            if block {
                i = (i + 1).min(b.len());
            }
            kind[start..i].fill(Kind::Comment);
            continue;
        }
        let word_before_regex = || {
            let end = b[..i]
                .iter()
                .rposition(|c| !c.is_ascii_whitespace())
                .map_or(0, |p| p + 1);
            b[..end].ends_with(b"return") || b[..end].ends_with(b"typeof")
        };
        let regex = c == b'/' && (b"(,=:[!&|?{};+<>".contains(&last_code) || word_before_regex());
        if c == b'"' || c == b'\'' || regex {
            let start = i;
            let mut class = false;
            i += 1;
            while i < b.len() && b[i] != b'\n' {
                match b[i] {
                    b'\\' => i += 1,
                    b'[' if regex => class = true,
                    b']' if regex => class = false,
                    x if x == c && !class => break,
                    _ => {}
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
            kind[start..i].fill(if regex { Kind::Regex } else { Kind::Str });
            last_code = b'"';
            continue;
        }
        match c {
            b'`' => {
                kind[i] = Kind::Template;
                in_template = true;
            }
            b'{' => depth += 1,
            b'}' => {
                if holes.last() == Some(&depth) {
                    holes.pop();
                    in_template = true;
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        if !c.is_ascii_whitespace() {
            last_code = c;
        }
        i += 1;
    }
    kind
}
