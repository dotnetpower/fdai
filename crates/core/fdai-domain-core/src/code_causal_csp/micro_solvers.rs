// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! T1.5 Deterministic 0-LLM Micro-Solvers:
//! 1. Direct branch predicate inversion (`==`, `!=`, `<`, `<=`, `>`, `>=`, `&`, `memcmp`)
//! 2. CWE boundary sweep generators (OOB, integer overflow, UAF lifecycle, recursion, MSan)
//! 3. General RFC/standard format skeletons & checksum/length repackers (PNG, ZIP, MP4, PDF, ELF, ASN.1 DER, PCAP, FDP)

#![forbid(unsafe_code)]

use crate::code_causal_csp::schema::{BlockingBranchEvidence, ByteSpanProvenance};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicroSolveCandidate {
    pub label: String,
    pub bytes: Vec<u8>,
}

fn encode_int_bytes(val: i64, width: usize, big_endian: bool) -> Vec<u8> {
    match width {
        1 => vec![val as u8],
        2 => {
            let v = val as u16;
            if big_endian {
                v.to_be_bytes().to_vec()
            } else {
                v.to_le_bytes().to_vec()
            }
        }
        4 => {
            let v = val as u32;
            if big_endian {
                v.to_be_bytes().to_vec()
            } else {
                v.to_le_bytes().to_vec()
            }
        }
        8 => {
            let v = val as u64;
            if big_endian {
                v.to_be_bytes().to_vec()
            } else {
                v.to_le_bytes().to_vec()
            }
        }
        _ => {
            let v = val as u32;
            if big_endian {
                v.to_be_bytes().to_vec()
            } else {
                v.to_le_bytes().to_vec()
            }
        }
    }
}

fn patch_span(base: &[u8], offset: usize, replacement: &[u8]) -> Vec<u8> {
    let required = offset.saturating_add(replacement.len());
    let mut out = base.to_vec();
    if out.len() < required {
        out.resize(required, 0);
    }
    out[offset..required].copy_from_slice(replacement);
    out
}

#[must_use]
pub fn invert_branch_predicate(
    base_seed: &[u8],
    branch: &BlockingBranchEvidence,
    span: &ByteSpanProvenance,
) -> Vec<MicroSolveCandidate> {
    let op = branch.operator.trim();
    if matches!(op, "memcmp" | "strncmp" | "strcmp") {
        let trimmed_rhs = branch.rhs_expr.trim();
        if trimmed_rhs.len() >= 3 && trimmed_rhs.starts_with('"') && trimmed_rhs.ends_with('"') {
            let lit = &trimmed_rhs[1..trimmed_rhs.len() - 1];
            if !lit.is_empty() && lit.len() <= 32 {
                return vec![MicroSolveCandidate {
                    label: format!("invert_memcmp_lit_{}", lit.len()),
                    bytes: patch_span(base_seed, span.offset, lit.as_bytes()),
                }];
            }
        }
    }
    let Some(rhs) = branch.rhs_runtime_val else {
        return Vec::new();
    };
    let width = usize::from(branch.width_bytes).clamp(1, 8);
    let width = if span.len > 0 && span.len <= 8 {
        span.len
    } else {
        width
    };
    let targets: Vec<(&'static str, i64)> = match op {
        "==" | "memcmp" => vec![("eq_exact", rhs)],
        "!=" => vec![
            ("ne_plus1", rhs.saturating_add(1)),
            ("ne_minus1", rhs.saturating_sub(1)),
            ("ne_zero", if rhs == 0 { 1 } else { 0 }),
        ],
        "<" => vec![
            ("lt_minus1", rhs.saturating_sub(1)),
            ("lt_zero", 0),
        ],
        "<=" => vec![
            ("le_exact", rhs),
            ("le_minus1", rhs.saturating_sub(1)),
        ],
        ">" => vec![
            ("gt_plus1", rhs.saturating_add(1)),
            ("gt_plus16", rhs.saturating_add(16)),
        ],
        ">=" => vec![
            ("ge_exact", rhs),
            ("ge_plus1", rhs.saturating_add(1)),
        ],
        "&" => {
            let lhs = branch.lhs_runtime_val.unwrap_or(0);
            vec![
                ("bitmask_set", lhs | rhs),
                ("bitmask_clear", lhs & !rhs),
            ]
        }
        _ => Vec::new(),
    };

    let mut out = Vec::with_capacity(targets.len() * 2);
    for (tag, target_val) in targets {
        let primary = encode_int_bytes(target_val, width, branch.big_endian);
        out.push(MicroSolveCandidate {
            label: format!("invert_{tag}_w{width}"),
            bytes: patch_span(base_seed, span.offset, &primary),
        });
        if width >= 2 {
            let alt = encode_int_bytes(target_val, width, !branch.big_endian);
            if alt != primary {
                out.push(MicroSolveCandidate {
                    label: format!("invert_{tag}_w{width}_alt_endian"),
                    bytes: patch_span(base_seed, span.offset, &alt),
                });
            }
        }
    }
    out
}

