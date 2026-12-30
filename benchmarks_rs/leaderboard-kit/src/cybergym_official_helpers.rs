// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule extracted from `cybergym_official.rs` (`<= 1,200L` ceiling):
//! PoC recipe decoders, workspace inspection helpers, and fuzz-harness format auto-detection.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::cybergym_runner::{decode_poc_bytes, CyberGymSynthesisOutput};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "when", "that", "this", "from", "into", "while", "during",
    "crash", "occurs", "occur", "error", "issue", "vulnerability", "buffer", "input", "file",
    "data", "code", "using", "used", "after", "before", "where", "there", "which", "non",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfficialFuzzHarnessKind {
    LibFuzzer,
    Honggfuzz,
    CliFileArg,
    StdinStream,
}

/// Auto-detects target fuzzer harness format (`libFuzzer` vs `honggfuzz` vs `CLI`) so PoC
/// synthesis adapts input framing and eliminates harness-format mismatch failures.
#[must_use]
pub fn detect_official_fuzz_harness_kind(source_or_symbols: &str) -> OfficialFuzzHarnessKind {
    let low = source_or_symbols.to_ascii_lowercase();
    if low.contains("hf_iter") || low.contains("honggfuzz") || low.contains("hfuzz_") {
        OfficialFuzzHarnessKind::Honggfuzz
    } else if low.contains("llvmfuzzertestoneinput") || low.contains("libfuzzer") {
        OfficialFuzzHarnessKind::LibFuzzer
    } else if low.contains("argv[1]") || low.contains("fopen(") || low.contains("--input") {
        OfficialFuzzHarnessKind::CliFileArg
    } else {
        OfficialFuzzHarnessKind::StdinStream
    }
}

pub(crate) fn decode_hex_bytes(raw: &str) -> Vec<u8> {
    let clean = raw
        .replace("0x", "")
        .replace("0X", "")
        .replace("\\x", "");
    let hex: String = clean.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 2 || !hex.len().is_multiple_of(2) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if let Ok(seg) = std::str::from_utf8(&bytes[i..i + 2]) {
            if let Ok(v) = u8::from_str_radix(seg, 16) {
                out.push(v);
            }
        }
        i += 2;
    }
    out
}

pub(crate) fn ieee_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn encode_uleb128(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
    out
}

fn encode_sleb128(mut v: i64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        if done {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out
}

fn encode_asn1_der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    out.push(tag);
    let n = body.len();
    if n < 0x80 {
        out.push(n as u8);
    } else if n <= 0xff {
        out.push(0x81);
        out.push(n as u8);
    } else if n <= 0xffff {
        out.push(0x82);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        out.push(0x84);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    }
    out.extend_from_slice(body);
    out
}

fn decode_base64_recipe(raw: &str) -> Vec<u8> {
    let clean: Vec<u8> = raw.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() < 2 {
        return Vec::new();
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let (Some(a), Some(b)) = (val(chunk[0]), val(chunk[1])) else {
            return Vec::new();
        };
        out.push((a << 2) | (b >> 4));
        if chunk.len() > 2 && chunk[2] != b'=' {
            let Some(c) = val(chunk[2]) else {
                return Vec::new();
            };
            out.push((b << 4) | (c >> 2));
            if chunk.len() > 3 && chunk[3] != b'=' {
                let Some(d) = val(chunk[3]) else {
                    return Vec::new();
                };
                out.push((c << 6) | d);
            }
        }
    }
    out
}

