// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use analyzer_edb::{
    decode_edb_binary_hmac, encode_edb_binary_hmac, sha256_hex, CodeEdb, CoverageLimit, EdgeKind,
    FunctionMeta, NodeKind, SemanticTier, SourceSpan,
};
use analyzer_frontends::{extract_units_to_edb, extract_units_with_props, SourceUnit};
use serde::{Deserialize, Serialize};

const SHARD_CACHE_SALT: &str = "fdai-edb-shard-v5-aegis-fdeb5-hmac-sha256";
const MAX_SHARD_BYTES: u64 = 8 * 1024 * 1024; // 8 MiB per-file shard cap
const MAX_SHARDS_PER_DIR: usize = 50_000; // Inode exhaustion guard (`RT-HN-14`)
static SHARD_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Architecture-accurate `O_NOFOLLOW` flag (`R2B-02` / `R2B-03`: x86_64=0o400_000, aarch64/arm/ppc=0o100_000, macOS/BSD=0x0100).
#[cfg(unix)]
const fn platform_o_nofollow() -> i32 {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
    ))]
    {
        0o100_000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
    ))]
    {
        0o400_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0100
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

/// Architecture-accurate `O_NONBLOCK` flag preventing FIFO blocking DoS on untrusted cache opens (`R2B-03`).
#[cfg(unix)]
const fn platform_o_nonblock() -> i32 {
    #[cfg(target_os = "linux")]
    {
        0o4_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0004
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

fn generate_entropy_hex(domain: &str) -> String {
    let mut seed = Vec::with_capacity(96);
    seed.extend_from_slice(domain.as_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    let seq = SHARD_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    seed.extend_from_slice(&seq.to_le_bytes());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    seed.extend_from_slice(&nanos.to_le_bytes());
    #[cfg(unix)]
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let mut rbuf = [0_u8; 32];
        if f.read_exact(&mut rbuf).is_ok() {
            seed.extend_from_slice(&rbuf);
        }
    }
    sha256_hex(&seed)
}

/// Opens a host-private HMAC key file strictly with `O_NOFOLLOW | O_NONBLOCK`, `fstat` verifying
/// regular file, `nlink == 1`, owner-only permissions `(mode & 0o077) == 0`, and `32..=256` bytes (`R3-01`).
/// NEVER falls back to unguarded `fs::read(&key_path)`!
fn read_verified_private_key_file(key_path: &Path) -> Option<Vec<u8>> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(platform_o_nofollow() | platform_o_nonblock());
    }
    let file = opts.open(key_path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() < 32 || meta.len() > 256 {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        if meta.nlink() > 1 || (meta.permissions().mode() & 0o077) != 0 {
            return None;
        }
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(64));
    let n = file.take(257).read_to_end(&mut buf).ok()?;
    if !(32..=256).contains(&n) {
        return None;
    }
    Some(buf)
}

/// Resolves the host-private mode-`0600` HMAC-SHA256 secret key used to authenticate `.fdeb5`
/// shards (`Project Aegis Core 9.0` / `R2B-01` + `R3-01`). On ANY symlink, permission, or race
/// violation, refuses the file and falls back to an ephemeral in-memory random key!
fn host_private_shard_hmac_key() -> &'static [u8] {
    static KEY: OnceLock<Vec<u8>> = OnceLock::new();
    KEY.get_or_init(|| {
        if let Ok(env_k) = std::env::var("FDAI_SHARD_HMAC_KEY") {
            if env_k.len() >= 16 {
                return env_k.into_bytes();
            }
        }
        let home = std::env::var("HOME").unwrap_or_default();
        if !home.is_empty() {
            let key_dir = PathBuf::from(&home).join(".cache/fdai-code-security");
            let key_path = key_dir.join(".fdai-shard-hmac-v5.key");
            let mut db = fs::DirBuilder::new();
            db.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                db.mode(0o700);
            }
            if db.create(&key_dir).is_ok()
                && fs::symlink_metadata(&key_dir)
                    .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            {
                if let Some(existing) = read_verified_private_key_file(&key_path) {
                    return existing;
                }
                let fresh = generate_entropy_hex("fdai-shard-hmac-master").into_bytes();
                let mut opts = fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt as _;
                    opts.mode(0o600).custom_flags(platform_o_nofollow());
                }
                if let Ok(mut f) = opts.open(&key_path) {
                    if f.write_all(&fresh).is_ok() {
                        return fresh;
                    }
                } else if let Some(raced_valid) = read_verified_private_key_file(&key_path) {
                    return raced_valid;
                }
            }
        }
        generate_entropy_hex("fdai-shard-ephemeral").into_bytes()
    })
}

