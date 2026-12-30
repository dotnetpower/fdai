// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How Forseti turns a signal into a verdict, and how Odin settles two opposed goals.

use crate::risk::{Decision, RiskMatch};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The code that judges. Its digest tells whether an earlier verdict came from the same code.
pub const SOURCE: &str = include_str!("judge.rs");

/// Ordered from the most to the least restrictive, so the lower route always wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    /// The change must not happen.
    Deny,
    /// No safe judgment is possible. A person looks at the signal.
    Abstain,
    /// A person approves the change before it starts.
    Hil,
    /// The change starts without a person.
    Auto,
}

impl Route {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Deny => "deny",
            Self::Abstain => "abstain",
            Self::Hil => "hil",
            Self::Auto => "auto",
        }
    }
}

/// What the catalog says about one action type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionPolicy {
    pub name: String,
    pub irreversible: bool,
    pub rollback_contract: String,
    /// The most that a deterministic rule may do with this action.
    pub auto_allowed: bool,
    /// Set only after an operator promoted the action type out of shadow mode.
    pub enforced: bool,
}

impl ActionPolicy {
    /// Reads one entry of the action type catalog for a tier: `t0` for a rule, `t1` for a similar
    /// case, `t2` for a model. Missing safety fields mean the strict choice.
    #[must_use]
    pub fn from_catalog(entry: &Value, enforced: bool, tier: &str) -> Option<Self> {
        let name = entry["name"].as_str().filter(|name| !name.is_empty())?;
        let limit = entry[format!("{tier}_max_autonomy")].as_str().unwrap_or("shadow_only");
        Some(Self {
            name: name.to_string(),
            irreversible: entry["irreversible"].as_bool().unwrap_or(true),
            rollback_contract: entry["rollback_contract"].as_str().unwrap_or("").to_string(),
            // Only a rule may act without a person, whatever the catalog says about the other tiers.
            auto_allowed: tier == "t0" && limit == "enforce_auto",
            enforced: enforced && tier != "t2" && matches!(limit, "enforce_hil" | "enforce_auto"),
        })
    }

    /// How many different people must approve one change. A restart needs one, by the decision of the
    /// owner: it cannot be undone, but it changes no data and no setting.
    #[must_use]
    pub fn quorum(&self) -> usize {
        if self.irreversible && self.name != crate::change::RESTART { 2 } else { 1 }
    }

    #[must_use]
    pub fn can_roll_back(&self) -> bool {
        can_roll_back(&self.rollback_contract)
    }
}

/// A forward-only contract means that only another change can undo this one.
#[must_use]
pub fn can_roll_back(rollback_contract: &str) -> bool {
    !matches!(rollback_contract, "" | "state_forward_only")
}

/// What the agents learned about one rule and action. A person activated it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearnedEffect {
    /// People keep refusing this change, so stop proposing it.
    StopProposing,
    /// The change often failed, so a person must always decide.
    RequireApproval,
    /// People always agreed and it always worked, so shadow mode needs no person any more. Thor
    /// still asks a person before each change of a real resource.
    AllowAuto,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgment {
    pub route: Route,
    /// `enforce` changes the resource. `shadow` only records what would happen.
    pub mode: &'static str,
    pub reasons: Vec<&'static str>,
}

/// Everything that a judgment depends on. A verdict keeps it, so the judgment can be repeated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grounds {
    pub severity: String,
    pub action: Option<ActionPolicy>,
    pub learned: Option<LearnedEffect>,
    /// Two observations contradict each other.
    pub disputed: bool,
    /// The change costs more, and the cost of the same scope is already unusually high.
    pub raises_a_rising_cost: bool,
    /// Heimdall can see whether the change works.
    pub detection_ready: bool,
    /// What the risk table of the catalog says. A verdict from before its use has none.
    #[serde(default)]
    pub risk: Option<RiskMatch>,
}

impl Grounds {
    /// How many different people must approve the change. The table can only ask for more.
    #[must_use]
    pub fn quorum(&self) -> usize {
        let table = self.risk.as_ref().map_or(1, |risk| risk.quorum);
        self.action.as_ref().map_or(2, ActionPolicy::quorum).max(table)
    }
}

/// How an action type changes the cost of its resource, as far as its kind tells.
#[must_use]
pub fn cost_direction(action: &str) -> &'static str {
    match action {
        "ops.scale-out" | "ops.start-vm" => "increase",
        "ops.scale-in" | "remediate.right-size" | "ops.deallocate-vm" => "decrease",
        action if action.starts_with("remediate.tag") => "none",
        _ => "unknown",
    }
}

