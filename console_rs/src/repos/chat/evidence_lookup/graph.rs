// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a failure reaches, and how two resources are connected, over the recorded links.

use super::properties::setting_lines;
use super::*;
use crate::repos::overview::state_reads::StateReads;
use std::collections::{BTreeMap, VecDeque};

/// A network path of a machine is: machine, interface, subnet, network. More steps add only noise.
const IMPACT_HOPS: usize = 4;
const NEIGHBOURS: usize = 30;
const PATH_HOPS: usize = 8;
pub(super) const RIGHT: &str = "authorization.role-assignment";

/// One link read as "`user` stops working when `used` fails".
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub(super) user: String,
    pub(super) used: String,
    kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reached {
    id: String,
    hop: usize,
    via: String,
    kind: String,
}

/// The recorded link as dependencies. A part needs the network or server that contains it, and both
/// sides of a peering need each other.
fn dependencies(from: &str, kind: &str, to: &str) -> Vec<Link> {
    let link = |user: &str, used: &str| Link { user: user.into(), used: used.into(), kind: kind.into() };
    match kind {
        "contains" => vec![link(to, from)],
        "peered_with" => vec![link(from, to), link(to, from)],
        _ => vec![link(from, to)],
    }
}

/// Everything reached from `start`, nearest first. `affected` walks to the users, otherwise to what
/// is used.
fn reach(links: &[Link], start: &[String], affected: bool, hops: usize) -> Vec<Reached> {
    let mut next: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for l in links {
        let (at, other) = if affected { (&l.used, &l.user) } else { (&l.user, &l.used) };
        next.entry(at).or_default().push((other, &l.kind));
    }
    let mut seen: BTreeSet<&str> = start.iter().map(String::as_str).collect();
    let mut queue: VecDeque<(&str, usize)> = start.iter().map(|s| (s.as_str(), 0)).collect();
    let mut out = Vec::new();
    while let Some((at, hop)) = queue.pop_front() {
        if hop == hops {
            continue;
        }
        for (other, kind) in next.get(at).into_iter().flatten() {
            if seen.insert(other) {
                out.push(Reached { id: (*other).into(), hop: hop + 1, via: at.into(), kind: (*kind).into() });
                queue.push_back((other, hop + 1));
            }
        }
    }
    out
}

/// The shortest chain of links between two resources, in either direction.
fn path(links: &[Link], from: &str, to: &str) -> Option<Vec<String>> {
    let both: Vec<Link> = links
        .iter()
        .flat_map(|l| [l.clone(), Link { user: l.used.clone(), used: l.user.clone(), kind: l.kind.clone() }])
        .collect();
    let reached = reach(&both, &[from.to_string()], false, PATH_HOPS);
    let mut chain = vec![to.to_string()];
    while chain.last().is_some_and(|x| x != from) {
        let at = chain.last()?;
        chain.push(reached.iter().find(|r| r.id == *at)?.via.clone());
    }
    chain.reverse();
    Some(chain)
}

/// More links than one answer works with.
pub(super) const MOST_LINKS: usize = 50_000;

/// Every recorded link between two resources, the type of each end, and whether really all fitted into `most`.
pub(super) async fn load_links(db: &DbHandle, most: usize) -> Option<(Vec<Link>, BTreeMap<String, String>, bool)> {
    // A group or a subscription does not fail, so being in the same one connects nothing.
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=a number
        "SELECT l.from_id, l.link_type, l.to_id, a.properties->>'type', b.properties->>'type' \
         FROM ontology_link l JOIN ontology_resource a ON a.id = l.from_id AND a.object_type = 'Resource' \
         JOIN ontology_resource b ON b.id = l.to_id AND b.object_type = 'Resource' \
         WHERE l.link_type IN ('contains', 'attached_to', 'depends_on', 'routes_to', 'emits_to', 'peered_with') \
         AND COALESCE(a.properties->>'type', '') NOT IN ('resource-group', 'subscription') \
         AND COALESCE(b.properties->>'type', '') NOT IN ('resource-group', 'subscription') LIMIT {}",
        most + 1
    );
    let read = db.query_single_readonly(&sql).await.ok()?;
    let mut kinds: BTreeMap<String, String> = BTreeMap::new();
    let mut links = Vec::new();
    for r in read.rows.iter().take(most) {
        let (from, to) = (cell_str(r, 0), cell_str(r, 2));
        links.extend(dependencies(&from, &cell_str(r, 1), &to));
        kinds.insert(from, cell_str(r, 3));
        kinds.insert(to, cell_str(r, 4));
    }
    Some((links, kinds, read.rows.len() <= most))
}

