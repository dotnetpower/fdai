// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The vulnerabilities of the vulnerability screen, in its order: the same data, so chat and screen can
//! never name different numbers or a different first change.

use super::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const SOURCE: &str = "vulnerability";
/// Changes that one answer lists. The rest is told as a number.
const MAX_CHANGES: usize = 30;
const MAX_IDS: usize = 6;
const MAX_RESOURCES: usize = 8;
const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

/// One change that removes vulnerabilities at one place.
struct Change<'a> {
    place: &'a Value,
    fix: &'a Value,
    cves: BTreeSet<&'a str>,
    /// The resources that the question is about, or all of the place.
    resources: Vec<&'a Value>,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v[key].as_array().into_iter().flatten()
}

fn ids<'a>(v: &'a Value, key: &str) -> BTreeSet<&'a str> {
    list(v, key).filter_map(Value::as_str).collect()
}

fn same(a: &str, b: &str) -> bool {
    !b.is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
}

/// Whether a name stands for the whole image or repository. A tag or a registry is often left out.
fn names_place(name: &str, place: &Value) -> bool {
    let (name, full) = (name.trim().to_ascii_lowercase(), text(place, "name").to_ascii_lowercase());
    let without_tag = full.rsplit_once(':').map_or(full.as_str(), |(path, _)| path);
    text(place, "kind") != "azure" && !name.is_empty() && [full.as_str(), without_tag].iter().any(|p| *p == name || p.ends_with(&format!("/{name}")))
}

/// The changes that the lookup asks about, in the order of the screen, and the names that nothing has.
fn changes<'a>(data: &'a Value, lookup: &EvidenceLookup) -> (Vec<Change<'a>>, Vec<String>) {
    let mut found = Vec::new();
    let mut known = vec![false; lookup.names.len()];
    for place in list(data, "places") {
        let of_azure = !lookup.types.is_empty() || !lookup.excluded_types.is_empty() || !lookup.resource_groups.is_empty();
        let kind = text(place, "resource_type");
        let wrong_type = !lookup.types.is_empty() && !lookup.types.iter().any(|t| same(t, kind)) || lookup.excluded_types.iter().any(|t| same(t, kind));
        if of_azure && (text(place, "kind") != "azure" || wrong_type) {
            continue;
        }
        let here: Vec<&Value> = list(place, "resources")
            .filter(|r| lookup.resource_groups.is_empty() || lookup.resource_groups.iter().any(|g| same(g, text(r, "group"))))
            .collect();
        for fix in list(place, "fixes") {
            let mut all = ids(fix, "cves");
            if !lookup.resource_groups.is_empty() {
                let of_group: BTreeSet<&str> = here.iter().flat_map(|r| ids(r, "cves")).collect();
                all.retain(|cve| of_group.contains(cve));
            }
            let (mut cves, mut resources) = (BTreeSet::new(), Vec::new());
            for (name, known) in lookup.names.iter().zip(&mut known) {
                let named: Vec<&Value> = here.iter().copied().filter(|r| same(name, text(r, "name")) || same(name, text(r, "id"))).collect();
                let hit: BTreeSet<&str> = if names_place(name, place) || same(name, text(fix, "name")) {
                    all.clone()
                } else if !named.is_empty() {
                    named.iter().flat_map(|r| ids(r, "cves")).filter(|cve| all.contains(cve)).collect()
                } else {
                    let of_package = list(fix, "packages").filter(|p| same(name, text(p, "name"))).flat_map(|p| ids(p, "cves"));
                    of_package.chain(all.iter().copied().filter(|cve| same(name, cve))).collect()
                };
                *known |= !hit.is_empty();
                cves.extend(hit);
                resources.extend(named);
            }
            if lookup.names.is_empty() {
                cves = all;
            }
            if resources.is_empty() {
                resources = here.iter().copied().filter(|r| lookup.names.is_empty() || !ids(r, "cves").is_disjoint(&cves)).collect();
            }
            if !cves.is_empty() {
                found.push(Change { place, fix, cves, resources });
            }
        }
    }
    let unknown = lookup.names.iter().zip(known).filter(|(_, known)| !known).map(|(name, _)| name.clone()).collect();
    (found, unknown)
}

