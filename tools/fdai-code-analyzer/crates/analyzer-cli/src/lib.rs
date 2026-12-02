//! Library exports for `fdai-code-analyzer` CLI helpers (scanner, autofix, incremental cache, LSP).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod head_to_head;
pub mod edb_shard_cache;
pub mod autofix;
pub mod inc_cache;
pub mod lsp;
pub mod scanner;
