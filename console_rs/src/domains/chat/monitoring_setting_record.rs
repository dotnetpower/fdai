// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What people set for the monitoring of FDAI: allowed internet addresses, approved AI models, emergency
//! accounts, normal work, limits and budgets. The store of FDAI holds it, so no question about it has to
//! look into Azure. This file only reads.

use super::*;
use crate::domains::operations::mandatory_readiness_api::{core_client, fetch_core_readiness, CoreServiceTokens};
use crate::repos::chat::{format_iso_utc_to_kst_en, LookupResult};
use crate::repos::evidence::report_schedules::format_utc_rfc3339;
use crate::repos::governance;
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, SETTING_GROUPS};
use fdai_domain_core::llm_guardrails::BudgetLimits;
use fdai_http_runtime::monitoring_settings::{work_hours, SettingKind, AZURE_CHANGE_KEY_PREFIX};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) const SOURCE: &str = "setting";

/// Entries of one group in one answer. The count is always complete.
const LISTED_ENTRIES: usize = 40;
/// What was only seen and that nobody decided about.
const LISTED_SEEN: usize = 8;

/// Everything that was read for the record. `None` is a read that failed, never an empty list.
#[derive(Default)]
struct Read {
    settings: Option<Value>,
    work: Option<Value>,
    /// What the deployment set, from Core.
    policy: Option<Value>,
    /// The recorded budget changes, oldest first.
    budgets: Option<Vec<Value>>,
    /// Names of accounts and subscriptions by their ID.
    names: HashMap<String, String>,
    ai_use: Option<BudgetLimits>,
}

pub(super) async fn record(state: &AppState, auth: &SafeAuthHeaders, lookup: &EvidenceLookup, english: bool) -> LookupResult {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let policy = async {
        let tokens = CoreServiceTokens::from_env();
        let asked = fetch_core_readiness(core_client(&state.operator_url)?, auth.authorization.as_deref(), &tokens);
        let mut body = tokio::time::timeout(Duration::from_secs(4), asked).await.ok()?.ok()?;
        body.get_mut("deployment_policy").map(Value::take).filter(Value::is_object)
    };
    let changes = format!(
        "SELECT value::text FROM state_kv WHERE starts_with(key, '{AZURE_CHANGE_KEY_PREFIX}') \
         AND value->>'kind' = 'budget' AND value->>'phase' IN ('applied', 'undone') ORDER BY key DESC LIMIT 500"
    );
    let budgets = async {
        let rows = state.db.query_single_readonly(&changes).await.ok()?.rows;
        Some(rows.iter().rev().filter_map(|row| serde_json::from_str(row.first()?.as_deref()?).ok()).collect())
    };
    let (settings, work, policy, budgets, (subscriptions, _)) = tokio::join!(
        governance::fetch_monitoring_settings(&state.db, now_ms),
        governance::fetch_normal_work(&state.db, now_ms),
        policy,
        budgets,
        crate::operations_report::subscription_names(&state.db),
    );
    let measured = |read: Value| (read["measurement_status"] == "measured").then_some(read);
    let mut read = Read { settings: measured(settings), work: measured(work), policy, budgets, names: HashMap::new(), ai_use: fdai_adapter_cloud::llm_governor::global_llm_governor().budget_limits() };
    let accounts: BTreeSet<String> = [&read.settings, &read.work]
        .into_iter()
        .flatten()
        .flat_map(|part| ["saved", "registered", "candidates", "suggestions"].into_iter().filter_map(|key| part[key].as_array()).flatten())
        .flat_map(|entry| [entry["name"].as_str(), entry["principal"].as_str()])
        .flatten()
        .filter(|id| crate::account_profile::is_uuid(id))
        .map(str::to_ascii_lowercase)
        .collect();
    if !accounts.is_empty() {
        read.names = crate::people_names::recorded_names(&state.db, &accounts).await;
    }
    read.names.extend(subscriptions.into_iter().map(|(id, name)| (id.to_ascii_lowercase(), name)));
    let mut result = compose(lookup, &read, english);
    result.counted_at = now_utc_iso();
    result
}

