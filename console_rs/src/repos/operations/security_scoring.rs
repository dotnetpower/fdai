// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `security_scoring` split from `operations`.

pub(crate) fn normalize_security_priority(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => "P0",
        "high" => "P1",
        "medium" => "P2",
        "low" | "info" | "clear" => "P3",
        _ => "TBD",
    }
}

pub(crate) fn security_severity_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "undetermined" => 3,
        "low" | "info" => 4,
        _ => 5,
    }
}

pub(crate) fn infer_code_ecosystem(file_path: &str) -> &'static str {
    let lower = file_path.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return "Container/Deps";
    }
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    if file_name.starts_with("dockerfile") || file_name.ends_with(".dockerfile") {
        "Dockerfile"
    } else if file_name == "requirements.txt"
        || (file_name.starts_with("requirements") && file_name.ends_with(".txt"))
        || file_name == "pyproject.toml"
        || file_name == "poetry.lock"
        || file_name == "uv.lock"
        || file_name.ends_with(".py")
    {
        "Python"
    } else if file_name == "package-lock.json"
        || file_name == "package.json"
        || file_name == "yarn.lock"
        || file_name == "pnpm-lock.yaml"
        || file_name.ends_with(".ts")
        || file_name.ends_with(".tsx")
        || file_name.ends_with(".js")
        || file_name.ends_with(".jsx")
    {
        "Node.js"
    } else if file_name == "go.mod" || file_name == "go.sum" || file_name.ends_with(".go") {
        "Go"
    } else if file_name == "cargo.toml" || file_name == "cargo.lock" || file_name.ends_with(".rs") {
        "Rust"
    } else if file_name.ends_with(".tf")
        || file_name.ends_with(".tfvars")
        || file_name.ends_with(".hcl")
    {
        "Terraform"
    } else if file_name.ends_with(".yaml") || file_name.ends_with(".yml") {
        "Kubernetes YAML"
    } else if file_name == "pom.xml"
        || file_name.starts_with("build.gradle")
        || file_name.ends_with(".java")
    {
        "Java"
    } else if file_name.ends_with(".csproj")
        || file_name == "packages.lock.json"
        || file_name.ends_with(".cs")
    {
        ".NET"
    } else {
        "Container/Deps"
    }
}

pub(crate) fn extract_cvss_score(rationale: &str) -> Option<f64> {
    if !rationale.to_ascii_lowercase().contains("cvss") {
        return None;
    }
    let mut best: Option<f64> = None;
    for token in rationale.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        if let Some((_, rhs)) = token.split_once('=') {
            let cleaned = rhs.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            if let Ok(v) = cleaned.parse::<f64>() {
                if (0.0..=10.0).contains(&v) {
                    best = Some(best.map_or(v, |prev| prev.max(v)));
                }
            }
        }
    }
    best
}
