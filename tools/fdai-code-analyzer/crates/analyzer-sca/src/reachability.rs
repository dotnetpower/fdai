// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Code-Graph Reachable SCA Evaluator (`reachability.rs`).
//!
//! Correlates vulnerable lockfile dependencies with actual repository source imports/uses
//! across Rust, Python, TypeScript/JavaScript, Go, Java, and C# to distinguish:
//! - `reachable`: vulnerable package is directly imported/invoked in repository source code (with file:line proof)
//! - `direct_unused`: declared as a direct dependency in manifest, no import observed in scanned source
//! - `transitive_only`: only present as a transitive lockfile dependency, not directly imported in source

use std::collections::{BTreeMap, BTreeSet};

use crate::lockfiles::LockedDependency;
use crate::version::Ecosystem;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeReachabilityStatus {
    Reachable,
    DirectUnused,
    TransitiveOnly,
}

impl CodeReachabilityStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reachable => "reachable",
            Self::DirectUnused => "direct_unused",
            Self::TransitiveOnly => "transitive_only",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReachableSite {
    pub file: String,
    pub line: i64,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct SourceUnitRef<'a> {
    pub file: &'a str,
    pub content: &'a str,
}

/// Pre-indexed repository import/use map keyed by `(Ecosystem, normalized_symbol)`.
#[derive(Clone, Debug, Default)]
pub struct ImportIndex {
    sites: BTreeMap<(Ecosystem, String), Vec<ReachableSite>>,
}

const MAX_SITES_PER_IMPORT: usize = 6;

fn push_site(
    sites: &mut BTreeMap<(Ecosystem, String), Vec<ReachableSite>>,
    eco: Ecosystem,
    sym: String,
    file: &str,
    line: i64,
    snippet: &str,
) {
    if sym.is_empty() {
        return;
    }
    let list = sites.entry((eco, sym)).or_default();
    if list.len() < MAX_SITES_PER_IMPORT && !list.iter().any(|s| s.file == file && s.line == line) {
        list.push(ReachableSite {
            file: file.to_string(),
            line,
            snippet: snippet.trim().chars().take(120).collect(),
        });
    }
}

fn canonical_npm_import(spec: &str) -> Option<String> {
    let s = spec.trim();
    if s.is_empty() || s.starts_with('.') || s.starts_with('/') || s.starts_with("node:") {
        return None;
    }
    if s.starts_with('@') {
        let mut parts = s.split('/');
        let scope = parts.next()?;
        let pkg = parts.next()?;
        Some(format!("{scope}/{pkg}"))
    } else {
        s.split('/').next().map(ToOwned::to_owned)
    }
}

/// Maps well-known PyPI distribution names to their Python top-level import module aliases.
fn pypi_import_aliases(norm_pkg: &str) -> Vec<String> {
    let mut out = vec![norm_pkg.replace('-', "_")];
    match norm_pkg {
        "pillow" => out.push(String::from("pil")),
        "pyyaml" => out.push(String::from("yaml")),
        "beautifulsoup4" => out.push(String::from("bs4")),
        "scikit-learn" => out.push(String::from("sklearn")),
        "python-dateutil" => out.push(String::from("dateutil")),
        "pycryptodome" | "pycryptodomex" => out.push(String::from("crypto")),
        "opencv-python" | "opencv-python-headless" => out.push(String::from("cv2")),
        "pyjwt" => out.push(String::from("jwt")),
        "python-jose" => out.push(String::from("jose")),
        "attrs" => out.push(String::from("attr")),
        "grpcio" => out.push(String::from("grpc")),
        "protobuf" => out.push(String::from("google")),
        "mysqlclient" => out.push(String::from("mysqldb")),
        "psycopg2-binary" => out.push(String::from("psycopg2")),
        "python-ldap" => out.push(String::from("ldap")),
        "python-dotenv" => out.push(String::from("dotenv")),
        "python-multipart" => out.push(String::from("multipart")),
        "pyopenssl" => out.push(String::from("openssl")),
        "python-magic" => out.push(String::from("magic")),
        "dnspython" => out.push(String::from("dns")),
        "paho-mqtt" => out.push(String::from("paho")),
        "ruamel-yaml" => out.push(String::from("ruamel")),
        "msgpack-python" => out.push(String::from("msgpack")),
        "pynacl" => out.push(String::from("nacl")),
        "twisted" => out.push(String::from("twisted")),
        _ => {}
    }
    out
}

