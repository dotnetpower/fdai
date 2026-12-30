// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic SAST Semantic & Interprocedural Security Engine (`#![forbid(unsafe_code)]`).
//!
//! Performs domain-scoped Rust taint propagation (`DefUse` / `FieldStore` / `FieldLoad` /
//! `CallArg` / `CallRet`), dead-branch-aware structural checks, and Rust ecosystem semantic
//! vulnerability analysis across 25 core CWE classes (CWE-20, 22, 78, 79, 89, 90, 117, 119,
//! 190, 200, 285, 287, 295, 327, 330, 352, 362, 434, 502, 601, 614, 798, 918, 943, 1333).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, CoverageLimit, EdgeKind, Language, NodeKind, SymId};

/// `(node_id, rule_id, cwe_id, title, severity)` hit produced by the Rust semantic pass.
pub type RustSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);


mod helpers;
mod single_file;
#[cfg(test)]
mod tests;

pub use helpers::*;
use single_file::*;
