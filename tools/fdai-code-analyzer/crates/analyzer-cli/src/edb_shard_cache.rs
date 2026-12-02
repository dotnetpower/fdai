//! True Multi-Threaded Extraction & Per-File Serialized Disk EDB Shard Cache
//! (`edb_shard_cache.rs`, `#![forbid(unsafe_code)]`).
//!
//! Splits repository extraction into independent per-file `CodeEdb` shards:
//! - Cold scan: extracts uncached units concurrently via `std::thread::scope` and persists
//!   per-file serialized shards (`<cache_dir>/<sha256>.shard.json`) with symlink-safe atomic writes.
//! - Warm scan (`--edb-cache <dir>`): deserializes unchanged file shards directly from disk
//!   (**0 Tree-sitter/`syn` parses on unchanged files**) and merges deterministically into a
//!   unified global `CodeEdb` with cross-file call-graph resolution!

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use analyzer_edb::{sha256_hex, CodeEdb, EdgeKind, FunctionMeta, SemanticTier, SourceSpan};
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use serde::{Deserialize, Serialize};

const SHARD_CACHE_SALT: &str = "fdai-edb-shard-v3-hypernova";
const MAX_SHARD_BYTES: u64 = 8 * 1024 * 1024; // 8 MiB per-file shard cap

/// Telemetry receipt from true multi-threaded EDB shard caching.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShardCacheReceipt {
    pub total_files: usize,
    pub shards_reused: usize,
    pub files_parsed: usize,
    pub hit_rate_pct: f64,
    pub elapsed_ms: f64,
}