/// Builds a deterministic import/use index across all scanned repository source files.
#[must_use]
pub fn build_import_index(sources: &[SourceUnitRef<'_>]) -> ImportIndex {
    let mut sites: BTreeMap<(Ecosystem, String), Vec<ReachableSite>> = BTreeMap::new();

    for src in sources {
        let lower = src.file.to_ascii_lowercase();
        if lower.ends_with(".rs") {
            for (idx, line) in src.content.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                if let Some(rest) = t
                    .strip_prefix("use ")
                    .or_else(|| t.strip_prefix("pub use "))
                    .or_else(|| t.strip_prefix("extern crate "))
                {
                    let root = rest
                        .trim_start_matches("::")
                        .split([':', ';', ' ', '{'])
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !root.is_empty()
                        && !matches!(root, "std" | "core" | "alloc" | "crate" | "self" | "super")
                    {
                        push_site(
                            &mut sites,
                            Ecosystem::CratesIo,
                            root.to_ascii_lowercase().replace('_', "-"),
                            src.file,
                            (idx + 1) as i64,
                            t,
                        );
                    }
                }
            }
        } else if lower.ends_with(".py") {
            for (idx, line) in src.content.lines().enumerate() {
                let t = line.trim();
                if t.starts_with('#') {
                    continue;
                }
                if let Some(rest) = t.strip_prefix("from ") {
                    let mod_root = rest
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .split('.')
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !mod_root.is_empty() && !mod_root.starts_with('.') {
                        push_site(
                            &mut sites,
                            Ecosystem::PyPi,
                            mod_root.to_ascii_lowercase(),
                            src.file,
                            (idx + 1) as i64,
                            t,
                        );
                    }
                } else if let Some(rest) = t.strip_prefix("import ") {
                    for part in rest.split(',') {
                        let mod_root = part
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .split('.')
                            .next()
                            .unwrap_or("")
                            .trim();
                        if !mod_root.is_empty() {
                            push_site(
                                &mut sites,
                                Ecosystem::PyPi,
                                mod_root.to_ascii_lowercase(),
                                src.file,
                                (idx + 1) as i64,
                                t,
                            );
                        }
                    }
                }
                // Dynamic Python `importlib.import_module("pkg.sub")` / `import_module('pkg')`.
                for marker in ["import_module(\"", "import_module('"] {
                    let quote = if marker.ends_with('"') { '"' } else { '\'' };
                    let mut rest = t;
                    while let Some(pos) = rest.find(marker) {
                        let tail = &rest[pos + marker.len()..];
                        if let Some(end) = tail.find(quote) {
                            let mod_root = tail[..end].split('.').next().unwrap_or("").trim();
                            if !mod_root.is_empty() {
                                push_site(
                                    &mut sites,
                                    Ecosystem::PyPi,
                                    mod_root.to_ascii_lowercase(),
                                    src.file,
                                    (idx + 1) as i64,
                                    t,
                                );
                            }
                            rest = &tail[end + 1..];
                        } else {
                            break;
                        }
                    }
                }
            }
        } else if lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx")
            || lower.ends_with(".mjs")
            || lower.ends_with(".cjs")
        {
            for (idx, line) in src.content.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") || t.starts_with('*') {
                    continue;
                }
                // Match ALL occurrences of `from "pkg"`, `require("pkg")`, `import("pkg")` per line
                // (handles minified/bundled single-line JS modules).
                for marker in ["from \"", "from '", "require(\"", "require('", "import(\"", "import('"]
                {
                    let quote = if marker.ends_with('"') { '"' } else { '\'' };
                    let mut rest = t;
                    while let Some(pos) = rest.find(marker) {
                        let tail = &rest[pos + marker.len()..];
                        if let Some(end) = tail.find(quote) {
                            if let Some(pkg) = canonical_npm_import(&tail[..end]) {
                                push_site(
                                    &mut sites,
                                    Ecosystem::Npm,
                                    pkg,
                                    src.file,
                                    (idx + 1) as i64,
                                    t,
                                );
                            }
                            rest = &tail[end + 1..];
                        } else {
                            break;
                        }
                    }
                }
            }
        } else if lower.ends_with(".go") {
            let mut in_import_block = false;
            for (idx, line) in src.content.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                if t.starts_with("import (") || t == "import(" {
                    in_import_block = true;
                    continue;
                }
                if in_import_block && t == ")" {
                    in_import_block = false;
                    continue;
                }
                if in_import_block || t.starts_with("import ") {
                    if let (Some(q1), Some(q2)) = (t.find('"'), t.rfind('"')) {
                        if q2 > q1 + 1 {
                            let imp = &t[q1 + 1..q2];
                            if imp.contains('.') {
                                push_site(
                                    &mut sites,
                                    Ecosystem::Go,
                                    imp.to_string(),
                                    src.file,
                                    (idx + 1) as i64,
                                    t,
                                );
                            }
                        }
                    }
                }
            }
        } else if lower.ends_with(".java") {
            for (idx, line) in src.content.lines().enumerate() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("import ") {
                    let clean = rest
                        .trim_start_matches("static ")
                        .trim_end_matches(';')
                        .trim();
                    if !clean.is_empty() {
                        push_site(
                            &mut sites,
                            Ecosystem::Maven,
                            clean.to_ascii_lowercase(),
                            src.file,
                            (idx + 1) as i64,
                            t,
                        );
                    }
                }
            }
        } else if lower.ends_with(".cs") {
            for (idx, line) in src.content.lines().enumerate() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("using ") {
                    let ns = rest.trim_end_matches(';').trim();
                    if !ns.is_empty() && !ns.starts_with('(') {
                        push_site(
                            &mut sites,
                            Ecosystem::NuGet,
                            ns.to_ascii_lowercase(),
                            src.file,
                            (idx + 1) as i64,
                            t,
                        );
                    }
                }
            }
        }
    }

    ImportIndex { sites }
}

