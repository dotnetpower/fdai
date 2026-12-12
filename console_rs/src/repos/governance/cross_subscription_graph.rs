//! Deterministic multi-subscription federated attack graph, cross-subscription
//! choke-point synthesis, and per-subscription freshness blindspot detector.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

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

#[derive(Clone, Debug, Default)]
pub struct CrossSubGraphReport {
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

#[must_use]
pub fn evaluate_cross_subscription_attack_graph(
    nodes: &HashMap<String, CrossSubNodeMeta>,
    edges: &[CrossSubEdge],
    sub_display_names: &HashMap<String, String>,
) -> CrossSubGraphReport {
    let mut report = CrossSubGraphReport::default();
    let mut adj: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    let mut bridge_edges: Vec<(&CrossSubNodeMeta, &CrossSubNodeMeta, &str, bool)> = Vec::new();

    for e in edges {
        let (Some(src), Some(dst)) = (nodes.get(&e.from_id), nodes.get(&e.to_id)) else {
            continue;
        };
        if src.id == dst.id {
            continue;
        }
        adj.entry(src.id.as_str())
            .or_default()
            .push((dst.id.as_str(), e.link_type.as_str()));
        adj.entry(dst.id.as_str())
            .or_default()
            .push((src.id.as_str(), e.link_type.as_str()));

        if src.subscription_id != dst.subscription_id {
            let high_risk = is_high_risk_boundary(&src.resource_type, &dst.resource_type, &e.link_type);
            bridge_edges.push((src, dst, e.link_type.as_str(), high_risk));
            if report.cross_subscription_links.len() < MAX_CROSS_SUB_LINKS {
                report.cross_subscription_links.push(json!({
                    "from_id": src.id,
                    "from_name": src.name,
                    "from_type": src.resource_type,
                    "from_subscription": src.subscription_id,
                    "from_subscription_name": sub_display_names.get(&src.subscription_id).cloned(),
                    "to_id": dst.id,
                    "to_name": dst.name,
                    "to_type": dst.resource_type,
                    "to_subscription": dst.subscription_id,
                    "to_subscription_name": sub_display_names.get(&dst.subscription_id).cloned(),
                    "link_type": e.link_type,
                    "high_risk": high_risk
                }));
            }
            if high_risk && report.alerts.len() < MAX_CROSS_SUB_ALERTS {
                report.alerts.push(json!({
                    "subscription_id": src.subscription_id,
                    "cross_subscription": true,
                    "target_subscription_id": dst.subscription_id,
                    "alert": {
                        "rule_id": "cross-subscription.lateral-boundary",
                        "severity": "high",
                        "title": format!("Cross-subscription link ({}): {} -> {}", e.link_type, src.name, dst.name),
                        "from_subscription": src.subscription_id,
                        "to_subscription": dst.subscription_id,
                        "from_id": src.id,
                        "to_id": dst.id
                    }
                }));
            }
        }
    }

    if bridge_edges.is_empty() {
        return report;
    }

    // Bounded multi-hop BFS from entry/exposed nodes (or cross-sub bridge sources) to crown jewels
    // located in a DIFFERENT subscription (2..=4 hops, cycle-safe).
    let mut entry_ids: Vec<&str> = nodes
        .values()
        .filter(|n| n.is_entry)
        .map(|n| n.id.as_str())
        .collect();
    if entry_ids.is_empty() {
        let mut fallback = BTreeSet::new();
        for (src, dst, _, _) in &bridge_edges {
            fallback.insert(src.id.as_str());
            fallback.insert(dst.id.as_str());
        }
        entry_ids.extend(fallback);
    }
    entry_ids.sort_unstable();

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut choke_counts: BTreeMap<String, (usize, usize, BTreeSet<String>, String)> = BTreeMap::new();

    for start_id in entry_ids.into_iter().take(64) {
        if report.cross_subscription_paths.len() >= MAX_CROSS_SUB_PATHS {
            break;
        }
        let Some(start_node) = nodes.get(start_id) else {
            continue;
        };
        let mut queue: VecDeque<(Vec<&str>, Vec<&str>)> = VecDeque::new();
        queue.push_back((vec![start_id], Vec::new()));
        let mut expansions = 0usize;

        while let Some((path, links)) = queue.pop_front() {
            if expansions >= 512 || report.cross_subscription_paths.len() >= MAX_CROSS_SUB_PATHS {
                break;
            }
            expansions += 1;
            let Some(&cur) = path.last() else {
                continue;
            };
            if path.len() >= 2 {
                if let Some(cur_node) = nodes.get(cur) {
                    if cur_node.is_crown_jewel && cur_node.subscription_id != start_node.subscription_id {
                        let sig = format!("{start_id}->{cur}");
                        if seen_paths.insert(sig) {
                            let subs_traversed: BTreeSet<String> = path
                                .iter()
                                .filter_map(|nid| nodes.get(*nid).map(|n| n.subscription_id.clone()))
                                .collect();
                            let severity = if start_node.is_entry { "critical" } else { "high" };
                            let is_crit = severity == "critical";
                            // Identify bridge nodes where subscription boundary changes
                            for win in path.windows(2) {
                                if let (Some(a), Some(b)) = (nodes.get(win[0]), nodes.get(win[1])) {
                                    if a.subscription_id != b.subscription_id {
                                        for bn in [a, b] {
                                            let ent = choke_counts.entry(bn.id.clone()).or_insert_with(|| {
                                                (0, 0, BTreeSet::new(), bn.name.clone())
                                            });
                                            ent.0 += 1;
                                            if is_crit {
                                                ent.1 += 1;
                                            }
                                            ent.2.insert(a.subscription_id.clone());
                                            ent.2.insert(b.subscription_id.clone());
                                        }
                                    }
                                }
                            }
                            let hop_nodes: Vec<Value> = path
                                .iter()
                                .filter_map(|nid| {
                                    nodes.get(*nid).map(|n| {
                                        json!({
                                            "id": n.id,
                                            "name": n.name,
                                            "type": n.resource_type,
                                            "subscription_id": n.subscription_id,
                                            "subscription_name": sub_display_names.get(&n.subscription_id).cloned()
                                        })
                                    })
                                })
                                .collect();
                            report.cross_subscription_paths.push(json!({
                                "severity": severity,
                                "hop_count": path.len().saturating_sub(1),
                                "source_subscription": start_node.subscription_id,
                                "source_subscription_name": sub_display_names.get(&start_node.subscription_id).cloned(),
                                "target_subscription": cur_node.subscription_id,
                                "target_subscription_name": sub_display_names.get(&cur_node.subscription_id).cloned(),
                                "subscriptions_count": subs_traversed.len(),
                                "source_name": start_node.name,
                                "target_name": cur_node.name,
                                "via_links": links,
                                "nodes": hop_nodes
                            }));
                            if report.alerts.len() < MAX_CROSS_SUB_ALERTS {
                                report.alerts.push(json!({
                                    "subscription_id": start_node.subscription_id,
                                    "cross_subscription": true,
                                    "target_subscription_id": cur_node.subscription_id,
                                    "alert": {
                                        "rule_id": "cross-subscription.attack-path",
                                        "severity": severity,
                                        "title": format!(
                                            "Cross-subscription {}-hop path: {} -> {}",
                                            path.len().saturating_sub(1),
                                            start_node.name,
                                            cur_node.name
                                        ),
                                        "from_subscription": start_node.subscription_id,
                                        "to_subscription": cur_node.subscription_id,
                                        "from_id": start_node.id,
                                        "to_id": cur_node.id
                                    }
                                }));
                            }
                            continue;
                        }
                    }
                }
            }
            if path.len() > MAX_ATTACK_PATH_HOPS {
                continue;
            }
            if let Some(neighbors) = adj.get(cur) {
                for &(next_id, ltype) in neighbors.iter().take(24) {
                    if path.contains(&next_id) {
                        continue;
                    }
                    let mut next_path = path.clone();
                    next_path.push(next_id);
                    let mut next_links = links.clone();
                    next_links.push(ltype);
                    queue.push_back((next_path, next_links));
                }
            }
        }
    }

    let mut ranked_chokes: Vec<(String, usize, usize, Vec<String>, String)> = choke_counts
        .into_iter()
        .map(|(nid, (tot, crit, subs, name))| (nid, tot, crit, subs.into_iter().collect(), name))
        .collect();
    ranked_chokes.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)).then_with(|| a.0.cmp(&b.0)));

    for (nid, tot, crit, subs, name) in ranked_chokes.into_iter().take(MAX_CROSS_SUB_CHOKE_POINTS) {
        report.cross_subscription_choke_points.push(json!({
            "node_id": nid,
            "resource_name": name,
            "paths_severed": tot,
            "critical_paths_severed": crit,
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
                    "title": format!("Configured subscription has 0 observed resources: {trimmed}")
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
                    "freshness_seconds": obs.freshness_seconds,
                    "threshold_seconds": stale_threshold_secs
                }
            }));
        }
    }

    out
}

#[cfg(test)]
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
