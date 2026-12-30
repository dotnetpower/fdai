// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How Norns learns from closed cases, and how Mimir reviews what Norns proposes.

use crate::judge::LearnedEffect;
use serde::{Deserialize, Serialize};

/// How one case ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// A person approved it, or policy allowed it, and the effect was observed.
    Succeeded,
    /// A person agreed with a proposal that ran in shadow mode, so nothing changed.
    AgreedInShadow,
    Rejected,
    /// The change failed, or its effect was not observed.
    Failed,
    RolledBack,
    /// The problem went away before anyone decided.
    ResolvedWithoutAction,
    /// Nobody decided in time. This says nothing about the proposal.
    Expired,
    /// The change ran, but nothing could measure its effect.
    Unverified,
}

impl Outcome {
    /// The outcome that a finished action run has, or `None` while it is still open.
    #[must_use]
    pub fn of_run(state: &str) -> Option<Self> {
        Some(match state {
            "succeeded" => Self::Succeeded,
            "recorded" => Self::AgreedInShadow,
            "rejected" => Self::Rejected,
            "failed" | "rollback_failed" => Self::Failed,
            "rolled_back" => Self::RolledBack,
            "superseded" => Self::ResolvedWithoutAction,
            "expired" => Self::Expired,
            // Somebody else changed the resource again, so nobody knows what our change did.
            "unverified" | "replaced_by_another_change" => Self::Unverified,
            _ => return None,
        })
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::AgreedInShadow => "agreed_in_shadow",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
            Self::RolledBack => "rolled_back",
            Self::ResolvedWithoutAction => "resolved_without_action",
            Self::Expired => "expired",
            Self::Unverified => "unverified",
        }
    }
}

/// What happened so far for one rule and action.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Experience {
    pub succeeded: u32,
    pub agreed_in_shadow: u32,
    pub rejected: u32,
    pub failed: u32,
    /// Agreements and changes that a person decided on, not policy.
    pub decided_by_people: u32,
    /// The latest case ids, as evidence for a proposal.
    pub evidence: Vec<String>,
}

const MAX_EVIDENCE: usize = 25;

/// Forecasts of one kind that must be settled before anybody judges that kind. The same number of
/// refusals or unsolved signals is the least that leads to a proposal.
pub const MIN_SETTLED_FORECASTS: u32 = 5;

impl Experience {
    /// Adds a case. Returns false for an outcome that teaches nothing, and for a repeated case.
    pub fn add(&mut self, outcome: Outcome, case_id: &str, person_decided: bool) -> bool {
        // Policy that agrees with itself in shadow mode proves nothing.
        let own_opinion = outcome == Outcome::AgreedInShadow && !person_decided;
        if own_opinion || self.evidence.iter().any(|known| known == case_id) {
            return false;
        }
        match outcome {
            Outcome::Succeeded => self.succeeded += 1,
            Outcome::AgreedInShadow => self.agreed_in_shadow += 1,
            Outcome::Rejected => self.rejected += 1,
            Outcome::Failed | Outcome::RolledBack => self.failed += 1,
            Outcome::ResolvedWithoutAction | Outcome::Expired | Outcome::Unverified => return false,
        }
        self.decided_by_people += u32::from(person_decided);
        self.evidence.push(case_id.to_string());
        if self.evidence.len() > MAX_EVIDENCE {
            self.evidence.remove(0);
        }
        true
    }

    #[must_use]
    pub const fn total(&self) -> u32 {
        self.succeeded + self.agreed_in_shadow + self.rejected + self.failed
    }

    /// The change to the rule that the evidence supports, if any.
    #[must_use]
    pub fn proposal(&self) -> Option<LearnedEffect> {
        let total = self.total();
        let share = |count: u32| f64::from(count) / f64::from(total.max(1));
        if self.failed >= 2 && share(self.failed) >= 0.2 {
            Some(LearnedEffect::RequireApproval)
        } else if self.rejected >= 5 && share(self.rejected) >= 0.8 {
            Some(LearnedEffect::StopProposing)
        } else if self.decided_by_people >= 20 && self.failed == 0 && self.rejected == 0 {
            Some(LearnedEffect::AllowAuto)
        } else {
            None
        }
    }

    /// The change that settled forecasts of one kind support. A wrong forecast counts as a failure.
    /// Forecasts can only lose trust here, because no person decided about them.
    #[must_use]
    pub fn forecast_proposal(&self) -> Option<LearnedEffect> {
        (self.total() >= MIN_SETTLED_FORECASTS)
            .then(|| self.proposal())
            .flatten()
            .filter(|effect| *effect == LearnedEffect::RequireApproval)
    }
}

