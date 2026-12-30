// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Real Rust AST Extractor powered by `syn` (`#![forbid(unsafe_code)]`).
//!
//! Parses full Rust syntax trees (`ItemFn`, `ImplItemFn`, `ExprCall`, `ExprMethodCall`,
//! `ExprClosure`, `ExprIf` with negated `else` guards, `ExprField`, `ExprAssign`, `Local`,
//! `#[cfg(test)]` exclusion, and route attributes `#[get]`/`#[post]`) directly into `CodeEdb`.


use std::collections::BTreeMap;

use analyzer_edb::{
    sha256_hex, CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan,
    SymId, OWNER_TRAIT_SEPARATOR,
};
use syn::visit::{self, Visit};
use syn::{
    Attribute, BinOp, Expr, ExprAssign, ExprBinary, ExprCall, ExprClosure, ExprField, ExprIf,
    ExprIndex, ExprLit, ExprMatch, ExprMethodCall, ExprPath, ExprReturn, ExprStruct, FnArg,
    ImplItemFn, ItemConst, ItemFn, ItemMod, ItemStatic, ItemUse, Lit, Local, Member, Pat, Stmt,
};

mod part1_rustpendingcall;
#[allow(unused_imports)]
pub use part1_rustpendingcall::{MAX_AST_DEPTH, RustPendingCall, RustAstContext};
#[allow(unused_imports)]
use part1_rustpendingcall::{has_cfg_test_attr, has_route_attr, pat_explicit_type_name, use_tree_to_string, pat_ident_names, expr_to_compact_str, path_to_string, rust_sanitizer_domains, block_always_returns, pat_is_const_literal_or_wild, is_pure_const_string_expr, negate_guard};
mod part2;
use part2::span_line;
mod part3_extract_rust_syn_file;
#[allow(unused_imports)]
pub use part3_extract_rust_syn_file::{extract_rust_syn_file};