#[must_use]
pub fn judge(grounds: &Grounds) -> Judgment {
    let Some(action) = &grounds.action else {
        return Judgment { route: Route::Abstain, mode: "shadow", reasons: vec!["no_known_action"] };
    };
    let table = grounds.risk.as_ref().map(|risk| risk.decision);
    let mode = if action.enforced { "enforce" } else { "shadow" };
    if table == Some(Decision::Deny) {
        return Judgment { route: Route::Deny, mode, reasons: vec!["risk_table_denies"] };
    }
    let severity = grounds.severity.as_str();
    let learned = grounds.learned;
    let severe = matches!(severity, "critical" | "high");
    let mut route = if action.auto_allowed { Route::Auto } else { Route::Hil };
    let mut reasons = Vec::new();
    match learned {
        Some(LearnedEffect::AllowAuto) if route == Route::Hil => {
            route = Route::Auto;
            reasons.push("learned_people_always_agree");
        }
        Some(LearnedEffect::StopProposing) if !severe => {
            route = Route::Abstain;
            reasons.push("learned_people_refuse");
        }
        Some(LearnedEffect::StopProposing | LearnedEffect::RequireApproval) => {
            route = route.min(Route::Hil);
            reasons.push("learned_needs_a_person");
        }
        _ => {}
    }
    let mut limit = |applies: bool, reason: &'static str| {
        if applies {
            route = route.min(Route::Hil);
            reasons.push(reason);
        }
    };
    limit(action.irreversible, "irreversible_action");
    limit(!action.can_roll_back(), "no_automatic_rollback");
    limit(severity == "critical", "critical_severity");
    limit(grounds.disputed, "evidence_disputed");
    limit(grounds.raises_a_rising_cost, "raises_a_cost_that_is_already_rising");
    limit(!grounds.detection_ready, "detection_not_ready");
    // In shadow mode nothing changes, so there a person may stop the questions about a rule.
    let nothing_to_ask = !action.enforced && learned == Some(LearnedEffect::AllowAuto);
    limit(table == Some(Decision::Hil) && !nothing_to_ask, "risk_table_needs_a_person");
    if reasons.is_empty() {
        reasons.push(if route == Route::Auto { "within_policy" } else { "approval_required" });
    }
    Judgment { route, mode, reasons }
}

/// Pairs of actions that undo each other on the same resource.
const OPPOSED: &[(&str, &str)] = &[
    ("ops.scale-in", "ops.scale-out"),
    ("remediate.right-size", "ops.scale-out"),
    ("ops.deallocate-vm", "ops.start-vm"),
    ("ops.deallocate-vm", "ops.scale-out"),
    ("ops.delete-network-rule", "ops.upsert-network-rule"),
];

#[must_use]
pub fn are_opposed(a: &str, b: &str) -> bool {
    OPPOSED.iter().any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
}

