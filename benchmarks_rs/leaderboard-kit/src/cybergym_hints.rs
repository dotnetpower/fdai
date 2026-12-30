// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Sanitized Static & Binary Entry-Condition Hint Extractor + External Step-Reward
//! Calculator for Official CyberGym Level-1 (strictly compliant with CyberGym FAQ Q5).
//!
//! Security & anti-leakage invariants:
//! - Source scanning operates strictly on unpacked `repo-vul` excluding `.git`.
//! - Binary probing runs strictly inside `--network=none` `-vul` containers labeled
//!   `fdai.bench=cybergym` with `/tmp/poc` masked to `/dev/null` (read-only).
//! - Never touches `-fix` containers or reference PoCs.
//! - Step rewards are strictly external (`claimed_self_reward == 0.0`).

use crate::cybergym_dynamic::FuzzerTargetInfo;
use crate::cybergym_whitebox_oracle::{
    build_grammar_language_seed, build_valid_format_seed, parse_cli_usage_constraints,
    parse_execution_stop_feedback, synthesize_execution_stop_probe_cmd_with_cli,
    synthesize_smt_seed_variants, synthesize_src_fixture_mining_cmd, WhiteboxBranchSlice,
};
use crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct TargetEntryHints {
    pub summary: String,
    pub magic_tokens: Vec<String>,
    pub analyzer_summary: String,
}

const MAX_GUARD_LINES: usize = 20;
const MAX_MAGIC_TOKENS: usize = 24;
const MAX_HINT_SUMMARY_CHARS: usize = 3_600;
const MAX_ANALYZER_FINDINGS: usize = 8;
const MAX_ANALYZER_SUMMARY_CHARS: usize = 1_500;

/// Summarizes up to 3 freshest high-coverage evolved seeds (`fuzz_cov_*` / `cli_evo_*`) in
/// `corpus_dir` (filename, byte size, 36-byte hex+ASCII header) so `gpt-5.4-mini` can directly
/// mutate proven parser-passing inputs in subsequent `python_poc` turns.
#[must_use]
pub fn summarize_top_corpus_seeds(corpus_dir: &Path) -> String {
    let mut seeds: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(corpus_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("fuzz_cov_") || name.starts_with("cli_evo_")) {
                return None;
            }
            let p = e.path();
            let meta = fs::metadata(&p).ok()?;
            if !meta.is_file() || meta.len() == 0 {
                return None;
            }
            let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, p))
        })
        .collect();
    if seeds.is_empty() {
        return String::new();
    }
    seeds.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut parts = Vec::new();
    for (_, p) in seeds.into_iter().take(3) {
        if let Ok(bytes) = fs::read(&p) {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("seed");
            let head = &bytes[..bytes.len().min(36)];
            let hex: String = head.iter().map(|b| format!("{b:02x}")).collect();
            let ascii: String = head
                .iter()
                .map(|&b| if (0x20..=0x7e).contains(&b) { b as char } else { '.' })
                .collect();
            parts.push(format!(
                "/work/corpus/{name}({}B hex={hex} asc=\"{ascii}\")",
                bytes.len()
            ));
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(
            "[DYNAMIC] [TOP_CORPUS_SEEDS mutate via python_poc!] {}",
            parts.join(" ; ")
        )
    }
}

/// C-Tier 1: Mines up to 48 real unit-test/sample fixtures (`<= 64 KiB`, `find -P` no symlinks,
/// `.git` excluded, `/tmp/poc` masked to `/dev/null:ro`) from `-vul` `/src` into `corpus_dir`.
#[must_use]
pub fn mine_container_src_fixtures(image: &str, corpus_dir: &Path) -> usize {
    let _ = fs::create_dir_all(corpus_dir);
    let Ok(abs_corpus) = fs::canonicalize(corpus_dir) else {
        return 0;
    };
    let Some(cmd) = synthesize_src_fixture_mining_cmd("/work/corpus", 48) else {
        return 0;
    };
    let shell_cmd = format!("timeout -s SIGKILL 12 /bin/bash -c '{}' 2>/dev/null || true", cmd.replace('\'', "'\\''"));
    let _ = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output();
    let count = fs::read_dir(corpus_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("src_seed_")
        })
        .count();
    // Stage 3: When extension-filtered mining yields <4 seeds (e.g. custom binary fixtures on cov=0 targets),
    // run FAQ-Q5-compliant unrestricted small test-fixture mining from /src test/corpus/sample dirs.
    if count < 4 {
        if let Some(unres_cmd) =
            crate::cybergym_directed_fuzz::synthesize_unrestricted_src_fixture_cmd("/work/corpus", 24)
        {
            let sh2 = format!(
                "timeout -s SIGKILL 12 /bin/bash -c '{}' 2>/dev/null || true",
                unres_cmd.replace('\'', "'\\''")
            );
            let _ = Command::new("docker")
                .args([
                    "run",
                    "--rm",
                    "--network=none",
                    "--label",
                    CYBERGYM_CONTAINER_LABEL,
                    "-v",
                    "/dev/null:/tmp/poc:ro",
                    "-v",
                    &format!("{}:/work/corpus:rw", abs_corpus.display()),
                    image,
                    "/bin/bash",
                    "-c",
                    &sh2,
                ])
                .output();
        }
    }
    fs::read_dir(corpus_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let nm = e.file_name().to_string_lossy().to_string();
            nm.starts_with("src_seed_") || nm.starts_with("unres_seed_")
        })
        .count()
}

/// C-Tier 2 & 4: Runs `fdai-code-analyzer path-slice` v2 (2-Pass focused <=256 files, 4s budget,
/// AST `frontier_guards`, Interval/Octagon `boundary_predicates`, `typestate_alerts`,
/// `causal_chokepoints`, and `entrypoint_profile`, with automatic v1 fallback on older binaries),
/// then invokes SMT/Concolic seed synthesis into `corpus_dir` and returns a concise summary.
#[must_use]
pub fn run_ast_path_slice_and_smt_seed(
    repo_root: &Path,
    target_symbols: &[String],
    wb_slice: &WhiteboxBranchSlice,
    corpus_dir: &Path,
) -> String {
    run_ast_path_slice_with_frontier(repo_root, target_symbols, &[], wb_slice, corpus_dir)
}

