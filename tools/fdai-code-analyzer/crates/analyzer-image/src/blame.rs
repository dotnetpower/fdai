//! Layer Blame & Base-Image Fix Group Synthesizer (`blame.rs`).
//!
//! Attributes every container image vulnerability to the exact OCI layer (`layer_index`,
//! `diff_id`, `created_by` Dockerfile command) and groups base-layer CVEs into actionable
//! `BaseImageFixGroup` recommendations ("upgrade base image once to resolve N CVEs together").

use std::collections::BTreeMap;

use crate::loader::LoadedImageManifest;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ImageVulnFinding {
    pub rule_id: String,
    pub advisory_id: String,
    pub aliases: Vec<String>,
    pub cwe_ids: Vec<String>,
    pub ecosystem: String,
    pub package_name: String,
    pub installed_version: String,
    pub fixed_version: Option<String>,
    pub purl: String,
    pub severity: String,
    pub cvss_score: Option<f64>,
    pub summary: String,
    pub platform: String,
    pub source_tier: String,
    pub layer_index: usize,
    pub layer_digest: String,
    pub layer_created_by: String,
    pub is_base_layer: bool,
    pub image_reachability: String,
    pub reachability_proof: Vec<String>,
    #[serde(default)]
    pub is_kev: bool,
    #[serde(default)]
    pub epss_score: Option<f64>,
    #[serde(default)]
    pub exploitability_score: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BaseImageFixGroup {
    pub group_id: String,
    pub platform: String,
    pub layer_index: usize,
    pub layer_digest: String,
    pub layer_created_by: String,
    pub cve_count: usize,
    pub entrypoint_reachable_count: usize,
    pub affected_packages: Vec<String>,
    pub sample_cves: Vec<String>,
    pub recommendation: String,
}

/// Heuristically determines whether a layer index belongs to the upstream base image
/// (layer 0 or layers carrying base OS `ADD file:...` / `FROM` rootfs commands).
#[must_use]
pub fn is_base_image_layer(layer_index: usize, manifest: &LoadedImageManifest) -> bool {
    if layer_index == 0 {
        return true;
    }
    if let Some(layer) = manifest.layers.get(layer_index) {
        let low = layer.created_by.to_ascii_lowercase();
        if low.contains("add file:") || low.contains("base image") || low.contains("debian") || low.contains("alpine") {
            return layer_index <= 1;
        }
    }
    false
}

/// Aggregates base-layer vulnerabilities into consolidated Base-Image Fix Groups.
#[must_use]
pub fn build_base_image_fix_groups(vulns: &[ImageVulnFinding]) -> Vec<BaseImageFixGroup> {
    let mut grouped: BTreeMap<(String, usize, String, String), Vec<&ImageVulnFinding>> =
        BTreeMap::new();
    for v in vulns {
        if !v.is_base_layer {
            continue;
        }
        grouped
            .entry((
                v.platform.clone(),
                v.layer_index,
                v.layer_digest.clone(),
                v.layer_created_by.clone(),
            ))
            .or_default()
            .push(v);
    }

    let mut out = Vec::new();
    for ((platform, layer_index, layer_digest, layer_created_by), items) in grouped {
        let mut pkgs: Vec<String> = items
            .iter()
            .map(|i| format!("{}@{}", i.package_name, i.installed_version))
            .collect();
        pkgs.sort();
        pkgs.dedup();
        let mut cves: Vec<String> = items.iter().map(|i| i.rule_id.clone()).collect();
        cves.sort();
        cves.dedup();
        let reach_cnt = items
            .iter()
            .filter(|i| i.image_reachability == "entrypoint_reachable")
            .count();
        let short_dg: String = layer_digest
            .trim_start_matches("sha256:")
            .chars()
            .take(10)
            .collect();
        out.push(BaseImageFixGroup {
            group_id: format!("IMG-BASE-L{layer_index}-{short_dg}"),
            platform,
            layer_index,
            layer_digest,
            layer_created_by,
            cve_count: cves.len(),
            entrypoint_reachable_count: reach_cnt,
            affected_packages: pkgs.into_iter().take(20).collect(),
            sample_cves: cves.iter().take(12).cloned().collect(),
            recommendation: format!(
                "베이스 이미지 레이어(L{layer_index})를 최신 보안 패치 태그/다이제스트로 업그레이드하면 취약점 {}건(엔트리포인트 도달 {}건)을 한 번에 해소할 수 있습니다.",
                cves.len(),
                reach_cnt
            ),
        });
    }
    out
}
