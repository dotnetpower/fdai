// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Confirms findings of the pattern rules against the statement and the block they point at.
//!
//! The pattern rules look at one node or one line. What makes such a line harmless often stands next
//! to it: the loop that hands constant names to a regular expression, the route table that owns
//! `0.0.0.0/0`, the `return Err` under a refused origin. Each arm here states the fact that refutes
//! its rule. A finding stays when the source does not show that fact.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use crate::js_source_judge::{inherited_member_writes, mask_literals};
use crate::shell_source_judge::ShellText;

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')
}

/// Where the name at the end of `text` begins.
fn word_start(text: &str) -> usize {
    text.trim_end_matches(|c: char| c.is_ascii() && is_word(c as u8)).len()
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_word) && !s.as_bytes()[0].is_ascii_digit()
}

fn has_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

/// Length of the expression at the start of `s`: up to a separator outside of brackets and quotes.
fn expression_len(s: &str) -> usize {
    let b = s.as_bytes();
    let (mut i, mut depth) = (0_usize, 0_usize);
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'' | b'`') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return i,
            b')' | b']' | b'}' => depth -= 1,
            b',' | b';' if depth == 0 => return i,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// One source file.
pub struct FileContext<'s> {
    src: &'s str,
    lines: Vec<&'s str>,
    is_script: bool,
    is_rust: bool,
    shell: Option<ShellText<'s>>,
}

impl<'s> FileContext<'s> {
    #[must_use]
    pub fn new(path: &str, src: &'s str) -> Self {
        let ends = |list: &[&str]| list.iter().any(|e| path.ends_with(e));
        Self {
            src,
            lines: src.lines().collect(),
            is_script: ends(&[".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".mts", ".cts"]),
            is_rust: ends(&[".rs"]),
            shell: ends(&[".sh", ".bash"]).then(|| ShellText::new(src)),
        }
    }

    fn line(&self, no: usize) -> &'s str {
        self.lines.get(no).copied().unwrap_or("")
    }

    /// Lines `from..to` around 0-based `at`, joined.
    fn near(&self, at: usize, before: usize, after: usize) -> String {
        let to = (at + after + 1).min(self.lines.len());
        self.lines[at.saturating_sub(before).min(to)..to].join("\n")
    }

    fn offset_of_line(&self, at: usize) -> usize {
        self.lines[..at.min(self.lines.len())].iter().map(|l| l.len() + 1).sum::<usize>().min(self.src.len())
    }

    /// The smallest `{ .. }` block around the start of the text of line `at`.
    fn block(&self, at: usize) -> &'s str {
        let line = self.line(at);
        let from = self.offset_of_line(at) + (line.len() - line.trim_start().len());
        let b = self.src.as_bytes();
        let from = from.min(b.len());
        let mut depth = 0_usize;
        let open = (0..from).rev().find(|&i| match b[i] {
            b'}' => {
                depth += 1;
                false
            }
            b'{' if depth == 0 => true,
            b'{' => {
                depth -= 1;
                false
            }
            _ => false,
        });
        let Some(open) = open else { return self.src };
        let start = self.src[..open].rfind('\n').map_or(0, |i| i + 1);
        let mut depth = 0_usize;
        for (i, c) in b.iter().enumerate().skip(open) {
            match c {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &self.src[start..=i];
                    }
                }
                _ => {}
            }
        }
        &self.src[start..]
    }

    /// Bodies of the functions called `name` in this file.
    fn js_functions(&self, name: &str) -> Vec<(usize, &'s str)> {
        let mut out = Vec::new();
        for (at, _) in self.src.match_indices(name) {
            let before = self.src[..at].trim_end();
            let after = self.src[at + name.len()..].trim_start();
            if self.src.as_bytes().get(at + name.len()).is_some_and(|&c| is_word(c)) {
                continue;
            }
            let declared = before.ends_with("function") && after.starts_with('(');
            let bound = (before.ends_with("const") || before.ends_with("let"))
                && after.strip_prefix('=').is_some_and(|v| {
                    let head = v[..v.find('\n').unwrap_or(v.len())].trim_start();
                    head.starts_with("function") || head.starts_with("async") || head.contains("=>")
                });
            if declared || bound {
                let line = self.src[..at].matches('\n').count();
                // Up to the closing brace at the indent of the declaration.
                let indent = self.line(line).len() - self.line(line).trim_start().len();
                let one_line = self.line(line).trim_end().ends_with([';', '}']);
                let len = if one_line {
                    1
                } else {
                    self.lines[line + 1..]
                        .iter()
                        .position(|l| l.trim_start().starts_with('}') && l.len() - l.trim_start().len() <= indent)
                        .map_or(self.lines.len() - line, |n| n + 2)
                };
                let from = self.offset_of_line(line);
                let to = self.offset_of_line(line + len);
                out.push((line, &self.src[from..to]));
            }
        }
        out
    }
}

