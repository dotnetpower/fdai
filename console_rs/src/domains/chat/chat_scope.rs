// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The subscription or resource group that the operator chose for a conversation.
//!
//! It narrows every record and every live read. A question that names another place goes before it, and the
//! answer then says so, because a total of two places under the name of one misleads more than no answer.

use super::*;
use crate::repos::chat::{evidence_plan_catalog, places_of_names, run_evidence_lookups, NamedPlace};
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan, EvidencePlanCatalog, PlanSubscription};

/// Records that belong to no subscription, or that a rule of its own finds.
const WITHOUT_PLACE: [&str; 10] = ["on_call", "product", "me", "document", "note", "feature", "own_identity", "screen", "setting", "permission"];
/// What such a name stands for is no resource, so that no resource has it means nothing.
const NAMES_OF_OTHER_THINGS: [&str; 3] = ["vulnerability", "finding", "cost"];

/// What a conversation is about, chosen above the question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ChosenPlace {
    pub(super) subscription: Option<PlanSubscription>,
    pub(super) group: String,
    /// Nobody chose it. It is the subscription of the item from which the question was asked.
    pub(super) of_item: bool,
}

/// What the scope came to for one question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AppliedScope {
    /// For the model: which place the records hold, and what the answer has to say about it.
    pub(super) rules: String,
    /// The place in short, for the steps above the answer and for an answer without a model.
    pub(super) label: String,
    /// What a look into Azure may read. Empty stands for everything that FDAI observes.
    pub(super) live: EvidenceLookup,
}

/// The chosen place, or `None` when everything or a single resource is chosen.
pub(super) fn chosen_place(selected: &str, catalog: &EvidencePlanCatalog) -> Option<ChosenPlace> {
    let selected = selected.trim();
    if let Some(group) = selected.strip_prefix("rg:").map(str::trim).filter(|g| !g.is_empty()) {
        return Some(ChosenPlace { group: group.to_string(), ..ChosenPlace::default() });
    }
    let parts: Vec<&str> = selected.trim_matches('/').split('/').collect();
    let (key, rest) = if parts[0].eq_ignore_ascii_case("subscriptions") { (*parts.get(1)?, &parts[2..]) } else { (parts[0], &parts[1..]) };
    let group = match rest {
        [] => "",
        [kind, group] if ["resource-group", "resourcegroups"].iter().any(|k| kind.eq_ignore_ascii_case(k)) => group,
        // The path of a resource is an item, not a place.
        _ => return None,
    };
    let known = catalog.subscriptions.iter().find(|s| s.scope.eq_ignore_ascii_case(key) || s.id.eq_ignore_ascii_case(key)).cloned();
    let is_id = key.starts_with("scope-") || crate::account_profile::is_uuid(key);
    // A subscription that left the inventory still narrows, or the answer would be about all the others.
    let subscription = known.or_else(|| is_id.then(|| PlanSubscription { name: String::from("that FDAI does not observe"), scope: key.to_lowercase(), id: String::new() }))?;
    Some(ChosenPlace { subscription: Some(subscription), group: group.to_string(), of_item: false })
}

/// The subscription of the item from which the question was asked: from its path, or from the name that its
/// panel shows. An item of several subscriptions has no single one.
fn item_place(paths: &[&str], shown: &[String], catalog: &EvidencePlanCatalog) -> Option<ChosenPlace> {
    let of = |subscription: PlanSubscription| Some(ChosenPlace { subscription: Some(subscription), group: String::new(), of_item: true });
    for path in paths {
        let path = path.trim().trim_start_matches('/');
        let key = path.get(..14).filter(|start| start.eq_ignore_ascii_case("subscriptions/")).map_or(path, |_| &path[14..]).split('/').next().unwrap_or("");
        if let Some(found) = catalog.subscriptions.iter().find(|s| !key.is_empty() && (s.scope.eq_ignore_ascii_case(key) || s.id.eq_ignore_ascii_case(key))) {
            return of(found.clone());
        }
    }
    // A plain word can be a name here, when it stands alone as one value.
    let is_value = |name: &str| shown.iter().flat_map(|line| line.split(" · ")).any(|part| part.rsplit(": ").next().unwrap_or(part).trim().eq_ignore_ascii_case(name));
    let mut found = written_in(&shown.join("\n"), &catalog.subscriptions);
    found.extend(catalog.subscriptions.iter().filter(|s| !s.name.is_empty() && !found.contains(s) && is_value(&s.name)).cloned().collect::<Vec<_>>());
    if found.len() == 1 { of(found.remove(0)) } else { None }
}

