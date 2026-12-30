// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

use analyzer_edb::{rust_method_call_may_bind, CodeEdb, EdbNode, FunctionMeta, Language, NodeKind};

use crate::rust_value_text::RustFacts;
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
    /// Declared parameters (receiver excluded, bit `i` = position `i`) whose value reaches the
    /// sink. `0` means the frontend listed no parameters, so any argument may matter.
    pub sink_params: u64,
}

/// Splits the argument list of `callee(..)` inside `snippet` at top-level commas.
/// Returns `None` when the call text is absent or was truncated.
#[must_use]
pub fn split_call_args<'s>(snippet: &'s str, callee: &str) -> Option<Vec<&'s str>> {
    if callee.is_empty() {
        return None;
    }
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // The outermost call of a method chain is the last one written.
    let open = snippet
        .match_indices(callee)
        .filter(|(at, _)| {
            !snippet[..*at].chars().next_back().is_some_and(is_word)
                && snippet[at + callee.len()..].starts_with('(')
        })
        .map(|(at, _)| at + callee.len())
        .last()?;
    let body = &snippet[open + 1..];
    let mut args = Vec::new();
    let (mut depth, mut start, mut quote, mut escaped) = (0usize, 0usize, None, false);
    for (i, c) in body.char_indices() {
        if let Some(q) = quote {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == q => quote = None,
                _ => {}
            }
            continue;
        }
        match c {
            '"' | '`' => quote = Some(c),
            // A Rust lifetime or char is too short to hide a comma worth caring about.
            '\'' if body[i + 1..].find('\'').is_some_and(|n| n > 1) => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => {
                let last = body[start..i].trim();
                if !last.is_empty() {
                    args.push(last);
                }
                return Some(args);
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                args.push(body[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    None
}

/// Text of the arguments of `call` that land in parameters which reach the callee's sink.
/// `None` means the positions are unknown and every argument has to be considered.
#[must_use]
pub fn sink_arguments<'e>(
    edb: &'e CodeEdb,
    call: &EdbNode,
    summary: &FunctionSinkSummary,
) -> Option<Vec<&'e str>> {
    if summary.sink_params == 0 {
        return None;
    }
    let args = split_call_args(edb.sym(call.code_snippet), bare_callee(edb.sym(call.name)))?;
    let wanted: Vec<&str> = args
        .iter()
        .enumerate()
        .filter(|(i, _)| *i >= 64 || summary.sink_params & (1u64 << i) != 0)
        .map(|(_, a)| *a)
        .collect();
    // Fewer arguments than parameters: defaults, spreads or a different overload.
    (!wanted.is_empty()).then_some(wanted)
}

/// True when the value held by `node` is (part of) one of the argument texts.
#[must_use]
pub fn node_feeds_arguments(edb: &CodeEdb, node: &EdbNode, args: &[&str]) -> bool {
    let name = edb.sym(node.name);
    let snippet = edb.sym(node.code_snippet).trim();
    args.iter().any(|a| {
        (name.len() >= 2 && contains_ident(a, name))
            || (!snippet.is_empty() && a.contains(snippet))
            || (a.len() >= 2 && node.kind != NodeKind::Function && contains_ident(snippet, a))
            || snippet
                .split_once('=')
                .is_some_and(|(left, _)| !a.is_empty() && left.trim_end_matches(':').trim() == *a)
    })
}

fn bare_callee(name: &str) -> &str {
    name.rsplit(['.', ':', '/']).next().unwrap_or(name)
}

/// Functions of this repository that `call` can reach, judged by name and scope.
fn candidate_callees<'e>(edb: &'e CodeEdb, call: &EdbNode) -> Vec<&'e FunctionMeta> {
    let name = edb.sym(call.name);
    let bare = bare_callee(name);
    let Some(indices) = edb
        .interner
        .get(bare)
        .and_then(|sym| edb.fn_indices_by_bare_name.get(&sym))
    else {
        return Vec::new();
    };
    let caller_src = edb
        .file_sources
        .get(&call.span.file_id)
        .map_or("", String::as_str);
    let reachable: Vec<&FunctionMeta> = indices
        .iter()
        .filter_map(|&i| edb.functions.get(i))
        .filter(|fm| {
            fm.language == call.language
                && rust_path_may_name(edb, call, fm)
                && rust_method_call_may_bind(edb, call, caller_src, fm, indices.len() == 1)
        })
        .collect();
    let same_file: Vec<&FunctionMeta> = reachable
        .iter()
        .copied()
        .filter(|fm| fm.file_id == call.span.file_id)
        .collect();
    if !same_file.is_empty() {
        return same_file;
    }
    // Neighbours next: an unqualified import almost always names a sibling module.
    let dir_of = |sym| edb.sym(sym).rsplit_once('/').map_or("", |(d, _)| d);
    let caller_dir = dir_of(call.span.file_id);
    let siblings: Vec<&FunctionMeta> = reachable
        .iter()
        .copied()
        .filter(|fm| dir_of(fm.file_id) == caller_dir)
        .collect();
    if siblings.is_empty() { reachable } else { siblings }
}