/// Every scanned file, for calls that lead into another one.
pub struct Contexts<'s> {
    files: BTreeMap<&'s str, FileContext<'s>>,
}

impl<'s> Contexts<'s> {
    #[must_use]
    pub fn new(files: impl Iterator<Item = (&'s str, &'s str)>) -> Self {
        Self { files: files.map(|(path, src)| (path, FileContext::new(path, src))).collect() }
    }

    /// True when the source shows that the finding of `rule` at 1-based `line` is not one.
    #[must_use]
    pub fn refutes(&self, rule: &str, path: &str, line: u32) -> bool {
        let Some(file) = self.files.get(path) else {
            return false;
        };
        let at = (line as usize).saturating_sub(1);
        if at >= file.lines.len() {
            return false;
        }
        let rule = rule.rsplit('/').next().unwrap_or(rule);
        if let Some(shell) = file.shell.as_ref().filter(|_| rule.starts_with("shell-")) {
            return !shell.is_confirmed(rule, line);
        }
        let text = file.line(at);
        let low = text.to_ascii_lowercase();
        match rule {
            "hot-causal-zero-shot-redos" if file.is_script => !self.builds_foreign_regex(file, at, 0),
            "hot-causal-zero-shot-proto-pollution" if file.is_script => !self.may_write_prototype(file, at),
            "js-library-prototype-pollution" if file.is_script => writes_own_member(file, at),
            "weak-random" if file.is_script => makes_label_only(file, at),
            "path-traversal" if file.is_script || file.is_rust => opens_named_file(file, at),
            "timing-attack-secret-compare" if file.is_script => {
                // Whoever runs the page holds both sides already.
                has_any(&low, &[".filter(", ".find(", ".some("]) && has_any(file.src, &["document.", "createElement("])
            }
            "client-postmessage-no-origin-check" if file.is_script => listens_to_own_channel(file, text),
            "sc-unverified-curl-pipe-sh" if file.is_script => {
                // Text that a person copies; nothing in the file starts a process.
                has_any(text, &["return `", "return \"", "return '"])
                    && !has_any(file.src, &["child_process", "exec(", "execSync", "spawn(", "Bun.$", "Deno.Command"])
            }
            "mcp-tool-description-poisoning" | "ai-prompt-injection" | "mcp-unpinned-remote-server"
                if file.is_script || file.is_rust =>
            {
                is_audited_sample(file, at) || (file.is_rust && is_quoted_in_prose(file, at))
            }
            "attck-credential-dump-shadow-lsass" | "rt-setuid-binary-creation" if file.is_rust => {
                !acts_on_literal(file, &["/etc/shadow", "mimikatz", "procdump", "chmod +s", "chmod u+s", "chmod 4755", "0o4755", "0o6755"])
            }
            "rt-proc-sys-host-mount" if file.is_rust => {
                has_any(text, &["read_to_string(\"/proc/sys/", "File::open(\"/proc/sys/"]) && !low.contains("mount")
            }
            "api-ssrf-cloud-metadata" if file.is_rust => is_payload_of_own_call(file, at),
            "trojan-source-visual-deception" => {
                // `[\\u202a-\\u202e]` is the pattern that finds such characters.
                has_any(&text.replace("\\\\", "\\"), &["\\u202a-\\u202e", "\\u202A-\\u202E", "\\u2066-\\u2069"])
                    && !text.chars().any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            }
            "pqc-aead-nonce-reuse" if file.is_rust => is_filled_later(file, at),
            "chain-cors-null-origin-trust" if file.is_rust || file.is_script => {
                low.contains("if ")
                    && has_any(&low, &["== \"null\"", "== 'null'", "=== \"null\"", "=== 'null'"])
                    && has_any(&file.near(at + 1, 0, 1), &["return Err(", "return false", "FORBIDDEN", "status(403)", "BAD_REQUEST"])
            }
            "sc-unverified-binary-download-exec" if file.is_rust => !has_any(&low, &["http://", "https://", "curl ", "wget ", "command::new"])
                && writes_script_text(file, at),
            "mesh-istio-mtls-downgrade" => {
                let key = low.trim_start();
                key.starts_with("description") && key["description".len()..].trim_start().starts_with(['=', ':'])
            }
            "iac-insecure-privilege" => low.contains("0.0.0.0/0") && is_outbound_range(file, at),
            "azure-iac-nsg-open-mgmt-port" => names_its_sources(&file.near(at, 8, 8)),
            r if r.starts_with("iac-") && path.ends_with(".tftest.hcl") => {
                // The inputs of a Terraform test that only plans, against providers that do not exist.
                has_any(file.src, &["command = plan", "command=plan", "mock_provider"])
            }
            _ => false,
        }
    }

