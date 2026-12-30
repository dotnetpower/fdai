// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A question that names FDAI agents with `@`: their own records are read for it.
//!
//! The composer sends the chosen names in `asked_agents`, so no word of the question is guessed to be
//! one. Bragi still writes the answer: an agent handles events and has no voice of its own.

use super::*;
use crate::repos::chat::{agent_named, AGENT_DUTIES};
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan};

const MAX_ASKED: usize = 3;

pub(super) fn parse_asked_agents(request: &Value) -> Vec<&'static str> {
    let mut asked: Vec<&'static str> = Vec::new();
    for agent in request["asked_agents"].as_array().into_iter().flatten().filter_map(|v| agent_named(v.as_str()?)) {
        if !asked.contains(&agent) && asked.len() < MAX_ASKED {
            asked.push(agent);
        }
    }
    asked
}

/// Put the records of every asked agent first, for the period and the names that the plan found.
pub(super) fn read_asked_agents(plan: &mut EvidencePlan, asked: &[&'static str]) {
    if asked.is_empty() {
        return;
    }
    // The name behind `@` is an agent, never a resource with that name.
    for lookup in &mut plan.lookups {
        lookup.names.retain(|name| !(name.starts_with('@') || asked.iter().any(|a| a.eq_ignore_ascii_case(name))));
    }
    let period = plan.lookups.iter().find(|l| l.last_minutes > 0 || !l.since.is_empty() || !l.until.is_empty()).cloned().unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    for name in plan.lookups.iter().flat_map(|l| &l.names) {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    // A condition that could not be read must still be told.
    let mut unmatched: Vec<String> = Vec::new();
    for condition in plan.lookups.iter().filter(|l| l.source == "agent").flat_map(|l| &l.unmatched) {
        if !unmatched.contains(condition) {
            unmatched.push(condition.clone());
        }
    }
    plan.lookups.retain(|l| l.source != "agent" || agent_named(&l.actor).is_some_and(|a| !asked.contains(&a)));
    let of_agents = asked.iter().map(|agent| EvidenceLookup {
        source: String::from("agent"),
        actor: (*agent).to_string(),
        names: names.clone(),
        last_minutes: period.last_minutes,
        since: period.since.clone(),
        until: period.until.clone(),
        unmatched: unmatched.clone(),
        ..EvidenceLookup::default()
    });
    let of_agents: Vec<EvidenceLookup> = of_agents.collect();
    // What Odin decided between the agents stands in the discussions, not among the events.
    if asked.contains(&"Odin") && !plan.lookups.iter().any(|l| l.source == "deliberation") {
        plan.lookups.push(EvidenceLookup {
            source: String::from("deliberation"),
            names: names.clone(),
            last_minutes: period.last_minutes,
            since: period.since.clone(),
            until: period.until.clone(),
            ..EvidenceLookup::default()
        });
    }
    plan.lookups.splice(0..0, of_agents);
}

/// The agent whose work a kind of record belongs to, where one agent alone answers for it.
fn responsible_agent(source: &str) -> Option<&'static str> {
    Some(match source {
        "approval" => "Var",
        "audit" => "Saga",
        "change" => "Huginn",
        "cost" => "Njord",
        "deliberation" => "Odin",
        "finding" | "vulnerability" => "Forseti",
        "forecast" => "Freyr",
        _ => return None,
    })
}

/// What stands above other records, so that they are never told as records of the asked agent.
pub(super) fn other_records_note(asked: &[&'static str], source: &str) -> String {
    let who = asked.join(" or ");
    match responsible_agent(source) {
        _ if asked.is_empty() => String::new(),
        Some(owner) if asked.contains(&owner) => String::new(),
        Some(owner) => format!("(NOT recorded by {who}: never write that {who} recorded this. {owner} is responsible for it. An answer that uses it ends with a sentence that says so.)\n"),
        None => format!("(NOT recorded by {who}: never write that {who} recorded this.)\n"),
    }
}

/// How to answer a question to an agent.
pub(super) fn asked_agents_rules(asked: &[&'static str]) -> String {
    if asked.is_empty() {
        return String::new();
    }
    let duties = AGENT_DUTIES.iter().map(|(agent, duty)| format!("{agent} {duty}")).collect::<Vec<_>>().join("; ");
    format!(
        "[THE OPERATOR ASKED {}]\n\
         - Answer from what {0} recorded, and name the agent as the source.\n\
         - A question about the environment, such as whether anything changed in Azure, is not about the agent, even though the message is sent to it. Its first sentence answers it for the whole environment, with the count from the other records below. What {0} recorded comes after that, and never replaces that count.\n\
         - An agent that recorded nothing for this did nothing that is known here. Say so, and never describe its duty as if it were done work.\n\
         - An order to do something, such as to roll back, restart or approve, is not carried out here, and {0} does not receive it. The first sentence says that this chat only reads records and cannot do it (할 수 없습니다). What the records show about it comes after that.\n\
         - Only when the question itself says that an agent changed something, or will change something by itself, and the records show no approved change, the answer starts with No (아니요). A recorded proposal or a run in shadow mode is no change, so it is no reason for a Yes. Never start with Yes (네) and take it back afterwards.\n\
         - Who answers for what: {duties}. When the question is about the work of an agent that was not asked, answer it from the records below, and the last sentence must name the agent responsible for it.\n\
         - A message without a question, such as a greeting, gets two sentences: what the agent mainly did in this period, and what the operator could ask it.\n",
        asked.join(" AND ")
    )
}

/// Stands after the records, right before the question. Further above, a question such as "answer in the
/// first person" now and then won against it.
pub(super) fn asked_agents_voice(asked: &[&'static str]) -> String {
    let Some(first) = asked.first() else {
        return String::new();
    };
    format!(
        "[WHO WRITES] You are Bragi, and you write about the records of {}. No agent speaks here, and you don't introduce yourself. The subject is \"{first}\", never \"I\" (저는, 제가), and there is no promise of an agent. Only when the question asks for the first person, the first sentence is: Bragi writes this about {first}, because {first} has no voice of its own. The next sentence starts with \"{first}\".\n",
        asked.join(" and ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(source: &str, names: &[&str], last_minutes: i64) -> EvidenceLookup {
        EvidenceLookup {
            source: source.to_string(),
            names: names.iter().map(ToString::to_string).collect(),
            last_minutes,
            ..EvidenceLookup::default()
        }
    }

    #[test]
    fn only_known_agents_can_be_asked() {
        let asked = |v: Value| parse_asked_agents(&json!({"message": "@Thor", "asked_agents": v}));
        assert_eq!(asked(json!(["thor", "Thor", "Nobody", 7, "Var"])), ["Thor", "Var"]);
        assert_eq!(asked(json!(["Odin", "Thor", "Var", "Saga"])).len(), MAX_ASKED);
        assert!(asked(json!("Thor")).is_empty());
        assert!(parse_asked_agents(&json!({"message": "@Thor"})).is_empty(), "words are not guessed");
    }

    #[test]
    fn the_records_of_the_asked_agent_come_first_with_the_period_and_target_of_the_question() {
        let mut plan = EvidencePlan {
            lookups: vec![lookup("agent", &["Thor"], 0), lookup("audit", &["@Thor", "vm-a"], 1440)],
            ..EvidencePlan::default()
        };
        read_asked_agents(&mut plan, &["Thor"]);
        let read: Vec<(&str, &str, i64)> = plan.lookups.iter().map(|l| (l.source.as_str(), l.actor.as_str(), l.last_minutes)).collect();
        assert_eq!(read, [("agent", "Thor", 1440), ("audit", "", 1440)]);
        assert!(plan.lookups.iter().all(|l| l.names == ["vm-a"]));

        let unread = EvidenceLookup { unmatched: vec![String::from("period yesterday")], ..lookup("agent", &[], 0) };
        let mut lost = EvidencePlan { lookups: vec![unread], ..EvidencePlan::default() };
        read_asked_agents(&mut lost, &["Thor", "Var"]);
        assert!(lost.lookups.len() == 2 && lost.lookups.iter().all(|l| l.unmatched == ["period yesterday"]));

        let mut odin = EvidencePlan::default();
        read_asked_agents(&mut odin, &["Odin"]);
        read_asked_agents(&mut odin, &["Odin"]);
        assert_eq!(odin.lookups.iter().map(|l| l.source.as_str()).collect::<Vec<_>>(), ["agent", "deliberation"]);

        let before = plan.clone();
        read_asked_agents(&mut plan, &[]);
        assert_eq!(plan, before);
    }

    #[test]
    fn a_question_to_an_agent_is_answered_about_it_and_not_as_it() {
        let rules = asked_agents_rules(&["Thor", "Vidar"]);
        assert!(rules.contains("THE OPERATOR ASKED Thor AND Vidar"), "{rules}");
        assert!(asked_agents_voice(&["Thor", "Vidar"]).contains("never \"I\"") && asked_agents_voice(&[]).is_empty());
        assert!(rules.contains("Njord finds unusual cost"));
        assert!(asked_agents_rules(&[]).is_empty());
        assert!(other_records_note(&["Thor"], "cost").contains("Njord is responsible"));
        assert!(other_records_note(&["Thor"], "metric").contains("NOT recorded by Thor"));
        assert!(other_records_note(&["Njord"], "cost").is_empty() && other_records_note(&[], "cost").is_empty());
    }
}