/// `qualifier::name(..)` in Rust names a type or a module; the candidate has to live there.
fn rust_path_may_name(edb: &CodeEdb, call: &EdbNode, fm: &FunctionMeta) -> bool {
    if call.language != Language::Rust {
        return true;
    }
    let Some((path, _)) = edb.sym(call.name).rsplit_once("::") else {
        return true;
    };
    let qualifier = path.rsplit("::").next().unwrap_or(path);
    let qualifier = qualifier.split('<').next().unwrap_or(qualifier);
    match qualifier {
        "Self" | "self" => fm.file_id == call.span.file_id,
        "super" | "crate" => true,
        _ => {
            let owner = edb
                .nodes
                .get(fm.fn_node_id as usize)
                .map_or("", |n| edb.sym(n.field_key));
            owner.split(analyzer_edb::OWNER_TRAIT_SEPARATOR).any(|o| o == qualifier)
                || edb
                    .sym(fm.file_id)
                    .split(['/', '.'])
                    .any(|segment| segment == qualifier)
        }
    }
}

/// Sink summary a call inherits from its callee. Functions that merely share a name must not lend
/// each other their sinks, so the summary holds only when every reachable candidate agrees on it.
#[must_use]
pub fn resolve_call_summary(
    edb: &CodeEdb,
    call: &EdbNode,
    summaries: &BTreeMap<u32, FunctionSinkSummary>,
) -> Option<FunctionSinkSummary> {
    let mut agreed: Option<FunctionSinkSummary> = None;
    for fm in candidate_callees(edb, call) {
        let found = *summaries.get(&fm.fn_node_id)?;
        match &mut agreed {
            None => agreed = Some(found),
            Some(a) if a.pillar == found.pillar => {
                a.sink_params = if a.sink_params == 0 || found.sink_params == 0 {
                    0
                } else {
                    a.sink_params | found.sink_params
                };
            }
            Some(_) => return None,
        }
    }
    agreed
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

    // 2b. A database handle that runs a statement held in a variable: `conn.execute(sql, [])`.
    if matches!(bare.as_str(), "execute" | "execute_batch" | "query" | "simple_query" | "batch_execute" | "prepare")
        && ["conn.", "connection.", "db.", "client.", "pool.", "tx.", "transaction."].iter().any(|r| ql.contains(r))
    {
        let statement = split_call_args(snippet, bare_callee(name)).and_then(|a| a.first().copied());
        if statement.is_some_and(|a| {
            let a = a.trim_start_matches(['&', ' ']);
            matches!(a, "sql" | "query" | "stmt" | "statement" | "raw_sql" | "sql_text")
        }) {
            return Some(UniversalSinkPillar::SqlQuery);
        }
    }

    // 3. Dynamic Code / Template / Expression / Reflection / JNDI Evaluation primitives
    //    `script.runInNewContext({..})` gets data for code that `new vm.Script(code)` compiled before.
    let runs_in_context = matches!(bare.as_str(), "runinthiscontext" | "runinnewcontext" | "runincontext")
        && !split_call_args(snippet, bare_callee(name))
            .is_some_and(|a| a.first().is_some_and(|a| a.trim_start().starts_with('{')));
    if matches!(bare.as_str(), "eval" | "execfile" | "from_string")
        || runs_in_context
        || (bare == "script" && sl.contains("vm.script("))
        || (bare == "function" && sl.contains("new function("))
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

/// Programs that read a command or a script from their arguments.
const RUNS_ITS_ARGUMENTS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "cmd", "cmd.exe", "powershell", "powershell.exe", "pwsh", "python",
    "python3", "perl", "ruby", "node", "php", "lua", "awk", "env", "xargs", "find", "sudo", "su", "ssh", "eval", "exec",
    "nohup", "timeout", "nice", "watch", "docker", "podman", "kubectl", "make", "osascript",
];