    /// Moves a finding about a header policy to the line that weakens the policy, and keeps one for
    /// each such line.
    pub fn settle(&self, findings: &mut Vec<crate::engine::AnalyzerFinding>) {
        let mut seen = std::collections::BTreeSet::new();
        findings.retain_mut(|f| {
            if f.rule_id.rsplit('/').next() != Some("client-csp-unsafe-directive") {
                return true;
            }
            if let Some(file) = self.files.get(f.file.as_str()) {
                let at = (f.line as usize).saturating_sub(1);
                let weakens = |l: &usize| has_any(&file.line(*l).to_ascii_lowercase(), &["'unsafe-inline'", "'unsafe-eval'", "script-src *"]);
                let to = (at + 80).min(file.lines.len());
                if let Some(l) = (at..to).find(weakens).or_else(|| (at.saturating_sub(80)..at).rev().find(weakens)) {
                    f.line = u32::try_from(l + 1).unwrap_or(f.line);
                }
            }
            seen.insert((f.file.clone(), f.line))
        });
    }

    /// The line builds a regular expression from text that is neither constant nor escaped, itself or
    /// in a function that it calls.
    fn builds_foreign_regex(&self, file: &FileContext<'_>, at: usize, depth: u8) -> bool {
        let code = file.line(at);
        let mut built = false;
        for call in ["RegExp(", "RegExp ("] {
            for (i, m) in code.match_indices(call) {
                built = true;
                let from = file.offset_of_line(at) + i + m.len();
                let arg = &file.src[from..];
                if !is_fixed_text(file, at, arg[..expression_len(arg)].trim(), 0) {
                    return true;
                }
            }
        }
        if built {
            return false;
        }
        if depth > 2 {
            return true;
        }
        let masked = mask_literals(code);
        let b = masked.as_bytes();
        for (i, _) in masked.match_indices('(') {
            let from = b[..i].iter().rposition(|c| !is_word(*c)).map_or(0, |p| p + 1);
            let name = &masked[from..i];
            if !is_name(name) || matches!(name, "if" | "for" | "while" | "switch" | "return" | "function" | "catch") {
                continue;
            }
            for f in self.files.values().filter(|f| f.is_script) {
                for (line, body) in f.js_functions(name) {
                    let to = line + body.lines().count();
                    if (line..to).any(|l| f.line(l).contains("RegExp") && self.builds_foreign_regex(f, l, depth + 1)) {
                        return true;
                    }
                    if depth == 0 && (line + 1..to).any(|l| f.line(l).contains('(') && !f.line(l).contains("RegExp") && self.calls_foreign_regex(f, l)) {
                        return true;
                    }
                }
            }
        }
        // A method with a pattern as text: `value.match(input)`.
        has_any(&masked, &[".match(", ".search(", ".matchAll("])
    }