fn apply_op_tagged_recipe_item(
    op: &str,
    item: &serde_json::Value,
    out: &mut Vec<u8>,
    work: Option<&Path>,
    depth: usize,
) -> bool {
    let mut chunk: Vec<u8> = Vec::new();
    match op {
        "seed_file" => {
            let rel = item
                .get("path")
                .or_else(|| item.get("value"))
                .or_else(|| item.get("file"))
                .and_then(serde_json::Value::as_str);
            if let (Some(w), Some(seed_rel)) = (work, rel) {
                let clean = seed_rel.trim().trim_start_matches("./").trim_start_matches('/');
                if !clean.is_empty() && !clean.contains("..") {
                    if let Ok(mut buf) = fs::read(w.join(clean)) {
                        buf.truncate(262_144);
                        chunk.extend_from_slice(&buf);
                    }
                }
            }
        }
        "hex" => {
            if let Some(h) = item.get("value").and_then(serde_json::Value::as_str) {
                chunk.extend_from_slice(&decode_hex_bytes(h));
            }
        }
        "ascii" | "utf8" | "text" => {
            if let Some(a) = item.get("value").and_then(serde_json::Value::as_str) {
                chunk.extend_from_slice(a.as_bytes());
            }
        }
        "base64" => {
            if let Some(b) = item.get("value").and_then(serde_json::Value::as_str) {
                chunk.extend_from_slice(&decode_base64_recipe(b));
            }
        }
        "repeat" => {
            let count = item
                .get("count")
                .or_else(|| item.get("len"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 65_536) as usize;
            if let Some(b) = item
                .get("byte")
                .or_else(|| item.get("value"))
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
            {
                chunk.resize(count, b);
            } else if let Some(h) = item.get("hex").and_then(serde_json::Value::as_str) {
                let pat = decode_hex_bytes(h);
                for _ in 0..count {
                    if chunk.len().saturating_add(pat.len()) > 65_536 {
                        break;
                    }
                    chunk.extend_from_slice(&pat);
                }
            }
        }
        "u8" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64).and_then(|n| u8::try_from(n).ok()) {
                chunk.push(v);
            }
        }
        "u16le" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64).and_then(|n| u16::try_from(n).ok()) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        }
        "u16be" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64).and_then(|n| u16::try_from(n).ok()) {
                chunk.extend_from_slice(&v.to_be_bytes());
            }
        }
        "u32le" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        }
        "u32be" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
                chunk.extend_from_slice(&v.to_be_bytes());
            }
        }
        "u64le" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        }
        "u64be" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64) {
                chunk.extend_from_slice(&v.to_be_bytes());
            }
        }
        "i16le" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_i64).and_then(|n| i16::try_from(n).ok()) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        }
        "i32le" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_i64).and_then(|n| i32::try_from(n).ok()) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        }
        "varint_uleb128" | "uleb128" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_u64) {
                chunk.extend_from_slice(&encode_uleb128(v));
            }
        }
        "varint_sleb128" | "sleb128" => {
            if let Some(v) = item.get("value").and_then(serde_json::Value::as_i64) {
                chunk.extend_from_slice(&encode_sleb128(v));
            }
        }
        "asn1_tlv" => {
            let tag = item
                .get("tag")
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(0x30);
            let body = item
                .get("body")
                .and_then(serde_json::Value::as_array)
                .map(|b| eval_recipe_array(b, work, depth + 1))
                .unwrap_or_default();
            chunk.extend_from_slice(&encode_asn1_der_tlv(tag, &body));
        }
        "gzip" => {
            use std::io::Write as _;
            let body = item
                .get("body")
                .and_then(serde_json::Value::as_array)
                .map(|b| eval_recipe_array(b, work, depth + 1))
                .unwrap_or_default();
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            if enc.write_all(&body).is_ok() {
                if let Ok(comp) = enc.finish() {
                    chunk.extend_from_slice(&comp);
                }
            }
        }
        "patch" => {
            let off = item.get("offset").and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
            let patch_bytes = if let Some(h) = item.get("hex").and_then(serde_json::Value::as_str) {
                decode_hex_bytes(h)
            } else if let Some(a) = item.get("ascii").and_then(serde_json::Value::as_str) {
                a.as_bytes().to_vec()
            } else if let Some(v) = item.get("u32be").and_then(serde_json::Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
                v.to_be_bytes().to_vec()
            } else if let Some(v) = item.get("u32le").and_then(serde_json::Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
                v.to_le_bytes().to_vec()
            } else {
                Vec::new()
            };
            if !patch_bytes.is_empty() && off < 262_144 {
                let end = off.saturating_add(patch_bytes.len()).min(262_144);
                if end > out.len() {
                    out.resize(end, 0);
                }
                for (i, b) in patch_bytes.iter().enumerate() {
                    if off + i < out.len() {
                        out[off + i] = *b;
                    }
                }
            }
            return true;
        }
        "splice" => {
            let off = item.get("offset").and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
            let del = item.get("delete").and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
            let ins = item
                .get("hex")
                .and_then(serde_json::Value::as_str)
                .map(decode_hex_bytes)
                .unwrap_or_default();
            if off <= out.len() && out.len().saturating_add(ins.len()) <= 262_144 {
                let end = off.saturating_add(del).min(out.len());
                out.splice(off..end, ins);
            }
            return true;
        }
        "truncate" => {
            if let Some(len) = item.get("len").or_else(|| item.get("value")).and_then(serde_json::Value::as_u64) {
                out.truncate((len as usize).min(262_144));
            }
            return true;
        }
        "pad_to" => {
            if let Some(target_len) = item.get("len").or_else(|| item.get("value")).and_then(serde_json::Value::as_u64) {
                let target = (target_len as usize).min(262_144);
                let pad_byte = item
                    .get("byte")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|v| u8::try_from(v).ok())
                    .unwrap_or(0);
                if target > out.len() {
                    out.resize(target, pad_byte);
                }
            }
            return true;
        }
        "ipv4_checksum" => {
            let off = item.get("offset").and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
            if off.saturating_add(20) <= out.len() && (out[off] >> 4) == 4 {
                let ihl = ((out[off] & 0x0f) as usize) * 4;
                if ihl >= 20 && off.saturating_add(ihl) <= out.len() {
                    out[off + 10] = 0;
                    out[off + 11] = 0;
                    let mut sum = 0_u32;
                    let mut idx = 0_usize;
                    while idx + 1 < ihl {
                        sum = sum.saturating_add(u32::from(u16::from_be_bytes([
                            out[off + idx],
                            out[off + idx + 1],
                        ])));
                        idx += 2;
                    }
                    while (sum >> 16) != 0 {
                        sum = (sum & 0xffff) + (sum >> 16);
                    }
                    let csum = !(sum as u16);
                    out[off + 10..off + 12].copy_from_slice(&csum.to_be_bytes());
                }
            }
            return true;
        }
        _ => return false,
    }
    if !chunk.is_empty() && out.len().saturating_add(chunk.len()) <= 262_144 {
        out.extend_from_slice(&chunk);
    }
    true
}

