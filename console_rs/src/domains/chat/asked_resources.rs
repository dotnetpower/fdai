// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resources that the operator picked with `#` while typing.
//!
//! The composer sends their IDs in `asked_resources`, so a name that exists in several resource groups means
//! the picked one. An ID that the inventory does not have is ignored, and the name stays an ordinary word.

use super::planned_evidence::clean_line;
use super::*;
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan, EvidencePlanCatalog, PlanSubscription};

const MOST: usize = 5;
/// Records that belong to a resource. A lookup of one of them without any filter would answer for everything.
const OF_A_RESOURCE: &[&str] = &["resource", "metric", "alert", "change", "finding", "vulnerability", "incident", "cost", "log", "impact", "access"];

/// What the browser sent: ID and name.
pub(super) fn parse(request: &Value) -> Vec<(String, String)> {
    let mut asked: Vec<(String, String)> = Vec::new();
    for one in request["asked_resources"].as_array().into_iter().flatten() {
        let text = |key: &str, most: usize| one[key].as_str().map(str::trim).filter(|t| !t.is_empty() && t.len() <= most && !t.chars().any(char::is_control)).map(String::from);
        if let (Some(id), Some(name)) = (text("id", 600), text("name", 128)) {
            if asked.len() < MOST && !asked.iter().any(|(known, _)| *known == id) {
                asked.push((id, name));
            }
        }
    }
    asked
}

/// The question as people write it: `#` only marked the picked name.
pub(super) fn plain(question: &str, asked: &[(String, String)]) -> String {
    let mut names: Vec<&str> = asked.iter().map(|(_, name)| name.as_str()).collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names.into_iter().fold(question.to_string(), |text, name| text.replace(&format!("#{name}"), name))
}

/// A picked resource as the inventory knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Picked {
    name: String,
    kind: String,
    group: String,
    subscription: Option<PlanSubscription>,
}

pub(super) async fn known(state: &AppState, asked: &[(String, String)], catalog: &EvidencePlanCatalog) -> Vec<Picked> {
    if asked.is_empty() {
        return Vec::new();
    }
    let ids: Vec<&str> = asked.iter().map(|(id, _)| id.as_str()).collect();
    crate::resource_index::by_ids(&state.db, &ids).await.iter().map(|found| picked(found, catalog)).collect()
}

fn picked(found: &Value, catalog: &EvidencePlanCatalog) -> Picked {
    let text = |key: &str| found[key].as_str().unwrap_or("").to_string();
    let id = text("id");
    let scope = id.split('/').next().unwrap_or("");
    Picked {
        name: text("name"),
        kind: text("resource_type"),
        group: text("rg"),
        subscription: catalog.subscriptions.iter().find(|s| s.scope.eq_ignore_ascii_case(scope)).cloned(),
    }
}

/// For the model that plans what to read.
pub(super) fn for_plan(all: &[Picked]) -> String {
    let lines = all.iter().map(|one| {
        let place = one.subscription.as_ref().map_or("", |s| if s.name.is_empty() { &s.id } else { &s.name });
        format!("\n- {}", clean_line(&format!("{} | type {} | resource group {} | subscription {place}", one.name, one.kind, one.group)))
    });
    if all.is_empty() { String::new() } else { format!("\npicked resources, and the question is about exactly these:{}", lines.collect::<String>()) }
}

/// Keeps every lookup to the picked resources, and reads at least the resources themselves.
pub(super) fn keep_to(plan: &mut EvidencePlan, all: &[Picked]) {
    if all.is_empty() || plan.intent == "chat" {
        return;
    }
    let mut is_read = false;
    for lookup in plan.lookups.iter_mut().filter(|lookup| OF_A_RESOURCE.contains(&lookup.source.as_str())) {
        let is_of = |one: &&Picked| lookup.names.iter().any(|name| name.trim_start_matches('#').eq_ignore_ascii_case(&one.name));
        let mut meant: Vec<&Picked> = all.iter().filter(is_of).collect();
        // A filter of its own, such as a type or an account, looks for something around the picked ones.
        let is_open = lookup.names.is_empty() && lookup.types.is_empty() && lookup.actor.is_empty() && !lookup.has_place();
        if meant.is_empty() && is_open {
            meant = all.iter().collect();
            lookup.names = meant.iter().map(|one| one.name.clone()).collect();
        }
        if meant.is_empty() {
            continue;
        }
        is_read |= lookup.source == "resource";
        // A name beside the picked ones can be anywhere.
        if lookup.names.len() == meant.len() {
            put_place(lookup, &meant);
        }
    }
    if !is_read {
        let mut lookup = EvidenceLookup { source: String::from("resource"), names: all.iter().map(|one| one.name.clone()).collect(), ..EvidenceLookup::default() };
        put_place(&mut lookup, &all.iter().collect::<Vec<_>>());
        plan.lookups.insert(0, lookup);
    }
    // The picked resource answers which one is meant.
    plan.clarify.clear();
}

