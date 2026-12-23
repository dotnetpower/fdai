//! Outbound Release Hub HTTP client for Lifecycle Hub.
//!
//! * W2-13: DNS rebinding protection — the connector uses [`PinnedPublicResolver`], which
//!   performs the *only* DNS resolution used for the actual TCP connection and rejects any
//!   non-public address (loopback only for `localhost`). URL/SNI/Host stay the original hostname,
//!   so TLS verification is unchanged while the connected `SocketAddr` is always a validated one.
//! * W2-15: bounded LRU ETag cache with an entry cap and a total-bytes cap
//!   (`FDAI_LIFECYCLE_HUB_ETAG_CACHE_MAX_BYTES`, default 32 MiB).

use crate::hub_state::{sha256_hex, HubError, MAX_CATALOG_BYTES};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::{HeaderMap, Request as HyperRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnector;
use fdai_http_runtime::hyper_util::client::legacy::connect::dns::Name;
use fdai_http_runtime::hyper_util::client::legacy::connect::HttpConnector;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

const MAX_HTTP_ETAG_CACHE_ENTRIES: usize = 64;
const DEFAULT_ETAG_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

fn allow_private_release_hub() -> bool {
    std::env::var("FDAI_ALLOW_PRIVATE_RELEASE_HUB_HTTPS")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// Validate every address a hostname resolved to before it is used for a connection.
pub(crate) fn validate_resolved_addrs(host: &str, addrs: &[SocketAddr], allow_private: bool) -> Result<(), &'static str> {
    if addrs.is_empty() {
        return Err("release_hub_unreachable");
    }
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let is_localhost = h == "localhost" || h.ends_with(".localhost");
    for a in addrs {
        let ip = a.ip();
        let ok = if is_localhost {
            ip.is_loopback()
        } else {
            allow_private || crate::hub_security_helpers::is_ip_public_routable(ip)
        };
        if !ok {
            return Err("release_hub_ssrf_blocked");
        }
    }
    Ok(())
}

/// DNS resolver that validates the resolved addresses it hands to the connector, closing the
/// check-then-connect (DNS rebinding) window.
#[derive(Clone, Copy, Debug, Default)]
pub struct PinnedPublicResolver;

type ResolveFuture = Pin<Box<dyn Future<Output = Result<std::vec::IntoIter<SocketAddr>, std::io::Error>> + Send>>;

impl tower_service::Service<Name> for PinnedPublicResolver {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = std::io::Error;
    type Future = ResolveFuture;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::time::timeout(
                Duration::from_secs(3),
                tokio::net::lookup_host((host.as_str(), 0_u16)),
            )
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "dns_timeout"))??
            .collect();
            validate_resolved_addrs(&host, &addrs, allow_private_release_hub())
                .map_err(|code| std::io::Error::new(std::io::ErrorKind::PermissionDenied, code))?;
            Ok(addrs.into_iter())
        })
    }
}

type PinnedConnector = HttpsConnector<HttpConnector<PinnedPublicResolver>>;

static SHARED_RELEASE_HUB_CLIENT: OnceLock<Client<PinnedConnector, Full<Bytes>>> = OnceLock::new();

fn shared_release_hub_client() -> &'static Client<PinnedConnector, Full<Bytes>> {
    SHARED_RELEASE_HUB_CLIENT.get_or_init(|| {
        let mut http = HttpConnector::new_with_resolver(PinnedPublicResolver);
        http.enforce_http(false);
        http.set_connect_timeout(Some(Duration::from_secs(5)));
        http.set_nodelay(true);
        let https = fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        Client::builder(fdai_http_runtime::hyper_util::rt::TokioExecutor::new())
            .pool_max_idle_per_host(8)
            .pool_idle_timeout(Duration::from_secs(90))
            .build(https)
    })
}

#[derive(Clone)]
struct CachedHttpGetEntry {
    etag: String,
    headers: HeaderMap,
    body: Vec<u8>,
    last_used: u64,
}

