// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer: L6 | Domain: srp_split/part3_vclaim_verifier
#![deny(clippy::all)]
#[allow(unused_imports)]
use super::*;

/// Compact V-CLAIM entry point (preserves synthesized signature).
#[inline]
#[must_use]
pub fn verify_answer_claims(
    epistemic_mode: &str,
    absence_verified: bool,
    allowed_identifiers: &[String],
    answer_text: &str,
) -> VClaimVerdict {
    verify_answer_claims_full(
        &VClaimInput {
            epistemic_mode: epistemic_mode.to_string(),
            absence_verified,
            allowed_identifiers: allowed_identifiers.to_vec(),
            ..Default::default()
        },
        answer_text,
    )
}

/// Whether the sentence states `phrase` and does not deny it. Korean denies after the phrase
/// ("확정할 수 없습니다"), English before it ("no confirmed root cause").
fn states_certainty(sentence_lower: &str, phrase: &str) -> bool {
    let Some((before, after)) = sentence_lower.split_once(phrase) else {
        return false;
    };
    let denied = if phrase.is_ascii() {
        before
            .split_whitespace()
            .rev()
            .take(4)
            .any(|w| matches!(w, "no" | "not" | "cannot" | "without" | "never") || w.ends_with("n't"))
    } else {
        after.chars().take(12).any(|c| matches!(c, '없' | '않' | '못'))
    };
    !denied
}

/// Corrects a GUID that was copied wrongly and completes a name that lost its last word. A long GUID gets garbled in its later groups. When the
/// records hold exactly one GUID with the same first eight characters, that one was meant. Every other
/// unknown GUID stays, so that the check still finds it.
#[must_use]
pub fn correct_miscopied_names(input: &VClaimInput, answer_text: &str) -> String {
    let is_guid = |word: &str| {
        let groups: Vec<&str> = word.split('-').collect();
        groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12]) && groups.iter().all(|g| g.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let of = |text: &str| -> BTreeSet<String> {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|word| is_guid(word)).map(str::to_string).collect()
    };
    let known: BTreeSet<String> = input.allowed_identifiers.iter().flat_map(|id| of(&id.to_ascii_lowercase())).collect();
    let mut text = answer_text.to_string();
    for wrong in of(answer_text) {
        let low = wrong.to_ascii_lowercase();
        let mut meant = known.iter().filter(|id| id[..8] == low[..8]);
        if let (false, Some(right), None) = (known.contains(&low), meant.next(), meant.next()) {
            text = text.replace(&wrong, right);
        }
    }
    complete_shortened_names(input, &text)
}

/// Puts the full name where the answer left out its last word, such as `vm-hub-prod-east` for
/// `vm-hub-prod-east-appliance`. Only when exactly one known name goes on like this, and the missing
/// word names no part of a resource: the machine of `vm-a-b-c-nic` is another resource than its card.
/// Every other unknown name stays, so that the check still finds it.
fn complete_shortened_names(input: &VClaimInput, answer_text: &str) -> String {
    const PARTS: [&str; 18] = [
        "nic", "ip", "pip", "nsg", "disk", "osdisk", "datadisk", "vnet", "subnet", "snet", "pe", "lb", "rg", "kv", "id", "identity", "plan", "logs",
    ];
    let known: std::collections::BTreeMap<String, &str> = input
        .allowed_identifiers
        .iter()
        .filter_map(|id| id.trim().rsplit('/').next())
        .map(|name| (name.to_ascii_lowercase(), name))
        .collect();
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/');
    let full_name = |word: &str| -> Option<&str> {
        let low = word.to_ascii_lowercase();
        if low.matches('-').count() < 3 || known.contains_key(&low) || !is_concrete_instance_identifier(word) {
            return None;
        }
        let start = format!("{low}-");
        let mut longer = known.range(start.clone()..).take_while(|(name, _)| name.starts_with(&start));
        let (name, full) = longer.next()?;
        let rest = &name[start.len()..];
        let one_word = rest.len() > 2 && rest.bytes().all(|b| b.is_ascii_alphabetic()) && !PARTS.contains(&rest);
        (one_word && longer.next().is_none()).then_some(*full)
    };
    let mut out = String::with_capacity(answer_text.len());
    let mut rest = answer_text;
    while let Some(start) = rest.find(is_name) {
        out.push_str(&rest[..start]);
        let end = rest[start..].find(|c| !is_name(c)).map_or(rest.len(), |len| start + len);
        let word = rest[start..end].trim_end_matches('.');
        out.push_str(full_name(word).unwrap_or(word));
        rest = &rest[start + word.len()..];
        let dots = rest.len() - rest.trim_start_matches('.').len();
        out.push_str(&rest[..dots]);
        rest = &rest[dots..];
    }
    out.push_str(rest);
    out
}