impl ChosenPlace {
    fn label(&self) -> String {
        label_of(self.subscription.as_slice(), if self.group.is_empty() { &[] } else { std::slice::from_ref(&self.group) })
    }

    /// Where the scope comes from, as the beginning of a sentence.
    fn origin(&self) -> String {
        if self.of_item {
            format!("The question comes from an open item in {}", self.label())
        } else {
            format!("The operator chose {} for this conversation", self.label())
        }
    }

    /// What the scope is called when an answer leaves it.
    fn noun(&self) -> &'static str {
        if self.of_item { "the subscription of the open item" } else { "the chosen scope" }
    }

    fn put_on(&self, lookup: &mut EvidenceLookup) {
        lookup.subscriptions = self.subscription.iter().cloned().collect();
        lookup.resource_groups = if self.group.is_empty() { Vec::new() } else { vec![self.group.clone()] };
    }
}

fn label_of(subscriptions: &[PlanSubscription], groups: &[String]) -> String {
    let names = subscriptions.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    match (names.is_empty(), groups.is_empty()) {
        (false, false) => format!("resource group {} in subscription {names}", groups.join(", ")),
        (false, true) => format!("subscription {names}"),
        (true, false) => format!("resource group {}", groups.join(", ")),
        (true, true) => String::from("all subscriptions"),
    }
}

/// The model can miss a subscription that the question writes in full. A name that is a plain word can mean
/// something else, so only a name with a digit, a dash or a space counts here.
fn written_in(question: &str, subscriptions: &[PlanSubscription]) -> Vec<PlanSubscription> {
    let question = question.to_lowercase();
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let mut left = question.clone();
    let mut found = Vec::new();
    let mut by_length: Vec<&PlanSubscription> = subscriptions.iter().collect();
    by_length.sort_by_key(|s| std::cmp::Reverse(s.name.len()));
    for one in by_length {
        let name = one.name.to_lowercase();
        let is_telling = name.chars().count() >= 4 && name.chars().any(|c| !c.is_alphabetic());
        for wanted in [&name, &one.id.to_lowercase()] {
            if wanted.is_empty() || wanted == &name && !is_telling {
                continue;
            }
            let at = left.match_indices(wanted.as_str()).map(|(at, _)| at).find(|at| {
                !left[..*at].chars().next_back().is_some_and(is_part) && !left[at + wanted.len()..].chars().next().is_some_and(is_part)
            });
            if let Some(at) = at {
                left.replace_range(at..at + wanted.len(), " ");
                found.push(one.clone());
                break;
            }
        }
    }
    found
}

