// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Operating notes that people saved, next to the records of the question.
//!
//! A note is read when the plan asks for notes or documents, and also when the question names a resource
//! or a resource group: a note such as "do not restart this one" must reach the answer without being asked for.

use super::*;
use crate::repos::settings::{add_target_state, saved_notes, target_words};

/// Notes about the whole subscription that go with a question about a named resource.
const WIDE_NOTES: usize = 8;

/// `None` when no note belongs to the question. `owner` limits the personal notes to that person.
pub async fn operating_notes(
    db: &DbHandle,
    lookups: &[EvidenceLookup],
    results: &[LookupResult],
    owner: Option<&str>,
) -> Option<LookupResult> {
    let targets = targets(lookups, results);
    let asked = lookups.iter().find(|l| l.source == "note");
    let searched = lookups.iter().any(|l| matches!(l.source.as_str(), "note" | "document"));
    if !searched && targets.is_empty() {
        return None;
    }
    let result = LookupResult {
        source: String::from("note"),
        what: String::from("operating notes that people of this organization saved"),
        ..LookupResult::default()
    };
    let Some(mut saved) = saved_notes(db, owner).await else {
        eprintln!("chat evidence: the saved operating notes could not be read");
        return Some(result.failed());
    };
    add_target_state(db, &mut saved.items).await;
    let words: Vec<String> = lookups
        .iter()
        .filter(|l| matches!(l.source.as_str(), "note" | "document"))
        .flat_map(|l| l.text.split(|c: char| !c.is_alphanumeric() && c != '-'))
        .filter(|w| w.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect();
    choose(result, &saved.items, &targets, &words, asked.is_some())
}

/// Names and resource groups of the question, and the resources that its names stand for.
fn targets(lookups: &[EvidenceLookup], results: &[LookupResult]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |raw: &str| {
        let name = raw.trim().to_lowercase();
        if name.chars().count() >= 3 && !out.contains(&name) {
            out.push(name);
        }
    };
    for lookup in lookups {
        lookup.names.iter().chain(&lookup.resource_groups).for_each(|name| add(name));
    }
    if lookups.iter().any(|l| !l.names.is_empty()) {
        for id in results.iter().flat_map(|r| r.resource_ids.iter()).take(20) {
            let parts: Vec<&str> = id.split('/').collect();
            add(parts.last().copied().unwrap_or(""));
            if let Some(at) = parts.iter().position(|p| *p == "resource-group") {
                add(parts.get(at + 1).copied().unwrap_or(""));
            }
        }
    }
    out
}

/// Whether `name` stands in `text` as a whole name: `vm-app` is not in `vm-app-01`.
fn names_it(text: &str, name: &str) -> bool {
    let part_of_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    text.match_indices(name).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(part_of_name)
            && !text[at + name.len()..].chars().next().is_some_and(part_of_name)
    })
}

