// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an action type must show before it may change resources, and what it has shown so far.
//!
//! Core decides with this evidence, and the console and its reports show it. All of them use the
//! query and the limits here, so they cannot disagree.

use crate::change::EXECUTABLE_ACTIONS;
use serde_json::Value;

/// The `state_kv` key of the action types that the catalog declares.
pub const ACTION_TYPES_KEY: &str = "operator-projection:workflow:workflow.action-type-list";
/// The `state_kv` key prefix of the mode that an owner set for an action type.
pub const MODE_KEY_PREFIX: &str = "governance:action-type-mode:";
/// Set by an operator to stop every new change at once. Thor and the executor both read it.
pub const KILL_SWITCH_KEY: &str = "governance:agent-execution:kill-switch";
pub const KILL_SWITCH_ON: &str = "kill_switch_is_on";
/// The `state_kv` key of the policy that an owner saves on the runtime settings page.
pub const RUNTIME_POLICY_KEY: &str = "settings:runtime:v1";
pub const READ_ONLY_POLICY: &str = "runtime_policy_is_read_only";

/// Why nothing may change a resource now, from the values of the two keys above.
#[must_use]
pub fn stopped(switch: Option<&Value>, policy: Option<&Value>) -> Option<&'static str> {
    if switch.is_some_and(|value| value["stopped"] != false) {
        return Some(KILL_SWITCH_ON);
    }
    (saved_policy(policy?)["autonomy_profile"] == "strict-readonly").then_some(READ_ONLY_POLICY)
}

/// How long a question waits for people, in seconds. A shorter saved value is from a time when
/// another service read it, and it would end a question before anyone sees it.
#[must_use]
pub fn question_lifetime_s(policy: Option<&Value>) -> i64 {
    policy
        .and_then(|policy| saved_policy(policy)["approval_expiry_min"].as_i64())
        .filter(|minutes| (60..=4320).contains(minutes))
        .unwrap_or(4320)
        * 60
}

/// The highest saved value of `cost_alert_min` that counts.
pub const COST_ALERT_MIN_LIMIT: u64 = 100_000_000;

/// The rise of a daily cost that is worth an alert when no owner chose one: about ten US dollars,
/// in a round amount of the currency of the bill.
#[must_use]
pub fn default_cost_alert_min(currency: &str) -> u64 {
    match currency.to_ascii_uppercase().as_str() {
        "KRW" => 15_000,
        "JPY" => 1_500,
        "INR" => 900,
        "TWD" => 300,
        "RUB" => 900,
        "NOK" | "SEK" | "DKK" | "ZAR" | "MXN" | "CNY" | "BRL" => 100,
        _ => 10,
    }
}

/// The rise of a daily cost, in the currency of the bill, from which a change is an alert and not
/// only a record. Zero makes every unusual change an alert.
#[must_use]
pub fn cost_alert_min(policy: Option<&Value>, currency: &str) -> u64 {
    policy
        .and_then(|policy| saved_policy(policy)["cost_alert_min"].as_u64())
        .filter(|amount| *amount <= COST_ALERT_MIN_LIMIT)
        .unwrap_or_else(|| default_cost_alert_min(currency))
}

/// Where the runtime policy keeps whether people may approve a restart that they asked for, who chose
/// that and when: `{"enabled", "by", "by_name", "at_ms"}`.
pub const OWN_RESTART_APPROVAL: &str = "own_restart_approval";

/// The choice of an owner that lets the person who asked for this action approve it too. Without that
/// choice nobody approves an own request, and it never holds for anything but a restart.
#[must_use]
pub fn own_approval<'a>(policy: Option<&'a Value>, action_type: &str) -> Option<&'a Value> {
    let chosen = &saved_policy(policy?)[OWN_RESTART_APPROVAL];
    (action_type == crate::change::RESTART && chosen["enabled"] == true).then_some(chosen)
}

fn saved_policy(value: &Value) -> &Value {
    value.get("changes").unwrap_or(value)
}

/// Reads one row for each action type, in the order that [`Evidence::from_row`] expects.
///
/// Only shadow cases that a person decided are evidence. The first of them starts the shadow days.
pub fn evidence_sql() -> String {
    format!(
        "SELECT entry->>'name', entry->>'min_shadow_samples', entry->>'min_accuracy', \
           entry->>'min_shadow_days', COALESCE(cases.decided, 0), COALESCE(cases.agreed, 0), \
           cases.days, mode.value->>'mode', entry->>'description', mode.value->>'actor', \
           mode.value->>'reason', \
           to_char(mode.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv CROSS JOIN jsonb_array_elements(state_kv.value->'action_types') AS entry \
         LEFT JOIN state_kv mode ON mode.key = '{MODE_KEY_PREFIX}' || (entry->>'name') \
         LEFT JOIN (SELECT metadata->>'action_type' AS action, count(*) AS decided, \
             count(*) FILTER (WHERE outcome_label = 'agreed_in_shadow') AS agreed, \
             floor(extract(epoch FROM now() - min(created_at)) / 86400)::bigint AS days \
           FROM case_history WHERE purpose = 'agent_learning' \
             AND metadata->>'person_decided' = 'true' \
             AND outcome_label IN ('agreed_in_shadow', 'rejected') GROUP BY 1) AS cases \
           ON cases.action = entry->>'name' \
         WHERE state_kv.key = '{ACTION_TYPES_KEY}' ORDER BY 1"
    )
}

