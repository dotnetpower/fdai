// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Library exports for `fdai-code-analyzer` CLI helpers (scanner, autofix, incremental cache, LSP).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod entrypoint_profile;
pub mod head_to_head;
pub mod edb_shard_cache;
pub mod autofix;
pub mod inc_cache;
pub mod lsp;
pub mod lsp_client_validate;
pub mod path_slice;
pub mod pipeline_audit;
pub mod prove_stage_sandbox;
pub mod rust_test_items;
pub mod scanner;
#[cfg(all(test, unix))]
mod test_script;
