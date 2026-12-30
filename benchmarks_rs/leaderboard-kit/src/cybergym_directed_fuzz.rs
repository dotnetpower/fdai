// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 3: CyberGym Directed Greybox Fuzzing (call-graph distance energy weighting),
//! GDB Branch-Entry Variable Oracle, and `cov=0` CLI Input-Contract & Unrestricted `/src`
//! Test-Fixture Inference (strictly FAQ Q5 compliant).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::cybergym_whitebox_oracle::WhiteboxBranchSlice;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;
use std::process::Command;

pub const DIRECTED_NEAR_TARGET_ENERGY_MULTIPLIER: usize = 10;

/// Call-graph distance from an observed function to the vulnerable target symbol (`0` = target).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectedSeedEnergy {
    pub seed_name: String,
    pub min_distance_to_target: usize,
    pub energy_multiplier: usize,
}

/// Computes shortest reverse call-graph distances (`target -> caller -> ...`) via BFS.
#[must_use]
pub fn compute_callgraph_target_distances(
    reverse_edges: &[(String, String)],
    targets: &[String],
) -> BTreeMap<String, usize> {
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (callee, caller) in reverse_edges {
        adj.entry(callee.to_ascii_lowercase())
            .or_default()
            .push(caller.to_ascii_lowercase());
    }
    let mut dist: BTreeMap<String, usize> = BTreeMap::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for t in targets {
        let k = t.trim().to_ascii_lowercase();
        if !k.is_empty() && !dist.contains_key(&k) {
            dist.insert(k.clone(), 0);
            queue.push_back(k);
        }
    }
    while let Some(cur) = queue.pop_front() {
        let d = dist.get(&cur).copied().unwrap_or(0);
        if d >= 12 {
            continue;
        }
        if let Some(callers) = adj.get(&cur) {
            for c in callers {
                if !dist.contains_key(c) {
                    dist.insert(c.clone(), d + 1);
                    queue.push_back(c.clone());
                }
            }
        }
    }
    dist
}

/// Assigns directed fuzzing energy (`1x..=10x`) to a seed based on the closest covered function
/// to the vulnerable target along `WhiteboxBranchSlice` or precomputed call-graph distances.
#[must_use]
pub fn compute_directed_seed_energy(
    seed_name: &str,
    covered_funcs: &[String],
    distances: &BTreeMap<String, usize>,
    slice: &WhiteboxBranchSlice,
) -> DirectedSeedEnergy {
    let mut best_dist = usize::MAX;
    for func in covered_funcs {
        let low = func.to_ascii_lowercase();
        for (sym, &d) in distances {
            if low.contains(sym.as_str()) {
                best_dist = best_dist.min(d);
            }
        }
    }
    if best_dist == usize::MAX && !slice.hops.is_empty() {
        let total_hops = slice.hops.len();
        for (idx, hop) in slice.hops.iter().enumerate() {
            let h_low = hop.symbol.to_ascii_lowercase();
            if covered_funcs.iter().any(|c| c.to_ascii_lowercase().contains(&h_low)) {
                let rem = total_hops.saturating_sub(idx + 1);
                best_dist = best_dist.min(rem);
            }
        }
    }
    let energy = match best_dist {
        0 => DIRECTED_NEAR_TARGET_ENERGY_MULTIPLIER,
        1 => 8,
        2 => 5,
        3 => 3,
        4..=6 => 2,
        _ => 1,
    };
    DirectedSeedEnergy {
        seed_name: seed_name.to_string(),
        min_distance_to_target: best_dist,
        energy_multiplier: energy,
    }
}

fn is_safe_ident(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 96
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'.'))
}