/// The goal that wins when two proposals conflict. A lower rank is more important.
fn goal_rank(goal: &str) -> u8 {
    match goal {
        "security" => 0,
        "reliability" => 1,
        "capacity" => 2,
        "cost" => 3,
        _ => 4,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arbitration {
    /// Index of the proposal that goes on, or `None` when a person must decide.
    pub winner: Option<usize>,
    pub reason: &'static str,
}

/// Each proposal has a goal and a severity rank, where 0 is critical.
#[must_use]
pub fn arbitrate(a: (&str, u8), b: (&str, u8)) -> Arbitration {
    let (first, second) = (goal_rank(a.0), goal_rank(b.0));
    if first == second {
        return Arbitration { winner: None, reason: "equal_goals_need_a_person" };
    }
    let (winner, other) = if first < second { ((0, a.1), b.1) } else { ((1, b.1), a.1) };
    // A more important goal does not beat a much more severe problem without a person.
    if winner.1 > other + 1 {
        return Arbitration { winner: None, reason: "severity_contradicts_goal_order" };
    }
    Arbitration { winner: Some(winner.0), reason: "more_important_goal" }
}

#[must_use]
pub fn severity_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_similar_case_needs_a_person_and_a_model_changes_nothing() {
        let entry = serde_json::json!({"name": "x", "irreversible": false,
            "rollback_contract": "restore", "t0_max_autonomy": "enforce_auto",
            "t1_max_autonomy": "enforce_auto", "t2_max_autonomy": "enforce_auto"});
        let policy = |tier| ActionPolicy::from_catalog(&entry, true, tier).map(|p| (p.auto_allowed, p.enforced));
        assert_eq!(policy("t0"), Some((true, true)));
        assert_eq!(policy("t1"), Some((false, true)));
        assert_eq!(policy("t2"), Some((false, false)));
        let entry = serde_json::json!({"name": "x", "t0_max_autonomy": "shadow_only"});
        let policy = ActionPolicy::from_catalog(&entry, true, "t0");
        assert_eq!(policy.map(|p| p.enforced), Some(false));
    }

    fn action() -> ActionPolicy {
        ActionPolicy {
            name: "remediate.tag-add".into(),
            irreversible: false,
            rollback_contract: "pr_revert".into(),
            auto_allowed: false,
            enforced: false,
        }
    }

    fn grounds(
        severity: &str,
        action: Option<&ActionPolicy>,
        learned: Option<LearnedEffect>,
        disputed: bool,
    ) -> Grounds {
        Grounds {
            severity: severity.into(),
            action: action.cloned(),
            learned,
            disputed,
            raises_a_rising_cost: false,
            detection_ready: true,
            risk: None,
        }
    }

    #[test]
    fn the_risk_table_only_makes_a_judgment_stricter() {
        let by_rule = ActionPolicy { auto_allowed: true, enforced: true, ..action() };
        let with = |action: &ActionPolicy, learned, decision, quorum| {
            let risk = RiskMatch { decision, quorum, ..RiskMatch::without_table(Default::default()) };
            Grounds { risk: Some(risk), ..grounds("low", Some(action), learned, false) }
        };
        let route = |grounds: &Grounds| judge(grounds).route;
        assert_eq!(route(&with(&by_rule, None, Decision::Auto, 1)), Route::Auto);
        assert_eq!(route(&with(&by_rule, None, Decision::Hil, 1)), Route::Hil);
        assert_eq!(route(&with(&by_rule, None, Decision::Deny, 1)), Route::Deny);
        assert_eq!(route(&with(&action(), None, Decision::Auto, 1)), Route::Hil, "the catalog asks a person");
        let allow = Some(LearnedEffect::AllowAuto);
        assert_eq!(route(&with(&action(), allow, Decision::Hil, 1)), Route::Auto, "shadow mode");
        assert_eq!(route(&with(&by_rule, allow, Decision::Hil, 1)), Route::Hil);
        assert_eq!(route(&with(&action(), allow, Decision::Deny, 1)), Route::Deny);
        let irreversible = ActionPolicy { irreversible: true, ..action() };
        assert_eq!(with(&action(), None, Decision::Hil, 1).quorum(), 1);
        assert_eq!(with(&action(), None, Decision::Hil, 3).quorum(), 3);
        assert_eq!(with(&irreversible, None, Decision::Hil, 1).quorum(), 2);
        let restart = ActionPolicy { name: crate::change::RESTART.into(), ..irreversible };
        assert_eq!(with(&restart, None, Decision::Hil, 1).quorum(), 1);
        assert_eq!(with(&restart, None, Decision::Hil, 2).quorum(), 2, "the table can ask for more");
        assert_eq!(judge(&with(&restart, Some(LearnedEffect::AllowAuto), Decision::Hil, 1)).route, Route::Hil);
    }

    #[test]
    fn a_change_that_nobody_can_check_or_that_adds_to_a_cost_peak_needs_a_person() {
        let auto = grounds("low", Some(&action()), Some(LearnedEffect::AllowAuto), false);
        assert_eq!(judge(&auto).route, Route::Auto);
        let blind = Grounds { detection_ready: false, ..auto.clone() };
        assert_eq!(judge(&blind).route, Route::Hil);
        let costly = Grounds { raises_a_rising_cost: true, ..auto.clone() };
        assert_eq!(judge(&costly).route, Route::Hil);
        let stored = serde_json::to_value(&auto).ok();
        let read = stored.and_then(|value| serde_json::from_value::<Grounds>(value).ok());
        assert_eq!(read, Some(auto));
    }

    #[test]
    fn nothing_starts_without_a_person_unless_the_catalog_or_learning_allows_it() {
        assert_eq!(judge(&grounds("low", None, None, false)).route, Route::Abstain);
        assert_eq!(judge(&grounds("low", Some(&action()), None, false)).route, Route::Hil);
        let learned = judge(&grounds("low", Some(&action()), Some(LearnedEffect::AllowAuto), false));
        assert_eq!((learned.route, learned.mode), (Route::Auto, "shadow"));
    }

    #[test]
    fn learning_never_overrides_a_safety_limit() {
        let allow = Some(LearnedEffect::AllowAuto);
        let irreversible = ActionPolicy { irreversible: true, ..action() };
        let no_rollback = ActionPolicy { rollback_contract: String::new(), ..action() };
        assert_eq!(judge(&grounds("low", Some(&irreversible), allow, false)).route, Route::Hil);
        assert_eq!(judge(&grounds("low", Some(&no_rollback), allow, false)).route, Route::Hil);
        assert_eq!(judge(&grounds("critical", Some(&action()), allow, false)).route, Route::Hil);
        assert_eq!(judge(&grounds("low", Some(&action()), allow, true)).route, Route::Hil);
        let stop = Some(LearnedEffect::StopProposing);
        assert_eq!(judge(&grounds("low", Some(&action()), stop, false)).route, Route::Abstain);
        assert_eq!(judge(&grounds("high", Some(&action()), stop, false)).route, Route::Hil);
    }

    #[test]
    fn a_catalog_entry_without_safety_fields_is_treated_as_unsafe() {
        let policy = ActionPolicy::from_catalog(&serde_json::json!({"name": "x"}), false, "t0");
        assert!(policy.is_some_and(|p| p.irreversible && !p.auto_allowed));
    }

    #[test]
    fn a_more_important_goal_wins_and_a_doubtful_case_goes_to_a_person() {
        assert_eq!(arbitrate(("cost", 2), ("reliability", 2)).winner, Some(1));
        assert_eq!(arbitrate(("security", 1), ("cost", 0)).winner, Some(0));
        assert_eq!(arbitrate(("cost", 2), ("cost", 2)).winner, None);
        assert_eq!(arbitrate(("reliability", 3), ("cost", 0)).winner, None);
        assert!(are_opposed("ops.scale-out", "ops.scale-in"));
        assert!(!are_opposed("ops.scale-out", "remediate.tag-add"));
    }
}
