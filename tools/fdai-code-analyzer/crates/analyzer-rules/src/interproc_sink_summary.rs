//! Bottom-Up Interprocedural Sink Summary Propagation & Structural Sink Inference (`interproc_sink_summary.rs`).
//!
//! Generalizes zero-shot sink detection beyond fixed callee-name catalogs to unseen frameworks,
//! internal repository wrappers, and arbitrary third-party packages:
//! 1. **Structural / Argument-Morphology Sink Inference**: infers sink capability from call-site
//!    syntax & argument structure (dynamic SQL clause assembly, shell meta-command assembly,
//!    unguarded nested dynamic property writes `dst[k1][k2] = val`, unsafe deserialization/template/XXE).
//! 2. **Bottom-Up Interprocedural Sink Summary Propagation**: bounded fixed-point propagation
//!    (`depth <= 4`, cycle-safe) over `edb.functions` and `edb.dfg_rev_csr`. If an internal helper
//!    function `F` forwards a parameter without a dominating domain-exact barrier into a known or
//!    inferred sink (or another summarized wrapper `G`), `F` inherits that `UniversalSinkPillar` so
//!    any caller passing untrusted input into `F` is caught zero-shot.
//!
//! Constitutional invariants: `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`,
//! O(N) bounded budgets, zero benchmark identifiers, zero unsafe code.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, Language, NodeKind};

use crate::hot_causal_generalizer::{
    classify_unseen_sink, is_domain_exact_causal_barrier, UniversalSinkPillar,
};

/// Maximum bottom-up wrapper propagation hops (cycle-safe, O(N)).
pub const MAX_INTERPROC_SUMMARY_DEPTH: u8 = 4;
/// Maximum reverse-BFS steps inside a function body when verifying param -> sink reachability.
const MAX_LOCAL_REACH_VISITS: usize = 64;

/// Propagated interprocedural sink capability summary for an internal repository function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FunctionSinkSummary {
    pub fn_node_id: u32,
    pub sink_node_id: u32,
    pub pillar: UniversalSinkPillar,
    pub depth: u8,
}

