// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which origins may receive the Azure Resource Manager token.

use super::AZURE_ARM_BASE_URL;

/// Fail-closed ARM endpoint allowlist (SSRF defense).
pub fn validate_arm_base_url(
    base_url: &str,
    allow_loopback_test: bool,
) -> Result<String, &'static str> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case(AZURE_ARM_BASE_URL) {
        return Ok(String::from(AZURE_ARM_BASE_URL));
    }
    if allow_loopback_test && fdai_contracts::loopback::is_loopback_http_url(trimmed) {
        return Ok(String::from(trimmed));
    }
    Err("ARM base URL rejected: only https://management.azure.com is allowed")
}

pub(super) fn validate_arm_next_link(
    next_link: &str,
    allow_loopback_test: bool,
) -> Result<String, &'static str> {
    let trimmed = next_link.trim();
    if trimmed.starts_with("https://management.azure.com/") {
        return Ok(String::from(trimmed));
    }
    if allow_loopback_test && fdai_contracts::loopback::is_loopback_http_url(trimmed) {
        return Ok(String::from(trimmed));
    }
    Err("ARM nextLink rejected: origin is outside https://management.azure.com")
}
