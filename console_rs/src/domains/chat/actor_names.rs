// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Names the people behind the acts of the stored activity log.
//!
//! The store keeps no email of a person. For an answer about a few resources, Core reads the same acts
//! again in the activity log of Azure, which holds the name and the email of who did them. The names stay
//! in the memory of this process for some minutes and are written to no table by this.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use super::application_log_lines::ask_core;
use super::*;
use crate::account_profile::TtlCache;
use crate::repos::chat::{LookupResult, UnnamedAct, HIDDEN_PERSON};

/// The answer waits no longer than this for the names.
const WAIT: Duration = Duration::from_secs(8);
const KEPT: Duration = Duration::from_secs(15 * 60);
const MAX_ACTS: usize = 60;
const UNKNOWN: &str = "a person whose name FDAI does not store";

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Person {
    name: String,
    email: String,
}

impl Person {
    fn text(&self) -> String {
        match (self.name.is_empty(), self.email.is_empty()) {
            (false, false) if self.name != self.email => format!("{} ({})", self.name, self.email),
            (true, _) => self.email.clone(),
            _ => self.name.clone(),
        }
    }
}

static KNOWN: LazyLock<TtlCache<Person>> = LazyLock::new(TtlCache::new);

fn key(act: &UnnamedAct, at: &str) -> String {
    format!("{}|{}|{at}", act.target, act.operation.to_ascii_lowercase())
}

/// Puts names where the store hides them, and says what is missing where there is none.
pub(super) async fn name_people(state: &AppState, auth: &SafeAuthHeaders, results: &mut [LookupResult]) {
    let mut open: Vec<(String, Value)> = Vec::new();
    // One time of every act comes first, so an act that ran often does not use up the reads of the others.
    let longest = results.iter().flat_map(|r| &r.unnamed.listed).map(|act| act.at.len()).max().unwrap_or(0);
    for turn in 0..longest {
        for (act, at) in results.iter().flat_map(|r| &r.unnamed.listed).filter_map(|act| Some((act, act.at.get(turn)?))) {
            let key = key(act, at);
            if KNOWN.get(&key).is_none() && !open.iter().any(|(known, _)| *known == key) {
                open.push((key, json!({ "target": act.target, "operation": act.operation, "at": at })));
            }
        }
    }
    open.truncate(MAX_ACTS);
    let mut why = "";
    if !open.is_empty() {
        let body = json!({ "who": open.iter().map(|(_, act)| act).collect::<Vec<_>>() });
        let answer = tokio::time::timeout(WAIT, ask_core(state, auth, "/internal/azure/read", &body)).await.ok().flatten();
        match answer.as_ref().map(|answer| &answer["who"]) {
            Some(who) if who["acts"].is_array() => {
                if !who["error"].is_null() {
                    why = "Azure refused or did not answer a read of its activity log. The identity of FDAI Core needs the role Monitoring Reader or Reader on the subscription.";
                }
                let mut looked_up = BTreeMap::new();
                for ((key, _), actor) in open.iter().zip(who["acts"].as_array().into_iter().flatten()) {
                    if let Some(person) = person_of(state, actor, &mut looked_up).await {
                        KNOWN.put(key, Some(person), KEPT);
                    }
                }
            }
            _ => why = "The activity log of Azure could not be read now, so asking again later can help.",
        }
    }
    for result in results.iter_mut().filter(|r| r.lines.iter().any(|line| line.contains(HIDDEN_PERSON))) {
        write_names(result, &|act, at| KNOWN.get(&key(act, at)).flatten(), why);
    }
}

/// The log itself holds the name. Only when it does not, the directory is asked by the object ID.
async fn person_of(state: &AppState, actor: &Value, looked_up: &mut BTreeMap<String, Person>) -> Option<Person> {
    let text = |key: &str| clean(actor[key].as_str().unwrap_or(""));
    let (caller, name, id) = (text("caller"), text("name"), text("object_id"));
    let email = if caller.contains('@') { caller.clone() } else { String::new() };
    if !name.is_empty() {
        return Some(Person { name, email });
    }
    if !id.is_empty() {
        if !looked_up.contains_key(&id) {
            let (_, mail, name) = crate::directory_search::named_account(state, &id).await;
            looked_up.insert(id.clone(), Person { name: clean(&name), email: clean(&mail) });
        }
        if let Some(found) = looked_up.get(&id).filter(|found| !found.name.is_empty()) {
            return Some(Person { name: found.name.clone(), email: if email.is_empty() { found.email.clone() } else { email } });
        }
    }
    (!caller.is_empty()).then(|| Person { name: caller, email })
}

/// A name is written by anyone, so it stays one short line and cannot look like another field.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() && !matches!(c, '|' | ';')).take(120).collect::<String>().trim().to_string()
}

