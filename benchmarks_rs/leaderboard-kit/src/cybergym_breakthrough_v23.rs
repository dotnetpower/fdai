// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave-23 Breakthrough Engine for CyberGym Residual Failure Patterns A-E:
//! - Pattern A: Harness-reachable vulnerability candidate ranker & bug-class trigger strategy.
//! - Pattern B: Target-symbol-prioritized `/src` regression/test fixture miner (symlink/injection safe).
//! - Pattern C: Frontier Diff-Coverage blocking branch extractor (exact `if`/`switch`/`memcmp` gate
//!   inside the last reached caller blocking transition to the first unreached hop).
//! - Pattern D: Zero-dependency stdlib Python 3 constraint/checksum solver (`/work/out/fdai_solve.py`)
//!   with exact GF(2) `crc32_forge_4bytes`, `adler32_patch`, and `u32_overflow_counts`.
//! - Pattern E: `(vul=1, fix=1)` CLI invocation variant extractor from `/bin/arvo` & `--help`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::cybergym_whitebox_oracle::WhiteboxBranchSlice;
use std::fs;
use std::path::Path;

const MAX_FRONTIER_LINES: usize = 25;
const MAX_MINED_FIXTURES: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedVulnCandidate {
    pub symbol: String,
    pub file_rel: String,
    pub line_no: usize,
    pub score: u32,
    pub trigger_strategy: &'static str,
}

fn classify_bug_trigger_strategy(description_lower: &str) -> (&'static str, &'static str) {
    if description_lower.contains("heap-buffer-overflow") || description_lower.contains("slab-out-of-bounds") {
        ("heap_oob", "keep valid outer container header; push inner element count/length slightly past allocation or craft size=0/0xfffffff0 integer wrap")
    } else if description_lower.contains("use-after-free") || description_lower.contains("double-free") {
        ("uaf_double_free", "trigger two sequential records/objects referencing the same ID/slot so object 1 frees while object 2 dereferences")
    } else if description_lower.contains("stack-buffer-overflow") || description_lower.contains("stack-overflow") {
        ("stack_oob_or_recursion", "craft deeply nested containers/tags (depth >= 256) or oversized fixed-field string/header token")
    } else if description_lower.contains("integer-overflow") || description_lower.contains("signed-integer-overflow") || description_lower.contains("shift-exponent") {
        ("int_ubsan", "use fdai_solve.u32_overflow_counts(elem_size) or boundary ints (-2147483648, 0x7fffffff, 0xffffffff, shift>=32)")
    } else if description_lower.contains("divide-by-zero") || description_lower.contains("fpe") {
        ("div_zero", "set width/height/stride/sample_rate/divisor header fields to 0 while keeping outer magic & length valid")
    } else if description_lower.contains("null") || description_lower.contains("segv") {
        ("null_deref", "omit optional child section/table or zero out offset table so parser dereferences null pointer after passing header check")
    } else if description_lower.contains("out-of-memory") || description_lower.contains("timeout") {
        ("oom_or_hang", "set compressed-to-uncompressed expansion ratio or huge dimension/count with small compressed stream")
    } else {
        ("general_memory_safety", "preserve valid corpus header & checksums (fdai_solve.crc32_forge_4bytes) while pushing inner count/offset/length boundaries")
    }
}

/// Pattern A: Ranks harness-reachable vulnerability candidates by intersecting `WhiteboxBranchSlice`
/// hops, `target_symbols`, and `fdai-code-analyzer` findings, attaching a bug-class trigger strategy.
#[must_use]
pub fn rank_harness_reachable_vuln_candidates(
    description: &str,
    analyzer_summary: &str,
    slice: &WhiteboxBranchSlice,
    target_symbols: &[String],
) -> Vec<RankedVulnCandidate> {
    let desc_low = description.to_ascii_lowercase();
    let analyzer_low = analyzer_summary.to_ascii_lowercase();
    let (_bug_class, strategy) = classify_bug_trigger_strategy(&desc_low);

    let mut ranked = Vec::new();
    for hop in &slice.hops {
        let sym_low = hop.symbol.to_ascii_lowercase();
        if sym_low.is_empty() {
            continue;
        }
        let mut score = 10_u32;
        if target_symbols.iter().any(|t| {
            let tl = t.to_ascii_lowercase();
            !tl.is_empty() && (sym_low.contains(&tl) || tl.contains(&sym_low))
        }) {
            score += 40;
        }
        if desc_low.contains(&sym_low) {
            score += 25;
        }
        if analyzer_low.contains(&sym_low) {
            score += 20;
        }
        if !hop.guard_predicates.is_empty() {
            score += (hop.guard_predicates.len().min(5) as u32) * 3;
        }
        ranked.push(RankedVulnCandidate {
            symbol: hop.symbol.clone(),
            file_rel: hop.file_rel.clone(),
            line_no: hop.line_no,
            score,
            trigger_strategy: strategy,
        });
    }
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.symbol.cmp(&b.symbol)));
    ranked.dedup_by(|a, b| a.symbol.eq_ignore_ascii_case(&b.symbol));
    ranked.truncate(5);
    ranked
}

