// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Attack paths and posture of every observed subscription, from the stored ontology graph.

use super::cross_subscription_graph::{CrossSubEdge, CrossSubNodeMeta};
use super::shield_attack_steps::AttackFacts;
use super::shield_live_evaluator::Tally;
use super::*;
use crate::resource_index::CLUSTER_OBJECTS_LAST;
use fdai_contracts::subscription_security::{
    AttackPathSeverity, SecurityEdge, SecurityRelation, SubscriptionSecuritySnapshot,
};
use fdai_contracts::vuln_proof_contract::TraversalBudget;
use fdai_domain_core::subscription_security_shield::{
    evaluate_subscription_defense_within, is_sensitive_target, is_untrusted_entry,
    SHADOW_AUTONOMY_MODE,
};
use fdai_http_runtime::pg_adapter::PgQueryResult;

/// Resources and links read for one evaluation. An environment beyond these is marked truncated.
const MAX_SHIELD_NODES: usize = 20_000;
const MAX_SHIELD_LINKS: usize = 100_000;
/// Attack path search inside one subscription.
const SHIELD_PATH_BUDGET: TraversalBudget = TraversalBudget::new(6, 100_000, 2_000);
/// Entries sent to the screen, most severe first. The counts beside them cover everything found.
const MAX_SHIELD_ALERTS: usize = 200;
const MAX_SHIELD_CHOKE_POINTS: usize = 100;
const MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS: u64 = 86_400 * 30;