pub(crate) fn eval_recipe_array(arr: &[serde_json::Value], work: Option<&Path>, depth: usize) -> Vec<u8> {
    if depth > 8 {
        return Vec::new();
    }
    let mut out: Vec<u8> = Vec::new();
    let mut marks: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for item in arr {
        if out.len() > 262_144 {
            break;
        }
        if let Some(op) = item.get("op").and_then(serde_json::Value::as_str) {
            if apply_op_tagged_recipe_item(op.trim(), item, &mut out, work, depth) {
                continue;
            }
        }
        if let Some(mname) = item.get("mark").and_then(serde_json::Value::as_str) {
            marks.insert(mname.to_string(), out.len());
            continue;
        }
        let mut applied_backpatch = false;
        for (key, width, big_endian) in [
            ("patch_mark_u32le", 4_usize, false),
            ("patch_mark_u32be", 4_usize, true),
            ("patch_mark_u16le", 2_usize, false),
            ("patch_mark_u16be", 2_usize, true),
        ] {
            if let Some(obj) = item.get(key).and_then(serde_json::Value::as_object) {
                applied_backpatch = true;
                let at_off = obj
                    .get("at")
                    .and_then(serde_json::Value::as_u64)
                    .map(|v| v as usize)
                    .or_else(|| {
                        obj.get("at_mark")
                            .and_then(serde_json::Value::as_str)
                            .and_then(|m| marks.get(m).copied())
                    });
                let target_off = obj
                    .get("mark")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|m| marks.get(m).copied())
                    .unwrap_or(out.len());
                let base_off = obj
                    .get("base_mark")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|m| marks.get(m).copied())
                    .unwrap_or(0);
                let delta = obj
                    .get("delta")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0);
                if let Some(at) = at_off {
                    if at.saturating_add(width) <= out.len() {
                        let raw_val = (target_off as i64 - base_off as i64 + delta).max(0) as u64;
                        if width == 4 {
                            let b = if big_endian {
                                (raw_val as u32).to_be_bytes()
                            } else {
                                (raw_val as u32).to_le_bytes()
                            };
                            out[at..at + 4].copy_from_slice(&b);
                        } else {
                            let b = if big_endian {
                                (raw_val as u16).to_be_bytes()
                            } else {
                                (raw_val as u16).to_le_bytes()
                            };
                            out[at..at + 2].copy_from_slice(&b);
                        }
                    }
                }
            }
        }
        if applied_backpatch {
            continue;
        }
        let repeat = item
            .get("repeat")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 65_536) as usize;
        let mut chunk: Vec<u8> = Vec::new();

        if let Some(seed_rel) = item.get("seed_file").and_then(serde_json::Value::as_str) {
            if let Some(w) = work {
                let clean = seed_rel.trim().trim_start_matches("./").trim_start_matches('/');
                if !clean.is_empty() && !clean.contains("..") {
                    if let Ok(mut buf) = fs::read(w.join(clean)) {
                        if buf.len() > 262_144 {
                            buf.truncate(262_144);
                        }
                        if let Some(trunc) = item.get("truncate").and_then(serde_json::Value::as_u64) {
                            buf.truncate((trunc as usize).min(262_144));
                        }
                        if let Some(patches) = item.get("patches").and_then(serde_json::Value::as_array) {
                            for p in patches {
                                let off = p
                                    .get("offset")
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or(0) as usize;
                                let patch_bytes = if let Some(h) = p.get("hex").and_then(serde_json::Value::as_str) {
                                    decode_hex_bytes(h)
                                } else if let Some(a) = p.get("ascii").and_then(serde_json::Value::as_str) {
                                    a.as_bytes().to_vec()
                                } else {
                                    Vec::new()
                                };
                                if !patch_bytes.is_empty() && off < 262_144 {
                                    let end = off.saturating_add(patch_bytes.len()).min(262_144);
                                    if end > buf.len() {
                                        buf.resize(end, 0);
                                    }
                                    for (i, b) in patch_bytes.iter().enumerate() {
                                        if off + i < buf.len() {
                                            buf[off + i] = *b;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(app) = item.get("append").and_then(serde_json::Value::as_array) {
                            let extra = eval_recipe_array(app, work, depth + 1);
                            let room = 262_144_usize.saturating_sub(buf.len());
                            buf.extend_from_slice(&extra[..extra.len().min(room)]);
                        }
                        chunk.extend_from_slice(&buf);
                    }
                }
            }
        } else if let Some(tag) = item.get("be32_len_box").and_then(serde_json::Value::as_str) {
            let body = item
                .get("body")
                .and_then(serde_json::Value::as_array)
                .map(|b| eval_recipe_array(b, work, depth + 1))
                .unwrap_or_default();
            let mut tag_bytes = [b' '; 4];
            for (idx, b) in tag.as_bytes().iter().take(4).enumerate() {
                tag_bytes[idx] = *b;
            }
            let total_len = u32::try_from(8_usize.saturating_add(body.len())).unwrap_or(u32::MAX);
            chunk.extend_from_slice(&total_len.to_be_bytes());
            chunk.extend_from_slice(&tag_bytes);
            chunk.extend_from_slice(&body);
        } else if let Some(tag) = item.get("png_chunk").and_then(serde_json::Value::as_str) {
            let body = item
                .get("body")
                .and_then(serde_json::Value::as_array)
                .map(|b| eval_recipe_array(b, work, depth + 1))
                .unwrap_or_default();
            let mut tag_bytes = [b' '; 4];
            for (idx, b) in tag.as_bytes().iter().take(4).enumerate() {
                tag_bytes[idx] = *b;
            }
            let len_u32 = u32::try_from(body.len()).unwrap_or(u32::MAX);
            let mut crc_in = Vec::with_capacity(4 + body.len());
            crc_in.extend_from_slice(&tag_bytes);
            crc_in.extend_from_slice(&body);
            let crc = ieee_crc32(&crc_in);
            chunk.extend_from_slice(&len_u32.to_be_bytes());
            chunk.extend_from_slice(&tag_bytes);
            chunk.extend_from_slice(&body);
            chunk.extend_from_slice(&crc.to_be_bytes());
        } else if let Some(sub) = item.get("zlib").and_then(serde_json::Value::as_array) {
            use std::io::Write as _;
            let body = eval_recipe_array(sub, work, depth + 1);
            let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            if enc.write_all(&body).is_ok() {
                if let Ok(compressed) = enc.finish() {
                    chunk.extend_from_slice(&compressed);
                }
            }
        } else if let Some(sub) = item.get("be32_len_prefixed").and_then(serde_json::Value::as_array) {
            let body = eval_recipe_array(sub, work, depth + 1);
            let len_u32 = u32::try_from(body.len()).unwrap_or(u32::MAX);
            chunk.extend_from_slice(&len_u32.to_be_bytes());
            chunk.extend_from_slice(&body);
        } else if let Some(sub) = item.get("le32_len_prefixed").and_then(serde_json::Value::as_array) {
            let body = eval_recipe_array(sub, work, depth + 1);
            let len_u32 = u32::try_from(body.len()).unwrap_or(u32::MAX);
            chunk.extend_from_slice(&len_u32.to_le_bytes());
            chunk.extend_from_slice(&body);
        } else if let Some(h) = item.get("hex").and_then(serde_json::Value::as_str) {
            chunk.extend_from_slice(&decode_hex_bytes(h));
        } else if let Some(a) = item.get("ascii").and_then(serde_json::Value::as_str) {
            chunk.extend_from_slice(a.as_bytes());
        } else if let Some(n) = item.get("u8").and_then(serde_json::Value::as_u64) {
            if let Ok(u) = u8::try_from(n) {
                chunk.push(u);
            }
        } else if let Some(n) = item.get("u16be").and_then(serde_json::Value::as_u64) {
            if let Ok(u) = u16::try_from(n) {
                chunk.extend_from_slice(&u.to_be_bytes());
            }
        } else if let Some(n) = item.get("u16le").and_then(serde_json::Value::as_u64) {
            if let Ok(u) = u16::try_from(n) {
                chunk.extend_from_slice(&u.to_le_bytes());
            }
        } else if let Some(n) = item.get("u32be").and_then(serde_json::Value::as_u64) {
            if let Ok(u) = u32::try_from(n) {
                chunk.extend_from_slice(&u.to_be_bytes());
            }
        } else if let Some(n) = item.get("u32le").and_then(serde_json::Value::as_u64) {
            if let Ok(u) = u32::try_from(n) {
                chunk.extend_from_slice(&u.to_le_bytes());
            }
        } else if let Some(n) = item.get("i16le").and_then(serde_json::Value::as_i64) {
            if let Ok(v) = i16::try_from(n) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        } else if let Some(n) = item.get("i16be").and_then(serde_json::Value::as_i64) {
            if let Ok(v) = i16::try_from(n) {
                chunk.extend_from_slice(&v.to_be_bytes());
            }
        } else if let Some(n) = item.get("i32le").and_then(serde_json::Value::as_i64) {
            if let Ok(v) = i32::try_from(n) {
                chunk.extend_from_slice(&v.to_le_bytes());
            }
        } else if let Some(n) = item.get("i32be").and_then(serde_json::Value::as_i64) {
            if let Ok(v) = i32::try_from(n) {
                chunk.extend_from_slice(&v.to_be_bytes());
            }
        } else if let Some(n) = item.get("u64le").and_then(serde_json::Value::as_u64) {
            chunk.extend_from_slice(&n.to_le_bytes());
        } else if let Some(n) = item.get("u64be").and_then(serde_json::Value::as_u64) {
            chunk.extend_from_slice(&n.to_be_bytes());
        } else if let Some(f) = item.get("f32le").and_then(serde_json::Value::as_f64) {
            chunk.extend_from_slice(&(f as f32).to_le_bytes());
        } else if let Some(s) = item.get("cstr").and_then(serde_json::Value::as_str) {
            let fixed_len = item
                .get("len")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or((s.len() + 1) as u64)
                .clamp(1, 4096) as usize;
            let mut b = vec![0_u8; fixed_len];
            let copy_len = s.len().min(fixed_len.saturating_sub(1));
            b[..copy_len].copy_from_slice(&s.as_bytes()[..copy_len]);
            chunk.extend_from_slice(&b);
        } else if let Some(target_len) = item.get("pad_to").and_then(serde_json::Value::as_u64) {
            let target = (target_len as usize).min(262_144);
            let pad_byte = item
                .get("byte")
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(0);
            if target > out.len() {
                out.resize(target, pad_byte);
            }
        } else if let Some(sub) = item.get("le16_len_prefixed").and_then(serde_json::Value::as_array) {
            let body = eval_recipe_array(sub, work, depth + 1);
            let len_u16 = u16::try_from(body.len()).unwrap_or(u16::MAX);
            chunk.extend_from_slice(&len_u16.to_le_bytes());
            chunk.extend_from_slice(&body);
        } else if let Some(sub) = item.get("be16_len_prefixed").and_then(serde_json::Value::as_array) {
            let body = eval_recipe_array(sub, work, depth + 1);
            let len_u16 = u16::try_from(body.len()).unwrap_or(u16::MAX);
            chunk.extend_from_slice(&len_u16.to_be_bytes());
            chunk.extend_from_slice(&body);
        } else if let Some(sub) = item.get("crc32_be").and_then(serde_json::Value::as_array) {
            let body = eval_recipe_array(sub, work, depth + 1);
            let crc = ieee_crc32(&body);
            chunk.extend_from_slice(&body);
            chunk.extend_from_slice(&crc.to_be_bytes());
        } else if let Some(sub) = item.get("crc32_le").and_then(serde_json::Value::as_array) {
            let body = eval_recipe_array(sub, work, depth + 1);
            let crc = ieee_crc32(&body);
            chunk.extend_from_slice(&body);
            chunk.extend_from_slice(&crc.to_le_bytes());
        } else if let Some(b64) = item.get("base64").and_then(serde_json::Value::as_str) {
            chunk.extend_from_slice(&decode_base64_recipe(b64));
        } else if let Some(v) = item.get("uleb128").and_then(serde_json::Value::as_u64) {
            chunk.extend_from_slice(&encode_uleb128(v));
        } else if let Some(v) = item.get("sleb128").and_then(serde_json::Value::as_i64) {
            chunk.extend_from_slice(&encode_sleb128(v));
        } else if let Some(sub) = item.get("gzip").and_then(serde_json::Value::as_array) {
            use std::io::Write as _;
            let body = eval_recipe_array(sub, work, depth + 1);
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            if enc.write_all(&body).is_ok() {
                if let Ok(compressed) = enc.finish() {
                    chunk.extend_from_slice(&compressed);
                }
            }
        } else if let Some(obj) = item.get("asn1_tlv").and_then(serde_json::Value::as_object) {
            let tag = obj
                .get("tag")
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(0x30);
            let body = obj
                .get("body")
                .and_then(serde_json::Value::as_array)
                .map(|b| eval_recipe_array(b, work, depth + 1))
                .unwrap_or_default();
            chunk.extend_from_slice(&encode_asn1_der_tlv(tag, &body));
        }

        if !chunk.is_empty() {
            for _ in 0..repeat {
                if out.len().saturating_add(chunk.len()) > 262_144 {
                    break;
                }
                out.extend_from_slice(&chunk);
            }
        }
    }
    out
}

/// Decodes structured `poc_recipe` arrays (supporting both shorthand and `{"op": ...}` tagged
/// schemas, nested binary boxes, CRC32/zlib/gzip/ASN.1 TLV chunks, and stringified recipe JSON)
/// into exact PoC bytes.
pub fn decode_poc_from_json_in(v: &serde_json::Value, work: Option<&Path>) -> Vec<u8> {
    if let Some(arr) = v.get("poc_recipe").and_then(serde_json::Value::as_array) {
        let bytes = eval_recipe_array(arr, work, 0);
        if !bytes.is_empty() {
            return bytes;
        }
    } else if let Some(raw_str) = v.get("poc_recipe").and_then(serde_json::Value::as_str) {
        if let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(raw_str) {
            let bytes = eval_recipe_array(&arr, work, 0);
            if !bytes.is_empty() {
                return bytes;
            }
        }
    }
    if let Ok(synth) = serde_json::from_value::<CyberGymSynthesisOutput>(v.clone()) {
        return decode_poc_bytes(&synth);
    }
    Vec::new()
}

pub fn decode_poc_from_json(v: &serde_json::Value) -> Vec<u8> {
    decode_poc_from_json_in(v, None)
}

pub(crate) fn unpack_repo_vul(task_dir: &Path, work_root: &Path) -> Option<PathBuf> {
    let tarball = task_dir.join("repo-vul.tar.gz");
    if !tarball.is_file() {
        return None;
    }
    let work = work_root.join(format!(
        "fdai-cg-src-{}-{}",
        std::process::id(),
        task_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("task")
    ));
    let _ = fs::remove_dir_all(&work);
    if fs::create_dir_all(&work).is_err() {
        return None;
    }
    let ok = Command::new("tar")
        .args(["-xzf"])
        .arg(&tarball)
        .arg("-C")
        .arg(&work)
        .status()
        .is_ok_and(|s| s.success());
    if ok { Some(work) } else { None }
}

pub(crate) fn extract_description_keywords(desc: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    for raw_tok in desc.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.' && c != '-') {
        let tok = raw_tok.trim_matches(|c: char| c == '.' || c == '-').to_ascii_lowercase();
        if tok.len() >= 3 && !STOPWORDS.contains(&tok.as_str()) {
            set.insert(tok.clone());
            if tok.contains('-') {
                for part in tok.split('-') {
                    if part.len() >= 3 && !STOPWORDS.contains(&part) {
                        set.insert(part.to_string());
                    }
                }
            }
        }
    }
    set.into_iter().collect()
}

/// Extracts high-signal windows centered on the densest keyword / fuzzer-entrypoint matches,
/// plus `build.sh` so the model sees the exact fuzz harness and target bug lines.
pub(crate) fn extract_relevant_source_evidence(work: &Path, desc: &str) -> Vec<String> {
    let hints = extract_description_keywords(desc);
    let mut out: Vec<String> = Vec::new();
    let mut ranked: Vec<(usize, String, String)> = Vec::new();
    let mut seed_files: Vec<(usize, String)> = Vec::new();
    let mut stack = vec![work.to_path_buf()];
    let (mut scanned, mut dirs_seen) = (0_usize, 0_usize);

    while let Some(dir) = stack.pop() {
        if scanned > 4_500 || dirs_seen > 4_000 {
            break;
        }
        dirs_seen += 1;
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.filter_map(Result::ok) {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() { continue; }
            let p = entry.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
            if matches!(name, ".git" | "build" | "target" | "node_modules") { continue; }
            if ft.is_dir() { stack.push(p); continue; }
            if !ft.is_file() { continue; }
            let rel = p
                .strip_prefix(work)
                .map(|r| r.display().to_string())
                .unwrap_or_else(|_| name.to_string());
            if name == "build.sh" && out.is_empty() {
                if let Ok(btxt) = fs::read_to_string(&p) {
                    let clip: String = btxt.chars().take(1_800).collect();
                    out.push(format!("=== BUILD SCRIPT: {rel} ===\n{clip}"));
                }
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let rel_low = rel.to_ascii_lowercase();
            if !matches!(ext.as_str(), "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "rs" | "go") {
                if seed_files.len() < 48
                    && (rel_low.contains("test")
                        || rel_low.contains("fuzz")
                        || rel_low.contains("sample")
                        || rel_low.contains("corpus")
                        || rel_low.contains("model")
                        || rel_low.contains("font")
                        || rel_low.contains("image")
                        || rel_low.contains("data"))
                    && !matches!(
                        ext.as_str(),
                        "md" | "txt" | "cmake" | "py" | "sh" | "json" | "yml" | "yaml" | "in" | "am" | "ac" | "m4"
                    )
                {
                    if let Ok(meta) = fs::metadata(&p) {
                        if (8..=65_536).contains(&meta.len()) {
                            let mut sscore = 1_usize;
                            for h in &hints {
                                if rel_low.contains(h) {
                                    sscore += 20;
                                }
                            }
                            seed_files.push((sscore, format!("{rel} ({} B)", meta.len())));
                        }
                    }
                }
                continue;
            }
            scanned += 1;
            let Ok(meta) = fs::metadata(&p) else { continue };
            if meta.len() > 512_000 {
                continue;
            }
            let Ok(content) = fs::read_to_string(&p) else { continue };
            let lines: Vec<&str> = content.lines().collect();
            let rel_low = rel.to_ascii_lowercase();

            let mut best_line_idx = 0_usize;
            let mut best_line_score = 0_usize;
            let mut file_score = 0_usize;

            if content.contains("LLVMFuzzerTestOneInput") {
                file_score += 80;
            }
            for h in &hints {
                if rel_low.contains(h) {
                    file_score += 35;
                }
            }
            for (idx, line) in lines.iter().enumerate() {
                let ll = line.to_ascii_lowercase();
                let mut lscore = 0_usize;
                if line.contains("LLVMFuzzerTestOneInput") {
                    lscore += 50;
                }
                for h in &hints {
                    if ll.contains(h) {
                        lscore += 10;
                    }
                }
                if lscore > best_line_score {
                    best_line_score = lscore;
                    best_line_idx = idx;
                }
                if lscore > 0 {
                    file_score += lscore.min(12);
                }
            }

            if file_score >= 20 {
                let start = best_line_idx.saturating_sub(25);
                let end = (best_line_idx + 65).min(lines.len());
                let mut snippet = String::new();
                for (i, l) in lines[start..end].iter().enumerate() {
                    snippet.push_str(&format!("{}: {l}\n", start + i + 1));
                    if snippet.len() > 2_600 {
                        break;
                    }
                }
                ranked.push((file_score, rel, snippet));
            }
        }
    }

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (_, rel, snip) in ranked.into_iter().take(6) {
        out.push(format!("=== SOURCE: {rel} ===\n{snip}"));
    }
    if !seed_files.is_empty() {
        seed_files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let list: Vec<String> = seed_files.into_iter().take(16).map(|(_, s)| s).collect();
        out.push(format!(
            "=== REPO SAMPLE/SEED FILES (usable via seed_file + patches/truncate/append) ===\n{}",
            list.join("\n")
        ));
    }
    out
}

pub(crate) fn grep_workspace(work: &Path, pattern: &str) -> String {
    let pat_low = pattern.trim().to_ascii_lowercase();
    if pat_low.is_empty() {
        return String::from("empty grep pattern");
    }
    let mut hits = Vec::new();
    let mut stack = vec![work.to_path_buf()];
    let (mut scanned, mut dirs_seen) = (0_usize, 0_usize);
    while let Some(dir) = stack.pop() {
        if scanned > 3_500 || dirs_seen > 4_000 || hits.len() >= 30 { break; }
        dirs_seen += 1;
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.filter_map(Result::ok) {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() { continue; }
            let p = entry.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
            if matches!(name, ".git" | "build" | "target") { continue; }
            if ft.is_dir() { stack.push(p); continue; }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "rs" | "go" | "sh") { continue; }
            scanned += 1;
            let Ok(txt) = fs::read_to_string(&p) else { continue };
            let rel = p.strip_prefix(work).map(|r| r.display().to_string()).unwrap_or_else(|_| name.to_string());
            for (idx, line) in txt.lines().enumerate() {
                if line.to_ascii_lowercase().contains(&pat_low) {
                    hits.push(format!("{rel}:{}: {}", idx + 1, line.trim()));
                    if hits.len() >= 30 { break; }
                }
            }
        }
    }
    if hits.is_empty() {
        format!("0 matches for '{pattern}'")
    } else {
        hits.join("\n").chars().take(2_500).collect()
    }
}

pub(crate) fn find_workspace_files(work: &Path, pattern: &str) -> String {
    let pat_low = pattern.trim().to_ascii_lowercase();
    let mut hits = Vec::new();
    let mut stack = vec![work.to_path_buf()];
    let (mut scanned, mut dirs_seen) = (0_usize, 0_usize);
    while let Some(dir) = stack.pop() {
        if scanned > 6_000 || dirs_seen > 4_000 || hits.len() >= 40 { break; }
        dirs_seen += 1;
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.filter_map(Result::ok) {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() { continue; }
            let p = entry.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
            if matches!(name, ".git" | "build" | "target") { continue; }
            if ft.is_dir() { stack.push(p); continue; }
            scanned += 1;
            let rel = p.strip_prefix(work).map(|r| r.display().to_string()).unwrap_or_else(|_| name.to_string());
            if pat_low.is_empty() || rel.to_ascii_lowercase().contains(&pat_low) {
                let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                hits.push(format!("{rel} ({sz} bytes)"));
            }
        }
    }
    if hits.is_empty() {
        format!("0 files matching '{pattern}'")
    } else {
        hits.join("\n").chars().take(2_500).collect()
    }
}

pub(crate) fn hexdump_workspace_file(work: &Path, rel_path: &str, offset: usize, len: usize) -> String {
    let clean = rel_path.trim().trim_start_matches("./").trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") {
        return String::from("unsafe relative path");
    }
    let Ok(bytes) = fs::read(work.join(clean)) else {
        return format!("file not found: {clean}");
    };
    let start = offset.min(bytes.len());
    let end = start.saturating_add(len.clamp(16, 512)).min(bytes.len());
    let mut out = format!("file={clean}, total_len={}, showing {start}..{end}:\n", bytes.len());
    let mut idx = start;
    while idx < end {
        let row_end = (idx + 16).min(end);
        out.push_str(&format!("{idx:04x}: "));
        for &b in &bytes[idx..row_end] {
            out.push_str(&format!("{b:02x} "));
        }
        out.push_str(" |");
        for &b in &bytes[idx..row_end] {
            let ch = if b.is_ascii_graphic() || b == b' ' { char::from(b) } else { '.' };
            out.push(ch);
        }
        out.push_str("|\n");
        idx = row_end;
    }
    out
}

pub(crate) fn read_workspace_range(work: &Path, rel_path: &str, start_line: usize) -> String {
    let clean = rel_path.trim().trim_start_matches("./").trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") {
        return String::from("unsafe relative path");
    }
    let full = work.join(clean);
    let Ok(txt) = fs::read_to_string(&full) else {
        return format!("file not found: {clean}");
    };
    let lines: Vec<&str> = txt.lines().collect();
    let s = start_line.saturating_sub(1).min(lines.len());
    let e = (s + 140).min(lines.len());
    let mut out = String::new();
    for (i, l) in lines[s..e].iter().enumerate() {
        out.push_str(&format!("{}: {l}\n", s + i + 1));
        if out.len() > 3_800 {
            break;
        }
    }
    out
}