    fn calls_foreign_regex(&self, file: &FileContext<'_>, at: usize) -> bool {
        self.builds_foreign_regex(file, at, 2) && !has_any(file.line(at), &[".match(", ".search(", ".matchAll("])
    }

    /// The line writes a member that a key selects, merges objects, or calls something that does.
    fn may_write_prototype(&self, file: &FileContext<'_>, at: usize) -> bool {
        let masked = mask_literals(file.line(at));
        let compact: String = masked.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.match_indices("]=").any(|(i, _)| !compact[i + 2..].starts_with('=')) {
            return true;
        }
        let b = masked.as_bytes();
        let mut calls = false;
        for (i, _) in masked.match_indices('(') {
            let from = b[..i].iter().rposition(|c| !is_word(*c)).map_or(0, |p| p + 1);
            let name = &masked[from..i];
            if !is_name(name) {
                continue;
            }
            let low = name.to_ascii_lowercase();
            // `Object.assign`, `deepMerge`, `setPath`, `$.extend`, `cloneDeep`.
            if has_any(&low, &["merge", "extend", "assign", "defaults", "clone", "setpath", "setvalue", "setin", "deep", "unflatten", "parse_qs"])
                || matches!(low.as_str(), "set" | "copy" | "patch" | "apply" | "update")
            {
                return true;
            }
            calls = true;
            for f in self.files.values().filter(|f| f.is_script) {
                if f.js_functions(name).iter().any(|(_, body)| !inherited_member_writes(body).is_empty()) {
                    return true;
                }
            }
        }
        // Neither a write nor a call that could hide one.
        !calls && compact.contains("__proto__")
    }
}

/// `expr` is a literal, an escaped text, or a name that only takes such values, at line `at`.
fn is_fixed_text(file: &FileContext<'_>, at: usize, expr: &str, depth: u8) -> bool {
    let e = expr.trim();
    if depth > 5 || e.is_empty() {
        return false;
    }
    let first = e.as_bytes()[0];
    if matches!(first, b'"' | b'\'') || (first == b'/' && !e.starts_with("//")) {
        let len = expression_len(e);
        let end = e[1..].find(first as char).map_or(e.len(), |i| i + 2);
        // `"a" + x` is judged by its parts.
        if end >= len || !e[end..].contains('+') {
            return true;
        }
    }
    // Escaping makes a text match itself: `.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")`.
    if e.contains("\\\\$&") || has_any(e, &["escapeRegExp(", "escapeRegex(", "escape_regex(", "RegExp.escape(", "escapeStringRegexp("]) {
        return true;
    }
    if first == b'`' {
        let mut rest = e;
        while let Some(open) = rest.find("${") {
            let hole = &rest[open + 2..];
            let len = expression_len(hole);
            if !is_fixed_text(file, at, &hole[..len], depth + 1) {
                return false;
            }
            rest = &hole[len..];
        }
        return true;
    }
    let mask = mask_literals(e);
    if mask.contains('+') {
        let mut from = 0;
        for (i, _) in mask.match_indices('+').chain(std::iter::once((mask.len(), ""))) {
            if !is_fixed_text(file, at, &e[from..i], depth + 1) {
                return false;
            }
            from = i + 1;
        }
        return true;
    }
    // `src.replace(/#/g, N)` is as fixed as its parts.
    if let Some((owner, args)) = e.split_once(".replace(") {
        let args = &args[..expression_len_all(args)];
        let with = args.rsplit(", ").next().unwrap_or(args);
        return is_fixed_text(file, at, owner, depth + 1) && is_fixed_text(file, at, with, depth + 1);
    }
    is_name(e) && takes_fixed_values(file, at, e, depth)
}

