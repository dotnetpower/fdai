// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Records of earlier versions in the words of today.

use super::*;

/// A record of an earlier version in these words, with the address of its resource. `None` when it is no such
/// record, so its own text stays.
#[must_use]
pub fn words_of_stored(title_en: &str, body_en: &str) -> Option<(AlertWords, String)> {
    let (marks, rest) = split_marks(title_en);
    if let Some(was) = rest.strip_prefix("No longer found: ").filter(|was| was.starts_with("[FDAI ")) {
        let target = body_en.split('`').nth(1).unwrap_or_default();
        return Some((words_of_end(was, "", target), String::from(if is_azure_address(target) { target } else { "" })));
    }
    let Some(code) = marks.get(1).copied() else {
        let (words, target) = words_of_observed(title_en, body_en)?;
        return Some((words, String::from(if is_azure_address(target) { target } else { "" })));
    };
    let old = |start: &str| rest.strip_prefix(start).map(str::trim);
    // The accounts and resources of a path, in their order.
    let path: Vec<&str> = body_en.split_once(" | Path: ").map_or("", |(_, tail)| tail.split(PART).next().unwrap_or_default()).split(" -> ").map(str::trim).filter(|name| !name.is_empty()).collect();
    if let Some(who) = old("Account Risk Detected: ") {
        return Some((words_of_account("", who, body_en.split(PART).next().unwrap_or_default(), 0)?, String::new()));
    }
    if let Some(who) = old("Account Attack In Progress: ") {
        let story = body_en.split(PART).next().unwrap_or_default().trim_start_matches("ACCOUNT ATTACK IN PROGRESS: ");
        return Some((words_of_account_attack(who, (&crate::subscription_security_shield::identity_story_ko(story), story))?, String::new()));
    }
    let quoted = |after: &str| body_en.split_once(after).and_then(|(_, tail)| tail.split('`').next()).unwrap_or_default();
    let (gap, target, actor) = if let Some(target) = old("Zero-Day Invariant Violated — Target: ") {
        let evidence = body_en.split_once("Evidence: ").map_or("", |(_, tail)| tail.split(PART).next().unwrap_or_default());
        let low = target.to_ascii_lowercase();
        match (code, gap_of(code, evidence)) {
            // Only a vault or a store can lack more than the lock.
            ("INV-02", _) if is_azure_address(target) && !["vaults/", "storageaccounts/"].iter().any(|kind| low.contains(kind)) => ("no_lock", target, ""),
            ("INV-02" | "INV-03", gap) => (gap, target, ""),
            // Earlier versions named the loudest act of the moment here, which has no part in the setting.
            ("INV-01" | "INV-04" | "INV-05", gap) => (gap, "", ""),
            (_, gap) => (gap, target, quoted("Actor: `")),
        }
    } else if let Some(target) = old("Subscription Attack Path Detected — Choke Point: ") {
        match gap_of(code, body_en) {
            // The last one is the important resource.
            gap @ ("reachable" | "rights_reachable") => (gap, path.last().copied().unwrap_or(target), ""),
            gap => (gap, target, ""),
        }
    } else if let Some(target) = old("Active Attack Chain Detected — Choke Point: ").or_else(|| old("Canary Tripwire Intrusion — Choke Point: ")) {
        (gap_of(code, body_en), target, path.first().copied().unwrap_or_default())
    } else if let Some(actor) = old("Cross-Layer Weak-Signal Escalation — Actor: ") {
        ("linked_acts", "", actor)
    } else if let Some(actor) = old("First activity of an account not seen here before — Actor: ") {
        ("new_account", body_en.split_once("rg=").and_then(|(_, tail)| tail.split(',').next()).unwrap_or_default(), actor)
    } else if let Some(actor) = old("Mechanical Automated Enumeration Detected — Actor: ") {
        ("machine_rhythm", quoted("targeting `"), actor)
    } else if let Some(actor) = old("Signature-Free Polymorphic Execution Drift — Subject: ") {
        ("strange_chain", "", actor)
    } else if old("Security Sensor Heartbeat Lost — ").or_else(|| old("Subscription telemetry blind-spot — ")).is_some() {
        ("watch_silent", "subscription", "")
    } else {
        return None;
    };
    let way = if matches!(gap, "reachable" | "rights_reachable") { path_words(&path) } else { String::new() };
    let mut told = words(&Told { gap, target, actor, path: &way, ..Told::default() })?;
    if let Some((head, codes)) = body_en.split_once(" more finding(s) on the same resource: ") {
        let count = head.rsplit(' ').next().and_then(|count| count.parse().ok()).unwrap_or(0);
        let names: Vec<Pair> = codes.split(',').filter_map(|code| texts(gap_of_code(code.trim())).map(|[name, ..]| name)).collect();
        let (ko, en) = others_line(count, &names);
        told.body_ko.push_str(&ko);
        told.body_en.push_str(&en);
    }
    Some((told, String::from(if is_azure_address(target) { target } else { "" })))
}

