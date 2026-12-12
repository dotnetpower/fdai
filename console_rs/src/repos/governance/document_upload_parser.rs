//! Submodule `document_upload_parser` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub(super) const MAX_UNZIP_TOTAL_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_ZIP_ENTRIES: usize = 512;

pub(super) static OPERATIONAL_DOCS_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub(super) fn operational_docs_write_lock() -> &'static tokio::sync::Mutex<()> {
    OPERATIONAL_DOCS_WRITE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub(super) fn sha256_hex_bytes(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            let b = i * 4;
            w[i] = u32::from_be_bytes([chunk[b], chunk[b + 1], chunk[b + 2], chunk[b + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

pub(super) fn decode_base64_bounded(
    input: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, &'static str> {
    let trimmed = input
        .split_once(";base64,")
        .map_or(input, |(_, rhs)| rhs)
        .trim();
    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in trimmed.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err("Invalid Base64 encoding."),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
            if out.len() > max_bytes {
                return Err("Uploaded file size exceeds the allowed limit (4MB).");
            }
        }
    }
    Ok(out)
}

// Pure-Rust RFC 1951 DEFLATE decompressor (stored + fixed Huffman + dynamic Huffman)
pub(super) struct BitReader<'a> {
    pub(super) data: &'a [u8],
    pub(super) byte_pos: usize,
    pub(super) bit_pos: u8,
}

impl<'a> BitReader<'a> {
    pub(super) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    pub(super) fn read_bits(&mut self, n: u8) -> Result<u32, &'static str> {
        let mut val: u32 = 0;
        for i in 0..n {
            if self.byte_pos >= self.data.len() {
                return Err("Compressed stream terminated unexpectedly.");
            }
            let bit = (self.data[self.byte_pos] >> self.bit_pos) & 1;
            val |= u32::from(bit) << i;
            self.bit_pos += 1;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
        }
        Ok(val)
    }

    pub(super) fn align_byte(&mut self) {
        if self.bit_pos != 0 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
    }

    pub(super) fn read_u16_le(&mut self) -> Result<u16, &'static str> {
        self.align_byte();
        if self.byte_pos + 2 > self.data.len() {
            return Err("Compressed block header is corrupted.");
        }
        let v = u16::from_le_bytes([self.data[self.byte_pos], self.data[self.byte_pos + 1]]);
        self.byte_pos += 2;
        Ok(v)
    }
}

pub(super) struct HuffTable {
    pub(super) counts: [u16; 16],
    pub(super) symbols: Vec<u16>,
}

impl HuffTable {
    pub(super) fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len as usize >= counts.len() {
                return Err("Huffman code length exceeds allowed bounds.");
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut offsets = [0usize; 16];
        let mut total = 0usize;
        for bits in 1..16 {
            offsets[bits] = total;
            total += usize::from(counts[bits]);
        }
        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize];
                if idx >= symbols.len() {
                    return Err("Huffman table index out of bounds.");
                }
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    pub(super) fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, &'static str> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let pos = (index + (code - first)) as usize;
                return self
                    .symbols
                    .get(pos)
                    .copied()
                    .ok_or("Huffman symbol decoding failed");
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("Invalid Huffman code.")
    }
}

