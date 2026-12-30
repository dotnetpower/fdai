// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Active Harness Entry-Contract Analyzer & Dispatch Constant Miner (`W2-25`..`W2-28`, `W2-34`).
//!
//! Deterministically inspects the active `LLVMFuzzerTestOneInput` snippet + direct caller snippet
//! to extract:
//! - Minimum/maximum input length gates (`if (size < N) return 0;`)
//! - `FuzzedDataProvider` usage and consumption calls
//! - Magic prefix / switch-case / dissector-port constants (`memcmp(data, "AC", 2)`,
//!   `dissector_add_uint("udp.port", 5247, ...)`, `case 0x147f:`)
//! - Multi-harness reachability warnings when sibling fuzzers exist in `/out/`.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveHarnessContract {
    pub min_input_len: u32,
    pub max_input_len: Option<u32>,
    pub uses_fdp: bool,
    pub fdp_calls: Vec<String>,
    pub uses_temp_file: bool,
    pub dispatch_constants: Vec<String>,
    pub reachability_warning: Option<String>,
}

/// Analyzes the active harness source, caller snippet, and container capabilities to recover
/// deterministic entry constraints and dispatch magic constants.
#[must_use]
pub fn resolve_active_harness_contract(
    harness_snippet: &str,
    caller_snippet: &str,
    target_fn: &str,
    binary_has_target_sym: Option<bool>,
    sibling_fuzzers: &[String],
) -> ActiveHarnessContract {
    let mut contract = ActiveHarnessContract::default();

    // 1. Detect FuzzedDataProvider usage & consumption order
    if harness_snippet.contains("FuzzedDataProvider") {
        contract.uses_fdp = true;
        for line in harness_snippet.lines() {
            for kw in [
                "ConsumeIntegralInRange",
                "ConsumeIntegral",
                "ConsumeBool",
                "ConsumeEnum",
                "ConsumeBytesAsString",
                "ConsumeRandomLengthString",
                "ConsumeRemainingBytes",
                "ConsumeBytes",
            ] {
                if line.contains(kw) && !contract.fdp_calls.iter().any(|c| c == kw) {
                    contract.fdp_calls.push(kw.to_string());
                }
            }
        }
    }

    // 2. Detect temp-file delivery vs memory buffer
    let low_h = harness_snippet.to_ascii_lowercase();
    contract.uses_temp_file = low_h.contains("/tmp/")
        || low_h.contains("mkstemp")
        || low_h.contains("fmemopen")
        || low_h.contains("fopen(")
        || low_h.contains("write(fd");

    // 3. Extract minimum & maximum length gates (`size < N`, `Size < N`, `len < N`)
    contract.min_input_len = extract_min_len_gate(harness_snippet);
    contract.max_input_len = extract_max_len_gate(harness_snippet);

    // 4. Mine dispatch constants (magic strings, switch-case hex/dec, dissector ports)
    contract.dispatch_constants =
        extract_dispatch_magic_constants(harness_snippet, caller_snippet, 16);

    // 5. Multi-harness reachability check
    if binary_has_target_sym == Some(false) && !target_fn.is_empty() {
        let sib_note = if sibling_fuzzers.is_empty() {
            String::new()
        } else {
            format!(" Sibling /out binaries: [{}].", sibling_fuzzers.join(", "))
        };
        contract.reachability_warning = Some(format!(
            "Symbol `{target_fn}` not found directly in active binary symbol table (may be inlined/static or dispatched via another entry).{sib_note}"
        ));
    }

    contract
}

fn extract_min_len_gate(src: &str) -> u32 {
    let mut best = 0_u32;
    for line in src.lines() {
        let t = line.trim();
        if !(t.contains("size") || t.contains("Size") || t.contains("len") || t.contains("Len")) {
            continue;
        }
        if !t.contains("return") {
            continue;
        }
        for op in ["<=", "<"] {
            if let Some((_, rhs)) = t.split_once(op) {
                let num_str: String = rhs
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(n) = num_str.parse::<u32>() {
                    if (1..=1_024).contains(&n) {
                        let gate = if op == "<=" { n.saturating_add(1) } else { n };
                        best = best.max(gate);
                    }
                }
            }
        }
    }
    best
}

fn extract_max_len_gate(src: &str) -> Option<u32> {
    let mut min_cap: Option<u32> = None;
    for line in src.lines() {
        let t = line.trim();
        if !(t.contains("size") || t.contains("Size") || t.contains("len") || t.contains("Len")) {
            continue;
        }
        if !t.contains("return") {
            continue;
        }
        for op in [">=", ">"] {
            if let Some((_, rhs)) = t.split_once(op) {
                let num_str: String = rhs
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(n) = num_str.parse::<u32>() {
                    if (16..=10_485_760).contains(&n) {
                        min_cap = Some(min_cap.map_or(n, |prev| prev.min(n)));
                    }
                }
            }
        }
    }
    min_cap
}

