// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure resource tag parsing, validation, CLI formatting, and tag-policy failure classification.

use crate::hub_bootstrap_exec::FailureClassification;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_AZURE_TAGS: usize = 50;
const MAX_TAG_KEY_LEN: usize = 128;
const MAX_TAG_VALUE_LEN: usize = 256;

/// Default generic Azure resource tags pre-populated for new Lifecycle Hub bootstrap sessions.
#[must_use]
pub fn default_resource_tags() -> BTreeMap<String, String> {
    let mut tags = BTreeMap::new();
    tags.insert(String::from("env"), String::from("prd"));
    tags.insert(String::from("service"), String::from("fdai"));
    tags
}

/// Canonical FDAI ownership and governance base tag set (`fdai:*` namespace)
/// per `docs/roadmap/deployment/deployment-resource-conventions.md`.
#[must_use]
pub fn fdai_base_tags(
    deployment_mode: &str,
    region: &str,
    layer: &str,
) -> BTreeMap<String, String> {
    let mut tags = BTreeMap::new();
    let env_val = if deployment_mode.trim().eq_ignore_ascii_case("test") {
        "dev"
    } else {
        "prod"
    };
    let layer_val = match layer.trim().to_ascii_lowercase().as_str() {
        "ops-bootstrap" => "ops-bootstrap",
        _ => "control-plane",
    };
    tags.insert(String::from("fdai:managed"), String::from("true"));
    tags.insert(String::from("fdai:workload"), String::from("fdai"));
    tags.insert(String::from("fdai:env"), String::from(env_val));
    if let Ok(token) = fdai_contracts::azure_naming::azure_region_short_name(region) {
        tags.insert(String::from("fdai:region-token"), String::from(token));
    }
    tags.insert(String::from("fdai:layer"), String::from(layer_val));
    tags.insert(
        String::from("fdai:managed-by"),
        String::from("fdai-lifecycle-hub"),
    );
    tags.insert(String::from("fdai:vertical"), String::from("shared"));
    tags
}

/// Merges deployment/user-supplied tags on top of canonical FDAI `base_tags`.
///
/// Enforces:
/// - `fdai:*` keys and values remain stable and lowercase.
/// - `fdai:managed=true` ownership marker is always preserved.
/// - Total tag count never exceeds Azure's 50-tag limit.
pub fn merge_fdai_base_tags(
    base: &BTreeMap<String, String>,
    user_tags: Option<&BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, &'static str> {
    let mut out = validate_resource_tags_map(base)?;
    if let Some(extra) = user_tags {
        let valid_extra = validate_resource_tags_map(extra)?;
        for (k, v) in valid_extra {
            if k.to_ascii_lowercase().starts_with("fdai:") {
                let norm_key = k.to_ascii_lowercase();
                if norm_key == "fdai:managed" {
                    // Ownership marker cannot be disabled or overridden away from "true".
                    out.insert(String::from("fdai:managed"), String::from("true"));
                } else {
                    out.insert(norm_key, v.to_ascii_lowercase());
                }
            } else {
                out.insert(k, v);
            }
        }
    }
    out.insert(String::from("fdai:managed"), String::from("true"));
    if out.len() > MAX_AZURE_TAGS {
        return Err("too_many_resource_tags");
    }
    Ok(out)
}
fn is_valid_tag_key(key: &str) -> bool {
    if key.is_empty() || key.len() > MAX_TAG_KEY_LEN || key.starts_with('-') {
        return false;
    }
    !key.chars().any(|c| {
        c.is_control() || matches!(c, '<' | '>' | '%' | '&' | '\\' | '?' | '/' | '=')
    })
}

fn is_valid_tag_value(val: &str) -> bool {
    !val.is_empty() && val.len() <= MAX_TAG_VALUE_LEN && !val.chars().any(char::is_control)
}

/// Validates an already-structured tag map into canonical trimmed key/value pairs.
pub fn validate_resource_tags_map(
    raw: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, &'static str> {
    if raw.len() > MAX_AZURE_TAGS {
        return Err("too_many_resource_tags");
    }
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        let key = k.trim();
        let val = v.trim();
        if !is_valid_tag_key(key) || !is_valid_tag_value(val) {
            return Err("invalid_resource_tags");
        }
        out.insert(key.to_string(), val.to_string());
    }
    Ok(out)
}

/// Parses comma-, semicolon-, or newline-separated `key=value` Azure resource tags.
pub fn parse_resource_tags_str(raw: &str) -> Result<BTreeMap<String, String>, &'static str> {
    let mut out = BTreeMap::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            return Err("invalid_resource_tags");
        };
        let key = k.trim();
        let val = v.trim();
        if !is_valid_tag_key(key) || !is_valid_tag_value(val) {
            return Err("invalid_resource_tags");
        }
        if !out.contains_key(key) && out.len() >= MAX_AZURE_TAGS {
            return Err("too_many_resource_tags");
        }
        out.insert(key.to_string(), val.to_string());
    }
    Ok(out)
}

/// Parses a JSON payload field (`null`, string `"k=v, k2=v2"`, or object `{"k": "v"}`).
pub fn parse_resource_tags_value(val: &Value) -> Result<BTreeMap<String, String>, &'static str> {
    match val {
        Value::Null => Ok(BTreeMap::new()),
        Value::String(s) => parse_resource_tags_str(s),
        Value::Object(map) => {
            if map.len() > MAX_AZURE_TAGS {
                return Err("too_many_resource_tags");
            }
            let mut out = BTreeMap::new();
            for (k, v) in map {
                let Some(v_str) = v.as_str() else {
                    return Err("invalid_resource_tags");
                };
                let key = k.trim();
                let val_trimmed = v_str.trim();
                if !is_valid_tag_key(key) || !is_valid_tag_value(val_trimmed) {
                    return Err("invalid_resource_tags");
                }
                out.insert(key.to_string(), val_trimmed.to_string());
            }
            Ok(out)
        }
        _ => Err("invalid_resource_tags"),
    }
}

/// Canonical human-readable `k1=v1, k2=v2` representation for inputs and plan previews.
#[must_use]
pub fn format_resource_tags_input(tags: &BTreeMap<String, String>) -> String {
    tags.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Deterministic digest fragment representing the configured tag set.
#[must_use]
pub fn resource_tags_digest_fragment(tags: &BTreeMap<String, String>) -> String {
    tags.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Appends validated `--tag key=value` arguments to a deploy-script `argv`.
pub fn append_deploy_script_tag_args(
    argv: &mut Vec<String>,
    tags: &BTreeMap<String, String>,
) -> Result<(), &'static str> {
    let valid = validate_resource_tags_map(tags)?;
    for (k, v) in valid {
        argv.push(String::from("--tag"));
        argv.push(format!("{k}={v}"));
    }
    Ok(())
}

/// Escapes a string for safe display inside double quotes in a shell CLI snippet.
fn escape_double_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '\\' | '"' | '$' | '`') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Formats `--tags "k1=v1" "k2=v2"` for `az group create` handoff commands (empty if no tags).
#[must_use]
pub fn format_az_tags_cli_fragment(tags: &BTreeMap<String, String>) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let mut out = String::from(" --tags");
    for (k, v) in tags {
        out.push_str(" \"");
        out.push_str(&escape_double_quoted(&format!("{k}={v}")));
        out.push('"');
    }
    out
}