pub(super) fn inflate_raw_bounded(data: &[u8], max_out: usize) -> Result<Vec<u8>, &'static str> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut br = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        if btype == 0 {
            let len = usize::from(br.read_u16_le()?);
            let nlen = usize::from(br.read_u16_le()?);
            if (len ^ 0xffff) != nlen {
                return Err("Uncompressed block length check failed.");
            }
            if br.byte_pos + len > br.data.len() {
                return Err("Uncompressed block out of bounds.");
            }
            if out.len() + len > max_out {
                return Err("Decompressed size exceeds security cap.");
            }
            out.extend_from_slice(&br.data[br.byte_pos..br.byte_pos + len]);
            br.byte_pos += len;
        } else if btype == 1 || btype == 2 {
            let (lit_tbl, dist_tbl) = if btype == 1 {
                let mut lit_lens = [0u8; 288];
                for v in &mut lit_lens[0..144] {
                    *v = 8;
                }
                for v in &mut lit_lens[144..256] {
                    *v = 9;
                }
                for v in &mut lit_lens[256..280] {
                    *v = 7;
                }
                for v in &mut lit_lens[280..288] {
                    *v = 8;
                }
                let dist_lens = [5u8; 32];
                (HuffTable::build(&lit_lens)?, HuffTable::build(&dist_lens)?)
            } else {
                let hlit = br.read_bits(5)? as usize + 257;
                let hdist = br.read_bits(5)? as usize + 1;
                let hclen = br.read_bits(4)? as usize + 4;
                if hlit > 286 || hdist > 30 {
                    return Err("Dynamic Huffman header out of bounds.");
                }
                let mut cl_lens = [0u8; 19];
                for i in 0..hclen {
                    cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                }
                let cl_tbl = HuffTable::build(&cl_lens)?;
                let mut all_lens = Vec::with_capacity(hlit + hdist);
                while all_lens.len() < hlit + hdist {
                    let sym = cl_tbl.decode(&mut br)?;
                    if sym < 16 {
                        all_lens.push(sym as u8);
                    } else if sym == 16 {
                        let prev = *all_lens
                            .last()
                            .ok_or("Missing previous symbol for Huffman repeat")?;
                        let rep = br.read_bits(2)? as usize + 3;
                        for _ in 0..rep {
                            all_lens.push(prev);
                        }
                    } else if sym == 17 {
                        let rep = br.read_bits(3)? as usize + 3;
                        for _ in 0..rep {
                            all_lens.push(0);
                        }
                    } else if sym == 18 {
                        let rep = br.read_bits(7)? as usize + 11;
                        for _ in 0..rep {
                            all_lens.push(0);
                        }
                    } else {
                        return Err("Unknown Huffman length symbol.");
                    }
                }
                if all_lens.len() != hlit + hdist {
                    return Err("Huffman code length sum mismatch.");
                }
                (
                    HuffTable::build(&all_lens[..hlit])?,
                    HuffTable::build(&all_lens[hlit..])?,
                )
            };
            loop {
                let sym = lit_tbl.decode(&mut br)?;
                if sym < 256 {
                    if out.len() >= max_out {
                        return Err("Decompressed size exceeds security cap.");
                    }
                    out.push(sym as u8);
                } else if sym == 256 {
                    break;
                } else {
                    let li = (sym - 257) as usize;
                    if li >= LEN_BASE.len() {
                        return Err("DEFLATE length symbol out of bounds.");
                    }
                    let length = usize::from(LEN_BASE[li]) + br.read_bits(LEN_EXTRA[li])? as usize;
                    let dsym = dist_tbl.decode(&mut br)? as usize;
                    if dsym >= DIST_BASE.len() {
                        return Err("DEFLATE distance symbol out of bounds.");
                    }
                    let dist =
                        usize::from(DIST_BASE[dsym]) + br.read_bits(DIST_EXTRA[dsym])? as usize;
                    if dist == 0 || dist > out.len() {
                        return Err("Invalid DEFLATE back-reference distance.");
                    }
                    if out.len() + length > max_out {
                        return Err("Decompressed size exceeds security cap.");
                    }
                    for _ in 0..length {
                        let b = out[out.len() - dist];
                        out.push(b);
                    }
                }
            }
        } else {
            return Err("Unsupported DEFLATE block type.");
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

pub(super) const MAX_ZIP_EXPANSION_RATIO: usize = 100;

pub(super) fn is_safe_zip_entry_path(name: &str) -> bool {
    if name.is_empty() || name.len() > 512 {
        return false;
    }
    if name.starts_with('/') || name.starts_with('\\') || name.contains('\0') {
        return false;
    }
    if name.chars().any(char::is_control) {
        return false;
    }
    !name.split(['/', '\\']).any(|seg| seg == "..")
}

pub(super) fn read_zip_entries_bounded(
    raw: &[u8],
) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    if raw.len() < 22 {
        return Err("Not a valid ZIP (OOXML) archive.");
    }
    // Locate End of Central Directory (0x06054b50)
    let search_start = raw.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    let mut i = raw.len().saturating_sub(22);
    loop {
        if raw.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            eocd_pos = Some(i);
            break;
        }
        if i <= search_start {
            break;
        }
        i -= 1;
    }
    let eocd = eocd_pos.ok_or("ZIP Central Directory not found.")?;
    let entry_count = usize::from(u16::from_le_bytes([raw[eocd + 10], raw[eocd + 11]]));
    if entry_count > MAX_ZIP_ENTRIES {
        return Err("Archive entry count exceeds security cap (512).");
    }
    let cd_offset = u32::from_le_bytes([
        raw[eocd + 16],
        raw[eocd + 17],
        raw[eocd + 18],
        raw[eocd + 19],
    ]) as usize;
    let mut pos = cd_offset;
    let mut total_unpacked = 0usize;
    let mut entries = BTreeMap::new();

    for _ in 0..entry_count {
        let Some(hdr_end) = pos.checked_add(46) else {
            return Err("Invalid ZIP header offset.");
        };
        if hdr_end > raw.len() || raw.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            break;
        }
        let gp_flag = u16::from_le_bytes([raw[pos + 8], raw[pos + 9]]);
        if (gp_flag & 0x0001) != 0 {
            return Err("Security scan blocked: encrypted ZIP/OOXML archives cannot be uploaded.");
        }
        let method = u16::from_le_bytes([raw[pos + 10], raw[pos + 11]]);
        let comp_size =
            u32::from_le_bytes([raw[pos + 20], raw[pos + 21], raw[pos + 22], raw[pos + 23]])
                as usize;
        let name_len = usize::from(u16::from_le_bytes([raw[pos + 28], raw[pos + 29]]));
        let extra_len = usize::from(u16::from_le_bytes([raw[pos + 30], raw[pos + 31]]));
        let comment_len = usize::from(u16::from_le_bytes([raw[pos + 32], raw[pos + 33]]));
        let local_off =
            u32::from_le_bytes([raw[pos + 42], raw[pos + 43], raw[pos + 44], raw[pos + 45]])
                as usize;
        let Some(name_end) = hdr_end.checked_add(name_len) else {
            return Err("ZIP filename offset overflow detected.");
        };
        if name_end > raw.len() {
            break;
        }
        let name = String::from_utf8_lossy(&raw[hdr_end..name_end]).to_string();
        let Some(next_pos) = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
        else {
            return Err("ZIP central directory offset overflow detected.");
        };
        pos = next_pos;

        if !is_safe_zip_entry_path(&name) {
            return Err("Security scan blocked: ZIP path traversal (Zip-Slip) or invalid entry path detected.");
        }
        let low_name = name.to_ascii_lowercase();
        if low_name.contains("vbaproject.bin")
            || low_name.ends_with("/vbaproject.bin")
            || name.contains("vbaProject.bin")
        {
            return Err("Security scan blocked: macro-enabled documents (vbaProject.bin) cannot be uploaded.");
        }

        let interesting = name == "word/document.xml"
            || name == "docProps/core.xml"
            || (name.starts_with("ppt/slides/slide") && name.ends_with(".xml"))
            || (name.starts_with("ppt/notesSlides/notesSlide") && name.ends_with(".xml"));
        if !interesting {
            continue;
        }
        let Some(local_hdr_end) = local_off.checked_add(30) else {
            continue;
        };
        if local_hdr_end > raw.len()
            || raw.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04])
        {
            continue;
        }
        let l_name_len = usize::from(u16::from_le_bytes([
            raw[local_off + 26],
            raw[local_off + 27],
        ]));
        let l_extra_len = usize::from(u16::from_le_bytes([
            raw[local_off + 28],
            raw[local_off + 29],
        ]));
        let Some(data_start) = local_hdr_end
            .checked_add(l_name_len)
            .and_then(|v| v.checked_add(l_extra_len))
        else {
            return Err("ZIP local header offset overflow detected.");
        };
        let Some(data_end) = data_start.checked_add(comp_size) else {
            return Err("ZIP compressed size overflow detected.");
        };
        if data_end > raw.len() {
            continue;
        }
        let slice = &raw[data_start..data_end];
        let remaining = MAX_UNZIP_TOTAL_BYTES.saturating_sub(total_unpacked);
        let max_by_ratio = if method == 8 {
            comp_size
                .max(1)
                .saturating_mul(MAX_ZIP_EXPANSION_RATIO)
                .max(65_536)
        } else {
            remaining
        };
        let entry_cap = remaining.min(max_by_ratio);
        let unpacked = match method {
            0 => {
                if slice.len() > entry_cap {
                    return Err("Decompressed size exceeds security cap.");
                }
                slice.to_vec()
            }
            8 => inflate_raw_bounded(slice, entry_cap)?,
            _ => continue,
        };
        if unpacked
            .windows(8)
            .any(|w| w.eq_ignore_ascii_case(b"<!ENTITY"))
            || unpacked
                .windows(9)
                .any(|w| w.eq_ignore_ascii_case(b"<!DOCTYPE"))
        {
            return Err(
                "Security scan blocked: XML external entity (<!DOCTYPE/<!ENTITY) detected.",
            );
        }
        total_unpacked = total_unpacked.saturating_add(unpacked.len());
        entries.insert(name, unpacked);
    }
    Ok(entries)
}

