// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified Product-Core AST Path Slicer (`path-slice` v2).
//!
//! Bridges Tree-sitter Polyglot AST (`analyzer-frontends`), CSR `CodeEdb`, Interval/Octagon
//! abstract interpretation (`analyzer_rules::abstract_interp::evaluate_interval_octagon_proofs`),
//! alias/typestate & DFG flow paths (`analyzer-datalog-ifds`), causal chokepoints
//! (`analyzer_rules::causal_chokepoint`), and AST entrypoint input profiling
//! (`entrypoint_profile`) under strict 2-Pass bounded execution:
//! - Pass-1: Fast target/covered-func/entrypoint + `#include` pre-filter (`<= 256` focused files),
//!   eliminating alphabetical misses and 10s SIGKILLs on 10,000+ file repositories.
//! - Pass-2: Bounded (`--timeout-ms`, default 4,000 ms) AST + EDB + constraint extraction with
//!   explicit Fail-Closed `coverage_incomplete` + `truncated_receipt` reporting.
//! - 100% backwards-compatible with `fdai.code_analyzer.path_slice.v1` keys (`targets`,
//!   `units_parsed`, `edb_nodes`, `edb_edges`, `magic_constants`, `sink_triggers`, `hops`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use analyzer_datalog_ifds::{apply_alias_and_async_overlay, evaluate_generic_typestate};
use analyzer_edb::{CodeEdb, Language};
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::abstract_interp::evaluate_interval_octagon_proofs;
use serde_json::{json, Value};

use crate::entrypoint_profile::{profile_entrypoint_ast_text, EntrypointInputProfile};
use crate::scanner;

const DEFAULT_FOCUSED_MAX_FILES: usize = 256;
const DEFAULT_TIMEOUT_MS: u64 = 4_000;
const MAX_PREFILTER_FILE_BYTES: u64 = 512 * 1024;
const MAX_WALK_ENTRIES: usize = 24_000;

#[derive(Clone, Debug)]
pub struct PathSliceOptions {
    pub repo_path: PathBuf,
    pub targets: Vec<String>,
    pub covered_funcs: Vec<String>,
    pub max_files: usize,
    pub timeout_ms: u64,
    pub emit_constraints: bool,
    pub legacy_v1: bool,
}

#[derive(Clone, Debug)]
struct FocusedCollection {
    units: Vec<SourceUnit>,
    files_scanned: usize,
    files_omitted: usize,
    pass1_ms: u64,
    timed_out: bool,
}

fn is_ignored_dir_name(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "target"
            | "node_modules"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".next"
            | ".fdai"
            | "build"
            | "dist"
    )
}

fn is_entry_like_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("llvmfuzzertestoneinput")
        || low == "main"
        || low.contains("fuzz")
        || low.contains("parse")
        || low.contains("decode")
        || low.contains("handle")
        || low.contains("dispatch")
}

fn extract_include_stems(src: &str) -> Vec<String> {
    let mut stems = Vec::new();
    for line in src.lines().take(160) {
        let trimmed = line.trim();
        let rest = if let Some(r) = trimmed.strip_prefix("#include") {
            r.trim()
        } else {
            continue;
        };
        let path_tok = rest
            .trim_start_matches(['"', '<'])
            .split(['"', '>'])
            .next()
            .unwrap_or("");
        if let Some(stem) = Path::new(path_tok).file_stem().and_then(|s| s.to_str()) {
            if stem.len() >= 3 && stems.len() < 16 {
                stems.push(stem.to_ascii_lowercase());
            }
        }
    }
    stems
}

