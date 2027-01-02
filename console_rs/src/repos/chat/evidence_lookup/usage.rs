// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What uses a disk, a network rule, an address or an identity, which networks a DNS zone serves, and which
//! addresses of a network are free. The inventory holds all of it, so no question about it has to ask Azure.

use super::graph::{load_links, Link, MOST_LINKS, RIGHT};
use super::*;
use crate::repos::overview::{connected_subscriptions, state_reads::SettingsReads};
use std::collections::{BTreeMap, HashMap};

/// Resources that only exist to be used by another one, so "nothing uses it" is a finding.
const USED_KINDS: [&str; 9] = [
    "disk", "network.nsg", "network.public-ip", "network.interface", "network.route-table", "network.nat-gateway",
    "managed-identity", "app-service-plan", ZONE,
];
/// They only connect two others, so their other side is what the question is about.
const CONNECTORS: [&str; 3] = ["network.interface", ZONE_LINK, "network.private-endpoint"];
const ZONE: &str = "network.private-dns-zone";
const ZONE_LINK: &str = "network.private-dns-zone-link";
const NETWORK: &str = "network.vnet";
const MOST: usize = 5_000;
const NAMED: usize = 60;
const USERS: usize = 12;
/// Azure keeps five addresses of every subnet.
const KEPT_BY_AZURE: u64 = 5;

/// Whether the use of every one of these types is worked out here.
pub(super) fn covers(kinds: &[String]) -> bool {
    !kinds.is_empty() && kinds.iter().all(|kind| USED_KINDS.contains(&kind.as_str()))
}

/// What the records say beside the asked resources.
pub(super) struct Usage {
    /// The end of the line of each resource.
    pub(super) of: HashMap<String, String>,
    pub(super) lines: Vec<String>,
    /// Whether every link and every subscription was read. Without that, nobody may say that nothing uses something.
    pub(super) is_whole: bool,
}

impl Default for Usage {
    fn default() -> Self {
        Self { of: HashMap::new(), lines: Vec::new(), is_whole: true }
    }
}

struct One {
    id: String,
    kind: String,
    settings: Value,
}

/// `bas-test (bastionHosts)` or `subnet snet-a of vnet-b`, from the id of a part or of a resource.
fn holder(id: &str) -> Option<String> {
    let (_, rest) = id.rsplit_once("/providers/")?;
    let parts: Vec<&str> = rest.split('/').collect();
    let (kind, name) = (*parts.get(1)?, *parts.get(2)?);
    match (parts.get(3), parts.get(4)) {
        (Some(part), Some(sub)) if part.eq_ignore_ascii_case("subnets") => Some(format!("subnet {sub} of {name}")),
        _ => Some(format!("{name} ({kind})")),
    }
}

/// The users that Azure writes into the resource itself. Some of them, such as a gateway, have no link.
fn own_record(settings: &Value) -> Vec<String> {
    let lists = ["subnets", "networkInterfaces"].iter().flat_map(|key| settings[key].as_array().into_iter().flatten()).map(|one| &one["id"]);
    let singles = ["ipConfiguration", "natGateway", "virtualMachine", "privateEndpoint"].iter().map(|key| &settings[key]["id"]);
    lists.chain(singles).filter_map(|id| holder(id.as_str()?)).collect()
}

/// Who uses `one`, with the other side of an interface or a link.
fn users(one: &One, links: &[Link], kind_of: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for user in links.iter().filter(|l| l.used == one.id && kind_of(&l.user) != RIGHT).map(|l| &l.user) {
        let kind = kind_of(user);
        // An interface names its machine, and its machine names the interface.
        let beyond: BTreeSet<String> = links.iter().filter(|l| CONNECTORS.contains(&kind.as_str()) && (l.user == *user || l.used == *user))
            .map(|l| if l.user == *user { &l.used } else { &l.user })
            .filter(|id| **id != one.id && !matches!(kind_of(id).as_str(), "network.subnet" | "network.nsg" | "network.public-ip" | "network.load-balancer" | RIGHT | ZONE))
            .map(|id| short_target(id)).collect();
        let named = match (kind.as_str(), beyond.is_empty()) {
            (ZONE_LINK, false) => beyond.into_iter().collect::<Vec<_>>().join(", "),
            (_, false) => format!("{} of {}", short_target(user), beyond.into_iter().collect::<Vec<_>>().join(", ")),
            _ => format!("{} [{kind}]", short_target(user)),
        };
        if !out.contains(&named) {
            out.push(named);
        }
    }
    if out.is_empty() {
        out = own_record(&one.settings);
        let state = one.settings["diskState"].as_str().unwrap_or("");
        if out.is_empty() && !state.is_empty() && !state.eq_ignore_ascii_case("unattached") {
            out.push(format!("something that is not recorded (Azure calls the disk {state})"));
        }
    }
    out
}