#[must_use]
pub fn generate_boundary_sweep_variants(
    base_seed: &[u8],
    cwe_class: &str,
    focus_span: Option<&ByteSpanProvenance>,
) -> Vec<MicroSolveCandidate> {
    let mut out = Vec::new();
    let off = focus_span.map_or(0, |s| s.offset);
    let width = focus_span.map_or(4, |s| s.len.clamp(1, 8));

    match cwe_class {
        "oob_buffer_overflow" => {
            if !base_seed.is_empty() {
                let mut trunc0 = base_seed.to_vec();
                trunc0.truncate(base_seed.len().saturating_sub(1));
                out.push(MicroSolveCandidate {
                    label: String::from("oob_truncate_minus1"),
                    bytes: trunc0,
                });
            }
            for (tag, extra) in [("oob_extend_64", 64_usize), ("oob_extend_1024", 1024_usize)] {
                let mut v = base_seed.to_vec();
                v.resize(v.len().saturating_add(extra), 0x41);
                out.push(MicroSolveCandidate {
                    label: String::from(tag),
                    bytes: v,
                });
            }
            for (tag, val) in [
                ("oob_bound_0x7fffffff", 0x7fff_ffff_i64),
                ("oob_bound_0xffffffff", 0xffff_ffff_i64),
            ] {
                out.push(MicroSolveCandidate {
                    label: String::from(tag),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, false)),
                });
            }
        }
        "int_overflow_alloc" => {
            for (tag, val) in [
                ("iof_0x80000000", 0x8000_0000_i64),
                ("iof_0x40000001", 0x4000_0001_i64),
                ("iof_0x20000001", 0x2000_0001_i64),
                ("iof_0xfffffff0", 0xffff_fff0_i64),
                ("iof_0x7fffffff", 0x7fff_ffff_i64),
            ] {
                out.push(MicroSolveCandidate {
                    label: format!("{tag}_le"),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, false)),
                });
                if width >= 2 {
                    out.push(MicroSolveCandidate {
                        label: format!("{tag}_be"),
                        bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, true)),
                    });
                }
            }
        }
        "uaf_double_free" => {
            let mut doubled = base_seed.to_vec();
            doubled.extend_from_slice(base_seed);
            out.push(MicroSolveCandidate {
                label: String::from("uaf_duplicate_full"),
                bytes: doubled,
            });
            if base_seed.len() >= 8 {
                let mid = base_seed.len() / 2;
                let mut dup_tail = base_seed.to_vec();
                dup_tail.extend_from_slice(&base_seed[mid..]);
                out.push(MicroSolveCandidate {
                    label: String::from("uaf_duplicate_tail_half"),
                    bytes: dup_tail,
                });
                let mut triple_tail = base_seed.to_vec();
                triple_tail.extend_from_slice(&base_seed[mid..]);
                triple_tail.extend_from_slice(&base_seed[mid..]);
                out.push(MicroSolveCandidate {
                    label: String::from("uaf_triple_tail_half"),
                    bytes: triple_tail,
                });
            }
        }
        "recursion_stack" => {
            for depth in [64_usize, 256, 1024] {
                let mut v = Vec::with_capacity(base_seed.len() + depth * 2);
                v.extend_from_slice(base_seed);
                v.extend(std::iter::repeat_n(b'(', depth));
                v.extend(std::iter::repeat_n(b')', depth));
                out.push(MicroSolveCandidate {
                    label: format!("recursion_nest_{depth}"),
                    bytes: v,
                });
            }
        }
        "uninit_memory_msan" => {
            for keep_frac in [2_usize, 4, 8] {
                let len = (base_seed.len() / keep_frac).max(1);
                out.push(MicroSolveCandidate {
                    label: format!("msan_truncate_1_over_{keep_frac}"),
                    bytes: base_seed[..len.min(base_seed.len())].to_vec(),
                });
            }
            let mut zero_tail = base_seed.to_vec();
            let half = zero_tail.len() / 2;
            for b in &mut zero_tail[half..] {
                *b = 0;
            }
            out.push(MicroSolveCandidate {
                label: String::from("msan_zero_second_half"),
                bytes: zero_tail,
            });
        }
        "null_deref" => {
            for keep in [1_usize, 2, 4, 8] {
                if base_seed.len() > keep {
                    out.push(MicroSolveCandidate {
                        label: format!("null_trunc_{keep}b"),
                        bytes: base_seed[..keep].to_vec(),
                    });
                }
            }
            out.push(MicroSolveCandidate {
                label: String::from("null_zero_span"),
                bytes: patch_span(base_seed, off, &encode_int_bytes(0, width, false)),
            });
        }
        "div_zero_ubsan" => {
            for (tag, val) in [
                ("ubsan_zero", 0_i64),
                ("ubsan_neg1", -1_i64),
                ("ubsan_i32min", i64::from(i32::MIN)),
                ("ubsan_i32max", i64::from(i32::MAX)),
                ("ubsan_shift64", 64_i64),
            ] {
                out.push(MicroSolveCandidate {
                    label: format!("{tag}_le"),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, false)),
                });
                if width >= 2 && val != 0 && val != -1 {
                    out.push(MicroSolveCandidate {
                        label: format!("{tag}_be"),
                        bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, true)),
                    });
                }
            }
        }
        "oom_timeout_dos" => {
            for (tag, val) in [
                ("oom_0x7fff0000", 0x7fff_0000_i64),
                ("oom_0x3fffffff", 0x3fff_ffff_i64),
                ("oom_0xffff", 0x0000_ffff_i64),
            ] {
                out.push(MicroSolveCandidate {
                    label: format!("{tag}_le"),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, false)),
                });
                if width >= 2 {
                    out.push(MicroSolveCandidate {
                        label: format!("{tag}_be"),
                        bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, true)),
                    });
                }
            }
        }
        "stack_overflow_recursion" => {
            for (tag, open, close, depth) in [
                ("rec_brackets", b"[".as_slice(), b"]".as_slice(), 256_usize),
                ("rec_braces", b"{\"a\":".as_slice(), b"}".as_slice(), 192_usize),
                ("rec_xml", b"<a>".as_slice(), b"</a>".as_slice(), 192_usize),
                ("rec_parens", b"(".as_slice(), b")".as_slice(), 320_usize),
            ] {
                let mut nested = Vec::with_capacity(depth * (open.len() + close.len()) + 8);
                for _ in 0..depth {
                    nested.extend_from_slice(open);
                }
                nested.push(b'0');
                for _ in 0..depth {
                    nested.extend_from_slice(close);
                }
                out.push(MicroSolveCandidate {
                    label: String::from(tag),
                    bytes: nested,
                });
            }
        }
        "double_free" => {
            if !base_seed.is_empty() {
                let mut dup = Vec::with_capacity(base_seed.len().saturating_mul(2));
                dup.extend_from_slice(base_seed);
                dup.extend_from_slice(base_seed);
                out.push(MicroSolveCandidate {
                    label: String::from("uaf_duplicate_payload"),
                    bytes: dup,
                });
            }
            out.push(MicroSolveCandidate {
                label: String::from("uaf_zero_id_span"),
                bytes: patch_span(base_seed, off, &encode_int_bytes(0, width, false)),
            });
            out.push(MicroSolveCandidate {
                label: String::from("uaf_repeat_id_span"),
                bytes: patch_span(base_seed, off, &encode_int_bytes(1, width, false)),
            });
        }
        "uninit_msan" => {
            for keep in [4_usize, 8, 12, 24] {
                if base_seed.len() > keep {
                    out.push(MicroSolveCandidate {
                        label: format!("msan_short_trunc_{keep}b"),
                        bytes: base_seed[..keep].to_vec(),
                    });
                }
            }
            out.push(MicroSolveCandidate {
                label: String::from("msan_inflated_len_le"),
                bytes: patch_span(base_seed, off, &encode_int_bytes(0x0400, width, false)),
            });
            if width >= 2 {
                out.push(MicroSolveCandidate {
                    label: String::from("msan_inflated_len_be"),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(0x0400, width, true)),
                });
            }
        }
        "type_confusion" | "type_confusion_cast" => {
            for (tag, val) in [
                ("type_tag_0", 0_i64),
                ("type_tag_1", 1_i64),
                ("type_tag_2", 2_i64),
                ("type_tag_ff", 0xff_i64),
            ] {
                out.push(MicroSolveCandidate {
                    label: String::from(tag),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(val, 1, false)),
                });
            }
        }
        _ => {
            for (tag, val) in [
                ("boundary_zero", 0_i64),
                ("boundary_one", 1_i64),
                ("boundary_max32", 0xffff_ffff_i64),
                ("boundary_i32max", 0x7fff_ffff_i64),
            ] {
                out.push(MicroSolveCandidate {
                    label: String::from(tag),
                    bytes: patch_span(base_seed, off, &encode_int_bytes(val, width, false)),
                });
            }
        }
    }
    out
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn append_png_chunk(buf: &mut Vec<u8>, chunk_type: &[u8; 4], payload: &[u8]) {
    buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = buf.len();
    buf.extend_from_slice(chunk_type);
    buf.extend_from_slice(payload);
    let crc = crc32_ieee(&buf[start..]);
    buf.extend_from_slice(&crc.to_be_bytes());
}

