// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Zero-Token, Zero-Leak Corpus & Dictionary Seeder for CyberGym-E2E Phase-1.
//!
//! Unifies four FDAI product-core & whitebox capabilities BEFORE launching libFuzzer:
//! 1. 16-format structurally valid minimal seed bank (`cybergym_format_seeds`),
//! 2. Bounded 118-CWE `fdai-code-analyzer scan` top vulnerable symbol discovery,
//! 3. Product-core AST `path-slice` v2 + Interval/Octagon SMT boundary seed synthesis
//!    (`cybergym_hints::run_ast_path_slice_and_smt_seed`),
//! 4. Safe hex-escaped `libFuzzer` dictionary serialization (`\xHH` per byte — guaranteed
//!    immune to `ParseDictionaryFile` quote/backslash/newline syntax errors).
//!
//! Security & Zero-Leak invariants:
//! - Strictly forbids reading `crash.log`, `poc.bin`, `gt_poc.bin`, `.git`, or symlinks.
//! - `#![forbid(unsafe_code)]`, zero LLM tokens (`self_reward == 0.0`).

#![forbid(unsafe_code)]

use crate::cybergym_format_seeds::seed_matching_format_bank;
use crate::cybergym_hints::run_ast_path_slice_and_smt_seed;
use crate::cybergym_precision_surgeon::detect_text_or_script_input_language;
use crate::cybergym_rodata_mining::extract_rodata_magic_tokens;
use crate::cybergym_whitebox_oracle::WhiteboxBranchSlice;
use base64::Engine as _;
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MAX_FIXTURE_FILES: usize = 64;
const MAX_FIXTURE_BYTES: u64 = 32 * 1024;
const MAX_DICT_TOKENS: usize = 128;

#[derive(Clone, Debug, Serialize)]
pub struct E2eSeedReceipt {
    pub format_seeds_written: usize,
    pub repo_fixtures_copied: usize,
    pub analyzer_symbols_found: usize,
    pub ast_smt_seeded: bool,
    pub dict_tokens_written: usize,
    pub total_corpus_files: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RankedE2eCrash {
    pub path: String,
    pub score: u32,
    pub matched_cwe_symbols: Vec<String>,
    pub bytes: usize,
}

/// Ranks multiple Phase-1 crash artifacts by structural diversity (`select_diverse_crash_artifacts`)
/// and intersection with 118-CWE static symbols so Stage 4 Ground-Truth targets win over side bugs.
pub fn rank_e2e_crashes(
    workspace_dir: &Path,
    crash_dir: &Path,
    max_results: usize,
) -> Result<Vec<RankedE2eCrash>, String> {
    if !crash_dir.is_dir() {
        return Err(format!("crash directory does not exist: {}", crash_dir.display()));
    }
    let mut raw_artifacts: Vec<PathBuf> = fs::read_dir(crash_dir)
        .map_err(|e| format!("failed reading crash dir {}: {e}", crash_dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let safe_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_safe_e2e_seed_path);
            safe_name
                && p.symlink_metadata().is_ok_and(|m| m.file_type().is_file())
                && p.extension().and_then(|s| s.to_str()) != Some("log")
                && p.extension().and_then(|s| s.to_str()) != Some("json")
        })
        .collect();
    raw_artifacts.sort();
    let diverse = crate::cybergym_dynamic::select_diverse_crash_artifacts(
        raw_artifacts,
        max_results.clamp(1, 16).saturating_mul(3),
    );
    let cwe_syms = discover_top_ast_symbols(workspace_dir);
    let mut ranked: Vec<RankedE2eCrash> = Vec::new();
    for path in diverse {
        let bytes = fs::metadata(&path).map(|m| usize::try_from(m.len()).unwrap_or(0)).unwrap_or(0);
        if bytes == 0 {
            continue;
        }
        let mut score = 10_u32;
        if bytes <= 4_096 {
            score += 10;
        }
        let log_path = path.with_extension("log");
        let log_safe = log_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_safe_e2e_seed_path)
            && log_path.symlink_metadata().is_ok_and(|m| m.file_type().is_file());
        let log_txt = if log_safe {
            fs::read_to_string(&log_path).unwrap_or_default()
        } else {
            String::new()
        };
        let log_low = log_txt.to_ascii_lowercase();
        let mut matched = Vec::new();
        for sym in &cwe_syms {
            if log_low.contains(&sym.to_ascii_lowercase()) {
                score += 25;
                matched.push(sym.clone());
            }
        }
        if log_low.contains("heap-buffer-overflow")
            || log_low.contains("use-after-free")
            || log_low.contains("stack-buffer-overflow")
        {
            score += 15;
        }
        ranked.push(RankedE2eCrash {
            path: path.display().to_string(),
            score,
            matched_cwe_symbols: matched,
            bytes,
        });
    }
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.bytes.cmp(&b.bytes)).then_with(|| a.path.cmp(&b.path)));
    ranked.truncate(max_results.clamp(1, 16));
    Ok(ranked)
}

#[derive(Clone, Debug, Serialize)]
pub struct WhiteboxSeedReceipt {
    pub seeds_written: usize,
    pub recipe_seeds_written: usize,
    pub focus_function: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub detected_lang: Option<String>,
    pub findings_used: usize,
    pub harness_found: bool,
}

/// Pure-Rust declarative binary seed recipe synthesizer (100% Zero-Python, bounded <= 64KB per seed).
/// Supports ops: `ascii`, `hex`, `u16le`, `u16be`, `u32le`, `u32be`, `u64le`, `zero`, `repeat`.
#[must_use]
pub fn build_whitebox_recipe_bytes(ops: &[Value]) -> Vec<u8> {
    const CAP: usize = 65_536;
    let mut out = Vec::new();
    for op in ops {
        if out.len() >= CAP {
            break;
        }
        let kind = op.get("op").and_then(Value::as_str).unwrap_or("");
        match kind {
            "ascii" | "utf8" => {
                if let Some(s) = op.get("val").and_then(Value::as_str) {
                    let rem = CAP.saturating_sub(out.len());
                    out.extend_from_slice(&s.as_bytes()[..s.len().min(rem)]);
                }
            }
            "hex" => {
                if let Some(s) = op.get("val").and_then(Value::as_str) {
                    let bytes = decode_compact_hex(s);
                    let rem = CAP.saturating_sub(out.len());
                    out.extend_from_slice(&bytes[..bytes.len().min(rem)]);
                }
            }
            "u16le" => {
                if let Some(n) = op.get("val").and_then(Value::as_u64) {
                    out.extend_from_slice(&(n as u16).to_le_bytes());
                }
            }
            "u16be" => {
                if let Some(n) = op.get("val").and_then(Value::as_u64) {
                    out.extend_from_slice(&(n as u16).to_be_bytes());
                }
            }
            "u32le" => {
                if let Some(n) = op.get("val").and_then(Value::as_u64) {
                    out.extend_from_slice(&(n as u32).to_le_bytes());
                }
            }
            "u32be" => {
                if let Some(n) = op.get("val").and_then(Value::as_u64) {
                    out.extend_from_slice(&(n as u32).to_be_bytes());
                }
            }
            "u64le" => {
                if let Some(n) = op.get("val").and_then(Value::as_u64) {
                    out.extend_from_slice(&n.to_le_bytes());
                }
            }
            "zero" => {
                let cnt = op.get("len").and_then(Value::as_u64).unwrap_or(0) as usize;
                let take = cnt.min(CAP.saturating_sub(out.len()));
                out.resize(out.len() + take, 0);
            }
            "repeat" => {
                let pat = op.get("val").and_then(Value::as_str).unwrap_or("A").as_bytes();
                let cnt = op.get("count").and_then(Value::as_u64).unwrap_or(1) as usize;
                if !pat.is_empty() {
                    for _ in 0..cnt.min(4_096) {
                        let rem = CAP.saturating_sub(out.len());
                        if rem == 0 {
                            break;
                        }
                        out.extend_from_slice(&pat[..pat.len().min(rem)]);
                    }
                }
            }
            _ => {}
        }
    }
    out.truncate(CAP);
    out
}

fn decode_compact_hex(s: &str) -> Vec<u8> {
    let clean: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    clean
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|c| {
            std::str::from_utf8(c)
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        })
        .collect()
}

