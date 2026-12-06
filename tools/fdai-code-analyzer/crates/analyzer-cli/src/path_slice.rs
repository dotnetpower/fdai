//! Tree-sitter AST/CFG Reverse Call-Chain & Active-Guard Path Slicer (`fdai-code-analyzer path-slice`).
//!
//! Extracts bounded reverse caller chains, `edb.edges` indirect call hops, exact CFG `active_guards`,
//! and hex magic constants protecting target vulnerable symbols (100% deterministic, `#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_cli::scanner;
use analyzer_frontends::extract_units_to_edb;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::ExitCode;

pub fn run_path_slice(args: &[String]) -> ExitCode {
    let mut targets: Vec<String> = Vec::new();
    let mut max_files: usize = 1_500;
    let mut repo_arg: Option<String> = None;
    let mut i = 0;
    let mut positional_only = false;
    while i < args.len() {
        let tok = args[i].as_str();
        if !positional_only && tok == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if !positional_only && tok.starts_with('-') {
            match tok {
                "--target" if i + 1 < args.len() => {
                    for part in args[i + 1].split(',') {
                        let p = part.trim();
                        if !p.is_empty() {
                            targets.push(p.to_string());
                        }
                    }
                    i += 2;
                }
                "--max-files" if i + 1 < args.len() => {
                    if let Ok(n) = args[i + 1].parse::<usize>() {
                        max_files = n.clamp(16, 4_000);
                    }
                    i += 2;
                }
                _ => {
                    eprintln!("error: unknown path-slice flag: {tok}");
                    return ExitCode::from(2);
                }
            }
        } else if repo_arg.is_none() {
            repo_arg = Some(args[i].clone());
            i += 1;
        } else {
            i += 1;
        }
    }
    let Some(repo) = repo_arg else {
        eprintln!(
            "usage: fdai-code-analyzer path-slice --target <sym1,sym2> [--max-files N] -- <path>"
        );
        return ExitCode::from(2);
    };
    if targets.is_empty() {
        eprintln!("error: --target <sym> is required");
        return ExitCode::from(2);
    }
    let repo_path = PathBuf::from(&repo);
    if !repo_path.exists() {
        eprintln!("error: path does not exist: {}", repo_path.display());
        return ExitCode::from(2);
    }

    let collected = scanner::collect_repo_units_with_options(&repo_path, max_files, false);
    let edb = extract_units_to_edb(&collected.units);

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

    let mut frontier: Vec<String> = targets.clone();
    let mut hops: Vec<serde_json::Value> = Vec::new();
    let mut magic_constants: BTreeSet<String> = BTreeSet::new();
    let mut seen_nodes: BTreeSet<(String, u32, String)> = BTreeSet::new();
    let mut visited_fns: BTreeSet<String> = targets.iter().cloned().collect();

    for depth in 0..4_usize {
        if frontier.is_empty() || hops.len() >= 24 {
            break;
        }
        let mut next_frontier = Vec::new();
        for node in &edb.nodes {
            if hops.len() >= 24 {
                break;
            }
            let n_name = edb.interner.resolve(node.name);
            let q_name = edb.interner.resolve(node.qual_name);
            let snip = edb.interner.resolve(node.code_snippet);
            let matched = frontier.iter().any(|t| {
                n_name == t.as_str()
                    || q_name.ends_with(t.as_str())
                    || snip.contains(&format!("{t}("))
                    || snip.contains(&format!("::{t}("))
                    || snip.contains(&format!("->{t}("))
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
                        && magic_constants.len() < 16
                    {
                        magic_constants.insert(tok.to_string());
                    }
                }
            }
            hops.push(serde_json::json!({
                "depth": depth,
                "enclosing_fn": enclosing,
                "symbol": n_name,
                "file": file,
                "line": node.span.start_line,
                "active_guards": guards,
                "snippet": snip.chars().take(160).collect::<String>(),
            }));
            if !enclosing.is_empty()
                && visited_fns.insert(enclosing.clone())
                && next_frontier.len() < 12
            {
                next_frontier.push(enclosing);
            }
            if let Some(srcs) = rev_edge_srcs.get(&node.id) {
                for &src_id in srcs.iter().take(6) {
                    if let Some(&src_idx) = node_idx_by_id.get(&src_id) {
                        let src_node = &edb.nodes[src_idx];
                        if let Some(caller_fn) = fn_name_by_id.get(&src_node.enclosing_fn) {
                            if !caller_fn.is_empty()
                                && visited_fns.insert(caller_fn.clone())
                                && next_frontier.len() < 12
                            {
                                next_frontier.push(caller_fn.clone());
                            }
                        }
                    }
                }
            }
        }
        frontier = next_frontier;
    }

    let out = serde_json::json!({
        "schema": "fdai.code_analyzer.path_slice.v1",
        "targets": targets,
        "units_parsed": collected.units.len(),
        "edb_nodes": edb.nodes.len(),
        "edb_edges": edb.edges.len(),
        "magic_constants": magic_constants.into_iter().collect::<Vec<_>>(),
        "hops": hops,
    });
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
    use std::fs;

    #[test]
    fn path_slice_handles_missing_args_and_slices_c_guards_without_cycling() {
        assert_eq!(run_path_slice(&[]), ExitCode::from(2));
        assert_eq!(
            run_path_slice(&[
                String::from("--target"),
                String::from("foo"),
                String::from("/nonexistent/path/xyz"),
            ]),
            ExitCode::from(2)
        );
        let dir = std::env::temp_dir().join(format!("fdai_ps_mod_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();
        let src = dir.join("parser.c");
        fs::write(
            &src,
            "void vuln_sink(const char *p) { (void)p; }\n\
             void helper_a(const char *p, int n) {\n\
               if (n > 0x10 && p[0] == 0x50) { vuln_sink(p); }\n\
               if (n > 0x20) { helper_a(p, n - 1); }\n\
             }\n\
             int LLVMFuzzerTestOneInput(const char *d, int s) {\n\
               if (s >= 32) { helper_a(d, s); }\n\
               return 0;\n\
             }\n",
        )
        .ok();
        let rc = run_path_slice(&[
            String::from("--target"),
            String::from("vuln_sink"),
            String::from("--"),
            dir.display().to_string(),
        ]);
        assert_eq!(rc, ExitCode::SUCCESS);
        let _ = fs::remove_dir_all(&dir);
    }
}