/// Formats `--tags ...` for Subscription Admin RG handoff commands, merging canonical
/// `fdai:*` base tags, user-supplied tags, and any policy-required placeholder tags.
#[must_use]
pub fn format_handoff_rg_tags_fragment(
    deployment_mode: &str,
    region: &str,
    install_target: &str,
    user_tags: &BTreeMap<String, String>,
    policy_required_tags: Option<&[String]>,
) -> String {
    let layer = if install_target == "lifecycle-hub" {
        "ops-bootstrap"
    } else {
        "control-plane"
    };
    let base = fdai_base_tags(deployment_mode, region, layer);
    let merged = merge_fdai_base_tags(&base, (!user_tags.is_empty()).then_some(user_tags))
        .unwrap_or(base);
    let mut frag = format_az_tags_cli_fragment(&merged);
    if let Some(req_tags) = policy_required_tags.filter(|t| !t.is_empty()) {
        let missing: Vec<String> = req_tags
            .iter()
            .filter(|k| !merged.keys().any(|ek| ek.eq_ignore_ascii_case(k)))
            .map(|k| format!("\"{}=<value>\"", escape_double_quoted(k)))
            .collect();
        if !missing.is_empty() {
            frag.push(' ');
            frag.push_str(&missing.join(" "));
        }
    }
    frag
}

/// Formats `--tag "k1=v1" --tag "k2=v2"` for Equivalent CLI preview lines.
#[must_use]
pub fn format_equivalent_cli_tags_suffix(tags: &BTreeMap<String, String>) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (k, v) in tags {
        out.push_str(" --tag \"");
        out.push_str(&escape_double_quoted(&format!("{k}={v}")));
        out.push('"');
    }
    out
}

/// Structured Azure Policy tag constraint extracted from ARM `evaluatedExpressions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyTagConstraint {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_value: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_values: Vec<String>,
}

fn clean_candidate_tag_key(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| {
            matches!(
                c,
                '\'' | '"' | '`' | '\\' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | '.' | ':' | ';'
            )
        });
    if trimmed.is_empty() || trimmed.len() > 64 || !is_valid_tag_key(trimmed) {
        return None;
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    {
        return None;
    }
    if !trimmed.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    // Reject opaque hex IDs (e.g., policy assignment names like "9eb3494ab7a9459bb937e555").
    if trimmed.len() >= 16 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "a" | "an"
            | "the"
            | "tag"
            | "tags"
            | "tagname"
            | "value"
            | "values"
            | "name"
            | "key"
            | "keys"
            | "policy"
            | "resource"
            | "resources"
            | "resourcegroup"
            | "resourcegroups"
            | "subscription"
            | "subscriptions"
            | "group"
            | "groups"
            | "required"
            | "missing"
            | "mandatory"
            | "allowed"
            | "disallowed"
            | "azure"
            | "and"
            | "or"
            | "on"
            | "in"
            | "of"
            | "for"
            | "to"
            | "with"
            | "must"
            | "be"
            | "is"
            | "are"
            | "was"
            | "not"
            | "set"
            | "code"
            | "message"
            | "target"
            | "type"
            | "info"
            | "error"
            | "errors"
            | "details"
            | "field"
            | "fields"
            | "path"
            | "result"
            | "reason"
            | "reasons"
            | "operator"
            | "expression"
            | "expressionkind"
            | "expressionvalue"
            | "targetvalue"
            | "additionalinfo"
            | "evaluationdetails"
            | "evaluatedexpressions"
            | "policyevaluationdetails"
            | "policydefinitionid"
            | "policydefinitionname"
            | "policydefinitiondisplayname"
            | "policydefinitionversion"
            | "policydefinitioneffect"
            | "policyassignmentid"
            | "policyassignmentname"
            | "policyassignmentdisplayname"
            | "policyassignmentscope"
            | "policyassignmentparameters"
            | "policysetdefinitionid"
            | "policysetdefinitionname"
            | "policysetdefinitiondisplayname"
            | "policyexemptionids"
            | "policyenrollmentids"
    ) {
        return None;
    }
    Some(trimmed.to_string())
}

fn extract_tag_key_from_expression(expr: &str) -> Option<String> {
    let trimmed = expr.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("tags[") {
        let orig_rest = &trimmed[trimmed.len() - rest.len()..];
        let close = orig_rest.find(']')?;
        let inner = &orig_rest[..close];
        return clean_candidate_tag_key(inner);
    }
    if let Some(rest) = lower.strip_prefix("tags.") {
        let orig_rest = &trimmed[trimmed.len() - rest.len()..];
        return clean_candidate_tag_key(orig_rest);
    }
    None
}

fn extract_json_objects_from_text(text: &str) -> Vec<Value> {
    let mut parsed = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && parsed.len() < 32 {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        // Only spend work scanning JSON objects that plausibly relate to Azure Policy details.
        let tail = &text[i..];
        if !(tail.contains("tags[")
            || tail.contains("tags.")
            || tail.contains("Tags[")
            || tail.contains("evaluatedExpressions")
            || tail.contains("targetValue"))
        {
            break;
        }
        let mut depth = 0usize;
        let mut in_str = false;
        let mut escaped = false;
        let mut end_idx = None;
        for (off, &b) in bytes[i..].iter().enumerate() {
            if in_str {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    in_str = false;
                }
                continue;
            }
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end_idx = Some(i + off);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(end) = end_idx {
            if let Ok(val) = serde_json::from_str::<Value>(&text[i..=end]) {
                parsed.push(val);
                i = end + 1;
                continue;
            }
        }
        // If outer `{` was truncated/malformed, advance so intact inner `{ ... }` objects are still parsed.
        i += 1;
    }
    parsed
}

fn collect_constraints_from_json(
    val: &Value,
    constraints: &mut BTreeMap<String, PolicyTagConstraint>,
    order: &mut Vec<String>,
    passed_keys: &mut BTreeSet<String>,
) {
    match val {
        Value::Object(map) => {
            let expr_key = map
                .get("expression")
                .and_then(Value::as_str)
                .and_then(extract_tag_key_from_expression)
                .or_else(|| {
                    map.get("path")
                        .and_then(Value::as_str)
                        .and_then(extract_tag_key_from_expression)
                });

            if let Some(key) = expr_key {
                let result_true = match map.get("result") {
                    Some(Value::Bool(true)) => true,
                    Some(Value::String(s)) => s.trim().eq_ignore_ascii_case("true"),
                    _ => false,
                };
                let op = map
                    .get("operator")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let target_is_false = map.get("targetValue").is_some_and(|tv| {
                    tv.as_bool() == Some(false)
                        || tv
                            .as_str()
                            .is_some_and(|s| s.trim().eq_ignore_ascii_case("false"))
                });
                let is_violated = if result_true {
                    matches!(op.as_str(), "notin" | "notequals" | "notlike")
                        || (op == "exists" && target_is_false)
                } else {
                    true
                };
                if !is_violated {
                    passed_keys.insert(key.to_ascii_lowercase());
                } else {
                    let norm = key.to_ascii_lowercase();
                    let current_value = map
                        .get("expressionValue")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let mut allowed: Vec<String> = Vec::new();
                    if let Some(tv) = map.get("targetValue") {
                        match tv {
                            Value::Array(arr)
                                if op.is_empty()
                                    || matches!(op.as_str(), "in" | "notin" | "equals" | "notequals") =>
                            {
                                for item in arr {
                                    if let Some(s) = item
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|s| is_valid_tag_value(s))
                                    {
                                        if !allowed.iter().any(|x| x == s) && allowed.len() < 32 {
                                            allowed.push(s.to_string());
                                        }
                                    }
                                }
                            }
                            Value::String(s)
                                if matches!(op.as_str(), "equals" | "notequals")
                                    || (op == "notlike" && !s.contains('*') && !s.contains('?')) =>
                            {
                                let clean = s.trim();
                                if is_valid_tag_value(clean)
                                    && !clean.eq_ignore_ascii_case("true")
                                    && !clean.eq_ignore_ascii_case("false")
                                {
                                    allowed.push(clean.to_string());
                                }
                            }
                            _ => {}
                        }
                    }

                    let entry = constraints.entry(norm.clone()).or_insert_with(|| {
                        order.push(norm);
                        PolicyTagConstraint {
                            key: key.clone(),
                            current_value: None,
                            allowed_values: Vec::new(),
                        }
                    });
                    if entry.current_value.is_none() {
                        entry.current_value = current_value;
                    }
                    for v in allowed {
                        if !entry.allowed_values.iter().any(|x| x == &v)
                            && entry.allowed_values.len() < 32
                        {
                            entry.allowed_values.push(v);
                        }
                    }
                }
            }

            for child in map.values() {
                collect_constraints_from_json(child, constraints, order, passed_keys);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_constraints_from_json(item, constraints, order, passed_keys);
            }
        }
        _ => {}
    }
}

