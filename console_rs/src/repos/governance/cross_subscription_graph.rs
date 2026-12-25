//! Deterministic multi-subscription federated attack graph, cross-subscription
//! choke-point synthesis, and per-subscription freshness blindspot detector.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

pub const STALE_SUBSCRIPTION_THRESHOLD_SECS: u64 = 1_800;
const MAX_CROSS_SUB_PATHS: usize = 64;
const MAX_CROSS_SUB_LINKS: usize = 128;
const MAX_CROSS_SUB_CHOKE_POINTS: usize = 16;
const MAX_CROSS_SUB_ALERTS: usize = 32;
const MAX_ATTACK_PATH_HOPS: usize = 4;

#[derive(Clone, Debug)]
pub struct CrossSubNodeMeta {
    pub id: String,
    pub name: String,
    pub resource_type: String,
    pub subscription_id: String,
    pub is_entry: bool,
    pub is_crown_jewel: bool,
}

#[derive(Clone, Debug)]
pub struct CrossSubEdge {
    pub from_id: String,
    pub to_id: String,
    pub link_type: String,
}

#[derive(Clone, Debug)]
pub struct ObservedSubFreshness {
    pub subscription_id: String,
    pub subscription_name: Option<String>,
    pub resource_count: usize,
    pub freshness_seconds: u64,
}

/// The lists hold the shortest paths and first links up to their display limits. The totals and
/// the choke points count everything found.
#[derive(Clone, Debug, Default)]
pub struct CrossSubGraphReport {
    pub total_links: usize,
    pub total_paths: usize,
    pub cross_subscription_links: Vec<Value>,
    pub cross_subscription_paths: Vec<Value>,
    pub cross_subscription_choke_points: Vec<Value>,
    pub alerts: Vec<Value>,
}

#[derive(Clone, Debug, Default)]
pub struct FreshnessBlindspotReport {
    pub subscription_freshness: Vec<Value>,
    pub stale_count: usize,
    pub missing_count: usize,
    pub alerts: Vec<Value>,
}

#[must_use]
pub fn classify_cross_sub_node_roles(res_type: &str, name: &str) -> (bool, bool) {
    let low = format!("{res_type} {name}").to_ascii_lowercase();
    const ENTRY_TOKENS: &[&str] = &[
        "publicip",
        "public-ip",
        "applicationgateway",
        "application-gateway",
        "loadbalancer",
        "load-balancer",
        "frontdoor",
        "api-gateway",
        "apimanagement",
        "bastion",
        "ingress",
    ];
    const CROWN_TOKENS: &[&str] = &[
        "keyvault",
        "key-vault",
        "secret",
        "postgres",
        "sql",
        "cosmos",
        "mysql",
        "database",
        "storage",
        "blob",
        "object-storage",
        "openai",
        "cognitive",
        "containerregistry",
    ];
    let is_entry = ENTRY_TOKENS.iter().any(|t| low.contains(t));
    let is_crown = CROWN_TOKENS.iter().any(|t| low.contains(t));
    (is_entry, is_crown)
}

fn is_high_risk_boundary(from_type: &str, to_type: &str, link_type: &str) -> bool {
    let combined = format!("{from_type} {to_type} {link_type}").to_ascii_lowercase();
    const HIGH_RISK_TOKENS: &[&str] = &[
        "keyvault",
        "key-vault",
        "storage",
        "postgres",
        "sql",
        "cosmos",
        "identity",
        "rbac",
        "role",
        "peering",
        "private",
        "kubernetes",
        "openai",
    ];
    HIGH_RISK_TOKENS.iter().any(|t| combined.contains(t))
}

/// Shared monitoring and name resolution services. Many unrelated resources refer to the same
/// one, but reaching it does not lead on to them.
fn is_shared_sink(resource_type: &str) -> bool {
    const SINK_TOKENS: &[&str] = &[
        "log-workspace",
        "metrics-workspace",
        "application-insights",
        "data-collection",
        "action-group",
        "dns-zone",
        "operationalinsights",
        "microsoft.insights",
        "privatednszones",
    ];
    let low = resource_type.to_ascii_lowercase();
    SINK_TOKENS.iter().any(|t| low.contains(t))
}

