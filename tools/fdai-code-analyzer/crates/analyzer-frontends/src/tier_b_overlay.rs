// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tier B Zero-Loss Semantic Overlays (SCIP/Compiler JSON, JVM `.class` Bytecode,
//! ECMA-335 `.dll` IL Metadata Header, and LLVM-IR `.ll`) — 100% Pure-Rust (`#![forbid(unsafe_code)]`).
//!
//! Injects compiler-grade type hierarchies, CHA/RTA dispatch targets, and IR call/memory facts
//! directly into `CodeEdb` without rewriting 8 full language compilers.

use std::collections::BTreeMap;

use analyzer_edb::{
    CodeEdb, EdgeKind, Language, NodeKind, SemanticTier, SourceSpan, TypeFact,
};
use serde::{Deserialize, Serialize};

pub const MAX_JVM_CLASS_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_JVM_CP_ENTRIES: usize = 16_384;
pub const MAX_SCIP_ENTRIES: usize = 100_000;

/// Compiler/SCIP semantic overlay payload emitted by `tsc`, `pyright`, `rust-analyzer`, `go/ssa`, or Roslyn.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScipSemanticOverlay {
    pub producer: String,
    pub types: Vec<ScipTypeEntry>,
    pub resolved_calls: Vec<ScipResolvedCall>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScipTypeEntry {
    pub symbol_qual_name: String,
    pub type_name: String,
    pub super_types: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScipResolvedCall {
    pub file: String,
    pub line: u32,
    pub callee_qual_name: String,
}

/// Applies a Tier B SCIP/Compiler JSON overlay onto an existing `CodeEdb`.
pub fn apply_scip_overlay(edb: &mut CodeEdb, overlay: &ScipSemanticOverlay) -> usize {
    let mut applied = 0_usize;
    let mut qual_to_nodes: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for node in &edb.nodes {
        let q = edb.sym(node.qual_name).to_owned();
        qual_to_nodes.entry(q).or_default().push(node.id);
    }

    if overlay.types.len() > MAX_SCIP_ENTRIES || overlay.resolved_calls.len() > MAX_SCIP_ENTRIES {
        edb.add_coverage_limit(
            "overlay.scip_cap_exceeded",
            format!("SCIP overlay entries truncated to MAX_SCIP_ENTRIES={MAX_SCIP_ENTRIES}"),
        );
    }

    for entry in overlay.types.iter().take(MAX_SCIP_ENTRIES) {
        if let Some(node_ids) = qual_to_nodes.get(&entry.symbol_qual_name) {
            let t_sym = edb.intern(&entry.type_name);
            let sup_syms: Vec<_> = entry.super_types.iter().map(|s| edb.intern(s)).collect();
            for &nid in node_ids {
                if let Some(n) = edb.nodes.get_mut(nid as usize) {
                    n.type_name = t_sym;
                }
                edb.type_facts.push(TypeFact {
                    node_id: nid,
                    type_name: t_sym,
                    super_types: sup_syms.clone(),
                    tier: SemanticTier::TierBScip,
                });
                applied += 1;
            }
        }
    }

    let fn_by_qual: BTreeMap<String, usize> = edb
        .functions
        .iter()
        .enumerate()
        .map(|(idx, f)| (edb.sym(f.qual_name).to_owned(), idx))
        .collect();

    // CHA/RTA subtype map: super_type -> concrete subtype names
    let mut subtypes_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in overlay.types.iter().take(MAX_SCIP_ENTRIES) {
        for sup in &entry.super_types {
            subtypes_of
                .entry(sup.clone())
                .or_default()
                .push(entry.type_name.clone());
        }
    }

    for rc in overlay.resolved_calls.iter().take(MAX_SCIP_ENTRIES) {
        let mut target_fn_indices: Vec<usize> = Vec::new();
        if let Some(&f_idx) = fn_by_qual.get(&rc.callee_qual_name) {
            target_fn_indices.push(f_idx);
        }
        // CHA/RTA virtual dispatch expansion: if `SuperType::method` has concrete subtypes, link them too.
        if let Some((owner, method)) = rc.callee_qual_name.rsplit_once("::") {
            if let Some(subs) = subtypes_of.get(owner) {
                for sub in subs.iter().take(4) {
                    if let Some(&sub_idx) = fn_by_qual.get(&format!("{sub}::{method}")) {
                        if !target_fn_indices.contains(&sub_idx) {
                            target_fn_indices.push(sub_idx);
                        }
                    }
                }
            }
        }
        if target_fn_indices.is_empty() {
            continue;
        }
        let matching_call = edb
            .nodes
            .iter()
            .find(|n| {
                n.kind == NodeKind::CallSite
                    && n.span.start_line == rc.line
                    && edb.sym(n.span.file_id) == rc.file
            })
            .map(|n| (n.id, n.enclosing_fn));
        if let Some((call_id, src)) = matching_call {
            let cs_id = call_id.saturating_add(100_000);
            let incoming_args: Vec<u32> = edb
                .edges
                .iter()
                .filter(|e| e.dst == call_id && e.kind == EdgeKind::DefUse)
                .map(|e| e.src)
                .collect();
            for f_idx in target_fn_indices {
                let Some((callee_fn_id, params, returns)) = edb.functions.get(f_idx).map(|fm| {
                    (
                        fm.fn_node_id,
                        fm.param_node_ids.clone(),
                        fm.return_node_ids.clone(),
                    )
                }) else {
                    continue;
                };
                edb.add_edge(
                    src,
                    callee_fn_id,
                    EdgeKind::Call,
                    "",
                    cs_id,
                    "",
                    SemanticTier::TierBScip,
                );
                for (&arg_id, &param_id) in incoming_args.iter().zip(params.iter()) {
                    edb.add_edge(
                        arg_id,
                        param_id,
                        EdgeKind::ArgToParam,
                        "",
                        cs_id,
                        "",
                        SemanticTier::TierBScip,
                    );
                }
                for ret_id in returns {
                    edb.add_edge(
                        ret_id,
                        call_id,
                        EdgeKind::ReturnToCall,
                        "",
                        cs_id,
                        "",
                        SemanticTier::TierBScip,
                    );
                }
                applied += 1;
            }
        }
    }

    if applied > 0 {
        edb.finalize();
    }
    applied
}

/// Bounded, symlink-safe auto-discovery of Tier-B semantic overlays under a repository root:
/// - `<root>/.fdai/scip-overlay.json`, `<root>/index.scip.json`, `<root>/scip-overlay.json`
/// - `<root>/.fdai/tier-b/*.ll` (LLVM-IR) and `*.class` (JVM bytecode) up to 32 files.
pub fn auto_discover_tier_b_overlays(root: &std::path::Path, edb: &mut CodeEdb) -> usize {
    const MAX_OVERLAY_BYTES: u64 = 16 * 1024 * 1024;
    const MAX_DIR_OVERLAYS: usize = 32;
    let mut total_applied = 0_usize;

    let read_safe = |p: &std::path::Path| -> Option<Vec<u8>> {
        let meta = std::fs::symlink_metadata(p).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_OVERLAY_BYTES {
            return None;
        }
        std::fs::read(p).ok()
    };

    for rel in [".fdai/scip-overlay.json", "index.scip.json", "scip-overlay.json"] {
        let candidate = root.join(rel);
        if let Some(bytes) = read_safe(&candidate) {
            if let Ok(raw) = String::from_utf8(bytes) {
                if let Ok(overlay) = serde_json::from_str::<ScipSemanticOverlay>(&raw) {
                    total_applied += apply_scip_overlay(edb, &overlay);
                }
            }
        }
    }

    let tier_b_dir = root.join(".fdai").join("tier-b");
    if let Ok(meta) = std::fs::symlink_metadata(&tier_b_dir) {
        if !meta.file_type().is_symlink() && meta.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&tier_b_dir) {
                let mut entries: Vec<_> = rd.flatten().collect();
                entries.sort_by_key(|e| e.file_name());
                for entry in entries.into_iter().take(MAX_DIR_OVERLAYS) {
                    let p = entry.path();
                    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if name.ends_with(".ll") {
                        if let Some(bytes) = read_safe(&p) {
                            if let Ok(ir_txt) = String::from_utf8(bytes) {
                                total_applied += apply_llvm_ir_overlay(edb, name, &ir_txt);
                            }
                        }
                    } else if name.ends_with(".class") {
                        if let Some(bytes) = read_safe(&p) {
                            if let Some(summary) = parse_jvm_class_bytes(&bytes) {
                                total_applied += apply_jvm_class_overlay(edb, &summary);
                            }
                        }
                    }
                }
            }
        }
    }

    total_applied
}

