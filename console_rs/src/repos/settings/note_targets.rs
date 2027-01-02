// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether a saved note still fits what it is about.
//!
//! A note stays as somebody wrote it, while the resource goes on. So each note about a resource or a resource
//! group says whether that still is in the inventory, and what was changed there since the note was saved.
//! Nothing is said when the inventory was not read.

use super::*;
use fdai_adapter_postgres::pg_quote_literal;
use std::collections::BTreeSet;

/// What was recorded about a target: times and kinds (`create`, `update`, `delete`) in small letters.
type Changes = HashMap<String, Vec<(String, String)>>;

/// The name that a note is about, in small letters.
fn name_of(item: &Value) -> Option<String> {
    if item["source_table"] == "user_memory_fact" || !matches!(item["scope"].as_str(), Some("resource" | "resource-group")) {
        return None;
    }
    let name = item["scope_ref"].as_str()?.trim().rsplit('/').next()?.to_lowercase();
    (!name.is_empty()).then_some(name)
}

/// Adds `target_state` to the notes: `gone_at` or `missing` when the target is not there, and otherwise
/// `changes` and `changed_at` when its settings were changed after the note was saved.
pub async fn add_target_state(db: &DbHandle, items: &mut [Value]) {
    let (mut names, mut groups) = (BTreeSet::new(), BTreeSet::new());
    let mut since = String::new();
    for item in items.iter() {
        let Some(name) = name_of(item) else { continue };
        if item["scope"] == "resource" { &mut names } else { &mut groups }.insert(name);
        let saved = item["created_at"].as_str().unwrap_or("");
        if since.is_empty() || saved < since.as_str() {
            since = saved.to_string();
        }
    }
    if names.is_empty() && groups.is_empty() {
        return;
    }
    let all: Vec<&String> = names.iter().chain(&groups).collect();
    let (there, changes) = tokio::join!(crate::resource_index::groups_of_names(db, &names, &groups), changes_of(db, &all, &since));
    let (Some(there), Some(changes)) = (there, changes) else { return };
    let there = |name: &str, is_group: bool| if is_group { there.contains_key(&format!("group:{name}")) } else { there.contains_key(name) };
    mark(items, there, &changes);
}

async fn changes_of(db: &DbHandle, names: &[&String], since: &str) -> Option<Changes> {
    let names: Vec<String> = names.iter().map(|name| pg_quote_literal(name)).collect();
    let sql = format!(
        "SELECT lower(regexp_replace(properties->>'target_resource_id', '^.*/', '')), properties->>'effective_at', lower(properties->>'change_type') \
         FROM ontology_resource WHERE object_type = 'Change' AND COALESCE(properties->>'change_type', '') <> '' \
           AND COALESCE(properties->>'effective_at', '') >= {} \
           AND lower(regexp_replace(properties->>'target_resource_id', '^.*/', '')) IN ({}) \
         ORDER BY properties->>'effective_at' DESC LIMIT 2000",
        pg_quote_literal(since),
        names.join(", "),
    );
    let mut known = Changes::new();
    for row in &db.query_single_readonly(&sql).await.ok()?.rows {
        known.entry(cell_str(row, 0)).or_default().push((cell_str(row, 1), cell_str(row, 2)));
    }
    Some(known)
}

fn mark(items: &mut [Value], there: impl Fn(&str, bool) -> bool, changes: &Changes) {
    for item in items {
        let Some(name) = name_of(item) else { continue };
        let saved = item["created_at"].as_str().unwrap_or("").to_string();
        let since: Vec<&(String, String)> = changes.get(&name).into_iter().flatten().filter(|(at, _)| *at > saved).collect();
        if !there(&name, item["scope"] == "resource-group") {
            let gone_at = since.iter().find(|(_, kind)| kind == "delete").map(|(at, _)| at);
            item["target_state"] = json!({ "missing": true, "gone_at": gone_at });
        } else if let Some((at, _)) = since.first() {
            item["target_state"] = json!({ "missing": false, "changes": since.len(), "changed_at": at });
        }
    }
}

/// The same for the chat, or an empty text when there is nothing to say.
pub fn target_words(item: &Value) -> String {
    let state = &item["target_state"];
    let time = |key: &str| state[key].as_str().map(crate::repos::chat::format_iso_utc_to_kst);
    if state["missing"] == true {
        return time("gone_at").map_or_else(
            || String::from("OUT OF DATE? what it is about is not in the inventory now"),
            |at| format!("OUT OF DATE: what it is about was deleted {at}"),
        );
    }
    time("changed_at").map_or_else(String::new, |at| format!("changed {} times after the note was saved, last {at}: the note may no longer fit", state["changes"]))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::repos::test_graph::TestGraph;

    fn note(scope: &str, target: &str) -> Value {
        json!({ "scope": scope, "scope_ref": target, "created_at": "2026-12-20T01:00:00Z", "source_table": "state_kv" })
    }

    #[test]
    fn a_note_says_when_its_target_is_gone_or_was_changed_later() {
        let mut notes = [note("resource", "scope-1/vm-old"), note("resource", "vm-typo"), note("resource", "VM-App"), note("resource", "vm-same"), note("resource-group", "rg-shop"), note("subscription", "subscription")];
        let changes = Changes::from([
            ("vm-old".into(), vec![("2026-12-22T00:00:00Z".into(), "delete".into())]),
            ("vm-app".into(), vec![("2026-12-24T00:00:00Z".into(), "update".into()), ("2026-12-21T00:00:00Z".into(), "update".into()), ("2026-12-01T00:00:00Z".into(), "update".into())]),
            ("vm-same".into(), vec![("2026-12-19T00:00:00Z".into(), "update".into())]),
        ]);
        mark(&mut notes, |name, is_group| is_group || matches!(name, "vm-app" | "vm-same"), &changes);
        assert_eq!(notes[0]["target_state"], json!({ "missing": true, "gone_at": "2026-12-22T00:00:00Z" }));
        assert!(target_words(&notes[0]).contains("deleted"));
        assert_eq!(notes[1]["target_state"], json!({ "missing": true, "gone_at": null }));
        assert!(target_words(&notes[1]).contains("not in the inventory"));
        assert_eq!(notes[2]["target_state"], json!({ "missing": false, "changes": 2, "changed_at": "2026-12-24T00:00:00Z" }));
        for quiet in &notes[3..] {
            assert!(quiet["target_state"].is_null() && target_words(quiet).is_empty(), "{quiet}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_changes_of_the_right_resource_are_read() {
        let graph = TestGraph::create("note_targets", &["rg-a/vm-app compute/virtualmachines"], &[]).await;
        graph
            .run(
                "INSERT INTO ontology_resource VALUES \
                 ('c1', 'Change', '{\"target_resource_id\":\"scope-1/resource-group/rg-a/providers/x/VM-App\",\"effective_at\":\"2026-12-24T00:00:00Z\",\"change_type\":\"Update\"}'), \
                 ('c2', 'Change', '{\"target_resource_id\":\"scope-1/resource-group/rg-a/providers/x/vm-app-2\",\"effective_at\":\"2026-12-25T00:00:00Z\",\"change_type\":\"update\"}')",
            )
            .await;
        let name = String::from("vm-app");
        let all = changes_of(&graph.db, &[&name], "2026-12-20T00:00:00Z").await;
        let later = changes_of(&graph.db, &[&name], "2026-12-25T00:00:00Z").await;
        graph.remove().await;
        assert_eq!(all.expect("changes"), Changes::from([(name, vec![("2026-12-24T00:00:00Z".into(), "update".into())])]));
        assert!(later.expect("changes").is_empty());
    }
}
