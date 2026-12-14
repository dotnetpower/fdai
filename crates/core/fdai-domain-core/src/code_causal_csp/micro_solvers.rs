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
    let Some(rhs) = branch.rhs_runtime_val else {
        return Vec::new();
    };
    let width = usize::from(branch.width_bytes).clamp(1, 8);
    let width = if span.len > 0 && span.len <= 8 {
        span.len
    } else {
        width
    };
    let op = branch.operator.trim();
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
                for _ in 0..depth {
                    v.push(b'(');
                }
                for _ in 0..depth {
                    v.push(b')');
                }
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
        "pcap" => {
            let mut pcap = Vec::new();
            pcap.extend_from_slice(&0xa1b2_c3d4_u32.to_le_bytes());
            pcap.extend_from_slice(&2_u16.to_le_bytes());
            pcap.extend_from_slice(&4_u16.to_le_bytes());
            pcap.extend_from_slice(&0_i32.to_le_bytes());
            pcap.extend_from_slice(&0_u32.to_le_bytes());
            pcap.extend_from_slice(&65535_u32.to_le_bytes());
            pcap.extend_from_slice(&1_u32.to_le_bytes());
            pcap.extend_from_slice(&0_u32.to_le_bytes());
            pcap.extend_from_slice(&0_u32.to_le_bytes());
            pcap.extend_from_slice(&14_u32.to_le_bytes());
            pcap.extend_from_slice(&14_u32.to_le_bytes());
            pcap.extend_from_slice(&[0_u8; 14]);
            pcap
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
        _ => out,
    }
}
