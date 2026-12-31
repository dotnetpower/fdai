// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which alert messages a person has muted for a while.
//!
//! A mute stops messages only: every alert is still detected, stored and able to become an incident.
//! It covers the acts of one account, or one kind of finding without an account, in named places and
//! until a fixed time. Everything that is not certainly inside a mute is told.
//!
//! An exception that a person recorded for an incident is a mute too. It lasts longer and covers only the
//! same problems of the same resources, and none of them after it got worse.

use fdai_contracts::digest::sha256_hex_raw;
use serde_json::Value;

/// One row in `state_kv` for each mute.
pub const ALERT_MUTE_KEY_PREFIX: &str = "runtime:alert-mute:";
pub const LONGEST_MUTE_SECS: i64 = 7 * 86_400;
/// A longer mute leaves out critical alerts.
pub const LONGEST_CRITICAL_MUTE_SECS: i64 = 86_400;
/// The longest exception for the problems of one incident.
pub const LONGEST_EXCEPTION_SECS: i64 = 365 * 86_400;
/// A mute stays readable this long after its end.
pub const KEEP_ENDED_SECS: i64 = 90 * 86_400;
/// A start of a name must cover this many resource groups of the same work.
pub const NAME_START_MIN_GROUPS: usize = 3;

/// Paths of the resource groups that are marked as production, one in each row.
pub const PRODUCTION_GROUPS_SQL: &str = "SELECT DISTINCT lower(id) FROM ontology_resource, \
    LATERAL jsonb_each_text(CASE WHEN jsonb_typeof(properties #> '{properties,tags}') = 'object' \
        THEN properties #> '{properties,tags}' ELSE '{}'::jsonb END) tag \
    WHERE properties->>'type' = 'resource-group' \
      AND lower(tag.key) IN ('fdai:env', 'env', 'environment') \
      AND lower(tag.value) IN ('prod', 'prd', 'production')";

/// Kinds that a person may check together. A kind that is not listed reports an act of an intruder, an
/// outage of now, or nobody has judged it yet. It is looked at first and cannot be muted.
const ORDINARY: &[&str] = &[
    "fdai.mon.al-01", "fdai.mon.al-02", "fdai.mon.al-03", "fdai.mon.al-04", "fdai.mon.al-05", "fdai.mon.al-07",
    "fdai.mon.al-08", "fdai.mon.al-09", "fdai.mon.al-10", "fdai.mon.al-11", "fdai.mon.al-18", "fdai.mon.al-19",
    "fdai.mon.al-20", "fdai.mon.al-21", "fdai.mon.al-22", "fdai.mon.al-23", "fdai.mon.al-25", "fdai.mon.al-28",
    "fdai.mon.al-29", "fdai.mon.al-31", "fdai.mon.pq-01", "fdai.mon.pq-02", "fdai.mon.pq-03", "fdai.mon.ex-04",
    "fdai.mon.ex-06", "fdai.mon.ex-10", "fdai.mon.ex-12",
    "agent_issue", "agent_verdict", "backup_job_failure", "backup_vault_failed", "capacity_running_out", "cloud_security_posture_drift",
    "cost_anomaly_spike", "credential_expiring", "fdai_installation_acts", "fdai_installation_changes",
    "fdai_installation_roles", "fdai_installation_update", "forseti_opa_violation", "hot_calibration_drift", "k8s_workload_anomaly",
    "log_error_burst", "log_volume_growth", "metric_stress_critical", "resource_health_degraded",
    "resource_health_unavailable", "resource_state_degraded", "service_health_advisory",
    "service_health_billing_notice", "service_health_planned_maintenance", "unauthorized_change",
];

/// These ask a person for something, have a setting of their own, or send no message anyway.
const NEVER_MUTED: &[&str] = &[
    "agent_issue", "agent_verdict", "fdai_installation_acts", "fdai_installation_changes", "fdai_installation_roles",
    "fdai_installation_update", "unauthorized_change",
];