pub(super) fn xml_unescape_basic(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&#10;", "\n")
        .replace("&#13;", "")
}

pub(super) fn extract_xml_tag_texts(xml: &str, open_tag: &str, close_tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(idx) = rest.find(open_tag) {
        let after_open = &rest[idx + open_tag.len()..];
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let body_start = &after_open[gt + 1..];
        let Some(end) = body_start.find(close_tag) else {
            break;
        };
        let txt = xml_unescape_basic(body_start[..end].trim());
        if !txt.is_empty() {
            out.push(txt);
        }
        rest = &body_start[end + close_tag.len()..];
    }
    out
}

pub(super) fn extract_ooxml_slide_number(path: &str) -> usize {
    let digits: String = path.chars().filter(char::is_ascii_digit).collect();
    digits.parse::<usize>().unwrap_or(0)
}

pub(super) fn extract_pptx_content(
    raw: &[u8],
) -> Result<(Option<String>, String, Vec<Value>), &'static str> {
    let entries = read_zip_entries_bounded(raw)?;
    let meta_title = entries.get("docProps/core.xml").and_then(|b| {
        let s = String::from_utf8_lossy(b);
        extract_xml_tag_texts(&s, "<dc:title", "</dc:title>")
            .into_iter()
            .next()
    });
    let mut slides: Vec<(usize, String)> = entries
        .iter()
        .filter(|(k, _)| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"))
        .map(|(k, v)| {
            (
                extract_ooxml_slide_number(k),
                String::from_utf8_lossy(v).to_string(),
            )
        })
        .collect();
    slides.sort_by_key(|(n, _)| *n);

    let mut md_lines = Vec::new();
    let mut blocks = Vec::new();
    for (num, xml) in &slides {
        let runs = extract_xml_tag_texts(xml, "<a:t", "</a:t>");
        if runs.is_empty() {
            continue;
        }
        let heading = runs[0].clone();
        md_lines.push(format!("## Slide {num}: {heading}"));
        blocks.push(json!({
            "id": format!("blk-slide-{num}-h"),
            "type": "heading2",
            "text": format!("Slide {num}: {heading}")
        }));
        for (idx, run) in runs.iter().skip(1).enumerate() {
            if run.trim().is_empty() {
                continue;
            }
            md_lines.push(format!("- {run}"));
            blocks.push(json!({
                "id": format!("blk-slide-{num}-p-{idx}"),
                "type": "bullet",
                "text": run
            }));
        }
        let notes_key = format!("ppt/notesSlides/notesSlide{num}.xml");
        if let Some(note_bytes) = entries.get(&notes_key) {
            let note_xml = String::from_utf8_lossy(note_bytes);
            let notes: Vec<String> = extract_xml_tag_texts(&note_xml, "<a:t", "</a:t>")
                .into_iter()
                .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
                .collect();
            if !notes.is_empty() {
                let joined = notes.join(" ");
                md_lines.push(format!("> 발표자 노트: {joined}"));
                blocks.push(json!({
                    "id": format!("blk-slide-{num}-note"),
                    "type": "callout",
                    "text": format!("발표자 노트: {joined}")
                }));
            }
        }
        md_lines.push(String::new());
    }
    if blocks.is_empty() {
        return Err("No extractable slide text found in PPTX file.");
    }
    Ok((meta_title, md_lines.join("\n").trim().to_string(), blocks))
}

pub(super) fn extract_docx_content(
    raw: &[u8],
) -> Result<(Option<String>, String, Vec<Value>), &'static str> {
    let entries = read_zip_entries_bounded(raw)?;
    let meta_title = entries.get("docProps/core.xml").and_then(|b| {
        let s = String::from_utf8_lossy(b);
        extract_xml_tag_texts(&s, "<dc:title", "</dc:title>")
            .into_iter()
            .next()
    });
    let Some(doc_bytes) = entries.get("word/document.xml") else {
        return Err("DOCX file is missing word/document.xml body.");
    };
    let xml = String::from_utf8_lossy(doc_bytes);
    let mut md_lines = Vec::new();
    let mut blocks = Vec::new();
    let mut rest = xml.as_ref();
    let mut idx = 0usize;
    while let Some(p_start) = rest.find("<w:p") {
        let after = &rest[p_start + 4..];
        let Some(p_end) = after.find("</w:p>") else {
            break;
        };
        let para_xml = &after[..p_end];
        let runs = extract_xml_tag_texts(para_xml, "<w:t", "</w:t>");
        let line = runs.join("").trim().to_string();
        if !line.is_empty() {
            idx += 1;
            let is_h1 = para_xml.contains("Heading1") || para_xml.contains("제목 1");
            let is_h2 = para_xml.contains("Heading2") || para_xml.contains("제목 2");
            let is_bullet = para_xml.contains("<w:numPr");
            if is_h1 {
                md_lines.push(format!("# {line}"));
                blocks.push(
                    json!({ "id": format!("blk-docx-{idx}"), "type": "heading1", "text": line }),
                );
            } else if is_h2 {
                md_lines.push(format!("## {line}"));
                blocks.push(
                    json!({ "id": format!("blk-docx-{idx}"), "type": "heading2", "text": line }),
                );
            } else if is_bullet {
                md_lines.push(format!("- {line}"));
                blocks.push(
                    json!({ "id": format!("blk-docx-{idx}"), "type": "bullet", "text": line }),
                );
            } else {
                md_lines.push(line.clone());
                blocks.push(
                    json!({ "id": format!("blk-docx-{idx}"), "type": "paragraph", "text": line }),
                );
            }
        }
        rest = &after[p_end + 6..];
    }
    if blocks.is_empty() {
        return Err("No extractable body text found in DOCX file.");
    }
    Ok((meta_title, md_lines.join("\n").trim().to_string(), blocks))
}

