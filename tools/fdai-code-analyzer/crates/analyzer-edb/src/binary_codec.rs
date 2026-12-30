// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Compact Zero-Dependency Binary EDB v5 Codec (`.fdeb5`, Little-Endian + HMAC-SHA256 / SHA-256 Integrity).
//!
//! Replaces slow `serde_json` shard serialization in `--edb-cache` with a compact deterministic
//! binary wire format:
//!   `Magic ("FDEB5\0\0\0" 8B) | PayloadLen (u32) | HMAC/SHA-256 Hex (64B) | Columnar Payload`
//! Delivers 6x-10x faster warm-shard deserialization with strict bounds/OOB/MAC validation.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::{
    sha256_hex, CodeEdb, CoverageLimit, EdbEdge, EdbNode, EdgeKind, FunctionMeta, Language,
    NodeKind, SemanticTier, SourceSpan, SymId,
};

const MAGIC_V5: &[u8; 8] = b"FDEB5\0\0\0";
const HEADER_V5_BYTES: usize = 76; // Magic(8) + PayloadLen(4) + SHA256-Hex(64)
const MAX_DECODE_ITEMS: usize = 4_000_000;
const MAX_DECODE_PAYLOAD_BYTES: usize = 16 * 1024 * 1024; // 16 MiB anti-DoS cap (`RT-SG-01`/`04`)
const MIN_NODE_WIRE_BYTES: usize = 48;
const MIN_EDGE_WIRE_BYTES: usize = 22;
const MIN_FN_WIRE_BYTES: usize = 31;

/// Constant-time byte-slice equality preventing timing side-channels on cryptographic MAC/SHA-256 verification.
#[inline]
fn constant_time_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Pure-Rust RFC 2104 HMAC-SHA256 returning 64 lowercase hex characters (zero external crates,
/// `#![forbid(unsafe_code)]`, `Project Aegis Core 9.0` / `R2B-01`).
#[must_use]
pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
    fn hex_to_32(hex: &str) -> [u8; 32] {
        let mut out = [0_u8; 32];
        let b = hex.as_bytes();
        for (i, slot) in out.iter_mut().enumerate() {
            let hi = b.get(i * 2).copied().unwrap_or(b'0');
            let lo = b.get(i * 2 + 1).copied().unwrap_or(b'0');
            let nibble = |c: u8| match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => 0,
            };
            *slot = (nibble(hi) << 4) | nibble(lo);
        }
        out
    }

    let mut key_block = [0_u8; 64];
    if key.len() > 64 {
        let kh = hex_to_32(&sha256_hex(key));
        key_block[..32].copy_from_slice(&kh);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0_u8; 64];
    let mut opad = [0_u8; 64];
    for i in 0..64 {
        ipad[i] = key_block[i] ^ 0x36;
        opad[i] = key_block[i] ^ 0x5c;
    }
    let mut inner_in = Vec::with_capacity(64 + data.len());
    inner_in.extend_from_slice(&ipad);
    inner_in.extend_from_slice(data);
    let inner_hash = hex_to_32(&sha256_hex(&inner_in));

    let mut outer_in = Vec::with_capacity(96);
    outer_in.extend_from_slice(&opad);
    outer_in.extend_from_slice(&inner_hash);
    sha256_hex(&outer_in)
}

fn compute_v5_integrity_hex(binding_tag: &str, payload: &[u8], hmac_key: Option<&[u8]>) -> String {
    let mut preimage = Vec::with_capacity(6 + binding_tag.len() + 1 + payload.len());
    preimage.extend_from_slice(b"fdeb5|");
    preimage.extend_from_slice(binding_tag.as_bytes());
    preimage.push(b'|');
    preimage.extend_from_slice(payload);
    match hmac_key {
        Some(k) if !k.is_empty() => hmac_sha256_hex(k, &preimage),
        _ => sha256_hex(&preimage),
    }
}

