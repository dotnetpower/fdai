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
/// Names whose running services one answer looks up, and the services listed for each.
const MAX_SEARCHED: usize = 3;
const MAX_SERVICES: usize = 25;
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
    let of_place = EvidenceLookup { resource_groups: Vec::new(), ..lookup.place() };
    let in_subscription = |r: &Value| is_in_place(&of_place, text(r, "id"));
    for place in list(data, "places") {
        let of_azure = !lookup.types.is_empty() || !lookup.excluded_types.is_empty() || lookup.has_place();
        let kind = text(place, "resource_type");
        let wrong_type = !lookup.types.is_empty() && !lookup.types.iter().any(|t| same(t, kind)) || lookup.excluded_types.iter().any(|t| same(t, kind));
        if of_azure && (text(place, "kind") != "azure" || wrong_type) {
            continue;
        }
        let here: Vec<&Value> = list(place, "resources")
            .filter(|r| lookup.resource_groups.is_empty() || lookup.resource_groups.iter().any(|g| same(g, text(r, "group"))))
            .filter(|r| in_subscription(r))
            .collect();
        for fix in list(place, "fixes") {
            let mut all = ids(fix, "cves");
            if lookup.has_place() {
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
        "machine" => format!("the programs of the virtual machine or web app {}", text(place, "name")),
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
        "base" if text(place, "kind") == "machine" => String::from("install the updates of the operating system"),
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

/// The kind of a running service as people call it.
fn service_kind(kind: &str) -> &str {
    match kind {
        k if k.starts_with("kubernetes") => "AKS",
        k if k.contains("container-app") => "Container Apps",
        k if k.contains("function") => "Functions",
        k if k.contains("web-app") => "App Service",
        k if k.contains("scale-set") => "VM Scale Sets",
        k if k.contains("vm") || k.contains("virtual-machine") => "VM",
        _ => "resource",
    }
}

/// Which running services use a package or have a vulnerability: the answer of the screen in lines.
fn service_lines(answer: &Value, result: &mut LookupResult) -> bool {
    let find = text(answer, "find");
    if text(answer, "measurement_status") != "measured" {
        result.lines.push(format!("INCOMPLETE: which running services use {find} could not be read now. Say so."));
        return false;
    }
    let what = if text(answer, "advisory").is_empty() { "use" } else { "are affected by" };
    // The same number as on the screen. What Azure keeps itself is said apart.
    let (of_azure, own): (Vec<&Value>, Vec<&Value>) = list(answer, "unchecked").partition(|s| s["of_platform"] == true);
    let (hits, unchecked) = (list(answer, "services").count(), own.len());
    // A repository or a resource is no package, so its name finds nothing here and needs no line.
    if hits == 0 && text(answer, "advisory").is_empty() {
        return false;
    }
    result.lines.push(format!("Running services that {what} {find}: {hits}{}.", if answer["cut"] == true { " or more, the list is a part" } else { "" }));
    for service in list(answer, "services").take(MAX_SERVICES) {
        let cluster = text(service, "cluster");
        let place = if cluster.is_empty() { format!("resource group {}", text(service, "group")) } else { format!("cluster {cluster}, namespace {}", text(service, "namespace")) };
        let packages: BTreeSet<String> = list(service, "parts")
            .flat_map(|part| list(part, "packages"))
            .map(|p| match (text(p, "name"), text(p, "fixed")) {
                ("", _) => String::from("reported by Defender for Cloud without a package"),
                (name, "") => format!("{name} {}", text(p, "version")),
                (name, fixed) => format!("{name} {} (fixed in {fixed})", text(p, "version")),
            })
            .collect();
        let packages: Vec<String> = packages.into_iter().take(4).collect();
        let off = if service["off"] == true { ", switched off now" } else { "" };
        result.lines.push(format!("- {} ({}), subscription {}, {place}{off}: {}", text(service, "name"), service_kind(text(service, "type")), text(service, "subscription"), packages.join(", ")));
        result.identifier(text(service, "name"));
    }
    if hits > MAX_SERVICES {
        result.lines.push(format!("{} further services are not listed. Say that this is only a part.", hits - MAX_SERVICES));
    }
    let clusters: Vec<&str> = list(answer, "unread_clusters").filter_map(Value::as_str).collect();
    let partly = answer["partly"].as_u64().unwrap_or(0);
    if unchecked + of_azure.len() + clusters.len() > 0 || partly > 0 {
        let names: Vec<&str> = own.iter().take(5).map(|s| text(s, "name")).collect();
        let nodes = if of_azure.is_empty() { String::new() } else { format!(" {} more that Azure manages were not looked into either.", of_azure.len()) };
        let clusters = if clusters.is_empty() { String::new() } else { format!(" What runs in the clusters {} is not known.", clusters.join(", ")) };
        result.lines.push(format!(
            "NOT PROVEN for the rest: {unchecked} running services were not looked into ({}), and {partly} only partly.{nodes}{clusters} Always say this number, and that these can be affected too. The screen Rules, tab Vulnerabilities, view Running services (in Korean: 규칙 화면, 취약점 탭, 실행 중인 서비스) shows the reason for each and lets an administrator approve the reading.",
            if names.is_empty() { String::from("none") } else { names.join(", ") },
        ));
    }
    hits > 0
}

fn of_type(service: &Value, wanted: &[String]) -> bool {
    let kind = text(service, "type");
    wanted.is_empty() || wanted.iter().any(|w| w.strip_suffix('*').map_or(kind == w, |start| kind.starts_with(start)))
}

/// Which running services have a known vulnerability, when the question names none: the view of the screen in lines.
/// Returns how many have one.
fn overview_lines(answer: &Value, lookup: &EvidenceLookup, result: &mut LookupResult) -> usize {
    if text(answer, "measurement_status") != "measured" {
        result.lines.push(String::from("INCOMPLETE: which running services have a vulnerability could not be read now. Say so when the question is about services."));
        return 0;
    }
    let in_group = |s: &Value| lookup.resource_groups.is_empty() || lookup.resource_groups.iter().any(|g| same(g, text(s, "group")));
    let of_place = EvidenceLookup { resource_groups: Vec::new(), ..lookup.place() };
    let in_group = |s: &Value| in_group(s) && is_in_place(&of_place, text(s, "id"));
    let wanted = |s: &&Value| of_type(s, &lookup.types) && in_group(s) && s["off"] != true && s["of_platform"] != true;
    let services: Vec<&Value> = list(answer, "services").filter(wanted).collect();
    if services.is_empty() {
        return 0;
    }
    let count = |s: &Value| s["vulnerabilities"].as_i64().unwrap_or(0);
    let mut hit: Vec<&&Value> = services.iter().filter(|s| count(s) > 0).collect();
    hit.sort_by_key(|s| std::cmp::Reverse(count(s)));
    let names = |rows: Vec<&&Value>| rows.iter().take(5).map(|s| text(s, "name")).collect::<Vec<_>>().join(", ");
    let unchecked: Vec<&&Value> = services.iter().filter(|s| text(s, "state") == "unchecked").collect();
    let partly = services.iter().filter(|s| text(s, "state") == "partly").count();
    result.lines.push(format!(
        "Running services: {}. {} have a known vulnerability. {} were not looked into ({}), {partly} only partly, so these can be affected too. For a question about services answer with these lines and always say the number that was not looked into.",
        services.len(), hit.len(), unchecked.len(), if unchecked.is_empty() { String::from("none") } else { names(unchecked) },
    ));
    for service in hit.iter().take(MAX_SERVICES) {
        result.lines.push(format!("- {} ({}), subscription {}, resource group {}: {} vulnerabilities", text(service, "name"), service_kind(text(service, "type")), text(service, "subscription"), text(service, "group"), count(service)));
        result.identifier(text(service, "name"));
    }
    if hit.len() > MAX_SERVICES {
        result.lines.push(format!("{} further services are not listed. Say that this is only a part.", hit.len() - MAX_SERVICES));
    }
    hit.len()
}

pub(super) async fn vulnerabilities(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let data = crate::repos::governance::fetch_vulnerability_places(db).await;
    let mut services = Vec::new();
    if lookup.names.is_empty() {
        services.push(crate::repos::code_security_enterprise::fetch_running_services(db).await);
    }
    for name in lookup.names.iter().take(MAX_SEARCHED) {
        services.push(crate::repos::code_security_enterprise::find_running_services(db, name).await);
    }
    record(&data, &services, lookup)
}

fn record(data: &Value, services: &[Value], lookup: &EvidenceLookup) -> LookupResult {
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
    let (found, mut unknown) = changes(data, lookup);
    let mut in_services = 0;
    for answer in services {
        if lookup.names.is_empty() {
            in_services += overview_lines(answer, lookup, &mut result);
        } else if service_lines(answer, &mut result) {
            in_services += list(answer, "services").count();
            unknown.retain(|name| !same(name, text(answer, "find")));
        }
    }
    if found.is_empty() && data["checked"] != true {
        result.before_records = true;
        result.lines.push(String::from("Nothing has been checked for vulnerabilities yet, so their number is unknown and not zero. The repositories and images to check are chosen on the screen Code security."));
        return result;
    }
    result.lines.push(String::from("The time of this record is when the vulnerabilities were counted. It is not when the vulnerability list was received: that is not in this record."));
    let all: BTreeSet<&str> = found.iter().flat_map(|c| c.cves.iter().copied()).collect();
    result.total = Some(i64::try_from(all.len()).unwrap_or(0));
    if !unknown.is_empty() {
        result.lines.push(format!("No check found a vulnerability with or on: {}. That is no proof that it is safe: it may not have been checked.", unknown.join(", ")));
    }
    if found.is_empty() {
        if in_services == 0 {
            result.lines.push(String::from("The checks found no vulnerability here."));
        } else {
            result.what = if lookup.names.is_empty() { String::from("running services with a known vulnerability") } else { format!("running services that use {scope}") };
            (result.total, result.listed) = (i64::try_from(in_services).ok(), in_services.min(MAX_SERVICES));
        }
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
    // The vulnerability screen calls the worst ones urgent.
    result.totals.extend(severity_totals(("", ""), &result.groups).map(|(ko, en)| (ko.replace("치명적", "긴급"), en)));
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
        record(&data(), &[], &EvidenceLookup { source: String::from(SOURCE), names: of(names), resource_groups: of(groups), ..EvidenceLookup::default() })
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
        let r = record(&many, &[], &EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() });
        let text = r.lines.join("\n");
        assert!(text.contains("change 42 with 4") && text.contains("42. In the code repository shop: update p39 to a fixed version"), "{text}");
        assert!(text.contains("11 further changes are not listed"), "{text}");
    }

    #[test]
    fn what_was_not_checked_or_not_read_is_no_zero() {
        let lookup = EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() };
        let r = record(&json!({"measurement_status": "measured", "azure_read": true, "checked": false, "places": [], "cves": {}}), &[], &lookup);
        assert!(r.total.is_none() && r.before_records);
        let r = record(&json!({"measurement_status": "not-measured"}), &[], &lookup);
        assert!(r.total.is_none() && !r.before_records);
        let r = record(&json!({"measurement_status": "measured", "azure_read": false, "checked": true, "places": [], "cves": {}}), &[], &lookup);
        assert!(r.total == Some(0) && r.lines[0].starts_with("INCOMPLETE"));
    }

    #[test]
    fn a_question_without_a_name_gets_the_running_services_too() {
        let row = |name: &str, kind: &str, state: &str, n: i64| json!({ "name": name, "type": kind, "subscription": "Shop", "group": "rg-shop", "state": state, "vulnerabilities": n });
        let answer = json!({ "measurement_status": "measured", "services": [
            row("vm-2", "compute.vm", "unchecked", 0), row("web-a", "compute.container-app", "checked", 2), row("web-b", "compute.container-app", "checked", 9), row("web-c", "compute.container-app", "checked", 0)] });
        let ask = |types: &[&str]| {
            let lookup = EvidenceLookup { source: String::from(SOURCE), types: types.iter().map(|t| (*t).to_string()).collect(), ..EvidenceLookup::default() };
            record(&json!({"measurement_status": "measured", "azure_read": true, "checked": true, "places": [], "cves": {}}), std::slice::from_ref(&answer), &lookup)
        };
        let all = ask(&[]);
        let said = all.lines.join("\n");
        assert!(said.contains("Running services: 4. 2 have a known vulnerability. 1 were not looked into (vm-2)"), "{said}");
        assert!(said.find("- web-b (Container Apps)").unwrap() < said.find("- web-a (Container Apps)").unwrap(), "{said}");
        assert_eq!(all.total, Some(2));
        assert!(ask(&["compute.container-app"]).lines[0].starts_with("Running services: 3. 2 have"));
        let vms = ask(&["compute.vm"]).lines.join("\n");
        assert!(vms.contains("Running services: 1. 0 have a known vulnerability. 1 were not looked into (vm-2)"), "{vms}");
    }

    #[test]
    fn a_vulnerable_version_leads_to_the_running_services_and_to_what_nobody_looked_into() {
        let service = |name: &str, kind: &str, more: Value| {
            let mut row = json!({ "name": name, "type": kind, "subscription": "Shop", "group": "rg-shop",
                "parts": [{ "packages": [{ "name": "Microsoft.AspNetCore.App.Runtime.linux-x64", "version": "8.0.1", "fixed": "8.0.21" }] }] });
            row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            row
        };
        let answer = |find: &str, advisory: &str| {
            json!({ "measurement_status": "measured", "find": find, "advisory": advisory, "partly": 1, "unread_clusters": ["aks-b"],
                "services": [service("shop", "kubernetes.deployment", json!({ "cluster": "aks-a", "namespace": "web" })), service("vm-1", "compute.vm", json!({}))],
                "unchecked": [{ "name": "vm-2" }] })
        };
        let lookup = |name: &str| EvidenceLookup { source: String::from(SOURCE), names: vec![name.to_string()], ..EvidenceLookup::default() };
        let r = record(&data(), &[answer("CVE-2025-55315", "CVE-2025-55315")], &lookup("CVE-2025-55315"));
        let said = r.lines.join("\n");
        for part in [
            "Running services that are affected by CVE-2025-55315: 2.",
            "- shop (AKS), subscription Shop, cluster aks-a, namespace web: Microsoft.AspNetCore.App.Runtime.linux-x64 8.0.1 (fixed in 8.0.21)",
            "- vm-1 (VM), subscription Shop, resource group rg-shop: ",
            "1 running services were not looked into (vm-2), and 1 only partly. What runs in the clusters aks-b is not known.",
        ] {
            assert!(said.contains(part), "{part} is missing in {said}");
        }
        assert!(!said.contains("found no vulnerability") && !said.contains("No check found") && r.total == Some(2));
        // Nothing found is only said together with what was not looked into.
        let mut none = answer("CVE-2025-1", "CVE-2025-1");
        none["services"] = json!([]);
        let said = record(&data(), &[none], &lookup("CVE-2025-1")).lines.join("\n");
        assert!(said.contains("affected by CVE-2025-1: 0.") && said.contains("NOT PROVEN"), "{said}");
    }
}