fn with_users(all: &[One], links: &[Link], kind_of: &dyn Fn(&str) -> String, is_whole: bool) -> Usage {
    let mut usage = Usage { is_whole, ..Usage::default() };
    let mut idle: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for one in all.iter().filter(|one| USED_KINDS.contains(&one.kind.as_str())) {
        *counts.entry(&one.kind).or_default() += 1;
        let users = users(one, links, kind_of);
        let word = if one.kind == ZONE { "linked to the networks" } else { "used by" };
        usage.of.insert(one.id.clone(), match (users.len(), one.kind.as_str()) {
            (0, _) if !is_whole => String::from("no user recorded, which proves nothing here"),
            (0, ZONE) => String::from("linked to no network"),
            (0, _) => String::from("used by nothing that is recorded"),
            (n, _) => format!("{word} {}{}", users[..n.min(USERS)].join("; "), if n > USERS { format!(" and {} more", n - USERS) } else { String::new() }),
        });
        if users.is_empty() {
            idle.entry(&one.kind).or_default().push(short_target(&one.id));
        }
    }
    for (kind, n) in counts {
        let without = idle.remove(kind).unwrap_or_default();
        if !is_whole {
            usage.lines.push(format!("Use of {kind}: {} in use, {} without a recorded user, which is no proof that they are unused.", n - without.len(), without.len()));
            continue;
        }
        usage.lines.push(format!(
            "Use of {kind}, complete over all {n} that fit and not only the listed ones: {} in use, {} that nothing uses{}{}.",
            n - without.len(), without.len(),
            if without.is_empty() { String::new() } else { format!(": {}", without.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ")) },
            if without.len() > NAMED { format!(" and {} more", without.len() - NAMED) } else { String::new() }
        ));
        if kind == "managed-identity" && !without.is_empty() {
            usage.lines.push(String::from("An identity can also serve something outside of Azure, such as a pipeline with a federated sign-in, which no link shows. Say so before advising to delete one."));
        }
    }
    if !is_whole {
        usage.lines.push(String::from(
            "The links between resources are not complete at the moment: some could not be stored, there are too many for one answer, or a subscription was not read lately. Never call a resource unused or safe to delete from these records, and say why.",
        ));
    }
    usage
}

/// Whether every subscription was read lately and the last read kept all links.
async fn is_all_known(db: &DbHandle) -> bool {
    let (reads, known) = tokio::join!(SettingsReads::load(db), connected_subscriptions(db));
    let Some(known) = known.filter(|known| !known.is_empty()) else { return false };
    let scopes = known.iter().filter_map(|one| one["scope"].as_str());
    reads.has_every_link && reads.age(scopes).is_some_and(|secs| secs <= estate::SETTINGS_LATE_SECS)
}

/// First and last address of `10.0.0.0/24`. `None` for IPv6.
fn range(prefix: &str) -> Option<(u64, u64)> {
    let (address, bits) = prefix.trim().split_once('/')?;
    let bits: u32 = bits.parse().ok().filter(|bits| *bits <= 32)?;
    let parts: Vec<u64> = address.split('.').map(|part| part.parse().ok().filter(|n| *n < 256)).collect::<Option<_>>()?;
    (parts.len() == 4).then_some(())?;
    let size = 1_u64 << (32 - bits);
    let first = parts.iter().fold(0, |sum, part| sum * 256 + part) / size * size;
    Some((first, first + size - 1))
}

fn prefixes(settings: &Value, one: &str, many: &str) -> Vec<String> {
    let listed = settings[many].as_array().into_iter().flatten().filter_map(Value::as_str);
    let mut all: Vec<String> = settings[one].as_str().into_iter().chain(listed).map(String::from).collect();
    all.dedup();
    all
}

/// The free addresses of each subnet of a network, the fewest first.
fn free_addresses(network: &One) -> Vec<String> {
    let mut all: Vec<(u64, String)> = network.settings["subnets"].as_array().into_iter().flatten().filter_map(|subnet| {
        let settings = &subnet["properties"];
        let ranges = prefixes(settings, "addressPrefix", "addressPrefixes");
        let size: u64 = ranges.iter().filter_map(|prefix| range(prefix)).map(|(first, last)| (last - first + 1).saturating_sub(KEPT_BY_AZURE)).sum();
        if size == 0 {
            return None;
        }
        let taken = settings["ipConfigurations"].as_array().map_or(0, Vec::len) as u64;
        // A managed service takes addresses without an entry here.
        let hidden = ["delegations", "serviceAssociationLinks"].iter().any(|key| settings[key].as_array().is_some_and(|all| !all.is_empty()));
        let free = size.saturating_sub(taken);
        Some((free, format!(
            "  - {} {}: {free} of {size} usable addresses are free{}",
            subnet["name"].as_str().unwrap_or(""), ranges.join(", "),
            if hidden { ", at most: a managed service runs in it, and how many it takes is not recorded" } else { "" }
        )))
    }).collect();
    all.sort();
    all.into_iter().map(|(_, line)| line).collect()
}

/// The other networks whose ranges overlap with the ones of `network`.
fn overlaps(network: &One, all: &[One]) -> Vec<String> {
    let of = |one: &One| prefixes(&one.settings["addressSpace"], "", "addressPrefixes");
    let own = of(network);
    all.iter().filter(|other| other.id != network.id).filter_map(|other| {
        let shared: Vec<String> = of(other).into_iter().filter(|theirs| own.iter().any(|ours| {
            matches!((range(ours), range(theirs)), (Some(a), Some(b)) if a.0 <= b.1 && b.0 <= a.1)
        })).collect();
        (!shared.is_empty()).then(|| format!("{} ({})", short_target(&other.id), shared.join(", ")))
    }).collect()
}

/// The users of what fits `condition`, and for a few named networks and zones what their other side is.
pub(super) async fn of(db: &DbHandle, condition: &str, rows: &[(String, String)], named: bool) -> Option<Usage> {
    let has = |kind: &str| rows.iter().any(|(_, k)| k == kind);
    let used = rows.iter().any(|(_, kind)| USED_KINDS.contains(&kind.as_str()));
    if !used && !(named && has(NETWORK)) {
        return None;
    }
    let asked = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the condition holds quoted literals
        "SELECT r.id, r.properties->>'type', (r.properties#>'{{properties,properties}}')::text FROM ontology_resource r \
         WHERE r.object_type = 'Resource' AND {condition} AND r.properties->>'type' IN ({}) LIMIT {}",
        USED_KINDS.iter().chain([&NETWORK]).map(|kind| pg_quote_literal(kind)).collect::<Vec<_>>().join(", "),
        MOST + 1
    );
    let networks = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=constants
        "SELECT r.id, r.properties->>'type', (r.properties#>'{{properties,properties}}')::text FROM ontology_resource r \
         WHERE r.object_type = 'Resource' AND r.properties->>'type' = '{NETWORK}' LIMIT {}",
        MOST + 1
    );
    let read = db.query_many_readonly(&[&asked, &networks]).await.ok()?;
    let ones = |at: usize| -> Vec<One> {
        read[at].rows.iter().map(|row| One { id: cell_str(row, 0), kind: cell_str(row, 1), settings: serde_json::from_str(&cell_str(row, 2)).unwrap_or(Value::Null) }).collect()
    };
    let (all, networks) = (ones(0), ones(1));
    let mut usage = Usage::default();
    if used {
        let (found, known) = tokio::join!(load_links(db, MOST_LINKS), is_all_known(db));
        let (links, kinds, all_fitted) = found?;
        let is_whole = known && all_fitted && all.len() <= MOST && networks.len() <= MOST;
        let kind_of = |id: &str| kinds.get(id).cloned().unwrap_or_default();
        usage = with_users(&all, &links, &kind_of, is_whole);
        // Each installation has zones of its own with the same name, so a network needs a link to one of them.
        let mut zones: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for zone in all.iter().filter(|one| is_whole && named && one.kind == ZONE) {
            zones.entry(zone.id.rsplit('/').next().unwrap_or("").to_string()).or_default().push(&zone.id);
        }
        for (name, zones) in zones {
            let own: BTreeSet<&str> = links.iter().filter(|l| zones.contains(&l.used.as_str())).map(|l| l.user.as_str()).collect();
            let served: BTreeSet<&str> = links.iter().filter(|l| own.contains(l.user.as_str())).map(|l| l.used.as_str()).collect();
            let without: Vec<String> = networks.iter().filter(|one| !served.contains(one.id.as_str())).map(|one| short_target(&one.id)).collect();
            usage.lines.push(format!(
                "Networks without a link to {name}, which cannot use its names unless their own DNS servers forward to it: {} of {}{}",
                without.len(), networks.len(), if without.is_empty() { String::new() } else { format!(": {}", without.join(", ")) }
            ));
        }
    }
    for network in all.iter().filter(|one| named && one.kind == NETWORK) {
        let shared = overlaps(network, &networks);
        usage.lines.push(format!(
            "Networks whose address ranges overlap with {}, out of {} others: {}{}",
            short_target(&network.id), networks.len().saturating_sub(1), shared.len(), if shared.is_empty() { String::new() } else { format!(": {}", shared.join("; ")) }
        ));
        usage.lines.push(format!("Free addresses of each subnet of {}, the fewest first:", short_target(&network.id)));
        usage.lines.extend(free_addresses(network));
    }
    Some(usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;
    use serde_json::json;

    fn one(id: &str, kind: &str, settings: Value) -> One {
        One { id: id.to_string(), kind: kind.to_string(), settings }
    }

    #[test]
    fn overlapping_ranges_are_found_and_others_are_not() {
        assert_eq!(range("10.1.2.77/24"), range("10.1.2.0/24"));
        assert_eq!(range("0.0.0.0/0"), Some((0, u64::from(u32::MAX))));
        for bad in ["10.1.2.0", "10.1.2.0/33", "10.1.2/24", "10.1.2.256/24", "fd00::/64"] {
            assert_eq!(range(bad), None, "{bad}");
        }
        let network = |id: &str, prefix: &str| one(id, NETWORK, json!({"addressSpace": {"addressPrefixes": [prefix]}}));
        let all = [network("s/g/a", "10.0.0.0/16"), network("s/g/b", "10.0.8.0/24"), network("s/g/c", "10.1.0.0/16")];
        let found = overlaps(&all[0], &all);
        assert!(found.len() == 1 && found[0].contains("10.0.8.0/24"), "{found:?}");
        assert!(overlaps(&all[2], &all).is_empty());
    }

    #[test]
    fn free_addresses_leave_out_the_five_of_azure_and_name_hidden_use() {
        let subnet = |name: &str, prefix: &str, taken: usize, more: Value| {
            let mut settings = json!({"addressPrefix": prefix, "ipConfigurations": vec![json!({"id": "x"}); taken]});
            settings.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
            json!({"name": name, "properties": settings})
        };
        let network = one("s/g/a", NETWORK, json!({"subnets": [
            subnet("wide", "10.0.0.0/24", 2, json!({})), subnet("small", "10.0.1.0/28", 11, json!({})),
            subnet("apps", "10.0.2.0/27", 0, json!({"delegations": [{"name": "d"}]})), {"name": "unknown", "properties": {}}
        ]}));
        let lines = free_addresses(&network);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("small 10.0.1.0/28: 0 of 11"), "{lines:?}");
        assert!(lines[1].contains("apps 10.0.2.0/27: 27 of 27") && lines[1].contains("at most"));
        assert!(lines[2].ends_with("wide 10.0.0.0/24: 249 of 251 usable addresses are free"));
    }

    #[test]
    fn a_holder_without_a_link_still_counts_as_a_user() {
        let base = "/subscriptions/0/resourceGroups/g/providers/Microsoft.Network";
        assert_eq!(holder(&format!("{base}/bastionHosts/bas/bastionHostIpConfigurations/ip")).as_deref(), Some("bas (bastionHosts)"));
        assert_eq!(holder(&format!("{base}/virtualNetworks/v/subnets/s")).as_deref(), Some("subnet s of v"));
        let all = [
            one("s/g/held", "network.public-ip", json!({"ipConfiguration": {"id": format!("{base}/bastionHosts/bas/ipConfigurations/ip")}})),
            one("s/g/idle", "network.public-ip", json!({})),
            one("s/g/reserved", "disk", json!({"diskState": "Reserved"})),
            one("s/g/spare", "disk", json!({"diskState": "Unattached"})),
        ];
        let usage = with_users(&all, &[], &|_| String::new(), true);
        assert_eq!(usage.of["s/g/held"], "used by bas (bastionHosts)");
        assert!(usage.of["s/g/idle"].contains("nothing") && usage.of["s/g/reserved"].contains("Reserved") && usage.of["s/g/spare"].contains("nothing"));
        let cut = with_users(&all, &[], &|_| String::new(), false);
        let text = format!("{} {}", cut.lines.join("\n"), cut.of["s/g/idle"]);
        assert!(!text.contains("that nothing uses") && !text.contains("used by nothing") && !text.contains("s/g/idle") && text.contains("Never call a resource unused"), "{text}");
        assert!(usage.lines.iter().any(|l| l.contains("network.public-ip") && l.contains("1 in use, 1 that nothing uses") && l.contains("idle")), "{:?}", usage.lines);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_records_name_the_users_and_are_settled_only_while_they_are_fresh() {
        let graph = TestGraph::create(
            "chat_who_uses",
            &["vm compute.vm", "nic network.interface", "nsg network.nsg", "loose network.nsg", "zone network.private-dns-zone", "link network.private-dns-zone-link", "near network.vnet", "far network.vnet"],
            &["nic attached_to nsg", "vm attached_to nic", "zone contains link", "link depends_on near"],
        ).await;
        let of = |source: &str, names: &[&str], types: &[&str]| EvidenceLookup {
            source: source.into(), names: names.iter().map(ToString::to_string).collect(), types: types.iter().map(ToString::to_string).collect(), ..EvidenceLookup::default()
        };
        let by_type = of("relation", &[], &["network.nsg"]);
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb)").await;
        let without_age = super::graph::relations(&graph.db, &by_type).await;
        graph.run("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('scope-1', 'Resource', '{\"type\": \"subscription\", \"name\": \"Example one\"}')").await;
        let read = |minutes: i64, status: &str| format!(
            "INSERT INTO state_kv VALUES ('inventory-observer:latest-status', jsonb_build_object('lanes', jsonb_build_object('arg_deep', \
             jsonb_build_object('status', '{status}')), 'scopes_read_in_depth', \
             jsonb_build_object('scope-1', (extract(epoch FROM now())::bigint - {}) * 1000))) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value", minutes * 60
        );
        let read_at = |minutes: i64| read(minutes, "ok");
        graph.run(&read(0, "partial")).await;
        let lost_links = super::graph::relations(&graph.db, &by_type).await;
        graph.run(&read_at(0)).await;
        let cut = super::graph::load_links(&graph.db, 1).await.expect("links");
        let all_links = super::graph::load_links(&graph.db, 50).await.expect("links");
        let fresh = super::graph::relations(&graph.db, &by_type).await;
        let zone = estate::resources(&graph.db, &of("resource", &["zone"], &[])).await;
        let asked = EvidenceLookup { settings: vec![String::from("sku")], ..of("resource", &[], &["network.nsg"]) };
        let without_setting = estate::resources(&graph.db, &asked).await;
        graph.run("UPDATE ontology_resource SET properties = properties || '{\"sku\": \"Standard\"}'").await;
        let with_setting = estate::resources(&graph.db, &asked).await;
        graph.run(&read_at(30)).await;
        let old = estate::resources(&graph.db, &asked).await;
        // A second subscription that FDAI was never allowed to read.
        graph.run(&read_at(0)).await;
        graph.run("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('scope-2', 'Resource', '{\"type\": \"subscription\", \"name\": \"Example two\"}')").await;
        let refused = estate::resources(&graph.db, &asked).await;
        let refused_use = super::graph::relations(&graph.db, &by_type).await;
        let only_first = EvidenceLookup { subscriptions: vec![PlanSubscription { name: "Example one".into(), scope: "scope-1".into(), id: String::new() }], ..asked.clone() };
        let first = estate::resources(&graph.db, &only_first).await;
        graph.remove().await;

        for open in [&lost_links, &refused_use] {
            let text = open.lines.join("\n");
            assert!(!open.settled && !text.contains("that nothing uses") && text.contains("Never call a resource unused"), "{text}");
        }
        assert!(!cut.2 && all_links.2);
        assert!(!refused.settled && refused.lines.iter().any(|l| l.contains("not read these subscriptions completely") && l.contains("Example two")), "{:?}", refused.lines);
        assert!(first.all_read && !first.lines.iter().any(|l| l.contains("Example two")), "{:?}", first.lines);

        let text = fresh.lines.join("\n");
        assert!(text.contains("nic of vm") && text.contains("1 in use, 1 that nothing uses: loose"), "{text}");
        assert!(fresh.settled && !fresh.is_late && !without_age.settled && !without_age.is_late);
        let text = zone.lines.join("\n");
        assert!(text.contains("linked to the networks near") && text.contains("1 of 2: far"), "{text}");
        assert!(!without_setting.settled && with_setting.settled);
        assert!(!old.settled && old.is_late);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_long_list_names_every_resource_that_holds_the_asked_setting() {
        let graph = TestGraph::create("chat_holders", &["vm compute.vm", "store storage.account"], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb)").await;
        graph.run("INSERT INTO ontology_resource (id, object_type, properties) SELECT id || '-' || n, object_type, properties || jsonb_build_object('name', 'vm-' || n) \
                   FROM ontology_resource, generate_series(1, 150) n WHERE properties->>'type' = 'compute.vm'").await;
        graph.run("UPDATE ontology_resource SET properties = properties || '{\"minimumTlsVersion\": \"TLS1_0\"}' WHERE properties->>'type' = 'storage.account'").await;
        let asked = EvidenceLookup { source: "resource".into(), settings: vec![String::from("minimumTlsVersion")], ..EvidenceLookup::default() };
        let all = estate::resources(&graph.db, &asked).await;
        // The last one of the count is not in the list, and its subscription was read long ago.
        graph.run("INSERT INTO ontology_resource (id, object_type, properties) SELECT replace(id, 'scope-1', 'scope-2') || '-last', object_type, properties || '{\"name\": \"zz\"}' \
                   FROM ontology_resource WHERE properties->>'type' = 'compute.vm' LIMIT 1").await;
        graph.run("INSERT INTO state_kv VALUES ('inventory-observer:latest-status', jsonb_build_object('scopes_read_in_depth', jsonb_build_object( \
                   'scope-1', extract(epoch FROM now())::bigint * 1000, 'scope-2', (extract(epoch FROM now())::bigint - 3600) * 1000)))").await;
        let machines = EvidenceLookup { source: "resource".into(), types: vec![String::from("compute.vm")], ..EvidenceLookup::default() };
        let cut = estate::resources(&graph.db, &machines).await;
        graph.remove().await;
        assert!(!cut.resource_ids.iter().any(|id| id.starts_with("scope-2")) && cut.is_late && !cut.all_read);
        let text = all.lines.join("\n");
        assert!(text.contains("The 1 of them that hold such a setting, complete") && text.contains("minimumTlsVersion=TLS1_0"), "{text}");
        assert!(!text.contains("vm-7") && !all.settings_unheld && !all.settled, "{text}");
    }
}