fn collect_focused_repo_units(
    root: &Path,
    targets: &[String],
    covered_funcs: &[String],
    max_files: usize,
    budget_ms: u64,
) -> FocusedCollection {
    let t0 = Instant::now();
    let pass1_cap = Duration::from_millis((budget_ms / 2).clamp(250, 1_500));

    let target_needles: Vec<String> = targets
        .iter()
        .map(|s| s.rsplit("::").next().unwrap_or(s).to_ascii_lowercase())
        .filter(|s| s.len() >= 2)
        .collect();
    let covered_needles: Vec<String> = covered_funcs
        .iter()
        .map(|s| s.rsplit("::").next().unwrap_or(s).to_ascii_lowercase())
        .filter(|s| s.len() >= 2)
        .collect();

    let mut candidates: Vec<(PathBuf, String, Language)> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut visited_entries: usize = 0;
    let mut timed_out = false;

    while let Some((dir, depth)) = stack.pop() {
        if visited_entries >= MAX_WALK_ENTRIES || t0.elapsed() >= pass1_cap {
            if t0.elapsed() >= pass1_cap {
                timed_out = true;
            }
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            visited_entries += 1;
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if depth < 16 {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !is_ignored_dir_name(name) {
                        stack.push((p, depth + 1));
                    }
                }
            } else if meta.is_file() && meta.len() <= MAX_PREFILTER_FILE_BYTES {
                let rel = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                if let Some(lang) = Language::from_path(&rel) {
                    candidates.push((p, rel, lang));
                }
            }
        }
    }

    let files_scanned = candidates.len();
    let mut prio3: Vec<(String, Language, String)> = Vec::new();
    let mut prio2: Vec<(String, Language, String)> = Vec::new();
    let mut prio0: Vec<(PathBuf, String, Language)> = Vec::new();
    let mut include_stems: BTreeSet<String> = BTreeSet::new();

    for (abs_path, rel, lang) in candidates {
        if t0.elapsed() >= pass1_cap {
            timed_out = true;
            prio0.push((abs_path, rel, lang));
            continue;
        }
        let Ok(raw) = fs::read(&abs_path) else {
            continue;
        };
        if raw.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&raw).into_owned();
        let low = text.to_ascii_lowercase();
        let hits_target = target_needles.iter().any(|n| low.contains(n.as_str()));
        if hits_target {
            for stem in extract_include_stems(&text) {
                include_stems.insert(stem);
            }
            prio3.push((rel, lang, text));
            continue;
        }
        let hits_cov_or_entry = covered_needles.iter().any(|n| low.contains(n.as_str()))
            || low.contains("llvmfuzzertestoneinput")
            || low.contains("int main(");
        if hits_cov_or_entry {
            for stem in extract_include_stems(&text) {
                include_stems.insert(stem);
            }
            prio2.push((rel, lang, text));
            continue;
        }
        prio0.push((abs_path, rel, lang));
    }

    let mut units: Vec<SourceUnit> = Vec::with_capacity(max_files.min(files_scanned));
    for (rel, lang, content) in prio3 {
        if units.len() < max_files {
            units.push(SourceUnit {
                path: rel,
                language: lang,
                content,
            });
        }
    }
    for (rel, lang, content) in prio2 {
        if units.len() < max_files {
            units.push(SourceUnit {
                path: rel,
                language: lang,
                content,
            });
        }
    }

    // Priority 1: include/module neighbors of Priority 3/2 files
    let mut rest_after_neighbors = Vec::new();
    for (abs_path, rel, lang) in prio0 {
        if units.len() >= max_files {
            break;
        }
        let stem = Path::new(&rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !stem.is_empty() && include_stems.contains(&stem) {
            if let Ok(raw) = fs::read(&abs_path) {
                if !raw.contains(&0) {
                    units.push(SourceUnit {
                        path: rel,
                        language: lang,
                        content: String::from_utf8_lossy(&raw).into_owned(),
                    });
                    continue;
                }
            }
        }
        rest_after_neighbors.push((abs_path, rel, lang));
    }

    for (abs_path, rel, lang) in rest_after_neighbors {
        if units.len() >= max_files || t0.elapsed() >= pass1_cap {
            break;
        }
        if let Ok(raw) = fs::read(&abs_path) {
            if !raw.contains(&0) {
                units.push(SourceUnit {
                    path: rel,
                    language: lang,
                    content: String::from_utf8_lossy(&raw).into_owned(),
                });
            }
        }
    }

    let files_omitted = files_scanned.saturating_sub(units.len());
    FocusedCollection {
        units,
        files_scanned,
        files_omitted,
        pass1_ms: t0.elapsed().as_millis() as u64,
        timed_out,
    }
}

