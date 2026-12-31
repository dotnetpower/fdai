// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an act in the activity log is, and what the required checks look for. `acts.json` holds the words of
//! the Console (`console_rs/templates/shared/alert-text.js`), so that every channel says the same. A test
//! compares both.

use super::Pair;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
struct Table {
    /// Pattern, title in Korean and English, next step in Korean and English.
    operations: Vec<[String; 5]>,
    /// Title and, for some, the next step.
    checks: BTreeMap<String, Vec<String>>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("acts.json")).unwrap_or(Table { operations: Vec::new(), checks: BTreeMap::new() }))
}

/// The plain texts that a pattern of the table stands for. It knows `a|b`, `(?:a|b)`, `x?` and `(?:x)?`.
fn spelled(pattern: &str) -> Vec<String> {
    /// Reads until the end or the bracket that closes this level.
    fn any_of(rest: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Vec<String> {
        let (mut done, mut now) = (Vec::new(), vec![String::new()]);
        while let Some(c) = rest.next() {
            let part = match c {
                ')' => break,
                '|' => {
                    done.append(&mut now);
                    now.push(String::new());
                    continue;
                }
                '(' => {
                    // The mark `?:` of a group.
                    rest.next();
                    rest.next();
                    any_of(rest)
                }
                '\\' => rest.next().map(String::from).into_iter().collect(),
                c => vec![String::from(c.to_ascii_lowercase())],
            };
            let is_optional = rest.next_if_eq(&'?').is_some();
            let before = std::mem::take(&mut now);
            for start in &before {
                now.extend(part.iter().map(|part| format!("{start}{part}")));
                if is_optional {
                    now.push(start.clone());
                }
            }
        }
        done.append(&mut now);
        done
    }
    any_of(&mut pattern.chars().peekable())
}

/// Title and next step of an act such as `Microsoft.KeyVault/vaults/delete`.
pub(super) fn act(operation: &str) -> Option<[Pair; 2]> {
    static SPELLED: OnceLock<Vec<Vec<String>>> = OnceLock::new();
    let all = &table().operations;
    let spelled = SPELLED.get_or_init(|| all.iter().map(|row| spelled(&row[0])).collect());
    let operation = operation.to_ascii_lowercase();
    let at = spelled.iter().position(|texts| texts.iter().any(|text| operation.contains(text)))?;
    let [_, ko, en, next_ko, next_en] = &all[at];
    Some([(ko.as_str(), en.as_str()), (next_ko.as_str(), next_en.as_str())])
}

/// Title and next step of a required check such as `ex-12`.
pub(super) fn check(id: &str) -> Option<(Pair, Option<Pair>)> {
    let row = table().checks.get(id)?;
    let pair = |at: usize| Some((row.get(at)?.as_str(), row.get(at + 1)?.as_str()));
    Some((pair(0)?, pair(2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_stands_for_all_of_its_texts() {
        assert_eq!(spelled("(?:Vaults|hsms)\\/(?:delete|purge)"), ["vaults/delete", "vaults/purge", "hsms/delete", "hsms/purge"]);
        assert_eq!(spelled("sites\\/(?:slots\\/)?runs?|x"), ["sites/slots/runs", "sites/slots/run", "sites/runs", "sites/run", "x"]);
    }

    #[test]
    fn the_words_are_those_of_the_console() {
        let screen = include_str!("../../../../../console_rs/templates/shared/alert-text.js");
        let part = |start: &str, end: &str| screen.split_once(start).and_then(|(_, rest)| rest.split_once(end)).map(|(part, _)| part).unwrap_or_default();
        let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
        let acts = part("const OPS_ALERT_OPERATION_TEXT = [", "\n    ];");
        assert_eq!(acts.matches("/i,").count(), table().operations.len(), "add the new act to acts.json");
        for row in &table().operations {
            assert!(acts.contains(&format!("[/{}/i,", row[0])), "{}", row[0]);
            assert!(row[1..].iter().all(|word| acts.contains(&quoted(word))), "{}", row[0]);
        }
        let checks = format!("{}\n{}", part("const OPS_MONITOR_CHECK_TEXT = {", "\n    };"), part("const OPS_MONITOR_NAME_TEXT = {", "\n    };"));
        let ids = checks.lines().filter(|line| line.starts_with("      ") && !line.starts_with("       ") && line.contains(": [")).count();
        assert_eq!(ids, table().checks.len(), "add the new check to acts.json");
        for (id, words) in &table().checks {
            assert!(checks.contains(id.as_str()) && words.iter().all(|word| checks.contains(&quoted(word))), "{id}");
        }
    }

    #[test]
    fn an_act_has_a_name_in_any_spelling() {
        assert_eq!(act("MICROSOFT.KEYVAULT/VAULTS/DELETE").map(|words| words[0].0), Some("Key Vault 또는 관리형 HSM 삭제"));
        assert_eq!(act("Microsoft.Network/routeTables/write"), None);
        assert!(check("ex-12").is_some_and(|(title, next)| title.0.contains("많은 리소스 삭제") && next.is_some()));
        assert!(check("al-16").is_some_and(|(_, next)| next.is_none()));
    }
}
