//! How Forseti turns a signal into a verdict, and how Odin settles two opposed goals.

use serde::{Deserialize, Serialize};
use serde_json::Value;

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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Reads one entry of the action type catalog. Missing safety fields mean the strict choice.
    #[must_use]
    pub fn from_catalog(entry: &Value, enforced: bool) -> Option<Self> {
        let name = entry["name"].as_str().filter(|name| !name.is_empty())?;
        Some(Self {
            name: name.to_string(),
            irreversible: entry["irreversible"].as_bool().unwrap_or(true),
            rollback_contract: entry["rollback_contract"].as_str().unwrap_or("").to_string(),
            auto_allowed: entry["t0_max_autonomy"] == "enforce_auto",
            enforced,
        })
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
    /// People always agreed and it always worked, so allow it without a person.
    AllowAuto,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgment {
    pub route: Route,
    /// `enforce` changes the resource. `shadow` only records what would happen.
    pub mode: &'static str,
    pub reasons: Vec<&'static str>,
}

#[must_use]
pub fn judge(
    severity: &str,
    action: Option<&ActionPolicy>,
    learned: Option<LearnedEffect>,
    evidence_disputed: bool,
) -> Judgment {
    let Some(action) = action else {
        return Judgment { route: Route::Abstain, mode: "shadow", reasons: vec!["no_known_action"] };
    };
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
    limit(evidence_disputed, "evidence_disputed");
    if reasons.is_empty() {
        reasons.push(if route == Route::Auto { "within_policy" } else { "approval_required" });
    }
    Judgment { route, mode: if action.enforced { "enforce" } else { "shadow" }, reasons }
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

    fn action() -> ActionPolicy {
        ActionPolicy {
            name: "remediate.tag-add".into(),
            irreversible: false,
            rollback_contract: "pr_revert".into(),
            auto_allowed: false,
            enforced: false,
        }
    }

    #[test]
    fn nothing_starts_without_a_person_unless_the_catalog_or_learning_allows_it() {
        assert_eq!(judge("low", None, None, false).route, Route::Abstain);
        assert_eq!(judge("low", Some(&action()), None, false).route, Route::Hil);
        let learned = judge("low", Some(&action()), Some(LearnedEffect::AllowAuto), false);
        assert_eq!((learned.route, learned.mode), (Route::Auto, "shadow"));
    }

    #[test]
    fn learning_never_overrides_a_safety_limit() {
        let allow = Some(LearnedEffect::AllowAuto);
        let irreversible = ActionPolicy { irreversible: true, ..action() };
        let no_rollback = ActionPolicy { rollback_contract: String::new(), ..action() };
        assert_eq!(judge("low", Some(&irreversible), allow, false).route, Route::Hil);
        assert_eq!(judge("low", Some(&no_rollback), allow, false).route, Route::Hil);
        assert_eq!(judge("critical", Some(&action()), allow, false).route, Route::Hil);
        assert_eq!(judge("low", Some(&action()), allow, true).route, Route::Hil);
        let stop = Some(LearnedEffect::StopProposing);
        assert_eq!(judge("low", Some(&action()), stop, false).route, Route::Abstain);
        assert_eq!(judge("high", Some(&action()), stop, false).route, Route::Hil);
    }

    #[test]
    fn a_catalog_entry_without_safety_fields_is_treated_as_unsafe() {
        let policy = ActionPolicy::from_catalog(&serde_json::json!({"name": "x"}), false);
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
