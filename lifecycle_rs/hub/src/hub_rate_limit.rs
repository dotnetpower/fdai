// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! In-process per-principal / per-IP token-bucket rate limiting for Lifecycle Hub ingestion and
//! audit endpoints (W2-14). Exceeding a bucket returns `429 Too Many Requests` + `Retry-After`.
//!
//! Environment:
//! * `FDAI_LIFECYCLE_HUB_RATE_LIMIT` = `off` | `0` | `false` disables all buckets.
//! * `FDAI_LIFECYCLE_HUB_RATE_LIMIT_ENROLLMENT_PER_MIN` (default 30) — enrollment requests.
//! * `FDAI_LIFECYCLE_HUB_RATE_LIMIT_INGEST_PER_MIN` (default 240) — agent state / plan reports.
//! * `FDAI_LIFECYCLE_HUB_RATE_LIMIT_AUDIT_PER_MIN` (default 120) — `/v1/audit` reads.
//!
//! A per-class value of `0` disables that class. The bucket burst equals the per-minute budget.

use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::extract::{ConnectInfo, Request, State};
use fdai_http_runtime::axum::http::header::{self, HeaderValue};
use fdai_http_runtime::axum::http::{Method, StatusCode};
use fdai_http_runtime::axum::response::Response;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_TRACKED_KEYS: usize = 10_000;

/// Rate-limited endpoint classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RateClass {
    Enrollment,
    Ingest,
    Audit,
}

impl RateClass {
    const fn env_key(self) -> &'static str {
        match self {
            Self::Enrollment => "FDAI_LIFECYCLE_HUB_RATE_LIMIT_ENROLLMENT_PER_MIN",
            Self::Ingest => "FDAI_LIFECYCLE_HUB_RATE_LIMIT_INGEST_PER_MIN",
            Self::Audit => "FDAI_LIFECYCLE_HUB_RATE_LIMIT_AUDIT_PER_MIN",
        }
    }

    const fn default_per_min(self) -> u32 {
        match self {
            Self::Enrollment => 30,
            Self::Ingest => 240,
            Self::Audit => 120,
        }
    }
}

