// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shared performance primitives for FDAI Console v1:
//! - Deterministic FNV-1a ETag computation & `If-None-Match` matching
//! - Pure-Rust HTTP `gzip` compression (`flate2`) with SSE/binary exclusions
//! - Bounded `SingleflightTtlCache<K, V>` to eliminate thundering-herd DB/upstream bursts

use flate2::write::GzEncoder;
use flate2::Compression;
use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};

pub const MIN_GZIP_COMPRESS_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerfTelemetrySnapshot {
    pub gzip_responses: u64,
    pub gzip_bytes_saved: u64,
    pub static_304_hits: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
}

static TELEM_GZIP_RESPONSES: AtomicU64 = AtomicU64::new(0);
static TELEM_GZIP_BYTES_SAVED: AtomicU64 = AtomicU64::new(0);
static TELEM_STATIC_304_HITS: AtomicU64 = AtomicU64::new(0);
static TELEM_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static TELEM_CACHE_MISSES: AtomicU64 = AtomicU64::new(0);

pub fn record_gzip_saved(raw_len: usize, compressed_len: usize) {
    TELEM_GZIP_RESPONSES.fetch_add(1, Ordering::Relaxed);
    let saved = raw_len.saturating_sub(compressed_len) as u64;
    if saved > 0 {
        TELEM_GZIP_BYTES_SAVED.fetch_add(saved, Ordering::Relaxed);
    }
}

pub fn record_static_304() {
    TELEM_STATIC_304_HITS.fetch_add(1, Ordering::Relaxed);
}

pub fn record_cache_hit() {
    TELEM_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
}

pub fn record_cache_miss() {
    TELEM_CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
}

#[must_use]
pub fn perf_telemetry_snapshot() -> PerfTelemetrySnapshot {
    PerfTelemetrySnapshot {
        gzip_responses: TELEM_GZIP_RESPONSES.load(Ordering::Relaxed),
        gzip_bytes_saved: TELEM_GZIP_BYTES_SAVED.load(Ordering::Relaxed),
        static_304_hits: TELEM_STATIC_304_HITS.load(Ordering::Relaxed),
        cache_hits: TELEM_CACHE_HITS.load(Ordering::Relaxed),
        cache_misses: TELEM_CACHE_MISSES.load(Ordering::Relaxed),
    }
}

#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[must_use]
pub fn fnv1a_etag_hex(bytes: &[u8]) -> String {
    format!("\"{:016x}\"", fnv1a_64(bytes))
}

#[must_use]
pub fn short_content_hash(bytes: &[u8]) -> String {
    format!("{:08x}", (fnv1a_64(bytes) & 0xffff_ffff) as u32)
}

#[must_use]
pub fn accepts_gzip_encoding(header_val: &str) -> bool {
    // RFC 9110 §12.5.3: explicit `gzip` quality overrides wildcard `*`;
    // reject non-finite / out-of-range / <= 0.0 quality factors.
    let mut explicit_gzip: Option<f32> = None;
    let mut wildcard: Option<f32> = None;
    for raw_item in header_val.split(',') {
        let mut parts = raw_item.split(';');
        let Some(enc) = parts.next().map(str::trim) else {
            continue;
        };
        let is_gzip = enc.eq_ignore_ascii_case("gzip");
        let is_wild = enc == "*";
        if !is_gzip && !is_wild {
            continue;
        }
        let mut q_val: Option<f32> = Some(1.0);
        for param in parts {
            let trimmed = param.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case("q") {
                    match v.trim().parse::<f32>() {
                        Ok(q) if q.is_finite() && (0.0..=1.0).contains(&q) => {
                            q_val = Some(q);
                        }
                        _ => {
                            q_val = None;
                        }
                    }
                }
            }
        }
        let effective = q_val.unwrap_or(0.0);
        if is_gzip {
            explicit_gzip = Some(explicit_gzip.map_or(effective, |prev| prev.max(effective)));
        } else {
            wildcard = Some(wildcard.map_or(effective, |prev| prev.max(effective)));
        }
    }
    if let Some(q) = explicit_gzip {
        return q > 0.0;
    }
    wildcard.is_some_and(|q| q > 0.0)
}

#[must_use]
pub fn is_compressible_content_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    if mime == "text/event-stream" || mime == "application/pdf" {
        return false;
    }
    mime.starts_with("text/")
        || mime == "application/json"
        || mime == "application/javascript"
        || mime == "image/svg+xml"
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
}