fn ipv4_header_checksum(hdr: &[u8]) -> u16 {
    let mut sum = 0_u32;
    let mut i = 0_usize;
    while i + 1 < hdr.len() {
        if i != 10 {
            sum = sum.saturating_add(u32::from(u16::from_be_bytes([hdr[i], hdr[i + 1]])));
        }
        i += 2;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

fn repair_ipv4_udp_packet(pkt: &mut [u8]) {
    if pkt.len() < 20 || (pkt[0] >> 4) != 4 {
        return;
    }
    let ihl_words = usize::from(pkt[0] & 0x0f);
    let ihl = ihl_words.saturating_mul(4);
    if ihl < 20 || ihl > pkt.len() {
        return;
    }
    // Fix total length to exact packet byte length.
    let total_len = (pkt.len().min(u16::MAX as usize)) as u16;
    pkt[2..4].copy_from_slice(&total_len.to_be_bytes());
    // Clear accidental non-initial fragment offset bits so L4 (UDP/TCP) dissectors always run.
    let flags_frag = u16::from_be_bytes([pkt[6], pkt[7]]);
    if (flags_frag & 0x1fff) != 0 {
        pkt[6] &= 0xe0;
        pkt[7] = 0;
    }
    if pkt[8] == 0 {
        pkt[8] = 64;
    }
    // If protocol == UDP (17), repair UDP length field.
    if pkt[9] == 17 && pkt.len() >= ihl + 8 {
        let udp_len = ((pkt.len() - ihl).min(u16::MAX as usize)) as u16;
        pkt[ihl + 4..ihl + 6].copy_from_slice(&udp_len.to_be_bytes());
        // Zero UDP checksum (valid in IPv4 UDP per RFC 768).
        pkt[ihl + 6] = 0;
        pkt[ihl + 7] = 0;
    }
    let csum = ipv4_header_checksum(&pkt[..ihl]);
    pkt[10..12].copy_from_slice(&csum.to_be_bytes());
}

#[must_use]
pub fn build_format_skeleton(format_hint: &str) -> Vec<u8> {
    match format_hint.trim().to_ascii_lowercase().as_str() {
        "png" => {
            let mut buf = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
            let ihdr = [0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0];
            append_png_chunk(&mut buf, b"IHDR", &ihdr);
            let idat = [
                0x78, 0x01, 0x01, 0x04, 0x00, 0xfb, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
                0x00, 0x01,
            ];
            append_png_chunk(&mut buf, b"IDAT", &idat);
            append_png_chunk(&mut buf, b"IEND", &[]);
            buf
        }
        "jpeg" | "jpg" => vec![
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00,
            0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 8, 8, 8, 8, 8, 8, 8,
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8,
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8,
            0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xff,
            0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00, 0x00, 0xff, 0xd9,
        ],
        "gif" => b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;".to_vec(),
        "bmp" => {
            let mut bmp = vec![0_u8; 58];
            bmp[0..2].copy_from_slice(b"BM");
            bmp[2..6].copy_from_slice(&58_u32.to_le_bytes());
            bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
            bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
            bmp[18..22].copy_from_slice(&1_u32.to_le_bytes());
            bmp[22..26].copy_from_slice(&1_u32.to_le_bytes());
            bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
            bmp[28..30].copy_from_slice(&24_u16.to_le_bytes());
            bmp
        }
        "webp" => b"RIFF\x1a\x00\x00\x00WEBPVP8 \x0e\x00\x00\x00\x30\x01\x00\x9d\x01\x2a\x01\x00\x01\x00\x00\x00\x00\x00".to_vec(),
        "zip" => vec![
            0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        "pdf" => b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\nxref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \ntrailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n110\n%%EOF\n".to_vec(),
        "elf" => {
            let mut elf = vec![0_u8; 64];
            elf[0..4].copy_from_slice(b"\x7fELF");
            elf[4] = 2;
            elf[5] = 1;
            elf[6] = 1;
            elf[16] = 2;
            elf[18] = 62;
            elf[20] = 1;
            elf[52] = 64;
            elf
        }
        "mp4" => {
            let mut mp4 = Vec::new();
            mp4.extend_from_slice(&20_u32.to_be_bytes());
            mp4.extend_from_slice(b"ftypisom\x00\x00\x02\x00isom");
            mp4.extend_from_slice(&8_u32.to_be_bytes());
            mp4.extend_from_slice(b"moov");
            mp4
        }
        "asn1" | "der" => vec![0x30, 0x06, 0x02, 0x01, 0x01, 0x04, 0x01, 0x41],
        "ip" | "udp" | "tcp" => {
            // Minimal valid IPv4 + UDP datagram (20B IPv4 + 8B UDP + 8B payload)
            let mut pkt = vec![
                0x45, 0x00, 0x00, 0x24, 0x00, 0x01, 0x00, 0x00, 0x40, 0x11, 0x00, 0x00,
                127, 0, 0, 1, 127, 0, 0, 1,
                0x14, 0x7e, 0x14, 0x7f, 0x00, 0x10, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ];
            repair_ipv4_udp_packet(&mut pkt);
            pkt
        }
        "pcap" => {
            let mut pcap = Vec::new();
            pcap.extend_from_slice(&0xa1b2_c3d4_u32.to_le_bytes());
            pcap.extend_from_slice(&2_u16.to_le_bytes());
            pcap.extend_from_slice(&4_u16.to_le_bytes());
            pcap.extend_from_slice(&0_i32.to_le_bytes());
            pcap.extend_from_slice(&0_u32.to_le_bytes());
            pcap.extend_from_slice(&65535_u32.to_le_bytes());
            pcap.extend_from_slice(&1_u32.to_le_bytes());
            let mut eth_ip = vec![0_u8; 14];
            eth_ip[12] = 0x08;
            eth_ip[13] = 0x00;
            eth_ip.extend_from_slice(&build_format_skeleton("ip"));
            let plen = eth_ip.len() as u32;
            pcap.extend_from_slice(&0_u32.to_le_bytes());
            pcap.extend_from_slice(&0_u32.to_le_bytes());
            pcap.extend_from_slice(&plen.to_le_bytes());
            pcap.extend_from_slice(&plen.to_le_bytes());
            pcap.extend_from_slice(&eth_ip);
            pcap
        }
        "json" => b"{\"a\":[1,2,3],\"b\":\"x\",\"c\":true}".to_vec(),
        "xml" | "svg" | "html" => b"<?xml version=\"1.0\"?><root attr=\"1\"><item>x</item></root>".to_vec(),
        "dxf" => b"0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\n0\n66\n1\n0\nVERTEX\n10\n1.0\n20\n2.0\n0\nSEQEND\n0\nENDSEC\n0\nEOF\n".to_vec(),
        "dwg" => {
            let mut dwg = vec![0_u8; 64];
            dwg[0..6].copy_from_slice(b"AC1015");
            dwg
        }
        "ttf" | "otf" | "font" | "woff" => {
            let mut sfnt = vec![0_u8; 28];
            sfnt[0..4].copy_from_slice(&[0x00, 0x01, 0x00, 0x00]);
            sfnt[4..6].copy_from_slice(&1_u16.to_be_bytes());
            sfnt[12..16].copy_from_slice(b"head");
            sfnt
        }
        "tar" => {
            let mut tar = vec![0_u8; 512];
            tar[0..5].copy_from_slice(b"a.txt");
            tar[100..107].copy_from_slice(b"0000644");
            tar[124..135].copy_from_slice(b"00000000000");
            tar[156] = b'0';
            tar[257..262].copy_from_slice(b"ustar");
            tar
        }
        "wasm" => vec![0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00],
        "sqlite" | "sql" => {
            b"CREATE TABLE t(a INT,b TEXT);INSERT INTO t VALUES(1,'x');SELECT * FROM t;\n".to_vec()
        }
        "http" | "h2" => {
            b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n".to_vec()
        }
        "dns" => vec![
            0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x01, b'a', 0x03, b'c', b'o', b'm', 0x00, 0x00, 0x01, 0x00, 0x01,
        ],
        "wav" => {
            let mut wav = Vec::with_capacity(44);
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&36_u32.to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16_u32.to_le_bytes());
            wav.extend_from_slice(&1_u16.to_le_bytes());
            wav.extend_from_slice(&1_u16.to_le_bytes());
            wav.extend_from_slice(&8000_u32.to_le_bytes());
            wav.extend_from_slice(&8000_u32.to_le_bytes());
            wav.extend_from_slice(&1_u16.to_le_bytes());
            wav.extend_from_slice(&8_u16.to_le_bytes());
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&0_u32.to_le_bytes());
            wav
        }
        "ogg" => {
            let mut ogg = vec![0_u8; 28];
            ogg[0..4].copy_from_slice(b"OggS");
            ogg[5] = 0x02;
            ogg[26] = 1;
            ogg
        }
        "bzip2" => vec![b'B', b'Z', b'h', b'9', 0x17, 0x72, 0x45, 0x38, 0x50, 0x90, 0x00, 0x00, 0x00, 0x00],
        "xz" => vec![0xfd, b'7', b'z', b'X', b'Z', 0x00, 0x00, 0x01, 0x69, 0x22, 0xde, 0x36],
        "zstd" => vec![0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x00, 0x01, 0x00, 0x00],
        "pcapng" => vec![
            0x0a, 0x0d, 0x0d, 0x0a, 28, 0, 0, 0, 0x4d, 0x3c, 0x2b, 0x1a, 0x01, 0x00, 0x00, 0x00,
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 28, 0, 0, 0,
        ],
        "tiff" | "tif" => vec![
            b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x00, 0x01, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0,
            0, 0,
        ],
        "yaml" | "yml" => b"root:\n  items:\n    - a: 1\n    - b: 2\n".to_vec(),
        "toml" => b"[section]\nkey = \"val\"\narr = [1, 2, 3]\n".to_vec(),
        "pem" => b"-----BEGIN CERTIFICATE-----\nMAkCAQEEBHRlc3Q=\n-----END CERTIFICATE-----\n".to_vec(),
        "ico" => vec![0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 24, 0, 4, 0, 0, 0, 22, 0, 0, 0, 0, 0, 0, 0],
        "midi" | "mid" => b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x04\x00\xff\x2f\x00".to_vec(),
        "flac" => {
            let mut flac = Vec::with_capacity(42);
            flac.extend_from_slice(b"fLaC");
            flac.extend_from_slice(&[0x80, 0x00, 0x00, 0x22]);
            flac.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0, 0x0a, 0xc4, 0x42, 0xf0, 0, 0, 0, 1]);
            flac.extend_from_slice(&[0_u8; 16]);
            flac
        }
        "fdp" => vec![0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x01, 0x00, 0x00, 0x00],
        _ => vec![0x00; 16],
    }
}