/// Evaluates whether a locked dependency is imported/used in scanned repository source code.
#[must_use]
pub fn evaluate_dependency_reachability(
    dep: &LockedDependency,
    index: &ImportIndex,
) -> (CodeReachabilityStatus, Vec<ReachableSite>) {
    let mut hits: Vec<ReachableSite> = Vec::new();
    let mut seen: BTreeSet<(String, i64)> = BTreeSet::new();

    match dep.ecosystem {
        Ecosystem::CratesIo => {
            if let Some(list) = index
                .sites
                .get(&(Ecosystem::CratesIo, dep.normalized_name.clone()))
            {
                for s in list {
                    if seen.insert((s.file.clone(), s.line)) {
                        hits.push(s.clone());
                    }
                }
            }
        }
        Ecosystem::PyPi => {
            for alias in pypi_import_aliases(&dep.normalized_name) {
                if let Some(list) = index.sites.get(&(Ecosystem::PyPi, alias)) {
                    for s in list {
                        if seen.insert((s.file.clone(), s.line)) {
                            hits.push(s.clone());
                        }
                    }
                }
            }
        }
        Ecosystem::Npm => {
            if let Some(list) = index.sites.get(&(Ecosystem::Npm, dep.name.clone())) {
                for s in list {
                    if seen.insert((s.file.clone(), s.line)) {
                        hits.push(s.clone());
                    }
                }
            }
        }
        Ecosystem::Go => {
            // Go import path can be a subpackage of the Go module (e.g. `golang.org/x/net/http2`).
            for ((eco, imp), list) in &index.sites {
                if *eco == Ecosystem::Go
                    && (imp == &dep.name || imp.starts_with(&format!("{}/", dep.name)))
                {
                    for s in list {
                        if hits.len() < MAX_SITES_PER_IMPORT && seen.insert((s.file.clone(), s.line))
                        {
                            hits.push(s.clone());
                        }
                    }
                }
            }
        }
        Ecosystem::Maven => {
            let group_prefix = dep
                .name
                .split(':')
                .next()
                .unwrap_or(&dep.name)
                .to_ascii_lowercase();
            for ((eco, imp), list) in &index.sites {
                if *eco == Ecosystem::Maven && imp.starts_with(&group_prefix) {
                    for s in list {
                        if hits.len() < MAX_SITES_PER_IMPORT && seen.insert((s.file.clone(), s.line))
                        {
                            hits.push(s.clone());
                        }
                    }
                }
            }
        }
        Ecosystem::NuGet => {
            let ns_prefix = dep.normalized_name.clone();
            for ((eco, imp), list) in &index.sites {
                if *eco == Ecosystem::NuGet
                    && (imp == &ns_prefix || imp.starts_with(&format!("{ns_prefix}.")))
                {
                    for s in list {
                        if hits.len() < MAX_SITES_PER_IMPORT && seen.insert((s.file.clone(), s.line))
                        {
                            hits.push(s.clone());
                        }
                    }
                }
            }
        }
        Ecosystem::Packagist
        | Ecosystem::RubyGems
        | Ecosystem::Pub
        | Ecosystem::Hex
        | Ecosystem::SwiftURL
        | Ecosystem::Alpine
        | Ecosystem::Debian
        | Ecosystem::Ubuntu
        | Ecosystem::RedHat
        | Ecosystem::Suse
        | Ecosystem::AzureLinux
        | Ecosystem::Windows => {
            // Package reachability for PHP/Ruby/OS packages evaluated in dedicated analyzers.
        }
    }

    if !hits.is_empty() {
        (CodeReachabilityStatus::Reachable, hits)
    } else if dep.direct {
        (CodeReachabilityStatus::DirectUnused, Vec::new())
    } else {
        (CodeReachabilityStatus::TransitiveOnly, Vec::new())
    }
}

