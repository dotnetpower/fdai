// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic Go SAST Semantic & Dataflow Security Engine (`#![forbid(unsafe_code)]`).
//!
//! Performs domain-scoped Go taint propagation (`DefUse` / `FieldStore` / `FieldLoad` /
//! `ArgToParam` / `ReturnToCall`), import-aware stdlib cryptography/TLS/logging analysis,
//! and Go web/concurrency/auth semantic checks across 25 core CWE classes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, CoverageLimit, EdgeKind, Language, NodeKind, SymId};

/// `(node_id, rule_id, cwe_id, title, severity)` hit produced by the Go semantic pass.
pub type GoSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);


mod helpers;
mod single_file;
#[cfg(test)]
mod tests;

pub use helpers::*;
use single_file::*;