/// Maps well-known stdlib/runtime low-level sinks (language-agnostic) to a `UniversalSinkPillar`
/// so internal repository wrappers around them propagate sink summaries upward.
#[must_use]
pub fn classify_primitive_sink_callee(
    name: &str,
    qual_name: &str,
    snippet: &str,
) -> Option<UniversalSinkPillar> {
    if let Some(p) = classify_unseen_sink(name, qual_name, snippet) {
        return Some(p);
    }
    let bare = name.rsplit(['.', ':', '/']).next().unwrap_or(name).to_ascii_lowercase();
    let ql = qual_name.to_ascii_lowercase();
    let sl = snippet.to_ascii_lowercase();

    // 1. OS Command Execution primitives (polyglot: C/Python/JS/TS/Java/PHP/Ruby)
    //    Non-shell array APIs (`execFileSync`/`spawnSync`) require explicit `shell: true`!
    let has_shell_opt = sl.contains("shell: true") || sl.contains("shell:true") || sl.contains("shell=true");
    if matches!(bare.as_str(), "system" | "popen" | "execsync" | "shell_exec" | "passthru")
        || (matches!(bare.as_str(), "execfilesync" | "spawnsync" | "spawn" | "execfile") && has_shell_opt)
        || (bare == "exec" && (ql.contains("child_process") || sl.contains("child_process") || ql.contains("runtime") || sl.contains("getruntime")))
        || (bare == "start" && (ql.contains("processbuilder") || sl.contains("processbuilder")))
        || (bare == "run" && sl.contains("shell=true"))
    {
        return Some(UniversalSinkPillar::CommandExec);
    }

    // 2. SQL query execution primitives (requires dynamic query composition for generic `execute`/`query`)
    if matches!(bare.as_str(), "execute" | "executemany" | "executescript" | "rawquery" | "queryraw" | "executequery")
        && has_dynamic_sql_morphology(&sl)
    {
        return Some(UniversalSinkPillar::SqlQuery);
    }

    // 3. Dynamic Code / Template / Expression / Reflection / JNDI Evaluation primitives
    if matches!(
        bare.as_str(),
        "eval" | "execfile" | "runinthiscontext" | "runinnewcontext" | "runincontext" | "from_string"
    ) || (bare == "function" && sl.contains("new function("))
        || (bare == "lookup" && (ql.contains("initialcontext") || ql.contains("jndi") || sl.contains("initialcontext")))
        || (bare == "forname" && (ql.contains("class") || sl.contains("class.forname")))
        || (bare == "import_module" && (ql.contains("importlib") || sl.contains("importlib")))
        || (bare == "parseexpression" && (ql.contains("spel") || sl.contains("spelexpressionparser")))
        || (bare == "getvalue" && (ql.contains("ognl") || sl.contains("ognl.")))
        || (bare == "evaluate" && (ql.contains("groovyshell") || ql.contains("mvel") || sl.contains("groovyshell")))
    {
        return Some(UniversalSinkPillar::CodeEval);
    }

    // 3b. Dynamic Path I/O primitives (Java/JS/Python wrappers without canonical/realpath guard)
    if (matches!(bare.as_str(), "readallbytes" | "readstring" | "newinputstream")
        && (ql.contains("files") || sl.contains("files."))
        && !sl.contains("normalize()")
        && !sl.contains("startswith("))
        || (bare == "sendfile" && !sl.contains("realpath") && !sl.contains("resolve("))
    {
        return Some(UniversalSinkPillar::PathIO);
    }

    // 4. Unsafe Deserialization primitives
    if (bare == "loads" && (ql.contains("pickle") || sl.contains("pickle")))
        || (bare == "load"
            && (ql.contains("yaml") || sl.contains("yaml."))
            && !sl.contains("safe_load")
            && !sl.contains("safeloader")
            && !sl.contains("safeconstructor"))
        || matches!(bare.as_str(), "unserialize" | "readobject")
        || (bare == "readobject" && (ql.contains("xmldecoder") || sl.contains("xmldecoder")))
    {
        return Some(UniversalSinkPillar::UnsafeDeser);
    }

    // 5. XML External Entity primitives
    if matches!(bare.as_str(), "fromstring" | "parsestring" | "parsexml")
        && (ql.contains("xml") || ql.contains("etree") || sl.contains("xml") || sl.contains("etree"))
        && !sl.contains("defusedxml")
        && !sl.contains("resolve_entities=false")
    {
        return Some(UniversalSinkPillar::XmlParse);
    }

    None
}

/// Checks whether a call snippet carries dynamic SQL assembly morphology (SQL DDL/DML keyword +
/// string concatenation, interpolation, or format specifier — never parameterized `?` / `$1`).
#[must_use]
pub fn has_dynamic_sql_morphology(snippet_low: &str) -> bool {
    let has_sql_kw = (snippet_low.contains("select ") && snippet_low.contains(" from "))
        || snippet_low.contains("insert into ")
        || (snippet_low.contains("update ") && snippet_low.contains(" set "))
        || snippet_low.contains("delete from ");
    if !has_sql_kw {
        return false;
    }
    let is_dynamic = snippet_low.contains(" + ")
        || snippet_low.contains("\"+")
        || snippet_low.contains("'+")
        || snippet_low.contains("+\"")
        || snippet_low.contains("+'")
        || snippet_low.contains("${")
        || snippet_low.contains("#{")
        || snippet_low.contains("f\"")
        || snippet_low.contains("f'")
        || snippet_low.contains(".format(")
        || snippet_low.contains("%s")
        || snippet_low.contains("format!");
    let is_parameterized = snippet_low.contains("?,")
        || snippet_low.contains("= ?")
        || snippet_low.contains("$1")
        || snippet_low.contains("preparedstatement");
    is_dynamic && !is_parameterized
}