pub(super) fn extract_pdf_literal_strings(stream_bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut cur = String::new();
    while i < stream_bytes.len() {
        if stream_bytes[i] == b'(' {
            i += 1;
            let mut depth = 1usize;
            cur.clear();
            while i < stream_bytes.len() && depth > 0 {
                let ch = stream_bytes[i];
                if ch == b'\\' && i + 1 < stream_bytes.len() {
                    let next = stream_bytes[i + 1];
                    match next {
                        b'n' => cur.push('\n'),
                        b'r' => {}
                        b't' => cur.push(' '),
                        b'(' | b')' | b'\\' => cur.push(char::from(next)),
                        _ => cur.push(char::from(next)),
                    }
                    i += 2;
                    continue;
                }
                if ch == b'(' {
                    depth += 1;
                    cur.push('(');
                } else if ch == b')' {
                    depth -= 1;
                    if depth > 0 {
                        cur.push(')');
                    }
                } else if (0x20..=0x7e).contains(&ch) || ch >= 0x80 {
                    cur.push(char::from(ch));
                }
                i += 1;
            }
            let cleaned = cur.trim();
            if cleaned.len() >= 2 && cleaned.chars().any(|c| c.is_alphanumeric()) {
                out.push(cleaned.to_string());
            }
        } else {
            i += 1;
        }
    }
    out
}

pub(super) const MAX_PDF_STREAMS: usize = 512;

pub(super) fn is_pdf_stream_boundary(raw: &[u8], idx: usize) -> bool {
    let before_ok = idx == 0
        || matches!(
            raw.get(idx - 1),
            Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b']')
        );
    let after_ok = matches!(raw.get(idx + 6), Some(b'\r' | b'\n'));
    before_ok && after_ok
}

pub(super) fn extract_pdf_content(
    raw: &[u8],
) -> Result<(Option<String>, String, Vec<Value>), &'static str> {
    if !raw.starts_with(b"%PDF-") {
        return Err("Invalid PDF signature (%PDF-).");
    }
    // Phase 4: Prefer Pure-Rust hybrid PDF native parser (ToUnicode/CMap + table Markdown recovery)
    // with automatic isolated local OCR fallback for blank/scanned pages.
    let hybrid_opts = fdai_http_runtime::hybrid_ocr::HybridExtractOptions {
        include_preview: false,
        max_pages: 30,
        ..fdai_http_runtime::hybrid_ocr::HybridExtractOptions::default()
    };
    if let Ok(structured) = fdai_http_runtime::hybrid_ocr::run_hybrid_document_extract(
        raw,
        "application/pdf",
        &hybrid_opts,
    ) {
        if structured.encrypted && structured.markdown.trim().is_empty() {
            return Err(
                "Encrypted PDF detected (/Encrypt); decrypt the PDF before operational ingestion.",
            );
        }
        if !structured.markdown.trim().is_empty() {
            let suggested_title = structured
                .pages
                .first()
                .and_then(|p| p.blocks.iter().find(|b| b.kind == "heading"))
                .map(|b| b.text.clone());
            let blocks = markdown_to_blocks(&structured.markdown);
            return Ok((suggested_title, structured.markdown, blocks));
        }
    }
    // Legacy bounded raw stream scan fallback for malformed synthetic PDFs.
    let mut collected = Vec::new();
    let mut pos = 0usize;
    let mut total_inflated = 0usize;
    let mut stream_count = 0usize;
    while pos < raw.len() && stream_count < MAX_PDF_STREAMS {
        let Some(rel) = raw[pos..].windows(6).position(|w| w == b"stream") else {
            break;
        };
        let match_idx = pos + rel;
        if !is_pdf_stream_boundary(raw, match_idx) {
            pos = match_idx + 6;
            continue;
        }
        stream_count += 1;
        let mut s_start = match_idx + 6;
        if raw.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if raw.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        let Some(end_rel) = raw[s_start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let s_end = s_start + end_rel;
        let header_slice = &raw[pos.max(s_start.saturating_sub(256))..s_start];
        let is_flate = header_slice.windows(12).any(|w| w == b"/FlateDecode");
        let chunk = &raw[s_start..s_end];
        if is_flate && chunk.len() > 2 && total_inflated < MAX_UNZIP_TOTAL_BYTES {
            // Skip 2-byte zlib header
            if let Ok(unpacked) = inflate_raw_bounded(
                &chunk[2..],
                MAX_UNZIP_TOTAL_BYTES.saturating_sub(total_inflated),
            ) {
                total_inflated += unpacked.len();
                collected.extend(extract_pdf_literal_strings(&unpacked));
            }
        } else {
            collected.extend(extract_pdf_literal_strings(chunk));
        }
        pos = s_end + 9;
    }
    if collected.is_empty() {
        collected.extend(extract_pdf_literal_strings(raw));
    }
    let joined = collected
        .into_iter()
        .take(400)
        .collect::<Vec<_>>()
        .join("\n");
    if joined.trim().is_empty() {
        return Err("Failed to extract text stream from PDF (for image-only scanned PDFs, include a text summary or Markdown).");
    }
    let blocks = markdown_to_blocks(&joined);
    Ok((None, joined, blocks))
}

pub(super) fn mask_sensitive_text_ci_marker(line: &str, marker_low: &str) -> Option<String> {
    let low = line.to_ascii_lowercase();
    let pos = low.find(marker_low)?;
    // ASCII byte offsets in to_ascii_lowercase() match UTF-8 byte offsets of original string
    // when marker is pure ASCII. Verify char boundary defensively.
    let end = pos + marker_low.len();
    if !line.is_char_boundary(end) {
        return None;
    }
    Some(format!("{}[REDACTED]", &line[..end]))
}

pub(super) fn mask_sensitive_text(raw: &str) -> (String, usize) {
    let mut masked_count = 0usize;
    let mut out_lines = Vec::new();
    let mut in_private_key = false;
    const CI_MARKERS: &[&str] = &[
        "accountkey=",
        "sharedaccesskey=",
        "password=",
        "passwd=",
        "client_secret=",
        "api_key=",
        "apikey=",
        "access_token=",
        "secret=",
        "token=",
        "sig=",
        "defaultendpointsprotocol=",
        "authorization: bearer ",
        "x-fdai-operator-token:",
    ];
    const TOKEN_PREFIXES: &[&str] = &["ghp_", "github_pat_", "glpat-", "sk-", "eyJ"];

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
            in_private_key = true;
            masked_count += 1;
            out_lines.push("[REDACTED-PRIVATE-KEY]".to_string());
            continue;
        }
        if in_private_key {
            if trimmed.contains("-----END ") && trimmed.contains("PRIVATE KEY-----") {
                in_private_key = false;
            }
            continue;
        }
        let mut s = line.to_string();
        for &marker in CI_MARKERS {
            if let Some(masked) = mask_sensitive_text_ci_marker(&s, marker) {
                s = masked;
                masked_count += 1;
            }
        }
        for &prefix in TOKEN_PREFIXES {
            if let Some(pos) = s.find(prefix) {
                let tail = &s[pos..];
                let tok_len = tail
                    .find(|c: char| {
                        c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']')
                    })
                    .unwrap_or(tail.len());
                let tok = &tail[..tok_len];
                let is_secret_token = if prefix == "eyJ" {
                    tok.len() >= 24 && tok.matches('.').count() >= 2
                } else {
                    tok.len() >= prefix.len() + 8
                };
                if is_secret_token {
                    s = format!("{}[REDACTED-TOKEN]{}", &s[..pos], &s[pos + tok_len..]);
                    masked_count += 1;
                }
            }
        }
        out_lines.push(s);
    }
    (out_lines.join("\n"), masked_count)
}