/// Whether the node only groups resources. Rights on a group reach its members, but a member
/// gives no access to the group.
fn is_scope(resource_type: &str) -> bool {
    let low = resource_type.to_ascii_lowercase();
    matches!(low.as_str(), "resource-group" | "subscription")
        || low.ends_with("/resourcegroups")
        || low.ends_with("/subscriptions")
}

/// Links as an attacker can follow them, by position in `nodes`.
struct AttackGraph<'a> {
    nodes: Vec<&'a CrossSubNodeMeta>,
    next: Vec<Vec<(usize, &'a str)>>,
    previous: Vec<Vec<usize>>,
}

impl AttackGraph<'_> {
    /// Hops from each node to the nearest of `targets`, up to the path length limit.
    fn hops_to(&self, targets: impl Iterator<Item = usize>) -> Vec<Option<usize>> {
        let mut hops = vec![None; self.nodes.len()];
        let mut queue = VecDeque::new();
        for target in targets {
            if hops[target].is_none() {
                hops[target] = Some(0);
                queue.push_back((target, 0));
            }
        }
        while let Some((node, distance)) = queue.pop_front() {
            if distance == MAX_ATTACK_PATH_HOPS {
                break;
            }
            for &from in &self.previous[node] {
                if hops[from].is_none() {
                    hops[from] = Some(distance + 1);
                    queue.push_back((from, distance + 1));
                }
            }
        }
        hops
    }
}

fn alert_text(title_en: String, title_ko: String, body_en: String, body_ko: String) -> Value {
    json!({
        "title": title_en,
        "title_en": title_en,
        "title_ko": title_ko,
        "body_en": body_en,
        "body_ko": body_ko,
    })
}

fn cross_sub_alert(rule_id: &str, severity: &str, from: &CrossSubNodeMeta, to: &CrossSubNodeMeta, text: Value) -> Value {
    let mut alert = text;
    alert["rule_id"] = json!(rule_id);
    alert["severity"] = json!(severity);
    alert["from_subscription"] = json!(from.subscription_id);
    alert["to_subscription"] = json!(to.subscription_id);
    alert["from_id"] = json!(from.id);
    alert["to_id"] = json!(to.id);
    json!({
        "subscription_id": from.subscription_id,
        "cross_subscription": true,
        "target_subscription_id": to.subscription_id,
        "alert": alert
    })
}

