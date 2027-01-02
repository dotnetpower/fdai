// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Zero-Hallucination Conversation Grounding Kernel (`conversation_grounding`).
//!
//! Enforces FDAI Constitution Principles 1, 2, 3, 4, 6 & `conversation-grounding.instructions.md`:
//! - Meaning from schema-validated model over complete observed catalogs (`SemanticQuestionForm`),
//!   identity/authority/facts from deterministic code.
//! - Zero silent substitution when a requested concept has 0 direct matches (`AbsenceProofReceipt`).
//! - Explicit epistemic separation (`OBSERVED_FACT` vs `VERIFIED_ABSENCE` vs
//!   `ONTOLOGY_INFERENCE` vs `ONTOLOGY_FORECAST` vs `UNMEASURED`):
//!   when the operator explicitly asks for inference/root-cause or forecast/prediction,
//!   FDAI does NOT refuse — it reasons over the ontology graph and explicitly discloses
//!   that the conclusion is an ontology-grounded inference or forecast with evidence paths
//!   and uncertainty bounds.
//! - Deterministic post-generation `V-CLAIM` verifier (`verify_answer_claims_full`) with
//!   1-retry repair guidance and Fail-Closed verified-evidence fallback.
//! - Always sets `execution_authority = false`.
#![deny(clippy::all)]


use serde_json::{json, Value};
use std::collections::BTreeSet;

mod part1_epistemicmode;
#[allow(unused_imports)]
pub use part1_epistemicmode::{EpistemicMode, CatalogSnapshot, SemanticQuestionForm, AbsenceProofReceipt, VClaimVerdict, VClaimInput, classify_epistemic_mode, evaluate_turn_hot_pre_reasoning, bind_turn_hot_verdict, build_semantic_question_form_prompts, build_semantic_question_form_prompts_with_history, parse_and_validate_question_form, build_epistemic_prompt_contract, build_epistemic_prompt_contract_localized, build_absence_proof_summary, verify_answer_claims, verify_answer_claims_full, is_soft_disclosure_violation, apply_soft_disclosure_annotation, correct_miscopied_names, humanize_grounding_violation, build_fail_closed_evidence_answer, build_fail_closed_evidence_answer_localized, detect_epistemic_request_fallback};
#[allow(unused_imports)]
use part1_epistemicmode::{extract_json_object_slice, extract_clean_string_vec, extract_candidate_identifiers, has_unnegated_presence_claim_for_concepts, has_grounded_evidence_anchor};
pub mod azure_reads;
pub mod calculation_program;
pub mod code_reads;
pub mod inside_looks;
pub mod vm_inside;
pub mod cluster_read;
mod log_query;
pub mod evidence_plan;
pub mod number_claims;
pub mod outside_reads;
pub mod number_support;
pub mod procedure_score;
pub mod result_change;
pub mod table_math;

/// Rules that `verify_answer_claims_full` applies to every answer (V1 to V12).
pub const V_CLAIM_RULES: u32 = 12;

/// The concrete names and identifiers in a text, as the verifier finds them in an answer. A long
/// Azure path names each of its parts: a network often stands in a record only in a subnet's path.
#[must_use]
pub fn candidate_identifiers(text: &str) -> Vec<String> {
    let mut found = extract_candidate_identifiers(text);
    if text.contains('/') {
        let parts = extract_candidate_identifiers(&text.replace('/', " "));
        let known: std::collections::BTreeSet<String> = found.iter().map(|t| t.to_ascii_lowercase()).collect();
        found.extend(parts.into_iter().filter(|p| !known.contains(&p.to_ascii_lowercase())));
    }
    found
        .into_iter()
        .filter(|token| is_concrete_instance_identifier(token))
        .collect()
}

mod part2_is_concrete_instance_identif;
#[allow(unused_imports)]
use part2_is_concrete_instance_identif::{
    extract_claimed_total_resources, extract_leading_iso_year, extract_markdown_table_metric,
    extract_prose_metric, find_implausible_future_iso_year, has_utc_z_labeled_as_kst,
    is_concrete_instance_identifier, is_plain_cloud_alnum_instance, parse_leading_int,
    states_number,
};

#[cfg(test)]
mod tests;