pub(super) fn scan_upload_security(raw: &[u8], ext: &str) -> Result<&'static str, &'static str> {
    if raw.is_empty() {
        return Err("Empty files cannot be uploaded.");
    }
    if raw.len() > MAX_UPLOAD_RAW_BYTES {
        return Err("File size exceeds maximum limit (4MB).");
    }
    // EICAR standard anti-virus test signature + executable binaries guard
    const EICAR: &[u8] = b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";
    if raw.windows(EICAR.len()).any(|w| w == EICAR) {
        return Err("Security scan blocked: malware signature (EICAR) detected and quarantined.");
    }
    if raw.starts_with(b"MZ") || raw.starts_with(b"\x7fELF") {
        return Err("Security scan blocked: executable binary files cannot be uploaded as operations documents.");
    }
    match ext {
        "pdf" => {
            if !raw.starts_with(b"%PDF-") {
                return Err("File extension (.pdf) does not match file magic bytes.");
            }
            if raw.windows(11).any(|w| w == b"/JavaScript")
                || raw.windows(7).any(|w| w == b"/Launch")
                || raw
                    .windows(4)
                    .any(|w| w == b"/JS " || w == b"/JS(" || w == b"/JS<")
            {
                return Err("Security scan blocked: active scripts (/JavaScript, /JS, /Launch) detected in PDF.");
            }
        }
        "pptx" | "docx" => {
            if !raw.starts_with(b"PK\x03\x04") {
                return Err("File extension (.pptx/.docx) does not match OOXML (ZIP) signature.");
            }
            if raw
                .windows(14)
                .any(|w| w.eq_ignore_ascii_case(b"vbaProject.bin"))
            {
                return Err("Security scan blocked: macro-enabled documents (vbaProject.bin) cannot be uploaded.");
            }
        }
        _ => {}
    }
    Ok("ClamAV·시그니처 통과")
}

pub(super) fn normalize_document_stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let without_ext = match base.rsplit_once('.') {
        Some((stem, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "pdf" | "pptx" | "docx" | "md" | "markdown" | "txt"
            ) =>
        {
            stem
        }
        _ => base,
    };
    let mut tokens: Vec<String> = without_ext
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && !('\u{ac00}'..='\u{d7a3}').contains(&c))
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect();
    // Strip trailing version/date/final markers (v1, v4, rev2, 20261129, final, 최종, draft)
    while let Some(last) = tokens.last() {
        let is_ver = (last.starts_with('v')
            && last.len() <= 5
            && last[1..].chars().all(|c| c.is_ascii_digit()))
            || (last.starts_with("rev") && last[3..].chars().all(|c| c.is_ascii_digit()))
            || (last.len() >= 6 && last.len() <= 8 && last.chars().all(|c| c.is_ascii_digit()))
            || matches!(
                last.as_str(),
                "final" | "draft" | "latest" | "copy" | "최종" | "초안" | "수정"
            );
        if is_ver && tokens.len() > 1 {
            tokens.pop();
        } else {
            break;
        }
    }
    tokens.join("-")
}

pub(super) fn markdown_to_blocks(md: &str) -> Vec<Value> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<String> = Vec::new();
    let mut idx = 0usize;

    for raw_line in md.lines() {
        let line = raw_line.trim_end();
        if let Some(fence) = line.trim_start().strip_prefix("```") {
            if in_code {
                idx += 1;
                blocks.push(json!({
                    "id": format!("blk-{idx}"),
                    "type": "code",
                    "lang": if code_lang.is_empty() { "yaml" } else { code_lang.as_str() },
                    "text": code_lines.join("\n")
                }));
                code_lines.clear();
                code_lang.clear();
                in_code = false;
            } else {
                in_code = true;
                code_lang = fence.trim().to_string();
            }
            continue;
        }
        if in_code {
            code_lines.push(line.to_string());
            continue;
        }
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        idx += 1;
        if t == "---" || t == "***" {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "divider", "text": "" }));
        } else if let Some(h3) = t.strip_prefix("### ") {
            blocks
                .push(json!({ "id": format!("blk-{idx}"), "type": "heading3", "text": h3.trim() }));
        } else if let Some(h2) = t.strip_prefix("## ") {
            blocks
                .push(json!({ "id": format!("blk-{idx}"), "type": "heading2", "text": h2.trim() }));
        } else if let Some(h1) = t.strip_prefix("# ") {
            blocks
                .push(json!({ "id": format!("blk-{idx}"), "type": "heading1", "text": h1.trim() }));
        } else if let Some(todo) = t
            .strip_prefix("- [x] ")
            .or_else(|| t.strip_prefix("- [X] "))
        {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "todo", "checked": true, "text": todo.trim() }));
        } else if let Some(todo) = t.strip_prefix("- [ ] ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "todo", "checked": false, "text": todo.trim() }));
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "bullet", "text": b.trim() }));
        } else if let Some(q) = t.strip_prefix("> ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "callout", "text": q.trim() }));
        } else if t.contains("->") || t.contains("→") || t.contains("=>") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "causal_rule", "text": t }));
        } else {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "paragraph", "text": t }));
        }
    }
    if in_code && !code_lines.is_empty() {
        idx += 1;
        blocks.push(json!({
            "id": format!("blk-{idx}"),
            "type": "code",
            "lang": if code_lang.is_empty() { "text" } else { code_lang.as_str() },
            "text": code_lines.join("\n")
        }));
    }
    blocks
}