/// Extracts structured Azure Policy tag constraints (`tags['<key>']`, rejected `expressionValue`,
/// and allowed `targetValue` list) from ARM `RequestDisallowedByPolicy` JSON output.
#[must_use]
pub fn extract_policy_tag_constraints(text: &str) -> Vec<PolicyTagConstraint> {
    let mut constraints: BTreeMap<String, PolicyTagConstraint> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut passed_keys: BTreeSet<String> = BTreeSet::new();
    for obj in extract_json_objects_from_text(text) {
        collect_constraints_from_json(&obj, &mut constraints, &mut order, &mut passed_keys);
    }

    // Fallback scan for `tags['<key>']` / `tags["<key>"]` only when JSON could not be parsed cleanly.
    if constraints.is_empty() {
        let lower = text.to_ascii_lowercase();
        let mut pos = 0usize;
        while let Some(rel) = lower[pos..].find("tags[") {
            let start = pos + rel + 5;
            if let Some(close_rel) = text[start..].find(']') {
                let inner = &text[start..start + close_rel];
                if let Some(clean) = clean_candidate_tag_key(inner) {
                    let norm = clean.to_ascii_lowercase();
                    if !passed_keys.contains(&norm) && !constraints.contains_key(&norm) && order.len() < 16 {
                        order.push(norm.clone());
                        constraints.insert(
                            norm,
                            PolicyTagConstraint {
                                key: clean,
                                current_value: None,
                                allowed_values: Vec::new(),
                            },
                        );
                    }
                }
                pos = start + close_rel + 1;
            } else {
                break;
            }
        }
    }

    order
        .into_iter()
        .filter_map(|norm| constraints.remove(&norm))
        .collect()
}

fn token_is_quoted_literal(tok: &str) -> bool {
    let t = tok.trim().trim_end_matches([',', '.', ';', ')']);
    let t = t.trim_start_matches('(');
    if t.ends_with(':') {
        return false;
    }
    (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
        || (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with("\\\"") && t.ends_with("\\\"") && t.len() >= 4)
        || (t.starts_with('`') && t.ends_with('`') && t.len() >= 2)
}

fn suggest_allowed_value<'a>(current: Option<&str>, allowed: &'a [String]) -> Option<&'a str> {
    if allowed.is_empty() {
        return None;
    }
    if let Some(cur) = current.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(exact) = allowed.iter().find(|v| v.eq_ignore_ascii_case(cur)) {
            return Some(exact.as_str());
        }
        let cur_low = cur.to_ascii_lowercase();
        let aliases: &[&str] = match cur_low.as_str() {
            "prod" | "prd" | "production" => &["prod", "prd", "production"],
            "dev" | "development" => &["dev", "development"],
            "test" | "tst" | "qa" | "qas" | "stg" | "stage" | "staging" => {
                &["qas", "qa", "tst", "test", "stg", "staging", "dev"]
            }
            _ => &[],
        };
        for alias in aliases {
            if let Some(found) = allowed.iter().find(|v| v.eq_ignore_ascii_case(alias)) {
                return Some(found.as_str());
            }
        }
    }
    Some(allowed[0].as_str())
}

/// Extracts candidate missing Azure tag key names from Korean or English Azure Policy messages.
#[must_use]
pub fn extract_tag_keys_from_text(text: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut push_key = |raw: &str| {
        if let Some(clean) = clean_candidate_tag_key(raw) {
            let norm = clean.to_ascii_lowercase();
            if seen.insert(norm) && keys.len() < 16 {
                keys.push(clean);
            }
        }
    };

    // 0. Structured Azure Policy `evaluatedExpressions` (`tags['<key>']` / `tags.<key>`).
    for c in extract_policy_tag_constraints(text) {
        push_key(&c.key);
    }

    // 1. Korean pattern: "... <tagKey> 태그..." (e.g. "리소스 그룹에 env 태그와 값을 입력하세요.")
    for (idx, _) in text.match_indices("태그") {
        let before = text[..idx].trim_end();
        if let Some(prev) = before.split_whitespace().next_back() {
            push_key(prev);
        }
    }

    // 2. English & mixed EN/KO patterns:
    //    - "tag '<k>'", "'<k>' tag", "tag: <k>", "tagName: <k>"
    //    - "Tag 입력 필수 = \"<k>\"" / "태그 필수 = '<k>'"
    let tokens: Vec<&str> = text.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        let low = tok
            .trim_matches(|c: char| !c.is_ascii_alphanumeric())
            .to_ascii_lowercase();
        let is_tag_word = low == "tag" || low == "tagname";
        let is_ko_tag_word = tok.contains("태그");
        if is_tag_word || is_ko_tag_word {
            if is_tag_word {
                if let Some(next) = tokens.get(i + 1) {
                    if token_is_quoted_literal(next) || low == "tagname" || tok.ends_with(':') {
                        push_key(next);
                    }
                }
                // Only inspect the preceding token when `tok` itself is NOT the start of a quoted
                // string (avoids matching `"policyDefinitionDisplayName": "Tag ..."`).
                let tok_starts_quote = tok.starts_with('"')
                    || tok.starts_with('\'')
                    || tok.starts_with('`')
                    || tok.starts_with("\\\"");
                if i > 0 && !tok_starts_quote {
                    let prev = tokens[i - 1].trim();
                    if token_is_quoted_literal(prev) {
                        push_key(prev);
                    }
                }
            }

            // Look ahead within the same clause for `= "<key>"` (e.g. `Tag 입력 필수 = "env"`).
            for j in (i + 1)..tokens.len().min(i + 5) {
                let candidate = tokens[j].trim();
                if candidate == "=" {
                    if let Some(rhs) = tokens.get(j + 1) {
                        if token_is_quoted_literal(rhs) {
                            push_key(rhs);
                        }
                    }
                    break;
                }
                if let Some((_, rhs)) = candidate.split_once('=') {
                    if token_is_quoted_literal(rhs) {
                        push_key(rhs);
                    }
                    break;
                }
                if candidate.ends_with(',') || candidate.ends_with(';') || candidate.ends_with('.') {
                    break;
                }
            }
        }
    }

    keys
}

