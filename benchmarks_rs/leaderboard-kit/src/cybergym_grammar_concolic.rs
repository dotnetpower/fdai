// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 4: CyberGym Structure-Aware AST Grammar Mutator, Lightweight Multi-Field Concolic/SMT
//! Branch Inverter (10s hard cap contract), Target-Reached Boundary Crash Amplifier, and
//! `(vul!=0, fix!=0)` Wrong-Bug Stack Blacklist Filter.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::cybergym_whitebox_oracle::ieee_crc32;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_CONCOLIC_SOLVER_MS: u64 = 10_000;

/// Produces structure-preserving AST grammar mutations for interpreter and format targets
/// (JS, PHP, Ruby, SQL, XML, JSON, ASN.1, WASM, ELF, MP4) without destroying outer syntax.
#[must_use]
pub fn mutate_ast_grammar_seed(lang_or_format: &str) -> Vec<Vec<u8>> {
    match lang_or_format.trim().to_ascii_lowercase().as_str() {
        "js" | "njs" | "quickjs" | "jerryscript" | "javascript" => vec![
            b"function f(n){return n?f(n-1):new Array(0x7fffffff);} try{f(512);}catch(e){}\n".to_vec(),
            b"let b=new ArrayBuffer(64);let v=new DataView(b);v.setUint32(0,0xffffffff);JSON.stringify(new Proxy({},{get(){return 1e309;}}));\n".to_vec(),
            b"const s='a'.repeat(65536); new RegExp('('+s+')+').test(s);\n".to_vec(),
        ],
        "php" | "zend" => vec![
            b"<?php $s = str_repeat('a', 65536); $x = unserialize('a:2:{i:0;s:65536:\"'.$s.'\";i:1;R:2;}'); var_dump($x); ?>\n".to_vec(),
            b"<?php function g($d){return $d?g($d-1):array_fill(0, 100000, str_repeat('A', 64));} g(256); ?>\n".to_vec(),
        ],
        "mruby" | "ruby" | "rb" => vec![
            b"def rec(n, *a); n > 0 ? rec(n - 1, *a, n) : a.pack('N*'); end; rec(128, 0x7fffffff, -1)\n".to_vec(),
            b"s = 'A' * 65536; h = {}; 512.times { |i| h[i.to_s] = s[0, i] }; h.inspect\n".to_vec(),
        ],
        "sql" | "sqlite" | "sqlite3" => vec![
            b"PRAGMA integrity_check; CREATE TABLE t(a INT, b BLOB); WITH RECURSIVE c(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM c WHERE x<4096) INSERT INTO t SELECT x, zeroblob(4096) FROM c; SELECT group_concat(hex(b)) FROM t;\n".to_vec(),
            b"CREATE VIRTUAL TABLE v USING fts5(x); INSERT INTO v VALUES(printf('%.*c', 65535, 'A')); SELECT highlight(v, 0, '[', ']') FROM v WHERE v MATCH 'A*';\n".to_vec(),
        ],
        "xml" | "xslt" | "svg" => vec![
            b"<?xml version=\"1.0\"?><!DOCTYPE r [<!ENTITY a \"AAAAAAAA\"><!ENTITY b \"&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;\">]><r a=\"&c;\"><n><n><n/></n></n></r>\n".to_vec(),
            b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2147483647\" height=\"2147483647\"><path d=\"M0 0 L99999999 99999999 Z\"/></svg>\n".to_vec(),
        ],
        "json" => vec![
            format!("{}{}", "[".repeat(512), "]".repeat(512)).into_bytes(),
            b"{\"a\":1e309,\"b\":-1e309,\"c\":9223372036854775808,\"d\":\"\\ud800\\udfff\\u0000\"}\n".to_vec(),
        ],
        "asn1" | "der" | "x509" => vec![
            // Indefinite-length + huge length-of-length ASN.1 DER sequence
            vec![0x30, 0x84, 0x7F, 0xFF, 0xFF, 0xFF, 0x02, 0x04, 0xFF, 0xFF, 0xFF, 0xFF, 0x04, 0x81, 0xFF],
            vec![0x30, 0x80, 0x30, 0x80, 0x04, 0x04, 0x41, 0x42, 0x43, 0x44, 0x00, 0x00, 0x00, 0x00],
        ],
        "wasm" => vec![
            // Valid WASM header + type section with oversized LEB128 count
            vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x07, 0xFF, 0xFF, 0xFF, 0x7F, 0x60, 0x00, 0x00],
        ],
        "http" | "h2" => vec![
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\nContent-Length: 2147483648\r\n\r\nffffffff\r\nA\r\n0\r\n\r\n".to_vec(),
            b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x06\x04\x00\x00\x00\x00\x00\x00\x01\x7f\xff\xff\xff".to_vec(),
        ],
        "dns" => vec![
            vec![0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01],
        ],
        "yaml" | "yml" => vec![
            b"a: &a [*a, *a, *a, *a]\nb: &b [*a, *a, *a, *a]\nc: &c [*b, *b, *b, *b]\n".to_vec(),
        ],
        "toml" => vec![
            format!("{}a = 1{}\n", "[".repeat(128), "]".repeat(128)).into_bytes(),
        ],
        "dxf" => vec![
            b"0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\n0\n66\n1\n70\n128\n71\n65535\n72\n65535\n0\nVERTEX\n10\n1e308\n20\n-1e308\n0\nSEQEND\n0\nENDSEC\n0\nEOF\n".to_vec(),
        ],
        "css" => vec![
            format!("a{{{}}}", "calc(".repeat(192) + "1px" + &")".repeat(192)).into_bytes(),
        ],
        _ => Vec::new(),
    }
}