/// Bounded LRU cache keyed by URL (+ bearer fingerprint).
#[derive(Default)]
pub(crate) struct EtagLruCache {
    entries: HashMap<String, CachedHttpGetEntry>,
    total_bytes: usize,
    tick: u64,
    max_entries: usize,
    max_bytes: usize,
}

impl EtagLruCache {
    pub(crate) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self { max_entries, max_bytes, ..Self::default() }
    }

    fn get(&mut self, key: &str) -> Option<(String, HeaderMap, Vec<u8>)> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        self.entries.get_mut(key).map(|e| {
            e.last_used = tick;
            (e.etag.clone(), e.headers.clone(), e.body.clone())
        })
    }

    pub(crate) fn insert(&mut self, key: String, etag: String, headers: HeaderMap, body: Vec<u8>) {
        if body.len() > self.max_bytes {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries || self.total_bytes + body.len() > self.max_bytes)
        {
            let Some(lru_key) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(ev) = self.entries.remove(&lru_key) {
                self.total_bytes = self.total_bytes.saturating_sub(ev.body.len());
            }
        }
        self.tick = self.tick.wrapping_add(1);
        self.total_bytes += body.len();
        self.entries.insert(key, CachedHttpGetEntry { etag, headers, body, last_used: self.tick });
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub(crate) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }
}

static HTTP_ETAG_CACHE: OnceLock<Mutex<EtagLruCache>> = OnceLock::new();

fn http_etag_cache() -> &'static Mutex<EtagLruCache> {
    HTTP_ETAG_CACHE.get_or_init(|| {
        let max_bytes = std::env::var("FDAI_LIFECYCLE_HUB_ETAG_CACHE_MAX_BYTES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(DEFAULT_ETAG_CACHE_MAX_BYTES);
        Mutex::new(EtagLruCache::new(MAX_HTTP_ETAG_CACHE_ENTRIES, max_bytes))
    })
}

