// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
fn a_package_shows_only_a_published_score() {
    let score = |cvss: serde_json::Value, unmaintained: bool| {
        let sarif = json!({"version": "2.1.0", "runs": [{
            "tool": {"driver": {"name": "fdai-sca", "rules": [{"id": "RUSTSEC-2025-0001", "properties": {"security-severity": "6.3"}}]}},
            "results": [{
                "ruleId": "RUSTSEC-2025-0001", "level": "warning", "message": {"text": "old is unmaintained"},
                "locations": [{"physicalLocation": {"artifactLocation": {"uri": "Cargo.lock"}, "region": {"startLine": 3}}}],
                "properties": {"weaknessClass": "vulnerable_dependency", "cvssScore": cvss, "cvssV4": {"score": 6.3}, "packageName": "old", "unmaintained": unmaintained}
            }]
        }]});
        let found = parse_sarif_2_1_0(&sarif.to_string(), "demo", "abc", 10).expect("valid SARIF").findings;
        (found[0].cvss_tenths, found[0].unmaintained)
    };
    assert_eq!(score(serde_json::Value::Null, true), (None, true));
    assert_eq!(score(json!(7.5), false), (Some(75), false));
}

#[test]
fn a_package_finding_keeps_its_identity_when_the_lock_file_moves() {
    let id = |line: i64, version: &str| {
        let sarif = json!({"version": "2.1.0", "runs": [{
            "tool": {"driver": {"name": "fdai-sca"}},
            "results": [{
                "ruleId": "RUSTSEC-2024-0436",
                "message": {"text": "paste is unmaintained"},
                "locations": [{"physicalLocation": {"artifactLocation": {"uri": "Cargo.lock"}, "region": {"startLine": line}}}],
                "properties": {"packageName": "paste", "installedVersion": version}
            }]
        }]});
        parse_sarif_2_1_0(&sarif.to_string(), "demo", "abc", 10).expect("valid SARIF").findings[0].issue_id.clone()
    };
    assert_eq!(id(10, "1.0.15"), id(2630, "1.0.15"));
    assert_ne!(id(10, "1.0.15"), id(10, "1.0.14"));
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
    let analyzer = "tools/fdai-code-analyzer/crates";
    for (file, skipped) in [
        ("analyzer-rules/src/engine/mod.rs", true),
        ("analyzer-cli/src/bench/part1.rs", true),
        ("analyzer-cli/src/unseen_bench.rs", true),
        ("analyzer-cli/src/scanner.rs", false),
        ("analyzer-image/src/lib.rs", false),
    ] {
        assert_eq!(is_skippable_scan_path(&format!("{analyzer}/{file}")), skipped, "{file}");
    }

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

#[test]
fn sast_precision_eliminates_boundary_fp_and_catches_whitespace_variants_fn() {
    let py_safe = r#"
import hashlib, yaml
digest = hashlib.md5(b"etag", usedforsecurity=False).hexdigest()
val = safe_eval(expr)
res = my_exec(cmd)
cfg = yaml.load(raw, Loader=yaml.BaseLoader)
"#;
    let safe_findings = scan_file_deterministic("repo", "sha", "src/helper.py", py_safe);
    assert!(
        safe_findings.is_empty(),
        "usedforsecurity=False, safe_eval/my_exec, and yaml.BaseLoader must not trigger SAST FP: {safe_findings:?}"
    );

    let py_vuln = r#"
requests.get(url, verify = False)
subprocess.run(cmd, shell = True)
app.run(debug = True)
"#;
    let py_hits: Vec<String> = scan_file_deterministic("repo", "sha", "src/app.py", py_vuln)
        .into_iter()
        .map(|f| f.rule_id)
        .collect();
    assert!(py_hits.contains(&"fdai.python.tls-verify-disabled".to_string()));
    assert!(py_hits.contains(&"fdai.python.subprocess-shell-true".to_string()));
    assert!(py_hits.contains(&"fdai.python.flask-debug".to_string()));

    let js_vuln = "const agent = new https.Agent({ rejectUnauthorized:false });\nel.innerHTML=userHtml;\n";
    let js_hits: Vec<String> = scan_file_deterministic("repo", "sha", "src/client.js", js_vuln)
        .into_iter()
        .map(|f| f.rule_id)
        .collect();
    assert!(js_hits.contains(&"fdai.js.tls-reject-unauthorized".to_string()));
    assert!(js_hits.contains(&"fdai.js.inner-html".to_string()));

    let go_vuln = "tlsCfg := &tls.Config{InsecureSkipVerify:true}\n";
    let go_hits: Vec<String> = scan_file_deterministic("repo", "sha", "src/net.go", go_vuln)
        .into_iter()
        .map(|f| f.rule_id)
        .collect();
    assert!(go_hits.contains(&"fdai.go.tls-insecure-skip-verify".to_string()));
}

#[test]
fn secrets_and_iac_precision_catches_env_fallback_dsn_whitespace_and_drops_comment_fps() {
    // 1. Env fallback hardcoded secret (`process.env.API_KEY || "REAL_SECRET"`) MUST be caught (FN fix)
    let js_fallback = r#"
const api_key = process.env.OPENAI_API_KEY || "aB3dE6gH9jK2mN5pQ8rS1tU4vW7x9Z";
const clean_env = process.env.OPENAI_API_KEY;
"#;
    let js_hits = scan_file_deterministic("repo", "sha", "src/config.js", js_fallback);
    assert!(
        js_hits.iter().any(|f| f.rule_id == "fdai.secret.high-entropy-literal"),
        "Hardcoded fallback secret after process.env must be detected: {js_hits:?}"
    );
    assert_eq!(js_hits.len(), 1, "Clean process.env lookup must not FP");

    // 2. Multi-occurrence prefixed token + rediss:// DSN password MUST be caught (FN fix)
    let py_sec = format!(
        "ghp_prefix = \"{}\"\nredis_url = \"rediss://:s3CrEt9xK2mP7qR4@cache.internal:6380/0\"\n",
        ["ghp_", "9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0"].concat()
    );
    let py_hits: Vec<String> = scan_file_deterministic("repo", "sha", "src/cache.py", &py_sec)
        .into_iter()
        .map(|f| f.rule_id)
        .collect();
    assert!(py_hits.contains(&"fdai.secret.github-pat".to_string()));
    assert!(py_hits.contains(&"fdai.secret.database-dsn-password".to_string()));

    // 3. Terraform inline comment `# not true` MUST NOT FP; K8s spacing/JSON variants MUST be caught
    let tf_safe = "public_network_access_enabled = false # not true\n";
    let tf_hits = scan_file_deterministic("repo", "sha", "infra/storage.tf", tf_safe);
    assert!(
        tf_hits.is_empty(),
        "Inline comment containing 'true' must never trigger TF public-network-access FP: {tf_hits:?}"
    );

    let k8s_ws = "  privileged:   true\n  \"hostNetwork\": true\n  runAsUser:   0\n";
    let k8s_hits: Vec<String> = scan_file_deterministic("repo", "sha", "k8s/deploy.yaml", k8s_ws)
        .into_iter()
        .map(|f| f.rule_id)
        .collect();
    assert!(k8s_hits.contains(&"fdai.iac.k8s.privileged-container".to_string()));
    assert!(k8s_hits.contains(&"fdai.iac.k8s.host-namespace-sharing".to_string()));
    assert!(k8s_hits.contains(&"fdai.iac.k8s.run-as-root".to_string()));
}