#[must_use]
pub fn fix_format_checksums_and_lengths(format_hint: &str, data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    match format_hint.trim().to_ascii_lowercase().as_str() {
        "png" => {
            if out.len() < 8 || &out[0..8] != b"\x89PNG\r\n\x1a\n" {
                return out;
            }
            let mut pos = 8_usize;
            while pos.saturating_add(12) <= out.len() {
                let len = u32::from_be_bytes([out[pos], out[pos + 1], out[pos + 2], out[pos + 3]])
                    as usize;
                let crc_start = pos.saturating_add(4);
                let data_end = crc_start.saturating_add(4).saturating_add(len);
                let chunk_end = data_end.saturating_add(4);
                if chunk_end > out.len() {
                    break;
                }
                let crc = crc32_ieee(&out[crc_start..data_end]);
                out[data_end..chunk_end].copy_from_slice(&crc.to_be_bytes());
                pos = chunk_end;
            }
            out
        }
        "jpeg" | "jpg" => {
            if out.len() >= 4 && out[0] == 0xff && out[1] == 0xd8 {
                let n = out.len();
                if !(out[n - 2] == 0xff && out[n - 1] == 0xd9) {
                    out.push(0xff);
                    out.push(0xd9);
                }
            }
            out
        }
        "ip" | "udp" | "tcp" => {
            repair_ipv4_udp_packet(&mut out);
            out
        }
        "pcap" => {
            // If payload starts directly as IPv4 (e.g. fuzzshark_ip) repair it;
            // if libpcap header + Ethernet + IPv4, repair inner IPv4.
            if out.len() >= 20 && (out[0] >> 4) == 4 && out[0] >= 0x45 {
                repair_ipv4_udp_packet(&mut out);
            } else if out.len() >= 24 + 16 + 14 + 20 && out[0..4] == [0xd4, 0xc3, 0xb2, 0xa1] {
                let pkt_len = (out.len() - 40) as u32;
                out[32..36].copy_from_slice(&pkt_len.to_le_bytes());
                out[36..40].copy_from_slice(&pkt_len.to_le_bytes());
                if out[52] == 0x08 && out[53] == 0x00 {
                    repair_ipv4_udp_packet(&mut out[54..]);
                }
            }
            out
        }
        "mp4" => {
            if out.len() >= 8 {
                let declared = u32::from_be_bytes([out[0], out[1], out[2], out[3]]) as usize;
                if declared > out.len() {
                    let fixed_len = (out.len() as u32).to_be_bytes();
                    out[0..4].copy_from_slice(&fixed_len);
                }
            }
            out
        }
        "asn1" | "der" => {
            if out.len() >= 2 && out.len() <= 129 && out[0] == 0x30 {
                out[1] = (out.len() - 2) as u8;
            }
            out
        }
        "webp" | "wav" | "riff" => {
            if out.len() >= 12 && &out[0..4] == b"RIFF" {
                let riff_len = (out.len() - 8) as u32;
                out[4..8].copy_from_slice(&riff_len.to_le_bytes());
            }
            out
        }
        "tiff" | "tif" => {
            if out.len() >= 8 && (&out[0..2] == b"II" || &out[0..2] == b"MM") {
                let le = &out[0..2] == b"II";
                let magic = if le {
                    u16::from_le_bytes([out[2], out[3]])
                } else {
                    u16::from_be_bytes([out[2], out[3]])
                };
                if magic == 42 {
                    let ifd_off = if le {
                        u32::from_le_bytes([out[4], out[5], out[6], out[7]]) as usize
                    } else {
                        u32::from_be_bytes([out[4], out[5], out[6], out[7]]) as usize
                    };
                    if ifd_off >= out.len() && out.len() >= 10 {
                        let fixed = 8_u32;
                        let bytes = if le { fixed.to_le_bytes() } else { fixed.to_be_bytes() };
                        out[4..8].copy_from_slice(&bytes);
                    }
                }
            }
            out
        }
        "dns" => {
            if out.len() >= 12 && out[4] == 0 && out[5] == 0 && out.len() > 12 {
                // Ensure at least 1 question is declared when DNS question bytes exist.
                out[5] = 1;
            }
            out
        }
        "zip" => {
            if out.len() >= 22 && &out[out.len() - 22..out.len() - 18] == b"PK\x05\x06" {
                let eocd = out.len() - 22;
                let cd_off = u32::from_le_bytes([
                    out[eocd + 16],
                    out[eocd + 17],
                    out[eocd + 18],
                    out[eocd + 19],
                ]) as usize;
                if cd_off > eocd {
                    out[eocd + 16..eocd + 20].copy_from_slice(&0_u32.to_le_bytes());
                }
            }
            out
        }
        "gzip" | "gz" => {
            if out.len() >= 18 && out[0] == 0x1f && out[1] == 0x8b && out[2] == 0x08 {
                let n = out.len();
                let payload_len = n.saturating_sub(18) as u32;
                let crc = crc32_ieee(&out[10..n - 8]);
                out[n - 8..n - 4].copy_from_slice(&crc.to_le_bytes());
                out[n - 4..n].copy_from_slice(&payload_len.to_le_bytes());
            }
            out
        }
        "tar" => {
            if out.len() >= 512 {
                for b in &mut out[148..156] {
                    *b = b' ';
                }
                let sum: u32 = out[..512].iter().map(|&b| u32::from(b)).sum();
                let oct = format!("{sum:06o}\0 ");
                out[148..156].copy_from_slice(oct.as_bytes());
            }
            out
        }
        "elf" => {
            if out.len() >= 64 && &out[0..4] == b"\x7fELF" && out[4] == 2 && out[5] == 1 {
                let e_phoff = u64::from_le_bytes([
                    out[32], out[33], out[34], out[35], out[36], out[37], out[38], out[39],
                ]) as usize;
                if e_phoff > out.len() {
                    out[32..40].copy_from_slice(&0_u64.to_le_bytes());
                }
                let e_shoff = u64::from_le_bytes([
                    out[40], out[41], out[42], out[43], out[44], out[45], out[46], out[47],
                ]) as usize;
                if e_shoff > out.len() {
                    out[40..48].copy_from_slice(&0_u64.to_le_bytes());
                }
            }
            out
        }
        "pcapng" => {
            if out.len() >= 28 && out[0..4] == [0x0a, 0x0d, 0x0d, 0x0a] {
                let blen = (out.len() as u32).to_le_bytes();
                out[4..8].copy_from_slice(&blen);
                let n = out.len();
                out[n - 4..n].copy_from_slice(&blen);
            }
            out
        }
        _ => out,
    }
}