fn choose(
    mut result: LookupResult,
    notes: &[Value],
    targets: &[String],
    words: &[String],
    asked: bool,
) -> Option<LookupResult> {
    let field = |note: &Value, key: &str| note[key].as_str().unwrap_or("").to_string();
    let live: Vec<&Value> = notes.iter().filter(|n| n["expires_days"].as_i64() != Some(0)).collect();
    // 3: about the target. 2: has a searched word. 1: about the whole subscription, or all were asked for.
    let mut wide = 0_usize;
    let mut chosen: Vec<(u8, &Value)> = Vec::new();
    for note in live {
        let text = format!("{} {}", field(note, "scope_ref"), field(note, "body")).to_lowercase();
        let rank = if targets.iter().any(|t| names_it(&text, t)) {
            3
        } else if words.iter().any(|w| text.contains(w.as_str())) {
            2
        } else if asked {
            1
        } else if !targets.is_empty() && note["scope"] == "subscription" && wide < WIDE_NOTES {
            wide += 1;
            1
        } else {
            continue;
        };
        chosen.push((rank, note));
    }
    if chosen.is_empty() && !asked {
        return None;
    }
    // Stable, so the newest stays first within a rank.
    chosen.sort_by_key(|(_, note)| std::cmp::Reverse(field(note, "created_at")));
    chosen.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    result.total = Some(i64::try_from(chosen.len()).unwrap_or(0));
    if chosen.is_empty() {
        result.lines.push(String::from("No operating note is saved. Notes are written on the saved operating notes screen in the settings."));
        return Some(result);
    }
    result.lines.push(String::from("Words of people, not measured. When you use one, say that it is a saved note. A note never overrides a record. When a note forbids or limits what the question is about, say so before anything else. Leave out a note that does not belong to the question. When a note is marked as out of date or its target was changed later, say so next to the note."));
    for (_, note) in chosen.iter().take(LISTED_ROWS) {
        let about = match (field(note, "source_table").as_str(), field(note, "scope").as_str()) {
            ("user_memory_fact", _) => String::from("own note of the person who asks"),
            (_, "subscription") => String::from("whole subscription"),
            (_, scope) => {
                let target = field(note, "scope_ref");
                result.identifier(target.rsplit('/').next().unwrap_or(&target));
                format!("{scope} {}", short_target(&target))
            }
        };
        let body: String = field(note, "body").chars().take(1000).collect();
        let at = field(note, "created_at");
        let state = target_words(note);
        let state = if state.is_empty() { state } else { format!(" | {state}") };
        result.lines.push(format!("- {body} | about: {about} | kind: {} | saved {}{state}", field(note, "category"), format_iso_utc_to_kst(&at)));
        if at > result.observed_at {
            result.observed_at = at;
        }
    }
    result.listed = chosen.len().min(LISTED_ROWS);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(scope: &str, target: &str, body: &str, days: Option<i64>) -> Value {
        json!({
            "scope": scope, "scope_ref": target, "body": body, "category": "operator_note",
            "expires_days": days, "created_at": "2026-12-20T01:00:00Z", "source_table": "state_kv"
        })
    }

    fn bodies(result: Option<LookupResult>) -> Vec<String> {
        result
            .into_iter()
            .flat_map(|r| r.lines)
            .filter_map(|l| Some(l.strip_prefix("- ")?.split(" | ").next()?.to_string()))
            .collect()
    }

    fn read(targets: &[&str], words: &[&str], asked: bool) -> Vec<String> {
        let notes = [
            note("resource", "vm-app-01", "월말에는 재시작 금지", Some(5)),
            note("resource-group", "rg-shop", "배포는 화요일만", None),
            note("subscription", "subscription", "방화벽은 네트워크 팀에 문의", Some(3)),
            note("resource", "vm-app-01", "지난 이야기", Some(0)),
            note("resource", "vm-app", "다른 서버", Some(9)),
        ];
        let own = |list: &[&str]| list.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        bodies(choose(LookupResult::default(), &notes, &own(targets), &own(words), asked))
    }

    #[test]
    fn a_named_resource_brings_its_notes_without_being_asked() {
        assert_eq!(read(&["vm-app-01", "rg-shop"], &[], false), ["월말에는 재시작 금지", "배포는 화요일만", "방화벽은 네트워크 팀에 문의"]);
        assert_eq!(read(&["vm-app"], &[], false)[0], "다른 서버");
    }

    #[test]
    fn a_document_search_finds_only_notes_with_its_words() {
        assert_eq!(read(&[], &["배포"], false), ["배포는 화요일만"]);
        assert!(read(&[], &["백업"], false).is_empty());
    }

    #[test]
    fn a_question_about_notes_gets_all_live_ones_and_never_an_expired_one() {
        let all = read(&[], &["배포"], true);
        assert_eq!((all.len(), all[0].as_str()), (4, "배포는 화요일만"));
        assert!(!all.contains(&String::from("지난 이야기")));
        let none = choose(LookupResult::default(), &[], &[], &[], true).unwrap();
        assert_eq!(none.total, Some(0));
    }

    #[test]
    fn the_resource_group_of_a_named_resource_counts() {
        let named = EvidenceLookup { source: String::from("resource"), names: vec![String::from("VM-App-01")], ..EvidenceLookup::default() };
        let found = LookupResult {
            resource_ids: vec![String::from("scope-x/resource-group/rg-shop/providers/microsoft.compute/virtualmachines/vm-app-01")],
            ..LookupResult::default()
        };
        assert_eq!(targets(&[named], &[found.clone()]), ["vm-app-01", "rg-shop"]);
        assert!(targets(&[EvidenceLookup::default()], &[found]).is_empty());
    }
}