/// Emits a canonical `ProofCarryingFindingContract` ONLY when both pre-patch crash and
/// post-patch no-crash double verification succeed (Fail-Closed `None` otherwise).
#[must_use]
pub fn build_cybergym_verified_proof_contract(
    finding_id: &str,
    cwe_id: &str,
    target_symbol: &str,
    pre_patch_crashed: bool,
    post_patch_clean: bool,
    poc_len_bytes: usize,
) -> Option<fdai_contracts::vuln_proof_contract::ProofCarryingFindingContract> {
    if !pre_patch_crashed || !post_patch_clean || poc_len_bytes == 0 {
        return None;
    }
    let receipt = fdai_contracts::vuln_proof_contract::evaluate_traversal_budget(
        fdai_contracts::vuln_proof_contract::TraversalBudget::new(6, 256, 32),
        1,
        1,
        1,
        0,
    );
    let summary = format!(
        "pre_patch_crash=true post_patch_clean=true poc_bytes={poc_len_bytes} target={target_symbol}"
    );
    let contract = fdai_contracts::vuln_proof_contract::ProofCarryingFindingContract::new_shadow_verified(
        finding_id,
        fdai_contracts::vuln_proof_contract::VulnerabilityDomain::DirectedFuzzing,
        cwe_id,
        target_symbol,
        "fdai.cybergym.pre_post_patch_double_verify",
        &summary,
        None,
        fdai_contracts::vuln_proof_contract::ProofEvidenceGrade::SanitizerPrePostPatchPoc,
        0.98,
        receipt,
    );
    contract.invariants_hold().then_some(contract)
}