/// `run("git", &["log", rev])`: the program is fixed and takes its arguments as a list, so text in one
/// of them cannot start another command.
fn runs_fixed_program(args: &[&str], text: &crate::rust_value_text::FnText<'_>, src: &str) -> bool {
    let bare = |a: &'_ str| a.trim_start_matches(['&', ' ']).trim_end().to_owned();
    let [program, list, ..] = args else {
        return false;
    };
    let (program, list) = (bare(program), bare(list));
    let Some(path) = program.strip_prefix('"').and_then(|r| r.strip_suffix('"')) else {
        return !list.contains(['"', '(']) && is_located_program(&program, text, src);
    };
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    !name.is_empty()
        && !name.contains([' ', '{', ';', '|', '"'])
        && (!RUNS_ITS_ARGUMENTS.contains(&name) || (matches!(name, "docker" | "podman") && starts_no_caller_command(&list, text)))
        && (list.starts_with('[') || list.starts_with("vec!") || list.starts_with("vec !"))
}

/// `docker build -t <tag> <dir>` runs no argument of its own. `docker run` and `docker exec` do, so
/// there every argument has to be a constant or a number.
fn starts_no_caller_command(list: &str, text: &crate::rust_value_text::FnText<'_>) -> bool {
    let Some(items) = list.trim_start_matches("vec!").strip_prefix('[').and_then(|l| l.strip_suffix(']')) else {
        return false;
    };
    let items = crate::rust_value_text::split_top(items, b',');
    let runs = items.iter().any(|i| matches!(i.trim_matches('"'), "run" | "exec" | "create" | "compose" | "start"));
    !runs || items.iter().all(|i| text.is_inert(i))
}

/// `&bin` of `let Some(bin) = find_bin("pdftoppm")`, `ctx.tesseract_bin` declared as a `Path`: the
/// program was looked up in the file system, and this file names no program that runs its arguments.
fn is_located_program(program: &str, text: &crate::rust_value_text::FnText<'_>, src: &str) -> bool {
    if RUNS_ITS_ARGUMENTS.iter().any(|p| src.contains(&format!("\"{p}\"")) || src.contains(&format!("/{p}\""))) {
        return false;
    }
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if let Some((owner, field)) = program.split_once('.') {
        return owner.chars().all(is_word)
            && field.chars().all(is_word)
            && [": &'a Path,", ": PathBuf,"].iter().any(|t| src.contains(&format!(" {field}{t}")));
    }
    if program.is_empty() || !program.chars().all(is_word) {
        return false;
    }
    let body = crate::rust_value_text::compact_rust(src);
    [format!("{program}=find_"), format!("{program})=find_"), format!("{program})=detect_"), format!("{program}))=detect_"), format!("{program}))=find_")]
        .iter()
        .any(|bound| text.body().contains(bound.as_str()) && {
            let from = text.body().find(bound.as_str()).map_or(0, |i| i + bound.find('=').unwrap_or(0) + 1);
            let finder: String = text.body()[from..].chars().take_while(|c| is_word(*c)).collect();
            body.split_once(&format!("fn {finder}(")).is_some_and(|(_, f)| f.split('{').next().is_some_and(|head| head.contains("PathBuf")))
        })
}

/// True when nothing that a caller passes to this Rust call can change what it runs: a query call
/// gets only constant text, numbers and quoted values, a program is fixed and gets a list of
/// arguments. `args` are the arguments that reach the driver.
#[must_use]
pub fn rust_sink_is_inert(
    edb: &CodeEdb,
    facts: &RustFacts<'_>,
    call: &EdbNode,
    pillar: UniversalSinkPillar,
    args: Option<&[&str]>,
) -> bool {
    if call.language != Language::Rust {
        return false;
    }
    if !matches!(pillar, UniversalSinkPillar::CommandExec | UniversalSinkPillar::SqlQuery) {
        return false;
    }
    let (Some(src), Some(func)) = (
        edb.file_sources.get(&call.span.file_id),
        crate::rust_value_text::named_function(edb, call.enclosing_fn),
    ) else {
        return false;
    };
    let snippet = edb.sym(call.code_snippet);
    if pillar == UniversalSinkPillar::CommandExec {
        let text = crate::rust_value_text::FnText::at_line(facts, src, func.span.start_line);
        return split_call_args(snippet, bare_callee(edb.sym(call.name))).is_some_and(|a| runs_fixed_program(&a, &text, src));
    }
    // `store.query(&text, 4)`: a driver takes its parameters as a list, never as a bare number.
    let written = split_call_args(snippet, bare_callee(edb.sym(call.name)));
    if written.is_some_and(|w| w.len() == 2 && !w[1].is_empty() && w[1].trim().bytes().all(|c| c.is_ascii_digit())) {
        return true;
    }
    let all;
    let args = match args {
        Some(a) => a,
        None => {
            let Some(split) = split_call_args(snippet, bare_callee(edb.sym(call.name))) else {
                return false;
            };
            all = split;
            &all[..]
        }
    };
    // Without a known position, the statement is the argument that is SQL or named after it.
    let is_statement = |a: &&str| {
        let name = a.trim_start_matches(['&', ' ']).to_ascii_lowercase();
        crate::rust_value_text::holds_sql(a)
            || a.trim_start().starts_with("include_str!(")
            || (name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                && ["sql", "query", "stmt", "statement"].iter().any(|k| name.contains(k)))
    };
    let statements: Vec<&str> = args.iter().copied().filter(|a| is_statement(a)).collect();
    let judged = if statements.is_empty() { args } else { &statements[..] };
    let text = crate::rust_value_text::FnText::at_line(facts, src, func.span.start_line);
    !judged.is_empty() && judged.iter().all(|a| text.is_inert_argument(a))
}