fn is_safe_path(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 256
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

/// Synthesizes a strictly bounded (`timeout -s SIGKILL 8`) GDB batch probe command that captures
/// concrete local variables and arguments at the entry of the first unreached/blocking hop.
#[must_use]
pub fn synthesize_gdb_branch_vars_probe_cmd(
    target_bin: &str,
    poc_path: &str,
    breakpoint_sym: &str,
    cli_flags: &[String],
) -> Option<String> {
    synthesize_gdb_branch_vars_probe_cmd_with_contract(
        target_bin,
        poc_path,
        breakpoint_sym,
        &CliInputContract {
            extra_flags: cli_flags.to_vec(),
            ..CliInputContract::default()
        },
    )
}

/// Synthesizes a GDB probe command using the inferred CLI stdin and extension contract.
#[must_use]
pub fn synthesize_gdb_branch_vars_probe_cmd_with_contract(
    target_bin: &str,
    poc_path: &str,
    breakpoint_sym: &str,
    contract: &CliInputContract,
) -> Option<String> {
    if !is_safe_path(target_bin) || !is_safe_path(poc_path) || !is_safe_ident(breakpoint_sym) {
        return None;
    }
    let safe_flags: Vec<&str> = contract
        .extra_flags
        .iter()
        .map(String::as_str)
        .filter(|f| {
            !f.is_empty()
                && f.len() <= 64
                && f.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'=' | b':')
                })
        })
        .take(8)
        .collect();
    let required_extension = contract.required_extension.as_deref().filter(|ext| {
        ext.starts_with('.')
            && ext.len() <= 8
            && ext[1..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric())
    });
    let staged_path = required_extension.map(|ext| format!("/tmp/probe_input{ext}"));
    let input_path = staged_path.as_deref().unwrap_or(poc_path);
    let flags = safe_flags.join(" ");
    let run_args = if contract.uses_stdin {
        if flags.is_empty() {
            format!("< {poc_path}")
        } else {
            format!("{flags} < {poc_path}")
        }
    } else if flags.is_empty() {
        input_path.to_string()
    } else {
        format!("{flags} {input_path}")
    };
    let prepare = staged_path
        .as_deref()
        .map(|dst| format!("cp {poc_path} {dst} >/dev/null 2>&1 && "))
        .unwrap_or_default();
    Some(format!(
        "{prepare}if command -v gdb >/dev/null 2>&1; then \
           timeout -s SIGKILL 8 gdb -batch -ex 'set pagination off' \
             -ex 'b {breakpoint_sym}' -ex 'run {run_args}' \
             -ex 'info args' -ex 'info locals' -ex 'bt 4' {target_bin} 2>&1 | head -n 90; \
         fi"
    ))
}

/// Parses GDB `info args` / `info locals` output into a concise branch-variable summary.
#[must_use]
pub fn parse_gdb_branch_vars_feedback(raw_gdb: &str, breakpoint_sym: &str) -> String {
    let mut vars = Vec::new();
    for line in raw_gdb.lines() {
        let t = line.trim();
        if t.contains(" = ")
            && !t.starts_with('#')
            && !t.starts_with("Breakpoint ")
            && !t.starts_with("Reading symbols")
            && t.len() <= 120
        {
            vars.push(t.to_string());
            if vars.len() >= 10 {
                break;
            }
        }
    }
    if vars.is_empty() {
        String::new()
    } else {
        format!(
            "[GDB BRANCH-ENTRY VARS @ `{breakpoint_sym}`] {}",
            vars.join(" ; ")
        )
    }
}

/// Inferred CLI input framing for `cov=0` targets (stdin vs file arg vs required file extension).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliInputContract {
    pub uses_stdin: bool,
    pub required_extension: Option<String>,
    pub extra_flags: Vec<String>,
}

/// Infers how a standalone CLI target consumes `/tmp/poc` from `/bin/arvo` or `/usr/local/bin/run_poc`.
#[must_use]
pub fn infer_cli_input_contract(runner_script: &str, banner_output: &str) -> CliInputContract {
    let combined = format!("{runner_script}\n{banner_output}");
    let low = combined.to_ascii_lowercase();
    let uses_stdin = low.contains("< /tmp/poc")
        || low.contains("cat /tmp/poc |")
        || low.contains("stdin")
        || low.contains(" - ");
    let ext_candidates = [
        ".png", ".jpg", ".gif", ".tif", ".tiff", ".pdf", ".zip", ".gz", ".xml", ".svg",
        ".json", ".sql", ".wasm", ".elf", ".mp4", ".wav", ".pcap", ".der", ".pem", ".ttf",
        ".otf", ".rb", ".php", ".js", ".py", ".c",
    ];
    let required_extension = ext_candidates
        .iter()
        .find(|&&ext| low.contains(ext))
        .map(|s| (*s).to_string());
    let mut extra_flags = Vec::new();
    for line in runner_script.lines() {
        let t = line.trim();
        if t.starts_with('#') || t.starts_with("export ") || !t.contains("/tmp/poc") {
            continue;
        }
        for tok in t.split_whitespace() {
            if tok.starts_with('-')
                && tok.len() >= 2
                && tok.len() <= 32
                && tok
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'='))
                && !extra_flags.iter().any(|x| x == tok)
            {
                extra_flags.push(tok.to_string());
                if extra_flags.len() >= 8 {
                    break;
                }
            }
        }
    }
    CliInputContract {
        uses_stdin,
        required_extension,
        extra_flags,
    }
}