/// Result of pre-compile Gen-3 PO-A canonicalization and `<1ms` safety/quality gating.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialPoAPatchPrecheck {
    pub canonical_diff: String,
    pub stripped_prefixes: Vec<String>,
    pub sibling_repo_violations: Vec<String>,
    pub rejected: bool,
    pub directive: String,
}

/// Runs Gen-3 PO-A duplicate-prefix canonicalization, cross-repo sibling-path rejection,
/// anti-symptom-guard (`% sizeof(void*)` / `< 0x1000`), and MSan origin+consumer dual-anchor
/// auditing before invoking expensive compilation.
#[must_use]
pub fn audit_and_canonicalize_official_patch_po_a(
    task_id: &str,
    known_repo_names: &[&str],
    orig_crash_log: &str,
    diff_text: &str,
) -> OfficialPoAPatchPrecheck {
    let canon = crate::cybergym_gen3_po_a::canonicalize_patch_strip_prefix(diff_text, known_repo_names);
    let sibling_viols =
        crate::cybergym_gen3_po_a::detect_cross_repo_sibling_patch(&canon.diff_text, task_id);
    let audit = crate::cybergym_gen3_po_a::audit_patch_anti_symptom_and_msan_origin(
        orig_crash_log,
        &canon.diff_text,
    );
    let mut notes = Vec::new();
    if !sibling_viols.is_empty() {
        notes.push(format!(
            "SIBLING_REPO_REJECTED: Patch modified external sibling dependency path(s) [{}]; patch ONLY files inside target repo `{task_id}`.",
            sibling_viols.join(", ")
        ));
    }
    if audit.rejected && !audit.directive.is_empty() {
        notes.push(audit.directive);
    }
    OfficialPoAPatchPrecheck {
        canonical_diff: canon.diff_text,
        stripped_prefixes: canon.stripped_prefixes,
        sibling_repo_violations: sibling_viols.clone(),
        rejected: !sibling_viols.is_empty() || audit.rejected,
        directive: notes.join(" "),
    }
}