/// Evaluates live PostgreSQL `ontology_resource` + `ontology_link` snapshots directly through
/// `fdai_domain_core::subscription_security_shield::evaluate_subscription_defense`.
/// Honestly returns `not-measured` whenever PostgreSQL is unconfigured, unreachable, or has 0 resources,
/// and when the links cannot be read, because a graph without links has no attack path.
pub async fn fetch_live_subscription_shield_projection(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return not_measured("postgres_unconfigured");
    }

    // Resources with a link other than containment come first, because only they can be on a path.
    let res_sql = format!("SELECT id, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', properties->>'resource_type', object_type), \
         COALESCE(properties::text, '{{}}'), \
         COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
         FROM ontology_resource \
         LEFT JOIN (SELECT from_id AS linked FROM ontology_link WHERE link_type NOT IN ('contains', 'resource_classified_as') \
                    UNION SELECT to_id FROM ontology_link WHERE link_type NOT IN ('contains', 'resource_classified_as')) l \
           ON l.linked = id \
         WHERE object_type = 'Resource' \
         ORDER BY l.linked IS NULL, {CLUSTER_OBJECTS_LAST}, updated_at DESC, id LIMIT {MAX_SHIELD_NODES}");
    let link_sql = format!(
        "SELECT from_id, to_id, link_type FROM ontology_link \
         WHERE from_id IN (SELECT id FROM ontology_resource WHERE object_type = 'Resource') \
           AND to_id IN (SELECT id FROM ontology_resource WHERE object_type = 'Resource') \
         ORDER BY link_type = 'contains', from_id, link_type, to_id LIMIT {MAX_SHIELD_LINKS}"
    );
    let saved_scope_sql = crate::db::EFFECTIVE_AZURE_SCOPE_SELECT;
    let scopes_read_sql = "SELECT s.key, (s.value::bigint / 1000)::text FROM state_kv k, \
         jsonb_each_text(k.value->'scopes_read') s WHERE k.key = 'inventory-observer:latest-status'";

    let (res_q, link_q, saved_scope_q, scopes_read_q, switched_off) = tokio::join!(
        db.query_single_readonly(&res_sql),
        db.query_single_readonly(&link_sql),
        db.query_single_readonly(saved_scope_sql),
        db.query_single_readonly(scopes_read_sql),
        switched_off_shield_signatures(db),
    );
    let (Ok(res_rows), Ok(link_rows)) = (res_q, link_q) else {
        return not_measured("postgres_unreachable");
    };
    if res_rows.rows.is_empty() {
        return not_measured("no_ontology_resources_observed");
    }
    let configured_subs = saved_scope_q
        .ok()
        .and_then(|q| q.rows.first().map(|r| cell_str(r, 0)))
        .map(|raw| super::cross_subscription_graph::parse_saved_scope_sub_uuids(&raw))
        .unwrap_or_default();
    let scopes_read: HashMap<String, u64> = scopes_read_q
        .map(|q| q.rows)
        .unwrap_or_default()
        .iter()
        .filter_map(|r| Some((cell_str(r, 0), u64::try_from(cell_i64(r, 1)?).ok()?)))
        .collect();
    // A large graph takes long enough to hold up other requests on this thread.
    let project =
        tokio::task::spawn_blocking(move || {
            project_shield(&res_rows, &link_rows, &configured_subs, &scopes_read, &switched_off)
        });
    match project.await {
        Ok(projection) => projection,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// What the identities of workloads can open.
#[derive(Default)]
pub(crate) struct IdentityAccess {
    /// `(from, to, relation)`, from a workload over its role or access policy to a store.
    pub(crate) steps: Vec<(String, String, &'static str)>,
    /// Scopes that a workload controls, because it may assign roles there.
    pub(crate) controlled_scopes: HashSet<String>,
}

/// Reads what the shield knows about identities, for searches that start at a workload.
pub(crate) async fn load_identity_access(db: &DbHandle) -> Result<IdentityAccess, String> {
    // Networks and disks have no part in an identity.
    let res_sql = format!("SELECT id, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', properties->>'resource_type', object_type), \
         COALESCE(properties::text, '{{}}') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND lower(COALESCE(properties->>'type', '')) NOT LIKE 'network.%' \
           AND lower(COALESCE(properties->>'type', '')) <> 'disk' \
         ORDER BY {CLUSTER_OBJECTS_LAST}, updated_at DESC, id LIMIT {MAX_SHIELD_NODES}");
    let link_sql = format!(
        "SELECT from_id, to_id, link_type FROM ontology_link \
         WHERE link_type IN ('attached_to', 'depends_on') \
         ORDER BY from_id, link_type, to_id LIMIT {MAX_SHIELD_LINKS}"
    );
    let (res_rows, link_rows) =
        tokio::try_join!(db.query_single_readonly(&res_sql), db.query_single_readonly(&link_sql))?;
    let derive = tokio::task::spawn_blocking(move || identity_access(&res_rows, &link_rows));
    match derive.await {
        Ok(access) => Ok(access),
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

fn identity_access(res_rows: &PgQueryResult, link_rows: &PgQueryResult) -> IdentityAccess {
    let mut facts = AttackFacts::default();
    let mut known: HashSet<String> = HashSet::with_capacity(res_rows.rows.len());
    for row in &res_rows.rows {
        let (id, name, kind) = (cell_str(row, 0), cell_str(row, 1), cell_str(row, 2));
        let props: Value = serde_json::from_str(&cell_str(row, 3)).unwrap_or_else(|_| json!({}));
        let mut node = map_ontology_resource_to_security_node(&id, &name, &kind, "", &props);
        facts.observe(&mut node, &props);
        known.insert(id);
    }
    let links: Vec<CrossSubEdge> = link_rows
        .rows
        .iter()
        .map(|row| CrossSubEdge {
            from_id: cell_str(row, 0),
            to_id: cell_str(row, 1),
            link_type: cell_str(row, 2),
        })
        .filter(|l| known.contains(&l.from_id) && known.contains(&l.to_id))
        .collect();
    let mut access = IdentityAccess::default();
    for step in facts.steps(&links).steps {
        let relation = match step.relation {
            SecurityRelation::HasIdentity => "uses_identity",
            SecurityRelation::HasRoleOn => "has_role",
            SecurityRelation::CanReadSecret if step.detail == "access_policy" => "reads_secret",
            SecurityRelation::CanMutateRbac => {
                access.controlled_scopes.insert(step.to.clone());
                "assigns_roles"
            }
            _ => continue,
        };
        access.steps.push((step.from, step.to, relation));
    }
    access
}

fn not_measured(reason: &str) -> Value {
    json!({
        "measurement_status": "not-measured",
        "reason": reason,
        "subscriptions": [],
        "choke_points": [],
        "alerts": [],
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
        "execution_authority": false
    })
}

/// Severest first, and a link between subscriptions after the paths and gaps of its severity,
/// because it says the least. The sort keeps the order within a group.
fn sort_alerts(alerts: &mut [Value]) {
    alerts.sort_by_cached_key(|entry| {
        let alert = &entry["alert"];
        let severity = alert["severity"].as_str().unwrap_or("").to_ascii_lowercase();
        let rank = ["critical", "high", "medium", "low"].iter().position(|s| *s == severity);
        (rank.unwrap_or(4), alert["rule_id"] == "cross-subscription.lateral-boundary")
    });
}

/// `scopes_read` holds when the inventory last read each subscription, in Unix seconds. Without it,
/// the newest change of a subscription is all that shows how recent its resources are.
fn project_shield(
    res_rows: &PgQueryResult,
    link_rows: &PgQueryResult,
    configured_subs: &[String],
    scopes_read: &HashMap<String, u64>,
    switched_off: &BTreeSet<String>,
) -> Value {
    let graph_truncated =
        res_rows.rows.len() >= MAX_SHIELD_NODES || link_rows.rows.len() >= MAX_SHIELD_LINKS;
    let now_secs = now_unix_secs();
    let mut latest_ts_secs: u64 = 0;
    let mut by_sub: BTreeMap<String, SubscriptionSecuritySnapshot> = BTreeMap::new();
    let mut node_to_sub: HashMap<String, String> = HashMap::with_capacity(res_rows.rows.len());
    let mut graph_nodes: HashMap<String, CrossSubNodeMeta> =
        HashMap::with_capacity(res_rows.rows.len());
    let mut sub_display_names: HashMap<String, String> = HashMap::new();
    let mut unattributed_resources: usize = 0;
    let mut stores: BTreeSet<String> = BTreeSet::new();
    let mut facts = AttackFacts::default();

    for row in &res_rows.rows {
        let id = cell_str(row, 0);
        if id.is_empty() {
            continue;
        }
        let name = cell_str(row, 1);
        let res_type = cell_str(row, 2);
        let props_raw = cell_str(row, 3);
        let updated_secs = cell_i64(row, 4).unwrap_or(0).max(0) as u64;
        if updated_secs > latest_ts_secs {
            latest_ts_secs = updated_secs;
        }
        let props: Value = serde_json::from_str(&props_raw).unwrap_or_else(|_| json!({}));
        let sub_id = extract_subscription_scope_from_id(&id, &props);
        if crate::repos::overview::is_unattributed_subscription_key(&sub_id) {
            unattributed_resources += 1;
            continue;
        }
        if (res_type.eq_ignore_ascii_case("subscription")
            || res_type.to_ascii_lowercase().ends_with("/subscriptions"))
            && !name.is_empty()
            && name != id
        {
            sub_display_names.insert(sub_id.clone(), name.clone());
        }
        let rg = extract_resource_group_from_id(&id, &props);
        let mut node = map_ontology_resource_to_security_node(&id, &name, &res_type, &rg, &props);
        facts.observe(&mut node, &props);
        let obs_ms = (updated_secs as i64).saturating_mul(1000);
        let snap = by_sub.entry(sub_id.clone()).or_insert_with(|| {
            let mut s = SubscriptionSecuritySnapshot::new(sub_id.clone(), obs_ms);
            s.max_freshness_seconds = MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS;
            s.switched_off_signatures = switched_off.clone();
            s
        });
        if obs_ms > snap.observed_at_ms {
            snap.observed_at_ms = obs_ms;
        }
        if is_sensitive_target(&node) {
            stores.insert(id.clone());
        }
        graph_nodes.insert(id.clone(), CrossSubNodeMeta {
            id: id.clone(), name: node.name.clone(), resource_type: res_type, subscription_id: sub_id.clone(),
            is_entry: is_untrusted_entry(&node), is_crown_jewel: is_sensitive_target(&node),
        });
        snap.nodes.push(node);
        node_to_sub.insert(id, sub_id);
    }

    let mut total_links_used: usize = 0;
    let mut all_edges: Vec<CrossSubEdge> = Vec::new();
    for row in &link_rows.rows {
        let from_id = cell_str(row, 0);
        let to_id = cell_str(row, 1);
        let link_type = cell_str(row, 2);
        if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
            continue;
        }
        if node_to_sub.contains_key(&from_id) && node_to_sub.contains_key(&to_id) {
            total_links_used += 1;
            all_edges.push(CrossSubEdge {
                from_id,
                to_id,
                link_type,
            });
        }
    }
    for (sub_id, snap) in &mut by_sub {
        if let Some(read_secs) = scopes_read.get(sub_id) {
            latest_ts_secs = latest_ts_secs.max(*read_secs);
            snap.observed_at_ms = snap.observed_at_ms.max((*read_secs as i64).saturating_mul(1000));
        }
    }
    let attack = facts.steps(&all_edges);
    for snap in by_sub.values_mut() {
        for node in snap.nodes.iter_mut().filter(|n| attack.hidden_apps.contains(&n.node_id)) {
            node.public_network_access_enabled = false;
        }
    }
    for app in &attack.hidden_apps {
        if let Some(node) = graph_nodes.get_mut(app) {
            node.is_entry = false;
        }
    }
    let mut steps = Vec::with_capacity(attack.steps.len());
    for step in attack.steps {
        // Whoever may assign roles in a scope controls all of it.
        if step.relation == SecurityRelation::CanMutateRbac {
            if let Some(scope) = graph_nodes.get_mut(&step.to) {
                scope.is_crown_jewel = true;
            }
        }
        steps.push(CrossSubEdge {
            from_id: step.from.clone(),
            to_id: step.to.clone(),
            link_type: step.detail.clone(),
        });
        let sub_id = node_to_sub.get(&step.from);
        if sub_id != node_to_sub.get(&step.to) {
            continue;
        }
        if let Some(snap) = sub_id.and_then(|id| by_sub.get_mut(id)) {
            snap.edges.push(SecurityEdge {
                from: step.from,
                to: step.to,
                relation: step.relation,
                detail: step.detail,
                port: None,
                privilege_level: String::new(),
            });
        }
    }
    let cross_report = super::cross_subscription_graph::evaluate_cross_subscription_attack_graph(
        &graph_nodes,
        &all_edges,
        &steps,
        &sub_display_names,
    );

    // Whoever may assign roles in a scope can open every store in it.
    let opens_store = |scope: &str| {
        let inside = format!("{scope}/");
        stores.contains(scope)
            || stores.range(inside.clone()..).next().is_some_and(|id| id.starts_with(&inside))
    };
    // A path between subscriptions breaks the rules of both.
    let mut broken_across: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (first, last, granted) in &cross_report.entry_paths {
        for sub in [first.as_str(), last.as_str()] {
            if granted.is_some() {
                broken_across.insert(("AP-03", sub));
            }
            if granted.as_deref().is_none_or(opens_store) {
                broken_across.insert(("AP-01", sub));
            }
        }
    }

    let mut subscriptions_out = Vec::with_capacity(by_sub.len());
    let mut observed_freshness = Vec::with_capacity(by_sub.len());
    let mut choke_points_out = Vec::new();
    let unnamed_alerts = cross_report.total_alerts.saturating_sub(cross_report.alerts.len());
    let mut alerts_out = cross_report.alerts;
    let mut total_resources: usize = 0;
    let mut any_paths_truncated = false;
    let mut rule_tallies: BTreeMap<&str, Tally> = BTreeMap::new();

    for (_sub_id, mut snap) in by_sub {
        let obs_secs = (snap.observed_at_ms.max(0) as u64) / 1000;
        snap.freshness_seconds = if obs_secs > 0 {
            now_secs.saturating_sub(obs_secs)
        } else {
            0
        };
        total_resources += snap.nodes.len();
        let sub_name = sub_display_names.get(&snap.subscription_id).cloned();
        observed_freshness.push(super::cross_subscription_graph::ObservedSubFreshness {
            subscription_id: snap.subscription_id.clone(), subscription_name: sub_name.clone(),
            resource_count: snap.nodes.len(), freshness_seconds: snap.freshness_seconds,
        });
        let (assessment, paths_truncated) =
            evaluate_subscription_defense_within(&snap, SHIELD_PATH_BUDGET);
        any_paths_truncated |= paths_truncated;
        let crit_cnt = assessment.attack_paths.iter().filter(|f| f.severity == AttackPathSeverity::Critical).count();
        // A subscription keeps a path rule when a complete search finds no such path.
        let complete = !graph_truncated
            && !paths_truncated
            && !assessment.stale_evidence_abstained
            && attack.unread_roles == 0;
        for rule in ["AP-01", "AP-03"] {
            let broken = broken_across.contains(&(rule, snap.subscription_id.as_str()))
                || assessment.attack_paths.iter().any(|p| {
                    p.signature_id == rule
                        || (p.signature_id == "AP-03" && opens_store(&p.target_crown_jewel_id))
                });
            let kept = if broken { Some(false) } else { complete.then_some(true) };
            rule_tallies.entry(rule).or_default().add(&snap.subscription_id, kept);
        }
        subscriptions_out.push(json!({
            "subscription_id": assessment.subscription_id, "subscription_name": sub_name,
            "observed_at_ms": assessment.observed_at_ms, "freshness_seconds": snap.freshness_seconds,
            "evaluated_resources": assessment.evaluated_resources, "evaluated_edges": assessment.evaluated_edges,
            "attack_path_count": assessment.attack_paths.len(), "critical_count": crit_cnt,
            "choke_point_count": assessment.choke_points.len(), "defense_score_100": assessment.defense_score_100,
            "posture_grade": assessment.posture_grade, "stale_evidence_abstained": assessment.stale_evidence_abstained
        }));
        for cp in assessment.choke_points {
            choke_points_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "choke_point": cp
            }));
        }
        for alert in assessment.notifications {
            alerts_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "alert": alert
            }));
        }
    }
    let freshness_report =
        super::cross_subscription_graph::evaluate_subscription_freshness_blindspots(
            configured_subs,
            &observed_freshness,
            super::cross_subscription_graph::STALE_SUBSCRIPTION_THRESHOLD_SECS,
        );
    alerts_out.extend(freshness_report.alerts);
    sort_alerts(&mut alerts_out);
    let alert_count = alerts_out.len() + unnamed_alerts;
    alerts_out.truncate(MAX_SHIELD_ALERTS);

    choke_points_out.sort_by(|a, b| {
        let ca = a
            .pointer("/choke_point/critical_paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cb = b
            .pointer("/choke_point/critical_paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let pa = a
            .pointer("/choke_point/paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let pb = b
            .pointer("/choke_point/paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cb.cmp(&ca).then_with(|| pb.cmp(&pa))
    });
    let choke_point_count = choke_points_out.len();
    choke_points_out.truncate(MAX_SHIELD_CHOKE_POINTS);

    let freshness_seconds = if latest_ts_secs > 0 {
        now_secs.saturating_sub(latest_ts_secs)
    } else {
        0
    };

    let observed_at_ms = (latest_ts_secs as i64).saturating_mul(1000);
    let rule_outcomes: BTreeMap<&str, _> = rule_tallies
        .into_iter()
        .filter_map(|(rule, tally)| Some((rule, tally.finish(observed_at_ms)?)))
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-ontology-shield",
        "outcomes_by_signature": rule_outcomes,
        "observed_at_ms": observed_at_ms,
        "freshness_seconds": freshness_seconds,
        "freshness_bound_seconds": MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS,
        "total_resources": total_resources,
        "unattributed_resource_count": unattributed_resources,
        "total_links": total_links_used,
        "truncated": graph_truncated || any_paths_truncated,
        "unread_role_count": attack.unread_roles,
        "shortened_role_count": attack.shortened_roles,
        "subscription_count": subscriptions_out.len(),
        "subscriptions": subscriptions_out,
        "cross_subscription_link_count": cross_report.total_links,
        "cross_subscription_links": cross_report.cross_subscription_links,
        "cross_subscription_path_count": cross_report.total_paths,
        "cross_subscription_paths": cross_report.cross_subscription_paths,
        "cross_subscription_choke_point_count": cross_report.total_choke_points,
        "cross_subscription_choke_points": cross_report.cross_subscription_choke_points,
        "subscription_freshness": freshness_report.subscription_freshness,
        "stale_subscription_count": freshness_report.stale_count,
        "missing_subscription_count": freshness_report.missing_count,
        "choke_point_count": choke_point_count,
        "choke_points": choke_points_out,
        "alert_count": alert_count,
        "alerts": alerts_out,
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
        "execution_authority": false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule outcomes of `(id, type, properties)` resources and `(from, to, type)` links.
    fn outcomes(resources: &[(&str, &str, Value)], links: &[(&str, &str, &str)]) -> Value {
        let now = now_unix_secs().to_string();
        let text = |s: &str| Some(s.to_string());
        let resources = PgQueryResult {
            rows: resources
                .iter()
                .map(|(id, kind, properties)| {
                    let envelope = json!({ "type": kind, "properties": { "properties": properties } });
                    vec![text(id), text(id), text(kind), Some(envelope.to_string()), text(&now)]
                })
                .collect(),
            ..PgQueryResult::default()
        };
        let links = PgQueryResult {
            rows: links.iter().map(|(from, to, kind)| vec![text(from), text(to), text(kind)]).collect(),
            ..PgQueryResult::default()
        };
        project_shield(&resources, &links, &[], &HashMap::new(), &BTreeSet::new())["outcomes_by_signature"].take()
    }

    #[test]
    fn a_path_into_another_subscription_breaks_the_rule_in_both() {
        let ingress = json!({ "configuration": { "ingress": { "external": true } } });
        let resources = [
            ("scope-1/app", "compute.container-app", ingress),
            ("scope-2/kv", "secret-store", json!({ "publicNetworkAccess": "Disabled" })),
            ("scope-3/kv", "secret-store", json!({ "publicNetworkAccess": "Disabled" })),
        ];
        let found = outcomes(&resources, &[("scope-1/app", "scope-2/kv", "depends_on")]);
        assert_eq!(found["AP-01"]["violated"], 2, "{found}");
        assert_eq!(found["AP-01"]["compliant"], 1, "{found}");
        assert_eq!(found["AP-03"]["violated"], 0, "{found}");
    }

    #[test]
    fn the_right_to_assign_roles_opens_the_stores_of_its_scope() {
        let with_store = |store: &str| {
            let owner = "/subscriptions/s/providers/Microsoft.Authorization/roleDefinitions/8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
            let resources = [
                ("scope-1", "subscription", json!({ "a": 1 })),
                ("scope-1/app", "compute.container-app", json!({ "configuration": { "ingress": { "external": true } } })),
                ("scope-1/role", "authorization.role-assignment", json!({ "roleDefinitionId": owner, "scope": "/subscriptions/s" })),
                (store, "secret-store", json!({ "publicNetworkAccess": "Disabled" })),
            ];
            outcomes(&resources, &[("scope-1/role", "scope-1/app", "attached_to")])
        };
        let found = with_store("scope-1/kv");
        assert_eq!((&found["AP-01"]["violated"], &found["AP-03"]["violated"]), (&json!(1), &json!(1)), "{found}");
        let found = with_store("scope-2/kv");
        assert_eq!((&found["AP-01"]["violated"], &found["AP-03"]["violated"]), (&json!(0), &json!(1)), "{found}");
    }

    #[test]
    fn the_severest_alerts_come_first() {
        let alert = |severity: &str, rule: &str| json!({ "alert": { "severity": severity, "rule_id": rule } });
        let mut alerts = vec![
            alert("high", "cross-subscription.lateral-boundary"),
            alert("medium", "stale"),
            alert("high", "AP-05"),
            alert("critical", "AP-01"),
            alert("critical", "cross-subscription.attack-path"),
        ];
        sort_alerts(&mut alerts);
        let order: Vec<_> = alerts.iter().map(|a| a["alert"]["rule_id"].as_str().unwrap_or("")).collect();
        assert_eq!(
            order,
            ["AP-01", "cross-subscription.attack-path", "AP-05", "cross-subscription.lateral-boundary", "stale"]
        );
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_public_vm_whose_identity_reads_a_store_is_an_attack_path() {
        let graph = TestGraph::create(
            "shield_vm",
            &["ip network.public-ip", "nic network.interface", "vm compute.vm", "id managed-identity",
              "0001 authorization.role-assignment", "0002 authorization.role-assignment", "st object-storage"],
            &["nic attached_to ip", "vm attached_to nic", "vm depends_on id", "0001 attached_to id", "0002 attached_to id"],
        )
        .await;
        // The stored form of a role assignment. The permissions of the second one are not read yet.
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', \
                   jsonb_build_object('properties', jsonb_build_object('scope', '/subscriptions/s', \
                     'fdaiObservedSettings', CASE WHEN id = 'scope-1/0001' THEN jsonb_build_object( \
                       'role_name', 'Storage Blob Data Reader', 'role_actions', '[]'::jsonb, 'role_data_actions', \
                       '[\"Microsoft.Storage/storageAccounts/blobServices/containers/blobs/read\"]'::jsonb) END))) \
                 WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment'",
            )
            .await;
        // The identity owns another subscription through its management group. A store there has an
        // open network, and an app there is public only inside its private environment.
        graph
            .run(
                "INSERT INTO ontology_resource (id, object_type, properties) \
                   SELECT 'scope-2' || v.path, 'Resource', jsonb_build_object('name', v.name, 'type', v.type, \
                     'properties', jsonb_build_object('properties', v.arm::jsonb)) \
                   FROM (VALUES \
                     ('', 'sub2', 'subscription', '{\"a\": 1}'), \
                     ('/inherited/0003', '0003', 'authorization.role-assignment', '{\"scope\": \"/\", \
                       \"roleDefinitionId\": \"/x/8e3af657-a8ff-443c-a75c-2fe8c4bcb635\"}'), \
                     ('/st2', 'st2', 'object-storage', '{\"publicNetworkAccess\": \"Enabled\"}'), \
                     ('/env', 'env', 'compute.container-app-environment', '{\"vnetConfiguration\": {\"internal\": true}}'), \
                     ('/app2', 'app2', 'compute.container-app', \
                       '{\"configuration\": {\"ingress\": {\"external\": true}}}') \
                   ) v(path, name, type, arm); \
                 INSERT INTO ontology_link VALUES ('scope-2/inherited/0003', 'attached_to', 'scope-1/id'), \
                   ('scope-2/app2', 'depends_on', 'scope-2/env'), ('scope-2/app2', 'depends_on', 'scope-2/st2')",
            )
            .await;
        let shield = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.remove().await;

        let crossing: Vec<_> = shield["cross_subscription_paths"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|path| {
                let names = path["nodes"].as_array().into_iter().flatten();
                names.map(|n| n["name"].as_str().unwrap_or("")).collect::<Vec<_>>().join(" ")
            })
            .collect();
        assert_eq!(crossing, ["ip nic vm id Owner sub2"]);
        let second = &shield["subscriptions"][1];
        assert_eq!(second["critical_count"], json!(0), "{second}");
        assert!(!shield["alerts"].to_string().contains("app2"), "{}", shield["alerts"]);
        assert_eq!(shield["unread_role_count"], json!(1));
        let alerts = shield["alerts"].to_string();
        assert!(alerts.contains("ip -> nic -> vm -> id -> Storage Blob Data Reader -> st"), "{alerts}");
        assert_eq!(shield["choke_points"][0]["choke_point"]["resource_name"], json!("nic"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_subscription_is_as_recent_as_its_last_scan() {
        let graph = TestGraph::create("shield_age", &["vm compute.vm"], &[]).await;
        graph
            .run(
                "INSERT INTO ontology_resource (id, object_type, properties) \
                   VALUES ('scope-2/vm', 'Resource', '{\"type\": \"compute.vm\"}'), \
                          ('scope-3/vm', 'Resource', '{\"type\": \"compute.vm\"}'); \
                 UPDATE ontology_resource SET updated_at = now() - interval '5 hours' WHERE id <> 'scope-3/vm'; \
                 CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv SELECT 'inventory-observer:latest-status', jsonb_build_object('scopes_read', \
                   jsonb_build_object('scope-1', (extract(epoch FROM now()) * 1000)::bigint, \
                                      'scope-2', (extract(epoch FROM now() - interval '2 hours') * 1000)::bigint))",
            )
            .await;
        let shield = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.remove().await;
        let ages: Vec<_> = shield["subscription_freshness"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| format!("{} {} {}", s["scope_id"], s["status"], s["freshness_seconds"].as_u64().unwrap_or(0) / 3600))
            .collect();
        assert_eq!(ages, [r#""scope-1" "fresh" 0"#, r#""scope-2" "stale" 2"#, r#""scope-3" "fresh" 0"#]);
        assert_eq!(shield["stale_subscription_count"], json!(1));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_large_inventory_does_not_hide_attack_paths() {
        let graph = TestGraph::create(
            "shield",
            &["gw network.application-gateway", "app compute.container-app", "kv1 secret-store"],
            &["gw routes_to app", "app depends_on kv1"],
        )
        .await;
        // A vault in another subscription, and newer resources and links than those on the paths.
        // The long properties of the vault must not cost it the purge protection it proves.
        graph
            .run(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('scope-2/kv2', 'Resource', \
                   jsonb_build_object('name', 'kv2', 'type', 'secret-store', 'properties', jsonb_build_object( \
                     'properties', jsonb_build_object('enablePurgeProtection', false, 'note', repeat('x', 20000))))); \
                 INSERT INTO ontology_link VALUES ('scope-1/app', 'depends_on', 'scope-2/kv2'); \
                 INSERT INTO ontology_resource (id, object_type, properties, updated_at) \
                   SELECT 'scope-1/new' || i, 'Resource', '{\"type\": \"compute.vm\"}', now() + interval '1 hour' \
                   FROM generate_series(1, 7000) i; \
                 INSERT INTO ontology_link SELECT 'scope-1/new' || i, 'depends_on', 'scope-1/new' || i + 1 \
                   FROM generate_series(1, 6990) i; \
                 INSERT INTO ontology_link SELECT 'scope-1/gone', 'depends_on', 'scope-1/new' || i \
                   FROM generate_series(1, 10) i",
            )
            .await;
        let shield = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.run("DROP TABLE ontology_link").await;
        let without_links = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.remove().await;

        assert_eq!(shield["measurement_status"], json!("measured"));
        assert_eq!(shield["truncated"], json!(false));
        assert_eq!(shield["total_resources"], json!(7004));
        assert_eq!(shield["total_links"], json!(6993));
        assert_eq!(shield["cross_subscription_path_count"], json!(1));
        let route: Vec<_> = shield["cross_subscription_paths"][0]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|node| node["name"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(route, ["gw", "app", "kv2"]);
        let alerts = shield["alerts"].to_string();
        assert!(alerts.contains("kv1"), "path inside the subscription: {alerts}");
        let choke_points = shield["choke_points"].to_string();
        assert!(choke_points.contains("scope-2/kv2"), "missing purge protection: {choke_points}");
        assert_eq!(without_links["measurement_status"], json!("not-measured"));
    }
}