/// Parsed JVM `.class` structural metadata (Pure-Rust JVMS §4 parser).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JvmClassSummary {
    pub major_version: u16,
    pub minor_version: u16,
    pub this_class: String,
    pub super_class: String,
    pub interfaces: Vec<String>,
    pub referenced_methods: Vec<String>,
}

fn read_u16_be(bytes: &[u8], pos: &mut usize) -> Option<u16> {
    let slice = bytes.get(*pos..*pos + 2)?;
    *pos += 2;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let slice = bytes.get(*pos..*pos + 4)?;
    *pos += 4;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Pure-Rust JVMS §4 `.class` bytecode parser extracting class hierarchy and method references.
#[must_use]
pub fn parse_jvm_class_bytes(bytes: &[u8]) -> Option<JvmClassSummary> {
    if bytes.len() > MAX_JVM_CLASS_BYTES {
        return None;
    }
    let mut pos = 0_usize;
    let magic = read_u32_be(bytes, &mut pos)?;
    if magic != 0xCAFE_BABE {
        return None;
    }
    let minor_version = read_u16_be(bytes, &mut pos)?;
    let major_version = read_u16_be(bytes, &mut pos)?;
    let cp_count = usize::from(read_u16_be(bytes, &mut pos)?);
    if cp_count == 0 || cp_count > MAX_JVM_CP_ENTRIES {
        return None;
    }

    let mut utf8_pool: BTreeMap<u16, String> = BTreeMap::new();
    let mut class_name_idx: BTreeMap<u16, u16> = BTreeMap::new();
    let mut nat_pool: BTreeMap<u16, (u16, u16)> = BTreeMap::new();
    let mut method_refs: Vec<(u16, u16)> = Vec::new();

    let mut idx = 1_usize;
    while idx < cp_count {
        let tag = *bytes.get(pos)?;
        pos += 1;
        match tag {
            1 => {
                // CONSTANT_Utf8
                let len = usize::from(read_u16_be(bytes, &mut pos)?);
                let slice = bytes.get(pos..pos + len)?;
                pos += len;
                let s = String::from_utf8_lossy(slice).into_owned();
                utf8_pool.insert(u16::try_from(idx).unwrap_or(0), s);
            }
            3 | 4 => {
                pos = pos.checked_add(4)?;
            }
            5 | 6 => {
                pos = pos.checked_add(8)?;
                idx += 1; // Long/Double occupy 2 constant-pool slots
            }
            7 => {
                // CONSTANT_Class
                let name_i = read_u16_be(bytes, &mut pos)?;
                class_name_idx.insert(u16::try_from(idx).unwrap_or(0), name_i);
            }
            8 | 16 | 19 | 20 => {
                pos = pos.checked_add(2)?;
            }
            9..=11 => {
                // Fieldref / Methodref / InterfaceMethodref
                let cls_i = read_u16_be(bytes, &mut pos)?;
                let nat_i = read_u16_be(bytes, &mut pos)?;
                if tag == 10 || tag == 11 {
                    method_refs.push((cls_i, nat_i));
                }
            }
            12 => {
                // CONSTANT_NameAndType
                let name_i = read_u16_be(bytes, &mut pos)?;
                let desc_i = read_u16_be(bytes, &mut pos)?;
                nat_pool.insert(u16::try_from(idx).unwrap_or(0), (name_i, desc_i));
            }
            15 => {
                pos = pos.checked_add(3)?;
            }
            17 | 18 => {
                pos = pos.checked_add(4)?;
            }
            _ => return None,
        }
        idx += 1;
    }

    let _access_flags = read_u16_be(bytes, &mut pos)?;
    let this_idx = read_u16_be(bytes, &mut pos)?;
    let super_idx = read_u16_be(bytes, &mut pos)?;
    let iface_count = usize::from(read_u16_be(bytes, &mut pos)?);

    let resolve_class = |cidx: u16| -> String {
        class_name_idx
            .get(&cidx)
            .and_then(|u| utf8_pool.get(u))
            .map(|s| s.replace('/', "."))
            .unwrap_or_default()
    };

    let this_class = resolve_class(this_idx);
    let super_class = resolve_class(super_idx);
    let mut interfaces = Vec::with_capacity(iface_count);
    for _ in 0..iface_count {
        let ii = read_u16_be(bytes, &mut pos)?;
        interfaces.push(resolve_class(ii));
    }

    let mut referenced_methods = Vec::new();
    for (cls_i, nat_i) in method_refs {
        let cls = resolve_class(cls_i);
        if let Some(&(n_i, d_i)) = nat_pool.get(&nat_i) {
            let mname = utf8_pool.get(&n_i).cloned().unwrap_or_default();
            let desc = utf8_pool.get(&d_i).cloned().unwrap_or_default();
            referenced_methods.push(format!("{cls}.{mname}{desc}"));
        }
    }

    Some(JvmClassSummary {
        major_version,
        minor_version,
        this_class,
        super_class,
        interfaces,
        referenced_methods,
    })
}

/// Injects JVM `.class` bytecode hierarchy facts directly into `CodeEdb`.
pub fn apply_jvm_class_overlay(edb: &mut CodeEdb, summary: &JvmClassSummary) -> usize {
    let f_id = edb.intern(&format!("{}.class", summary.this_class));
    let span = SourceSpan {
        file_id: f_id,
        start_line: 1,
        start_col: 1,
        end_line: 1,
        end_col: 1,
    };
    let cls_node = edb.add_node(
        NodeKind::File,
        Language::Java,
        &summary.this_class,
        &summary.this_class,
        &summary.this_class,
        0,
        span,
        &summary.this_class,
    );
    let t_sym = edb.intern(&summary.this_class);
    let mut supers = Vec::new();
    if !summary.super_class.is_empty() {
        supers.push(edb.intern(&summary.super_class));
    }
    for iface in &summary.interfaces {
        if !iface.is_empty() {
            supers.push(edb.intern(iface));
        }
    }
    edb.type_facts.push(TypeFact {
        node_id: cls_node,
        type_name: t_sym,
        super_types: supers,
        tier: SemanticTier::TierBJvmBytecode,
    });
    edb.finalize();
    1 + summary.interfaces.len()
}

/// Pure-Rust ECMA-335 `.dll` PE/CLI metadata header probe (`MZ` + `BSJB` metadata signature).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DotNetMetadataSummary {
    pub has_mz_header: bool,
    pub has_bsjb_metadata: bool,
    pub runtime_version: String,
}

