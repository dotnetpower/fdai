// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! 6-ecosystem sandbox-safe lockfile & manifest collector:
//! - Cargo (`Cargo.lock`, `Cargo.toml`)
//! - npm (`package-lock.json`, `pnpm-lock.yaml`)
//! - PyPI (`uv.lock`, `requirements*.txt`)
//! - Go (`go.mod`, `go.sum`)
//! - Maven (`pom.xml`)
//! - NuGet (`*.csproj`, `packages.lock.json`)
//!
//! Strictly refuses symlinks, caps file size (8 MiB) and component count (10,000),
//! and uses deterministic sorted BFS traversal.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use analyzer_edb::{read_text_no_follow, NotInRepo};
use serde_json::Value;

use crate::version::{normalize_package_name, Ecosystem};

const MAX_LOCKFILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_LOCKFILES: usize = 256;
const MAX_COMPONENTS: usize = 10_000;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".fdai",
    "target",
    "node_modules",
    ".venv",
    ".venv-312",
    "venv",
    "__pycache__",
    "dist",
    "build",
    "_archive",
    "site",
    "mocks",
    "benchmarks_rs",
    ".next",
    ".mypy_cache",
    ".pytest_cache",
    "vendor",
];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LockedDependency {
    pub ecosystem: Ecosystem,
    pub name: String,
    pub normalized_name: String,
    pub version: String,
    pub purl: String,
    pub lockfile_path: String,
    pub lockfile_line: i64,
    pub direct: bool,
    pub license_spdx: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SupplyChainRiskFinding {
    pub rule_id: String,
    pub cwe_id: String,
    pub severity: String,
    pub package_name: String,
    pub lockfile_path: String,
    pub line: i64,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct LockfileCollection {
    pub dependencies: Vec<LockedDependency>,
    pub lockfiles_parsed: Vec<String>,
    pub skipped_files: usize,
    pub truncated: bool,
    pub supply_chain_risks: Vec<SupplyChainRiskFinding>,
    pub introduced_by_map: BTreeMap<String, Vec<String>>,
}

fn make_purl(ecosystem: Ecosystem, name: &str, version: &str) -> String {
    let ptype = ecosystem.purl_type();
    if version.is_empty() {
        format!("pkg:{ptype}/{name}")
    } else {
        format!("pkg:{ptype}/{name}@{version}")
    }
}

fn extract_direct_cargo_deps(dir: &Path) -> BTreeSet<String> {
    let mut direct = BTreeSet::new();
    let manifest = dir.join("Cargo.toml");
    let Ok(meta) = fs::symlink_metadata(&manifest) else {
        return direct;
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_LOCKFILE_BYTES {
        return direct;
    }
    let Ok(raw) = read_text_no_follow(&manifest, MAX_LOCKFILE_BYTES) else {
        return direct;
    };
    let mut in_deps = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_deps = t == "[dependencies]"
                || t == "[workspace.dependencies]"
                || t == "[dev-dependencies]"
                || t == "[build-dependencies]";
            continue;
        }
        if !in_deps || t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((lhs, _)) = t.split_once('=') {
            let dep = lhs.trim().trim_matches('"');
            if !dep.is_empty() {
                direct.insert(normalize_package_name(Ecosystem::CratesIo, dep));
            }
        }
    }
    direct
}

/// Parses Cargo.lock (v2/v3/v4) `[[package]]` entries.
#[must_use]
pub fn parse_cargo_lock(
    rel_path: &str,
    content: &str,
    direct_set: &BTreeSet<String>,
) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut cur_name = String::new();
    let mut cur_ver = String::new();
    let mut cur_has_source = false;
    let mut cur_line: i64 = 1;

    let flush = |name: &mut String,
                 ver: &mut String,
                 has_source: &mut bool,
                 line_no: i64,
                 out: &mut Vec<LockedDependency>| {
        if !name.is_empty() && !ver.is_empty() && *has_source {
            let norm = normalize_package_name(Ecosystem::CratesIo, name);
            out.push(LockedDependency {
                ecosystem: Ecosystem::CratesIo,
                name: name.clone(),
                normalized_name: norm.clone(),
                version: ver.clone(),
                purl: make_purl(Ecosystem::CratesIo, name, ver),
                lockfile_path: rel_path.to_string(),
                lockfile_line: line_no,
                direct: direct_set.contains(&norm),
                license_spdx: String::from("UNKNOWN"),
            });
        }
        name.clear();
        ver.clear();
        *has_source = false;
    };

    for (idx, line) in content.lines().enumerate() {
        let t = line.trim();
        if t == "[[package]]" {
            flush(&mut cur_name, &mut cur_ver, &mut cur_has_source, cur_line, &mut out);
            cur_line = (idx + 1) as i64;
        } else if let Some(rest) = t.strip_prefix("name = ") {
            cur_name = rest.trim_matches('"').to_string();
        } else if let Some(rest) = t.strip_prefix("version = ") {
            cur_ver = rest.trim_matches('"').to_string();
        } else if t.starts_with("source = ") {
            cur_has_source = true;
        }
    }
    flush(&mut cur_name, &mut cur_ver, &mut cur_has_source, cur_line, &mut out);
    out
}