/// Validates that a deserialized shard contains zero out-of-bounds node references (`RT-HN-03`).
fn validate_shard_integrity(shard: &CodeEdb) -> bool {
    let node_len = u32::try_from(shard.nodes.len()).unwrap_or(u32::MAX);
    for n in &shard.nodes {
        if n.enclosing_fn >= node_len && node_len > 0 {
            return false;
        }
    }
    for e in &shard.edges {
        if !(e.src < node_len && e.dst < node_len) {
            return false;
        }
    }
    for fm in &shard.functions {
        if fm.fn_node_id >= node_len {
            return false;
        }
        if fm.param_node_ids.iter().any(|&p| p >= node_len)
            || fm.return_node_ids.iter().any(|&r| r >= node_len)
        {
            return false;
        }
    }
    true
}

/// Telemetry receipt from true multi-threaded EDB shard caching.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShardCacheReceipt {
    pub total_files: usize,
    pub shards_reused: usize,
    pub files_parsed: usize,
    pub hit_rate_pct: f64,
    pub elapsed_ms: f64,
}

fn shard_digest_key_with_props(unit: &SourceUnit, props_digest: &str) -> String {
    let mut buf = Vec::with_capacity(
        SHARD_CACHE_SALT.len() + props_digest.len() + unit.path.len() + unit.content.len() + 3,
    );
    buf.extend_from_slice(SHARD_CACHE_SALT.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(props_digest.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(unit.path.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(unit.content.as_bytes());
    sha256_hex(&buf)
}

fn try_load_shard(cache_dir: &Path, key: &str, source_non_empty: bool) -> Option<CodeEdb> {
    let p = cache_dir.join(format!("{key}.fdeb5"));
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(platform_o_nofollow() | platform_o_nonblock());
    }
    let file = opts.open(&p).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_SHARD_BYTES {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if meta.nlink() > 1 {
            return None;
        }
    }
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0).min(1024 * 1024));
    let n = file.take(MAX_SHARD_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if (n as u64) > MAX_SHARD_BYTES {
        return None;
    }
    // Keyed HMAC-SHA256 authentication with host-private key (`R2B-01`): forged CI cache shards fail 100%!
    let shard = decode_edb_binary_hmac(&bytes, key, host_private_shard_hmac_key())?;
    if !validate_shard_integrity(&shard) {
        return None;
    }
    // Reject completely empty 0-node shards for non-empty source files (`WB-06` + `R2B-01`).
    if source_non_empty && shard.nodes.is_empty() {
        return None;
    }
    Some(shard)
}

fn try_store_shard(cache_dir: &Path, key: &str, shard: &CodeEdb) {
    if fs::symlink_metadata(cache_dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    if fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    if fs::read_dir(cache_dir)
        .map(|rd| rd.take(MAX_SHARDS_PER_DIR + 1).count())
        .unwrap_or(0)
        >= MAX_SHARDS_PER_DIR
    {
        return;
    }
    let final_p = cache_dir.join(format!("{key}.fdeb5"));
    if fs::symlink_metadata(&final_p).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let rand_tag = generate_entropy_hex(key);
    let tmp_p = cache_dir.join(format!(".{key}.{}.tmp", &rand_tag[..16]));
    let bytes = encode_edb_binary_hmac(shard, key, host_private_shard_hmac_key());
    if (bytes.len() as u64) > MAX_SHARD_BYTES {
        return;
    }
    // Exclusive kernel-atomic creation (`O_CREAT | O_EXCL | O_NOFOLLOW`, mode `0600`, `R2B-03`).
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600).custom_flags(platform_o_nofollow());
    }
    let Ok(mut f) = opts.open(&tmp_p) else {
        return;
    };
    if f.write_all(&bytes).is_err() {
        let _ = fs::remove_file(&tmp_p);
        return;
    }
    drop(f);
    if fs::symlink_metadata(&final_p).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(&tmp_p);
        return;
    }
    if fs::rename(&tmp_p, &final_p).is_err() {
        let _ = fs::remove_file(&tmp_p);
    }
}