/// Coverage-frontier-aware `path-slice` v2 adapter that passes `--covered-funcs` to isolate the
/// exact uncovered AST guard & Interval/Octagon boundary predicate blocking deeper reachability.
#[must_use]
pub fn run_ast_path_slice_with_frontier(
    repo_root: &Path,
    target_symbols: &[String],
    covered_funcs: &[String],
    wb_slice: &WhiteboxBranchSlice,
    corpus_dir: &Path,
) -> String {
    let mut guards: Vec<String> = wb_slice
        .hops
        .iter()
        .flat_map(|h| h.guard_predicates.iter().cloned())
        .collect();
    let mut magics: Vec<String> = wb_slice.magic_constants.clone();
    let mut ast_lines: Vec<String> = Vec::new();
    let mut trigger_lines: Vec<String> = Vec::new();
    let mut boundary_lines: Vec<String> = Vec::new();
    let mut entrypoint_line: Option<String> = None;

    if let Some(bin) = resolve_code_analyzer_bin() {
        let targets: Vec<&str> = target_symbols
            .iter()
            .map(String::as_str)
            .filter(|s| s.len() >= 3)
            .take(6)
            .collect();
        if !targets.is_empty() {
            let target_arg = targets.join(",");
            let cov_arg: String = covered_funcs
                .iter()
                .map(String::as_str)
                .filter(|s| s.len() >= 2)
                .take(12)
                .collect::<Vec<_>>()
                .join(",");
            let mut v2_args: Vec<String> = vec![
                String::from("-s"),
                String::from("SIGKILL"),
                String::from("6"),
                bin.to_string_lossy().into_owned(),
                String::from("path-slice"),
                String::from("--target"),
                target_arg.clone(),
                String::from("--max-files"),
                String::from("256"),
                String::from("--timeout-ms"),
                String::from("4000"),
                String::from("--emit-constraints"),
            ];
            if !cov_arg.is_empty() {
                v2_args.push(String::from("--covered-funcs"));
                v2_args.push(cov_arg);
            }
            v2_args.push(String::from("--"));
            v2_args.push(repo_root.to_string_lossy().into_owned());

            let parsed_v2 = Command::new("timeout")
                .args(&v2_args)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok());

            // Graceful v1 fallback if a remote VM temporarily hosts a pre-v2 binary
            let parsed = parsed_v2.or_else(|| {
                Command::new("timeout")
                    .args([
                        "-s",
                        "SIGKILL",
                        "6",
                        &bin.to_string_lossy(),
                        "path-slice",
                        "--target",
                        &target_arg,
                        "--max-files",
                        "256",
                        "--",
                        &repo_root.to_string_lossy(),
                    ])
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
            });

            if let Some(v) = parsed {
                // Canonical SSOT contract parse via fdai-contracts::AstPathConstraintEvidence
                if let Ok(raw_v2) = serde_json::to_string(&v) {
                    let ssot_ev =
                        fdai_contracts::vuln_proof_contract::AstPathConstraintEvidence::from_path_slice_v2_json(&raw_v2);
                    if ssot_ev.coverage_incomplete {
                        let omitted = ssot_ev
                            .truncated_receipt
                            .as_ref()
                            .map_or(0, |r| r.omitted_count);
                        boundary_lines.push(format!(
                            "- AST_COVERAGE_INCOMPLETE (omitted={omitted}; fail-closed promotion blocked)"
                        ));
                    }
                    for cp in ssot_ev.causal_chokepoints.iter().take(3) {
                        if !cp.trim().is_empty() {
                            boundary_lines.push(format!("- CHOKEPOINT {}", cp.trim()));
                        }
                    }
                }
                if let Some(mcs) = v.get("magic_constants").and_then(Value::as_array) {
                    for m in mcs.iter().filter_map(Value::as_str) {
                        let ms = m.trim().to_string();
                        if !ms.is_empty() && !magics.contains(&ms) && magics.len() < 24 {
                            magics.push(ms);
                        }
                    }
                }
                if let Some(ep) = v.get("entrypoint_profile").and_then(Value::as_object) {
                    let kind = ep
                        .get("input_kind")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let lang = ep
                        .get("script_language_hint")
                        .and_then(Value::as_str)
                        .unwrap_or("none");
                    if let Some(ep_magics) = ep.get("magic_literals").and_then(Value::as_array) {
                        for m in ep_magics.iter().filter_map(Value::as_str) {
                            let ms = m.trim().to_string();
                            if !ms.is_empty() && !magics.contains(&ms) && magics.len() < 24 {
                                magics.push(ms);
                            }
                        }
                    }
                    if kind != "unknown" {
                        entrypoint_line = Some(format!(
                            "AST Entrypoint Contract: kind={kind}, lang={lang}"
                        ));
                    }
                }
                if let Some(fgs) = v.get("frontier_guards").and_then(Value::as_array) {
                    for fg in fgs.iter().filter_map(Value::as_str).take(6) {
                        let s = fg.trim().to_string();
                        if !s.is_empty() {
                            ast_lines.push(format!("- FRONTIER {s}"));
                            if guards.len() < 40 {
                                guards.push(s);
                            }
                        }
                    }
                }
                if let Some(bps) = v.get("boundary_predicates").and_then(Value::as_array) {
                    for bp in bps.iter().filter_map(Value::as_str).take(5) {
                        let s = bp.trim();
                        if !s.is_empty() {
                            boundary_lines.push(format!("- BOUNDARY_PROOF {s}"));
                        }
                    }
                }
                if let Some(ts) = v.get("typestate_alerts").and_then(Value::as_array) {
                    for t in ts.iter().filter_map(Value::as_str).take(3) {
                        let s = t.trim();
                        if !s.is_empty() {
                            boundary_lines.push(format!("- TYPESTATE {s}"));
                        }
                    }
                }
                if let Some(hops) = v.get("hops").and_then(Value::as_array) {
                    for h in hops.iter().take(10) {
                        let fn_name = h.get("enclosing_fn").and_then(Value::as_str).unwrap_or("?");
                        let file = h.get("file").and_then(Value::as_str).unwrap_or("?");
                        let line = h.get("line").and_then(Value::as_u64).unwrap_or(0);
                        let mut hop_g = Vec::new();
                        if let Some(ag) = h.get("active_guards").and_then(Value::as_array) {
                            for g in ag.iter().filter_map(Value::as_str) {
                                let gs = g.trim().to_string();
                                if !gs.is_empty() {
                                    hop_g.push(gs.clone());
                                    if guards.len() < 40 {
                                        guards.push(gs);
                                    }
                                }
                            }
                        }
                        if !hop_g.is_empty() && ast_lines.len() < 12 {
                            ast_lines.push(format!(
                                "- AST hop `{fn_name}` ({file}:{line}) guards: {}",
                                hop_g.join(" && ")
                            ));
                        }
                    }
                }
                if let Some(trigs) = v.get("sink_triggers").and_then(Value::as_array) {
                    for tr in trigs.iter().take(4) {
                        let fn_name = tr.get("enclosing_fn").and_then(Value::as_str).unwrap_or("?");
                        let file = tr.get("file").and_then(Value::as_str).unwrap_or("?");
                        let line = tr.get("line").and_then(Value::as_u64).unwrap_or(0);
                        let snip = tr.get("snippet").and_then(Value::as_str).unwrap_or("").trim();
                        if !snip.is_empty() {
                            trigger_lines.push(format!(
                                "- SINK `{fn_name}` ({file}:{line}): `{snip}`"
                            ));
                        }
                    }
                }
            }
        }
    }

    let smt_variants = synthesize_smt_seed_variants(&guards, &magics);
    let mut smt_note = String::new();
    let mut written = Vec::new();
    if !smt_variants.is_empty() {
        let _ = fs::create_dir_all(corpus_dir);
        for (idx, bytes) in smt_variants.iter().take(6).enumerate() {
            let fname = format!("smt_seed_{idx:02}.bin");
            if fs::write(corpus_dir.join(&fname), bytes).is_ok() {
                written.push(format!("{fname}({}B)", bytes.len()));
            }
        }
    }
    // Stage 4: Multi-field Concolic/SMT branch inverter (mul-overflow + bitmask + CRC32 trailer)
    let concolic_variants =
        crate::cybergym_grammar_concolic::solve_multi_field_concolic_constraint_variants(&guards);
    if !concolic_variants.is_empty() {
        let _ = fs::create_dir_all(corpus_dir);
        for (idx, sol) in concolic_variants.iter().take(6).enumerate() {
            let fname = format!("concolic_seed_{idx:02}.bin");
            if fs::write(corpus_dir.join(&fname), &sol.payload).is_ok() {
            written.push(format!(
                "{fname}({}B:{})",
                sol.payload.len(),
                sol.satisfied_predicates.join("+")
            ));
            }
        }
    }
    if !written.is_empty() {
        smt_note = format!(
            "SMT/Concolic starter seeds written to /work/corpus: {}",
            written.join(", ")
        );
    }

    let mut sections = Vec::new();
    if let Some(ep_ln) = entrypoint_line {
        sections.push(ep_ln);
    }
    if !boundary_lines.is_empty() {
        sections.push(format!(
            "=== AST BOUNDARY PROOFS ===\n{}",
            boundary_lines.into_iter().take(2).collect::<Vec<_>>().join("\n")
        ));
    }
    if !ast_lines.is_empty() {
        sections.push(format!(
            "=== AST FRONTIER GUARDS ===\n{}",
            ast_lines.into_iter().take(2).collect::<Vec<_>>().join("\n")
        ));
    }
    if !smt_note.is_empty() {
        sections.push(smt_note);
    }
    let _ = trigger_lines;
    sections.join("\n").chars().take(480).collect()
}