fn put_place(lookup: &mut EvidenceLookup, of: &[&Picked]) {
    (lookup.resource_groups, lookup.subscriptions) = (Vec::new(), Vec::new());
    for one in of {
        if !one.group.is_empty() && !lookup.resource_groups.contains(&one.group) {
            lookup.resource_groups.push(one.group.clone());
        }
        if let Some(subscription) = one.subscription.as_ref().filter(|s| !lookup.subscriptions.contains(s)) {
            lookup.subscriptions.push(subscription.clone());
        }
    }
    // A subscription or a group has no group of its own, and one list holds for all of them.
    if of.iter().any(|one| one.group.is_empty()) {
        lookup.resource_groups.clear();
    }
    if of.iter().any(|one| one.subscription.is_none()) {
        lookup.subscriptions.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(source: &str, names: &[&str]) -> EvidenceLookup {
        EvidenceLookup { source: source.into(), names: names.iter().map(ToString::to_string).collect(), ..EvidenceLookup::default() }
    }

    fn vm(name: &str, group: &str) -> Picked {
        let subscription = PlanSubscription { name: String::from("Prod"), scope: String::from("scope-1"), id: String::from("s-1") };
        Picked { name: name.into(), kind: String::from("compute.vm"), group: group.into(), subscription: Some(subscription) }
    }

    #[test]
    fn only_whole_entries_are_taken_and_the_mark_leaves_the_question() {
        let asked = parse(&json!({ "asked_resources": [{ "id": "a/b", "name": "vm-1" }, { "id": "a/b", "name": "vm-1" }, { "id": "c" }, 7, { "id": "a/c", "name": "vm-1-disk" }] }));
        assert_eq!(asked.len(), 2);
        assert_eq!(plain("#vm-1-disk와 #vm-1의 상태, #3번", &asked), "vm-1-disk와 vm-1의 상태, #3번");
        assert!(parse(&json!({})).is_empty());
    }

    #[test]
    fn a_name_means_the_picked_one() {
        let mut plan = EvidencePlan { intent: String::from("answer"), clarify: String::from("which?"), lookups: vec![lookup("metric", &["VM-1"]), lookup("alert", &[]), lookup("product", &[])], ..EvidencePlan::default() };
        keep_to(&mut plan, &[vm("vm-1", "rg-a")]);
        let read: Vec<(&str, &[String], &[String], usize)> = plan.lookups.iter().map(|l| (l.source.as_str(), &l.names[..], &l.resource_groups[..], l.subscriptions.len())).collect();
        let (name, group) = ([String::from("vm-1")], [String::from("rg-a")]);
        assert_eq!(read, [("resource", &name[..], &group[..], 1), ("metric", &[String::from("VM-1")][..], &group[..], 1), ("alert", &name[..], &group[..], 1), ("product", &[][..], &[][..], 0)]);
        assert!(plan.clarify.is_empty());
    }

    #[test]
    fn a_search_around_the_picked_one_stays_as_it_is() {
        let mut around = lookup("resource", &[]);
        around.types = vec![String::from("network.nsg")];
        let both = lookup("resource", &["vm-1", "db-9"]);
        let mut plan = EvidencePlan { intent: String::from("answer"), lookups: vec![around.clone(), both.clone()], ..EvidencePlan::default() };
        keep_to(&mut plan, &[vm("vm-1", "rg-a")]);
        assert_eq!(plan.lookups, [around, both]);
        let mut nothing = plan.clone();
        keep_to(&mut nothing, &[]);
        assert_eq!(nothing, plan);
    }

    #[test]
    fn a_group_has_no_group_of_its_own() {
        let mut lookup = lookup("resource", &["rg-a", "vm-1"]);
        put_place(&mut lookup, &[&vm("rg-a", ""), &vm("vm-1", "rg-b")]);
        assert!(lookup.resource_groups.is_empty());
        assert_eq!(lookup.subscriptions.len(), 1);
    }
}
