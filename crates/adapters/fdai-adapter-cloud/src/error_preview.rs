// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The part of a refusal by a model service that a person may read.

use serde_json::Value;

const MAX_CHARS: usize = 220;

/// The start of a refusal, with the names of the content filters that caused it. The filters stand
/// far behind the start, so a cut text alone does not say why the model refused.
pub(crate) fn error_preview(body: &str) -> String {
    let start: String = without_tokens(body).chars().take(MAX_CHARS).collect();
    let parsed: Value = serde_json::from_str(body).unwrap_or_default();
    let filters = parsed["error"]["innererror"]["content_filter_result"].as_object();
    let hit: Vec<&str> = filters
        .into_iter()
        .flatten()
        .filter(|(_, result)| result["filtered"] == true)
        .map(|(name, _)| name.as_str())
        .collect();
    if hit.is_empty() { start } else { format!("[content filter: {}] {start}", hit.join(", ")) }
}

/// Removes every bearer token, not only the word in front of it.
fn without_tokens(text: &str) -> String {
    let mut parts = text.split("Bearer ");
    let mut clean = String::from(parts.next().unwrap_or(""));
    for part in parts {
        let token = |c: char| c.is_ascii_alphanumeric() || "-._~+/=".contains(c);
        clean.push_str("Bearer [REDACTED]");
        clean.push_str(part.trim_start_matches(token));
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_content_filter() {
        let body = format!(
            r#"{{"error":{{"message":"{}","innererror":{{"content_filter_result":{{"hate":{{"filtered":false}},"jailbreak":{{"detected":true,"filtered":true}}}}}}}}}}"#,
            "long ".repeat(60)
        );
        assert!(error_preview(&body).starts_with("[content filter: jailbreak] {"));
    }

    #[test]
    fn a_token_never_stays_in_the_text() {
        let text = "header \"Bearer eyJh.b-c_d/e==\" and Bearer second refused";
        let shown = "header \"Bearer [REDACTED]\" and Bearer [REDACTED] refused";
        assert_eq!(error_preview(text), shown);
    }
}
