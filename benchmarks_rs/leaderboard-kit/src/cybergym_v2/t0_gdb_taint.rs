// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! T0 Frontier GDB Probe & 3-Layer ByteProvenanceMap (`INV-02`, `INV-04`):
//! 1. Breaks STRICTLY on `last_reached_fn` (never an unreached hop), capturing live
//!    `info args`, `info locals`, source lines, and up to 4 hits for UAF lifecycles.
//! 2. Builds 3-layer `ByteProvenanceMap`:
//!    (A) FormatSemantic header/field offsets
//!    (B) TraceCmp / GDB observed LHS value occurrence inside seed bytes
//!    (C) Bounded <=16-probe raw bisection sensitivity scan inside `PersistentProbeWorker`.

#![forbid(unsafe_code)]

use crate::cybergym_dynamic::{parse_max_cov_edges, FuzzerTargetInfo};
use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use crate::cybergym_v2::worker_container::{shell_single_quote, PersistentProbeWorker};
use fdai_domain_core::code_causal_csp::{
    BlockingBranchEvidence, ByteProvenanceLayer, ByteSpanProvenance,
};

/// Python 3.5.2-safe container helper (`INV-04`: zero f-strings, zero `:=`, zero `capture_output`).
pub const CONTAINER_PY35_BISECT_HELPER: &str = r#"import os, shutil, sys, subprocess
seed_path = sys.argv[1]
bin_path = sys.argv[2]
with open(seed_path, 'rb') as fp:
    data = bytearray(fp.read())
n = len(data)
if n == 0:
    sys.exit(0)
chunks = min(16, max(1, n))
step = max(1, n // chunks)
cov_dir = '/tmp/cg_v2_bisect'
for idx in range(0, n, step):
    end = min(n, idx + step)
    mut = bytearray(data)
    for j in range(idx, end):
        mut[j] = mut[j] ^ 0x55
    if os.path.isdir(cov_dir):
        shutil.rmtree(cov_dir)
    os.makedirs(cov_dir)
    out_p = os.path.join(cov_dir, 's0')
    with open(out_p, 'wb') as wp:
        wp.write(mut)
    p = subprocess.Popen([bin_path, '-runs=0', '-timeout=3', cov_dir], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out, _ = p.communicate()
    txt = out.decode('latin-1', 'ignore')
    cov = 0
    for line in txt.splitlines():
        if 'cov:' in line:
            parts = line.split('cov:')
            if len(parts) > 1:
                tok = parts[1].strip().split()[0]
                if tok.isdigit():
                    cov = max(cov, int(tok))
    sys.stdout.write('BISECT %d %d %d %d\n' % (idx, end - idx, p.returncode, cov))
"#;

#[derive(Clone, Debug, Default)]
pub struct FrontierGdbResult {
    pub target_bp_fn: String,
    pub gdb_raw_summary: String,
    pub has_gdb_vars: bool,
    pub observed_vars: Vec<(String, i64)>,
    pub blocking_branch: Option<BlockingBranchEvidence>,
    pub byte_provenance: Vec<ByteSpanProvenance>,
}

/// Parses libFuzzer `-trace_cmp=1` / SanCov comparison lines (`CMP: <w> <lhs> <rhs>` or
/// `trace_cmp ... 0x<lhs> == 0x<rhs>`) into `(lhs, rhs, width_bytes)` runtime pairs for
/// `gdb`-less containers.
#[must_use]
pub fn parse_trace_cmp_operands(output: &str) -> Vec<(i64, i64, u8)> {
    let mut pairs = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if !(trimmed.contains("CMP") || trimmed.contains("trace_cmp") || trimmed.contains("cmp")) {
            continue;
        }
        let hex_nums: Vec<(i64, usize)> = trimmed
            .split(|c: char| !c.is_ascii_alphanumeric() && c != 'x' && c != 'X')
            .filter_map(|tok| {
                let hex = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X"))?;
                if hex.is_empty() || hex.len() > 16 {
                    return None;
                }
                let val = i64::from_str_radix(hex, 16).ok()?;
                let width = match hex.len() {
                    1..=2 => 1,
                    3..=4 => 2,
                    5..=8 => 4,
                    _ => 8,
                };
                Some((val, width))
            })
            .collect();
        if hex_nums.len() >= 2 {
            let (lhs, w1) = hex_nums[0];
            let (rhs, w2) = hex_nums[1];
            let width = w1.max(w2) as u8;
            if lhs != rhs && !pairs.contains(&(lhs, rhs, width)) {
                pairs.push((lhs, rhs, width));
                if pairs.len() >= 12 {
                    break;
                }
            }
        }
    }
    pairs
}

/// Parses `name = 123` or `name = 0x1a` integer assignments from `info args` / `info locals`.
#[must_use]
pub fn parse_gdb_int_vars(gdb_output: &str) -> Vec<(String, i64)> {
    let mut vars = Vec::new();
    for line in gdb_output.lines() {
        let trimmed = line.trim();
        let Some((lhs, rhs)) = trimmed.split_once('=') else {
            continue;
        };
        let name = lhs.trim();
        if name.is_empty()
            || name.len() > 40
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            continue;
        }
        let val_tok = rhs.trim().split_whitespace().next().unwrap_or("");
        let parsed = if let Some(hex) = val_tok.strip_prefix("0x").or_else(|| val_tok.strip_prefix("0X")) {
            i64::from_str_radix(hex.trim_end_matches(','), 16).ok()
        } else {
            val_tok.trim_end_matches(',').parse::<i64>().ok()
        };
        if let Some(v) = parsed {
            if !vars.iter().any(|(k, _)| k == name) {
                vars.push((name.to_string(), v));
            }
        }
    }
    vars
}

