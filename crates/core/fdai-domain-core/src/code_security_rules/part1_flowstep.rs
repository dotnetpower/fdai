// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_flowstep` split from `code_security_rules`.

#[allow(unused_imports)]
use super::*;


pub(super) const HARD_MAX_SARIF_RESULTS: usize = 500;
pub(super) const HARD_MAX_SARIF_RUNS: usize = 32;
pub(super) const HARD_MAX_SARIF_RULES_PER_RUN: usize = 2000;
pub(super) const HARD_MAX_JSON_NESTING_DEPTH: usize = 64;
pub(super) const MAX_FINDINGS_PER_FILE: usize = 40;
pub(super) const MAX_SNIPPET_CHARS: usize = 160;
pub(super) const MAX_SARIF_TOOL_NAME_LEN: usize = 64;
pub(super) const MAX_SARIF_URI_LEN: usize = 512;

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
    /// The advisory only says that nobody maintains the package.
    pub unmaintained: bool,
    pub code_reachability: Option<String>,
    pub known_exploited: bool,
    pub purl: Option<String>,
    /// Honest epistemic origin: `"formal_ifds_scm" | "reachable_sca" | "external_sarif" | "lexical_deterministic"`.
    pub epistemic_origin: String,
    /// Lossless SARIF `properties.hotMonitor` payload preserved from `fdai-code-analyzer`.
    pub hot_monitor: Option<Value>,
    /// Lossless SARIF `properties.causalScm` payload preserved from `fdai-code-analyzer`.
    pub causal_scm: Option<Value>,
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
            "known_exploited": self.known_exploited,
            "epistemic_origin": if self.epistemic_origin.is_empty() {
                "lexical_deterministic"
            } else {
                self.epistemic_origin.as_str()
            },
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
            if self.unmaintained {
                map.insert(String::from("unmaintained"), json!(true));
            }
            if let Some(ref cr) = self.code_reachability {
                map.insert(String::from("code_reachability"), json!(cr));
            }
            if let Some(ref purl) = self.purl {
                map.insert(String::from("purl"), json!(purl));
            }
            if let Some(ref hm) = self.hot_monitor {
                map.insert(String::from("hotMonitor"), hm.clone());
            }
            if let Some(ref cs) = self.causal_scm {
                map.insert(String::from("causalScm"), cs.clone());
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
    /// Run-level `invocations[0].properties.hotSummary` preserved from SARIF.
    pub hot_summary: Option<Value>,
    /// Run-level `invocations[0].properties.causalChokepoints` preserved from SARIF.
    pub causal_chokepoints: Option<Value>,
    /// Run-level `invocations[0].properties.securityOntology` preserved from SARIF.
    pub security_ontology: Option<Value>,
}

pub(super) fn short_digest(digest: &str) -> String {
    digest
        .strip_prefix("sha256:")
        .unwrap_or(digest)
        .chars()
        .take(10)
        .collect()
}