/// Pure string formatters, loggers, and non-executing builders that MUST NEVER be inferred as
/// structural SQL/OS-command execution sinks merely because their string arguments mention SQL/shell.
#[inline]
fn is_non_exec_formatter_or_logger(bare_low: &str) -> bool {
    matches!(
        bare_low,
        "sprintf"
            | "snprintf"
            | "printf"
            | "fprintf"
            | "format"
            | "concat"
            | "join"
            | "println"
            | "print"
            | "log"
            | "debug"
            | "info"
            | "warn"
            | "error"
            | "errorf"
            | "fatalf"
            | "panicf"
            | "write"
            | "writestring"
            | "append"
            | "new"
    )
}

/// Structural / Argument-Morphology Sink Inference for completely unseen callee names or
/// expression nodes (zero callee-name catalog required).
#[must_use]
pub fn infer_structural_sink_pillar(
    edb: &CodeEdb,
    node: &analyzer_edb::EdbNode,
) -> Option<UniversalSinkPillar> {
    let name = edb.sym(node.name);
    let bare_low = name.rsplit(['.', ':', '/']).next().unwrap_or(name).to_ascii_lowercase();
    if is_non_exec_formatter_or_logger(&bare_low) {
        return None;
    }
    let qual = edb.sym(node.qual_name);
    let snip = edb.sym(node.code_snippet);
    let sl = snip.to_ascii_lowercase();

    // Never re-infer a sink that the frontend AST has already proven sanitized for that domain!
    let has_ast_dom = |dom: &str| {
        edb.interner
            .get(dom)
            .is_some_and(|dsym| node.sanitizer_domains.contains(&dsym))
    };

    // 1. Dynamic SQL syntax inside any call-site argument (e.g., `db.send("SELECT * FROM u WHERE id=" + uid)`)
    //    Requires the callee itself to be a non-standard/unseen sink (skip Go/Rust AST-guarded `Query`/`Exec`).
    if node.kind == NodeKind::CallSite && !has_ast_dom("sql") && has_dynamic_sql_morphology(&sl)
        && !(matches!(node.language, Language::Go | Language::Rust)
            && matches!(bare_low.as_str(), "query" | "queryrow" | "exec" | "querycontext" | "execcontext"))
        {
            return Some(UniversalSinkPillar::SqlQuery);
        }

    // 2. Shell meta-command assembly inside any call-site argument (`sh -c`, `cmd /c`, `/bin/sh`)
    if node.kind == NodeKind::CallSite
        && !has_ast_dom("cmd")
        && (sl.contains("sh -c")
            || sl.contains("bash -c")
            || sl.contains("/bin/sh")
            || sl.contains("cmd /c")
            || sl.contains("powershell -c"))
        && (sl.contains('+')
            || sl.contains("${")
            || sl.contains("#{")
            || sl.contains("f\"")
            || sl.contains("f'")
            || sl.contains("%s")
            || sl.contains(".format("))
    {
        return Some(UniversalSinkPillar::CommandExec);
    }

    // 3. JS/TS nested dynamic property write (`dst[k1][k2] = val` / `obj[key] = src[key]`) without
    //    prototype-pollution key guard (`__proto__`, `constructor`, `prototype`, `hasOwnProperty`)
    if node.language == Language::TypeScript
        && !has_ast_dom("proto")
        && matches!(node.kind, NodeKind::Expr | NodeKind::CallSite | NodeKind::Var)
        && has_unguarded_nested_proto_write(&sl)
    {
        return Some(UniversalSinkPillar::ProtoMerge);
    }

    // 4. Dynamic RegExp compilation (`new RegExp(var)` / `re.compile(var)`) without literal pattern or escape barrier
    if matches!(node.kind, NodeKind::CallSite | NodeKind::Expr | NodeKind::Var)
        && (sl.contains("new regexp(")
            || (node.kind == NodeKind::CallSite
                && bare_low == "compile"
                && (qual.to_ascii_lowercase().contains("re.") || sl.contains("re.compile("))))
        && !sl.contains("re.escape(")
        && !sl.contains("escaperegexp(")
        && !sl.contains("regex.escape(")
    {
        if let Some(open) = sl.find("regexp(").map(|i| i + 6).or_else(|| sl.find('(')) {
            let arg = sl[open + 1..].trim_start();
            let is_literal = arg.starts_with('"')
                || arg.starts_with('\'')
                || arg.starts_with("r\"")
                || arg.starts_with("r'")
                || arg.starts_with('/');
            if !is_literal && !arg.starts_with(')') {
                return Some(UniversalSinkPillar::RegexCompile);
            }
        }
    }

    // 5. Dynamic NoSQL `$where` / LDAP `search_s` filter injection without escape barrier
    //    Exclude PHP local variable `$where` (PHP variables start with `$`, not MongoDB `$where` operators).
    if node.kind == NodeKind::CallSite
        && ((node.language != Language::Php
            && sl.contains("$where")
            && (sl.contains('+') || sl.contains("${") || !sl.contains("\"$where\": \"")))
            || (bare_low == "search_s" && !sl.contains("escape_filter_chars")))
        && !sl.contains("sanitizefilter")
        && !sl.contains("mongosanitize")
    {
        return Some(UniversalSinkPillar::NoSqlOrDirectoryQuery);
    }

    // 6. Explicit unseen wrapper morphology
    if node.kind == NodeKind::CallSite {
        if let Some(p) = classify_unseen_sink(name, qual, snip) {
            return Some(p);
        }
    }

    None
}

