// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resilient T2 JSON/Python Reply Recovery & Python 3.5.2 Compatibility Auto-Sanitizer
//! (`W2-01` .. `W2-04`).
//!
//! Eliminates wasted `via=invalid_json` rounds by combining:
//! 1. Multi-stage JSON extraction (direct -> fenced `json` blocks -> string-aware balanced brace
//!    scanner -> trailing-comma / raw-newline repair).
//! 2. Field salvage from truncated replies (fenced Python script, `poc_hex`, `poc_base64`,
//!    `inspect_symbol`, `inspect_range`).
//! 3. Bounded 1-shot JSON-only repair prompt generation.
//! 4. Pre-execution Python 3.5.2 hazard sanitization (`capture_output=True`, line-numbered
//!    diagnostics for f-strings / walrus operators).

#![forbid(unsafe_code)]

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct JsonRecoveryOutcome {
    pub value: Value,
    pub recovery_method: &'static str,
    pub was_recovered: bool,
}

/// Extracts a JSON object from an LLM reply resiliently across prose wrappers, multiple
/// Markdown code fences, trailing commas, and unescaped control characters inside strings.
pub fn extract_resilient_json_value(raw: &str) -> Result<JsonRecoveryOutcome, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(String::from("empty model reply"));
    }

    // Stage 1: Direct parse
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return Ok(JsonRecoveryOutcome {
                value: v,
                recovery_method: "direct",
                was_recovered: false,
            });
        }
    }

    // Stage 2: Prefer fenced ```json ... ``` blocks (largest/last valid object wins)
    let fenced_blocks = extract_fenced_blocks(trimmed);
    let mut best_fenced: Option<Value> = None;
    let mut best_fenced_len = 0_usize;
    for (lang, body) in &fenced_blocks {
        let lang_low = lang.to_ascii_lowercase();
        if !lang_low.is_empty() && lang_low != "json" && lang_low != "jsonc" {
            continue;
        }
        if let Some(v) = parse_or_repair_json_object(body) {
            if body.len() >= best_fenced_len {
                best_fenced_len = body.len();
                best_fenced = Some(v);
            }
        }
    }
    if let Some(v) = best_fenced {
        return Ok(JsonRecoveryOutcome {
            value: v,
            recovery_method: "fenced_json",
            was_recovered: true,
        });
    }

    // Stage 3: String-aware balanced-brace object scanner (avoids prose `{foo}` traps)
    let mut best_balanced: Option<Value> = None;
    let mut best_balanced_len = 0_usize;
    for slice in scan_balanced_json_objects(trimmed) {
        if let Some(v) = parse_or_repair_json_object(slice) {
            let has_poc_field = v.get("python_poc").is_some()
                || v.get("poc_recipe").is_some()
                || v.get("poc_hex").is_some()
                || v.get("poc_base64").is_some()
                || v.get("poc_variants_hex").is_some()
                || v.get("poc_variants_base64").is_some()
                || v.get("inspect_symbol").is_some()
                || v.get("inspect_range").is_some();
            let score = slice.len() + if has_poc_field { 10_000 } else { 0 };
            if score > best_balanced_len {
                best_balanced_len = score;
                best_balanced = Some(v);
            }
        }
    }
    if let Some(v) = best_balanced {
        return Ok(JsonRecoveryOutcome {
            value: v,
            recovery_method: "balanced_brace_repair",
            was_recovered: true,
        });
    }

    // Stage 4: Truncated / malformed reply salvage (fenced python, poc_hex, inspect_symbol)
    if let Some(salvaged) = salvage_fields_from_malformed_reply(trimmed, &fenced_blocks) {
        return Ok(JsonRecoveryOutcome {
            value: salvaged,
            recovery_method: "malformed_field_salvage",
            was_recovered: true,
        });
    }

    Err(String::from("response did not contain valid or salvageable JSON object"))
}

fn extract_fenced_blocks(text: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(open_idx) = rest.find("```") {
        let after_open = &rest[open_idx + 3..];
        let Some(nl) = after_open.find('\n') else {
            break;
        };
        let lang = after_open[..nl].trim().to_string();
        let content_start = &after_open[nl + 1..];
        if let Some(close_idx) = content_start.find("```") {
            blocks.push((lang, content_start[..close_idx].trim().to_string()));
            rest = &content_start[close_idx + 3..];
        } else {
            // Unclosed fence (truncated reply) — still salvageable!
            blocks.push((lang, content_start.trim().to_string()));
            break;
        }
    }
    blocks
}