/// The name of a group on the screen where it is changed.
fn title(group: &str, english: bool) -> &'static str {
    let (ko, en) = match group {
        "egress" => ("허용할 외부 주소", "Allowed internet addresses"),
        "ai" => ("승인한 AI 모델과 지역", "Approved AI models and regions"),
        "emergency" => ("비상 계정", "Emergency accounts"),
        "apps" => ("평소 쓰는 슬롯과 WebJob, Key Vault를 읽는 계정", "Usual slots, WebJobs and Key Vault readers"),
        "limits" => ("알리는 기준과 업무 시간", "Limits and working hours"),
        "work" => ("정상 작업(평소 쓰는 계정)", "Normal work (the accounts normally used)"),
        _ => ("구독 예산 알림", "Budget alerts of subscriptions"),
    };
    if english { en } else { ko }
}

/// What the group decides, so that an empty list is explained and not only counted.
fn effect(group: &str) -> &'static str {
    match group {
        "egress" => "Traffic with a listed address raises no alert. While nothing is listed, traffic with every address outside the usual Microsoft services is reported.",
        "ai" => "An AI deployment outside these lists is reported. This is what the organization approved, not which deployments exist in Azure: those are resources.",
        "emergency" => "A sign-in with a listed account is reported as critical. While none is listed, such a sign-in is not told apart.",
        "apps" => "Only slots, WebJobs and Key Vault readers that are not listed are reported.",
        "limits" => "From which amount on an alert is raised. A value that nobody changed is the one of the installation.",
        "work" => "Deployments, key reads and role grants of a listed account raise no alert. While none is listed, normal deployments are reported too.",
        _ => "Azure sends an e-mail when the cost of a month is likely to pass the budget.",
    }
}

fn what_it_is(kind: &str) -> &'static str {
    match kind {
        "egress_address" => "address",
        "ai_model" => "AI model",
        "ai_sku" => "AI deployment type",
        "ai_subscription" => "subscription for AI",
        "ai_region" => "region for AI",
        "emergency_account" => "emergency account",
        "slot_name" => "deployment slot",
        "web_job" => "WebJob",
        "key_vault_caller" => "Key Vault reader",
        "egress_volume_mb" => "megabytes that one source sends in one check before it alerts",
        "mass_delete" => "resources that one account deletes within 10 minutes before it alerts",
        "secret_reads" => "Key Vault reads in a short time before it alerts",
        "log_retention_days" => "days that audit records must be kept",
        "work_hours" => "working hours in Korean time",
        "work_weekdays_only" => "Saturday and Sunday are no working days",
        "deploy" => "deployments and setting changes",
        "key_read" => "key and secret reads",
        "role_assignment" => "role grants in working hours",
        "disk_export" => "disk exports",
        "high_cost_compute" => "expensive machines",
        _ => "entry",
    }
}

fn amount_text(kind: &str, amount: u64) -> String {
    match kind {
        "work_hours" => work_hours(amount).map_or_else(|| amount.to_string(), |(start, end)| format!("{start:02}:00 to {end:02}:00")),
        "work_weekdays_only" => String::from(if amount == 1 { "yes" } else { "no" }),
        _ => amount.to_string(),
    }
}

fn time_of(entry: &Value, key: &str) -> Option<String> {
    let seconds = entry[key].as_i64().filter(|ms| *ms > 0)? / 1000;
    Some(format_iso_utc_to_kst_en(&format_utc_rfc3339(seconds)))
}

/// `, set 2026-12-30 14:00 KST by a@example.com`, with only what the record knows.
fn who_and_when(entry: &Value) -> String {
    let at = time_of(entry, "at_ms").map(|at| format!(", set {at}")).unwrap_or_default();
    let by = entry["actor_name"].as_str().filter(|n| !n.is_empty()).map(|n| format!(" by {n}")).unwrap_or_default();
    at + &by
}