/// Detects JS/TS unguarded nested dynamic property writes (`dst[k1][k2] = val` or `target[k] = src[k]`)
/// indicative of prototype pollution when `__proto__` / `hasOwnProperty` / `Object.hasOwn` guards are absent.
#[must_use]
pub fn has_unguarded_nested_proto_write(snippet: &str) -> bool {
    let snippet_low = snippet.to_ascii_lowercase();
    let snippet_low = snippet_low.as_str();
    if snippet_low.contains("hasownproperty")
        || snippet_low.contains("object.hasown(")
        || snippet_low.contains("__proto__")
        || snippet_low.contains("constructor")
        || snippet_low.contains("object.create(null)")
        || snippet_low.contains("object.freeze(")
    {
        return false;
    }
    let Some(eq_pos) = snippet_low.find('=') else {
        return false;
    };
    let bytes = snippet_low.as_bytes();
    // Exclude comparison operators `==`, `!=`, `<=`, `>=`, `=>`
    if bytes.get(eq_pos + 1) == Some(&b'=')
        || bytes.get(eq_pos + 1) == Some(&b'>')
        || (eq_pos > 0 && matches!(bytes[eq_pos - 1], b'!' | b'<' | b'>' | b'='))
    {
        return false;
    }
    let lhs = snippet_low[..eq_pos].trim();
    let rhs = snippet_low[eq_pos + 1..].trim();
    if lhs.is_empty()
        || rhs.is_empty()
        || lhs.contains(':')
        || lhs.contains('{')
        || lhs.contains("[]")
    {
        return false;
    }
    // Pattern A: chained dynamic bracket write `a[b][c] = val` (two+ non-numeric subscript indices)
    let bracket_pairs = lhs.matches('[').count();
    let has_dynamic_index = lhs.contains('[')
        && !lhs.contains("['")
        && !lhs.contains("[\"")
        && !lhs.contains("[0]")
        && !lhs.contains("[1]")
        && !lhs.contains("[i]");
    if bracket_pairs >= 2 && has_dynamic_index {
        return true;
    }
    // Pattern B: recursive/merge key copy `dst[key] = src[key]` where both sides use dynamic bracket indexing
    bracket_pairs == 1
        && has_dynamic_index
        && rhs.contains('[')
        && !rhs.contains("['")
        && !rhs.contains("[\"")
        && (lhs.contains("[key]")
            || lhs.contains("[prop]")
            || lhs.contains("[k]")
            || lhs.contains("[part]")
            || lhs.contains("[seg]"))
}