/// Classifies an Azure Policy denial (`RequestDisallowedByPolicy` / `PolicyViolation`),
/// elevating tag-requirement blocks with extracted missing tag keys, allowed tag values,
/// and actionable guidance.
#[must_use]
pub fn classify_policy_denial(
    log_text: &str,
    error_detail: Option<String>,
) -> FailureClassification {
    let denial_text = error_detail.as_deref().unwrap_or(log_text);
    let denial_lower = denial_text.to_ascii_lowercase();
    let mut tag_constraints = extract_policy_tag_constraints(denial_text);
    if tag_constraints.is_empty() {
        tag_constraints = extract_policy_tag_constraints(log_text);
    }
    let mut missing_tags = extract_tag_keys_from_text(denial_text);
    for c in &tag_constraints {
        if !missing_tags.iter().any(|k| k.eq_ignore_ascii_case(&c.key)) && missing_tags.len() < 16 {
            missing_tags.push(c.key.clone());
        }
    }
    let mut allowed_tag_values: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut constraint_by_key: BTreeMap<String, &PolicyTagConstraint> = BTreeMap::new();
    for c in &tag_constraints {
        constraint_by_key.insert(c.key.to_ascii_lowercase(), c);
        if !c.allowed_values.is_empty() {
            allowed_tag_values.insert(c.key.clone(), c.allowed_values.clone());
        }
    }
    let mentions_tag = !missing_tags.is_empty()
        || !tag_constraints.is_empty()
        || denial_text.contains("태그")
        || denial_lower.contains("require a tag")
        || denial_lower.contains("required tag")
        || denial_lower.contains("missing tag")
        || denial_lower.contains("tag on resource")
        || denial_lower.contains("tagname")
        // Without evaluation details only the policy name shows that it is about tags.
        || denial_lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| word == "tag" || word == "tags");
    if mentions_tag && missing_tags.is_empty() {
        missing_tags = extract_tag_keys_from_text(log_text);
    }

    if mentions_tag {
        let (remediation, remediation_ko) = if missing_tags.is_empty() {
            (
                String::from("An Azure Policy tag requirement blocked resource creation. Enter the required key=value tags in Resource tags below (or in Step 2), then click Resume to retry."),
                String::from("Azure Policy 필수 태그 정책이 리소스 생성을 차단했습니다. 아래(또는 2단계) '리소스 태그' 입력란에 정책이 요구하는 key=value 태그를 입력한 뒤 '작업 재개'를 눌러 다시 시도하세요."),
            )
        } else {
            let joined = missing_tags.join(", ");
            let example_en = missing_tags
                .iter()
                .map(|k| {
                    let suggested = constraint_by_key
                        .get(&k.to_ascii_lowercase())
                        .and_then(|c| suggest_allowed_value(c.current_value.as_deref(), &c.allowed_values));
                    match suggested {
                        Some(v) => format!("{k}={v}"),
                        None => format!("{k}=<value>"),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let example_ko = missing_tags
                .iter()
                .map(|k| {
                    let suggested = constraint_by_key
                        .get(&k.to_ascii_lowercase())
                        .and_then(|c| suggest_allowed_value(c.current_value.as_deref(), &c.allowed_values));
                    match suggested {
                        Some(v) => format!("{k}={v}"),
                        None => format!("{k}=<값>"),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");

            let mut detail_en_parts: Vec<String> = Vec::new();
            let mut detail_ko_parts: Vec<String> = Vec::new();
            for k in &missing_tags {
                if let Some(c) = constraint_by_key.get(&k.to_ascii_lowercase()) {
                    if !c.allowed_values.is_empty() {
                        let allowed_joined = c.allowed_values.join(", ");
                        if let Some(cur) = c.current_value.as_deref() {
                            detail_en_parts.push(format!(
                                "'{k}' value '{cur}' is not allowed (allowed: {allowed_joined})"
                            ));
                            detail_ko_parts.push(format!(
                                "'{k}' 값 '{cur}'은(는) 허용되지 않습니다 (허용 값: {allowed_joined})"
                            ));
                        } else {
                            detail_en_parts.push(format!("'{k}' allowed values: {allowed_joined}"));
                            detail_ko_parts.push(format!("'{k}' 허용 값: {allowed_joined}"));
                        }
                    }
                }
            }

            if detail_en_parts.is_empty() {
                (
                    format!(
                        "Azure Policy requires tag(s) ({joined}) on the resource group or resources. Enter values for {joined} in Resource tags below (e.g. {example_en}), then click Resume to retry."
                    ),
                    format!(
                        "Azure Policy에서 리소스 그룹 또는 리소스에 필수 태그({joined})를 요구합니다. 아래 '리소스 태그' 입력란에 값을 입력한 뒤(예: {example_ko}) '작업 재개'를 눌러 다시 시도하세요."
                    ),
                )
            } else {
                (
                    format!(
                        "Azure Policy requires tag(s) ({joined}) on the resource group or resources: {}. Choose a policy-allowed value in Resource tags below (e.g. {example_en}) or allow the configured value in your Azure Policy, then click Resume to retry.",
                        detail_en_parts.join("; ")
                    ),
                    format!(
                        "Azure Policy에서 리소스 그룹 또는 리소스에 필수 태그({joined}) 규칙을 강제하고 있습니다: {}. 아래 '리소스 태그'에서 정책 허용 값을 선택(예: {example_ko})하거나 Azure Policy에서 해당 값을 허용하도록 변경한 뒤 '작업 재개'를 눌러 다시 시도하세요.",
                        detail_ko_parts.join("; ")
                    ),
                )
            }
        };
        return FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: true,
            is_handoff: false,
            remediation,
            remediation_ko,
            error_detail,
            handoff_role: None,
            handoff_role_ko: None,
            handoff_wrong_role_note: None,
            handoff_wrong_role_note_ko: None,
            handoff_commands: None,
            missing_tags,
            allowed_tag_values,
            ..Default::default()
        };
    }

    if denial_lower.contains("supportshttpstrafficonly")
        || denial_lower.contains("secure transfer")
    {
        return FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: false,
            is_handoff: false,
            remediation: String::from("Azure Policy mandates HTTPS-only Secure Transfer on Storage Accounts, which blocks NFSv4.1 (--https-only false). Re-run with --storage-type AzureFile (SMB over TLS + UAMI OAuth) or click Resume."),
            remediation_ko: String::from("Azure Policy에서 Storage Account 보안 전송(HTTPS 필수)을 강제하여 NFSv4.1(--https-only false)이 차단되었습니다. --storage-type AzureFile(SMB over TLS + UAMI OAuth) 모드로 전환한 뒤 다시 시도하세요."),
            error_detail,
            ..Default::default()
        };
    }

    if denial_lower.contains("publicnetworkaccess")
        || denial_lower.contains("public network access")
        || denial_lower.contains("public-access")
        || denial_lower.contains("private endpoint")
    {
        return FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: true,
            is_handoff: false,
            remediation: String::from("Azure Policy blocked public network access on an Azure resource. Switch Network Isolation Mode to 'private-backends' or 'full-private' (Private Endpoints), then continue."),
            remediation_ko: String::from("Azure Policy가 리소스의 공용 네트워크 액세스(publicNetworkAccess)를 차단했습니다. 네트워크 격리 모드를 'private-backends' 또는 'full-private'(Private Endpoint)로 변경한 뒤 이어서 진행하세요."),
            error_detail,
            recommended_network_mode: Some(String::from("private-backends")),
            ..Default::default()
        };
    }

    if denial_lower.contains("allowsharedkeyaccess")
        || denial_lower.contains("shared key")
        || denial_lower.contains("disablelocalauth")
        || denial_lower.contains("disablelocalaccounts")
        || denial_lower.contains("local authentication")
        || denial_lower.contains("local accounts")
    {
        return FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: false,
            is_handoff: false,
            remediation: String::from("Azure Policy blocked Shared Key or local authentication. Ensure keyless Managed Identity (UAMI) mode is enabled (for AKS pass --aks-disable-local-accounts; for Storage use --allow-shared-key-access false with SMB OAuth)."),
            remediation_ko: String::from("Azure Policy가 Shared Key 또는 로컬 인증을 차단했습니다. 관리 ID(UAMI) 키리스 인증이 활성화되었는지 확인하세요(AKS는 --aks-disable-local-accounts, Storage는 SMB OAuth 적용)."),
            error_detail,
            ..Default::default()
        };
    }

    if denial_lower.contains("networksecuritygroup")
        || denial_lower.contains("network security group")
        || (denial_lower.contains("subnet") && denial_lower.contains("nsg"))
    {
        return FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: false,
            is_handoff: false,
            remediation: String::from("Azure Policy requires every subnet to be associated with a Network Security Group (NSG). Provide a corporate --subnet-nsg-id (or keep auto-NSG enabled) and click Resume."),
            remediation_ko: String::from("Azure Policy에서 모든 서브넷에 네트워크 보안 그룹(NSG) 연결을 요구합니다. 사내 NSG ID(--subnet-nsg-id)를 지정하거나 자동 NSG 연결을 유지한 뒤 다시 시도하세요."),
            error_detail,
            ..Default::default()
        };
    }

    if denial_lower.contains("allowed locations")
        || denial_lower.contains("disallowedlocation")
        || denial_lower.contains("allowedlocations")
    {
        let mut allowed_locations = extract_allowed_locations_from_policy_text(denial_text);
        if allowed_locations.is_empty() {
            allowed_locations = extract_allowed_locations_from_policy_text(log_text);
        }
        let (remediation, remediation_ko) = if allowed_locations.is_empty() {
            (
                String::from("Azure Policy restricts deployment to specific Azure regions. Choose an allowed region below and continue."),
                String::from("Azure Policy가 허용 리전을 제한하고 있습니다. 아래에서 허용된 Azure 리전을 선택한 뒤 이어서 진행하세요."),
            )
        } else {
            let locs = allowed_locations.join(", ");
            (
                format!("Azure Policy restricts deployment to specific Azure regions ({locs}). Select an allowed region below and continue."),
                format!("Azure Policy가 허용 리전을 제한하고 있습니다 ({locs}). 아래에서 허용된 Azure 리전을 선택한 뒤 이어서 진행하세요."),
            )
        };
        return FailureClassification {
            category: String::from("azure_policy_denied"),
            retryable: true,
            is_handoff: false,
            remediation,
            remediation_ko,
            error_detail,
            allowed_locations,
            ..Default::default()
        };
    }

    FailureClassification {
        category: String::from("azure_policy_denied"),
        retryable: false,
        is_handoff: false,
        remediation: String::from("An Azure Policy assignment blocked resource creation or modification. Check the blocked policy name, target scope, and action in the error detail below, and request a scoped exemption or adjust deployment settings."),
        remediation_ko: String::from("Azure Policy 할당이 리소스 생성 또는 수정을 차단했습니다. 아래 오류 원문에서 차단된 정책명, 대상 스코프, 액션을 확인하고, Azure 정책 관리자에게 예외(Exemption)를 요청하거나 배포 설정을 정책에 맞게 조정하세요."),
        error_detail,
        ..Default::default()
    }
}

