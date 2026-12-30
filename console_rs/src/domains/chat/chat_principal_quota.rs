// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Inbound principal-level rate quota guard for Console Chat endpoints (`api_chat_stream`,
//! `api_chat_messages`), preventing new-`correlation_id` flooding from external callers.
//!
//! Zero-Disruption invariant:
//! - In `Shadow` (default) and `Soft` modes, records observations without blocking normal chat.
//! - In `Enforce` mode, returns HTTP 429 only when a single principal exceeds 60 req/min or 600 req/hr.

#[allow(unused_imports)]
use super::*;

use fdai_domain_core::llm_guardrails::{LlmEnforcementMode, PrincipalQuotaTracker};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const CHAT_PRINCIPAL_PER_MIN_LIMIT: u32 = 120;
pub(super) const CHAT_PRINCIPAL_PER_HOUR_LIMIT: u32 = 1_200;

static CHAT_PRINCIPAL_QUOTA: OnceLock<Mutex<PrincipalQuotaTracker>> = OnceLock::new();
static SHADOW_PRINCIPAL_WOULD_BLOCK: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
#[must_use]
pub(super) fn chat_principal_quota_shadow_would_block_count() -> u64 {
    SHADOW_PRINCIPAL_WOULD_BLOCK.load(Ordering::Relaxed)
}

fn extract_principal_key(headers: &HeaderMap) -> String {
    [
        "x-fdai-principal-id",
        "x-fdai-client-id",
        LOCAL_SESSION_HEADER,
        "x-forwarded-for",
    ]
    .iter()
    .find_map(|k| extract_safe_header(headers, k))
    .unwrap_or_else(|| String::from("local-console-operator"))
}

/// The limit counts the signed-in person. Headers that name someone else count only on a console
/// without a sign-in check, because a caller can change them for every request.
pub(super) async fn enforce_chat_principal_quota(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    let viewer = private_data_viewer(state, headers).await;
    let principal = match viewer.owner_id() {
        "" => extract_principal_key(headers),
        owner => owner.to_string(),
    };
    check_principal_quota(&principal, crate::repos::chat::count_chat_request(&state.db, &principal).await)
}

/// `everywhere` counts the requests of this minute and hour at all consoles, this one included.
fn check_principal_quota(principal: &str, everywhere: Option<(u32, u32)>) -> Option<Response> {
    let tracker = CHAT_PRINCIPAL_QUOTA.get_or_init(|| {
        Mutex::new(PrincipalQuotaTracker::new(
            CHAT_PRINCIPAL_PER_MIN_LIMIT,
            CHAT_PRINCIPAL_PER_HOUR_LIMIT,
        ))
    });
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let verdict = tracker
        .lock()
        .map(|mut t| t.check_and_record(principal, now_s))
        .unwrap_or(Ok(()))
        .and(match everywhere {
            Some((minute, _)) if minute > CHAT_PRINCIPAL_PER_MIN_LIMIT => Err("principal_per_minute_quota_exceeded"),
            Some((_, hour)) if hour > CHAT_PRINCIPAL_PER_HOUR_LIMIT => Err("principal_per_hour_quota_exceeded"),
            _ => Ok(()),
        });
    if let Err(code) = verdict {
        if fdai_http_runtime::llm_governor::global_llm_governor().enforcement_mode()
            == LlmEnforcementMode::Enforce
        {
            let mut resp = secure_json_response(
                StatusCode::TOO_MANY_REQUESTS,
                json!({
                    "error": {
                        "status": 429,
                        "code": code,
                        "message": "chat principal rate quota exceeded; retry shortly"
                    }
                }),
            );
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
            return Some(resp);
        }
        SHADOW_PRINCIPAL_WOULD_BLOCK.fetch_add(1, Ordering::Relaxed);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_principal_quota_allows_shadow_and_enforces_flood_limit() {
        let mut tracker = PrincipalQuotaTracker::new(3, 10);
        assert!(tracker.check_and_record("mcp:flood-client", 1_000).is_ok());
        assert!(tracker.check_and_record("mcp:flood-client", 1_001).is_ok());
        assert!(tracker.check_and_record("mcp:flood-client", 1_002).is_ok());
        assert_eq!(
            tracker.check_and_record("mcp:flood-client", 1_003),
            Err("principal_per_minute_quota_exceeded")
        );

        let mut hdrs = HeaderMap::new();
        hdrs.insert(
            "x-fdai-client-id",
            HeaderValue::from_static("test-enforce-flood-client"),
        );
        // Autonomous Enforce mode allows 120 normal requests/min per principal, then blocks the 121st with HTTP 429.
        for _ in 0..CHAT_PRINCIPAL_PER_MIN_LIMIT {
            assert!(check_principal_quota(&extract_principal_key(&hdrs), None).is_none());
        }
        let blocked = check_principal_quota(&extract_principal_key(&hdrs), None)
            .expect("121st request in 1 minute from same principal must be blocked with 429");
        assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);

        // A separate healthy operator principal remains 100% unaffected.
        let mut other = HeaderMap::new();
        other.insert(
            "x-fdai-client-id",
            HeaderValue::from_static("healthy-operator-2"),
        );
        assert!(check_principal_quota(&extract_principal_key(&other), None).is_none());
        // The other consoles count too.
        let limit = CHAT_PRINCIPAL_PER_MIN_LIMIT;
        assert!(check_principal_quota("spread-over-consoles", Some((limit, limit))).is_none());
        assert!(check_principal_quota("spread-over-consoles", Some((limit + 1, limit + 1))).is_some());
        let _ = chat_principal_quota_shadow_would_block_count();
    }
}