/// What these alerts report goes on until somebody ends it, so it is told again after a mute.
pub const LASTING_KINDS: &[&str] = &[
    "fdai.mon.al-10", "fdai.mon.al-11", "fdai.mon.al-18", "fdai.mon.al-22", "fdai.mon.pq-02",
    "backup_job_failure", "backup_vault_failed", "capacity_running_out", "cloud_security_posture_drift", "credential_expiring",
    "forseti_opa_violation", "k8s_workload_anomaly", "metric_stress_critical", "resource_health_degraded",
    "resource_health_unavailable", "resource_state_degraded",
];

/// Whether alerts of this kind may be checked together with others.
#[must_use]
pub fn is_ordinary(kind: &str) -> bool {
    ORDINARY.contains(&kind)
}

#[must_use]
pub fn can_be_muted(kind: &str) -> bool {
    is_ordinary(kind) && !NEVER_MUTED.contains(&kind)
}

/// Who acted, as the text of an alert names it. Empty when no account is known.
#[must_use]
pub fn account_of(observation: &str) -> &str {
    let named = |key: &str| {
        let (before, rest) = observation.split_once(key)?;
        let is_word = before.chars().last().is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        is_word.then(|| rest.split([';', ']']).next().unwrap_or("").trim())
    };
    match named("actor=").or_else(|| named("caller=")).unwrap_or("") {
        // A product or a missing value is not an account.
        "unknown-caller" | "unknown" | "azure_firewall" => "",
        account => account,
    }
}

/// The account that FDAI itself wrote at the start of the details. Text of a request can hold `actor=`
/// too, and whoever wrote it must not hide behind the muted work of somebody else.
#[must_use]
pub fn recorded_account(observation: &str) -> &str {
    let details = observation.split_once('[').map_or("", |(_, details)| details);
    if details.starts_with("actor=") { account_of(details) } else { "" }
}

/// The path of a resource in the form of the inventory, in lower case:
/// `scope-<digest>/resource-group/<name>/...`. Alerts hold this form or the one of Azure.
#[must_use]
pub fn neutral_path(resource: &str) -> String {
    let low = resource.trim().trim_matches('/').to_ascii_lowercase();
    let Some(rest) = low.strip_prefix("subscriptions/") else { return low };
    let (subscription, path) = rest.split_once('/').unwrap_or((rest, ""));
    let scope = format!("scope-{}", &sha256_hex_raw(subscription.as_bytes())[..16]);
    match path.strip_prefix("resourcegroups/") {
        Some(path) => format!("{scope}/resource-group/{path}"),
        None if path.is_empty() => scope,
        None => format!("{scope}/{path}"),
    }
}

/// `scope-<digest>/resource-group/<name>` of a neutral path, or `None` outside a resource group.
#[must_use]
pub fn group_path(path: &str) -> Option<&str> {
    let mut slashes = path.match_indices('/').map(|(at, _)| at);
    let (scope_end, kind_end) = (slashes.next()?, slashes.next()?);
    let end = slashes.next().unwrap_or(path.len());
    (path.starts_with("scope-") && &path[scope_end + 1..kind_end] == "resource-group" && end > kind_end + 1)
        .then(|| &path[..end])
}

#[must_use]
pub fn group_name(path: &str) -> Option<&str> {
    group_path(path)?.rsplit('/').next()
}

/// Whether every group whose name starts like this is certainly for tests: at least two parts, of which
/// one says so, and a closing hyphen.
#[must_use]
pub fn is_test_name_start(start: &str) -> bool {
    const MARKS: &[&str] = &["test", "dev", "demo", "lab", "trial", "verify", "check", "sandbox"];
    let Some(name) = start.strip_suffix('-') else { return false };
    let parts: Vec<&str> = name.split('-').collect();
    let is_mark = |part: &&str| {
        // "test2" is a test, "device" and "label" are not.
        MARKS.iter().any(|mark| part.strip_prefix(mark).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit())))
    };
    parts.len() >= 2
        && parts.iter().all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()))
        && parts.iter().any(is_mark)
        && !parts.iter().any(|part| matches!(*part, "prod" | "prd" | "production" | "live"))
}