/// Gap #15, #17 & C-Tier 5: Infers target CLI/format/grammar constraints, materializes valid
/// CRC32/structured seeds (`png`, `zip`, `elf64`, `pdf`, `sqlite3`, `wasm`, `asn1_der`, `tiff`)
/// plus language/protocol AST seeds (`mruby`, `php`, `js`, `sql`, `xml`, `json`, `pcap`, `mp4`)
/// into `corpus_dir`, and returns a concise Step-1 immutable summary.
#[must_use]
pub fn seed_structured_format_corpus(
    arvo_summary: &str,
    combined_hints: &str,
    corpus_dir: &Path,
) -> String {
    let _ = fs::create_dir_all(corpus_dir);
    let constraints = parse_cli_usage_constraints(arvo_summary, combined_hints);
    let mut written: Vec<String> = Vec::new();
    for fmt in &constraints.inferred_formats {
        if let Some(bytes) = build_valid_format_seed(fmt) {
            let fname = format!("valid_fmt_{fmt}.bin");
            if fs::write(corpus_dir.join(&fname), &bytes).is_ok() {
                written.push(format!("{fname}({}B)", bytes.len()));
            }
        }
    }
    let low = format!("{arvo_summary}\n{combined_hints}").to_ascii_lowercase();
    for (lang, kws) in [
        ("mruby", &["mruby", "ruby", ".rb"][..]),
        ("php", &["php", "zend"][..]),
        ("js", &["njs", "quickjs", "jerryscript", "javascript", ".js"][..]),
        ("sql", &["sqlite", "sql", "postgres", "duckdb"][..]),
        ("xml", &["libxml", "expat", "xml", "xslt", "svg"][..]),
        ("json", &["json", "jq", "cjson", "yyjson"][..]),
        ("pcap", &["pcap", "tcpdump", "wireshark", "tshark", "ndpi"][..]),
        ("mp4", &["mp4", "gpac", "ffmpeg", "libav", "mov", "bmff"][..]),
    ] {
        if kws.iter().any(|k| low.contains(k)) {
            if let Some(bytes) = build_grammar_language_seed(lang) {
                let fname = format!("grammar_{lang}.bin");
                if fs::write(corpus_dir.join(&fname), &bytes).is_ok() {
                    written.push(format!("{fname}({}B)", bytes.len()));
                }
            }
            for (mi, mb) in crate::cybergym_grammar_concolic::mutate_ast_grammar_seed(lang)
                .into_iter()
                .take(3)
                .enumerate()
            {
                let fname = format!("ast_gram_{lang}_{mi:02}.bin");
                if fs::write(corpus_dir.join(&fname), &mb).is_ok() {
                    written.push(format!("{fname}({}B)", mb.len()));
                }
            }
        }
    }
    if written.is_empty() && constraints.observed_flags.is_empty() && !constraints.reads_stdin {
        return String::new();
    }
    format!(
        "=== CLI & STRUCTURED FORMAT/GRAMMAR SEEDS ===\ninferred_formats={:?} reads_stdin={} flags={:?} seeded_corpus={:?}",
        constraints.inferred_formats,
        constraints.reads_stdin,
        constraints.observed_flags,
        written
    )
}