/// Parses npm `package-lock.json` (lockfileVersion 1, 2, and 3) including SPDX license extraction
/// and exact 1-based line numbers for each package block.
#[must_use]
pub fn parse_package_lock_json(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let Ok(doc) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    // 1-pass line index for `"node_modules/..."` and `"pkg": {` keys so Console source viewer jumps cleanly.
    let mut line_by_key: BTreeMap<String, i64> = BTreeMap::new();
    for (idx, line) in content.lines().enumerate() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('"') {
            if let Some(end_q) = rest.find("\":") {
                let k = &rest[..end_q];
                if !k.is_empty() {
                    line_by_key.entry(k.to_string()).or_insert((idx + 1) as i64);
                }
            }
        }
    }

    let mut out: Vec<LockedDependency> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    // Determine direct dependencies from root `packages[""]` if present.
    let mut direct_names: BTreeSet<String> = BTreeSet::new();
    if let Some(root_pkg) = doc.pointer("/packages/").and_then(Value::as_object) {
        for field in ["dependencies", "devDependencies", "optionalDependencies"] {
            if let Some(map) = root_pkg.get(field).and_then(Value::as_object) {
                for k in map.keys() {
                    direct_names.insert(k.clone());
                }
            }
        }
    }

    if let Some(pkgs) = doc.get("packages").and_then(Value::as_object) {
        for (pkg_path, info) in pkgs {
            if pkg_path.is_empty() {
                continue;
            }
            // Skip local workspace symlinks (`"link": true`) so local folders are not misattributed to npm registry packages.
            if info.get("link").and_then(Value::as_bool).unwrap_or(false) {
                continue;
            }
            let Some(ver) = info.get("version").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            if ver.is_empty() {
                continue;
            }
            // Extract package name from path like `node_modules/@scope/name` or nested `.../node_modules/name`.
            let name = info
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| {
                    pkg_path
                        .rsplit("node_modules/")
                        .next()
                        .filter(|s| !s.is_empty() && *s != pkg_path)
                        .map(ToOwned::to_owned)
                });
            let Some(name) = name else {
                continue;
            };
            if !seen.insert((name.clone(), ver.to_string())) {
                continue;
            }
            let license_spdx = info
                .get("license")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("UNKNOWN")
                .to_string();
            let is_top_level = pkg_path.matches("node_modules/").count() == 1
                && (direct_names.is_empty() || direct_names.contains(&name));
            let exact_line = line_by_key
                .get(pkg_path)
                .or_else(|| line_by_key.get(&name))
                .copied()
                .unwrap_or(1);
            out.push(LockedDependency {
                ecosystem: Ecosystem::Npm,
                normalized_name: normalize_package_name(Ecosystem::Npm, &name),
                purl: make_purl(Ecosystem::Npm, &name, ver),
                name,
                version: ver.to_string(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: exact_line,
                direct: is_top_level,
                license_spdx,
            });
        }
    } else if let Some(deps) = doc.get("dependencies").and_then(Value::as_object) {
        // Lockfile v1 fallback.
        for (name, info) in deps {
            let Some(ver) = info.get("version").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            if ver.is_empty() || !seen.insert((name.clone(), ver.to_string())) {
                continue;
            }
            let exact_line = line_by_key.get(name).copied().unwrap_or(1);
            out.push(LockedDependency {
                ecosystem: Ecosystem::Npm,
                normalized_name: normalize_package_name(Ecosystem::Npm, name),
                purl: make_purl(Ecosystem::Npm, name, ver),
                name: name.clone(),
                version: ver.to_string(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: exact_line,
                direct: true,
                license_spdx: String::from("UNKNOWN"),
            });
        }
    }

    out
}

/// Parses `yarn.lock` (v1 classic and Yarn Berry YAML-style blocks).
#[must_use]
pub fn parse_yarn_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cur_name = String::new();
    let mut cur_line: i64 = 1;

    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') && trimmed.ends_with(':') {
            cur_name.clear();
            let first_spec = trimmed
                .trim_end_matches(':')
                .split(',')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            let clean = first_spec
                .split("@npm:")
                .next()
                .unwrap_or(first_spec);
            let pkg = if let Some(stripped) = clean.strip_prefix('@') {
                if let Some(at2) = stripped.find('@') {
                    &clean[..at2 + 1]
                } else {
                    clean
                }
            } else {
                clean.split('@').next().unwrap_or(clean)
            };
            if !pkg.is_empty() && pkg != "__metadata" {
                cur_name = pkg.to_string();
                cur_line = (idx + 1) as i64;
            }
        } else if !cur_name.is_empty()
            && (trimmed.starts_with("version ") || trimmed.starts_with("version:"))
        {
            let ver = trimmed
                .trim_start_matches("version:")
                .trim_start_matches("version ")
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            if !ver.is_empty()
                && ver.chars().next().is_some_and(|c| c.is_ascii_digit())
                && seen.insert((cur_name.clone(), ver.to_string()))
            {
                out.push(LockedDependency {
                    ecosystem: Ecosystem::Npm,
                    normalized_name: normalize_package_name(Ecosystem::Npm, &cur_name),
                    purl: make_purl(Ecosystem::Npm, &cur_name, ver),
                    name: cur_name.clone(),
                    version: ver.to_string(),
                    lockfile_path: rel_path.to_string(),
                    lockfile_line: cur_line,
                    direct: false,
                    license_spdx: String::from("UNKNOWN"),
                });
            }
            cur_name.clear();
        }
    }
    out
}

/// Parses Python `poetry.lock` `[[package]]` entries.
#[must_use]
pub fn parse_poetry_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut cur_name = String::new();
    let mut cur_ver = String::new();
    let mut cur_line: i64 = 1;

    let flush = |name: &mut String, ver: &mut String, line_no: i64, out: &mut Vec<LockedDependency>| {
        if !name.is_empty() && !ver.is_empty() {
            out.push(LockedDependency {
                ecosystem: Ecosystem::PyPi,
                normalized_name: normalize_package_name(Ecosystem::PyPi, name),
                purl: make_purl(Ecosystem::PyPi, name, ver),
                name: name.clone(),
                version: ver.clone(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: line_no,
                direct: false,
                license_spdx: String::from("UNKNOWN"),
            });
        }
        name.clear();
        ver.clear();
    };

    for (idx, line) in content.lines().enumerate() {
        let t = line.trim();
        if t == "[[package]]" {
            flush(&mut cur_name, &mut cur_ver, cur_line, &mut out);
            cur_line = (idx + 1) as i64;
        } else if let Some(rest) = t.strip_prefix("name = ") {
            cur_name = rest.trim_matches('"').to_string();
        } else if let Some(rest) = t.strip_prefix("version = ") {
            cur_ver = rest.trim_matches('"').to_string();
        }
    }
    flush(&mut cur_name, &mut cur_ver, cur_line, &mut out);
    out
}

