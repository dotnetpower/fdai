// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Open alerts by the work that caused them. One account that changes many things without a long break
//! did one piece of work, so its alerts are checked together. Alerts without an account stay together by
//! kind. Reads only.
//!
//! An alert that is not ordinary reports an act of an intruder or an outage of now. A person looks at each
//! kind of them, so the screen never offers to check them together with the ordinary ones.

use super::alert_accounts::Accounts;
use super::alert_mutes::{now, LOOK_BACK_SECS};
use super::part2_derive_package_from_code_con::operational_alert_item;
use super::*;
use crate::directory_search::Asked;
use fdai_domain_core::{
    alert_mute::{account_of, can_be_muted, group_path, is_ordinary, neutral_path, recorded_account, PRODUCTION_GROUPS_SQL},
    anti_hallucination::parse_rfc3339_epoch_secs,
};
use std::{collections::{HashMap, HashSet}, future::Future};

const LISTED: usize = 5_000;
/// A longer pause of the same account starts the next piece of work.
const BREAK_SECS: i64 = 2 * 3600;
/// Roles that Core proved to come from the installation of FDAI are one group, also those from before it
/// could tell. They keep their severity, and a person still checks them.
const INSTALLED_ROLES: &str = "fdai_installation_roles";

struct Work {
    account: String,
    category: String,
    alerts: Vec<usize>,
    started: i64,
    ended: i64,
}

/// Groups alerts given as (account, kind, second), the largest group first.
fn group(alerts: &[(String, String, i64)]) -> Vec<Work> {
    let mut order: Vec<usize> = (0..alerts.len()).collect();
    order.sort_by_key(|&i| alerts[i].2);
    let mut works: Vec<Work> = Vec::new();
    let mut last: HashMap<(&str, &str), usize> = HashMap::new();
    for i in order {
        let (account, category, at) = &alerts[i];
        // An account is one key for all kinds, a kind is one key without an account.
        let key = if account.is_empty() { ("", category.as_str()) } else { (account.as_str(), "") };
        let open = last.get(&key).copied().filter(|&w| account.is_empty() || at - works[w].ended <= BREAK_SECS);
        let place = open.unwrap_or_else(|| {
            works.push(Work {
                account: account.clone(),
                category: if account.is_empty() { category.clone() } else { String::new() },
                alerts: Vec::new(),
                started: *at,
                ended: *at,
            });
            works.len() - 1
        });
        works[place].alerts.push(i);
        works[place].ended = *at;
        last.insert(key, place);
    }
    works.sort_by(|a, b| b.alerts.len().cmp(&a.alerts.len()).then(b.ended.cmp(&a.ended)));
    works
}

/// The open alerts and the pieces of work that caused them. A work names its alerts by their place.
pub(crate) struct OpenWorks {
    pub(crate) alerts: Vec<Value>,
    /// The key of each alert in the store.
    pub(crate) keys: Vec<String>,
    pub(crate) works: Vec<Value>,
    /// Why some accounts have no name.
    names: Value,
    /// More alerts are open than were read.
    pub(crate) more: bool,
}

pub(crate) async fn fetch_alert_works<F, R>(db: &DbHandle, names_of: F) -> Value
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    match open_works(db, names_of).await {
        Ok(read) => json!({
            "measurement_status": "measured", "alerts": read.alerts, "works": read.works, "names": read.names, "more": read.more,
        }),
        Err(reason) => json!({ "measurement_status": "not-measured", "reason": reason, "alerts": [], "works": [] }),
    }
}

/// Open alerts by work. `names_of` answers who is behind the IDs of accounts.
pub(crate) async fn open_works<F, R>(db: &DbHandle, names_of: F) -> Result<OpenWorks, &'static str>
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    open_works_where(db, "", names_of).await
}