#[must_use]
pub fn parse_dotnet_pe_metadata(bytes: &[u8]) -> Option<DotNetMetadataSummary> {
    let has_mz = bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z';
    let bsjb_pos = bytes.windows(4).position(|w| w == b"BSJB")?;
    // ECMA-335 §II.24.2.1: BSJB(4) + Major(2) + Minor(2) + Reserved(4) + Length(4) + VersionString(Length)
    let len_off = bsjb_pos.checked_add(12)?;
    let ver_len_bytes = bytes.get(len_off..len_off + 4)?;
    let ver_len = u32::from_le_bytes([
        ver_len_bytes[0],
        ver_len_bytes[1],
        ver_len_bytes[2],
        ver_len_bytes[3],
    ]) as usize;
    let ver_start = len_off + 4;
    let ver_slice = bytes.get(ver_start..ver_start.saturating_add(ver_len.min(64)))?;
    let runtime_version = String::from_utf8_lossy(ver_slice)
        .trim_end_matches('\0')
        .to_owned();
    Some(DotNetMetadataSummary {
        has_mz_header: has_mz,
        has_bsjb_metadata: true,
        runtime_version,
    })
}

/// Pure-Rust LLVM-IR (`.ll`) overlay parser injecting function definitions, direct calls, and `free`/`alloca` edges.
pub fn apply_llvm_ir_overlay(edb: &mut CodeEdb, ir_path: &str, ir_text: &str) -> usize {
    let file_id = edb.intern(ir_path);
    let mut current_fn = 0_u32;
    let mut added = 0_usize;
    for (idx, raw) in ir_text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(1);
        let t = raw.trim();
        let span = SourceSpan {
            file_id,
            start_line: line_no,
            start_col: 1,
            end_line: line_no,
            end_col: u32::try_from(raw.len().max(1)).unwrap_or(1),
        };
        if t.starts_with("define ") {
            if let Some(at) = t.find('@') {
                let after = &t[at + 1..];
                let name = after.split('(').next().unwrap_or("").trim();
                if !name.is_empty() {
                    current_fn = edb.add_node(
                        NodeKind::Function,
                        Language::CCpp,
                        name,
                        &format!("llvm::{name}"),
                        "LlvmFn",
                        0,
                        span,
                        t,
                    );
                    added += 1;
                }
            }
        } else if t.contains("call ") && t.contains('@') {
            if let Some(at) = t.find('@') {
                let after = &t[at + 1..];
                let callee = after.split('(').next().unwrap_or("").trim();
                if !callee.is_empty() {
                    let call_node = edb.add_node(
                        NodeKind::CallSite,
                        Language::CCpp,
                        callee,
                        &format!("llvm::{callee}"),
                        "LlvmCall",
                        current_fn,
                        span,
                        t,
                    );
                    let edge_kind = if callee == "free" {
                        EdgeKind::Free
                    } else if callee == "malloc" || callee == "calloc" {
                        EdgeKind::Alloc
                    } else {
                        EdgeKind::Call
                    };
                    edb.add_edge(
                        current_fn,
                        call_node,
                        edge_kind,
                        "",
                        0,
                        "",
                        SemanticTier::TierBLlvmIr,
                    );
                    added += 1;
                }
            }
        }
    }
    if added > 0 {
        edb.finalize();
    }
    added
}