/// Parses `pnpm-lock.yaml` packages section (`'pkg@1.2.3':` or `/pkg@1.2.3:`).
#[must_use]
pub fn parse_pnpm_lock_yaml(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut in_packages = false;

    for (idx, line) in content.lines().enumerate() {
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_packages = line.trim() == "packages:";
            continue;
        }
        if !in_packages {
            continue;
        }
        // Only direct children of `packages:` (2-space indent).
        if !line.starts_with("  ") || line.starts_with("    ") {
            continue;
        }
        let key = line
            .trim()
            .trim_end_matches(':')
            .trim_matches('\'')
            .trim_matches('"')
            .trim_start_matches('/');
        // Strip peer suffix `(...)`.
        let key_clean = key.split('(').next().unwrap_or(key);
        if let Some(at_pos) = key_clean.rfind('@') {
            if at_pos > 0 {
                let name = key_clean[..at_pos].trim();
                let ver = key_clean[at_pos + 1..].trim();
                if !name.is_empty()
                    && !ver.is_empty()
                    && ver.chars().next().is_some_and(|c| c.is_ascii_digit())
                    && seen.insert((name.to_string(), ver.to_string()))
                {
                    out.push(LockedDependency {
                        ecosystem: Ecosystem::Npm,
                        normalized_name: normalize_package_name(Ecosystem::Npm, name),
                        purl: make_purl(Ecosystem::Npm, name, ver),
                        name: name.to_string(),
                        version: ver.to_string(),
                        lockfile_path: rel_path.to_string(),
                        lockfile_line: (idx + 1) as i64,
                        direct: false,
                        license_spdx: String::from("UNKNOWN"),
                    });
                }
            }
        }
    }
    out
}

/// Parses Python `uv.lock` `[[package]]` entries.
#[must_use]
/// Extracts normalized direct Python dependency names from sibling `pyproject.toml`.
fn extract_direct_python_deps(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let pyproj = dir.join("pyproject.toml");
    let Ok(meta) = fs::symlink_metadata(&pyproj) else {
        return out;
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return out;
    }
    let Ok(raw) = read_text_no_follow(&pyproj, MAX_LOCKFILE_BYTES) else {
        return out;
    };
    let mut in_deps = false;
    for line in raw.lines() {
        let t = line.split('#').next().unwrap_or("").trim();
        if t.starts_with('[') {
            in_deps = t.starts_with("[tool.poetry.dependencies");
            continue;
        }
        if t.starts_with("dependencies") && t.contains('[') {
            in_deps = true;
            if let Some(after) = t.split_once('[').map(|(_, r)| r) {
                for seg in after.split(',') {
                    let s = seg.trim().trim_matches(|c| c == '"' || c == '\'' || c == ']');
                    let pkg = s
                        .split(['=', '<', '>', '~', '!', ';', '[', ' '])
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !pkg.is_empty() {
                        out.insert(normalize_package_name(Ecosystem::PyPi, pkg));
                    }
                }
                if after.contains(']') {
                    in_deps = false;
                }
            }
            continue;
        }
        if in_deps {
            if t.starts_with(']') {
                in_deps = false;
                continue;
            }
            let cleaned = t.trim_matches(|c| c == ',' || c == '"' || c == '\'' || c == ' ');
            let pkg = cleaned
                .split(['=', '<', '>', '~', '!', ';', '[', ' '])
                .next()
                .unwrap_or("")
                .trim();
            if !pkg.is_empty() && pkg != "python" {
                out.insert(normalize_package_name(Ecosystem::PyPi, pkg));
            }
        }
    }
    out
}

/// Parses pinned `==` / `===` Python dependencies declared in `pyproject.toml`.
#[must_use]
pub fn parse_pyproject_toml(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let stripped = line.split('#').next().unwrap_or("").trim();
        if !stripped.contains("==") {
            continue;
        }
        let cleaned = stripped
            .trim_start_matches(['"', '\'', ' '])
            .trim_end_matches([',', '"', '\'', ']', ' ']);
        let no_marker = cleaned.split(';').next().unwrap_or(cleaned).trim();
        let split_pair = no_marker
            .split_once("===")
            .or_else(|| no_marker.split_once("=="));
        if let Some((raw_pkg, raw_ver)) = split_pair {
            let pkg = raw_pkg.split('[').next().unwrap_or(raw_pkg).trim();
            let ver = raw_ver
                .split([',', '"', '\'', ' ', ';'])
                .next()
                .unwrap_or("")
                .trim();
            if !pkg.is_empty()
                && !ver.is_empty()
                && pkg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                && ver.bytes().next().is_some_and(|b| b.is_ascii_digit())
            {
                out.push(LockedDependency {
                    ecosystem: Ecosystem::PyPi,
                    normalized_name: normalize_package_name(Ecosystem::PyPi, pkg),
                    purl: make_purl(Ecosystem::PyPi, pkg, ver),
                    name: pkg.to_string(),
                    version: ver.to_string(),
                    lockfile_path: rel_path.to_string(),
                    lockfile_line: (idx + 1) as i64,
                    direct: true,
                    license_spdx: String::from("UNKNOWN"),
                });
            }
        }
    }
    out
}

#[must_use]
pub fn parse_uv_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    parse_uv_lock_with_direct(rel_path, content, &BTreeSet::new())
}

#[must_use]
pub fn parse_uv_lock_with_direct(
    rel_path: &str,
    content: &str,
    direct_set: &BTreeSet<String>,
) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut cur_name = String::new();
    let mut cur_ver = String::new();
    let mut cur_is_registry = false;
    let mut cur_line: i64 = 1;

    let flush = |name: &mut String,
                 ver: &mut String,
                 is_reg: &mut bool,
                 line_no: i64,
                 out: &mut Vec<LockedDependency>| {
        if !name.is_empty() && !ver.is_empty() && *is_reg {
            let norm = normalize_package_name(Ecosystem::PyPi, name);
            let direct = direct_set.contains(&norm);
            out.push(LockedDependency {
                ecosystem: Ecosystem::PyPi,
                normalized_name: norm,
                purl: make_purl(Ecosystem::PyPi, name, ver),
                name: name.clone(),
                version: ver.clone(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: line_no,
                direct,
                license_spdx: String::from("UNKNOWN"),
            });
        }
        name.clear();
        ver.clear();
        *is_reg = false;
    };

    for (idx, line) in content.lines().enumerate() {
        let t = line.trim();
        if t == "[[package]]" {
            flush(&mut cur_name, &mut cur_ver, &mut cur_is_registry, cur_line, &mut out);
            cur_line = (idx + 1) as i64;
        } else if let Some(rest) = t.strip_prefix("name = ") {
            cur_name = rest.trim_matches('"').to_string();
        } else if let Some(rest) = t.strip_prefix("version = ") {
            cur_ver = rest.trim_matches('"').to_string();
        } else if t.starts_with("source = ") && t.contains("registry") {
            cur_is_registry = true;
        }
    }
    flush(&mut cur_name, &mut cur_ver, &mut cur_is_registry, cur_line, &mut out);
    out
}