/// Function-level call-graph reachability proof linking a vulnerable package CVE to an
/// actual invoked vulnerable symbol in application source code (`CodeEdb`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FunctionReachabilityProof {
    pub tier: String,
    pub matched_symbols: Vec<String>,
    pub noise_suppressed: bool,
}

/// Canonical high-risk vulnerable symbol table per package (used when OSV advisory omits
/// `ecosystem_specific.imports` or for offline function-level reachability proofs).
#[must_use]
pub fn known_vulnerable_symbols_for_package(pkg_norm: &str) -> &'static [&'static str] {
    match pkg_norm {
        "pyyaml" | "yaml" => &["yaml.load", "unsafe_load", "full_load"],
        "lodash" => &["merge", "defaultsdeep", "template", "set", "zipobjectdeep"],
        "jackson-databind" => &["enabledefaulttyping", "activateDefaultTyping", "readvalue"],
        "fastjson" => &["parseobject", "parse"],
        "log4j-core" => &["lookup", "error", "info", "warn"],
        "pyjwt" | "jsonwebtoken" => &["decode", "verify"],
        "jinja2" => &["template", "from_string"],
        "pillow" => &["image.open", "load"],
        "urllib3" | "requests" => &["poolmanager", "urlopen", "request", "get", "post"],
        "axios" => &["get", "post", "request"],
        "tar" | "tarfile" => &["extractall", "extract"],
        "lxml" | "xml2js" => &["parse", "fromstring", "parsestring"],
        "express" => &["static", "redirect", "sendfile"],
        "openssl" => &["ssl_ctx", "evp_decrypt", "x509_verify"],
        _ => &[],
    }
}

/// Evaluates function-level reachability by intersecting an advisory's vulnerable symbols
/// against the set of functions/methods actually invoked in `CodeEdb`.
#[must_use]
pub fn evaluate_function_level_reachability(
    dep_norm_name: &str,
    advisory_symbols: &[String],
    invoked_callees: &BTreeSet<String>,
    import_status: CodeReachabilityStatus,
) -> FunctionReachabilityProof {
    if import_status == CodeReachabilityStatus::DirectUnused
        || import_status == CodeReachabilityStatus::TransitiveOnly
    {
        return FunctionReachabilityProof {
            tier: import_status.as_str().to_owned(),
            matched_symbols: Vec::new(),
            noise_suppressed: true,
        };
    }

    let mut targets: Vec<String> = advisory_symbols
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if targets.is_empty() {
        targets.extend(
            known_vulnerable_symbols_for_package(dep_norm_name)
                .iter()
                .map(|s| s.to_ascii_lowercase()),
        );
    }

    let mut matched = Vec::new();
    for callee in invoked_callees {
        let cl = callee.to_ascii_lowercase();
        let short = cl.rsplit(['.', ':']).next().unwrap_or(&cl);
        for t in &targets {
            if (cl == *t
                || cl.ends_with(&format!(".{t}"))
                || short == t.rsplit('.').next().unwrap_or(t))
                && !matched.contains(callee)
            {
                matched.push(callee.clone());
            }
        }
    }

    if !matched.is_empty() {
        FunctionReachabilityProof {
            tier: String::from("function_reachable"),
            matched_symbols: matched,
            noise_suppressed: false,
        }
    } else if !targets.is_empty() {
        FunctionReachabilityProof {
            tier: String::from("import_only_uncalled_symbol"),
            matched_symbols: Vec::new(),
            noise_suppressed: true,
        }
    } else {
        FunctionReachabilityProof {
            tier: String::from("import_reachable"),
            matched_symbols: Vec::new(),
            noise_suppressed: false,
        }
    }
}