pub(super) async fn relations(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut result =
        LookupResult::new(lookup, format!("dependencies of {}", lookup.names.join(", ")));
    if lookup.names.is_empty() && !lookup.types.is_empty() {
        // Without a name there is no start of a chain. Each resource of the type says what uses it.
        let all = estate::resources(db, &EvidenceLookup { source: String::from("resource"), ..lookup.clone() }).await;
        // A list that is cut, or types for which no use is worked out, leave something open.
        let settled = all.total.is_some_and(|total| total > 0) && all.all_read && all.links_hold && all.is_complete() && usage::covers(&lookup.types);
        return LookupResult { source: lookup.source.clone(), what: format!("what uses each resource of type {}", lookup.types.join(", ")), settled, ..all };
    }
    let found = estate::targets(db, lookup).await;
    if found.is_empty() {
        let near = estate::resources(db, &EvidenceLookup { source: String::from("resource"), ..lookup.clone() }).await;
        result.total = near.total.map(|_| 0);
        result.lines = near.lines;
        result.identifiers = near.identifiers;
        return result;
    }
    let newest = "SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource WHERE object_type = 'Resource'";
    let (Ok(read), Some((links, kinds, all_fitted))) = tokio::join!(db.query_single_readonly(newest), load_links(db, MOST_LINKS)) else {
        return result.failed();
    };
    result.observed_at = read.rows.first().map(|r| cell_str(r, 0)).unwrap_or_default();
    let kind_of = |id: &str| kinds.get(id).map_or("", String::as_str);
    let name = |result: &mut LookupResult, id: &str| {
        result.identifier(id.rsplit('/').next().unwrap_or(id));
        result.identifier(kind_of(id));
        format!("{} [{}]", short_target(id), kind_of(id))
    };

    let ends = path_ends(db, lookup, &found).await;
    if !ends.is_empty() {
        result.what = format!("recorded path between {}", lookup.names.join(", "));
        let mut guards: BTreeSet<String> = BTreeSet::new();
        let mut paths = 0;
        for (from, to) in &ends {
            let line = match path(&links, &from.id, &to.id) {
                Some(chain) => {
                    paths += 1;
                    for id in &chain {
                        guards.extend(
                            reach(&links, std::slice::from_ref(id), false, 1)
                                .into_iter()
                                .chain(reach(&links, std::slice::from_ref(id), true, 1))
                                .filter(|r| kind_of(&r.id) == "network.nsg")
                                .map(|r| r.id),
                        );
                    }
                    for (i, pair) in chain.windows(2).enumerate() {
                        result.links.push(GraphEdgeInput {
                            root_id: from.id.clone(),
                            from_id: pair[0].clone(),
                            to_id: pair[1].clone(),
                            link_type: String::from("connected_to"),
                            direction: String::from("outbound"),
                            hop_depth: i + 1,
                        });
                    }
                    chain.iter().map(|id| name(&mut result, id)).collect::<Vec<_>>().join(" -> ")
                }
                None => format!(
                    "no recorded link connects {} with {}",
                    name(&mut result, &from.id),
                    name(&mut result, &to.id)
                ),
            };
            result.lines.push(format!("- {line}"));
        }
        result.total = Some(paths);
        result.listed = usize::try_from(paths).unwrap_or(0);
        for t in ends.iter().flat_map(|(a, b)| [a, b]) {
            let around: Vec<String> = reach(&links, std::slice::from_ref(&t.id), false, 3)
                .into_iter()
                .chain(reach(&links, std::slice::from_ref(&t.id), true, 1))
                .filter(|r| kind_of(&r.id).starts_with("network."))
                .map(|r| r.id)
                .collect();
            let line = format!(
                "Network of {}: {}",
                short_target(&t.id),
                if around.is_empty() {
                    String::from("no network link is recorded")
                } else {
                    around.iter().map(|id| name(&mut result, id)).collect::<Vec<_>>().join(", ")
                }
            );
            if !result.lines.contains(&line) {
                result.lines.push(line);
            }
        }
        if !guards.is_empty() {
            let sql = format!(
                // fdai-ignore: fdai.rust.sql-format-string reason=the ids come from the inventory and are quoted
                "SELECT id, properties::text FROM ontology_resource WHERE id IN ({}) ORDER BY 1 LIMIT 4",
                guards.iter().map(|x| pg_quote_literal(x)).collect::<Vec<_>>().join(", ")
            );
            for row in db.query_single_readonly(&sql).await.map(|r| r.rows).unwrap_or_default() {
                let settings: Value = serde_json::from_str(&cell_str(&row, 1)).unwrap_or(Value::Null);
                result.lines.push(format!("Rules of {} on this path:", short_target(&cell_str(&row, 0))));
                result.lines.extend(setting_lines(&settings));
            }
        }
        result.lines.push(String::from(
            "This is the recorded configuration. No connection test was run, so say that a test (for example Azure Network Watcher connection troubleshoot) must confirm that traffic really passes.",
        ));
        return result;
    }

    if found.len() > 1 {
        result.lines.push(format!(
            "The name stands for {} resources: {}. The links below say which one they belong to.",
            found.len(),
            found.iter().map(|t| short_target(&t.id)).collect::<Vec<_>>().join("; ")
        ));
    }
    let start: Vec<String> = found.iter().map(|t| t.id.clone()).collect();
    for (affected, title) in [
        (true, "A failure of it can affect (steps away, and through what)"),
        (false, "It needs these (their failure can affect it)"),
    ] {
        // A role assignment is a right of an identity or on a resource. It uses nothing.
        let (rights, rows): (Vec<Reached>, Vec<Reached>) = reach(&links, &start, affected, IMPACT_HOPS).into_iter().partition(|r| kind_of(&r.id) == RIGHT);
        if affected && !rights.is_empty() {
            result.lines.push(format!("Role assignments that are linked to it: {}. They are rights, not resources that use it: never count or list them as users of it.", rights.len()));
        }
        if affected && rows.is_empty() && found.iter().all(|t| kind_of(&t.id) == "managed-identity") {
            result.lines.push(String::from("No observed resource uses this identity. Say so first."));
        }
        let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
        for r in &rows {
            *by_kind.entry(kind_of(&r.id)).or_default() += 1;
        }
        result.lines.push(format!(
            "{title}: {}{}",
            rows.len(),
            if rows.is_empty() { String::new() } else {
                format!(" ({})", by_kind.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "))
            }
        ));
        let direct: Vec<String> = rows.iter().filter(|r| r.hop == 1).map(|r| short_target(&r.id)).collect();
        if rows.len() > direct.len() && !direct.is_empty() {
            result.lines.push(format!(
                "Connected directly, so name these in the answer: {}{}",
                direct.iter().take(12).cloned().collect::<Vec<_>>().join(", "),
                match direct.len().saturating_sub(12) { 0 => String::new(), n => format!(" and {n} more") }
            ));
        }
        for r in rows.iter().filter(|r| r.hop <= 3) {
            let (from_id, to_id) = if affected { (r.id.clone(), r.via.clone()) } else { (r.via.clone(), r.id.clone()) };
            result.links.push(GraphEdgeInput {
                root_id: start[0].clone(),
                from_id,
                to_id,
                link_type: r.kind.clone(),
                direction: String::from(if affected { "inbound" } else { "outbound" }),
                hop_depth: r.hop,
            });
        }
        for r in rows.iter().take(60) {
            let line = format!(
                "  - {} | step {} | {} {}",
                name(&mut result, &r.id),
                r.hop,
                r.kind,
                short_target(&r.via)
            );
            result.lines.push(line);
        }
        result.total = Some(result.total.unwrap_or(0) + i64::try_from(rows.len()).unwrap_or(0));
        result.listed += rows.len().min(60);
    }
    for (place, beside) in neighbours(&links, &start, &|id: &str| kind_of(id).to_string()) {
        let listed: Vec<String> = beside.iter().take(NEIGHBOURS).map(|id| name(&mut result, id)).collect();
        result.lines.push(format!(
            "{} {}: {}{}{}",
            if kind_of(&place) == "network.subnet" { "Others in the same subnet" } else { "Others in the same network, in another subnet of" },
            short_target(&place), beside.len(),
            if listed.is_empty() { String::new() } else { format!(": {}", listed.join(", ")) },
            match beside.len() - listed.len() { 0 => String::new(), n => format!(" and {n} more") }
        ));
    }
    result.lines.push(String::from(
        "These are recorded configuration links. They show what can be affected, not that something was affected. Applications that call each other without a recorded link are missing here: say so.",
    ));
    for t in &found {
        result.identifier(&t.name);
        result.resource_ids.push(t.id.clone());
    }
    let kinds_found: Vec<(String, String)> = found.iter().map(|t| (t.id.clone(), kind_of(&t.id).to_string())).collect();
    let of_found = format!("r.id IN ({})", found.iter().map(|t| pg_quote_literal(&t.id)).collect::<Vec<_>>().join(", "));
    if let Some(usage) = usage::of(db, &of_found, &kinds_found, true).await {
        result.lines.extend(found.iter().filter_map(|t| Some(format!("{}: {}", short_target(&t.id), usage.of.get(&t.id)?))));
        result.lines.extend(usage.lines);
    }
    if !all_fitted {
        result.lines.push(format!("Only {MOST_LINKS} links were read and there are more. A connection that is not listed here is not proven to be missing."));
    }
    let scopes: Vec<String> = found.iter().filter_map(|t| t.id.split('/').next().map(String::from)).collect();
    estate::mark_age(db, &mut result, false, &scopes, &[]).await;
    let reads = StateReads::load(db).await;
    result.is_late |= found.iter().any(|t| reads.is_late(&t.id));
    if let Some(checked) = found.iter().filter_map(|t| reads.checked_at(&t.id)).min() {
        result.observed_at = checked.to_string();
    }
    result
}

/// What stands beside the asked resource in its subnet and in the other subnets of the same network, without
/// its own parts. Peered networks are others.
fn neighbours(links: &[Link], start: &[String], kind_of: &dyn Fn(&str) -> String) -> Vec<(String, Vec<String>)> {
    let inside: Vec<Link> = links.iter().filter(|l| l.kind != "peered_with").cloned().collect();
    let mut own: BTreeSet<String> = start.iter().cloned().collect();
    own.extend(reach(&inside, start, true, IMPACT_HOPS).into_iter().map(|r| r.id));
    let used = reach(&inside, start, false, 3);
    own.extend(used.iter().map(|r| r.id.clone()));
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for place in ["network.subnet", "network.vnet"] {
        for at in used.iter().filter(|r| kind_of(&r.id) == place) {
            let beside: Vec<String> = reach(&inside, std::slice::from_ref(&at.id), true, IMPACT_HOPS)
                .into_iter()
                .map(|r| r.id)
                .filter(|id| !own.contains(id) && !matches!(kind_of(id).as_str(), "network.interface" | "network.subnet" | "network.private-dns-zone-link" | RIGHT))
                .filter(|id| !out.iter().any(|(_, known)| known.contains(id)))
                .collect();
            out.push((at.id.clone(), beside));
        }
    }
    out
}

/// The pairs to connect: two names, or one name and every resource of the asked types.
async fn path_ends(db: &DbHandle, lookup: &EvidenceLookup, found: &[Target]) -> Vec<(Target, Target)> {
    let of = |name: &str| -> Vec<Target> {
        found
            .iter()
            .filter(|t| t.name.eq_ignore_ascii_case(name) || t.id.rsplit('/').next().is_some_and(|x| x.eq_ignore_ascii_case(name)))
            .cloned()
            .collect()
    };
    let (Some(first), rest) = (lookup.names.first().map(|n| of(n)), lookup.names.get(1)) else {
        return Vec::new();
    };
    let others = match rest {
        Some(second) => of(second),
        None if lookup.types.is_empty() => return Vec::new(),
        None => {
            let sql = format!(
                // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
                "SELECT id, COALESCE(NULLIF(properties->>'name', ''), id) FROM ontology_resource \
                 WHERE object_type = 'Resource' AND lower(properties->>'type') IN ({}) ORDER BY 1 LIMIT 12",
                sql_list(&lookup.types)
            );
            db.query_single_readonly(&sql)
                .await
                .map(|r| r.rows.iter().map(|row| Target { id: cell_str(row, 0), name: cell_str(row, 1) }).collect())
                .unwrap_or_default()
        }
    };
    first
        .iter()
        .flat_map(|a| others.iter().filter(|b| b.id != a.id).map(|b| (a.clone(), b.clone())))
        .take(12)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estate() -> Vec<Link> {
        [
            ("vnet", "contains", "vnet/subnet"),
            ("nic", "attached_to", "vnet/subnet"),
            ("nic", "attached_to", "vm"),
            ("vm", "attached_to", "nic"),
            ("vm", "attached_to", "disk"),
            ("other-nic", "attached_to", "other-subnet"),
        ]
        .iter()
        .flat_map(|(a, k, b)| dependencies(a, k, b))
        .collect()
    }

    #[test]
    fn a_failed_network_reaches_the_machines_in_it() {
        let hit = reach(&estate(), &[String::from("vnet")], true, IMPACT_HOPS);
        let ids: Vec<(&str, usize)> = hit.iter().map(|r| (r.id.as_str(), r.hop)).collect();
        assert_eq!(ids, [("vnet/subnet", 1), ("nic", 2), ("vm", 3)]);
    }

    #[test]
    fn a_failed_disk_does_not_reach_the_network() {
        let hit = reach(&estate(), &[String::from("disk")], true, IMPACT_HOPS);
        assert!(hit.iter().any(|r| r.id == "vm"));
        assert!(!hit.iter().any(|r| r.id.starts_with("vnet")));
    }

    #[test]
    fn neighbours_share_the_subnet_or_the_network_and_are_no_part_of_the_resource() {
        let mut links = estate();
        for (a, k, b) in [("vm-2", "attached_to", "nic-2"), ("nic-2", "attached_to", "vnet/subnet"), ("vnet", "contains", "vnet/second"), ("endpoint", "attached_to", "vnet/second"), ("vnet", "peered_with", "vnet-far"), ("vnet-far", "contains", "vnet-far/subnet"), ("vm-far", "attached_to", "vnet-far/subnet")] {
            links.extend(dependencies(a, k, b));
        }
        let kind = |id: &str| String::from(match id {
            "vnet" | "vnet-far" => "network.vnet",
            id if id.contains('/') => "network.subnet",
            id if id.contains("nic") => "network.interface",
            _ => "compute.vm",
        });
        let of = |list: &[&str]| list.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert_eq!(neighbours(&links, &of(&["vm"]), &kind), [(String::from("vnet/subnet"), of(&["vm-2"])), (String::from("vnet"), of(&["endpoint"]))]);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn rights_are_no_users_and_neighbours_are_named() {
        let graph = crate::repos::test_graph::TestGraph::create(
            "chat_neighbours",
            &["id-a managed-identity", "id-b managed-identity", "right-a authorization.role-assignment", "app compute.container-app", "vm-a compute.vm", "nic-a network.interface", "vm-b compute.vm", "nic-b network.interface", "snet network.subnet", "vnet network.vnet"],
            &["right-a attached_to id-a", "app depends_on id-b", "vm-a attached_to nic-a", "nic-a attached_to snet", "vm-b attached_to nic-b", "nic-b attached_to snet", "vnet contains snet"],
        )
        .await;
        let of = |name: &str| EvidenceLookup { source: String::from("relation"), names: vec![name.to_string()], ..EvidenceLookup::default() };
        let unused = relations(&graph.db, &of("id-a")).await.lines.join("\n");
        assert!(unused.contains("No observed resource uses this identity") && unused.contains("Role assignments that are linked to it: 1") && !unused.contains("- right-a"), "{unused}");
        let used = relations(&graph.db, &of("id-b")).await.lines.join("\n");
        assert!(used.contains("can affect (steps away, and through what): 1") && !used.contains("No observed resource"), "{used}");
        let machine = relations(&graph.db, &of("vm-a")).await.lines.join("\n");
        assert!(machine.contains("Others in the same subnet") && machine.contains("vm-b [compute.vm]"), "{machine}");
    }

    #[test]
    fn a_path_is_the_chain_of_links_or_nothing() {
        let links = estate();
        assert_eq!(path(&links, "vm", "vnet").expect("path"), ["vm", "nic", "vnet/subnet", "vnet"]);
        assert_eq!(path(&links, "vm", "other-subnet"), None);
    }
}