/// Parses pinned Python `requirements*.txt` (`package==1.2.3` or `package===1.2.3`).
#[must_use]
pub fn parse_requirements_txt(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let stripped = line.split('#').next().unwrap_or("").trim();
        if stripped.is_empty() || stripped.starts_with('-') {
            continue;
        }
        let no_marker = stripped.split(';').next().unwrap_or(stripped).trim();
        let pair = no_marker
            .split_once("===")
            .or_else(|| no_marker.split_once("=="));
        if let Some((raw_pkg, raw_ver)) = pair {
            let pkg = raw_pkg.split('[').next().unwrap_or(raw_pkg).trim();
            let ver = raw_ver
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches('\\');
            if !pkg.is_empty() && !ver.is_empty() {
                out.push(LockedDependency {
                    ecosystem: Ecosystem::PyPi,
                    normalized_name: normalize_package_name(Ecosystem::PyPi, pkg),
                    purl: make_purl(Ecosystem::PyPi, pkg, ver),
                    name: pkg.to_string(),
                    version: ver.to_string(),
                    lockfile_path: rel_path.to_string(),
                    lockfile_line: (idx + 1) as i64,
                    direct: true,
                    license_spdx: String::from("UNKNOWN"),
                });
            }
        }
    }
    out
}

/// Parses Go `go.mod` `require` directives.
/// Parses Go `go.mod` `require` AND `replace` directives (honoring version overrides to avoid false positives).
#[must_use]
pub fn parse_go_mod(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut replaces: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut in_replace = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("replace (") || trimmed == "replace(" {
            in_replace = true;
            continue;
        }
        if in_replace && trimmed == ")" {
            in_replace = false;
            continue;
        }
        let body = if in_replace {
            trimmed
        } else if let Some(rest) = trimmed.strip_prefix("replace ") {
            rest.trim()
        } else {
            continue;
        };
        let code_part = body.split("//").next().unwrap_or(body).trim();
        if let Some((lhs, rhs)) = code_part.split_once("=>") {
            let old_mod = lhs.split_whitespace().next().unwrap_or("").trim();
            let mut rparts = rhs.split_whitespace();
            if let (Some(new_mod), Some(new_ver)) = (rparts.next(), rparts.next()) {
                if !old_mod.is_empty() && new_ver.starts_with('v') {
                    replaces.insert(old_mod.to_string(), (new_mod.to_string(), new_ver.to_string()));
                }
            }
        }
    }

    let mut out: Vec<LockedDependency> = Vec::new();
    let mut in_require = false;
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("require (") || trimmed == "require(" {
            in_require = true;
            continue;
        }
        if in_require && trimmed == ")" {
            in_require = false;
            continue;
        }
        let body = if in_require {
            trimmed
        } else if let Some(rest) = trimmed.strip_prefix("require ") {
            rest.trim()
        } else {
            continue;
        };
        let indirect = body.contains("// indirect");
        let code_part = body.split("//").next().unwrap_or(body).trim();
        let mut parts = code_part.split_whitespace();
        let (Some(raw_mod), Some(raw_ver)) = (parts.next(), parts.next()) else {
            continue;
        };
        let (eff_mod, eff_ver) = if let Some((rm, rv)) = replaces.get(raw_mod) {
            (rm.as_str(), rv.as_str())
        } else {
            (raw_mod, raw_ver)
        };
        if eff_ver.starts_with('v') {
            out.push(LockedDependency {
                ecosystem: Ecosystem::Go,
                normalized_name: normalize_package_name(Ecosystem::Go, eff_mod),
                purl: make_purl(Ecosystem::Go, eff_mod, eff_ver),
                name: eff_mod.to_string(),
                version: eff_ver.to_string(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: (idx + 1) as i64,
                direct: !indirect,
                license_spdx: String::from("UNKNOWN"),
            });
        }
    }
    out
}

/// Parses PHP `composer.lock` packages (`packages` + `packages-dev`).
#[must_use]
pub fn parse_composer_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let Ok(doc) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (sec, is_direct) in [("packages", true), ("packages-dev", false)] {
        if let Some(arr) = doc.get(sec).and_then(Value::as_array) {
            for p in arr {
                let name = p.get("name").and_then(Value::as_str).unwrap_or("").trim();
                let ver = p
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches('v');
                if name.is_empty() || ver.is_empty() {
                    continue;
                }
                let lic = p
                    .get("license")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .unwrap_or("UNKNOWN")
                    .to_string();
                let norm = normalize_package_name(Ecosystem::Packagist, name);
                out.push(LockedDependency {
                    ecosystem: Ecosystem::Packagist,
                    normalized_name: norm,
                    purl: make_purl(Ecosystem::Packagist, name, ver),
                    name: name.to_string(),
                    version: ver.to_string(),
                    lockfile_path: rel_path.to_string(),
                    lockfile_line: 1,
                    direct: is_direct,
                    license_spdx: lic,
                });
            }
        }
    }
    out
}

/// Parses Ruby `Gemfile.lock` `GEM -> specs:` entries (`    rack (2.2.8)`).
#[must_use]
pub fn parse_gemfile_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out = Vec::new();
    let mut in_specs = false;
    for (idx, line) in content.lines().enumerate() {
        let t = line.trim();
        if t == "specs:" {
            in_specs = true;
            continue;
        }
        if t.is_empty() || (!line.starts_with(' ') && !t.is_empty()) {
            in_specs = false;
            continue;
        }
        if in_specs && line.starts_with("    ") && !line.starts_with("      ") {
            if let Some((name_part, ver_part)) = t.split_once(" (") {
                let name = name_part.trim();
                let ver = ver_part.trim_end_matches(')').trim();
                if !name.is_empty() && !ver.is_empty() && ver.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
                    let norm = normalize_package_name(Ecosystem::RubyGems, name);
                    out.push(LockedDependency {
                        ecosystem: Ecosystem::RubyGems,
                        normalized_name: norm,
                        purl: make_purl(Ecosystem::RubyGems, name, ver),
                        name: name.to_string(),
                        version: ver.to_string(),
                        lockfile_path: rel_path.to_string(),
                        lockfile_line: (idx + 1) as i64,
                        direct: true,
                        license_spdx: String::from("UNKNOWN"),
                    });
                }
            }
        }
    }
    out
}