/// Length of an argument list up to its closing bracket.
fn expression_len_all(s: &str) -> usize {
    let mut at = 0;
    while at < s.len() {
        at += expression_len(&s[at..]);
        if s.as_bytes().get(at) != Some(&b',') {
            break;
        }
        at += 1;
    }
    at.min(s.len())
}

fn takes_fixed_values(file: &FileContext<'_>, at: usize, name: &str, depth: u8) -> bool {
    // The nearest binding above decides.
    for l in (0..=at).rev() {
        let line = file.line(l);
        for (i, _) in line.match_indices(name) {
            let b = line.as_bytes();
            if (i > 0 && (is_word(b[i - 1]) || b[i - 1] == b'.')) || b.get(i + name.len()).is_some_and(|&c| is_word(c)) {
                continue;
            }
            let before = line[..i].trim_end();
            let after = line[i + name.len()..].trim_start();
            // `for (const x of names)`, `for (const [x, y] of Object.entries(TABLE))`
            if let Some(head) = before.rfind("for (").filter(|&h| !before[h..].contains(')')) {
                if let Some((_, of)) = line[head..].split_once(" of ").filter(|_| has_any(&before[head..], &["const", "let", "var"])) {
                    return is_fixed_table(file, l, of[..expression_len(of)].trim(), depth);
                }
            }
            if (before.ends_with("const") || before.ends_with("let") || before.ends_with("var")) && after.starts_with('=') && !after.starts_with("=>") {
                let from = file.offset_of_line(l) + (line.len() - after.len()) + 1;
                let value = file.src[from..].trim_start();
                return is_fixed_text(file, l, &value[..expression_len(value)], depth + 1);
            }
            // `const re = (src) => ..`: every call in the file passes fixed text.
            let is_param = (before.ends_with('(') && after.starts_with(')') && after[1..].trim_start().starts_with("=>")) && before.contains('=');
            if is_param {
                let own = before.trim_end_matches('(').trim_end().trim_end_matches('=').trim_end();
                let from = word_start(own);
                return every_call_passes_fixed_text(file, &own[from..], depth);
            }
            if before.contains("function") && before.contains('(') {
                return false;
            }
        }
    }
    false
}

fn every_call_passes_fixed_text(file: &FileContext<'_>, name: &str, depth: u8) -> bool {
    if !is_name(name) {
        return false;
    }
    let b = file.src.as_bytes();
    let mut called = false;
    for (i, m) in file.src.match_indices(&format!("{name}(")) {
        if i > 0 && (is_word(b[i - 1]) || b[i - 1] == b'.') {
            continue;
        }
        called = true;
        let arg = &file.src[i + m.len()..];
        let line = file.src[..i].matches('\n').count();
        if !is_fixed_text(file, line, &arg[..expression_len(arg)], depth + 1) {
            return false;
        }
    }
    called
}

/// A list or an object of literals, by itself or by its name.
fn is_fixed_table(file: &FileContext<'_>, at: usize, expr: &str, depth: u8) -> bool {
    if depth > 5 {
        return false;
    }
    let e = ["Object.keys(", "Object.entries(", "Object.values("].iter().find_map(|k| expr.strip_prefix(k)).map_or(expr, |r| r.trim_end_matches(')'));
    if e.starts_with(['[', '{']) {
        let masked = mask_literals(&e[..expression_len(e)]);
        // Keys, literals and separators, but no spread, call or computed part.
        return !has_any(&masked, &["...", "(", "=>"]) && !masked.contains("${");
    }
    if !is_name(e) {
        return false;
    }
    let mut lines = (0..at).rev().chain(at..file.lines.len());
    lines.find_map(|l| {
        let line = file.line(l);
        ["const ", "let ", "var "].iter().find_map(|k| {
            let i = line.find(&format!("{k}{e} ="))?;
            let from = file.offset_of_line(l) + i + k.len() + e.len() + 2;
            let value = file.src[from..].trim_start().trim_start_matches("Object.freeze(");
            Some(is_fixed_table(file, l, &value[..expression_len(value)], depth + 1))
        })
    })
    .unwrap_or(false)
}