/// Puts the place on every lookup. `named` holds where the resources lie whose names the lookups have.
fn place_lookups(plan: &mut EvidencePlan, chosen: Option<&ChosenPlace>, named: &[NamedPlace], question: &str, catalog: &EvidencePlanCatalog) -> AppliedScope {
    let everywhere = plan.lookups.iter().any(|l| l.everywhere);
    let mut asked: Vec<PlanSubscription> = Vec::new();
    for one in plan.lookups.iter().flat_map(|l| &l.subscriptions) {
        if !asked.contains(one) {
            asked.push(one.clone());
        }
    }
    if asked.is_empty() && !everywhere {
        asked = written_in(question, &catalog.subscriptions);
    }
    // The model also repeats the chosen subscription where the question names none. Next to a chosen group,
    // only a question that writes the subscription means all of it.
    let is_chosen = |one: &PlanSubscription| chosen.and_then(|c| c.subscription.as_ref()).is_some_and(|s| s.scope.eq_ignore_ascii_case(&one.scope));
    if asked.len() == 1 && is_chosen(&asked[0]) && (chosen.is_some_and(|c| c.group.is_empty()) || written_in(question, &catalog.subscriptions).is_empty()) {
        for lookup in &mut plan.lookups {
            let names = std::mem::take(&mut lookup.subscriptions);
            if lookup.source != "access" {
                lookup.names.retain(|name| !names.iter().chain(&asked).any(|s| s.name.eq_ignore_ascii_case(name) || s.id.eq_ignore_ascii_case(name)));
            }
        }
        asked.clear();
    }
    // The records of one subscription next to those of all the others would be taken for the same place.
    if !asked.is_empty() {
        for lookup in plan.lookups.iter_mut().filter(|l| l.subscriptions.is_empty() && !l.everywhere && !WITHOUT_PLACE.contains(&l.source.as_str())) {
            lookup.subscriptions.clone_from(&asked);
            if lookup.source != "access" {
                lookup.names.retain(|name| !asked.iter().any(|s| s.name.eq_ignore_ascii_case(name) || s.id.eq_ignore_ascii_case(name)));
            }
        }
    }
    // The name of a subscription is also read as a request for its entry, and the answer then counts groups
    // where the question counts resources.
    let asks_for_places = { let q = question.to_lowercase(); q.contains("그룹") || q.contains("group") };
    for lookup in plan.lookups.iter_mut().filter(|l| l.source == "resource" && !l.subscriptions.is_empty() && !asks_for_places) {
        lookup.types.retain(|kind| !["resource-group", "subscription"].contains(&kind.as_str()));
    }
    let of_question = |label: String| AppliedScope {
        rules: chosen.map_or_else(
            || format!("[SCOPE] The question names a place itself. The records below hold only {label}, unless a line says otherwise. Name it in the first sentence of the answer.\n"),
            |chosen| format!(
                "[SCOPE] {}, but this question names {label} itself, which goes first. The records below hold {label}. Say in the first sentence that the answer is about {label} and not about {}.\n",
                chosen.origin(), chosen.noun()
            ),
        ),
        live: EvidenceLookup { subscriptions: asked.clone(), ..EvidenceLookup::default() },
        label,
    };
    if !asked.is_empty() {
        return of_question(label_of(&asked, &[]));
    }
    let Some(chosen) = chosen else { return AppliedScope::default() };
    if everywhere {
        return of_question(label_of(&[], &[]));
    }
    let same = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
    let in_chosen = |place: &NamedPlace| {
        chosen.subscription.as_ref().is_none_or(|s| same(&s.scope, &place.scope)) && (chosen.group.is_empty() || same(&chosen.group, &place.group))
    };
    let mut elsewhere: Vec<String> = Vec::new();
    let mut unlimited: Vec<String> = Vec::new();
    let mut own_groups: Vec<String> = Vec::new();
    for lookup in plan.lookups.iter_mut().filter(|l| !WITHOUT_PLACE.contains(&l.source.as_str())) {
        if !lookup.resource_groups.is_empty() {
            let lies_there = |group: &String| named.iter().any(|place| place.name.is_empty() && same(&place.group, group) && chosen.subscription.as_ref().is_none_or(|s| same(&s.scope, &place.scope)));
            if lookup.resource_groups.iter().all(lies_there) {
                lookup.subscriptions = chosen.subscription.iter().cloned().collect();
            }
            if lookup.subscriptions.is_empty() && chosen.subscription.is_some() || !chosen.group.is_empty() && !lookup.resource_groups.iter().all(|g| same(g, &chosen.group)) {
                own_groups.extend(lookup.resource_groups.iter().filter(|g| !own_groups.contains(g)).cloned().collect::<Vec<_>>());
            }
            continue;
        }
        let places = |name: &String| named.iter().filter(|place| !place.name.is_empty() && same(&place.name, name)).collect::<Vec<_>>();
        let outside: Vec<&String> = lookup.names.iter().filter(|name| { let p = places(name); !p.is_empty() && !p.iter().any(|place| in_chosen(place)) }).collect();
        let unknown: Vec<&String> = lookup.names.iter().filter(|name| places(name).is_empty()).collect();
        if outside.is_empty() && (unknown.is_empty() || NAMES_OF_OTHER_THINGS.contains(&lookup.source.as_str())) {
            chosen.put_on(lookup);
            continue;
        }
        for name in outside {
            let place = places(name)[0];
            let subscription: Vec<PlanSubscription> = catalog.subscriptions.iter().filter(|s| same(&s.scope, &place.scope)).cloned().collect();
            elsewhere.push(format!("{name} is in {}", label_of(&subscription, std::slice::from_ref(&place.group))));
        }
        unlimited.extend(unknown.into_iter().cloned());
    }
    elsewhere.sort();
    elsewhere.dedup();
    unlimited.sort();
    unlimited.dedup();
    let label = chosen.label();
    let mut rules = format!("[SCOPE] {}. ", chosen.origin());
    if !own_groups.is_empty() {
        rules.push_str(&format!("This question names resource group {} itself, which goes first. Say in the first sentence that the answer is about it and not about {}.\n", own_groups.join(", "), chosen.noun()));
        return AppliedScope { rules, label: label_of(&[], &own_groups), live: EvidenceLookup { resource_groups: own_groups, ..EvidenceLookup::default() } };
    }
    if elsewhere.is_empty() && unlimited.is_empty() {
        rules.push_str(if chosen.of_item {
            "The records below hold only this subscription, unless a line says otherwise. Name the subscription once in the answer, so that nobody takes it for the whole environment.\n"
        } else { "The records below hold only this scope, unless a line says otherwise. Name this scope in the first sentence of the answer, so that nobody takes a number for the whole environment. Records without a subscription, such as addresses, accounts and sign-ins, are not in these numbers.\n" });
        let mut live = EvidenceLookup::default();
        chosen.put_on(&mut live);
        return AppliedScope { rules, label, live };
    }
    if !elsewhere.is_empty() {
        rules.push_str(&format!("The question names something outside of it: {}. Say so in the first sentence. ", elsewhere.join("; ")));
    }
    if !unlimited.is_empty() {
        rules.push_str(&format!("The records about {} were looked for everywhere, not only in this scope. ", unlimited.join(", ")));
    }
    rules.push_str("Other records hold only the chosen scope.\n");
    AppliedScope { rules, label: String::from("beyond the chosen scope"), live: EvidenceLookup::default() }
}

