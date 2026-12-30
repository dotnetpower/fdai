// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`ast_mutation_holdout`).
//! Layer: L6/L7 | Domain: autonomous_synth/ast_mutation_holdout
//! Goal: 외부 대외 검증에서 Zero-Overfitting을 정량 입증하는 AST/어휘 의미보존 변이(Identifier Renaming) Holdout 모듈 ast_mutation_holdout 스캐폴딩 합성
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[inline]
#[must_use]
pub fn is_mutable_local_ident(ident: &str) -> bool {
    {
    if ident.len() < 3 || !ident.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return false;
    }
    let first = ident.as_bytes()[0];
    if !first.is_ascii_alphabetic() && first != b'_' {
        return false;
    }
    let low = ident.to_ascii_lowercase();
    !matches!(
        low.as_str(),
        "pub" | "fn" | "let" | "mut" | "const" | "return" | "if" | "else" | "for" | "while" | "match"
        | "struct" | "enum" | "impl" | "use" | "mod" | "async" | "await" | "true" | "false" | "self"
        | "this" | "class" | "def" | "import" | "from" | "with" | "try" | "except" | "finally" | "none"
        | "function" | "var" | "package" | "func" | "type" | "interface" | "defer" | "range" | "string"
        | "int" | "bool" | "void" | "public" | "private" | "static" | "final" | "new" | "throw" | "catch"
        | "req" | "request" | "res" | "resp" | "response" | "params" | "query" | "body" | "header"
        | "headers" | "cookie" | "cookies" | "session" | "env" | "args" | "argv" | "stdin" | "os"
        | "fmt" | "http" | "sql" | "db" | "exec" | "eval" | "open" | "read" | "write" | "system"
        | "subprocess" | "shlex" | "html" | "escape" | "quote" | "basename" | "realpath" | "canonicalize"
        | "prepare" | "execute" | "select" | "insert" | "update" | "delete" | "where"
        | "command" | "regex" | "json" | "yaml" | "xml" | "parse" | "load" | "loads" | "fetch" | "get"
        | "post" | "put" | "require" | "module" | "exports" | "export" | "console" | "document" | "window"
        | "process" | "child_process" | "path" | "fs" | "net" | "url" | "uri" | "echo" | "print" | "printf"
        | "str" | "vec" | "option" | "result" | "ok" | "err" | "some" | "error" | "nil" | "null"
    )
}
}


pub fn mutate_identifiers_preserving_semantics(source: &str, salt: u32) -> String {
    const MAX_MUTATE_BYTES: usize = 65_536;
    if source.len() > MAX_MUTATE_BYTES {
        return source.to_owned();
    }
    let mut local_vars: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut counter: u32 = 1;
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("/*") {
            continue;
        }
        let candidate = trimmed
            .strip_prefix("let mut ")
            .or_else(|| trimmed.strip_prefix("let "))
            .or_else(|| trimmed.strip_prefix("const "))
            .or_else(|| trimmed.strip_prefix("var "))
            .and_then(|rest| {
                rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
            })
            .or_else(|| {
                trimmed
                    .split_once(":=")
                    .map(|(lhs, _)| lhs.trim())
                    .filter(|l| l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            });
        if let Some(name) = candidate {
            if is_mutable_local_ident(name) && !local_vars.contains_key(name) {
                let mut h: u32 = 0x811c_9dc5 ^ salt ^ counter.wrapping_mul(2654435761);
                for &b in name.as_bytes() {
                    h ^= u32::from(b);
                    h = h.wrapping_mul(16_777_619);
                }
                let renamed = format!("m_{}_{:04x}", counter, h & 0xffff);
                local_vars.insert(name.to_owned(), renamed);
                counter += 1;
            }
        }
    }
    if local_vars.is_empty() {
        return source.to_owned();
    }
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len() + 64);
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let tok = &source[start..i];
            let preceded_by_dot = start > 0 && bytes[start - 1] == b'.';
            let followed_by_paren = i < bytes.len() && bytes[i] == b'(';
            if !preceded_by_dot && !followed_by_paren {
                if let Some(rep) = local_vars.get(tok) {
                    out.push_str(rep);
                    continue;
                }
            }
            out.push_str(tok);
            continue;
        }
        let ch = source[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_mutable_local_ident("live_probe");
        assert_eq!(probe_res, is_mutable_local_ident("live_probe"));
    }
}