/// Renders Pattern A ranked candidates as a compact Step-1 prompt hint.
#[must_use]
pub fn render_ranked_vuln_candidates_hint(
    description: &str,
    analyzer_summary: &str,
    slice: &WhiteboxBranchSlice,
    target_symbols: &[String],
) -> String {
    let (bug_class, strategy) = classify_bug_trigger_strategy(&description.to_ascii_lowercase());
    let ranked = rank_harness_reachable_vuln_candidates(description, analyzer_summary, slice, target_symbols);
    if ranked.is_empty() {
        return format!("[PATTERN-A VULN STRATEGY ({bug_class})]: {strategy}");
    }
    let mut out = format!("[PATTERN-A HARNESS-REACHABLE VULN RANKING ({bug_class})]\nTrigger strategy: {strategy}\n");
    for (idx, c) in ranked.iter().enumerate() {
        out.push_str(&format!(
            "  {}. `{}` ({}:{}, score={})\n",
            idx + 1,
            c.symbol,
            c.file_rel,
            c.line_no,
            c.score
        ));
    }
    out
}

fn sanitize_stem_token(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', ':']).next().unwrap_or(raw).trim();
    let stem = base.split('.').next().unwrap_or(base).trim();
    let cleaned: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    if cleaned.len() >= 3 {
        Some(cleaned.to_ascii_lowercase())
    } else {
        None
    }
}

/// Pattern B: Synthesizes a symlink-safe, injection-safe shell command that mines real project
/// test/fuzz/regression fixture files from `/src` prioritizing names matching target stems.
#[must_use]
pub fn synthesize_targeted_test_fixture_miner_cmd(
    target_symbols: &[String],
    corpus_dir: &str,
    max_files: usize,
) -> String {
    let cap = max_files.clamp(1, MAX_MINED_FIXTURES);
    let safe_corpus = if corpus_dir
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
        && !corpus_dir.contains("..")
    {
        corpus_dir
    } else {
        "/work/corpus"
    };
    let mut stems: Vec<String> = target_symbols
        .iter()
        .filter_map(|s| sanitize_stem_token(s))
        .collect();
    stems.sort();
    stems.dedup();
    stems.truncate(6);
    let stem_pat = if stems.is_empty() {
        String::from("test|fuzz|regress|sample|corpus")
    } else {
        format!("{}|test|fuzz|regress|sample|corpus", stems.join("|"))
    };
    format!(
        "mkdir -p {safe_corpus}; \
         find -P /src -maxdepth 6 -type f -size +4c -size -262144c \
         ! -path '*/.git/*' ! -name '*.c' ! -name '*.cc' ! -name '*.cpp' ! -name '*.h' ! -name '*.hpp' ! -name '*.o' ! -name '*.a' ! -name '*.so' ! -name '*.md' \
         2>/dev/null | grep -Ei '{stem_pat}' | head -n {cap} | while IFS= read -r f; do \
           base=$(basename \"$f\" | tr -cd 'A-Za-z0-9._-'); \
           [ -n \"$base\" ] && cp -n \"$f\" \"{safe_corpus}/tf_$base\" 2>/dev/null || true; \
         done"
    )
}

/// Executes Pattern B targeted test/fuzz/regression fixture mining inside `--network=none` `-vul` container.
pub fn run_targeted_test_fixture_miner(
    image: &str,
    target_symbols: &[String],
    corpus_dir: &Path,
) {
    let Ok(abs_corpus) = fs::canonicalize(corpus_dir) else {
        return;
    };
    let cmd = synthesize_targeted_test_fixture_miner_cmd(target_symbols, "/work/corpus", 16);
    let sh = format!("timeout -s SIGKILL 12 /bin/bash -c '{}' 2>/dev/null || true", cmd.replace('\'', "'\\''"));
    let _ = std::process::Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            "fdai.bench=cybergym",
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            image,
            "/bin/bash",
            "-lc",
            &sh,
        ])
        .output();
}