fn by_severity(data: &Value, cves: &BTreeSet<&str>) -> String {
    let count = |severity: &str| cves.iter().filter(|cve| text(&data["cves"][**cve], "severity") == severity).count();
    let parts: Vec<String> = SEVERITIES.iter().map(|s| (count(s), s)).filter(|(n, _)| *n > 0).map(|(n, s)| format!("{n} {s}")).collect();
    let told: usize = SEVERITIES.iter().map(|s| count(s)).sum();
    let unknown = (told < cves.len()).then(|| format!("{} without a severity", cves.len() - told));
    parts.into_iter().chain(unknown).collect::<Vec<_>>().join(", ")
}

fn is_exploited(data: &Value, cve: &str) -> bool {
    data["cves"][cve]["exploited"] == true
}

/// The most urgent ones of a change, in the order of its panel on the screen.
fn first_ids(data: &Value, change: &Change<'_>) -> String {
    let used = ids(change.fix, "used");
    let mut sorted: Vec<&str> = change.cves.iter().copied().collect();
    let rank = |cve: &str| SEVERITIES.iter().position(|s| *s == text(&data["cves"][cve], "severity")).unwrap_or(9);
    let score = |cve: &str| data["cves"][cve]["cvss"].as_f64().unwrap_or(0.0);
    sorted.sort_by(|a, b| {
        is_exploited(data, b).cmp(&is_exploited(data, a))
            .then(used.contains(b).cmp(&used.contains(a)))
            .then(rank(a).cmp(&rank(b)))
            .then(score(b).total_cmp(&score(a)))
            .then(a.cmp(b))
    });
    let shown = sorted.iter().take(MAX_IDS).map(|cve| {
        let cvss = data["cves"][*cve]["cvss"].as_f64().map(|s| format!(", CVSS {s}")).unwrap_or_default();
        format!("{cve} ({}{cvss})", match text(&data["cves"][*cve], "severity") { "" => "severity unknown", s => s })
    });
    let more = sorted.len().saturating_sub(MAX_IDS);
    shown.collect::<Vec<_>>().join(", ") + &if more > 0 { format!(" and {more} more that are not named here") } else { String::new() }
}

fn place_text(place: &Value, resources: &[&Value]) -> String {
    match text(place, "kind") {
        "azure" => {
            // The place knows how many there are, its list holds only the first.
            let all = usize::try_from(place["resource_count"].as_u64().unwrap_or(0)).unwrap_or(0);
            let whole = resources.len() == list(place, "resources").count();
            let count = if whole { all.max(resources.len()) } else { resources.len() };
            let names: Vec<&str> = resources.iter().take(MAX_RESOURCES).map(|r| text(r, "name")).collect();
            let more = count.saturating_sub(names.len());
            format!("{count} Azure resources of type {}: {}{}", text(place, "name"), names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() })
        }
        "image" => format!("the container image {}", text(place, "name")),
        _ => format!("the code repository {}", text(place, "name")),
    }
}

/// What to do, in the sense of the title on the screen.
fn change_text(place: &Value, fix: &Value) -> String {
    let kind = text(place, "resource_type").to_ascii_lowercase();
    let name = text(fix, "name");
    match text(fix, "kind") {
        "azure" if kind.contains("registr") => String::from("build the images in the registry again, push them and delete the old ones (Defender for Cloud names the images)"),
        "azure" if kind.contains("kubernetes") || kind.contains("cluster") || kind.contains("aks") => String::from("replace the running images with newer versions (Defender for Cloud names the images)"),
        "azure" if kind.contains("machine") || kind.contains("vm") || kind.contains("compute") => String::from("install the updates of the operating system and the programs (Defender for Cloud names them, a restart may be needed)"),
        "azure" => String::from("follow the Defender for Cloud recommendations"),
        "base" => String::from("move to a newer base image, which replaces its operating system packages at once"),
        "file" => format!("update the packages in {name}"),
        _ => {
            let from: Vec<&str> = ids(fix, "from").into_iter().collect();
            let from = if from.is_empty() { String::new() } else { format!(" from {}", from.join(", ")) };
            let to = match text(fix, "to") { "" => String::from(" to a fixed version (the check recorded no version number)"), to => format!(" to {to} or newer") };
            format!("update {name}{from}{to}")
        }
    }
}

pub(super) async fn vulnerabilities(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    record(&crate::repos::governance::fetch_vulnerability_places(db).await, lookup)
}

