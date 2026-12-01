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

const HARD_MAX_SARIF_RESULTS: usize = 500;
const HARD_MAX_SARIF_RUNS: usize = 32;
const HARD_MAX_SARIF_RULES_PER_RUN: usize = 2000;
const HARD_MAX_JSON_NESTING_DEPTH: usize = 64;
const MAX_FINDINGS_PER_FILE: usize = 40;
const MAX_SNIPPET_CHARS: usize = 160;
const MAX_SARIF_TOOL_NAME_LEN: usize = 64;
const MAX_SARIF_URI_LEN: usize = 512;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowStep {
    pub kind: String,
    pub path: String,
    pub line: i64,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleFinding {
    pub issue_id: String,
    pub fingerprint: String,
    pub repo: String,
    pub commit_sha: String,
    pub rule_id: String,
    pub weakness_class: String,
    pub cwe_ids: Vec<String>,
    pub title: String,
    pub file_path: String,
    pub start_line: i64,
    pub severity: String,
    pub confidence: String,
    pub language: String,
    pub category: String,
    pub producers: Vec<String>,
    pub active_secret: bool,
    pub requires_keyvault_rotation_hil: bool,
    pub snippet_preview: String,
    pub flow_steps: Vec<FlowStep>,
    pub package_name: Option<String>,
    pub installed_version: Option<String>,
    pub fixed_version: Option<String>,
    pub advisory_ids: Vec<String>,
    pub cvss_tenths: Option<u16>,
    pub code_reachability: Option<String>,
}

impl RuleFinding {
    #[must_use]
    pub fn to_json(&self, observed_at: &str) -> Value {
        let flow_steps_json: Vec<Value> = self
            .flow_steps
            .iter()
            .map(|fs| {
                json!({
                    "kind": fs.kind,
                    "path": fs.path,
                    "line": fs.line,
                    "message": fs.message
                })
            })
            .collect();
        let mut obj = json!({
            "issue_id": self.issue_id,
            "fingerprint": self.fingerprint,
            "repo": self.repo,
            "commit_sha": self.commit_sha,
            "rule_id": self.rule_id,
            "weakness_class": self.weakness_class,
            "cwe_ids": self.cwe_ids,
            "advisory_ids": self.advisory_ids,
            "title": self.title,
            "file_path": self.file_path,
            "start_line": self.start_line,
            "severity": self.severity,
            "confidence": self.confidence,
            "known_exploited": false,
            "language": self.language,
            "category": self.category,
            "producers": self.producers,
            "active_secret": self.active_secret,
            "requires_keyvault_rotation_hil": self.requires_keyvault_rotation_hil,
            "flow_steps": flow_steps_json,
            "code_context": if self.snippet_preview.is_empty() {
                Value::Null
            } else {
                json!({
                    "line": self.start_line,
                    "snippet": self.snippet_preview
                })
            },
            "observed_at": observed_at
        });
        if let Value::Object(ref mut map) = obj {
            if let Some(ref pkg) = self.package_name {
                map.insert(String::from("package"), json!(pkg));
                map.insert(String::from("package_name"), json!(pkg));
            }
            if let Some(ref ver) = self.installed_version {
                map.insert(String::from("installed_version"), json!(ver));
            }
            if let Some(ref fix) = self.fixed_version {
                map.insert(String::from("fixed_version"), json!(fix));
            }
            if let Some(t) = self.cvss_tenths {
                map.insert(String::from("cvss_score"), json!(f64::from(t) / 10.0));
            }
            if let Some(ref cr) = self.code_reachability {
                map.insert(String::from("code_reachability"), json!(cr));
            }
        }
        obj
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SarifImportSummary {
    pub tool_name: String,
    pub sarif_version: String,
    pub total_raw_results: usize,
    pub accepted_count: usize,
    pub rejected_count: usize,
    pub findings: Vec<RuleFinding>,
}

fn short_digest(digest: &str) -> String {
    digest
        .strip_prefix("sha256:")
        .unwrap_or(digest)
        .chars()
        .take(10)
        .collect()
}

fn truncate_snippet(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_SNIPPET_CHARS)
        .collect();
    clean
}

/// Normalizes weakness_class identifiers across scanners (`hardcoded-secret` == `hardcoded_secret`).
#[must_use]
pub fn canonical_weakness_class(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace('-', "_")
}

/// Scrubs any embedded provider secret, PEM header, Azure AccountKey, or DB DSN password
/// from arbitrary text (SARIF messages, SAST/IaC snippets) so plaintext secrets never leak to DB/UI.
#[must_use]
pub fn redact_secrets_in_text(raw: &str) -> String {
    let mut out = raw.to_string();
    let prefixes = [
        ("ghp_", 16usize),
        ("gho_", 16),
        ("ghu_", 16),
        ("ghs_", 16),
        ("github_pat_", 20),
        ("AKIA", 20),
        ("ASIA", 20),
        ("xoxb-", 18),
        ("xoxp-", 18),
        ("xoxa-", 18),
        ("sk_live_", 18),
        ("rk_live_", 18),
        ("sk-proj-", 20),
        ("sk-ant-", 20),
        ("AIza", 32),
    ];
    for (pref, min_len) in prefixes {
        let mut guard = 0usize;
        while guard < 8 {
            guard += 1;
            let Some(tok) = extract_prefixed_token(&out, pref, min_len).map(ToOwned::to_owned)
            else {
                break;
            };
            let masked = mask_and_classify_secret("fdai.secret.redacted", &tok);
            out = out.replacen(&tok, &masked.masked_preview, 1);
        }
    }
    if out.to_ascii_lowercase().contains("accountkey=") {
        let low = out.to_ascii_lowercase();
        if let Some(pos) = low.find("accountkey=") {
            let val_start = pos + "accountkey=".len();
            if let Some(tail) = out.get(val_start..) {
                let end = tail
                    .find(|c: char| matches!(c, ';' | '"' | '\'' | ' ' | '\t' | '\n'))
                    .unwrap_or(tail.len());
                if end >= 16 {
                    let secret_val = tail.get(..end).unwrap_or("").to_string();
                    let masked = mask_and_classify_secret("fdai.secret.azure-storage-key", &secret_val);
                    out = out.replacen(&secret_val, &masked.masked_preview, 1);
                }
            }
        }
    }
    if out.contains("PRIVATE KEY-----") {
        return String::from("[REDACTED: private key material]");
    }
    if let Some(pass) = extract_dsn_password(&out).map(ToOwned::to_owned) {
        let masked = mask_and_classify_secret("fdai.secret.database-dsn-password", &pass);
        out = out.replacen(&pass, &masked.masked_preview, 1);
    }
    out
}

/// Checks ONLY the token value itself for placeholder markers (used for high-confidence structured
/// provider prefixes like `ghp_`, `AKIA`, `sk_live_`, `AccountKey=` so trailing `// example` comments
/// can never suppress a real production secret).
fn is_structured_secret_placeholder(value: &str) -> bool {
    let val = value.trim();
    if val.is_empty() {
        return true;
    }
    let v_low = val.to_ascii_lowercase();
    if val.contains("${")
        || val.contains("$(")
        || val.starts_with('$')
        || val.starts_with('<')
        || val.ends_with('>')
        || val.contains("{{")
        || val.contains("***")
        || val.contains("...")
    {
        return true;
    }
    let token_placeholders = [
        "example",
        "changeme",
        "placeholder",
        "dummy",
        "sample",
        "fake",
        "redacted",
        "xxxx",
        "00000000",
        "12345678",
    ];
    if token_placeholders.iter().any(|m| v_low.contains(m)) {
        return true;
    }
    let distinct: BTreeSet<char> = val.chars().collect();
    distinct.len() <= 3
}

/// Fast streaming JSON nesting depth guard to defeat deeply-nested JSON bombs before `serde_json`.
fn max_json_nesting_depth(raw: &str, max_depth: usize) -> bool {
    let mut depth: usize = 0;
    let mut in_str = false;
    let mut escaped = false;
    for b in raw.bytes() {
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
            b'{' | b'[' => {
                depth = depth.saturating_add(1);
                if depth > max_depth {
                    return false;
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    true
}

fn sanitize_sarif_tool_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        .take(MAX_SARIF_TOOL_NAME_LEN)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        String::from("External-SARIF")
    } else {
        trimmed.to_string()
    }
}

/// Computes Shannon entropy in bits per character for secret screening.
#[must_use]
pub fn shannon_entropy(input: &str) -> f64 {
    let total = input.chars().count();
    if total <= 1 {
        return 0.0;
    }
    let mut counts: BTreeMap<char, usize> = BTreeMap::new();
    for ch in input.chars() {
        *counts.entry(ch).or_insert(0) += 1;
    }
    let denom = total as f64;
    let mut entropy = 0.0_f64;
    for count in counts.values() {
        let p = (*count as f64) / denom;
        if p > 0.0 {
            entropy -= p * p.log2();
        }
    }
    if entropy.is_finite() && entropy >= 0.0 {
        entropy
    } else {
        0.0
    }
}

/// Returns true when a secret candidate or surrounding line is clearly a placeholder,
/// example, environment interpolation, or test dummy value.
#[must_use]
pub fn is_placeholder_or_example_value(value: &str, line: &str) -> bool {
    let val = value.trim();
    if val.is_empty() {
        return true;
    }
    let v_low = val.to_ascii_lowercase();
    let l_low = line.to_ascii_lowercase();

    if val.contains("${")
        || val.contains("$(")
        || val.starts_with('$')
        || val.starts_with('<')
        || val.ends_with('>')
        || val.contains("{{")
        || val.contains("}}")
        || val.contains("***")
        || val.contains("...")
    {
        return true;
    }

    let placeholder_markers = [
        "devonly",
        "example",
        "changeme",
        "change_me",
        "placeholder",
        "dummy",
        "sample",
        "fake",
        "redacted",
        "not-a-secret",
        "not_a_secret",
        "your_",
        "your-",
        "replace_me",
        "replace-me",
        "todo",
        "xxxx",
        "test_token",
        "test-token",
        "test_secret",
        "test-secret",
        "mock_secret",
        "mock-secret",
        "localhost",
        "127.0.0.1",
    ];
    if placeholder_markers.iter().any(|m| v_low.contains(m)) {
        return true;
    }

    if l_low.contains("process.env")
        || l_low.contains("std::env::var")
        || l_low.contains("os.environ")
        || l_low.contains("os.getenv")
        || l_low.contains("env!(")
        || l_low.contains("example")
        || l_low.contains("placeholder")
        || l_low.contains("devonly")
        || l_low.contains("redacted")
        || l_low.contains("fixture")
    {
        return true;
    }

    // Reject SCREAMING_SNAKE_CASE environment variable name constants (e.g. FDAI_CLIENT_SECRET).
    if val.contains('_')
        && val
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return true;
    }

    // Reject single repeated characters or simple monotonic sequences.
    let distinct: BTreeSet<char> = val.chars().collect();
    if distinct.len() <= 3 {
        return true;
    }
    false
}

/// Returns true if a relative repository path belongs to test/fixture/rule-definition/archive
/// areas that should be excluded from default live production scans.
#[must_use]
pub fn is_skippable_scan_path(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    let p = norm.trim_start_matches("./");
    let skip_prefixes = [
        "tests/",
        "test/",
        "fixtures/",
        "examples/",
        "mocks/",
        "docs/",
        "site/",
        "_archive/",
        "target/",
        "node_modules/",
        "rule-catalog/",
        "benchmarks_rs/",
        "eval/",
        ".git/",
        ".fdai/",
    ];
    if skip_prefixes.iter().any(|pref| p.starts_with(pref)) {
        return true;
    }
    let skip_segments = [
        "/tests/",
        "/test/",
        "/fixtures/",
        "/examples/",
        "/mocks/",
        "/__tests__/",
        "/target/",
        "/node_modules/",
        "/_archive/",
    ];
    if skip_segments.iter().any(|seg| p.contains(seg)) {
        return true;
    }
    // Avoid self-matching rule-definition files or explicit test files (basename-only for `test_`).
    let base = p.rsplit('/').next().unwrap_or(p);
    p.ends_with("_test.rs")
        || p.ends_with(".test.ts")
        || p.ends_with(".test.js")
        || p.ends_with(".spec.ts")
        || p.ends_with(".spec.js")
        || p.ends_with("_test.go")
        || p.ends_with("_test.py")
        || base.starts_with("test_")
        || p.ends_with("code_security_rules.rs")
        || p.ends_with("code_security_enterprise.rs")
}

/// Maps a relative file path to its canonical display language for the Console.
#[must_use]
pub fn detect_language(rel_path: &str) -> &'static str {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    let base = norm.rsplit('/').next().unwrap_or(norm.as_str());
    if norm.contains(".github/workflows/") && (base.ends_with(".yml") || base.ends_with(".yaml")) {
        return "GitHub Actions";
    }
    if base == "dockerfile" || base.ends_with(".dockerfile") || base.starts_with("dockerfile.") {
        return "Dockerfile";
    }
    if base.ends_with(".rs") {
        "Rust"
    } else if base.ends_with(".py") {
        "Python"
    } else if base.ends_with(".ts") || base.ends_with(".tsx") {
        "TypeScript"
    } else if base.ends_with(".js") || base.ends_with(".jsx") || base.ends_with(".mjs") {
        "JavaScript"
    } else if base.ends_with(".go") {
        "Go"
    } else if base.ends_with(".java") {
        "Java"
    } else if base.ends_with(".cs") {
        "C#"
    } else if base.ends_with(".tf") || base.ends_with(".tfvars") {
        "Terraform"
    } else if base.ends_with(".yaml") || base.ends_with(".yml") {
        "Kubernetes/IaC"
    } else if base.ends_with(".sh") || base.ends_with(".bash") {
        "Shell"
    } else if base.starts_with(".env") || base.ends_with(".json") || base.ends_with(".toml") {
        "Config"
    } else {
        "Source"
    }
}

fn is_comment_line(trimmed: &str, lang: &str) -> bool {
    if trimmed.is_empty() {
        return true;
    }
    match lang {
        "Python" | "Shell" | "Kubernetes/IaC" | "GitHub Actions" | "Dockerfile" | "Config" => {
            trimmed.starts_with('#')
        }
        "Terraform" => {
            trimmed.starts_with('#') || trimmed.starts_with("//") || trimmed.starts_with("/*")
        }
        _ => {
            trimmed.starts_with("//")
                || trimmed.starts_with("/*")
                || trimmed.starts_with("* ")
                || trimmed == "*"
                || trimmed.starts_with("*/")
        }
    }
}

fn extract_quoted_rhs(line: &str) -> Option<String> {
    let eq_pos = line.find('=').or_else(|| line.find(':'))?;
    let rhs = line.get(eq_pos + 1..)?.trim();
    let quote = rhs.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = rhs.get(1..)?;
    let end = rest.find(quote)?;
    let val = rest.get(..end)?.trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=')
}

fn extract_prefixed_token<'a>(line: &'a str, prefix: &str, min_len: usize) -> Option<&'a str> {
    let idx = line.find(prefix)?;
    let tail = line.get(idx..)?;
    let end = tail
        .char_indices()
        .find(|(_, c)| !is_token_char(*c))
        .map(|(i, _)| i)
        .unwrap_or(tail.len());
    let tok = tail.get(..end)?;
    if tok.len() >= min_len {
        Some(tok)
    } else {
        None
    }
}