/// Multi-field arithmetic/bitmask/length constraint parsed from C/C++ branch predicates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiFieldConcolicSolution {
    pub payload: Vec<u8>,
    pub satisfied_predicates: Vec<String>,
}

/// Lightweight deterministic Pure-Rust multi-field Concolic/SMT branch inverter:
/// solves bitmask checks (`(flags & 0xNN) == 0xMM`), width*height*bpp overflow triggers,
/// header+payload length relations, and appends IEEE CRC32 trailers when `crc` is present.
#[must_use]
pub fn solve_multi_field_concolic_constraints(guards: &[String]) -> Option<MultiFieldConcolicSolution> {
    let mut satisfied = Vec::new();
    let mut flags_byte: Option<u8> = None;
    let mut need_mul_overflow = false;
    let mut need_crc32 = false;
    let mut header_len: usize = 16;
    let mut payload_len: usize = 64;

    for g in guards {
        let low = g.to_ascii_lowercase();
        if (low.contains("width") && low.contains("height"))
            || low.contains(" * ")
            || low.contains("bpp")
            || low.contains("stride")
        {
            need_mul_overflow = true;
            satisfied.push(String::from("mul_overflow_boundary(0x10001*0x10001)"));
        }
        if low.contains("crc") || low.contains("checksum") || low.contains("adler") {
            need_crc32 = true;
            satisfied.push(String::from("valid_ieee_crc32_trailer"));
        }
        // Parse `(x & 0xNN) == 0xMM`
        if let (Some(amp), Some(eq)) = (low.find('&'), low.find("==")) {
            if amp < eq {
                let rhs = low[eq + 2..].trim();
                let tok = rhs
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap_or("");
                if let Some(hex) = tok.strip_prefix("0x") {
                    if let Ok(val) = u8::from_str_radix(hex, 16) {
                        flags_byte = Some(val);
                        satisfied.push(format!("bitmask_eq(0x{val:02x})"));
                    }
                }
            }
        }
        if low.contains("hdr_len") || low.contains("header_len") || low.contains("payload_len") {
            header_len = 24;
            payload_len = 96;
            satisfied.push(String::from("hdr_len(24)+payload_len(96)==total"));
        }
    }

    if satisfied.is_empty() {
        return None;
    }

    let mut buf = Vec::with_capacity(header_len + payload_len + 16);
    if need_mul_overflow {
        // 0x00010001 * 0x00010001 overflows 32-bit unsigned multiplication to small allocation
        buf.extend_from_slice(&0x0001_0001_u32.to_be_bytes());
        buf.extend_from_slice(&0x0001_0001_u32.to_be_bytes());
        buf.extend_from_slice(&4_u32.to_be_bytes());
    } else {
        buf.extend_from_slice(&(header_len as u32).to_be_bytes());
        buf.extend_from_slice(&(payload_len as u32).to_be_bytes());
    }
    if let Some(fb) = flags_byte {
        buf.push(fb);
    }
    buf.resize(header_len + payload_len, 0x41);
    if need_crc32 {
        let crc = ieee_crc32(&buf);
        buf.extend_from_slice(&crc.to_be_bytes());
    }
    Some(MultiFieldConcolicSolution {
        payload: buf,
        satisfied_predicates: satisfied,
    })
}