#[must_use]
pub fn evaluate_cross_subscription_attack_graph(
    nodes: &HashMap<String, CrossSubNodeMeta>,
    edges: &[CrossSubEdge],
    sub_display_names: &HashMap<String, String>,
) -> CrossSubGraphReport {
    let mut report = CrossSubGraphReport::default();
    let name_of = |sub: &str| sub_display_names.get(sub).cloned();
    let label_of = |sub: &str| name_of(sub).unwrap_or_else(|| sub.to_string());

    let mut ordered: Vec<&CrossSubNodeMeta> = nodes.values().collect();
    ordered.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let position: HashMap<&str, usize> =
        ordered.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let mut graph = AttackGraph {
        next: vec![Vec::new(); ordered.len()],
        previous: vec![Vec::new(); ordered.len()],
        nodes: ordered,
    };
    let mut bridges: BTreeSet<usize> = BTreeSet::new();
    let mut link_alerts = Vec::new();

    for e in edges {
        let (Some(&from), Some(&to)) =
            (position.get(e.from_id.as_str()), position.get(e.to_id.as_str()))
        else {
            continue;
        };
        if from == to {
            continue;
        }
        let (src, dst) = (graph.nodes[from], graph.nodes[to]);
        let crosses = src.subscription_id != dst.subscription_id;
        let passable = !is_shared_sink(&src.resource_type) && !is_shared_sink(&dst.resource_type);
        if passable {
            let link_type = e.link_type.as_str();
            graph.next[from].push((to, link_type));
            graph.previous[to].push(from);
            if !(link_type == "contains" && is_scope(&src.resource_type)) {
                graph.next[to].push((from, link_type));
                graph.previous[from].push(to);
            }
            if crosses {
                bridges.extend([from, to]);
            }
        }
        if !crosses {
            continue;
        }

        report.total_links += 1;
        let high_risk = is_high_risk_boundary(&src.resource_type, &dst.resource_type, &e.link_type);
        if report.cross_subscription_links.len() < MAX_CROSS_SUB_LINKS {
            report.cross_subscription_links.push(json!({
                "from_id": src.id,
                "from_name": src.name,
                "from_type": src.resource_type,
                "from_subscription": src.subscription_id,
                "from_subscription_name": name_of(&src.subscription_id),
                "to_id": dst.id,
                "to_name": dst.name,
                "to_type": dst.resource_type,
                "to_subscription": dst.subscription_id,
                "to_subscription_name": name_of(&dst.subscription_id),
                "link_type": e.link_type,
                "high_risk": high_risk
            }));
        }
        if high_risk && link_alerts.len() < MAX_CROSS_SUB_ALERTS {
            let (from_sub, to_sub) = (label_of(&src.subscription_id), label_of(&dst.subscription_id));
            link_alerts.push(cross_sub_alert(
                "cross-subscription.lateral-boundary",
                "high",
                src,
                dst,
                alert_text(
                    format!("Cross-subscription link ({}): {} -> {}", e.link_type, src.name, dst.name),
                    format!("구독 간 연결({}): {} -> {}", e.link_type, src.name, dst.name),
                    format!("`{}` in {from_sub} is linked to `{}` in {to_sub}.", src.name, dst.name),
                    format!("{from_sub} 구독의 `{}`에서 {to_sub} 구독의 `{}`(으)로 연결되어 있습니다.", src.name, dst.name),
                ),
            ));
        }
    }

    // Multi-hop search from entry/exposed nodes (or, without any, from both ends of the links
    // between subscriptions) to crown jewels in a DIFFERENT subscription. Each pair is reported
    // once, with its shortest path.
    let mut entries: Vec<usize> =
        (0..graph.nodes.len()).filter(|&i| graph.nodes[i].is_entry).collect();
    if entries.is_empty() {
        entries = bridges.iter().copied().collect();
    }
    let to_jewel = graph.hops_to((0..graph.nodes.len()).filter(|&i| graph.nodes[i].is_crown_jewel));
    let to_bridge = graph.hops_to(bridges.iter().copied());
    // Whether a node at this distance from the start can still end in another subscription.
    let promising = |node: usize, distance: usize, start: usize| {
        let same_sub = graph.nodes[node].subscription_id == graph.nodes[start].subscription_id;
        to_jewel[node].is_some_and(|hops| distance + hops <= MAX_ATTACK_PATH_HOPS)
            && (!same_sub
                || to_bridge[node].is_some_and(|hops| distance + hops < MAX_ATTACK_PATH_HOPS))
    };

    let mut paths: Vec<Vec<(usize, &str)>> = Vec::new();
    let mut choke_counts: BTreeMap<usize, (usize, usize, BTreeSet<&str>)> = BTreeMap::new();
    // The start that last reached a node, and the node and link it was reached from.
    let mut reached: Vec<Option<(usize, usize, &str)>> = vec![None; graph.nodes.len()];
    for start in entries {
        if !promising(start, 0, start) {
            continue;
        }
        let start_sub = graph.nodes[start].subscription_id.as_str();
        reached[start] = Some((start, start, ""));
        let mut queue = VecDeque::from([(start, 0)]);
        while let Some((node, distance)) = queue.pop_front() {
            for &(next, link_type) in &graph.next[node] {
                if reached[next].is_some_and(|(by, ..)| by == start)
                    || !promising(next, distance + 1, start)
                {
                    continue;
                }
                reached[next] = Some((start, node, link_type));
                let found = graph.nodes[next];
                if !found.is_crown_jewel || found.subscription_id == start_sub {
                    queue.push_back((next, distance + 1));
                    continue;
                }
                let mut path = vec![(next, link_type)];
                let mut at = node;
                while let Some((_, from, link)) = reached[at] {
                    path.push((at, link));
                    if at == start {
                        break;
                    }
                    at = from;
                }
                path.reverse();
                for pair in path.windows(2) {
                    let (a, b) = (graph.nodes[pair[0].0], graph.nodes[pair[1].0]);
                    if a.subscription_id != b.subscription_id {
                        for end in [pair[0].0, pair[1].0] {
                            let count = choke_counts.entry(end).or_default();
                            count.0 += 1;
                            count.1 += usize::from(graph.nodes[start].is_entry);
                            count.2.extend([a.subscription_id.as_str(), b.subscription_id.as_str()]);
                        }
                    }
                }
                report.total_paths += 1;
                paths.push(path);
            }
        }
        // Keep the shortest paths; the sort is stable, so equal ones stay in search order.
        if paths.len() > MAX_CROSS_SUB_PATHS {
            paths.sort_by_key(Vec::len);
            paths.truncate(MAX_CROSS_SUB_PATHS);
        }
    }
    paths.sort_by_key(Vec::len);

    for path in &paths {
        let (Some(&(first, _)), Some(&(last, _))) = (path.first(), path.last()) else {
            continue;
        };
        let (start, target) = (graph.nodes[first], graph.nodes[last]);
        let severity = if start.is_entry { "critical" } else { "high" };
        let hops = path.len() - 1;
        let subs_traversed: BTreeSet<&str> =
            path.iter().map(|&(i, _)| graph.nodes[i].subscription_id.as_str()).collect();
        let hop_nodes: Vec<Value> = path
            .iter()
            .map(|&(i, _)| {
                let n = graph.nodes[i];
                json!({
                    "id": n.id,
                    "name": n.name,
                    "type": n.resource_type,
                    "subscription_id": n.subscription_id,
                    "subscription_name": name_of(&n.subscription_id)
                })
            })
            .collect();
        let via_links: Vec<&str> = path[1..].iter().map(|&(_, link)| link).collect();
        report.cross_subscription_paths.push(json!({
            "severity": severity,
            "hop_count": hops,
            "source_subscription": start.subscription_id,
            "source_subscription_name": name_of(&start.subscription_id),
            "target_subscription": target.subscription_id,
            "target_subscription_name": name_of(&target.subscription_id),
            "subscriptions_count": subs_traversed.len(),
            "source_name": start.name,
            "target_name": target.name,
            "via_links": via_links,
            "nodes": hop_nodes
        }));
        if report.alerts.len() < MAX_CROSS_SUB_ALERTS {
            let route = path.iter().map(|&(i, _)| graph.nodes[i].name.as_str()).collect::<Vec<_>>().join(" -> ");
            let (from_sub, to_sub) = (label_of(&start.subscription_id), label_of(&target.subscription_id));
            report.alerts.push(cross_sub_alert(
                "cross-subscription.attack-path",
                severity,
                start,
                target,
                alert_text(
                    format!("Cross-subscription {hops}-hop path: {} -> {}", start.name, target.name),
                    format!("구독 간 {hops}단계 공격 경로: {} -> {}", start.name, target.name),
                    format!("From {from_sub} to {to_sub}: {route}"),
                    format!("{from_sub} 구독에서 {to_sub} 구독까지: {route}"),
                ),
            ));
        }
    }
    // Links alone say less than a path, so they only fill the places that are left.
    link_alerts.truncate(MAX_CROSS_SUB_ALERTS - report.alerts.len());
    report.alerts.extend(link_alerts);

    let mut ranked_chokes: Vec<_> = choke_counts.into_iter().collect();
    ranked_chokes.sort_by_key(|(node, (total, critical, _))| {
        (std::cmp::Reverse((*critical, *total)), *node)
    });
    for (node, (total, critical, subs)) in ranked_chokes.into_iter().take(MAX_CROSS_SUB_CHOKE_POINTS) {
        report.cross_subscription_choke_points.push(json!({
            "node_id": graph.nodes[node].id,
            "resource_name": graph.nodes[node].name,
            "paths_severed": total,
            "critical_paths_severed": critical,
            "subscriptions_bridged": subs,
            "recommended_action_type": "network.cross-subscription-boundary.harden",
            "requires_hil_approval": true
        }));
    }

    report
}