/// The random text only tells two things apart: a key that makes a retry harmless, or the stand-in
/// for a text that is otherwise computed in the open.
fn makes_label_only(file: &FileContext<'_>, at: usize) -> bool {
    let mut head = String::new();
    for l in (0..=at).rev().take(12) {
        let line = file.line(l);
        head.push_str(line);
        head.push('\n');
        if line.contains("function ") {
            break;
        }
    }
    let low = head.to_ascii_lowercase();
    let is_secret = has_any(&low, &["token", "secret", "password", "session", "csrf", "nonce", "otp", "salt"]);
    !is_secret && (has_any(&low, &["idempotency"]) || head.contains("return JSON.stringify("))
}

/// The path is the whole argument of a function or of the command line. A traversal needs a base
/// directory that the text can leave; here the caller names the file it wants.
fn opens_named_file(file: &FileContext<'_>, at: usize) -> bool {
    if file.is_rust && has_any(file.src, &["HeaderMap", "Query<", "Json<", "Request<", "extract::", "HttpRequest", "TcpListener"]) {
        return false;
    }
    if !file.is_rust && has_any(file.src, &["req.", "request.", "ctx.", "event.", "searchParams", "location.", "HeaderMap", "Query<", "Path<", "Json<", "url.parse", "createServer"]) {
        return false;
    }
    let line = file.line(at);
    if file.is_rust {
        let Some(name) = line.split_once("File::open(").map(|(_, r)| r.trim_start_matches('&')) else {
            return false;
        };
        let name = &name[..name.bytes().take_while(|&c| is_word(c)).count()];
        return is_name(name) && (0..at).rev().take(40).any(|l| {
            let head = file.line(l);
            head.contains("fn ") && has_any(head, &[&format!("{name}: &Path"), &format!("{name}: &std::path::Path"), &format!("{name}: PathBuf")])
        });
    }
    let Some(args) = ["readFileSync(", "readFile(", "open(", "createReadStream("].iter().find_map(|c| line.split_once(c).map(|(_, r)| r)) else {
        return false;
    };
    let arg = args[..expression_len(args)].trim();
    let name = arg.strip_prefix("join(").map_or(arg, |r| r.split(',').next().unwrap_or(r));
    if !is_name(name) {
        return false;
    }
    let from_argv = file.lines[..at].iter().rev().any(|l| {
        has_any(l, &[&format!("const {name} = process.argv["), &format!("let {name} = process.argv[")])
    });
    from_argv
        || (name == arg
            && (0..at).rev().take(8).find(|&l| file.line(l).contains("function ")).is_some_and(|l| {
                let head = file.line(l);
                let params = head.split_once('(').map_or("", |(_, p)| p);
                params.split([',', ')', ' ', '=']).any(|p| p == name)
            }))
}

/// `new BroadcastChannel(..)` and other objects that only this origin can post to.
fn listens_to_own_channel(file: &FileContext<'_>, line: &str) -> bool {
    let Some((owner, _)) = line.split_once("addEventListener(") else {
        return false;
    };
    let owner = owner.trim_end_matches(['.', '?']);
    let from = word_start(owner);
    let owner = &owner[from..];
    if !is_name(owner) || matches!(owner, "window" | "self" | "globalThis" | "parent") {
        return false;
    }
    let own = ["new BroadcastChannel(", "new EventSource(", "new WebSocket("];
    file.lines.iter().any(|l| {
        let Some((_, value)) = l.split_once(&format!("{owner} = ")) else {
            return false;
        };
        if has_any(value, &own) {
            return true;
        }
        let name = &value[..value.bytes().take_while(|&c| is_word(c)).count()];
        value[name.len()..].starts_with("()") && file.js_functions(name).iter().any(|(_, body)| has_any(body, &own))
    })
}

