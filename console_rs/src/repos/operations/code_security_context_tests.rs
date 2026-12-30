// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn code_security_context_legacy_multiline_and_canonical_are_consistent() {
    let legacy = json!({"line": 17, "snippet": "first\n\nthird"});
    let normalized = sanitize_code_context(Some(&legacy), "fdai.rust.sql-format-string");
    assert_eq!(
        normalized["lines"],
        json!([
            {"number": 17, "text": "first"}, {"number": 18, "text": ""}, {"number": 19, "text": "third"}
        ])
    );
    assert_eq!(sanitize_code_context(Some(&normalized), "rule"), normalized);
}

#[test]
fn code_security_context_legacy_masks_secrets_and_rejects_bad_locations() {
    let secret = json!({"line": 4, "snippet": "sensitive_value"});
    assert_eq!(
        sanitize_code_context(Some(&secret), "gitleaks")["lines"],
        json!([])
    );
    for line in [-1, 0] {
        assert!(
            sanitize_code_context(Some(&json!({"line": line, "snippet": "text"})), "rule")
                .is_null()
        );
    }
    let claimed_mask =
        json!({"redacted": true, "lines": [{"number": 1, "text": "sensitive_value"}]});
    assert_eq!(
        sanitize_code_context(Some(&claimed_mask), "gitleaks")["lines"],
        json!([])
    );
    let extremes =
        json!({"highlight_start": i64::MAX, "lines": [{"number": i64::MIN, "text": "text"}]});
    assert_eq!(
        sanitize_code_context(Some(&extremes), "rule")["lines"],
        json!([])
    );
}

#[test]
fn code_security_context_preserves_long_source_lines() {
    let text = "value".repeat(80);
    let raw = json!({"highlight_start": 2, "lines": [{"number": 2, "text": text}]});
    assert_eq!(
        sanitize_code_context(Some(&raw), "rule")["lines"][0]["text"],
        text
    );
}
