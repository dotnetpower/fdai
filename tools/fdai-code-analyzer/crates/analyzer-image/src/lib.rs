// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust 0-CVE Deep Container Image Security Analyzer (`analyzer-image`).
//!
//! Surpasses Azure Container Registry (Defender for Containers) across 7 orthogonal pillars:
//! 1. Multi-source OCI/Docker/ACR streaming loader + multi-arch OCI Index full traversal
//! 2. Deleted-Layer Ghost Secret & Config/History/Hardening Forensics
//! 3. 3-Tier Package & Static ELF64 Binary Dissection (Alpine/Debian/Ubuntu + App + Go/Rust ELF)
//! 4. Binary & Entrypoint Reachable Image SCA (`DT_NEEDED` -> `.so` -> OS pkg ownership graph)
//! 5. Layer Blame & Base-Image Fix Group consolidation
//! 6. Supply-Chain Provenance, OCI Signature & Attached SBOM Drift Cross-Verification
//! 7. Zero-CVE offline SHA-256 verified OSV shard matching + ACR gap corroboration.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod blame;
pub mod contents;
pub mod extractors;
pub mod feed;
pub mod forensics;
pub mod listing;
pub mod loader;
pub mod programs;
pub mod provenance;
pub mod reachability;
mod rpmdb;
pub mod source;
mod unpack;
mod zip;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use analyzer_edb::CoverageLimit;
use analyzer_sca::kev::{compute_composite_exploitability_score, ThreatIntelCatalog};
use analyzer_sca::osv::{listed_names, load_or_match_offline_db_with_releases, is_kernel_package, match_dependency_advisories_with_release, named_vulnerabilities, package_is_listed, windows_list};
use analyzer_sca::osv::rpm_lists::{is_rpm_family, is_rpm_kernel, release_of};
use analyzer_sca::sbom::{build_sbom_components, SbomComponent};
use analyzer_sca::version::{normalize_package_name, Ecosystem};
use serde_json::{json, Value};