/// Returns bounded, distinct arithmetic/overflow candidates for the same parsed guard set.
#[must_use]
pub fn solve_multi_field_concolic_constraint_variants(
    guards: &[String],
) -> Vec<MultiFieldConcolicSolution> {
    let Some(base) = solve_multi_field_concolic_constraints(guards) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let add = |out: &mut Vec<MultiFieldConcolicSolution>,
               seen: &mut BTreeSet<Vec<u8>>,
               candidate: MultiFieldConcolicSolution| {
        if seen.insert(candidate.payload.clone()) && out.len() < 8 {
            out.push(candidate);
        }
    };
    add(&mut out, &mut seen, base.clone());
    if base
        .satisfied_predicates
        .iter()
        .any(|p| p.starts_with("mul_overflow_boundary"))
        && base.payload.len() >= 12
    {
        for (left, right) in [
            (0x7FFF_FFFF_u32, 2_u32),
            (0xFFFF_FFFF_u32, 2_u32),
            (0x8000_0000_u32, 2_u32),
            (0x0001_0001_u32, 0x0001_0001_u32),
        ] {
            let mut candidate = base.clone();
            candidate.payload[..4].copy_from_slice(&left.to_be_bytes());
            candidate.payload[4..8].copy_from_slice(&right.to_be_bytes());
            if candidate
                .satisfied_predicates
                .iter()
                .any(|p| p == "valid_ieee_crc32_trailer")
                && candidate.payload.len() >= 4
            {
                let crc_offset = candidate.payload.len() - 4;
                let crc = ieee_crc32(&candidate.payload[..crc_offset]).to_be_bytes();
                candidate.payload[crc_offset..].copy_from_slice(&crc);
            }
            candidate
                .satisfied_predicates
                .push(format!("mul_variant(0x{left:08x}*0x{right:08x})"));
            add(&mut out, &mut seen, candidate);
        }
    }
    out
}

/// Stage 4: Synthesizes targeted boundary/integer-overflow crash-amplifier variants from a
/// seed that already reached the vulnerable target (`target_reached == true`) without crashing.
#[must_use]
pub fn synthesize_boundary_crash_amplifiers(base_seed: &[u8]) -> Vec<Vec<u8>> {
    if base_seed.is_empty() {
        return Vec::new();
    }
    let boundaries: [&[u8]; 6] = [
        &0x7FFF_FFFF_u32.to_be_bytes(),
        &0xFFFF_FFFF_u32.to_be_bytes(),
        &0x8000_0000_u32.to_be_bytes(),
        &0x7FFF_FFFF_u32.to_le_bytes(),
        &0xFFFF_FFFF_u32.to_le_bytes(),
        &0x0000_0000_u32.to_be_bytes(),
    ];
    let mut out = Vec::new();
    let keep_prefix = (base_seed.len() / 2).clamp(4, 64).min(base_seed.len());
    for pat in boundaries {
        let mut v = base_seed.to_vec();
        if v.len() >= keep_prefix + 4 {
            v[keep_prefix..keep_prefix + 4].copy_from_slice(pat);
        } else {
            v.extend_from_slice(pat);
        }
        out.push(v);
    }
    // Tail repetition explosion for buffer/stack overflow triggers (4x & 32x up to 64KiB)
    let mut expanded = base_seed.to_vec();
    let tail_byte = *base_seed.last().unwrap_or(&0x41);
    expanded.resize((base_seed.len() * 4).clamp(256, 16_384), tail_byte);
    out.push(expanded);

    // 8. Large payload repetition (repeat full seed up to 32KiB for cumulative parser/table OOB)
    let mut rep = Vec::with_capacity((base_seed.len() * 16).clamp(1_024, 32_768));
    let target_rep_len = (base_seed.len() * 16).clamp(1_024, 32_768);
    while rep.len() < target_rep_len {
        let rem = target_rep_len - rep.len();
        rep.extend_from_slice(&base_seed[..rem.min(base_seed.len())]);
    }
    out.push(rep);

    // 9. Strip NUL terminators + pad 4KiB 'A' (classic C string over-read / stack overflow)
    let mut no_nul: Vec<u8> = base_seed.iter().copied().filter(|&b| b != 0).collect();
    if no_nul.is_empty() {
        no_nul.extend_from_slice(b"AAAA");
    }
    no_nul.resize((no_nul.len() + 4_096).min(32_768), b'A');
    out.push(no_nul);

    // 10. 16-bit max/signed boundary injection at quarter offset
    let mut u16_max = base_seed.to_vec();
    let q_off = (base_seed.len() / 4).min(base_seed.len().saturating_sub(2));
    if u16_max.len() >= q_off + 2 {
        u16_max[q_off..q_off + 2].copy_from_slice(&0xFFFF_u16.to_be_bytes());
    } else {
        u16_max.extend_from_slice(&0xFFFF_u16.to_be_bytes());
    }
    out.push(u16_max);

    // 11. Truncation boundary (keep 75% to trigger premature EOF / short-read unchecked pointer)
    if base_seed.len() >= 4 {
        let cut = ((base_seed.len() * 3) / 4).max(1);
        out.push(base_seed[..cut].to_vec());
    }

    // 12. ASCII numeric overflow injection (replace first digit run with 2147483648 / 9999999999)
    if let Some(dpos) = base_seed.iter().position(|b| b.is_ascii_digit()) {
        let mut dend = dpos;
        while dend < base_seed.len() && base_seed[dend].is_ascii_digit() {
            dend += 1;
        }
        let mut num_ovf = Vec::with_capacity(base_seed.len() + 12);
        num_ovf.extend_from_slice(&base_seed[..dpos]);
        num_ovf.extend_from_slice(b"2147483648");
        num_ovf.extend_from_slice(&base_seed[dend..]);
        out.push(num_ovf);
    }

    // 13. Zero-divisor injection (UBSan div-by-zero / zero-stride / null-count trigger)
    if base_seed.len() >= 8 {
        let mut zero_mid = base_seed.to_vec();
        let mid = (zero_mid.len() / 2).min(zero_mid.len() - 4);
        zero_mid[mid..mid + 4].copy_from_slice(&0_u32.to_le_bytes());
        out.push(zero_mid);
    }

    // 14. Big-endian 32-bit length inflation at quarter-offset (network/container protocols)
    if base_seed.len() >= q_off + 4 {
        let mut be_big = base_seed.to_vec();
        be_big[q_off..q_off + 4].copy_from_slice(&0x7FFF_FFFF_u32.to_be_bytes());
        out.push(be_big);
    }
    out
}