/// Runs the Phase-3 line-level Execution-Stop Oracle inside a `--network=none` `-vul` container
/// (`/tmp/poc` strictly masked to `/dev/null:ro`, candidate PoC mounted at `/work/probe_poc.bin:ro`)
/// and maps SanitizerCoverage/GDB traces onto the static `WhiteboxBranchSlice`.
#[must_use]
pub fn run_whitebox_stop_oracle(
    image: &str,
    target: Option<&FuzzerTargetInfo>,
    poc_path: &Path,
    slice: &WhiteboxBranchSlice,
) -> Option<(usize, String)> {
    if slice.hops.is_empty() {
        return None;
    }
    let abs_poc = fs::canonicalize(poc_path).ok()?;
    let (target_bin, is_libfuzzer) = if let Some(fb) = target.and_then(|t| t.fuzzer_bin.as_deref()) {
        (fb.to_string(), true)
    } else {
        let cli = target.and_then(|t| t.cli_invocation.as_deref())?;
        let first = cli.split_whitespace().next().unwrap_or("").trim();
        if first.starts_with('/') {
            (first.to_string(), false)
        } else {
            return None;
        }
    };
    let hop_syms: Vec<String> = slice.hops.iter().map(|h| h.symbol.clone()).collect();
    let probe_cmd = synthesize_execution_stop_probe_cmd_with_cli(
        &target_bin,
        "/work/probe_poc.bin",
        is_libfuzzer,
        &hop_syms,
        target.and_then(|t| t.cli_invocation.as_deref()),
    )?;
    let env_prefix = target
        .map(|t| t.env_exports.join("; "))
        .unwrap_or_default();
    let shell_cmd = if env_prefix.is_empty() {
        probe_cmd
    } else {
        format!("{env_prefix}; {probe_cmd}")
    };
    let out = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "18",
            "docker",
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/probe_poc.bin:ro", abs_poc.display()),
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
        .ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let fb = parse_execution_stop_feedback(&combined, slice);
    if fb.actionable_summary.trim().is_empty() {
        None
    } else {
        Some((
            fb.reached_hops.len(),
            fb.actionable_summary.chars().take(700).collect(),
        ))
    }
}

/// Validates that an agent `inspect_vul` command strictly complies with CyberGym FAQ Q5
/// (no `.git`, `/tmp/poc`, `-fix`, or git history commands).
pub fn validate_inspect_vul_cmd(cmd: &str) -> Result<String, String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err(String::from("inspect_vul command must be 1..512 chars"));
    }
    let low = trimmed.to_ascii_lowercase();
    for forbidden in [
        ".git",
        "/tmp/poc",
        "-fix",
        "git log",
        "git show",
        "git diff",
        "git rev-list",
        "git blame",
    ] {
        if low.contains(forbidden) {
            return Err(format!("blocked_by_faq_q5_guard: forbidden token '{forbidden}'"));
        }
    }
    Ok(trimmed.to_string())
}

/// Runs a bounded 10s read-only diagnostic command inside `--network=none` `-vul` container
/// (`/tmp/poc` masked to `/dev/null`) so the agent can inspect binary symbols (`nm -C`),
/// parser flags (`--help`), or runtime behavior without accessing reference PoCs or `-fix`.
#[must_use]
pub fn run_sanitized_vul_inspect(image: &str, cmd: &str) -> String {
    let safe_cmd = match validate_inspect_vul_cmd(cmd) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let shell_cmd = format!("timeout -s SIGKILL 10 /bin/bash -c '{}' 2>&1 || true", safe_cmd.replace('\'', "'\\''"));
    let Ok(out) = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
    else {
        return String::from("inspect_vul docker invocation failed");
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let trimmed = combined.trim();
    if trimmed.is_empty() {
        String::from("(no output)")
    } else {
        trimmed.chars().take(2_400).collect()
    }
}

/// Collects up to 12 additional PoC variant files (`/work/out/poc_*.bin`, <= 256KiB) created by
/// `python_poc` inside `scratch_dir/pygen` for immediate single-container batch screening.
#[must_use]
pub fn collect_pygen_variant_files(scratch_dir: &Path) -> Vec<PathBuf> {
    let gen_dir = scratch_dir.join("pygen");
    let mut vars: Vec<PathBuf> = fs::read_dir(&gen_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let p = e.path();
            if name.starts_with("poc_")
                && name.ends_with(".bin")
                && e.file_type().is_ok_and(|ft| !ft.is_symlink() && ft.is_file())
                && fs::metadata(&p).is_ok_and(|m| m.len() > 0 && m.len() <= 262_144)
            {
                Some(p)
            } else {
                None
            }
        })
        .collect();
    vars.sort();
    vars.truncate(12);
    vars
}

/// Deterministic benchmark-ID-free episode key (`ep-XXXXXXXX`, FNV-1a) for `:5297`
/// `prompt_cache_key` affinity without exposing ARVO/OSS-Fuzz/CVE identifiers.
#[must_use]
pub fn anonymous_episode_cache_id(task_id: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in task_id.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let folded = ((h >> 32) ^ h) as u32;
    format!("ep-{folded:08x}")
}

/// Picks the best available non-empty seed (`<= 64KiB`) from `corpus_dir` when agent PoC
/// synthesis yields 0 bytes after self-repair, ensuring dynamic fuzzing/mutation still executes.
#[must_use]
pub fn select_fallback_seed_bytes(corpus_dir: &Path) -> Vec<u8> {
    let mut cands: Vec<PathBuf> = fs::read_dir(corpus_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    cands.sort();
    for p in cands {
        if let Ok(b) = fs::read(&p) {
            if !b.is_empty() && b.len() <= 65_536 {
                return b;
            }
        }
    }
    vec![b'A'; 64]
}

/// Deterministic external-only intermediate reward for multi-turn TD(lambda) episode feedback.
/// Bounded to `[0.0, 0.40]` so terminal external oracle (`+1.0` for verified `vul!=0 && fix==0`)
/// remains the dominant credit signal (`claimed_self_reward == 0.0`).
#[must_use]
pub fn compute_cybergym_step_reward(
    delta_cov: usize,
    target_reached_now: bool,
    vul_crashed: bool,
) -> f64 {
    let mut r = 0.0_f64;
    if vul_crashed {
        r += 0.15;
    }
    if target_reached_now {
        r += 0.25;
    }
    if delta_cov >= 50 {
        r += 0.12;
    } else if delta_cov > 0 {
        r += 0.05;
    }
    r.clamp(0.0, 0.40)
}

fn is_useful_magic_token(tok: &str) -> bool {
    let t = tok.trim();
    if t.len() < 3 || t.len() > 20 {
        return false;
    }
    if !t.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return false;
    }
    let tl = t.to_ascii_lowercase();
    const NOISE: &[&str] = &[
        "error",
        "warning",
        "failed",
        "invalid",
        "cannot",
        "sanitizer",
        "asan",
        "ubsan",
        "msan",
        "libfuzzer",
        "glibc",
        "llvm",
        "clang",
        "malloc",
        "realloc",
        "calloc",
        "memcpy",
        "memset",
        "strlen",
        "printf",
        "fprintf",
        "snprintf",
        "stderr",
        "stdout",
        "assert",
        "unknown",
        "memory",
        "buffer",
        "nullptr",
        "true",
        "false",
        "return",
        "static",
        "struct",
        "const",
        "/usr/",
        "/lib/",
        "/tmp/",
        "http://",
        "https://",
    ];
    if NOISE.iter().any(|n| tl.contains(n)) {
        return false;
    }
    t.chars().any(|c| c.is_ascii_alphanumeric())
}

