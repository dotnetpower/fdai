// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Values this runtime reports about itself: each one says what was checked, or that nothing was.

use fdai_domain_core::audit_hash_chain::verify_hash_ancestry_window;
use serde_json::{json, Value};

use crate::AzureOpenAiConfig;

/// Model ID that marks a reply this runtime wrote itself. Clients use it to tell that no AI model answered.
pub(crate) const RUNTIME_REPLY_MODEL: &str = "rust-axum-runtime";

/// Links checked from the newest audit record, and rows read to find them past detached history.
const AUDIT_LINK_WINDOW: usize = 50;
pub(crate) const AUDIT_LINK_ROWS: usize = 200;

/// `available` means a model is configured. No request is sent to the model to find out if it answers.
pub(crate) fn chat_health(model: Option<&AzureOpenAiConfig>) -> Value {
    match model {
        Some(az) => json!({
            "available": true,
            "availability_basis": "configuration",
            "mode": "azure-openai-keyless",
            "model": az.deployment,
            "endpoint": az.endpoint
        }),
        None => json!({
            "available": false,
            "availability_basis": "configuration",
            "reason": "no_model_configured",
            "mode": "rust-axum-native",
            "model": "deterministic-runtime",
            "endpoint": null
        }),
    }
}

/// The final chat event when no AI model is configured: the server clock, or a plain "not answered".
pub(crate) fn reply_without_model(prompt: &str, now_iso: &str, request_id: Option<&str>) -> Value {
    let lower = prompt.to_ascii_lowercase();
    let asks_time = ["what time", "current time", "server time", "time is it"]
        .iter()
        .any(|phrase| lower.contains(phrase))
        || ["지금 몇 시", "지금 몇시", "현재 시각", "지금 시각", "서버 시각"]
            .iter()
            .any(|phrase| prompt.contains(phrase));
    let korean = prompt.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c));
    let (answer, source, status, mode, checks, refs, reason) = if asks_time {
        let text = if korean {
            format!("서버 시각은 {now_iso} (UTC)입니다.")
        } else {
            format!("The server time is {now_iso} (UTC).")
        };
        (text, "server-clock", "verified", "observed_fact", 1, json!(["server-clock"]), "server_clock_verified")
    } else {
        let text = if korean {
            "이 환경에는 AI 모델이 설정되어 있지 않아 질문에 답하지 못했습니다."
        } else {
            "No AI model is configured for this environment, so the question was not answered."
        };
        (text.to_string(), "no-model", "unverified", "not_measured", 0, json!([]), "no_model_configured")
    };
    json!({
        "seq": 1,
        "revision": 0,
        "request_id": request_id,
        "status": if asks_time { "answered" } else { "unanswered" },
        "answer": answer,
        "model": RUNTIME_REPLY_MODEL,
        "source": source,
        "usage": null,
        "model_calls": [],
        "verification": {
            "status": status,
            "epistemic_mode": mode,
            "authority": source,
            "checks_completed": checks,
            "checks_total": checks,
            "retries_used": 0,
            "violations_caught": [],
            "evidence_refs": refs,
            "reason_code": reason,
            "execution_authority": false,
            "claims": [],
            "failed_claim_ids": []
        }
    })
}

/// Integrity of the newest audit records, from `(seq, previous_hash, entry_hash)` rows, newest first.
/// `rows` is `None` when the ledger could not be read.
pub(crate) fn audit_integrity(
    rows: Option<&[(i64, String, String)]>,
    record_count: u64,
    now_iso: &str,
) -> Value {
    let Some(rows) = rows else {
        return integrity_unavailable("hash_links_not_read", record_count);
    };
    if rows.is_empty() {
        return integrity_unavailable("no_audit_records", record_count);
    }
    let (gaps, checked, _) = verify_hash_ancestry_window(rows, AUDIT_LINK_WINDOW);
    json!({
        "status": if gaps == 0 { "verified" } else { "failed" },
        "reason": if gaps == 0 { Value::Null } else { json!("current_hash_link_gap") },
        "verified_at": now_iso,
        "current_record_count": record_count,
        "checked_record_count": checked,
        "current_link_gap_count": gaps
    })
}

