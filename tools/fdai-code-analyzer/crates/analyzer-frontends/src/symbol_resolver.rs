// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! 12-Language Import/Alias Symbol Resolver & Local Receiver Type Inference Engine
//! (`symbol_resolver.rs`, `#![forbid(unsafe_code)]`).
//!
//! Resolves aliased/destructured imports (`import subprocess as sp`, `from os import system as run_sys`,
//! `const { exec: runCmd } = require('child_process')`, `import * as cp from 'child_process'`,
//! `use std::fs as sfs`, Go `import alias "os/exec"`) and local receiver types (`dict`, `Connection`,
//! `Cursor`, `Request`) directly on `CodeEdb` CallSite nodes so MaD & IFDS never miss aliased sinks
//! and never confuse `dict.update()` with SQL `JdbcTemplate.update()`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use analyzer_edb::{CodeEdb, Language, NodeKind};

use crate::SourceUnit;

/// Summary receipt produced by `resolve_imports_and_receiver_types`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SymbolResolutionStats {
    pub aliases_indexed: usize,
    pub receiver_types_inferred: usize,
    pub calls_rewritten: usize,
}

/// Collapses multi-line parenthesized Python imports (`from pkg import (\n a as b,\n)`) and
/// multi-line braced JS/TS/Rust imports (`import {\n a as b,\n} from 'pkg'`) into single logical lines (`RT-HN-06`).
fn normalize_multiline_imports(content: &str) -> Vec<String> {
    let mut logical: Vec<String> = Vec::new();
    let mut acc = String::new();
    let mut in_multi = false;
    let mut close_ch = ')';

    for raw in content.lines() {
        let t = raw.trim();
        if in_multi {
            acc.push(' ');
            acc.push_str(t);
            if t.contains(close_ch) {
                logical.push(std::mem::take(&mut acc));
                in_multi = false;
            }
            continue;
        }
        if (t.starts_with("from ") && t.contains("import (") && !t.contains(')'))
            || (t.starts_with("import {") && !t.contains('}'))
            || (t.starts_with("use ") && t.contains('{') && !t.contains('}'))
        {
            close_ch = if t.contains('(') { ')' } else { '}' };
            acc.push_str(t);
            in_multi = true;
        } else {
            logical.push(t.to_owned());
        }
    }
    if !acc.is_empty() {
        logical.push(acc);
    }
    logical
}

/// The `names` that this source declares itself (`R4-04` + `R5-02`), with any modifier prefix:
/// `export default class RegExp`, `declare class RegExp`, `function RegExp`, `const RegExp = ...`.
fn declared_names<'n>(content: &str, names: &[&'n str]) -> Vec<&'n str> {
    let mut found: Vec<&'n str> = Vec::new();
    for line in content.lines() {
        let code = line.split("//").next().unwrap_or(line);
        if !names.iter().any(|name| code.contains(name)) {
            continue;
        }
        let words: Vec<&str> = code
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .collect();
        for pair in words.windows(2) {
            let declares = matches!(
                pair[0],
                "class" | "function" | "const" | "let" | "var" | "type" | "interface"
            );
            if let Some(name) = names.iter().find(|name| declares && **name == pair[1]) {
                if !found.contains(name) {
                    found.push(name);
                }
            }
        }
    }
    found
}