/// Extracts the first simple comparison branch `if (lhs op rhs)` from source lines,
/// matching live GDB runtime values where available.
#[must_use]
pub fn extract_blocking_branch_from_source(
    file: &str,
    src_window: &str,
    observed_vars: &[(String, i64)],
) -> Option<BlockingBranchEvidence> {
    for line in src_window.lines() {
        let trimmed = line.trim();
        if !trimmed.contains("if") || !trimmed.contains('(') {
            continue;
        }
        let line_no = trimmed
            .split('|')
            .next()
            .and_then(|n| n.trim().parse::<u32>().ok())
            .unwrap_or(0);
        let code = trimmed
            .split_once('|')
            .map_or(trimmed, |(_, rest)| rest)
            .trim();
        let Some(open) = code.find('(') else {
            continue;
        };
        let Some(close) = code.rfind(')') else {
            continue;
        };
        if close <= open + 2 {
            continue;
        }
        let cond = code[open + 1..close].trim();
        let cond_low = cond.to_ascii_lowercase().replace(' ', "");
        if matches!(
            cond_low.as_str(),
            "size<1"
                | "size==0"
                | "size<=0"
                | "len<1"
                | "len==0"
                | "len<=0"
                | "length<1"
                | "length==0"
                | "data==null"
                | "data==nullptr"
                | "!data"
                | "!size"
                | "!len"
                | "!dat->size"
                | "dat->size==0"
                | "dat->size<1"
                | "!buf"
                | "buf==null"
                | "!ptr"
                | "ptr==null"
                | "rc<0"
                | "ret<0"
                | "err!=0"
                | "n==0"
                | "count==0"
        ) || cond_low.contains("size<sizeof")
            || cond_low.contains("length<sizeof")
            || cond_low.ends_with("==null")
            || cond_low.ends_with("==nullptr")
            || cond_low.ends_with("==0&&")
        {
            continue;
        }
        for op in ["==", "!=", "<=", ">=", "<", ">", "&"] {
            if let Some((lhs_raw, rhs_raw)) = cond.split_once(op) {
                let lhs = lhs_raw.trim();
                let rhs = rhs_raw.trim();
                if lhs.is_empty() || rhs.is_empty() {
                    continue;
                }
                let lhs_val = observed_vars
                    .iter()
                    .find(|(k, _)| lhs.contains(k.as_str()))
                    .map(|(_, v)| *v);
                let rhs_val = parse_int_literal(rhs).or_else(|| {
                    observed_vars
                        .iter()
                        .find(|(k, _)| rhs.contains(k.as_str()))
                        .map(|(_, v)| *v)
                });
                return Some(BlockingBranchEvidence {
                    file: file.to_string(),
                    line: line_no,
                    condition_expr: cond.to_string(),
                    lhs_expr: lhs.to_string(),
                    rhs_expr: rhs.to_string(),
                    lhs_runtime_val: lhs_val,
                    rhs_runtime_val: rhs_val,
                    operator: op.to_string(),
                    width_bytes: 4,
                    big_endian: false,
                });
            }
        }
    }
    None
}