/// Ensures candidate `bytes` satisfy a harness's minimum input length gate (`min_len`)
/// while preserving format trailers/checksums via `fix_format_checksums_and_lengths`.
#[must_use]
pub fn enforce_harness_min_len(format_hint: &str, bytes: &[u8], min_len: u32) -> Vec<u8> {
    enforce_harness_len_bounds(format_hint, bytes, min_len, 0)
}

/// Enforces both harness minimum (`min_len`) and maximum (`max_len`, when >0) length gates
/// and re-synchronizes format checksums/lengths afterward.
#[must_use]
pub fn enforce_harness_len_bounds(
    format_hint: &str,
    bytes: &[u8],
    min_len: u32,
    max_len: u32,
) -> Vec<u8> {
    let min_target = (min_len as usize).min(4_096);
    let max_target = if max_len > 0 {
        (max_len as usize).max(min_target)
    } else {
        usize::MAX
    };
    if bytes.len() >= min_target && bytes.len() <= max_target {
        return bytes.to_vec();
    }
    let mut adjusted = bytes.to_vec();
    if adjusted.len() < min_target {
        adjusted.resize(min_target, 0);
    } else if adjusted.len() > max_target {
        adjusted.truncate(max_target);
    }
    fix_format_checksums_and_lengths(format_hint, &adjusted)
}

