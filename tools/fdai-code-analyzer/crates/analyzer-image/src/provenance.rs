//! Supply-Chain Provenance, Signature & SBOM Drift Cross-Verifier (`provenance.rs`).
//!
//! Catches supply-chain blind spots missed by standard registry scanners:
//! 1. Verifies presence of OCI Referrers signatures (Cosign/Notation) and SLSA Provenance
//! 2. **SBOM Drift Detection**: cross-checks any attached/embedded CycloneDX or SPDX SBOM
//!    against the packages ACTUALLY extracted from image layers & ELF binaries, flagging
//!    unlisted/hidden packages (`fdai.image.sbom-drift-unlisted-package`)
//! 3. **ACR / Defender Gap Comparison**: compares FDAI findings against an optional ACR
//!    Defender vulnerability assessment JSON to quantify `corroborated` vs `fdai_exclusive_catch`.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::blame::ImageVulnFinding;
use crate::extractors::ExtractedImageInventory;
use crate::forensics::ImageForensicFinding;
use crate::loader::LoadedImageManifest;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ProvenanceVerificationReport {
    pub has_signature: bool,
    pub has_slsa_provenance: bool,
    #[serde(default)]
    pub slsa_provenance_level: String,
    #[serde(default)]
    pub in_toto_predicate_types: Vec<String>,
    pub attached_sbom_count: usize,
    pub sbom_declared_packages: usize,
    pub actual_extracted_packages: usize,
    pub unlisted_in_attached_sbom: Vec<String>,
    pub findings: Vec<ImageForensicFinding>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct AcrGapComparison {
    pub acr_reported_cves: usize,
    pub corroborated_cves: usize,
    pub fdai_exclusive_cves: usize,
    pub fdai_exclusive_ghost_secrets: usize,
    pub fdai_exclusive_elf_static_cves: usize,
    pub fdai_exclusive_sbom_drift: usize,
    pub noise_deprioritized_unused_cves: usize,
}

fn extract_sbom_package_names(doc: &Value) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    // CycloneDX `components[].name`
    if let Some(arr) = doc.get("components").and_then(Value::as_array) {
        for c in arr {
            if let Some(n) = c.get("name").and_then(Value::as_str).map(str::trim) {
                if !n.is_empty() {
                    names.insert(n.to_ascii_lowercase());
                }
            }
        }
    }
    // SPDX `packages[].name`
    if let Some(arr) = doc.get("packages").and_then(Value::as_array) {
        for p in arr {
            if let Some(n) = p.get("name").and_then(Value::as_str).map(str::trim) {
                if !n.is_empty() {
                    names.insert(n.to_ascii_lowercase());
                }
            }
        }
    }
    names
}