/// Narrows the lookups of a plan to the place of the question, or to the chosen one.
pub(super) async fn apply(state: &AppState, req: &ParsedStreamRequest, plan: &mut EvidencePlan, catalog: &EvidencePlanCatalog) -> AppliedScope {
    let chosen = chosen_place(&req.selected_node, catalog).or_else(|| {
        let of_focus = req.focus_context.as_ref().map_or("", |focus| focus.entity_id.as_str());
        item_place(&[&req.selected_node, of_focus], req.screen_text.item_lines(), catalog)
    });
    let names: Vec<String> = plan.lookups.iter().flat_map(|l| &l.names).cloned().collect();
    let groups: Vec<String> = plan.lookups.iter().flat_map(|l| &l.resource_groups).cloned().collect();
    let named = if chosen.is_some() && !(names.is_empty() && groups.is_empty()) { places_of_names(&state.db, &names, &groups).await } else { Vec::new() };
    let mut applied = place_lookups(plan, chosen.as_ref(), &named, &req.raw_prompt, catalog);
    if plan.lookups.is_empty() && !plan.live {
        // Nothing is read, such as for a greeting or a question about the product.
        applied.rules.clear();
        applied.label.clear();
    }
    applied
}

/// Whether something else than everything or one item is chosen.
pub(super) fn is_place(selected: &str) -> bool {
    chosen_place(selected, &EvidencePlanCatalog::default()).is_some()
}

/// The numbers above the chat, for the chosen place. Those of everything next to its name would be wrong.
pub(super) async fn put_counts(db: &crate::db::DbHandle, selected: &str, context: &mut Value) {
    if !is_place(selected) {
        return;
    }
    let Some(chosen) = evidence_plan_catalog(db).await.and_then(|catalog| chosen_place(selected, &catalog)) else { return };
    let lookups = [("resource", ""), ("incident", "open"), ("approval", "")].map(|(source, state)| {
        let mut lookup = EvidenceLookup { source: String::from(source), states: Some(String::from(state)).filter(|s| !s.is_empty()).into_iter().collect(), ..EvidenceLookup::default() };
        chosen.put_on(&mut lookup);
        lookup
    });
    let read = run_evidence_lookups(db, &lookups).await;
    let total = |source: &str| read.iter().find(|r| r.source == source).and_then(|r| r.total);
    for (part, resource, incident) in [("counts", "resource_instances", "active_incidents"), ("summary", "azure_resources_total", "open_incidents")] {
        context[part][resource] = json!(total("resource"));
        context[part][incident] = json!(total("incident"));
        context[part]["hil_pending"] = json!(total("approval"));
    }
    // What FDAI did is one list for the whole installation.
    context["summary"]["audits_total"] = Value::Null;
    context["summary"]["scope"] = json!(selected);
}

