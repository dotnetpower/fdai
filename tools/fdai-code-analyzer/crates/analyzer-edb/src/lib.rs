// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Columnar u32 interned EDB, CSR relation store, Roaring-style sparse bitset,
//! safe disk-spill arena, and deterministic hard RSS watermark budgets.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod binary_codec;
pub mod budget;
pub mod csr;
pub mod interner;
pub mod method_binding;
pub mod repo_fs;
pub mod roaring;
pub mod schema;
pub mod spill;

pub use binary_codec::{
    crc32_ieee, decode_edb_binary, decode_edb_binary_bound, decode_edb_binary_hmac,
    encode_edb_binary, encode_edb_binary_bound, encode_edb_binary_hmac, hmac_sha256_hex,
};
pub use budget::{
    current_process_rss_bytes, AnalysisBudget, BudgetGuard, BudgetViolation, CoverageLimit,
};
pub use csr::{ColumnarRelation, CsrGraph};
pub use interner::{fnv1a64, sha256_hex, StringInterner, SymId};
pub use method_binding::{
    is_ubiquitous_method_name, rust_method_call_may_bind, OWNER_TRAIT_SEPARATOR,
};
pub use repo_fs::{open_no_follow, read_text_no_follow, NotInRepo};
pub use roaring::SparseBitset;
pub use schema::{
    AdversarialSignal, CodeEdb, EdbEdge, EdbNode, EdgeKind, FunctionMeta, Language, NodeKind,
    SemanticTier, SourceSpan, TypeFact,
};
pub use spill::DiskSpillArena;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_bitset_transitions_array_to_bitset_and_intersects_accurately() {
        let mut a = SparseBitset::new();
        let mut b = SparseBitset::new();
        for i in 0_u32..5_000 {
            a.insert(i * 2);
        }
        for i in 2_000_u32..6_000 {
            b.insert(i * 2);
        }
        let inter = a.intersect(&b);
        assert_eq!(inter.len(), 3_000);
        assert!(inter.contains(4_000));
        assert!(!inter.contains(3_998));
        assert!(!inter.contains(4_001));
    }

    #[test]
    fn disk_spill_arena_roundtrips_relation_and_reclaims_ram() {
        let mut rel = ColumnarRelation::new("reach", 3);
        for i in 0_u32..1_000 {
            rel.push_unchecked(vec![i, i + 1, 7]);
        }
        rel.canonicalize();
        let arena_res = DiskSpillArena::new(None);
        assert!(arena_res.is_ok());
        if let Ok(mut arena) = arena_res {
            let spilled = arena.spill_relation(&mut rel).unwrap_or(0);
            assert!(spilled > 12_000);
            assert!(rel.is_empty());
            assert!(arena.is_spilled("reach"));

            let restored = arena.restore_relation("reach").ok().flatten();
            assert_eq!(restored.as_ref().map(ColumnarRelation::len), Some(1_000));
            assert!(restored.is_some_and(|r| r.contains(&[500, 501, 7])));
        }
    }

    #[test]
    fn edb_finalize_builds_deterministic_csr_and_sha256() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("app.py");
        let span = SourceSpan {
            file_id: f,
            start_line: 10,
            start_col: 1,
            end_line: 10,
            end_col: 20,
        };
        let n0 = edb.add_node(
            NodeKind::Param,
            Language::Python,
            "req",
            "app.handler.req",
            "Request",
            0,
            span,
            "req",
        );
        let n1 = edb.add_node(
            NodeKind::CallSite,
            Language::Python,
            "execute",
            "db.execute",
            "Cursor",
            0,
            span,
            "cursor.execute(q)",
        );
        edb.add_edge(
            n0,
            n1,
            EdgeKind::DefUse,
            "",
            0,
            "",
            SemanticTier::TierAPureRust,
        );
        edb.finalize();
        assert_eq!(edb.dfg_fwd_csr.neighbors(n0), &[n1]);
        assert_eq!(edb.dfg_rev_csr.neighbors(n1), &[n0]);
        assert!(edb.edb_digest.starts_with("sha256:"));
        assert_eq!(edb.edb_digest.len(), 71);
    }
}