/// Whether a change of this kind of resource weakens the protection or the watch, so it is always told.
#[must_use]
pub fn is_always_told(operation_or_type: &str) -> bool {
    // The content filter and Defender of an AI account protect it.
    const TOLD: &[&str] = &[
        "raipolicies", "defenderforaisettings", "authorization/", "diagnosticsettings", "/locks", "operationalinsights/",
        "recoveryservices/", "dataprotection/", "azurefirewalls", "firewallpolicies", "applicationfirewallpolicies",
        "microsoft.security/", "microsoft.insights/", "managedidentity/",
    ];
    let low = operation_or_type.to_ascii_lowercase();
    TOLD.iter().any(|told| low.contains(told))
}

/// The kinds of alert that a live message about a change of this kind of resource repeats. Empty for
/// everything else, and then the message is sent.
#[must_use]
pub fn kinds_of_change(operation_or_type: &str) -> &'static [&'static str] {
    const CHANGES: &[(&str, &[&str])] = &[
        ("cognitiveservices/accounts/listkeys", &["fdai.mon.al-19"]),
        ("cognitiveservices/accounts/regeneratekey", &["fdai.mon.al-19"]),
        ("cognitiveservices/accounts/deployments", &["fdai.mon.al-20"]),
        ("network/networksecuritygroups", &["fdai.mon.al-10", "fdai.mon.pq-02"]),
        ("sql/servers/firewallrules", &["fdai.mon.al-10", "fdai.mon.pq-02"]),
        ("keyvault/vaults", &["fdai.mon.al-25"]),
    ];
    let low = operation_or_type.to_ascii_lowercase();
    if is_always_told(&low) {
        return &[];
    }
    if let Some((_, kinds)) = CHANGES.iter().find(|(what, _)| low.contains(what)) {
        return kinds;
    }
    let account = low.trim_end_matches("/write").trim_end_matches("/delete");
    if account.ends_with("cognitiveservices/accounts") { &["fdai.mon.al-08"] } else { &[] }
}

/// What an alert reports, for the question whether its message is muted.
#[derive(Clone, Copy, Debug)]
pub struct Act<'a> {
    pub kind: &'a str,
    pub severity: &'a str,
    /// What the alert says in one line. Empty when it is not known, and then no exception covers it.
    pub title: &'a str,
    /// Empty when no account is known.
    pub account: &'a str,
    /// From `neutral_path`.
    pub path: &'a str,
    /// Whether the resource group is marked as production now.
    pub is_production: bool,
}

/// How bad an alert is. An unknown word is worse than all others, so it is told.
fn weight(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        "critical" => 4,
        _ => 5,
    }
}

/// One alert whose repeats an exception keeps back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub alert_id: String,
    pub kind: String,
    /// From `neutral_path`.
    pub path: String,
    pub title: String,
    pub severity: String,
    /// In lower case. Empty when no account is known.
    pub account: String,
}