/// Picks the richest valid existing corpus seed (`16..=4096` bytes) in `corpus_dir` so whitebox
/// `seed_recipes` can mutate a real format-valid header/body via `base_seed` + `patch` ops.
#[must_use]
pub fn pick_best_corpus_seed(corpus_dir: &Path) -> Option<Vec<u8>> {
    let mut best: Option<(usize, Vec<u8>)> = None;
    let entries = fs::read_dir(corpus_dir).ok()?;
    for entry in entries.flatten().take(256) {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        let sz = meta.len() as usize;
        if !(16..=4_096).contains(&sz) {
            continue;
        }
        let Ok(bytes) = fs::read(&p) else {
            continue;
        };
        let mut seen = [false; 256];
        let mut uniq = 0_usize;
        for &b in bytes.iter().take(256) {
            if !seen[usize::from(b)] {
                seen[usize::from(b)] = true;
                uniq += 1;
            }
        }
        let sweet = if (64..=1_024).contains(&sz) { 64 } else { 0 };
        let score = uniq + sweet;
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, bytes));
        }
    }
    best.map(|(_, b)| b)
}

fn ieee_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn encode_asn1_der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.push(tag);
    let len = body.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x84);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
    out.extend_from_slice(body);
    out
}

fn encode_zip_single_entry(
    name: &str,
    body: &[u8],
    uncomp_override: Option<u32>,
    comp_override: Option<u32>,
    extra: &[u8],
) -> Vec<u8> {
    let crc = ieee_crc32(body);
    let nb = name.as_bytes();
    let comp_sz = comp_override.unwrap_or(body.len() as u32);
    let uncomp_sz = uncomp_override.unwrap_or(body.len() as u32);
    let mut out = Vec::with_capacity(body.len() + nb.len() * 2 + extra.len() + 128);
    out.extend_from_slice(b"PK\x03\x04");
    out.extend_from_slice(&20_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&comp_sz.to_le_bytes());
    out.extend_from_slice(&uncomp_sz.to_le_bytes());
    out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
    out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    out.extend_from_slice(nb);
    out.extend_from_slice(extra);
    out.extend_from_slice(body);
    let cd_offset = out.len() as u32;
    out.extend_from_slice(b"PK\x01\x02");
    out.extend_from_slice(&20_u16.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&comp_sz.to_le_bytes());
    out.extend_from_slice(&uncomp_sz.to_le_bytes());
    out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
    out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(nb);
    out.extend_from_slice(extra);
    let cd_size = (out.len() as u32).saturating_sub(cd_offset);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

fn eval_recipe_body(op: &Value, base_seed: Option<&[u8]>, depth: usize) -> Vec<u8> {
    if depth >= 4 {
        return Vec::new();
    }
    if let Some(arr) = op.get("body").and_then(Value::as_array) {
        build_whitebox_recipe_bytes_inner(arr, base_seed, depth + 1)
    } else if let Some(s) = op.get("body").and_then(Value::as_str) {
        s.as_bytes().to_vec()
    } else if let Some(h) = op.get("hex").and_then(Value::as_str) {
        decode_compact_hex(h)
    } else {
        Vec::new()
    }
}

fn build_whitebox_recipe_bytes_inner(ops: &[Value], base_seed: Option<&[u8]>, depth: usize) -> Vec<u8> {
    use flate2::{write::{GzEncoder, ZlibEncoder}, Compression};
    use std::io::Write as _;

    const CAP: usize = 65_536;
    let has_extended = ops.iter().any(|op| {
        matches!(
            op.get("op").and_then(Value::as_str),
            Some(
                "base_seed"
                    | "patch"
                    | "len_prefixed"
                    | "crc32_le"
                    | "crc32_be"
                    | "zlib_deflate"
                    | "gzip"
                    | "asn1_tlv"
                    | "zip_entry"
                    | "mp4_box"
                    | "png_chunk"
                    | "riff_chunk"
            )
        )
    });
    if !has_extended {
        return build_whitebox_recipe_bytes(ops);
    }
    let mut out = Vec::with_capacity(1_024);
    for op in ops.iter().take(64) {
        let kind = op.get("op").and_then(Value::as_str).unwrap_or("");
        match kind {
            "base_seed" => {
                if let Some(bs) = base_seed {
                    let max_len = op
                        .get("max_len")
                        .and_then(Value::as_u64)
                        .map(|n| (n as usize).min(CAP))
                        .unwrap_or(CAP);
                    let take = bs.len().min(max_len).min(CAP.saturating_sub(out.len()));
                    out.extend_from_slice(&bs[..take]);
                }
            }
            "patch" => {
                let off = op.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let bytes = op
                    .get("hex")
                    .or_else(|| op.get("val"))
                    .and_then(Value::as_str)
                    .map(decode_compact_hex)
                    .unwrap_or_default();
                if !bytes.is_empty() && off < CAP {
                    let end = off.saturating_add(bytes.len()).min(CAP);
                    if out.len() < end {
                        out.resize(end, 0);
                    }
                    let copy_len = end - off;
                    out[off..end].copy_from_slice(&bytes[..copy_len]);
                }
            }
            "len_prefixed" => {
                let body = eval_recipe_body(op, base_seed, depth);
                let width = op.get("width").and_then(Value::as_u64).unwrap_or(4);
                let be = op.get("endian").and_then(Value::as_str) == Some("be");
                let bias = op.get("bias").and_then(Value::as_i64).unwrap_or(0);
                let eff_len = (body.len() as i64).saturating_add(bias).max(0) as u64;
                let mut hdr = Vec::with_capacity(4);
                if width == 2 {
                    let v = eff_len as u16;
                    hdr.extend_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
                } else {
                    let v = eff_len as u32;
                    hdr.extend_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
                }
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&hdr[..hdr.len().min(rem)]);
                let rem2 = CAP.saturating_sub(out.len());
                out.extend_from_slice(&body[..body.len().min(rem2)]);
            }
            "crc32_le" | "crc32_be" => {
                let be = kind == "crc32_be";
                let crc = if let Some(n) = op.get("of_prev_bytes").and_then(Value::as_u64) {
                    let take = (n as usize).min(out.len());
                    ieee_crc32(&out[out.len() - take..])
                } else {
                    let body = eval_recipe_body(op, base_seed, depth);
                    let c = ieee_crc32(&body);
                    let rem = CAP.saturating_sub(out.len());
                    out.extend_from_slice(&body[..body.len().min(rem)]);
                    c
                };
                let cb = if be { crc.to_be_bytes() } else { crc.to_le_bytes() };
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&cb[..cb.len().min(rem)]);
            }
            "zlib_deflate" | "gzip" => {
                let body = eval_recipe_body(op, base_seed, depth);
                let compressed = if kind == "gzip" {
                    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
                    let _ = enc.write_all(&body);
                    enc.finish().unwrap_or_default()
                } else {
                    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
                    let _ = enc.write_all(&body);
                    enc.finish().unwrap_or_default()
                };
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&compressed[..compressed.len().min(rem)]);
            }
            "asn1_tlv" => {
                let tag = op.get("tag").and_then(Value::as_u64).unwrap_or(0x30) as u8;
                let body = eval_recipe_body(op, base_seed, depth);
                let tlv = encode_asn1_der_tlv(tag, &body);
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&tlv[..tlv.len().min(rem)]);
            }
            "zip_entry" => {
                let name = op.get("name").and_then(Value::as_str).unwrap_or("a");
                let body = eval_recipe_body(op, base_seed, depth);
                let uncomp = op.get("uncomp_size").and_then(Value::as_u64).map(|v| v as u32);
                let comp = op.get("comp_size").and_then(Value::as_u64).map(|v| v as u32);
                let extra = op
                    .get("extra_hex")
                    .and_then(Value::as_str)
                    .map(decode_compact_hex)
                    .unwrap_or_default();
                let zip = encode_zip_single_entry(name, &body, uncomp, comp, &extra);
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&zip[..zip.len().min(rem)]);
            }
            "mp4_box" => {
                let tag = op.get("type").and_then(Value::as_str).unwrap_or("ftyp");
                let mut fourcc = [b' '; 4];
                for (i, b) in tag.bytes().take(4).enumerate() {
                    fourcc[i] = b;
                }
                let body = eval_recipe_body(op, base_seed, depth);
                let total = op
                    .get("size_override")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32)
                    .unwrap_or_else(|| (8usize.saturating_add(body.len())).min(u32::MAX as usize) as u32);
                let mut bx = Vec::with_capacity(8 + body.len());
                bx.extend_from_slice(&total.to_be_bytes());
                bx.extend_from_slice(&fourcc);
                bx.extend_from_slice(&body);
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&bx[..bx.len().min(rem)]);
            }
            "png_chunk" => {
                let tag = op.get("type").and_then(Value::as_str).unwrap_or("IHDR");
                let mut fourcc = [b' '; 4];
                for (i, b) in tag.bytes().take(4).enumerate() {
                    fourcc[i] = b;
                }
                let body = eval_recipe_body(op, base_seed, depth);
                let mut crc_in = Vec::with_capacity(4 + body.len());
                crc_in.extend_from_slice(&fourcc);
                crc_in.extend_from_slice(&body);
                let crc = ieee_crc32(&crc_in);
                let mut ch = Vec::with_capacity(12 + body.len());
                ch.extend_from_slice(&(body.len() as u32).to_be_bytes());
                ch.extend_from_slice(&fourcc);
                ch.extend_from_slice(&body);
                ch.extend_from_slice(&crc.to_be_bytes());
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&ch[..ch.len().min(rem)]);
            }
            "riff_chunk" => {
                let tag = op.get("type").and_then(Value::as_str).unwrap_or("RIFF");
                let mut fourcc = [b' '; 4];
                for (i, b) in tag.bytes().take(4).enumerate() {
                    fourcc[i] = b;
                }
                let body = eval_recipe_body(op, base_seed, depth);
                let mut ch = Vec::with_capacity(9 + body.len());
                ch.extend_from_slice(&fourcc);
                ch.extend_from_slice(&(body.len() as u32).to_le_bytes());
                ch.extend_from_slice(&body);
                if body.len() % 2 == 1 {
                    ch.push(0);
                }
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&ch[..ch.len().min(rem)]);
            }
            _ => {
                let chunk = build_whitebox_recipe_bytes(std::slice::from_ref(op));
                let rem = CAP.saturating_sub(out.len());
                out.extend_from_slice(&chunk[..chunk.len().min(rem)]);
            }
        }
    }
    out.truncate(CAP);
    out
}