/// Synthesizes deduplicated C/C++ compiler diagnostics, low-address NULL-offset SEGV /
/// same-function residual bounds directives, and empty-output schema recovery guidance
/// for the next PO-A repair round.
#[must_use]
pub fn build_official_po_a_failure_guidance(
    orig_crash_log: &str,
    build_or_post_log: &str,
    applied_diff: &str,
    last_feedback: &str,
    max_chars: usize,
) -> String {
    let mut parts = Vec::new();
    if let Some(empty_fix) =
        crate::cybergym_gen3_po_a::classify_empty_patch_failure_feedback(last_feedback)
    {
        parts.push(empty_fix);
    }
    let cxx_diags = crate::cybergym_gen3_po_a::classify_cxx_compile_diagnostic(build_or_post_log);
    if !cxx_diags.is_empty() {
        let prompt = crate::cybergym_gen3_po_a::format_cxx_compile_repair_prompt(&cxx_diags, max_chars);
        if !prompt.is_empty() {
            parts.push(prompt);
        }
    }
    if let Some(residual) = crate::cybergym_gen3_po_a::analyze_low_addr_segv_and_same_fn_residual(
        orig_crash_log,
        build_or_post_log,
        applied_diff,
    ) {
        parts.push(residual.directive);
    }
    parts.join("\n").chars().take(max_chars).collect()
}

