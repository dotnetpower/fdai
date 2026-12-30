// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a failure reaches, and how two resources are connected, over the recorded links.

use super::properties::setting_lines;
use super::*;
use std::collections::{BTreeMap, VecDeque};

/// A network path of a machine is: machine, interface, subnet, network. More steps add only noise.
const IMPACT_HOPS: usize = 4;
const PATH_HOPS: usize = 8;

/// One link read as "`user` stops working when `used` fails".
#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    user: String,
    used: String,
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

pub(super) async fn relations(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut result =
        LookupResult::new(lookup, format!("dependencies of {}", lookup.names.join(", ")));
    let found = estate::targets(db, lookup).await;
    if found.is_empty() {
        let near = estate::resources(db, &EvidenceLookup { source: String::from("resource"), ..lookup.clone() }).await;
        result.total = near.total.map(|_| 0);
        result.lines = near.lines;
        result.identifiers = near.identifiers;
        return result;
    }
    // A group or a subscription does not fail, so being in the same one connects nothing.
    let links_sql = "SELECT l.from_id, l.link_type, l.to_id, a.properties->>'type', b.properties->>'type' \
         FROM ontology_link l JOIN ontology_resource a ON a.id = l.from_id AND a.object_type = 'Resource' \
         JOIN ontology_resource b ON b.id = l.to_id AND b.object_type = 'Resource' \
         WHERE l.link_type IN ('contains', 'attached_to', 'depends_on', 'routes_to', 'emits_to', 'peered_with') \
         AND COALESCE(a.properties->>'type', '') NOT IN ('resource-group', 'subscription') \
         AND COALESCE(b.properties->>'type', '') NOT IN ('resource-group', 'subscription') LIMIT 50000";
    let newest = "SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource WHERE object_type = 'Resource'";
    let Ok(read) = db.query_many_readonly(&[links_sql, newest]).await else {
        return result.failed();
    };
    let mut kinds: BTreeMap<String, String> = BTreeMap::new();
    let mut links = Vec::new();
    for r in &read[0].rows {
        let (from, to) = (cell_str(r, 0), cell_str(r, 2));
        links.extend(dependencies(&from, &cell_str(r, 1), &to));
        kinds.insert(from, cell_str(r, 3));
        kinds.insert(to, cell_str(r, 4));
    }
    result.observed_at = read[1].rows.first().map(|r| cell_str(r, 0)).unwrap_or_default();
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
        let rows = reach(&links, &start, affected, IMPACT_HOPS);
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
    result.lines.push(String::from(
        "These are recorded configuration links. They show what can be affected, not that something was affected. Applications that call each other without a recorded link are missing here: say so.",
    ));
    for t in &found {
        result.identifier(&t.name);
        result.resource_ids.push(t.id.clone());
    }
    result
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
    fn a_path_is_the_chain_of_links_or_nothing() {
        let links = estate();
        assert_eq!(path(&links, "vm", "vnet").expect("path"), ["vm", "nic", "vnet/subnet", "vnet"]);
        assert_eq!(path(&links, "vm", "other-subnet"), None);
    }
}
