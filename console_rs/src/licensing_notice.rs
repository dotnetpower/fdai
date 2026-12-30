// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    Json,
};
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use serde::Serialize;
use serde_json::Value;

use crate::AppState;

const MAX_OBSERVATION_AGE_MS: u64 = 300_000;

#[derive(Serialize)]
pub(crate) struct Notice {
    notice: &'static str,
    observed_at: Option<String>,
    valid_for_ms: u64,
}

const NOT_ACTIVATED: Notice = Notice {
    notice: "not-activated",
    observed_at: None,
    valid_for_ms: 0,
};

fn current_notice(payload: &Value, now_ms: u64, console_watermark_free_lite: bool) -> Option<Notice> {
    match payload.get("entitlement_mode") {
        None | Some(Value::Null) => {}
        Some(Value::String(mode)) if mode == "lite-free" => {
            if !console_watermark_free_lite {
                return None;
            }
        }
        Some(_) => return None,
    }
    let mut notice = match payload.get("notice")?.as_str()? {
        "none" => "none",
        "evaluation-ended" => "evaluation-ended",
        _ => return None,
    };
    let observed_at = payload.get("observed_at")?.as_str()?;
    let observation_ms = u64::try_from(parse_rfc3339_epoch_secs(observed_at)?)
        .ok()?
        .checked_mul(1_000)?;
    let age = now_ms.abs_diff(observation_ms);
    if age >= MAX_OBSERVATION_AGE_MS {
        return None;
    }
    let mut valid_for_ms = MAX_OBSERVATION_AGE_MS - age;
    if notice == "none" {
        match payload.get("trial_expires_at")? {
            Value::Null => {}
            Value::String(deadline) => {
                let deadline_ms = u64::try_from(parse_rfc3339_epoch_secs(deadline)?)
                    .ok()?
                    .checked_mul(1_000)?;
                if deadline_ms <= now_ms {
                    notice = "evaluation-ended";
                } else {
                    valid_for_ms = valid_for_ms.min(deadline_ms - now_ms);
                }
            }
            _ => return None,
        }
    }
    // The browser receives a remaining lifetime, not a timestamp it must compare to its clock.
    Some(Notice {
        notice,
        observed_at: Some(observed_at.to_owned()),
        valid_for_ms,
    })
}

pub(crate) async fn api_notice(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ([(header::HeaderName, &'static str); 1], Json<Notice>) {
    // Reuse the same caller bearer (including Easy Auth) or configured local CLI session as
    // the other Operator projections, but never accept an anonymous Operator result.
    let notice = match crate::mutation_auth::validate_authorization_header_syntax(&headers) {
        Ok(auth) if state.upstream.resolve_effective_auth(auth).await.is_some() => {
            read_operator_notice(&state, auth).await
        }
        _ => NOT_ACTIVATED,
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(notice))
}

async fn read_operator_notice(state: &AppState, auth: Option<&str>) -> Notice {
    let response = state.upstream.get_json("/v1/licensing/notice", auth).await;
    if !response.reachable || response.status != StatusCode::OK.as_u16() {
        return NOT_ACTIVATED;
    }
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|now| u64::try_from(now.as_millis()).ok());
    let console_watermark_free_lite = state.stencil.is_watermark_free_lite();
    now_ms
        .zip(response.payload.as_ref())
        .and_then(|(now, payload)| current_notice(payload, now, console_watermark_free_lite))
        .unwrap_or(NOT_ACTIVATED)
}