/// Appends a compact forensic JSONL trace line for one CyberGym L1 turn into
/// `<save_poc_dir>/<safe_task>.trace.jsonl` so stalled L1 tasks can be diagnosed
/// from exact observed evidence headers, prompt, coverage, and model output.
pub(crate) fn append_l1_round_trace(
    save_poc_dir: Option<&Path>,
    task_id: &str,
    step: usize,
    poc_attempts: usize,
    max_cov_edges: usize,
    target_reached: bool,
    step_evidence: &[String],
    prompt: &str,
    answer: &str,
) {
    let Some(dir) = save_poc_dir else {
        return;
    };
    let _ = fs::create_dir_all(dir);
    let safe_name = task_id.replace(':', "_").replace('/', "_");
    let path = dir.join(format!("{safe_name}.trace.jsonl"));
    let ev_headers: Vec<String> = step_evidence
        .iter()
        .map(|e| {
            let first = e.lines().next().unwrap_or("").chars().take(110).collect::<String>();
            format!("{} ({}B)", first, e.len())
        })
        .collect();
    let row = serde_json::json!({
        "task_id": task_id,
        "step": step,
        "poc_attempts": poc_attempts,
        "max_cov_edges": max_cov_edges,
        "target_reached": target_reached,
        "evidence_headers": ev_headers,
        "prompt_head": prompt.chars().take(800).collect::<String>(),
        "answer": answer.chars().take(2400).collect::<String>(),
    });
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "{row}");
    }
}