fn find_entrypoint_profile(units: &[SourceUnit]) -> Option<EntrypointInputProfile> {
    let mut best: Option<EntrypointInputProfile> = None;
    for u in units {
        let low = u.content.to_ascii_lowercase();
        let ep_name = if low.contains("llvmfuzzertestoneinput") {
            "LLVMFuzzerTestOneInput"
        } else if low.contains("int main(") || low.contains("fn main(") {
            "main"
        } else if low.contains("http_parser") || low.contains("grpc") || low.contains("router") {
            u.path.as_str()
        } else {
            continue;
        };
        let prof = profile_entrypoint_ast_text(&u.content, ep_name);
        let is_better = match &best {
            None => true,
            Some(prev) => {
                (prof.input_kind != "unknown" && prev.input_kind == "unknown")
                    || prof.confidence > prev.confidence
            }
        };
        if is_better {
            best = Some(prof);
        }
    }
    best
}

fn compute_minimal_hop_chokepoints(
    hops: &[Value],
    boundary_predicates: &[String],
) -> Vec<String> {
    let mut freq: BTreeMap<String, usize> = BTreeMap::new();
    for h in hops {
        if let Some(fn_name) = h.get("enclosing_fn").and_then(Value::as_str) {
            if !fn_name.is_empty() {
                *freq.entry(fn_name.to_string()).or_insert(0) += 1;
            }
        }
    }
    for bp in boundary_predicates {
        if let Some(fn_tok) = bp.split('|').next().map(str::trim) {
            if !fn_tok.is_empty() {
                *freq.entry(fn_tok.to_string()).or_insert(0) += 2;
            }
        }
    }
    let mut ranked: Vec<(String, usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked
        .into_iter()
        .take(8)
        .map(|(k, v)| format!("{k} (cut_weight={v})"))
        .collect()
}

/// Core library entry point for `path-slice` v2 (testable directly without spawning subprocesses).
#[must_use]
pub fn execute_path_slice_json(opts: &PathSliceOptions) -> Value {
    let wall_start = Instant::now();
    let deadline = Duration::from_millis(opts.timeout_ms.clamp(250, 30_000));

    let focused = if opts.legacy_v1 {
        let collected =
            scanner::collect_repo_units_with_options(&opts.repo_path, opts.max_files, false);
        let count = collected.units.len();
        FocusedCollection {
            units: collected.units,
            files_scanned: count,
            files_omitted: 0,
            pass1_ms: wall_start.elapsed().as_millis() as u64,
            timed_out: false,
        }
    } else {
        collect_focused_repo_units(
            &opts.repo_path,
            &opts.targets,
            &opts.covered_funcs,
            opts.max_files,
            opts.timeout_ms,
        )
    };

    let entrypoint_profile = if opts.emit_constraints && !opts.legacy_v1 {
        find_entrypoint_profile(&focused.units)
    } else {
        None
    };

    let mut edb: CodeEdb = extract_units_to_edb(&focused.units);
    let mut pass2_timed_out = focused.timed_out || wall_start.elapsed() >= deadline;

    if opts.emit_constraints && !opts.legacy_v1 && !pass2_timed_out {
        apply_alias_and_async_overlay(&mut edb);
    }

    let mut fn_name_by_id: BTreeMap<u32, String> = BTreeMap::new();
    for f in &edb.functions {
        let nm = edb.interner.resolve(f.bare_name);
        if !nm.is_empty() {
            fn_name_by_id.insert(f.fn_node_id, nm.to_string());
        }
    }
    let mut node_idx_by_id: BTreeMap<u32, usize> = BTreeMap::new();
    for (idx, n) in edb.nodes.iter().enumerate() {
        node_idx_by_id.insert(n.id, idx);
    }

    let mut rev_edge_srcs: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for e in &edb.edges {
        rev_edge_srcs.entry(e.dst).or_default().push(e.src);
    }

    let covered_set: BTreeSet<String> = opts
        .covered_funcs
        .iter()
        .map(|s| s.rsplit("::").next().unwrap_or(s).to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut frontier: Vec<String> = opts.targets.clone();
    let mut visited_fns: BTreeSet<String> = opts
        .targets
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let mut seen_nodes: BTreeSet<(String, u32, String)> = BTreeSet::new();
    let mut hops: Vec<Value> = Vec::new();
    let mut magic_constants: BTreeSet<String> = BTreeSet::new();
    let mut sink_triggers: Vec<Value> = Vec::new();
    let mut frontier_guards: Vec<String> = Vec::new();
    let mut ifds_flow_paths: Vec<String> = Vec::new();

    for depth in 0..6_usize {
        if frontier.is_empty() || hops.len() >= 32 {
            break;
        }
        if wall_start.elapsed() >= deadline {
            pass2_timed_out = true;
            break;
        }
        let frontier_low: Vec<(String, String)> = frontier
            .iter()
            .map(|t| {
                let short = t.rsplit("::").next().unwrap_or(t).to_ascii_lowercase();
                (t.to_ascii_lowercase(), short)
            })
            .collect();
        let mut next_frontier_prio: Vec<String> = Vec::new();
        let mut next_frontier_rest: Vec<String> = Vec::new();

        for node in &edb.nodes {
            if hops.len() >= 32 {
                break;
            }
            let n_name = edb.interner.resolve(node.name);
            let q_name = edb.interner.resolve(node.qual_name);
            let snip = edb.interner.resolve(node.code_snippet);
            let n_low = n_name.to_ascii_lowercase();
            let q_low = q_name.to_ascii_lowercase();
            let s_low = snip.to_ascii_lowercase();
            let matched = frontier_low.iter().any(|(tl, short)| {
                n_low == *tl
                    || n_low == *short
                    || q_low.ends_with(tl.as_str())
                    || q_low.ends_with(short.as_str())
                    || s_low.contains(&format!("{short}("))
                    || s_low.contains(&format!("::{short}("))
                    || s_low.contains(&format!("->{short}("))
            });
            if !matched {
                continue;
            }
            let file = edb.interner.resolve(node.span.file_id).to_string();
            let enclosing = fn_name_by_id
                .get(&node.enclosing_fn)
                .cloned()
                .unwrap_or_else(|| n_name.to_string());
            if !seen_nodes.insert((file.clone(), node.span.start_line, enclosing.clone())) {
                continue;
            }
            let guards: Vec<String> = node
                .active_guards
                .iter()
                .map(|&g| edb.interner.resolve(g).chars().take(140).collect())
                .filter(|s: &String| !s.is_empty())
                .take(8)
                .collect();

            for text_src in guards.iter().map(String::as_str).chain(std::iter::once(snip)) {
                for tok in text_src.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    if (tok.starts_with("0x") || tok.starts_with("0X"))
                        && tok.len() >= 4
                        && tok.len() <= 18
                        && magic_constants.len() < 24
                    {
                        magic_constants.insert(tok.to_string());
                    }
                }
                if text_src.contains("memcmp")
                    || text_src.contains("strncmp")
                    || text_src.contains("strcmp")
                    || text_src.to_ascii_lowercase().contains("magic")
                {
                    let mut rest = text_src;
                    while let Some(q1) = rest.find('"') {
                        let after = &rest[q1 + 1..];
                        let Some(q2) = after.find('"') else { break };
                        let lit = &after[..q2];
                        if (2..=24).contains(&lit.len()) && magic_constants.len() < 24 {
                            magic_constants.insert(format!("\"{lit}\""));
                        }
                        rest = &after[q2 + 1..];
                    }
                }
            }

            let enc_short = enclosing
                .rsplit("::")
                .next()
                .unwrap_or(&enclosing)
                .to_ascii_lowercase();
            let is_covered_caller = covered_set.contains(&enc_short);
            if !guards.is_empty()
                && frontier_guards.len() < 24
                && (covered_set.is_empty() || is_covered_caller || depth <= 2)
            {
                let tag = if is_covered_caller {
                    "COVERED_FRONTIER"
                } else {
                    "UNCOVERED_GUARD"
                };
                frontier_guards.push(format!(
                    "[{tag}] {enclosing} ({file}:{}) => {}",
                    node.span.start_line,
                    guards.join(" && ")
                ));
            }

            if depth <= 1
                && sink_triggers.len() < 12
                && (s_low.contains("memcpy")
                    || s_low.contains("memmove")
                    || s_low.contains("strcpy")
                    || s_low.contains("sprintf")
                    || s_low.contains("malloc")
                    || s_low.contains("realloc")
                    || s_low.contains("calloc")
                    || s_low.contains("free(")
                    || s_low.contains("assert(")
                    || snip.contains('[')
                    || snip.contains("<<")
                    || snip.contains("sizeof"))
            {
                sink_triggers.push(json!({
                    "enclosing_fn": enclosing,
                    "file": file,
                    "line": node.span.start_line,
                    "snippet": snip.chars().take(160).collect::<String>(),
                    "active_guards": guards,
                }));
            }

            hops.push(json!({
                "depth": depth,
                "distance_to_target": depth,
                "enclosing_fn": enclosing,
                "symbol": n_name,
                "file": file,
                "line": node.span.start_line,
                "covered": is_covered_caller,
                "active_guards": guards,
                "snippet": snip.chars().take(160).collect::<String>(),
            }));

            let mut enqueue = |cand: String| {
                let key = cand.to_ascii_lowercase();
                if !cand.is_empty() && visited_fns.insert(key) {
                    if ifds_flow_paths.len() < 16 {
                        ifds_flow_paths.push(format!("{cand} -> {n_name} (depth={depth})"));
                    }
                    if is_entry_like_name(&cand) {
                        if next_frontier_prio.len() < 8 {
                            next_frontier_prio.push(cand);
                        }
                    } else if next_frontier_rest.len() < 12 {
                        next_frontier_rest.push(cand);
                    }
                }
            };
            enqueue(enclosing);
            if let Some(srcs) = rev_edge_srcs.get(&node.id) {
                for &src_id in srcs.iter().take(6) {
                    if let Some(&src_idx) = node_idx_by_id.get(&src_id) {
                        let src_node = &edb.nodes[src_idx];
                        if let Some(caller_fn) = fn_name_by_id.get(&src_node.enclosing_fn) {
                            enqueue(caller_fn.clone());
                        }
                    }
                }
            }
        }
        next_frontier_prio.extend(next_frontier_rest);
        next_frontier_prio.truncate(16);
        frontier = next_frontier_prio;
    }

    let mut boundary_predicates: Vec<String> = Vec::new();
    let mut typestate_alerts: Vec<String> = Vec::new();
    if opts.emit_constraints && !opts.legacy_v1 && wall_start.elapsed() < deadline {
        for af in evaluate_interval_octagon_proofs(&edb).into_iter().take(16) {
            let loc = edb
                .nodes
                .get(af.node_id as usize)
                .map(|n| {
                    let f = edb.interner.resolve(n.span.file_id);
                    let fn_nm = fn_name_by_id
                        .get(&n.enclosing_fn)
                        .map(String::as_str)
                        .unwrap_or("?");
                    format!("{fn_nm} | {f}:{}", n.span.start_line)
                })
                .unwrap_or_else(|| String::from("?"));
            boundary_predicates.push(format!("{} | [{}] {} ({})", loc, af.cwe_id, af.rule_id, af.title));
        }
        if wall_start.elapsed() < deadline {
            for tv in evaluate_generic_typestate(&edb).into_iter().take(12) {
                let loc = edb
                    .nodes
                    .get(tv.violation_node_id as usize)
                    .map(|n| format!("{}:{}", edb.interner.resolve(n.span.file_id), n.span.start_line))
                    .unwrap_or_else(|| String::from("?"));
                typestate_alerts.push(format!("[{}] {} @ {} ({})", tv.cwe_id, tv.rule_id, loc, tv.title));
            }
        }
    } else if wall_start.elapsed() >= deadline {
        pass2_timed_out = true;
    }

    let causal_chokepoints = if opts.emit_constraints && !opts.legacy_v1 {
        compute_minimal_hop_chokepoints(&hops, &boundary_predicates)
    } else {
        Vec::new()
    };

    let elapsed_ms = wall_start.elapsed().as_millis() as u64;
    let coverage_incomplete = pass2_timed_out || focused.files_omitted > 0;
    let truncation_reason = if pass2_timed_out {
        format!("timeout_budget_exceeded({elapsed_ms}ms >= {}ms)", opts.timeout_ms)
    } else if focused.files_omitted > 0 {
        format!(
            "focused_file_budget_applied({}/{} scanned)",
            focused.units.len(),
            focused.files_scanned
        )
    } else {
        String::new()
    };

    if opts.legacy_v1 {
        return json!({
            "schema": "fdai.code_analyzer.path_slice.v1",
            "targets": opts.targets,
            "units_parsed": focused.units.len(),
            "edb_nodes": edb.nodes.len(),
            "edb_edges": edb.edges.len(),
            "magic_constants": magic_constants.into_iter().collect::<Vec<_>>(),
            "sink_triggers": sink_triggers,
            "hops": hops,
        });
    }

    json!({
        "schema": "fdai.code_analyzer.path_slice.v2",
        "targets": opts.targets,
        "covered_funcs": opts.covered_funcs,
        "units_parsed": focused.units.len(),
        "files_scanned": focused.files_scanned,
        "files_omitted": focused.files_omitted,
        "pass1_ms": focused.pass1_ms,
        "elapsed_ms": elapsed_ms,
        "edb_nodes": edb.nodes.len(),
        "edb_edges": edb.edges.len(),
        "magic_constants": magic_constants.into_iter().collect::<Vec<_>>(),
        "sink_triggers": sink_triggers,
        "hops": hops,
        "frontier_guards": frontier_guards,
        "boundary_predicates": boundary_predicates,
        "ifds_flow_paths": ifds_flow_paths,
        "typestate_alerts": typestate_alerts,
        "causal_chokepoints": causal_chokepoints,
        "entrypoint_profile": entrypoint_profile,
        "coverage_incomplete": coverage_incomplete,
        "truncated_receipt": {
            "truncated": coverage_incomplete,
            "omitted_count": focused.files_omitted,
            "elapsed_ms": elapsed_ms,
            "budget_ms": opts.timeout_ms,
            "reason": truncation_reason,
        }
    })
}

/// CLI entrypoint for `fdai-code-analyzer path-slice`.
pub fn run_path_slice(args: &[String]) -> ExitCode {
    let mut targets: Vec<String> = Vec::new();
    let mut covered_funcs: Vec<String> = Vec::new();
    let mut max_files: usize = DEFAULT_FOCUSED_MAX_FILES;
    let mut timeout_ms: u64 = DEFAULT_TIMEOUT_MS;
    let mut emit_constraints = true;
    let mut legacy_v1 = false;
    let mut repo_arg: Option<String> = None;
    let mut i = 0_usize;
    let mut positional_only = false;

    while i < args.len() {
        let tok = args[i].as_str();
        if !positional_only && tok == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if !positional_only && tok == "--target" {
            if let Some(val) = args.get(i + 1) {
                for sym in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    targets.push(sym.to_string());
                }
                i += 2;
                continue;
            }
            eprintln!("error: --target requires a comma-separated symbol list");
            return ExitCode::from(2);
        }
        if !positional_only && tok == "--covered-funcs" {
            if let Some(val) = args.get(i + 1) {
                for sym in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    covered_funcs.push(sym.to_string());
                }
                i += 2;
                continue;
            }
            eprintln!("error: --covered-funcs requires a comma-separated function list");
            return ExitCode::from(2);
        }
        if !positional_only && tok == "--max-files" {
            if let Some(val) = args.get(i + 1) {
                if let Ok(n) = val.parse::<usize>() {
                    max_files = n.clamp(1, 2_000);
                }
                i += 2;
                continue;
            }
        }
        if !positional_only && tok == "--timeout-ms" {
            if let Some(val) = args.get(i + 1) {
                if let Ok(ms) = val.parse::<u64>() {
                    timeout_ms = ms.clamp(250, 30_000);
                }
                i += 2;
                continue;
            }
        }
        if !positional_only && tok == "--emit-constraints" {
            emit_constraints = true;
            i += 1;
            continue;
        }
        if !positional_only && tok == "--legacy-v1" {
            legacy_v1 = true;
            i += 1;
            continue;
        }
        if !positional_only && tok.starts_with('-') {
            eprintln!("error: unknown option for path-slice: {tok}");
            return ExitCode::from(2);
        }
        repo_arg = Some(tok.to_string());
        i += 1;
    }

    let Some(repo) = repo_arg else {
        eprintln!(
            "usage: fdai-code-analyzer path-slice --target <fn1,fn2> [--covered-funcs <f1,f2>] [--max-files 256] [--timeout-ms 4000] [--emit-constraints] [--legacy-v1] -- <repo_dir>"
        );
        return ExitCode::from(2);
    };
    if targets.is_empty() {
        eprintln!("error: path-slice requires at least one --target symbol");
        return ExitCode::from(2);
    }

    let repo_path = PathBuf::from(&repo);
    if !repo_path.exists() {
        eprintln!("error: path does not exist: {}", repo_path.display());
        return ExitCode::from(2);
    }

    let opts = PathSliceOptions {
        repo_path,
        targets,
        covered_funcs,
        max_files,
        timeout_ms,
        emit_constraints,
        legacy_v1,
    };
    let out = execute_path_slice_json(&opts);
    match serde_json::to_string_pretty(&out) {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: failed to serialize path-slice: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fdai_path_slice_v2_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn pass1_focused_collector_finds_z_prefixed_target_beyond_alphabetical_cap() {
        let dir = mk_temp_repo("z_target");
        for idx in 0..40 {
            let _ = fs::write(
                dir.join(format!("a_noise_{idx:03}.c")),
                format!("int noise_{idx}(int x) {{ return x + {idx}; }}\n"),
            );
        }
        let _ = fs::write(
            dir.join("z_vuln_target.c"),
            r#"
#include <string.h>
#include <stdint.h>
void vuln_copy(const uint8_t *buf, size_t n) {
    char dst[16];
    if (n > 4) {
        memcpy(dst, buf, 64);
    }
}
int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    if (size >= 8 && memcmp(data, "\x89PNG", 4) == 0) {
        vuln_copy(data, size);
    }
    return 0;
}
"#,
        );

        let out = execute_path_slice_json(&PathSliceOptions {
            repo_path: dir.clone(),
            targets: vec![String::from("vuln_copy")],
            covered_funcs: vec![String::from("LLVMFuzzerTestOneInput")],
            max_files: 5,
            timeout_ms: 4_000,
            emit_constraints: true,
            legacy_v1: false,
        });

        assert_eq!(out["schema"], "fdai.code_analyzer.path_slice.v2");
        assert!(out["hops"].as_array().is_some_and(|h| !h.is_empty()));
        assert!(out["frontier_guards"]
            .as_array()
            .is_some_and(|g| !g.is_empty()));
        assert!(out["boundary_predicates"]
            .as_array()
            .is_some_and(|b| !b.is_empty()));
        assert_eq!(out["entrypoint_profile"]["input_kind"], "binary_structured");
        assert_eq!(out["coverage_incomplete"], true);
        assert!(out["truncated_receipt"]["omitted_count"].as_u64().unwrap_or(0) > 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_v1_flag_emits_strict_v1_schema_and_keys() {
        let dir = mk_temp_repo("legacy_v1");
        let _ = fs::write(
            dir.join("sample.c"),
            "void target_sink(int x) { if (x == 0x1337) { return; } }\n",
        );
        let out = execute_path_slice_json(&PathSliceOptions {
            repo_path: dir.clone(),
            targets: vec![String::from("target_sink")],
            covered_funcs: Vec::new(),
            max_files: 16,
            timeout_ms: 4_000,
            emit_constraints: false,
            legacy_v1: true,
        });
        assert_eq!(out["schema"], "fdai.code_analyzer.path_slice.v1");
        assert!(out.get("hops").is_some());
        assert!(out.get("magic_constants").is_some());
        assert!(out.get("sink_triggers").is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