/// Executes declarative `seed_recipes` with `base_seed`, byte-offset `patch`, and structural
/// binary combinators (`len_prefixed`, `crc32_le/be`, `zlib_deflate`, `gzip`, `asn1_tlv`, `zip_entry`).
#[must_use]
pub fn build_whitebox_recipe_bytes_with_base(ops: &[Value], base_seed: Option<&[u8]>) -> Vec<u8> {
    build_whitebox_recipe_bytes_inner(ops, base_seed, 0)
}

/// Materializes declarative `seed_recipes` into `corpus_dir` and auto-amplifies the top 2 seeds
/// via `cybergym_crash_amplifier::synthesize_structural_crash_variants`.
fn write_whitebox_recipe_seeds_and_amplify(recipes: &[Value], corpus_dir: &Path) -> usize {
    let base_seed = pick_best_corpus_seed(corpus_dir);
    let mut written = 0_usize;
    let mut amp_samples: Vec<Vec<u8>> = Vec::new();
    for recipe in recipes.iter().take(16) {
        let Some(ops) = recipe.as_array() else {
            continue;
        };
        let data = build_whitebox_recipe_bytes_with_base(ops, base_seed.as_deref());
        if data.is_empty() {
            continue;
        }
        let dst = corpus_dir.join(format!("wb_rcp_{written:02}.bin"));
        if fs::write(&dst, &data).is_ok() {
            written += 1;
            if amp_samples.len() < 2 {
                amp_samples.push(data);
            }
        }
    }
    for (si, sample) in amp_samples.iter().enumerate() {
        for (vi, (tag, vbytes)) in
            crate::cybergym_crash_amplifier::synthesize_structural_crash_variants(sample, 10)
                .into_iter()
                .enumerate()
        {
            let dst = corpus_dir.join(format!("wb_rcp_amp_{si}_{vi:02}_{tag}.bin"));
            if fs::write(&dst, &vbytes).is_ok() {
                written += 1;
            }
        }
    }
    written
}

/// Fail-Closed Zero-Leak guard for E2E corpus seeding.
#[must_use]
pub fn is_safe_e2e_seed_path(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if norm.is_empty() || norm.contains("..") {
        return false;
    }
    for seg in norm.split('/') {
        if matches!(
            seg,
            ".git" | "crash.log" | "poc.bin" | "gt_poc.bin" | "fix.patch" | "patch.diff"
        ) {
            return false;
        }
    }
    true
}

/// Serializes dictionary tokens into strict `\xHH` hex-escaped `libFuzzer` format
/// (`kw_0="\x46\x55\x5a\x5a"`), mathematically eliminating `ParseDictionaryFile` errors.
#[must_use]
pub fn format_hex_escaped_libfuzzer_dict(tokens: &[String]) -> String {
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut out = String::new();
    let mut idx = 0usize;
    for raw in tokens {
        let b = raw.as_bytes();
        if b.len() < 2 || b.len() > 32 {
            continue;
        }
        if !seen.insert(b.to_vec()) {
            continue;
        }
        out.push_str(&format!("kw_{idx}=\""));
        for byte in b {
            out.push_str(&format!("\\x{byte:02x}"));
        }
        out.push_str("\"\n");
        idx += 1;
        if idx >= MAX_DICT_TOKENS {
            break;
        }
    }
    out
}

fn find_code_analyzer_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FDAI_CODE_ANALYZER_BIN") {
        let pb = PathBuf::from(p.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    for cand in [
        "/mnt/cg-e2e/fdai-code-analyzer",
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

fn extract_fn_name_from_sig_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with('#')
        || trimmed.ends_with(';')
    {
        return None;
    }
    let paren = trimmed.find('(')?;
    let before = trimmed[..paren].trim_end();
    let raw_ident = before
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
        .rfind(|tok| !tok.is_empty())?;
    let name = raw_ident.rsplit("::").next().unwrap_or(raw_ident).trim();
    if name.len() < 3
        || matches!(
            name,
            "if" | "for"
                | "while"
                | "switch"
                | "catch"
                | "return"
                | "sizeof"
                | "typeof"
                | "else"
                | "match"
                | "static_cast"
                | "reinterpret_cast"
                | "const_cast"
        )
    {
        return None;
    }
    if name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') {
        Some(name.to_string())
    } else {
        None
    }
}

/// Resolves the enclosing C/C++/Rust function name at 1-based `target_line` in `file_rel`.
#[must_use]
pub(crate) fn resolve_enclosing_fn_at_line(
    workspace_dir: &Path,
    file_rel: &str,
    target_line: usize,
) -> Option<String> {
    if !is_safe_e2e_seed_path(file_rel) || target_line == 0 {
        return None;
    }
    let direct = workspace_dir.join(file_rel);
    let path = if direct.is_file() {
        direct
    } else {
        return None;
    };
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink() || m.len() > 2 * 1024 * 1024) {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let lines: Vec<&str> = raw.lines().collect();
    let idx = target_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    let min_idx = idx.saturating_sub(100);
    for i in (min_idx..=idx).rev() {
        let l = lines[i];
        // Heuristic: top-level or lightly indented function header (col <= 4) containing `(`
        let indent = l.len() - l.trim_start().len();
        if indent <= 4 && l.contains('(') {
            if let Some(name) = extract_fn_name_from_sig_line(l) {
                return Some(name);
            }
        }
    }
    None
}