/// Verifies whether any parameter in `param_set` reaches `sink_nid` inside the same function via
/// `edb.dfg_rev_csr` without passing through a dominating domain-exact `unless` barrier.
fn param_reaches_sink_unblocked(
    edb: &CodeEdb,
    sink_nid: u32,
    enclosing_fn: u32,
    param_set: &BTreeSet<u32>,
    cwe_id: &str,
) -> bool {
    if param_set.is_empty() {
        return false;
    }
    if let Some(sn) = edb.nodes.get(sink_nid as usize) {
        let (bar, sp) = is_domain_exact_causal_barrier(edb, sn, cwe_id);
        if bar && !sp {
            return false;
        }
    }
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(sink_nid);
    visited.insert(sink_nid);
    let mut steps = 0usize;

    while let Some(cur) = queue.pop_front() {
        steps += 1;
        if steps > MAX_LOCAL_REACH_VISITS {
            break;
        }
        if cur != sink_nid && param_set.contains(&cur) {
            return true;
        }
        for &prev in edb.dfg_rev_csr.neighbors(cur) {
            let Some(pn) = edb.nodes.get(prev as usize) else {
                continue;
            };
            if pn.enclosing_fn != 0 && pn.enclosing_fn != enclosing_fn && !param_set.contains(&prev) {
                continue;
            }
            let (bar, sp) = is_domain_exact_causal_barrier(edb, pn, cwe_id);
            if bar && !sp {
                continue;
            }
            if visited.insert(prev) {
                queue.push_back(prev);
            }
        }
    }

    // Lexical fallback within the same function when `dfg_rev_csr` has a missing expression edge:
    // check if any parameter name appears directly inside the sink's call arguments.
    if let Some(sn) = edb.nodes.get(sink_nid as usize) {
        let snip = edb.sym(sn.code_snippet);
        if let Some(open) = snip.find('(') {
            let args = &snip[open + 1..];
            for &pid in param_set {
                if let Some(pnode) = edb.nodes.get(pid as usize) {
                    let pname = edb.sym(pnode.name);
                    if pname.len() >= 2 && contains_ident(args, pname) {
                        return true;
                    }
                }
            }
        }
    }

    false
}

fn contains_ident(haystack: &str, ident: &str) -> bool {
    let mut start = 0usize;
    let hb = haystack.as_bytes();
    while let Some(pos) = haystack[start..].find(ident) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !(hb[abs - 1].is_ascii_alphanumeric() || hb[abs - 1] == b'_');
        let after = abs + ident.len();
        let after_ok = after >= hb.len()
            || !(hb[after].is_ascii_alphanumeric() || hb[after] == b'_');
        if before_ok && after_ok {
            return true;
        }
        start = abs + ident.len();
    }
    false
}

