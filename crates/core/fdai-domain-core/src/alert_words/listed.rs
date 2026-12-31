// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A finding of the subscription checks in a list: what is wrong and on which resource, apart from each other,
//! so that the same problem on several resources is one kind. A stored title holds both in one line.

use super::{gap_of_code, is_azure_address, is_guid, place, split_marks, texts, words_of_stored};

/// What a check says about a setting. The words of the others come from their codes.
const SETTINGS: [&str; 21] = [
    "open_to_internet", "open_network", "reachable", "rights_reachable", "standing_admin", "purge_off", "no_lock", "records_changeable",
    "keys_allowed", "several_identities", "log_limit_reached", "log_limit", "defender_off", "policy_off", "open_outbound",
    "runner_unprotected", "unsigned_image", "exposed", "guard_removable", "ai_misuse", "watch_silent",
];

/// Korean first, then English.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedFinding {
    pub title: [String; 2],
    /// The name of the resource or account. An account without a known name is said to be one.
    pub place: [String; 2],
    /// The address in Azure. Empty for what has none, such as an account.
    pub resource: String,
    pub what: [String; 2],
    pub next: [String; 2],
}

/// Reads a stored title, also one of an earlier version.
#[must_use]
pub fn listed_finding(title_en: &str, title_ko: &str, target: &str) -> ListedFinding {
    let target = target.trim().trim_end_matches('/');
    let (marks, plain) = split_marks(title_en);
    let (en, ko) = match words_of_stored(title_en, "") {
        Some((words, _)) => (words.title_en, words.title_ko),
        None => (String::from(plain), String::from(split_marks(title_ko).1)),
    };
    let told = plain.rsplit_once(": ").map_or("", |(_, name)| name.trim());
    let mut found = ListedFinding::default();
    let head = en.rsplit_once(": ").map_or(en.as_str(), |(head, _)| head);
    let code = marks.get(1).copied().unwrap_or_default();
    let known = [gap_of_code(code), code].into_iter().chain(SETTINGS).filter_map(texts).find(|[title, ..]| title.1 == head);
    if let Some([title, what, next]) = known {
        let pair = |(ko, en): (&str, &str)| [String::from(ko), String::from(en)];
        (found.title, found.what, found.next) = (pair(title), pair(what), pair(next));
    } else {
        // Only a name of this resource is cut off. Other titles can have a colon of their own.
        let names = place(target)[0].clone();
        let leaf = target.rsplit('/').next().unwrap_or_default();
        let cut = |title: &str| match title.rsplit_once(": ") {
            Some((head, tail)) if [target, leaf, &names.0, &names.1].iter().any(|name| tail.trim().eq_ignore_ascii_case(name)) => String::from(head),
            _ => String::from(title),
        };
        found.title = [cut(if ko.is_empty() { &en } else { &ko }), cut(&en)];
    }
    if is_azure_address(target) {
        // A role assignment has only a number. It belongs to the resource that it opens.
        let low = target.to_ascii_lowercase();
        let end = low.find("/providers/microsoft.authorization/roleassignments/").unwrap_or(target.len());
        found.resource = String::from(&target[..end]);
    }
    let [(ko, en), _] = place(target);
    found.place = if !ko.is_empty() {
        [ko, en]
    } else if !(told.is_empty() || told.contains([':', '/']) || is_guid(told)) {
        // The title of an account holds the name that its record held at that time.
        [String::from(told), String::from(told)]
    } else if target.starts_with("mi:") {
        [String::from("이름을 알 수 없는 관리 ID"), String::from("Managed identity without a known name")]
    } else {
        [String::from("이름을 알 수 없는 앱이나 계정"), String::from("App or account without a known name")]
    };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn a_title_of_any_version_gives_the_problem_and_the_name_once() {
        let vault = "/subscriptions/s/resourcegroups/rg/providers/microsoft.keyvault/vaults/kv-a";
        let old = listed_finding("[FDAI CRITICAL][INV-02] Zero-Day Invariant Violated — Target: /subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/disks/Disk-A", "", "/subscriptions/s/resourcegroups/rg/providers/microsoft.compute/disks/disk-a");
        let new = listed_finding(&format!("[FDAI CRITICAL][INV-02] {}: kv-a", texts("no_lock").unwrap_or_default()[0].1), "[FDAI CRITICAL][INV-02] x: kv-a", vault);
        assert_eq!(old.title, new.title);
        assert!(!new.title[0].contains(':') && !new.what[0].is_empty() && !new.next[1].is_empty(), "{new:?}");
        assert_eq!((old.place[0].as_str(), new.place[1].as_str(), new.resource.as_str()), ("disk-a", "kv-a", vault));
        let other = listed_finding("[FDAI HIGH][DFC-01] Update: SQL server: kv-a", "", vault);
        assert_eq!(other.title, ["Update: SQL server", "Update: SQL server"]);
        assert_eq!(listed_finding("Update: SQL server", "갱신: SQL 서버", vault).title[0], "갱신: SQL 서버");
    }

    #[test]
    fn an_account_has_its_name_or_none_but_never_its_number() {
        let title = |name: &str| format!("[FDAI CRITICAL][AP-01] Subscription Attack Path Detected — Choke Point: {name}");
        let named = listed_finding(&title("id-app"), "", &format!("mi:{ID}"));
        assert_eq!((named.place[0].as_str(), named.resource.as_str()), ("id-app", ""));
        for (target, expected) in [(format!("mi:{ID}"), "이름을 알 수 없는 관리 ID"), (format!("principal:{ID}"), "이름을 알 수 없는 앱이나 계정"), (String::from(ID), "이름을 알 수 없는 앱이나 계정")] {
            let found = listed_finding(&title(&target), "", &target);
            assert_eq!(found.place[0], expected);
            assert!(!format!("{found:?}").contains(ID), "{found:?}");
        }
        let grant = format!("/subscriptions/s/resourceGroups/rg/providers/Microsoft.KeyVault/vaults/kv-a/providers/Microsoft.Authorization/roleAssignments/{ID}");
        let found = listed_finding(&title(&grant), "", &grant);
        assert!(found.place[0] == "kv-a" && found.resource.ends_with("/vaults/kv-a"), "{found:?}");
        assert_eq!(listed_finding("x", "", "subscription").place[0], "구독 전체");
    }

    #[test]
    fn every_listed_setting_has_words_of_its_own() {
        let mut titles: Vec<&str> = SETTINGS.iter().map(|gap| texts(gap).unwrap_or_else(|| panic!("{gap}"))[0].1).collect();
        titles.sort_unstable();
        let all = titles.len();
        titles.dedup();
        assert_eq!(titles.len(), all);
    }
}