use crate::blame::{build_base_image_fix_groups, is_base_image_layer, BaseImageFixGroup, ImageVulnFinding};
use crate::contents::{ImageContents, KnownLayer, KnownPackage, KnownSystem, CONTENTS_VERSION};
use crate::extractors::{extract_image_inventory, DistroInfo};
use crate::forensics::{audit_image_forensics, ImageForensicFinding, LibraryNameMatch};
use crate::loader::{load_container_image, LoadedImageBundle, LoadedImageManifest};
use crate::provenance::{
    compare_with_acr_assessments, verify_provenance_and_sbom_drift, AcrGapComparison,
    ProvenanceVerificationReport,
};
use crate::reachability::{
    build_image_reachability_index, evaluate_image_package_reachability,
};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ImageHardeningSummary {
    pub binaries_audited: usize,
    pub nx_enabled: usize,
    pub pie_enabled: usize,
    pub full_relro: usize,
    pub partial_relro: usize,
    pub no_relro: usize,
    pub stack_canary: usize,
    pub rpath_risks: usize,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LayerWasteSummary {
    pub total_layer_bytes: u64,
    pub duplicate_overwrite_bytes: u64,
    pub whiteout_deleted_bytes: u64,
    pub wasted_bytes: u64,
    pub waste_ratio_pct: f64,
    pub top_wasted_paths: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ImageDiffReport {
    pub base_target: String,
    pub head_target: String,
    pub added_cves: Vec<String>,
    pub fixed_cves: Vec<String>,
    pub added_packages: Vec<String>,
    pub removed_packages: Vec<String>,
    pub added_forensic_rules: Vec<String>,
    pub fixed_forensic_rules: Vec<String>,
    pub wasted_bytes_delta: i64,
    pub hardening_regressed: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ImageScanReport {
    pub engine_version: String,
    pub source_kind: String,
    pub target: String,
    pub platforms_scanned: Vec<String>,
    pub distros: Vec<DistroInfo>,
    pub total_layers_scanned: usize,
    #[serde(default)]
    pub shared_layer_digests_deduped: usize,
    pub total_packages: usize,
    pub elf_binaries_analyzed: usize,
    pub osv_db_loaded: bool,
    pub index_sha256_verified: bool,
    pub entrypoint_reachable_vulns: usize,
    pub code_reachable_vulns: usize,
    pub installed_unused_vulns: usize,
    #[serde(default)]
    pub kev_vulns_count: usize,
    pub ghost_secrets_count: usize,
    #[serde(default)]
    pub hardening_summary: ImageHardeningSummary,
    #[serde(default)]
    pub layer_waste: LayerWasteSummary,
    pub vulnerabilities: Vec<ImageVulnFinding>,
    pub forensic_findings: Vec<ImageForensicFinding>,
    /// Lines of public libraries that only name a password or show a sample. They are counted, not reported.
    #[serde(default)]
    pub library_name_matches: Vec<LibraryNameMatch>,
    pub base_image_fix_groups: Vec<BaseImageFixGroup>,
    pub provenance: Vec<ProvenanceVerificationReport>,
    pub acr_gap: AcrGapComparison,
    pub sbom_components: Vec<SbomComponent>,
    pub coverage_limits: Vec<CoverageLimit>,
    pub elapsed_ms: u64,
}

fn compute_layer_waste_for_manifest(manifest: &LoadedImageManifest, acc: &mut LayerWasteSummary) {
    let mut live_sizes: BTreeMap<String, u64> = BTreeMap::new();
    let mut waste_by_path: BTreeMap<String, u64> = BTreeMap::new();
    for layer in &manifest.layers {
        for wh in &layer.whiteouts {
            let trimmed = wh.trim_start_matches('/');
            if let Some(prev) = live_sizes.remove(trimmed) {
                acc.whiteout_deleted_bytes = acc.whiteout_deleted_bytes.saturating_add(prev);
                *waste_by_path.entry(trimmed.to_string()).or_insert(0) += prev;
            }
        }
        for opq in &layer.opaque_dirs {
            let prefix = if opq.is_empty() {
                String::new()
            } else {
                format!("{}/", opq.trim_matches('/'))
            };
            let removed: Vec<(String, u64)> = live_sizes
                .iter()
                .filter(|(p, _)| prefix.is_empty() || p.starts_with(&prefix))
                .map(|(p, &sz)| (p.clone(), sz))
                .collect();
            for (p, sz) in removed {
                live_sizes.remove(&p);
                acc.whiteout_deleted_bytes = acc.whiteout_deleted_bytes.saturating_add(sz);
                *waste_by_path.entry(p).or_insert(0) += sz;
            }
        }
        for entry in &layer.entries {
            let sz = entry.size as u64;
            acc.total_layer_bytes = acc.total_layer_bytes.saturating_add(sz);
            if let Some(prev) = live_sizes.insert(entry.path.clone(), sz) {
                acc.duplicate_overwrite_bytes = acc.duplicate_overwrite_bytes.saturating_add(prev);
                *waste_by_path.entry(entry.path.clone()).or_insert(0) += prev;
            }
        }
    }
    acc.wasted_bytes = acc
        .duplicate_overwrite_bytes
        .saturating_add(acc.whiteout_deleted_bytes);
    acc.waste_ratio_pct = if acc.total_layer_bytes > 0 {
        ((acc.wasted_bytes as f64) * 1000.0 / (acc.total_layer_bytes as f64)).round() / 10.0
    } else {
        0.0
    };
    let mut ranked: Vec<(u64, String)> = waste_by_path
        .into_iter()
        .filter(|(_, sz)| *sz > 0)
        .map(|(p, sz)| (sz, p))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (sz, p) in ranked.into_iter().take(5) {
        acc.top_wasted_paths.push(format!("{p} ({sz}B)"));
    }
}

/// Compares a baseline `ImageScanReport` against a newer candidate `ImageScanReport`
/// to quantify CVE drift, package additions/removals, hardening regressions, and layer bloat delta.
#[must_use]
pub fn compare_image_reports(base: &ImageScanReport, head: &ImageScanReport) -> ImageDiffReport {
    let base_cves: BTreeSet<String> = base
        .vulnerabilities
        .iter()
        .map(|v| format!("{}@{}", v.rule_id, v.package_name))
        .collect();
    let head_cves: BTreeSet<String> = head
        .vulnerabilities
        .iter()
        .map(|v| format!("{}@{}", v.rule_id, v.package_name))
        .collect();

    let base_pkgs: BTreeSet<String> = base
        .sbom_components
        .iter()
        .map(|c| format!("{}@{}", c.name, c.version))
        .collect();
    let head_pkgs: BTreeSet<String> = head
        .sbom_components
        .iter()
        .map(|c| format!("{}@{}", c.name, c.version))
        .collect();

    let base_for: BTreeSet<String> = base
        .forensic_findings
        .iter()
        .map(|f| format!("{}:{}", f.rule_id, f.path))
        .collect();
    let head_for: BTreeSet<String> = head
        .forensic_findings
        .iter()
        .map(|f| format!("{}:{}", f.rule_id, f.path))
        .collect();

    let hardening_regressed = head.hardening_summary.no_relro > base.hardening_summary.no_relro
        || head.hardening_summary.rpath_risks > base.hardening_summary.rpath_risks
        || head.ghost_secrets_count > base.ghost_secrets_count;

    ImageDiffReport {
        base_target: base.target.clone(),
        head_target: head.target.clone(),
        added_cves: head_cves.difference(&base_cves).cloned().collect(),
        fixed_cves: base_cves.difference(&head_cves).cloned().collect(),
        added_packages: head_pkgs.difference(&base_pkgs).cloned().collect(),
        removed_packages: base_pkgs.difference(&head_pkgs).cloned().collect(),
        added_forensic_rules: head_for.difference(&base_for).cloned().collect(),
        fixed_forensic_rules: base_for.difference(&head_for).cloned().collect(),
        wasted_bytes_delta: (head.layer_waste.wasted_bytes as i64)
            .saturating_sub(base.layer_waste.wasted_bytes as i64),
        hardening_regressed,
    }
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

/// Labels that name where an image comes from.
const SOURCE_LABELS: [&str; 6] = [
    "org.opencontainers.image.source",
    "org.opencontainers.image.revision",
    "org.opencontainers.image.version",
    "org.opencontainers.image.url",
    "org.label-schema.vcs-url",
    "org.label-schema.vcs-ref",
];

/// Lists what the images hold. This runs in the isolated reader and needs nothing but the content.
#[must_use]
pub fn read_contents(bundle: LoadedImageBundle) -> ImageContents {
    let mut coverage_limits = bundle.coverage_limits;
    let mut systems: Vec<KnownSystem> = Vec::new();
    let mut total_layers_scanned = 0_usize;
    let mut shared_layer_digests_deduped = 0_usize;
    let mut seen_layer_digests: BTreeSet<String> = BTreeSet::new();
    let mut elf_binaries_analyzed = 0_usize;
    let mut forensic_findings: Vec<ImageForensicFinding> = Vec::new();
    let mut library_name_matches: Vec<LibraryNameMatch> = Vec::new();
    let mut provenance_reports: Vec<ProvenanceVerificationReport> = Vec::new();
    let mut hardening_summary = ImageHardeningSummary::default();
    let mut layer_waste = LayerWasteSummary::default();

    for manifest in &bundle.manifests {
        total_layers_scanned += manifest.layers.len();
        for layer in &manifest.layers {
            if !layer.digest.is_empty() && !seen_layer_digests.insert(layer.digest.clone()) {
                shared_layer_digests_deduped += 1;
            }
        }
        compute_layer_waste_for_manifest(manifest, &mut layer_waste);

        let inv = extract_image_inventory(manifest);
        elf_binaries_analyzed += inv.elf_binaries.len();
        for reason in inv.unread_programs.iter().take(200) {
            coverage_limits.push(CoverageLimit { code: String::from("image.program_unread"), detail: reason.clone() });
        }
        if let Some(reason) = &inv.unread_packages {
            coverage_limits.push(CoverageLimit {
                code: String::from("image.os_packages_unread"),
                detail: format!("packages of the distribution were not checked on {}: {reason}", manifest.platform),
            });
        }

        let (found, left_out) = audit_image_forensics(manifest);
        forensic_findings.extend(found);
        library_name_matches.extend(left_out);
        // ELF64 binary hardening checks: NX, PIE, Full/Partial/No RELRO, Stack Canary, RPATH
        for elf in &inv.elf_binaries {
            hardening_summary.binaries_audited += 1;
            if !elf.has_executable_stack {
                hardening_summary.nx_enabled += 1;
            }
            if elf.is_pie {
                hardening_summary.pie_enabled += 1;
            }
            if elf.has_full_relro {
                hardening_summary.full_relro += 1;
            } else if elf.has_relro {
                hardening_summary.partial_relro += 1;
            } else {
                hardening_summary.no_relro += 1;
            }
            if elf.has_stack_canary {
                hardening_summary.stack_canary += 1;
            }
            if !elf.rpaths.is_empty() {
                hardening_summary.rpath_risks += 1;
            }
            if elf.has_executable_stack {
                forensic_findings.push(ImageForensicFinding {
                    rule_id: String::from("fdai.image.elf-no-nx-stack"),
                    cwe_id: String::from("CWE-119"),
                    severity: String::from("medium"),
                    category: String::from("image_hardening"),
                    platform: manifest.platform.clone(),
                    layer_index: Some(elf.layer_index),
                    layer_digest: manifest.digest.clone(),
                    layer_created_by: String::from("elf-pt-gnu-stack"),
                    path: elf.path.clone(),
                    line: 1,
                    ghost_deleted: false,
                    masked_preview: String::from("PT_GNU_STACK=RWE (NX disabled)"),
                    title: format!("ELF 바이너리에 실행 가능 스택(NX 미적용) 탐지 ({})", elf.path),
                    remediation: String::from("링커 플래그 `-Wl,-z,noexecstack` 및 `-Wl,-z,relro,-z,now`로 재컴파일하세요."),
                });
            }
            let is_shared_lib = elf.path.ends_with(".so") || elf.path.contains(".so.");
            if !elf.is_pie && !is_shared_lib {
                forensic_findings.push(ImageForensicFinding {
                    rule_id: String::from("fdai.image.elf-no-pie"),
                    cwe_id: String::from("CWE-119"),
                    severity: String::from("low"),
                    category: String::from("image_hardening"),
                    platform: manifest.platform.clone(),
                    layer_index: Some(elf.layer_index),
                    layer_digest: manifest.digest.clone(),
                    layer_created_by: String::from("elf-et-exec"),
                    path: elf.path.clone(),
                    line: 1,
                    ghost_deleted: false,
                    masked_preview: String::from("e_type=ET_EXEC (non-PIE)"),
                    title: format!("비-PIE 고정 주소 실행 바이너리(ASLR 약화) 탐지 ({})", elf.path),
                    remediation: String::from("`-fPIE -pie` 컴파일·링커 옵션으로 PIE를 활성화하세요."),
                });
            }
            if !elf.has_relro && !is_shared_lib {
                forensic_findings.push(ImageForensicFinding {
                    rule_id: String::from("fdai.image.elf-no-relro"),
                    cwe_id: String::from("CWE-693"),
                    severity: String::from("low"),
                    category: String::from("image_hardening"),
                    platform: manifest.platform.clone(),
                    layer_index: Some(elf.layer_index),
                    layer_digest: manifest.digest.clone(),
                    layer_created_by: String::from("elf-relro"),
                    path: elf.path.clone(),
                    line: 1,
                    ghost_deleted: false,
                    masked_preview: String::from("PT_GNU_RELRO missing"),
                    title: format!("RELRO 보호가 없는 실행 바이너리 탐지 ({})", elf.path),
                    remediation: String::from("`-Wl,-z,relro,-z,now` 링커 옵션으로 Full RELRO를 적용하세요."),
                });
            }
        }
        let prov = verify_provenance_and_sbom_drift(manifest, &inv);
        forensic_findings.extend(prov.findings.clone());
        provenance_reports.push(prov);

        let reach_idx = build_image_reachability_index(manifest, &inv);
        let packages = inv.packages.iter().map(|pkg| {
            let (used, proof) = evaluate_image_package_reachability(pkg, &reach_idx);
            let class_roots = inv.class_roots.get(&pkg.dep.name).cloned().unwrap_or_default();
            KnownPackage {
                ecosystem: pkg.dep.ecosystem,
                name: pkg.dep.name.clone(),
                version: pkg.dep.version.clone(),
                path: pkg.dep.lockfile_path.clone(),
                license: pkg.dep.license_spdx.clone(),
                purl: pkg.dep.purl.clone(),
                tier: pkg.source_tier.clone(),
                source: pkg.source.clone(),
                layer: pkg.layer_index,
                direct: pkg.dep.direct,
                used: used.as_str().to_owned(),
                proof,
                class_roots,
            }
        });
        let layers = manifest.layers.iter().enumerate().map(|(index, layer)| KnownLayer {
            digest: layer.digest.clone(),
            created_by: crate::forensics::sanitize_created_by(&layer.created_by),
            base: is_base_image_layer(index, manifest),
        });
        let labels = SOURCE_LABELS.iter().filter_map(|key| Some(((*key).to_owned(), manifest.config.labels.get(*key)?.clone())));
        let labels = labels.chain(source::built_from(&manifest.referrers)).chain(source::revisions(&inv.merged_files));
        systems.push(KnownSystem {
            platform: manifest.platform.clone(),
            digest: manifest.digest.clone(),
            packages: packages.collect(),
            layers: layers.collect(),
            source_labels: labels.collect(),
            services: Vec::new(),
            distro: inv.distro,
        });
    }

    // The same file on several platforms counts once.
    library_name_matches.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.line.cmp(&b.line)));
    library_name_matches.dedup();
    ImageContents {
        schema_version: CONTENTS_VERSION,
        source_kind: bundle.source_kind,
        target: bundle.target,
        digest: bundle.digest,
        systems,
        total_layers: total_layers_scanned,
        shared_layers: shared_layer_digests_deduped,
        programs: elf_binaries_analyzed,
        hardening: hardening_summary,
        layer_waste,
        findings: forensic_findings,
        library_name_matches,
        provenance: provenance_reports,
        coverage_limits,
    }
}

/// Analyzes an already-loaded `LoadedImageBundle` inside this process.
#[must_use]
pub fn analyze_loaded_image_bundle(
    bundle: LoadedImageBundle,
    osv_db_dir: Option<&Path>,
    forbidden_licenses: &[String],
    acr_assessments: Option<&Value>,
) -> ImageScanReport {
    match_contents(read_contents(bundle), osv_db_dir, forbidden_licenses, acr_assessments)
}

/// Finds the group of the Java libraries that name only themselves, in the names of the vulnerability list.
///
/// `spring-core` with classes in `org.springframework.core` is `org.springframework:spring-core`.
fn name_java_groups(systems: &mut [KnownSystem], osv_db_dir: &Path, limits: &mut Vec<CoverageLimit>) {
    let without_group = |p: &KnownPackage| p.ecosystem == Ecosystem::Maven && !p.name.contains(':');
    if !systems.iter().flat_map(|s| &s.packages).any(without_group) {
        return;
    }
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in listed_names(osv_db_dir, Ecosystem::Maven) {
        if let Some((group, artifact)) = name.split_once(':') {
            groups.entry(artifact.to_owned()).or_default().push(group.to_owned());
        }
    }
    for package in systems.iter_mut().flat_map(|s| &mut s.packages).filter(|p| without_group(p)) {
        // A library that no list names has no known vulnerability.
        let Some(listed) = groups.get(&package.name.to_ascii_lowercase()) else { continue };
        let fits = |group: &&String| {
            package.class_roots.iter().any(|root| {
                let (root, group) = (root.to_ascii_lowercase(), group.as_str());
                root == group || root.starts_with(&format!("{group}.")) || group.starts_with(&format!("{root}."))
            })
        };
        let fitting: Vec<_> = listed.iter().filter(fits).collect();
        let group = match (fitting.as_slice(), listed.as_slice()) {
            ([.., _], _) => fitting.into_iter().max_by_key(|group| group.len()),
            ([], [only]) => Some(only),
            _ => None,
        };
        let Some(group) = group else {
            limits.push(CoverageLimit {
                code: String::from("image.library_name_unclear"),
                detail: format!("{}: {} could be from {}", package.path, package.name, listed.join(", ")),
            });
            continue;
        };
        package.purl = format!("pkg:maven/{group}/{}@{}", package.name, package.version);
        package.name = format!("{group}:{}", package.name);
    }
}

/// Compares a list of packages with the vulnerability lists. The image itself isn't needed again.
#[must_use]
pub fn match_contents(
    contents: ImageContents,
    osv_db_dir: Option<&Path>,
    forbidden_licenses: &[String],
    acr_assessments: Option<&Value>,
) -> ImageScanReport {
    let started = Instant::now();
    let ImageContents { mut systems, mut coverage_limits, findings: forensic_findings, .. } = contents;
    if let Some(dir) = osv_db_dir {
        name_java_groups(&mut systems, dir, &mut coverage_limits);
    }
    let platforms_scanned: Vec<String> = systems.iter().map(|s| s.platform.clone()).collect();
    let distros: Vec<DistroInfo> = systems.iter().map(|s| s.distro.clone()).filter(|d| !d.id.is_empty()).collect();
    let all_deps: Vec<_> = systems.iter().flat_map(|s| s.packages.iter().map(KnownPackage::dependency)).collect();

    // Load offline SHA-256 verified OSV DB shards for all discovered OS + App ecosystems.
    let mut osv_db_loaded = false;
    let mut index_sha256_verified = false;
    let mut adv_map = BTreeMap::new();
    let mut osv_ecosystems: Vec<String> = Vec::new();

    let mut os_releases: BTreeMap<analyzer_sca::version::Ecosystem, String> = BTreeMap::new();
    for d in &distros {
        if let Some(eco) = d.ecosystem {
            if !d.version_id.is_empty() {
                os_releases.insert(eco, release_of(&d.id, &d.version_id));
            }
        }
    }

    match osv_db_dir {
        Some(dir) if dir.is_dir() => {
            match load_or_match_offline_db_with_releases(dir, &all_deps, &os_releases) {
            Ok(loaded) => {
                osv_db_loaded = !loaded.ecosystems.is_empty() || loaded.scanned_count > 0;
                index_sha256_verified = loaded.index_sha256_verified;
                osv_ecosystems = loaded.ecosystems;
                adv_map = loaded.advisories_by_package;
                // Microsoft publishes updates each month, so an older list does not know the newest ones.
                if all_deps.iter().any(|dep| dep.ecosystem == Ecosystem::Windows) {
                    let as_of = loaded.windows_as_of.unwrap_or_default();
                    if windows_list::age_in_days(&as_of).is_none_or(|days| days > 45) {
                        coverage_limits.push(CoverageLimit { code: String::from("machine.windows_list_old"), detail: as_of });
                    }
                }
                for (eco, release) in loaded.unlisted_releases {
                    coverage_limits.push(CoverageLimit {
                        code: String::from("image.osv_release_missing"),
                        detail: format!("the vulnerability list has no entries for {} {release}", eco.osv_name()),
                    });
                }
                for bad in loaded.corrupted_shards {
                    coverage_limits.push(CoverageLimit {
                        code: String::from("image.osv_shard_corrupted"),
                        detail: format!("OSV shard verification failed: {bad}"),
                    });
                }
            }
            Err(err) => {
                coverage_limits.push(CoverageLimit {
                    code: String::from("image.osv_db_load_failed"),
                    detail: err,
                });
            }
            }
        }
        _ => {
            coverage_limits.push(CoverageLimit {
                code: String::from("image.osv_db_missing"),
                detail: String::from(
                    "offline OSV DB not provided; image forensics & SBOM completed without CVE matching",
                ),
            });
        }
    }

    if osv_db_loaded {
        let present: BTreeSet<&'static str> =
            all_deps.iter().map(|d| d.ecosystem.osv_name()).collect();
        let loaded_low: BTreeSet<String> =
            osv_ecosystems.iter().map(|e| e.to_ascii_lowercase()).collect();
        for eco in present {
            if !loaded_low.contains(&eco.to_ascii_lowercase()) {
                coverage_limits.push(CoverageLimit {
                    code: format!("image.osv_ecosystem_missing.{}", eco.to_ascii_lowercase().replace(' ', "_")),
                    detail: format!(
                        "image contains '{eco}' packages but offline OSV DB has no '{eco}' shard; run `fdai-code-analyzer update-db --ecosystems 'Alpine,Debian,Ubuntu,Azure Linux,Red Hat,Rocky Linux,AlmaLinux,SUSE,openSUSE,crates.io,npm,PyPI,Go,Maven,NuGet'`"
                    ),
                });
            }
        }
    }

    let intel = osv_db_dir.map_or_else(
        ThreatIntelCatalog::with_builtin_baseline,
        ThreatIntelCatalog::load_from_dir,
    );

    let mut vulnerabilities: Vec<ImageVulnFinding> = Vec::new();
    let mut vulns_by_purl: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut entrypoint_reachable_vulns = 0_usize;
    let mut code_reachable_vulns = 0_usize;
    let mut installed_unused_vulns = 0_usize;
    let mut kev_vulns_count = 0_usize;

    for system in &systems {
        let release = release_of(&system.distro.id, &system.distro.version_id);
        let distro_rel = Some(release.as_str()).filter(|_| !system.distro.version_id.is_empty());
        for pkg in &system.packages {
            let dep = pkg.dependency();
            let rel_for_pkg = if pkg.tier.starts_with("os_") {
                distro_rel
            } else {
                None
            };
            // An Ubuntu image can hold files of a kernel that never runs, and a machine more than one kernel.
            if pkg.ecosystem == Ecosystem::Ubuntu && pkg.tier != "os_kernel" && is_kernel_package(&pkg.name) {
                continue;
            }
            // `kernel-headers` of an image is no kernel that runs.
            let of_rpm = is_rpm_family(pkg.ecosystem) && pkg.tier.starts_with("os_rpm");
            if of_rpm && (is_rpm_kernel(&pkg.name) || is_rpm_kernel(&pkg.source)) {
                continue;
            }
            // A kernel or a Windows without any entry is one that the lists do not know, and not a safe one.
            if osv_db_loaded && matches!(pkg.tier.as_str(), "os_kernel" | "os_update") && !package_is_listed(&dep, &adv_map, rel_for_pkg) {
                let code = if pkg.tier == "os_kernel" { "machine.kernel_unlisted" } else { "machine.windows_updates" };
                coverage_limits.push(CoverageLimit { code: code.to_owned(), detail: format!("{} {}", pkg.name, pkg.version) });
            }
            let mut matches = match_dependency_advisories_with_release(&dep, &adv_map, rel_for_pkg);
            // The source package has the finding already. Some advisories name only the parts.
            if of_rpm && !pkg.source.is_empty() && !matches.is_empty() {
                let mut source = dep.clone();
                source.normalized_name = normalize_package_name(pkg.ecosystem, &pkg.source);
                let of_source = named_vulnerabilities(&source, &adv_map, rel_for_pkg);
                matches.retain(|m| m.primary_cve.as_ref().is_none_or(|cve| !of_source.contains(cve)));
            }
            if matches.is_empty() {
                continue;
            }
            let layer = system.layers.get(pkg.layer).cloned().unwrap_or_default();
            let is_base = layer.base || pkg.tier.starts_with("os_");

            for m in matches {
                let rule_id = m
                    .primary_cve
                    .clone()
                    .unwrap_or_else(|| m.advisory_id.clone());
                vulns_by_purl
                    .entry(dep.purl.clone())
                    .or_default()
                    .push(rule_id.clone());
                match pkg.used.as_str() {
                    "entrypoint_reachable" => entrypoint_reachable_vulns += 1,
                    "installed_unused" => installed_unused_vulns += 1,
                    // A machine list names the operating system packages, but not whether they are used.
                    "" => {}
                    _ => code_reachable_vulns += 1,
                }
                let is_kev = intel.lookup_kev(&rule_id, &m.aliases).is_some();
                if is_kev {
                    kev_vulns_count += 1;
                }
                let epss_score = intel.lookup_epss(&rule_id, &m.aliases);
                let eff_sev = analyzer_sca::normalize_sca_severity(&m.severity, m.cvss_score);
                let reach_key = match pkg.used.as_str() {
                    "entrypoint_reachable" => "entrypoint_reachable",
                    "installed_unused" => "unused",
                    _ => "runtime_loaded",
                };
                let exploitability_score = compute_composite_exploitability_score(
                    m.cvss_score,
                    is_kev,
                    epss_score,
                    reach_key,
                );
                vulnerabilities.push(ImageVulnFinding {
                    rule_id,
                    advisory_id: m.advisory_id,
                    aliases: m.aliases,
                    cwe_ids: m.cwe_ids,
                    ecosystem: pkg.ecosystem.display_label().to_string(),
                    package_name: pkg.name.clone(),
                    installed_version: pkg.version.clone(),
                    fixed_version: m.fixed_version,
                    purl: dep.purl.clone(),
                    severity: eff_sev,
                    cvss_score: m.cvss_score,
                    summary: m.summary,
                    platform: system.platform.clone(),
                    source_tier: pkg.tier.clone(),
                    layer_index: pkg.layer,
                    layer_digest: layer.digest.clone(),
                    layer_created_by: layer.created_by.clone(),
                    is_base_layer: is_base,
                    image_reachability: if pkg.used.is_empty() { String::from("not_known") } else { pkg.used.clone() },
                    reachability_proof: pkg.proof.clone(),
                    path: pkg.path.clone(),
                    is_kev,
                    epss_score,
                    exploitability_score,
                });
            }
        }
    }

    // Priority sort: KEV first, then entrypoint_reachable > code_reachable > installed_unused, then exploitability score.
    vulnerabilities.sort_by(|a, b| {
        let ka = u8::from(!a.is_kev);
        let kb = u8::from(!b.is_kev);
        let rr = |s: &str| match s {
            "entrypoint_reachable" => 0_u8,
            "code_reachable" | "not_known" => 1,
            _ => 2,
        };
        ka.cmp(&kb)
            .then_with(|| rr(&a.image_reachability).cmp(&rr(&b.image_reachability)))
            .then_with(|| b.exploitability_score.total_cmp(&a.exploitability_score))
            .then_with(|| severity_rank(&a.severity).cmp(&severity_rank(&b.severity)))
            .then_with(|| a.package_name.cmp(&b.package_name))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    let base_image_fix_groups = build_base_image_fix_groups(&vulnerabilities);
    let ghost_secrets_count = forensic_findings.iter().filter(|f| f.ghost_deleted).count();
    let acr_gap = compare_with_acr_assessments(&vulnerabilities, &forensic_findings, acr_assessments);
    let sbom_components = build_sbom_components(&all_deps, &vulns_by_purl, forbidden_licenses);

    ImageScanReport {
        engine_version: format!("fdai-image/{}", env!("CARGO_PKG_VERSION")),
        source_kind: contents.source_kind,
        target: contents.target,
        platforms_scanned,
        distros,
        total_layers_scanned: contents.total_layers,
        shared_layer_digests_deduped: contents.shared_layers,
        total_packages: all_deps.len(),
        elf_binaries_analyzed: contents.programs,
        osv_db_loaded,
        index_sha256_verified,
        entrypoint_reachable_vulns,
        code_reachable_vulns,
        installed_unused_vulns,
        kev_vulns_count,
        ghost_secrets_count,
        hardening_summary: contents.hardening,
        layer_waste: contents.layer_waste,
        vulnerabilities,
        forensic_findings,
        library_name_matches: contents.library_name_matches,
        base_image_fix_groups,
        provenance: contents.provenance,
        acr_gap,
        sbom_components,
        coverage_limits,
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

/// Top-level entry point: loads `target` (`docker save` tar, OCI dir, `docker://`, or ACR/Registry v2)
/// and performs complete deep container image security analysis.
pub fn analyze_container_image(
    target: &str,
    osv_db_dir: Option<&Path>,
    forbidden_licenses: &[String],
    acr_assessments: Option<&Value>,
) -> Result<ImageScanReport, String> {
    let bundle = load_container_image(target)?;
    Ok(analyze_loaded_image_bundle(
        bundle,
        osv_db_dir,
        forbidden_licenses,
        acr_assessments,
    ))
}

/// The place of a result. A reader of SARIF results refuses a path that is not relative or that has `:`,
/// `#`, `?`, `%` or `..`, and then drops the result. The platform and the layer of a package are in the
/// properties, so that each platform names the same place.
fn sarif_location(path: &str) -> String {
    let parts = path.split(['/', ':', '#', '?', '%']).filter(|part| !matches!(*part, "" | "."));
    parts.map(|part| part.replace("..", "_")).collect::<Vec<_>>().join("/")
}

/// Converts an `ImageScanReport` into a standards-compliant SARIF 2.1.0 document
/// compatible with `fdai-domain-core::code_security_rules::parse_sarif_2_1_0` and Console ASPM.
#[must_use]
pub fn image_report_to_sarif(report: &ImageScanReport) -> Value {
    let mut rules: Vec<Value> = Vec::new();
    let mut seen_rules: BTreeSet<String> = BTreeSet::new();
    let mut results: Vec<Value> = Vec::new();

    for v in &report.vulnerabilities {
        if seen_rules.insert(v.rule_id.clone()) {
            let mut tags = vec![
                String::from("security"),
                String::from("container-image"),
                v.ecosystem.clone(),
            ];
            for cwe in &v.cwe_ids {
                tags.push(format!("external/cwe/{}", cwe.to_ascii_lowercase()));
            }
            rules.push(json!({
                "id": v.rule_id,
                "name": format!("{}:{}", v.ecosystem, v.package_name),
                "shortDescription": { "text": v.summary },
                "properties": { "tags": tags }
            }));
        }
        let level = match v.severity.as_str() {
            "critical" | "high" => "error",
            "medium" => "warning",
            _ => "note",
        };
        let reach_mapped = match v.image_reachability.as_str() {
            "entrypoint_reachable" | "code_reachable" => "reachable",
            "not_known" => "not_known",
            _ => "transitive_only",
        };
        let fix_hint = v
            .fixed_version
            .as_deref()
            .map(|fv| format!(" (fixed: {fv})"))
            .unwrap_or_default();
        results.push(json!({
            "ruleId": v.rule_id,
            "level": level,
            "message": {
                "text": format!(
                    "[Image {} · L{}] {}@{} ({}) [{}]{}: {}",
                    v.platform, v.layer_index, v.package_name, v.installed_version,
                    v.source_tier, v.image_reachability, fix_hint, v.summary
                )
            },
            "partialFingerprints": {
                "primaryLocationLineHash": format!(
                    "{}:1",
                    &analyzer_sca::osv::sha256_hex_bytes(
                        format!("{}|{}|{}|{}", v.rule_id, v.platform, v.layer_index, v.purl).as_bytes()
                    )[..16]
                )
            },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": sarif_location(&format!("image/{}", v.package_name)) },
                    "region": { "startLine": 1 }
                }
            }],
            "properties": {
                "weaknessClass": "vulnerable_dependency",
                "advisoryId": v.advisory_id,
                "aliases": v.aliases,
                "cweIds": v.cwe_ids,
                "ecosystem": v.ecosystem,
                "packageName": v.package_name,
                "installedVersion": v.installed_version,
                "fixedVersion": v.fixed_version,
                "purl": v.purl,
                "cvssScore": v.cvss_score,
                "severity": v.severity,
                "kevExploited": v.is_kev,
                "codeReachability": reach_mapped,
                "imageReachability": v.image_reachability,
                "reachabilityProof": v.reachability_proof,
                "layerIndex": v.layer_index,
                "layerDigest": v.layer_digest,
                "layerCreatedBy": v.layer_created_by,
                "isBaseLayer": v.is_base_layer,
                "sourceTier": v.source_tier,
                "installPath": v.path,
                "platform": v.platform
            }
        }));
    }

    for f in &report.forensic_findings {
        if seen_rules.insert(f.rule_id.clone()) {
            rules.push(json!({
                "id": f.rule_id,
                "name": f.rule_id,
                "shortDescription": { "text": f.title },
                "properties": {
                    "tags": [
                        "security",
                        "container-image",
                        f.category,
                        format!("external/cwe/{}", f.cwe_id.to_ascii_lowercase())
                    ]
                }
            }));
        }
        let level = match f.severity.as_str() {
            "critical" | "high" => "error",
            "medium" => "warning",
            _ => "note",
        };
        let weakness_class = match f.category.as_str() {
            "secret" => "hardcoded_secret",
            "supply_chain" => "supply_chain_integrity",
            "app_code" => "application_code",
            _ => "insecure_configuration",
        };
        results.push(json!({
            "ruleId": f.rule_id,
            "level": level,
            "message": { "text": f.title },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": sarif_location(&f.path) },
                    "region": { "startLine": f.line.max(1) }
                }
            }],
            "properties": {
                "weaknessClass": weakness_class,
                "cweIds": [f.cwe_id],
                "platform": f.platform,
                "layerIndex": f.layer_index,
                "layerDigest": f.layer_digest,
                "layerCreatedBy": f.layer_created_by,
                "ghostDeleted": f.ghost_deleted,
                "maskedPreview": f.masked_preview,
                "remediation": f.remediation
            }
        }));
    }

    let notifications: Vec<Value> = report
        .coverage_limits
        .iter()
        .map(|cl| {
            json!({
                "descriptor": { "id": cl.code },
                "level": "warning",
                "message": { "text": cl.detail }
            })
        })
        .collect();

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "fdai-image-scanner",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/dotnetpower/fdai",
                    "rules": rules
                }
            },
            "invocations": [{
                "executionSuccessful": true,
                "toolExecutionNotifications": notifications,
                "properties": {
                    "sourceKind": report.source_kind,
                    "target": report.target,
                    "platformsScanned": report.platforms_scanned,
                    "totalLayersScanned": report.total_layers_scanned,
                    "totalPackages": report.total_packages,
                    "elfBinariesAnalyzed": report.elf_binaries_analyzed,
                    "osvDbLoaded": report.osv_db_loaded,
                    "indexSha256Verified": report.index_sha256_verified,
                    "entrypointReachableVulns": report.entrypoint_reachable_vulns,
                    "codeReachableVulns": report.code_reachable_vulns,
                    "installedUnusedVulns": report.installed_unused_vulns,
                    "ghostSecretsCount": report.ghost_secrets_count,
                    "libraryNameMatchesCount": report.library_name_matches.len(),
                    "libraryNameMatches": report.library_name_matches.iter().take(50).collect::<Vec<_>>(),
                    "baseImageFixGroups": report.base_image_fix_groups,
                    "provenance": report.provenance,
                    "acrGap": report.acr_gap,
                    "sbomComponents": report.sbom_components
                }
            }],
            "results": results
        }]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::load_docker_save_tar_bytes;

    fn append_tar_entry(buf: &mut Vec<u8>, name: &str, mode: u32, data: &[u8]) {
        let mut hdr = [0_u8; 512];
        let nb = name.as_bytes();
        let nlen = nb.len().min(100);
        hdr[..nlen].copy_from_slice(&nb[..nlen]);
        let mode_str = format!("{mode:07o}\0");
        hdr[100..108].copy_from_slice(mode_str.as_bytes());
        hdr[108..116].copy_from_slice(b"0000000\0");
        hdr[116..124].copy_from_slice(b"0000000\0");
        let sz_str = format!("{:011o}\0", data.len());
        hdr[124..136].copy_from_slice(sz_str.as_bytes());
        hdr[136..148].copy_from_slice(b"00000000000\0");
        hdr[148..156].copy_from_slice(b"        ");
        hdr[156] = b'0';
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let chksum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
        let chk_str = format!("{chksum:06o}\0 ");
        hdr[148..156].copy_from_slice(chk_str.as_bytes());
        buf.extend_from_slice(&hdr);
        buf.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            buf.resize(buf.len() + (512 - rem), 0);
        }
    }

    fn finish_tar(buf: &mut Vec<u8>) {
        buf.resize(buf.len() + 1024, 0);
    }

    /// Builds a minimal valid little-endian ELF64 binary carrying `.dynamic` (`DT_NEEDED=libssl.so.3`),
    /// `.go.buildinfo` (`go1.22.1` + vulnerable Go module), and `.dep-v0` (Rust `cargo-auditable` JSON).
    fn build_synthetic_elf64() -> Vec<u8> {
        let mut shstrtab = Vec::new();
        shstrtab.push(0);
        let off_shstrtab = shstrtab.len() as u32;
        shstrtab.extend_from_slice(b".shstrtab\0");
        let off_dynstr = shstrtab.len() as u32;
        shstrtab.extend_from_slice(b".dynstr\0");
        let off_dynamic = shstrtab.len() as u32;
        shstrtab.extend_from_slice(b".dynamic\0");
        let off_gobuild = shstrtab.len() as u32;
        shstrtab.extend_from_slice(b".go.buildinfo\0");
        let off_depv0 = shstrtab.len() as u32;
        shstrtab.extend_from_slice(b".dep-v0\0");

        let mut dynstr = Vec::new();
        dynstr.push(0);
        let ssl_off = dynstr.len() as u64;
        dynstr.extend_from_slice(b"libssl.so.3\0");

        let mut dynamic = Vec::new();
        dynamic.extend_from_slice(&1_u64.to_le_bytes()); // DT_NEEDED
        dynamic.extend_from_slice(&ssl_off.to_le_bytes());
        dynamic.extend_from_slice(&0_u64.to_le_bytes()); // DT_NULL
        dynamic.extend_from_slice(&0_u64.to_le_bytes());

        let gobuild = b"\xff Go buildinf:\ngo1.22.1\ndep\tgolang.org/x/net\tv0.17.0\th1:abc\n".to_vec();
        let depv0 = br#"{"packages":[{"name":"openssl-sys","version":"0.9.90"}]}"#.to_vec();

        let mut elf = vec![0_u8; 64];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; // ELF64
        elf[5] = 1; // Little-Endian
        elf[6] = 1; // EV_CURRENT

        let p_shstrtab = elf.len() as u64;
        elf.extend_from_slice(&shstrtab);
        let p_dynstr = elf.len() as u64;
        elf.extend_from_slice(&dynstr);
        let p_dynamic = elf.len() as u64;
        elf.extend_from_slice(&dynamic);
        let p_gobuild = elf.len() as u64;
        elf.extend_from_slice(&gobuild);
        let p_depv0 = elf.len() as u64;
        elf.extend_from_slice(&depv0);

        let e_shoff = elf.len() as u64;
        let push_shdr = |buf: &mut Vec<u8>, name: u32, ty: u32, off: u64, sz: u64, link: u32| {
            let mut s = [0_u8; 64];
            s[0..4].copy_from_slice(&name.to_le_bytes());
            s[4..8].copy_from_slice(&ty.to_le_bytes());
            s[24..32].copy_from_slice(&off.to_le_bytes());
            s[32..40].copy_from_slice(&sz.to_le_bytes());
            s[40..44].copy_from_slice(&link.to_le_bytes());
            buf.extend_from_slice(&s);
        };
        push_shdr(&mut elf, 0, 0, 0, 0, 0); // 0: NULL
        push_shdr(&mut elf, off_shstrtab, 3, p_shstrtab, shstrtab.len() as u64, 0); // 1: .shstrtab
        push_shdr(&mut elf, off_dynstr, 3, p_dynstr, dynstr.len() as u64, 0); // 2: .dynstr
        push_shdr(&mut elf, off_dynamic, 6, p_dynamic, dynamic.len() as u64, 2); // 3: .dynamic -> link=2
        push_shdr(&mut elf, off_gobuild, 1, p_gobuild, gobuild.len() as u64, 0); // 4: .go.buildinfo
        push_shdr(&mut elf, off_depv0, 1, p_depv0, depv0.len() as u64, 0); // 5: .dep-v0

        elf[40..48].copy_from_slice(&e_shoff.to_le_bytes());
        elf[58..60].copy_from_slice(&64_u16.to_le_bytes());
        elf[60..62].copy_from_slice(&6_u16.to_le_bytes());
        elf[62..64].copy_from_slice(&1_u16.to_le_bytes());
        elf
    }

    #[test]
    fn catches_ghost_secret_elf_reachable_cve_base_blame_and_sbom_drift_missed_by_acr() {
        // Layer 0 (Base Alpine): openssl (reachable via DT_NEEDED) + unused busybox + os-release
        let mut l0 = Vec::new();
        append_tar_entry(&mut l0, "etc/os-release", 0o644, b"ID=alpine\nVERSION_ID=3.20\nPRETTY_NAME=\"Alpine Linux v3.20\"\n");
        let apk_db = b"P:openssl\nV:3.3.1-r0\nL:Apache-2.0\nF:usr/lib\nR:libssl.so.3\n\nP:curl-doc\nV:8.7.0-r0\nL:MIT\nF:usr/share/doc\nR:curl.1\n\n";
        append_tar_entry(&mut l0, "lib/apk/db/installed", 0o644, apk_db);
        finish_tar(&mut l0);

        // Layer 1 (App build): adds entrypoint ELF binary + .env secret + incomplete attached SBOM
        let mut l1 = Vec::new();
        let elf = build_synthetic_elf64();
        append_tar_entry(&mut l1, "app/server", 0o755, &elf);
        let secret_prefix = "ghp_";
        let secret_body = "ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";
        let dotenv = format!("GITHUB_TOKEN={secret_prefix}{secret_body}\n");
        append_tar_entry(&mut l1, "app/.env", 0o600, dotenv.as_bytes());
        let incomplete_sbom = br#"{"bomFormat":"CycloneDX","specVersion":"1.5","components":[{"name":"openssl","version":"3.3.1-r0"}]}"#;
        append_tar_entry(&mut l1, "app/sbom.cdx.json", 0o644, incomplete_sbom);
        finish_tar(&mut l1);

        // Layer 2 (Cleanup layer): deletes app/.env via OCI whiteout `.wh..env` — ACR misses this Ghost Secret!
        let mut l2 = Vec::new();
        append_tar_entry(&mut l2, "app/.wh..env", 0o644, b"");
        finish_tar(&mut l2);

        let config_json = serde_json::to_vec(&json!({
            "architecture": "amd64",
            "os": "linux",
            "config": {
                "User": "",
                "Entrypoint": ["/app/server"],
                "ExposedPorts": { "22/tcp": {} }
            },
            "rootfs": { "diff_ids": ["sha256:l0", "sha256:l1", "sha256:l2"] },
            "history": [
                { "created_by": "ADD alpine-minirootfs-3.20.tar.gz /", "empty_layer": false },
                { "created_by": "COPY server .env /app/", "empty_layer": false },
                { "created_by": "RUN rm -f /app/.env", "empty_layer": false }
            ]
        }));
        assert!(config_json.is_ok());
        let config_bytes = config_json.unwrap_or_default();

        let manifest_json = serde_json::to_vec(&json!([{
            "Config": "config.json",
            "RepoTags": ["acrtest.azurecr.io/demo/api:1.0.0"],
            "Layers": ["l0/layer.tar", "l1/layer.tar", "l2/layer.tar"]
        }]));
        assert!(manifest_json.is_ok());

        let mut outer = Vec::new();
        append_tar_entry(&mut outer, "config.json", 0o644, &config_bytes);
        append_tar_entry(&mut outer, "manifest.json", 0o644, &manifest_json.unwrap_or_default());
        append_tar_entry(&mut outer, "l0/layer.tar", 0o644, &l0);
        append_tar_entry(&mut outer, "l1/layer.tar", 0o644, &l1);
        append_tar_entry(&mut outer, "l2/layer.tar", 0o644, &l2);
        finish_tar(&mut outer);

        // Create temporary offline OSV DB with Alpine openssl + curl-doc + Go golang.org/x/net CVEs.
        let tmp = std::env::temp_dir().join(format!("fdai_img_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(std::fs::create_dir_all(&tmp).is_ok());
        let adv_ssl = r#"{"id":"OSV-ALP-1","aliases":["CVE-2026-40001"],"summary":"OpenSSL TLS DoS","database_specific":{"severity":"CRITICAL"},"affected":[{"package":{"ecosystem":"Alpine:v3.20","name":"openssl"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"3.3.2-r0"}]}]}]}"#;
        let adv_doc = r#"{"id":"OSV-ALP-2","aliases":["CVE-2026-40002"],"summary":"Unused curl-doc vuln","database_specific":{"severity":"HIGH"},"affected":[{"package":{"ecosystem":"Alpine:v3.20","name":"curl-doc"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"8.8.0-r0"}]}]}]}"#;
        let adv_go = r#"{"id":"GO-2026-9001","aliases":["CVE-2026-40003"],"summary":"Go x/net HTTP/2 vuln","database_specific":{"severity":"HIGH"},"affected":[{"package":{"ecosystem":"Go","name":"golang.org/x/net"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"0.23.0"}]}]}]}"#;
        assert!(std::fs::write(tmp.join("ssl.json"), adv_ssl).is_ok());
        assert!(std::fs::write(tmp.join("doc.json"), adv_doc).is_ok());
        assert!(std::fs::write(tmp.join("go.json"), adv_go).is_ok());

        let bundle = load_docker_save_tar_bytes("demo.tar", &outer);
        assert!(bundle.is_ok());
        let acr_mock = json!({ "findings": [{ "cve": "CVE-2026-40001" }] });
        let report = analyze_loaded_image_bundle(
            bundle.unwrap_or_default(),
            Some(&tmp),
            &[String::from("AGPL-3.0")],
            Some(&acr_mock),
        );

        // 1. Ghost Secret in deleted Layer 1 caught & masked!
        assert_eq!(report.ghost_secrets_count, 1);
        assert!(report
            .forensic_findings
            .iter()
            .any(|f| f.rule_id == "fdai.image.ghost-secret-in-deleted-layer" && f.ghost_deleted));
        // 2. Entrypoint ELF DT_NEEDED -> openssl reachable, curl-doc installed_unused!
        assert!(report.entrypoint_reachable_vulns >= 2); // openssl + Go x/net inside entrypoint ELF
        assert_eq!(report.installed_unused_vulns, 1); // curl-doc
        // 3. Base-Image Fix Group created for Layer 0!
        assert_eq!(report.base_image_fix_groups.len(), 1);
        // 4. Attached SBOM drift caught (curl-doc / golang.org/x/net / openssl-sys unlisted)!
        assert!(report
            .forensic_findings
            .iter()
            .any(|f| f.rule_id == "fdai.image.sbom-drift-unlisted-package"));
        // 5. ACR gap comparison proves FDAI caught exclusive Ghost Secret + ELF static CVE + SBOM drift!
        assert_eq!(report.acr_gap.corroborated_cves, 1);
        assert_eq!(report.acr_gap.fdai_exclusive_cves, 2);
        assert_eq!(report.acr_gap.fdai_exclusive_ghost_secrets, 1);
        assert_eq!(report.acr_gap.fdai_exclusive_elf_static_cves, 1);
        assert_eq!(report.acr_gap.fdai_exclusive_sbom_drift, 1);
        // 6. SARIF 2.1.0 output valid
        let sarif = image_report_to_sarif(&report);
        assert_eq!(sarif.get("version").and_then(Value::as_str), Some("2.1.0"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scans_multi_arch_oci_layout_blocks_tar_traversal_and_resolves_symlink_soname() {
        let tmp = std::env::temp_dir().join(format!("fdai_oci_multiarch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let blobs = tmp.join("blobs").join("sha256");
        assert!(std::fs::create_dir_all(&blobs).is_ok());

        let write_blob = |data: &[u8]| -> String {
            let hex = analyzer_sca::osv::sha256_hex_bytes(data);
            assert!(std::fs::write(blobs.join(&hex), data).is_ok());
            format!("sha256:{hex}")
        };

        // Build a layer with a malicious `../etc/shadow` traversal entry AND a symlinked `libssl.so.3 -> libssl.so.3.0.13`
        let mut layer_tar = Vec::new();
        append_tar_entry(&mut layer_tar, "../../etc/evil", 0o644, b"pwned");
        append_tar_entry(&mut layer_tar, "etc/os-release", 0o644, b"ID=debian\nVERSION_ID=\"12\"\n");
        append_tar_entry(
            &mut layer_tar,
            "var/lib/dpkg/status",
            0o644,
            b"Package: libssl3\nSource: openssl\nStatus: install ok installed\nVersion: 3.0.11-1~deb12u2\n\n",
        );
        append_tar_entry(
            &mut layer_tar,
            "var/lib/dpkg/info/libssl3.list",
            0o644,
            b"/usr/lib/x86_64-linux-gnu/libssl.so.3.0.13\n",
        );
        // Add symlink entry `usr/lib/libssl.so.3 -> libssl.so.3.0.13` (typeflag = b'2')
        {
            let mut hdr = [0_u8; 512];
            let nb = b"usr/lib/libssl.so.3";
            hdr[..nb.len()].copy_from_slice(nb);
            hdr[100..108].copy_from_slice(b"0000777\0");
            hdr[124..136].copy_from_slice(b"00000000000\0");
            hdr[148..156].copy_from_slice(b"        ");
            hdr[156] = b'2'; // SYMTYPE
            let lt = b"libssl.so.3.0.13";
            hdr[157..157 + lt.len()].copy_from_slice(lt);
            hdr[257..263].copy_from_slice(b"ustar\0");
            hdr[263..265].copy_from_slice(b"00");
            let chksum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
            let chk_str = format!("{chksum:06o}\0 ");
            hdr[148..156].copy_from_slice(chk_str.as_bytes());
            layer_tar.extend_from_slice(&hdr);
        }
        let elf = build_synthetic_elf64();
        append_tar_entry(&mut layer_tar, "usr/bin/app", 0o755, &elf);
        finish_tar(&mut layer_tar);

        let l_dg = write_blob(&layer_tar);
        let mk_platform = |arch: &str| -> (String, Value) {
            let cfg = serde_json::to_vec(&json!({
                "architecture": arch,
                "os": "linux",
                "config": { "User": "65532:65532", "Entrypoint": ["/usr/bin/app"], "Healthcheck": {"Test":["CMD","true"]} },
                "rootfs": { "diff_ids": [&l_dg] },
                "history": [{ "created_by": "ADD debian-12 /", "empty_layer": false }]
            }))
            .unwrap_or_default();
            let cfg_dg = write_blob(&cfg);
            let man = serde_json::to_vec(&json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "config": { "digest": cfg_dg, "size": cfg.len() },
                "layers": [{ "digest": l_dg, "size": layer_tar.len() }]
            }))
            .unwrap_or_default();
            let man_dg = write_blob(&man);
            (
                man_dg.clone(),
                json!({
                    "mediaType": "application/vnd.oci.image.manifest.v1+json",
                    "digest": man_dg,
                    "size": man.len(),
                    "platform": { "os": "linux", "architecture": arch }
                }),
            )
        };
        let (_, d_amd) = mk_platform("amd64");
        let (_, d_arm) = mk_platform("arm64");
        let idx = serde_json::to_vec(&json!({
            "schemaVersion": 2,
            "manifests": [d_amd, d_arm]
        }))
        .unwrap_or_default();
        assert!(std::fs::write(tmp.join("oci-layout"), b"{\"imageLayoutVersion\":\"1.0.0\"}").is_ok());
        assert!(std::fs::write(tmp.join("index.json"), idx).is_ok());

        let db_dir = tmp.join("osv");
        assert!(std::fs::create_dir_all(&db_dir).is_ok());
        let deb_adv = r#"{"id":"DSA-5999-1","aliases":["CVE-2026-50001"],"summary":"Debian OpenSSL vuln","database_specific":{"severity":"HIGH"},"affected":[{"package":{"ecosystem":"Debian:12","name":"libssl3"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"3.0.15-1~deb12u1"}]}]}]}"#;
        assert!(std::fs::write(db_dir.join("dsa.json"), deb_adv).is_ok());

        let rep = analyze_container_image(
            &tmp.to_string_lossy(),
            Some(&db_dir),
            &[String::from("AGPL-3.0")],
            None,
        );
        assert!(rep.is_ok());
        let r = rep.unwrap_or_default();
        // Both amd64 and arm64 scanned!
        assert_eq!(r.platforms_scanned.len(), 2);
        assert!(r.platforms_scanned.contains(&String::from("linux/amd64")));
        assert!(r.platforms_scanned.contains(&String::from("linux/arm64")));
        // Traversal blocked and explicitly recorded in coverage_limits!
        assert!(r
            .coverage_limits
            .iter()
            .any(|cl| cl.code == "image.tar_path_traversal_blocked"));
        // Symlinked `libssl.so.3 -> libssl.so.3.0.13` resolved to `libssl3` as entrypoint_reachable!
        assert!(r.entrypoint_reachable_vulns >= 2);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wave8_image_passwd_forensics_layer_waste_php_ruby_and_diff_engine() {
        let mut bundle_base = LoadedImageBundle {
            digest: String::new(),
            source_kind: String::from("synthetic"),
            target: String::from("demo:v1"),
            manifests: vec![LoadedImageManifest {
                image_ref: String::from("demo:v1"),
                platform: String::from("linux/amd64"),
                digest: String::from("sha256:base"),
                config: crate::loader::ImageConfigSummary {
                    exposed_ports: vec![String::from("5432/tcp")],
                    ..crate::loader::ImageConfigSummary::default()
                },
                layers: vec![
                    crate::loader::ExtractedLayer {
                        index: 0,
                        digest: String::from("sha256:l0"),
                        created_by: String::from("RUN setup"),
                        entries: vec![
                            crate::loader::TarEntry {
                                facts: None,
                                path: String::from("etc/passwd"),
                                mode: 0o644,
                                entry_type: b'0',
                                link_target: String::new(),
                                size: 63,
                                data: b"root:x:0:0:root:/root:/bin/sh\nbackdoor:x:0:0:dup:/root:/bin/sh\n".to_vec(),
                            },
                            crate::loader::TarEntry {
                                facts: None,
                                path: String::from("etc/shadow"),
                                mode: 0o600,
                                entry_type: b'0',
                                link_target: String::new(),
                                size: 26,
                                data: b"admin::19000:0:99999:7:::\n".to_vec(),
                            },
                            crate::loader::TarEntry {
                                facts: None,
                                path: String::from("var/www/vendor/composer/installed.json"),
                                mode: 0o644,
                                entry_type: b'0',
                                link_target: String::new(),
                                size: 64,
                                data: br#"{"packages":[{"name":"symfony/http-kernel","version":"v6.4.1"}]}"#.to_vec(),
                            },
                            crate::loader::TarEntry {
                                facts: None,
                                path: String::from("usr/local/lib/ruby/rack.gemspec"),
                                mode: 0o644,
                                entry_type: b'0',
                                link_target: String::new(),
                                size: 74,
                                data: b"Gem::Specification.new do |s|\n  s.name = \"rack\"\n  s.version = \"3.0.9\"\nend\n".to_vec(),
                            },
                            crate::loader::TarEntry {
                                facts: None,
                                path: String::from("tmp/bigcache.bin"),
                                mode: 0o644,
                                entry_type: b'0',
                                link_target: String::new(),
                                size: 4096,
                                data: Vec::new(),
                            },
                        ],
                        whiteouts: Vec::new(),
                        opaque_dirs: Vec::new(),
                    },
                    crate::loader::ExtractedLayer {
                        index: 1,
                        digest: String::from("sha256:l1"),
                        created_by: String::from("RUN rm cache"),
                        entries: Vec::new(),
                        whiteouts: vec![String::from("tmp/bigcache.bin")],
                        opaque_dirs: Vec::new(),
                    },
                ],
                referrers: Vec::new(),
            }],
            coverage_limits: Vec::new(),
        };
        let rep_base = analyze_loaded_image_bundle(bundle_base.clone(), None, &[], None);
        assert!(rep_base.forensic_findings.iter().any(|f| f.rule_id == "fdai.image.passwd-uid0-anomaly"));
        assert!(rep_base.forensic_findings.iter().any(|f| f.rule_id == "fdai.image.shadow-empty-password"));
        assert!(rep_base.forensic_findings.iter().any(|f| f.rule_id == "fdai.image.dangerous-exposed-port"));
        assert!(rep_base.sbom_components.iter().any(|c| c.ecosystem == "composer" && c.name == "symfony/http-kernel"));
        assert!(rep_base.sbom_components.iter().any(|c| c.ecosystem == "rubygems" && c.name == "rack"));
        assert!(rep_base.layer_waste.whiteout_deleted_bytes >= 4096);
        assert!(rep_base.layer_waste.waste_ratio_pct > 0.0);

        // Diff comparison: head removes exposed DB port
        bundle_base.target = String::from("demo:v2");
        bundle_base.manifests[0].config.exposed_ports.clear();
        let rep_head = analyze_loaded_image_bundle(bundle_base, None, &[], None);
        let diff = compare_image_reports(&rep_base, &rep_head);
        assert_eq!(diff.base_target, "demo:v1");
        assert_eq!(diff.head_target, "demo:v2");
        assert!(diff.fixed_forensic_rules.iter().any(|r| r.contains("dangerous-exposed-port")));
    }

    #[test]
    fn a_reader_accepts_every_location() {
        for (path, location) in [
            ("image/libstdc++6", "image/libstdc++6"),
            ("image/org.apache.logging:log4j", "image/org.apache.logging/log4j"),
            ("oci-config.json#/config/User", "oci-config.json/config/User"),
            ("/usr/share/man/IO::Socket.3pm", "usr/share/man/IO/Socket.3pm"),
            ("image/../x%2fy", "image/_/x/2fy"),
        ] {
            assert_eq!(sarif_location(path), location);
        }
    }
}