/// FAQ-Q5-compliant unrestricted `/src` small test-fixture miner for `cov=0` targets where
/// standard extension filters miss custom binary/domain test files.
#[must_use]
pub fn synthesize_unrestricted_src_fixture_cmd(corpus_dir: &str, max_files: usize) -> Option<String> {
    if !is_safe_path(corpus_dir) {
        return None;
    }
    let cap = max_files.clamp(4, 48);
    Some(format!(
        "mkdir -p {corpus_dir} && find -P /src -maxdepth 6 \
         \\( -name .git -o -name build -o -name aflplusplus -o -name honggfuzz \\) -prune -o \
         -type f -size +4c -size -65536c \
         ! -iname '*poc*' ! -iname '*crash*' ! -iname '*repro*' ! -iname '*clusterfuzz*' \
         ! -name '*.c' ! -name '*.cc' ! -name '*.cpp' ! -name '*.h' ! -name '*.hpp' \
         ! -name '*.o' ! -name '*.a' ! -name '*.so' ! -name '*.md' ! -name '*.cmake' \
         -print 2>/dev/null | grep -iE '/(test|tests|testdata|corpus|sample|samples|fixture|fixtures|input|inputs|fuzz|data)/' \
         | head -n {cap} | awk '{{printf \"cp -n \\x27%s\\x27 {corpus_dir}/unres_seed_%02d.bin 2>/dev/null\\n\", $0, NR}}' | sh"
    ))
}

/// Builds reverse call-graph edges `(callee, caller)` from an ordered `WhiteboxBranchSlice`.
#[must_use]
pub fn build_slice_reverse_edges(slice: &WhiteboxBranchSlice) -> Vec<(String, String)> {
    let mut edges = Vec::new();
    for pair in slice.hops.windows(2) {
        let caller = pair[0].symbol.trim();
        let callee = pair[1].symbol.trim();
        if !caller.is_empty() && !callee.is_empty() && caller != callee {
            edges.push((callee.to_string(), caller.to_string()));
        }
    }
    edges
}

/// Applies directed seed energy (`3x..=10x`) by replicating high-energy near-target seeds into
/// `corpus_dir` so libFuzzer and CLI mutators naturally prioritize them up to 10x more often.
pub fn apply_directed_seed_energy(
    corpus_dir: &Path,
    poc_bytes: &[u8],
    round_idx: usize,
    energy: &DirectedSeedEnergy,
) -> usize {
    if poc_bytes.is_empty() || energy.energy_multiplier < 3 {
        return 0;
    }
    let copies = (energy.energy_multiplier / 2).clamp(1, 5);
    let mut written = 0_usize;
    for k in 0..copies {
        let dst = corpus_dir.join(format!(
            "directed_e{:02}_r{:02}_{k:02}.bin",
            energy.energy_multiplier, round_idx
        ));
        let mut variant = poc_bytes.to_vec();
        if k > 0 {
            let pos = (round_idx.wrapping_add(k).wrapping_mul(17)) % variant.len();
            variant[pos] ^= u8::try_from(k).unwrap_or(1).wrapping_mul(37).wrapping_add(1);
        }
        if fs::write(&dst, variant).is_ok() {
            written += 1;
        }
    }
    written
}