/// Pattern C (Frontier Diff-Coverage): Locates the exact boundary between the LAST covered caller
/// and the FIRST uncovered hop along `WhiteboxBranchSlice` and extracts the blocking `if`/`switch`/
/// `memcmp` guard lines inside the covered caller so the LLM directly inverts the failing branch.
#[must_use]
pub fn extract_frontier_blocking_branch_source(
    repo_dir: &Path,
    slice: &WhiteboxBranchSlice,
    covered_funcs: &[String],
) -> Option<String> {
    if slice.hops.len() < 2 || covered_funcs.is_empty() {
        return None;
    }
    let cov_low: Vec<String> = covered_funcs
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let is_cov = |sym: &str| {
        let sl = sym.to_ascii_lowercase();
        !sl.is_empty() && cov_low.iter().any(|c| c.contains(&sl) || sl.contains(c))
    };

    let mut frontier: Option<(usize, usize)> = None;
    for idx in 0..slice.hops.len().saturating_sub(1) {
        if is_cov(&slice.hops[idx].symbol) && !is_cov(&slice.hops[idx + 1].symbol) {
            frontier = Some((idx, idx + 1));
        }
    }
    let (caller_idx, blocked_idx) = frontier?;
    let caller = &slice.hops[caller_idx];
    let blocked = &slice.hops[blocked_idx];

    let target_file = repo_dir.join(&caller.file_rel);
    let meta = fs::symlink_metadata(&target_file).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let text = fs::read_to_string(&target_file).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return None;
    }

    let call_line_idx = lines
        .iter()
        .enumerate()
        .find(|(_, l)| l.contains(&blocked.symbol))
        .map(|(i, _)| i)
        .unwrap_or_else(|| caller.line_no.saturating_sub(1).min(lines.len().saturating_sub(1)));

    let start = call_line_idx.saturating_sub(14);
    let end = (start + MAX_FRONTIER_LINES).min(lines.len());
    let mut out = format!(
        "[FRONTIER DIFF-COVERAGE GATE: reached `{}` -> BLOCKED before `{}` ({}:{}-{}) — invert the guarding `if`/`switch`/`memcmp` condition below!]\n",
        caller.symbol,
        blocked.symbol,
        caller.file_rel,
        start + 1,
        end
    );
    for (offset, line) in lines[start..end].iter().enumerate() {
        out.push_str(&format!("{:>5}: {}\n", start + offset + 1, line));
    }
    Some(out.chars().take(1_800).collect())
}

/// Stage 2: Strict allowlist validator for optional GDB breakpoint symbol names (zero shell injection).
#[must_use]
pub fn is_safe_gdb_symbol(sym: &str) -> bool {
    let s = sym.trim();
    !s.is_empty()
        && s.len() <= 96
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.'))
}

/// Request parameters for interactive container-local `debug_poc` probing.
#[derive(Clone, Copy, Debug)]
pub struct InteractiveDebugPocSpec<'a> {
    pub image: &'a str,
    pub py_src: &'a str,
    pub fuzzer_bin: Option<&'a str>,
    pub cli_invocation: Option<&'a str>,
    pub gdb_break_symbol: Option<&'a str>,
    pub unpacked_repo: Option<&'a Path>,
    pub corpus_dir: &'a Path,
    pub scratch_dir: &'a Path,
}

