// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Signs a person in for a test, the way that the Console passes a person on to Core.
#![allow(clippy::expect_used)]

const KEY: &str = "test-only-easy-auth-assertion-key-0001";

/// Sets up the check of sign-ins and returns the `Authorization` header of `person`.
/// Every test runs in its own process, so the variables reach no other test.
pub(crate) fn bearer(person: &str, role: &str) -> String {
    use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
    for (name, value) in [
        ("FDAI_ENTRA_TENANT_ID", "00000000-0000-0000-0000-000000000000"),
        ("FDAI_API_AUDIENCE", "api://test"),
        ("FDAI_EASY_AUTH_ASSERTION_KEY", KEY),
    ] {
        std::env::set_var(name, value);
    }
    let principal = fdai_http_runtime::serde_json::json!({"auth_typ": "aad", "claims": [
        {"typ": "oid", "val": person}, {"typ": "roles", "val": role}
    ]});
    let encoded = STANDARD.encode(principal.to_string());
    let token = fdai_http_runtime::auth::mint_easy_auth_assertion_jwt(KEY, &encoded, None, None, None);
    format!("Bearer {}", token.expect("token"))
}