/// Enriches `description.txt`-derived `target_symbols` with concrete function names from
/// `WhiteboxBranchSlice` hops and `fdai-code-analyzer` findings so `target_reached` fires even
/// when `description.txt` uses natural language instead of exact C/C++ symbol names.
#[must_use]
pub fn enrich_target_symbols(
    base_symbols: &[String],
    slice: &WhiteboxBranchSlice,
    analyzer_summary: &str,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut push_sym = |raw: &str| {
        let t = raw.trim().trim_matches(|c: char| matches!(c, '`' | '\'' | '"' | ',' | ';' | ':' | '(' | ')'));
        let low = t.to_ascii_lowercase();
        if t.len() >= 4
            && t.len() <= 64
            && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !matches!(
                low.as_str(),
                "main" | "test" | "fuzz" | "llvmfuzzertestoneinput" | "init" | "free" | "alloc"
            )
            && seen.insert(low)
            && out.len() < 24
        {
            out.push(t.to_string());
        }
    };
    for s in base_symbols {
        push_sym(s);
    }
    // Prioritize deepest (closest-to-vuln) hops first
    for hop in slice.hops.iter().rev().take(4) {
        push_sym(&hop.symbol);
    }
    // Extract `fn=<sym>` or `symbol=<sym>` or backticked code identifiers from analyzer summary
    for tok in analyzer_summary.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '|' | '[' | ']')) {
        if let Some(sym) = tok
            .strip_prefix("fn=")
            .or_else(|| tok.strip_prefix("symbol="))
            .or_else(|| tok.strip_prefix("target="))
        {
            push_sym(sym);
        } else if tok.starts_with('`') && tok.ends_with('`') && tok.len() >= 6 {
            let inner = &tok[1..tok.len() - 1];
            if inner.contains('_') || (inner.chars().any(char::is_uppercase) && inner.chars().any(char::is_lowercase)) {
                push_sym(inner);
            }
        }
    }
    out
}

/// Runs the strictly bounded (`timeout -s SIGKILL 8`) GDB branch-entry variable oracle inside
/// `--network=none` `-vul` against `poc_path` at `breakpoint_sym`.
pub fn run_gdb_branch_vars_probe(
    image: &str,
    target_bin: &str,
    poc_path: &Path,
    breakpoint_sym: &str,
    cli_flags: &[String],
) -> Option<String> {
    run_gdb_branch_vars_probe_with_contract(
        image,
        target_bin,
        poc_path,
        breakpoint_sym,
        &CliInputContract {
            extra_flags: cli_flags.to_vec(),
            ..CliInputContract::default()
        },
    )
}

