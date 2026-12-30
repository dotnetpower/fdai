// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic Library-Boundary Real-World CVE Security Engine (`#![forbid(unsafe_code)]`).
//!
//! Detects high-impact vulnerabilities in public library APIs that do NOT have HTTP servlet/Express
//! entrypoints (closing the gap between web-app benchmarks and wild OSS CVEs such as Zip Slip,
//! Prototype Pollution, Java EL/OGNL/SpEL/ScriptEngine RCE, JS `child_process` template-literal
//! command injection, and JS/Java `new Function`/`vm` code injection):
//! - Java Zip Slip (`CWE-22`) with canonical/normalized prefix-containment guard precision
//! - Java Expression Language / OGNL / SpEL / MVEL / Groovy / ScriptEngine RCE (`CWE-94`)
//! - JavaScript/TypeScript Prototype Pollution (`CWE-1321`) with `__proto__`/`constructor` guard precision
//! - JavaScript/TypeScript Archive Zip Slip (`CWE-22`) with `path.resolve().startsWith()` guard precision
//! - JavaScript/TypeScript Library `child_process.exec`/`execSync` Command Injection (`CWE-78`)
//! - JavaScript/TypeScript Library `new Function`/`vm.runIn*` Code Injection (`CWE-94`)

use std::collections::BTreeMap;

use analyzer_edb::{CodeEdb, Language, NodeKind, SymId};

/// `(node_id, rule_id, cwe_id, title, severity)` hit produced by the library CVE pass.
pub type LibraryCveHit = (u32, &'static str, &'static str, &'static str, &'static str);

fn is_const_only_call_arg(snip: &str, open_pat: &str) -> bool {
    let Some((_, rest)) = snip.split_once(open_pat) else {
        return false;
    };
    let arg = rest.trim();
    if (arg.starts_with('"') && !arg.contains(" + ") && !arg.contains("${"))
        || (arg.starts_with('\'') && !arg.contains(" + ") && !arg.contains("${"))
    {
        // Only treat as constant if closing quote comes before any `+` or `,` dynamic concat
        let q = arg.as_bytes()[0] as char;
        if let Some(end) = arg[1..].find(q) {
            let tail = arg[end + 2..].trim();
            return tail.starts_with(')') || tail.starts_with(',');
        }
    }
    false
}