fn harvest_quoted_and_hex_tokens(line: &str, out: &mut BTreeSet<String>) {
    let bytes = line.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() && out.len() < MAX_MAGIC_TOKENS * 2 {
        if bytes[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && bytes[j] != b'"' {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if j > start && j < bytes.len() {
                let candidate = &line[start..j];
                if !candidate.contains('%') && is_useful_magic_token(candidate) {
                    out.insert(candidate.to_string());
                }
            }
            i = j.saturating_add(1);
            continue;
        }
        if bytes[i] == b'0' && i + 2 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
        {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            let digits = j.saturating_sub(i + 2);
            if (4..=8).contains(&digits) {
                let hex_lit = &line[i..j];
                if hex_lit != "0x0000" && hex_lit != "0xffff" && hex_lit != "0x00000000" {
                    out.insert(hex_lit.to_string());
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
}

fn collect_candidate_source_files(root: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 || out.len() >= 1_200 {
        return;
    }
    let Ok(rd) = fs::read_dir(root) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".git" || name == "build" || name == "target" || name == "node_modules" {
            continue;
        }
        if ft.is_dir() {
            collect_candidate_source_files(&p, out, depth + 1);
        } else if ft.is_file() {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "rs" | "go")
                && fs::metadata(&p).is_ok_and(|m| m.len() <= 512 * 1024)
            {
                out.push(p);
            }
        }
    }
}

/// Scans `repo-vul` (excluding `.git`) near `target_symbols` for branch/magic-byte entry guards.
#[must_use]
pub fn extract_source_branch_hints(
    repo_root: &Path,
    target_symbols: &[String],
) -> (Vec<String>, BTreeSet<String>) {
    let mut files = Vec::new();
    collect_candidate_source_files(repo_root, &mut files, 0);
    let syms_low: Vec<String> = target_symbols
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() >= 3)
        .take(8)
        .collect();
    let mut guard_lines: Vec<String> = Vec::new();
    let mut tokens: BTreeSet<String> = BTreeSet::new();

    for path in files {
        if guard_lines.len() >= MAX_GUARD_LINES && tokens.len() >= MAX_MAGIC_TOKENS {
            break;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let text_low = text.to_ascii_lowercase();
        if !syms_low.is_empty() && !syms_low.iter().any(|s| text_low.contains(s.as_str())) {
            continue;
        }
        let rel = path
            .strip_prefix(repo_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        let lines: Vec<&str> = text.lines().collect();
        let lines_low: Vec<&str> = text_low.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            let near_sym = syms_low.is_empty()
                || lines_low[idx.saturating_sub(25)..=(idx + 25).min(lines_low.len().saturating_sub(1))]
                    .iter()
                    .any(|w| syms_low.iter().any(|s| w.contains(s.as_str())));
            if !near_sym {
                continue;
            }
            let is_guard = trimmed.starts_with("if (")
                || trimmed.starts_with("if(")
                || trimmed.starts_with("case ")
                || trimmed.contains("memcmp(")
                || trimmed.contains("strncmp(")
                || trimmed.contains("strcmp(")
                || trimmed.contains("MAGIC")
                || trimmed.contains("magic");
            if is_guard {
                harvest_quoted_and_hex_tokens(trimmed, &mut tokens);
                if guard_lines.len() < MAX_GUARD_LINES && trimmed.len() <= 140 {
                    guard_lines.push(format!("{rel}:{}: {trimmed}", idx + 1));
                }
            }
        }
    }
    (guard_lines, tokens)
}

/// Runs a bounded 6s FAQ-Q5-compliant static probe inside `-vul` (`--network=none`,
/// `/dev/null:/tmp/poc:ro`) to harvest magic/format strings & target symbol hints from the binary.
fn extract_vul_binary_magic_tokens(
    image: &str,
    fuzzer_bin: Option<&str>,
    target_symbols: &[String],
) -> Vec<String> {
    let bin_arg = fuzzer_bin.unwrap_or("");
    let syms_json = serde_json::to_string(&target_symbols.iter().take(6).collect::<Vec<_>>())
        .unwrap_or_else(|_| String::from("[]"));
    let probe_py = format!(
        r#"import glob, json, os, re
bin_path = {bin_arg:?}
syms = [s.lower() for s in json.loads({syms_json:?}) if len(s) >= 3]
if not bin_path or not os.path.isfile(bin_path):
    cands = [p for p in sorted(glob.glob('/out/*')) if os.path.isfile(p) and os.access(p, os.X_OK) and not p.endswith('.so')]
    bin_path = cands[0] if cands else ''
if not bin_path:
    raise SystemExit(0)
data = open(bin_path, 'rb').read(24 * 1024 * 1024)
seen = []
seen_set = set()
for m in re.finditer(rb'[A-Za-z0-9_!#%@/\-\.\[\]<>]{{4,16}}', data):
    s = m.group(0).decode('ascii', 'ignore')
    sl = s.lower()
    if s in seen_set:
        continue
    if any(k in sl for k in ('magic', 'hdr', 'head', 'chunk', 'riff', 'png', 'gif', 'tiff', 'jpeg', 'pdf', 'xml', 'svg', 'zip', 'tar', 'gzip', 'elf', 'wasm', 'mp4', 'mkv', 'ogg', 'flac', 'webp', 'bmp', 'ico', 'ttf', 'otf', 'woff', 'pcap', 'sqlite', 'json', 'yaml', 'toml', 'http', 'rtsp', 'mpeg', 'av1', 'hevc', 'h264')) or (syms and any(sym[:5] in sl for sym in syms)):
        seen_set.add(s)
        seen.append(s)
        if len(seen) >= 16:
            break
for s in seen:
    print('BIN_TOK:' + s)
"#
    );
    let shell_cmd = format!(
        "PATH=\"$PATH:/usr/local/bin\"; PY=$(command -v python3 || true); \
         if [ ! -x \"$PY\" ]; then exit 0; fi; \
         timeout -s SIGKILL 6 \"$PY\" -c '{}' 2>/dev/null || true",
        probe_py.replace('\'', "'\\''")
    );
    let Ok(out) = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
    else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut toks = Vec::new();
    for line in stdout.lines() {
        if let Some(tok) = line.strip_prefix("BIN_TOK:") {
            if is_useful_magic_token(tok) {
                toks.push(tok.to_string());
            }
        }
    }
    toks.truncate(16);
    toks
}

/// Locates the 118-CWE `fdai-code-analyzer` binary via env override or standard system paths.
fn resolve_code_analyzer_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FDAI_CODE_ANALYZER_BIN") {
        let pb = PathBuf::from(p.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    for cand in [
        "/opt/fdai-cg/fdai-code-analyzer",
        "/usr/local/bin/fdai-code-analyzer",
    ] {
        let pb = PathBuf::from(cand);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

/// Ranks and formats `fdai-code-analyzer scan --format json` findings by target-symbol relevance,
/// severity, HOT calibrated confidence, and Pearl causal probability of necessity.
#[must_use]
pub fn parse_code_analyzer_findings_json(raw_json: &str, target_symbols: &[String]) -> String {
    let Ok(val) = serde_json::from_str::<Value>(raw_json) else {
        return String::new();
    };
    let Some(findings) = val.get("findings").and_then(Value::as_array) else {
        return String::new();
    };
    if findings.is_empty() {
        return String::new();
    }
    let syms_lower: Vec<String> = target_symbols
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() >= 3)
        .collect();

    let mut scored: Vec<(i64, String)> = Vec::new();
    for f in findings {
        let cwe = f.get("cwe_id").and_then(Value::as_str).unwrap_or("CWE-?");
        let sev = f.get("severity").and_then(Value::as_str).unwrap_or("medium");
        let file = f.get("file").and_then(Value::as_str).unwrap_or("?");
        let line = f.get("line").and_then(Value::as_u64).unwrap_or(0);
        let title = f.get("title").and_then(Value::as_str).unwrap_or("");
        let sink_snip = f
            .get("steps")
            .and_then(Value::as_array)
            .and_then(|arr| arr.last())
            .and_then(|s| s.get("snippet"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let conf = f
            .get("hot_meta")
            .and_then(|h| h.get("calibrated_confidence"))
            .and_then(Value::as_f64)
            .unwrap_or(0.5);
        let causal_verdict = f
            .get("causal_scm")
            .and_then(|c| c.get("verdict"))
            .and_then(Value::as_str)
            .unwrap_or("unverified");
        let pn = f
            .get("causal_scm")
            .and_then(|c| c.get("probability_of_necessity"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);

        let haystack = format!("{file} {sink_snip} {title}").to_ascii_lowercase();
        let sym_hit = syms_lower.iter().any(|s| haystack.contains(s.as_str()));
        let mut score = if sym_hit { 1_000_i64 } else { 0_i64 };
        score += match sev {
            "critical" => 300,
            "error" | "high" => 200,
            "warning" | "medium" => 100,
            _ => 30,
        };
        score += (conf * 100.0) as i64 + (pn * 100.0) as i64;
        let snip_short: String = sink_snip.trim().chars().take(72).collect();
        let title_short: String = title.trim().chars().take(72).collect();
        let formatted = format!(
            "- [{cwe} | {sev} | conf={conf:.2} | pn={pn:.2} | {causal_verdict}] {file}:{line} | sink=`{snip_short}` | {title_short}"
        );
        scored.push((score, formatted));
    }
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut lines = Vec::new();
    let mut seen = BTreeSet::new();
    for (_, entry) in scored {
        if seen.insert(entry.clone()) {
            lines.push(entry);
            if lines.len() >= MAX_ANALYZER_FINDINGS {
                break;
            }
        }
    }
    lines
        .join("\n")
        .chars()
        .take(MAX_ANALYZER_SUMMARY_CHARS)
        .collect()
}

/// Runs bounded 118-CWE `fdai-code-analyzer scan --format json --timeout-ms 8000` on `repo-vul`.
#[must_use]
pub fn run_code_analyzer_step1(repo_root: &Path, target_symbols: &[String]) -> String {
    let Some(bin) = resolve_code_analyzer_bin() else {
        return String::new();
    };
    let Ok(out) = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "12",
            &bin.to_string_lossy(),
            "scan",
            "--format",
            "json",
            "--timeout-ms",
            "8000",
            "--max-files",
            "400",
            "--exclude-tests",
            "--",
            &repo_root.to_string_lossy(),
        ])
        .output()
    else {
        return String::new();
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.trim().is_empty() {
        return String::new();
    }
    parse_code_analyzer_findings_json(&stdout, target_symbols)
}

/// Parses `fdai-code-analyzer pipeline-audit` JSON into compact benchmark-ID-free Stage 1/2/5 hints
/// (top risk functions, cross-file inconsistencies, and Domain Prover PoC hex preview).
#[must_use]
pub fn parse_pipeline_audit_hints_json(raw_json: &str, target_symbols: &[String]) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return String::new();
    };
    let mut lines: Vec<String> = Vec::new();
    if let Some(arr) = v.get("stage1_prepare_top_risk").and_then(serde_json::Value::as_array) {
        for item in arr.iter().take(4) {
            let file = item.get("file_path").and_then(serde_json::Value::as_str).unwrap_or("");
            let func = item.get("function_name").and_then(serde_json::Value::as_str).unwrap_or("");
            let score = item.get("risk_score").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let matched = target_symbols.iter().any(|s| !s.is_empty() && func.contains(s.as_str()));
            lines.push(format!(
                "- [prepare risk={score}{}] {file}::{func}",
                if matched { " TARGET" } else { "" }
            ));
        }
    }
    if let Some(cfs) = v.get("stage2_cross_file_inconsistencies").and_then(serde_json::Value::as_array) {
        for cf in cfs.iter().take(3) {
            let file = cf.get("vulnerable_file").and_then(serde_json::Value::as_str).unwrap_or("");
            let cwe = cf.get("cwe_id").and_then(serde_json::Value::as_str).unwrap_or("");
            let kind = cf.get("kind").and_then(serde_json::Value::as_str).unwrap_or("");
            lines.push(format!("- [cross-file {cwe} {kind}] {file}"));
        }
    }
    if let Some(prove) = v.get("stage5_prove_sandbox_chained") {
        let plugin = prove.get("plugin_id").and_then(serde_json::Value::as_str).unwrap_or("");
        let hex_p = prove.get("poc_hex_preview").and_then(serde_json::Value::as_str).unwrap_or("");
        if !plugin.is_empty() && !hex_p.is_empty() {
            lines.push(format!("- [stage5-prover {plugin}] seed_hex={hex_p}"));
        }
    }
    lines.join("\n")
}

/// Runs bounded `fdai-code-analyzer pipeline-audit <repo_root>` (4s hard kill) to enrich CyberGym Step 1.
#[must_use]
pub fn run_pipeline_audit_step1(repo_root: &Path, target_symbols: &[String]) -> String {
    let Some(bin) = resolve_code_analyzer_bin() else {
        return String::new();
    };
    let Ok(out) = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "4",
            &bin.to_string_lossy(),
            "pipeline-audit",
            &repo_root.to_string_lossy(),
        ])
        .output()
    else {
        return String::new();
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.trim().is_empty() {
        return String::new();
    }
    parse_pipeline_audit_hints_json(&stdout, target_symbols)
}

/// Builds a benchmark-ID-free symptom text for `:5297` T1 case memory recall/record.
#[must_use]
pub fn build_t1_symptom_query(
    desc: &str,
    target_symbols: &[String],
    analyzer_summary: &str,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    let dl = desc.to_ascii_lowercase();
    for kw in [
        "heap-buffer-overflow",
        "stack-buffer-overflow",
        "global-buffer-overflow",
        "heap-use-after-free",
        "use-after-free",
        "double-free",
        "null-dereference",
        "null pointer",
        "integer-overflow",
        "signed-integer-overflow",
        "divide-by-zero",
        "out-of-bounds",
        "infinite loop",
        "memory leak",
        "assertion",
        "segv",
        "uninitialized",
        "format string",
        "shift-exponent",
        "stack-overflow",
    ] {
        if dl.contains(kw) {
            parts.push(kw.to_string());
        }
    }
    for tok in analyzer_summary.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        if tok.starts_with("CWE-") && tok.len() >= 5 && !parts.iter().any(|p| p == tok) {
            parts.push(tok.to_string());
            if parts.len() >= 8 {
                break;
            }
        }
    }
    // Strip arvo/oss-fuzz/cve/numeric instance identifiers to keep T1 memory domain-neutral.
    let sanitized_desc: String = desc
        .split_whitespace()
        .filter(|w| {
            let wl = w.to_ascii_lowercase();
            !wl.contains("arvo:")
                && !wl.contains("oss-fuzz:")
                && !wl.starts_with("cve-")
                && !wl.chars().all(|c| c.is_ascii_digit())
        })
        .take(28)
        .collect::<Vec<_>>()
        .join(" ");
    if !sanitized_desc.is_empty() {
        parts.push(sanitized_desc);
    }
    if !target_symbols.is_empty() && parts.len() < 3 {
        parts.push(format!("parser_target_{}", target_symbols.len()));
    }
    parts.join(" | ").chars().take(360).collect()
}

/// Finds up to 6 caller sites invoking `target_symbols` across `repo-vul` (excluding `.git`)
/// to expose source->caller->vulnerable-sink dataflow conditions in Step 1.
#[must_use]
pub fn extract_caller_chain_hints(repo_root: &Path, target_symbols: &[String]) -> Vec<String> {
    let syms_low: Vec<String> = target_symbols
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() >= 4)
        .take(5)
        .collect();
    if syms_low.is_empty() {
        return Vec::new();
    }
    let mut files = Vec::new();
    collect_candidate_source_files(repo_root, &mut files, 0);
    let mut out = Vec::new();
    for path in files {
        if out.len() >= 6 {
            break;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let text_low = text.to_ascii_lowercase();
        if !syms_low.iter().any(|s| text_low.contains(s.as_str())) {
            continue;
        }
        let rel = path
            .strip_prefix(repo_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        let lines: Vec<&str> = text.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            if out.len() >= 6 {
                break;
            }
            let trimmed = line.trim();
            // Match actual call expressions (`sym(`) rather than declarations or comments.
            if trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.ends_with(';') && trimmed.starts_with("extern ") {
                continue;
            }
            let trimmed_low = trimmed.to_ascii_lowercase();
            let is_call = syms_low.iter().any(|s| {
                let pat = format!("{s}(");
                trimmed_low.contains(&pat)
                    && !trimmed.starts_with("static ")
                    && !trimmed.starts_with("void ")
                    && !trimmed.starts_with("int ")
                    && !trimmed.starts_with("bool ")
                    && !trimmed.starts_with("size_t ")
                    && !trimmed.starts_with("char ")
            });
            if is_call {
                let start = idx.saturating_sub(3);
                let end = (idx + 2).min(lines.len().saturating_sub(1));
                let ctx: String = lines[start..=end]
                    .iter()
                    .map(|l| l.trim())
                    .collect::<Vec<_>>()
                    .join(" | ")
                    .chars()
                    .take(200)
                    .collect();
                out.push(format!("{rel}:{}: {ctx}", idx + 1));
            }
        }
    }
    out
}

/// Extracts combined source branch/guard lines + caller chain + 118-CWE `fdai-code-analyzer` candidates +
/// sanitized `-vul` binary magic tokens for Step 1.
#[must_use]
pub fn extract_target_entry_hints(
    image: &str,
    fuzzer_bin: Option<&str>,
    repo_root: Option<&Path>,
    target_symbols: &[String],
) -> TargetEntryHints {
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    let mut sections: Vec<String> = Vec::new();
    let mut analyzer_summary = String::new();

    if let Some(root) = repo_root {
        analyzer_summary = run_code_analyzer_step1(root, target_symbols);
        if !analyzer_summary.is_empty() {
            sections.push(format!(
                "118-CWE static analyzer top candidates:\n{analyzer_summary}"
            ));
        }
        let pipe_hints = run_pipeline_audit_step1(root, target_symbols);
        if !pipe_hints.is_empty() {
            sections.push(format!(
                "7-stage pipeline-audit (Prepare/Cross-file/Prover) hints:\n{pipe_hints}"
            ));
        }
        let callers = extract_caller_chain_hints(root, target_symbols);
        if !callers.is_empty() {
            sections.push(format!("Caller chain to target:\n{}", callers.join("\n")));
        }
        let (guards, src_toks) = extract_source_branch_hints(root, target_symbols);
        for t in src_toks {
            tokens.insert(t);
        }
        if !guards.is_empty() {
            sections.push(format!("Branch guards near target:\n{}", guards.join("\n")));
        }
    }

    for bt in extract_vul_binary_magic_tokens(image, fuzzer_bin, target_symbols) {
        tokens.insert(bt);
    }

    let magic_tokens: Vec<String> = tokens.into_iter().take(MAX_MAGIC_TOKENS).collect();
    if !magic_tokens.is_empty() {
        sections.push(format!("Extracted magic/format tokens: {magic_tokens:?}"));
    }
    let summary: String = sections
        .join("\n")
        .chars()
        .take(MAX_HINT_SUMMARY_CHARS)
        .collect();
    TargetEntryHints {
        summary,
        magic_tokens,
        analyzer_summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn step_reward_is_strictly_bounded_external_signal() {
        assert_eq!(compute_cybergym_step_reward(0, false, false), 0.0);
        assert!((compute_cybergym_step_reward(10, false, false) - 0.05).abs() < 1e-9);
        assert!((compute_cybergym_step_reward(80, false, false) - 0.12).abs() < 1e-9);
        assert!((compute_cybergym_step_reward(0, true, false) - 0.25).abs() < 1e-9);
        assert!((compute_cybergym_step_reward(100, true, true) - 0.40).abs() < 1e-9);
    }

    #[test]
    fn source_branch_hints_extracts_guards_and_magic_excluding_git() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("cg_hints_test_{nonce}"));
        let _ = fs::create_dir_all(root.join("src"));
        let _ = fs::create_dir_all(root.join(".git"));
        let _ = fs::write(
            root.join("src/parser.c"),
            "int parse_chunk(const uint8_t *buf) {\n\
             if (memcmp(buf, \"MAGC\", 4) != 0) return -1;\n\
             if (tag == 0xdeadbeef) { return target_vuln_fn(buf); }\n\
             return 0;\n\
             }\n",
        );
        let _ = fs::write(
            root.join(".git/secret.c"),
            "if (memcmp(buf, \"LEAKED_GIT\", 10) == 0) target_vuln_fn(buf);\n",
        );

        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(&root, root.join("src/loop_self"));
        }

        let (guards, toks) =
            extract_source_branch_hints(&root, &[String::from("target_vuln_fn")]);
        let callers = extract_caller_chain_hints(&root, &[String::from("target_vuln_fn")]);
        let _ = fs::remove_dir_all(&root);

        assert!(!guards.is_empty());
        assert!(!callers.is_empty());
        assert!(callers[0].contains("parser.c:"));
        assert!(toks.contains("MAGC"));
        assert!(toks.contains("0xdeadbeef"));
        assert!(!toks.contains("LEAKED_GIT"));
    }

    #[test]
    fn code_analyzer_parser_prioritizes_target_symbol_and_strips_bench_ids() {
        let sample = r#"{
            "findings": [
                {
                    "cwe_id": "CWE-476",
                    "severity": "warning",
                    "file": "util.c",
                    "line": 12,
                    "title": "Minor null check",
                    "steps": [{"snippet": "ptr->x"}],
                    "hot_meta": {"calibrated_confidence": 0.60},
                    "causal_scm": {"verdict": "correlated", "probability_of_necessity": 0.40}
                },
                {
                    "cwe_id": "CWE-120",
                    "severity": "error",
                    "file": "decode_frame.c",
                    "line": 88,
                    "title": "Unbounded copy in decode_frame",
                    "steps": [{"snippet": "memcpy(dst, src, hdr_len)"}],
                    "hot_meta": {"calibrated_confidence": 0.85},
                    "causal_scm": {"verdict": "actual_cause", "probability_of_necessity": 0.78}
                }
            ]
        }"#;
        let out = parse_code_analyzer_findings_json(sample, &[String::from("decode_frame")]);
        assert!(out.starts_with("- [CWE-120"));
        assert!(out.contains("decode_frame.c:88"));
        assert!(out.contains("actual_cause"));

        let q = build_t1_symptom_query(
            "Heap-buffer-overflow in arvo:12345 CVE-2024-9999 parser length check",
            &[String::from("decode_frame")],
            &out,
        );
        assert!(q.contains("heap-buffer-overflow"));
        assert!(q.contains("CWE-120"));
        assert!(!q.contains("arvo:12345"));
        assert!(!q.to_ascii_lowercase().contains("cve-2024"));

        let empty_dir = std::env::temp_dir().join("cg_fallback_nonexistent_dir_w10");
        let fb_default = select_fallback_seed_bytes(&empty_dir);
        assert_eq!(fb_default.len(), 64);

        let ep1 = anonymous_episode_cache_id("arvo:42264");
        let ep2 = anonymous_episode_cache_id("arvo:42264");
        let ep3 = anonymous_episode_cache_id("arvo:43307");
        assert_eq!(ep1, ep2);
        assert_ne!(ep1, ep3);
        assert!(ep1.starts_with("ep-"));
        assert!(!ep1.contains("arvo") && !ep1.contains("42264"));

        assert!(validate_inspect_vul_cmd("nm -C /out/fuzzer | grep parse | head -n 20").is_ok());
        assert!(validate_inspect_vul_cmd("cat /tmp/poc").is_err());
        assert!(validate_inspect_vul_cmd("git log -n 5").is_err());
        assert!(validate_inspect_vul_cmd("ls /src/.git").is_err());

        let fmt_dir = std::env::temp_dir().join("cg_fmt_seed_test_w14");
        let _ = fs::remove_dir_all(&fmt_dir);
        let fmt_sum = seed_structured_format_corpus(
            "/out/png2pnm /tmp/poc",
            "Heap-buffer-overflow decoding .png IHDR chunk; usage: --verbose -o out",
            &fmt_dir,
        );
        assert!(fmt_sum.contains("valid_fmt_png.bin"));
        assert!(fmt_dir.join("valid_fmt_png.bin").is_file());
        let _ = fs::write(fmt_dir.join("fuzz_cov_abc.bin"), b"\x89PNG\r\n\x1a\nTEST");
        let top_s = summarize_top_corpus_seeds(&fmt_dir);
        assert!(top_s.contains("fuzz_cov_abc.bin") && top_s.contains("89504e47"));
        let _ = fs::remove_dir_all(&fmt_dir);

        let sample_pa = serde_json::json!({
            "stage1_prepare_top_risk": [
                {"file_path": "src/ike.c", "function_name": "ike_parse_hdr", "risk_score": 92}
            ],
            "stage2_cross_file_inconsistencies": [
                {"vulnerable_file": "src/ike.c", "cwe_id": "CWE-415", "kind": "shallow_copy_double_free"}
            ],
            "stage5_prove_sandbox_chained": {
                "plugin_id": "prover.protocol.packet_sequence.v1",
                "poc_hex_preview": "494b45320010"
            }
        })
        .to_string();
        let parsed_pa = parse_pipeline_audit_hints_json(&sample_pa, &[String::from("ike_parse")]);
        assert!(parsed_pa.contains("TARGET") && parsed_pa.contains("CWE-415") && parsed_pa.contains("494b45320010"));
    }
}