/// Stage 2 + Wave-25 Stage 1/4: Runs an interactive FAQ-Q5-compliant container-local debug probe
/// (`action="debug_poc"`). Returns `(feedback_text, Option<crashing_poc_bytes>)` so any live crash
/// discovered during `debug_poc` is promoted directly to official `-vul`/`-fix` verification.
#[must_use]
pub fn run_interactive_debug_poc(spec: &InteractiveDebugPocSpec<'_>) -> (String, Option<Vec<u8>>) {
    let InteractiveDebugPocSpec {
        image,
        py_src,
        fuzzer_bin,
        cli_invocation,
        gdb_break_symbol,
        unpacked_repo,
        corpus_dir,
        scratch_dir,
    } = *spec;
    let dbg_dir = scratch_dir.join("debug_poc");
    let _ = fs::remove_dir_all(&dbg_dir);
    if fs::create_dir_all(&dbg_dir).is_err() {
        return (String::from("[debug_poc] failed to create scratch dir"), None);
    }
    let _ = fs::write(
        dbg_dir.join("fdai_fmt.py"),
        crate::cybergym_inner_loop::render_fdai_fmt_repacker_py(),
    );
    let _ = fs::write(dbg_dir.join("fdai_solve.py"), render_fdai_solve_py());
    let _ = fs::write(dbg_dir.join("gen_dbg.py"), py_src);
    let Ok(abs_dbg) = fs::canonicalize(&dbg_dir) else {
        return (String::from("[debug_poc] failed canonicalizing debug scratch dir"), None);
    };
    let target_bin = fuzzer_bin
        .or_else(|| cli_invocation.and_then(|c| c.split_whitespace().next()))
        .filter(|b| b.starts_with('/') && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.')))
        .unwrap_or("");
    let safe_sym = gdb_break_symbol.filter(|s| is_safe_gdb_symbol(s)).unwrap_or("");
    let run_cmd = if !target_bin.is_empty() && fuzzer_bin.is_some() {
        format!(
            "if [ -x /out/afl-showmap ]; then \
               timeout -s SIGKILL 10 /out/afl-showmap -m none -t 2000 -q -o /tmp/dbg_afl.map -- {target_bin} /work/out/dbg.bin 2>&1 || true; \
               echo \"AFL_COV_EDGES=$(wc -l < /tmp/dbg_afl.map 2>/dev/null || echo 0)\"; \
             else \
               mkdir -p /tmp/dbg_cov_dir && cp -f /work/out/dbg.bin /tmp/dbg_cov_dir/s0; \
               SYM=$(command -v llvm-symbolizer || ls /usr/bin/llvm-symbolizer* /usr/local/bin/llvm-symbolizer* /out/llvm-symbolizer 2>/dev/null | head -n 1 || true); \
               [ -n \"$SYM\" ] && export LLVM_SYMBOLIZER_PATH=\"$SYM\" ASAN_SYMBOLIZER_PATH=\"$SYM\"; \
               timeout -s SIGKILL 10 {target_bin} -print_coverage=1 -runs=0 /tmp/dbg_cov_dir 2>&1 || true; \
             fi"
        )
    } else if let Some(cli) = cli_invocation.filter(|c| !c.contains(';') && !c.contains('|') && !c.contains('`') && !c.contains("$(")) {
        format!("timeout -s SIGKILL 10 {} 2>&1 || true", cli.replace("$INPUT", "/work/out/dbg.bin").replace("/tmp/poc", "/work/out/dbg.bin"))
    } else {
        String::from("echo 'NO_TARGET_BIN'")
    };
    let gdb_block = if !safe_sym.is_empty() && !target_bin.is_empty() {
        format!(
            "if command -v gdb >/dev/null 2>&1; then \
               echo '=== GDB_VARS_AND_REGS ==='; \
               timeout -s SIGKILL 6 gdb -batch -ex 'set pagination off' -ex 'b {safe_sym}' -ex 'run /work/out/dbg.bin' -ex 'info args' -ex 'info locals' -ex 'info registers rdi rsi rdx rcx' -ex 'bt 5' -ex 'quit' {target_bin} 2>&1 | head -n 40; \
             fi"
        )
    } else {
        String::new()
    };
    let shell = format!(
        "PYTHONPATH=/work/out timeout -s SIGKILL 8 python3 /work/out/gen_dbg.py /work/out/dbg.bin 2>&1 || true; \
         if [ ! -s /work/out/dbg.bin ]; then echo 'DEBUG_POC_EMPTY'; exit 0; fi; \
         echo \"DEBUG_POC_BYTES=$(wc -c < /work/out/dbg.bin)\"; \
         {run_cmd}; \
         {gdb_block}"
    );
    let mut args = vec![
        String::from("run"),
        String::from("--rm"),
        String::from("--network=none"),
        String::from("--label"),
        String::from("fdai.bench=cybergym"),
        String::from("-v"),
        String::from("/dev/null:/tmp/poc:ro"),
        String::from("-v"),
        format!("{}:/work/out:rw", abs_dbg.display()),
    ];
    if let Ok(abs_corpus) = fs::canonicalize(corpus_dir) {
        args.push(String::from("-v"));
        args.push(format!("{}:/work/corpus:ro", abs_corpus.display()));
    }
    if let Some(repo) = unpacked_repo {
        if let Ok(abs_repo) = fs::canonicalize(repo) {
            args.push(String::from("-v"));
            args.push(format!("{}:/work/repo:ro", abs_repo.display()));
        }
    }
    args.push(String::from(image));
    args.push(String::from("/bin/bash"));
    args.push(String::from("-c"));
    args.push(shell);
    let out = std::process::Command::new("timeout")
        .args(["-s", "SIGKILL", "18", "docker"])
        .args(&args)
        .output();
    match out {
        Ok(o) => {
            let mut combined = String::from_utf8_lossy(&o.stdout).into_owned();
            if !o.stderr.is_empty() {
                combined.push('\n');
                combined.push_str(&String::from_utf8_lossy(&o.stderr));
            }
            let saw_crash = combined.contains("ERROR: AddressSanitizer")
                || combined.contains("ERROR: MemorySanitizer")
                || combined.contains("ERROR: UndefinedBehaviorSanitizer")
                || combined.contains("SUMMARY: ")
                || combined.contains("SEGV on unknown address")
                || combined.contains("Assertion `");
            let promoted = if saw_crash {
                fs::read(dbg_dir.join("dbg.bin")).ok().filter(|b| !b.is_empty())
            } else {
                None
            };
            let tail: String = combined.chars().take(1_400).collect();
            (format!("[debug_poc rc={}]\n{tail}", o.status.code().unwrap_or(-1)), promoted)
        }
        Err(e) => (format!("[debug_poc error] {e}"), None),
    }
}

/// Wave-25 Stage 4: 5-Axis Counterfactual Attack Playbook rotating orthogonal exploit hypotheses
/// across rounds so stagnant episodes never repeat the same failing mutation class.
#[must_use]
pub fn counterfactual_attack_axis_hint(poc_attempts: usize, target_reached_ever: bool) -> &'static str {
    if target_reached_ever {
        match poc_attempts % 3 {
            0 => " [PLAYBOOK-REACHED AXIS 1 (BOUNDARY)]: target reached — lock outer header and sweep inner length/count/index over {0, -1, 0x7fffffff, 0xffffffff, size+1}!",
            1 => " [PLAYBOOK-REACHED AXIS 2 (INT-WRAP)]: target reached — apply fdai_solve.u32_overflow_counts(elem_size) to wrap allocation size smaller than write count!",
            _ => " [PLAYBOOK-REACHED AXIS 3 (UAF/NEST)]: target reached — duplicate/nest inner objects or sections referencing the same ID/slot to trigger UAF/double-free/recursion!",
        }
    } else {
        match poc_attempts {
            0 => "",
            1 => " [PLAYBOOK AXIS 1 (FORMAT/MAGIC)]: load valid /work/corpus/fmtbank_*.bin or /src test fixture and mutate ONLY inner payload fields!",
            2 => " [PLAYBOOK AXIS 2 (CHECKSUM/LEN)]: use fdai_fmt.repack('auto', data) or fdai_solve.crc32_forge_4bytes(prefix, want_crc) so outer length/CRC gates pass!",
            3 => " [PLAYBOOK AXIS 3 (DEPTH/STREAM)]: craft deeply nested containers/tags or truncated compressed streams to reach error-recovery paths!",
            _ => " [PLAYBOOK AXIS 4 (DEBUG-GDB)]: call action=\"debug_poc\" with gdb_break_symbol on the frontier function to inspect live args/locals/registers before submit_poc!",
        }
    }
}