#[must_use]
pub fn etag_matches_if_none_match(if_none_match: &str, target_etag: &str) -> bool {
    let target_norm = target_etag
        .trim()
        .strip_prefix("W/")
        .unwrap_or(target_etag.trim());
    if target_norm.is_empty() {
        return false;
    }
    for raw in if_none_match.split(',') {
        let token = raw.trim();
        if token == "*" {
            return true;
        }
        let norm = token.strip_prefix("W/").unwrap_or(token);
        if norm == target_norm {
            return true;
        }
    }
    false
}

#[must_use]
pub fn gzip_compress_bytes(input: &[u8], level: Compression) -> Option<Vec<u8>> {
    let mut enc = GzEncoder::new(Vec::with_capacity(input.len() / 4), level);
    enc.write_all(input).ok()?;
    enc.finish().ok()
}

/// Bounded in-memory TTL cache with per-key singleflight deduplication.
/// Prevents thundering-herd DB/upstream storms when concurrent tabs request the same endpoint.
/// Uses an RAII drop guard on a non-async `std::sync::Mutex` so cancelled or dropped
/// futures never leak keys inside `inflight`.
pub struct SingleflightTtlCache<K, V> {
    ttl: Duration,
    max_entries: usize,
    entries: RwLock<HashMap<K, (Instant, V)>>,
    inflight: Arc<std::sync::Mutex<HashMap<K, Arc<Mutex<()>>>>>,
}

struct InflightCleanupGuard<K: Eq + Hash> {
    inflight: Arc<std::sync::Mutex<HashMap<K, Arc<Mutex<()>>>>>,
    key: Option<K>,
    key_lock: Option<Arc<Mutex<()>>>,
}

impl<K: Eq + Hash> Drop for InflightCleanupGuard<K> {
    fn drop(&mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        let Some(held_lock) = self.key_lock.take() else {
            return;
        };
        if let Ok(mut map) = self.inflight.lock() {
            let matches_entry = map
                .get(&key)
                .is_some_and(|stored| Arc::ptr_eq(stored, &held_lock));
            // Drop our Arc while still holding `map` so no concurrent Drop on another thread
            // can observe an intermediate strong_count and orphan the entry (TOCTOU-free).
            drop(held_lock);
            if matches_entry
                && map
                    .get(&key)
                    .is_some_and(|stored| Arc::strong_count(stored) == 1)
            {
                map.remove(&key);
            }
        }
    }
}

