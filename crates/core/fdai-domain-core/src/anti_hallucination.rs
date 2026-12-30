// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Native Pure-Rust Anti-Hallucination Guards, Subtractive Rubric Gate, Epistemic 7-Category
//! Claim Classifier, Cross-Authority Adjudicator, and Source-Lineage Echo-Chamber Deduplicator.
//!
//! Enforces FDAI Constitution Principles 4 & 6:
//! - Subtractive-only confidence folding (`min(aggregate_confidence, rubric_min_score)`)
//! - Distinct proposer vs judge publisher requirement (forbids self-grading)
//! - Explicit distinction between `verified_empty` and `incomplete_unverified`
//! - Strict `as_of` cutoff skew enforcement (blocks future-sample leakage)
//! - Always sets `execution_authority = false`.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpistemicClaimCategory7 {
    ObservedProviderFact,
    ExecutedLedgerReceipt,
    DeterministicRuleVerdict,
    StatisticalTemporalInference,
    CounterfactualSimulation,
    ModelCandidateProposal,
    DefaultAssumptionTtl,
}

impl EpistemicClaimCategory7 {
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ObservedProviderFact => "observed_provider_fact",
            Self::ExecutedLedgerReceipt => "executed_ledger_receipt",
            Self::DeterministicRuleVerdict => "deterministic_rule_verdict",
            Self::StatisticalTemporalInference => "statistical_temporal_inference",
            Self::CounterfactualSimulation => "counterfactual_simulation",
            Self::ModelCandidateProposal => "model_candidate_proposal",
            Self::DefaultAssumptionTtl => "default_assumption_ttl",
        }
    }

    #[must_use]
    pub const fn authority_rank(self) -> u8 {
        match self {
            Self::ObservedProviderFact => 7,
            Self::ExecutedLedgerReceipt => 6,
            Self::DeterministicRuleVerdict => 5,
            Self::StatisticalTemporalInference => 4,
            Self::CounterfactualSimulation => 3,
            Self::ModelCandidateProposal => 2,
            Self::DefaultAssumptionTtl => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EpistemicClaim {
    pub claim_id: String,
    pub source_lineage_digest: String,
    pub category: EpistemicClaimCategory7,
    pub age_seconds: u64,
    pub ttl_seconds: Option<u64>,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeduplicatedClaimsReceipt {
    pub unique_claims: Vec<String>,
    pub suppressed_echo_duplicates: usize,
    pub demoted_expired_assumptions: usize,
}

/// Deduplicate echo-chamber alerts sharing the same `source_lineage_digest` and automatically
/// demote TTL-expired default assumptions so derived alert storms cannot inflate sample counts.
#[must_use]
pub fn deduplicate_source_lineage_claims(claims: &[EpistemicClaim]) -> DeduplicatedClaimsReceipt {
    let mut seen_lineages: BTreeSet<&str> = BTreeSet::new();
    let mut unique_claims = Vec::new();
    let mut suppressed_echo_duplicates = 0_usize;
    let mut demoted_expired_assumptions = 0_usize;

    for claim in claims {
        if claim.category == EpistemicClaimCategory7::DefaultAssumptionTtl {
            if let Some(ttl) = claim.ttl_seconds {
                if claim.age_seconds > ttl {
                    demoted_expired_assumptions += 1;
                    continue;
                }
            }
        }
        let lineage = claim.source_lineage_digest.trim();
        if !lineage.is_empty() && !seen_lineages.insert(lineage) {
            suppressed_echo_duplicates += 1;
            continue;
        }
        unique_claims.push(claim.claim_id.clone());
    }

    DeduplicatedClaimsReceipt {
        unique_claims,
        suppressed_echo_duplicates,
        demoted_expired_assumptions,
    }
}

pub const ALLOWED_RUBRIC_CRITERIA: &[&str] = &[
    "faithfulness",
    "evidence_action_alignment",
    "completeness",
    "reasoning_coherence",
];

#[derive(Clone, Debug, PartialEq)]
pub struct SubtractiveRubricResult {
    pub decision: &'static str,
    pub folded_confidence: f64,
    pub rubric_min_score: f64,
    pub reasons: Vec<String>,
    pub execution_authority: bool,
}

/// Strictly subtractive hallucination rubric filter (`confidence = min(agg, min_criterion_score)`).
/// Never raises confidence, rejects self-grading publishers, and fails closed on missing criteria.
#[must_use]
pub fn evaluate_subtractive_rubric(
    aggregate_confidence: f64,
    criterion_scores: &BTreeMap<String, f64>,
    thresholds: &BTreeMap<String, f64>,
    existing_reasons: &[String],
    proposer_publisher: &str,
    judge_publisher: &str,
) -> SubtractiveRubricResult {
    let mut reasons = existing_reasons.to_vec();
    let clamped_agg = if aggregate_confidence.is_finite() {
        aggregate_confidence.clamp(0.0, 1.0)
    } else {
        reasons.push(String::from("rubric_non_finite_aggregate_confidence"));
        return SubtractiveRubricResult {
            decision: "abstain",
            folded_confidence: 0.0,
            rubric_min_score: 0.0,
            reasons,
            execution_authority: false,
        };
    };

    let prop_pub = proposer_publisher.trim();
    let judge_pub = judge_publisher.trim();
    if prop_pub.is_empty() || judge_pub.is_empty() {
        reasons.push(String::from("rubric_publisher_missing"));
        return SubtractiveRubricResult {
            decision: "abstain",
            folded_confidence: 0.0,
            rubric_min_score: 0.0,
            reasons,
            execution_authority: false,
        };
    }
    if prop_pub.eq_ignore_ascii_case(judge_pub) {
        reasons.push(String::from("rubric_judge_shares_proposer_publisher"));
        return SubtractiveRubricResult {
            decision: "abstain",
            folded_confidence: 0.0,
            rubric_min_score: 0.0,
            reasons,
            execution_authority: false,
        };
    }
    if thresholds.is_empty() || criterion_scores.is_empty() {
        reasons.push(String::from("rubric_criteria_missing"));
        return SubtractiveRubricResult {
            decision: "abstain",
            folded_confidence: 0.0,
            rubric_min_score: 0.0,
            reasons,
            execution_authority: false,
        };
    }

    let mut min_score = 1.0_f64;
    let mut failed_any = false;
    for criterion in thresholds.keys().chain(criterion_scores.keys()) {
        if !ALLOWED_RUBRIC_CRITERIA.contains(&criterion.as_str()) {
            reasons.push(format!("rubric_unknown_criterion:{criterion}"));
            failed_any = true;
            min_score = 0.0;
        }
    }
    for (criterion, &min_threshold) in thresholds {
        if !min_threshold.is_finite() {
            reasons.push(format!("rubric_invalid_threshold:{criterion}"));
            failed_any = true;
            min_score = 0.0;
            continue;
        }
        match criterion_scores.get(criterion).copied() {
            Some(score) if score.is_finite() && (0.0..=1.0).contains(&score) => {
                if score < min_score {
                    min_score = score;
                }
                if score < min_threshold {
                    reasons.push(format!("rubric_criterion_below_threshold:{criterion}"));
                    failed_any = true;
                }
            }
            _ => {
                reasons.push(format!("rubric_criterion_missing_or_invalid:{criterion}"));
                failed_any = true;
                min_score = 0.0;
            }
        }
    }

    let folded = clamped_agg.min(min_score);
    let has_disagree = reasons
        .iter()
        .any(|r| r.contains("cross_check_below_quorum") || r.contains("disagree"));
    let decision = if has_disagree {
        "disagree"
    } else if failed_any {
        "fail"
    } else {
        "pass"
    };
    SubtractiveRubricResult {
        decision,
        folded_confidence: folded,
        rubric_min_score: min_score,
        reasons,
        execution_authority: false,
    }
}

/// Strictly subtractive rubric evaluation folded with a Higher-Order Thought (HOT) S1-H2 binding.
///
/// Enforces:
/// - `folded_confidence = min(rubric.folded_confidence, hot_binding.calibrated_confidence)`
/// - Any HOT `misrepresentation_blocked` forces `"abstain"` regardless of base rubric score
/// - Never upgrades a failing/disagreeing rubric decision and always keeps `execution_authority = false`.
#[must_use]
pub fn evaluate_subtractive_rubric_with_hot(
    aggregate_confidence: f64,
    criterion_scores: &BTreeMap<String, f64>,
    thresholds: &BTreeMap<String, f64>,
    existing_reasons: &[String],
    proposer_publisher: &str,
    judge_publisher: &str,
    hot_binding: &crate::higher_order_monitor::HotBindingContract,
) -> SubtractiveRubricResult {
    let mut base = evaluate_subtractive_rubric(
        aggregate_confidence,
        criterion_scores,
        thresholds,
        existing_reasons,
        proposer_publisher,
        judge_publisher,
    );
    if let Err(err) = hot_binding.validate_invariants() {
        base.reasons.push(format!("hot_binding_invalid:{err}"));
        base.folded_confidence = 0.0;
        base.decision = "abstain";
        base.execution_authority = false;
        return base;
    }
    let hot_conf = if hot_binding.calibrated_confidence.is_finite() {
        hot_binding.calibrated_confidence.clamp(0.0, 1.0)
    } else {
        0.0
    };
    base.folded_confidence = base.folded_confidence.min(hot_conf);
    for reason in &hot_binding.reasons {
        if !base.reasons.contains(reason) {
            base.reasons.push(reason.clone());
        }
    }
    if hot_binding.misrepresentation_blocked {
        if !base
            .reasons
            .iter()
            .any(|r| r == "hot_misrepresentation_blocked")
        {
            base.reasons
                .push(String::from("hot_misrepresentation_blocked"));
        }
        base.decision = "abstain";
    } else if !hot_binding.awareness_ignited && base.decision == "pass" {
        base.reasons
            .push(String::from("hot_awareness_not_ignited_subtractive_abstain"));
        base.decision = "abstain";
    }
    base.execution_authority = false;
    base
}

/// Distinguish genuinely empty verified results from incomplete, stale, truncated, or conflicting reads.
pub fn resolve_epistemic_empty(
    row_count: i64,
    source_complete: bool,
    truncated: bool,
    link_coverage_complete: bool,
    stale: bool,
    conflicting: bool,
) -> Result<&'static str, &'static str> {
    if row_count < 0 {
        return Err("row_count MUST be a non-negative integer");
    }
    if conflicting {
        return Ok("conflicting_evidence_withheld");
    }
    if stale {
        return Ok("stale_evidence_unverified");
    }
    if truncated {
        return Ok("truncated_partial");
    }
    if row_count == 0 {
        if source_complete && link_coverage_complete {
            Ok("verified_empty")
        } else {
            Ok("incomplete_unverified_empty")
        }
    } else if source_complete && link_coverage_complete {
        Ok("verified_populated")
    } else {
        Ok("partial_coverage_populated")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossAuthorityResolution {
    pub status: &'static str,
    pub resolved_value: Option<String>,
    pub withheld: bool,
    pub conflicting_sources: Vec<String>,
    pub ceiling: &'static str,
    pub execution_authority: bool,
}

fn authority_tier_rank(source_class: &str) -> u8 {
    match source_class.trim().to_ascii_lowercase().as_str() {
        "provider_observed" | "authoritative_provider" => 4,
        "execution_ledger" | "audit_ledger" => 3,
        "derived" | "projection_owned" => 2,
        "advisory" | "model_proposal" => 1,
        _ => 0,
    }
}

/// Adjudicate observations from multiple authority classes: higher authority wins only if
/// unanimous within the top tier; conflicting same-tier observations fail closed (`contested_withheld`).
#[must_use]
pub fn adjudicate_cross_authority(
    observations: &[(String, String, String)],
) -> CrossAuthorityResolution {
    if observations.is_empty() {
        return CrossAuthorityResolution {
            status: "contested_withheld",
            resolved_value: None,
            withheld: true,
            conflicting_sources: Vec::new(),
            ceiling: "abstain",
            execution_authority: false,
        };
    }
    let mut top_rank = 0_u8;
    for (_, cls, _) in observations {
        let r = authority_tier_rank(cls);
        if r > top_rank {
            top_rank = r;
        }
    }
    let mut top_values: BTreeSet<&str> = BTreeSet::new();
    let mut top_sources: Vec<String> = Vec::new();
    let mut all_values: BTreeSet<&str> = BTreeSet::new();
    for (src, cls, val) in observations {
        let trimmed = val.trim();
        all_values.insert(trimmed);
        if authority_tier_rank(cls) == top_rank {
            top_values.insert(trimmed);
            top_sources.push(src.clone());
        }
    }
    if top_values.len() > 1 || top_rank == 0 {
        return CrossAuthorityResolution {
            status: "contested_withheld",
            resolved_value: None,
            withheld: true,
            conflicting_sources: top_sources,
            ceiling: "abstain",
            execution_authority: false,
        };
    }
    let winner = top_values.into_iter().next().map(String::from);
    let status = if all_values.len() == 1 {
        "agreed"
    } else {
        "subordinated_lower_authority"
    };
    CrossAuthorityResolution {
        status,
        resolved_value: winner,
        withheld: false,
        conflicting_sources: Vec::new(),
        ceiling: if status == "agreed" { "read_verified" } else { "review_lower_conflict" },
        execution_authority: false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsOfCutoffBinding {
    pub accepted: bool,
    pub cutoff: Option<String>,
    pub reason: Option<&'static str>,
}

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Parse an RFC-3339 timestamp (`YYYY-MM-DDTHH:MM:SS[.fff](Z|+HH:MM|-HH:MM)`) into UTC epoch seconds.
#[must_use]
pub fn parse_rfc3339_epoch_secs(ts: &str) -> Option<i64> {
    let s = ts.trim();
    if s.len() < 20 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b't') {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: u32 = s.get(11..13)?.parse().ok()?;
    let min: u32 = s.get(14..16)?.parse().ok()?;
    let sec: u32 = s.get(17..19)?.parse().ok()?;
    if hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let rest = s.get(19..)?;
    let tz_part = if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_end = after_dot
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after_dot.len());
        after_dot.get(frac_end..)?
    } else {
        rest
    };
    let tz_offset_secs: i64 = if tz_part.eq_ignore_ascii_case("Z") {
        0
    } else if tz_part.len() == 6 && (tz_part.starts_with('+') || tz_part.starts_with('-')) {
        let sign = if tz_part.starts_with('+') { 1_i64 } else { -1_i64 };
        let th: i64 = tz_part.get(1..3)?.parse().ok()?;
        let tm: i64 = tz_part.get(4..6)?.parse().ok()?;
        if tz_part.as_bytes()[3] != b':' || th > 23 || tm > 59 {
            return None;
        }
        sign * (th * 3600 + tm * 60)
    } else {
        return None;
    };
    let days = days_from_civil(year, month, day)?;
    let secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3600 + i64::from(min) * 60 + i64::from(sec))?
        .checked_sub(tz_offset_secs)?;
    Some(secs)
}

/// Enforce `requested_as_of <= gateway_now + max_skew_seconds` using exact RFC-3339 epoch seconds.
pub fn bind_as_of_cutoff(
    requested_as_of: &str,
    gateway_now: &str,
    max_skew_seconds: i64,
) -> Result<AsOfCutoffBinding, &'static str> {
    if max_skew_seconds < 1 {
        return Err("max_skew_seconds MUST be a positive integer");
    }
    let req = requested_as_of.trim();
    let now = gateway_now.trim();
    let Some(now_secs) = parse_rfc3339_epoch_secs(now) else {
        return Ok(AsOfCutoffBinding {
            accepted: false,
            cutoff: None,
            reason: Some("gateway_clock_invalid"),
        });
    };
    if req.is_empty() {
        return Ok(AsOfCutoffBinding {
            accepted: true,
            cutoff: Some(now.to_string()),
            reason: None,
        });
    }
    let Some(req_secs) = parse_rfc3339_epoch_secs(req) else {
        return Ok(AsOfCutoffBinding {
            accepted: false,
            cutoff: None,
            reason: Some("requested_as_of_invalid_rfc3339"),
        });
    };
    if req_secs > now_secs.saturating_add(max_skew_seconds) {
        return Ok(AsOfCutoffBinding {
            accepted: false,
            cutoff: None,
            reason: Some("requested_as_of_exceeds_gateway_now"),
        });
    }
    Ok(AsOfCutoffBinding {
        accepted: true,
        cutoff: Some(req.to_string()),
        reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtractive_rubric_never_raises_confidence_and_blocks_self_grading() {
        let mut scores = BTreeMap::new();
        scores.insert(String::from("faithfulness"), 0.95);
        scores.insert(String::from("completeness"), 0.88);
        let mut thresholds = BTreeMap::new();
        thresholds.insert(String::from("faithfulness"), 0.80);
        thresholds.insert(String::from("completeness"), 0.80);

        let pass = evaluate_subtractive_rubric(0.75, &scores, &thresholds, &[], "openai", "anthropic");
        assert_eq!(pass.decision, "pass");
        assert!((pass.folded_confidence - 0.75).abs() < 1e-9);
        assert!(!pass.execution_authority);

        let same_pub = evaluate_subtractive_rubric(0.95, &scores, &thresholds, &[], "openai", "OpenAI");
        assert_eq!(same_pub.decision, "abstain");
        assert_eq!(same_pub.folded_confidence, 0.0);

        scores.insert(String::from("completeness"), 0.40);
        let fail = evaluate_subtractive_rubric(0.95, &scores, &thresholds, &[], "openai", "anthropic");
        assert_eq!(fail.decision, "fail");
        assert!((fail.folded_confidence - 0.40).abs() < 1e-9);
    }

    #[test]
    fn subtractive_rubric_with_hot_abstain_and_monotone_clamp() {
        use crate::higher_order_monitor::{bind_higher_order_thought, evaluate_pre_reasoning_meta};

        let mut scores = BTreeMap::new();
        scores.insert(String::from("faithfulness"), 0.95);
        scores.insert(String::from("completeness"), 0.90);
        let mut thresholds = BTreeMap::new();
        thresholds.insert(String::from("faithfulness"), 0.80);
        thresholds.insert(String::from("completeness"), 0.80);

        let pre = evaluate_pre_reasoning_meta("s1-rubric", 2, 4, 1, 4, 0.15, 1);
        let blocked = bind_higher_order_thought(&pre, 0.92, 0.20, 0.42, 0.15, 1);
        let res = evaluate_subtractive_rubric_with_hot(
            0.90,
            &scores,
            &thresholds,
            &[],
            "openai",
            "anthropic",
            &blocked,
        );
        assert_eq!(res.decision, "abstain");
        assert!(res.folded_confidence <= 0.35);
        assert!(!res.execution_authority);
    }

    #[test]
    fn epistemic_dedup_empty_posture_and_authority_adjudication_work() -> Result<(), &'static str> {
        let claims = vec![
            EpistemicClaim {
                claim_id: String::from("c1"),
                source_lineage_digest: String::from("sha256:aaa"),
                category: EpistemicClaimCategory7::ObservedProviderFact,
                age_seconds: 10,
                ttl_seconds: None,
                value: String::from("degraded"),
            },
            EpistemicClaim {
                claim_id: String::from("c2"),
                source_lineage_digest: String::from("sha256:aaa"),
                category: EpistemicClaimCategory7::ObservedProviderFact,
                age_seconds: 10,
                ttl_seconds: None,
                value: String::from("degraded"),
            },
            EpistemicClaim {
                claim_id: String::from("c3"),
                source_lineage_digest: String::from("sha256:bbb"),
                category: EpistemicClaimCategory7::DefaultAssumptionTtl,
                age_seconds: 500,
                ttl_seconds: Some(60),
                value: String::from("healthy"),
            },
        ];
        let dedup = deduplicate_source_lineage_claims(&claims);
        assert_eq!(dedup.unique_claims, vec![String::from("c1")]);
        assert_eq!(dedup.suppressed_echo_duplicates, 1);
        assert_eq!(dedup.demoted_expired_assumptions, 1);

        assert_eq!(resolve_epistemic_empty(0, true, false, true, false, false)?, "verified_empty");
        assert_eq!(resolve_epistemic_empty(0, false, false, true, false, false)?, "incomplete_unverified_empty");

        let obs = vec![
            (String::from("arm"), String::from("provider_observed"), String::from("stopped")),
            (String::from("cache"), String::from("advisory"), String::from("running")),
        ];
        let res = adjudicate_cross_authority(&obs);
        assert_eq!(res.status, "subordinated_lower_authority");
        assert_eq!(res.resolved_value.as_deref(), Some("stopped"));

        let future = bind_as_of_cutoff("2026-12-01T00:00:00Z", "2026-11-29T00:00:00Z", 60)?;
        assert!(!future.accepted);
        Ok(())
    }
}