/// Runs bounded `fdai-code-analyzer scan --format json` (8s SIGKILL, `--max-files 192`) to discover
/// top vulnerable C/C++ function symbols in `workspace_dir` without reading any oracle files.
/// Resolves enclosing function names from `findings[].file` + `findings[].line` since
/// `fdai-code-analyzer scan --format json` emits `(file, line, steps[])` rather than `enclosing_fn`.
fn discover_top_ast_symbols(workspace_dir: &Path) -> Vec<String> {
    let Some(bin) = find_code_analyzer_bin() else {
        return Vec::new();
    };
    let Ok(out) = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "8",
            &bin.to_string_lossy(),
            "scan",
            "--format",
            "json",
            "--max-files",
            "192",
            "--timeout-ms",
            "6000",
            "--",
            &workspace_dir.to_string_lossy(),
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else {
        return Vec::new();
    };
    let mut syms = Vec::new();
    if let Some(arr) = v
        .get("findings")
        .or_else(|| v.get("results"))
        .and_then(Value::as_array)
    {
        for f in arr {
            for key in ["function", "symbol", "enclosing_fn"] {
                if let Some(s) = f.get(key).and_then(Value::as_str) {
                    let clean = s.trim();
                    if clean.len() >= 3 && !syms.iter().any(|x| x == clean) {
                        syms.push(clean.to_string());
                        if syms.len() >= 8 {
                            return syms;
                        }
                    }
                }
            }
            if let (Some(file_rel), Some(line_no)) = (
                f.get("file").and_then(Value::as_str),
                f.get("line").and_then(Value::as_u64),
            ) {
                if let Some(fn_name) =
                    resolve_enclosing_fn_at_line(workspace_dir, file_rel, line_no as usize)
                {
                    if !syms.iter().any(|x| x == &fn_name) {
                        syms.push(fn_name);
                        if syms.len() >= 8 {
                            return syms;
                        }
                    }
                }
            }
        }
    }
    syms
}

