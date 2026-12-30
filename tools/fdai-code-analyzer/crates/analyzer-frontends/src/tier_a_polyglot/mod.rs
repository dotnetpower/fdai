// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tier A Zero-Build Pure-Rust Polyglot Extractor (8 Ecosystems: Rust, Python, TypeScript/JS,
//! Java/Kotlin, C#, Go, C/C++, and IaC/CI Workflows).
//!
//! Builds SSA Def-Use, Cross-File Call/ArgToParam/ReturnToCall, Access-Path FieldStore/FieldLoad,
//! ContainerPut/ContainerGet, CFG Branch Guards, Interval Ranges, C/C++ Alloc/Free/UAF edges,
//! and Cross-Boundary Workflow->Code flows into the unified `CodeEdb`.


use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{
    rust_method_call_may_bind, sha256_hex, CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan,
    SymId,
};

use crate::rust_syn_ast::{extract_rust_syn_file, RustPendingCall};
use crate::treesitter_ast::{
    extract_treesitter_file, extract_treesitter_js_bundle, has_treesitter_syntax_error,
    TsPendingCall,
};

mod part1_sourceunit;
#[allow(unused_imports)]
pub use part1_sourceunit::{SourceUnit, extract_units_to_edb};
#[allow(unused_imports)]
use part1_sourceunit::{PendingCall, is_ident_char, extract_identifiers, is_keyword, strip_line_comment, parse_fn_signature, split_params, is_route_annotation, is_auth_guard_line, detect_sanitizer_domains, split_assignment, parse_call_expr, parse_simple_int_literal, extract_if_guard, extract_workflow_yaml, numbered_js_fragment_dir, extract_single_code_unit_isolated, merge_isolated_unit_into_edb};
mod part2_extract_units_with_props;
#[allow(unused_imports)]
pub use part2_extract_units_with_props::{extract_units_with_props};
#[allow(unused_imports)]
use part2_extract_units_with_props::{link_call_args};

#[cfg(test)]
mod lpt_determinism_tests;