fn compose(lookup: &EvidenceLookup, read: &Read, english: bool) -> LookupResult {
    let groups: Vec<&str> = SETTING_GROUPS
        .iter()
        .map(|(group, _)| *group)
        .filter(|group| lookup.kinds.is_empty() || lookup.kinds.iter().any(|asked| asked == group))
        .collect();
    let mut result = LookupResult {
        source: String::from(SOURCE),
        what: String::from("what people set for the monitoring of FDAI, as it is saved now"),
        total: Some(0),
        ..LookupResult::default()
    };
    result.lines.push(String::from(if english {
        "An Owner changes all of this on the screen Operating rules, tab Mandatory monitoring. Say that place when something is missing."
    } else {
        "An Owner changes all of this on the screen \"운영 규칙\", tab \"필수 관제\". Say that place when something is missing."
    }));
    let mut unread = 0;
    for group in &groups {
        let lines = match *group {
            "work" => work_lines(read, &mut result),
            "budget" => budget_lines(read, &mut result, groups.len() == 1),
            group => setting_lines(group, read, &mut result),
        };
        result.lines.push(format!("== {}. {}", title(group, english), effect(group)));
        match lines {
            Some(lines) => result.lines.extend(lines),
            None => {
                unread += 1;
                result.lines.push(String::from("This part could not be read now. That is not zero: say that it is not known now."));
            }
        }
    }
    if let Some(limits) = read.ai_use.as_ref().filter(|_| groups.contains(&"limits")) {
        result.total = result.total.map(|total| total + 1);
        result.listed += 1;
        result.lines.push(ai_use_line(limits, english));
    }
    if unread == groups.len() { result.failed() } else { result }
}

/// What was used so far is not said, because every service counts for itself.
fn ai_use_line(limits: &BudgetLimits, english: bool) -> String {
    let tokens = |n: u64| {
        let grouped = n.to_string().as_bytes().rchunks(3).rev().map(String::from_utf8_lossy).collect::<Vec<_>>().join(",");
        // A Korean answer counts in units of ten thousand, and a number has to stand in the record as it is told.
        if english || n < 10_000 || n % 10_000 != 0 { grouped } else { format!("{grouped} ({}만)", n / 10_000) }
    };
    let dollars = |micro: u64| format!("${:.2}", micro as f64 / 1_000_000.0);
    format!(
        "Limits of AI use by FDAI, in force now: {} tokens or {} in one hour, {} tokens or {} in one day. FDAI stops calling AI models at the first one that is reached. Each service counts for itself, and how much was used so far is not known here. They do not belong to the monitoring and are not on that screen.",
        tokens(limits.hourly_token_cap), dollars(limits.hourly_cost_microusd_cap), tokens(limits.daily_token_cap), dollars(limits.daily_cost_microusd_cap),
    )
}

impl Read {
    fn name(&self, raw: &str) -> String {
        self.names.get(&raw.to_ascii_lowercase()).map_or_else(|| raw.to_string(), |name| format!("{name} ({raw})"))
    }
}

fn count(result: &mut LookupResult, all: usize, listed: usize) {
    result.total = result.total.map(|t| t + i64::try_from(all).unwrap_or(0));
    result.listed += listed;
}

/// Whether the settings are empty because a person decided so, or because nobody looked yet.
fn when_empty(reviewed: Option<String>) -> String {
    match reviewed {
        Some(at) => format!("Nothing is registered in the Console. A person looked at it on {at} and saved nothing."),
        None => String::from("Nothing is registered in the Console, and nobody has decided about it yet."),
    }
}

