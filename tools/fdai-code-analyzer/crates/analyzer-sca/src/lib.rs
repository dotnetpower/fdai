// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust 0-CVE Software Composition Analysis (`analyzer-sca`).
//!
//! Replaces external Trivy FS dependency scanning with:
//! 1. 6-ecosystem lockfile parsers (`Cargo.lock`, `package-lock.json`/`pnpm-lock.yaml`,
//!    `uv.lock`/`requirements*.txt`, `go.mod`/`go.sum`, `pom.xml`, `*.csproj`/`packages.lock.json`)
//! 2. Offline OSV.dev vulnerability database matcher (ZIP + pre-built O(1) index)
//! 3. Code-Graph Reachable SCA correlation (imports/uses -> `reachable` vs `direct_unused` vs `transitive_only`)
//! 4. CycloneDX 1.5 SBOM + SPDX license policy evaluation
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod kev;
pub mod lockfiles;
pub mod osv;
pub mod reachability;
pub mod sbom;
pub mod version;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use analyzer_edb::CoverageLimit;

use crate::kev::{compute_composite_exploitability_score, ThreatIntelCatalog};
use crate::lockfiles::{collect_lockfiles, SupplyChainRiskFinding};
use crate::osv::{load_or_match_offline_db, match_dependency_advisories};
use crate::reachability::{
    build_import_index, evaluate_dependency_reachability, CodeReachabilityStatus, ReachableSite,
    SourceUnitRef,
};
use crate::sbom::{build_sbom_components, SbomComponent};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ScaFinding {
    pub rule_id: String,
    pub advisory_id: String,
    pub aliases: Vec<String>,
    pub cwe_ids: Vec<String>,
    pub ecosystem: String,
    pub package_name: String,
    pub installed_version: String,
    pub fixed_version: Option<String>,
    pub purl: String,
    pub lockfile_path: String,
    pub lockfile_line: i64,
    pub severity: String,
    pub cvss_score: Option<f64>,
    pub summary: String,
    /// The advisory only says that nobody maintains the package. It names no weakness.
    #[serde(default)]
    pub unmaintained: bool,
    pub direct: bool,
    pub code_reachability: CodeReachabilityStatus,
    pub reachable_sites: Vec<ReachableSite>,
    #[serde(default)]
    pub is_kev: bool,
    #[serde(default)]
    pub kev_date_added: Option<String>,
    #[serde(default)]
    pub epss_score: Option<f64>,
    #[serde(default)]
    pub exploitability_score: f64,
    #[serde(default)]
    pub introduced_by: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ScaReport {
    pub engine_version: String,
    pub lockfiles_parsed: Vec<String>,
    pub total_dependencies: usize,
    pub osv_db_loaded: bool,
    pub index_sha256_verified: bool,
    pub osv_ecosystems: Vec<String>,
    pub osv_advisories_scanned: usize,
    pub reachable_findings_count: usize,
    #[serde(default)]
    pub kev_findings_count: usize,
    #[serde(default)]
    pub kev_catalog_loaded: bool,
    pub findings: Vec<ScaFinding>,
    #[serde(default)]
    pub supply_chain_risks: Vec<SupplyChainRiskFinding>,
    #[serde(default)]
    pub license_category_counts: BTreeMap<String, usize>,
    pub sbom_components: Vec<SbomComponent>,
    pub coverage_limits: Vec<CoverageLimit>,
    pub elapsed_ms: u64,
}

/// The severity word of a published vulnerability. It follows the score. That attackers use it is told
/// apart, because it changes how soon to act and not how severe it is.
#[must_use]
pub fn normalize_sca_severity(raw_sev: &str, cvss: Option<f64>) -> String {
    cvss.and_then(osv::severity_of_score).map_or_else(|| raw_sev.trim().to_ascii_lowercase(), String::from)
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

/// Runs full offline SCA + CycloneDX SBOM + Code-Graph Reachable SCA against `repo_root`.
#[must_use]
pub fn run_sca_analysis(
    repo_root: &Path,
    osv_db_dir: Option<&Path>,
    sources: &[SourceUnitRef<'_>],
    forbidden_licenses: &[String],
) -> ScaReport {
    let started = Instant::now();
    let collected = collect_lockfiles(repo_root);
    let import_index = build_import_index(sources);

    let mut coverage_limits: Vec<CoverageLimit> = Vec::new();
    if collected.truncated {
        coverage_limits.push(CoverageLimit {
            code: String::from("sca.lockfiles_truncated"),
            detail: format!(
                "lockfile collection capped at {} dependencies across {} files",
                collected.dependencies.len(),
                collected.lockfiles_parsed.len()
            ),
        });
    }

    let mut osv_db_loaded = false;
    let mut index_sha256_verified = false;
    let mut osv_ecosystems: Vec<String> = Vec::new();
    let mut osv_advisories_scanned = 0_usize;
    let mut adv_map = BTreeMap::new();

    match osv_db_dir {
        Some(dir) if dir.is_dir() => match load_or_match_offline_db(dir, &collected.dependencies) {
            Ok(loaded) => {
                osv_db_loaded = !loaded.ecosystems.is_empty() || loaded.scanned_count > 0;
                index_sha256_verified = loaded.index_sha256_verified;
                osv_ecosystems = loaded.ecosystems;
                osv_advisories_scanned = loaded.scanned_count;
                adv_map = loaded.advisories_by_package;
                for bad_shard in loaded.corrupted_shards {
                    coverage_limits.push(CoverageLimit {
                        code: String::from("sca.osv_shard_corrupted"),
                        detail: format!(
                            "OSV shard integrity/read failure ({bad_shard}); re-run `fdai-code-analyzer update-db`"
                        ),
                    });
                }
                if !osv_db_loaded {
                    coverage_limits.push(CoverageLimit {
                        code: String::from("sca.osv_db_empty"),
                        detail: format!(
                            "no OSV advisories found in {}; run `fdai-code-analyzer update-db`",
                            dir.display()
                        ),
                    });
                }
            }
            Err(err) => {
                coverage_limits.push(CoverageLimit {
                    code: String::from("sca.osv_db_load_failed"),
                    detail: err,
                });
            }
        },
        _ => {
            coverage_limits.push(CoverageLimit {
                code: String::from("sca.osv_db_missing"),
                detail: String::from(
                    "offline OSV DB directory not provided or missing; SBOM generated without CVE matching",
                ),
            });
        }
    }

    // Report honest ecosystem gaps if repository has lockfiles whose ecosystem isn't in loaded OSV DB.
    if osv_db_loaded {
        let present_ecos: BTreeSet<&'static str> = collected
            .dependencies
            .iter()
            .map(|d| d.ecosystem.osv_name())
            .collect();
        let loaded_set: BTreeSet<String> = osv_ecosystems
            .iter()
            .map(|e| e.to_ascii_lowercase())
            .collect();
        for eco in present_ecos {
            if !loaded_set.contains(&eco.to_ascii_lowercase()) {
                coverage_limits.push(CoverageLimit {
                    code: format!("sca.osv_ecosystem_missing.{}", eco.to_ascii_lowercase()),
                    detail: format!(
                        "ecosystem '{eco}' lockfiles present but offline OSV DB has no '{eco}' feed"
                    ),
                });
            }
        }
    }

    let intel = osv_db_dir.map_or_else(
        ThreatIntelCatalog::with_builtin_baseline,
        ThreatIntelCatalog::load_from_dir,
    );

    let mut findings: Vec<ScaFinding> = Vec::new();
    let mut vulns_by_purl: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut reachable_findings_count = 0_usize;
    let mut kev_findings_count = 0_usize;

    for dep in &collected.dependencies {
        let matches = match_dependency_advisories(dep, &adv_map);
        if matches.is_empty() {
            continue;
        }
        let (reach_status, reach_sites) = evaluate_dependency_reachability(dep, &import_index);
        let introduced_by = collected
            .introduced_by_map
            .get(&dep.normalized_name)
            .cloned()
            .unwrap_or_default();
        for m in matches {
            let rule_id = m
                .primary_cve
                .clone()
                .unwrap_or_else(|| m.advisory_id.clone());
            vulns_by_purl
                .entry(dep.purl.clone())
                .or_default()
                .push(rule_id.clone());
            if reach_status == CodeReachabilityStatus::Reachable {
                reachable_findings_count += 1;
            }
            let kev_hit = intel.lookup_kev(&rule_id, &m.aliases);
            let is_kev = kev_hit.is_some();
            if is_kev {
                kev_findings_count += 1;
            }
            let kev_date_added = kev_hit.map(|k| k.date_added.clone());
            let epss_score = intel.lookup_epss(&rule_id, &m.aliases);
            let effective_severity = normalize_sca_severity(&m.severity, m.cvss_score);
            let reach_label = match reach_status {
                CodeReachabilityStatus::Reachable => "imported_and_called",
                CodeReachabilityStatus::DirectUnused => "unused",
                CodeReachabilityStatus::TransitiveOnly => "transitive",
            };
            let exploitability_score = compute_composite_exploitability_score(
                m.cvss_score,
                is_kev,
                epss_score,
                reach_label,
            );
            findings.push(ScaFinding {
                rule_id,
                advisory_id: m.advisory_id,
                aliases: m.aliases,
                cwe_ids: m.cwe_ids,
                ecosystem: dep.ecosystem.display_label().to_string(),
                package_name: dep.name.clone(),
                installed_version: dep.version.clone(),
                fixed_version: m.fixed_version,
                purl: dep.purl.clone(),
                lockfile_path: dep.lockfile_path.clone(),
                lockfile_line: dep.lockfile_line,
                severity: effective_severity,
                cvss_score: m.cvss_score,
                summary: m.summary,
                unmaintained: m.unmaintained,
                direct: dep.direct,
                code_reachability: reach_status,
                reachable_sites: reach_sites.clone(),
                is_kev,
                kev_date_added,
                epss_score,
                exploitability_score,
                introduced_by: introduced_by.clone(),
            });
        }
    }

    // Deterministic priority sort: CISA KEV first, then reachable, then exploitability score, then severity.
    findings.sort_by(|a, b| {
        let ka = u8::from(!a.is_kev);
        let kb = u8::from(!b.is_kev);
        let ra = u8::from(a.code_reachability != CodeReachabilityStatus::Reachable);
        let rb = u8::from(b.code_reachability != CodeReachabilityStatus::Reachable);
        ka.cmp(&kb)
            .then_with(|| ra.cmp(&rb))
            .then_with(|| {
                b.exploitability_score
                    .total_cmp(&a.exploitability_score)
            })
            .then_with(|| severity_rank(&a.severity).cmp(&severity_rank(&b.severity)))
            .then_with(|| a.lockfile_path.cmp(&b.lockfile_path))
            .then_with(|| a.package_name.cmp(&b.package_name))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    let sbom_components = build_sbom_components(
        &collected.dependencies,
        &vulns_by_purl,
        forbidden_licenses,
    );
    let mut license_category_counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in &sbom_components {
        *license_category_counts
            .entry(c.license_category.clone())
            .or_insert(0) += 1;
    }

    ScaReport {
        engine_version: format!("fdai-sca/{}", env!("CARGO_PKG_VERSION")),
        lockfiles_parsed: collected.lockfiles_parsed,
        total_dependencies: collected.dependencies.len(),
        osv_db_loaded,
        index_sha256_verified,
        osv_ecosystems,
        osv_advisories_scanned,
        reachable_findings_count,
        kev_findings_count,
        kev_catalog_loaded: intel.kev_source_loaded,
        findings,
        supply_chain_risks: collected.supply_chain_risks,
        license_category_counts,
        sbom_components,
        coverage_limits,
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn end_to_end_offline_sca_detects_reachable_cve_and_builds_sbom() {
        let tmp = std::env::temp_dir().join(format!(
            "fdai_sca_e2e_{}",
            std::process::id()
        ));
        let db_dir = tmp.join("osv");
        let repo_dir = tmp.join("repo");
        let _ = fs::remove_dir_all(&tmp);
        assert!(fs::create_dir_all(&db_dir).is_ok());
        assert!(fs::create_dir_all(&repo_dir).is_ok());

        let adv = r#"{
          "id": "GHSA-demo-0001",
          "aliases": ["CVE-2026-12345"],
          "summary": "Demo Pillow heap overflow",
          "database_specific": {"severity": "CRITICAL", "cwe_ids": ["CWE-122"]},
          "affected": [{
            "package": {"ecosystem": "PyPI", "name": "pillow"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "12.0.0"}, {"fixed": "12.2.1"}]}]
          }]
        }"#;
        assert!(fs::write(db_dir.join("GHSA-demo-0001.json"), adv).is_ok());
        assert!(fs::write(repo_dir.join("requirements.txt"), "pillow==12.2.0\nrequests==2.32.3\n").is_ok());

        let srcs = [SourceUnitRef {
            file: "app/render.py",
            content: "from PIL import Image\n",
        }];
        let rep = run_sca_analysis(&repo_dir, Some(&db_dir), &srcs, &[String::from("AGPL-3.0")]);
        assert!(rep.osv_db_loaded);
        assert_eq!(rep.total_dependencies, 2);
        assert_eq!(rep.findings.len(), 1);
        assert_eq!(rep.reachable_findings_count, 1);
        assert_eq!(rep.findings[0].rule_id, "CVE-2026-12345");
        assert_eq!(rep.findings[0].code_reachability, CodeReachabilityStatus::Reachable);
        assert_eq!(rep.findings[0].fixed_version.as_deref(), Some("12.2.1"));
        assert_eq!(rep.sbom_components.len(), 2);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wave8_kev_epss_spdx_new_ecosystems_and_supply_chain_risks() {
        let tmp = std::env::temp_dir().join(format!(
            "fdai_sca_w8_{}",
            std::process::id()
        ));
        let db_dir = tmp.join("osv");
        let repo_dir = tmp.join("repo");
        let _ = fs::remove_dir_all(&tmp);
        assert!(fs::create_dir_all(&db_dir).is_ok());
        assert!(fs::create_dir_all(&repo_dir).is_ok());

        // Known to be exploited, without a score: is_kev tells it, and the rating stays.
        let adv = r#"{
          "id": "GHSA-w8-0001",
          "aliases": ["CVE-2023-44487"],
          "summary": "HTTP/2 Rapid Reset",
          "database_specific": {"severity": "HIGH", "cwe_ids": ["CWE-400"]},
          "affected": [{
            "package": {"ecosystem": "crates.io", "name": "h2"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0.1.0"}, {"fixed": "0.3.24"}]}]
          }]
        }"#;
        assert!(fs::write(db_dir.join("GHSA-w8-0001.json"), adv).is_ok());
        assert!(fs::write(db_dir.join("epss-scores.json"), r#"{"CVE-2023-44487": 0.96}"#).is_ok());

        assert!(fs::write(
            repo_dir.join("Cargo.lock"),
            "[[package]]\nname = \"hyper\"\nversion = \"0.14.28\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\ndependencies = [\n \"h2 0.3.20\",\n]\n[[package]]\nname = \"h2\"\nversion = \"0.3.20\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        ).is_ok());
        assert!(fs::write(
            repo_dir.join("pubspec.lock"),
            "packages:\n  http:\n    dependency: \"direct main\"\n    version: \"1.2.1\"\n",
        ).is_ok());
        assert!(fs::write(
            repo_dir.join("mix.lock"),
            "%{\n  \"phoenix\": {:hex, :phoenix, \"1.7.14\", \"abc\", [:mix], [], \"hexpm\", \"def\"},\n}\n",
        ).is_ok());
        assert!(fs::write(
            repo_dir.join("Package.resolved"),
            r#"{"pins":[{"identity":"swift-nio","state":{"version":"2.65.0"}}]}"#,
        ).is_ok());
        assert!(fs::write(
            repo_dir.join("package.json"),
            r#"{"dependencies":{"bad-wild":"*","plain-http":"http://evil.example/pkg.tgz"}}"#,
        ).is_ok());

        let rep = run_sca_analysis(&repo_dir, Some(&db_dir), &[], &[]);
        assert_eq!(rep.kev_findings_count, 1);
        assert_eq!(rep.findings.len(), 1);
        let f = &rep.findings[0];
        assert!(f.is_kev);
        assert_eq!(f.severity, "high");
        assert_eq!(normalize_sca_severity("medium", Some(7.8)), "high");
        assert_eq!(normalize_sca_severity("HIGH", Some(9.8)), "critical");
        assert_eq!(f.epss_score, Some(0.96));
        assert!(f.introduced_by.iter().any(|p| p == "hyper"));
        assert!(rep.sbom_components.iter().any(|c| c.ecosystem == "pub" && c.name == "http"));
        assert!(rep.sbom_components.iter().any(|c| c.ecosystem == "hex" && c.name == "phoenix"));
        assert!(rep.sbom_components.iter().any(|c| c.ecosystem == "swift" && c.name == "swift-nio"));
        assert!(rep.supply_chain_risks.iter().any(|r| r.rule_id == "fdai.sca.unpinned-dependency"));
        assert!(rep.supply_chain_risks.iter().any(|r| r.rule_id == "fdai.sca.insecure-registry-url"));

        let spdx = sbom::to_spdx_2_3("w8-demo", &rep.sbom_components);
        let spdx_check = sbom::validate_spdx_2_3_compliance(&spdx);
        assert_eq!(spdx_check.get("spdx_2_3_compliant").and_then(|v| v.as_bool()), Some(true));

        let _ = fs::remove_dir_all(&tmp);
    }
}