/// The message that a finding is gone, from its title, which can come from an earlier version.
#[must_use]
pub fn words_of_end(title_en: &str, title_ko: &str, target: &str) -> AlertWords {
    let (en, ko) = match words_of_stored(title_en, "") {
        Some((words, _)) => (words.title_en, words.title_ko),
        None => (String::from(split_marks(title_en).1), String::from(split_marks(title_ko).1)),
    };
    let [_, (place_ko, place_en)] = place(target);
    let body = |what: &str, label: &str, place: &str| if place.is_empty() { String::from(what) } else { format!("{what}{PART}{label}{place}") };
    AlertWords {
        title_ko: if ko.is_empty() { String::new() } else { format!("더 이상 발견되지 않습니다: {ko}") },
        title_en: format!("No longer found: {en}"),
        body_ko: body("한 시간 동안 다시 확인했고, 문제가 더 발견되지 않았습니다.", TARGET.0, &place_ko),
        body_en: body("It was checked for an hour, and the problem was not found again.", TARGET.1, &place_en),
    }
}


/// Alerts about acts and changes that carry no marks.
fn words_of_observed<'a>(title_en: &str, body_en: &'a str) -> Option<(AlertWords, &'a str)> {
    let between = |start: &str, end: &str| body_en.split_once(start).map(|(_, tail)| tail.split(end).next().unwrap_or_default().trim()).unwrap_or_default();
    let told = if title_en.starts_with("Activity Log threat detected: ") {
        let resource = between(" on ", " by caller=");
        (words_of_act(between(" matched operation ", " on "), resource, between(" by caller=", " ip="), between(" ip=", " "), true)?, resource)
    } else if title_en.starts_with("High-risk Azure control-plane change: ") {
        let resource = between(" targeted ", " by caller=");
        (words_of_act(between("Operation ", " ("), resource, between(" by caller=", " ip="), between(" ip=", " "), false)?, resource)
    } else if title_en.starts_with("Azure Resource Health outage signal: ") {
        let resource = between("Resource ", " reported ");
        (words_of_outage(resource), resource)
    } else if title_en.starts_with("Real-time ARM ") {
        let resource = between(" for ", " (changed_props=");
        let actor = Some(between("actor=", ")")).filter(|actor| *actor != "unknown").unwrap_or_default();
        let parts = Some(between("changed_props=[", "], ")).filter(|parts| *parts != "none").unwrap_or_default();
        (words_of_change(title_en.starts_with("Real-time ARM DELETE"), resource, actor, between(" observed at ", " for "), parts), resource)
    } else if title_en.starts_with("Mass ARM DELETE burst detected (") || title_en.starts_with("Many ARM deletions found (") {
        let count = between("Observed ", " ").parse().ok()?;
        (words_of_deletions(count, title_en.starts_with("Mass"), between(" deletions for ", " in "), between("(sample: ", ")")), "")
    } else if let Some((_, id)) = title_en.split_once(": ").filter(|(start, _)| start.starts_with("Fast-Path ") && start.contains("Hot-CVE")) {
        (words_of_used_vulnerability(id), "")
    } else if title_en.starts_with("Shadow containment proposal (") {
        let resource = between(" exposed ", " publicly;");
        (words_of_opening(resource)?, resource)
    } else {
        return None;
    };
    Some(told)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESOURCE: &str = "scope-0a1b2c/resource-group/rg-app/providers/microsoft.network/virtualnetworks/vnet-app";
    const VAULT: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app";

    fn assert_plain(told: &AlertWords) {
        for text in [&told.title_ko, &told.title_en, &told.body_ko, &told.body_en] {
            let odd = ["DET-", "AP-", "[", "`", "=", "—", "shadow", "Shadow", "score", "scope-", "/subscriptions/", "caller=", "MITRE"].into_iter().find(|odd| text.contains(odd));
            assert!(odd.is_none() && !text.is_empty(), "{odd:?}: {text}");
        }
    }

    #[test]
    fn every_threat_title_is_plain_and_different_in_both_languages() {
        for (ko, en) in super::super::threats::every_title() {
            assert!(ko.chars().any(|c| ('가'..='힣').contains(&c)) && en.is_ascii(), "{ko} / {en}");
            assert!(!["—", "`", "=", "DET-", "AP-", "[", "shadow", "크라운", "페이로드"].iter().any(|odd| ko.contains(odd) || en.contains(odd)), "{ko} / {en}");
            assert!(ko.chars().count() <= 45 && en.len() <= 75, "too long: {ko} / {en}");
        }
    }

    #[test]
    fn alerts_about_acts_from_earlier_versions_read_plainly() {
        let of = |title: &str, body: String| words_of_stored(title, &body).unwrap_or_else(|| panic!("unknown: {title}")).0;
        let peering = format!("Rule MITRE-CLOUD-NET-009 (MITRE ATT&CK v18 Cloud / T1599) matched operation Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write on {RESOURCE} by caller=ann@example.com ip=203.0.113.7 ua=az/2");
        let told = of("Activity Log threat detected: VM RunCommand / CustomScriptExtension / SSM Remote Execution", peering);
        assert_plain(&told);
        assert!(told.body_ko.contains("계정: ann@example.com") && told.body_ko.contains("IP 주소: 203.0.113.7"), "{}", told.body_ko);
        assert_plain(&of("High-risk Azure control-plane change: Microsoft.Storage/storageAccounts/write", format!("Operation Microsoft.Storage/storageAccounts/write (Succeeded, level=Informational) targeted {RESOURCE} by caller=ann@example.com ip=203.0.113.7 (event=e1).")));
        assert_plain(&of("Azure Resource Health outage signal: Microsoft.Resourcehealth/healthevent/Activated/action", format!("Resource {RESOURCE} reported Critical (Active) in scope scope-0a1b2c")));
        let change = of("Real-time ARM UPDATE detected on vnet-app", format!("ARM resourcechange (update) observed at 2026-01-02T03:04:05.369Z for {RESOURCE} (changed_props=[properties.subnets], lowers_protection=false, actor=unknown)."));
        assert_plain(&change);
        assert!(change.title_ko.ends_with("바뀌었습니다: vnet-app") && change.body_ko.contains("2026-01-02 03:04") && !change.body_ko.contains("계정:"), "{change:?}");
        let burst = of("Mass ARM DELETE burst detected (7 x microsoft.compute/snapshots in scope-0a1b2c)", String::from("Observed 7 ARM deletions for microsoft.compute/snapshots in scope-0a1b2c (sample: copy-0, copy-1)"));
        assert_plain(&burst);
        assert_eq!(burst.title_ko, "짧은 시간에 리소스 7개가 삭제됐습니다");
        assert_plain(&of("Shadow containment proposal (remediate.restrict-network-access) for vnet-app", format!("Real-time ARM delta (56s latency) exposed {RESOURCE} publicly; generated shadow-mode proposal.")));
    }

    #[test]
    fn chains_paths_and_account_alerts_from_earlier_versions_read_plainly() {
        let of = |title: &str, body: &str| words_of_stored(title, body).unwrap_or_else(|| panic!("unknown: {title}")).0;
        let key = of(
            "[FDAI CRITICAL][AP-22] Active Attack Chain Detected — Choke Point: kv-app",
            &format!("[DET-060][AP-22] Azure Functions _master host key extraction: [DET-060][AP-22] key extracted (target `{VAULT}`, actor `ann@example.com`) | Path: ann@example.com -> kv-app | Recommended HIL Action (shadow mode): `x`"),
        );
        assert_plain(&key);
        assert!(key.body_ko.contains("계정: ann@example.com"), "{}", key.body_ko);
        let way = of(
            "[FDAI CRITICAL][AP-01] Subscription Attack Path Detected — Choke Point: rsv-app",
            "Multi-hop attack path (3 hops) connects exposed `Internet` to crown jewel `kv-app` (Microsoft.KeyVault/vaults). | Path: Internet -> func-app -> kv-app | Recommended HIL Action (shadow mode): `x`",
        );
        assert_plain(&way);
        assert!(way.body_ko.contains("경로: Internet > func-app > kv-app"), "{}", way.body_ko);
        assert_plain(&of("[FDAI HIGH][ENTRA-01] Account Risk Detected: ann@example.com", "Something unusual | Recommended HIL Action (shadow mode): `x`"));
        for code in 1..=30 {
            assert_plain(&of(&format!("[FDAI HIGH][AP-{code:02}] Active Attack Chain Detected — Choke Point: kv-app"), "text | Path: ann@example.com -> kv-app"));
        }
    }
}
