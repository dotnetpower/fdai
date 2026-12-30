// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn lpt_multicore_extraction_is_deterministic_with_empty_sym0() {
    let mut units = Vec::new();
    for i in 0..20_usize {
        units.push(SourceUnit {
            path: format!("mod_{i:02}.py"),
            language: Language::Python,
            content: format!(
                "def fn_{i}(x):\n    y = x\n    return y\n"
            ),
        });
    }
    let edb_a = extract_units_to_edb(&units);
    let edb_b = extract_units_to_edb(&units);
    assert_eq!(edb_a.interner.resolve(SymId(0)), "");
    assert_eq!(edb_a.nodes.len(), edb_b.nodes.len());
    assert_eq!(edb_a.edges.len(), edb_b.edges.len());
    assert_eq!(edb_a.edb_digest, edb_b.edb_digest);
}
