// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds a rule by the name that a person reads on a screen.
//!
//! A finding stores the ID of its rule. For Defender and Azure Policy it also stores the title that Azure
//! gave, in English. The Korean names belong to the screens, in `templates/shared/rule-text.js`. That
//! file is read here, so there is no second list that could differ.

use std::collections::BTreeSet;
use std::sync::LazyLock;

const SCREEN_NAMES: &str = include_str!("../../../../templates/shared/rule-text.js");

/// The strings of each line in one table of the file, up to the line that closes the table.
fn table(start: &str) -> Vec<Vec<&'static str>> {
    SCREEN_NAMES
        .lines()
        .skip_while(|line| !line.contains(start))
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with(['}', ']']))
        .map(|line| line.split('"').skip(1).step_by(2).collect())
        .collect()
}

/// Rule ID, Korean, English.
static OWN_RULES: LazyLock<Vec<Vec<&str>>> =
    LazyLock::new(|| table("const OPS_RULE_TEXT").into_iter().filter(|row| row.len() == 3).collect());
/// Number of an Azure policy, Korean.
static POLICIES: LazyLock<Vec<Vec<&str>>> =
    LazyLock::new(|| table("const AZURE_POLICY_DEF_KO").into_iter().filter(|row| row.len() == 2).collect());
/// Korean, English.
static ENGLISH: LazyLock<Vec<Vec<&str>>> =
    LazyLock::new(|| table("const catalog").into_iter().filter(|row| row.len() == 2).collect());
/// Start of the title that Azure gave, in lower case, and its Korean name. The first match wins.
static TITLES: LazyLock<Vec<(String, &str)>> = LazyLock::new(|| {
    SCREEN_NAMES
        .lines()
        .skip_while(|line| !line.contains("const DEFENDER_TITLE_KO"))
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with("];"))
        .filter_map(|line| {
            let pattern = line.trim_start().strip_prefix("[/^")?;
            let pattern = pattern.strip_prefix(r"(?:\[Preview\]:\s*)?").unwrap_or(pattern);
            let start = pattern.split(['(', '[', '\\', '$', '/']).next()?.to_lowercase();
            Some((start, line.rsplit('"').nth(1)?))
        })
        .collect()
});

/// The title without what Azure and the collector put before it.
fn title_of(observation: &str) -> &str {
    let text = observation.trim();
    let text = text.strip_prefix("Azure Policy NonCompliant:").unwrap_or(text).trim_start();
    text.strip_prefix("[Preview]:").unwrap_or(text).trim_start()
}

/// The names of a rule on the screens, Korean first. Empty when the screens have none.
pub(super) fn names_of(rule_id: &str, observation: &str) -> Vec<String> {
    let id = rule_id.to_lowercase();
    if let Some(rule) = OWN_RULES.iter().find(|rule| rule[0] == id) {
        return vec![rule[1].to_string(), rule[2].to_string()];
    }
    let mut names = Vec::new();
    let from_azure = id.starts_with("azure-policy.") || id.starts_with("defender.assessment.");
    if !from_azure {
        return names;
    }
    let title = title_of(observation);
    let mut add = |ko: &str| {
        names.push(ko.to_string());
        names.extend(ENGLISH.iter().find(|row| row[0] == ko).map(|row| row[1].to_string()));
    };
    if let Some(policy) = id.strip_prefix("azure-policy.").and_then(|number| POLICIES.iter().find(|row| row[0] == number)) {
        add(policy[1]);
    }
    let low = title.to_lowercase();
    if let Some((_, ko)) = TITLES.iter().find(|(start, _)| low.starts_with(start.as_str())) {
        add(ko);
    }
    // Without a title Azure Policy leaves only its number, and a number is no name.
    if title.contains(' ') {
        names.push(title.to_string());
    }
    names
}

/// Spaces, case and the words that say "this rule is not met" do not tell rules apart.
fn plain(text: &str) -> String {
    let mut text = text.to_lowercase();
    text.retain(|c| c.is_alphanumeric());
    for end in ["위반", "미준수", "기준", "notmet"] {
        if let Some(rest) = text.strip_suffix(end).filter(|rest| !rest.is_empty()) {
            text = rest.to_string();
        }
    }
    text
}

fn pairs(text: &str) -> BTreeSet<(char, char)> {
    text.chars().zip(text.chars().skip(1)).collect()
}

/// What a name of the question stands for.
#[derive(Debug, PartialEq)]
pub(super) enum Named {
    /// Not words, so it is the ID of a rule or the name of a resource.
    NoRuleName,
    Rules(Vec<String>),
    /// No rule has this name. Names that come close, the closest first.
    Unknown(Vec<String>),
}