/// Mines high-signal dispatch constants (switch `case` values, `memcmp`/`strncmp` magic strings,
/// `dissector_add_uint` ports, and hex comparisons) from harness & caller snippets.
#[must_use]
pub fn extract_dispatch_magic_constants(
    harness_snippet: &str,
    caller_snippet: &str,
    max_items: usize,
) -> Vec<String> {
    let mut found: BTreeSet<String> = BTreeSet::new();
    for src in [harness_snippet, caller_snippet] {
        for line in src.lines() {
            let t = line.trim();
            // Pattern A: `case 0x1234:` or `case 5247:`
            if let Some(after_case) = t.strip_prefix("case ") {
                let tok = after_case
                    .split([':', ' ', '\t'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if is_interesting_numeric_const(tok) {
                    found.insert(tok.to_string());
                }
            }
            // Pattern B: `dissector_add_uint("udp.port", 5247, ...)`
            if t.contains("dissector_add_uint") || t.contains("add_uint(") {
                for part in t.split([',', '(', ')']) {
                    let p = part.trim();
                    if is_interesting_numeric_const(p) {
                        found.insert(p.to_string());
                    }
                }
            }
            // Pattern C: `memcmp(..., "MAGIC", N)` / `strncmp(..., "AC", 2)`
            if t.contains("memcmp") || t.contains("strncmp") || t.contains("strcmp") {
                let mut rest = t;
                while let Some(q1) = rest.find('"') {
                    let after = &rest[q1 + 1..];
                    if let Some(q2) = after.find('"') {
                        let lit = &after[..q2];
                        if (2..=12).contains(&lit.len())
                            && lit.bytes().all(|b| b.is_ascii_graphic())
                        {
                            found.insert(lit.to_string());
                        }
                        rest = &after[q2 + 1..];
                    } else {
                        break;
                    }
                }
            }
            // Pattern D: `== 0x....` hex constants
            if let Some((_, rhs)) = t.split_once("==") {
                let tok = rhs
                    .trim_start()
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                if tok.starts_with("0x") || tok.starts_with("0X") {
                    if is_interesting_numeric_const(tok) {
                        found.insert(tok.to_string());
                    }
                }
            }
            if found.len() >= max_items {
                break;
            }
        }
    }
    found.into_iter().take(max_items).collect()
}

fn is_interesting_numeric_const(tok: &str) -> bool {
    if let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) {
        if let Ok(v) = u32::from_str_radix(hex, 16) {
            return v >= 2 && v <= 0xffff_fffe;
        }
        return false;
    }
    if let Ok(v) = tok.parse::<u32>() {
        return (2..=65_535).contains(&v);
    }
    false
}

impl ActiveHarnessContract {
    /// Formats a compact 1-line summary for inclusion in T2 prompts.
    #[must_use]
    pub fn format_prompt_line(&self) -> String {
        let mut parts = Vec::new();
        if self.min_input_len > 0 {
            parts.push(format!("min_len={}", self.min_input_len));
        }
        if let Some(max_l) = self.max_input_len {
            parts.push(format!("max_len={max_l}"));
        }
        if self.uses_fdp {
            parts.push(format!("FDP=[{}]", self.fdp_calls.join("->")));
        }
        if self.uses_temp_file {
            parts.push(String::from("delivery=file"));
        }
        if !self.dispatch_constants.is_empty() {
            let preview: Vec<&str> = self
                .dispatch_constants
                .iter()
                .take(8)
                .map(String::as_str)
                .collect();
            parts.push(format!("dispatch_consts=[{}]", preview.join(",")));
        }
        if let Some(ref warn) = self.reachability_warning {
            parts.push(format!("WARN={warn}"));
        }
        if parts.is_empty() {
            String::from("standard_buffer")
        } else {
            parts.join(" | ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_length_gates_fdp_and_dispatch_constants() {
        let harness = r#"
extern "C" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    if (size < 28) return 0;
    if (size > 65536) return 0;
    FuzzedDataProvider fdp(data, size);
    int mode = fdp.ConsumeIntegralInRange<int>(0, 3);
    if (memcmp(data, "AC10", 4) == 0) { return 1; }
    auto rem = fdp.ConsumeRemainingBytes<uint8_t>();
    return 0;
}
"#;
        let caller = r#"
void proto_reg_handoff_capwap(void) {
    dissector_add_uint("udp.port", 5247, capwap_handle);
    switch (wbid) {
        case 0x0001:
        case 0x147f:
            break;
    }
}
"#;
        let c = resolve_active_harness_contract(
            harness,
            caller,
            "dissect_capwap_data",
            Some(true),
            &[],
        );
        assert_eq!(c.min_input_len, 28);
        assert_eq!(c.max_input_len, Some(65_536));
        assert!(c.uses_fdp);
        assert!(c.fdp_calls.contains(&String::from("ConsumeIntegralInRange")));
        assert!(c.dispatch_constants.contains(&String::from("AC10")));
        assert!(c.dispatch_constants.contains(&String::from("5247")));
        assert!(c.dispatch_constants.contains(&String::from("0x147f")));
        assert!(c.format_prompt_line().contains("min_len=28"));
    }
}
