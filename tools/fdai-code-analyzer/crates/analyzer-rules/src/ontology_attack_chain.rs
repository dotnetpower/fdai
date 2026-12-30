// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ontology-Driven Multi-Vulnerability Compound Attack-Chain Synthesizer & Lateral Prevention Gap
//! Abducer (`ontology_attack_chain.rs`, `Project Nous Core 7.0`).
//!
//! Projects repository findings onto `SecurityOntologyGraph` (`Enables` / `Causes` / `is_a` /
//! `unless` / `TargetsAsset`) to:
//! 1. Synthesize **Compound Causal Exploit Chains** across distinct findings (e.g., `SSRF -> IMDS/IAM
//!    Takeover`, `Integer Overflow -> Buffer Overflow -> RCE`, `Hardcoded Secret + Unpinned GHA ->
//!    Supply-Chain Compromise`, `Missing AuthZ + Injection -> Unauthenticated RCE`) with a
//!    **Minimal Chain Cut** remediation.
//! 2. Abduce **`is_a × unless` Lateral Prevention Gaps** where multiple distinct files share an
//!    unguarded weakness class under the same CWE Pillar.
//! 3. Emit an operational `OntologySecurityProjection` directly consumable by FDAI's core
//!    `code_security_hot_ontology` bridge.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::engine::AnalyzerFinding;
use crate::security_ontology::{security_ontology, OntologyDistillationStats};

/// Multi-vulnerability compound exploit chain synthesized via ontology `Enables`/`Causes` closure.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompoundAttackChain {
    pub chain_id: String,
    pub chain_name: String,
    pub entry_finding_id: String,
    pub entry_cwe: String,
    pub escalation_finding_id: String,
    pub escalation_cwe: String,
    pub target_cloud_asset: String,
    pub impact_outcome: String,
    pub compound_risk_score: f64,
    pub minimal_chain_cut: String,
    pub ontology_relation_path: String,
    /// Project Aegis Core 8.0 (`WB-04`): Number of causal `Enables` hops (`1` for pairwise, `2..=3` for multi-hop kill chains).
    #[serde(default)]
    pub hop_count: u8,
    /// Ordered sequence of CWEs along this attack chain (`[entry, ..., terminal]`).
    #[serde(default)]
    pub chain_cwes: Vec<String>,
    /// Distinguishes instance-level coupled chains (`"instance_verified_chain"`) from
    /// cross-file taxonomy co-occurrence (`"taxonomy_cooccurrence_hypothesis"`).
    #[serde(default)]
    pub chain_evidence_grade: String,
    /// True when entry and escalation findings share file, module directory, or verified causal steps.
    #[serde(default)]
    pub structural_coupling_verified: bool,
}

fn findings_structurally_coupled(a: &AnalyzerFinding, b: &AnalyzerFinding) -> bool {
    if a.file == b.file && !a.file.is_empty() {
        return true;
    }
    let dir_a = a.file.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let dir_b = b.file.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    if !dir_a.is_empty() && dir_a == dir_b {
        return true;
    }
    let files_a: BTreeSet<&str> = a.steps.iter().map(|s| s.file.as_str()).collect();
    if b.steps.iter().any(|s| files_a.contains(s.file.as_str())) {
        return true;
    }
    !a.chokepoint_id.is_empty() && a.chokepoint_id == b.chokepoint_id
}

/// Lateral prevention gap abduced via `is_a × unless` across sibling findings in the same Pillar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LateralPreventionGap {
    pub gap_id: String,
    pub weakness_pillar: String,
    pub shared_unless_control: String,
    pub affected_cwes: Vec<String>,
    pub affected_files_count: usize,
    pub total_findings_in_pillar: usize,
}

/// Complete report-level Security Ontology projection bridging `fdai-code-analyzer` to FDAI Core.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OntologySecurityProjection {
    pub distillation_stats: OntologyDistillationStats,
    pub affected_asset_classes: Vec<String>,
    pub compound_attack_chains: Vec<CompoundAttackChain>,
    pub lateral_prevention_gaps: Vec<LateralPreventionGap>,
    /// Project Aegis Core 8.5 (Fable-5.2 closure): Explicit Fail-Closed truncation state (NEVER silent!).
    #[serde(default)]
    pub chains_truncated: bool,
    #[serde(default)]
    pub omitted_chains_count: usize,
    #[serde(default)]
    pub member_tagging_truncated: bool,
}