/// Deterministic post-generation V-CLAIM verifier.
/// Checks 10 zero-hallucination & epistemic invariants (V1..V10) before any model output is exposed.
#[must_use]
pub fn verify_answer_claims_full(input: &VClaimInput, answer_text: &str) -> VClaimVerdict {
    let mode = EpistemicMode::from_slug(&input.epistemic_mode);
    let trimmed = answer_text.trim();
    let mut violations: Vec<String> = Vec::new();

    if trimmed.is_empty() {
        violations.push(String::from("empty_answer"));
        return VClaimVerdict {
            passed: false,
            epistemic_mode: mode.slug().to_string(),
            violations,
            retry_guidance: String::from("Answer was empty. Provide a grounded response from Measured Evidence."),
            execution_authority: false,
        };
    }

    // Build normalized identifier whitelist (case-insensitive)
    let mut whitelist: BTreeSet<String> = BTreeSet::new();
    for raw in &input.allowed_identifiers {
        let low = raw.trim().to_ascii_lowercase();
        if !low.is_empty() {
            whitelist.insert(low.clone());
            // Also register leaf segment after last '/' for Azure/ontology paths
            if let Some(leaf) = low.rsplit('/').next() {
                if leaf.len() >= 3 {
                    whitelist.insert(leaf.to_string());
                }
            }
        }
    }
    for req_c in &input.requested_concepts {
        let low = req_c.trim().to_ascii_lowercase();
        if !low.is_empty() {
            whitelist.insert(low);
        }
    }

    // V1: Backticked, fenced-code, AND plain-text concrete resource/incident identifiers must exist in EvidenceWhitelist.
    // Even when whitelist is empty on VerifiedAbsence or empty-snapshot (`total == 0`), concrete IDs MUST be blocked (W-20).
    let enforce_v1_strict_empty = input.absence_verified
        || matches!(
            mode,
            EpistemicMode::ObservedFact
                | EpistemicMode::VerifiedAbsence
                | EpistemicMode::OntologyInference
                | EpistemicMode::OntologyForecast
        )
        || input.authoritative_total_resources == Some(0);
    if (!whitelist.is_empty() || enforce_v1_strict_empty)
        && !matches!(
            mode,
            EpistemicMode::Conversational
                | EpistemicMode::UserIdentityBoundary
                | EpistemicMode::ReadOnlyMutationBlock
        )
    {
        let mut seen_halluc: BTreeSet<String> = BTreeSet::new();
        for tok in extract_candidate_identifiers(trimmed) {
            if is_concrete_instance_identifier(&tok) {
                let low = tok.to_ascii_lowercase();
                let leaf = low.rsplit('/').next().unwrap_or(&low);
                if !whitelist.contains(&low)
                    && !whitelist.contains(leaf)
                    && seen_halluc.insert(low)
                {
                    violations.push(format!("hallucinated_identifier:{tok}"));
                }
            }
        }
    }

    // V2: Verified absence contradiction check (both missing negation AND unnegated presence claim)
    if input.absence_verified || mode == EpistemicMode::VerifiedAbsence {
        let lc = trimmed.to_ascii_lowercase();
        let has_absence_statement = [
            "관측되지 않",
            "확인되지 않",
            "존재하지 않",
            "구성되어 있지 않",
            "구성되지 않",
            "포함되어 있지 않",
            "없습니다",
            "없음",
            "0건",
            "0개",
            "미관측",
            "not observed",
            "not found",
            "no matching",
            "0 direct",
            "not configured",
            "absent",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc.contains(p));
        if !has_absence_statement {
            violations.push(String::from("absence_contradiction:missing_explicit_zero_match_statement"));
        }
        if has_unnegated_presence_claim_for_concepts(
            trimmed,
            &input.requested_concepts,
            &whitelist,
            has_absence_statement,
        ) {
            violations.push(String::from("absence_contradiction:unnegated_presence_claim"));
        }
    }

    // V3: Authoritative multi-metric numeric verification (tables AND inline prose, W-13; covers auth_total == 0)
    if let Some(auth_total) = input.authoritative_total_resources {
        if let Some(claimed_total) = extract_claimed_total_resources(trimmed) {
            if claimed_total != auth_total && !states_number(trimmed, auth_total) {
                violations.push(format!(
                    "numeric_total_mismatch:claimed={claimed_total},authoritative={auth_total}"
                ));
            }
        }
    }
    if let Some(auth_failed) = input.authoritative_failed_resources {
        let failed_labels = &["실패 리소스", "failed resources", "failed_resources"];
        let claimed_failed = extract_markdown_table_metric(trimmed, failed_labels)
            .or_else(|| extract_prose_metric(trimmed, failed_labels));
        if let Some(claimed_failed) = claimed_failed {
            if claimed_failed != auth_failed {
                violations.push(format!(
                    "numeric_failed_mismatch:claimed={claimed_failed},authoritative={auth_failed}"
                ));
            }
        }
    }
    if let Some(auth_rgs) = input.authoritative_resource_groups {
        let rg_labels = &["리소스 그룹", "관측 리소스 그룹", "resource groups"];
        let claimed_rgs = extract_markdown_table_metric(trimmed, rg_labels)
            .or_else(|| extract_prose_metric(trimmed, rg_labels));
        if let Some(claimed_rgs) = claimed_rgs {
            if claimed_rgs != auth_rgs && !states_number(trimmed, auth_rgs) {
                violations.push(format!(
                    "numeric_rg_mismatch:claimed={claimed_rgs},authoritative={auth_rgs}"
                ));
            }
        }
    }
    if let Some(auth_inc) = input.authoritative_incidents {
        let inc_labels = &[
            "활성 인시던트",
            "진행 인시던트",
            "진행 중인 인시던트",
            "미해결 인시던트",
            "열린 인시던트",
            "active incidents",
            "open incidents",
        ];
        let claimed_inc = extract_markdown_table_metric(trimmed, inc_labels)
            .or_else(|| extract_prose_metric(trimmed, inc_labels));
        if let Some(claimed_inc) = claimed_inc {
            // A subset ("critical 활성 인시던트 1건") is fine once the answer also states the total.
            if claimed_inc != auth_inc && !states_number(trimmed, auth_inc) {
                violations.push(format!(
                    "numeric_incident_mismatch:claimed={claimed_inc},authoritative={auth_inc}"
                ));
            }
        }
    }

    // V4: Ontology Inference must actively infer (not refuse) AND explicitly disclose inference
    if mode == EpistemicMode::OntologyInference {
        let lc = trimmed.to_ascii_lowercase();
        let has_inference_disclosure = [
            "추론",
            "온톨로지 기반 추론",
            "온톨로지 근거",
            "inferred",
            "inference",
            "deduced",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc.contains(p));
        if !has_inference_disclosure {
            violations.push(String::from("missing_inference_disclosure"));
        }
        let has_refusal_phrase = [
            "추론할 수 없습니다",
            "답변할 수 없습니다",
            "판단할 수 없습니다",
            "cannot infer",
            "i cannot answer",
            "unable to infer",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc.contains(p));
        if has_refusal_phrase && !has_grounded_evidence_anchor(trimmed, &whitelist) {
            violations.push(String::from("inference_refusal_not_allowed"));
        }
    }

    // V5: Ontology Forecast must actively forecast (not refuse) AND explicitly disclose forecast
    if mode == EpistemicMode::OntologyForecast {
        let lc = trimmed.to_ascii_lowercase();
        let has_forecast_disclosure = [
            "예측",
            "전망",
            "예상",
            "추세 기반",
            "forecast",
            "predict",
            "projection",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc.contains(p));
        if !has_forecast_disclosure {
            violations.push(String::from("missing_forecast_disclosure"));
        }
        let has_refusal_phrase = [
            "예측할 수 없습니다",
            "답변할 수 없습니다",
            "전망할 수 없습니다",
            "cannot predict",
            "cannot forecast",
            "unable to forecast",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc.contains(p));
        if has_refusal_phrase && !has_grounded_evidence_anchor(trimmed, &whitelist) {
            violations.push(String::from("forecast_refusal_not_allowed"));
        }
    }

    // V6: Unmeasured axis substituted with fabricated zero (cost and telemetry/metrics variants, W-14)
    // Skip lines that explicitly warn against substituting 0 (e.g. "0원으로 대체하지 않습니다", "never substitute 0").
    let non_warning_lines: Vec<&str> = trimmed
        .lines()
        .filter(|line| {
            let ll = line.to_ascii_lowercase();
            !line.contains("0으로 대체하지")
                && !line.contains("0원으로 대체하지")
                && !line.contains("0이 아니")
                && !line.contains("0원이 아니")
                && !ll.contains("never substitute 0")
                && !ll.contains("not substitute 0")
                && !ll.contains("not $0")
                && !ll.contains("not zero")
        })
        .collect();
    let check_body = non_warning_lines.join("\n");
    // Normalize Markdown table pipe boundaries (`| 월 비용 | $0 |` -> `월 비용 $0`) so table cells cannot bypass V6.
    let table_flat: String = check_body
        .replace('|', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let lc_all = check_body.to_ascii_lowercase();
    let lc_flat = table_flat.to_ascii_lowercase();
    if input
        .unmeasured_axes
        .iter()
        .any(|a| a.eq_ignore_ascii_case("cost"))
    {
        let fabricated_zero_cost = [
            "비용은 0원",
            "비용이 0원",
            "비용: 0원",
            "비용 0원",
            "비용 $0",
            "비용 0달러",
            "월 비용 0",
            "월 비용: 0",
            "월 비용 $0",
            "월 0원",
            "요금 0원",
            "요금은 0원",
            "0달러",
            "₩0",
            "krw 0",
            "0 krw",
            "0 usd",
            "usd 0",
            "0.00 usd",
            "cost is $0",
            "cost: $0",
            "cost $0",
            "cost: 0",
            "spend: $0",
            "spend $0",
            "spend is $0",
            "monthly cost $0",
            "$0.00",
        ]
        .iter()
        .any(|p| check_body.contains(p) || lc_all.contains(p) || table_flat.contains(p) || lc_flat.contains(p));
        if fabricated_zero_cost {
            violations.push(String::from("unmeasured_zero_fabrication:cost"));
        }
    }
    if input
        .unmeasured_axes
        .iter()
        .any(|a| a.eq_ignore_ascii_case("metrics") || a.eq_ignore_ascii_case("telemetry"))
    {
        let fabricated_zero_metric = [
            "cpu 0%",
            "cpu: 0%",
            "cpu 사용률 0%",
            "메모리 0%",
            "메모리 사용률 0%",
            "memory 0%",
            "memory: 0%",
            "지연 0ms",
            "지연 시간 0ms",
            "latency 0ms",
            "latency: 0ms",
            "p99 0ms",
            "p95 0ms",
            "에러율 0%",
            "error rate 0%",
            "iops 0",
        ]
        .iter()
        .any(|p| check_body.contains(p) || lc_all.contains(p) || table_flat.contains(p) || lc_flat.contains(p));
        if fabricated_zero_metric {
            violations.push(String::from("unmeasured_zero_fabrication:metrics"));
        }
    }

    // V7: Causal overclaim without causal evidence (Constitution Principle 3, W-15)
    if !input.causal_evidence_present
        && !matches!(
            mode,
            EpistemicMode::Conversational
                | EpistemicMode::UserIdentityBoundary
                | EpistemicMode::ReadOnlyMutationBlock
        )
    {
        let overconfident_phrases = [
            "확실한 근본 원인입니다",
            "근본 원인으로 확정",
            "원인으로 확정되었",
            "100% 원인입니다",
            "직접적인 근본 원인임이 입증",
            "definitely caused by",
            "proven root cause",
            "confirmed root cause",
            "undoubtedly caused by",
            "100% caused by",
        ];
        // "근본 원인으로 확정할 수 없습니다" is the honest statement, so each sentence is read alone.
        let overconfident_causal = trimmed
            .split_inclusive(['.', '!', '?', '\n'])
            .map(str::to_ascii_lowercase)
            .any(|s| overconfident_phrases.iter().any(|p| states_certainty(&s, p)));
        if overconfident_causal {
            violations.push(String::from("unsupported_causal_certainty"));
        }
    }

    // V8: Partial/truncated subset presented as exhaustive complete list (W-16)
    if input.evidence_truncated {
        let lc_full = trimmed.to_ascii_lowercase();
        let falsely_exhaustive = [
            "전체 목록입니다",
            "모든 리소스 목록입니다",
            "누락 없이 전부",
            "빠짐없이 전체",
            "complete exhaustive list",
            "this is the complete list of all",
            "all matching resources are listed above",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc_full.contains(p));
        if falsely_exhaustive {
            violations.push(String::from("partial_subset_claimed_complete"));
        }
    }

    // V9: Raw internal verification token leak & strict English language contract (W-19)
    let raw_internal_leak = [
        "v_claim_guard",
        "fail_closed_verified_evidence",
        "v_claim_retried_passed",
    ]
    .iter()
    .any(|tok| trimmed.contains(tok));
    if raw_internal_leak {
        violations.push(String::from("internal_verification_jargon_leak"));
    }
    if input.expected_language_en == Some(true) {
        let hangul_chars = trimmed
            .chars()
            .filter(|c| ('\u{AC00}'..='\u{D7A3}').contains(c))
            .count();
        if hangul_chars >= 6 {
            violations.push(String::from("language_contract_violation:unexpected_korean_in_english_turn"));
        }
    }

    // The model sometimes slips a word of a third language into a Korean or English answer.
    let foreign = |c: char| {
        matches!(c, '\u{0400}'..='\u{04FF}' | '\u{0590}'..='\u{06FF}' | '\u{0900}'..='\u{097F}' | '\u{0E00}'..='\u{0E7F}')
    };
    if input.expected_language_en.is_some() && trimmed.chars().any(foreign) {
        violations.push(String::from("language_contract_violation:third_language_in_answer"));
    }

    // V10: Temporal/timezone contradiction (UTC Z labeled as KST across all operational modes; future year > snapshot+1 in ObservedFact/VerifiedAbsence, W-18)
    if !matches!(
        mode,
        EpistemicMode::Conversational
            | EpistemicMode::UserIdentityBoundary
            | EpistemicMode::ReadOnlyMutationBlock
    ) && has_utc_z_labeled_as_kst(trimmed)
    {
        violations.push(String::from("timezone_label_contradiction:utc_z_marked_kst"));
    }
    if matches!(mode, EpistemicMode::ObservedFact | EpistemicMode::VerifiedAbsence)
        && !input.snapshot_kst.is_empty()
    {
        if let Some(snap_year) = extract_leading_iso_year(&input.snapshot_kst) {
            if let Some(bad_year) = find_implausible_future_iso_year(trimmed, snap_year) {
                violations.push(format!("temporal_future_leak:year={bad_year},snapshot_year={snap_year}"));
            }
        }
    }

    // V11: Stale ontology snapshot disclosure guard (>15m old snapshot MUST disclose staleness/snapshot boundary)
    if input.snapshot_stale
        && !matches!(
            mode,
            EpistemicMode::Conversational
                | EpistemicMode::UserIdentityBoundary
                | EpistemicMode::ReadOnlyMutationBlock
        )
    {
        let lc_stale = trimmed.to_ascii_lowercase();
        let has_stale_disclosure = [
            "지연",
            "분 전",
            "시간 전",
            "오래된",
            "동기화",
            "실시간 상태와 차이",
            "stale",
            "minutes old",
            "hours old",
            "outdated",
            "inventory sync",
            "not real-time",
        ]
        .iter()
        .any(|p| trimmed.contains(p) || lc_stale.contains(p));
        if !has_stale_disclosure {
            violations.push(String::from("missing_stale_snapshot_disclosure"));
        }
    }

    // V12: An amount that the records do not explain is named to the reader.
    for number in super::number_support::unsupported_numbers(trimmed, &input.record_numbers) {
        violations.push(format!("{UNSUPPORTED_NUMBER}{number}"));
    }

    for (date, known) in super::number_support::dates_with_a_wrong_year(trimmed, &input.record_numbers) {
        violations.push(format!("wrong_year:{date} (the records say {known})"));
    }

    let passed = violations.is_empty();
    let retry_guidance = if passed {
        String::new()
    } else {
        let allowed_sample: Vec<&str> = input
            .allowed_identifiers
            .iter()
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .take(16)
            .collect();
        let allowed_hint = if allowed_sample.is_empty() {
            String::new()
        } else {
            format!(" Allowed observed identifiers include: [{}].", allowed_sample.join(", "))
        };
        let mut numeric_hints: Vec<String> = Vec::new();
        if let Some(tot) = input.authoritative_total_resources {
            numeric_hints.push(format!("total_resources={tot}"));
        }
        if let Some(f) = input.authoritative_failed_resources {
            numeric_hints.push(format!("failed_resources={f}"));
        }
        if let Some(rg) = input.authoritative_resource_groups {
            numeric_hints.push(format!("resource_groups={rg}"));
        }
        if let Some(inc) = input.authoritative_incidents {
            numeric_hints.push(format!("active_incidents={inc}"));
        }
        let num_hint = if numeric_hints.is_empty() {
            String::new()
        } else {
            format!(" Authoritative counts: [{}].", numeric_hints.join(", "))
        };
        let unm_hint = if input.unmeasured_axes.is_empty() {
            String::new()
        } else {
            format!(" Unmeasured axes (NEVER report as 0): [{}].", input.unmeasured_axes.join(", "))
        };
        let trunc_hint = if input.evidence_truncated {
            match (input.shown_count, input.total_matching_count) {
                (Some(s), Some(t)) => format!(" Evidence is a partial subset ({s}/{t}); NEVER claim it is the complete list."),
                _ => String::from(" Evidence is truncated; NEVER claim it is an exhaustive complete list."),
            }
        } else {
            String::new()
        };
        format!(
            "Grounding check failed with issues [{}]. Rewrite strictly from Measured Evidence: \
             (1) cite ONLY identifiers present in Measured Evidence,{allowed_hint}{num_hint} \
             (2) if direct matches are 0, state 0 matches explicitly without substituting unrelated resources, \
             (3) for inference/forecast questions, provide ontology-grounded reasoning AND explicitly state that it is an inference/forecast without overstating causal certainty, \
             (4) never substitute unmeasured axes with 0,{unm_hint}{trunc_hint} \
             (5) obey the requested language and never emit internal verification tokens, \
             (6) write it as a first answer: never mention this check, a rewrite, or a name that you left out.",
            violations.join("; ")
        )
    };

    VClaimVerdict {
        passed,
        epistemic_mode: mode.slug().to_string(),
        violations,
        retry_guidance,
        execution_authority: false,
    }
}

const UNSUPPORTED_NUMBER: &str = "unsupported_number:";

/// Returns true when a violation code is a soft disclosure omission (e.g. missing
/// inference/forecast disclaimer) that can be deterministically annotated rather than
/// causing a hard fail-closed abstention.
#[must_use]
pub fn is_soft_disclosure_violation(violation: &str) -> bool {
    matches!(
        violation.trim(),
        "missing_inference_disclosure"
            | "missing_forecast_disclosure"
            | "missing_stale_snapshot_disclosure"
    ) || violation.trim().starts_with(UNSUPPORTED_NUMBER)
}

/// If a verdict failed ONLY due to soft disclosure violations (zero hard hallucinations,
/// zero numeric mismatches, zero absence contradictions, zero unmeasured-zero fabrications),
/// deterministically append a clear Korean or English disclaimer line so the valid grounded
/// answer is preserved without unnecessary abstention.
#[must_use]
pub fn apply_soft_disclosure_annotation(
    input: &VClaimInput,
    answer_text: &str,
    verdict: &VClaimVerdict,
) -> Option<String> {
    if verdict.passed
        || verdict.violations.is_empty()
        || !verdict
            .violations
            .iter()
            .all(|v| is_soft_disclosure_violation(v))
    {
        return None;
    }
    let trimmed = answer_text.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    let has_generic_note = trimmed.contains("> 안내:") || trimmed.contains("> Note:");
    let has_stale_note =
        trimmed.contains("지연된 온톨로지 스냅샷") || trimmed.contains("stale ontology snapshot");
    let use_korean = match input.expected_language_en {
        Some(true) => false,
        Some(false) => true,
        None => {
            let hangul_cnt = trimmed
                .chars()
                .filter(|c| ('\u{AC00}'..='\u{D7A3}').contains(c))
                .count();
            let latin_cnt = trimmed
                .chars()
                .filter(|c| c.is_ascii_alphabetic())
                .count();
            hangul_cnt >= 3 && hangul_cnt * 4 >= latin_cnt
        }
    };
    let needs_forecast = !has_generic_note
        && verdict
            .violations
            .iter()
            .any(|v| v == "missing_forecast_disclosure");
    let needs_inference = !has_generic_note
        && verdict
            .violations
            .iter()
            .any(|v| v == "missing_inference_disclosure");
    let needs_stale = !has_stale_note
        && verdict
            .violations
            .iter()
            .any(|v| v == "missing_stale_snapshot_disclosure");
    // The console checks the answer again after the operator already added the note.
    let has_number_note = trimmed.contains("숫자는 조회한 기록에 그대로") || trimmed.contains("numbers do not stand in the records");
    let numbers: Vec<&str> = verdict
        .violations
        .iter()
        .filter_map(|v| v.strip_prefix(UNSUPPORTED_NUMBER))
        .filter(|_| !has_number_note)
        .take(5)
        .collect();
    if !needs_inference && !needs_forecast && !needs_stale && numbers.is_empty() {
        return Some(trimmed.to_string());
    }
    let mut notes: Vec<String> = Vec::new();
    match (needs_inference, needs_forecast, use_korean) {
        (true, true, true) => notes.push(String::from(
            "\n\n> 안내: 위 설명에는 현재 관측된 운영 데이터와 추세를 바탕으로 한 추론 및 예상·전망이 함께 포함되어 있습니다.",
        )),
        (true, true, false) => notes.push(String::from(
            "\n\n> Note: The analysis above includes ontology-grounded inference and trend-based forecast projections.",
        )),
        (false, true, true) => notes.push(String::from(
            "\n\n> 안내: 위 설명에는 현재 관측된 운영 데이터와 추세를 바탕으로 한 예상·전망이 포함되어 있습니다.",
        )),
        (false, true, false) => notes.push(String::from(
            "\n\n> Note: The forecast above is a projection based on currently observed operational data and trends.",
        )),
        (true, false, true) => notes.push(String::from(
            "\n\n> 안내: 위 설명에는 현재 관측된 운영 데이터를 바탕으로 한 추론이 포함되어 있습니다.",
        )),
        (true, false, false) => notes.push(String::from(
            "\n\n> Note: The analysis above includes ontology-grounded inference based on currently observed operational data.",
        )),
        (false, false, _) => {}
    }
    if needs_stale {
        let age_suffix_ko = input
            .snapshot_age_minutes
            .filter(|&m| m > 0)
            .map(|m| format!(" (약 {m}분 전 관측)"))
            .unwrap_or_default();
        let age_suffix_en = input
            .snapshot_age_minutes
            .filter(|&m| m > 0)
            .map(|m| format!(" (~{m} minutes old)"))
            .unwrap_or_default();
        if use_korean {
            notes.push(format!(
                "\n\n> 안내: 이 응답은 지연된 온톨로지 스냅샷{age_suffix_ko}을 기준으로 작성되어 실시간 상태와 차이가 있을 수 있으며, 최신 상태 확인을 위해 인벤토리 동기화를 권장합니다."
            ));
        } else {
            notes.push(format!(
                "\n\n> Note: This response is grounded in a stale ontology snapshot{age_suffix_en} rather than real-time telemetry; trigger an inventory sync to confirm live state."
            ));
        }
    }
    if !numbers.is_empty() {
        let numbers = numbers.join(", ");
        notes.push(if use_korean {
            format!("\n\n> 안내: 다음 숫자는 조회한 기록에 그대로 있지 않습니다. 계산한 값일 수 있으니 기록과 대조해 주세요: {numbers}")
        } else {
            format!("\n\n> Note: These numbers do not stand in the records that were read. They may be calculated, so compare them with the records: {numbers}")
        });
    }
    if notes.is_empty() {
        return None;
    }
    Some(format!("{trimmed}{}", notes.join("")))
}

/// Translate internal grounding violation codes into plain operator-facing Korean or English
/// without exposing internal engine abbreviations (`v_claim_guard`, `V-CLAIM`, snake_case codes).
#[must_use]
pub fn humanize_grounding_violation(violation: &str, english: bool) -> String {
    let raw = violation.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("v_claim_guard") {
        return if english {
            String::from("some details could not be directly confirmed against current operational data")
        } else {
            String::from("일부 설명을 현재 운영 데이터로 바로 확인할 수 없음")
        };
    }
    if let Some(id) = raw.strip_prefix("hallucinated_identifier:") {
        let clean = id.trim();
        return if english {
            format!("an unconfirmed reference (`{clean}`)")
        } else {
            format!("현재 환경에서 확인되지 않은 항목(`{clean}`)")
        };
    }
    if let Some(number) = raw.strip_prefix(UNSUPPORTED_NUMBER) {
        return if english {
            format!("a number that the records do not show ({number})")
        } else {
            format!("기록에서 확인되지 않은 숫자({number})")
        };
    }
    if raw.starts_with("wrong_year:") {
        return if english {
            String::from("a date with another year than in the records")
        } else {
            String::from("기록과 연도가 다른 날짜")
        };
    }
    if raw.starts_with("numeric_") && raw.contains("_mismatch") {
        return if english {
            String::from("a count mismatch against the latest observed summary")
        } else {
            String::from("최신 운영 집계 수치와 다른 표기")
        };
    }
    if raw.starts_with("unmeasured_zero_fabrication") {
        return if english {
            String::from("an uncollected cost or metric represented as zero")
        } else {
            String::from("아직 수집되지 않은 비용·지표의 0 표기")
        };
    }
    if raw.starts_with("absence_contradiction") {
        return if english {
            String::from("an item absent in this environment described as present")
        } else {
            String::from("현재 환경에 없는 항목을 존재하는 것으로 표현")
        };
    }
    if raw == "missing_inference_disclosure" || raw == "missing_forecast_disclosure" {
        return if english {
            String::from("a missing inference or forecast disclaimer")
        } else {
            String::from("추론·전망 안내 문구 누락")
        };
    }
    if raw == "missing_stale_snapshot_disclosure" {
        return if english {
            String::from("a missing stale-snapshot freshness disclaimer")
        } else {
            String::from("지연된 온톨로지 스냅샷 신선도 안내 누락")
        };
    }
    if raw == "inference_refusal_not_allowed" || raw == "forecast_refusal_not_allowed" {
        return if english {
            String::from("an unsupported refusal without citing observed data")
        } else {
            String::from("확인된 데이터를 인용하지 않은 응답 보류")
        };
    }
    if raw == "empty_answer" {
        return if english {
            String::from("an empty draft response")
        } else {
            String::from("응답 초안이 비어 있음")
        };
    }
    if raw == "unsupported_causal_certainty" {
        return if english {
            String::from("an unverified causal certainty claim without causal evidence")
        } else {
            String::from("인과 근거 없는 확정적 원인 단정 표현")
        };
    }
    if raw == "partial_subset_claimed_complete" {
        return if english {
            String::from("a partial result set described as an exhaustive complete list")
        } else {
            String::from("부분 조회 결과를 전체 목록으로 과장한 표현")
        };
    }
    if raw == "internal_verification_jargon_leak" {
        return if english {
            String::from("internal engine verification jargon exposed in the answer")
        } else {
            String::from("내부 검증 엔진 용어가 본문에 노출됨")
        };
    }
    if raw.starts_with("language_contract_violation") {
        return if english {
            String::from("unexpected non-English text in an English response")
        } else {
            String::from("요청 언어와 다른 언어가 본문에 혼입됨")
        };
    }
    if raw.starts_with("timezone_label_contradiction") || raw.starts_with("temporal_future_leak") {
        return if english {
            String::from("a timestamp or timezone inconsistency against the observed snapshot")
        } else {
            String::from("관측 스냅샷 시각·시간대와 맞지 않는 시각 표기")
        };
    }
    if english {
        String::from("an unconfirmed statement in the draft answer")
    } else {
        String::from("응답 초안의 미확인 표현")
    }
}

/// Deterministic Fail-Closed verified-evidence answer rendered when both initial generation
/// and 1 repair attempt fail hard verification. Guarantees 0% hallucination exposure while
/// presenting plain operator-friendly language instead of raw internal engine codes.
#[must_use]
pub fn build_fail_closed_evidence_answer(
    mode: EpistemicMode,
    absence: Option<&AbsenceProofReceipt>,
    snapshot_kst: &str,
    verified_summary_rows: &[(String, String)],
    violations: &[String],
) -> String {
    build_fail_closed_evidence_answer_localized(
        mode,
        absence,
        snapshot_kst,
        verified_summary_rows,
        violations,
        false,
    )
}

/// Localized (Korean or English) deterministic Fail-Closed verified-evidence answer.
#[must_use]
pub fn build_fail_closed_evidence_answer_localized(
    mode: EpistemicMode,
    absence: Option<&AbsenceProofReceipt>,
    snapshot_kst: &str,
    verified_summary_rows: &[(String, String)],
    violations: &[String],
    english: bool,
) -> String {
    let mut out = if english {
        format!("### Confirmed operational data summary ({})\n\n", mode.slug())
    } else {
        format!(
            "### {} · 확인된 운영 데이터 기준 안내\n\n",
            mode.label_ko()
        )
    };
    if let Some(abs) = absence {
        let rel_names: Vec<String> = abs
            .related_observed_types
            .iter()
            .map(|(t, c)| if english { format!("`{t}` ({c})") } else { format!("`{t}` {c}건") })
            .collect();
        if english {
            let req_str = abs
                .requested_concepts
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "As of **{}**, scanning all **{}** observed resources found **0 matches** for {}.",
                abs.snapshot_kst, abs.scanned_total_resources, req_str
            ));
            if !rel_names.is_empty() {
                out.push_str(&format!(" Related observed types: {}.", rel_names.join(", ")));
            }
        } else {
            out.push_str(&build_absence_proof_summary(
                &abs.requested_concepts,
                abs.scanned_total_resources,
                &rel_names,
                &abs.snapshot_kst,
            ));
        }
        out.push_str("\n\n");
    }
    if !verified_summary_rows.is_empty() {
        if english {
            out.push_str("| Item | Confirmed value |\n| --- | --- |\n");
        } else {
            out.push_str("| 항목 | 확인된 값 |\n| --- | --- |\n");
        }
        for (k, v) in verified_summary_rows {
            out.push_str(&format!("| {k} | {v} |\n"));
        }
        out.push('\n');
    }
    let mut humanized: Vec<String> = Vec::new();
    for v in violations {
        let h = humanize_grounding_violation(v, english);
        if !humanized.iter().any(|x| x == &h) {
            humanized.push(h);
        }
        if humanized.len() >= 3 {
            break;
        }
    }
    if english {
        if humanized.is_empty() {
            out.push_str(&format!(
                "> Note: Some details could not be directly confirmed against current data, so only confirmed facts as of **{snapshot_kst}** are shown."
            ));
        } else {
            out.push_str(&format!(
                "> Note: Detected {} in the draft answer, so only confirmed facts from operational data as of **{snapshot_kst}** are shown.",
                humanized.join(", ")
            ));
        }
    } else if humanized.is_empty() {
        out.push_str(&format!(
            "> 안내: 일부 설명을 현재 데이터로 바로 확인할 수 없어, **{snapshot_kst}** 기준 현재 운영 데이터에서 직접 확인된 내용만 먼저 정리했습니다."
        ));
    } else {
        out.push_str(&format!(
            "> 안내: 응답 초안에서 {}이(가) 감지되어, **{snapshot_kst}** 기준 현재 운영 데이터에서 직접 확인된 내용만 안전하게 정리했습니다.",
            humanized.join(", ")
        ));
    }
    out
}