/// What applies to a rule when its action and its kind of forecast both have a learned effect. An
/// unreliable forecast never carries out a change alone, whatever people agreed to before.
#[must_use]
pub fn with_forecast_trust(
    action: Option<LearnedEffect>,
    forecast: Option<LearnedEffect>,
) -> Option<LearnedEffect> {
    match (action, forecast) {
        (Some(LearnedEffect::StopProposing), _) | (_, None) => action,
        (_, known) => known,
    }
}

/// Mimir's checks before a person sees a proposal. Returns the reason for a refusal.
///
/// # Errors
/// Returns a stable reason code when the proposal is not safe or not proven.
pub fn review_candidate(
    effect: LearnedEffect,
    severity: &str,
    experience: &Experience,
    evidence_found: usize,
) -> Result<(), &'static str> {
    if experience.proposal() != Some(effect) {
        return Err("evidence_does_not_support_the_change");
    }
    if evidence_found < experience.evidence.len() {
        return Err("evidence_cases_are_missing");
    }
    let relaxes = matches!(effect, LearnedEffect::AllowAuto | LearnedEffect::StopProposing);
    if relaxes && matches!(severity, "critical" | "high") {
        return Err("a_severe_rule_cannot_be_relaxed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(outcomes: &[(Outcome, usize)]) -> Experience {
        let mut experience = Experience::default();
        let all = outcomes.iter().flat_map(|(outcome, count)| vec![*outcome; *count]);
        for (index, outcome) in all.enumerate() {
            experience.add(outcome, &format!("case-{index}"), true);
        }
        experience
    }

    #[test]
    fn a_proposal_needs_repeated_and_consistent_evidence() {
        assert_eq!(after(&[(Outcome::Rejected, 4)]).proposal(), None);
        assert_eq!(
            after(&[(Outcome::Rejected, 5)]).proposal(),
            Some(LearnedEffect::StopProposing)
        );
        assert_eq!(after(&[(Outcome::Rejected, 5), (Outcome::Succeeded, 5)]).proposal(), None);
        assert_eq!(
            after(&[(Outcome::Failed, 2), (Outcome::Succeeded, 5)]).proposal(),
            Some(LearnedEffect::RequireApproval)
        );
        assert_eq!(
            after(&[(Outcome::AgreedInShadow, 20)]).proposal(),
            Some(LearnedEffect::AllowAuto)
        );
    }

    #[test]
    fn silence_and_repeats_teach_nothing() {
        assert_eq!(after(&[(Outcome::Expired, 30)]).total(), 0);
        let mut experience = Experience::default();
        assert!(experience.add(Outcome::Rejected, "case-1", true));
        assert!(!experience.add(Outcome::Rejected, "case-1", true));
        assert_eq!(experience.rejected, 1);
    }

    #[test]
    fn the_review_refuses_unproven_and_unsafe_changes() {
        let rejected = after(&[(Outcome::Rejected, 5)]);
        let stop = LearnedEffect::StopProposing;
        assert_eq!(review_candidate(stop, "low", &rejected, 5), Ok(()));
        assert!(review_candidate(stop, "low", &rejected, 4).is_err());
        assert!(review_candidate(stop, "high", &rejected, 5).is_err());
        assert!(review_candidate(LearnedEffect::AllowAuto, "low", &rejected, 5).is_err());
    }

    #[test]
    fn forecasts_lose_trust_only_after_enough_of_them_were_settled() {
        let settled = |right: u32, wrong: u32| {
            let mut known = Experience::default();
            for n in 0..right {
                known.add(Outcome::Succeeded, &format!("right-{n}"), false);
            }
            for n in 0..wrong {
                known.add(Outcome::Failed, &format!("wrong-{n}"), false);
            }
            known.forecast_proposal()
        };
        assert_eq!(settled(0, 4), None, "four forecasts are too few");
        assert_eq!(settled(3, 2), Some(LearnedEffect::RequireApproval));
        assert_eq!(settled(9, 1), None);
        assert_eq!(settled(40, 0), None, "a good record never gives more freedom");
    }

    #[test]
    fn an_unreliable_forecast_only_makes_a_judgment_stricter() {
        use LearnedEffect::{AllowAuto, RequireApproval, StopProposing};
        assert_eq!(with_forecast_trust(Some(AllowAuto), Some(RequireApproval)), Some(RequireApproval));
        assert_eq!(with_forecast_trust(Some(StopProposing), Some(RequireApproval)), Some(StopProposing));
        assert_eq!(with_forecast_trust(Some(AllowAuto), None), Some(AllowAuto));
    }
}