/// Parses Python `Pipfile.lock` (`default` + `develop` JSON sections).
#[must_use]
pub fn parse_pipfile_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let Ok(doc) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (sec, direct) in [("default", true), ("develop", false)] {
        if let Some(map) = doc.get(sec).and_then(Value::as_object) {
            for (pkg, info) in map {
                let ver = info
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches("==")
                    .trim();
                if !pkg.is_empty() && !ver.is_empty() {
                    let norm = normalize_package_name(Ecosystem::PyPi, pkg);
                    out.push(LockedDependency {
                        ecosystem: Ecosystem::PyPi,
                        normalized_name: norm.clone(),
                        purl: make_purl(Ecosystem::PyPi, &norm, ver),
                        name: pkg.clone(),
                        version: ver.to_string(),
                        lockfile_path: rel_path.to_string(),
                        lockfile_line: 1,
                        direct,
                        license_spdx: String::from("UNKNOWN"),
                    });
                }
            }
        }
    }
    out
}

/// Parses Gradle `build.gradle` / `build.gradle.kts` Maven coordinates (`implementation("group:artifact:version")`).
#[must_use]
pub fn parse_gradle_build(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for (idx, line) in content.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with('*') {
            continue;
        }
        let is_dep_cfg = ["implementation", "api", "compileOnly", "runtimeOnly", "testImplementation"]
            .iter()
            .any(|k| t.contains(k));
        if !is_dep_cfg {
            continue;
        }
        for quote in ['"', '\''] {
            let mut rest = t;
            while let Some(s) = rest.find(quote) {
                let tail = &rest[s + 1..];
                let Some(e) = tail.find(quote) else {
                    break;
                };
                let coord = tail[..e].trim();
                let parts: Vec<&str> = coord.split(':').collect();
                if parts.len() >= 3
                    && !parts[0].is_empty()
                    && !parts[1].is_empty()
                    && !parts[2].is_empty()
                    && !parts[2].contains('$')
                    && parts[2].bytes().next().is_some_and(|b| b.is_ascii_digit())
                {
                    let full_name = format!("{}:{}", parts[0], parts[1]);
                    let ver = parts[2];
                    if seen.insert((full_name.clone(), ver.to_string())) {
                        out.push(LockedDependency {
                            ecosystem: Ecosystem::Maven,
                            normalized_name: normalize_package_name(Ecosystem::Maven, &full_name),
                            purl: format!("pkg:maven/{}/{}@{ver}", parts[0], parts[1]),
                            name: full_name,
                            version: ver.to_string(),
                            lockfile_path: rel_path.to_string(),
                            lockfile_line: (idx + 1) as i64,
                            direct: true,
                            license_spdx: String::from("UNKNOWN"),
                        });
                    }
                }
                rest = &tail[e + 1..];
            }
        }
    }
    out
}

/// Parses Go `go.sum` entries (deduplicated per module+version, skipping `/go.mod` duplicate rows).
#[must_use]
pub fn parse_go_sum(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for (idx, line) in content.lines().enumerate() {
        let mut parts = line.split_whitespace();
        let (Some(mod_path), Some(raw_ver)) = (parts.next(), parts.next()) else {
            continue;
        };
        let ver = raw_ver.strip_suffix("/go.mod").unwrap_or(raw_ver);
        if ver.starts_with('v') && seen.insert((mod_path.to_string(), ver.to_string())) {
            out.push(LockedDependency {
                ecosystem: Ecosystem::Go,
                normalized_name: normalize_package_name(Ecosystem::Go, mod_path),
                purl: make_purl(Ecosystem::Go, mod_path, ver),
                name: mod_path.to_string(),
                version: ver.to_string(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: (idx + 1) as i64,
                direct: false,
                license_spdx: String::from("UNKNOWN"),
            });
        }
    }
    out
}

fn extract_xml_tag<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    Some(block[start..end].trim())
}

/// Parses Maven `pom.xml` `<dependency>` blocks (resolving `${property}` when declared in `<properties>`).
#[must_use]
pub fn parse_pom_xml(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut props: BTreeMap<String, String> = BTreeMap::new();
    if let Some(p_start) = content.find("<properties>") {
        if let Some(p_end) = content[p_start..].find("</properties>") {
            let p_block = &content[p_start + "<properties>".len()..p_start + p_end];
            for line in p_block.lines() {
                let t = line.trim();
                if let (Some(lt), Some(gt)) = (t.find('<'), t.find('>')) {
                    if lt == 0 && gt > 1 && !t.starts_with("</") && !t.starts_with("<!--") {
                        let tag = &t[1..gt];
                        if let Some(val) = extract_xml_tag(t, tag) {
                            props.insert(tag.to_string(), val.to_string());
                        }
                    }
                }
            }
        }
    }

    let mut out: Vec<LockedDependency> = Vec::new();
    let mut search_from = 0_usize;
    while let Some(rel_start) = content[search_from..].find("<dependency>") {
        let abs_start = search_from + rel_start;
        let Some(rel_end) = content[abs_start..].find("</dependency>") else {
            break;
        };
        let block = &content[abs_start..abs_start + rel_end + "</dependency>".len()];
        let line_no = content[..abs_start].bytes().filter(|b| *b == b'\n').count() as i64 + 1;
        search_from = abs_start + rel_end + "</dependency>".len();

        let (Some(gid), Some(aid), Some(raw_ver)) = (
            extract_xml_tag(block, "groupId"),
            extract_xml_tag(block, "artifactId"),
            extract_xml_tag(block, "version"),
        ) else {
            continue;
        };
        let resolved_ver = if raw_ver.starts_with("${") && raw_ver.ends_with('}') {
            let prop_name = &raw_ver[2..raw_ver.len() - 1];
            match props.get(prop_name) {
                Some(v) => v.as_str(),
                None => continue,
            }
        } else {
            raw_ver
        };
        if resolved_ver.contains('$') {
            continue;
        }
        let coord = format!("{gid}:{aid}");
        out.push(LockedDependency {
            ecosystem: Ecosystem::Maven,
            normalized_name: normalize_package_name(Ecosystem::Maven, &coord),
            purl: make_purl(Ecosystem::Maven, &format!("{gid}/{aid}"), resolved_ver),
            name: coord,
            version: resolved_ver.to_string(),
            lockfile_path: rel_path.to_string(),
            lockfile_line: line_no,
            direct: true,
            license_spdx: String::from("UNKNOWN"),
        });
    }
    out
}

fn extract_xml_attr<'a>(line: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let pos = line.find(&needle)? + needle.len();
    let rest = line.get(pos..)?;
    let end = rest.find('"')?;
    Some(rest[..end].trim())
}