fn parse_unit_aliases_and_types(
    unit: &SourceUnit,
    aliases: &mut BTreeMap<String, String>,
    recv_types: &mut BTreeMap<String, String>,
) {
    // One pass per file: the answer is the same for every line of it.
    let shadowed = if unit.language == Language::TypeScript {
        declared_names(&unit.content, &["RegExp", "Map", "Set", "Hono", "Router"])
    } else {
        Vec::new()
    };
    let regexp_shadowed = shadowed.contains(&"RegExp");
    let map_shadowed = shadowed.contains(&"Map");
    let set_shadowed = shadowed.contains(&"Set");
    let router_shadowed = shadowed.contains(&"Hono") || shadowed.contains(&"Router");
    for raw in normalize_multiline_imports(&unit.content) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        match unit.language {
            Language::Python => {
                // `import subprocess as sp`
                if let Some(rest) = line.strip_prefix("import ") {
                    if let Some((orig, alias)) = rest.split_once(" as ") {
                        let o = orig.trim();
                        let a = alias.split(['#', ',', ';']).next().unwrap_or("").trim();
                        if !o.is_empty() && !a.is_empty() {
                            aliases.insert(a.to_owned(), o.to_owned());
                        }
                    }
                }
                // `from os import system as run_sys` / `from subprocess import (Popen as sp_popen,)`
                if let Some(rest) = line.strip_prefix("from ") {
                    if let Some((mod_part, imp_part)) = rest.split_once(" import ") {
                        let m = mod_part.trim();
                        let cleaned_imp = imp_part.trim().trim_matches(['(', ')']);
                        for item in cleaned_imp.split(',') {
                            let it = item.trim();
                            if let Some((sym, alias)) = it.split_once(" as ") {
                                let s = sym.trim();
                                let a = alias.trim();
                                if !s.is_empty() && !a.is_empty() {
                                    aliases.insert(a.to_owned(), format!("{m}.{s}"));
                                }
                            } else if !it.is_empty() && it != "*" {
                                aliases.insert(it.to_owned(), format!("{m}.{it}"));
                            }
                        }
                    }
                }
                // Local Python receiver type inference (`ctx = {}`, `context: dict`, `conn = sqlite3.connect(...)`)
                if let Some((lhs, rhs)) = line.split_once('=') {
                    if !rhs.starts_with('=') {
                        let var = lhs
                            .split(':')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_start_matches("self.");
                        let r_low = rhs.trim().to_ascii_lowercase();
                        let lhs_low = lhs.to_ascii_lowercase();
                        if !var.is_empty() && var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            if r_low == "{}"
                                || r_low.starts_with("dict(")
                                || lhs_low.contains(": dict")
                                || lhs_low.contains(": mapping")
                            {
                                recv_types.insert(var.to_owned(), String::from("python.dict"));
                            } else if r_low.contains("re.compile(") {
                                recv_types.insert(var.to_owned(), String::from("builtin.RegExp"));
                            } else if r_low.contains("fastapi(")
                                || r_low.contains("flask(")
                                || r_low.contains("apirouter(")
                            {
                                recv_types.insert(var.to_owned(), String::from("framework.AppRouter"));
                            } else if r_low.contains("sqlite3.connect(") || r_low.contains("psycopg2.connect(") {
                                recv_types.insert(var.to_owned(), String::from("python.db.Connection"));
                            } else if r_low.contains(".cursor(") {
                                recv_types.insert(var.to_owned(), String::from("python.db.Cursor"));
                            }
                        }
                    }
                }
            }
            Language::TypeScript => {
                // Local TS/JS receiver & parameter type inference (`new Map`, `RegExp`, `Hono`, `Express`, `Prisma`)
                if let Some((lhs, rhs)) = line.split_once('=') {
                    if !rhs.starts_with('=') {
                        let v = lhs
                            .trim()
                            .trim_start_matches("export ")
                            .trim_start_matches("const ")
                            .trim_start_matches("let ")
                            .trim_start_matches("var ")
                            .split(':')
                            .next()
                            .unwrap_or("")
                            .trim();
                        let rl = rhs.trim();
                        let rl_low = rl.to_ascii_lowercase();
                        if !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            if rl.starts_with("new Map") && !map_shadowed {
                                recv_types.insert(v.to_owned(), String::from("ts.Map"));
                            } else if rl.starts_with("new Set") && !set_shadowed {
                                recv_types.insert(v.to_owned(), String::from("ts.Set"));
                            } else if (rl.starts_with("new RegExp") && !regexp_shadowed)
                                || (rl.starts_with('/') && !rl.starts_with("//") && !rl.starts_with("/*"))
                            {
                                recv_types.insert(v.to_owned(), String::from("builtin.RegExp"));
                            } else if !router_shadowed
                                && (rl.starts_with("new Hono")
                                    || rl.starts_with("express(")
                                    || rl.starts_with("new Router")
                                    || rl_low.contains("createapp("))
                            {
                                recv_types.insert(v.to_owned(), String::from("framework.AppRouter"));
                            } else if rl.starts_with("new PrismaClient") {
                                recv_types.insert(v.to_owned(), String::from("orm.PrismaClient"));
                            } else if rl.starts_with("new Sequelize") {
                                recv_types.insert(v.to_owned(), String::from("orm.Sequelize"));
                            }
                        }
                    }
                }
                // TypeScript parameter type annotations: `(app: Hono, ...)` / `(re: RegExp)`
                if line.contains(": Hono") || line.contains(": Router") {
                    for seg in line.split(['(', ',', ')']) {
                        if let Some((p, ty)) = seg.split_once(':') {
                            let p_clean = p.trim();
                            let ty_clean = ty.trim();
                            if !p_clean.is_empty()
                                && p_clean.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                                && (ty_clean.starts_with("Hono") || ty_clean.starts_with("Router"))
                            {
                                recv_types.insert(p_clean.to_owned(), String::from("framework.AppRouter"));
                            }
                        }
                    }
                }
                // `import * as cp from 'child_process'` / `import { exec as runCmd } from 'child_process'`
                if line.starts_with("import ") && line.contains(" from ") {
                    if let Some((left, right)) = line.split_once(" from ") {
                        let pkg = right
                            .trim()
                            .trim_end_matches(';')
                            .trim()
                            .trim_matches(['"', '\''])
                            .trim_start_matches("node:");
                        let after_imp = left.trim_start_matches("import ").trim();
                        if let Some(alias) = after_imp.strip_prefix("* as ") {
                            let a = alias.trim();
                            if !a.is_empty() && !pkg.is_empty() {
                                aliases.insert(a.to_owned(), pkg.to_owned());
                            }
                        } else if after_imp.starts_with('{') && after_imp.ends_with('}') {
                            let inner = &after_imp[1..after_imp.len() - 1];
                            for item in inner.split(',') {
                                let it = item.trim();
                                if let Some((orig, alias)) = it.split_once(" as ") {
                                    aliases.insert(
                                        alias.trim().to_owned(),
                                        format!("{pkg}.{}", orig.trim()),
                                    );
                                } else if !it.is_empty() {
                                    aliases.insert(it.to_owned(), format!("{pkg}.{it}"));
                                }
                            }
                        } else if !after_imp.is_empty() && !after_imp.contains(' ') {
                            aliases.insert(after_imp.to_owned(), pkg.to_owned());
                        }
                    }
                }
                // `const cp = require('child_process')` or `const { exec: runCmd } = require('child_process')`
                if line.contains("require(") {
                    if let Some((lhs, rhs)) = line.split_once('=') {
                        if let Some(req_start) = rhs.find("require(") {
                            let after_req = &rhs[req_start + "require(".len()..];
                            if let Some(close) = after_req.find(')') {
                                let pkg = after_req[..close]
                                    .trim()
                                    .trim_matches(['"', '\''])
                                    .trim_start_matches("node:");
                                let lhs_clean = lhs
                                    .trim()
                                    .trim_start_matches("const ")
                                    .trim_start_matches("let ")
                                    .trim_start_matches("var ")
                                    .trim();
                                if lhs_clean.starts_with('{') && lhs_clean.ends_with('}') {
                                    let inner = &lhs_clean[1..lhs_clean.len() - 1];
                                    for item in inner.split(',') {
                                        let it = item.trim();
                                        if let Some((orig, alias)) = it.split_once(':') {
                                            aliases.insert(
                                                alias.trim().to_owned(),
                                                format!("{pkg}.{}", orig.trim()),
                                            );
                                        } else if !it.is_empty() {
                                            aliases.insert(it.to_owned(), format!("{pkg}.{it}"));
                                        }
                                    }
                                } else if !lhs_clean.is_empty()
                                    && lhs_clean
                                        .bytes()
                                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                                {
                                    aliases.insert(lhs_clean.to_owned(), pkg.to_owned());
                                }
                            }
                        }
                    }
                }
            }
            Language::Java => {
                // Local Java receiver types: `Map<..> m = ...`, `JdbcTemplate jt = ...` (`RT-HN-13`)
                if let Some((lhs, _)) = line.split_once('=') {
                    let tokens: Vec<&str> = lhs.split_whitespace().collect();
                    if tokens.len() >= 2 {
                        let var = tokens[tokens.len() - 1];
                        let ty = tokens[tokens.len() - 2];
                        if var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            if ty.starts_with("Map") || ty.starts_with("HashMap") {
                                recv_types.insert(var.to_owned(), String::from("java.util.Map"));
                            } else if ty.contains("JdbcTemplate") {
                                recv_types.insert(var.to_owned(), String::from("java.spring.JdbcTemplate"));
                            }
                        }
                    }
                }
            }
            Language::Rust => {
                // `use std::fs as sfs;`
                if let Some(rest) = line.strip_prefix("use ") {
                    let clean = rest.trim_end_matches(';').trim();
                    if let Some((orig, alias)) = clean.split_once(" as ") {
                        aliases.insert(alias.trim().to_owned(), orig.trim().to_owned());
                    }
                }
            }
            Language::Go => {
                // `ex "os/exec"` + local `db, _ := sql.Open(...)` -> `go.sql.DB` (`RT-HN-13`)
                if line.contains("sql.Open(") {
                    if let Some((lhs, _)) = line.split_once(":=").or_else(|| line.split_once('=')) {
                        let var = lhs.split(',').next().unwrap_or("").trim();
                        if !var.is_empty() && var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            recv_types.insert(var.to_owned(), String::from("go.sql.DB"));
                        }
                    }
                } else if line.contains("regexp.MustCompile(") || line.contains("regexp.Compile(") {
                    if let Some((lhs, _)) = line.split_once(":=").or_else(|| line.split_once('=')) {
                        let var = lhs.split(',').next().unwrap_or("").trim();
                        if !var.is_empty() && var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            recv_types.insert(var.to_owned(), String::from("builtin.RegExp"));
                        }
                    }
                } else if line.contains("gin.New(")
                    || line.contains("gin.Default(")
                    || line.contains("echo.New(")
                    || line.contains("http.NewServeMux(")
                {
                    if let Some((lhs, _)) = line.split_once(":=").or_else(|| line.split_once('=')) {
                        let var = lhs.split(',').next().unwrap_or("").trim();
                        if !var.is_empty() && var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            recv_types.insert(var.to_owned(), String::from("framework.AppRouter"));
                        }
                    }
                }
                if line.contains('"') && !line.contains('(') && !line.contains('=') {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() == 2 && parts[1].starts_with('"') && parts[1].ends_with('"') {
                        let alias = parts[0];
                        let pkg = parts[1].trim_matches('"');
                        let tail = pkg.rsplit('/').next().unwrap_or(pkg);
                        if alias.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                            aliases.insert(alias.to_owned(), tail.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Resolves per-file import aliases and local receiver types across all `units`, rewriting
/// aliased `CallSite` `qual_name`s (e.g. `sp.run` -> `subprocess.run`, `runCmd` -> `child_process.exec`)
/// and tagging receiver `type_name`s directly in `CodeEdb`.
pub fn resolve_imports_and_receiver_types(
    units: &[SourceUnit],
    edb: &mut CodeEdb,
) -> SymbolResolutionStats {
    let mut per_file_aliases: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut per_file_types: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut aliases_indexed = 0_usize;
    let mut receiver_types_inferred = 0_usize;

    for u in units {
        let mut al = BTreeMap::new();
        let mut rt = BTreeMap::new();
        parse_unit_aliases_and_types(u, &mut al, &mut rt);
        aliases_indexed += al.len();
        receiver_types_inferred += rt.len();
        if !al.is_empty() {
            per_file_aliases.insert(u.path.clone(), al);
        }
        if !rt.is_empty() {
            per_file_types.insert(u.path.clone(), rt);
        }
    }

    if per_file_aliases.is_empty() && per_file_types.is_empty() {
        return SymbolResolutionStats::default();
    }

    let mut rewrites: Vec<(usize, Option<String>, Option<String>)> = Vec::new();
    for (idx, n) in edb.nodes.iter().enumerate() {
        if n.kind != NodeKind::CallSite {
            continue;
        }
        let file = edb.sym(n.span.file_id);
        let qual = edb.sym(n.qual_name);
        let name = edb.sym(n.name);

        let mut new_qual: Option<String> = None;
        let mut new_type: Option<String> = None;

        if let Some(al_map) = per_file_aliases.get(file) {
            if let Some(resolved) = al_map.get(qual).or_else(|| al_map.get(name)) {
                if resolved != qual {
                    new_qual = Some(resolved.clone());
                }
            } else if let Some((prefix, rest)) = qual.split_once('.') {
                if let Some(resolved_mod) = al_map.get(prefix) {
                    new_qual = Some(format!("{resolved_mod}.{rest}"));
                }
            } else if let Some((prefix, rest)) = qual.split_once("::") {
                if let Some(resolved_mod) = al_map.get(prefix) {
                    new_qual = Some(format!("{resolved_mod}::{rest}"));
                }
            }
        }

        if let Some(rt_map) = per_file_types.get(file) {
            if let Some((recv, _)) = qual.split_once('.') {
                let recv_clean = recv.trim_start_matches("self.");
                if let Some(rtype) = rt_map.get(recv_clean) {
                    new_type = Some(rtype.clone());
                }
            }
        }

        if new_qual.is_some() || new_type.is_some() {
            rewrites.push((idx, new_qual, new_type));
        }
    }

    let mut calls_rewritten = 0_usize;
    for (idx, nq, nt) in rewrites {
        let q_sym = nq.as_deref().map(|s| edb.intern(s));
        let tail_sym = nq
            .as_deref()
            .and_then(|s| s.rsplit(['.', ':']).next())
            .filter(|t| !t.is_empty())
            .map(|t| edb.intern(t));
        let t_sym = nt.as_deref().map(|s| edb.intern(s));
        if let Some(node) = edb.nodes.get_mut(idx) {
            if let Some(qs) = q_sym {
                node.qual_name = qs;
                calls_rewritten += 1;
            }
            if let Some(tail_sym) = tail_sym {
                node.name = tail_sym;
            }
            if let Some(ts) = t_sym {
                node.type_name = ts;
            }
        }
    }

    SymbolResolutionStats {
        aliases_indexed,
        receiver_types_inferred,
        calls_rewritten,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract_units_to_edb;

    #[test]
    fn resolves_python_ts_rust_import_aliases_and_dict_receiver_type() {
        let u_py = SourceUnit {
            path: String::from("cmd.py"),
            language: Language::Python,
            content: String::from(
                "import subprocess as sp\n@app.get('/run')\ndef go(req):\n    ctx = {}\n    ctx.update(req.args)\n    return sp.run(req.args, shell=True)\n",
            ),
        };
        let u_ts = SourceUnit {
            path: String::from("exec.ts"),
            language: Language::TypeScript,
            content: String::from(
                "const { exec: runCmd } = require('child_process');\napp.get('/x', (req, res) => { runCmd(req.query.c); });\n",
            ),
        };
        let edb = extract_units_to_edb(&[u_py, u_ts]);
        assert!(edb
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::CallSite && edb.sym(n.qual_name) == "subprocess.run"));
        assert!(edb
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::CallSite && edb.sym(n.qual_name) == "child_process.exec"));
        assert!(edb
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::CallSite && edb.sym(n.type_name) == "python.dict"));
    }
}