/// Synthesizes ontology-grounded compound attack chains and `is_a × unless` lateral prevention gaps
/// from the repository's finding set, and marks chain member findings in `hot_meta`.
#[must_use]
pub fn synthesize_ontology_security_projection(
    findings: &mut [AnalyzerFinding],
) -> OntologySecurityProjection {
    let ont = security_ontology();
    let mut asset_classes: BTreeSet<String> = BTreeSet::new();
    for f in findings.iter() {
        let asset = ont.resolve_target_asset(&f.cwe_id);
        asset_classes.insert(asset.to_owned());
    }

    // 1. Synthesize Compound Causal Attack Chains via `ont.ontology_enables(a.cwe, b.cwe)`
    // Project Aegis Core 8.0 (`WB-04` Anti-Shadowing + Multi-Hop Transitive Kill Chains):
    // Rank per-CWE representatives prioritizing `VerifiedCausal` over lexical/decoy matches so a
    // single decoy file can NEVER shadow real production compound chains!
    let mut chains: Vec<CompoundAttackChain> = Vec::new();
    let mut seen_chain_keys: BTreeSet<String> = BTreeSet::new();
    let mut member_indices: BTreeSet<usize> = BTreeSet::new();
    let mut omitted_chains_count = 0_usize;
    let mut member_tagging_truncated = false;

    let mut repr_by_cwe: BTreeMap<String, usize> = BTreeMap::new();
    let mut all_indices_by_cwe: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, f) in findings.iter().enumerate() {
        all_indices_by_cwe.entry(f.cwe_id.clone()).or_default().push(idx);
        let is_causal = f.causal_scm.verdict == crate::causal_scm::CausalVerdict::VerifiedCausal;
        match repr_by_cwe.get(&f.cwe_id).copied() {
            None => {
                repr_by_cwe.insert(f.cwe_id.clone(), idx);
            }
            Some(prev_idx) => {
                let prev_causal = findings[prev_idx].causal_scm.verdict
                    == crate::causal_scm::CausalVerdict::VerifiedCausal;
                if is_causal && !prev_causal {
                    repr_by_cwe.insert(f.cwe_id.clone(), idx);
                }
            }
        }
    }
    let cwe_reprs: Vec<(String, usize)> = repr_by_cwe.into_iter().collect();

    // Build adjacency list over present CWEs (`O(|unique_CWEs|^2)` <= 40^2) for 1-hop AND 2..3-hop chains!
    let mut enables_adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, (cwe_a, _)) in cwe_reprs.iter().enumerate() {
        for (j, (cwe_b, _)) in cwe_reprs.iter().enumerate() {
            if i != j && ont.ontology_enables(cwe_a, cwe_b) {
                enables_adj.entry(i).or_default().push(j);
            }
        }
    }

    // 1a. Multi-hop transitive kill chains (`2..=3` hops, e.g., `CWE-22 -> CWE-798 -> CWE-829 -> CWE-94`)
    // synthesized first so highest-leverage multi-stage attack paths always survive the 64-chain budget!
    for start_i in 0..cwe_reprs.len() {
        let Some(hop1_list) = enables_adj.get(&start_i) else {
            continue;
        };
        for &mid_j in hop1_list {
            let Some(hop2_list) = enables_adj.get(&mid_j) else {
                continue;
            };
            for &end_k in hop2_list {
                if end_k == start_i || end_k == mid_j {
                    continue;
                }
                if chains.len() >= 32 {
                    omitted_chains_count = omitted_chains_count.saturating_add(1);
                    continue;
                }
                // Extend greedily to 3-hop if available (acyclic 4-node kill chain)
                let hop3_opt = enables_adj
                    .get(&end_k)
                    .and_then(|v| v.iter().copied().find(|&w| w != start_i && w != mid_j && w != end_k));
                let seq_pos: Vec<usize> = if let Some(w) = hop3_opt {
                    vec![start_i, mid_j, end_k, w]
                } else {
                    vec![start_i, mid_j, end_k]
                };
                let cwes_seq: Vec<String> = seq_pos.iter().map(|&p| cwe_reprs[p].0.clone()).collect();
                let key = cwes_seq.join("->");
                if !seen_chain_keys.insert(key.clone()) {
                    continue;
                }
                let entry_idx = cwe_reprs[seq_pos[0]].1;
                let term_pos = seq_pos[seq_pos.len() - 1];
                let term_idx = cwe_reprs[term_pos].1;
                let cwe_entry = &cwe_reprs[seq_pos[0]].0;
                let cwe_term = &cwe_reprs[term_pos].0;
                let asset_t = ont.resolve_target_asset(cwe_term);
                let impact_t = ont.resolve_impact_outcome(cwe_term);
                let cut = ont.resolve_inherited_unless(cwe_entry);
                let hop_count = u8::try_from(seq_pos.len().saturating_sub(1)).unwrap_or(2);
                let fa = &findings[entry_idx];
                let fb = &findings[term_idx];
                let coupled = seq_pos.windows(2).all(|w| {
                    findings_structurally_coupled(&findings[cwe_reprs[w[0]].1], &findings[cwe_reprs[w[1]].1])
                });
                let both_causal = seq_pos.iter().all(|&p| {
                    findings[cwe_reprs[p].1].causal_scm.verdict
                        == crate::causal_scm::CausalVerdict::VerifiedCausal
                });
                let (grade, risk) = if coupled && both_causal {
                    ("instance_verified_chain", if hop_count >= 3 { 9.9 } else { 9.6 })
                } else if coupled || both_causal {
                    ("structural_causal_candidate", if hop_count >= 3 { 8.4 } else { 8.0 })
                } else {
                    ("taxonomy_cooccurrence_hypothesis", 6.2)
                };
                let cid = format!(
                    "chain:{}",
                    &sha256_hex(format!("{key}|{}|{}", fa.finding_id, fb.finding_id).as_bytes())[..12]
                );
                let rel_path = format!(
                    "{} --causes--> {impact_t} ({asset_t})",
                    cwes_seq.join(" --enables--> ")
                );
                chains.push(CompoundAttackChain {
                    chain_id: cid,
                    chain_name: format!("MultiHop_{hop_count}Step_Compound_KillChain"),
                    entry_finding_id: fa.finding_id.clone(),
                    entry_cwe: cwe_entry.clone(),
                    escalation_finding_id: fb.finding_id.clone(),
                    escalation_cwe: cwe_term.clone(),
                    target_cloud_asset: asset_t.to_owned(),
                    impact_outcome: impact_t.to_owned(),
                    compound_risk_score: risk,
                    minimal_chain_cut: cut.to_owned(),
                    ontology_relation_path: rel_path,
                    hop_count,
                    chain_cwes: cwes_seq,
                    chain_evidence_grade: grade.to_owned(),
                    structural_coupling_verified: coupled,
                });
                for &p in &seq_pos {
                    if let Some(idxs) = all_indices_by_cwe.get(&cwe_reprs[p].0) {
                        if idxs.len() > 4 {
                            member_tagging_truncated = true;
                        }
                        for &fi in idxs.iter().take(4) {
                            member_indices.insert(fi);
                        }
                    }
                }
            }
        }
    }

    // 1b. Direct 1-hop compound attack chains (`A --enables--> B`)
    for (i, (cwe_a, idx_a)) in cwe_reprs.iter().enumerate() {
        let Some(targets) = enables_adj.get(&i) else {
            continue;
        };
        for &j in targets {
            let (cwe_b, idx_b) = &cwe_reprs[j];
            let key = format!("{cwe_a}->{cwe_b}");
            if !seen_chain_keys.insert(key) {
                continue;
            }
            if chains.len() >= 64 {
                omitted_chains_count = omitted_chains_count.saturating_add(1);
                continue;
            }
            let fa = &findings[*idx_a];
            let fb = &findings[*idx_b];
            let asset_b = ont.resolve_target_asset(cwe_b);
            let impact_b = ont.resolve_impact_outcome(cwe_b);
            let cut = ont.resolve_inherited_unless(cwe_a);
            let (chain_name, base_risk) = classify_compound_chain(ont, cwe_a, cwe_b);
            let coupled = findings_structurally_coupled(fa, fb);
            let both_causal = fa.causal_scm.verdict == crate::causal_scm::CausalVerdict::VerifiedCausal
                && fb.causal_scm.verdict == crate::causal_scm::CausalVerdict::VerifiedCausal;
            let (grade, risk_score) = if coupled && both_causal {
                ("instance_verified_chain", base_risk)
            } else if coupled || both_causal {
                ("structural_causal_candidate", (base_risk - 1.2).max(5.0))
            } else {
                ("taxonomy_cooccurrence_hypothesis", (base_risk - 3.0).max(4.5))
            };
            let cid = format!(
                "chain:{}",
                &sha256_hex(format!("{cwe_a}->{cwe_b}|{}|{}", fa.finding_id, fb.finding_id).as_bytes())[..12]
            );
            chains.push(CompoundAttackChain {
                chain_id: cid,
                chain_name: chain_name.to_owned(),
                entry_finding_id: fa.finding_id.clone(),
                entry_cwe: cwe_a.clone(),
                escalation_finding_id: fb.finding_id.clone(),
                escalation_cwe: cwe_b.clone(),
                target_cloud_asset: asset_b.to_owned(),
                impact_outcome: impact_b.to_owned(),
                compound_risk_score: risk_score,
                minimal_chain_cut: cut.to_owned(),
                ontology_relation_path: format!("{cwe_a} --enables--> {cwe_b} --causes--> {impact_b} ({asset_b})"),
                hop_count: 1,
                chain_cwes: vec![cwe_a.clone(), cwe_b.clone()],
                chain_evidence_grade: grade.to_owned(),
                structural_coupling_verified: coupled,
            });
            member_indices.insert(*idx_a);
            member_indices.insert(*idx_b);
        }
    }

    // 2. Abduce `is_a × unless` Lateral Prevention Gaps across findings sharing a Pillar & `unless` control
    type GapBucket = (BTreeSet<String>, BTreeSet<String>, usize);
    let mut by_pillar_ctrl: BTreeMap<(&'static str, &'static str), GapBucket> = BTreeMap::new();
    for f in findings.iter() {
        let pillar = ont.resolve_pillar(&f.cwe_id);
        let ctrl = ont.resolve_inherited_unless(&f.cwe_id);
        let entry = by_pillar_ctrl
            .entry((pillar, ctrl))
            .or_insert_with(|| (BTreeSet::new(), BTreeSet::new(), 0));
        entry.0.insert(f.cwe_id.clone());
        entry.1.insert(f.file.clone());
        entry.2 += 1;
    }

    let mut lateral_gaps = Vec::new();
    for ((pillar, ctrl), (cwes, files, count)) in by_pillar_ctrl {
        // Trigger lateral prevention gap when >= 2 findings (across >= 2 CWEs or >= 2 files) miss the shared `unless` control!
        if count >= 2 && (cwes.len() >= 2 || files.len() >= 2) {
            let gid = format!(
                "gap:{}",
                &sha256_hex(format!("{pillar}|{ctrl}").as_bytes())[..12]
            );
            lateral_gaps.push(LateralPreventionGap {
                gap_id: gid,
                weakness_pillar: pillar.to_owned(),
                shared_unless_control: ctrl.to_owned(),
                affected_cwes: cwes.into_iter().collect(),
                affected_files_count: files.len(),
                total_findings_in_pillar: count,
            });
        }
    }

    // Tag compound-chain member findings in HOT meta (strictly preserving constitutional invariants)
    for &idx in &member_indices {
        if let Some(f) = findings.get_mut(idx) {
            f.hot_meta.compound_chain_member = true;
        }
    }

    OntologySecurityProjection {
        distillation_stats: ont.stats.clone(),
        affected_asset_classes: asset_classes.into_iter().collect(),
        compound_attack_chains: chains,
        lateral_prevention_gaps: lateral_gaps,
        chains_truncated: omitted_chains_count > 0,
        omitted_chains_count,
        member_tagging_truncated,
    }
}