fn setting_lines(group: &str, read: &Read, result: &mut LookupResult) -> Option<Vec<String>> {
    let settings = read.settings.as_ref()?;
    let of_group = |key: &str| -> Vec<&Value> {
        settings[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["kind"].as_str().and_then(SettingKind::parse).is_some_and(|kind| kind.group() == group))
            .collect()
    };
    let text = |s: &Value| {
        let (kind, name) = (s["kind"].as_str().unwrap_or(""), s["name"].as_str().unwrap_or(""));
        match (name.is_empty(), s["amount"].as_u64()) {
            (true, amount) => format!("{}: {}", what_it_is(kind), amount_text(kind, amount.unwrap_or(0))),
            (false, Some(amount)) => format!("{} {}, up to capacity {amount}", what_it_is(kind), read.name(name)),
            (false, None) => format!("{} {}", what_it_is(kind), read.name(name)),
        }
    };
    let saved = of_group("saved");
    let mut lines = Vec::new();
    if saved.is_empty() {
        lines.push(if group == "limits" {
            String::from("Nobody changed a value in the Console.")
        } else {
            when_empty(settings["reviewed"][group].as_i64().and_then(|_| time_of(&settings["reviewed"], group)))
        });
    } else {
        lines.push(format!("{} saved in the Console:", saved.len()));
        lines.extend(saved.iter().take(LISTED_ENTRIES).map(|s| format!("- {}{}", text(s), who_and_when(s))));
    }
    count(result, saved.len(), saved.len().min(LISTED_ENTRIES));
    for s in saved.iter().filter_map(|s| s["name"].as_str()) {
        result.identifier(s);
    }
    lines.extend(installed_lines(group, read));
    let seen = of_group("candidates");
    if !seen.is_empty() {
        let first: Vec<String> = seen.iter().take(LISTED_SEEN).map(|s| text(s)).collect();
        lines.push(format!(
            "NOT registered, only seen in alerts of the last {} days and still waiting for a decision: {} ({}{}).",
            settings["look_back_days"], seen.len(), first.join("; "), if seen.len() > first.len() { "; and more" } else { "" }
        ));
        for s in seen.iter().take(LISTED_SEEN).filter_map(|s| s["name"].as_str()) {
            result.identifier(s);
        }
    }
    Some(lines)
}

/// What came with the installation. Core knows it, and not the database.
fn installed_lines(group: &str, read: &Read) -> Vec<String> {
    let Some(policy) = &read.policy else {
        return vec![String::from("What the installation itself brought along could not be read now, so say that only the settings of the Console are known.")];
    };
    let of_group = SettingKind::ALL.into_iter().filter(|kind| kind.group() == group).map(SettingKind::as_str);
    if group == "limits" {
        let now: Vec<String> = of_group
            .filter_map(|kind| Some(format!("{}: {}", what_it_is(kind), amount_text(kind, policy["numbers_in_use"][kind].as_u64()?))))
            .collect();
        return (!now.is_empty()).then(|| format!("Values in use now: {}.", now.join("; "))).into_iter().collect();
    }
    let mut found = Vec::new();
    for kind in of_group {
        let names: Vec<String> = policy["lists"][kind]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                // A model comes with its largest capacity.
                let model = entry.as_array().and_then(|pair| Some(format!("{} up to capacity {}", pair.first()?.as_str()?, pair.get(1)?)));
                model.or_else(|| entry.as_str().map(|name| read.name(name)))
            })
            .collect();
        let accounts = policy["account_counts"][kind].as_u64().unwrap_or(0);
        if !names.is_empty() {
            let shown: Vec<String> = names.iter().take(LISTED_ENTRIES).cloned().collect();
            found.push(format!("{} {} ({}{})", names.len(), what_it_is(kind), shown.join(", "), if names.len() > shown.len() { ", and more" } else { "" }));
        } else if accounts > 0 {
            found.push(format!("{accounts} {}", what_it_is(kind)));
        }
    }
    vec![if found.is_empty() {
        String::from("The installation itself brought no entry along.")
    } else {
        format!("The installation itself brought along, and it is in use too: {}.", found.join("; "))
    }]
}