#[must_use]
pub fn parse_saved_scope_sub_uuids(raw: &str) -> Vec<String> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(|v| !v.get("disconnected").and_then(Value::as_bool).unwrap_or(false))
        .and_then(|v| v.get("scopes").and_then(Value::as_array).cloned())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    e.get("subscriptionId")
                        .or_else(|| e.get("subscription_id"))
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                })
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn evaluate_subscription_freshness_blindspots(
    configured_sub_uuids: &[String],
    observed: &[ObservedSubFreshness],
    stale_threshold_secs: u64,
) -> FreshnessBlindspotReport {
    let mut out = FreshnessBlindspotReport::default();
    let any_fresh = observed
        .iter()
        .any(|o| o.resource_count > 0 && o.freshness_seconds <= stale_threshold_secs);

    let mut by_scope: HashMap<String, &ObservedSubFreshness> = HashMap::new();
    for obs in observed {
        by_scope.insert(obs.subscription_id.to_ascii_lowercase(), obs);
    }

    let mut seen_scopes: BTreeSet<String> = BTreeSet::new();
    for raw_sub in configured_sub_uuids {
        let trimmed = raw_sub.trim();
        if trimmed.is_empty() {
            continue;
        }
        let scope_id = crate::repos::overview::subscription_scope_hash(trimmed);
        if !seen_scopes.insert(scope_id.clone()) {
            continue;
        }
        if let Some(obs) = by_scope
            .get(&scope_id)
            .or_else(|| by_scope.get(&trimmed.to_ascii_lowercase()))
        {
            let is_stale = obs.freshness_seconds > stale_threshold_secs;
            let status = if obs.resource_count == 0 {
                out.missing_count += 1;
                "missing_from_inventory"
            } else if is_stale {
                out.stale_count += 1;
                "stale"
            } else {
                "fresh"
            };
            out.subscription_freshness.push(json!({
                "subscription_id": trimmed,
                "scope_id": scope_id,
                "subscription_name": obs.subscription_name,
                "configured": true,
                "resource_count": obs.resource_count,
                "freshness_seconds": obs.freshness_seconds,
                "status": status
            }));
            if is_stale && any_fresh {
                out.alerts.push(json!({
                    "subscription_id": trimmed,
                    "scope_id": scope_id,
                    "cross_subscription": false,
                    "alert": {
                        "rule_id": "multi-subscription.stale-subscription-blindspot",
                        "severity": "high",
                        "title": format!(
                            "Subscription freshness drift ({}s stale): {}",
                            obs.freshness_seconds,
                            obs.subscription_name.as_deref().unwrap_or(trimmed)
                        ),
                        "title_ko": format!(
                            "구독 수집 지연({}분): {}",
                            obs.freshness_seconds / 60,
                            obs.subscription_name.as_deref().unwrap_or(trimmed)
                        ),
                        "freshness_seconds": obs.freshness_seconds,
                        "threshold_seconds": stale_threshold_secs
                    }
                }));
            }
        } else {
            out.missing_count += 1;
            out.subscription_freshness.push(json!({
                "subscription_id": trimmed,
                "scope_id": scope_id,
                "subscription_name": Value::Null,
                "configured": true,
                "resource_count": 0,
                "freshness_seconds": Value::Null,
                "status": "missing_from_inventory"
            }));
            out.alerts.push(json!({
                "subscription_id": trimmed,
                "scope_id": scope_id,
                "cross_subscription": false,
                "alert": {
                    "rule_id": "multi-subscription.missing-from-inventory",
                    "severity": "high",
                    "title": format!("Configured subscription has 0 observed resources: {trimmed}"),
                    "title_ko": format!("설정한 구독에서 수집된 리소스가 없음: {trimmed}")
                }
            }));
        }
    }

    for obs in observed {
        let key = obs.subscription_id.to_ascii_lowercase();
        if !seen_scopes.insert(key.clone()) {
            continue;
        }
        let is_stale = obs.freshness_seconds > stale_threshold_secs;
        let status = if is_stale {
            out.stale_count += 1;
            "stale"
        } else {
            "fresh"
        };
        out.subscription_freshness.push(json!({
            "subscription_id": obs.subscription_id,
            "scope_id": obs.subscription_id,
            "subscription_name": obs.subscription_name,
            "configured": false,
            "resource_count": obs.resource_count,
            "freshness_seconds": obs.freshness_seconds,
            "status": status
        }));
        if is_stale && any_fresh {
            out.alerts.push(json!({
                "subscription_id": obs.subscription_id,
                "scope_id": obs.subscription_id,
                "cross_subscription": false,
                "alert": {
                    "rule_id": "multi-subscription.stale-subscription-blindspot",
                    "severity": "medium",
                    "title": format!(
                        "Observed subscription freshness drift ({}s stale): {}",
                        obs.freshness_seconds,
                        obs.subscription_name.as_deref().unwrap_or(&obs.subscription_id)
                    ),
                    "title_ko": format!(
                        "관측된 구독 수집 지연({}분): {}",
                        obs.freshness_seconds / 60,
                        obs.subscription_name.as_deref().unwrap_or(&obs.subscription_id)
                    ),
                    "freshness_seconds": obs.freshness_seconds,
                    "threshold_seconds": stale_threshold_secs
                }
            }));
        }
    }

    out
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn cross_sub_multi_hop_attack_path_and_choke_point_synthesis() {
        let mut nodes = HashMap::new();
        nodes.insert(
            "sub-a/appgw".to_string(),
            CrossSubNodeMeta {
                id: "sub-a/appgw".to_string(),
                name: "appgw-edge".to_string(),
                resource_type: "Microsoft.Network/applicationGateways".to_string(),
                subscription_id: "scope-sub-a".to_string(),
                is_entry: true,
                is_crown_jewel: false,
            },
        );
        nodes.insert(
            "sub-a/vnet-hub".to_string(),
            CrossSubNodeMeta {
                id: "sub-a/vnet-hub".to_string(),
                name: "vnet-hub".to_string(),
                resource_type: "Microsoft.Network/virtualNetworks".to_string(),
                subscription_id: "scope-sub-a".to_string(),
                is_entry: false,
                is_crown_jewel: false,
            },
        );
        nodes.insert(
            "sub-b/vnet-spoke".to_string(),
            CrossSubNodeMeta {
                id: "sub-b/vnet-spoke".to_string(),
                name: "vnet-spoke".to_string(),
                resource_type: "Microsoft.Network/virtualNetworks".to_string(),
                subscription_id: "scope-sub-b".to_string(),
                is_entry: false,
                is_crown_jewel: false,
            },
        );
        nodes.insert(
            "sub-b/kv-prod".to_string(),
            CrossSubNodeMeta {
                id: "sub-b/kv-prod".to_string(),
                name: "kv-prod".to_string(),
                resource_type: "Microsoft.KeyVault/vaults".to_string(),
                subscription_id: "scope-sub-b".to_string(),
                is_entry: false,
                is_crown_jewel: true,
            },
        );
        let edges = vec![
            CrossSubEdge {
                from_id: "sub-a/appgw".to_string(),
                to_id: "sub-a/vnet-hub".to_string(),
                link_type: "attached_to".to_string(),
            },
            CrossSubEdge {
                from_id: "sub-a/vnet-hub".to_string(),
                to_id: "sub-b/vnet-spoke".to_string(),
                link_type: "peered_with".to_string(),
            },
            CrossSubEdge {
                from_id: "sub-b/vnet-spoke".to_string(),
                to_id: "sub-b/kv-prod".to_string(),
                link_type: "private_endpoint".to_string(),
            },
        ];
        let mut names = HashMap::new();
        names.insert("scope-sub-a".to_string(), "Prod-Hub".to_string());
        names.insert("scope-sub-b".to_string(), "Prod-Data".to_string());

        let rep = evaluate_cross_subscription_attack_graph(&nodes, &edges, &names);
        assert_eq!(rep.cross_subscription_links.len(), 1);
        assert_eq!(rep.cross_subscription_paths.len(), 1);
        assert_eq!(rep.cross_subscription_paths[0]["hop_count"], json!(3));
        assert_eq!(rep.cross_subscription_paths[0]["severity"], json!("critical"));
        assert!(!rep.cross_subscription_choke_points.is_empty());
        assert!(rep.alerts.iter().any(|a| a["alert"]["rule_id"] == "cross-subscription.attack-path"));
    }

    /// `name type subscription` nodes and `from link to` links.
    fn evaluate(nodes: &[&str], links: &[&str]) -> CrossSubGraphReport {
        let nodes = nodes
            .iter()
            .map(|node| {
                let [id, kind, sub] = node.split(' ').collect::<Vec<_>>()[..] else {
                    panic!("three words expected: {node}");
                };
                let (is_entry, is_crown_jewel) = classify_cross_sub_node_roles(kind, id);
                let meta = CrossSubNodeMeta {
                    id: id.to_string(),
                    name: id.to_string(),
                    resource_type: kind.to_string(),
                    subscription_id: sub.to_string(),
                    is_entry,
                    is_crown_jewel,
                };
                (id.to_string(), meta)
            })
            .collect();
        let edges: Vec<_> = links
            .iter()
            .map(|link| {
                let [from, link_type, to] = link.split(' ').collect::<Vec<_>>()[..] else {
                    panic!("three words expected: {link}");
                };
                CrossSubEdge {
                    from_id: from.to_string(),
                    to_id: to.to_string(),
                    link_type: link_type.to_string(),
                }
            })
            .collect();
        evaluate_cross_subscription_attack_graph(&nodes, &edges, &HashMap::new())
    }

    fn routes(report: &CrossSubGraphReport) -> Vec<String> {
        let name = |node: &Value| node["name"].as_str().unwrap_or("").to_string();
        report
            .cross_subscription_paths
            .iter()
            .map(|p| p["nodes"].as_array().into_iter().flatten().map(name).collect::<Vec<_>>().join(" "))
            .collect()
    }

    #[test]
    fn a_busy_node_does_not_hide_a_path() {
        let mut nodes: Vec<String> = (0..2000).map(|i| format!("vm{i} compute.vm a")).collect();
        let mut links: Vec<String> = (0..2000).map(|i| format!("vm{i} attached_to subnet")).collect();
        nodes.extend(["gw network.application-gateway a", "subnet network.subnet a", "app compute.container-app a", "kv secret-store b"].map(String::from));
        links.extend(["gw attached_to subnet", "app attached_to subnet", "app depends_on kv"].map(String::from));
        let nodes: Vec<&str> = nodes.iter().map(String::as_str).collect();
        let links: Vec<&str> = links.iter().map(String::as_str).collect();
        assert_eq!(routes(&evaluate(&nodes, &links)), ["gw subnet app kv"]);
    }

    #[test]
    fn shared_groups_and_monitoring_do_not_connect_their_users() {
        let report = evaluate(
            &["gw network.application-gateway a", "logs log-workspace hub", "zone network.private-dns-zone hub",
              "rg resource-group a", "app compute.container-app a", "kv secret-store b"],
            &["gw emits_to logs", "kv emits_to logs", "gw attached_to zone", "kv attached_to zone",
              "rg contains gw", "rg contains app", "app depends_on kv"],
        );
        assert!(routes(&report).is_empty(), "{:?}", routes(&report));
        assert_eq!(report.total_links, 5);

        // Rights on a group do reach its members.
        let report = evaluate(
            &["gw network.application-gateway a", "role authorization.role-assignment a", "rg resource-group b", "kv secret-store b"],
            &["role attached_to gw", "role attached_to rg", "rg contains kv"],
        );
        assert_eq!(routes(&report), ["gw role rg kv"]);
    }

    #[test]
    fn totals_and_attack_path_alerts_survive_the_display_limits() {
        let mut nodes = vec![String::from("gw network.application-gateway a"), String::from("app compute.container-app a")];
        let mut links = vec![String::from("gw routes_to app")];
        for i in 0..200 {
            nodes.push(format!("kv{i:03} secret-store b"));
            links.push(format!("app depends_on kv{i:03}"));
        }
        let nodes: Vec<&str> = nodes.iter().map(String::as_str).collect();
        let links: Vec<&str> = links.iter().map(String::as_str).collect();
        let report = evaluate(&nodes, &links);
        assert_eq!((report.total_links, report.total_paths), (200, 200));
        assert_eq!(report.cross_subscription_paths.len(), MAX_CROSS_SUB_PATHS);
        assert_eq!(report.cross_subscription_choke_points[0]["node_id"], json!("app"));
        assert_eq!(report.cross_subscription_choke_points[0]["paths_severed"], json!(200));
        assert_eq!(report.alerts.len(), MAX_CROSS_SUB_ALERTS);
        let alert = &report.alerts[0]["alert"];
        assert_eq!(alert["rule_id"], json!("cross-subscription.attack-path"));
        assert!(alert["title_ko"].is_string() && alert["body_ko"].is_string());
    }

    #[test]
    fn same_subscription_only_produces_zero_cross_sub_paths() {
        let mut nodes = HashMap::new();
        nodes.insert(
            "sub-a/appgw".to_string(),
            CrossSubNodeMeta {
                id: "sub-a/appgw".to_string(),
                name: "appgw".to_string(),
                resource_type: "Microsoft.Network/applicationGateways".to_string(),
                subscription_id: "scope-sub-a".to_string(),
                is_entry: true,
                is_crown_jewel: false,
            },
        );
        nodes.insert(
            "sub-a/kv".to_string(),
            CrossSubNodeMeta {
                id: "sub-a/kv".to_string(),
                name: "kv".to_string(),
                resource_type: "Microsoft.KeyVault/vaults".to_string(),
                subscription_id: "scope-sub-a".to_string(),
                is_entry: false,
                is_crown_jewel: true,
            },
        );
        let edges = vec![CrossSubEdge {
            from_id: "sub-a/appgw".to_string(),
            to_id: "sub-a/kv".to_string(),
            link_type: "depends_on".to_string(),
        }];
        let rep = evaluate_cross_subscription_attack_graph(&nodes, &edges, &HashMap::new());
        assert!(rep.cross_subscription_links.is_empty());
        assert!(rep.cross_subscription_paths.is_empty());
        assert!(rep.cross_subscription_choke_points.is_empty());
    }

    #[test]
    fn subscription_freshness_detects_stale_and_missing_blindspots() {
        let sub1 = "635f8861-9d50-4b05-b1f9-1ae35cf98389".to_string();
        let sub2 = "da48d69b-fe60-44b7-8b9c-19ffd5c6cc36".to_string();
        let sub3 = "11111111-2222-3333-4444-555555555555".to_string();
        let observed = vec![
            ObservedSubFreshness {
                subscription_id: "scope-ddcc51d93c16973d".to_string(),
                subscription_name: Some("Primary-Sub".to_string()),
                resource_count: 606,
                freshness_seconds: 120,
            },
            ObservedSubFreshness {
                subscription_id: "scope-49c6c38785e230d1".to_string(),
                subscription_name: Some("Secondary-Sub".to_string()),
                resource_count: 30,
                freshness_seconds: 940_000,
            },
        ];
        let rep = evaluate_subscription_freshness_blindspots(
            &[sub1, sub2, sub3],
            &observed,
            STALE_SUBSCRIPTION_THRESHOLD_SECS,
        );
        assert_eq!(rep.subscription_freshness.len(), 3);
        assert_eq!(rep.stale_count, 1);
        assert_eq!(rep.missing_count, 1);
        assert!(rep
            .alerts
            .iter()
            .any(|a| a["alert"]["rule_id"] == "multi-subscription.stale-subscription-blindspot"));
        assert!(rep
            .alerts
            .iter()
            .any(|a| a["alert"]["rule_id"] == "multi-subscription.missing-from-inventory"));
    }
}