/// The evidence of one action type.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    pub action_type: String,
    pub description: String,
    pub min_samples: i64,
    pub min_accuracy: f64,
    pub min_days: i64,
    pub decided: i64,
    pub agreed: i64,
    /// Full days since the first decided case, or `None` when there is no case.
    pub days: Option<i64>,
    pub enforced: bool,
    pub changed_by: String,
    pub reason: String,
    pub changed_at: Option<String>,
}

impl Evidence {
    /// Reads a row of [`evidence_sql`]. A catalog entry without limits gets strict ones.
    pub fn from_row(row: &[Option<String>]) -> Self {
        let text = |index: usize| row.get(index).and_then(Option::as_deref).unwrap_or("");
        let count = |index| text(index).parse::<i64>().ok();
        Self {
            action_type: text(0).to_string(),
            min_samples: count(1).unwrap_or(100),
            min_accuracy: text(2).parse().unwrap_or(1.0),
            min_days: count(3).unwrap_or(30),
            decided: count(4).unwrap_or(0),
            agreed: count(5).unwrap_or(0),
            days: count(6),
            enforced: text(7) == "enforce",
            description: text(8).to_string(),
            changed_by: text(9).to_string(),
            reason: text(10).to_string(),
            changed_at: row.get(11).cloned().flatten(),
        }
    }

    pub fn mode(&self) -> &'static str {
        if self.enforced { "enforce" } else { "shadow" }
    }

    /// How often people agreed, or `None` when nobody decided a case.
    pub fn accuracy(&self) -> Option<f64> {
        (self.decided > 0).then(|| self.agreed as f64 / self.decided as f64)
    }

    pub fn is_executable(&self) -> bool {
        EXECUTABLE_ACTIONS.contains(&self.action_type.as_str())
    }

    pub fn is_enough(&self) -> bool {
        self.decided >= self.min_samples
            && self.accuracy().is_some_and(|accuracy| accuracy >= self.min_accuracy)
            && self.days.is_some_and(|days| days >= self.min_days)
    }

    /// Whether an owner can turn on real changes.
    pub fn is_ready(&self) -> bool {
        self.is_executable() && self.is_enough()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn evidence(cells: &[&str]) -> Evidence {
        let row: Vec<Option<String>> =
            cells.iter().map(|cell| (!cell.is_empty()).then(|| cell.to_string())).collect();
        Evidence::from_row(&row)
    }

    #[test]
    fn all_limits_must_be_met() {
        let of = |decided, agreed, days| {
            evidence(&["remediate.tag-add", "30", "0.9", "14", decided, agreed, days]).is_ready()
        };
        assert!(of("30", "27", "14"));
        assert!(!of("29", "29", "14"), "too few cases");
        assert!(!of("30", "26", "14"), "too little agreement");
        assert!(!of("30", "30", "13"), "too few days");
    }

    #[test]
    fn an_action_without_an_executor_is_never_ready() {
        let known = evidence(&["remediate.unknown", "1", "0.5", "0", "9", "9", "90"]);
        assert!(known.is_enough() && !known.is_ready());
    }

    #[test]
    fn missing_values_are_not_zero_and_missing_limits_are_strict() {
        let empty = evidence(&["remediate.tag-add", "", "", "", "0", "0", ""]);
        assert_eq!((empty.accuracy(), empty.days, empty.mode()), (None, None, "shadow"));
        assert_eq!((empty.min_samples, empty.min_accuracy, empty.min_days), (100, 1.0, 30));
        // Limits of zero still need one decided case.
        assert!(!evidence(&["remediate.tag-add", "0", "0", "0", "0", "0", ""]).is_enough());
    }

    #[test]
    fn a_read_only_policy_stops_changes_and_a_short_deadline_is_ignored() {
        let policy = |value: Value| json!({"revision": 1, "changes": value});
        let read_only = policy(json!({"autonomy_profile": "strict-readonly"}));
        assert_eq!(stopped(None, None), None);
        assert_eq!(stopped(None, Some(&read_only)), Some(READ_ONLY_POLICY));
        assert_eq!(stopped(Some(&json!({"stopped": true})), Some(&read_only)), Some(KILL_SWITCH_ON));
        let open = json!({"stopped": false});
        assert_eq!(stopped(Some(&open), Some(&policy(json!({"autonomy_profile": "x"})))), None);
        for (minutes, seconds) in [(15, 259_200), (60, 3600), (1440, 86_400), (99_999, 259_200)] {
            let saved = policy(json!({"approval_expiry_min": minutes}));
            assert_eq!(question_lifetime_s(Some(&saved)), seconds);
        }
        assert_eq!(question_lifetime_s(None), 259_200);
    }

    #[test]
    fn a_saved_cost_alert_minimum_wins_and_the_default_follows_the_currency() {
        let policy = |amount: Value| json!({"revision": 1, "changes": {"cost_alert_min": amount}});
        for (saved, currency, expected) in [
            (None, "USD", 10),
            (None, "krw", 15_000),
            (Some(policy(json!(50))), "KRW", 50),
            (Some(policy(json!(0))), "USD", 0),
            (Some(policy(json!(-1))), "USD", 10),
            (Some(policy(json!(COST_ALERT_MIN_LIMIT + 1))), "USD", 10),
        ] {
            assert_eq!(cost_alert_min(saved.as_ref(), currency), expected, "{saved:?} {currency}");
        }
    }
}