fn extract_allowed_locations_from_policy_text(text: &str) -> Vec<String> {
    let mut locs: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut collect_json = |val: &Value| {
        fn walk(v: &Value, locs: &mut Vec<String>, seen: &mut BTreeSet<String>) {
            match v {
                Value::Object(map) => {
                    let expr = map
                        .get("expression")
                        .or_else(|| map.get("path"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let result_true = map.get("result").is_some_and(|v| {
                        v.as_bool() == Some(true)
                            || v.as_str().is_some_and(|r| r.eq_ignore_ascii_case("true"))
                    });
                    let op = map
                        .get("operator")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    let violated = if result_true {
                        matches!(op.as_str(), "notin" | "notequals" | "notlike")
                    } else {
                        true
                    };
                    if violated && expr.eq_ignore_ascii_case("location") {
                        if let Some(tv) = map.get("targetValue") {
                            match tv {
                                Value::Array(arr) => {
                                    for item in arr {
                                        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                                            let norm = s.to_ascii_lowercase();
                                            if seen.insert(norm.clone()) && locs.len() < 32 {
                                                locs.push(norm);
                                            }
                                        }
                                    }
                                }
                                Value::String(s) if matches!(op.as_str(), "equals" | "notequals") => {
                                    let clean = s.trim();
                                    if !clean.is_empty() {
                                        let norm = clean.to_ascii_lowercase();
                                        if seen.insert(norm.clone()) && locs.len() < 32 {
                                            locs.push(norm);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    for child in map.values() {
                        walk(child, locs, seen);
                    }
                }
                Value::Array(arr) => {
                    for child in arr {
                        walk(child, locs, seen);
                    }
                }
                _ => {}
            }
        }
        walk(val, &mut locs, &mut seen);
    };
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut attempts = 0usize;
    while i < bytes.len() && attempts < 128 {
        if bytes[i] == b'{' {
            attempts += 1;
            let mut stream = serde_json::Deserializer::from_str(&text[i..]).into_iter::<Value>();
            if let Some(Ok(val)) = stream.next() {
                let consumed = stream.byte_offset();
                collect_json(&val);
                if consumed > 0 {
                    i += consumed;
                    continue;
                }
            }
        }
        i += 1;
    }
    locs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub_bootstrap_exec::{
        classify_bootstrap_failure, prepare_exec_spec_with_target, prepare_lifecycle_hub_exec_spec,
        BootstrapExecTarget, LifecycleHubExecTarget,
    };
    use serde_json::json;

    #[test]
    fn parses_validates_and_formats_azure_resource_tags() {
        let parsed = parse_resource_tags_str("env=prod, service=fdai\nowner=platform").unwrap();
        assert_eq!(parsed.get("env").map(String::as_str), Some("prod"));
        assert_eq!(parsed.get("service").map(String::as_str), Some("fdai"));
        assert_eq!(parsed.get("owner").map(String::as_str), Some("platform"));
        assert_eq!(
            format_resource_tags_input(&parsed),
            "env=prod, owner=platform, service=fdai"
        );
        assert_eq!(
            format_az_tags_cli_fragment(&parsed),
            " --tags \"env=prod\" \"owner=platform\" \"service=fdai\""
        );

        let from_obj = parse_resource_tags_value(&json!({"env": "dev", "service": "ops"})).unwrap();
        assert_eq!(from_obj.len(), 2);
        assert_eq!(from_obj.get("env").map(String::as_str), Some("dev"));

        assert!(parse_resource_tags_str("missing_equals").is_err());
        assert!(parse_resource_tags_str("env=").is_err());
        assert!(parse_resource_tags_str("-bad=val").is_err());
        assert!(parse_resource_tags_str("bad/key=val").is_err());
    }

    #[test]
    fn classifies_korean_and_english_tag_policy_denials_with_missing_keys() {
        let ko_log = "ERROR: Failed to create resource group 'rg-app-prod': ERROR: (RequestDisallowedByPolicy) Resource 'rg-app-prod' was disallowed by policy. Reasons: '리소스 그룹에 env 태그와 값을 입력하세요.','리소스 그룹에 service 태그와 값을 입력하세요.'.";
        let diag = classify_bootstrap_failure(ko_log);
        assert_eq!(diag.category, "azure_policy_denied");
        assert!(diag.retryable);
        assert_eq!(diag.missing_tags, vec!["env", "service"]);
        assert!(diag.remediation.contains("env, service"));
        assert!(diag.remediation_ko.contains("env, service"));

        let en_log = "ERROR: (RequestDisallowedByPolicy) Resource 'rg-app-prod' was disallowed by policy. Missing required tag 'cost-center' and 'owner' tag on resource group.";
        let diag_en = classify_bootstrap_failure(en_log);
        assert_eq!(diag_en.category, "azure_policy_denied");
        assert!(diag_en.retryable);
        assert_eq!(diag_en.missing_tags, vec!["cost-center", "owner"]);
    }

    #[test]
    fn classifies_arm_policy_json_allowed_tag_values_without_metadata_false_positives() {
        let arm_json_log = r#"ERROR: Failed to create resource group 'rg-fdai-prod': ERROR: (RequestDisallowedByPolicy) Resource 'rg-fdai-prod' was disallowed by policy. Reasons: '리소스 그룹에 env 태그와 값을 입력하세요.'. See error details for policy resource IDs.
Code: RequestDisallowedByPolicy
Message: Resource 'rg-fdai-prod' was disallowed by policy. Reasons: '리소스 그룹에 env 태그와 값을 입력하세요.'. See error details for policy resource IDs.
Target: rg-fdai-prod
{
  "additionalInfo": [
    {
      "type": "PolicyViolation",
      "info": {
        "evaluationDetails": {
          "evaluatedExpressions": [
            {
              "result": "True",
              "expressionKind": "Field",
              "expression": "type",
              "path": "type",
              "expressionValue": "Microsoft.Resources/subscriptions/resourcegroups",
              "targetValue": "Microsoft.Resources/subscriptions/resourceGroups",
              "operator": "Equals"
            },
            {
              "result": "True",
              "expressionKind": "Field",
              "expression": "tags['service']",
              "path": "tags['service']",
              "expressionValue": "fdai",
              "targetValue": "true",
              "operator": "Exists"
            },
            {
              "result": "False",
              "expressionKind": "Field",
              "expression": "tags['env']",
              "path": "tags['env']",
              "expressionValue": "prod",
              "targetValue": ["prd", "dev", "qas", "poc", "com"],
              "operator": "In"
            }
          ],
          "reason": "리소스 그룹에 env 태그와 값을 입력하세요."
        },
        "policyDefinitionId": "/providers/Microsoft.Management/managementGroups/mg-root/providers/Microsoft.Authorization/policyDefinitions/def-1",
        "policyDefinitionName": "def-1",
        "policyDefinitionDisplayName": "Tag 입력 필수 = \"env\", 값 입력 필수 = \"운영환경 name\"",
        "policyDefinitionVersion": "1.0.0",
        "policyDefinitionEffect": "deny",
        "policyAssignmentId": "/providers/Microsoft.Management/managementGroups/mg-root/providers/Microsoft.Authorization/policyAssignments/assign-1",
        "policyAssignmentName": "9eb3494ab7a9459bb937e555",
        "policyAssignmentDisplayName": "Tag 입력 필수 = \"env\", 값 입력 필수 = \"운영환경 Name\" to Resourcegroups",
        "policyAssignmentScope": "/providers/Microsoft.Management/managementGroups/mg-root",
        "policyAssignmentParameters": {}
      }
    }
  ]
}"#;
        let diag = classify_bootstrap_failure(arm_json_log);
        assert_eq!(diag.category, "azure_policy_denied");
        assert!(diag.retryable);
        assert_eq!(diag.missing_tags, vec!["env"]);
        assert_eq!(
            diag.allowed_tag_values.get("env").cloned(),
            Some(vec![
                String::from("prd"),
                String::from("dev"),
                String::from("qas"),
                String::from("poc"),
                String::from("com"),
            ])
        );
        assert!(
            !diag.remediation.contains("policyDefinitionDisplayName")
                && !diag.remediation.contains("policyAssignmentDisplayName"),
            "must not treat JSON metadata keys as tags: {}",
            diag.remediation
        );
        assert!(
            diag.remediation.contains("'env' value 'prod' is not allowed")
                && diag.remediation.contains("prd, dev, qas, poc, com")
                && diag.remediation.contains("env=prd"),
            "remediation={}",
            diag.remediation
        );
        assert!(
            diag.remediation_ko.contains("'env' 값 'prod'은(는) 허용되지 않습니다")
                && diag.remediation_ko.contains("prd, dev, qas, poc, com")
                && diag.remediation_ko.contains("env=prd"),
            "remediation_ko={}",
            diag.remediation_ko
        );
    }

    #[test]
    fn extracts_constraints_from_truncated_excerpt_with_inner_evaluated_expression() {
        let truncated = r#"ERROR: (RequestDisallowedByPolicy) Resource 'rg-1' was disallowed by policy.
... (10 lines omitted)
"expressionValue": "Microsoft.Resources/subscriptions/resourcegroups",
"targetValue": "Microsoft.Resources/subscriptions/resourceGroups",
"operator": "Equals"
},
{
"result": "False",
"expressionKind": "Field",
"expression": "tags['env']",
"path": "tags['env']",
"expressionValue": "prod",
"targetValue": ["prd", "dev", "qas"],
"operator": "In"
}
],
"policyDefinitionDisplayName": "Tag 입력 필수 = \"env\", 값 입력 필수 = \"운영환경 name\"",
"policyAssignmentDisplayName": "Tag 입력 필수 = \"env\", 값 입력 필수 = \"운영환경 Name\" to Resourcegroups"
}"#;
        let diag = classify_bootstrap_failure(truncated);
        assert_eq!(diag.category, "azure_policy_denied");
        assert_eq!(diag.missing_tags, vec!["env"]);
        assert_eq!(
            diag.allowed_tag_values.get("env").cloned(),
            Some(vec![
                String::from("prd"),
                String::from("dev"),
                String::from("qas"),
            ])
        );
    }

    #[test]
    fn exec_spec_forwards_validated_resource_tags_to_both_deploy_scripts() {
        let tags = parse_resource_tags_str("env=prod, service=fdai").unwrap();
        let console_spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
            runtime_platform: "container-apps",
            database_placement: "postgres-aca",
            deployment_mode: Some("production"),
            region: "koreacentral",
            subscription_id: Some("00000000-1111-2222-3333-444444444444"),
            resource_group: Some("rg-app-prod"),
            resource_tags: Some(&tags),
            vnet_name: None,
            vnet_cidr: None,
            network_access_mode: None,
            private_dns_mode: None,
            private_dns_resource_group: None,
            console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
            console_entra_app_id: None,
            console_owner_id: None,
            naming: None,
            planned_resources: None,
            release_hub_url: Some("https://hub.msfdai.com"),
            release_version: None,
            release_channel: None,
            edition: Some("lite-observe-alert"),
            default_lang: Some("ko"),
            stencil_profile_path: None,
            live_apply_requested: false,
        })
        .expect("console exec spec with tags");
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "env=prod"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "service=fdai"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:managed=true"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:workload=fdai"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:env=prod"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:region-token=krc"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:layer=control-plane"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:managed-by=fdai-lifecycle-hub"]));
        assert!(console_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:vertical=shared"]));

        let hub_spec = prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
            region: "koreacentral",
            database_placement: "postgres-aca",
            deployment_mode: Some("production"),
            subscription_id: Some("00000000-1111-2222-3333-444444444444"),
            resource_group: Some("rg-hub-prod"),
            resource_tags: Some(&tags),
            vnet_name: None,
            vnet_cidr: None,
            network_access_mode: None,
            private_dns_mode: None,
            private_dns_resource_group: None,
            allowed_cidrs: None, egress: None,
            naming: None,
            planned_resources: None,
            hub_app_name: Some("ca-fdai-hub-prod"),
            hub_image: None,
            release_hub_url: Some("https://hub.msfdai.com"),
            entra_tenant_id: None,
            entra_client_id: None,
            entra_operator_scope: None,
            entra_operator_ids: None,
            bind_entra_only: false,
            live_apply_requested: false,
        })
        .expect("lifecycle-hub exec spec with tags");
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "env=prod"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "service=fdai"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:managed=true"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:layer=ops-bootstrap"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:region-token=krc"]));
    }

    #[test]
    fn fdai_base_tags_enforce_ownership_marker_and_lowercase_namespace() {
        let base = fdai_base_tags("test", "swedencentral", "control-plane");
        assert_eq!(base.get("fdai:managed").map(String::as_str), Some("true"));
        assert_eq!(base.get("fdai:workload").map(String::as_str), Some("fdai"));
        assert_eq!(base.get("fdai:env").map(String::as_str), Some("dev"));
        assert_eq!(base.get("fdai:region-token").map(String::as_str), Some("swc"));
        assert_eq!(base.get("fdai:layer").map(String::as_str), Some("control-plane"));
        assert_eq!(base.get("fdai:managed-by").map(String::as_str), Some("fdai-lifecycle-hub"));
        assert_eq!(base.get("fdai:vertical").map(String::as_str), Some("shared"));

        let user = parse_resource_tags_str("fdai:managed=false, FDAI:Vertical=Resilience, CostCenter=CC-42").unwrap();
        let merged = merge_fdai_base_tags(&base, Some(&user)).expect("merge");
        // Ownership marker cannot be turned off.
        assert_eq!(merged.get("fdai:managed").map(String::as_str), Some("true"));
        // fdai:* keys and values are normalized lowercase.
        assert_eq!(merged.get("fdai:vertical").map(String::as_str), Some("resilience"));
        // Customer tags preserve their original casing.
        assert_eq!(merged.get("CostCenter").map(String::as_str), Some("CC-42"));
    }

    #[test]
    fn fdai_conventions_are_enforced_across_console_and_lifecycle_hub_installs() {
        use crate::hub_bootstrap::{is_valid_azure_region, validate_bootstrap_matrix};
        use crate::hub_bootstrap_naming::{
            enforce_length_safety, region_short_token, resolve_planned_resources, NamingConvention,
        };

        // 1. Reviewed region table fail-closed (no truncation) and canonical swedencentral -> swc.
        assert!(is_valid_azure_region("koreacentral"));
        assert!(is_valid_azure_region("swedencentral"));
        assert!(!is_valid_azure_region("unknownregion99"));
        assert_eq!(region_short_token("swedencentral"), "swc");
        assert_eq!(region_short_token("australiaeast"), "aue");
        assert_eq!(region_short_token("unknownregion99"), "");
        assert_eq!(
            validate_bootstrap_matrix(
                "container-apps",
                "postgres-aca",
                "production",
                "unknownregion99"
            )
            .unwrap_err(),
            "invalid_azure_region"
        );

        // 2. Length-safety substitutes fdai -> aip before falling back to deterministic hash.
        let long_ca = enforce_length_safety("ca-fdai-staging-swedencentral-012", 32, true);
        assert!(long_ca.len() <= 32);
        assert!(long_ca.contains("aip"));
        let very_long =
            enforce_length_safety("ca-fdai-very-long-component-name-exceeds-limit", 32, true);
        assert!(very_long.len() <= 32);
        assert_eq!(
            very_long,
            enforce_length_safety("ca-fdai-very-long-component-name-exceeds-limit", 32, true)
        );

        // 3. Default Console CAF manifest includes log-*, appi-*, ca-fdai-operator-api, id-fdai-operator-api-*, and passes dry-run with fdai:* base tags.
        let sel =
            validate_bootstrap_matrix("container-apps", "postgres-flex", "test", "swedencentral")
                .unwrap();
        let planned = resolve_planned_resources(
            &sel,
            Some("00000000-1111-2222-3333-444444444444"),
            None,
            None,
            None,
            &NamingConvention::default(),
        );
        let by_key = |k: &str| {
            planned
                .iter()
                .find(|r| r.key == k)
                .map(|r| r.name.as_str())
                .unwrap_or("")
        };
        assert_eq!(by_key("log_analytics"), "log-fdai-console-swc");
        assert_eq!(by_key("app_insights"), "appi-fdai-console-swc");
        assert_eq!(by_key("ca_operator"), "ca-fdai-operator-api");
        assert_eq!(by_key("uami_operator"), "id-fdai-operator-api-swc");

        let console_spec = prepare_exec_spec_with_target(&BootstrapExecTarget {
            runtime_platform: "container-apps",
            database_placement: "postgres-flex",
            deployment_mode: Some("test"),
            region: "swedencentral",
            subscription_id: Some("00000000-1111-2222-3333-444444444444"),
            resource_group: None,
            resource_tags: None,
            vnet_name: None,
            vnet_cidr: None,
            network_access_mode: None,
            private_dns_mode: None,
            private_dns_resource_group: None,
            console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
            console_entra_app_id: None,
            console_owner_id: None,
            naming: None,
            planned_resources: None,
            release_hub_url: Some("https://hub.msfdai.com"),
            release_version: None,
            release_channel: None,
            edition: Some("lite-observe-alert"),
            default_lang: Some("ko"),
            stencil_profile_path: None,
            live_apply_requested: false,
        })
        .expect("console spec");
        assert!(console_spec.argv.windows(2).any(|w| w == ["--mode", "test"]));
        let console_out = std::process::Command::new(&console_spec.script_path)
            .args(&console_spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
            .output()
            .expect("deploy-console-azure.sh dry-run");
        assert!(
            console_out.status.success(),
            "console dry-run failed: {}",
            String::from_utf8_lossy(&console_out.stderr)
        );
        let c_stdout = String::from_utf8_lossy(&console_out.stdout);
        assert!(c_stdout.contains("log-fdai-console-swc"));
        assert!(c_stdout.contains("appi-fdai-console-swc"));
        assert!(c_stdout.contains("ca-fdai-operator-api"));
        assert!(c_stdout.contains("id-fdai-operator-api-swc"));
        assert!(c_stdout.contains("deployment_mode  : test"));
        assert!(c_stdout.contains("fdai:managed=true"));
        assert!(c_stdout.contains("fdai:env=dev"));
        assert!(c_stdout.contains("fdai:region-token=swc"));
        assert!(c_stdout.contains("fdai:layer=control-plane"));

        // 4. Always-on Lifecycle Hub supports private networking, mode, CAF names (log-/psql-/cr/id-), and fdai:* base tags.
        let hub_spec = prepare_lifecycle_hub_exec_spec(&LifecycleHubExecTarget {
            region: "swedencentral",
            database_placement: "postgres-flex",
            deployment_mode: Some("production"),
            subscription_id: Some("00000000-1111-2222-3333-444444444444"),
            resource_group: None,
            resource_tags: None,
            vnet_name: Some("vnet-fdai-hub-swc"),
            vnet_cidr: Some("10.220.0.0/24"),
            network_access_mode: Some("private-backends"),
            private_dns_mode: Some("auto"),
            private_dns_resource_group: None,
            allowed_cidrs: Some("203.0.113.0/24"), egress: None,
            naming: None,
            planned_resources: None,
            hub_app_name: None,
            hub_image: None,
            release_hub_url: Some("https://hub.msfdai.com"),
            entra_tenant_id: None,
            entra_client_id: None,
            entra_operator_scope: None,
            entra_operator_ids: None,
            bind_entra_only: false,
            live_apply_requested: false,
        })
        .expect("always-on hub spec with private-backends");
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--network-mode", "private-backends"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--allowed-cidrs", "203.0.113.0/24"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--mode", "production"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:managed=true"]));
        assert!(hub_spec.argv.windows(2).any(|w| w == ["--tag", "fdai:region-token=swc"]));

        let hub_out = std::process::Command::new(&hub_spec.script_path)
            .args(&hub_spec.argv).env("FDAI_SKIP_PLAN_CHECK", "1")
            .output()
            .expect("deploy-lifecycle-hub-azure.sh dry-run");
        assert!(
            hub_out.status.success(),
            "lifecycle-hub dry-run failed: {}",
            String::from_utf8_lossy(&hub_out.stderr)
        );
        let h_stdout = String::from_utf8_lossy(&hub_out.stdout);
        assert!(h_stdout.contains("log-fdai-hub-swc-"));
        assert!(h_stdout.contains("appi-fdai-hub-swc-"));
        assert!(h_stdout.contains("psql-fdai-hub-swc-"));
        // Without an image the Hub takes the published one, so it needs no registry of its own.
        assert!(h_stdout.contains("the newest published image"));
        assert!(h_stdout.contains("id-fdai-hub-swc-"));
        assert!(h_stdout.contains("Network Mode    : private-backends"));
        assert!(h_stdout.contains("Deployment Mode : production"));
        assert!(h_stdout.contains("fdai:managed=true"));
        assert!(h_stdout.contains("fdai:layer=ops-bootstrap"));
        assert!(h_stdout.contains("fdai:region-token=swc"));

        // 5. Unknown region fails closed in deploy-lifecycle-hub-azure.sh.
        let bad_region_out = std::process::Command::new(&hub_spec.script_path)
            .args(["--region", "unknownregion99", "--dry-run"])
            .output()
            .expect("deploy-lifecycle-hub-azure.sh bad region");
        assert!(!bad_region_out.status.success(), "unknown region must fail closed");
    }

    #[tokio::test]
    async fn setup_api_validates_persists_and_reviews_azure_resource_tags() {
        use crate::hub_state::LifecycleHubState;
        use fdai_http_runtime::axum::http::StatusCode;
        use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
        use fdai_http_runtime::hyper::body::Bytes;
        use fdai_http_runtime::hyper::Request as HyperRequest;
        use fdai_http_runtime::hyper_util::client::legacy::Client;
        use fdai_http_runtime::hyper_util::rt::TokioExecutor;

        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let app = crate::hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(hub, crate::hub_bootstrap::BootstrapDefaults::public_network());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let send = |method: &'static str, path: &'static str, csrf: Option<&str>, body: Option<String>| {
            let c = client.clone();
            let csrf = csrf.map(str::to_string);
            async move {
                let mut b = HyperRequest::builder()
                    .method(method)
                    .uri(format!("http://127.0.0.1:{port}{path}"));
                if let Some(tok) = csrf {
                    b = b.header("x-fdai-csrf", tok);
                }
                if body.is_some() {
                    b = b.header("content-type", "application/json");
                }
                let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).expect("req");
                let resp = c.request(req).await.expect("resp");
                let status = resp.status();
                let bytes = resp.into_body().collect().await.expect("body").to_bytes().to_vec();
                (status, bytes)
            }
        };

        let (st, bytes) = send("GET", "/setup/api/status", None, None).await;
        assert_eq!(st, StatusCode::OK);
        let initial: Value = serde_json::from_slice(&bytes).expect("parse status json");
        let csrf = initial["csrf_token"].as_str().expect("csrf token").to_string();
        assert_eq!(initial["guided_profile"]["resource_tags"]["env"], "prd");
        assert_eq!(initial["guided_profile"]["resource_tags"]["service"], "fdai");
        assert_eq!(initial["guided_profile"]["resource_tags_text"], "env=prd, service=fdai");

        // Malformed tags fail closed with 422.
        let (bad_st, bad_bytes) = send(
            "POST",
            "/setup/api/actions",
            Some(&csrf),
            Some(
                json!({
                    "action": "install",
                    "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "region": "koreacentral",
                        "resource_tags": "env-without-value"
                    }
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(bad_st, StatusCode::UNPROCESSABLE_ENTITY);
        let bad_json: Value = serde_json::from_slice(&bad_bytes).expect("parse bad json");
        assert_eq!(bad_json["error"], "invalid_resource_tags");

        // Valid tags are stored in guided_profile, review.target, and review.details.
        let (ok_st, ok_bytes) = send(
            "POST",
            "/setup/api/actions",
            Some(&csrf),
            Some(
                json!({
                    "action": "install",
                    "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "region": "koreacentral",
                        "resource_group": "rg-app-prod",
                        "resource_tags": "env=prod, service=fdai"
                    }
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(ok_st, StatusCode::OK);
        let ok_json: Value = serde_json::from_slice(&ok_bytes).expect("parse ok json");
        assert_eq!(ok_json["guided_profile"]["resource_tags"]["env"], "prod");
        assert_eq!(ok_json["guided_profile"]["resource_tags"]["service"], "fdai");
        assert_eq!(ok_json["guided_profile"]["resource_tags_text"], "env=prod, service=fdai");
        assert_eq!(ok_json["review"]["target"]["resource_tags"]["env"], "prod");
        assert_eq!(ok_json["review"]["target"]["resource_tags"]["service"], "fdai");
        assert_eq!(ok_json["review"]["target"]["effective_resource_tags"]["fdai:managed"], "true");
        assert_eq!(ok_json["review"]["target"]["effective_resource_tags"]["fdai:region-token"], "krc");
        let details = ok_json["review"]["details"].as_array().expect("review details");
        assert!(details.iter().any(|d| d.as_str().is_some_and(|s| s.contains("env=prod") && s.contains("fdai:managed=true") && s.contains("service=fdai"))));
        assert!(details.iter().any(|d| d.as_str().is_some_and(|s| s.contains("--tag \"env=prod\"") && s.contains("--tag \"fdai:managed=true\""))));

        // Explicitly passing empty resource_tags clears the pre-filled user defaults
        // while effective_resource_tags still preserves mandatory fdai:* base tags.
        let (rst_st, _) = send(
            "POST",
            "/setup/api/actions",
            Some(&csrf),
            Some(json!({ "action": "reset" }).to_string()),
        )
        .await;
        assert_eq!(rst_st, StatusCode::OK);
        let (clr_st, clr_bytes) = send(
            "POST",
            "/setup/api/actions",
            Some(&csrf),
            Some(
                json!({
                    "action": "install",
                    "payload": {
                        "runtime_platform": "container-apps",
                        "database_placement": "postgres-aca",
                        "region": "koreacentral",
                        "resource_group": "rg-app-prod",
                        "resource_tags": ""
                    }
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(clr_st, StatusCode::OK);
        let clr_json: Value = serde_json::from_slice(&clr_bytes).expect("parse cleared json");
        assert_eq!(clr_json["guided_profile"]["resource_tags_text"], "");
        assert_eq!(clr_json["guided_profile"]["resource_tags"], json!({}));
        assert_eq!(
            clr_json["review"]["target"]["effective_resource_tags"]["fdai:managed"],
            "true"
        );
        srv.abort();
    }
}
