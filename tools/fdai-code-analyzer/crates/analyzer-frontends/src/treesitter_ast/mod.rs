// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Real Multi-Language CST/AST Extractor powered by `tree-sitter` (6 Official MIT Grammars:
//! Python, TypeScript/JS, Java, C#, Go, C/C++) (`#![forbid(unsafe_code)]`).
//!
//! Supports:
//! - True syntax trees (multiline method chaining, nested closures, generics, destructuring, comments/strings)
//! - Strong-Kill SSA reassignment (reassignment to a safe constant kills prior taint!)
//! - Negated `else` branch guards (`if (cond) { ... } else { /* !(cond) */ }`) for SMT Dead-Branch Veto
//! - Key- and Index-Sensitive Container tracking (`map.put("k", v)` / `map.get("k")`, `list.add(v)` / `list.get(i)`)
//! - Constant-folded `switch` case pruning (`"ABC".charAt(1)` == `'B'` -> only matching case executes!)
//! - C/C++ heap allocation / free / use-after-free / double-free typestate edges.


use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{
    sha256_hex, CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan,
    SymId,
};
use tree_sitter::{Node, Parser};

mod part1_tspendingcall;
#[allow(unused_imports)]
pub use part1_tspendingcall::{MAX_AST_DEPTH, TsPendingCall};
#[allow(unused_imports)]
use part1_tspendingcall::{configure_parser, normalize_c_preprocessor_macros, node_text, bounded_node_snippet, node_span, is_fn_node_kind, is_call_node_kind, detect_sanitizers_by_callee, negate_cond, strip_outer_balanced_parens, eval_const_char_or_int, eval_const_bool_cond, eval_const_arith, TsWalker};
mod part2a;
mod part2b;
mod part3_extract_treesitter_file;
#[allow(unused_imports)]
pub use part3_extract_treesitter_file::{extract_treesitter_file, has_treesitter_syntax_error, has_treesitter_syntax_error_for_path, extract_treesitter_js_bundle};