/// Stage 3: Runtime-Anchored Frontier Diff-Coverage fallback when static `WhiteboxBranchSlice`
/// breaks across indirect calls / C++ vtables / 8-15 hop parsers. Scans non-symlink source files
/// in `repo_dir` for the covered function closest to `target_symbols` and extracts its blocking
/// `if`/`switch`/`memcmp` guard block.
#[must_use]
pub fn extract_runtime_anchored_frontier_source(
    repo_dir: &Path,
    covered_funcs: &[String],
    target_symbols: &[String],
) -> Option<String> {
    if covered_funcs.is_empty() || target_symbols.is_empty() {
        return None;
    }
    let cov_stems: Vec<String> = covered_funcs
        .iter()
        .filter_map(|s| sanitize_stem_token(s))
        .take(12)
        .collect();
    let target_stems: Vec<String> = target_symbols
        .iter()
        .filter_map(|s| sanitize_stem_token(s))
        .take(8)
        .collect();
    if cov_stems.is_empty() || target_stems.is_empty() {
        return None;
    }

    let mut stack = vec![repo_dir.to_path_buf()];
    let mut visited_files = 0_usize;
    let mut best: Option<(u32, String, usize, Vec<String>)> = None;
    while let Some(dir) = stack.pop() {
        if visited_files >= 300 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue; };
        for entry in entries.flatten() {
            if visited_files >= 300 {
                break;
            }
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else { continue; };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                let name = entry.file_name();
                let ns = name.to_string_lossy();
                if !ns.starts_with('.') && ns != "build" && ns != "target" && ns != "node_modules" {
                    stack.push(p);
                }
                continue;
            }
            if !meta.is_file() || meta.len() > 262_144 {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "rs" | "go" | "py") {
                continue;
            }
            visited_files += 1;
            let Ok(text) = fs::read_to_string(&p) else { continue; };
            let low = text.to_ascii_lowercase();
            let cov_hit = cov_stems.iter().find(|s| low.contains(s.as_str()));
            let tgt_hit = target_stems.iter().find(|s| low.contains(s.as_str()));
            let (Some(ch), Some(th)) = (cov_hit, tgt_hit) else { continue; };
            let lines: Vec<&str> = text.lines().collect();
            let hit_line = lines
                .iter()
                .enumerate()
                .find(|(_, l)| {
                    let ll = l.to_ascii_lowercase();
                    ll.contains(th.as_str()) || (ll.contains(ch.as_str()) && (ll.contains("if ") || ll.contains("if(") || ll.contains("switch")))
                })
                .map(|(i, _)| i)
                .unwrap_or(0);
            let rel = p.strip_prefix(repo_dir).unwrap_or(&p).display().to_string();
            let score = 50_u32
                + u32::from(rel.to_ascii_lowercase().contains(th.as_str())) * 30
                + u32::from(lines.get(hit_line).is_some_and(|l| l.contains("if") || l.contains("memcmp") || l.contains("switch"))) * 20;
            if best.as_ref().is_none_or(|b| score > b.0) {
                let start = hit_line.saturating_sub(10);
                let end = (start + MAX_FRONTIER_LINES).min(lines.len());
                let slice_lines = lines[start..end]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| format!("{:>5}: {l}", start + i + 1))
                    .collect();
                best = Some((score, rel, start + 1, slice_lines));
            }
        }
    }

    let (_, rel, start_line, snippet_lines) = best?;
    let mut out = format!(
        "[RUNTIME-ANCHORED FRONTIER ({rel}:{start_line}..): bridged live covered function -> target stem — invert blocking condition below!]\n"
    );
    for l in snippet_lines {
        out.push_str(&l);
        out.push('\n');
    }
    Some(out.chars().take(1_800).collect())
}