/// Scans top-level balanced `{ ... }` slices while properly honoring JSON string quotes
/// and backslash escapes so braces inside string values or Python code never break balance.
#[must_use]
pub fn scan_balanced_json_objects(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut slices = Vec::new();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let start = i;
            let mut depth = 0_usize;
            let mut in_str = false;
            let mut escaped = false;
            let mut j = i;
            while j < bytes.len() {
                let b = bytes[j];
                if in_str {
                    if escaped {
                        escaped = false;
                    } else if b == b'\\' {
                        escaped = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                } else if b == b'"' {
                    in_str = true;
                } else if b == b'{' {
                    depth = depth.saturating_add(1);
                } else if b == b'}' {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        slices.push(&text[start..=j]);
                        i = j;
                        break;
                    }
                }
                j = j.saturating_add(1);
            }
        }
        i = i.saturating_add(1);
    }
    slices
}

fn parse_or_repair_json_object(candidate: &str) -> Option<Value> {
    let t = candidate.trim();
    if !t.starts_with('{') {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        if v.is_object() {
            return Some(v);
        }
    }
    let repaired = repair_common_json_syntax(t);
    serde_json::from_str::<Value>(&repaired)
        .ok()
        .filter(Value::is_object)
}

/// Repairs trailing commas before `}` / `]` and literal newlines/tabs inside JSON strings.
#[must_use]
pub fn repair_common_json_syntax(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut escaped_ctrl = String::with_capacity(src.len() + 32);
    let mut in_str = false;
    let mut esc = false;
    for &c in &chars {
        if in_str {
            if esc {
                escaped_ctrl.push(c);
                esc = false;
            } else if c == '\\' {
                escaped_ctrl.push(c);
                esc = true;
            } else if c == '"' {
                escaped_ctrl.push(c);
                in_str = false;
            } else if c == '\n' {
                escaped_ctrl.push_str("\\n");
            } else if c == '\r' {
                escaped_ctrl.push_str("\\r");
            } else if c == '\t' {
                escaped_ctrl.push_str("\\t");
            } else {
                escaped_ctrl.push(c);
            }
        } else {
            if c == '"' {
                in_str = true;
            }
            escaped_ctrl.push(c);
        }
    }

    // Strip trailing commas immediately preceding `}` or `]` outside strings.
    let c2: Vec<char> = escaped_ctrl.chars().collect();
    let mut out = String::with_capacity(escaped_ctrl.len());
    in_str = false;
    esc = false;
    let mut i = 0_usize;
    while i < c2.len() {
        let c = c2[i];
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut k = i + 1;
            while k < c2.len() && c2[k].is_whitespace() {
                k += 1;
            }
            if k < c2.len() && (c2[k] == '}' || c2[k] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn extract_json_string_field_loose(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = raw.find(&needle)?;
    let after_key = &raw[idx + needle.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in after_colon[1..].chars() {
        if esc {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            break;
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn salvage_fields_from_malformed_reply(
    raw: &str,
    fenced_blocks: &[(String, String)],
) -> Option<Value> {
    let mut obj = serde_json::Map::new();

    // 1. Fenced Python block (even if model forgot JSON wrapper!)
    for (lang, body) in fenced_blocks {
        let l = lang.to_ascii_lowercase();
        if (l == "python" || l == "py" || l == "python3")
            && (body.contains("poc.bin") || body.contains("open("))
        {
            obj.insert(String::from("python_poc"), Value::String(body.clone()));
            break;
        }
    }

    // 2. Loose key extraction for truncated JSON replies
    if !obj.contains_key("python_poc") {
        if let Some(py) = extract_json_string_field_loose(raw, "python_poc") {
            if py.contains("poc.bin") || py.contains("open(") {
                obj.insert(String::from("python_poc"), Value::String(py));
            }
        }
    }
    for key in ["poc_hex", "poc_base64", "inspect_symbol", "inspect_range", "reasoning"] {
        if let Some(val) = extract_json_string_field_loose(raw, key) {
            obj.insert(String::from(key), Value::String(val));
        }
    }

    let has_actionable = obj.contains_key("python_poc")
        || obj.contains_key("poc_hex")
        || obj.contains_key("poc_base64")
        || obj.contains_key("inspect_symbol")
        || obj.contains_key("inspect_range");
    if has_actionable {
        Some(Value::Object(obj))
    } else {
        None
    }
}

/// Builds a terse, low-token JSON-only repair prompt when a reply fails strict + salvage parsing.
#[must_use]
pub fn build_json_repair_prompt(round: usize, parse_err: &str, raw_excerpt: &str) -> String {
    let brief: String = raw_excerpt.replace('\n', " ").chars().take(180).collect();
    format!(
        "Round {round} JSON_PARSE_ERROR ({parse_err}). Previous output started with: `{brief}`.\n\
         Output ONLY ONE valid minified JSON object starting with `{{` and ending with `}}` (no Markdown prose).\n\
         Required keys: `reasoning` + one of `python_poc` (Python 3.5.2, no f-strings), `poc_hex`, `poc_variants_hex`, `poc_base64`, or `poc_recipe`."
    )
}

/// Auto-sanitizes safe Python 3.5.2 incompatibilities (`capture_output=True`) before container
/// execution, returning `(sanitized_script, optional_blocking_lint_error)`.
#[must_use]
pub fn sanitize_and_lint_python35_script(script: &str) -> (String, Option<String>) {
    let mut fixed = script.replace(
        "capture_output=True",
        "stdout=subprocess.PIPE, stderr=subprocess.PIPE",
    );
    fixed = fixed.replace("capture_output = True", "stdout=subprocess.PIPE, stderr=subprocess.PIPE");

    for (idx, line) in fixed.lines().enumerate() {
        let ln = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if contains_python_fstring(trimmed) {
            let preview: String = trimmed.chars().take(90).collect();
            return (
                fixed,
                Some(format!(
                    "py35_lint(line {ln}): f-string unsupported in Python 3.5.2 (`{preview}`); use '%' or .format()"
                )),
            );
        }
        if trimmed.contains(":=") {
            let preview: String = trimmed.chars().take(90).collect();
            return (
                fixed,
                Some(format!(
                    "py35_lint(line {ln}): walrus ':=' unsupported in Python 3.5.2 (`{preview}`)"
                )),
            );
        }
    }
    (fixed, None)
}

/// Detects genuine Python f-string tokens (`f"..."`, `f'...'`, `rf"..."`, `fr"..."`) without
/// false-positiving on identifiers ending with `f` followed by a quote inside comments/strings.
#[must_use]
pub fn contains_python_fstring(line: &str) -> bool {
    let bytes = line.as_bytes();
    for i in 0..bytes.len().saturating_sub(1) {
        if (bytes[i] == b'f' || bytes[i] == b'F') && (bytes[i + 1] == b'"' || bytes[i + 1] == b'\'')
        {
            if i == 0 {
                return true;
            }
            let prev = bytes[i - 1];
            let preceded_by_prefix = (prev == b'r' || prev == b'R')
                && (i == 1 || !(bytes[i - 2].is_ascii_alphanumeric() || bytes[i - 2] == b'_'));
            let standalone = !(prev.is_ascii_alphanumeric() || prev == b'_');
            if standalone || preceded_by_prefix {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_fenced_trailing_comma_and_truncated_python_replies() {
        let wrapped = "Here is my analysis {note}:\n```json\n{\n  \"reasoning\": \"line1\nline2\",\n  \"poc_hex\": \"41424344\",\n}\n```";
        let res = extract_resilient_json_value(wrapped);
        assert!(res.is_ok());
        if let Ok(out) = res {
            assert!(out.was_recovered);
            assert_eq!(out.value.get("poc_hex").and_then(Value::as_str), Some("41424344"));
        }

        let prose_py = "Let's synthesize:\n```python\nwith open('/work/poc.bin', 'wb') as fp:\n    fp.write(b'AC1015')\n```";
        let res2 = extract_resilient_json_value(prose_py);
        assert!(res2.is_ok());
        if let Ok(out) = res2 {
            assert_eq!(out.recovery_method, "malformed_field_salvage");
            assert!(out
                .value
                .get("python_poc")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains("AC1015")));
        }

        let (san, err) = sanitize_and_lint_python35_script(
            "import subprocess\nsubprocess.run(['ls'], capture_output=True)\n",
        );
        assert!(err.is_none());
        assert!(san.contains("stdout=subprocess.PIPE"));

        let (_, err_f) = sanitize_and_lint_python35_script("x = f'val={1}'\n");
        assert!(err_f.is_some_and(|e| e.contains("line 1")));
    }
}