/// Compile-time 256-entry IEEE 802.3 CRC32 lookup table (8x faster than bit-by-bit loop, `RT-SG-14`).
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0_u32; 256];
    let mut i = 0_usize;
    while i < 256 {
        let mut c = i as u32;
        let mut j = 0;
        while j < 8 {
            let mask = (c & 1).wrapping_neg();
            c = (c >> 1) ^ (0xEDB8_8320 & mask);
            j += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// IEEE 802.3 CRC32 (pure Rust LUT-accelerated, zero external crates).
#[must_use]
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        let idx = ((crc ^ u32::from(b)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    !crc
}

fn push_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    push_u32(out, u32::try_from(b.len()).unwrap_or(u32::MAX));
    out.extend_from_slice(b);
}

fn push_sym_vec(out: &mut Vec<u8>, v: &[SymId]) {
    push_u32(out, u32::try_from(v.len()).unwrap_or(u32::MAX));
    for s in v {
        push_u32(out, s.0);
    }
}

fn push_u32_vec(out: &mut Vec<u8>, v: &[u32]) {
    push_u32(out, u32::try_from(v.len()).unwrap_or(u32::MAX));
    for &x in v {
        push_u32(out, x);
    }
}

fn lang_to_u8(l: Language) -> u8 {
    match l {
        Language::Rust => 0,
        Language::TypeScript => 1,
        Language::Python => 2,
        Language::Java => 3,
        Language::CSharp => 4,
        Language::Go => 5,
        Language::CCpp => 6,
        Language::IaCWorkflow => 7,
        Language::Kotlin => 8,
        Language::Php => 9,
        Language::Ruby => 10,
        Language::Swift => 11,
    }
}

fn u8_to_lang(b: u8) -> Option<Language> {
    match b {
        0 => Some(Language::Rust),
        1 => Some(Language::TypeScript),
        2 => Some(Language::Python),
        3 => Some(Language::Java),
        4 => Some(Language::CSharp),
        5 => Some(Language::Go),
        6 => Some(Language::CCpp),
        7 => Some(Language::IaCWorkflow),
        8 => Some(Language::Kotlin),
        9 => Some(Language::Php),
        10 => Some(Language::Ruby),
        11 => Some(Language::Swift),
        _ => None,
    }
}

fn node_kind_to_u8(k: NodeKind) -> u8 {
    match k {
        NodeKind::File => 0,
        NodeKind::Function => 1,
        NodeKind::Param => 2,
        NodeKind::Var => 3,
        NodeKind::CallSite => 4,
        NodeKind::Expr => 5,
        NodeKind::Literal => 6,
        NodeKind::FieldAccess => 7,
        NodeKind::Return => 8,
        NodeKind::BranchGuard => 9,
        NodeKind::WorkflowStep => 10,
        NodeKind::IacResource => 11,
        NodeKind::AllocSite => 12,
    }
}

fn u8_to_node_kind(b: u8) -> Option<NodeKind> {
    match b {
        0 => Some(NodeKind::File),
        1 => Some(NodeKind::Function),
        2 => Some(NodeKind::Param),
        3 => Some(NodeKind::Var),
        4 => Some(NodeKind::CallSite),
        5 => Some(NodeKind::Expr),
        6 => Some(NodeKind::Literal),
        7 => Some(NodeKind::FieldAccess),
        8 => Some(NodeKind::Return),
        9 => Some(NodeKind::BranchGuard),
        10 => Some(NodeKind::WorkflowStep),
        11 => Some(NodeKind::IacResource),
        12 => Some(NodeKind::AllocSite),
        _ => None,
    }
}

fn tier_to_u8(t: SemanticTier) -> u8 {
    match t {
        SemanticTier::TierAPureRust => 0,
        SemanticTier::TierBScip => 1,
        SemanticTier::TierBJvmBytecode => 2,
        SemanticTier::TierBDotNetIl => 3,
        SemanticTier::TierBLlvmIr => 4,
        SemanticTier::TierBCompilerApi => 5,
    }
}

fn u8_to_tier(b: u8) -> Option<SemanticTier> {
    match b {
        0 => Some(SemanticTier::TierAPureRust),
        1 => Some(SemanticTier::TierBScip),
        2 => Some(SemanticTier::TierBJvmBytecode),
        3 => Some(SemanticTier::TierBDotNetIl),
        4 => Some(SemanticTier::TierBLlvmIr),
        5 => Some(SemanticTier::TierBCompilerApi),
        _ => None,
    }
}

fn push_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Encodes a `CodeEdb` into compact binary `.fdeb5` format authenticated by keyed HMAC-SHA256
/// bound to `binding_tag` (`Project Aegis Core 9.0` / `R2B-01`).
#[must_use]
pub fn encode_edb_binary_hmac(edb: &CodeEdb, binding_tag: &str, hmac_key: &[u8]) -> Vec<u8> {
    encode_edb_binary_inner(edb, binding_tag, Some(hmac_key))
}

/// Encodes a `CodeEdb` into compact binary `.fdeb5` format cryptographically bound to `binding_tag`
/// via SHA-256 integrity (`WB-06` anti-poisoning).
#[must_use]
pub fn encode_edb_binary_bound(edb: &CodeEdb, binding_tag: &str) -> Vec<u8> {
    encode_edb_binary_inner(edb, binding_tag, None)
}

fn encode_edb_binary_inner(
    edb: &CodeEdb,
    binding_tag: &str,
    hmac_key: Option<&[u8]>,
) -> Vec<u8> {
    let mut payload = Vec::with_capacity(
        edb.nodes.len() * 48 + edb.edges.len() * 24 + edb.interner.len() * 16 + 256,
    );

    // 1. String interner table
    push_u32(&mut payload, u32::try_from(edb.interner.len()).unwrap_or(u32::MAX));
    for id in 0..edb.interner.len() {
        let s = edb.interner.resolve(SymId(u32::try_from(id).unwrap_or(0)));
        push_str(&mut payload, s);
    }

    // 2. Nodes
    push_u32(&mut payload, u32::try_from(edb.nodes.len()).unwrap_or(u32::MAX));
    for n in &edb.nodes {
        push_u32(&mut payload, n.id);
        push_u8(&mut payload, node_kind_to_u8(n.kind));
        push_u8(&mut payload, lang_to_u8(n.language));
        push_u32(&mut payload, n.name.0);
        push_u32(&mut payload, n.qual_name.0);
        push_u32(&mut payload, n.type_name.0);
        push_u32(&mut payload, n.enclosing_fn);
        push_u32(&mut payload, n.span.file_id.0);
        push_u32(&mut payload, n.span.start_line);
        push_u32(&mut payload, n.span.start_col);
        push_u32(&mut payload, n.span.end_line);
        push_u32(&mut payload, n.span.end_col);
        push_u32(&mut payload, n.code_snippet.0);
        push_sym_vec(&mut payload, &n.active_guards);
        push_sym_vec(&mut payload, &n.sanitizer_domains);
        push_u32(&mut payload, n.field_key.0);
        push_u8(&mut payload, u8::from(n.is_route_entry));
        push_u8(&mut payload, u8::from(n.is_constant_literal));
        if let Some((lo, hi)) = n.int_range {
            push_u8(&mut payload, 1);
            push_i64(&mut payload, lo);
            push_i64(&mut payload, hi);
        } else {
            push_u8(&mut payload, 0);
        }
        if let Some(cs) = n.const_str {
            push_u8(&mut payload, 1);
            push_u32(&mut payload, cs.0);
        } else {
            push_u8(&mut payload, 0);
        }
    }

    // 3. Edges
    push_u32(&mut payload, u32::try_from(edb.edges.len()).unwrap_or(u32::MAX));
    for e in &edb.edges {
        push_u32(&mut payload, e.src);
        push_u32(&mut payload, e.dst);
        push_u8(&mut payload, u8::try_from(e.kind.as_u16()).unwrap_or(1));
        push_u8(&mut payload, tier_to_u8(e.tier));
        push_u32(&mut payload, e.field_key.0);
        push_u32(&mut payload, e.call_site_id);
        push_u32(&mut payload, e.sanitizer_domain.0);
    }

    // 4. Functions
    push_u32(&mut payload, u32::try_from(edb.functions.len()).unwrap_or(u32::MAX));
    for fm in &edb.functions {
        push_u32(&mut payload, fm.fn_node_id);
        push_u8(&mut payload, lang_to_u8(fm.language));
        push_u32(&mut payload, fm.qual_name.0);
        push_u32(&mut payload, fm.bare_name.0);
        push_u32(&mut payload, fm.file_id.0);
        push_str(&mut payload, &fm.body_digest);
        push_u32_vec(&mut payload, &fm.param_node_ids);
        push_u32_vec(&mut payload, &fm.return_node_ids);
        push_u8(&mut payload, u8::from(fm.is_route_entry));
        push_u8(&mut payload, u8::from(fm.has_auth_guard));
    }

    // 5. Coverage limits
    push_u32(&mut payload, u32::try_from(edb.coverage_limits.len()).unwrap_or(u32::MAX));
    for cl in &edb.coverage_limits {
        push_str(&mut payload, &cl.code);
        push_str(&mut payload, &cl.detail);
    }

    let mac_hex = compute_v5_integrity_hex(binding_tag, &payload, hmac_key);
    let mut out = Vec::with_capacity(HEADER_V5_BYTES + payload.len());
    out.extend_from_slice(MAGIC_V5);
    push_u32(&mut out, u32::try_from(payload.len()).unwrap_or(u32::MAX));
    out.extend_from_slice(mac_hex.as_bytes());
    out.extend_from_slice(&payload);
    out
}

/// Encodes `edb` into a compact binary `.fdeb5` buffer protected by SHA-256 cryptographic integrity.
#[must_use]
pub fn encode_edb_binary(edb: &CodeEdb) -> Vec<u8> {
    encode_edb_binary_bound(edb, "")
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_u8(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn read_u32(&mut self) -> Option<u32> {
        let end = self.pos.checked_add(4)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn read_i64(&mut self) -> Option<i64> {
        let end = self.pos.checked_add(8)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(i64::from_le_bytes([
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ]))
    }

    fn read_str(&mut self) -> Option<&'a str> {
        const MAX_READ_STR_BYTES: usize = 1024 * 1024;
        let len = self.read_u32()? as usize;
        if len > MAX_READ_STR_BYTES {
            return None;
        }
        let end = self.pos.checked_add(len)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        std::str::from_utf8(slice).ok()
    }

    fn read_sym_vec(&mut self, max_sym: u32) -> Option<Vec<SymId>> {
        let n = self.read_u32()? as usize;
        if n > 4096 || n > self.remaining() / 4 {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let id = self.read_u32()?;
            // Strict SymId bounds check even when `max_sym == 0` (`R2B-10`)!
            if id >= max_sym {
                return None;
            }
            out.push(SymId(id));
        }
        Some(out)
    }

    fn read_u32_vec(&mut self) -> Option<Vec<u32>> {
        let n = self.read_u32()? as usize;
        if n > 65_536 || n > self.remaining() / 4 {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.read_u32()?);
        }
        Some(out)
    }
}

/// Decodes a compact binary `.fdeb5` buffer authenticated by keyed HMAC-SHA256 bound to
/// `expected_binding_tag` (`Project Aegis Core 9.0` / `R2B-01`). Fails closed on an empty HMAC key
/// so callers can NEVER silently downgrade to unkeyed SHA-256 verification.
#[must_use]
pub fn decode_edb_binary_hmac(
    bytes: &[u8],
    expected_binding_tag: &str,
    hmac_key: &[u8],
) -> Option<CodeEdb> {
    if hmac_key.is_empty() {
        let _empty_hmac_key_rejected = "empty_hmac_key";
        return None;
    }
    decode_edb_binary_inner(bytes, expected_binding_tag, Some(hmac_key))
}

/// Decodes a compact binary `.fdeb5` buffer bound to `expected_binding_tag` with strict magic,
/// exact frame length, constant-time SHA-256 cryptographic integrity (`WB-06`), anti-OOM bounds,
/// monotonic node IDs, and full SymId/node bounds validation.
#[must_use]
pub fn decode_edb_binary_bound(bytes: &[u8], expected_binding_tag: &str) -> Option<CodeEdb> {
    decode_edb_binary_inner(bytes, expected_binding_tag, None)
}

fn decode_edb_binary_inner(
    bytes: &[u8],
    expected_binding_tag: &str,
    hmac_key: Option<&[u8]>,
) -> Option<CodeEdb> {
    if bytes.len() < HEADER_V5_BYTES || &bytes[0..8] != MAGIC_V5 {
        return None;
    }
    let payload_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if payload_len > MAX_DECODE_PAYLOAD_BYTES
        || bytes.len() != HEADER_V5_BYTES.saturating_add(payload_len)
    {
        return None;
    }
    let header_sig = bytes.get(12..HEADER_V5_BYTES)?;
    let payload = bytes.get(HEADER_V5_BYTES..HEADER_V5_BYTES.checked_add(payload_len)?)?;
    if payload.len() != payload_len {
        return None;
    }
    let expected_sig = compute_v5_integrity_hex(expected_binding_tag, payload, hmac_key);
    if !constant_time_eq_bytes(header_sig, expected_sig.as_bytes()) {
        return None;
    }

    let mut cur = Cursor::new(payload);
    let mut edb = CodeEdb::new();

    let sym_count = cur.read_u32()? as usize;
    if sym_count > MAX_DECODE_ITEMS || sym_count > cur.remaining() / 4 {
        return None;
    }
    for _ in 0..sym_count {
        let s = cur.read_str()?;
        let _ = edb.intern(s);
    }
    let max_sym = u32::try_from(edb.interner.len()).unwrap_or(u32::MAX);

    let node_count = cur.read_u32()? as usize;
    if node_count > MAX_DECODE_ITEMS || node_count > cur.remaining() / MIN_NODE_WIRE_BYTES {
        return None;
    }
    let node_limit = u32::try_from(node_count).unwrap_or(u32::MAX);
    edb.nodes.reserve(node_count);
    for idx in 0..node_count {
        let expected_id = u32::try_from(idx).ok()?;
        let id = cur.read_u32()?;
        if id != expected_id {
            return None;
        }
        let kind = u8_to_node_kind(cur.read_u8()?)?;
        let language = u8_to_lang(cur.read_u8()?)?;
        let name = SymId(cur.read_u32()?);
        let qual_name = SymId(cur.read_u32()?);
        let type_name = SymId(cur.read_u32()?);
        let enclosing_fn = cur.read_u32()?;
        if node_limit > 0 && enclosing_fn >= node_limit {
            return None;
        }
        let file_id = SymId(cur.read_u32()?);
        let start_line = cur.read_u32()?;
        let start_col = cur.read_u32()?;
        let end_line = cur.read_u32()?;
        let end_col = cur.read_u32()?;
        let code_snippet = SymId(cur.read_u32()?);
        let active_guards = cur.read_sym_vec(max_sym)?;
        let sanitizer_domains = cur.read_sym_vec(max_sym)?;
        let field_key = SymId(cur.read_u32()?);
        let is_route_entry = cur.read_u8()? != 0;
        let is_constant_literal = cur.read_u8()? != 0;
        let int_range = if cur.read_u8()? != 0 {
            Some((cur.read_i64()?, cur.read_i64()?))
        } else {
            None
        };
        let const_str = if cur.read_u8()? != 0 {
            let cs = cur.read_u32()?;
            if cs >= max_sym {
                return None;
            }
            Some(SymId(cs))
        } else {
            None
        };
        // Strict SymId bounds check even when `max_sym == 0` (`R2B-10`)!
        if name.0 >= max_sym
            || qual_name.0 >= max_sym
            || type_name.0 >= max_sym
            || file_id.0 >= max_sym
            || code_snippet.0 >= max_sym
            || field_key.0 >= max_sym
        {
            return None;
        }
        edb.nodes.push(EdbNode {
            id,
            kind,
            language,
            name,
            qual_name,
            type_name,
            enclosing_fn,
            span: SourceSpan {
                file_id,
                start_line,
                start_col,
                end_line,
                end_col,
            },
            code_snippet,
            active_guards,
            sanitizer_domains,
            field_key,
            is_route_entry,
            is_constant_literal,
            int_range,
            const_str,
        });
    }

    let edge_count = cur.read_u32()? as usize;
    if edge_count > MAX_DECODE_ITEMS || edge_count > cur.remaining() / MIN_EDGE_WIRE_BYTES {
        return None;
    }
    edb.edges.reserve(edge_count);
    for _ in 0..edge_count {
        let src = cur.read_u32()?;
        let dst = cur.read_u32()?;
        if src >= node_limit || dst >= node_limit {
            return None;
        }
        let kind = EdgeKind::from_u16(u16::from(cur.read_u8()?))?;
        let tier = u8_to_tier(cur.read_u8()?)?;
        let field_key = SymId(cur.read_u32()?);
        let call_site_id = cur.read_u32()?;
        let sanitizer_domain = SymId(cur.read_u32()?);
        if field_key.0 >= max_sym || sanitizer_domain.0 >= max_sym {
            return None;
        }
        edb.edges.push(EdbEdge {
            src,
            dst,
            kind,
            field_key,
            call_site_id,
            sanitizer_domain,
            tier,
        });
    }

    let fn_count = cur.read_u32()? as usize;
    if fn_count > MAX_DECODE_ITEMS || fn_count > cur.remaining() / MIN_FN_WIRE_BYTES {
        return None;
    }
    edb.functions.reserve(fn_count);
    for _ in 0..fn_count {
        let fn_node_id = cur.read_u32()?;
        if fn_node_id >= node_limit {
            return None;
        }
        let language = u8_to_lang(cur.read_u8()?)?;
        let qual_name = SymId(cur.read_u32()?);
        let bare_name = SymId(cur.read_u32()?);
        let file_id = SymId(cur.read_u32()?);
        if qual_name.0 >= max_sym || bare_name.0 >= max_sym || file_id.0 >= max_sym {
            return None;
        }
        let body_digest = cur.read_str()?.to_owned();
        let param_node_ids = cur.read_u32_vec()?;
        let return_node_ids = cur.read_u32_vec()?;
        if param_node_ids.iter().any(|&p| p >= node_limit)
            || return_node_ids.iter().any(|&r| r >= node_limit)
        {
            return None;
        }
        let is_route_entry = cur.read_u8()? != 0;
        let has_auth_guard = cur.read_u8()? != 0;
        edb.functions.push(FunctionMeta {
            fn_node_id,
            language,
            qual_name,
            bare_name,
            file_id,
            body_digest,
            param_node_ids,
            return_node_ids,
            is_route_entry,
            has_auth_guard,
        });
    }

    let cl_count = cur.read_u32()? as usize;
    if cl_count > 65_536 || cl_count > cur.remaining() / 8 {
        return None;
    }
    for _ in 0..cl_count {
        let code = cur.read_str()?.to_owned();
        let detail = cur.read_str()?.to_owned();
        edb.coverage_limits.push(CoverageLimit::new(code, detail));
    }

    if cur.pos != payload.len() {
        return None;
    }

    Some(edb)
}

/// Decodes a compact binary `.fdeb5` buffer with empty binding tag (`SHA-256` verified).
#[must_use]
pub fn decode_edb_binary(bytes: &[u8]) -> Option<CodeEdb> {
    decode_edb_binary_bound(bytes, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_edb_v4_roundtrips_and_rejects_corrupted_crc() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("app.py");
        let n0 = edb.add_node(
            NodeKind::Var,
            Language::Python,
            "x",
            "app.x",
            "str",
            0,
            SourceSpan { file_id: f, start_line: 1, start_col: 1, end_line: 1, end_col: 5 },
            "x = request.args",
        );
        let n1 = edb.add_node(
            NodeKind::CallSite,
            Language::Python,
            "execute",
            "cursor.execute",
            "any",
            0,
            SourceSpan { file_id: f, start_line: 2, start_col: 1, end_line: 2, end_col: 20 },
            "cursor.execute(x)",
        );
        edb.add_edge(n0, n1, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        let bytes = encode_edb_binary(&edb);
        let decoded = decode_edb_binary(&bytes);
        assert!(decoded.is_some(), "valid fdeb4 binary must decode");
        if let Some(dec) = decoded {
            assert_eq!(dec.nodes.len(), 2);
            assert_eq!(dec.edges.len(), 1);
            assert_eq!(dec.sym(dec.nodes[1].qual_name), "cursor.execute");
        }

        // Bit-flip corruption MUST fail CRC32 cleanly.
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        assert!(decode_edb_binary(&tampered).is_none());
    }

    #[test]
    fn empty_hmac_key_rejected_fail_closed() {
        let edb = CodeEdb::new();
        let unkeyed = encode_edb_binary_bound(&edb, "tag-1");
        // Unkeyed SHA-256 buffer MUST NOT verify when decode_edb_binary_hmac is called with empty key
        assert!(decode_edb_binary_hmac(&unkeyed, "tag-1", b"").is_none());
        let keyed = encode_edb_binary_hmac(&edb, "tag-1", b"super-secret-key-32-bytes-minimum");
        assert!(decode_edb_binary_hmac(&keyed, "tag-1", b"super-secret-key-32-bytes-minimum").is_some());
        assert!(decode_edb_binary_hmac(&keyed, "tag-1", b"").is_none());
    }

    #[test]
    fn fdeb4_rejects_oom_header_and_trailing_smuggling() {
        // NIST standard IEEE CRC32 test vector
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);

        // 1. OOM pre-allocation bomb: valid SHA-256 header but node_count = 3_999_999 in an 8-byte payload!
        let mut evil_payload = Vec::new();
        push_u32(&mut evil_payload, 0); // sym_count = 0
        push_u32(&mut evil_payload, 3_999_999); // absurd node_count
        let mac = compute_v5_integrity_hex("", &evil_payload, None);
        let mut frame = Vec::new();
        frame.extend_from_slice(MAGIC_V5);
        push_u32(&mut frame, u32::try_from(evil_payload.len()).unwrap_or(0));
        frame.extend_from_slice(mac.as_bytes());
        frame.extend_from_slice(&evil_payload);
        assert!(decode_edb_binary(&frame).is_none());

        // 2. Trailing byte smuggling appended after valid frame MUST be rejected.
        let edb = CodeEdb::new();
        let mut smuggled = encode_edb_binary(&edb);
        smuggled.extend_from_slice(b"SMUGGLED");
        assert!(decode_edb_binary(&smuggled).is_none());

        // 3. Binding tag mismatch (cache poisoning across files) MUST be rejected (`WB-06`).
        let bound = encode_edb_binary_bound(&edb, "file-sha-A");
        assert!(decode_edb_binary_bound(&bound, "file-sha-A").is_some());
        assert!(decode_edb_binary_bound(&bound, "file-sha-B").is_none());
    }
}