/// Classify a request into a rate-limited class (or `None` for unlimited routes).
#[must_use]
pub fn classify_rate_class(method: &Method, path: &str) -> Option<RateClass> {
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match (method, segs.as_slice()) {
        (&Method::POST, ["v1", "installations", _, "enrollment" | "enrollment-request"])
        | (&Method::POST, ["v1", "enrollments", _, "requests"]) => Some(RateClass::Enrollment),
        (&Method::POST, ["v1", "installations", _, "state"])
        | (&Method::POST, ["v1", "installations", _, "plans", _, "reports"]) => Some(RateClass::Ingest),
        (&Method::GET | &Method::HEAD, ["v1", "audit"]) => Some(RateClass::Audit),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

#[derive(Debug, Default)]
struct LimiterInner {
    buckets: HashMap<(RateClass, String), Bucket>,
}

/// Shared token-bucket limiter (cheap to clone).
#[derive(Clone, Debug)]
pub struct HubRateLimiter {
    enabled: bool,
    per_min: [u32; 3],
    inner: Arc<Mutex<LimiterInner>>,
}

fn class_index(class: RateClass) -> usize {
    match class {
        RateClass::Enrollment => 0,
        RateClass::Ingest => 1,
        RateClass::Audit => 2,
    }
}

impl HubRateLimiter {
    #[must_use]
    pub fn new(enabled: bool, enrollment: u32, ingest: u32, audit: u32) -> Self {
        Self {
            enabled,
            per_min: [enrollment, ingest, audit],
            inner: Arc::new(Mutex::new(LimiterInner::default())),
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        let enabled = !std::env::var("FDAI_LIFECYCLE_HUB_RATE_LIMIT")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false" | "no"));
        let read = |c: RateClass| {
            std::env::var(c.env_key())
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or_else(|| c.default_per_min())
        };
        Self::new(
            enabled,
            read(RateClass::Enrollment),
            read(RateClass::Ingest),
            read(RateClass::Audit),
        )
    }

    /// Try to consume one token. Returns `Err(retry_after_secs)` when the bucket is empty.
    pub fn check_at(&self, class: RateClass, key: &str, now: Instant) -> Result<(), u64> {
        let per_min = self.per_min[class_index(class)];
        if !self.enabled || per_min == 0 {
            return Ok(());
        }
        let capacity = f64::from(per_min);
        let refill_per_sec = capacity / 60.0;
        let Ok(mut g) = self.inner.lock() else {
            return Ok(());
        };
        if g.buckets.len() >= MAX_TRACKED_KEYS && !g.buckets.contains_key(&(class, key.to_string())) {
            // Drop fully-refilled (idle) buckets first; if none, drop everything (fail open on
            // memory pressure rather than locking out legitimate agents).
            g.buckets.retain(|(c, _), b| {
                let cap = f64::from(self.per_min[class_index(*c)]);
                let refill = cap / 60.0;
                b.tokens + now.saturating_duration_since(b.last).as_secs_f64() * refill < cap
            });
            if g.buckets.len() >= MAX_TRACKED_KEYS {
                g.buckets.clear();
            }
        }
        let bucket = g
            .buckets
            .entry((class, key.to_string()))
            .or_insert(Bucket { tokens: capacity, last: now });
        let elapsed = now.saturating_duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * refill_per_sec).min(capacity);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let missing = 1.0 - bucket.tokens;
            let secs = (missing / refill_per_sec).ceil();
            Err(if secs.is_finite() && secs >= 1.0 { secs as u64 } else { 1 })
        }
    }
}

fn rate_key(req: &Request) -> String {
    if let Some(p) = req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>() {
        return format!("principal:{}", p.subject_id.to_ascii_lowercase());
    }
    if let Some(ci) = req.extensions().get::<ConnectInfo<SocketAddr>>() {
        return format!("ip:{}", ci.0.ip());
    }
    String::from("anonymous")
}

/// Axum middleware applying [`HubRateLimiter`] after authentication (principal-aware).
pub async fn rate_limit_middleware(
    State(limiter): State<HubRateLimiter>,
    req: Request,
    next: fdai_http_runtime::axum::middleware::Next,
) -> Response {
    if let Some(class) = classify_rate_class(req.method(), req.uri().path()) {
        let key = rate_key(&req);
        if let Err(retry) = limiter.check_at(class, &key, Instant::now()) {
            let mut resp = Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::from("{\"error\":\"rate_limited\"}"))
                .unwrap_or_else(|_| Response::new(Body::empty()));
            if let Ok(hv) = HeaderValue::from_str(&retry.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, hv);
            }
            return resp;
        }
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn token_bucket_limits_per_key_and_refills() {
        let lim = HubRateLimiter::new(true, 2, 0, 60);
        let t0 = Instant::now();
        assert!(lim.check_at(RateClass::Enrollment, "a", t0).is_ok());
        assert!(lim.check_at(RateClass::Enrollment, "a", t0).is_ok());
        let retry = lim.check_at(RateClass::Enrollment, "a", t0).err();
        assert!(retry.is_some_and(|r| (1..=30).contains(&r)), "{retry:?}");
        // Independent key and disabled class.
        assert!(lim.check_at(RateClass::Enrollment, "b", t0).is_ok());
        for _ in 0..100 {
            assert!(lim.check_at(RateClass::Ingest, "a", t0).is_ok());
        }
        // Refill after 30s (2/min => 1 token per 30s).
        assert!(lim.check_at(RateClass::Enrollment, "a", t0 + Duration::from_secs(31)).is_ok());
        let off = HubRateLimiter::new(false, 1, 1, 1);
        for _ in 0..10 {
            assert!(off.check_at(RateClass::Audit, "a", t0).is_ok());
        }
    }

    #[test]
    fn classification_covers_enrollment_ingest_and_audit() {
        assert_eq!(classify_rate_class(&Method::POST, "/v1/installations/i1/enrollment"), Some(RateClass::Enrollment));
        assert_eq!(classify_rate_class(&Method::POST, "/v1/enrollments/i1/requests"), Some(RateClass::Enrollment));
        assert_eq!(classify_rate_class(&Method::POST, "/v1/installations/i1/state"), Some(RateClass::Ingest));
        assert_eq!(classify_rate_class(&Method::POST, "/v1/installations/i1/plans/p/reports"), Some(RateClass::Ingest));
        assert_eq!(classify_rate_class(&Method::GET, "/v1/audit"), Some(RateClass::Audit));
        assert_eq!(classify_rate_class(&Method::GET, "/v1/installations"), None);
    }
}