fn work_lines(read: &Read, result: &mut LookupResult) -> Option<Vec<String>> {
    let work = read.work.as_ref()?;
    let entries = |key: &str| work[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let text = |entry: &Value| {
        format!("{}: {}", read.name(entry["principal"].as_str().unwrap_or("")), what_it_is(entry["kind"].as_str().unwrap_or("")))
    };
    let (saved, seen) = (entries("registered"), entries("suggestions"));
    let mut lines = if saved.is_empty() {
        vec![when_empty(time_of(work, "reviewed_at_ms"))]
    } else {
        let mut lines = vec![format!("{} registered in the Console:", saved.len())];
        lines.extend(saved.iter().take(LISTED_ENTRIES).map(|s| format!("- {}{}", text(s), who_and_when(s))));
        lines
    };
    count(result, saved.len(), saved.len().min(LISTED_ENTRIES));
    if !seen.is_empty() {
        let first: Vec<String> = seen.iter().take(LISTED_SEEN).map(text).collect();
        lines.push(format!(
            "NOT registered, only seen in alerts of the last {} days: {} ({}{}).",
            work["look_back_days"], seen.len(), first.join("; "), if seen.len() > first.len() { "; and more" } else { "" }
        ));
    }
    for entry in saved.iter().take(LISTED_ENTRIES).chain(seen.iter().take(LISTED_SEEN)).filter_map(|s| s["principal"].as_str()) {
        result.identifier(entry);
    }
    Some(lines)
}

/// The budgets themselves live in Azure. FDAI knows only those that somebody made with the Console.
fn budget_lines(read: &Read, result: &mut LookupResult, alone: bool) -> Option<Vec<String>> {
    let mut now: BTreeMap<&str, (f64, &str, &Value)> = BTreeMap::new();
    for change in read.budgets.as_ref()? {
        for detail in change["details"].as_array().into_iter().flatten() {
            let Some(name) = detail["name"].as_str() else { continue };
            match detail["amount"].as_f64() {
                Some(amount) => now.insert(name, (amount, detail["unit"].as_str().unwrap_or(""), change)),
                None => now.remove(name),
            };
        }
    }
    count(result, now.len(), now.len().min(LISTED_ENTRIES));
    // Only Azure knows the budgets that were made there. That look is worth it when nothing else is asked.
    result.settings_unheld = alone && now.is_empty();
    let mut lines = vec![if now.is_empty() {
        String::from("Nobody set a budget with the Console.")
    } else {
        format!("{} set with the Console, as recorded when they were set:", now.len())
    }];
    for (name, (amount, unit, change)) in now.iter().take(LISTED_ENTRIES) {
        result.identifier(name);
        lines.push(format!("- subscription {name}: {amount} {unit} a month{}", who_and_when(change)));
    }
    lines.push(String::from("Budgets that somebody made or changed in Azure itself are not in this record: say so."));
    Some(lines)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    fn asked(kinds: &[&str]) -> EvidenceLookup {
        EvidenceLookup { source: String::from(SOURCE), kinds: kinds.iter().map(ToString::to_string).collect(), ..EvidenceLookup::default() }
    }

    fn empty() -> Read {
        Read {
            settings: Some(json!({ "look_back_days": 30, "reviewed": {}, "saved": [], "candidates": [] })),
            work: Some(json!({ "look_back_days": 30, "registered": [], "suggestions": [] })),
            policy: Some(json!({ "lists": {}, "account_counts": {}, "numbers_in_use": { "mass_delete": 10, "work_hours": 918 } })),
            budgets: Some(Vec::new()),
            names: HashMap::new(),
            ai_use: None,
        }
    }

    #[test]
    fn what_was_saved_is_told_apart_from_what_was_only_seen() {
        let read = Read {
            settings: Some(json!({
                "look_back_days": 30, "reviewed": { "egress": 1_798_000_000_000_i64 },
                "saved": [
                    { "kind": "egress_address", "name": "api.example.com", "amount": null, "at_ms": 1_798_000_000_000_i64, "actor_name": "a@example.com" },
                    { "kind": "ai_model", "name": "model-a", "amount": 50 },
                    { "kind": "ai_subscription", "name": "11111111-2222-3333-4444-555555555555", "amount": null },
                ],
                "candidates": [{ "kind": "egress_address", "name": "files.example.net", "amount": null }],
            })),
            names: HashMap::from([(String::from("11111111-2222-3333-4444-555555555555"), String::from("sub-a"))]),
            ..empty()
        };
        let found = compose(&asked(&["egress", "ai"]), &read, false);
        let text = found.lines.join("\n");
        assert_eq!((found.total, found.listed, found.is_complete()), (Some(3), 3, true));
        assert!(text.contains("- address api.example.com, set 2026-12-") && text.contains("by a@example.com"), "{text}");
        assert!(text.contains("- AI model model-a, up to capacity 50") && text.contains("sub-a (11111111-"), "{text}");
        assert!(text.contains("NOT registered, only seen") && text.contains("files.example.net"), "{text}");
        assert!(!text.contains("비상 계정"), "only the asked groups: {text}");
    }

    #[test]
    fn the_limits_of_ai_use_are_told_with_the_limits_only() {
        let read = Read { ai_use: Some(BudgetLimits::default()), ..empty() };
        let told = |kind: &str| compose(&asked(&[kind]), &read, true).lines.join("\n").contains("10,000,000 tokens or $");
        assert!(told("limits") && !told("egress"));
        assert!(ai_use_line(&BudgetLimits::default(), false).contains("75,000,000 (7500만) tokens"));
    }

    #[test]
    fn nothing_saved_is_an_answer_and_a_failed_read_is_none() {
        let found = compose(&asked(&[]), &empty(), true);
        let text = found.lines.join("\n");
        assert_eq!(found.total, Some(0));
        assert_eq!(text.matches("nobody has decided about it yet").count(), 5, "{text}");
        assert!(text.contains("before it alerts: 10") && text.contains("09:00 to 18:00"), "{text}");
        assert!(!found.settings_unheld);

        let part = compose(&asked(&["egress", "work"]), &Read { settings: None, ..empty() }, true);
        assert_eq!((part.total, part.lines.iter().any(|l| l.contains("not zero"))), (Some(0), true));
        assert_eq!(compose(&asked(&["egress"]), &Read { settings: None, ..empty() }, true).total, None);
        let text = compose(&asked(&["egress"]), &Read { policy: None, ..empty() }, true).lines.join("\n");
        assert!(text.contains("only the settings of the Console are known"), "{text}");
    }

    #[test]
    fn the_last_change_of_a_budget_counts_and_an_undone_one_is_gone() {
        let change = |phase: &str, amounts: Value| json!({ "phase": phase, "details": amounts, "actor_name": "a@example.com", "at_ms": 1_798_000_000_000_i64 });
        let read = Read {
            budgets: Some(vec![
                change("applied", json!([{ "name": "sub-a", "amount": 100.0, "unit": "USD" }, { "name": "sub-b", "amount": 7.0, "unit": "USD" }])),
                change("applied", json!([{ "name": "sub-a", "amount": 200.0, "unit": "USD" }])),
                change("undone", json!([{ "name": "sub-b", "amount": null, "unit": "USD" }])),
            ]),
            ..empty()
        };
        let found = compose(&asked(&["budget"]), &read, true);
        let text = found.lines.join("\n");
        assert_eq!((found.total, found.settings_unheld), (Some(1), false));
        assert!(text.contains("sub-a: 200 USD a month") && !text.contains("sub-b"), "{text}");
        assert!(compose(&asked(&["budget"]), &empty(), true).settings_unheld, "only Azure can answer it then");
    }
}
