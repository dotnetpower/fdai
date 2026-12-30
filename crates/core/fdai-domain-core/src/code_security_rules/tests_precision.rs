// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Every rule that reasons over more than one line is tested as a pair: the unsafe form must be
//! reported, and the safe form that looks like it must not.

use super::*;

const HTML: &str = "fdai.js.inner-html";
const SQL: &str = "fdai.rust.sql-format-string";

fn hits(path: &str, rule: &str, source: &str) -> usize {
    scan_file_deterministic("repo", "commit", path, source)
        .iter()
        .filter(|finding| finding.rule_id == rule)
        .count()
}

/// Checks `(name, source)` pairs and names every pair that disagrees with `reported`.
fn check(path: &str, rule: &str, reported: bool, cases: &[(&str, &str)]) {
    let wrong: Vec<&str> = cases
        .iter()
        .filter(|(_, source)| (hits(path, rule, source) > 0) != reported)
        .map(|(name, _)| *name)
        .collect();
    assert!(
        wrong.is_empty(),
        "{rule}: expected reported={reported} for {wrong:?}"
    );
}

const ESC: &str = "function esc(v) { return String(v).replace(/&/g, \"&amp;\").replace(/</g, \"&lt;\").replace(/>/g, \"&gt;\").replace(/\"/g, \"&quot;\").replace(/'/g, \"&#39;\"); }\n";

fn with_esc(cases: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    cases
        .iter()
        .map(|(name, body)| (*name, format!("{ESC}{body}")))
        .collect()
}