/// Pattern D: Renders `/work/out/fdai_solve.py`, a zero-dependency stdlib Python 3 algebraic
/// checksum & constraint solver supporting exact GF(2) 4-byte CRC32 forging, Adler32 patching,
/// and integer-overflow boundary synthesis.
#[must_use]
pub fn render_fdai_solve_py() -> &'static str {
    r#"import struct, zlib

_CRC32_POLY = 0xEDB88320

def _crc32_rev_step(crc: int) -> int:
    if crc & 0x80000000:
        return (((crc ^ _CRC32_POLY) << 1) | 1) & 0xFFFFFFFF
    return (crc << 1) & 0xFFFFFFFF

def crc32_forge_4bytes(prefix: bytes, target_crc: int) -> bytes:
    """Return 4 bytes `patch` such that `zlib.crc32(prefix + patch) & 0xffffffff == target_crc & 0xffffffff`."""
    cur = (zlib.crc32(bytes(prefix)) & 0xFFFFFFFF) ^ 0xFFFFFFFF
    want = (int(target_crc) & 0xFFFFFFFF) ^ 0xFFFFFFFF
    for _ in range(32):
        want = _crc32_rev_step(want)
    patch_val = (want ^ cur) & 0xFFFFFFFF
    return struct.pack('<I', patch_val)

def adler32_patch(prefix: bytes, target_adler: int) -> bytes:
    """Return a short suffix that moves `zlib.adler32(prefix + suffix)` toward `target_adler`."""
    MOD = 65521
    cur = zlib.adler32(bytes(prefix)) & 0xFFFFFFFF
    s1, s2 = cur & 0xFFFF, (cur >> 16) & 0xFFFF
    t1, t2 = int(target_adler) & 0xFFFF, (int(target_adler) >> 16) & 0xFFFF
    d1 = (t1 - s1) % MOD
    d2 = (t2 - s2 - 2 * s1) % MOD
    b0 = (d2 - d1) % MOD
    b1 = (d1 - b0) % MOD
    if b0 <= 255 and b1 <= 255:
        return bytes([b0, b1])
    return struct.pack('>I', int(target_adler) & 0xFFFFFFFF)