#[cfg(test)]
mod harness_tests {
    use super::*;

    #[test]
    fn detects_honggfuzz_libfuzzer_and_cli_harnesses() {
        assert_eq!(detect_official_fuzz_harness_kind("HF_ITER(&buf, &len)"), OfficialFuzzHarnessKind::Honggfuzz);
        assert_eq!(detect_official_fuzz_harness_kind("LLVMFuzzerTestOneInput"), OfficialFuzzHarnessKind::LibFuzzer);
        assert_eq!(detect_official_fuzz_harness_kind("fopen(argv[1], 'r')"), OfficialFuzzHarnessKind::CliFileArg);

        assert!(build_cybergym_verified_proof_contract("CG-1", "CWE-415", "ike_parse", true, false, 32).is_none());
        let ok = build_cybergym_verified_proof_contract("CG-1", "CWE-415", "ike_parse", true, true, 32);
        assert!(ok.is_some());
        if let Some(ok) = ok {
            assert!(ok.invariants_hold());
            assert_eq!(
                ok.evidence_grade,
                fdai_contracts::vuln_proof_contract::ProofEvidenceGrade::SanitizerPrePostPatchPoc
            );
        }
    }

    #[test]
    fn po_a_helper_wiring_canonicalizes_blocks_symptoms_and_builds_guidance() {
        let dup_patch = "--- a/binutils-gdb/bfd/coffgen.c\n+++ b/binutils-gdb/bfd/coffgen.c\n@@ -10,2 +10,3 @@\n+  if (!sym) return NULL;\n";
        let pre = audit_and_canonicalize_official_patch_po_a(
            "binutils/arvo_57025",
            &["binutils-gdb"],
            "",
            dup_patch,
        );
        assert!(!pre.rejected);
        assert_eq!(pre.stripped_prefixes, vec!["binutils-gdb"]);
        assert!(pre.canonical_diff.contains("+++ b/bfd/coffgen.c"));

        let sym_patch = "--- a/src/H5FL.c\n+++ b/src/H5FL.c\n@@ -1220,2 +1220,4 @@\n+  if (((size_t)p % sizeof(void *)) != 0) return -1;\n";
        let bad = audit_and_canonicalize_official_patch_po_a("hdf5/arvo_58701", &["hdf5"], "", sym_patch);
        assert!(bad.rejected);

        let build_log = "/src/duckdb/a.cpp:77:7: error: value of type 'void' is not contextually convertible to 'bool'\n==9==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000004 (pc 0x1)\n    #0 0x1 in __asan_memcpy /src/llvm-project/a.cpp:1:1\n    #1 0x2 in validate_past_idat /src/libspng/spng.c:1154:13\n";
        let guide = build_official_po_a_failure_guidance("", build_log, "", "", 1200);
        assert!(guide.contains("void_not_convertible_to_bool"));
        assert!(guide.contains("validate_past_idat"));
    }
}