/// Computes bottom-up interprocedural sink summaries for internal functions in `edb` up to
/// `MAX_INTERPROC_SUMMARY_DEPTH` hops (cycle-safe, deterministic `BTreeMap` keyed by `fn_node_id`
/// and bare function name).
#[must_use]
pub fn compute_interproc_sink_summaries(
    edb: &CodeEdb,
) -> (BTreeMap<u32, FunctionSinkSummary>, BTreeMap<String, UniversalSinkPillar>) {
    let mut fn_params: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut fn_bare_name: BTreeMap<u32, String> = BTreeMap::new();
    for fm in &edb.functions {
        let mut pset = BTreeSet::new();
        for &pid in &fm.param_node_ids {
            pset.insert(pid);
        }
        fn_params.insert(fm.fn_node_id, pset);
        let bare = edb.sym(fm.bare_name);
        if !bare.is_empty() {
            fn_bare_name.insert(fm.fn_node_id, bare.to_owned());
        }
    }
    // Also collect any `NodeKind::Param` nodes indexed by `enclosing_fn` in case a frontend
    // populated `node.enclosing_fn` without listing them in `FunctionMeta::param_node_ids`.
    // Note: `fn_node_id` can legitimately be `0` in minimal synthetic EDBs!
    const MAX_INTERPROC_SCAN_NODES: usize = 500_000;
    let known_fns: BTreeSet<u32> = fn_params.keys().copied().collect();
    for n in edb.nodes.iter().take(MAX_INTERPROC_SCAN_NODES) {
        if n.kind == NodeKind::Param && (n.enclosing_fn != 0 || known_fns.contains(&0)) {
            fn_params.entry(n.enclosing_fn).or_default().insert(n.id);
        }
    }

    // Group call-sites and structural sink candidates by enclosing function.
    let mut calls_by_fn: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for n in edb.nodes.iter().take(MAX_INTERPROC_SCAN_NODES) {
        if matches!(n.kind, NodeKind::CallSite | NodeKind::Expr)
            && (n.enclosing_fn != 0 || known_fns.contains(&0))
        {
            calls_by_fn.entry(n.enclosing_fn).or_default().push(n.id);
        }
    }

    let mut summaries: BTreeMap<u32, FunctionSinkSummary> = BTreeMap::new();
    let mut by_bare: BTreeMap<String, UniversalSinkPillar> = BTreeMap::new();

    // Pass 1 (Depth 1): seed direct wrappers around primitive / structural / unseen sinks.
    for (&fn_id, call_ids) in &calls_by_fn {
        let Some(pset) = fn_params.get(&fn_id) else {
            continue;
        };
        if pset.is_empty() {
            continue;
        }
        for &cid in call_ids {
            let Some(cn) = edb.nodes.get(cid as usize) else {
                continue;
            };
            let pillar = if cn.kind == NodeKind::CallSite {
                classify_primitive_sink_callee(
                    edb.sym(cn.name),
                    edb.sym(cn.qual_name),
                    edb.sym(cn.code_snippet),
                )
                .or_else(|| infer_structural_sink_pillar(edb, cn))
            } else {
                infer_structural_sink_pillar(edb, cn)
            };
            if let Some(p) = pillar {
                if param_reaches_sink_unblocked(edb, cid, fn_id, pset, p.cwe_id()) {
                    summaries.entry(fn_id).or_insert(FunctionSinkSummary {
                        fn_node_id: fn_id,
                        sink_node_id: cid,
                        pillar: p,
                        depth: 1,
                    });
                    if let Some(bname) = fn_bare_name.get(&fn_id) {
                        by_bare.entry(bname.clone()).or_insert(p);
                    }
                    break;
                }
            }
        }
    }

    // Passes 2..=MAX_INTERPROC_SUMMARY_DEPTH: fixed-point upward propagation through internal wrappers.
    for depth in 2..=MAX_INTERPROC_SUMMARY_DEPTH {
        let mut newly_added: Vec<(u32, u32, UniversalSinkPillar)> = Vec::new();
        for (&fn_id, call_ids) in &calls_by_fn {
            if summaries.contains_key(&fn_id) {
                continue;
            }
            let Some(pset) = fn_params.get(&fn_id) else {
                continue;
            };
            if pset.is_empty() {
                continue;
            }
            for &cid in call_ids {
                let Some(cn) = edb.nodes.get(cid as usize) else {
                    continue;
                };
                if cn.kind != NodeKind::CallSite {
                    continue;
                }
                let raw_name = edb.sym(cn.name);
                let callee_bare = raw_name.rsplit(['.', ':', '/']).next().unwrap_or(raw_name);
                if let Some(&pillar) = by_bare.get(callee_bare) {
                    if param_reaches_sink_unblocked(edb, cid, fn_id, pset, pillar.cwe_id()) {
                        newly_added.push((fn_id, cid, pillar));
                        break;
                    }
                }
            }
        }
        if newly_added.is_empty() {
            break;
        }
        for (fn_id, cid, pillar) in newly_added {
            summaries.entry(fn_id).or_insert(FunctionSinkSummary {
                fn_node_id: fn_id,
                sink_node_id: cid,
                pillar,
                depth,
            });
            if let Some(bname) = fn_bare_name.get(&fn_id) {
                by_bare.entry(bname.clone()).or_insert(pillar);
            }
        }
    }

    (summaries, by_bare)
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{EdgeKind, FunctionMeta, SemanticTier, SourceSpan};

    #[test]
    fn propagates_sink_summary_upward_through_two_wrapper_layers_and_respects_barrier() {
        let mut edb = CodeEdb::new();
        let fid = edb.intern("wrapper.py");
        let s = |ln: u32| SourceSpan { file_id: fid, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };

        // Level 1 wrapper: `def low_run(c): os.system(c)`
        let f1 = edb.add_node(NodeKind::Function, Language::Python, "low_run", "wrapper.low_run", "fn", 0, s(1), "def low_run(c):");
        let p1 = edb.add_node(NodeKind::Param, Language::Python, "c", "wrapper.low_run.c", "str", f1, s(1), "c");
        let c1 = edb.add_node(NodeKind::CallSite, Language::Python, "system", "os.system", "any", f1, s(2), "os.system(c)");
        edb.add_edge(p1, c1, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let b1 = edb.intern("low_run");
        let q1 = edb.intern("wrapper.low_run");
        edb.functions.push(FunctionMeta {
            fn_node_id: f1,
            language: Language::Python,
            qual_name: q1,
            bare_name: b1,
            file_id: fid,
            body_digest: String::new(),
            param_node_ids: vec![p1],
            return_node_ids: vec![],
            is_route_entry: false,
            has_auth_guard: false,
        });

        // Level 2 wrapper: `def mid_dispatch(cmd_in): low_run(cmd_in)`
        let f2 = edb.add_node(NodeKind::Function, Language::Python, "mid_dispatch", "wrapper.mid_dispatch", "fn", 0, s(4), "def mid_dispatch(cmd_in):");
        let p2 = edb.add_node(NodeKind::Param, Language::Python, "cmd_in", "wrapper.mid_dispatch.cmd_in", "str", f2, s(4), "cmd_in");
        let c2 = edb.add_node(NodeKind::CallSite, Language::Python, "low_run", "wrapper.low_run", "any", f2, s(5), "low_run(cmd_in)");
        edb.add_edge(p2, c2, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let b2 = edb.intern("mid_dispatch");
        let q2 = edb.intern("wrapper.mid_dispatch");
        edb.functions.push(FunctionMeta {
            fn_node_id: f2,
            language: Language::Python,
            qual_name: q2,
            bare_name: b2,
            file_id: fid,
            body_digest: String::new(),
            param_node_ids: vec![p2],
            return_node_ids: vec![],
            is_route_entry: false,
            has_auth_guard: false,
        });

        // Safe guarded wrapper: `def safe_run(cmd_in): low_run(shlex.quote(cmd_in))`
        let f3 = edb.add_node(NodeKind::Function, Language::Python, "safe_run", "wrapper.safe_run", "fn", 0, s(7), "def safe_run(cmd_in):");
        let p3 = edb.add_node(NodeKind::Param, Language::Python, "cmd_in", "wrapper.safe_run.cmd_in", "str", f3, s(7), "cmd_in");
        let c3 = edb.add_node(NodeKind::CallSite, Language::Python, "low_run", "wrapper.low_run", "any", f3, s(8), "low_run(shlex.quote(cmd_in))");
        edb.add_edge(p3, c3, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let b3 = edb.intern("safe_run");
        let q3 = edb.intern("wrapper.safe_run");
        edb.functions.push(FunctionMeta {
            fn_node_id: f3,
            language: Language::Python,
            qual_name: q3,
            bare_name: b3,
            file_id: fid,
            body_digest: String::new(),
            param_node_ids: vec![p3],
            return_node_ids: vec![],
            is_route_entry: false,
            has_auth_guard: false,
        });

        edb.finalize();

        let (summaries, by_bare) = compute_interproc_sink_summaries(&edb);
        assert_eq!(summaries.get(&f1).map(|s| (s.pillar, s.depth)), Some((UniversalSinkPillar::CommandExec, 1)));
        assert_eq!(summaries.get(&f2).map(|s| (s.pillar, s.depth)), Some((UniversalSinkPillar::CommandExec, 2)));
        assert_eq!(by_bare.get("mid_dispatch"), Some(&UniversalSinkPillar::CommandExec));
        assert!(!summaries.contains_key(&f3), "domain-exact shlex.quote barrier must block summary propagation");
    }

    #[test]
    fn infers_structural_sinks_from_sql_shell_and_nested_proto_writes() {
        assert!(has_dynamic_sql_morphology("db.send(\"select * from items where id = \" + uid)"));
        assert!(!has_dynamic_sql_morphology("db.send(\"select * from items where id = ?\", uid)"));
        assert!(has_unguarded_nested_proto_write("dst[k1][k2] = val"));
        assert!(!has_unguarded_nested_proto_write("if (key !== '__proto__') dst[key] = src[key]"));
        assert!(!has_unguarded_nested_proto_write("if (Object.hasOwn(src, key)) dst[key] = src[key]"));
        assert!(!has_unguarded_nested_proto_write("const map: { [cve: string]: string[] } = {}"));
    }

    #[test]
    fn adversarial_falsification_cyclic_mutual_recursion_and_non_exec_formatters() {
        // 1. Mutually recursive functions `f -> g -> f` MUST terminate cleanly within budget without panicking!
        let mut edb = CodeEdb::new();
        let fid = edb.intern("cycle.py");
        let s = |ln: u32| SourceSpan { file_id: fid, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let fa = edb.add_node(NodeKind::Function, Language::Python, "fa", "cycle.fa", "fn", 0, s(1), "def fa(x):");
        let pa = edb.add_node(NodeKind::Param, Language::Python, "x", "cycle.fa.x", "str", fa, s(1), "x");
        let call_b = edb.add_node(NodeKind::CallSite, Language::Python, "fb", "cycle.fb", "any", fa, s(2), "fb(x)");
        edb.add_edge(pa, call_b, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let ba = edb.intern("fa");
        let qa = edb.intern("cycle.fa");
        edb.functions.push(FunctionMeta {
            fn_node_id: fa,
            language: Language::Python,
            qual_name: qa,
            bare_name: ba,
            file_id: fid,
            body_digest: String::new(),
            param_node_ids: vec![pa],
            return_node_ids: vec![],
            is_route_entry: false,
            has_auth_guard: false,
        });

        let fb = edb.add_node(NodeKind::Function, Language::Python, "fb", "cycle.fb", "fn", 0, s(4), "def fb(y):");
        let pb = edb.add_node(NodeKind::Param, Language::Python, "y", "cycle.fb.y", "str", fb, s(4), "y");
        let call_a = edb.add_node(NodeKind::CallSite, Language::Python, "fa", "cycle.fa", "any", fb, s(5), "fa(y)");
        edb.add_edge(pb, call_a, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let bb = edb.intern("fb");
        let qb = edb.intern("cycle.fb");
        edb.functions.push(FunctionMeta {
            fn_node_id: fb,
            language: Language::Python,
            qual_name: qb,
            bare_name: bb,
            file_id: fid,
            body_digest: String::new(),
            param_node_ids: vec![pb],
            return_node_ids: vec![],
            is_route_entry: false,
            has_auth_guard: false,
        });

        // 2. Formatter `fmt.Sprintf("SELECT * FROM users WHERE id=" + uid)` MUST NOT be inferred as SQL sink!
        let fmt_node = edb.add_node(
            NodeKind::CallSite,
            Language::Go,
            "Sprintf",
            "fmt.Sprintf",
            "string",
            0,
            s(8),
            "fmt.Sprintf(\"SELECT * FROM users WHERE id = %s\", uid)",
        );
        edb.finalize();

        let (summaries, _) = compute_interproc_sink_summaries(&edb);
        assert!(summaries.is_empty(), "pure mutual recursion with no real sink must produce zero summaries");
        assert!(infer_structural_sink_pillar(&edb, &edb.nodes[fmt_node as usize]).is_none());
    }
}
