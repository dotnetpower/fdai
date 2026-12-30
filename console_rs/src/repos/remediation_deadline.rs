// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The one rule for how soon a published vulnerability has to be fixed.
//!
//! Every screen, the pull request check and the reports use the tier of this rule, and the days of a tier
//! come from the saved policy of the code security screen. So one CVE never has two deadlines.
//!
//! A vulnerability that attackers already use comes first: the CISA list of known exploited
//! vulnerabilities gives most of its new entries a few days, far less than any plan by severity alone.

use serde_json::{json, Map, Value};
use std::sync::RwLock;

const TIERS: [&str; 4] = ["P0", "P1", "P2", "P3"];
const POLICY_FIELDS: [&str; 4] = ["sla_p0_days", "sla_p1_days", "sla_p2_days", "sla_p3_days"];
/// Known exploited, critical, high, and the rest.
const DEFAULT_DAYS: [i64; 4] = [3, 14, 30, 90];

/// The days of the saved policy, as it was read last.
static DAYS: RwLock<[i64; 4]> = RwLock::new(DEFAULT_DAYS);

/// The tier of a published vulnerability. Public details count like a critical severity, and a likely
/// attack like a high one.
#[must_use]
pub fn tier(severity: &str, exploit_status: &str, publicly_disclosed: bool, cvss: f64) -> &'static str {
    let is = |word: &str| severity.trim().eq_ignore_ascii_case(word);
    let exploit = exploit_status.trim().to_ascii_lowercase();
    if exploit == "exploited" {
        "P0"
    } else if publicly_disclosed || is("critical") || cvss >= 9.0 {
        "P1"
    } else if exploit == "exploitation_more_likely" || is("high") || cvss >= 7.0 {
        "P2"
    } else {
        "P3"
    }
}

fn current() -> [i64; 4] {
    DAYS.read().map_or(DEFAULT_DAYS, |days| *days)
}

/// The days that the saved policy gives to a tier.
#[must_use]
pub fn days(tier: &str) -> i64 {
    let at = TIERS.iter().position(|known| *known == tier).unwrap_or(TIERS.len() - 1);
    current()[at]
}

/// `{"P0": 3, ...}`, for a screen that explains the rule or filters by it.
#[must_use]
pub fn days_by_tier() -> Value {
    Value::Object(TIERS.iter().zip(current()).map(|(tier, days)| (tier.to_string(), json!(days))).collect::<Map<_, _>>())
}

/// `14일 이내 조치`.
#[must_use]
pub fn label_ko(tier: &str) -> String {
    format!("{}일 이내 조치", days(tier))
}

/// Keeps the days of the policy that was just read from the database.
pub fn remember(policy: &Value) {
    let mut read = DEFAULT_DAYS;
    for (day, field) in read.iter_mut().zip(POLICY_FIELDS) {
        *day = policy[field].as_i64().filter(|days| *days > 0).unwrap_or(*day);
    }
    if let Ok(mut days) = DAYS.write() {
        *days = read;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_used_vulnerability_comes_before_every_severity() {
        assert_eq!(tier("low", "exploited", false, 3.1), "P0");
        assert_eq!(tier("critical", "unproven", false, 9.8), "P1");
        assert_eq!(tier("medium", "unproven", false, 9.1), "P1");
        assert_eq!(tier("High", "", false, 0.0), "P2");
        assert_eq!(tier("medium", "exploitation_more_likely", false, 5.0), "P2");
        assert_eq!(tier("medium", "", false, 5.0), "P3");
        assert_eq!(tier("undetermined", "", false, 0.0), "P3");
        assert!(DEFAULT_DAYS.is_sorted());
    }
}