/// `which` is a further condition, such as `AND …`, without values from outside.
pub(super) async fn open_works_where<F, R>(db: &DbHandle, which: &str, names_of: F) -> Result<OpenWorks, &'static str>
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    if !db.is_configured() {
        return Err("postgres_unconfigured");
    }
    let sql = format!(
        "SELECT key, value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND lower(COALESCE(value->>'state', '')) NOT IN ('acknowledged', 'resolved') {which} \
         ORDER BY updated_at DESC, key LIMIT {}",
        LISTED + 1
    );
    let (read, production) = tokio::join!(db.query_single_readonly(&sql), db.query_single_readonly(PRODUCTION_GROUPS_SQL));
    let read = read.map_err(|_| "postgres_unreachable")?;
    // Without the tags the offer stays, and the server still refuses to mute production.
    let production: HashSet<String> = production.map_or_else(|_| HashSet::new(), |found| found.rows.iter().map(|row| cell_str(row, 0)).collect());
    let mut alerts: Vec<Value> = read
        .rows
        .iter()
        .take(LISTED)
        .map(|row| operational_alert_item(&cell_str(row, 0), &parse_json_cell(row, 1), "open", &cell_str(row, 2)))
        .collect();
    readable_refs::name_azure_policies(db, &mut alerts).await;
    let facts: Vec<(String, String, i64)> = alerts
        .iter()
        .map(|alert| {
            let text = |key: &str| alert[key].as_str().unwrap_or("");
            let at = ["first_detected_at", "detected_at", "updated_at"].iter().find_map(|key| parse_rfc3339_epoch_secs(text(key)));
            if text("category") == "activity_threat_hit" && !text("fdai_installed").is_empty() {
                return (String::new(), String::from(INSTALLED_ROLES), at.unwrap_or(0));
            }
            (account_of(text("observation")).to_ascii_lowercase(), text("category").to_string(), at.unwrap_or(0))
        })
        .collect();
    let accounts = Accounts::read(db, facts.iter().map(|(account, _, _)| account.as_str()), names_of).await;
    let works: Vec<Value> = group(&facts)
        .iter()
        .map(|work| {
            let mut told = accounts.describe(&work.account);
            told["id"] = alerts[work.alerts[0]]["alert_id"].clone();
            told["category"] = json!(work.category);
            told["started_at"] = json!(work.started);
            told["ended_at"] = json!(work.ended);
            told["alerts"] = json!(work.alerts);
            told
        })
        .collect();
    let since = now() - LOOK_BACK_SECS;
    for (alert, (account, category, at)) in alerts.iter_mut().zip(&facts) {
        let recorded = recorded_account(alert["observation"].as_str().unwrap_or("")).to_ascii_lowercase();
        alert["look_first"] = json!(!is_ordinary(category));
        alert["at"] = json!(at);
        let path = neutral_path(alert["resource"].as_str().unwrap_or(""));
        let place = group_path(&path).unwrap_or(&path).to_string();
        // The same rules as in the mute itself, so that nothing is offered which it then refuses. An
        // account that only the text of a request names is not certain enough to mute.
        let could = can_be_muted(category) && recorded == *account && !place.is_empty() && *at >= since;
        let is_production = production.contains(&place);
        alert["can_mute"] = json!(could && !is_production);
        alert["mute_blocked"] = if could && is_production { json!("production") } else { Value::Null };
        alert["place"] = json!(place);
    }
    let keys = read.rows.iter().take(LISTED).map(|row| cell_str(row, 0)).collect();
    Ok(OpenWorks { alerts, keys, works, names: accounts.unread(), more: read.rows.len() > LISTED })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_break_starts_new_work_and_alerts_without_an_account_stay_by_kind() {
        let alert = |account: &str, kind: &str, minute: i64| (account.to_string(), kind.to_string(), minute * 60);
        let works = group(&[
            alert("a", "k1", 0),
            alert("a", "k2", 119),
            alert("b", "k1", 130),
            alert("a", "k1", 238),
            alert("a", "k1", 400),
            alert("", "gap", 0),
            alert("", "gap", 9_000),
            alert("", "other", 10),
        ]);
        let read: Vec<(&str, &str, usize)> =
            works.iter().map(|w| (w.account.as_str(), w.category.as_str(), w.alerts.len())).collect();
        assert_eq!(read, [("a", "", 3), ("", "gap", 2), ("a", "", 1), ("b", "", 1), ("", "other", 1)]);
        assert_eq!((works[0].started, works[0].ended), (0, 238 * 60));
    }

    #[tokio::test]
    async fn without_a_database_nothing_is_claimed() {
        let db = DbHandle::from_dsn_opt(None, Default::default());
        assert_eq!(fetch_alert_works(&db, |_| async { Asked::default() }).await["measurement_status"], "not-measured");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn open_alerts_are_grouped_and_an_identity_has_its_name() {
        let graph = crate::repos::test_graph::TestGraph::create("alert_works", &[], &[]).await;
        let id = "11111111-2222-3333-4444-555555555555";
        let mut sql = format!(
            "DROP TABLE IF EXISTS ontology_resource, state_kv; \
             CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO ontology_resource VALUES ('i', 'Resource', '{{\"type\": \"managed-identity\", \"name\": \"id-build\", \
               \"properties\": {{\"properties\": {{\"principalId\": \"{id}\"}}}}}}');"
        );
        sql.push_str(
            "INSERT INTO ontology_resource VALUES ('scope-0000000000000001/resource-group/rg-shop', 'Resource', \
               '{\"type\": \"resource-group\", \"properties\": {\"tags\": {\"env\": \"prod\"}}}');",
        );
        for (key, state, kind, actor, group, age) in [
            ("a", "open", "fdai.mon.al-14", "Ann@example.com", "rg-a", "2 hours"),
            ("b", "", "fdai.mon.al-25", "ann@example.com", "rg-a", "1 hour"),
            ("c", "open", "agent_verdict", id, "rg-a", "1 hour"),
            ("done", "acknowledged", "x", id, "rg-a", "1 hour"),
            ("shop", "open", "fdai.mon.al-25", "bob@example.com", "RG-shop", "1 hour"),
            ("old", "open", "fdai.mon.al-25", "cho@example.com", "rg-a", "8 days"),
            ("role-own", "open", "activity_threat_hit", "ann@example.com", "rg-a", "1 hour"),
            ("role-other", "open", "activity_threat_hit", "ann@example.com", "rg-a", "1 hour"),
            // Only an alert about a role can have the note.
            ("noted", "open", "fdai.mon.al-14", "ann@example.com", "rg-a", "1 hour"),
        ] {
            sql.push_str(&format!(
                "INSERT INTO state_kv VALUES ('runtime:operational-alert:{key}', jsonb_build_object('state', '{state}', 'category', '{kind}', \
                 'resource', 'scope-0000000000000001/resource-group/{group}/providers/a/b/c', 'observation', 'o [actor={actor}; x=1]', \
                 'first_detected_at', to_char((now() - interval '{age}') AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')));"
            ));
        }
        sql.push_str(
            "UPDATE state_kv SET value = value || '{\"fdai_installed\": \"Reader\"}' \
             WHERE key IN ('runtime:operational-alert:role-own', 'runtime:operational-alert:noted');",
        );
        graph.run(&sql).await;
        let answer = fetch_alert_works(&graph.writable(), |_| async { Asked::default() }).await;
        graph.remove().await;
        let read: Vec<(&str, &str, usize)> = answer["works"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|w| (w["by"].as_str().unwrap_or(""), w["account"].as_str().unwrap_or(""), w["alerts"].as_array().map_or(0, Vec::len)))
            .collect();
        assert_eq!(read, [("person", "ann", 4), ("service", "id-build", 1), ("system", "", 1), ("person", "bob", 1), ("person", "cho", 1)], "{answer}");
        let first = answer["alerts"].as_array().into_iter().flatten().filter(|a| a["look_first"] == true).count();
        let of = |field: &str, value: Value| -> Vec<&str> {
            answer["alerts"].as_array().into_iter().flatten().filter(|a| a[field] == value).filter_map(|a| a["alert_id"].as_str()).collect()
        };
        assert_eq!((first, of("can_mute", json!(true)).len(), of("mute_blocked", json!("production")).len()), (3, 1, 1));
        assert!(!of("look_first", json!(true)).contains(&"role-own"));
    }
}