/// Transitive call-graph reachability proof from application entrypoints (HTTP routes / `main`)
/// through interprocedural `Call` edges to a vulnerable third-party library symbol.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransitiveCallGraphReachability {
    pub reachable_from_entrypoint: bool,
    pub call_chain: Vec<String>,
    pub hops: usize,
}

/// Runs bounded BFS from `entrypoints` over interprocedural `call_graph` edges (`fn_name -> callees`)
/// to prove whether any vulnerable symbol of `dep_norm_name` is transitively reachable from an entrypoint.
#[must_use]
pub fn evaluate_transitive_callgraph_reachability(
    entrypoints: &[String],
    call_graph: &BTreeMap<String, Vec<String>>,
    dep_norm_name: &str,
    advisory_symbols: &[String],
) -> TransitiveCallGraphReachability {
    let mut targets: Vec<String> = advisory_symbols
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if targets.is_empty() {
        targets.extend(
            known_vulnerable_symbols_for_package(dep_norm_name)
                .iter()
                .map(|s| s.to_ascii_lowercase()),
        );
    }
    if targets.is_empty() || entrypoints.is_empty() {
        return TransitiveCallGraphReachability::default();
    }

    let is_target = |callee: &str| -> bool {
        let cl = callee.to_ascii_lowercase();
        let short = cl.rsplit(['.', ':']).next().unwrap_or(&cl);
        targets.iter().any(|t| {
            cl == *t || cl.ends_with(&format!(".{t}")) || short == t.rsplit('.').next().unwrap_or(t)
        })
    };

    const MAX_BFS_VISITED: usize = 4_096;
    let mut queue: std::collections::VecDeque<Vec<String>> = std::collections::VecDeque::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    for ep in entrypoints {
        if visited.len() < MAX_BFS_VISITED && visited.insert(ep.clone()) {
            queue.push_back(vec![ep.clone()]);
        }
    }

    while let Some(path) = queue.pop_front() {
        if path.len() > 8 || visited.len() >= MAX_BFS_VISITED {
            continue;
        }
        let Some(curr) = path.last() else {
            continue;
        };
        if let Some(callees) = call_graph.get(curr) {
            for callee in callees {
                if is_target(callee) {
                    let mut full = path.clone();
                    full.push(callee.clone());
                    let hops = full.len().saturating_sub(1);
                    return TransitiveCallGraphReachability {
                        reachable_from_entrypoint: true,
                        call_chain: full,
                        hops,
                    };
                }
                if visited.insert(callee.clone()) {
                    let mut next = path.clone();
                    next.push(callee.clone());
                    queue.push_back(next);
                }
            }
        }
    }

    TransitiveCallGraphReachability::default()
}