/// Decoded JVM bytecode instruction (JVMS §6) for Tier B method-level CFG/call/field extraction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JvmBytecodeOp {
    Aload(u8),
    Astore(u8),
    GetField(u16),
    PutField(u16),
    InvokeVirtual(u16),
    InvokeSpecial(u16),
    InvokeStatic(u16),
    InvokeInterface(u16),
    Branch(i16),
    AReturn,
    Return,
    UnknownOpcode(u8),
}

/// Decodes raw JVMS `Code` attribute bytecode bytes into structured `JvmBytecodeOp`s (`#![forbid(unsafe_code)]`).
#[must_use]
pub fn decode_jvm_bytecode_ops(code: &[u8]) -> Vec<JvmBytecodeOp> {
    let mut ops = Vec::new();
    let mut pc = 0_usize;
    while pc < code.len() {
        let op = code[pc];
        pc += 1;
        match op {
            0x2a..=0x2d => ops.push(JvmBytecodeOp::Aload(op - 0x2a)),
            0x19 => {
                if let Some(&idx) = code.get(pc) {
                    ops.push(JvmBytecodeOp::Aload(idx));
                    pc += 1;
                }
            }
            0x4b..=0x4e => ops.push(JvmBytecodeOp::Astore(op - 0x4b)),
            0x3a => {
                if let Some(&idx) = code.get(pc) {
                    ops.push(JvmBytecodeOp::Astore(idx));
                    pc += 1;
                }
            }
            0xb4..=0xb8 => {
                if let Some(s) = code.get(pc..pc + 2) {
                    let cp_idx = u16::from_be_bytes([s[0], s[1]]);
                    pc += 2;
                    let decoded = match op {
                        0xb4 => JvmBytecodeOp::GetField(cp_idx),
                        0xb5 => JvmBytecodeOp::PutField(cp_idx),
                        0xb6 => JvmBytecodeOp::InvokeVirtual(cp_idx),
                        0xb7 => JvmBytecodeOp::InvokeSpecial(cp_idx),
                        _ => JvmBytecodeOp::InvokeStatic(cp_idx),
                    };
                    ops.push(decoded);
                } else {
                    break;
                }
            }
            0xb9 => {
                if let Some(s) = code.get(pc..pc + 4) {
                    let cp_idx = u16::from_be_bytes([s[0], s[1]]);
                    pc += 4;
                    ops.push(JvmBytecodeOp::InvokeInterface(cp_idx));
                } else {
                    break;
                }
            }
            0x99..=0xa7 => {
                if let Some(s) = code.get(pc..pc + 2) {
                    let off = i16::from_be_bytes([s[0], s[1]]);
                    pc += 2;
                    ops.push(JvmBytecodeOp::Branch(off));
                } else {
                    break;
                }
            }
            0xb0 => ops.push(JvmBytecodeOp::AReturn),
            0xb1 => ops.push(JvmBytecodeOp::Return),
            // 1-byte operand instructions
            0x10 | 0x12 | 0x15..=0x18 | 0x36..=0x39 | 0xbc => pc = pc.saturating_add(1),
            // 2-byte operand instructions
            0x11 | 0x13 | 0x14 | 0x84 | 0xb2 | 0xb3 | 0xbb | 0xbd | 0xc0 | 0xc1 => {
                pc = pc.saturating_add(2);
            }
            other => ops.push(JvmBytecodeOp::UnknownOpcode(other)),
        }
    }
    ops
}