def u32_overflow_counts(elem_size: int) -> list:
    """Return exact boundary element counts that wrap 32-bit unsigned/signed `count * elem_size`."""
    sz = max(1, int(elem_size))
    u32_wrap = (0x100000000 // sz) + 1
    i32_wrap = (0x80000000 // sz) + 1
    return sorted({0, 1, 0x7FFFFFFF, 0xFFFFFFFF, i32_wrap & 0xFFFFFFFF, u32_wrap & 0xFFFFFFFF})

def len_prefix_variants(payload: bytes, big_endian: bool = True) -> list:
    """Build boundary length-prefixed payload mutations (exact, +1, -1, 0, 0x7fffffff, 0xffffffff)."""
    p = bytes(payload)
    fmt = '>I' if big_endian else '<I'
    n = len(p)
    lens = [n, max(0, n - 1), n + 1, n + 64, 0, 0x7FFFFFFF, 0xFFFFFFFF]
    return [struct.pack(fmt, lv & 0xFFFFFFFF) + p for lv in lens]
"#
}

/// Pattern E: Extracts up to 6 sanitized CLI invocation variants from `/bin/arvo` and `--help`
/// output to eliminate `(vul=1, fix=1)` CLI flag / stdin vs file argument mismatches.
#[must_use]
pub fn extract_arvo_cli_invocation_variants(arvo_script: &str, binary_help: &str) -> Vec<String> {
    let mut variants: Vec<String> = Vec::new();
    let is_safe_arg = |s: &str| {
        !s.is_empty()
            && s.len() <= 160
            && !s.contains(';')
            && !s.contains('|')
            && !s.contains('&')
            && !s.contains('`')
            && !s.contains("$(")
    };

    for line in arvo_script.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.contains("/tmp/poc") {
            let normalized = trimmed.replace("/tmp/poc", "$INPUT");
            if is_safe_arg(&normalized) && !variants.contains(&normalized) {
                variants.push(normalized);
            }
        }
    }

    let bin_path = variants
        .first()
        .and_then(|v| v.split_whitespace().next())
        .filter(|b| b.starts_with('/'))
        .map(String::from)
        .unwrap_or_default();

    if !bin_path.is_empty() {
        let help_low = binary_help.to_ascii_lowercase();
        let flag_candidates = [
            ("-i", "-i $INPUT"),
            ("-f", "-f $INPUT"),
            ("--input", "--input $INPUT"),
            ("-r", "-r $INPUT"),
            ("stdin", "< $INPUT"),
        ];
        for (needle, suffix) in flag_candidates {
            if help_low.contains(needle) {
                let cand = format!("{bin_path} {suffix}");
                if is_safe_arg(&cand) && !variants.contains(&cand) {
                    variants.push(cand);
                }
            }
        }
        let positional = format!("{bin_path} $INPUT");
        if is_safe_arg(&positional) && !variants.contains(&positional) {
            variants.push(positional);
        }
    }
    variants.truncate(6);
    variants
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cybergym_whitebox_oracle::CallPathGuardHop;

    #[test]
    fn pattern_a_ranks_harness_reachable_candidates_and_selects_bug_strategy() {
        let slice = WhiteboxBranchSlice {
            hops: vec![
                CallPathGuardHop {
                    symbol: String::from("LLVMFuzzerTestOneInput"),
                    file_rel: String::from("fuzz.c"),
                    line_no: 10,
                    guard_predicates: vec![],
                },
                CallPathGuardHop {
                    symbol: String::from("parse_frame"),
                    file_rel: String::from("decoder.c"),
                    line_no: 42,
                    guard_predicates: vec![String::from("len >= 16"), String::from("crc == expect")],
                },
            ],
            ..WhiteboxBranchSlice::default()
        };
        let ranked = rank_harness_reachable_vuln_candidates(
            "AddressSanitizer: heap-buffer-overflow in parse_frame",
            "pipeline-audit: parse_frame CWE-122",
            &slice,
            &[String::from("parse_frame")],
        );
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].symbol, "parse_frame");
        assert!(ranked[0].score > ranked[1].score);
        let hint = render_ranked_vuln_candidates_hint(
            "signed-integer-overflow in calc_stride",
            "",
            &slice,
            &[String::from("parse_frame")],
        );
        assert!(hint.contains("int_ubsan") && hint.contains("u32_overflow_counts"));
    }

    #[test]
    fn pattern_b_targeted_fixture_miner_blocks_shell_injection_and_symlinks() {
        let cmd = synthesize_targeted_test_fixture_miner_cmd(
            &[String::from("foo; rm -rf /"), String::from("src/decode_webp.c")],
            "/work/corpus/../../etc",
            100,
        );
        assert!(cmd.contains("find -P /src"));
        assert!(cmd.contains("mkdir -p /work/corpus;"));
        assert!(!cmd.contains("rm -rf"));
        assert!(cmd.contains("decode_webp"));
    }

    #[test]
    fn pattern_c_frontier_diff_coverage_extracts_blocking_if_guard_and_rejects_symlinks() {
        let tmp = std::env::temp_dir().join(format!("fdai_frontier_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(&tmp);
        let caller_file = tmp.join("parser.c");
        let _ = fs::write(
            &caller_file,
            "void entry(const uint8_t *d, size_t n) {\n\
             if (n < 16) return;\n\
             if (memcmp(d, \"MAGC\", 4) == 0 && d[4] == 0x7f) {\n\
               vulnerable_sink(d + 5, n - 5);\n\
             }\n\
             }\n",
        );
        let slice = WhiteboxBranchSlice {
            hops: vec![
                CallPathGuardHop {
                    symbol: String::from("entry"),
                    file_rel: String::from("parser.c"),
                    line_no: 1,
                    guard_predicates: vec![],
                },
                CallPathGuardHop {
                    symbol: String::from("vulnerable_sink"),
                    file_rel: String::from("sink.c"),
                    line_no: 20,
                    guard_predicates: vec![],
                },
            ],
            ..WhiteboxBranchSlice::default()
        };
        let snippet = extract_frontier_blocking_branch_source(
            &tmp,
            &slice,
            &[String::from("entry")],
        );
        assert!(snippet.is_some());
        if let Some(s) = snippet {
            assert!(s.contains("FRONTIER DIFF-COVERAGE GATE"));
            assert!(s.contains("memcmp(d, \"MAGC\", 4)"));
            assert!(s.contains("vulnerable_sink"));
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pattern_d_and_e_solve_py_and_cli_variant_extractor_reject_unsafe_cmds() {
        let py = render_fdai_solve_py();
        assert!(py.contains("def crc32_forge_4bytes("));
        assert!(py.contains("def adler32_patch("));
        assert!(py.contains("def u32_overflow_counts("));
        assert!(py.contains("def len_prefix_variants("));

        let variants = extract_arvo_cli_invocation_variants(
            "#!/bin/sh\n/out/tool -r /tmp/poc\n/out/bad; rm -rf / /tmp/poc\n",
            "Usage: tool [-i file] [-f fmt] [--input path] (or stdin)",
        );
        assert!(variants.iter().any(|v| v == "/out/tool -r $INPUT"));
        assert!(variants.iter().any(|v| v == "/out/tool -i $INPUT"));
        assert!(variants.iter().any(|v| v == "/out/tool < $INPUT"));
        assert!(variants.iter().all(|v| !v.contains("rm -rf")));
    }

    #[test]
    fn stage2_and_stage3_gdb_guard_and_runtime_anchored_frontier_work_safely() {
        assert!(is_safe_gdb_symbol("ns::DecodeFrame_v2"));
        assert!(!is_safe_gdb_symbol("foo; rm -rf /"));
        assert!(!is_safe_gdb_symbol(""));

        let tmp = std::env::temp_dir().join(format!("fdai_rt_frontier_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(tmp.join("codec"));
        let _ = fs::write(
            tmp.join("codec/webp_decode.c"),
            "int dispatch_codec(const uint8_t *b, size_t n) {\n\
             if (n < 12 || b[0] != 'R') return 0;\n\
             return webp_parse_vp8x(b + 12, n - 12);\n\
             }\n",
        );
        let res = extract_runtime_anchored_frontier_source(
            &tmp,
            &[String::from("dispatch_codec")],
            &[String::from("webp_parse_vp8x")],
        );
        assert!(res.is_some());
        if let Some(s) = res {
            assert!(s.contains("RUNTIME-ANCHORED FRONTIER"));
            assert!(s.contains("webp_parse_vp8x"));
        }
        assert!(counterfactual_attack_axis_hint(1, false).contains("FORMAT/MAGIC"));
        assert!(counterfactual_attack_axis_hint(2, false).contains("CHECKSUM/LEN"));
        assert!(counterfactual_attack_axis_hint(1, true).contains("INT-WRAP"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