impl<K, V> SingleflightTtlCache<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    #[must_use]
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            ttl,
            max_entries: max_entries.max(1),
            entries: RwLock::new(HashMap::new()),
            inflight: Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    fn acquire_inflight_lock(&self, key: &K) -> InflightCleanupGuard<K> {
        let mut map = self
            .inflight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map.len() > self.max_entries.saturating_mul(2) {
            map.retain(|_, v| Arc::strong_count(v) > 1);
        }
        let key_lock = Arc::clone(
            map.entry(key.clone())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        );
        InflightCleanupGuard {
            inflight: Arc::clone(&self.inflight),
            key: Some(key.clone()),
            key_lock: Some(key_lock),
        }
    }

    #[cfg(test)]
    pub(crate) fn inflight_len(&self) -> usize {
        self.inflight
            .lock()
            .map(|m| m.len())
            .unwrap_or(0)
    }

    pub async fn get_or_load<F, Fut>(&self, key: K, bypass_cache: bool, loader: F) -> V
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = V>,
    {
        if !bypass_cache {
            if let Some(hit) = self.read_fresh(&key).await {
                record_cache_hit();
                return hit;
            }
        }

        let cleanup = self.acquire_inflight_lock(&key);
        let _flight_guard = cleanup.key_lock.as_ref().expect("lock present").lock().await;

        if !bypass_cache {
            if let Some(hit) = self.read_fresh(&key).await {
                record_cache_hit();
                return hit;
            }
        }

        record_cache_miss();
        let value = loader().await;
        self.insert(key, value.clone()).await;
        value
    }

    /// Like `get_or_load`, but only caches `Ok(V)` outcomes so transient errors
    /// or saturation timeouts are never pinned in cache.
    pub async fn get_or_try_load<E, F, Fut>(
        &self,
        key: K,
        bypass_cache: bool,
        loader: F,
    ) -> Result<V, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, E>>,
    {
        if !bypass_cache {
            if let Some(hit) = self.read_fresh(&key).await {
                record_cache_hit();
                return Ok(hit);
            }
        }

        let cleanup = self.acquire_inflight_lock(&key);
        let _flight_guard = cleanup.key_lock.as_ref().expect("lock present").lock().await;

        if !bypass_cache {
            if let Some(hit) = self.read_fresh(&key).await {
                record_cache_hit();
                return Ok(hit);
            }
        }

        record_cache_miss();
        let res = loader().await;
        if let Ok(ref value) = res {
            self.insert(key, value.clone()).await;
        }
        res
    }

    pub async fn invalidate_all(&self) {
        self.entries.write().await.clear();
    }

    async fn read_fresh(&self, key: &K) -> Option<V> {
        let guard = self.entries.read().await;
        let (ts, val) = guard.get(key)?;
        if ts.elapsed() < self.ttl {
            Some(val.clone())
        } else {
            None
        }
    }

    async fn insert(&self, key: K, value: V) {
        let mut guard = self.entries.write().await;
        if guard.len() >= self.max_entries && !guard.contains_key(&key) {
            let ttl = self.ttl;
            guard.retain(|_, (ts, _)| ts.elapsed() < ttl);
            if guard.len() >= self.max_entries {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, (ts, _))| *ts)
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest_key);
                }
            }
        }
        guard.insert(key, (Instant::now(), value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn etag_and_if_none_match_handle_weak_and_list_headers() {
        let etag = fnv1a_etag_hex(b"console-asset-body");
        assert!(etag.starts_with('"') && etag.ends_with('"'));
        assert_eq!(etag, fnv1a_etag_hex(b"console-asset-body"));
        assert_ne!(etag, fnv1a_etag_hex(b"other"));
        assert!(etag_matches_if_none_match(
            &format!("W/{etag}, \"other\""),
            &etag
        ));
        assert!(etag_matches_if_none_match("*", &etag));
        assert!(!etag_matches_if_none_match("\"other\"", &etag));
    }

    #[test]
    fn gzip_negotiation_and_content_type_filter_work() {
        assert!(accepts_gzip_encoding("br, gzip, deflate"));
        assert!(accepts_gzip_encoding("GZIP;q=0.8"));
        assert!(!accepts_gzip_encoding("gzip;q=0, br"));
        assert!(!accepts_gzip_encoding("gzip;q=0, *;q=1"));
        assert!(!accepts_gzip_encoding("*;q=1, gzip;q=0"));
        assert!(!accepts_gzip_encoding("gzip;q=NaN"));
        assert!(!accepts_gzip_encoding("gzip;q=-0.5"));
        assert!(!accepts_gzip_encoding("gzip;q=1.5"));
        assert!(accepts_gzip_encoding("*;q=0.5"));
        assert!(!accepts_gzip_encoding("deflate"));
        assert!(is_compressible_content_type("text/html; charset=utf-8"));
        assert!(is_compressible_content_type("application/json"));
        assert!(is_compressible_content_type(
            "application/javascript; charset=utf-8"
        ));
        assert!(!is_compressible_content_type("text/event-stream"));
        assert!(!is_compressible_content_type("application/pdf"));
        assert!(!is_compressible_content_type("image/png"));
    }

    #[test]
    fn gzip_compresses_repetitive_payload_significantly() {
        let sample = "FDAI Console v1 performance payload ".repeat(100);
        let compressed = gzip_compress_bytes(sample.as_bytes(), Compression::fast());
        assert!(compressed.is_some());
        if let Some(bytes) = compressed {
            assert!(bytes.len() < sample.len() / 4);
        }
    }

    #[tokio::test]
    async fn singleflight_cache_deduplicates_concurrent_loads() {
        let cache: Arc<SingleflightTtlCache<String, usize>> =
            Arc::new(SingleflightTtlCache::new(Duration::from_secs(5), 16));
        let calls = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let c = Arc::clone(&cache);
            let n = Arc::clone(&calls);
            handles.push(tokio::spawn(async move {
                c.get_or_load(String::from("k1"), false, || async move {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    n.fetch_add(1, Ordering::SeqCst) + 1
                })
                .await
            }));
        }
        let mut results = Vec::new();
        for h in handles {
            if let Ok(v) = h.await {
                results.push(v);
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(results, vec![1; 8]);
        assert_eq!(cache.inflight_len(), 0);
    }

    #[tokio::test]
    async fn singleflight_cache_prunes_inflight_entry_when_future_is_cancelled() {
        let cache: Arc<SingleflightTtlCache<String, usize>> =
            Arc::new(SingleflightTtlCache::new(Duration::from_secs(5), 8));
        let c = Arc::clone(&cache);
        let handle = tokio::spawn(async move {
            c.get_or_load(String::from("cancel-key"), false, || async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                42
            })
            .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(cache.inflight_len(), 1);
        handle.abort();
        let _ = handle.await;
        assert_eq!(cache.inflight_len(), 0);
    }
}