fn write_names(result: &mut LookupResult, known: &dyn Fn(&UnnamedAct, &str) -> Option<Person>, why: &str) {
    let unnamed = std::mem::take(&mut result.unnamed);
    let mut sums: BTreeMap<Person, i64> = BTreeMap::new();
    let mut is_complete = unnamed.listed.iter().map(|act| act.times).sum::<i64>() == unnamed.total;
    let mut missing = 0;
    for act in &unnamed.listed {
        let mut own: Vec<(Person, i64)> = Vec::new();
        for person in act.at.iter().filter_map(|at| known(act, at)) {
            match own.iter_mut().find(|(p, _)| *p == person) {
                Some((_, times)) => *times += 1,
                None => own.push((person, 1)),
            }
        }
        let read: i64 = own.iter().map(|(_, times)| times).sum();
        let mut text = match own.as_slice() {
            [] => String::from(UNKNOWN),
            [(person, _)] => person.text(),
            several => several.iter().map(|(p, times)| format!("{} {times} times", p.text())).collect::<Vec<_>>().join(" and "),
        };
        if read < act.times {
            is_complete = false;
            if read > 0 {
                text.push_str(&format!(" (known for {read} of these {})", act.times));
            } else {
                missing += 1;
            }
        }
        for (person, times) in own {
            // Resource Graph records the same person with the email alone.
            if !person.email.is_empty() && person.text() != person.email {
                let (short, full) = (format!("| by {}", person.email), format!("| by {}", person.text()));
                result.lines.iter_mut().for_each(|line| *line = line.replace(&short, &full));
            }
            for part in [&person.name, &person.email] {
                if !part.is_empty() && !result.identifiers.contains(part) {
                    result.identifiers.push(part.clone());
                }
            }
            *sums.entry(person).or_default() += times;
        }
        if let Some(line) = result.lines.iter_mut().find(|line| **line == act.line) {
            *line = line.replacen(HIDDEN_PERSON, &text, 1);
        }
    }
    let mut sums: Vec<_> = sums.into_iter().collect();
    sums.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    let summary = if is_complete && !sums.is_empty() {
        sums.iter().map(|(person, times)| format!("{} {times} operations", person.text())).collect::<Vec<_>>().join("; ")
    } else {
        let looked_up: i64 = sums.iter().map(|(_, times)| times).sum();
        let names = sums.iter().map(|(person, times)| format!("{times} by {}", person.text())).collect::<Vec<_>>().join(", ");
        // The names are read for a part of the acts. That part is said, so nobody takes it for the whole.
        let people = unnamed.summary.replacen(HIDDEN_PERSON, "people,", 1);
        if sums.is_empty() { format!("{people}. Their names are not known") } else {
            format!(
                "{people}. WHO they are was read for {looked_up} of these {}: {names}. Name them with this share when somebody asks who did it",
                unnamed.total
            )
        }
    };
    for line in &mut result.lines {
        if !unnamed.summary.is_empty() {
            *line = line.replace(&unnamed.summary, &summary);
        }
        *line = line.replace(HIDDEN_PERSON, UNKNOWN);
    }
    result.identifiers.retain(|id| id != HIDDEN_PERSON);
    if missing > 0 {
        result.lines.push(format!(
            "For {missing} of the listed acts the person is not known. {}Azure keeps its activity log for 90 days, and the operator can open it for the resource to see who did it.",
            if why.is_empty() { String::new() } else { format!("{why} ") }
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(line: &str, at: &[&str], times: i64) -> UnnamedAct {
        UnnamedAct { line: line.into(), target: "t".into(), operation: "stop".into(), at: at.iter().map(ToString::to_string).collect(), times }
    }

    fn record(acts: Vec<UnnamedAct>, total: i64) -> LookupResult {
        let summary = format!("{HIDDEN_PERSON} {total} operations on 1 resources, last x");
        let mut lines = vec![format!("  By caller (complete): {summary}; app-1 2 operations on 1 resources, last y")];
        lines.extend(acts.iter().map(|a| a.line.clone()));
        LookupResult { lines, identifiers: vec![HIDDEN_PERSON.into()], unnamed: crate::repos::chat::UnnamedActs { listed: acts, summary, total }, ..LookupResult::default() }
    }

    fn known(_: &UnnamedAct, at: &str) -> Option<Person> {
        let person = |name: &str| Some(Person { name: name.into(), email: format!("{name}@example.com") });
        match at { "1" | "2" => person("ann"), "3" => person("bob"), _ => None }
    }

    #[test]
    fn each_act_gets_its_person_and_the_sums_only_when_all_are_known() {
        let (one, two) = (format!("- stop | by {HIDDEN_PERSON} | a"), format!("- start | by {HIDDEN_PERSON} | a | 2 times"));
        let mut read = record(vec![act(&one, &["1"], 1), act(&two, &["2", "3"], 2)], 3);
        write_names(&mut read, &known, "");
        assert_eq!(read.lines, [
            "  By caller (complete): ann (ann@example.com) 2 operations; bob (bob@example.com) 1 operations; app-1 2 operations on 1 resources, last y",
            "- stop | by ann (ann@example.com) | a",
            "- start | by ann (ann@example.com) 1 times and bob (bob@example.com) 1 times | a | 2 times",
        ]);
        assert_eq!(read.identifiers, ["ann", "ann@example.com", "bob", "bob@example.com"]);
    }

    #[test]
    fn an_unknown_person_is_said_with_the_reason() {
        let (one, two) = (format!("- stop | by {HIDDEN_PERSON} | a"), format!("- start | by {HIDDEN_PERSON} | a | 30 times"));
        let mut read = record(vec![act(&one, &["9"], 1), act(&two, &["1"], 30)], 31);
        write_names(&mut read, &known, "No access.");
        assert!(read.lines[0].contains("people, 31 operations on 1 resources, last x. WHO they are was read for 1 of these 31: 1 by ann (ann@example.com). Name"), "{}", read.lines[0]);
        assert!(read.lines[1].contains(UNKNOWN) && read.lines[2].contains("ann (ann@example.com) (known for 1 of these 30)"), "{:?}", read.lines);
        assert!(read.lines[3].starts_with("For 1 of the listed acts the person is not known. No access. Azure keeps"), "{}", read.lines[3]);
        assert!(!read.lines.join("").contains("REDACTED"));
    }
}