/// Evaluates Java and JS/TS library-boundary vulnerability classes across `edb`.
#[must_use]
pub fn evaluate_library_cve_security(edb: &CodeEdb) -> Vec<LibraryCveHit> {
    let mut java_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    let mut js_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();

    for n in &edb.nodes {
        match n.language {
            Language::Java => java_by_file.entry(n.span.file_id).or_default().push(n.id),
            Language::TypeScript => js_by_file.entry(n.span.file_id).or_default().push(n.id),
            _ => {}
        }
    }

    let mut hits: Vec<LibraryCveHit> = Vec::new();

    // ─── Java Library CVE Rules ────────────────────────────────────────────────────────
    for file_nodes in java_by_file.values() {
        let mut has_archive_entry = false;
        let mut has_zip_slip_guard = false;
        let mut has_simple_eval_ctx = false;
        let mut has_el_allowlist = false;

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            if sl.contains("zipentry")
                || sl.contains("tararchiveentry")
                || sl.contains("jarentry")
                || sl.contains("archiveentry")
                || ql.contains("getnextentry")
                || ql.contains("getnexttarentry")
                || ql.contains("getnextzipentry")
            {
                has_archive_entry = true;
            }
            if (sl.contains("getcanonicalpath") || sl.contains("getcanonicalfile") || sl.contains(".normalize("))
                && sl.contains("startswith(")
            {
                has_zip_slip_guard = true;
            }
            if sl.contains("getcanonicalpath") && sl.contains("dest") {
                has_zip_slip_guard = true;
            }
            if sl.contains("contains(\"..\")") && (sl.contains("throw ") || sl.contains("continue") || sl.contains("return")) {
                has_zip_slip_guard = true;
            }
            if sl.contains("simpleevaluationcontext") {
                has_simple_eval_ctx = true;
            }
            if sl.contains("allowed") && sl.contains("contains(") {
                has_el_allowlist = true;
            }
        }

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            if n.kind != NodeKind::CallSite && n.kind != NodeKind::AllocSite && n.kind != NodeKind::Expr {
                continue;
            }
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();

            // 1. Java Zip Slip (CWE-22): archive entry name used in File/Path construction without canonical prefix guard
            if has_archive_entry
                && !has_zip_slip_guard
                && (sl.contains("getname()") || sl.contains("entryname"))
                && (sl.contains("new file(")
                    || sl.contains("paths.get(")
                    || sl.contains("path.of(")
                    || sl.contains(".resolve(")
                    || sl.contains("fileoutputstream("))
            {
                hits.push((
                    nid,
                    "fdai-ql/java-zip-slip",
                    "CWE-22",
                    "Archive extraction (Zip Slip) writes entry path without canonical destination prefix check",
                    "error",
                ));
            }

            // 2. Java Expression Language / OGNL / SpEL / MVEL / Groovy / ScriptEngine RCE (CWE-94)
            if !has_el_allowlist {
                let is_ognl = ql.contains("ognl.getvalue")
                    || ql.contains("ognl.setvalue")
                    || ql.contains("ognl.parseexpression")
                    || sl.contains("ognl.getvalue(")
                    || sl.contains("ognl.parseexpression(");
                let is_spel = !has_simple_eval_ctx
                    && (ql.contains("parseexpression") || sl.contains("spelexpressionparser"))
                    && !is_const_only_call_arg(sn, "parseExpression(");
                let is_mvel_or_groovy = ql.contains("mvel.eval")
                    || sl.contains("mvel.eval(")
                    || ql.contains("groovyshell.evaluate")
                    || sl.contains("groovyshell(")
                    || (ql.contains("scriptengine") && ql.contains(".eval") && !is_const_only_call_arg(sn, ".eval("));
                if is_ognl || is_spel || is_mvel_or_groovy {
                    hits.push((
                        nid,
                        "fdai-ql/java-el-code-injection",
                        "CWE-94",
                        "Unsafe dynamic expression/script evaluation (OGNL/SpEL/MVEL/Groovy/ScriptEngine)",
                        "error",
                    ));
                }
            }
        }
    }

    // ─── JavaScript / TypeScript Library CVE Rules ─────────────────────────────────────
    for file_nodes in js_by_file.values() {
        let mut has_proto_guard = false;
        let mut has_key_loop_or_split = false;
        let mut has_child_process_import = false;
        let mut has_js_archive_entry = false;
        let mut has_js_zip_guard = false;
        let mut has_cmd_allowlist = false;

        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            if sl.contains("__proto__")
                || sl.contains("isprototypepolluting")
                || sl.contains("object.create(null)")
                || (sl.contains("constructor") && sl.contains("prototype") && (sl.contains("===") || sl.contains("includes(")))
            {
                has_proto_guard = true;
            }
            if sl.contains("for (") && sl.contains(" in ")
                || sl.contains("object.keys(")
                || sl.contains("object.entries(")
                || sl.contains(".split('.')")
                || sl.contains(".split(\".\")")
            {
                has_key_loop_or_split = true;
            }
            if sl.contains("require('child_process')")
                || sl.contains("require(\"child_process\")")
                || sl.contains("from 'child_process'")
                || sl.contains("from \"child_process\"")
                || sl.contains("from 'node:child_process'")
                || sl.contains("from \"node:child_process\"")
            {
                has_child_process_import = true;
            }
            if sl.contains("parseint(") || sl.contains(": number") {
                has_cmd_allowlist = true;
            }
            if sl.contains("entryname") || sl.contains("entry.path") || sl.contains("header.name") {
                has_js_archive_entry = true;
            }
            if (sl.contains("path.resolve(") || sl.contains("path.normalize(")) && sl.contains(".startswith(") {
                has_js_zip_guard = true;
            }
            if (sl.contains("allowed") || sl.contains("whitelist")) && (sl.contains("includes(") || sl.contains("has(")) {
                has_cmd_allowlist = true;
            }
        }

        // 1. JS/TS Prototype Pollution (CWE-1321): a computed key selects the object that is written.
        if has_key_loop_or_split && !has_proto_guard {
            hits.extend(prototype_write_node(edb, file_nodes).map(|nid| {
                (
                    nid,
                    "fdai-ql/js-library-prototype-pollution",
                    "CWE-1321",
                    "Dynamic property assignment in recursive merge/path-setter without __proto__/constructor guard",
                    "error",
                )
            }));
        }
        for &nid in file_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);

            // 2. JS/TS Archive Zip Slip (CWE-22)
            if has_js_archive_entry
                && !has_js_zip_guard
                && (sl.contains("path.join(") || sl.contains("fs.writefile") || sl.contains("createwritestream("))
                && (sl.contains("entryname") || sl.contains("entry.path") || sl.contains("header.name"))
            {
                hits.push((
                    nid,
                    "fdai-ql/js-zip-slip",
                    "CWE-22",
                    "JavaScript archive extraction writes entry path without path.resolve().startsWith() check",
                    "error",
                ));
            }

            // 3. JS/TS Library `child_process.exec`/`execSync` Command Injection (CWE-78)
            //    Explicitly excludes `RegExp.exec` (`ty != "builtin.RegExp"` and requires `child_process` import).
            if has_child_process_import
                && !has_cmd_allowlist
                && n.kind == NodeKind::CallSite
                && ty != "builtin.RegExp"
                && (ql.ends_with(".exec")
                    || ql.ends_with(".execsync")
                    || ql == "exec"
                    || ql == "execsync")
                && (sl.contains("${") || sl.contains(" + "))
                && !is_const_only_call_arg(sn, "exec(")
                && !is_const_only_call_arg(sn, "execSync(")
            {
                hits.push((
                    nid,
                    "fdai-ql/js-library-cmdi",
                    "CWE-78",
                    "Shell command constructed dynamically in child_process.exec/execSync library call",
                    "error",
                ));
            }

            // 4. JS/TS Library Code Injection via `new Function(...)` or `vm.runIn*` (CWE-94)
            if n.kind == NodeKind::CallSite
                && !has_cmd_allowlist
                && ((sl.contains("new function(") && !is_const_only_call_arg(sn, "Function("))
                    || ((ql.contains("vm.runinnewcontext")
                        || ql.contains("vm.runinthiscontext")
                        || ql.contains("vm.runincontext"))
                        && !is_const_only_call_arg(sn, "Context(")))
            {
                hits.push((
                    nid,
                    "fdai-ql/js-library-code-injection",
                    "CWE-94",
                    "Dynamic code execution via new Function() or Node.js vm.runIn*Context()",
                    "error",
                ));
            }
        }
    }

    hits
}

/// The innermost node on the first line of the file that writes through a computed member.
fn prototype_write_node(edb: &CodeEdb, file_nodes: &[u32]) -> Option<u32> {
    let nodes = || file_nodes.iter().filter_map(|id| edb.nodes.get(*id as usize));
    let file_id = nodes().next()?.span.file_id;
    let Some(src) = edb.file_sources.get(&file_id) else {
        return nodes()
            .filter(|n| !crate::js_source_judge::inherited_member_writes(edb.sym(n.code_snippet)).is_empty())
            .min_by_key(|n| edb.sym(n.code_snippet).len())
            .map(|n| n.id);
    };
    crate::js_source_judge::inherited_member_writes(src).into_iter().find_map(|line| {
        nodes()
            .filter(|n| n.span.start_line <= line && line <= n.span.end_line)
            .min_by_key(|n| (n.span.end_line - n.span.start_line, line - n.span.start_line, edb.sym(n.code_snippet).len()))
            .map(|n| n.id)
    })
}
