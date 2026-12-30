// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who turned a rule on or off, and when.

use super::*;
use fdai_http_runtime::rule_switch::RULE_CHANGE_KEY_PREFIX;

const MAX_CHANGES: usize = 200;

/// The changes, newest first. `before` is the `cursor` of an earlier answer.
pub async fn fetch_rule_changes(
    db: &DbHandle,
    rule_id: Option<&str>,
    limit: Option<usize>,
    before: Option<&str>,
) -> Value {
    let limit = clamp_limit(limit, 50, MAX_CHANGES);
    let prefix = pg_quote_literal(RULE_CHANGE_KEY_PREFIX);
    let of_rule = clean_opt(rule_id)
        .map(|id| format!(" AND value->>'rule_id' = {}", pg_quote_literal(id)))
        .unwrap_or_default();
    let older = clean_opt(before)
        .map(|cursor| format!(" AND key < {prefix} || {}", pg_quote_literal(cursor)))
        .unwrap_or_default();
    let sql = format!(
        "SELECT substr(key, length({prefix}) + 1), value::text FROM state_kv \
         WHERE starts_with(key, {prefix}){of_rule}{older} ORDER BY key DESC LIMIT {}",
        limit + 1
    );
    let rows = match db.query_single_readonly(&sql).await {
        Ok(result) => result.rows,
        Err(reason) => return db.not_measured("governance", "/api/v1/governance/rules/changes", &reason),
    };
    let has_more = rows.len() > limit;
    let stored: Vec<(String, Value)> = rows
        .iter()
        .take(limit)
        .filter_map(|row| Some((cell_str(row, 0), serde_json::from_str(&cell_str(row, 1)).ok()?)))
        .collect();
    let ids: Vec<String> =
        stored.iter().filter_map(|(_, change)| change["rule_id"].as_str().map(String::from)).collect();
    let titles = resolve_rule_display_meta_map(db, &ids).await;
    let changes: Vec<Value> = stored
        .iter()
        .map(|(_, change)| {
            let id = change["rule_id"].as_str().unwrap_or("");
            let (title_ko, title_en) = match find_subscription_shield_rule(id) {
                Some(rule) => (rule.title_ko.as_str(), rule.title_en.as_str()),
                None => titles.get(id).map_or((id, id), |t| (t.title_ko.as_str(), t.title_en.as_str())),
            };
            json!({
                "at_ms": change["at_ms"], "rule_id": id, "title_ko": title_ko, "title_en": title_en,
                "before": change["before"], "after": change["after"],
                "actor_id": change["actor_id"], "actor_name": change["actor_name"],
            })
        })
        .collect();
    json!({
        "measurement_status": "measured",
        "changes": changes,
        "has_more": has_more,
        "cursor": stored.last().map(|(cursor, _)| cursor),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;
    use fdai_http_runtime::rule_switch::{save_rule_switch_sql, SwitchedBy};

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn each_real_change_names_the_person_and_both_states() {
        let graph = TestGraph::create("rule_changes", &[], &[]).await;
        let rules = json!({ "rules": [], "details": {
            "severe": { "id": "severe", "severity": "critical", "origin": "active", "category": "security",
                        "check_logic": { "kind": "rego" }, "explanation": { "title": "Severe rule" } } }});
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv VALUES ('{RULE_LIST_KV_KEY}', '{rules}')"
            ))
            .await;
        let press = async |rule: &str, enabled: bool, name: Option<&str>| {
            let by = SwitchedBy { id: "account-1", name };
            graph.run(&save_rule_switch_sql(rule, &json!({ "enabled": enabled }), true, by)).await;
        };
        // The first one changes nothing, because the rule was on already.
        press("severe", true, Some("a@example.com")).await;
        press("severe", false, Some("a@example.com")).await;
        press("severe", false, Some("b@example.com")).await;
        press("sub-shield.ap-13", false, None).await;
        press("severe", true, Some("b@example.com")).await;

        let all = fetch_rule_changes(&graph.db, None, Some(2), None).await;
        let rest = fetch_rule_changes(&graph.db, None, Some(2), all["cursor"].as_str()).await;
        let one = fetch_rule_changes(&graph.db, Some("sub-shield.ap-13"), None, None).await;
        let detail = fetch_rule_detail(&graph.db, "severe").await;
        let guard = fetch_rule_detail(&graph.db, "sub-shield.ap-13").await;
        let off = switched_off_shield_signatures(&graph.db).await;
        graph.remove().await;

        let seen = |answer: &Value| -> Vec<(String, bool, bool, Value)> {
            let list = answer["changes"].as_array().expect("changes");
            list.iter()
                .map(|c| {
                    let state = |key: &str| c[key].as_bool().expect("state");
                    (c["rule_id"].as_str().expect("id").into(), state("before"), state("after"), c["actor_name"].clone())
                })
                .collect()
        };
        assert_eq!(all["has_more"], true);
        assert_eq!(
            seen(&all),
            [("severe".into(), false, true, json!("b@example.com")), ("sub-shield.ap-13".into(), true, false, Value::Null)]
        );
        assert_eq!(seen(&rest), [("severe".into(), true, false, json!("a@example.com"))]);
        assert_eq!((&rest["has_more"], &rest["changes"][0]["title_en"]), (&json!(false), &json!("Severe rule")));
        assert_eq!(one["changes"].as_array().map(Vec::len), Some(1));
        assert_eq!((&detail["rule"]["enabled"], &guard["rule"]["enabled"]), (&json!(true), &json!(false)));
        assert_eq!(off, BTreeSet::from([String::from("AP-13")]));
    }
}