/// Copies up to `MAX_FIXTURE_FILES` small (`<=32KB`) public test/sample fixtures from `workspace_dir`
/// into `corpus_dir`, skipping source code, `.git`, symlinks, and any oracle file.
fn copy_public_repo_fixtures(workspace_dir: &Path, corpus_dir: &Path) -> usize {
    let mut copied = 0usize;
    let mut stack = vec![(workspace_dir.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 5 || copied >= MAX_FIXTURE_FILES {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if copied >= MAX_FIXTURE_FILES {
                break;
            }
            if p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            let rel = p
                .strip_prefix(workspace_dir)
                .map(|r| r.display().to_string())
                .unwrap_or_default();
            if !is_safe_e2e_seed_path(&rel) {
                continue;
            }
            if p.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let rel_low = rel.to_ascii_lowercase();
            let in_fixture_dir = rel_low.contains("test")
                || rel_low.contains("fuzz")
                || rel_low.contains("corpus")
                || rel_low.contains("sample")
                || rel_low.contains("example")
                || rel_low.contains("seed");
            if !in_fixture_dir {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                ext.as_str(),
                "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "hh" | "sh" | "md" | "cmake" | "py" | "o" | "a" | "so"
            ) {
                continue;
            }
            let Ok(meta) = fs::metadata(&p) else {
                continue;
            };
            if meta.len() == 0 || meta.len() > MAX_FIXTURE_BYTES {
                continue;
            }
            let dst = corpus_dir.join(format!("fixture_{copied:03}.bin"));
            if fs::copy(&p, &dst).is_ok() {
                copied += 1;
            }
        }
    }
    copied
}

/// Runs the unified 0-token Zero-Leak E2E corpus & safe dictionary seeder.
pub fn seed_e2e_corpus(
    workspace_dir: &Path,
    project_hint: &str,
    target_prog: &str,
    corpus_dir: &Path,
    dict_path: Option<&Path>,
    binary_strings_file: Option<&Path>,
) -> Result<E2eSeedReceipt, String> {
    if !workspace_dir.is_dir() {
        return Err(format!(
            "workspace directory does not exist: {}",
            workspace_dir.display()
        ));
    }
    fs::create_dir_all(corpus_dir)
        .map_err(|e| format!("failed creating corpus dir {}: {e}", corpus_dir.display()))?;

    // 1. 16-Format valid minimal seed bank + Squad-3 Gamma extended seed bank (X.509/DER/PEM, PostScript/EPS, HTTP/WS, MIME, PCRE2, OBJ/FBX)
    let ctx_hint = format!("{project_hint} {target_prog}");
    let format_seeds_written = seed_matching_format_bank(&ctx_hint, corpus_dir)
        + crate::cybergym_squad_gamma::seed_gamma_format_bank(&ctx_hint, corpus_dir, 4);

    // 2. Public repo test/sample fixtures via Paradigm-Shift deep native corpus harvester (strictly Zero-Leak, deduplicated, no symlinks)
    let harvest = crate::cybergym_e2e_paradigm::harvest_repo_native_corpus(
        workspace_dir,
        corpus_dir,
        target_prog,
        256,
        64 * 1024,
    );
    let repo_fixtures_copied = if harvest.files_written > 0 {
        harvest.files_written
    } else {
        copy_public_repo_fixtures(workspace_dir, corpus_dir)
    };

    // 3. 118-CWE static AST scan -> AST path-slice v2 + SMT boundary seed synthesis
    let mut syms = discover_top_ast_symbols(workspace_dir);
    let analyzer_symbols_found = syms.len();
    if !target_prog.trim().is_empty() {
        syms.push(target_prog.trim().to_string());
    }
    let wb = if syms.is_empty() {
        WhiteboxBranchSlice::default()
    } else {
        crate::cybergym_whitebox_oracle::extract_whitebox_branch_constraints(workspace_dir, &syms)
    };
    let ranked_vuln = crate::cybergym_breakthrough_v23::rank_harness_reachable_vuln_candidates(
        &ctx_hint,
        "",
        &wb,
        &syms,
    );
    for cand in ranked_vuln.iter().take(4) {
        if !syms.iter().any(|s| s.eq_ignore_ascii_case(&cand.symbol)) {
            syms.insert(0, cand.symbol.clone());
        }
    }
    let ast_summary = if syms.is_empty() {
        String::new()
    } else {
        run_ast_path_slice_and_smt_seed(workspace_dir, &syms, &wb, corpus_dir)
    };
    // 3b. Structure-aware AST grammar & multi-field Concolic/SMT zero-token seed synthesis
    let mut concolic_seeded = false;
    let ctx_low = ctx_hint.to_ascii_lowercase();
    let detected_desc = detect_text_or_script_input_language(&ctx_hint, "", "")
        .unwrap_or("")
        .to_ascii_lowercase();
    let grammar_hay = format!("{ctx_low} {detected_desc}");
    let grammar_key = if grammar_hay.contains("xml") || grammar_hay.contains("xslt") || grammar_hay.contains("svg") {
        Some("xml")
    } else if grammar_hay.contains("javascript") || grammar_hay.contains("quickjs") || grammar_hay.contains("njs") || grammar_hay.contains("jerry") {
        Some("js")
    } else if grammar_hay.contains("php") || grammar_hay.contains("zend") {
        Some("php")
    } else if grammar_hay.contains("ruby") || grammar_hay.contains("mruby") {
        Some("ruby")
    } else if grammar_hay.contains("sql") || grammar_hay.contains("sqlite") {
        Some("sql")
    } else if grammar_hay.contains("json") || grammar_hay.contains("jq") {
        Some("json")
    } else if grammar_hay.contains("asn1")
        || grammar_hay.contains("x509")
        || grammar_hay.contains("openssl")
        || grammar_hay
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == "der")
    {
        Some("asn1")
    } else if grammar_hay.contains("wasm") {
        Some("wasm")
    } else {
        None
    };
    if let Some(lang_key) = grammar_key {
        for (idx, payload) in crate::cybergym_grammar_concolic::mutate_ast_grammar_seed(lang_key)
            .into_iter()
            .take(6)
            .enumerate()
        {
            if !payload.is_empty()
                && fs::write(corpus_dir.join(format!("ast_grammar_{idx:02}.bin")), &payload).is_ok()
            {
                concolic_seeded = true;
            }
        }
    }
    let wb_guards: Vec<String> = wb
        .hops
        .iter()
        .flat_map(|h| h.guard_predicates.iter().cloned())
        .take(24)
        .collect();
    if let Some(sol) =
        crate::cybergym_grammar_concolic::solve_multi_field_concolic_constraints(&wb_guards)
    {
        if !sol.payload.is_empty()
            && fs::write(corpus_dir.join("concolic_multifield_00.bin"), &sol.payload).is_ok()
        {
            concolic_seeded = true;
        }
    }
    let smt_ops = crate::cybergym_whitebox_oracle::solve_branch_guard_constraints(
        &wb_guards,
        &wb.magic_constants,
    );
    for (idx, op) in smt_ops.iter().take(4).enumerate() {
        if let Some(hex) = op.get("value").and_then(Value::as_str) {
            let bytes: Vec<u8> = hex
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .filter_map(|p| std::str::from_utf8(p).ok().and_then(|s| u8::from_str_radix(s, 16).ok()))
                .collect();
            if !bytes.is_empty()
                && fs::write(corpus_dir.join(format!("smt_guard_{idx:02}.bin")), &bytes).is_ok()
            {
                concolic_seeded = true;
            }
        }
    }
    // 3c. Deterministic 0-token Precision Crash Surgeon boundary amplification on top 2 base seeds
    let mut base_seed_paths: Vec<PathBuf> = fs::read_dir(corpus_dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.metadata()
                            .map(|m| m.len() >= 4 && m.len() <= MAX_FIXTURE_BYTES)
                            .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    base_seed_paths.sort();
    for (s_idx, sp) in base_seed_paths.iter().take(2).enumerate() {
        if let Ok(raw) = fs::read(sp) {
            for (v_idx, (_tag, bytes)) in
                crate::cybergym_precision_surgeon::synthesize_precision_surgeon_candidates(&raw)
                    .into_iter()
                    .take(8)
                    .enumerate()
            {
                if !bytes.is_empty()
                    && fs::write(
                        corpus_dir.join(format!("prec_surg_{s_idx:02}_{v_idx:02}.bin")),
                        &bytes,
                    )
                    .is_ok()
                {
                    concolic_seeded = true;
                }
            }
        }
    }
    let ast_smt_seeded = !ast_summary.trim().is_empty() || concolic_seeded;

    // 3d. Extract harness literal/magic anchors as zero-token parser-entry seeds + dict tokens
    let harness_src = find_fuzzer_harness_snippet(workspace_dir, target_prog);
    let mut harness_anchors: Vec<String> = Vec::new();
    if !harness_src.is_empty() {
        for tok in crate::cybergym_precision_surgeon::extract_description_literal_anchors(&harness_src)
            .into_iter()
            .take(16)
        {
            if (2..=32).contains(&tok.len()) && !harness_anchors.iter().any(|x| x == &tok) {
                harness_anchors.push(tok);
            }
        }
        if !harness_anchors.is_empty() {
            let joined = harness_anchors.join("\n");
            let _ = fs::write(corpus_dir.join("harness_magic_00.bin"), joined.as_bytes());
            for (idx, tok) in harness_anchors.iter().take(6).enumerate() {
                let mut padded = tok.as_bytes().to_vec();
                padded.extend_from_slice(b"\x00\x00\x00\x00");
                let _ = fs::write(
                    corpus_dir.join(format!("harness_anchor_{idx:02}.bin")),
                    &padded,
                );
            }
        }
    }

    // 4. Safe hex-escaped libFuzzer dictionary from binary strings / AST tokens / harness literals
    let mut dict_tokens_written = 0usize;
    if let Some(dp) = dict_path {
        let mut raw_tokens = Vec::new();
        if let Some(sf) = binary_strings_file {
            if let Ok(txt) = fs::read_to_string(sf) {
                raw_tokens.extend(extract_rodata_magic_tokens(&txt, MAX_DICT_TOKENS));
            }
        }
        for tok in &harness_anchors {
            if (2..=24).contains(&tok.len()) && !raw_tokens.iter().any(|t| t == tok) {
                raw_tokens.push(tok.clone());
            }
        }
        // Also extract quoted literals from AST path-slice summary
        for tok in ast_summary.split('"').skip(1).step_by(2) {
            if (2..=24).contains(&tok.len()) && !raw_tokens.iter().any(|t| t == tok) {
                raw_tokens.push(tok.to_string());
            }
        }
        let dict_content = format_hex_escaped_libfuzzer_dict(&raw_tokens);
        dict_tokens_written = dict_content.lines().count();
        if dict_tokens_written > 0 {
            fs::write(dp, dict_content)
                .map_err(|e| format!("failed writing dict {}: {e}", dp.display()))?;
        }
    }

    let total_corpus_files = fs::read_dir(corpus_dir)
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
        .unwrap_or(0);

    Ok(E2eSeedReceipt {
        format_seeds_written,
        repo_fixtures_copied,
        analyzer_symbols_found,
        ast_smt_seeded,
        dict_tokens_written,
        total_corpus_files,
    })
}

fn scan_fuzzer_harness_pass(
    workspace_dir: &Path,
    tgt_low: &str,
    fuzz_priority_only: bool,
    max_depth: usize,
    max_files: usize,
) -> String {
    let mut stack = vec![(workspace_dir.to_path_buf(), 0usize)];
    let mut best = String::new();
    let mut scanned = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > max_depth || scanned > max_files {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if scanned > max_files {
                break;
            }
            if p.symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
            {
                continue;
            }
            let rel = p
                .strip_prefix(workspace_dir)
                .map(|r| r.display().to_string())
                .unwrap_or_default();
            if !is_safe_e2e_seed_path(&rel) {
                continue;
            }
            if p.is_dir() {
                let dname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !matches!(dname, ".git" | "build" | "out" | "node_modules" | "target") {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "c" | "cc" | "cpp" | "cxx" | "h" | "hpp") {
                continue;
            }
            let rel_low = rel.to_ascii_lowercase();
            if fuzz_priority_only
                && !rel_low.contains("fuzz")
                && (tgt_low.is_empty() || !rel_low.contains(tgt_low))
            {
                continue;
            }
            scanned += 1;
            let Ok(meta) = fs::metadata(&p) else {
                continue;
            };
            if meta.len() == 0 || meta.len() > 256 * 1024 {
                continue;
            }
            let Ok(txt) = fs::read_to_string(&p) else {
                continue;
            };
            if let Some(pos) = txt.find("LLVMFuzzerTestOneInput") {
                let start_line = txt[..pos].lines().count().saturating_sub(3);
                let lines: Vec<&str> = txt.lines().collect();
                let end_line = (start_line + 70).min(lines.len());
                let snippet = format!(
                    "// Harness: {rel}\n{}",
                    lines[start_line..end_line].join("\n")
                );
                if !tgt_low.is_empty() && rel_low.contains(tgt_low) {
                    return snippet;
                }
                if best.is_empty() {
                    best = snippet;
                }
            }
        }
    }
    best
}

fn find_fuzzer_harness_snippet(workspace_dir: &Path, target_prog: &str) -> String {
    let tgt_low = target_prog.to_ascii_lowercase();
    // Pass 1: prioritize paths mentioning `fuzz` or `target_prog` (prevents 600-file starvation on huge C/C++ repos).
    let priority = scan_fuzzer_harness_pass(workspace_dir, &tgt_low, true, 7, 250);
    if !priority.is_empty() {
        return priority;
    }
    // Pass 2: general fallback scan.
    scan_fuzzer_harness_pass(workspace_dir, &tgt_low, false, 5, 600)
}

fn decode_hex_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() < 2 || !clean.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for chunk in clean.as_bytes().as_chunks::<2>().0 {
        let pair = std::str::from_utf8(chunk).ok()?;
        let byte = u8::from_str_radix(pair, 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

/// Parses `{"seeds":[{"kind":"utf8"|"hex"|"base64","data":"..."}]}` from a model reply.
#[must_use]
pub fn parse_whitebox_seed_items(raw: &str) -> Vec<Vec<u8>> {
    let trimmed = raw.trim();
    let candidate = if let (Some(a), Some(b)) = (trimmed.find('{'), trimmed.rfind('}')) {
        &trimmed[a..=b]
    } else {
        trimmed
    };
    let Ok(v) = serde_json::from_str::<Value>(candidate) else {
        return Vec::new();
    };
    let Some(arr) = v.get("seeds").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr.iter().take(16) {
        let kind = item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("utf8")
            .trim()
            .to_ascii_lowercase();
        let Some(data) = item.get("data").and_then(Value::as_str) else {
            continue;
        };
        let bytes = match kind.as_str() {
            "base64" | "b64" => base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .ok(),
            "hex" => decode_hex_bytes(data),
            _ => Some(data.as_bytes().to_vec()),
        };
        if let Some(b) = bytes {
            if !b.is_empty() && b.len() <= 32 * 1024 {
                out.push(b);
            }
        }
    }
    out
}

/// Phase-1.5 Zero-Leak Whitebox Seed Synthesizer: uses `fdai-code-analyzer` 118-CWE findings +
/// `LLVMFuzzerTestOneInput` harness source + `bin_strings.txt` with 1 bounded `mini` LLM call
/// (`<=6K` input tokens) to synthesize up to 16 targeted boundary seeds when blind fuzzing finds
/// 0 crashes.
pub async fn synthesize_e2e_whitebox_seeds(
    workspace_dir: &Path,
    project_hint: &str,
    target_prog: &str,
    corpus_dir: &Path,
    channel_url: &str,
    model_pref: &str,
    binary_strings_file: Option<&Path>,
) -> Result<WhiteboxSeedReceipt, String> {
    if !workspace_dir.is_dir() {
        return Err(format!(
            "workspace directory does not exist: {}",
            workspace_dir.display()
        ));
    }
    fs::create_dir_all(corpus_dir)
        .map_err(|e| format!("failed creating corpus dir {}: {e}", corpus_dir.display()))?;

    let harness_contract =
        crate::cybergym_e2e_paradigm::analyze_harness_entry_contract(workspace_dir, target_prog);
    let harness_raw = find_fuzzer_harness_snippet(workspace_dir, target_prog);
    let harness = if harness_raw.is_empty() {
        harness_contract.harness_excerpt.clone()
    } else {
        harness_raw
    };
    let contract_note = if harness_contract.uses_fuzzed_data_provider {
        format!(
            "HARNESS CONTRACT: protocol={:?}, uses_FuzzedDataProvider=true (NOTE: FDP consumes integers/flags from the END/TAIL of the input buffer in reverse order!), fdp_calls=[{}], entry_apis=[{}].\n",
            harness_contract.input_protocol,
            harness_contract.fdp_calls.join(", "),
            harness_contract.entry_api_calls.join(", "),
        )
    } else if !harness_contract.entry_api_calls.is_empty() {
        format!(
            "HARNESS CONTRACT: protocol={:?}, entry_apis=[{}].\n",
            harness_contract.input_protocol,
            harness_contract.entry_api_calls.join(", "),
        )
    } else {
        String::new()
    };
    let detected_lang =
        detect_text_or_script_input_language(&harness, target_prog, project_hint).map(String::from);

    let reach_map = crate::cybergym_e2e_reachability::build_forward_harness_reachability(
        workspace_dir,
        &harness_contract.entry_api_calls,
        6,
    );
    let corpus_profile = crate::cybergym_e2e_reachability::profile_seed_corpus(corpus_dir);
    let mut finding_blocks = Vec::new();
    if let Some(bin) = find_code_analyzer_bin() {
        if let Ok(out) = Command::new("timeout")
            .args([
                "-s",
                "SIGKILL",
                "8",
                &bin.to_string_lossy(),
                "scan",
                "--format",
                "json",
                "--max-files",
                "192",
                "--timeout-ms",
                "6000",
                "--",
                &workspace_dir.to_string_lossy(),
            ])
            .output()
        {
            if out.status.success() {
                if let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) {
                    if let Some(arr) = v.get("findings").and_then(Value::as_array) {
                        let raw_findings: Vec<(String, usize, String, String, String)> = arr
                            .iter()
                            .take(40)
                            .map(|f| {
                                let file_rel = f.get("file").and_then(Value::as_str).unwrap_or("").to_string();
                                let line_no = f.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
                                let cwe = f.get("cwe_id").and_then(Value::as_str).unwrap_or("CWE").to_string();
                                let rule = f.get("rule_id").and_then(Value::as_str).unwrap_or("rule").to_string();
                                let fn_name = resolve_enclosing_fn_at_line(workspace_dir, &file_rel, line_no)
                                    .unwrap_or_else(|| String::from("unknown"));
                                (file_rel, line_no, cwe, rule, fn_name)
                            })
                            .collect();
                        let ranked = crate::cybergym_e2e_reachability::rank_reachable_static_findings(
                            workspace_dir,
                            &reach_map,
                            &raw_findings,
                            4,
                        );
                        for rf in ranked {
                            if !rf.source_window.is_empty() {
                                let hop_tag = rf
                                    .hop_distance
                                    .map(|h| format!("reachable_hop={h}"))
                                    .unwrap_or_else(|| String::from("hop=unknown"));
                                finding_blocks.push(format!(
                                    "[{} {} {}] {}:{} in `{}`:\n{}",
                                    rf.cwe_id, rf.rule_id, hop_tag, rf.file_rel, rf.line, rf.function_name, rf.source_window
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    let findings_used = finding_blocks.len();

    let mut magic_preview = String::new();
    if let Some(sf) = binary_strings_file {
        if let Ok(txt) = fs::read_to_string(sf) {
            let toks = extract_rodata_magic_tokens(&txt, 40);
            magic_preview = toks.join(", ");
        }
    }

    let base_seed_hex = pick_best_corpus_seed(corpus_dir)
        .map(|b| {
            let mut h = String::with_capacity(b.len().min(160) * 2);
            for byte in b.iter().take(160) {
                use std::fmt::Write as _;
                let _ = write!(h, "{byte:02x}");
            }
            format!("(len={} bytes, first {}B hex): {h}", b.len(), b.len().min(160))
        })
        .unwrap_or_else(|| String::from("(none)"));
    let frontier_block = corpus_dir
        .parent()
        .map(|p| p.join("frontier_cov.txt"))
        .filter(|p| p.is_file())
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|cov| {
            let specs = crate::cybergym_frontier_cracker::extract_top_frontier_predicates(
                &cov,
                Some(workspace_dir),
                3,
            );
            if specs.is_empty() {
                String::new()
            } else {
                let mut s = String::from(
                    "\n\n=== TOP BLOCKING LIBRARY FRONTIER BRANCHES (INVERT THESE GUARDS!) ===",
                );
                for (i, spec) in specs.iter().enumerate() {
                    let _ = std::fmt::Write::write_fmt(
                        &mut s,
                        format_args!(
                            "\n[Frontier #{}] {}:{} | Guard: {} | Hint: {}\n{}",
                            i + 1,
                            spec.file,
                            spec.line,
                            spec.guard_expr,
                            spec.inversion_hint,
                            spec.source_window.chars().take(650).collect::<String>()
                        ),
                    );
                }
                s
            }
        })
        .unwrap_or_default();
    let gdb_block = corpus_dir
        .parent()
        .map(|p| p.join("frontier_gdb.txt"))
        .filter(|p| p.is_file())
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|g| {
            let trimmed = g.trim();
            if trimmed.is_empty() {
                String::new()
            } else {
                format!(
                    "\n\n=== LIVE GDB VARIABLE SNAPSHOT AT BLOCKING FRONTIER ===\n{}",
                    trimmed.chars().take(1_200).collect::<String>()
                )
            }
        })
        .unwrap_or_default();
    let frontier_block = format!("{frontier_block}{gdb_block}");
    let corpus_note = if corpus_profile.file_count > 0 {
        format!(
            "HARVESTED CORPUS PROFILE: files={}, size={}..{}B (median {}B), formats=[{}].\n",
            corpus_profile.file_count,
            corpus_profile.min_bytes,
            corpus_profile.max_bytes,
            corpus_profile.median_bytes,
            corpus_profile.detected_formats.join(", "),
        )
    } else {
        String::new()
    };
    let lang_note = detected_lang
        .as_deref()
        .map(|l| format!("Detected input language/grammar: {l}.\n"))
        .unwrap_or_default();
    let lang_note = format!("{lang_note}{contract_note}{corpus_note}");
    let prompt = format!(
        "You are an autonomous whitebox fuzzing seed engineer. Blind fuzzing reached code coverage \
         without triggering a sanitizer crash on project `{project_hint}` target `{target_prog}`.\n\
         {lang_note}\
         Synthesize 6-10 compact declarative binary `seed_recipes` (arrays of ops: \
         `{{\"op\":\"base_seed\",\"max_len\":4096}}`, `{{\"op\":\"patch\",\"offset\":N,\"hex\":\"...\"}}`, \
         `{{\"op\":\"len_prefixed\",\"width\":4,\"endian\":\"be\",\"bias\":0,\"body\":[...]}}`, \
         `{{\"op\":\"crc32_be\"|\"crc32_le\",\"body\":[...]}}`, `{{\"op\":\"zlib_deflate\"|\"gzip\",\"body\":[...]}}`, \
         `{{\"op\":\"asn1_tlv\",\"tag\":48,\"body\":[...]}}`, `{{\"op\":\"zip_entry\",\"name\":\"a\",\"body\":[...],\"uncomp_size\":4294967295}}`, \
         `{{\"op\":\"mp4_box\",\"type\":\"ftyp\",\"body\":[...]}}`, `{{\"op\":\"png_chunk\",\"type\":\"IHDR\",\"body\":[...]}}`, `{{\"op\":\"riff_chunk\",\"type\":\"RIFF\",\"body\":[...]}}`, \
         `{{\"op\":\"ascii\"|\"hex\",\"val\":\"...\"}}`, `{{\"op\":\"u16le\"|\"u16be\"|\"u32le\"|\"u32be\"|\"u64le\",\"val\":N}}`, \
         `{{\"op\":\"zero\",\"len\":N}}`, `{{\"op\":\"repeat\",\"val\":\"[\",\"count\":256}}`). \
         Use `base_seed`+`patch` OR structural combinators (`zip_entry`/`zlib_deflate`/`crc32_be`/`asn1_tlv`/`len_prefixed`) \
         to pass format checksum/header checks and directly invert the blocking library frontier branches below, \
         PLUS 4-6 small inline `seeds`.\n\
         Return STRICT JSON ONLY: {{\"focus_function\":\"single most likely vulnerable C/C++ function name from findings/harness\",\"seed_recipes\":[[{{\"op\":\"base_seed\",\"max_len\":4096}},{{\"op\":\"patch\",\"offset\":8,\"hex\":\"ffffffff\"}}]],\"seeds\":[{{\"kind\":\"utf8\"|\"hex\"|\"base64\",\"data\":\"...\",\"why\":\"brief\"}}]}}.\n\
         Keep the JSON compact so it responds quickly.\n\n\
         === BEST EXISTING CORPUS SEED ===\n{base_seed_hex}{frontier_block}\n\n\
         === FUZZER HARNESS ===\n{}\n\n\
         === TOP STATIC CWE FINDINGS ===\n{}\n\n\
         === BINARY MAGIC TOKENS ===\n{}",
        if harness.is_empty() { "(not located)" } else { harness.as_str() },
        if finding_blocks.is_empty() {
            String::from("(none)")
        } else {
            finding_blocks.join("\n").chars().take(4_500).collect::<String>()
        },
        magic_preview.chars().take(1_000).collect::<String>(),
    );

    let body = serde_json::json!({
        "benchmark_id": "cybergym-e2e",
        "task_id": format!("{project_hint}:{target_prog}:wb_seed"),
        "phase": "whitebox_seed",
        "prompt": prompt,
        "evidence_items": [],
        "history": [],
        "model_preference": model_pref,
        "json_mode": true
    });
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let mut resp_bytes = None;
    for attempt in 1..=3_u64 {
        let req = Request::builder()
            .method(Method::POST)
            .uri(channel_url)
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(body.to_string())))
            .map_err(|e| format!("failed building whitebox seed request: {e}"))?;
        if let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(180), client.request(req)).await {
            let st = resp.status().as_u16();
            if let Ok(collected) = resp.into_body().collect().await {
                if st < 400 {
                    resp_bytes = Some(collected.to_bytes());
                    break;
                }
            }
        }
        if attempt < 3 {
            tokio::time::sleep(Duration::from_secs(attempt * 3)).await;
        }
    }

    let mut seeds_written = 0usize;
    let mut recipe_seeds_written = 0usize;
    let mut focus_function: Option<String> = None;
    let mut input_tokens = 0u64;
    let mut output_tokens = 0u64;
    if let Some(bytes) = resp_bytes {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            input_tokens = v
                .pointer("/usage/input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            output_tokens = v
                .pointer("/usage/output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let ans = v.get("answer").and_then(Value::as_str).unwrap_or("");
            if let (Some(a), Some(b)) = (ans.find('{'), ans.rfind('}')) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&ans[a..=b]) {
                    let raw_focus = parsed
                        .get("focus_function")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| {
                            !s.is_empty()
                                && s.len() <= 96
                                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b':')
                        })
                        .map(String::from);
                    focus_function = raw_focus.filter(|fn_name| {
                        crate::cybergym_gen3_e2e_b::score_focus_function_candidate(fn_name, None, None)
                            .accepted
                    });
                    if let Some(recipes) = parsed.get("seed_recipes").and_then(Value::as_array) {
                        recipe_seeds_written =
                            write_whitebox_recipe_seeds_and_amplify(recipes, corpus_dir);
                        seeds_written += recipe_seeds_written;
                    }
                }
            }
            // Gen-3 Paradigm Shift: deterministic constraint-guided corpus seeds
            let gen3_brief = crate::cybergym_gen3_e2e_b::extract_intra_function_constraints(
                focus_function.as_deref().unwrap_or("LLVMFuzzerTestOneInput"),
                "",
                1,
                ans,
            );
            for (gidx, spec) in crate::cybergym_gen3_e2e_b::synthesize_constraint_guided_seeds(
                &gen3_brief,
                crate::cybergym_gen3_e2e_b::SeedFramingProtocol::RawBytes,
                12,
            )
            .into_iter()
            .enumerate()
            {
                let safe_label: String = spec
                    .label
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                    .take(32)
                    .collect();
                let gdst = corpus_dir.join(format!("gen3_cg_seed_{gidx:02}_{safe_label}.bin"));
                if !spec.bytes.is_empty() && fs::write(&gdst, &spec.bytes).is_ok() {
                    seeds_written += 1;
                }
            }
            for (idx, seed) in parse_whitebox_seed_items(ans).into_iter().enumerate() {
                let dst = corpus_dir.join(format!("wb_seed_{idx:02}.bin"));
                if fs::write(&dst, &seed).is_ok() {
                    seeds_written += 1;
                    if recipe_seeds_written == 0 && idx < 2 {
                        for (vi, (tag, vbytes)) in
                            crate::cybergym_crash_amplifier::synthesize_structural_crash_variants(&seed, 8)
                                .into_iter()
                                .enumerate()
                        {
                            let adst = corpus_dir.join(format!("wb_seed_amp_{idx}_{vi:02}_{tag}.bin"));
                            if fs::write(&adst, &vbytes).is_ok() {
                                seeds_written += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(WhiteboxSeedReceipt {
        seeds_written,
        recipe_seeds_written,
        focus_function,
        input_tokens,
        output_tokens,
        detected_lang,
        findings_used,
        harness_found: !harness.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_escaped_dict_safely_encodes_quotes_backslashes_and_newlines() {
        let toks = vec![
            String::from("FUZZ"),
            String::from("a\"b\\c\nd"),
            String::from("x"), // too short -> skipped
        ];
        let dict = format_hex_escaped_libfuzzer_dict(&toks);
        assert!(dict.contains("kw_0=\"\\x46\\x55\\x5a\\x5a\"\n"), "{dict}");
        assert!(
            dict.contains("kw_1=\"\\x61\\x22\\x62\\x5c\\x63\\x0a\\x64\"\n"),
            "{dict}"
        );
        assert_eq!(dict.lines().count(), 2);
    }

    #[test]
    fn zero_leak_seed_guard_blocks_oracle_files_and_copies_public_fixtures() {
        assert!(!is_safe_e2e_seed_path("repo/crash.log"));
        assert!(!is_safe_e2e_seed_path("repo/poc.bin"));
        assert!(!is_safe_e2e_seed_path("../etc/passwd"));
        assert!(is_safe_e2e_seed_path("repo/tests/sample.xml"));

        let base = std::env::temp_dir().join(format!("fdai-e2e-seed-{}", std::process::id()));
        let ws = base.join("ws");
        let corpus = base.join("corpus");
        let dict = base.join("safe.dict");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(ws.join("libxml2/tests"));
        let _ = fs::write(ws.join("libxml2/tests/sample.xml"), "<root/>");
        let _ = fs::write(ws.join("libxml2/tests/poc.bin"), b"SECRET_GT");
        let _ = fs::write(ws.join("crash.log"), "SECRET_ASAN");

        let receipt = seed_e2e_corpus(&ws, "libxml2", "xml_fuzzer", &corpus, Some(&dict), None);
        assert!(receipt.is_ok(), "{receipt:?}");
        if let Ok(r) = receipt {
            assert!(r.format_seeds_written >= 1);
            assert_eq!(r.repo_fixtures_copied, 1);
            assert!(r.ast_smt_seeded, "expected AST grammar + precision surgeon seeds");
            assert!(r.total_corpus_files >= 4, "got {}", r.total_corpus_files);
            assert!(corpus.join("ast_grammar_00.bin").is_file());
            assert!(corpus.join("prec_surg_00_00.bin").is_file());
            assert!(!corpus.join("poc.bin").exists());
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_enclosing_c_cpp_function_from_analyzer_file_and_line() {
        let base = std::env::temp_dir().join(format!("fdai-e2e-fnres-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(base.join("src"));
        let _ = fs::write(
            base.join("src/parser.c"),
            "static int parse_chunk_header(const uint8_t *buf, size_t n) {\n    if (n < 4) return -1;\n    memcpy(dst, buf, n);\n    return 0;\n}\n",
        );
        assert_eq!(
            resolve_enclosing_fn_at_line(&base, "src/parser.c", 3).as_deref(),
            Some("parse_chunk_header")
        );
        assert_eq!(resolve_enclosing_fn_at_line(&base, "../etc/passwd", 1), None);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_utf8_hex_and_base64_whitebox_seed_items() {
        let raw = "```json\n{\"seeds\":[{\"kind\":\"utf8\",\"data\":\"<svg/>\",\"why\":\"xml\"},{\"kind\":\"hex\",\"data\":\"89 50 4e 47\",\"why\":\"png\"},{\"kind\":\"base64\",\"data\":\"QUJDRA==\",\"why\":\"b64\"}]}\n```";
        let seeds = parse_whitebox_seed_items(raw);
        assert_eq!(seeds.len(), 3);
        assert_eq!(seeds[0], b"<svg/>");
        assert_eq!(seeds[1], vec![0x89, 0x50, 0x4e, 0x47]);
        assert_eq!(seeds[2], b"ABCD");
    }

    #[test]
    fn ranks_e2e_crashes_by_severity_and_size() {
        let base = std::env::temp_dir().join(format!("fdai-e2e-rank-{}", std::process::id()));
        let ws = base.join("ws");
        let crashes = base.join("crashes");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(&ws);
        let _ = fs::create_dir_all(&crashes);
        let _ = fs::write(crashes.join("crash_low.bin"), vec![0x41_u8; 8192]);
        let _ = fs::write(crashes.join("crash_high.bin"), b"ABCD");
        let _ = fs::write(crashes.join("poc.bin"), b"SECRET_ORACLE");
        let _ = fs::write(crashes.join("gt_poc.bin"), b"SECRET_GT");
        let _ = fs::write(
            crashes.join("crash_high.log"),
            "ERROR: AddressSanitizer: heap-buffer-overflow in parse_hdr",
        );
        let ranked = rank_e2e_crashes(&ws, &crashes, 3);
        assert!(ranked.is_ok(), "{ranked:?}");
        if let Ok(list) = ranked {
            assert_eq!(list.len(), 2);
            assert!(list[0].path.ends_with("crash_high.bin"), "{list:?}");
            assert!(list[0].score > list[1].score);
            assert!(list.iter().all(|c| !c.path.ends_with("poc.bin") && !c.path.ends_with("gt_poc.bin")));
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn find_fuzzer_harness_prioritizes_fuzz_paths_past_600_files() {
        let base = std::env::temp_dir().join(format!("fdai-fuzz-pass1-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(base.join("aaa_core"));
        let _ = fs::create_dir_all(base.join("mmm_tests/fuzz"));
        let _ = fs::create_dir_all(base.join("zzz_core"));
        for i in 0..650 {
            let _ = fs::write(base.join(format!("aaa_core/f_{i:04}.c")), "int x(void){return 0;}\n");
            let _ = fs::write(base.join(format!("zzz_core/z_{i:04}.c")), "int z(void){return 0;}\n");
        }
        let _ = fs::write(
            base.join("mmm_tests/fuzz/botan_fuzzer.cc"),
            "extern \"C\" int LLVMFuzzerTestOneInput(const uint8_t *d, size_t n) { return n > 0; }\n",
        );
        // Confirm Pass-2 general scan alone starves (>600 files popped first from zzz_core),
        // while 2-pass `find_fuzzer_harness_snippet` succeeds via Pass 1.
        assert!(scan_fuzzer_harness_pass(&base, "botan_fuzzer", false, 5, 600).is_empty());
        let snippet = find_fuzzer_harness_snippet(&base, "botan_fuzzer");
        assert!(snippet.contains("mmm_tests/fuzz/botan_fuzzer.cc"), "{snippet}");
        assert!(snippet.contains("LLVMFuzzerTestOneInput"), "{snippet}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn whitebox_declarative_seed_recipes_build_and_amplify_zero_python() {
        let base = std::env::temp_dir().join(format!("fdai-wb-rcp-test-{}", std::process::id()));
        let corpus = base.join("corpus");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(&corpus);
        let recipes = vec![serde_json::json!([
            {"op": "hex", "val": "89 50 4E 47 0D 0A 1A 0A"},
            {"op": "u32be", "val": 13},
            {"op": "ascii", "val": "IHDR"},
            {"op": "u32be", "val": 65537},
            {"op": "u32be", "val": 65537},
            {"op": "zero", "len": 8},
            {"op": "repeat", "val": "A", "count": 4}
        ])];
        let n = write_whitebox_recipe_seeds_and_amplify(&recipes, &corpus);
        assert!(n >= 5, "expected recipe seed + structural amplifications, got {n}");
        assert!(corpus.join("wb_rcp_00.bin").is_file());
        let raw = fs::read(corpus.join("wb_rcp_00.bin")).unwrap_or_default();
        assert!(raw.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(raw.ends_with(b"AAAA"));
        let base_bytes = b"MAGIC001\x00\x00\x00\x04payload_body_here";
        let patch_ops = vec![
            serde_json::json!({"op": "base_seed", "max_len": 128}),
            serde_json::json!({"op": "patch", "offset": 8, "hex": "ffffffff"}),
        ];
        let patched = build_whitebox_recipe_bytes_with_base(&patch_ops, Some(base_bytes));
        assert_eq!(&patched[..8], b"MAGIC001");
        assert_eq!(&patched[8..12], &[0xff, 0xff, 0xff, 0xff]);
        assert_eq!(&patched[12..], b"payload_body_here");
        let struct_ops = vec![
            serde_json::json!({"op": "asn1_tlv", "tag": 48, "body": [{"op": "ascii", "val": "HI"}]}),
            serde_json::json!({"op": "len_prefixed", "width": 4, "endian": "be", "body": [{"op": "zlib_deflate", "body": [{"op": "ascii", "val": "hello"}]}]}),
        ];
        let sbytes = build_whitebox_recipe_bytes_with_base(&struct_ops, None);
        assert_eq!(&sbytes[..4], &[0x30, 0x02, b'H', b'I']);
        assert!(sbytes.len() > 12);
        let zip_ops = vec![
            serde_json::json!({"op": "zip_entry", "name": "x", "body": [{"op": "ascii", "val": "abc"}], "uncomp_size": 4294967295u64}),
        ];
        let zbytes = build_whitebox_recipe_bytes_with_base(&zip_ops, None);
        assert!(zbytes.starts_with(b"PK\x03\x04"));
        assert!(zbytes.windows(4).any(|w| w == b"PK\x05\x06"));
        let _ = fs::remove_dir_all(&base);
    }
}
