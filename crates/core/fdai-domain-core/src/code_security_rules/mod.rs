// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Deterministic Code-Security Rule Engine (`code_security_rules`).
//!
//! Zero-dependency, offline, deterministic local analysis engine for FDAI Console & Control Plane:
//! 1. Secrets Detection Pack (Gitleaks-style signatures + Shannon entropy + placeholder guard + masking)
//! 2. IaC & CI/CD Misconfiguration Pack (Kubernetes, Terraform, Dockerfile, GitHub Actions)
//! 3. Core SAST CWE Pack (SQLi CWE-89, OS Command Injection CWE-78, Dynamic Eval CWE-95,
//!    TLS Bypass CWE-295, Unsafe Deserialization CWE-502, XSS CWE-79, Weak Crypto CWE-328, Debug CWE-489)
//! 4. SARIF 2.1.0 Deterministic Importer (accepts external CodeQL / CI SARIF without bundling CodeQL CLI)
//! 5. Multi-Producer Corroboration Merger (elevates confidence to `corroborated` when >=2 producers agree)
#![deny(clippy::all)]


use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::code_security_enterprise::{deterministic_hex_digest, mask_and_classify_secret};

mod part1_flowstep;
#[allow(unused_imports)]
pub use part1_flowstep::{FlowStep, RuleFinding, SarifImportSummary, canonical_weakness_class, redact_secrets_in_text, shannon_entropy, is_placeholder_or_example_value, is_skippable_scan_path, detect_language};
#[allow(unused_imports)]
use part1_flowstep::{HARD_MAX_SARIF_RESULTS, HARD_MAX_SARIF_RUNS, HARD_MAX_SARIF_RULES_PER_RUN, HARD_MAX_JSON_NESTING_DEPTH, MAX_FINDINGS_PER_FILE, MAX_SNIPPET_CHARS, MAX_SARIF_TOOL_NAME_LEN, MAX_SARIF_URI_LEN, short_digest, truncate_snippet, is_structured_secret_placeholder, max_json_nesting_depth, sanitize_sarif_tool_name, is_comment_line, extract_quoted_rhs, is_token_char, extract_prefixed_token, extract_dsn_password, make_finding, scan_secrets_line, scan_iac_line};
mod part2_scan_sast_line;
mod part3_js_html_flow;
mod part4_rust_flow;
mod part5_precision;
pub use part5_precision::FileScanOutcome;
use part5_precision::{has_pem_body, is_accepted, is_word_identifier, opens_to_internet, FileFlow, LineFacts};
#[allow(unused_imports)]
pub use part2_scan_sast_line::{scan_file_deterministic, scan_file_with_outcome, parse_sarif_2_1_0, merge_and_corroborate_findings, severity_of_cvss, is_vulnerability_id, VULNERABILITY_ID_STARTS};
#[allow(unused_imports)]
use part2_scan_sast_line::{scan_sast_line, scan_iac_line_all, scan_sast_line_all, sanitize_sarif_uri, severity_rank, map_sarif_severity, extract_cwe_from_tags, classify_weakness_from_cwe_or_rule};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_precision;
