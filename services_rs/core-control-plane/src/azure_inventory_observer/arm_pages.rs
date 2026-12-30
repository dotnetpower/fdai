// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Paged Azure Resource Manager listings.

use super::outcome::{FailureKind, FailureSource, ObserverFailure};
use super::{send_arm_json, validate_arm_next_link, ArgQueryPageResult, Method, Value, ARM_LIST_MAX_PAGES};

pub(super) async fn list_arm_paginated(
    initial_url: &str,
    token: &str,
    allow_loopback_test: bool,
) -> Result<ArgQueryPageResult, String> {
    list_arm_pages(initial_url, token, allow_loopback_test, |_| {}).await
}

/// [`list_arm_paginated`] that also shows every page as soon as Azure returns it.
pub(super) async fn list_arm_pages(
    initial_url: &str,
    token: &str,
    allow_loopback_test: bool,
    on_page: impl Fn(&[Value]),
) -> Result<ArgQueryPageResult, String> {
    let mut url = String::from(initial_url);
    let mut all_rows = Vec::new();
    let mut complete = false;
    let mut stopped_by = FailureKind::PageCap;

    for _ in 0..ARM_LIST_MAX_PAGES {
        let resp = send_arm_json(Method::GET, &url, token, None).await?;
        let Some(arr) = resp.get("value").and_then(Value::as_array) else {
            stopped_by = FailureKind::MalformedResponse;
            break;
        };
        on_page(arr);
        all_rows.extend(arr.iter().cloned());
        let next = resp
            .get("nextLink")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match next {
            None => {
                complete = true;
                break;
            }
            Some(next_url) => {
                url = validate_arm_next_link(next_url, allow_loopback_test)?;
            }
        }
    }

    let constraints = if complete {
        Vec::new()
    } else {
        vec![ObserverFailure::new(FailureSource::Arm, stopped_by)]
    };
    Ok(ArgQueryPageResult {
        rows: all_rows,
        complete,
        constraints,
    })
}