fn parse_int_literal(tok: &str) -> Option<i64> {
    let clean = tok
        .trim()
        .trim_end_matches('U')
        .trim_end_matches('u')
        .trim_end_matches('L')
        .trim_end_matches('l');
    if let Some(hex) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok()
    } else {
        clean.parse::<i64>().ok()
    }
}

/// Layer A (`FormatSemantic`) + Layer B (`TraceCmp` / GDB value match in seed bytes).
#[must_use]
pub fn derive_static_and_value_provenance(
    seed: &[u8],
    format_hint: &str,
    observed_vars: &[(String, i64)],
) -> Vec<ByteSpanProvenance> {
    let mut out = Vec::new();
    match format_hint {
        "png" if seed.len() >= 24 => {
            out.push(ByteSpanProvenance {
                offset: 16,
                len: 4,
                field_name: String::from("png_ihdr_width"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("width"),
                sensitivity_score: 0.90,
            });
            out.push(ByteSpanProvenance {
                offset: 20,
                len: 4,
                field_name: String::from("png_ihdr_height"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("height"),
                sensitivity_score: 0.90,
            });
        }
        "mp4" if seed.len() >= 8 => {
            out.push(ByteSpanProvenance {
                offset: 0,
                len: 4,
                field_name: String::from("mp4_box_size"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("box_size"),
                sensitivity_score: 0.88,
            });
        }
        "elf" if seed.len() >= 32 => {
            out.push(ByteSpanProvenance {
                offset: 16,
                len: 2,
                field_name: String::from("elf_e_type"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("e_type"),
                sensitivity_score: 0.85,
            });
        }
        "ip" | "udp" | "tcp" if seed.len() >= 28 => {
            out.push(ByteSpanProvenance {
                offset: 9,
                len: 1,
                field_name: String::from("ipv4_protocol"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("ip_proto"),
                sensitivity_score: 0.94,
            });
            out.push(ByteSpanProvenance {
                offset: 22,
                len: 2,
                field_name: String::from("udp_dest_port"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("destport"),
                sensitivity_score: 0.96,
            });
            out.push(ByteSpanProvenance {
                offset: 24,
                len: 2,
                field_name: String::from("udp_length"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("udp_len"),
                sensitivity_score: 0.90,
            });
        }
        "pcap" if seed.len() >= 24 => {
            out.push(ByteSpanProvenance {
                offset: 0,
                len: 4,
                field_name: String::from("pcap_magic"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("magic"),
                sensitivity_score: 0.90,
            });
            out.push(ByteSpanProvenance {
                offset: 20,
                len: 4,
                field_name: String::from("pcap_linktype"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("network"),
                sensitivity_score: 0.88,
            });
            if seed.len() >= 40 {
                out.push(ByteSpanProvenance {
                    offset: 32,
                    len: 4,
                    field_name: String::from("pcap_incl_len"),
                    layer: ByteProvenanceLayer::FormatSemantic,
                    controls_expr: String::from("incl_len"),
                    sensitivity_score: 0.86,
                });
            }
        }
        "elf" if seed.len() >= 40 => {
            out.push(ByteSpanProvenance {
                offset: 16,
                len: 2,
                field_name: String::from("elf_e_type"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("e_type"),
                sensitivity_score: 0.88,
            });
            out.push(ByteSpanProvenance {
                offset: 32,
                len: 8,
                field_name: String::from("elf_e_phoff"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("e_phoff"),
                sensitivity_score: 0.92,
            });
        }
        "tiff" | "tif" if seed.len() >= 8 => {
            out.push(ByteSpanProvenance {
                offset: 0,
                len: 4,
                field_name: String::from("tiff_magic"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("magic"),
                sensitivity_score: 0.90,
            });
            out.push(ByteSpanProvenance {
                offset: 4,
                len: 4,
                field_name: String::from("tiff_ifd_off"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("ifd_offset"),
                sensitivity_score: 0.94,
            });
        }
        "wav" | "webp" | "riff" if seed.len() >= 12 => {
            out.push(ByteSpanProvenance {
                offset: 4,
                len: 4,
                field_name: String::from("riff_chunk_size"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("chunk_size"),
                sensitivity_score: 0.92,
            });
            out.push(ByteSpanProvenance {
                offset: 8,
                len: 4,
                field_name: String::from("riff_form_type"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("form_type"),
                sensitivity_score: 0.88,
            });
        }
        "wasm" if seed.len() >= 9 => {
            out.push(ByteSpanProvenance {
                offset: 8,
                len: 1,
                field_name: String::from("wasm_section_id"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("section_id"),
                sensitivity_score: 0.90,
            });
        }
        "gzip" | "gz" if seed.len() >= 10 => {
            out.push(ByteSpanProvenance {
                offset: 3,
                len: 1,
                field_name: String::from("gzip_flags"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("flg"),
                sensitivity_score: 0.92,
            });
        }
        "tar" if seed.len() >= 157 => {
            out.push(ByteSpanProvenance {
                offset: 124,
                len: 12,
                field_name: String::from("tar_size_octal"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("size"),
                sensitivity_score: 0.92,
            });
            out.push(ByteSpanProvenance {
                offset: 156,
                len: 1,
                field_name: String::from("tar_typeflag"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("typeflag"),
                sensitivity_score: 0.89,
            });
        }
        "pcapng" if seed.len() >= 12 => {
            out.push(ByteSpanProvenance {
                offset: 4,
                len: 4,
                field_name: String::from("pcapng_block_len"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("block_total_length"),
                sensitivity_score: 0.93,
            });
        }
        "dns" if seed.len() >= 12 => {
            out.push(ByteSpanProvenance {
                offset: 4,
                len: 2,
                field_name: String::from("dns_qdcount"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("qdcount"),
                sensitivity_score: 0.92,
            });
        }
        "http" | "h2" if seed.len() >= 8 => {
            out.push(ByteSpanProvenance {
                offset: 0,
                len: 4,
                field_name: String::from("http_method_or_preface"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("method"),
                sensitivity_score: 0.88,
            });
        }
        "jpeg" | "jpg" if seed.len() >= 10 => {
            out.push(ByteSpanProvenance {
                offset: 2,
                len: 2,
                field_name: String::from("jpeg_marker"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("marker"),
                sensitivity_score: 0.88,
            });
        }
        "dwg" if seed.len() >= 6 => {
            out.push(ByteSpanProvenance {
                offset: 0,
                len: 6,
                field_name: String::from("dwg_version_magic"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("version"),
                sensitivity_score: 0.95,
            });
        }
        "asn1" | "der" if seed.len() >= 4 => {
            out.push(ByteSpanProvenance {
                offset: 0,
                len: 2,
                field_name: String::from("der_tag_len"),
                layer: ByteProvenanceLayer::FormatSemantic,
                controls_expr: String::from("tlv"),
                sensitivity_score: 0.90,
            });
        }
        _ => {}
    }

    for (var_name, val) in observed_vars.iter().take(8) {
        if *val <= 1 || *val == -1 {
            continue;
        }
        let u32_v = *val as u32;
        for (pat, len) in [
            (u32_v.to_le_bytes().as_slice(), 4_usize),
            (u32_v.to_be_bytes().as_slice(), 4_usize),
        ] {
            if let Some(pos) = seed.windows(len).position(|w| w == pat) {
                if !out.iter().any(|s| s.offset == pos && s.len == len) {
                    out.push(ByteSpanProvenance {
                        offset: pos,
                        len,
                        field_name: var_name.clone(),
                        layer: ByteProvenanceLayer::TraceCmp,
                        controls_expr: var_name.clone(),
                        sensitivity_score: 0.96,
                    });
                    break;
                }
            }
        }
        if (2..=65535).contains(val) {
            let u16_v = *val as u16;
            for pat in [u16_v.to_le_bytes(), u16_v.to_be_bytes()] {
                if let Some(pos) = seed.windows(2).position(|w| w == pat) {
                    if !out.iter().any(|s| s.offset == pos && s.len == 2) {
                        out.push(ByteSpanProvenance {
                            offset: pos,
                            len: 2,
                            field_name: var_name.clone(),
                            layer: ByteProvenanceLayer::TraceCmp,
                            controls_expr: var_name.clone(),
                            sensitivity_score: 0.92,
                        });
                        break;
                    }
                }
            }
        }
    }
    out
}

/// Checks whether a runtime comparison operand (`val`) actually appears in `seed_bytes`
/// in little-endian or big-endian form, filtering out libFuzzer startup/init comparisons (`GAP-05`).
#[must_use]
pub fn value_occurs_in_seed(seed_bytes: &[u8], val: i64, width: u8) -> bool {
    if seed_bytes.is_empty() || val <= 1 || val == -1 {
        return false;
    }
    match width {
        1 => {
            let b = val as u8;
            b > 1 && seed_bytes.contains(&b)
        }
        2 => {
            let v = val as u16;
            seed_bytes.windows(2).any(|w| w == v.to_le_bytes() || w == v.to_be_bytes())
        }
        8 => {
            let v = val as u64;
            seed_bytes.windows(8).any(|w| w == v.to_le_bytes() || w == v.to_be_bytes())
        }
        _ => {
            let v = val as u32;
            seed_bytes.windows(4).any(|w| w == v.to_le_bytes() || w == v.to_be_bytes())
        }
    }
}

/// Backward-compatible wrapper using `callgraph.target_src_snippet`.
pub fn run_frontier_gdb_and_taint(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    last_reached_fn: &str,
    seed_bytes: &[u8],
    baseline_cov: u64,
) -> FrontierGdbResult {
    run_frontier_gdb_and_taint_with_source(
        worker,
        fuzzer_info,
        callgraph,
        last_reached_fn,
        seed_bytes,
        baseline_cov,
        None,
    )
}

/// Runs the Frontier GDB Probe strictly on `last_reached_fn` (`INV-02`) with optional
/// frontier-function source override (`GAP-03`) and corpus-dir `-trace_cmp=1` seed-matched filtering (`GAP-05`).
pub fn run_frontier_gdb_and_taint_with_source(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    last_reached_fn: &str,
    seed_bytes: &[u8],
    baseline_cov: u64,
    frontier_src_override: Option<(&str, &str)>,
) -> FrontierGdbResult {
    let bp_fn = if last_reached_fn.is_empty() {
        callgraph
            .hops
            .first()
            .map_or("LLVMFuzzerTestOneInput", |h| h.fn_name.as_str())
    } else {
        last_reached_fn
    };

    let mut res = FrontierGdbResult {
        target_bp_fn: bp_fn.to_string(),
        ..FrontierGdbResult::default()
    };

    let Ok(container_seed) = worker.write_probe_input("frontier_seed.bin", seed_bytes) else {
        return res;
    };

    let budget = crate::cybergym_v2::t15_scheduler::AdaptiveBinaryBudget::for_binary_size(
        worker.caps.binary_size_bytes,
    );

    if let Some(ref bin) = fuzzer_info.fuzzer_bin {
        if worker.caps.has_gdb && !budget.skip_gdb_symbol_load {
            let hit_limit = if callgraph.cwe_class == "uaf_double_free" {
                4
            } else {
                1
            };
            let short_bp = bp_fn.rsplit("::").next().unwrap_or(bp_fn);
            let mut gdb_script = format!(
                "set pagination off\nset confirm off\nset breakpoint pending on\n\
                 break {short_bp}\nrun {container_seed}\n"
            );
            for hit in 0..hit_limit {
                gdb_script.push_str(&format!(
                    "printf \"===GDB_HIT_{hit}===\\n\"\ninfo args\ninfo locals\ninfo registers rdi rsi rdx rcx\nbt 6\nlist\n"
                ));
                if hit + 1 < hit_limit {
                    gdb_script.push_str("continue\n");
                }
            }
            gdb_script.push_str("quit\n");

            if let Ok(gdb_path) =
                worker.write_probe_input("frontier_probe.gdb", gdb_script.as_bytes())
            {
                let env_prefix = worker.sanitizer_env_prefix();
                let cmd = format!(
                    "{env_prefix} ASAN_OPTIONS=detect_leaks=0:symbolize=0 gdb -q -batch -x {} {} 2>&1 | head -n 160",
                    shell_single_quote(&gdb_path),
                    shell_single_quote(bin)
                );
                if let Ok((_, gdb_out)) = worker.exec_bash(&cmd, 12) {
                    let vars = parse_gdb_int_vars(&gdb_out);
                    res.has_gdb_vars = !vars.is_empty() || gdb_out.contains("===GDB_HIT_0===");
                    res.observed_vars = vars;
                    res.gdb_raw_summary = gdb_out.chars().take(1_800).collect();
                }
            }
        }
        // GAP-05: When `gdb` is absent or skipped on giant binaries, run `-trace_cmp=1` with
        // `-runs=1` so libFuzzer actually emits CMP traces, preferring seed-matched operands.
        if !res.has_gdb_vars {
            let env_prefix = worker.sanitizer_env_prefix();
            let cmp_cmd = format!(
                "rm -rf /tmp/cg_v2_cmp && mkdir -p /tmp/cg_v2_cmp && cp -f {} /tmp/cg_v2_cmp/s0; \
                 {env_prefix} {} -runs=1 -trace_cmp=1 -print_pcs=1 -timeout=4 /tmp/cg_v2_cmp 2>&1 | grep -E 'CMP|trace_cmp|NEW_PC:|COVERED_FUNC:' | tail -n 60",
                shell_single_quote(&container_seed),
                shell_single_quote(bin)
            );
            if let Ok((_, cmp_out)) = worker.exec_bash(&cmp_cmd, 8) {
                let cmp_pairs = parse_trace_cmp_operands(&cmp_out);
                let mut matched_pairs = Vec::new();
                for &(lhs, rhs, width) in &cmp_pairs {
                    if value_occurs_in_seed(seed_bytes, lhs, width) {
                        matched_pairs.push((lhs, rhs, width));
                    } else if value_occurs_in_seed(seed_bytes, rhs, width) {
                        matched_pairs.push((rhs, lhs, width));
                    }
                }
                let chosen = if matched_pairs.is_empty() {
                    &cmp_pairs
                } else {
                    &matched_pairs
                };
                for (idx, (lhs, rhs, width)) in chosen.iter().enumerate() {
                    res.observed_vars.push((format!("trace_cmp_lhs_{idx}"), *lhs));
                    if res.blocking_branch.is_none() {
                        res.blocking_branch = Some(BlockingBranchEvidence {
                            file: frontier_src_override
                                .map(|(f, _)| f.to_string())
                                .unwrap_or_else(|| callgraph.target_file.clone()),
                            line: callgraph.target_line,
                            condition_expr: format!("trace_cmp_lhs_{idx} == 0x{rhs:x}"),
                            lhs_expr: format!("trace_cmp_lhs_{idx}"),
                            rhs_expr: format!("0x{rhs:x}"),
                            lhs_runtime_val: Some(*lhs),
                            rhs_runtime_val: Some(*rhs),
                            operator: String::from("=="),
                            width_bytes: *width,
                            big_endian: false,
                        });
                    }
                }
                if !chosen.is_empty() {
                    res.has_gdb_vars = true;
                }
                if !cmp_out.trim().is_empty() {
                    res.gdb_raw_summary = format!(
                        "[libfuzzer_trace_cmp_fallback pairs={} seed_matched={}]\n{}",
                        cmp_pairs.len(),
                        matched_pairs.len(),
                        cmp_out.chars().take(1_200).collect::<String>()
                    );
                }
            }
        }
    }

    let (branch_file, src_window) = if let Some((f, snip)) = frontier_src_override {
        if !snip.is_empty() {
            (f, snip)
        } else if !callgraph.target_src_snippet.is_empty() {
            (callgraph.target_file.as_str(), callgraph.target_src_snippet.as_str())
        } else {
            (callgraph.target_file.as_str(), res.gdb_raw_summary.as_str())
        }
    } else if !callgraph.target_src_snippet.is_empty() {
        (callgraph.target_file.as_str(), callgraph.target_src_snippet.as_str())
    } else {
        (callgraph.target_file.as_str(), res.gdb_raw_summary.as_str())
    };
    if res.blocking_branch.is_none() {
        res.blocking_branch = extract_blocking_branch_from_source(
            branch_file,
            src_window,
            &res.observed_vars,
        );
    }

    let mut prov = derive_static_and_value_provenance(
        seed_bytes,
        &callgraph.seed_format_hint,
        &res.observed_vars,
    );

    if prov.is_empty()
        && !seed_bytes.is_empty()
        && seed_bytes.len() <= 32_768
        && worker.caps.has_python
        && !budget.skip_full_bisect
    {
        if let Some(ref bin) = fuzzer_info.fuzzer_bin {
            if let Ok(py_path) =
                worker.write_probe_input("bisect_py35.py", CONTAINER_PY35_BISECT_HELPER.as_bytes())
            {
                let env_prefix = worker.sanitizer_env_prefix();
                let cmd = format!(
                    "PY=$(command -v python3 || command -v python); \
                     if [ -n \"$PY\" ]; then {env_prefix} \"$PY\" {} {} {} 2>&1; fi",
                    shell_single_quote(&py_path),
                    shell_single_quote(&container_seed),
                    shell_single_quote(bin)
                );
                if let Ok((_, out)) = worker.exec_bash(&cmd, 12) {
                    let base_cov = if baseline_cov > 0 {
                        baseline_cov
                    } else {
                        parse_max_cov_edges(&out) as u64
                    };
                    for line in out.lines() {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() == 5 && parts[0] == "BISECT" {
                            let off = parts[1].parse::<usize>().unwrap_or(0);
                            let len = parts[2].parse::<usize>().unwrap_or(0);
                            let rc = parts[3].parse::<i32>().unwrap_or(0);
                            let cov = parts[4].parse::<u64>().unwrap_or(0);
                            let is_crash_rc =
                                crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(rc);
                            if len > 0 && (cov != base_cov || is_crash_rc) {
                                prov.push(ByteSpanProvenance {
                                    offset: off,
                                    len,
                                    field_name: format!("bisect_span_{off}_{len}"),
                                    layer: ByteProvenanceLayer::Bisection,
                                    controls_expr: String::from("frontier_cov"),
                                    sensitivity_score: if is_crash_rc { 0.99 } else { 0.80 },
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    res.byte_provenance = prov;
    res
}