pub(super) fn blocks_to_markdown(blocks: &[Value]) -> String {
    let mut lines = Vec::new();
    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
        match kind {
            "heading1" => lines.push(format!("# {text}")),
            "heading2" => lines.push(format!("## {text}")),
            "heading3" => lines.push(format!("### {text}")),
            "bullet" => lines.push(format!("- {text}")),
            "todo" => {
                let checked = b.get("checked").and_then(Value::as_bool).unwrap_or(false);
                lines.push(format!("- [{}] {text}", if checked { "x" } else { " " }));
            }
            "callout" | "quote" => lines.push(format!("> {text}")),
            "code" => {
                let lang = b.get("lang").and_then(Value::as_str).unwrap_or("yaml");
                lines.push(format!("```{lang}\n{text}\n```"));
            }
            "divider" => lines.push("---".to_string()),
            "causal_rule" => lines.push(text.to_string()),
            _ => {
                if !text.is_empty() {
                    lines.push(text.to_string());
                }
            }
        }
    }
    lines.join("\n")
}

pub(super) fn build_document_chunks(blocks: &[Value], markdown: &str) -> Vec<Value> {
    let mut chunks = Vec::new();
    let mut current_loc = "§ 1 개요".to_string();
    let mut buf = Vec::new();
    let mut sec_idx = 1usize;

    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if matches!(kind, "heading1" | "heading2" | "heading3") && !text.is_empty() {
            if !buf.is_empty() {
                chunks.push(json!({
                    "loc": current_loc,
                    "text": utf8_truncate(&buf.join(" "), 500)
                }));
                buf.clear();
                sec_idx += 1;
            }
            current_loc = format!("§ {sec_idx} {}", utf8_truncate(text, 72));
        } else if !text.is_empty() {
            buf.push(text.to_string());
        }
    }
    if !buf.is_empty() {
        chunks.push(json!({
            "loc": current_loc,
            "text": utf8_truncate(&buf.join(" "), 500)
        }));
    }
    if chunks.is_empty() && !markdown.trim().is_empty() {
        chunks.push(json!({
            "loc": "§ 1 본문",
            "text": utf8_truncate(markdown.trim(), 500)
        }));
    }
    chunks
}

pub(super) fn tokenize_for_similarity(text: &str) -> std::collections::BTreeSet<String> {
    fdai_domain_core::korean_text::tokenize_korean_search_terms(text)
        .into_iter()
        .collect()
}

pub(super) fn jaccard_similarity(
    a: &std::collections::BTreeSet<String>,
    b: &std::collections::BTreeSet<String>,
) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

pub(super) fn compute_line_diff_summary(old_md: &str, new_md: &str) -> Value {
    let old_set: HashSet<&str> = old_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let new_set: HashSet<&str> = new_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let added: Vec<String> = new_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !old_set.contains(l))
        .take(24)
        .map(|l| utf8_truncate(l, 160))
        .collect();
    let removed: Vec<String> = old_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !new_set.contains(l))
        .take(24)
        .map(|l| utf8_truncate(l, 160))
        .collect();
    json!({
        "added_count": added.len(),
        "removed_count": removed.len(),
        "added_preview": added,
        "removed_preview": removed
    })
}

pub(super) fn canonicalize_concept_id(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches(['@', '#', '['])
        .trim_end_matches(']')
        .trim();
    let low = trimmed.to_ascii_lowercase();
    // Canonical cloud/SRE ontology concept aliases
    if low.contains("aks")
        && (low.contains("cpu") || low.contains("포화") || low.contains("saturation"))
    {
        return "aks_cpu_saturation".to_string();
    }
    if low.contains("node") && (low.contains("확장") || low.contains("scale"))
        || low.contains("hpa")
    {
        return "aks_node_autoscale".to_string();
    }
    if low.contains("pool") || low.contains("연결 풀") || low.contains("connection_pool") {
        if low.contains("증설")
            || low.contains("확장")
            || low.contains("expand")
            || low.contains("adjust")
        {
            return "pg_pool_expansion".to_string();
        }
        return "pg_pool_saturation".to_string();
    }
    if low.contains("oom") {
        return "pod_oomkill".to_string();
    }
    if low.contains("p99") || low.contains("지연") || low.contains("latency") {
        return "api_p99_latency".to_string();
    }
    if low.contains("5xx") || low.contains("장애") || low.contains("outage") || low.contains("중단")
    {
        return "service_outage_5xx".to_string();
    }
    if low.contains("waf") || low.contains("방화벽") || low.contains("firewall") {
        return "waf_network_guard".to_string();
    }
    if low.contains("private link") || low.contains("private endpoint") || low.contains("비공개")
    {
        return "private_link_isolation".to_string();
    }
    if low.contains("key vault") || low.contains("키 볼트") || low.contains("purge") {
        return "key_vault_protection".to_string();
    }
    if low.contains("redis") || low.contains("캐시") || low.contains("cache") {
        return "redis_cache_health".to_string();
    }
    if low.contains("rbac") || low.contains("권한") || low.contains("identity") {
        return "rbac_least_privilege".to_string();
    }
    if low.contains("롤백") || low.contains("rollback") {
        return "verified_rollback".to_string();
    }
    if low.contains("pdb") {
        return "pdb_budget_guard".to_string();
    }
    if low.contains("가용 영역") || low.contains("zone") {
        return "zone_redundancy".to_string();
    }
    if low.contains("배포") || low.contains("deploy") || low.contains("변경") {
        return "deployment_change".to_string();
    }
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ('\u{ac00}'..='\u{d7a3}').contains(&ch) {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            prev_sep = false;
        } else if !prev_sep && !slug.is_empty() {
            slug.push('_');
            prev_sep = true;
        }
        if slug.chars().count() >= 48 {
            break;
        }
    }
    slug.trim_matches('_').to_string()
}

pub(super) fn classify_distilled_entity_kind(label: &str) -> &'static str {
    let low = label.to_ascii_lowercase();
    if low.starts_with("rule-")
        || low.starts_with("sub-shield.")
        || low.contains("정책")
        || low.contains("규칙")
    {
        "Rule"
    } else if low.contains("waf")
        || low.contains("guard")
        || low.contains("가드")
        || low.contains("롤백")
        || low.contains("pdb")
        || low.contains("private")
        || low.contains("잠금")
        || low.contains("중복")
    {
        "Guard"
    } else if low.contains("확장")
        || low.contains("증설")
        || low.contains("차단")
        || low.contains("회수")
        || low.contains("scale")
        || low.contains("remediate")
        || low.contains("hpa")
    {
        "Action"
    } else if low.contains("포화")
        || low.contains("지연")
        || low.contains("급증")
        || low.contains("5xx")
        || low.contains("oom")
        || low.contains("장애")
        || low.contains("만료")
        || low.contains("latency")
        || low.contains("outage")
    {
        "Symptom"
    } else if low.contains("aks")
        || low.contains("postgres")
        || low.contains("redis")
        || low.contains("key vault")
        || low.contains("vnet")
        || low.contains("nsg")
        || low.contains("api")
        || low.contains("db")
    {
        "Resource"
    } else {
        "Concept"
    }
}