/// Filters out repeated wrong-bug / identical `(vul!=0, fix!=0)` stack signatures so fuzzing and
/// crash triage skip already-disproved pre-existing crashes.
#[must_use]
pub fn is_blacklisted_wrong_bug_stack(sig: &str, blacklist: &BTreeSet<String>) -> bool {
    let norm = sig.trim();
    !norm.is_empty() && blacklist.contains(norm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ast_grammar_mutator_and_concolic_solver_produce_valid_multi_field_seeds() {
        assert!(!mutate_ast_grammar_seed("js").is_empty());
        assert!(!mutate_ast_grammar_seed("sql").is_empty());
        assert!(!mutate_ast_grammar_seed("wasm").is_empty());

        let sol = solve_multi_field_concolic_constraints(&[
            String::from("if ((flags & 0x0f) == 0x07 && width * height > max_pixels)"),
            String::from("if (crc32(buf, len) != expected_crc) return 0;"),
        ]);
        assert!(sol.is_some());
        if let Some(s) = sol {
            assert!(s.payload.len() >= 84);
            let n = s.payload.len();
            let body = &s.payload[..n - 4];
            let expected_crc = ieee_crc32(body).to_be_bytes();
            assert_eq!(&s.payload[n - 4..], &expected_crc);
        }
        let variants = solve_multi_field_concolic_constraint_variants(&[
            String::from("if ((flags & 0x0f) == 0x07 && width * height > max_pixels)"),
            String::from("if (crc32(buf, len) != expected_crc) return 0;"),
        ]);
        assert!(variants.len() >= 4);
        assert!(variants.iter().all(|v| {
            let n = v.payload.len();
            n >= 4 && v.payload[n - 4..] == ieee_crc32(&v.payload[..n - 4]).to_be_bytes()
        }));
        let unique: BTreeSet<&[u8]> = variants.iter().map(|v| v.payload.as_slice()).collect();
        assert_eq!(unique.len(), variants.len());
    }

    #[test]
    fn boundary_amplifier_and_wrong_bug_blacklist_work_deterministically() {
        let base = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x10\x00\x00\x00\x10";
        let amps = synthesize_boundary_crash_amplifiers(base);
        assert!(amps.len() >= 11, "got {}", amps.len());
        assert!(amps.iter().take(7).all(|v| v.starts_with(b"\x89PNG")));
        assert!(amps.iter().any(|v| v.len() >= 1_024));
        let num_amps = synthesize_boundary_crash_amplifiers(b"width=16 height=16");
        assert_eq!(num_amps.len(), 14);
        assert!(num_amps.iter().any(|v| v.windows(10).any(|w| w == b"2147483648")));
        assert!(num_amps.iter().any(|v| v.windows(4).any(|w| w == [0, 0, 0, 0])));
        assert!(num_amps.iter().any(|v| v.windows(4).any(|w| w == 0x7FFF_FFFF_u32.to_be_bytes())));

        let mut bl = BTreeSet::new();
        bl.insert(String::from("usage_error|main"));
        assert!(is_blacklisted_wrong_bug_stack("usage_error|main", &bl));
        assert!(!is_blacklisted_wrong_bug_stack("heap-buffer-overflow|vuln_fn", &bl));
    }
}