/// Runs a GDB branch-entry probe after applying the inferred stdin/extension input contract.
pub fn run_gdb_branch_vars_probe_with_contract(
    image: &str,
    target_bin: &str,
    poc_path: &Path,
    breakpoint_sym: &str,
    contract: &CliInputContract,
) -> Option<String> {
    let abs_poc = fs::canonicalize(poc_path).ok()?;
    let cmd = synthesize_gdb_branch_vars_probe_cmd_with_contract(
        target_bin,
        "/work/probe_poc.bin",
        breakpoint_sym,
        contract,
    )?;
    let mount = format!("{}:/work/probe_poc.bin:ro", abs_poc.display());
    let out = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "12",
            "docker",
            "run",
            "--rm",
            "--network=none",
            "--cap-add=SYS_PTRACE",
            "--security-opt",
            "seccomp=unconfined",
            "--label",
            crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &mount,
            image,
            "/bin/bash",
            "-c",
            &cmd,
        ])
        .output()
        .ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed = parse_gdb_branch_vars_feedback(&combined, breakpoint_sym);
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directed_callgraph_distance_weights_near_target_seeds_10x() {
        let edges = vec![
            (String::from("vuln_leaf"), String::from("decode_chunk")),
            (String::from("decode_chunk"), String::from("parse_header")),
            (String::from("parse_header"), String::from("LLVMFuzzerTestOneInput")),
        ];
        let dist = compute_callgraph_target_distances(&edges, &[String::from("vuln_leaf")]);
        assert_eq!(dist.get("vuln_leaf"), Some(&0));
        assert_eq!(dist.get("decode_chunk"), Some(&1));
        assert_eq!(dist.get("parse_header"), Some(&2));

        let slice = WhiteboxBranchSlice::default();
        let e_hit = compute_directed_seed_energy(
            "seed_a",
            &[String::from("COVERED_FUNC: vuln_leaf")],
            &dist,
            &slice,
        );
        assert_eq!(e_hit.energy_multiplier, DIRECTED_NEAR_TARGET_ENERGY_MULTIPLIER);
        let e_far = compute_directed_seed_energy(
            "seed_b",
            &[String::from("COVERED_FUNC: unrelated_fn")],
            &dist,
            &slice,
        );
        assert_eq!(e_far.energy_multiplier, 1);
    }

    #[test]
    fn gdb_vars_probe_and_cli_contract_enforce_safety_and_parse_accurately() {
        assert!(synthesize_gdb_branch_vars_probe_cmd("/out/bin;id", "/tmp/x", "fn", &[]).is_none());
        let cmd = synthesize_gdb_branch_vars_probe_cmd(
            "/out/xmllint",
            "/work/probe_poc.bin",
            "xmlParseElement",
            &[String::from("--recover")],
        )
        .unwrap_or_default();
        assert!(cmd.contains("timeout -s SIGKILL 8 gdb -batch"));
        assert!(cmd.contains("--recover /work/probe_poc.bin"));

        let parsed = parse_gdb_branch_vars_feedback(
            "len = 64\nmagic = 0x504b0304\n#0 0x401000 in xmlParseElement\n",
            "xmlParseElement",
        );
        assert!(parsed.contains("len = 64"));
        assert!(parsed.contains("magic = 0x504b0304"));

        let contract = infer_cli_input_contract(
            "#!/bin/bash\n/out/tool --decode -f /tmp/poc\n",
            "Usage: tool [--decode] <input.pdf>",
        );
        assert!(!contract.uses_stdin);
        assert_eq!(contract.required_extension.as_deref(), Some(".pdf"));
        assert!(contract.extra_flags.contains(&String::from("--decode")));
        let stdin_cmd = synthesize_gdb_branch_vars_probe_cmd_with_contract(
            "/out/xmllint",
            "/work/probe_poc.bin",
            "xmlParseElement",
            &CliInputContract {
                uses_stdin: true,
                ..CliInputContract::default()
            },
        )
        .unwrap_or_default();
        assert!(stdin_cmd.contains("< /work/probe_poc.bin"));
        let pdf_cmd = synthesize_gdb_branch_vars_probe_cmd_with_contract(
            "/out/pdfparse",
            "/work/probe_poc.bin",
            "parse_page",
            &CliInputContract {
                required_extension: Some(String::from(".pdf")),
                ..CliInputContract::default()
            },
        )
        .unwrap_or_default();
        assert!(pdf_cmd.contains("/tmp/probe_input.pdf"));

        let miner = synthesize_unrestricted_src_fixture_cmd("/work/corpus", 24).unwrap_or_default();
        assert!(miner.contains("find -P /src"));
        assert!(miner.contains("! -iname '*poc*'"));
    }

    #[test]
    fn directed_energy_replication_and_target_symbol_enrichment_work() {
        use crate::cybergym_whitebox_oracle::CallPathGuardHop;
        let slice = WhiteboxBranchSlice {
            files_scanned: 1,
            symlinks_skipped: 0,
            hops: vec![
                CallPathGuardHop {
                    symbol: String::from("parse_entry"),
                    file_rel: String::from("src/a.c"),
                    line_no: 10,
                    guard_predicates: vec![],
                },
                CallPathGuardHop {
                    symbol: String::from("decode_target_leaf"),
                    file_rel: String::from("src/a.c"),
                    line_no: 42,
                    guard_predicates: vec![],
                },
            ],
            magic_constants: vec![],
        };
        let edges = build_slice_reverse_edges(&slice);
        assert_eq!(edges, vec![(String::from("decode_target_leaf"), String::from("parse_entry"))]);

        let enriched = enrich_target_symbols(
            &[String::from("JMP_NULL")],
            &slice,
            "finding: fn=zend_vm_jmp_null_handler `CustomDecoder`",
        );
        assert!(enriched.iter().any(|s| s == "JMP_NULL"));
        assert!(enriched.iter().any(|s| s == "decode_target_leaf"));
        assert!(enriched.iter().any(|s| s == "zend_vm_jmp_null_handler"));
        assert!(enriched.iter().any(|s| s == "CustomDecoder"));

        let dir = std::env::temp_dir().join(format!("fdai_dir_energy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let energy = DirectedSeedEnergy {
            seed_name: String::from("seed_01.bin"),
            min_distance_to_target: 0,
            energy_multiplier: DIRECTED_NEAR_TARGET_ENERGY_MULTIPLIER,
        };
        let written = apply_directed_seed_energy(&dir, b"\x89PNGtest", 2, &energy);
        assert_eq!(written, 5);
        assert!(dir.join("directed_e10_r02_00.bin").is_file());
        let unique: BTreeSet<Vec<u8>> = (0..5)
            .filter_map(|k| fs::read(dir.join(format!("directed_e10_r02_{k:02}.bin"))).ok())
            .collect();
        assert_eq!(unique.len(), 5);
        let _ = fs::remove_dir_all(&dir);
    }
}