/// Parses .NET `*.csproj` `<PackageReference Include="..." Version="..." />` items.
#[must_use]
pub fn parse_csproj(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out: Vec<LockedDependency> = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        if !line.contains("PackageReference") {
            continue;
        }
        let Some(pkg) = extract_xml_attr(line, "Include") else {
            continue;
        };
        let Some(ver) = extract_xml_attr(line, "Version") else {
            continue;
        };
        if !pkg.is_empty() && !ver.is_empty() && !ver.contains('$') {
            out.push(LockedDependency {
                ecosystem: Ecosystem::NuGet,
                normalized_name: normalize_package_name(Ecosystem::NuGet, pkg),
                purl: make_purl(Ecosystem::NuGet, pkg, ver),
                name: pkg.to_string(),
                version: ver.to_string(),
                lockfile_path: rel_path.to_string(),
                lockfile_line: (idx + 1) as i64,
                direct: true,
                license_spdx: String::from("UNKNOWN"),
            });
        }
    }
    out
}

/// Parses NuGet `packages.lock.json`.
#[must_use]
pub fn parse_nuget_packages_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let Ok(doc) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    let mut out: Vec<LockedDependency> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    if let Some(deps_by_tfm) = doc.get("dependencies").and_then(Value::as_object) {
        for tfm_val in deps_by_tfm.values() {
            if let Some(pkgs) = tfm_val.as_object() {
                for (name, info) in pkgs {
                    let Some(ver) = info.get("resolved").and_then(Value::as_str) else {
                        continue;
                    };
                    if !seen.insert((name.clone(), ver.to_string())) {
                        continue;
                    }
                    let direct = info
                        .get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|t| t.eq_ignore_ascii_case("Direct"));
                    out.push(LockedDependency {
                        ecosystem: Ecosystem::NuGet,
                        normalized_name: normalize_package_name(Ecosystem::NuGet, name),
                        purl: make_purl(Ecosystem::NuGet, name, ver),
                        name: name.clone(),
                        version: ver.to_string(),
                        lockfile_path: rel_path.to_string(),
                        lockfile_line: 1,
                        direct,
                        license_spdx: String::from("UNKNOWN"),
                    });
                }
            }
        }
    }
    out
}

/// Parses Dart/Flutter `pubspec.lock` YAML.
#[must_use]
pub fn parse_pubspec_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out = Vec::new();
    let mut in_packages = false;
    let mut cur_name: Option<String> = None;
    let mut cur_line = 1_i64;
    let mut cur_direct = false;

    for (idx, raw) in content.lines().enumerate() {
        let indent = raw.len() - raw.trim_start().len();
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if indent == 0 {
            in_packages = trimmed == "packages:";
            cur_name = None;
            continue;
        }
        if !in_packages {
            continue;
        }
        if indent == 2 && trimmed.ends_with(':') {
            cur_name = Some(trimmed.trim_end_matches(':').trim().to_string());
            cur_line = (idx + 1) as i64;
            cur_direct = false;
        } else if let Some(ref name) = cur_name {
            if let Some(dep_type) = trimmed.strip_prefix("dependency:") {
                cur_direct = dep_type.contains("direct");
            } else if let Some(ver_raw) = trimmed.strip_prefix("version:") {
                let ver = ver_raw.trim().trim_matches(['"', '\'']);
                if !ver.is_empty() {
                    out.push(LockedDependency {
                        ecosystem: Ecosystem::Pub,
                        normalized_name: normalize_package_name(Ecosystem::Pub, name),
                        purl: make_purl(Ecosystem::Pub, name, ver),
                        name: name.clone(),
                        version: ver.to_string(),
                        lockfile_path: rel_path.to_string(),
                        lockfile_line: cur_line,
                        direct: cur_direct,
                        license_spdx: String::from("UNKNOWN"),
                    });
                }
            }
        }
    }
    out
}

/// Parses Elixir `mix.lock` (`"pkg": {:hex, :pkg, "1.2.3", ...}`).
#[must_use]
pub fn parse_mix_lock(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let mut out = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        let t = raw.trim();
        let Some(rest) = t.strip_prefix('"') else {
            continue;
        };
        let Some((name, after_name)) = rest.split_once("\":") else {
            continue;
        };
        if !after_name.contains(":hex") {
            continue;
        }
        // Extract first quoted version string after `:hex, :pkg,`
        let mut quotes = after_name.split('"');
        let _ = quotes.next();
        if let Some(ver) = quotes.next() {
            let clean_ver = ver.trim();
            if !name.is_empty()
                && !clean_ver.is_empty()
                && clean_ver.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                out.push(LockedDependency {
                    ecosystem: Ecosystem::Hex,
                    normalized_name: normalize_package_name(Ecosystem::Hex, name),
                    purl: make_purl(Ecosystem::Hex, name, clean_ver),
                    name: name.to_string(),
                    version: clean_ver.to_string(),
                    lockfile_path: rel_path.to_string(),
                    lockfile_line: (idx + 1) as i64,
                    direct: false,
                    license_spdx: String::from("UNKNOWN"),
                });
            }
        }
    }
    out
}