/// `stored` holds the ID and the title of every rule that ever found something.
pub(super) fn find(asked: &str, stored: &[(String, String)]) -> Named {
    if asked.is_ascii() && !asked.trim().contains(' ') {
        return Named::NoRuleName;
    }
    let wanted = plain(asked);
    let own = OWN_RULES.iter().map(|rule| (rule[0].to_string(), String::new()));
    let all: Vec<(String, String, String)> = stored
        .iter()
        .cloned()
        .chain(own)
        .flat_map(|(id, title)| {
            names_of(&id, &title).into_iter().map(move |name| (id.clone(), plain(&name), name)).collect::<Vec<_>>()
        })
        .filter(|(_, name, _)| !name.is_empty())
        .collect();
    let ids = |hits: Vec<&(String, String, String)>| {
        Named::Rules(hits.into_iter().map(|(id, ..)| id.clone()).collect::<BTreeSet<_>>().into_iter().collect())
    };
    // The whole name is in the question. A short name can be a part of another, so the longest wins.
    let longest = all.iter().filter(|(_, name, _)| wanted.contains(name.as_str())).map(|(_, name, _)| name.chars().count()).max();
    if let Some(longest) = longest {
        return ids(all.iter().filter(|(_, name, _)| name.chars().count() == longest && wanted.contains(name.as_str())).collect());
    }
    // A good part of a name was given.
    if wanted.chars().count() >= 8 {
        let hits: Vec<_> = all.iter().filter(|(_, name, _)| name.contains(&wanted)).collect();
        if !hits.is_empty() {
            return ids(hits);
        }
    }
    let of_asked = pairs(&wanted);
    let mut near: Vec<(usize, &str)> = all
        .iter()
        .filter_map(|(_, name, shown)| {
            let of_name = pairs(name);
            let alike = 200 * of_asked.intersection(&of_name).count() / (of_asked.len() + of_name.len()).max(1);
            (alike >= 30).then_some((alike, shown.as_str()))
        })
        .collect();
    near.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    near.dedup_by(|a, b| a.1 == b.1);
    Named::Unknown(near.into_iter().take(3).map(|(_, name)| name.to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREWALL: &str = "defender.assessment.storage-accounts-should-restrict-network-access";
    const POLICY: &str = "azure-policy.34c877ad-507e-4c82-993e-3452a6e0ad3c";
    const UNTRANSLATED: &str = "azure-policy.00000000-0000-0000-0000-000000000001";

    fn stored() -> Vec<(String, String)> {
        [
            (FIREWALL, "Storage accounts should restrict network access"),
            (POLICY, "Azure Policy NonCompliant: Storage accounts should restrict network access"),
            (UNTRANSLATED, "Azure Policy NonCompliant: [Preview]: Widgets should rotate their keys"),
            ("azure-policy.00000000-0000-0000-0000-000000000002", "Azure Policy NonCompliant"),
        ]
        .map(|(id, title)| (id.to_string(), title.to_string()))
        .to_vec()
    }

    fn rules(ids: &[&str]) -> Named {
        Named::Rules(ids.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn the_tables_of_the_screens_are_read() {
        assert!(OWN_RULES.len() > 40 && POLICIES.len() > 25 && ENGLISH.len() > 50 && TITLES.len() > 50,
            "{} {} {} {}", OWN_RULES.len(), POLICIES.len(), ENGLISH.len(), TITLES.len());
        assert!(TITLES.iter().all(|(start, ko)| start.len() > 8 && !ko.is_ascii()), "{:?}", *TITLES);
    }

    #[test]
    fn every_own_rule_is_found_by_its_names() {
        for rule in OWN_RULES.iter() {
            assert_eq!((find(rule[1], &[]), find(rule[2], &[])), (rules(&[rule[0]]), rules(&[rule[0]])), "{}", rule[1]);
        }
        let vm = rules(&["compute.vm.environment-tag.required"]);
        assert_eq!(find("가상 머신 필수 environment 태그 기준 미준수", &[]), vm);
        assert_eq!(find("가상머신 필수 environment 태그", &[]), vm);
    }

    #[test]
    fn rules_of_azure_are_found_by_the_korean_name_and_by_the_title_of_azure() {
        let stored = stored();
        assert_eq!(find("스토리지 계정 네트워크 접근 제한 없음", &stored), rules(&[POLICY, FIREWALL]), "both checks have this name");
        assert_eq!(find("Storage accounts should restrict network access", &stored), rules(&[POLICY, FIREWALL]));
        assert_eq!(find("스토리지 계정 네트워크 접근 제한 미준수", &stored), rules(&[POLICY]));
        assert_eq!(find("Widgets should rotate their keys", &stored), rules(&[UNTRANSLATED]));
        assert_eq!(find("rotate their keys", &stored), rules(&[UNTRANSLATED]));
    }

    #[test]
    fn an_unknown_name_is_no_rule_and_brings_names_that_come_close() {
        let Named::Unknown(near) = find("스토리지 계정 네트워크 차단 정책", &stored()) else { panic!("found") };
        assert!(near.iter().any(|name| name.starts_with("스토리지 계정 네트워크 접근 제한")), "{near:?}");
        assert_eq!(find("전혀 다른 이야기", &stored()), Named::Unknown(Vec::new()));
        for id in ["vm-app-01", "compute.vm.environment-tag.required", "CVE-2026-1234"] {
            assert_eq!(find(id, &stored()), Named::NoRuleName, "{id}");
        }
    }
}
