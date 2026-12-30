// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Daemon runtime support for Lifecycle Agent: exponential backoff with jitter, a heartbeat
//! file touched after every successful cycle, and an optional tiny `GET /healthz` endpoint
//! (200 while the last successful cycle is fresh, 503 once it goes stale).

use fdai_http_runtime::axum::extract::State;
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::{IntoResponse, Response};
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::ring::rand::{SecureRandom as _, SystemRandom};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const ENV_HEARTBEAT_FILE: &str = "FDAI_AGENT_HEARTBEAT_FILE";
pub const ENV_HEALTH_ADDR: &str = "FDAI_AGENT_HEALTH_ADDR";
pub const ENV_HEALTH_STALE_SECS: &str = "FDAI_AGENT_HEALTH_STALE_SECS";
pub const DEFAULT_HEARTBEAT_FILE: &str = "/state/agent-heartbeat";
pub const DEFAULT_MAX_BACKOFF_SECS: u64 = 300;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Exponential backoff `interval * 2^failures`, capped, plus up to +25% random jitter.
#[must_use]
pub fn backoff_delay(base: Duration, consecutive_failures: u32, cap: Duration, jitter_unit: f64) -> Duration {
    let base = base.max(Duration::from_secs(1));
    let exp = consecutive_failures.min(16);
    let raw = base.saturating_mul(1_u32 << exp).min(cap.max(base));
    let jitter = raw.mul_f64(0.25 * jitter_unit.clamp(0.0, 1.0));
    raw + jitter
}

/// Uniform random value in `[0, 1)` from the system CSPRNG (0.0 on RNG failure).
#[must_use]
pub fn jitter_unit() -> f64 {
    let mut buf = [0_u8; 4];
    if SystemRandom::new().fill(&mut buf).is_err() {
        return 0.0;
    }
    f64::from(u32::from_le_bytes(buf)) / (f64::from(u32::MAX) + 1.0)
}

/// Shared liveness state between the reconcile loop and the health endpoint.
#[derive(Debug)]
pub struct AgentLiveness {
    started_unix: u64,
    last_success_unix: AtomicU64,
    stale_after_secs: u64,
}

impl AgentLiveness {
    #[must_use]
    pub fn new(stale_after_secs: u64) -> Arc<Self> {
        Arc::new(Self {
            started_unix: now_unix(),
            last_success_unix: AtomicU64::new(0),
            stale_after_secs: stale_after_secs.max(1),
        })
    }

    /// Default staleness: comfortably above the poll interval, a full rollout, and max backoff.
    #[must_use]
    pub fn default_stale_after(poll_interval_secs: u64, rollout_timeout_secs: u64) -> u64 {
        (poll_interval_secs.saturating_mul(5))
            .max(rollout_timeout_secs.saturating_mul(2).saturating_add(120))
            .max(DEFAULT_MAX_BACKOFF_SECS * 2)
    }

    pub fn record_success(&self) {
        self.last_success_unix.store(now_unix(), Ordering::SeqCst);
    }

    #[must_use]
    pub fn last_success_unix(&self) -> Option<u64> {
        let v = self.last_success_unix.load(Ordering::SeqCst);
        (v > 0).then_some(v)
    }

    /// Fresh if the last success (or process start, during the initial grace window) is recent.
    #[must_use]
    pub fn is_fresh_at(&self, now: u64) -> bool {
        let reference = self.last_success_unix().unwrap_or(self.started_unix);
        now.saturating_sub(reference) <= self.stale_after_secs
    }

    #[must_use]
    pub fn is_fresh(&self) -> bool {
        self.is_fresh_at(now_unix())
    }
}

/// Writes the heartbeat file (unix seconds + RFC3339) after a successful cycle.
pub fn touch_heartbeat(path: &Path) -> Result<(), String> {
    let body = format!("{} {}\n", now_unix(), fdai_http_runtime::format_utc_rfc3339_now());
    crate::fs_atomic::write_private_atomic(path, body.as_bytes())
}

/// Resolves the heartbeat path: env override, `off` disables, default `/state/agent-heartbeat`
/// only when `/state` exists (so local runs do not fail on a missing mount).
#[must_use]
pub fn resolve_heartbeat_file() -> Option<PathBuf> {
    match std::env::var(ENV_HEARTBEAT_FILE).ok().map(|s| s.trim().to_string()) {
        Some(v) if v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("none") => None,
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => {
            let default = PathBuf::from(DEFAULT_HEARTBEAT_FILE);
            let mounted = default.parent().is_some_and(Path::is_dir);
            mounted.then_some(default)
        }
    }
}