pub(super) fn truncate_snippet(raw: &str) -> String {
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
                    .find([';', '"', '\'', ' ', '\t', '\n'])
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
pub(super) fn is_structured_secret_placeholder(value: &str) -> bool {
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
pub(super) fn max_json_nesting_depth(raw: &str, max_depth: usize) -> bool {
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

pub(super) fn sanitize_sarif_tool_name(raw: &str) -> String {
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

    let is_env_lookup_arg = |v: &str, l: &str| {
        let q1 = format!("\"{v}\"");
        let q2 = format!("'{v}'");
        let patterns = [
            format!("os.getenv({q1}"),
            format!("os.getenv({q2}"),
            format!("os.environ[{q1}]"),
            format!("os.environ[{q2}]"),
            format!("os.environ.get({q1}"),
            format!("os.environ.get({q2}"),
            format!("std::env::var({q1})"),
            format!("env!({q1})"),
        ];
        patterns.iter().any(|p| l.contains(p))
    };

    if v_low.contains("process.env")
        || v_low.contains("std::env::var")
        || v_low.contains("os.environ")
        || v_low.contains("os.getenv")
        || v_low.contains("env!(")
        || is_env_lookup_arg(&v_low, &l_low)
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
    distinct.len() <= 3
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
        "/dist/",
    ];
    if skip_segments.iter().any(|seg| p.contains(seg)) {
        return true;
    }
    // Avoid self-matching rule-definition files or explicit test files (basename-only for `test_`).
    let base = p.rsplit('/').next().unwrap_or(p);
    let (stem, ext) = base.rsplit_once('.').unwrap_or((base, ""));
    let rust_tests = ext == "rs"
        && (matches!(stem, "tests" | "test")
            || stem.starts_with("tests_")
            || stem.ends_with("_test")
            || stem.ends_with("_tests")
            || stem.contains("_tests_"));
    let js_tests = matches!(ext, "ts" | "tsx" | "js" | "jsx" | "mjs")
        && (stem.ends_with(".test") || stem.ends_with(".spec"));
    rust_tests
        || js_tests
        || p.ends_with("_test.go")
        || p.ends_with("_test.py")
        || base.starts_with("test_")
        || p.contains("/code_security_rules/")
        || p.ends_with("code_security_rules.rs")
        || p.ends_with("code_security_enterprise.rs")
        || is_deep_analyzer_rule_file(p, stem)
}

/// Detection tables and vulnerable samples of the deep analyzer. Its other code, such as the
/// file and image readers, stays in the scan.
fn is_deep_analyzer_rule_file(path: &str, stem: &str) -> bool {
    path.strip_prefix("tools/fdai-code-analyzer/crates/")
        .is_some_and(|rest| {
            rest.starts_with("analyzer-rules/")
                || rest.starts_with("analyzer-frontends/")
                || rest.contains("/bench/")
                || stem.ends_with("_bench")
                || matches!(stem, "bench" | "autofix" | "head_to_head")
        })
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

pub(super) fn is_comment_line(trimmed: &str, lang: &str) -> bool {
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

pub(super) fn extract_quoted_rhs(line: &str) -> Option<String> {
    let eq_pos = line.find('=').or_else(|| line.find(':'))?;
    let rhs = line.get(eq_pos + 1..)?.trim();
    // Fast path: direct quoted literal (`key = "secret"`).
    if let Some(quote) = rhs.chars().next().filter(|&q| q == '"' || q == '\'') {
        let rest = rhs.get(1..)?;
        let end = rest.find(quote)?;
        let val = rest.get(..end)?.trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
    }
    // Fallback literal path: `process.env.API_KEY || "real_secret"` or `os.getenv("API_KEY", "real_secret")`.
    let bytes = rhs.as_bytes();
    let mut i = 0;
    let mut best: Option<String> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && bytes[j] != b {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if j < bytes.len() {
                if let Some(val) = rhs.get(start..j).map(str::trim).filter(|s| !s.is_empty()) {
                    // Skip the first argument if it is obviously an env-var name (`SCREAMING_SNAKE_CASE`)
                    let is_env_name = val.contains('_')
                        && val
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
                    if !is_env_name {
                        best = Some(val.to_string());
                    }
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    best
}

pub(super) fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=')
}

pub(super) fn extract_prefixed_token<'a>(line: &'a str, prefix: &str, min_len: usize) -> Option<&'a str> {
    let mut offset = 0;
    while let Some(rel) = line.get(offset..)?.find(prefix) {
        let idx = offset + rel;
        let prev_ok = idx == 0
            || line
                .get(..idx)
                .and_then(|s| s.chars().next_back())
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        if prev_ok {
            let tail = line.get(idx..)?;
            let end = tail
                .char_indices()
                .find(|(_, c)| !is_token_char(*c))
                .map(|(i, _)| i)
                .unwrap_or(tail.len());
            if let Some(tok) = tail.get(..end) {
                if tok.len() >= min_len {
                    return Some(tok);
                }
            }
        }
        offset = idx + prefix.len();
    }
    None
}

pub(super) fn extract_dsn_password(line: &str) -> Option<&str> {
    let schemes = [
        "postgres://",
        "postgresql://",
        "postgresql+psycopg://",
        "postgresql+asyncpg://",
        "mysql://",
        "mysql+pymysql://",
        "mongodb://",
        "mongodb+srv://",
        "redis://",
        "rediss://",
        "amqp://",
        "amqps://",
        "mssql://",
        "sqlserver://",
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
pub(super) fn make_finding(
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
        unmaintained: false,
        code_reachability: None,
        known_exploited: false,
        purl: None,
        epistemic_origin: String::from("lexical_deterministic"),
        hot_monitor: None,
        causal_scm: None,
    }
}

pub(super) fn scan_secrets_line(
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
                .find([';', '"', '\'', ' ', '\t'])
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
                "Suspected hardcoded secret ({}) · {}",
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
                && !is_word_identifier(&val)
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
                        "Suspected high-entropy secret literal ({}) · {}",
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

fn strip_inline_iac_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && (in_single || in_double) && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double {
            if b == b'#' {
                return line[..i].trim_end();
            }
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                return line[..i].trim_end();
            }
        }
        i += 1;
    }
    line
}

fn compact_iac_kv(low_code: &str) -> String {
    let mut out = String::with_capacity(low_code.len());
    for ch in low_code.chars() {
        if !ch.is_ascii_whitespace() && ch != '"' && ch != '\'' {
            out.push(ch);
        }
    }
    out
}

fn has_pipe_to_shell(low_code: &str) -> bool {
    if !(low_code.contains("curl ") || low_code.contains("wget ")) {
        return false;
    }
    if let Some((_, rhs)) = low_code.split_once('|') {
        let t = rhs.trim_start();
        let after_sudo = t.strip_prefix("sudo ").map(str::trim_start).unwrap_or(t);
        return after_sudo == "sh"
            || after_sudo.starts_with("sh ")
            || after_sudo == "bash"
            || after_sudo.starts_with("bash ")
            || after_sudo.starts_with("/bin/sh")
            || after_sudo.starts_with("/bin/bash");
    }
    false
}

pub(super) fn scan_iac_line(
    repo_id: &str,
    commit_sha: &str,
    rel_path: &str,
    lang: &str,
    line_no: i64,
    trimmed: &str,
    low: &str,
) -> Option<RuleFinding> {
    let code_low = strip_inline_iac_comment(low);
    if code_low.is_empty() {
        return None;
    }
    let compact = compact_iac_kv(code_low);
    match lang {
        "Kubernetes/IaC" => {
            if compact.contains("privileged:true") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.privileged-container",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes privileged container (privileged: true) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if compact.contains("allowprivilegeescalation:true") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.privilege-escalation",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes privilege escalation enabled (allowPrivilegeEscalation: true) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if compact.contains("hostnetwork:true")
                || compact.contains("hostpid:true")
                || compact.contains("hostipc:true")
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
                    format!("Kubernetes host namespace sharing enabled ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if compact == "runasuser:0"
                || compact.ends_with("runasuser:0")
                || compact.contains("runasuser:0,")
                || compact.contains("runasuser:0}")
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.run-as-root",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Kubernetes container runs as root UID (runAsUser: 0) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if (code_low.contains("verbs:") || code_low.contains("resources:"))
                && (code_low.contains("\"*\"") || code_low.contains("'*'"))
            {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.k8s.rbac-wildcard",
                    "insecure_configuration",
                    &["CWE-732"],
                    format!("Kubernetes RBAC wildcard (*) over-privileged role ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Terraform" => {
            if opens_to_internet(code_low) {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.unrestricted-cidr",
                    "insecure_configuration",
                    &["CWE-284"],
                    format!("Terraform open-to-internet (0.0.0.0/0) ingress rule ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if compact.contains("public_network_access_enabled=true") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.public-network-access",
                    "insecure_configuration",
                    &["CWE-284"],
                    format!("Terraform public network access enabled ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if compact.contains("enable_https_traffic_only=false")
                || compact.contains("https_traffic_only_enabled=false")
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
                    format!("Terraform HTTPS-only traffic disabled ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if code_low.contains("min_tls_version")
                && (code_low.contains("tls1_0") || code_low.contains("tls1_1"))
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
                    format!("Terraform weak TLS version (1.0/1.1) allowed ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if compact.contains("disable_password_authentication=false") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.tf.ssh-password-auth-enabled",
                    "insecure_configuration",
                    &["CWE-287"],
                    format!("Terraform SSH password authentication enabled ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "Dockerfile" => {
            if code_low == "user root" || code_low == "user 0" {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.user-root",
                    "insecure_configuration",
                    &["CWE-250"],
                    format!("Dockerfile switches to root user (USER root) ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if code_low.starts_with("from ") && code_low.contains(":latest") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.unpinned-latest",
                    "insecure_configuration",
                    &["CWE-1104"],
                    format!("Dockerfile uses unpinned :latest base image ({rel_path}:{line_no})"),
                    "low",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if has_pipe_to_shell(code_low) {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.pipe-to-shell",
                    "insecure_configuration",
                    &["CWE-829"],
                    format!("Dockerfile pipes remote script into shell (curl|sh) ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if code_low.starts_with("add http://") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.docker.insecure-add-http",
                    "insecure_configuration",
                    &["CWE-494"],
                    format!("Dockerfile uses unencrypted HTTP ADD instruction ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
        }
        "GitHub Actions" => {
            if compact.contains("permissions:write-all") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.permissions-write-all",
                    "insecure_configuration",
                    &["CWE-269"],
                    format!("GitHub Actions workflow requests write-all permissions ({rel_path}:{line_no})"),
                    "high",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if code_low.starts_with("pull_request_target:") || code_low.contains("pull_request_target") {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.pull-request-target",
                    "insecure_configuration",
                    &["CWE-829"],
                    format!("GitHub Actions pull_request_target trigger requires permission review ({rel_path}:{line_no})"),
                    "medium",
                    lang,
                    "iac",
                    "fdai-rust-iac",
                    truncate_snippet(trimmed),
                ));
            }
            if has_pipe_to_shell(code_low) {
                return Some(make_finding(
                    "CS-IAC",
                    repo_id,
                    commit_sha,
                    rel_path,
                    line_no,
                    "fdai.iac.gha.curl-pipe-shell",
                    "insecure_configuration",
                    &["CWE-829"],
                    format!("GitHub Actions pipes remote script into shell ({rel_path}:{line_no})"),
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