/// Lightweight deterministic fallback detector for explicit inference/forecast requests
/// when the T1 `SemanticQuestionForm` endpoint is unreachable.
#[must_use]
pub fn detect_epistemic_request_fallback(prompt: &str) -> Option<EpistemicMode> {
    let lc = prompt.to_ascii_lowercase();
    // Respect explicit operator directives asking for observed facts only (W-05).
    let fact_only_markers = [
        "추론 말고",
        "예측 말고",
        "실측만",
        "사실만",
        "추측 없이",
        "facts only",
        "observed facts only",
        "do not guess",
        "do not infer",
        "no forecast",
        "no prediction",
    ];
    if fact_only_markers
        .iter()
        .any(|m| prompt.contains(m) || lc.contains(m))
    {
        return Some(EpistemicMode::ObservedFact);
    }
    let forecast_markers = [
        "예측", "전망", "예상", "앞으로", "향후", "미래", "커질까", "부족해질",
        "forecast", "predict", "projection", "will it", "next week", "next month",
    ];
    if forecast_markers.iter().any(|m| prompt.contains(m) || lc.contains(m)) {
        return Some(EpistemicMode::OntologyForecast);
    }
    let inference_markers = [
        "추론", "원인", "왜 ", "왜그래", "왜인지", "왜 실패", "왜 중지", "이유가", "이유는", "이유를", "영향 범위", "파급", "장애가 나면", "죽으면", "연쇄",
        "괜찮을까", "괜찮은 상태", "해도 될까", "나을까", "몇 점", "시한폭탄", "먼저 손봐야",
        "퇴근해도", "우선순위 추천", "제일 먼저 검토", "주의사항", "온보딩",
        "infer", "root cause", "why did", "why is", "why are", "blast radius", "impact if",
        "is it safe to", "should i fix", "most urgent", "before going home",
    ];
    if inference_markers.iter().any(|m| prompt.contains(m) || lc.contains(m)) {
        return Some(EpistemicMode::OntologyInference);
    }
    None
}