/// Nothing was checked. The gap count stays a number because clients require one; `status` is what counts.
pub(crate) fn integrity_unavailable(reason: &str, record_count: u64) -> Value {
    json!({
        "status": "unavailable",
        "reason": reason,
        "verified_at": null,
        "current_record_count": record_count,
        "checked_record_count": 0,
        "current_link_gap_count": 0
    })
}

/// State of a source that reads the database. Without a configured database the runtime serves
/// its own in-memory records, which it can always read.
pub(crate) fn database_source_state(configured: bool, reachable: Option<bool>) -> (&'static str, bool, Option<&'static str>) {
    match (configured, reachable) {
        (true, Some(true)) | (false, _) => ("available", true, None),
        (true, _) => ("unavailable", false, Some("database_unreachable")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> AzureOpenAiConfig {
        AzureOpenAiConfig {
            endpoint: String::from("https://example.openai.azure.com"),
            deployment: String::from("gpt-stub"),
            api_version: String::from("v1"),
            token_endpoint_override: None,
        }
    }

    #[test]
    fn chat_is_available_only_with_a_model() {
        assert_eq!(chat_health(None)["available"], false);
        assert_eq!(chat_health(None)["reason"], "no_model_configured");
        let bound = chat_health(Some(&model()));
        assert_eq!(bound["available"], true);
        assert_eq!(bound["availability_basis"], "configuration");
        assert_eq!(bound["model"], "gpt-stub");
    }

    #[test]
    fn reply_without_a_model_is_never_verified_or_counted() {
        for prompt in ["How many incidents are open?", "감사 기록 몇 건이야?", "What is the response time of vm-1?", ""] {
            let done = reply_without_model(prompt, "2026-01-01T00:00:00Z", Some("r1"));
            assert_eq!(done["status"], "unanswered", "{prompt}");
            assert_eq!(done["model"], RUNTIME_REPLY_MODEL);
            assert_eq!(done["verification"]["status"], "unverified");
            assert_eq!(done["verification"]["checks_completed"], 0);
            assert_eq!(done["verification"]["evidence_refs"], json!([]));
            assert!(!done["answer"].as_str().unwrap_or_default().contains("erified"));
        }
    }

    #[test]
    fn server_time_is_backed_by_the_server_clock_only() {
        for prompt in ["What time is it?", "지금 시각 알려줘"] {
            let done = reply_without_model(prompt, "2026-01-01T00:00:00Z", None);
            assert!(done["answer"].as_str().unwrap_or_default().contains("2026-01-01T00:00:00Z"));
            assert_eq!(done["verification"]["status"], "verified");
            assert_eq!(done["verification"]["checks_total"], 1);
            assert_eq!(done["verification"]["evidence_refs"], json!(["server-clock"]));
        }
    }

    #[test]
    fn audit_integrity_reports_what_the_links_show() {
        let row = |seq: i64, prev: &str, own: &str| (seq, prev.to_string(), own.to_string());
        let linked = [row(3, "b", "c"), row(2, "a", "b"), row(1, "0000", "a")];
        let ok = audit_integrity(Some(&linked), 3, "now");
        assert_eq!(ok["status"], "verified");
        assert_eq!(ok["checked_record_count"], 3);

        let broken = [row(3, "x", "c"), row(2, "a", "b"), row(1, "0000", "a")];
        let bad = audit_integrity(Some(&broken), 3, "now");
        assert_eq!(bad["status"], "failed");
        assert_eq!(bad["current_link_gap_count"], 1);

        for value in [audit_integrity(None, 3, "now"), audit_integrity(Some(&[]), 0, "now")] {
            assert_eq!(value["status"], "unavailable");
            assert_eq!(value["verified_at"], Value::Null);
        }
    }

    #[test]
    fn configured_database_is_available_only_when_it_answered() {
        assert_eq!(database_source_state(true, Some(true)).0, "available");
        assert_eq!(database_source_state(true, Some(false)).0, "unavailable");
        assert_eq!(database_source_state(true, None).0, "unavailable");
        assert_eq!(database_source_state(false, None).0, "available");
    }
}