/// Parses Swift `Package.resolved` (v1 & v2 JSON).
#[must_use]
pub fn parse_swift_package_resolved(rel_path: &str, content: &str) -> Vec<LockedDependency> {
    let Ok(doc) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let pins = doc
        .get("pins")
        .and_then(Value::as_array)
        .or_else(|| doc.pointer("/object/pins").and_then(Value::as_array));
    if let Some(arr) = pins {
        for pin in arr {
            let name = pin
                .get("identity")
                .or_else(|| pin.get("package"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let ver = pin
                .pointer("/state/version")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !name.is_empty() && !ver.is_empty() {
                out.push(LockedDependency {
                    ecosystem: Ecosystem::SwiftURL,
                    normalized_name: normalize_package_name(Ecosystem::SwiftURL, name),
                    purl: make_purl(Ecosystem::SwiftURL, name, ver),
                    name: name.to_string(),
                    version: ver.to_string(),
                    lockfile_path: rel_path.to_string(),
                    lockfile_line: 1,
                    direct: true,
                    license_spdx: String::from("UNKNOWN"),
                });
            }
        }
    }
    out
}

/// Scans `package.json`, `requirements*.txt`, or `pyproject.toml` for unpinned wildcards (`*`, `latest`)
/// and insecure plaintext `http://` / `git+http://` registry URLs (CWE-1357 / Dependency Confusion).
#[must_use]
pub fn scan_manifest_supply_chain_risks(
    rel_path: &str,
    lower_name: &str,
    content: &str,
) -> Vec<SupplyChainRiskFinding> {
    let mut risks = Vec::new();
    if lower_name == "package.json" {
        if let Ok(doc) = serde_json::from_str::<Value>(content) {
            for sec in ["dependencies", "devDependencies", "optionalDependencies"] {
                if let Some(obj) = doc.get(sec).and_then(Value::as_object) {
                    for (pkg, v) in obj {
                        let Some(spec) = v.as_str().map(str::trim) else {
                            continue;
                        };
                        if spec == "*" || spec.eq_ignore_ascii_case("latest") {
                            risks.push(SupplyChainRiskFinding {
                                rule_id: String::from("fdai.sca.unpinned-dependency"),
                                cwe_id: String::from("CWE-1357"),
                                severity: String::from("medium"),
                                package_name: pkg.clone(),
                                lockfile_path: rel_path.to_string(),
                                line: 1,
                                detail: format!("Unpinned wildcard version '{spec}' for npm package '{pkg}'"),
                            });
                        } else if spec.starts_with("http://") || spec.starts_with("git+http://") {
                            risks.push(SupplyChainRiskFinding {
                                rule_id: String::from("fdai.sca.insecure-registry-url"),
                                cwe_id: String::from("CWE-494"),
                                severity: String::from("high"),
                                package_name: pkg.clone(),
                                lockfile_path: rel_path.to_string(),
                                line: 1,
                                detail: format!("Cleartext HTTP dependency source '{spec}' for '{pkg}'"),
                            });
                        }
                    }
                }
            }
        }
    } else if lower_name.ends_with(".txt") || lower_name == "pyproject.toml" {
        for (idx, raw) in content.lines().enumerate() {
            let t = raw.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let low = t.to_ascii_lowercase();
            if low.contains("git+http://") || (low.contains("http://") && (low.contains("--extra-index-url") || low.contains("--index-url") || low.contains('@'))) {
                risks.push(SupplyChainRiskFinding {
                    rule_id: String::from("fdai.sca.insecure-registry-url"),
                    cwe_id: String::from("CWE-494"),
                    severity: String::from("high"),
                    package_name: t.split_whitespace().next().unwrap_or("python-dep").to_string(),
                    lockfile_path: rel_path.to_string(),
                    line: (idx + 1) as i64,
                    detail: format!("Cleartext HTTP package index or source URL: {t}"),
                });
            } else if low.contains("--extra-index-url") {
                risks.push(SupplyChainRiskFinding {
                    rule_id: String::from("fdai.sca.dependency-confusion-extra-index"),
                    cwe_id: String::from("CWE-1357"),
                    severity: String::from("medium"),
                    package_name: String::from("pip-extra-index-url"),
                    lockfile_path: rel_path.to_string(),
                    line: (idx + 1) as i64,
                    detail: String::from("Python --extra-index-url merges public PyPI with private indexes (Dependency Confusion risk)"),
                });
            }
        }
    }
    risks
}

/// Extracts `child_normalized -> [parent_names]` from `Cargo.lock` `dependencies = [...]` blocks.
#[must_use]
pub fn extract_cargo_introduced_by(content: &str) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut cur_parent = String::new();
    let mut in_deps = false;
    for raw in content.lines() {
        let t = raw.trim();
        if t == "[[package]]" {
            cur_parent.clear();
            in_deps = false;
            continue;
        }
        if let Some(rest) = t.strip_prefix("name = ") {
            cur_parent = rest.trim().trim_matches('"').to_string();
        } else if t.starts_with("dependencies = [") {
            in_deps = !t.ends_with(']');
        } else if in_deps {
            if t == "]" {
                in_deps = false;
                continue;
            }
            let dep_tok = t.trim_end_matches(',').trim().trim_matches('"');
            let child = dep_tok.split_whitespace().next().unwrap_or("");
            if !child.is_empty() && !cur_parent.is_empty() {
                let norm = normalize_package_name(Ecosystem::CratesIo, child);
                map.entry(norm).or_default().insert(cur_parent.clone());
            }
        }
    }
    map.into_iter()
        .map(|(k, v)| (k, v.into_iter().take(6).collect()))
        .collect()
}

/// Collects and parses all supported lockfiles under `root` in deterministic sorted BFS order.
#[must_use]
pub fn collect_lockfiles(root: &Path) -> LockfileCollection {
    let mut result = LockfileCollection::default();
    let Ok(root_meta) = fs::symlink_metadata(root) else {
        return result;
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return result;
    }

    let not_in_repo = NotInRepo::of(root);
    let mut queue: VecDeque<PathBuf> = VecDeque::from([root.to_path_buf()]);
    let mut seen_key: BTreeSet<(Ecosystem, String, String, String)> = BTreeSet::new();

    while let Some(dir) = queue.pop_front() {
        if result.lockfiles_parsed.len() >= MAX_LOCKFILES
            || result.dependencies.len() >= MAX_COMPONENTS
        {
            result.truncated = true;
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();

        for path in entries {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                result.skipped_files += 1;
                continue;
            }
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if meta.is_dir() {
                if fname.starts_with('.') || IGNORED_DIRS.contains(&fname.as_str()) || not_in_repo.contains(&path) {
                    continue;
                }
                if queue.len() < 1024 {
                    queue.push_back(path);
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let lower = fname.to_ascii_lowercase();
            let is_req_txt =
                lower.starts_with("requirements") && lower.ends_with(".txt");
            let is_lock = matches!(
                lower.as_str(),
                "cargo.lock"
                    | "package.json"
                    | "package-lock.json"
                    | "pnpm-lock.yaml"
                    | "yarn.lock"
                    | "uv.lock"
                    | "poetry.lock"
                    | "pipfile.lock"
                    | "pyproject.toml"
                    | "composer.lock"
                    | "gemfile.lock"
                    | "pubspec.lock"
                    | "mix.lock"
                    | "package.resolved"
                    | "go.mod"
                    | "go.sum"
                    | "pom.xml"
                    | "build.gradle"
                    | "build.gradle.kts"
                    | "packages.lock.json"
            ) || is_req_txt
                || lower.ends_with(".csproj");
            if !is_lock || not_in_repo.contains(&path) {
                continue;
            }
            if meta.len() > MAX_LOCKFILE_BYTES {
                result.skipped_files += 1;
                continue;
            }
            let Ok(content) = read_text_no_follow(&path, MAX_LOCKFILE_BYTES) else {
                result.skipped_files += 1;
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| fname.clone());

            let parsed = match lower.as_str() {
                "cargo.lock" => {
                    let direct_set = extract_direct_cargo_deps(&dir);
                    for (child, parents) in extract_cargo_introduced_by(&content) {
                        result
                            .introduced_by_map
                            .entry(child)
                            .or_default()
                            .extend(parents);
                    }
                    parse_cargo_lock(&rel, &content, &direct_set)
                }
                "package.json" => {
                    result
                        .supply_chain_risks
                        .extend(scan_manifest_supply_chain_risks(&rel, &lower, &content));
                    Vec::new()
                }
                "package-lock.json" => parse_package_lock_json(&rel, &content),
                "pnpm-lock.yaml" => parse_pnpm_lock_yaml(&rel, &content),
                "yarn.lock" => parse_yarn_lock(&rel, &content),
                "uv.lock" => {
                    let direct_set = extract_direct_python_deps(&dir);
                    parse_uv_lock_with_direct(&rel, &content, &direct_set)
                }
                "poetry.lock" => {
                    let direct_set = extract_direct_python_deps(&dir);
                    let mut deps = parse_poetry_lock(&rel, &content);
                    for d in &mut deps {
                        if direct_set.contains(&d.normalized_name) {
                            d.direct = true;
                        }
                    }
                    deps
                }
                "pyproject.toml" => {
                    result
                        .supply_chain_risks
                        .extend(scan_manifest_supply_chain_risks(&rel, &lower, &content));
                    parse_pyproject_toml(&rel, &content)
                }
                "pipfile.lock" => parse_pipfile_lock(&rel, &content),
                "composer.lock" => parse_composer_lock(&rel, &content),
                "gemfile.lock" => parse_gemfile_lock(&rel, &content),
                "pubspec.lock" => parse_pubspec_lock(&rel, &content),
                "mix.lock" => parse_mix_lock(&rel, &content),
                "package.resolved" => parse_swift_package_resolved(&rel, &content),
                "go.mod" => parse_go_mod(&rel, &content),
                "go.sum" => parse_go_sum(&rel, &content),
                "pom.xml" => parse_pom_xml(&rel, &content),
                "build.gradle" | "build.gradle.kts" => parse_gradle_build(&rel, &content),
                "packages.lock.json" => parse_nuget_packages_lock(&rel, &content),
                _ if is_req_txt => {
                    result
                        .supply_chain_risks
                        .extend(scan_manifest_supply_chain_risks(&rel, &lower, &content));
                    parse_requirements_txt(&rel, &content)
                }
                _ if lower.ends_with(".csproj") => parse_csproj(&rel, &content),
                _ => Vec::new(),
            };

            result.lockfiles_parsed.push(rel);
            for dep in parsed {
                if result.dependencies.len() >= MAX_COMPONENTS {
                    result.truncated = true;
                    break;
                }
                let k = (
                    dep.ecosystem,
                    dep.normalized_name.clone(),
                    dep.version.clone(),
                    dep.lockfile_path.clone(),
                );
                if seen_key.insert(k) {
                    result.dependencies.push(dep);
                }
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_six_ecosystems_lockfiles() {
        let cargo = "[[package]]\nname = \"serde\"\nversion = \"1.0.229\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
        let mut direct = BTreeSet::new();
        direct.insert(String::from("serde"));
        let c = parse_cargo_lock("Cargo.lock", cargo, &direct);
        assert_eq!(c.len(), 1);
        assert!(c[0].direct);
        assert_eq!(c[0].purl, "pkg:cargo/serde@1.0.229");

        let npm = r#"{"lockfileVersion":3,"packages":{"":{"dependencies":{"lodash":"^4.17.20"}},"node_modules/lodash":{"version":"4.17.20","license":"MIT"}}}"#;
        let n = parse_package_lock_json("package-lock.json", npm);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].license_spdx, "MIT");
        assert!(n[0].direct);

        let uv = "[[package]]\nname = \"pillow\"\nversion = \"12.2.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n";
        let u = parse_uv_lock("uv.lock", uv);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].purl, "pkg:pypi/pillow@12.2.0");

        let go = "require (\n\tgolang.org/x/net v0.55.0\n\tgolang.org/x/text v0.38.0 // indirect\n)\n";
        let g = parse_go_mod("go.mod", go);
        assert_eq!(g.len(), 2);
        assert!(g[0].direct);
        assert!(!g[1].direct);

        let pom = "<project><properties><log4j.version>2.14.1</log4j.version></properties><dependencies><dependency><groupId>org.apache.logging.log4j</groupId><artifactId>log4j-core</artifactId><version>${log4j.version}</version></dependency></dependencies></project>";
        let m = parse_pom_xml("pom.xml", pom);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].version, "2.14.1");

        let csproj = "<ItemGroup><PackageReference Include=\"Newtonsoft.Json\" Version=\"13.0.1\" /></ItemGroup>";
        let nu = parse_csproj("App.csproj", csproj);
        assert_eq!(nu.len(), 1);
        assert_eq!(nu[0].normalized_name, "newtonsoft.json");

        let yarn = "\"@babel/core@^7.24.0\":\n  version \"7.24.7\"\nlodash@^4.17.21:\n  version \"4.17.21\"\n";
        let yn = parse_yarn_lock("yarn.lock", yarn);
        assert_eq!(yn.len(), 2);
        assert_eq!(yn[0].name, "@babel/core");
        assert_eq!(yn[0].lockfile_line, 1);

        let poetry = "[[package]]\nname = \"urllib3\"\nversion = \"2.2.2\"\n";
        let pt = parse_poetry_lock("poetry.lock", poetry);
        assert_eq!(pt.len(), 1);
        assert_eq!(pt[0].purl, "pkg:pypi/urllib3@2.2.2");

        let npm_multiline = "{\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"node_modules/vite\": {\n      \"version\": \"8.1.5\",\n      \"license\": \"MIT\"\n    }\n  }\n}\n";
        let nm = parse_package_lock_json("package-lock.json", npm_multiline);
        assert_eq!(nm.len(), 1);
        assert_eq!(nm[0].lockfile_line, 4);
    }
}
