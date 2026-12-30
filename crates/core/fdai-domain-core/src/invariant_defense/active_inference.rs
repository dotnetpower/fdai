// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pillar 2: Active Inference & Max-EIG Epistemic Probe Planner.
//!
//! Computes exact Shannon Expected Information Gain (EIG, in bits) over competing hypotheses
//! (Attack vs Benign) and synthesizes strictly read-only (`execution_authority == false`)
//! probes for both Cloud FDAI (Azure Read-Only API) and `fdai-log-win` (Mode A/B PowerShell
//! triage / AD LDAP read-only snapshot).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::invariant_defense::{
    EpistemicProbePlan, ExecutionPlane, ProbeChannelKind, ProbeObservationResult, ProofWitness,
    ProofWitnessKind, InvariantDecision,
};

use super::conservation::EpistemicAmbiguity;

fn binary_entropy_bits(p: f64) -> f64 {
    let p = p.clamp(1e-9, 1.0 - 1e-9);
    -(p * p.log2() + (1.0 - p) * (1.0 - p).log2())
}

/// Exact Expected Information Gain `I(Y; O) = H(Y) - E_O[H(Y | O)]` in bits for a binary probe
/// with prior `prior_p`, sensitivity `tpr`, and specificity `tnr`.
#[must_use]
pub fn compute_expected_information_gain_bits(prior_p: f64, tpr: f64, tnr: f64) -> f64 {
    let p = prior_p.clamp(1e-6, 1.0 - 1e-6);
    let tpr = tpr.clamp(0.5, 0.999);
    let tnr = tnr.clamp(0.5, 0.999);
    let fpr = 1.0 - tnr;
    let fnr = 1.0 - tpr;

    let h_prior = binary_entropy_bits(p);
    let p_pos = p * tpr + (1.0 - p) * fpr;
    let p_neg = (1.0 - p_pos).max(1e-9);

    let post_given_pos = (p * tpr) / p_pos.max(1e-9);
    let post_given_neg = (p * fnr) / p_neg;

    let expected_post_h =
        p_pos * binary_entropy_bits(post_given_pos) + p_neg * binary_entropy_bits(post_given_neg);
    (h_prior - expected_post_h).max(0.0)
}

fn channel_and_command_for_ambiguity(
    amb: &EpistemicAmbiguity,
) -> (ProbeChannelKind, String, f64, f64, bool) {
    let host = amb.host_or_resource_id.replace(['\'', '"', ';', '|', '`', '$'], "");
    match amb.plane {
        ExecutionPlane::CloudControlAndData | ExecutionPlane::HybridOnPremToCloud => {
            if amb.missing_coverage_hint.contains("signin")
                || amb.missing_coverage_hint.contains("tgt")
            {
                (
                    ProbeChannelKind::AzureReadOnlyApi,
                    format!(
                        "az monitor log-analytics query --analytics-query \"SigninLogs | where UserPrincipalName =~ '{}' | project TimeGenerated, AppDisplayName, IPAddress, ConditionalAccessStatus\"",
                        amb.actor_principal.replace(['\'', '"', ';', '|'], "")
                    ),
                    0.95,
                    0.96,
                    false,
                )
            } else {
                (
                    ProbeChannelKind::AzureReadOnlyApi,
                    format!(
                        "az monitor diagnostic-settings list --resource '{}' --query '[].{{name:name,logs:logs}}'",
                        host
                    ),
                    0.93,
                    0.95,
                    false,
                )
            }
        }
        ExecutionPlane::OnPremOfflineDfir => {
            if amb.missing_coverage_hint.contains("4768") {
                (
                    ProbeChannelKind::WindowsReadOnlyPowerShellTriage,
                    format!(
                        "Get-WinEvent -ComputerName '{}' -FilterHashtable @{{LogName='Security'; Id=4768,4769,4771}} -MaxEvents 500 | Export-Clixml .\\dc_kerberos_corroboration.xml",
                        host
                    ),
                    0.96,
                    0.97,
                    true,
                )
            } else {
                (
                    ProbeChannelKind::WindowsReadOnlyPowerShellTriage,
                    format!(
                        "Get-WinEvent -ComputerName '{}' -FilterHashtable @{{LogName='Security'; Id=1102,4719,4688,4672}} -MaxEvents 500 | Export-Clixml .\\host_corroboration.xml",
                        host
                    ),
                    0.92,
                    0.94,
                    true,
                )
            }
        }
        ExecutionPlane::OnPremLiveCompanion => (
            ProbeChannelKind::AdReadOnlyLdapAclSnapshot,
            format!(
                "Get-ADObject -Filter * -Server '{}' -Properties nTSecurityDescriptor,servicePrincipalName | Select-Object DistinguishedName,ObjectClass,servicePrincipalName",
                host
            ),
            0.94,
            0.95,
            true,
        ),
    }
}

