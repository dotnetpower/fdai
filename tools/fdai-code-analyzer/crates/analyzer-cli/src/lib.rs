//! Library exports for `fdai-code-analyzer` CLI helpers (scanner, autofix, incremental cache, LSP).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod autofix;
pub mod inc_cache;
pub mod lsp;
pub mod scanner;