fn check_js(reported: bool, cases: &[(&'static str, &str)]) {
    let sources = with_esc(cases);
    let sources: Vec<(&str, &str)> = sources
        .iter()
        .map(|(name, s)| (*name, s.as_str()))
        .collect();
    check("web/app.js", HTML, reported, &sources);
}

#[test]
fn unescaped_html_is_reported() {
    check_js(true, &[
        ("raw field", "el.innerHTML = `<b>${row.name}</b>`;\n"),
        ("raw variable", "const label = row.name;\nel.innerHTML = `<b>${label}</b>`;\n"),
        ("raw item in a map", "el.innerHTML = rows.map((r) => `<li>${r.name}</li>`).join(\"\");\n"),
        ("one of two values", "el.innerHTML = `<b>${esc(a.x)}</b><i>${a.y}</i>`;\n"),
        ("fallback value", "el.innerHTML = `<b>${row.name || \"-\"}</b>`;\n"),
        ("branch value", "el.innerHTML = `<b>${ok ? row.name : \"-\"}</b>`;\n"),
        (
            "helper that promises HTML",
            "function rowHtml(r) {\n  return `<li>${r.name}</li>`;\n}\n",
        ),
        (
            "parameter hides an escaped name",
            "const x = esc(a.b);\nrows.forEach((x) => {\n  el.innerHTML = `<b>${x}</b>`;\n});\n",
        ),
    ]);
    check(
        "web/app.js",
        HTML,
        true,
        &[(
            "an esc that does not escape",
            "function esc(v) { return String(v); }\nel.innerHTML = `<b>${esc(row.name)}</b>`;\n",
        )],
    );
}

#[test]
fn escaped_or_fixed_html_is_not_reported() {
    check_js(false, &[
        ("fixed text", "el.innerHTML = `<b>ready</b>`;\n"),
        ("escaped field", "el.innerHTML = `<b>${esc(row.name)}</b>`;\n"),
        ("number", "el.innerHTML = `<b>${Number(row.count)}</b>`;\n"),
        ("negative number", "el.innerHTML = `<b>${-Number(row.count)}</b>`;\n"),
        ("count", "el.innerHTML = `<b>${rows.length}</b>`;\n"),
        ("fixed choice", "el.innerHTML = `<b class=\"${ok ? \"on\" : \"off\"}\">x</b>`;\n"),
        ("map index", "el.innerHTML = rows.map((r, i) => `<li id=\"n${i}\">${esc(r.name)}</li>`).join(\"\");\n"),
        (
            "helper that escapes",
            "function rowHtml(r) {\n  return `<li>${esc(r.name)}</li>`;\n}\nel.innerHTML = rowHtml(row);\n",
        ),
        ("helper that returns an element", "function mkSvg(tag) {\n  const el = document.createElement(tag);\n  return el;\n}\n"),
        ("helper that returns JSX", "function SparkSvg({ d }) {\n  return (\n    <svg><path d={d} /></svg>\n  );\n}\n"),
        ("escaped variable", "const label = esc(row.name);\nel.innerHTML = `<b>${label}</b>`;\n"),
    ]);
}

#[test]
fn sql_built_from_raw_text_is_reported() {
    check("src/repo.rs", SQL, true, &[
        (
            "raw parameter",
            "pub fn find(name: &str) -> String {\n    format!(\"SELECT id FROM t WHERE name = '{name}'\")\n}\n",
        ),
        (
            "raw argument over several lines",
            "pub fn find(name: &str) -> String {\n    format!(\n        \"SELECT id FROM t \\\n         WHERE name = '{}'\",\n        name\n    )\n}\n",
        ),
        (
            "raw clause in a variable",
            "pub fn find(name: &str) -> String {\n    let clause = format!(\"name = '{name}'\");\n    format!(\"SELECT id FROM t WHERE {clause}\")\n}\n",
        ),
        (
            "one of two values",
            "pub fn find(a: &str, b: &str) -> String {\n    let a = pg_quote_literal(a);\n    format!(\"SELECT id FROM t WHERE a = {a} AND b = '{b}'\")\n}\n",
        ),
        (
            "text type in a closure",
            "pub fn find(w: Option<(String, i64)>) -> Option<String> {\n    w.map(|(name, _n): (String, i64)| format!(\"SELECT id FROM t WHERE name = '{name}'\"))\n}\n",
        ),
    ]);
}

#[test]
fn quoted_or_numeric_sql_is_not_reported() {
    check("src/repo.rs", SQL, false, &[
        (
            "quoted parameter",
            "pub fn find(name: &str) -> String {\n    let name = pg_quote_literal(name);\n    format!(\"SELECT id FROM t WHERE name = {name}\")\n}\n",
        ),
        (
            "quoted argument",
            "pub fn find(name: &str) -> String {\n    format!(\n        \"SELECT id FROM t WHERE name = {}\",\n        pg_quote_literal(name)\n    )\n}\n",
        ),
        (
            "number",
            "pub fn page(limit: i64) -> String {\n    format!(\"SELECT id FROM t LIMIT {limit}\")\n}\n",
        ),
        (
            "arithmetic",
            "pub fn page(page: i64, size: i64) -> String {\n    let from = page * size;\n    format!(\"SELECT id FROM t LIMIT {size} OFFSET {from}\")\n}\n",
        ),
        (
            "quoted list",
            "pub fn find(ids: &[String]) -> String {\n    let list = ids.iter().map(|id| pg_quote_literal(id)).collect::<Vec<_>>().join(\", \");\n    format!(\"SELECT id FROM t WHERE id IN ({list})\")\n}\n",
        ),
        (
            "text for a person",
            "pub fn note(name: &str) -> String {\n    format!(\"Select a name from the list, {name}\")\n}\n",
        ),
    ]);
}

#[test]
fn an_exception_needs_the_exact_rule_and_a_reason() {
    let raw = "el.innerHTML = row.html;\n";
    let above = |comment: &str| format!("{comment}\n{raw}");
    assert_eq!(hits("web/app.js", HTML, raw), 1);
    assert_eq!(
        hits(
            "web/app.js",
            HTML,
            &above("// fdai-ignore: fdai.js.inner-html reason=markup is authored here")
        ),
        0
    );
    for comment in [
        "// fdai-ignore: fdai.js.inner-html",
        "// fdai-ignore: fdai.js.inner-html reason=ok",
        "// fdai-ignore: fdai.js.eval reason=markup is authored here",
        "// fdai-ignore: * reason=markup is authored here",
        "// fdai-ignore: fdai.js.inner-html reason=markup is authored here\n",
        "const s = \"fdai-ignore: fdai.js.inner-html reason=markup is authored here\";",
    ] {
        assert_eq!(hits("web/app.js", HTML, &above(comment)), 1, "{comment}");
    }

    let accepted = scan_file_with_outcome(
        "repo",
        "commit",
        "web/app.js",
        &above("// fdai-ignore: fdai.js.inner-html reason=markup is authored here"),
    );
    assert!(accepted.findings.is_empty());
    assert_eq!(accepted.suppressed.len(), 1);
}

#[test]
fn a_secret_cannot_be_accepted_by_a_comment() {
    let token = ["ghp_", "9xK2mP7qR4tV8wZ1aB3cD5eF6gH8jK0"].concat();
    let rule = "fdai.secret.github-pat";
    let source = format!("# fdai-ignore: {rule} reason=only used in a test\ntoken = \"{token}\"\n");
    assert_eq!(hits("app/a.py", rule, &source), 1);
}

#[test]
fn a_private_key_needs_key_material() {
    let rule = "fdai.secret.private-key-pem";
    let begin = ["-----BEGIN ", "PRIVATE KEY-----"].concat();
    assert_eq!(
        hits("app/a.py", rule, &format!("MARKER = \"{begin}\"\n")),
        0
    );
    let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7";
    assert_eq!(
        hits(
            "app/a.py",
            rule,
            &format!("KEY = \"\"\"{begin}\n{body}\n\"\"\"\n")
        ),
        1
    );
}

#[test]
fn a_file_over_the_finding_limit_says_so() {
    let line = "public_network_access_enabled = true\n";
    assert!(!scan_file_with_outcome("repo", "commit", "main.tf", line).truncated);
    assert!(scan_file_with_outcome("repo", "commit", "main.tf", &line.repeat(60)).truncated);
}
