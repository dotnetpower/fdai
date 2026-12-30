// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic Polyglot Scripting Security Engine for Bash/Shell, PHP, and Ruby (`#![forbid(unsafe_code)]`).
//!
//! Performs line-ordered variable taint propagation, allowlist/sanitizer tracking, and ecosystem-specific
//! vulnerability analysis for:
//! - Bash / POSIX Shell (`.sh`, `.bash`): 20 CWE classes (CWE-78, 94, 22, 89, 117, 200, 295, 306, 319, 327, 330, 362, 377, 732, 770, 798, 918, etc.)
//! - PHP (`.php`): 25 CWE classes (CWE-22, 78, 79, 89, 90, 94, 98, 113, 327, 328, 330, 352, 434, 470, 502, 601, 611, 614, 621, 627, 697, 798, 915, 918, 1336)
//! - Ruby (`.rb`): 27 CWE classes (CWE-22, 78, 79, 89, 90, 94, 98, 113, 117, 287, 327, 328, 330, 352, 434, 470, 502, 601, 611, 614, 798, 862, 915, 918, 1333, 1336)

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, CoverageLimit, Language, SymId};

use crate::shell_source_judge::ShellText;

pub type ScriptSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);


mod part1_contains_whole_word;
mod part2_eval_php_file;
mod part3_eval_ruby_file;

pub(self) use part1_contains_whole_word::{contains_whole_word, eval_bash_file};
pub(self) use part2_eval_php_file::eval_php_file;
pub use part3_eval_ruby_file::*;