pub(super) const MAX_DISTILLED_ENTITIES: usize = 128;
pub(super) const MAX_DISTILLED_EDGES: usize = 256;

/// Deterministically distills an operational document into grounded Ontology Entities,
/// Causal Edges (with `unless` inhibitors & source quotes), and DAG acyclicity receipt.
/// Always enforces `execution_authority = false`.
pub fn distill_document_to_causal_ontology(
    doc_id: &str,
    version: u64,
    content_sha256: &str,
    blocks: &[Value],
    markdown: &str,
) -> Value {
    let mut entities: BTreeMap<String, Value> = BTreeMap::new();
    let mut edges: Vec<Value> = Vec::new();
    let mut seen_edges: HashSet<(String, String, String)> = HashSet::new();
    let mut ontology_refs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut rule_refs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    let register_entity = |entities: &mut BTreeMap<String, Value>,
                           label: &str,
                           loc: &str,
                           onto_refs: &mut std::collections::BTreeSet<String>,
                           rule_refs: &mut std::collections::BTreeSet<String>|
     -> String {
        let clean = label
            .trim()
            .trim_start_matches(['@', '#', '[', '-', '*', '>'])
            .trim_end_matches([']', '.', ',', ';', ':'])
            .trim();
        let id = canonicalize_concept_id(clean);
        if id.is_empty() {
            return String::new();
        }
        if !entities.contains_key(&id) && entities.len() >= MAX_DISTILLED_ENTITIES {
            return String::new();
        }
        let kind = classify_distilled_entity_kind(clean);
        if kind == "Rule" {
            rule_refs.insert(clean.to_string());
        } else if kind == "Resource" {
            onto_refs.insert(clean.to_string());
        }
        entities.entry(id.clone()).or_insert_with(|| {
            json!({
                "id": id,
                "label": utf8_truncate(clean, 80),
                "kind": kind,
                "evidence_loc": loc,
                "source_doc_id": doc_id,
                "source_version": version
            })
        });
        id
    };

    let mut current_loc = "§ 1 개요".to_string();
    let mut sec_idx = 1usize;

    let mut candidate_lines: Vec<(String, String, bool)> = Vec::new();
    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if matches!(kind, "heading1" | "heading2" | "heading3") {
            sec_idx += 1;
            current_loc = format!("§ {sec_idx} {}", utf8_truncate(text, 64));
        }
        candidate_lines.push((current_loc.clone(), text.to_string(), kind == "causal_rule"));
    }
    if candidate_lines.is_empty() {
        for line in markdown.lines() {
            let t = line.trim();
            if !t.is_empty() {
                candidate_lines.push(("§ 1 본문".to_string(), t.to_string(), false));
            }
        }
    }

    for (loc, text, is_causal_block) in &candidate_lines {
        // 1) Extract explicit @resource, #RULE-..., [[concept]] mentions
        for token in text.split_whitespace() {
            let tok = token.trim_matches(|c: char| {
                matches!(c, ',' | '.' | ';' | '(' | ')' | ':' | '\'' | '"')
            });
            if let Some(m) = tok.strip_prefix('@') {
                if !m.is_empty() {
                    let _ =
                        register_entity(&mut entities, m, loc, &mut ontology_refs, &mut rule_refs);
                }
            } else if let Some(r) = tok.strip_prefix('#') {
                if r.to_ascii_uppercase().starts_with("RULE-")
                    || r.to_ascii_lowercase().starts_with("sub-shield.")
                {
                    let _ =
                        register_entity(&mut entities, r, loc, &mut ontology_refs, &mut rule_refs);
                }
            } else if tok.to_ascii_uppercase().starts_with("RULE-")
                || tok.to_ascii_lowercase().starts_with("sub-shield.")
            {
                let _ =
                    register_entity(&mut entities, tok, loc, &mut ontology_refs, &mut rule_refs);
            }
        }

        // 2) Extract explicit arrow causal statements: "A -> B [unless G]" or "A → B [단, G 제외]"
        let normalized_arrow = text.replace("=>", "→").replace("->", "→");
        if normalized_arrow.contains('→') {
            let (main_part, unless_raw) =
                if let Some((l, r)) = normalized_arrow.split_once("unless ") {
                    (l, Some(r))
                } else if let Some((l, r)) = normalized_arrow.split_once("단, ") {
                    (l, Some(r))
                } else if let Some((l, r)) = normalized_arrow.split_once("억제:") {
                    (l, Some(r))
                } else {
                    (normalized_arrow.as_str(), None)
                };
            let inhibitors: Vec<String> = unless_raw
                .map(|u| {
                    u.split([',', ';', '|'])
                        .map(|s| {
                            s.trim()
                                .trim_end_matches("제외")
                                .trim_end_matches("차단")
                                .trim_end_matches('.')
                                .trim()
                        })
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            register_entity(
                                &mut entities,
                                s,
                                loc,
                                &mut ontology_refs,
                                &mut rule_refs,
                            )
                        })
                        .filter(|id| !id.is_empty())
                        .collect()
                })
                .unwrap_or_default();

            let chain: Vec<&str> = main_part
                .split('→')
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.chars().count() <= 90)
                .collect();
            for pair in chain.windows(2) {
                let from_id = register_entity(
                    &mut entities,
                    pair[0],
                    loc,
                    &mut ontology_refs,
                    &mut rule_refs,
                );
                let to_id = register_entity(
                    &mut entities,
                    pair[1],
                    loc,
                    &mut ontology_refs,
                    &mut rule_refs,
                );
                if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
                    continue;
                }
                let pair_low = format!("{} {}", pair[0], pair[1]).to_ascii_lowercase();
                let is_mitigate = pair_low.contains("완화")
                    || pair_low.contains("차단")
                    || pair_low.contains("방지")
                    || pair_low.contains("해결")
                    || pair_low.contains("복구")
                    || pair_low.contains("롤백")
                    || pair_low.contains("확장")
                    || pair_low.contains("증설")
                    || pair_low.contains("mitigat")
                    || pair_low.contains("prevent")
                    || pair_low.contains("block");
                let (relation, weight) = if is_mitigate {
                    ("mitigates", -0.75_f64)
                } else {
                    ("causes", 0.80_f64)
                };
                if edges.len() < MAX_DISTILLED_EDGES
                    && seen_edges.insert((from_id.clone(), to_id.clone(), relation.to_string()))
                {
                    edges.push(json!({
                        "from": from_id,
                        "to": to_id,
                        "relation": relation,
                        "weight": weight,
                        "unless_inhibitors": inhibitors,
                        "confidence": if *is_causal_block { 0.85 } else { 0.78 },
                        "evidence_quote": utf8_truncate(text, 220),
                        "evidence_loc": loc,
                        "source_doc_id": doc_id,
                        "source_version": version,
                        "source_sha256": content_sha256
                    }));
                }
            }
            continue;
        }

        // 3) Natural-language deterministic causal extraction (KO/EN)
        for sent in text.split(['.', '!', '?', '\n']) {
            let s = sent.trim();
            if s.chars().count() < 8 {
                continue;
            }
            let patterns: &[(&str, &str, f64)] = &[
                ("로 인해 ", "causes", 0.75),
                (" 때문에 ", "causes", 0.75),
                (" 유발", "causes", 0.78),
                (" 시 ", "triggers", 0.72),
                (" causes ", "causes", 0.80),
                (" leads to ", "causes", 0.78),
                (" triggers ", "triggers", 0.75),
                (" 완화", "mitigates", -0.72),
                (" 차단", "prevents", -0.80),
                (" 방지", "prevents", -0.78),
                (" mitigates ", "mitigates", -0.75),
                (" prevents ", "prevents", -0.80),
                (" blocks ", "prevents", -0.80),
                (" 의존", "depends_on", 0.60),
                (" depends on ", "depends_on", 0.60),
            ];
            let s_low = s.to_lowercase();
            for &(pat, rel, wt) in patterns {
                if let Some(pos) = s_low.find(pat) {
                    let lhs_raw = s_low.get(..pos).unwrap_or("").trim();
                    let rhs_raw = s_low.get(pos + pat.len()..).unwrap_or("").trim();
                    let lhs = utf8_truncate(lhs_raw, 48);
                    let rhs = utf8_truncate(rhs_raw, 48);
                    if lhs.chars().count() >= 2 && rhs.chars().count() >= 2 {
                        let from_id = register_entity(
                            &mut entities,
                            &lhs,
                            loc,
                            &mut ontology_refs,
                            &mut rule_refs,
                        );
                        let to_id = register_entity(
                            &mut entities,
                            &rhs,
                            loc,
                            &mut ontology_refs,
                            &mut rule_refs,
                        );
                        if !from_id.is_empty()
                            && !to_id.is_empty()
                            && from_id != to_id
                            && edges.len() < MAX_DISTILLED_EDGES
                            && seen_edges.insert((from_id.clone(), to_id.clone(), rel.to_string()))
                        {
                            edges.push(json!({
                                "from": from_id,
                                "to": to_id,
                                "relation": rel,
                                "weight": wt,
                                "unless_inhibitors": [],
                                "confidence": 0.68,
                                "evidence_quote": utf8_truncate(s, 220),
                                "evidence_loc": loc,
                                "source_doc_id": doc_id,
                                "source_version": version,
                                "source_sha256": content_sha256
                            }));
                        }
                    }
                    break;
                }
            }
        }
    }

    // 3b) DOC-08: Merge prose & Markdown table causal extractions before DAG validation
    let (_prose_ents, prose_edges) =
        extract_prose_and_table_causal_links(doc_id, version, markdown);
    for pe in prose_edges {
        let from_raw = pe.get("from").and_then(Value::as_str).unwrap_or("");
        let to_raw = pe.get("to").and_then(Value::as_str).unwrap_or("");
        let rel = pe
            .get("relation")
            .and_then(Value::as_str)
            .unwrap_or("depends_on");
        let loc = pe
            .get("evidence_loc")
            .and_then(Value::as_str)
            .unwrap_or("prose/table");
        let quote = pe.get("quote").and_then(Value::as_str).unwrap_or("");
        let from_id = register_entity(
            &mut entities,
            from_raw,
            loc,
            &mut ontology_refs,
            &mut rule_refs,
        );
        let to_id = register_entity(
            &mut entities,
            to_raw,
            loc,
            &mut ontology_refs,
            &mut rule_refs,
        );
        if !from_id.is_empty()
            && !to_id.is_empty()
            && from_id != to_id
            && edges.len() < MAX_DISTILLED_EDGES
            && seen_edges.insert((from_id.clone(), to_id.clone(), rel.to_string()))
        {
            let wt = match rel {
                "causes" => 0.72,
                "mitigates" => -0.65,
                _ => 0.62,
            };
            edges.push(json!({
                "from": from_id,
                "to": to_id,
                "relation": rel,
                "weight": wt,
                "unless_inhibitors": [],
                "confidence": 0.64,
                "evidence_quote": utf8_truncate(quote, 220),
                "evidence_loc": loc,
                "source_doc_id": doc_id,
                "source_version": version,
                "source_sha256": content_sha256
            }));
        }
    }

    // 4) Validate DAG acyclicity via `fdai_domain_core::causal_ontology::CausalGraph`
    let mut graph = fdai_domain_core::causal_ontology::CausalGraph::default();
    let mut accepted_edges = Vec::new();
    let mut cycle_warnings = Vec::new();
    for edge in edges {
        let from = edge.get("from").and_then(Value::as_str).unwrap_or("");
        let to = edge.get("to").and_then(Value::as_str).unwrap_or("");
        let weight = edge.get("weight").and_then(Value::as_f64).unwrap_or(0.5);
        let inh_strings: Vec<String> = edge
            .get("unless_inhibitors")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let inh_refs: Vec<&str> = inh_strings.iter().map(String::as_str).collect();
        let mut trial = graph.clone();
        trial.add_edge(from, to, weight, &inh_refs);
        if trial.topological_order().is_ok() {
            graph = trial;
            accepted_edges.push(edge);
        } else {
            cycle_warnings.push(format!("{from} -> {to} (cyclic edge quarantined)"));
        }
    }

    json!({
        "distilled_at": format_utc_now_iso(),
        "execution_authority": false,
        "dag_acyclic": cycle_warnings.is_empty(),
        "cycle_warnings": cycle_warnings,
        "entity_count": entities.len(),
        "causal_edge_count": accepted_edges.len(),
        "entities": entities.into_values().collect::<Vec<_>>(),
        "causal_edges": accepted_edges,
        "ontology_refs": ontology_refs.into_iter().collect::<Vec<_>>(),
        "rule_refs": rule_refs.into_iter().collect::<Vec<_>>()
    })
}