/// Evaluates OCI Referrers signatures/provenance and cross-checks attached SBOM truthfulness.
#[must_use]
pub fn verify_provenance_and_sbom_drift(
    manifest: &LoadedImageManifest,
    inv: &ExtractedImageInventory,
) -> ProvenanceVerificationReport {
    let mut rep = ProvenanceVerificationReport {
        actual_extracted_packages: inv.packages.len(),
        ..ProvenanceVerificationReport::default()
    };

    let mut declared: BTreeSet<String> = BTreeSet::new();
    for r in &manifest.referrers {
        let low = format!("{} {}", r.artifact_type, r.media_type).to_ascii_lowercase();
        if low.contains("cosign") || low.contains("notary") || low.contains("signature") {
            rep.has_signature = true;
        }
        if low.contains("slsa") || low.contains("in-toto") || low.contains("provenance") {
            rep.has_slsa_provenance = true;
            if let Some(ref payload) = r.payload_json {
                if let Some(pt) = payload.get("predicateType").and_then(Value::as_str) {
                    if !rep.in_toto_predicate_types.iter().any(|x| x == pt) {
                        rep.in_toto_predicate_types.push(pt.to_owned());
                    }
                }
            }
        }
        if low.contains("cyclonedx") || low.contains("spdx") || low.contains("sbom") {
            rep.attached_sbom_count += 1;
            if let Some(ref payload) = r.payload_json {
                declared.extend(extract_sbom_package_names(payload));
            }
        }
    }
    for (_, doc) in &inv.embedded_sboms {
        rep.attached_sbom_count += 1;
        declared.extend(extract_sbom_package_names(doc));
    }

    rep.slsa_provenance_level = if rep.has_slsa_provenance && rep.has_signature {
        String::from("SLSA-3")
    } else if rep.has_slsa_provenance {
        String::from("SLSA-2")
    } else if rep.has_signature {
        String::from("SLSA-1")
    } else {
        String::from("SLSA-0")
    };

    rep.sbom_declared_packages = declared.len();

    // If an attached/embedded SBOM exists, check for unlisted/hidden packages in actual image layers.
    if !declared.is_empty() {
        let mut unlisted: Vec<String> = Vec::new();
        for pkg in &inv.packages {
            let low_name = pkg.dep.name.to_ascii_lowercase();
            let norm = pkg.dep.normalized_name.to_ascii_lowercase();
            if !declared.contains(&low_name) && !declared.contains(&norm) {
                unlisted.push(format!(
                    "{}@{} ({})",
                    pkg.dep.name, pkg.dep.version, pkg.source_tier
                ));
            }
        }
        unlisted.sort();
        unlisted.dedup();
        if !unlisted.is_empty() {
            let sample = unlisted.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            rep.findings.push(ImageForensicFinding {
                rule_id: String::from("fdai.image.sbom-drift-unlisted-package"),
                cwe_id: String::from("CWE-1357"),
                severity: String::from("high"),
                category: String::from("supply_chain"),
                platform: manifest.platform.clone(),
                layer_index: None,
                layer_digest: manifest.digest.clone(),
                layer_created_by: String::from("sbom-cross-verification"),
                path: String::from("oci-referrers/sbom"),
                line: 1,
                ghost_deleted: false,
                masked_preview: format!("unlisted_count={} ({sample})", unlisted.len()),
                title: format!(
                    "[SBOM 드리프트] 첨부 SBOM에 누락된 실제 이미지 패키지 {}건 탐지 ({sample})",
                    unlisted.len()
                ),
                remediation: String::from(
                    "빌드 파이프라인에서 레이어/정적 바이너리 포함 전체 SBOM을 재생성하고 OCI Referrers 서명과 함께 재발행하세요.",
                ),
            });
        }
        rep.unlisted_in_attached_sbom = unlisted;
    }

    if !rep.has_signature {
        rep.findings.push(ImageForensicFinding {
            rule_id: String::from("fdai.image.unsigned-artifact"),
            cwe_id: String::from("CWE-345"),
            severity: String::from("medium"),
            category: String::from("supply_chain"),
            platform: manifest.platform.clone(),
            layer_index: None,
            layer_digest: manifest.digest.clone(),
            layer_created_by: String::from("oci-referrers"),
            path: String::from("oci-referrers/signature"),
            line: 1,
            ghost_deleted: false,
            masked_preview: String::from("signature=absent"),
            title: String::from("컨테이너 이미지에 OCI 서명(Notation/Cosign)이 확인되지 않음"),
            remediation: String::from(
                "ACR Notation 또는 Cosign으로 이미지 다이제스트에 서명하고 배포 게이트에서 서명 검증을 강제하세요.",
            ),
        });
    }

    rep
}

/// Quantifies corroborated vs FDAI-exclusive findings relative to an optional ACR/Defender JSON export.
#[must_use]
pub fn compare_with_acr_assessments(
    vulns: &[ImageVulnFinding],
    forensics: &[ImageForensicFinding],
    acr_json: Option<&Value>,
) -> AcrGapComparison {
    let mut acr_cves: BTreeSet<String> = BTreeSet::new();
    if let Some(doc) = acr_json {
        fn collect_cves(v: &Value, out: &mut BTreeSet<String>) {
            match v {
                Value::String(s) => {
                    let up = s.trim().to_ascii_uppercase();
                    if up.starts_with("CVE-") && up.len() <= 24 {
                        out.insert(up);
                    }
                }
                Value::Array(arr) => {
                    for item in arr {
                        collect_cves(item, out);
                    }
                }
                Value::Object(map) => {
                    for val in map.values() {
                        collect_cves(val, out);
                    }
                }
                _ => {}
            }
        }
        collect_cves(doc, &mut acr_cves);
    }

    let mut fdai_cves: BTreeSet<String> = BTreeSet::new();
    let mut elf_static_cves = 0_usize;
    let mut unused_cves = 0_usize;
    for v in vulns {
        fdai_cves.insert(v.rule_id.to_ascii_uppercase());
        if v.source_tier == "elf_go_buildinfo" || v.source_tier == "elf_rust_auditable" {
            elf_static_cves += 1;
        }
        if v.image_reachability == "installed_unused" {
            unused_cves += 1;
        }
    }

    let corroborated_cves = fdai_cves.intersection(&acr_cves).count();
    let fdai_exclusive_cves = fdai_cves.difference(&acr_cves).count();
    let ghost_secrets = forensics.iter().filter(|f| f.ghost_deleted).count();
    let sbom_drift = forensics
        .iter()
        .filter(|f| f.rule_id == "fdai.image.sbom-drift-unlisted-package")
        .count();

    AcrGapComparison {
        acr_reported_cves: acr_cves.len(),
        corroborated_cves,
        fdai_exclusive_cves,
        fdai_exclusive_ghost_secrets: ghost_secrets,
        fdai_exclusive_elf_static_cves: elf_static_cves,
        fdai_exclusive_sbom_drift: sbom_drift,
        noise_deprioritized_unused_cves: unused_cves,
    }
}