impl Problem {
    fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| value[key].as_str().map(ToString::to_string);
        let problem = Self {
            alert_id: text("alert_id")?,
            kind: text("kind")?,
            path: text("path")?,
            title: text("title")?,
            severity: text("severity")?,
            account: text("account")?,
        };
        (!problem.path.is_empty() && !problem.title.is_empty()).then_some(problem)
    }

    /// Whether an exception may keep back the repeats of this alert.
    #[must_use]
    pub fn can_be_muted(&self) -> bool {
        can_be_muted(&self.kind) && weight(&self.severity) < weight("critical")
    }

    fn is_repeated_by(&self, act: &Act<'_>) -> bool {
        self.kind == act.kind
            && self.path == act.path
            && self.title == act.title
            && self.account == act.account.to_ascii_lowercase()
            && weight(act.severity) <= weight(&self.severity)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlertMute {
    pub id: String,
    /// In lower case. Empty for findings without an account.
    pub account: String,
    pub kinds: Vec<String>,
    /// Neutral paths of resource groups, or of single resources outside a group.
    pub places: Vec<String>,
    /// Instead of places: the start of the names of resource groups.
    pub name_start: String,
    pub from: i64,
    pub until: i64,
    pub is_ended: bool,
    /// Only in the exception of an incident. Then the account, the kinds and the places above mean nothing.
    pub problems: Vec<Problem>,
}

impl AlertMute {
    /// Reads a stored mute. A damaged one is `None`, so it mutes nothing.
    #[must_use]
    pub fn read(value: &Value) -> Option<Self> {
        let texts = |key: &str| -> Option<Vec<String>> {
            value[key].as_array()?.iter().map(|one| one.as_str().map(str::to_ascii_lowercase)).collect()
        };
        let problems = match &value["exception"] {
            Value::Null => Vec::new(),
            exception => {
                let problems: Vec<Problem> = exception["problems"].as_array()?.iter().map(Problem::read).collect::<Option<_>>()?;
                (!problems.is_empty()).then_some(problems)?
            }
        };
        Some(Self {
            problems,
            id: value["id"].as_str().filter(|id| !id.is_empty())?.to_string(),
            account: value["account"].as_str()?.to_ascii_lowercase(),
            kinds: texts("kinds")?,
            places: texts("places")?,
            name_start: value["name_start"].as_str()?.to_ascii_lowercase(),
            from: value["from"].as_i64()?,
            until: value["until"].as_i64()?,
            is_ended: !value["ended_at"].is_null(),
        })
    }

    /// Whether a person recorded it as the exception of an incident.
    #[must_use]
    pub fn is_exception(&self) -> bool {
        !self.problems.is_empty()
    }

    #[must_use]
    pub fn is_on(&self, now: i64) -> bool {
        let longest = if self.is_exception() { LONGEST_EXCEPTION_SECS } else { LONGEST_MUTE_SECS };
        !self.is_ended && self.from <= now && now < self.until && self.until - self.from <= longest
    }

    #[must_use]
    pub fn takes_critical(&self) -> bool {
        !self.is_exception() && self.until - self.from <= LONGEST_CRITICAL_MUTE_SECS
    }

    fn holds(&self, path: &str) -> bool {
        let group = group_path(path);
        if !self.name_start.is_empty() {
            return is_test_name_start(&self.name_start)
                && group_name(path).is_some_and(|name| name.starts_with(&self.name_start));
        }
        let place = group.unwrap_or(path);
        !place.is_empty() && self.places.iter().any(|one| one == place)
    }

    /// Whether the message about this act stays away now.
    #[must_use]
    pub fn covers(&self, act: &Act<'_>, now: i64) -> bool {
        self.is_on(now)
            && !act.is_production
            && (weight(act.severity) < weight("critical") || self.takes_critical())
            && can_be_muted(act.kind)
            && if self.is_exception() { self.problems.iter().any(|one| one.is_repeated_by(act)) } else { self.names(act) }
    }

    fn names(&self, act: &Act<'_>) -> bool {
        self.kinds.iter().any(|kind| kind == act.kind)
            && self.account == act.account.to_ascii_lowercase()
            && self.holds(act.path)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    const SUB: &str = "00000000-0000-0000-0000-000000000001";

    fn path(rest: &str) -> String {
        neutral_path(&format!("/subscriptions/{SUB}/{rest}"))
    }

    fn mute(places: &[String], name_start: &str, hours: i64) -> AlertMute {
        AlertMute::read(&json!({
            "id": "m1", "account": "Ann@example.com", "kinds": ["fdai.mon.al-25", "fdai.mon.al-14", "agent_verdict"],
            "places": places, "name_start": name_start, "from": 1000, "until": 1000 + hours * 3600,
        }))
        .unwrap()
    }

    fn act<'a>(kind: &'a str, account: &'a str, path: &'a str) -> Act<'a> {
        Act { kind, severity: "critical", title: "", account, path, is_production: false }
    }

    #[test]
    fn only_the_same_account_in_the_same_place_is_muted_and_only_until_the_end() {
        let vault = path("resourceGroups/RG-Test-1/providers/Microsoft.KeyVault/vaults/kv");
        let m = mute(&[group_path(&vault).unwrap().to_string()], "", 3);
        let own = act("fdai.mon.al-25", "ann@example.com", &vault);
        assert!(m.covers(&own, 1000) && m.covers(&own, 1000 + 3 * 3600 - 1));
        assert!(!m.covers(&own, 999) && !m.covers(&own, 1000 + 3 * 3600));
        for told in [
            act("fdai.mon.al-25", "bob@example.com", &vault),
            act("fdai.mon.al-25", "", &vault),
            act("fdai.mon.al-25", "ann@example.com", &path("resourceGroups/rg-test-10/providers/x/y/z")),
            act("fdai.mon.al-25", "ann@example.com", &path("")),
            act("fdai.mon.al-25", "ann@example.com", ""),
            act("fdai.mon.al-10", "ann@example.com", &vault),
            Act { is_production: true, ..own },
        ] {
            assert!(!m.covers(&told, 1000), "{told:?}");
        }
        assert!(!AlertMute { is_ended: true, ..m }.covers(&own, 1000));
    }

    #[test]
    fn a_kind_that_must_be_seen_is_told_in_every_mute_that_names_it() {
        let group = path("resourceGroups/rg-test-1");
        for m in [mute(&[group.clone()], "", 1), mute(&[], "rg-test-", 1)] {
            assert!(m.covers(&act("fdai.mon.al-25", "ann@example.com", &group), 1000));
            for kind in ["fdai.mon.al-14", "agent_verdict"] {
                assert!(!m.covers(&act(kind, "ann@example.com", &group), 1000), "{kind}");
            }
        }
        for kind in ["fdai.mon.al-06", "fdai.mon.al-12", "fdai.mon.al-27", "fdai.mon.ex-13", "activity_threat_hit", "a_new_kind", ""] {
            assert!(!is_ordinary(kind) && !can_be_muted(kind), "{kind}");
        }
        assert!(NEVER_MUTED.iter().all(|kind| is_ordinary(kind)) && LASTING_KINDS.iter().all(|kind| can_be_muted(kind)));
    }

    #[test]
    fn critical_alerts_are_told_in_a_mute_longer_than_a_day_and_no_mute_is_longer_than_a_week() {
        let group = path("resourceGroups/rg-test-1");
        let own = act("fdai.mon.al-25", "ann@example.com", &group);
        let week = mute(&[group.clone()], "", 7 * 24);
        assert!(!week.covers(&own, 1000) && week.covers(&Act { severity: "high", ..own }, 1000));
        assert!(mute(&[group.clone()], "", 24).covers(&own, 1000));
        assert!(!mute(&[group.clone()], "", 7 * 24 + 1).covers(&Act { severity: "high", ..own }, 1000));
    }

    #[test]
    fn an_exception_covers_the_same_problem_until_its_end_and_nothing_that_is_wider_or_worse() {
        let store = path("resourceGroups/rg-shop/providers/Microsoft.Storage/storageAccounts/s");
        let title = "Secure transfer to storage accounts should be enabled";
        let stored = |days: i64| {
            json!({
                "id": "e1", "account": "", "kinds": [], "places": [], "name_start": "", "from": 1000, "until": 1000 + days * 86_400,
                "exception": { "incident": "inc-1", "problems": [{ "alert_id": "a1", "kind": "cloud_security_posture_drift",
                    "path": store, "title": title, "severity": "medium", "account": "" }] },
            })
        };
        let m = AlertMute::read(&stored(30)).unwrap();
        let own = Act { kind: "cloud_security_posture_drift", severity: "medium", title, account: "", path: &store, is_production: false };
        assert!(m.covers(&own, 1000) && m.covers(&Act { severity: "low", ..own }, 1000 + 30 * 86_400 - 1));
        assert!(!m.covers(&own, 999) && !m.covers(&own, 1000 + 30 * 86_400));
        let other = path("resourceGroups/rg-shop/providers/Microsoft.Storage/storageAccounts/s2");
        for told in [
            Act { severity: "high", ..own },
            Act { severity: "critical", ..own },
            Act { severity: "urgent", ..own },
            Act { title: "Storage accounts should restrict network access", ..own },
            Act { title: "", ..own },
            Act { path: &other, ..own },
            Act { kind: "forseti_opa_violation", ..own },
            Act { account: "ann@example.com", ..own },
            Act { is_production: true, ..own },
        ] {
            assert!(!m.covers(&told, 1000), "{told:?}");
        }
        assert!(!AlertMute { is_ended: true, ..m }.covers(&own, 1000));
        assert!(!AlertMute::read(&stored(366)).unwrap().covers(&own, 1000));
        // What cannot be read must not become an ordinary mute.
        for broken in [json!({}), json!({ "problems": [] }), json!({ "problems": [{ "kind": "x" }] })] {
            let mut damaged = stored(1);
            damaged["exception"] = broken;
            assert_eq!(AlertMute::read(&damaged), None);
        }
    }

    #[test]
    fn a_name_start_must_say_that_it_is_for_tests() {
        for start in ["rg-test-", "rg-app-dev-", "demo21-net-", "rg-test2-"] {
            assert!(is_test_name_start(start), "{start}");
        }
        for start in ["", "rg-", "test-", "rg-test", "rg-app-", "rg-device-", "rg-label-", "rg-test-prod-", "rg--test-", "rg-*-test-"] {
            assert!(!is_test_name_start(start), "{start}");
        }
        assert!(!mute(&[], "rg-", 1).covers(&act("fdai.mon.al-25", "ann@example.com", &path("resourceGroups/rg-shop")), 1000));
    }

    #[test]
    fn both_forms_of_a_resource_are_one_path() {
        let azure = path("resourceGroups/RG-A/providers/Microsoft.Storage/storageAccounts/s");
        assert_eq!(neutral_path(&azure), azure);
        assert_eq!(group_name(&azure), Some("rg-a"));
        assert!(azure.starts_with("scope-") && group_path(&azure).unwrap().ends_with("/resource-group/rg-a"));
        for outside in ["", "scope-1", "scope-1/resource-group", "scope-1/resource-group/", "entra:users/x/y", &path("providers/a/b")] {
            assert_eq!(group_path(outside), None, "{outside}");
        }
    }

    #[test]
    fn an_account_in_the_text_of_a_request_is_not_the_one_who_acted() {
        assert_eq!(recorded_account("Deleted [actor=Ann@example.com; op=x]"), "Ann@example.com");
        for text in ["Deleted [ua=x; actor=ann@example.com]", "Deleted [ua=[actor=ann@example.com]", "actor=ann@example.com", "x [actor=unknown-caller]"] {
            assert_eq!(recorded_account(text), "", "{text}");
        }
        for (observation, account) in [
            ("changed [actor=a.person@example.com; role=Owner]", "a.person@example.com"),
            ("x [caller=11111111-2222-3333-4444-555555555555]", "11111111-2222-3333-4444-555555555555"),
            ("x [actor=unknown-caller]", ""),
            ("x [last_actor=somebody]", ""),
            ("a rule is not met", ""),
        ] {
            assert_eq!(account_of(observation), account, "{observation}");
        }
    }

    #[test]
    fn a_live_message_is_muted_only_for_changes_that_an_ordinary_alert_repeats() {
        assert_eq!(kinds_of_change("Microsoft.KeyVault/vaults/delete"), ["fdai.mon.al-25"]);
        assert_eq!(kinds_of_change("microsoft.cognitiveservices/accounts/write"), ["fdai.mon.al-08"]);
        for told in [
            "Microsoft.Authorization/roleAssignments/write",
            "microsoft.keyvault/vaults/providers/microsoft.insights/diagnosticsettings/delete",
            "microsoft.keyvault/vaults/providers/microsoft.authorization/locks/delete",
            "microsoft.cognitiveservices/accounts/raipolicies/write",
            "microsoft.compute/virtualmachines/delete",
        ] {
            assert!(kinds_of_change(told).is_empty(), "{told}");
        }
    }

    #[test]
    fn a_damaged_mute_mutes_nothing() {
        for broken in [json!(null), json!({"id": "x"}), json!({"id": "x", "account": "a", "kinds": [1], "places": [], "name_start": "", "from": 0, "until": 9})] {
            assert_eq!(AlertMute::read(&broken), None);
        }
    }
}