fn extract_dsn_password(line: &str) -> Option<&str> {
    let schemes = [
        "postgres://",
        "postgresql://",
        "postgresql+psycopg://",
        "mysql://",
        "mongodb://",
        "mongodb+srv://",
        "redis://",
    ];
    for scheme in schemes {
        if let Some(pos) = line.find(scheme) {
            let after_scheme = line.get(pos + scheme.len()..)?;
            let end_of_uri = after_scheme
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ',' | ';'))
                .unwrap_or(after_scheme.len());
            let uri_rest = after_scheme.get(..end_of_uri)?;
            let at_pos = uri_rest.find('@')?;
            let userinfo = uri_rest.get(..at_pos)?;
            let colon_pos = userinfo.find(':')?;
            let pass = userinfo.get(colon_pos + 1..)?;
            if pass.len() >= 8 {
                return Some(pass);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn make_finding(
    prefix: &str,
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    start_line: i64,
    rule_id: &str,
    weakness_class: &str,
    cwe_ids: &[&str],
    title: String,
    severity: &str,
    language: &str,
    category: &str,
    producer: &str,
    snippet_preview: String,
) -> RuleFinding {
    let fp = deterministic_hex_digest(&[
        repo_id,
        rel_path,
        rule_id,
        &start_line.to_string(),
    ]);
    RuleFinding {
        issue_id: format!("{prefix}-{}", short_digest(&fp)),
        fingerprint: fp,
        repo: repo_id.to_string(),
        commit_sha: commit_sha.to_string(),
        rule_id: rule_id.to_string(),
        weakness_class: canonical_weakness_class(weakness_class),
        cwe_ids: cwe_ids.iter().map(|s| (*s).to_string()).collect(),
        title: redact_secrets_in_text(&title),
        file_path: rel_path.to_string(),
        start_line,
        severity: severity.to_string(),
        confidence: String::from("reported"),
        language: language.to_string(),
        category: category.to_string(),
        producers: vec![producer.to_string()],
        active_secret: false,
        requires_keyvault_rotation_hil: false,
        snippet_preview: redact_secrets_in_text(&truncate_snippet(&snippet_preview)),
        flow_steps: Vec::new(),
        package_name: None,
        installed_version: None,
        fixed_version: None,
        advisory_ids: Vec::new(),
        cvss_tenths: None,
        code_reachability: None,
    }
}

fn scan_secrets_line(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
) -> Option<RuleFinding> {
    let cand: Option<(&str, &str)> = if trimmed.contains("BEGIN RSA PRIVATE KEY")
        || trimmed.contains("BEGIN OPENSSH PRIVATE KEY")
        || trimmed.contains("BEGIN EC PRIVATE KEY")
        || trimmed.contains("BEGIN DSA PRIVATE KEY")
        || trimmed.contains("BEGIN PRIVATE KEY")
    {
        if low.contains("contains(")
            || low.contains("starts_with(")
            || low.contains("startswith(")
            || low.contains("includes(")
            || low.contains("indexof(")
            || low.contains("find(")
        {
            None
        } else {
            Some(("fdai.secret.private-key-pem", trimmed))
        }
    } else if let Some(tok) = extract_prefixed_token(trimmed, "ghp_", 24)
        .or_else(|| extract_prefixed_token(trimmed, "gho_", 24))
        .or_else(|| extract_prefixed_token(trimmed, "ghu_", 24))
        .or_else(|| extract_prefixed_token(trimmed, "ghs_", 24))
        .or_else(|| extract_prefixed_token(trimmed, "github_pat_", 30))
    {
        Some(("fdai.secret.github-pat", tok))
    } else if let Some(tok) = extract_prefixed_token(trimmed, "AKIA", 20)
        .or_else(|| extract_prefixed_token(trimmed, "ASIA", 20))
    {
        let valid_aws = tok.len() == 20
            && tok
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if valid_aws && shannon_entropy(tok) >= 2.8 {
            Some(("fdai.secret.aws-access-key", tok))
        } else {
            None
        }
    } else if let Some(tok) = extract_prefixed_token(trimmed, "xoxb-", 24)
        .or_else(|| extract_prefixed_token(trimmed, "xoxp-", 24))
        .or_else(|| extract_prefixed_token(trimmed, "xoxa-", 24))
    {
        Some(("fdai.secret.slack-token", tok))
    } else if let Some(tok) = extract_prefixed_token(trimmed, "sk_live_", 24)
        .or_else(|| extract_prefixed_token(trimmed, "rk_live_", 24))
    {
        Some(("fdai.secret.stripe-live-key", tok))
    } else if let Some(tok) = extract_prefixed_token(trimmed, "sk-proj-", 30)
        .or_else(|| extract_prefixed_token(trimmed, "sk-ant-", 30))
    {
        Some(("fdai.secret.llm-api-key", tok))
    } else if let Some(tok) = extract_prefixed_token(trimmed, "AIza", 35) {
        if tok.len() == 39 && shannon_entropy(tok) >= 3.5 {
            Some(("fdai.secret.google-api-key", tok))
        } else {
            None
        }
    } else if low.contains("accountkey=") {
        if let Some(pos) = low.find("accountkey=") {
            let tail = trimmed.get(pos + "accountkey=".len()..).unwrap_or("");
            let end = tail
                .find(|c: char| matches!(c, ';' | '"' | '\'' | ' ' | '\t'))
                .unwrap_or(tail.len());
            let key_val = tail.get(..end).unwrap_or("");
            if key_val.len() >= 32 && shannon_entropy(key_val) >= 3.3 {
                Some(("fdai.secret.azure-storage-key", key_val))
            } else {
                None
            }
        } else {
            None
        }
    } else if let Some(pass) = extract_dsn_password(trimmed) {
        let p_low = pass.to_ascii_lowercase();
        let is_generic_dev_pw = matches!(
            p_low.as_str(),
            "password" | "postgres" | "postgresql" | "changeme" | "admin123" | "devonly1"
        );
        if !is_generic_dev_pw && shannon_entropy(pass) >= 3.2 {
            Some(("fdai.secret.database-dsn-password", pass))
        } else {
            None
        }
    } else {
        None
    };

    if let Some((rule_id, raw_tok)) = cand {
        let is_placeholder = if rule_id == "fdai.secret.private-key-pem" {
            false
        } else if rule_id == "fdai.secret.database-dsn-password" {
            is_placeholder_or_example_value(raw_tok, trimmed)
        } else {
            // High-confidence structured provider prefixes (ghp_, AKIA, sk_live_, AccountKey=, etc.)
            // inspect ONLY the token value itself so trailing `// example` comments cannot bypass detection.
            is_structured_secret_placeholder(raw_tok)
        };
        if is_placeholder {
            return None;
        }
        let masked = mask_and_classify_secret(rule_id, raw_tok);
        let mut finding = make_finding(
            "CS-SEC",
            repo_id,
            commit_sha,
            rel_path,
            line_no,
            rule_id,
            "hardcoded-secret",
            &["CWE-798"],
            format!(
                "하드코딩 시크릿 의심 ({}) · {}",
                masked.secret_kind, masked.masked_preview
            ),
            "critical",
            "Secrets",
            "secret",
            "fdai-rust-secrets",
            format!("[REDACTED: {}]", masked.masked_preview),
        );
        finding.active_secret = masked.requires_live_validity_check;
        finding.requires_keyvault_rotation_hil = masked.requires_keyvault_rotation_hil;
        return Some(finding);
    }

    // Generic high-entropy secret assignment screening (Gitleaks generic-api-key style).
    let sensitive_lhs = [
        "api_key",
        "apikey",
        "secret_key",
        "client_secret",
        "private_token",
        "access_token",
        "auth_token",
        "signing_secret",
        "jwt_secret",
    ];
    if sensitive_lhs.iter().any(|k| low.contains(k)) {
        if let Some(val) = extract_quoted_rhs(trimmed) {
            if val.len() >= 20
                && !val.contains(' ')
                && !val.contains('/')
                && !is_placeholder_or_example_value(&val, trimmed)
                && shannon_entropy(&val) >= 3.8
            {
                let masked = mask_and_classify_secret("fdai.secret.high-entropy-literal", &val);
                let mut finding = make_finding(
                    "CS-SEC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.secret.high-entropy-literal",
                    "hardcoded-secret",
                    &["CWE-798"],
                    format!(
                        "고엔트로피 시크릿 리터럴 의심 ({}) · {}",
                        masked.secret_kind, masked.masked_preview
                    ),
                    "high",
                    "Secrets",
                    "secret",
                    "fdai-rust-secrets",
                    format!("[REDACTED: {}]", masked.masked_preview),
                );
                finding.active_secret = masked.requires_live_validity_check;
                finding.requires_keyvault_rotation_hil = masked.requires_keyvault_rotation_hil;
                return Some(finding);
            }
        }
    }

    None
}

fn scan_iac_line(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
) -> Option<RuleFinding> {
    match lang {
        "Kubernetes/IaC" => {
            if low.contains("privileged: true") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.privileged-container",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes 특권 컨테이너(privileged: true) 설정 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("allowprivilegeescalation: true") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.privilege-escalation",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes 권한 상승 허용(allowPrivilegeEscalation: true) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("hostnetwork: true")
                || low.contains("hostpid: true")
                || low.contains("hostipc: true")
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.host-namespace-sharing",
                    "insecure_configuration",
                    &["CWE-284"],
                    format!("Kubernetes 호스트 네임스페이스 공유 설정 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low == "runasuser: 0" || low.contains("runasuser: 0 ") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.run-as-root",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes 루트 UID(runAsUser: 0) 실행 설정 ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("verbs:") || low.contains("resources:")) && low.contains("\"*\"") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.rbac-wildcard",
                    "insecure_configuration",
                    &["CWE-732"],
                    format!("Kubernetes RBAC 와일드카드(*) 과다 권한 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Terraform" => {
            if low.contains("0.0.0.0/0")
                && (low.contains("cidr")
                    || low.contains("source_address_prefix")
                    || low.contains("ip_rules"))
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.unrestricted-cidr",
                    "insecure_configuration",
                    &["CWE-284"],
                    format!("Terraform 전체 인터넷(0.0.0.0/0) 개방 규칙 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("public_network_access_enabled") && low.contains("true") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.public-network-access",
                    "insecure_configuration",
                    &["CWE-284"],
                    format!("Terraform 공용 네트워크 접근 활성화 ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("enable_https_traffic_only")
                || low.contains("https_traffic_only_enabled"))
                && low.contains("false")
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.https-only-disabled",
                    "insecure_configuration",
                    &["CWE-319"],
                    format!("Terraform HTTPS 전용 전송 비활성화 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("min_tls_version")
                && (low.contains("tls1_0") || low.contains("tls1_1"))
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.weak-tls-version",
                    "insecure_configuration",
                    &["CWE-327"],
                    format!("Terraform 취약 TLS 버전(1.0/1.1) 허용 ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("disable_password_authentication") && low.contains("false") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.ssh-password-auth-enabled",
                    "insecure_configuration",
                    &["CWE-287"],
                    format!("Terraform SSH 비밀번호 인증 허용 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Dockerfile" => {
            if low == "user root" || low == "user 0" {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.user-root",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Dockerfile 루트 사용자(USER root) 전환 ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.starts_with("from ") && low.contains(":latest") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.unpinned-latest",
                    "insecure_configuration",
                    &["CWE-1104"],
                    format!("Dockerfile 미고정 :latest 베이스 이미지 사용 ({rel_path}:{line_no})"),
                    "low",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("curl ") || low.contains("wget "))
                && (low.contains("| sh") || low.contains("| bash"))
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.pipe-to-shell",
                    "insecure_configuration",
                    &["CWE-829"],
                    format!("Dockerfile 원격 스크립트 파이프 실행(curl|sh) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.starts_with("add http://") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.insecure-add-http",
                    "insecure_configuration",
                    &["CWE-494"],
                    format!("Dockerfile 비암호화 HTTP ADD 명령 사용 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "GitHub Actions" => {
            if low.contains("permissions: write-all") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.permissions-write-all",
                    "insecure_configuration",
                    &["CWE-269"],
                    format!("GitHub Actions 워크플로 전체 쓰기 권한(write-all) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.starts_with("pull_request_target:") || low.contains("pull_request_target") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.pull-request-target",
                    "insecure_configuration",
                    &["CWE-829"],
                    format!("GitHub Actions pull_request_target 트리거 권한 검토 필요 ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("curl ") || low.contains("wget "))
                && (low.contains("| sh") || low.contains("| bash"))
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.curl-pipe-shell",
                    "insecure_configuration",
                    &["CWE-829"],
                    format!("GitHub Actions 원격 스크립트 파이프 실행 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }
    None
}

fn scan_sast_line(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
    lookahead_low: &str,
) -> Option<RuleFinding> {
    match lang {
        "Python" => {
            if (low.contains(".execute(f\"")
                || low.contains(".execute(f'")
                || low.contains(".executemany(f\""))
                && (low.contains("select ")
                    || low.contains("insert ")
                    || low.contains("update ")
                    || low.contains("delete "))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.sql-string-built-query",
                    "sql_injection",
                    &["CWE-89"],
                    format!("Python 동적 문자열 SQL 쿼리 조합(CWE-89) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("subprocess.") && low.contains("shell=true"))
                || low.contains("os.system(")
                || low.contains("os.popen(")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.subprocess-shell-true",
                    "command_injection",
                    &["CWE-78"],
                    format!("Python 셸 명령 실행 위험(CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("pickle.loads(")
                || low.contains("pickle.load(")
                || low.contains("yaml.unsafe_load(")
                || (low.contains("yaml.load(") && !low.contains("safeloader"))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.unsafe-deserialization",
                    "unsafe_deserialization",
                    &["CWE-502"],
                    format!("Python 안전하지 않은 역직렬화(CWE-502) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("verify=false")
                && (low.contains("requests.") || low.contains("httpx.") || low.contains("session."))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.tls-verify-disabled",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Python TLS 인증서 검증 비활성화(CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("eval(") || low.contains("exec("))
                && !low.contains("literal_eval(")
                && !low.contains(".eval(")
                && !low.contains("def eval(")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.eval-exec",
                    "code_injection",
                    &["CWE-95"],
                    format!("Python 동적 eval/exec 실행(CWE-95) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("hashlib.md5(") || low.contains("hashlib.sha1(") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.weak-hash",
                    "weak_cryptography",
                    &["CWE-328"],
                    format!("Python 취약 해시(MD5/SHA-1) 사용(CWE-328) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains(".run(") && low.contains("debug=true") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.flask-debug",
                    "debug_mode_exposed",
                    &["CWE-489"],
                    format!("Python 웹 디버거 활성화(debug=True)(CWE-489) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "JavaScript" | "TypeScript" => {
            if (low.contains(".query(`") || low.contains(".execute(`"))
                && trimmed.contains("${")
                && (low.contains("select ")
                    || low.contains("insert ")
                    || low.contains("update ")
                    || low.contains("delete "))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.sql-template-query",
                    "sql_injection",
                    &["CWE-89"],
                    format!("{lang} 템플릿 리터럴 SQL 조합(CWE-89) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("exec(`") || low.contains("execsync(`")) && trimmed.contains("${") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.child-process-exec",
                    "command_injection",
                    &["CWE-78"],
                    format!("{lang} 동적 셸 명령 실행(CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains(".innerhtml =") || low.contains(".outerhtml ="))
                && !low.contains(".innerhtml = \"\"")
                && !low.contains(".innerhtml = ''")
                && !low.contains(".outerhtml = \"\"")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.inner-html",
                    "cross_site_scripting",
                    &["CWE-79"],
                    format!("{lang} 비정제 innerHTML/outerHTML 대입(CWE-79) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("dangerouslysetinnerhtml") || low.contains("document.write(") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.unsafe-dom-sink",
                    "cross_site_scripting",
                    &["CWE-79"],
                    format!("{lang} 위험한 DOM HTML 주입 싱크(CWE-79) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("eval(") && !low.contains(".eval(") && !low.contains("function eval("))
                || low.contains("new function(")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.eval",
                    "code_injection",
                    &["CWE-95"],
                    format!("{lang} 동적 eval/Function 실행(CWE-95) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("rejectunauthorized: false")
                || low.contains("node_tls_reject_unauthorized = \"0\"")
                || low.contains("node_tls_reject_unauthorized = '0'")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.tls-reject-unauthorized",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("{lang} TLS 인증서 검증 비활성화(CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Rust" => {
            if low.contains("danger_accept_invalid_certs(true)")
                || low.contains("danger_accept_invalid_hostnames(true)")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.rust.tls-danger-accept-invalid",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Rust TLS 인증서 검증 우회(CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("command::new(\"sh\")")
                || low.contains("command::new(\"bash\")")
                || low.contains("command::new(\"/bin/sh\")")
                || low.contains("command::new(\"/bin/bash\")")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.rust.shell-command-spawn",
                    "command_injection",
                    &["CWE-78"],
                    format!("Rust 직접 셸 프로세스(sh/bash) 호출 검토(CWE-78) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("format!(")
                && (low.contains("\"select ")
                    || low.contains("\"insert into ")
                    || low.contains("\"update ")
                    || low.contains("\"delete from "))
                && !low.contains("pg_quote_literal")
                && !low.contains("$1")
                && !lookahead_low.contains("pg_quote_literal")
                && !lookahead_low.contains("$1")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.rust.sql-format-string",
                    "sql_injection",
                    &["CWE-89"],
                    format!("Rust format! 동적 SQL 문자열 조합 검토(CWE-89) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Go" => {
            if low.contains("insecureskipverify: true") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.tls-insecure-skip-verify",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Go TLS InsecureSkipVerify 활성화(CWE-295) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains(".query(fmt.sprintf(")
                || low.contains(".exec(fmt.sprintf(")
                || low.contains(".queryrow(fmt.sprintf("))
                && !low.contains("placeholder")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.sql-sprintf-query",
                    "sql_injection",
                    &["CWE-89"],
                    format!("Go fmt.Sprintf SQL 쿼리 조합(CWE-89) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("exec.command(\"sh\", \"-c\"")
                || low.contains("exec.command(\"bash\", \"-c\"")
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.shell-command",
                    "command_injection",
                    &["CWE-78"],
                    format!("Go 셸 경유 명령 실행(CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Java" => {
            if low.contains("runtime.getruntime().exec(") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.java.runtime-exec",
                    "command_injection",
                    &["CWE-78"],
                    format!("Java Runtime.exec 동적 명령 실행(CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("objectinputstream(") && low.contains("readobject()") {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.java.object-input-stream",
                    "unsafe_deserialization",
                    &["CWE-502"],
                    format!("Java ObjectInputStream 역직렬화(CWE-502) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Shell" => {
            if (low.contains("curl ") || low.contains("wget "))
                && (low.contains("| sh") || low.contains("| bash"))
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.shell.curl-pipe-shell",
                    "command_injection",
                    &["CWE-829"],
                    format!("Shell 원격 스크립트 파이프 실행(CWE-829) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.starts_with("eval ") || low.contains("; eval ") || low.contains("&& eval "))
                && trimmed.contains('$')
            {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.shell.dynamic-eval",
                    "command_injection",
                    &["CWE-78"],
                    format!("Shell 변수 동적 eval 실행(CWE-78) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if low.contains("curl ") && (low.contains(" -k ") || low.contains(" --insecure")) {
                return Some(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.shell.curl-insecure-tls",
                    "improper_certificate_validation",
                    &["CWE-295"],
                    format!("Shell curl TLS 인증서 검증 비활성화(CWE-295) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }
    None
}

fn scan_iac_line_all(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
) -> Vec<RuleFinding> {
    let mut out: Vec<RuleFinding> = Vec::new();
    if let Some(primary) = scan_iac_line(repo_id, commit_sha, rel_path, lang, line_no, trimmed, low)
    {
        out.push(primary);
    }
    match lang {
        "Kubernetes/IaC" => {
            if (low.contains("sys_admin")
                || low.contains("net_admin")
                || low.contains("sys_ptrace")
                || (low.contains("capabilities") && low.contains("all")))
                && !low.contains("drop:")
            {
                out.push(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.dangerous-capabilities",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes 위험 Linux Capability(SYS_ADMIN/ALL 등) 부여 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if low.starts_with("hostpath:") || low.contains(" hostpath:") {
                out.push(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.hostpath-volume",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes hostPath 호스트 파일시스템 마운트 ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "GitHub Actions" => {
            let untrusted_exprs = [
                "github.event.issue.title",
                "github.event.issue.body",
                "github.event.pull_request.title",
                "github.event.pull_request.body",
                "github.event.comment.body",
                "github.event.review.body",
                "github.head_ref",
            ];
            if trimmed.contains("${{") && untrusted_exprs.iter().any(|u| low.contains(u)) {
                out.push(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.expression-injection",
                    "command_injection",
                    &["CWE-78", "CWE-94"],
                    format!("GitHub Actions 비신뢰 표현식(${{{{ github.event.* }}}}) 인젝션 위험 ({rel_path}:{line_no})"),
                    "critical",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }
    out
}

fn scan_sast_line_all(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
    lookahead_low: &str,
) -> Vec<RuleFinding> {
    let mut out: Vec<RuleFinding> = Vec::new();
    let mut seen_rules: BTreeSet<String> = BTreeSet::new();
    if let Some(primary) = scan_sast_line(
        repo_id,
        commit_sha,
        rel_path,
        lang,
        line_no,
        trimmed,
        low,
        lookahead_low,
    ) {
        seen_rules.insert(primary.rule_id.clone());
        out.push(primary);
    }

    // Collect additional independent high-impact SAST classes (SSRF CWE-918, Path Traversal CWE-22,
    // and multi-statement single-line sinks like `eval(x); el.innerHTML = y;` without shadowing).
    let mut push_unique = |finding: RuleFinding| {
        if seen_rules.insert(finding.rule_id.clone()) {
            out.push(finding);
        }
    };

    match lang {
        "Python" => {
            if (low.contains("requests.get(")
                || low.contains("requests.post(")
                || low.contains("httpx.get(")
                || low.contains("urlopen("))
                && (low.contains("request.args")
                    || low.contains("request.form")
                    || low.contains("request.json")
                    || low.contains("request.values"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.ssrf-user-url",
                    "ssrf",
                    &["CWE-918"],
                    format!("Python 사용자 입력 URL 직접 요청 SSRF 위험(CWE-918) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("open(") || low.contains("path("))
                && (low.contains("request.args")
                    || low.contains("request.form")
                    || low.contains("request.files"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.python.path-traversal",
                    "path_traversal",
                    &["CWE-22"],
                    format!("Python 요청 입력 기반 경로 조작 위험(CWE-22) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "JavaScript" | "TypeScript" => {
            if (low.contains("fetch(") || low.contains("axios.get(") || low.contains("axios.post("))
                && (low.contains("req.query") || low.contains("req.body") || low.contains("req.params"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.ssrf-user-url",
                    "ssrf",
                    &["CWE-918"],
                    format!("{lang} 요청 입력 URL 직접 호출 SSRF 위험(CWE-918) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("readfile(") || low.contains("readfilesync("))
                && (low.contains("req.query") || low.contains("req.body") || low.contains("req.params"))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.path-traversal",
                    "path_traversal",
                    &["CWE-22"],
                    format!("{lang} 요청 입력 기반 파일 경로 조작 위험(CWE-22) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("eval(") && !low.contains(".eval(") && !low.contains("function eval("))
                || low.contains("new function(")
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.eval",
                    "code_injection",
                    &["CWE-95"],
                    format!("{lang} 동적 eval/Function 실행(CWE-95) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains(".innerhtml =") || low.contains(".outerhtml ="))
                && !low.contains(".innerhtml = \"\"")
                && !low.contains(".innerhtml = ''")
                && !low.contains(".outerhtml = \"\"")
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.js.inner-html",
                    "cross_site_scripting",
                    &["CWE-79"],
                    format!("{lang} 비정제 innerHTML/outerHTML 대입(CWE-79) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Go" => {
            if (low.contains("http.get(") || low.contains("http.post("))
                && (low.contains("r.url.query()") || low.contains("r.formvalue("))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.ssrf-user-url",
                    "ssrf",
                    &["CWE-918"],
                    format!("Go 요청 입력 URL 직접 호출 SSRF 위험(CWE-918) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
            if (low.contains("os.readfile(") || low.contains("ioutil.readfile("))
                && (low.contains("r.url.query()") || low.contains("r.formvalue("))
            {
                push_unique(make_finding(
                    "CS-SAST",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.go.path-traversal",
                    "path_traversal",
                    &["CWE-22"],
                    format!("Go 요청 입력 기반 파일 경로 조작 위험(CWE-22) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "sast",
                    "fdai-rust-sast",
                    truncate_snippet(trimmed),
                ));
            }
        }
        _ => {}
    }

    out
}

/// Scans a single source or configuration file deterministically with Pure-Rust
/// Secrets, IaC/CI, and Core SAST CWE rules.
#[must_use]
pub fn scan_file_deterministic(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    content: &str,
) -> Vec<RuleFinding> {
    if is_skippable_scan_path(rel_path) {
        return Vec::new();
    }
    let lang = detect_language(rel_path);
    let mut findings: Vec<RuleFinding> = Vec::new();

    let lines: Vec<&str> = content.lines().collect();
    let mut in_cfg_test_pending = false;
    let mut cfg_test_brace_depth: usize = 0;

    for (idx, raw_line) in lines.iter().enumerate() {
        if findings.len() >= MAX_FINDINGS_PER_FILE {
            break;
        }
        let line_no = (idx + 1) as i64;
        let trimmed = raw_line.trim();

        // Scope-accurate Rust `#[cfg(test)]` skipping via brace-depth tracking so mid-file
        // test helpers never shadow production code below them.
        if lang == "Rust" {
            if cfg_test_brace_depth > 0 {
                for ch in trimmed.chars() {
                    if ch == '{' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_add(1);
                    } else if ch == '}' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_sub(1);
                    }
                }
                continue;
            }
            if in_cfg_test_pending {
                let mut opened = false;
                for ch in trimmed.chars() {
                    if ch == '{' {
                        opened = true;
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_add(1);
                    } else if ch == '}' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_sub(1);
                    }
                }
                if opened || trimmed.ends_with(';') {
                    in_cfg_test_pending = false;
                }
                continue;
            }
            if trimmed.starts_with("#[cfg(test)]") {
                let mut opened = false;
                for ch in trimmed.chars() {
                    if ch == '{' {
                        opened = true;
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_add(1);
                    } else if ch == '}' {
                        cfg_test_brace_depth = cfg_test_brace_depth.saturating_sub(1);
                    }
                }
                if !opened && !trimmed.ends_with(';') {
                    in_cfg_test_pending = true;
                }
                continue;
            }
        }

        if is_comment_line(trimmed, lang) {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();

        if let Some(sec) = scan_secrets_line(repo_id, commit_sha, rel_path, line_no, trimmed, &low)
        {
            findings.push(sec);
        }
        for iac in scan_iac_line_all(repo_id, commit_sha, rel_path, lang, line_no, trimmed, &low) {
            if findings.len() < MAX_FINDINGS_PER_FILE {
                findings.push(iac);
            }
        }
        let lookahead_end = (idx + 10).min(lines.len());
        let lookahead_low = if idx + 1 < lookahead_end {
            lines[idx + 1..lookahead_end]
                .join("\n")
                .to_ascii_lowercase()
        } else {
            String::new()
        };
        for sast in scan_sast_line_all(
            repo_id,
            commit_sha,
            rel_path,
            lang,
            line_no,
            trimmed,
            &low,
            &lookahead_low,
        ) {
            if findings.len() < MAX_FINDINGS_PER_FILE {
                findings.push(sast);
            }
        }
    }

    findings
}

fn sanitize_sarif_uri(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SARIF_URI_LEN
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
    {
        return Err("empty_or_invalid_path");
    }
    let low_raw = trimmed.to_ascii_lowercase();
    if low_raw.contains("%2e")
        || low_raw.contains("%25")
        || low_raw.contains("%2f")
        || low_raw.contains("%5c")
        || low_raw.contains("%00")
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err("unsafe_encoded_or_smuggled_path");
    }
    let stripped = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("file://"))
        .unwrap_or(trimmed);
    let norm = stripped.replace('\\', "/");
    let clean = norm.trim_start_matches("./");
    if clean.is_empty()
        || clean.len() > MAX_SARIF_URI_LEN
        || clean.starts_with('/')
        || clean.contains("..")
        || clean.contains(':')
    {
        return Err("unsafe_path_traversal");
    }
    for seg in clean.split('/') {
        if seg == ".." || seg == "." {
            return Err("unsafe_path_segment");
        }
    }
    Ok(clean.to_string())
}

fn severity_rank(sev: &str) -> u8 {
    match sev.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" | "info" => 3,
        _ => 4,
    }
}

fn map_sarif_severity(level: &str, security_severity: Option<f64>) -> &'static str {
    if let Some(score) = security_severity {
        if score.is_finite() {
            if score >= 9.0 {
                return "critical";
            } else if score >= 7.0 {
                return "high";
            } else if score >= 4.0 {
                return "medium";
            } else if score > 0.0 {
                return "low";
            }
        }
    }
    match level.trim().to_ascii_lowercase().as_str() {
        "error" => "high",
        "warning" => "medium",
        "note" | "none" => "low",
        _ => "medium",
    }
}

fn extract_cwe_from_tags(tags: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        if let Some(s) = tag.as_str() {
            let up = s.to_ascii_uppercase();
            if let Some(pos) = up.find("CWE-") {
                let digits: String = up
                    .get(pos + 4..)
                    .unwrap_or("")
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    let norm = format!("CWE-{}", digits.trim_start_matches('0'));
                    if norm != "CWE-" && !out.contains(&norm) {
                        out.push(norm);
                    }
                }
            }
        }
    }
    out
}

fn classify_weakness_from_cwe_or_rule(cwe_ids: &[String], rule_id: &str) -> String {
    for cwe in cwe_ids {
        match cwe.as_str() {
            "CWE-89" => return String::from("sql_injection"),
            "CWE-78" | "CWE-77" => return String::from("command_injection"),
            "CWE-79" => return String::from("cross_site_scripting"),
            "CWE-22" => return String::from("path_traversal"),
            "CWE-95" | "CWE-94" => return String::from("code_injection"),
            "CWE-295" => return String::from("improper_certificate_validation"),
            "CWE-502" => return String::from("unsafe_deserialization"),
            "CWE-798" => return String::from("hardcoded-secret"),
            "CWE-327" | "CWE-328" => return String::from("weak_cryptography"),
            "CWE-918" => return String::from("ssrf"),
            _ => {}
        }
    }
    let r = rule_id.to_ascii_lowercase();
    if r.contains("sql") {
        String::from("sql_injection")
    } else if r.contains("xss") || r.contains("inner-html") {
        String::from("cross_site_scripting")
    } else if r.contains("command") || r.contains("exec") || r.contains("shell") {
        String::from("command_injection")
    } else if r.contains("secret") || r.contains("token") || r.contains("key") {
        String::from("hardcoded-secret")
    } else if r.contains("tls") || r.contains("cert") {
        String::from("improper_certificate_validation")
    } else if r.contains("path") || r.contains("traversal") {
        String::from("path_traversal")
    } else if r.contains("deserial") || r.contains("pickle") {
        String::from("unsafe_deserialization")
    } else {
        String::from("sast_finding")
    }
}

/// Parses a SARIF 2.1.0 JSON payload (for example, external CodeQL, GitHub Actions, Semgrep,
/// Gitleaks, or Trivy reports) into normalized bounded `RuleFinding` records without executing
/// any third-party scanner binary.
pub fn parse_sarif_2_1_0(
    sarif_json: &str,
    repo_id: &str,
    commit_sha: &str,
    max_results: usize,
) -> Result<SarifImportSummary, String> {
    if !max_json_nesting_depth(sarif_json, HARD_MAX_JSON_NESTING_DEPTH) {
        return Err(String::from("invalid_sarif_json_nesting_too_deep"));
    }
    let doc: Value =
        serde_json::from_str(sarif_json).map_err(|_| String::from("invalid_sarif_json"))?;
    let version = doc
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if !version.starts_with("2.1") {
        return Err(String::from("unsupported_sarif_version_expected_2_1_0"));
    }
    let runs = doc
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing_sarif_runs"))?;
    if runs.is_empty() {
        return Err(String::from("empty_sarif_runs"));
    }
    if runs.len() > HARD_MAX_SARIF_RUNS {
        return Err(String::from("invalid_sarif_too_many_runs"));
    }

    let cap = max_results.clamp(1, HARD_MAX_SARIF_RESULTS);
    let mut primary_tool = String::new();
    let mut total_raw_results: usize = 0;
    let mut rejected_count: usize = 0;
    let mut findings: Vec<RuleFinding> = Vec::new();

    for run in runs.iter().take(HARD_MAX_SARIF_RUNS) {
        let driver = run.pointer("/tool/driver");
        let raw_tool_name = driver
            .and_then(|d| d.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("External-SARIF");
        let tool_name = sanitize_sarif_tool_name(raw_tool_name);
        if primary_tool.is_empty() {
            primary_tool = tool_name.clone();
        }

        // Index rule metadata (tags/CWE, security-severity, default level, shortDescription).
        let mut rule_meta: BTreeMap<String, (Vec<String>, Option<f64>, String, String)> =
            BTreeMap::new();
        if let Some(rules) = driver
            .and_then(|d| d.get("rules"))
            .and_then(Value::as_array)
        {
            for r in rules.iter().take(HARD_MAX_SARIF_RULES_PER_RUN) {
                let rid = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
                if rid.is_empty() {
                    continue;
                }
                let tags = r
                    .pointer("/properties/tags")
                    .and_then(Value::as_array)
                    .map(|arr| extract_cwe_from_tags(arr))
                    .unwrap_or_default();
                let sec_sev = r
                    .pointer("/properties/security-severity")
                    .and_then(|v| {
                        v.as_f64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                    });
                let def_lvl = r
                    .pointer("/defaultConfiguration/level")
                    .and_then(Value::as_str)
                    .unwrap_or("warning")
                    .to_string();
                let short_desc = r
                    .pointer("/shortDescription/text")
                    .and_then(Value::as_str)
                    .or_else(|| r.get("name").and_then(Value::as_str))
                    .unwrap_or(rid)
                    .to_string();
                rule_meta.insert(rid.to_string(), (tags, sec_sev, def_lvl, short_desc));
            }
        }

        let Some(results) = run.get("results").and_then(Value::as_array) else {
            continue;
        };
        for res in results {
            total_raw_results += 1;
            if findings.len() >= cap {
                rejected_count += 1;
                continue;
            }
            let rule_id = res
                .get("ruleId")
                .and_then(Value::as_str)
                .unwrap_or("sarif.rule")
                .trim()
                .to_string();
            let raw_uri = res
                .pointer("/locations/0/physicalLocation/artifactLocation/uri")
                .and_then(Value::as_str)
                .unwrap_or("");
            let file_path = match sanitize_sarif_uri(raw_uri) {
                Ok(p) => p,
                Err(_) => {
                    rejected_count += 1;
                    continue;
                }
            };
            let start_line = res
                .pointer("/locations/0/physicalLocation/region/startLine")
                .and_then(Value::as_i64)
                .unwrap_or(1)
                .max(1);
            let meta = rule_meta.get(&rule_id);
            let mut cwe_ids = meta.map(|m| m.0.clone()).unwrap_or_default();
            if let Some(res_tags) = res.pointer("/properties/tags").and_then(Value::as_array) {
                for cwe in extract_cwe_from_tags(res_tags) {
                    if !cwe_ids.contains(&cwe) {
                        cwe_ids.push(cwe);
                    }
                }
            }
            let res_sec_sev = res
                .pointer("/properties/security-severity")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                })
                .or_else(|| meta.and_then(|m| m.1));
            let level = res
                .get("level")
                .and_then(Value::as_str)
                .or_else(|| meta.map(|m| m.2.as_str()))
                .unwrap_or("warning");
            let explicit_sev = res
                .pointer("/properties/severity")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| matches!(s.as_str(), "critical" | "high" | "medium" | "low"));
            let severity = explicit_sev.unwrap_or_else(|| map_sarif_severity(level, res_sec_sev).to_string());
            let msg = res
                .pointer("/message/text")
                .and_then(Value::as_str)
                .or_else(|| meta.map(|m| m.3.as_str()))
                .unwrap_or(&rule_id);
            let weakness_class = res
                .pointer("/properties/weaknessClass")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| classify_weakness_from_cwe_or_rule(&cwe_ids, &rule_id));
            let package_name = res
                .pointer("/properties/packageName")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let installed_version = res
                .pointer("/properties/installedVersion")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let fixed_version = res
                .pointer("/properties/fixedVersion")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let code_reachability = res
                .pointer("/properties/codeReachability")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let mut advisory_ids: Vec<String> = res
                .pointer("/properties/advisoryIds")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .take(8)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            if (rule_id.starts_with("CVE-") || rule_id.starts_with("GHSA-") || rule_id.starts_with("RUSTSEC-"))
                && !advisory_ids.contains(&rule_id)
            {
                advisory_ids.insert(0, rule_id.clone());
            }
            let cvss_tenths = res
                .pointer("/properties/cvssScore")
                .and_then(Value::as_f64)
                .or(res_sec_sev)
                .filter(|v| v.is_finite() && (0.0..=10.0).contains(v))
                .map(|v| (v * 10.0).round() as u16);
            let lang = res
                .pointer("/properties/ecosystem")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| detect_language(&file_path).to_string());
            let pkg_for_fp = package_name.as_deref().unwrap_or("");
            let fp = deterministic_hex_digest(&[
                repo_id,
                &file_path,
                &rule_id,
                pkg_for_fp,
                &start_line.to_string(),
                &tool_name,
            ]);
            let snippet = res
                .pointer("/locations/0/physicalLocation/region/snippet/text")
                .and_then(Value::as_str)
                .map(truncate_snippet)
                .unwrap_or_default();

            let is_secret = canonical_weakness_class(&weakness_class) == "hardcoded_secret";
            let is_sca = canonical_weakness_class(&weakness_class) == "vulnerable_dependency"
                || tool_name.eq_ignore_ascii_case("fdai-sca");
            let safe_title = if is_secret {
                format!("[{tool_name}] 하드코딩 시크릿 의심 ({file_path}:{start_line})")
            } else {
                format!("[{tool_name}] {}", redact_secrets_in_text(&truncate_snippet(msg)))
            };
            let safe_snippet = if is_secret {
                String::from("[REDACTED: SARIF secret finding]")
            } else {
                redact_secrets_in_text(&snippet)
            };

            let mut flow_steps: Vec<FlowStep> = Vec::new();
            if let Some(tf_locs) = res
                .pointer("/codeFlows/0/threadFlows/0/locations")
                .and_then(Value::as_array)
            {
                let capped_len = tf_locs.len().min(16);
                for (step_idx, step) in tf_locs.iter().take(capped_len).enumerate() {
                    let loc = step.get("location").unwrap_or(step);
                    let raw_step_uri = loc
                        .pointer("/physicalLocation/artifactLocation/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let Ok(clean_step_path) = sanitize_sarif_uri(raw_step_uri) else {
                        continue;
                    };
                    let step_line = loc
                        .pointer("/physicalLocation/region/startLine")
                        .and_then(Value::as_i64)
                        .unwrap_or(1)
                        .max(1);
                    let raw_step_msg = loc
                        .pointer("/message/text")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let clean_step_msg = if is_secret {
                        String::from("[REDACTED: SARIF secret flow step]")
                    } else {
                        redact_secrets_in_text(&truncate_snippet(raw_step_msg))
                    };
                    let msg_low = raw_step_msg.to_ascii_lowercase();
                    let kind = if msg_low.starts_with("[source") || step_idx == 0 {
                        String::from("source")
                    } else if msg_low.starts_with("[sink") || step_idx + 1 == capped_len {
                        String::from("sink")
                    } else {
                        String::from("step")
                    };
                    flow_steps.push(FlowStep {
                        kind,
                        path: clean_step_path,
                        line: step_line,
                        message: clean_step_msg,
                    });
                }
            }

            findings.push(RuleFinding {
                issue_id: format!(
                    "{}-{}",
                    if is_sca { "CS-SCA" } else { "CS-SARIF" },
                    short_digest(&fp)
                ),
                fingerprint: fp,
                repo: repo_id.to_string(),
                commit_sha: commit_sha.to_string(),
                rule_id,
                weakness_class: canonical_weakness_class(&weakness_class),
                cwe_ids,
                title: safe_title,
                file_path,
                start_line,
                severity,
                confidence: String::from("reported"),
                language: lang,
                category: String::from(if is_sca { "sca" } else { "sarif_import" }),
                producers: vec![tool_name.clone()],
                active_secret: is_secret,
                requires_keyvault_rotation_hil: is_secret,
                snippet_preview: safe_snippet,
                flow_steps,
                package_name,
                installed_version,
                fixed_version,
                advisory_ids,
                cvss_tenths,
                code_reachability,
            });
        }
    }

    Ok(SarifImportSummary {
        tool_name: if primary_tool.is_empty() {
            String::from("External-SARIF")
        } else {
            primary_tool
        },
        sarif_version: version,
        total_raw_results,
        accepted_count: findings.len(),
        rejected_count,
        findings,
    })
}

/// Merges findings from multiple independent scanners when they report the same
/// `(repo, file_path, start_line, weakness_class)`, preserving all distinct producers
/// and upgrading `confidence` from `"reported"` to `"corroborated"` when >= 2 producers agree.
#[must_use]
pub fn merge_and_corroborate_findings(findings: Vec<RuleFinding>) -> Vec<RuleFinding> {
    let mut order: Vec<String> = Vec::new();
    let mut by_key: BTreeMap<String, RuleFinding> = BTreeMap::new();

    for f in findings {
        let norm_wc = canonical_weakness_class(&f.weakness_class);
        let key = if !f.file_path.is_empty() && f.start_line > 0 && !norm_wc.is_empty() {
            if norm_wc == "vulnerable_dependency" {
                let adv = f
                    .advisory_ids
                    .first()
                    .map(String::as_str)
                    .unwrap_or(&f.rule_id)
                    .to_ascii_lowercase();
                let pkg = f
                    .package_name
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                format!(
                    "{}|{}|{}|{}|{}|{}",
                    f.repo.to_ascii_lowercase(),
                    f.file_path.replace('\\', "/"),
                    f.start_line,
                    norm_wc,
                    adv,
                    pkg
                )
            } else {
                format!(
                    "{}|{}|{}|{}",
                    f.repo.to_ascii_lowercase(),
                    f.file_path.replace('\\', "/"),
                    f.start_line,
                    norm_wc
                )
            }
        } else {
            f.fingerprint.clone()
        };

        if let Some(existing) = by_key.get_mut(&key) {
            for p in &f.producers {
                let exists = existing
                    .producers
                    .iter()
                    .any(|ep| ep.eq_ignore_ascii_case(p));
                if !exists {
                    existing.producers.push(p.clone());
                }
            }
            for cwe in &f.cwe_ids {
                if !existing.cwe_ids.contains(cwe) {
                    existing.cwe_ids.push(cwe.clone());
                }
            }
            if severity_rank(&f.severity) < severity_rank(&existing.severity) {
                existing.severity = f.severity;
            }
            if existing.producers.len() >= 2 && existing.confidence == "reported" {
                existing.confidence = String::from("corroborated");
            }
            if existing.snippet_preview.is_empty() && !f.snippet_preview.is_empty() {
                existing.snippet_preview = f.snippet_preview;
            }
            if f.flow_steps.len() > existing.flow_steps.len() {
                existing.flow_steps = f.flow_steps;
            }
            existing.active_secret = existing.active_secret || f.active_secret;
            existing.requires_keyvault_rotation_hil =
                existing.requires_keyvault_rotation_hil || f.requires_keyvault_rotation_hil;
        } else {
            order.push(key.clone());
            by_key.insert(key, f);
        }
    }

    let mut merged: Vec<RuleFinding> = order
        .into_iter()
        .filter_map(|k| by_key.remove(&k))
        .collect();
    merged.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.file_path.cmp(&b.file_path))
            .then_with(|| a.start_line.cmp(&b.start_line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shannon_entropy_distinguishes_low_and_high_randomness() {
        assert!(shannon_entropy("") == 0.0);
        assert!(shannon_entropy("aaaaaaaaaa") < 0.1);
        assert!(shannon_entropy("aB3dE6gH9jK2mN5pQ8rS1tU4vW7x") > 4.0);
    }

    #[test]
    fn placeholder_guard_suppresses_dev_and_env_tokens() {
        assert!(is_placeholder_or_example_value(
            "devonly",
            "DATABASE_URL=postgres://fdai:devonly@127.0.0.1:5432/fdai"
        ));
        assert!(is_placeholder_or_example_value(
            "${GITHUB_TOKEN}",
            "token = \"${GITHUB_TOKEN}\""
        ));
        assert!(!is_placeholder_or_example_value(
            "ghp_9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0",
            "token = \"ghp_9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0\""
        ));
    }

    #[test]
    fn deterministic_scanner_detects_secrets_iac_and_sast_without_leaking_plaintext() {
        let raw_gh = ["ghp_", "9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0"].concat();
        let py_src = format!(
            "token = \"{raw_gh}\"\ncursor.execute(f\"SELECT * FROM users WHERE id={{uid}}\")\nsubprocess.run(cmd, shell=True)\nrequests.get(url, verify=False)\n"
        );
        let py_hits = scan_file_deterministic("demo-repo", "abc1234", "app/handler.py", &py_src);
        assert!(py_hits.iter().any(|f| f.rule_id == "fdai.secret.github-pat"));
        assert!(py_hits.iter().any(|f| f.rule_id == "fdai.python.sql-string-built-query"));
        assert!(py_hits.iter().any(|f| f.rule_id == "fdai.python.subprocess-shell-true"));
        assert!(py_hits.iter().any(|f| f.rule_id == "fdai.python.tls-verify-disabled"));
        for f in &py_hits {
            assert!(!f.title.contains(&raw_gh));
            assert!(!f.snippet_preview.contains(&raw_gh));
        }

        let tf_src = "resource \"azurerm_storage_account\" \"s\" {\n  enable_https_traffic_only = false\n  min_tls_version = \"TLS1_0\"\n}\n";
        let tf_hits = scan_file_deterministic("demo-repo", "abc1234", "infra/main.tf", tf_src);
        assert!(tf_hits.iter().any(|f| f.rule_id == "fdai.iac.tf.https-only-disabled"));
        assert!(tf_hits.iter().any(|f| f.rule_id == "fdai.iac.tf.weak-tls-version"));
    }

    #[test]
    fn sarif_2_1_0_importer_accepts_codeql_and_rejects_path_traversal() {
        let sarif = json!({
            "version": "2.1.0",
            "runs": [{
                "tool": {
                    "driver": {
                        "name": "CodeQL",
                        "rules": [{
                            "id": "py/sql-injection",
                            "shortDescription": { "text": "SQL query built from user-controlled sources" },
                            "properties": {
                                "tags": ["security", "external/cwe/cwe-089"],
                                "security-severity": "9.3"
                            }
                        }]
                    }
                },
                "results": [
                    {
                        "ruleId": "py/sql-injection",
                        "level": "error",
                        "message": { "text": "This query depends on a user-provided value." },
                        "locations": [{
                            "physicalLocation": {
                                "artifactLocation": { "uri": "src/orders/repo.py" },
                                "region": { "startLine": 42 }
                            }
                        }]
                    },
                    {
                        "ruleId": "py/sql-injection",
                        "level": "error",
                        "message": { "text": "Traversal must be rejected" },
                        "locations": [{
                            "physicalLocation": {
                                "artifactLocation": { "uri": "../../etc/passwd" },
                                "region": { "startLine": 1 }
                            }
                        }]
                    }
                ]
            }]
        })
        .to_string();

        let summary = parse_sarif_2_1_0(&sarif, "orders-api", "deadbeef", 100);
        assert!(summary.is_ok());
        if let Ok(s) = summary {
            assert_eq!(s.tool_name, "CodeQL");
            assert_eq!(s.accepted_count, 1);
            assert_eq!(s.rejected_count, 1);
            assert_eq!(s.findings[0].severity, "critical");
            assert_eq!(s.findings[0].weakness_class, "sql_injection");
            assert_eq!(s.findings[0].producers, vec!["CodeQL".to_string()]);
            assert_eq!(s.findings[0].cwe_ids, vec!["CWE-89".to_string()]);
        }
    }

    #[test]
    fn multi_producer_merger_corroborates_same_location_and_weakness() {
        let mut f1 = make_finding(
            "CS-SAST",
            "orders-api",
            "deadbeef",
            "src/orders/repo.py",
            42,
            "fdai.python.sql-string-built-query",
            "sql_injection",
            &["CWE-89"],
            "SQLi".into(),
            "high",
            "Python",
            "sast",
            "fdai-rust-sast",
            "cursor.execute(f'...')".into(),
        );
        let mut f2 = f1.clone();
        f2.producers = vec!["Semgrep".into()];
        f2.severity = String::from("critical");
        f1.confidence = String::from("reported");
        f2.confidence = String::from("reported");

        let merged = merge_and_corroborate_findings(vec![f1, f2]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].confidence, "corroborated");
        assert_eq!(merged[0].severity, "critical");
        assert_eq!(merged[0].producers.len(), 2);
    }

    #[test]
    fn hardening_guards_avoid_false_positives_on_multiline_safe_sql_and_detector_code() {
        let safe_rust = "let sql = format!(\n    \"SELECT * FROM users WHERE id = {}\",\n    pg_quote_literal(uid)\n);\n";
        let safe_hits = scan_file_deterministic("fdai", "abc", "src/repo.rs", safe_rust);
        assert!(safe_hits.is_empty());

        let unsafe_rust = "let sql = format!(\"SELECT * FROM users WHERE id = {raw_uid}\");\n";
        let unsafe_hits = scan_file_deterministic("fdai", "abc", "src/repo.rs", unsafe_rust);
        assert!(unsafe_hits.iter().any(|f| f.rule_id == "fdai.rust.sql-format-string"));

        let detector_js = "if (line.includes(\"BEGIN RSA PRIVATE KEY\")) return true;\n";
        let det_hits = scan_file_deterministic("fdai", "abc", "src/scanner.js", detector_js);
        assert!(det_hits.is_empty());

        let env_const = "pub const CLIENT_SECRET_ENV: &str = \"FDAI_SYSTEM_KNOWLEDGE_TEAMS_CLIENT_SECRET\";\n";
        assert!(scan_file_deterministic("fdai", "abc", "src/config.rs", env_const).is_empty());

        let inline_cfg_test = "pub fn ok() {}\n#[cfg(test)]\nmod tests {\n    const PEM: &str = \"-----BEGIN PRIVATE KEY-----\";\n}\n";
        assert!(scan_file_deterministic("fdai", "abc", "src/gateway.rs", inline_cfg_test).is_empty());
    }

    #[test]
    fn redteam_wave2_hardening_blocks_all_critical_and_high_bypasses() {
        // CS-RT-25: malicious SARIF tool.driver.name sanitized
        let sarif_evil_tool = json!({
            "version": "2.1.0",
            "runs": [{
                "tool": { "driver": { "name": "<script>alert(1)</script>CodeQL\n\r" } },
                "results": [{
                    "ruleId": "custom/leak",
                    "level": "error",
                    "message": { "text": "Leaked token ghp_9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0 in log" },
                    "locations": [{
                        "physicalLocation": {
                            "artifactLocation": { "uri": "src/app.py" },
                            "region": { "startLine": 7, "snippet": { "text": "tok='ghp_9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0'" } }
                        }
                    }]
                }]
            }]
        })
        .to_string();
        let parsed = parse_sarif_2_1_0(&sarif_evil_tool, "fdai", "abc", 50);
        assert!(parsed.is_ok());
        if let Ok(s) = parsed {
            assert!(!s.tool_name.contains('<'));
            assert!(!s.tool_name.contains('\n'));
            // CS-RT-27: plaintext secret scrubbed even on non-CWE-798 SARIF rule
            assert!(!s.findings[0].title.contains("ghp_9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0"));
            assert!(!s.findings[0].snippet_preview.contains("ghp_9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0"));
        }

        // CS-RT-26: multi-encoded / Windows drive / query-smuggled SARIF URIs rejected
        for bad_uri in ["%2e%2e/etc/passwd", "C:/Windows/win.ini", "src/a.py#../../x", "src/%2f..%5cx"] {
            assert!(sanitize_sarif_uri(bad_uri).is_err(), "expected reject for {bad_uri}");
        }

        // CS-RT-28: trailing `// example` comment cannot suppress real structured provider token
        let raw_gh = ["ghp_", "9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0"].concat();
        let bypass_line = format!("let tok = \"{raw_gh}\"; // example comment\n");
        let hits = scan_file_deterministic("fdai", "abc", "src/prod.rs", &bypass_line);
        assert!(hits.iter().any(|f| f.rule_id == "fdai.secret.github-pat"));

        // CS-RT-31: production files like attest_token.rs / backtest_engine.py are NOT skipped
        assert!(!is_skippable_scan_path("src/attest_token.rs"));
        assert!(!is_skippable_scan_path("src/backtest_engine.py"));
        assert!(is_skippable_scan_path("src/test_auth.py"));

        // CS-RT-32: mid-file #[cfg(test)] block does NOT hide production code below it
        let mid_cfg = "#[cfg(test)]\nmod helper {\n    const PEM: &str = \"-----BEGIN PRIVATE KEY-----\";\n}\npub fn prod() {\n    let _ = client.danger_accept_invalid_certs(true);\n}\n";
        let mid_hits = scan_file_deterministic("fdai", "abc", "src/tls.rs", mid_cfg);
        assert!(mid_hits.iter().any(|f| f.rule_id == "fdai.rust.tls-danger-accept-invalid"));
        assert!(!mid_hits.iter().any(|f| f.rule_id == "fdai.secret.private-key-pem"));

        // CS-RT-33: single minified JS line with multiple vulns reports BOTH
        let mini_js = "eval(userInput); el.innerHTML = userInput;\n";
        let mini_hits = scan_file_deterministic("fdai", "abc", "src/app.js", mini_js);
        assert!(mini_hits.iter().any(|f| f.rule_id == "fdai.js.eval"));
        assert!(mini_hits.iter().any(|f| f.rule_id == "fdai.js.inner-html"));

        // CS-RT-34: GHA expression injection, K8s SYS_ADMIN/hostPath, SSRF CWE-918, Path Traversal CWE-22
        let gha = "run: echo \"${{ github.event.issue.title }}\"\n";
        assert!(scan_file_deterministic("fdai", "abc", ".github/workflows/ci.yml", gha)
            .iter()
            .any(|f| f.rule_id == "fdai.iac.gha.expression-injection"));
        let k8s = "capabilities:\n  add: [\"SYS_ADMIN\"]\nhostPath:\n  path: /var/run/docker.sock\n";
        let k8s_hits = scan_file_deterministic("fdai", "abc", "deploy/pod.yaml", k8s);
        assert!(k8s_hits.iter().any(|f| f.rule_id == "fdai.iac.k8s.dangerous-capabilities"));
        assert!(k8s_hits.iter().any(|f| f.rule_id == "fdai.iac.k8s.hostpath-volume"));
        let py_web = "requests.get(request.args.get('u'))\nopen(request.args.get('f'))\n";
        let py_web_hits = scan_file_deterministic("fdai", "abc", "app/views.py", py_web);
        assert!(py_web_hits.iter().any(|f| f.cwe_ids.contains(&"CWE-918".to_string())));
        assert!(py_web_hits.iter().any(|f| f.cwe_ids.contains(&"CWE-22".to_string())));

        // CS-RT-35: JSON nesting bomb rejected
        let bomb = format!("{}{}", "[".repeat(80), "]".repeat(80));
        assert!(parse_sarif_2_1_0(&bomb, "fdai", "abc", 10).is_err());

        // CS-RT-41: canonical_weakness_class unifies hyphen & underscore
        assert_eq!(canonical_weakness_class("hardcoded-secret"), "hardcoded_secret");
        assert_eq!(canonical_weakness_class("vulnerable-dependency"), "vulnerable_dependency");

        // fdai-code-analyzer SARIF 2.1.0 codeFlows -> flow_steps extraction + .fdai skip
        assert!(is_skippable_scan_path(".fdai/code-security-work/sources/abc/app.ts"));
        let ca_sarif = json!({
            "version": "2.1.0",
            "runs": [{
                "tool": { "driver": { "name": "fdai-code-analyzer", "rules": [{ "id": "fdai-ql/command-injection", "properties": { "tags": ["CWE-78"] } }] } },
                "results": [{
                    "ruleId": "fdai-ql/command-injection",
                    "level": "error",
                    "message": { "text": "Tainted CLI input flows to subprocess sink" },
                    "locations": [{ "physicalLocation": { "artifactLocation": { "uri": "scripts/run.py" }, "region": { "startLine": 47 } } }],
                    "codeFlows": [{
                        "threadFlows": [{
                            "locations": [
                                { "location": { "message": { "text": "[source:source] parser().parse_args(argv)" }, "physicalLocation": { "artifactLocation": { "uri": "scripts/run.py" }, "region": { "startLine": 12 } } } },
                                { "location": { "message": { "text": "[step] bad traversal ignored" }, "physicalLocation": { "artifactLocation": { "uri": "../../etc/passwd" }, "region": { "startLine": 1 } } } },
                                { "location": { "message": { "text": "[sink:exec] subprocess.run(cmd, shell=True)" }, "physicalLocation": { "artifactLocation": { "uri": "scripts/run.py" }, "region": { "startLine": 47 } } } }
                            ]
                        }]
                    }]
                }]
            }]
        })
        .to_string();
        let ca_parsed = parse_sarif_2_1_0(&ca_sarif, "fdai", "abc", 50);
        assert!(ca_parsed.is_ok());
        if let Ok(s) = ca_parsed {
            assert_eq!(s.tool_name, "fdai-code-analyzer");
            assert_eq!(s.findings.len(), 1);
            assert_eq!(s.findings[0].flow_steps.len(), 2);
            assert_eq!(s.findings[0].flow_steps[0].kind, "source");
            assert_eq!(s.findings[0].flow_steps[0].line, 12);
            assert_eq!(s.findings[0].flow_steps[1].kind, "sink");
            assert_eq!(s.findings[0].flow_steps[1].line, 47);
        }
    }
}