/// Synthesize and rank read-only Max-EIG epistemic probe plans for all ambiguities.
#[must_use]
pub fn synthesize_max_eig_probe_plans(ambiguities: &[EpistemicAmbiguity]) -> Vec<EpistemicProbePlan> {
    let mut plans: Vec<EpistemicProbePlan> = ambiguities
        .iter()
        .enumerate()
        .map(|(idx, amb)| {
            let (channel, cmd, tpr, tnr, requires_approval) =
                channel_and_command_for_ambiguity(amb);
            let eig = compute_expected_information_gain_bits(amb.prior_attack_prob_01, tpr, tnr);
            EpistemicProbePlan {
                probe_id: format!("PROBE-EIG-{:04}", idx + 1),
                plane: amb.plane,
                channel,
                target_scope: amb.host_or_resource_id.clone(),
                expected_information_gain_bits: eig,
                ambiguity_hypothesis_a: format!(
                    "Benign missing log coverage or clock skew on '{}'",
                    amb.host_or_resource_id
                ),
                ambiguity_hypothesis_b: format!(
                    "Conservation violation ({:?}) involving '{}' -> '{}'",
                    amb.law, amb.actor_principal, amb.target_entity
                ),
                read_only_command_or_query: cmd,
                requires_explicit_operator_approval: requires_approval,
                execution_authority: false,
            }
        })
        .collect();

    plans.sort_by(|a, b| {
        b.expected_information_gain_bits
            .total_cmp(&a.expected_information_gain_bits)
            .then_with(|| a.probe_id.cmp(&b.probe_id))
    });
    plans
}

/// Closed-Loop Sequential Active Inference outcome after assimilating read-only probe results.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosedLoopConvergence {
    pub posterior_attack_prob_01: f64,
    pub cumulative_e_value: f64,
    pub converged_decision: InvariantDecision,
    pub witness: Option<ProofWitness>,
}

/// Assimilate one or more returned `ProbeObservationResult`s via exact sequential Bayes update
/// (`odds_post = odds_prior * prod_i LR_i`) and Anytime-Valid e-value wealth (`prod_i LR_i`).
/// Collapses `EPISTEMIC_INCONCLUSIVE` into `PROVEN_VIOLATION` (with `ProofWitness`) or `PROVEN_BENIGN`
/// without ever guessing when evidence remains ambiguous.
#[must_use]
pub fn apply_closed_loop_probe_observations(
    prior_attack_prob_01: f64,
    observations: &[ProbeObservationResult],
) -> ClosedLoopConvergence {
    let p0 = prior_attack_prob_01.clamp(1e-4, 1.0 - 1e-4);
    let mut odds = p0 / (1.0 - p0);
    let mut e_value = 1.0_f64;
    let mut summaries = Vec::new();

    for obs in observations {
        let lr = if obs.observed_supports_attack {
            obs.likelihood_ratio_pos.clamp(1.0, 10_000.0)
        } else {
            obs.likelihood_ratio_neg.clamp(1e-4, 1.0)
        };
        odds *= lr;
        e_value *= lr;
        summaries.push(format!("{}:{}", obs.probe_id, obs.corroborated_artifact_summary));
    }

    let posterior = (odds / (1.0 + odds)).clamp(0.0, 1.0);
    if posterior >= 0.95 && e_value >= 20.0 {
        let claim = format!(
            "Closed-loop read-only probe convergence: posterior={posterior:.4}, e_value={e_value:.2}, evidence=[{}]",
            summaries.join("; ")
        );
        let witness = ProofWitness {
            witness_id: format!("WIT-PROBE-{}", observations.len()),
            kind: ProofWitnessKind::ClosedLoopProbeCorroborated,
            law_or_axis: String::from("closed_loop_active_inference"),
            verifiable_claim: claim,
            artifact_digest_fnv1a: fdai_contracts::canonical_digest_fnv1a64(
                summaries.join("|").as_bytes(),
            ),
            e_value,
        };
        ClosedLoopConvergence {
            posterior_attack_prob_01: posterior,
            cumulative_e_value: e_value,
            converged_decision: InvariantDecision::ConfirmedAttack,
            witness: Some(witness),
        }
    } else if posterior <= 0.05 && e_value <= 0.10 {
        ClosedLoopConvergence {
            posterior_attack_prob_01: posterior,
            cumulative_e_value: e_value,
            converged_decision: InvariantDecision::RefutedBenign,
            witness: None,
        }
    } else {
        ClosedLoopConvergence {
            posterior_attack_prob_01: posterior,
            cumulative_e_value: e_value,
            converged_decision: InvariantDecision::AbstainNeedsProbe,
            witness: None,
        }
    }
}
