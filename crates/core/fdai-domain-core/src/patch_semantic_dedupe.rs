// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 4: Patch-Equivalence Semantic Deduplication (`patch_semantic_dedupe.rs`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticDedupeCandidate {
    pub finding_id: String,
    pub producer: String,
    pub chokepoint_id: String,
    pub patch_file: String,
    pub patch_line_start: u32,
    pub patch_line_end: u32,
    pub counterfactual_ite: f64,
    pub crown_jewel_targets: Vec<String>,
    pub confidence: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticRootCauseCluster {
    pub cluster_id: String,
    pub chokepoint_id: String,
    pub patch_file: String,
    pub patch_line_start: u32,
    pub patch_line_end: u32,
    pub member_finding_ids: Vec<String>,
    pub corroborating_producers: Vec<String>,
    pub union_crown_jewel_targets: Vec<String>,
    pub representative_ite: f64,
    pub max_confidence: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchSemanticDedupeReport {
    pub input_candidates_count: usize,
    pub output_clusters_count: usize,
    pub compression_ratio_pct: f64,
    pub unique_crown_jewels_input: usize,
    pub unique_crown_jewels_preserved: usize,
    pub clusters: Vec<SemanticRootCauseCluster>,
    pub execution_authority: bool,
}

fn spans_overlap(a0: u32, a1: u32, b0: u32, b1: u32) -> bool {
    let (lo_a, hi_a) = (a0.min(a1), a0.max(a1));
    let (lo_b, hi_b) = (b0.min(b1), b0.max(b1));
    lo_a <= hi_b.saturating_add(2) && lo_b <= hi_a.saturating_add(2)
}

#[must_use]
pub fn deduplicate_by_patch_equivalence(
    candidates: &[SemanticDedupeCandidate],
    ite_tolerance: f64,
) -> PatchSemanticDedupeReport {
    let eps = if ite_tolerance.is_finite() && ite_tolerance >= 0.0 { ite_tolerance } else { 0.05 };
    let mut all_in_cjs: BTreeSet<String> = BTreeSet::new();
    for c in candidates {
        for cj in &c.crown_jewel_targets {
            all_in_cjs.insert(cj.clone());
        }
    }

    let mut clusters: Vec<SemanticRootCauseCluster> = Vec::new();
    for cand in candidates {
        let mut merged = false;
        if !cand.chokepoint_id.trim().is_empty() && !cand.patch_file.trim().is_empty() {
            for cl in &mut clusters {
                let same_cp = cl.chokepoint_id == cand.chokepoint_id;
                let same_file_overlap = cl.patch_file == cand.patch_file
                    && spans_overlap(cl.patch_line_start, cl.patch_line_end, cand.patch_line_start, cand.patch_line_end);
                let ite_match = (cl.representative_ite - cand.counterfactual_ite).abs() <= eps;
                if same_cp && same_file_overlap && ite_match {
                    cl.patch_line_start = cl.patch_line_start.min(cand.patch_line_start);
                    cl.patch_line_end = cl.patch_line_end.max(cand.patch_line_end);
                    cl.member_finding_ids.push(cand.finding_id.clone());
                    if !cl.corroborating_producers.contains(&cand.producer) {
                        cl.corroborating_producers.push(cand.producer.clone());
                    }
                    for cj in &cand.crown_jewel_targets {
                        if !cl.union_crown_jewel_targets.contains(cj) {
                            cl.union_crown_jewel_targets.push(cj.clone());
                        }
                    }
                    if cand.confidence.is_finite() && cand.confidence > cl.max_confidence {
                        cl.max_confidence = cand.confidence;
                    }
                    merged = true;
                    break;
                }
            }
        }
        if !merged {
            clusters.push(SemanticRootCauseCluster {
                cluster_id: format!("cluster-{}", clusters.len() + 1),
                chokepoint_id: cand.chokepoint_id.clone(),
                patch_file: cand.patch_file.clone(),
                patch_line_start: cand.patch_line_start,
                patch_line_end: cand.patch_line_end,
                member_finding_ids: vec![cand.finding_id.clone()],
                corroborating_producers: vec![cand.producer.clone()],
                union_crown_jewel_targets: cand.crown_jewel_targets.clone(),
                representative_ite: cand.counterfactual_ite,
                max_confidence: if cand.confidence.is_finite() { cand.confidence } else { 0.0 },
            });
        }
    }

    let mut preserved_cjs: BTreeSet<String> = BTreeSet::new();
    for cl in &clusters {
        for cj in &cl.union_crown_jewel_targets {
            preserved_cjs.insert(cj.clone());
        }
    }
    let compression = if candidates.is_empty() {
        0.0
    } else {
        (((candidates.len().saturating_sub(clusters.len())) as f64 / candidates.len() as f64) * 100.0 * 100.0).round() / 100.0
    };

    PatchSemanticDedupeReport {
        input_candidates_count: candidates.len(),
        output_clusters_count: clusters.len(),
        compression_ratio_pct: compression,
        unique_crown_jewels_input: all_in_cjs.len(),
        unique_crown_jewels_preserved: preserved_cjs.len(),
        clusters,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_semantic_dedupe_compresses_equivalent_findings_without_losing_crown_jewels() {
        let mut cands = Vec::new();
        for i in 0..8 {
            cands.push(SemanticDedupeCandidate {
                finding_id: format!("F-{i}"),
                producer: format!("agent-{i}"),
                chokepoint_id: String::from("cp-ike-memcpy"),
                patch_file: String::from("sys/ike_a.c"),
                patch_line_start: 40,
                patch_line_end: 44,
                counterfactual_ite: 0.78,
                crown_jewel_targets: vec![if i % 2 == 0 { String::from("kv-prod") } else { String::from("sql-prod") }],
                confidence: 0.85,
            });
        }
        cands.push(SemanticDedupeCandidate {
            finding_id: String::from("F-DISTINCT"),
            producer: String::from("agent-x"),
            chokepoint_id: String::from("cp-ike-memcpy"),
            patch_file: String::from("sys/ike_a.c"),
            patch_line_start: 40,
            patch_line_end: 44,
            counterfactual_ite: 0.20,
            crown_jewel_targets: vec![String::from("blob-archive")],
            confidence: 0.80,
        });

        let rep = deduplicate_by_patch_equivalence(&cands, 0.05);
        assert_eq!(rep.output_clusters_count, 2);
        assert_eq!(rep.unique_crown_jewels_input, 3);
        assert_eq!(rep.unique_crown_jewels_preserved, 3);
        assert!(rep.compression_ratio_pct >= 75.0);
        assert!(!rep.execution_authority);
    }
}