/// What Core has to keep a live read to.
pub(super) fn live_place(live: &EvidenceLookup) -> Value {
    json!({
        "subscriptions": live.subscriptions.iter().map(|s| if s.id.is_empty() { &s.scope } else { &s.id }).collect::<Vec<_>>(),
        "groups": live.resource_groups,
    })
}

/// The place in the words of the screen.
pub(super) fn shown_label(label: &str, english: bool) -> String {
    if english {
        return label.to_string();
    }
    match label {
        "all subscriptions" => return String::from("전체 구독"),
        "beyond the chosen scope" => return String::from("고른 범위 밖까지"),
        _ => {}
    }
    let label = label.replace("that FDAI does not observe", "(FDAI가 관측하지 않음)");
    if let Some((group, subscription)) = label.strip_prefix("resource group ").and_then(|rest| rest.split_once(" in subscription ")) {
        return format!("구독 {subscription}의 리소스 그룹 {group}");
    }
    label.replacen("subscription ", "구독 ", 1).replacen("resource group ", "리소스 그룹 ", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(name: &str, n: u8) -> PlanSubscription {
        PlanSubscription { name: name.into(), scope: format!("scope-{n}"), id: format!("0000000{n}-0000-0000-0000-000000000000") }
    }

    fn catalog() -> EvidencePlanCatalog {
        EvidencePlanCatalog { subscriptions: vec![sub("shop-1", 1), sub("shop-12", 2), sub("Test", 3)], ..EvidencePlanCatalog::default() }
    }

    fn ask(lookups: Vec<EvidenceLookup>) -> EvidencePlan {
        EvidencePlan { intent: String::from("answer"), lookups, ..EvidencePlan::default() }
    }

    fn of(source: &str) -> EvidenceLookup {
        EvidenceLookup { source: source.into(), ..EvidenceLookup::default() }
    }

    fn at(name: &str, n: u8, group: &str) -> NamedPlace {
        NamedPlace { name: name.into(), scope: format!("scope-{n}"), group: group.into() }
    }

    fn run(plan: &mut EvidencePlan, selected: &str, named: &[NamedPlace], question: &str) -> AppliedScope {
        let catalog = catalog();
        place_lookups(plan, chosen_place(selected, &catalog).as_ref(), named, question, &catalog)
    }

    #[test]
    fn a_choice_is_a_subscription_or_a_group_and_no_resource() {
        let catalog = catalog();
        let read = |selected: &str| chosen_place(selected, &catalog);
        assert_eq!(read("scope-1").expect("one").subscription, Some(sub("shop-1", 1)));
        assert_eq!(read("00000002-0000-0000-0000-000000000000").expect("id").subscription, Some(sub("shop-12", 2)));
        let group = read("scope-1/resource-group/rg-a").expect("group");
        assert_eq!((group.label(), group.group.as_str()), (String::from("resource group rg-a in subscription shop-1"), "rg-a"));
        assert_eq!(read("rg:rg-a").expect("name").label(), "resource group rg-a");
        for other in ["active-scope", "", "vm-1", "scope-1/resource-group/rg-a/providers/microsoft.compute/virtualmachines/vm-1"] {
            assert_eq!(read(other), None, "{other}");
        }
        // Its records are gone, which is no reason to answer with those of the others.
        assert_eq!(read("scope-9").expect("gone").subscription.expect("kept").scope, "scope-9");
    }

    #[test]
    fn an_open_item_gives_its_subscription_unless_it_has_several() {
        let catalog = catalog();
        let of = |paths: &[&str], shown: &[&str]| item_place(paths, &shown.iter().map(ToString::to_string).collect::<Vec<_>>(), &catalog).map(|p| p.label());
        assert_eq!(of(&["scope-1/resource-group/rg-a/providers/microsoft.compute/virtualmachines/vm-1"], &["shop-12"]).as_deref(), Some("subscription shop-1"));
        assert_eq!(of(&["", "/subscriptions/00000002-0000-0000-0000-000000000000/resourceGroups/rg"], &[]).as_deref(), Some("subscription shop-12"));
        assert_eq!(of(&["ALT-1"], &["VM 중지", "구독: shop-12 · 그룹: rg-a"]).as_deref(), Some("subscription shop-12"));
        assert_eq!(of(&["ALT-1"], &["구독", "Test"]).as_deref(), Some("subscription Test"));
        assert_eq!(of(&["ALT-1"], &["Test 결과를 확인하세요"]), None, "a word in a sentence is no name");
        assert_eq!(of(&["ALT-1"], &["shop-1", "shop-12"]), None);
        assert_eq!(of(&["active-scope", ""], &[]), None);
        let place = item_place(&["scope-1/x"], &[], &catalog);
        let mut plan = ask(vec![of_alert()]);
        let applied = place_lookups(&mut plan, place.as_ref(), &[], "다른 알림도 있어?", &catalog);
        assert_eq!(plan.lookups[0].subscriptions, [sub("shop-1", 1)]);
        assert!(applied.rules.contains("open item in subscription shop-1") && applied.rules.contains("Name the subscription once"), "{}", applied.rules);
        assert!(!applied.rules.contains("The operator chose"), "{}", applied.rules);
        let applied = place_lookups(&mut ask(vec![of_alert()]), place.as_ref(), &[], "shop-12의 알림은?", &catalog);
        assert!(applied.rules.contains("not about the subscription of the open item"), "{}", applied.rules);
    }

    fn of_alert() -> EvidenceLookup {
        of("alert")
    }

    #[test]
    fn every_record_is_narrowed_to_the_choice() {
        let mut plan = ask(vec![of("resource"), of("alert"), of("cost"), of("product")]);
        let applied = run(&mut plan, "scope-1", &[], "리소스가 몇 개야?");
        assert!(plan.lookups[..3].iter().all(|l| l.subscriptions == [sub("shop-1", 1)]));
        assert!(plan.lookups[3].subscriptions.is_empty());
        assert!(applied.rules.contains("chose subscription shop-1") && applied.rules.contains("first sentence"), "{}", applied.rules);
        assert_eq!(live_place(&applied.live)["subscriptions"], json!([sub("shop-1", 1).id]));
        assert_eq!(run(&mut ask(vec![of("resource")]), "active-scope", &[], "리소스가 몇 개야?"), AppliedScope::default());
    }

    #[test]
    fn a_place_in_the_question_goes_first_and_is_told() {
        let named = EvidenceLookup { subscriptions: vec![sub("shop-12", 2)], ..of("resource") };
        let mut plan = ask(vec![named, of("alert")]);
        let applied = run(&mut plan, "scope-1", &[], "x");
        assert!(plan.lookups.iter().all(|l| l.subscriptions == [sub("shop-12", 2)]), "no lookup stays with the other one");
        assert!(applied.rules.contains("chose subscription shop-1") && applied.rules.contains("not about the chosen scope"), "{}", applied.rules);
        assert_eq!(applied.live.subscriptions, [sub("shop-12", 2)]);
        // The model did not notice the name, and the longer name is not taken for the shorter one.
        let mut plan = ask(vec![EvidenceLookup { names: vec![String::from("shop-12")], ..of("resource") }]);
        run(&mut plan, "scope-1", &[], "shop-12의 리소스는 몇 개야?");
        assert_eq!((plan.lookups[0].subscriptions.as_slice(), plan.lookups[0].names.len()), ([sub("shop-12", 2)].as_slice(), 0));
        // The entry of the subscription itself is not what a count of its resources asks for.
        for (question, left) in [("shop-12의 리소스는 몇 개야?", 0), ("shop-12의 리소스 그룹은 몇 개야?", 1)] {
            let mut plan = ask(vec![EvidenceLookup { types: vec![String::from("resource-group")], ..of("resource") }]);
            run(&mut plan, "scope-1", &[], question);
            assert_eq!(plan.lookups[0].types.len(), left, "{question}");
        }
        // A name that is a plain word can mean something else.
        assert!(written_in("test 결과 알려줘", &catalog().subscriptions).is_empty());
        let mut plan = ask(vec![EvidenceLookup { everywhere: true, ..of("resource") }]);
        let applied = run(&mut plan, "scope-1", &[], "모든 구독");
        assert!(plan.lookups[0].subscriptions.is_empty() && applied.live == EvidenceLookup::default() && applied.label == "all subscriptions");
    }

    #[test]
    fn the_chosen_place_is_not_called_another_one() {
        let repeated = || EvidenceLookup { subscriptions: vec![sub("shop-1", 1)], ..of("resource") };
        for question in ["리소스가 몇 개야?", "shop-1의 리소스는 몇 개야?"] {
            let mut plan = ask(vec![repeated(), of("alert")]);
            let applied = run(&mut plan, "scope-1", &[], question);
            assert!(plan.lookups.iter().all(|l| l.subscriptions == [sub("shop-1", 1)]), "{question}");
            assert!(applied.rules.contains("hold only this scope") && !applied.rules.contains("not about"), "{}", applied.rules);
        }
        // Next to a group, the repeated subscription does not widen the choice, but a written one does.
        let group = "scope-1/resource-group/rg-a";
        let mut plan = ask(vec![repeated()]);
        assert_eq!(run(&mut plan, group, &[], "리소스가 몇 개야?").label, "resource group rg-a in subscription shop-1");
        assert_eq!(plan.lookups[0].resource_groups, ["rg-a"]);
        let mut plan = ask(vec![repeated()]);
        assert_eq!(run(&mut plan, group, &[], "shop-1 전체 리소스가 몇 개야?").label, "subscription shop-1");
    }

    #[test]
    fn a_named_resource_is_found_where_it_is() {
        let vm = |source: &str| EvidenceLookup { names: vec![String::from("vm-1")], ..of(source) };
        let mut plan = ask(vec![vm("resource"), of("alert")]);
        let applied = run(&mut plan, "scope-1", &[at("vm-1", 2, "rg-b")], "vm-1 상태는?");
        assert!(plan.lookups[0].subscriptions.is_empty() && plan.lookups[1].subscriptions == [sub("shop-1", 1)]);
        assert!(applied.rules.contains("vm-1 is in resource group rg-b in subscription shop-12"), "{}", applied.rules);
        assert_eq!(applied.live, EvidenceLookup::default());
        let mut plan = ask(vec![vm("resource")]);
        run(&mut plan, "scope-1", &[at("vm-1", 2, "rg-b"), at("vm-1", 1, "rg-a")], "vm-1 상태는?");
        assert_eq!(plan.lookups[0].subscriptions, [sub("shop-1", 1)], "of two with one name the chosen one is meant");
        let mut plan = ask(vec![vm("incident"), vm("vulnerability")]);
        let applied = run(&mut plan, "scope-1", &[], "vm-1");
        assert!(plan.lookups[0].subscriptions.is_empty() && !plan.lookups[1].subscriptions.is_empty());
        assert!(applied.rules.contains("looked for everywhere"), "{}", applied.rules);
    }

    #[test]
    fn a_group_of_the_question_is_read_in_the_chosen_subscription_when_it_is_there() {
        let group = || EvidenceLookup { resource_groups: vec![String::from("rg-b")], ..of("resource") };
        let mut plan = ask(vec![group()]);
        let applied = run(&mut plan, "scope-1", &[at("", 1, "rg-b"), at("", 2, "rg-b")], "rg-b");
        assert_eq!((plan.lookups[0].subscriptions.as_slice(), applied.label.as_str()), ([sub("shop-1", 1)].as_slice(), "subscription shop-1"));
        let mut plan = ask(vec![group()]);
        let applied = run(&mut plan, "scope-1", &[at("", 2, "rg-b")], "rg-b");
        assert!(plan.lookups[0].subscriptions.is_empty() && applied.rules.contains("names resource group rg-b itself"), "{}", applied.rules);
        let mut plan = ask(vec![group()]);
        let applied = run(&mut plan, "scope-1/resource-group/rg-a", &[at("", 1, "rg-b")], "rg-b");
        assert!(applied.rules.contains("names resource group rg-b itself"), "{}", applied.rules);
    }

    #[test]
    fn the_place_is_shown_in_the_language_of_the_question() {
        for (label, korean) in [
            ("subscription shop-1", "구독 shop-1"), ("all subscriptions", "전체 구독"), ("resource group rg-a", "리소스 그룹 rg-a"),
            ("resource group rg-a in subscription shop-1", "구독 shop-1의 리소스 그룹 rg-a"),
        ] {
            assert_eq!((shown_label(label, false).as_str(), shown_label(label, true).as_str()), (korean, label));
        }
    }
}