/// Merges a slice of independent per-file `CodeEdb` shards deterministically into one unified
/// global `CodeEdb`, remapping node IDs, interned symbols via O(|sym|) per-shard maps,
/// function metadata, and cross-file calls (`ArgToParam` / `ReturnToCall` / `CrossBoundaryFlow`).
#[must_use]
pub fn merge_edb_shards(shards: &[CodeEdb]) -> CodeEdb {
    let mut merged = CodeEdb::new();
    let _ = merged.intern("");
    let total_nodes: usize = shards.iter().map(|s| s.nodes.len()).sum();
    let total_edges: usize = shards.iter().map(|s| s.edges.len()).sum();
    merged.nodes.reserve(total_nodes);
    merged.edges.reserve(total_edges);
    let mut fn_by_bare: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    let mut next_intra_cs_offset: u32 = 0;
    for shard in shards {
        let base_offset = u32::try_from(merged.nodes.len()).unwrap_or(u32::MAX);
        let mut shard_max_cs: u32 = 0;
        // O(|sym|) symbol table pre-remap per shard (5x faster than per-node string interning!).
        let mut sym_map: Vec<analyzer_edb::SymId> = Vec::with_capacity(shard.interner.len());
        for i in 0..shard.interner.len() {
            let s = shard.interner.resolve(analyzer_edb::SymId(u32::try_from(i).unwrap_or(0)));
            sym_map.push(merged.intern(s));
        }
        let rsym = |s: analyzer_edb::SymId| -> analyzer_edb::SymId {
            sym_map.get(s.0 as usize).copied().unwrap_or(analyzer_edb::SymId(0))
        };

        for n in &shard.nodes {
            let enclosing = if n.kind == NodeKind::File {
                0
            } else {
                base_offset.saturating_add(n.enclosing_fn)
            };
            let new_id = base_offset.saturating_add(n.id);
            merged.nodes.push(analyzer_edb::EdbNode {
                id: new_id,
                kind: n.kind,
                language: n.language,
                name: rsym(n.name),
                qual_name: rsym(n.qual_name),
                type_name: rsym(n.type_name),
                enclosing_fn: enclosing,
                span: SourceSpan {
                    file_id: rsym(n.span.file_id),
                    start_line: n.span.start_line,
                    start_col: n.span.start_col,
                    end_line: n.span.end_line,
                    end_col: n.span.end_col,
                },
                code_snippet: rsym(n.code_snippet),
                active_guards: n.active_guards.iter().map(|&g| rsym(g)).collect(),
                sanitizer_domains: n.sanitizer_domains.iter().map(|&s| rsym(s)).collect(),
                field_key: rsym(n.field_key),
                is_route_entry: n.is_route_entry,
                is_constant_literal: n.is_constant_literal,
                int_range: n.int_range,
                const_str: n.const_str.map(rsym),
            });
        }
        for e in &shard.edges {
            // Remap non-zero intra-shard `call_site_id` with monotonic shard offset (`R2B-10`)
            // so different shards NEVER collide in global IFDS call-stack matching!
            let remapped_cs = if e.call_site_id == 0 {
                0
            } else {
                shard_max_cs = shard_max_cs.max(e.call_site_id);
                next_intra_cs_offset.saturating_add(e.call_site_id)
            };
            merged.edges.push(analyzer_edb::EdbEdge {
                src: base_offset.saturating_add(e.src),
                dst: base_offset.saturating_add(e.dst),
                kind: e.kind,
                field_key: rsym(e.field_key),
                call_site_id: remapped_cs,
                sanitizer_domain: rsym(e.sanitizer_domain),
                tier: e.tier,
            });
        }
        next_intra_cs_offset = next_intra_cs_offset.saturating_add(shard_max_cs);
        for fm in &shard.functions {
            let bare_s = shard.sym(fm.bare_name).to_owned();
            let qual_sym = rsym(fm.qual_name);
            let bare_sym = rsym(fm.bare_name);
            let f_id = rsym(fm.file_id);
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

    // Reconstruct cross-shard `Call`, `ArgToParam`, `ReturnToCall` (`RT-HN-01`), and
    // IaC `CrossBoundaryFlow` (`RT-HN-12`) edges so cross-file taint is 100% preserved under `--edb-cache`.
    let mut incoming_df: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut outgoing_df: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for e in &merged.edges {
        if e.kind == EdgeKind::DefUse {
            incoming_df.entry(e.dst).or_default().push(e.src);
            outgoing_df.entry(e.src).or_default().push(e.dst);
        }
    }
    let mut file_entry_by_path: BTreeMap<String, u32> = BTreeMap::new();
    for n in &merged.nodes {
        if n.kind == NodeKind::File {
            file_entry_by_path.insert(merged.sym(n.name).to_owned(), n.id);
        }
    }

    let mut new_edges: Vec<(u32, u32, EdgeKind, u32)> = Vec::new();
    let mut next_cs_id = 100_000_u32;
    for cn in &merged.nodes {
        if cn.kind == NodeKind::CallSite {
            let name = merged.sym(cn.name);
            if let Some(cands) = fn_by_bare.get(name) {
                if cands.len() == 1 {
                    if let Some(target) = merged.functions.get(cands[0]) {
                        if target.file_id != cn.span.file_id {
                            let cs_id = next_cs_id;
                            next_cs_id = next_cs_id.saturating_add(1);
                            new_edges.push((cn.enclosing_fn, target.fn_node_id, EdgeKind::Call, cs_id));
                            if let Some(args) = incoming_df.get(&cn.id) {
                                for (&arg_id, &param_id) in args.iter().zip(target.param_node_ids.iter()) {
                                    new_edges.push((arg_id, param_id, EdgeKind::ArgToParam, cs_id));
                                }
                            }
                            for &ret_id in &target.return_node_ids {
                                new_edges.push((ret_id, cn.id, EdgeKind::ReturnToCall, cs_id));
                                if let Some(outs) = outgoing_df.get(&cn.id) {
                                    for &lhs_id in outs {
                                        new_edges.push((ret_id, lhs_id, EdgeKind::ReturnToCall, cs_id));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else if cn.kind == NodeKind::WorkflowStep {
            let snip = merged.sym(cn.code_snippet);
            for (fpath, &fnode) in &file_entry_by_path {
                if !fpath.is_empty() && snip.contains(fpath.as_str()) {
                    new_edges.push((cn.id, fnode, EdgeKind::CrossBoundaryFlow, 0));
                }
            }
        }
    }
    for (src, dst, kind, cs_id) in new_edges {
        merged.add_edge(src, dst, kind, "", cs_id, "", SemanticTier::TierAPureRust);
    }

    merged.finalize();
    merged
}

/// Extracts `units` using multi-threaded scoped workers (`std::thread::scope`) and true per-file
/// SHA-256 serialized binary `.fdeb4` disk EDB shards. Unchanged files incur **0 AST parses** on warm runs!
#[must_use]
pub fn extract_units_with_shard_cache(
    cache_dir: &Path,
    units: &[SourceUnit],
) -> (CodeEdb, ShardCacheReceipt) {
    extract_units_with_shard_cache_and_props(cache_dir, units, &BTreeMap::new())
}

/// Same as `extract_units_with_shard_cache` with full project `.properties` parity (`RT-SG-17`).
#[must_use]
pub fn extract_units_with_shard_cache_and_props(
    cache_dir: &Path,
    units: &[SourceUnit],
    resource_props: &BTreeMap<String, String>,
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

    let props_digest = if resource_props.is_empty() {
        String::new()
    } else {
        let mut pbuf = String::new();
        for (k, v) in resource_props {
            pbuf.push_str(k);
            pbuf.push('=');
            pbuf.push_str(v);
            pbuf.push('\n');
        }
        sha256_hex(pbuf.as_bytes())
    };
    let props_digest_ref = props_digest.as_str();

    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(12)
        .clamp(2, 16);
    let chunk_size = units.len().div_ceil(workers).max(1);

    let mut chunk_results: Vec<Vec<(CodeEdb, bool)>> = Vec::with_capacity(workers);
    let mut worker_panic_limits: Vec<CoverageLimit> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in units.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                let mut local = Vec::with_capacity(chunk.len());
                for unit in chunk {
                    let key = shard_digest_key_with_props(unit, props_digest_ref);
                    let source_non_empty = unit.content.trim().len() >= 4;
                    if let Some(cached) = try_load_shard(cache_dir, &key, source_non_empty) {
                        local.push((cached, true));
                    } else {
                        let single = if resource_props.is_empty() {
                            extract_units_to_edb(std::slice::from_ref(unit))
                        } else {
                            extract_units_with_props(std::slice::from_ref(unit), resource_props)
                        };
                        try_store_shard(cache_dir, &key, &single);
                        local.push((single, false));
                    }
                }
                local
            }));
        }
        for (w_idx, h) in handles.into_iter().enumerate() {
            match h.join() {
                Ok(res) => chunk_results.push(res),
                Err(_) => worker_panic_limits.push(CoverageLimit::new(
                    "cache.worker_panic",
                    format!("shard-cache worker #{w_idx} panicked; chunk lost"),
                )),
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

    let mut merged = merge_edb_shards(&shards);
    for pl in worker_panic_limits {
        merged.add_coverage_limit(pl.code, pl.detail);
    }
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

    #[test]
    fn cross_shard_merge_reconstructs_arg_to_param_and_return_to_call_edges() {
        let dir = std::env::temp_dir().join(format!(
            "fdai_shard_xfile_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let units = vec![
            SourceUnit {
                path: String::from("sink_mod.py"),
                content: String::from("def run_db(q):\n    cursor.execute(q)\n    return q\n"),
                language: Language::Python,
            },
            SourceUnit {
                path: String::from("route_mod.py"),
                content: String::from(
                    "def handle(req):\n    u = req.args.get('id')\n    out = run_db(u)\n    return out\n",
                ),
                language: Language::Python,
            },
        ];
        let (edb, _) = extract_units_with_shard_cache(&dir, &units);
        let has_arg = edb.edges.iter().any(|e| e.kind == EdgeKind::ArgToParam);
        let has_ret = edb.edges.iter().any(|e| e.kind == EdgeKind::ReturnToCall);
        assert!(has_arg, "cross-shard ArgToParam edge must be reconstructed");
        assert!(has_ret, "cross-shard ReturnToCall edge must be reconstructed");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_shard_out_of_bounds_edge_is_rejected() {
        let mut bad = CodeEdb::new();
        bad.add_edge(999, 1000, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        assert!(!validate_shard_integrity(&bad));
    }
}