async fn healthz(State(liveness): State<Arc<AgentLiveness>>) -> Response {
    let fresh = liveness.is_fresh();
    let body = serde_json::json!({
        "status": if fresh { "ok" } else { "stale" },
        "service": "fdai-lifecycle-agent",
        "last_success_unix": liveness.last_success_unix(),
        "stale_after_secs": liveness.stale_after_secs,
    });
    let code = if fresh { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (code, [("content-type", "application/json"), ("cache-control", "no-store")], body.to_string()).into_response()
}

pub fn health_router(liveness: Arc<AgentLiveness>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/livez", get(healthz))
        .with_state(liveness)
}

/// Binds the health endpoint and serves it in the background; returns the bound address.
pub async fn spawn_health_server(addr: &str, liveness: Arc<AgentLiveness>) -> Result<SocketAddr, String> {
    let sock: SocketAddr = addr
        .trim()
        .parse()
        .map_err(|e| format!("invalid {ENV_HEALTH_ADDR} '{addr}': {e}"))?;
    let listener = tokio::net::TcpListener::bind(sock)
        .await
        .map_err(|e| format!("failed to bind agent health endpoint {sock}: {e}"))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
    let app = health_router(liveness);
    tokio::spawn(async move {
        if let Err(err) = fdai_http_runtime::axum::serve(listener, app).await {
            eprintln!("[fdai-agent] health endpoint stopped: {err}");
        }
    });
    Ok(bound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_exponentially_and_caps_with_bounded_jitter() {
        let base = Duration::from_secs(30);
        let cap = Duration::from_secs(300);
        assert_eq!(backoff_delay(base, 0, cap, 0.0), Duration::from_secs(30));
        assert_eq!(backoff_delay(base, 1, cap, 0.0), Duration::from_secs(60));
        assert_eq!(backoff_delay(base, 2, cap, 0.0), Duration::from_secs(120));
        assert_eq!(backoff_delay(base, 10, cap, 0.0), Duration::from_secs(300));
        assert_eq!(backoff_delay(base, 40, cap, 0.999), Duration::from_secs(300).mul_f64(1.0 + 0.25 * 0.999));
        let j = jitter_unit();
        assert!((0.0..1.0).contains(&j));
    }

    #[test]
    fn liveness_goes_stale_and_recovers() {
        let l = AgentLiveness::new(60);
        let start = l.started_unix;
        assert!(l.is_fresh_at(start + 30), "grace window before first success");
        assert!(!l.is_fresh_at(start + 61));
        l.record_success();
        let last = l.last_success_unix().unwrap_or(0);
        assert!(l.is_fresh_at(last + 60));
        assert!(!l.is_fresh_at(last + 61));
        assert!(AgentLiveness::default_stale_after(30, 300) >= 720);
    }

    #[tokio::test]
    async fn health_endpoint_reports_200_then_503() -> Result<(), String> {
        let l = AgentLiveness::new(1);
        l.record_success();
        let addr = spawn_health_server("127.0.0.1:0", Arc::clone(&l)).await?;
        let get = |path: &'static str| async move {
            use fdai_http_runtime::http_body_util::{BodyExt as _, Empty};
            use fdai_http_runtime::hyper_util::client::legacy::Client;
            use fdai_http_runtime::hyper_util::rt::TokioExecutor;
            let client = Client::builder(TokioExecutor::new())
                .build_http::<Empty<fdai_http_runtime::axum::body::Bytes>>();
            let resp = client
                .get(format!("http://{addr}{path}").parse().map_err(|e| format!("{e}"))?)
                .await
                .map_err(|e| e.to_string())?;
            let code = resp.status().as_u16();
            let _ = resp.into_body().collect().await;
            Ok::<u16, String>(code)
        };
        assert_eq!(get("/healthz").await?, 200);
        l.last_success_unix.store(1, Ordering::SeqCst);
        assert_eq!(get("/healthz").await?, 503);
        let dir = std::env::temp_dir().join(format!("fdai-hb-{}", std::process::id()));
        let hb = dir.join("agent-heartbeat");
        touch_heartbeat(&hb)?;
        assert!(std::fs::read_to_string(&hb).map_err(|e| e.to_string())?.contains('T'));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
