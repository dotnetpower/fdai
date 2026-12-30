// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads JavaScript and TypeScript source text to confirm the leads of the generic passes.
//!
//! The passes match on fragments (`][`, `Function(`), so regular expressions, type annotations and
//! longer identifiers look like sinks. This module blanks literals and comments first and then looks
//! for the construct itself.

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')
}

/// Blanks comments, strings, regular expressions and template text, and keeps every byte offset.
/// The code inside `${...}` stays.
#[must_use]
pub fn mask_literals(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    // One entry per open template: the brace depth at which its `${` closes.
    let mut templates: Vec<usize> = Vec::new();
    let mut depth = 0_usize;
    let mut i = 0_usize;
    let mut last = b'(';
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for c in out.iter_mut().take(to).skip(from) {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    // Returns the offset after the template text that starts at `from`, and whether `${` ended it.
    let template_text = |from: usize| -> (usize, bool) {
        let mut j = from;
        while j < b.len() {
            match b[j] {
                b'\\' => j += 2,
                b'`' => return (j + 1, false),
                b'$' if b.get(j + 1) == Some(&b'{') => return (j + 2, true),
                _ => j += 1,
            }
        }
        (b.len(), false)
    };
    while i < b.len() {
        let c = b[i];
        match c {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let end = src.as_bytes()[i..].iter().position(|x| *x == b'\n').map_or(b.len(), |p| i + p);
                blank(&mut out, i, end);
                i = end;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = b[i + 2..].windows(2).position(|w| w == b"*/").map_or(b.len(), |p| i + p + 4);
                blank(&mut out, i, end);
                i = end;
                continue;
            }
            b'\'' | b'"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != c && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = j.min(b.len());
                blank(&mut out, i + 1, end);
                last = c;
                i = end + 1;
                continue;
            }
            b'/' if starts_expression(&out[..i], last) => {
                if let Some(end) = regex_end(b, i) {
                    blank(&mut out, i + 1, end - 1);
                    last = b'/';
                    i = end;
                    continue;
                }
            }
            b'`' => {
                let (end, opens) = template_text(i + 1);
                blank(&mut out, i + 1, end.min(b.len()));
                if opens {
                    templates.push(depth);
                    depth += 1;
                    last = b'(';
                } else {
                    last = b'"';
                }
                i = end;
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if templates.last() == Some(&depth) {
                    templates.pop();
                    let (end, opens) = template_text(i + 1);
                    blank(&mut out, i, end.min(b.len()));
                    if opens {
                        templates.push(depth);
                        depth += 1;
                        last = b'(';
                    } else {
                        last = b'"';
                    }
                    i = end;
                    continue;
                }
            }
            _ => {}
        }
        if !c.is_ascii_whitespace() {
            last = c;
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Whether a `/` after this code starts a regular expression and not a division.
fn starts_expression(before: &[u8], last: u8) -> bool {
    if matches!(last, b'(' | b',' | b'=' | b':' | b'[' | b'!' | b'&' | b'|' | b'?' | b'{' | b'}' | b';' | b'>' | b'+') {
        return true;
    }
    let end = before.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |p| p + 1);
    let start = before[..end].iter().rposition(|c| !is_word(*c)).map_or(0, |p| p + 1);
    matches!(&before[start..end], b"return" | b"typeof" | b"case" | b"in" | b"of")
}

fn regex_end(b: &[u8], start: usize) -> Option<usize> {
    let mut j = start + 1;
    let mut in_class = false;
    while j < b.len() {
        match b[j] {
            b'\n' => return None,
            b'\\' => j += 1,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => return Some(j + 1),
            _ => {}
        }
        j += 1;
    }
    None
}

/// Whether the code calls the `Function` constructor, or a factory that builds a function from source
/// text (`makeFunction("a", "b", body)`). `onFunction(x)` and `"new Function("` do not.
#[must_use]
pub fn calls_function_constructor(code: &str) -> bool {
    let masked = mask_literals(code);
    let b = masked.as_bytes();
    masked.match_indices("Function").any(|(at, word)| {
        let before = b[..at].iter().rposition(|c| !c.is_ascii_whitespace());
        let glued = at > 0 && is_word(b[at - 1]);
        let after = masked[at + word.len()..].trim_start();
        if glued {
            let start = b[..at].iter().rposition(|c| !is_word(*c)).map_or(0, |s| s + 1);
            let verb = masked[start..at].trim_start_matches('_');
            return matches!(verb, "make" | "create" | "build" | "compile" | "generate")
                && after.strip_prefix('(').is_some_and(|args| args.trim_start().starts_with(['"', '\'', '`']));
        }
        let declared = before.is_some_and(|p| {
            let start = b[..=p].iter().rposition(|c| !is_word(*c)).map_or(0, |s| s + 1);
            matches!(&b[start..=p], b"function" | b"def" | b"fn" | b"class" | b"typeof" | b"instanceof")
        });
        let called = after.starts_with('(')
            || [".call(", ".apply(", ".bind("].iter().any(|m| after.starts_with(m));
        // `x.Function(` is a method of `x`, unless `x` is the global object.
        let member = before.is_some_and(|p| b[p] == b'.') && {
            let owner = masked[..before.unwrap_or(0)].trim_end().trim_end_matches('?');
            !["window", "globalThis", "global", "self"].iter().any(|g| owner.ends_with(g))
        };
        called && !declared && !member
    })
}

/// One `object[key] = value` that can reach `Object.prototype`.
///
/// A plain copy into a fresh object only sets that object's own prototype. The write is dangerous
/// when the code first steps into a member that a key selects: `o[a][b] = v`, a path walk
/// (`o = o[part]`), or a recursive merge (`merge(o[key], s[key])`). A function that copies every key of
/// one argument into another argument is the same helper in its short form.
///
/// Returns the 1-based lines of such writes.
#[must_use]
pub fn inherited_member_writes(src: &str) -> Vec<u32> {
    let masked = mask_literals(src);
    let b = masked.as_bytes();
    let mut lines = Vec::new();
    for (at, _) in masked.match_indices(']') {
        let after = masked[at + 1..].trim_start();
        let assigns = after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>");
        if !assigns {
            continue;
        }
        let Some(open) = opening_bracket(b, at) else { continue };
        let key = masked[open + 1..at].trim();
        if !is_dynamic_key(key, &masked) {
            continue;
        }
        let owner = masked[..open].trim_end();
        let base_start = owner.bytes().rposition(|c| !(is_word(c) || c == b'.')).map_or(0, |p| p + 1);
        let base = &owner[base_start..];
        let nested = owner.ends_with(']')
            && opening_bracket(b, owner.len() - 1).is_some_and(|inner| {
                let first = masked[inner + 1..owner.len() - 1].trim();
                // `const rows: string[][] = []` and `[a, b] = [b, a]` have no object in front.
                inner > 0 && (is_word(b[inner - 1]) || b[inner - 1] == b')') && is_dynamic_key(first, &masked)
            });
        if nested || (!base.is_empty() && steps_into_member(&masked, at, base, key)) {
            let line = b[..at].iter().filter(|c| **c == b'\n').count() + 1;
            lines.push(u32::try_from(line).unwrap_or(u32::MAX));
        }
    }
    lines.dedup();
    lines
}

fn opening_bracket(b: &[u8], close: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for i in (0..=close).rev() {
        match b[i] {
            b']' => depth += 1,
            b'[' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// A key that the code computes and that is not a number or a counter.
fn is_dynamic_key(key: &str, masked: &str) -> bool {
    let Some(first) = key.bytes().next() else { return false };
    if first.is_ascii_digit() || matches!(first, b'"' | b'\'' | b'`') {
        return false;
    }
    if key.bytes().all(is_word) {
        // `i = 0`, `i++`, `i += 1` make a counter.
        let compact_uses = masked.match_indices(key).filter(|(at, _)| {
            let b = masked.as_bytes();
            (*at == 0 || !is_word(b[at - 1])) && b.get(at + key.len()).is_none_or(|c| !is_word(*c))
        });
        for (at, _) in compact_uses {
            let rest = masked[at + key.len()..].trim_start();
            let counts = rest.starts_with("++")
                || rest.starts_with("--")
                || rest.starts_with("+=")
                || rest.strip_prefix(':').is_some_and(|t| t.trim_start().starts_with("number"))
                || rest
                    .strip_prefix('=')
                    .is_some_and(|v| v.trim_start().bytes().next().is_some_and(|c| c.is_ascii_digit()));
            if counts {
                return false;
            }
        }
    }
    true
}

/// Whether the function around `at` walks into `base` with a key before it writes.
fn steps_into_member(masked: &str, at: usize, base: &str, key: &str) -> bool {
    let b = masked.as_bytes();
    let value = masked[at + 1..].trim_start().trim_start_matches('=').trim_start();
    let source = &value[..value.bytes().position(|c| !is_word(c)).unwrap_or(value.len())];
    let copies_member = !source.is_empty() && value[source.len()..].starts_with(&format!("[{key}]"));
    let mut pos = at;
    // Every enclosing block, from the inside to the outside.
    while let Some(open) = enclosing_brace(b, pos) {
        let close = closing_brace(b, open);
        let body = &masked[open + 1..close];
        if let Some((name, params)) = function_head(&masked[..open]) {
            let is_param = |n: &str| params.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$')).any(|p| p == n);
            let copies_argument = copies_member && source != base && is_param(base) && is_param(source);
            if copies_argument || walks_down(body, base) || passes_member(body, name, base) {
                return true;
            }
        }
        if open == 0 {
            break;
        }
        pos = open - 1;
        if b[open - 1] == b'{' {
            pos = open;
        }
        if pos == open {
            // `{{`: step over the inner brace without losing the outer one.
            if let Some(outer) = b[..open].iter().rposition(|c| *c == b'{') {
                pos = outer + 1;
            }
        }
    }
    false
}

fn enclosing_brace(b: &[u8], at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for i in (0..at).rev() {
        match b[i] {
            b'}' => depth += 1,
            b'{' if depth == 0 => return Some(i),
            b'{' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn closing_brace(b: &[u8], open: usize) -> usize {
    let mut depth = 0_usize;
    for (i, c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    b.len()
}

/// The name and the parameters of the function whose body opens after `head`. An unnamed callback
/// gives an empty name.
fn function_head(head: &str) -> Option<(&str, &str)> {
    let mut h = head.trim_end();
    if let Some(arrow) = h.strip_suffix("=>") {
        h = arrow.trim_end();
    }
    let start = h.len().saturating_sub(400);
    let start = (start..h.len()).find(|i| h.is_char_boundary(*i))?;
    let tail = &h[start..];
    let paren = if tail.ends_with(')') {
        let mut depth = 0_i32;
        tail.bytes().enumerate().rev().find_map(|(i, c)| {
            depth += match c {
                b')' => 1,
                b'(' => -1,
                _ => 0,
            };
            (depth == 0).then_some(i)
        })?
    } else {
        // A result type: `f(a: T): U {`.
        tail.rfind("):").and_then(|p| tail[..p].rfind('('))?
    };
    let before = tail[..paren].trim_end();
    let word = |s: &str| s.bytes().rposition(|c| !is_word(c)).map_or(0, |p| p + 1);
    let mut name = &before[word(before)..];
    if matches!(name, "if" | "for" | "while" | "switch" | "catch" | "with") {
        return None;
    }
    if matches!(name, "function" | "" | "async") {
        let owner = before[..before.len() - name.len()].trim_end();
        let owner = owner.strip_suffix("async").unwrap_or(owner).trim_end();
        name = owner.strip_suffix('=').or_else(|| owner.strip_suffix(':')).map_or("", |o| {
            let o = o.trim_end();
            &o[word(o)..]
        });
    }
    Some((name, &tail[paren..]))
}

/// `base = base[...]`, also through another name: `next = base[k]; base = next`.
fn walks_down(body: &str, base: &str) -> bool {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let b = compact.as_bytes();
    let from_member = format!("{base}[");
    compact.match_indices(&format!("{base}=")).any(|(at, m)| {
        if at > 0 && (is_word(b[at - 1]) || b[at - 1] == b'.') {
            return false;
        }
        let value = &compact[at + m.len()..];
        if value.starts_with(&from_member) || value.starts_with(&format!("({from_member}")) {
            return true;
        }
        let name = &value[..value.bytes().position(|c| !is_word(c)).unwrap_or(value.len())];
        !name.is_empty() && compact.contains(&format!("{name}={from_member}"))
    })
}

/// `name(base[...], ...)` inside `name` itself.
fn passes_member(body: &str, name: &str, base: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let b = compact.as_bytes();
    let from_member = format!("{base}[");
    compact.match_indices(&format!("{name}(")).any(|(at, m)| {
        if at > 0 && is_word(b[at - 1]) && !compact[..at].ends_with("return") {
            return false;
        }
        let args = &compact[at + m.len()..];
        let mut depth = 1_i32;
        let end = args.bytes().position(|c| {
            depth += match c {
                b'(' => 1,
                b')' => -1,
                _ => 0,
            };
            depth == 0
        });
        let args = &args[..end.unwrap_or(args.len())];
        args.contains(&from_member)
            || args.split(',').any(|a| {
                !a.is_empty() && a.bytes().all(is_word) && compact.contains(&format!("{a}={from_member}"))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masking_keeps_offsets_and_template_code() {
        let src = "const a = /[a-z][0-9]/; // x[k] = 1\nconst t = `é[k] = ${m[k]} \"`; b['é'] = 2;";
        let masked = mask_literals(src);
        assert_eq!(masked.len(), src.len());
        assert!(masked.contains("${m[k]}") || masked.contains("m[k]"), "{masked}");
        assert!(!masked.contains("[a-z]") && !masked.contains("x[k]") && !masked.contains('é'), "{masked}");
    }

    #[test]
    fn function_constructor_is_a_whole_word_outside_literals() {
        for code in [
            "new Function(body)()",
            "const f = Function (\"return \" + code);",
            "window.Function(code)",
            "Function.apply(null, [code])",
            "mp.makeFunction(\"a\", \"b\", body)",
        ] {
            assert!(calls_function_constructor(code), "{code}");
        }
        for code in [
            "entry: requireFunction(\"inventory.snapshot\")",
            "button.addEventListener(\"click\", () => onFunction(port.id))",
            "scene?.focusFunction(id)",
            "const SINKS = [\"eval(\", \"new Function(\"]",
            "typeof x === Function",
            "registry.Function(name)",
            "const analyze = makeFunction(options, timeout)",
        ] {
            assert!(!calls_function_constructor(code), "{code}");
        }
    }

    #[test]
    fn member_write_needs_a_step_into_a_selected_member() {
        for code in [
            "function merge(t, s) { for (const key in s) { if (isObj(s[key])) { merge(t[key], s[key]); } else { t[key] = s[key]; } } }",
            "const merge = (t, s) => { Object.keys(s).forEach((k) => { if (o(s[k])) { const n = t[k]; merge(n, s[k]); } else { t[k] = s[k]; } }); };",
            "function set(obj, path, v) { const parts = path.split('.'); let o = obj; for (const part of parts) { o = o[part]; } o[parts.pop()] = v; }",
            "function put(o, a, b, v) { o[a][b] = v; }",
            "function extend(target, src) { for (const key in src) { target[key] = src[key]; } return target; }",
        ] {
            assert_eq!(inherited_member_writes(code), vec![1], "{code}");
        }
        for code in [
            "const ID = /^[a-z][a-z0-9]{0,63}$/; Object.keys(x);",
            "const rows: string[][] = [];",
            "const first = d.metrics[0][0] = 1;",
            "for (const [k, v] of Object.entries(colors)) { if (v) out[k] = norm(v); }",
            "function redact(val) { const out = {}; Object.keys(val).forEach((k) => { out[k] = redact(val[k]); }); return out; }",
            "function send(auth) { const headers = {}; Object.keys(auth).forEach((k) => { if (auth[k]) headers[k] = auth[k]; }); }",
            "for (let i = 0; i < n; i++) { for (let j = 0; j < n; j++) { grid[i][j] = 0; } }",
            "host.querySelectorAll(`[data-r=\"${r}\"][data-c=\"${c}\"]`);",
        ] {
            assert!(inherited_member_writes(code).is_empty(), "{code}");
        }
    }
}