/// Computes a bounded `[0.0, 100.0]` composite exploitability priority score combining
/// CVSS severity (`0..=10`), EPSS probability (`0..=1`), CISA KEV presence, and
/// Function-Level Call-Graph Reachability tier so P0 triage drops unreachable SCA noise.
#[must_use]
pub fn compute_composite_exploit_risk_score(
    cvss_score: f64,
    epss_prob: f64,
    in_cisa_kev: bool,
    reachability_tier: &str,
) -> f64 {
    let base = (cvss_score.clamp(0.0, 10.0) / 10.0) * 55.0;
    let epss_pts = epss_prob.clamp(0.0, 1.0) * 25.0;
    let kev_pts = if in_cisa_kev { 20.0 } else { 0.0 };
    let reach_mult = match reachability_tier {
        "function_reachable" => 1.0,
        "import_reachable" => 0.75,
        "import_only_uncalled_symbol" => 0.30,
        "direct_unused" => 0.20,
        _ => 0.15,
    };
    (((base + epss_pts + kev_pts) * reach_mult).clamp(0.0, 100.0) * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn function_level_reachability_and_epss_kev_composite_risk_suppress_noise() {
        let mut invoked = BTreeSet::new();
        invoked.insert(String::from("yaml.load"));
        let p_hit = evaluate_function_level_reachability(
            "pyyaml",
            &[],
            &invoked,
            CodeReachabilityStatus::Reachable,
        );
        assert_eq!(p_hit.tier, "function_reachable");
        assert!(!p_hit.noise_suppressed);
        assert_eq!(p_hit.matched_symbols, vec![String::from("yaml.load")]);

        let mut safe_invoked = BTreeSet::new();
        safe_invoked.insert(String::from("yaml.safe_load"));
        let p_miss = evaluate_function_level_reachability(
            "pyyaml",
            &[],
            &safe_invoked,
            CodeReachabilityStatus::Reachable,
        );
        assert_eq!(p_miss.tier, "import_only_uncalled_symbol");
        assert!(p_miss.noise_suppressed);

        let risk_kev_fn = compute_composite_exploit_risk_score(9.8, 0.92, true, "function_reachable");
        let risk_trans = compute_composite_exploit_risk_score(9.8, 0.92, true, "transitive_only");
        assert!(risk_kev_fn >= 95.0);
        assert!(risk_trans < 20.0);

        // Transitive entrypoint -> helper -> yaml.load BFS proof
        let mut cg: BTreeMap<String, Vec<String>> = BTreeMap::new();
        cg.insert(String::from("app::upload_handler"), vec![String::from("cfg::parse_doc")]);
        cg.insert(String::from("cfg::parse_doc"), vec![String::from("yaml.load")]);
        let tr = evaluate_transitive_callgraph_reachability(
            &[String::from("app::upload_handler")],
            &cg,
            "pyyaml",
            &[],
        );
        assert!(tr.reachable_from_entrypoint);
        assert_eq!(tr.hops, 2);
        assert_eq!(tr.call_chain, vec!["app::upload_handler", "cfg::parse_doc", "yaml.load"]);
    }

    #[test]
    fn resolves_python_pillow_to_pil_and_rust_hyphen_crate_imports() {
        let srcs = [
            SourceUnitRef {
                file: "app/img.py",
                content: "from PIL import Image\nimport yaml\n",
            },
            SourceUnitRef {
                file: "src/main.rs",
                content: "use serde_json::Value;\n",
            },
            SourceUnitRef {
                file: "web/index.ts",
                content: "import { merge } from 'lodash';\n",
            },
        ];
        let idx = build_import_index(&srcs);

        let pillow = LockedDependency {
            ecosystem: Ecosystem::PyPi,
            name: "Pillow".into(),
            normalized_name: "pillow".into(),
            version: "12.2.0".into(),
            purl: "pkg:pypi/Pillow@12.2.0".into(),
            lockfile_path: "uv.lock".into(),
            lockfile_line: 10,
            direct: true,
            license_spdx: "UNKNOWN".into(),
        };
        let (st, sites) = evaluate_dependency_reachability(&pillow, &idx);
        assert_eq!(st, CodeReachabilityStatus::Reachable);
        assert_eq!(sites[0].file, "app/img.py");

        let serde_json = LockedDependency {
            ecosystem: Ecosystem::CratesIo,
            name: "serde_json".into(),
            normalized_name: "serde-json".into(),
            version: "1.0.154".into(),
            purl: "pkg:cargo/serde_json@1.0.154".into(),
            lockfile_path: "Cargo.lock".into(),
            lockfile_line: 20,
            direct: true,
            license_spdx: "MIT".into(),
        };
        let (st_rs, _) = evaluate_dependency_reachability(&serde_json, &idx);
        assert_eq!(st_rs, CodeReachabilityStatus::Reachable);

        let unused = LockedDependency {
            ecosystem: Ecosystem::Npm,
            name: "left-pad".into(),
            normalized_name: "left-pad".into(),
            version: "1.3.0".into(),
            purl: "pkg:npm/left-pad@1.3.0".into(),
            lockfile_path: "package-lock.json".into(),
            lockfile_line: 1,
            direct: false,
            license_spdx: "MIT".into(),
        };
        let (st_un, _) = evaluate_dependency_reachability(&unused, &idx);
        assert_eq!(st_un, CodeReachabilityStatus::TransitiveOnly);
    }
}