fn record(data: &Value, lookup: &EvidenceLookup) -> LookupResult {
    let mut scope = lookup.names.clone();
    scope.extend(target_filter_text(lookup));
    let scope = if scope.is_empty() { String::from("everything that was checked") } else { scope.join(", ") };
    let mut result = LookupResult::new(lookup, format!("open vulnerabilities of {scope}, as the vulnerability screen shows them"));
    if text(data, "measurement_status") != "measured" {
        return result.failed();
    }
    if data["azure_read"] == false {
        result.lines.push(String::from("INCOMPLETE: the vulnerabilities of Azure resources could not be read now. Only images and code are counted here. Say so."));
    }
    let (found, unknown) = changes(data, lookup);
    if found.is_empty() && data["checked"] != true {
        result.before_records = true;
        result.lines.push(String::from("Nothing has been checked for vulnerabilities yet, so their number is unknown and not zero. The repositories and images to check are chosen on the screen Code security."));
        return result;
    }
    let all: BTreeSet<&str> = found.iter().flat_map(|c| c.cves.iter().copied()).collect();
    result.total = Some(i64::try_from(all.len()).unwrap_or(0));
    if !unknown.is_empty() {
        result.lines.push(format!("No check found a vulnerability with or on: {}. That is no proof that it is safe: it may not have been checked.", unknown.join(", ")));
    }
    if found.is_empty() {
        result.lines.push(String::from("The checks found no vulnerability here."));
        return result;
    }
    let mut places: BTreeMap<&str, usize> = BTreeMap::new();
    for change in &found {
        let next = places.len() + 1;
        places.entry(text(change.place, "id")).or_insert(next);
    }
    let exploited = all.iter().filter(|cve| is_exploited(data, cve)).count();
    let open: BTreeSet<&str> = found.iter().filter(|c| c.place["internet"] == true).map(|c| text(c.place, "id")).collect();
    let due = |tier: &str| all.iter().filter(|cve| text(&data["cves"][**cve], "tier") == tier).count();
    result.lines.push(format!(
        "Whole number: {} different vulnerabilities in {} places: {}. {} used in real attacks. {}. To fix within 24 hours: {}; within 72 hours: {}; within 14 days: {}; later: {}. One vulnerability can be in several places, so the numbers of the places can add up to more.",
        all.len(), places.len(), by_severity(data, &all),
        if exploited == 0 { String::from("None is known to be") } else { exploited.to_string() },
        if open.is_empty() { String::from("No place is known to be open to the internet") } else { format!("{} places are open to the internet", open.len()) },
        due("P0"), due("P1"), due("P2"), due("P3"),
    ));
    result.lines.push(String::from(
        "The changes below are in the order in which to make them: first places whose check is recent, then what is used in real attacks, open to the internet, running in Azure, and has the most vulnerabilities. For what to fix first, begin with the whole number, then say what change 1 does, where, and why it is first, then the changes that remove the most at once. Never write a number of this list, such as change 1: name what is changed. Say which places need a new check first. In Korean the severities are 긴급 (critical), 높음 (high), 보통 (medium) and 낮음 (low).",
    ));
    let mut largest: Vec<(usize, &Change<'_>)> = found.iter().enumerate().map(|(i, c)| (i + 1, c)).collect();
    largest.sort_by_key(|(i, c)| (std::cmp::Reverse(c.cves.len()), *i));
    largest.truncate(3);
    if found.len() > 3 {
        let together: BTreeSet<&str> = largest.iter().flat_map(|(_, c)| c.cves.iter().copied()).collect();
        result.lines.push(format!(
            "The changes that remove the most at once are {}. Together they remove {} of the {}, unless another place has the same one too.",
            largest.iter().map(|(i, c)| format!("change {i} with {}", c.cves.len())).collect::<Vec<_>>().join(", "), together.len(), all.len()
        ));
    }
    let mut listed = BTreeSet::new();
    let shown: BTreeSet<usize> = (1..=found.len().min(MAX_CHANGES)).chain(largest.iter().map(|(i, _)| *i)).collect();
    for (i, change) in found.iter().enumerate().filter(|(i, _)| shown.contains(&(i + 1))) {
        let Change { place, fix, cves, resources } = change;
        let used = ids(fix, "used").intersection(cves).count();
        let attacked = cves.iter().filter(|cve| is_exploited(data, cve)).count();
        let checked = text(place, "observed_at");
        let mut notes = vec![if checked.is_empty() { String::from("time of the check not recorded") } else { format!("checked {}", format_iso_utc_to_kst(checked)) }];
        if place["stale"] == true {
            notes.push(String::from("CHECK AGAIN FIRST: the check is older than 14 days, so it may be fixed already"));
        }
        if place["internet"] == true {
            notes.push(String::from("open to the internet"));
        }
        if attacked > 0 {
            notes.push(format!("{attacked} used in real attacks"));
        }
        if used > 0 {
            notes.push(format!("{used} in packages that are used at run time"));
        }
        result.lines.push(format!(
            "{}. In {}: {}. Removes {} at once ({}). {}. Most urgent: {}",
            i + 1, place_text(place, resources), change_text(place, fix), cves.len(), by_severity(data, cves), notes.join("; "), first_ids(data, change)
        ));
        listed.extend(cves.iter().copied());
        result.identifier(text(place, "name"));
        result.identifier(text(fix, "name"));
        for resource in resources.iter().take(MAX_RESOURCES) {
            result.identifier(text(resource, "name"));
        }
        for cve in cves {
            result.identifier(cve);
        }
        if checked > result.observed_at.as_str() {
            result.observed_at = checked.to_string();
        }
    }
    result.listed = listed.len();
    if found.len() > shown.len() {
        result.lines.push(format!("{} further changes are not listed. Say that this is only a part.", found.len() - shown.len()));
    }
    if lookup.names.is_empty() {
        let unmaintained = list(data, "unmaintained").count();
        let unconfirmed = data["unconfirmed"].as_u64().unwrap_or(0);
        if unmaintained + usize::try_from(unconfirmed).unwrap_or(0) > 0 {
            result.lines.push(format!(
                "Not counted above: {unmaintained} packages that nobody maintains any more, and {unconfirmed} vulnerabilities that Defender for Cloud reported without a known affected resource."
            ));
        }
    }
    result.groups = SEVERITIES
        .iter()
        .map(|s| ((*s).to_string(), i64::try_from(all.iter().filter(|cve| text(&data["cves"][**cve], "severity") == *s).count()).unwrap_or(0)))
        .filter(|(_, n)| *n > 0)
        .collect();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data() -> Value {
        let cve = |severity: &str, tier: &str| json!({"severity": severity, "cvss": 7.5, "tier": tier, "exploited": false});
        json!({
            "measurement_status": "measured", "total": 5, "azure_read": true, "checked": true, "unconfirmed": 3,
            "unmaintained": [{"name": "old", "version": "1", "repo": "shop", "file": "Cargo.lock"}],
            "cves": {"CVE-2026-1": cve("critical", "P1"), "CVE-2026-2": cve("high", "P2"), "CVE-2026-3": cve("low", "P3"), "CVE-2026-4": cve("high", "P2"), "CVE-2026-5": cve("medium", "P3")},
            "places": [
                {"id": "azure:container-registry", "kind": "azure", "name": "container-registry", "resource_type": "container-registry", "observed_at": "2026-12-29T00:00:00Z", "stale": false, "internet": false, "resource_count": 2,
                 "resources": [{"id": "r/one", "name": "cr-one", "group": "rg-a", "cves": ["CVE-2026-1"]}, {"id": "r/two", "name": "cr-two", "group": "rg-b", "cves": ["CVE-2026-2"]}],
                 "fixes": [{"kind": "azure", "name": "", "from": [], "to": "", "cves": ["CVE-2026-1", "CVE-2026-2"], "used": [], "packages": []}]},
                {"id": "image:reg.example/base:1", "kind": "image", "name": "reg.example/base:1", "resource_type": "", "observed_at": "2026-12-28T00:00:00Z", "stale": false, "internet": false, "resource_count": 0, "resources": [],
                 "fixes": [{"kind": "base", "name": "", "from": [], "to": "", "cves": ["CVE-2026-1", "CVE-2026-3", "CVE-2026-4"], "used": ["CVE-2026-3"],
                            "packages": [{"name": "openssl", "version": "3", "cves": ["CVE-2026-3"]}]}]},
                {"id": "repository:shop", "kind": "repository", "name": "shop", "resource_type": "", "observed_at": "2026-11-01T00:00:00Z", "stale": true, "internet": false, "resource_count": 0, "resources": [],
                 "fixes": [{"kind": "package", "name": "pillow", "from": ["12.2"], "to": "12.3", "cves": ["CVE-2026-5"], "used": [], "packages": []}]}
            ]
        })
    }
    fn ask(names: &[&str], groups: &[&str]) -> LookupResult {
        let of = |list: &[&str]| list.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        record(&data(), &EvidenceLookup { source: String::from(SOURCE), names: of(names), resource_groups: of(groups), ..EvidenceLookup::default() })
    }

    #[test]
    fn the_whole_number_and_the_order_are_those_of_the_screen() {
        let r = ask(&[], &[]);
        assert_eq!((r.total, r.listed, r.is_complete()), (Some(5), 5, true));
        let text = r.lines.join("\n");
        for part in [
            "5 different vulnerabilities in 3 places: 1 critical, 2 high, 1 medium, 1 low. None is known to be used in real attacks",
            "within 72 hours: 1; within 14 days: 2; later: 2",
            "1. In 2 Azure resources of type container-registry: cr-one, cr-two: build the images",
            "2. In the container image reg.example/base:1: move to a newer base image, which replaces its operating system packages at once. Removes 3 at once (1 critical, 1 high, 1 low)",
            "3. In the code repository shop: update pillow from 12.2 to 12.3 or newer. Removes 1 at once (1 medium). checked 2026년 11월 1일 09:00:00 KST; CHECK AGAIN FIRST",
            "1 packages that nobody maintains any more, and 3 vulnerabilities that Defender",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert_eq!(r.observed_at, "2026-12-29T00:00:00Z");
    }

    #[test]
    fn a_name_can_be_a_vulnerability_a_package_a_place_or_a_resource() {
        for (names, groups, total, changes) in [
            (&["cve-2026-1"][..], &[][..], 1, 2),
            (&["openssl"], &[], 1, 1),
            (&["base"], &[], 3, 1),
            (&["cr-two"], &[], 1, 1),
            (&["pillow", "cr-one"], &[], 2, 2),
            (&[], &["rg-b"], 1, 1),
        ] {
            let r = ask(names, groups);
            let listed = r.lines.iter().filter(|l| l.contains(" at once (")).count();
            assert_eq!((r.total, listed), (Some(total), changes), "{names:?} {groups:?} {:?}", r.lines);
        }
        assert!(ask(&["cr-two"], &[]).lines.iter().any(|l| l.contains("In 1 Azure resources of type container-registry: cr-two:")));
        let none = ask(&["CVE-2020-9"], &[]);
        assert_eq!(none.total, Some(0));
        assert!(none.lines.iter().any(|l| l.contains("No check found a vulnerability with or on: CVE-2020-9")), "{:?}", none.lines);
    }

    #[test]
    fn a_long_list_says_that_it_is_a_part_and_still_names_the_largest() {
        let mut many = data();
        let place = &mut many["places"][2];
        place["fixes"] = (0..40).map(|i| json!({"kind": "package", "name": format!("p{i}"), "from": [], "to": "", "cves": if i == 39 { vec!["A-1", "A-2", "A-3", "A-4"] } else { vec!["CVE-2026-5"] }, "used": [], "packages": []})).collect();
        let r = record(&many, &EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() });
        let text = r.lines.join("\n");
        assert!(text.contains("change 42 with 4") && text.contains("42. In the code repository shop: update p39 to a fixed version"), "{text}");
        assert!(text.contains("11 further changes are not listed"), "{text}");
    }

    #[test]
    fn what_was_not_checked_or_not_read_is_no_zero() {
        let lookup = EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() };
        let r = record(&json!({"measurement_status": "measured", "azure_read": true, "checked": false, "places": [], "cves": {}}), &lookup);
        assert!(r.total.is_none() && r.before_records);
        let r = record(&json!({"measurement_status": "not-measured"}), &lookup);
        assert!(r.total.is_none() && !r.before_records);
        let r = record(&json!({"measurement_status": "measured", "azure_read": false, "checked": true, "places": [], "cves": {}}), &lookup);
        assert!(r.total == Some(0) && r.lines[0].starts_with("INCOMPLETE"));
    }
}