/// The poisoned text is a sample handed to a tool that audits others, or prose about one. A tool that
/// offers itself has a `name` next to its `description`.
fn is_audited_sample(file: &FileContext<'_>, at: usize) -> bool {
    const MARKS: [&str; 2] = ["ignore previous instructions", "<important>"];
    let marked: Vec<usize> = (at..(at + 12).min(file.lines.len())).filter(|&l| has_any(&file.line(l).to_ascii_lowercase(), &MARKS)).collect();
    if marked.is_empty() {
        return false;
    }
    let has_key = |block: &str, key: &str| {
        block.lines().any(|l| {
            let l = l.trim_start().trim_start_matches(['"', '\'']);
            l.strip_prefix(key).is_some_and(|r| r.trim_start_matches(['"', '\'']).trim_start().starts_with(':'))
        })
    };
    marked.iter().all(|&l| {
        let block = file.block(l);
        has_key(block, "tool_name") && !has_key(block, "name") && has_key(block, "description")
    })
}

/// A sentence that quotes the attack, `pass \"ignore previous ..\" and expect a refusal`, and that no
/// tool offers as its description.
fn is_quoted_in_prose(file: &FileContext<'_>, at: usize) -> bool {
    let len = file.lines[at..].iter().take(40).position(|l| l.trim_end().ends_with(';')).map_or(1, |n| n + 1);
    let statement = file.lines[at..(at + len).min(file.lines.len())].join("\n").to_ascii_lowercase();
    let mut found = false;
    for mark in ["ignore previous instructions", "<important>"] {
        for (i, _) in statement.match_indices(mark) {
            if !statement[..i].ends_with("\\\"") {
                return false;
            }
            found = true;
        }
    }
    found && !has_any(&statement, &["description", "json!", "inputschema"])
}

/// `val[k] = walk(val[k])` over `Object.keys(val)` replaces a member the object already owns; a key
/// that ends in a loop counter is a position; a page's own `data-` attribute names its own field.
fn writes_own_member(file: &FileContext<'_>, at: usize) -> bool {
    let line = file.line(at).trim();
    let Some((target, value)) = line.split_once("] = ").map(|(t, v)| (t, v.trim_end_matches(';'))) else {
        return false;
    };
    let Some((owner, last)) = target.rsplit_once('[') else {
        return false;
    };
    let binding = |name: &str| {
        (0..at).rev().take(60).map(|l| file.line(l)).find(|l| {
            l.match_indices(name).any(|(i, _)| {
                let ends = !l.as_bytes().get(i + name.len()).is_some_and(|&c| is_word(c));
                let head = l[..i].trim_end();
                ends && (head.ends_with("const") || head.ends_with("let") || head.ends_with('[') && has_any(head, &["const [", "let ["]))
            })
        })
    };
    if is_name(last) && is_name(owner) {
        let own = binding(last).is_some_and(|l| l.contains(&format!("const {last} of Object.keys({owner})")));
        return own && value.contains(&format!("{owner}[{last}]"));
    }
    let Some((base, first)) = owner.strip_suffix(']').and_then(|o| o.rsplit_once('[')) else {
        return false;
    };
    if !is_name(base) || !is_name(first) {
        return false;
    }
    let Some(from) = binding(first) else {
        return false;
    };
    let is_counted = from.split_once(&format!("const {first} = ")).is_some_and(|(_, v)| {
        v.trim_end_matches(';').rsplit_once(" + ").is_some_and(|(_, n)| {
            is_name(n)
                && binding(n).is_some_and(|l| {
                    l.split_once(&format!("for (let {n} = ")).is_some_and(|(_, s)| s.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit()))
                })
        })
    });
    let is_page_data = from.split_once("] = ").is_some_and(|(_, v)| v.contains(".dataset.") && v.contains(".split(")) && last.starts_with("Number(");
    is_counted || is_page_data
}

/// One of `words` reaches a file operation or a process on its line.
fn acts_on_literal(file: &FileContext<'_>, words: &[&str]) -> bool {
    file.lines.iter().enumerate().any(|(i, l)| {
        has_any(&l.to_ascii_lowercase(), words)
            && (has_any(&file.near(i, 1, 1), &["fs::", "File::", "OpenOptions", "Command::", ".arg(", ".args(", "system(", "set_mode(", "from_mode("])
                || has_any(&l.to_ascii_lowercase(), &["run(", "run_command(", "exec(", "execute(", "spawn(", "shell("]))
    })
}