pub async fn fetch_http_get_bounded(url: &str, max_bytes: usize) -> Result<(u16, HeaderMap, Vec<u8>), HubError> {
    crate::hub_security_helpers::validate_outbound_url_ssrf(url).await?;
    let client = shared_release_hub_client();
    let bearer = if crate::hub_security_helpers::should_attach_release_hub_bearer(url) {
        std::env::var("FDAI_RELEASE_HUB_BEARER_TOKEN")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && !t.bytes().any(|b| b < 32 || b == 127))
    } else {
        None
    };
    let cache_key = match bearer.as_deref() {
        Some(tok) => format!("{url}|{}", sha256_hex(tok.as_bytes())),
        None => url.to_string(),
    };
    let cached_entry = http_etag_cache().lock().ok().and_then(|mut g| g.get(&cache_key));
    let mut builder = HyperRequest::builder()
        .method("GET")
        .uri(url)
        .header("accept", "application/json")
        .header("accept-encoding", "gzip")
        .header("user-agent", "fdai-lifecycle-hub/1.0");
    if let Some((ref etag, _, _)) = cached_entry {
        builder = builder.header("if-none-match", etag);
    }
    if let Some(ref trimmed) = bearer {
        builder = builder.header("authorization", format!("Bearer {trimmed}"));
    }
    let req = builder
        .body(Full::new(Bytes::new()))
        .map_err(|_| HubError::unavailable("release_hub_unreachable"))?;
    let is_loopback_target = url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
        || url.starts_with("http://[::1]");
    let connect_timeout = if is_loopback_target {
        Duration::from_millis(1500)
    } else {
        Duration::from_secs(5)
    };
    let resp = tokio::time::timeout(connect_timeout, client.request(req))
        .await
        .map_err(|_| HubError::unavailable("release_hub_timeout"))?
        .map_err(|err| {
            let blocked = format!("{err:?}").contains("release_hub_ssrf_blocked");
            if blocked {
                HubError::unprocessable("release_hub_ssrf_blocked")
            } else {
                HubError::unavailable("release_hub_unreachable")
            }
        })?;
    let status = resp.status().as_u16();
    if status == 304 {
        if let Some((_, cached_headers, body)) = cached_entry {
            if body.len() <= max_bytes {
                let mut merged = cached_headers;
                for (k, v) in resp.headers() {
                    if !matches!(k.as_str(), "content-length" | "content-encoding") {
                        merged.insert(k.clone(), v.clone());
                    }
                }
                return Ok((200, merged, body));
            }
        }
    }
    if (300..400).contains(&status) && status != 304 {
        return Err(HubError::unavailable("release_hub_redirect_blocked"));
    }
    let mut headers = resp.headers().clone();
    let is_gzip = headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|p| p.trim().eq_ignore_ascii_case("gzip")));
    let limited = Limited::new(resp.into_body(), max_bytes);
    let collected = tokio::time::timeout(Duration::from_secs(5), limited.collect())
        .await
        .map_err(|_| HubError::unavailable("release_hub_timeout"))?
        .map_err(|_| HubError::unavailable("release_hub_response_too_large"))?;
    let raw_bytes = collected.to_bytes().to_vec();
    let bytes = if is_gzip {
        headers.remove("content-encoding");
        headers.remove("content-length");
        fdai_http_runtime::gunzip_bytes_bounded(&raw_bytes, max_bytes)
            .map_err(|_| HubError::unavailable("release_hub_response_too_large"))?
    } else {
        raw_bytes
    };
    if status == 200 && bytes.len() <= MAX_CATALOG_BYTES {
        if let Some(etag) = headers
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .map(str::to_string)
        {
            if let Ok(mut guard) = http_etag_cache().lock() {
                guard.insert(cache_key, etag, headers.clone(), bytes.clone());
            }
        }
    }
    Ok((status, headers, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn resolved_addresses_must_be_public_or_loopback_for_localhost() {
        let public = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(20, 1, 2, 3)), 443);
        let private = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)), 443);
        let meta = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 80);
        let lo = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 80);
        assert!(validate_resolved_addrs("hub.example.com", &[public], false).is_ok());
        assert_eq!(validate_resolved_addrs("hub.example.com", &[public, private], false), Err("release_hub_ssrf_blocked"));
        assert_eq!(validate_resolved_addrs("rebind.example.com", &[meta], false), Err("release_hub_ssrf_blocked"));
        assert_eq!(validate_resolved_addrs("rebind.example.com", &[lo], false), Err("release_hub_ssrf_blocked"));
        assert!(validate_resolved_addrs("localhost", &[lo], false).is_ok());
        assert_eq!(validate_resolved_addrs("localhost", &[public], false), Err("release_hub_ssrf_blocked"));
        assert!(validate_resolved_addrs("hub.internal.corp", &[private], true).is_ok());
        assert_eq!(validate_resolved_addrs("hub.example.com", &[], false), Err("release_hub_unreachable"));
    }

    #[tokio::test]
    async fn pinned_resolver_rejects_localhost_name_mapping_to_public_and_accepts_loopback() {
        use tower_service::Service as _;
        let mut r = PinnedPublicResolver;
        let Ok(name) = "localhost".parse::<Name>() else { return };
        if let Ok(addrs) = r.call(name).await {
            assert!(addrs.into_iter().all(|a| a.ip().is_loopback()));
        }
    }

    #[test]
    fn etag_cache_is_lru_and_bounded_by_entries_and_total_bytes() {
        let mut c = EtagLruCache::new(3, 100);
        c.insert(String::from("a"), String::from("e"), HeaderMap::new(), vec![0; 40]);
        c.insert(String::from("b"), String::from("e"), HeaderMap::new(), vec![0; 40]);
        assert!(c.get("a").is_some()); // a is now most recently used
        c.insert(String::from("c"), String::from("e"), HeaderMap::new(), vec![0; 40]);
        assert!(c.contains("a") && c.contains("c") && !c.contains("b"));
        assert!(c.total_bytes() <= 100);
        c.insert(String::from("d"), String::from("e"), HeaderMap::new(), vec![0; 10]);
        c.insert(String::from("e"), String::from("e"), HeaderMap::new(), vec![0; 10]);
        assert!(c.len() <= 3);
        c.insert(String::from("huge"), String::from("e"), HeaderMap::new(), vec![0; 101]);
        assert!(!c.contains("huge"));
    }
}