fn shard_digest_key(unit: &SourceUnit) -> String {
    let mut buf = Vec::with_capacity(SHARD_CACHE_SALT.len() + unit.path.len() + unit.content.len() + 2);
    buf.extend_from_slice(SHARD_CACHE_SALT.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(unit.path.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(unit.content.as_bytes());
    sha256_hex(&buf)
}

fn try_load_shard(cache_dir: &Path, key: &str) -> Option<CodeEdb> {
    let p = cache_dir.join(format!("{key}.shard.json"));
    let meta = fs::symlink_metadata(&p).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SHARD_BYTES {
        return None;
    }
    let bytes = fs::read(&p).ok()?;
    serde_json::from_slice::<CodeEdb>(&bytes).ok()
}

fn try_store_shard(cache_dir: &Path, key: &str, shard: &CodeEdb) {
    if fs::symlink_metadata(cache_dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    if fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let final_p = cache_dir.join(format!("{key}.shard.json"));
    if fs::symlink_metadata(&final_p).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let tmp_p = cache_dir.join(format!(".{key}.{}.tmp", std::process::id()));
    if fs::symlink_metadata(&tmp_p).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(shard) {
        if (bytes.len() as u64) <= MAX_SHARD_BYTES && fs::write(&tmp_p, &bytes).is_ok() {
            let _ = fs::rename(&tmp_p, &final_p);
        }
    }
}

/// Merges a slice of independent per-file `CodeEdb` shards deterministically into one unified
/// global `CodeEdb`, remapping node IDs, interned symbols, function metadata, and cross-file calls.
#[must_use]
pub fn merge_edb_shards(shards: &[CodeEdb]) -> CodeEdb {
    let mut merged = CodeEdb::new();
    let mut fn_by_bare: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    for shard in shards {
        let base_offset = u32::try_from(merged.nodes.len()).unwrap_or(u32::MAX);
        for n in &shard.nodes {
            let file_s = shard.sym(n.span.file_id);
            let file_id = merged.intern(file_s);
            let span = SourceSpan {
                file_id,
                start_line: n.span.start_line,
                start_col: n.span.start_col,
                end_line: n.span.end_line,
                end_col: n.span.end_col,
            };
            let enclosing = if n.enclosing_fn == 0 {
                0
            } else {
                base_offset.saturating_add(n.enclosing_fn)
            };
            let new_id = merged.add_node(
                n.kind,
                n.language,
                shard.sym(n.name),
                shard.sym(n.qual_name),
                shard.sym(n.type_name),
                enclosing,
                span,
                shard.sym(n.code_snippet),
            );
            let san_syms: Vec<_> = n
                .sanitizer_domains
                .iter()
                .map(|&s| merged.intern(shard.sym(s)))
                .collect();
            let guard_syms: Vec<_> = n
                .active_guards
                .iter()
                .map(|&g| merged.intern(shard.sym(g)))
                .collect();
            let const_sym = n.const_str.map(|cs| merged.intern(shard.sym(cs)));
            if let Some(dst) = merged.nodes.get_mut(new_id as usize) {
                dst.sanitizer_domains = san_syms;
                dst.active_guards = guard_syms;
                dst.is_route_entry = n.is_route_entry;
                dst.is_constant_literal = n.is_constant_literal;
                dst.int_range = n.int_range;
                dst.const_str = const_sym;
            }
        }
        for e in &shard.edges {
            merged.add_edge(
                base_offset.saturating_add(e.src),
                base_offset.saturating_add(e.dst),
                e.kind,
                shard.sym(e.field_key),
                e.call_site_id,
                shard.sym(e.sanitizer_domain),
                e.tier,
            );
        }
        for fm in &shard.functions {
            let bare_s = shard.sym(fm.bare_name).to_owned();
            let qual_sym = merged.intern(shard.sym(fm.qual_name));
            let bare_sym = merged.intern(&bare_s);
            let f_id = merged.intern(shard.sym(fm.file_id));
            let f_idx = merged.functions.len();
            merged.functions.push(FunctionMeta {
                fn_node_id: base_offset.saturating_add(fm.fn_node_id),
                language: fm.language,
                qual_name: qual_sym,
                bare_name: bare_sym,
                file_id: f_id,
                body_digest: fm.body_digest.clone(),
                param_node_ids: fm
                    .param_node_ids
                    .iter()
                    .map(|&id| base_offset.saturating_add(id))
                    .collect(),
                return_node_ids: fm
                    .return_node_ids
                    .iter()
                    .map(|&id| base_offset.saturating_add(id))
                    .collect(),
                is_route_entry: fm.is_route_entry,
                has_auth_guard: fm.has_auth_guard,
            });
            fn_by_bare.entry(bare_s).or_default().push(f_idx);
        }
        for cl in &shard.coverage_limits {
            merged.add_coverage_limit(cl.code.clone(), cl.detail.clone());
        }
    }

    // Link obvious cross-shard unique-callee call edges so cross-file taint remains intact after shard merge.
    let call_links: Vec<(u32, u32)> = merged
        .nodes
        .iter()
        .filter(|n| n.kind == analyzer_edb::NodeKind::CallSite)
        .filter_map(|cn| {
            let name = merged.sym(cn.name);
            let cands = fn_by_bare.get(name)?;
            if cands.len() == 1 {
                let target = merged.functions.get(cands[0])?;
                if target.file_id != cn.span.file_id {
                    return Some((cn.enclosing_fn, target.fn_node_id));
                }
            }
            None
        })
        .collect();
    for (src_fn, dst_fn) in call_links {
        merged.add_edge(src_fn, dst_fn, EdgeKind::Call, "", 0, "", SemanticTier::TierAPureRust);
    }

    merged.finalize();
    merged
}

/// Extracts `units` using multi-threaded scoped workers (`std::thread::scope`) and true per-file
/// SHA-256 serialized disk EDB shards. Unchanged files incur **0 AST parses** on warm runs!
#[must_use]
pub fn extract_units_with_shard_cache(
    cache_dir: &Path,
    units: &[SourceUnit],
) -> (CodeEdb, ShardCacheReceipt) {
    let t0 = Instant::now();
    if units.is_empty() {
        return (
            CodeEdb::new(),
            ShardCacheReceipt {
                total_files: 0,
                shards_reused: 0,
                files_parsed: 0,
                hit_rate_pct: 100.0,
                elapsed_ms: 0.0,
            },
        );
    }

    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(4)
        .clamp(2, 8);
    let chunk_size = units.len().div_ceil(workers).max(1);

    let mut chunk_results: Vec<Vec<(CodeEdb, bool)>> = Vec::with_capacity(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in units.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                let mut local = Vec::with_capacity(chunk.len());
                for unit in chunk {
                    let key = shard_digest_key(unit);
                    if let Some(cached) = try_load_shard(cache_dir, &key) {
                        local.push((cached, true));
                    } else {
                        let single = extract_units_to_edb(std::slice::from_ref(unit));
                        try_store_shard(cache_dir, &key, &single);
                        local.push((single, false));
                    }
                }
                local
            }));
        }
        for h in handles {
            if let Ok(res) = h.join() {
                chunk_results.push(res);
            }
        }
    });

    let mut shards: Vec<CodeEdb> = Vec::with_capacity(units.len());
    let mut shards_reused = 0_usize;
    let mut files_parsed = 0_usize;
    for batch in chunk_results {
        for (shard, reused) in batch {
            if reused {
                shards_reused += 1;
            } else {
                files_parsed += 1;
            }
            shards.push(shard);
        }
    }

    let merged = merge_edb_shards(&shards);
    let total_files = units.len();
    let hit_rate_pct =
        ((shards_reused as f64) * 100.0 / (total_files as f64) * 100.0).round() / 100.0;
    let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    (
        merged,
        ShardCacheReceipt {
            total_files,
            shards_reused,
            files_parsed,
            hit_rate_pct,
            elapsed_ms,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::Language;

    #[test]
    fn true_serialized_shard_cache_skips_ast_parsing_on_warm_run_and_merges_cleanly() {
        let dir = std::env::temp_dir().join(format!("fdai_shard_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let mut units = vec![
            SourceUnit {
                path: String::from("a.py"),
                content: String::from("@app.get('/a')\ndef a(req):\n    return cursor.execute('SELECT ' + req.args)\n"),
                language: Language::Python,
            },
            SourceUnit {
                path: String::from("b.rs"),
                content: String::from("pub fn helper(x: u32) -> u32 { x + 1 }\n"),
                language: Language::Rust,
            },
        ];

        let (edb1, r1) = extract_units_with_shard_cache(&dir, &units);
        assert_eq!(r1.shards_reused, 0);
        assert_eq!(r1.files_parsed, 2);
        assert!(!edb1.nodes.is_empty());

        // Warm run: 100% reused from disk shards, 0 files parsed!
        let (edb2, r2) = extract_units_with_shard_cache(&dir, &units);
        assert_eq!(r2.shards_reused, 2);
        assert_eq!(r2.files_parsed, 0);
        assert!((r2.hit_rate_pct - 100.0).abs() < f64::EPSILON);
        assert_eq!(edb2.nodes.len(), edb1.nodes.len());

        // Modify 1 file: only 1 file re-parsed, 1 shard reused!
        units[1].content = String::from("pub fn helper(x: u32) -> u32 { x + 2 }\n");
        let (_edb3, r3) = extract_units_with_shard_cache(&dir, &units);
        assert_eq!(r3.shards_reused, 1);
        assert_eq!(r3.files_parsed, 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