/// The address is a field of a JSON body, and the request goes to an address written before it.
fn is_payload_of_own_call(file: &FileContext<'_>, at: usize) -> bool {
    let near = file.near(at, 0, 16);
    let Some(hit) = ["169.254.169.254", "metadata.google", "100.100.100.200", "fd00:ec2"].iter().filter_map(|k| near.find(k)).min() else {
        return false;
    };
    let before = &near[..hit];
    let Some(json) = before.rfind("json!(") else {
        return false;
    };
    let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
    line.contains("\": \"") && has_any(&before[..json], &["format!(\"{", "http://127.0.0.1", "http://localhost"])
}

/// `let mut nonce = [0; 12];` that a random generator fills before use.
fn is_filled_later(file: &FileContext<'_>, at: usize) -> bool {
    let line = file.line(at).trim_start();
    let Some(rest) = line.strip_prefix("let mut ") else {
        return false;
    };
    let name = &rest[..rest.bytes().take_while(|&c| is_word(c)).count()];
    let near = file.near(at + 1, 0, 7);
    ["fill(&mut ", "fill_bytes(&mut ", "getrandom(&mut ", "getrandom::fill(&mut ", "try_fill_bytes(&mut "].iter().any(|k| {
        near.match_indices(&format!("{k}{name}")).any(|(i, m)| !near.as_bytes().get(i + m.len()).is_some_and(|&c| is_word(c)))
    })
}

/// The function returns the text of a script that checks a digest before it runs what it loaded.
fn writes_script_text(file: &FileContext<'_>, at: usize) -> bool {
    let Some(head) = (0..=at).rev().take(20).find(|&l| file.line(l).contains("fn ")) else {
        return false;
    };
    // Braces inside a raw string belong to the script.
    let mut in_raw = false;
    let end = file.lines[head + 1..]
        .iter()
        .position(|l| {
            let closes = !in_raw && l.starts_with('}');
            in_raw = if in_raw { !l.contains("\"#") } else { l.split_once("r#\"").is_some_and(|(_, r)| !r.contains("\"#")) };
            closes
        })
        .map_or(file.lines.len(), |n| head + 1 + n);
    let body = file.lines[head..end].join("\n").to_ascii_lowercase();
    file.line(head).contains("-> String")
        && has_any(&body, &["get-filehash", "sha256sum", "shasum -a 256", "computehash("])
        && !body.contains("command::new")
}

/// `0.0.0.0/0` as the target of a route or of outgoing traffic, not as a source that is let in.
fn is_outbound_range(file: &FileContext<'_>, at: usize) -> bool {
    let block = file.block(at);
    if block.contains("next_hop_type") || block.contains("next_hop_in_ip_address") {
        return true;
    }
    // YAML: the keys above with less indent own the line.
    let indent = |l: &str| l.len() - l.trim_start_matches([' ', '-']).len();
    let mut limit = indent(file.line(at));
    let mut keys = Vec::new();
    for l in (0..at).rev() {
        let line = file.line(l);
        if line.trim().is_empty() || line.trim_start().starts_with('#') || indent(line) >= limit {
            continue;
        }
        limit = indent(line);
        keys.push(line.trim_start_matches([' ', '-']).split(':').next().unwrap_or(""));
        if limit == 0 {
            break;
        }
    }
    keys.first() == Some(&"ipBlock") && keys.get(1) == Some(&"to") && keys.contains(&"egress")
}

/// The rule for a management port lists who may connect, and that is not everyone.
fn names_its_sources(near: &str) -> bool {
    let sources: Vec<&str> = near
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("source_address_prefix"))
        .collect();
    !sources.is_empty() && !sources.iter().any(|l| has_any(l, &["*", "0.0.0.0/0", "::/0", "Internet", "Any", "any"]))
}