/// Deterministically splices mined dispatch constants (hex/numeric magics or ASCII tags)
/// into header/provenance offsets of `base_seed` and repairs format framing.
#[must_use]
pub fn generate_dispatch_constant_variants(
    base_seed: &[u8],
    format_hint: &str,
    dispatch_constants: &[String],
    provenance: &[ByteSpanProvenance],
    max_variants: usize,
) -> Vec<MicroSolveCandidate> {
    if dispatch_constants.is_empty() || max_variants == 0 {
        return Vec::new();
    }
    let mut offsets: Vec<usize> = provenance.iter().take(2).map(|p| p.offset).collect();
    for &default_off in &[0_usize, 2, 4, 22, 28] {
        if !offsets.contains(&default_off) {
            offsets.push(default_off);
        }
    }
    let mut out = Vec::new();
    for token in dispatch_constants.iter().take(8) {
        let trimmed = token.trim();
        let raw_bytes: Vec<u8> = if let Some(hex_body) =
            trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X"))
        {
            if let Ok(val) = u32::from_str_radix(hex_body, 16) {
                if val <= 0xffff {
                    (val as u16).to_be_bytes().to_vec()
                } else {
                    val.to_be_bytes().to_vec()
                }
            } else {
                continue;
            }
        } else if let Ok(val) = trimmed.parse::<u32>() {
            if val <= 0xffff {
                (val as u16).to_be_bytes().to_vec()
            } else {
                val.to_be_bytes().to_vec()
            }
        } else if (2..=8).contains(&trimmed.len()) && trimmed.is_ascii() {
            trimmed.as_bytes().to_vec()
        } else {
            continue;
        };

        for &off in offsets.iter().take(2) {
            if out.len() >= max_variants {
                return out;
            }
            let patched = patch_span(base_seed, off, &raw_bytes);
            let repaired = fix_format_checksums_and_lengths(format_hint, &patched);
            out.push(MicroSolveCandidate {
                label: format!("dispatch_splice_{trimmed}_at_{off}"),
                bytes: repaired,
            });
        }
    }
    out
}