/// `self.eval_expr(node)`: a function of the scanned code whose name suggests that it runs text. Its
/// body is at hand and is judged by what it calls, so the name alone says nothing.
#[must_use]
pub fn rust_name_is_own_code(edb: &CodeEdb, facts: &RustFacts<'_>, call: &EdbNode, pillar: UniversalSinkPillar) -> bool {
    if call.language != Language::Rust || pillar != UniversalSinkPillar::CodeEval {
        return false;
    }
    let name = bare_callee(edb.sym(call.name));
    let snippet = edb.sym(call.code_snippet);
    let before = snippet.find(&format!("{name}(")).map_or("", |i| &snippet[..i]);
    // `engine.eval(text)` belongs to the type of `engine`, which can come from a library.
    (!before.ends_with('.') || before.ends_with("self.")) && facts.defines(name)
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

/// Rust constructors, collection writes and conversions that hold a string without running it.
#[inline]
fn is_rust_value_plumbing(bare_low: &str) -> bool {
    matches!(
        bare_low,
        "ok" | "err" | "some" | "push" | "push_str" | "write_str" | "insert" | "extend" | "from" | "into"
            | "to_string" | "to_owned" | "to_vec" | "as_str" | "as_bytes" | "clone" | "map" | "map_err"
            | "and_then" | "ok_or" | "ok_or_else" | "or_else" | "unwrap" | "expect" | "unwrap_or"
            | "unwrap_or_else" | "unwrap_or_default" | "context" | "with_context" | "trim" | "replace"
            | "as_deref" | "as_ref" | "bind" | "msg" | "other"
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
        && !(node.language == Language::Rust && is_rust_value_plumbing(&bare_low))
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
        && ((node.language != Language::Rust && sl.contains("new regexp("))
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
    //    `text.contains("$where")` in Rust looks for the operator and queries nothing.
    if node.kind == NodeKind::CallSite
        && !(node.language == Language::Rust && matches!(bare_low.as_str(), "contains" | "starts_with" | "ends_with" | "strip_prefix" | "strip_suffix"))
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
    sink_args: Option<&[&str]>,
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
            if cur == sink_nid && sink_args.is_some_and(|a| !node_feeds_arguments(edb, pn, a)) {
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
        let written_args = match sink_args {
            Some(a) => Some(a.join(", ")),
            None => snip.find('(').map(|open| snip[open + 1..].to_owned()),
        };
        if let Some(args) = written_args {
            for &pid in param_set {
                if let Some(pnode) = edb.nodes.get(pid as usize) {
                    let pname = edb.sym(pnode.name);
                    if pname.len() >= 2 && contains_ident(&args, pname) {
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

/// Positions of the declared parameters of `fn_id` that reach `sink_nid`, or `None` when no value
/// a caller passes gets there (a receiver field alone is not a caller-supplied argument).
fn params_reaching_sink(
    edb: &CodeEdb,
    sink_nid: u32,
    fn_id: u32,
    declared: &[u32],
    all_params: &BTreeSet<u32>,
    cwe_id: &str,
    sink_args: Option<&[&str]>,
) -> Option<u64> {
    if !param_reaches_sink_unblocked(edb, sink_nid, fn_id, all_params, cwe_id, sink_args) {
        return None;
    }
    if declared.is_empty() {
        return Some(0);
    }
    let mut mask = 0u64;
    let explicit = declared.iter().copied().filter(|&pid| {
        edb.nodes
            .get(pid as usize)
            .is_some_and(|n| !matches!(edb.sym(n.name), "self" | "this" | "cls"))
    });
    for (position, pid) in explicit.enumerate().take(64) {
        let single = BTreeSet::from([pid]);
        if can_carry_text(edb, pid)
            && param_reaches_sink_unblocked(edb, sink_nid, fn_id, &single, cwe_id, sink_args)
        {
            mask |= 1u64 << position;
        }
    }
    (mask != 0).then_some(mask)
}

/// Numbers and booleans cannot smuggle query, command or path syntax into a sink.
fn can_carry_text(edb: &CodeEdb, param: u32) -> bool {
    edb.nodes.get(param as usize).is_some_and(|n| {
        n.language != Language::Rust
            || !matches!(
                edb.sym(n.type_name),
                "bool" | "char" | "f32" | "f64" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
                    | "i8" | "i16" | "i32" | "i64" | "i128" | "isize"
            )
    })
}

/// Computes bottom-up interprocedural sink summaries for internal functions in `edb` up to
/// `MAX_INTERPROC_SUMMARY_DEPTH` hops (cycle-safe, deterministic `BTreeMap` keyed by `fn_node_id`
/// and bare function name).
#[must_use]
pub fn compute_interproc_sink_summaries(
    edb: &CodeEdb,
) -> (BTreeMap<u32, FunctionSinkSummary>, BTreeMap<String, UniversalSinkPillar>) {
    let facts = RustFacts::new(edb);
    let mut fn_params: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut fn_bare_name: BTreeMap<u32, String> = BTreeMap::new();
    let declared: BTreeMap<u32, &[u32]> = edb
        .functions
        .iter()
        .map(|fm| (fm.fn_node_id, fm.param_node_ids.as_slice()))
        .collect();
    let declared_of = |fn_id: u32| declared.get(&fn_id).copied().unwrap_or(&[]);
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
            if let Some(p) = pillar.filter(|p| !rust_sink_is_inert(edb, &facts, cn, *p, None) && !rust_name_is_own_code(edb, &facts, cn, *p)) {
                if let Some(sink_params) =
                    params_reaching_sink(edb, cid, fn_id, declared_of(fn_id), pset, p.cwe_id(), None)
                {
                    summaries.entry(fn_id).or_insert(FunctionSinkSummary {
                        fn_node_id: fn_id,
                        sink_node_id: cid,
                        pillar: p,
                        depth: 1,
                        sink_params,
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
        let mut newly_added: Vec<(u32, u32, UniversalSinkPillar, u64)> = Vec::new();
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
                if !by_bare.contains_key(bare_callee(edb.sym(cn.name))) {
                    continue;
                }
                let Some(callee) = resolve_call_summary(edb, cn, &summaries) else {
                    continue;
                };
                let args = sink_arguments(edb, cn, &callee);
                if rust_sink_is_inert(edb, &facts, cn, callee.pillar, args.as_deref()) {
                    continue;
                }
                if let Some(sink_params) = params_reaching_sink(
                    edb,
                    cid,
                    fn_id,
                    declared_of(fn_id),
                    pset,
                    callee.pillar.cwe_id(),
                    args.as_deref(),
                ) {
                    newly_added.push((fn_id, cid, callee.pillar, sink_params));
                    break;
                }
            }
        }
        if newly_added.is_empty() {
            break;
        }
        for (fn_id, cid, pillar, sink_params) in newly_added {
            summaries.entry(fn_id).or_insert(FunctionSinkSummary {
                fn_node_id: fn_id,
                sink_node_id: cid,
                pillar,
                depth,
                sink_params,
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
    fn a_fixed_program_with_an_argument_list_runs_nothing_else() {
        let src = "fn call(rev: &str, name: &str, script: &str, program: &str, command_line: &str) {\n}\n";
        let facts = RustFacts::of_files(vec![src]);
        let text = crate::rust_value_text::FnText::at_line(&facts, src, 1);
        let runs_fixed = |args: &[&str]| runs_fixed_program(args, &text, src);
        assert!(runs_fixed(&[r#""git""#, r#"&["log", rev]"#]));
        assert!(runs_fixed(&[r#""/usr/bin/az""#, r#"&["group", "show", "-n", name]"#, "None"]));
        assert!(!runs_fixed(&[r#""sh""#, r#"&["-c", script]"#]));
        assert!(!runs_fixed(&[r#""/bin/bash""#, r#"&["-c", script]"#]));
        assert!(!runs_fixed(&["program", r#"&["log"]"#]));
        assert!(!runs_fixed(&[r#""git log ""#, r#"&[rev]"#]));
        assert!(!runs_fixed(&[r#""git""#, "command_line"]));
        assert!(!runs_fixed(&["command_line"]));
    }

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