fn classify_compound_chain(
    ont: &crate::security_ontology::SecurityOntologyGraph,
    cwe_a: &str,
    cwe_b: &str,
) -> (&'static str, f64) {
    if ont.is_subclass_of(cwe_a, "CWE-918") && (ont.is_subclass_of(cwe_b, "CWE-285") || ont.is_subclass_of(cwe_b, "CWE-798")) {
        ("SSRF_To_Cloud_Identity_And_Privilege_Takeover", 9.8)
    } else if ont.is_subclass_of(cwe_a, "CWE-190") && ont.is_subclass_of(cwe_b, "CWE-119") {
        ("Integer_Overflow_To_Memory_Corruption_RCE", 9.6)
    } else if ont.is_subclass_of(cwe_a, "CWE-798") && ont.is_subclass_of(cwe_b, "CWE-829") {
        ("Credential_Leak_To_Supply_Chain_Poisoning", 9.4)
    } else if ont.is_subclass_of(cwe_a, "CWE-287") && (ont.is_subclass_of(cwe_b, "CWE-89") || ont.is_subclass_of(cwe_b, "CWE-78")) {
        ("Unauthenticated_Remote_Exploitation_Chain", 9.9)
    } else if ont.is_subclass_of(cwe_a, "CWE-829") && ont.is_subclass_of(cwe_b, "CWE-94") {
        ("Supply_Chain_To_Arbitrary_Code_Execution", 9.5)
    } else {
        ("Ontology_Verified_Compound_Exploit_Chain", 9.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::causal_scm::CausalScmReceipt;
    use crate::hot_monitor::FindingHotMeta;

    fn mock_finding(id: &str, cwe: &str, file: &str) -> AnalyzerFinding {
        AnalyzerFinding {
            finding_id: id.to_owned(),
            path_id: format!("p:{id}"),
            rule_id: format!("fdai-ql/{cwe}"),
            cwe_id: cwe.to_owned(),
            title: cwe.to_owned(),
            severity: String::from("error"),
            language: String::from("python"),
            file: file.to_owned(),
            line: 10,
            col: 1,
            message: cwe.to_owned(),
            steps: Vec::new(),
            owasp_top10: String::new(),
            cwe_top25_rank: None,
            fix_summary: String::new(),
            fix_example: String::new(),
            hot_meta: FindingHotMeta::default(),
            causal_scm: CausalScmReceipt::default(),
            chokepoint_id: String::new(),
        }
    }

    #[test]
    fn synthesizes_compound_attack_chains_and_lateral_prevention_gaps_via_ontology() {
        let mut findings = vec![
            mock_finding("f1", "CWE-918", "src/proxy.py"),
            mock_finding("f2", "CWE-250", "k8s/deploy.yaml"),
            mock_finding("f3", "CWE-190", "native/alloc.c"),
            mock_finding("f4", "CWE-120", "native/alloc.c"),
            mock_finding("f5", "CWE-89", "src/db_a.py"),
            mock_finding("f6", "CWE-564", "src/db_b.py"),
        ];
        let proj = synthesize_ontology_security_projection(&mut findings);
        assert!(
            proj.compound_attack_chains
                .iter()
                .any(|c| c.entry_cwe == "CWE-918" && c.escalation_cwe == "CWE-250"),
            "SSRF -> K8s Priv compound chain must be synthesized: {:?}",
            proj.compound_attack_chains
        );
        assert!(
            proj.compound_attack_chains
                .iter()
                .any(|c| c.entry_cwe == "CWE-190" && c.escalation_cwe == "CWE-120"),
            "IntOverflow -> BufferOverflow RCE chain must be synthesized: {:?}",
            proj.compound_attack_chains
        );
        assert!(
            proj.lateral_prevention_gaps
                .iter()
                .any(|g| g.affected_cwes.contains(&String::from("CWE-89"))
                    && g.affected_cwes.contains(&String::from("CWE-564"))),
            "is_a x unless lateral prevention gap across CWE-89 & CWE-564 must be abduced: {:?}",
            proj.lateral_prevention_gaps
        );
        assert!(findings[0].hot_meta.compound_chain_member);
    }
}
