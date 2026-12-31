// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How FDAI reached its judgments: by a fixed rule, by similar cases, or with AI models.
//!
//! Every figure counts judgments of Forseti (`control_loop.t{0,1,2}_evaluate`). The records of
//! `measurement.control_loop.v1` are summaries of a whole policy pass, so they are reported apart
//! and never as judgments.

use super::*;

const JUDGED: &str = "action_kind IN ('control_loop.t0_evaluate', 'control_loop.t1_evaluate', \
                      'control_loop.t2_evaluate')";
/// `t0`, `t1` or `t2`: the characters after `control_loop.`.
const TIER: &str = "substr(action_kind, 14, 2)";
const ROUTE: &str =
    "COALESCE(NULLIF(entry->>'gate_route', ''), NULLIF(entry->>'t1_outcome', ''), 'unknown')";
/// Older records name no kind, and a signal names what reported it (`inventory.*`, `observability.*`)
/// instead. The resource id holds the kind in the words of Azure.
const KIND: &str = "COALESCE(CASE WHEN entry->>'resource_type' ~ '^(inventory|observability)[.]' THEN NULL \
                                  ELSE NULLIF(entry->>'resource_type', '') END, \
                    lower(substring(entry->>'resource_ref' from '(?i)/providers/([^/]+/[^/]+)')), \
                    CASE WHEN entry->>'resource_ref' ~* '/resource-?groups?/[^/]+/?$' THEN 'resource-group' END, \
                    NULLIF(entry->>'resource_type', ''))";
const ROUTES: [&str; 4] = ["auto", "hil", "abstain", "deny"];
/// How many records the list holds for each way of judging and each outcome. A rare outcome, such
/// as a judgment with AI, would otherwise never appear between thousands of rule judgments.
const RECENT_PER_KIND: usize = 40;
const DOMAIN_ROWS: usize = 12;

pub(super) fn trust_routing_window_clause(window: Option<&str>) -> (&'static str, &'static str) {
    match clean_opt(window).map(|w| w.to_ascii_lowercase()).as_deref() {
        Some("24h") | Some("1d") => ("24h", " AND created_at >= now() - INTERVAL '24 hours'"),
        Some("7d") => ("7d", " AND created_at >= now() - INTERVAL '7 days'"),
        Some("30d") => ("30d", " AND created_at >= now() - INTERVAL '30 days'"),
        _ => ("all", ""),
    }
}

/// Judgments of one kind of target, by tier and by outcome.
#[derive(Default)]
struct Tally {
    total: i64,
    tiers: [i64; 3],
    routes: BTreeMap<String, i64>,
}

impl Tally {
    fn add(&mut self, tier: &str, route: &str, count: i64) {
        self.total += count;
        let slot = match tier {
            "t0" => 0,
            "t1" => 1,
            _ => 2,
        };
        self.tiers[slot] += count;
        *self.routes.entry(route.to_string()).or_default() += count;
    }

    fn share(&self, count: i64) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        (count as f64 / self.total as f64 * 1000.0).round() / 10.0
    }

    fn routes(&self) -> Map<String, Value> {
        ROUTES
            .iter()
            .map(|route| (route.to_string(), json!(self.routes.get(*route).copied().unwrap_or(0))))
            .collect()
    }
}

/// One kind has one name, whether a record holds the name of FDAI or that of Azure.
fn kind_of(raw: &str) -> &str {
    match raw {
        "" => "unknown",
        "microsoft.app/containerapps" => "compute.container-app",
        "microsoft.app/jobs" => "compute.container-app-job",
        "microsoft.cognitiveservices/accounts" => "llm-endpoint",
        "microsoft.compute/disks" => "disk",
        "microsoft.compute/virtualmachines" => "compute.vm",
        "microsoft.compute/virtualmachinescalesets" => "compute.vm-scale-set",
        "microsoft.containerregistry/registries" => "container-registry",
        "microsoft.containerservice/managedclusters" => "kubernetes-cluster",
        "microsoft.dbforpostgresql/flexibleservers" => "postgresql-server",
        "microsoft.keyvault/vaults" => "secret-store",
        "microsoft.logic/workflows" => "workflow.logic-app",
        "microsoft.managedidentity/userassignedidentities" => "managed-identity",
        "microsoft.network/loadbalancers" => "network.load-balancer",
        "microsoft.network/networkinterfaces" => "network.interface",
        "microsoft.network/networksecuritygroups" => "network.nsg",
        "microsoft.network/virtualnetworks" => "network.vnet",
        "microsoft.sql/servers" => "sql-database",
        "microsoft.storage/storageaccounts" => "object-storage",
        other => other,
    }
}

/// The last part of a resource id, for records that hold no name.
fn name_from_ref(resource_ref: &str) -> &str {
    resource_ref.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

fn recent_event(row: &[Option<String>]) -> Value {
    let seq = cell_i64(row, 0);
    let resource_ref = cell_str(row, 7);
    let name = match cell_str(row, 6) {
        name if name.is_empty() => name_from_ref(&resource_ref).to_string(),
        name => name,
    };
    let stored_type = cell_str(row, 5);
    let resource_type = if stored_type.is_empty() { "" } else { kind_of(&stored_type) };
    json!({
        "event_key": format!("route-{}", seq.unwrap_or(0)),
        "seq": seq,
        "created_at": cell_str(row, 1),
        "action_kind": format!("control_loop.{}_evaluate", cell_str(row, 2)),
        "tier": cell_str(row, 2).to_ascii_uppercase(),
        "gate_route": cell_str(row, 3),
        "source": cell_str(row, 4),
        "resource_type": resource_type,
        "resource_label": humanize_trust_domain_ko(resource_type),
        "resource_name": name,
        "resource_ref": resource_ref,
        "rule_id": cell_str(row, 8),
        "severity": cell_str(row, 9),
        "reason": cell_str(row, 10),
        "route_reasons": serde_json::from_str::<Value>(&cell_str(row, 11)).unwrap_or_else(|_| json!([])),
        "action_type": cell_str(row, 12),
        "mode": cell_str(row, 13),
        "correlation_id": cell_str(row, 14),
    })
}

pub async fn fetch_trust_routing(db: &DbHandle, window: Option<&str>) -> Value {
    let (resolved_window, time_clause) = trust_routing_window_clause(window);
    let tally_sql = format!(
        "SELECT {KIND}, {TIER}, {ROUTE}, count(*) \
         FROM audit_log WHERE {JUDGED}{time_clause} GROUP BY 1, 2, 3"
    );
    // The same open problem is judged again and again, so the number of targets is shown beside it.
    let target_sql = format!(
        "SELECT count(DISTINCT NULLIF(entry->>'resource_ref', '')) \
         FROM audit_log WHERE {JUDGED}{time_clause}"
    );
    let pass_sql = format!(
        "SELECT count(*) FILTER (WHERE action_kind = 'measurement.control_loop.v1'), \
                count(*) FILTER (WHERE action_kind = 'measurement.control_loop.v1' \
                                   AND entry->>'gate_route' = 'compliant'), \
                count(*) FILTER (WHERE action_kind = 'control_loop.compliant') \
         FROM audit_log \
         WHERE action_kind IN ('measurement.control_loop.v1', 'control_loop.compliant'){time_clause}"
    );
    let recent_sql = format!(
        "WITH judged AS (SELECT seq, row_number() OVER (PARTITION BY action_kind, {ROUTE} \
                                                        ORDER BY seq DESC) AS nth \
                         FROM audit_log WHERE {JUDGED}{time_clause}) \
         SELECT a.seq, to_char(a.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                {TIER}, {ROUTE}, a.actor, {KIND}, entry->>'resource_name', \
                entry->>'resource_ref', entry->>'rule_id', entry->>'severity', \
                COALESCE(NULLIF(entry->>'reason', ''), entry->>'t1_reason'), \
                COALESCE(entry->'route_reasons', '[]'::jsonb)::text, entry->>'action_type', \
                COALESCE(NULLIF(entry->>'mode', ''), a.mode), a.correlation_id \
         FROM judged JOIN audit_log a USING (seq) \
         WHERE judged.nth <= {RECENT_PER_KIND} ORDER BY a.seq DESC"
    );
    let (tally_res, target_res, pass_res, recent_res) = tokio::join!(
        db.query_single_readonly(&tally_sql),
        db.query_single_readonly(&target_sql),
        db.query_single_readonly(&pass_sql),
        db.query_single_readonly(&recent_sql),
    );
    let Ok(tally_q) = tally_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/trust-routing",
            "postgres_unreachable",
        );
    };

    let mut all = Tally::default();
    let mut by_domain: HashMap<String, Tally> = HashMap::new();
    for row in &tally_q.rows {
        let (domain, tier, route) = (cell_str(row, 0), cell_str(row, 1), cell_str(row, 2));
        let count = cell_i64(row, 3).unwrap_or(0);
        all.add(&tier, &route, count);
        by_domain.entry(kind_of(&domain).to_string()).or_default().add(&tier, &route, count);
    }
    let domain_total = by_domain.len();
    let mut domains: Vec<(String, Tally)> = by_domain.into_iter().collect();
    domains.sort_by(|a, b| b.1.total.cmp(&a.1.total).then_with(|| a.0.cmp(&b.0)));
    let domain_breakdown: Vec<Value> = domains
        .iter()
        .take(DOMAIN_ROWS)
        .map(|(domain, tally)| {
            let [t0, t1, t2] = tally.tiers;
            json!({
                "domain": domain,
                "domain_label": humanize_trust_domain_ko(domain),
                "total": tally.total,
                "t0_count": t0, "t1_count": t1, "t2_count": t2,
                "t0_pct": tally.share(t0), "t1_pct": tally.share(t1), "t2_pct": tally.share(t2),
                "routes": tally.routes(),
            })
        })
        .collect();

    // A part that could not be read is null, never an empty list or a zero.
    let first = |result: Result<fdai_adapter_postgres::PgQueryResult, String>| -> Option<i64> {
        cell_i64(result.ok()?.rows.first()?, 0)
    };
    let recent_events = recent_res
        .ok()
        .map(|result| result.rows.iter().map(|row| recent_event(row)).collect::<Vec<_>>());
    let passes = pass_res.ok().and_then(|result| {
        let row = result.rows.first()?;
        Some((cell_i64(row, 0)?, cell_i64(row, 1)?, cell_i64(row, 2)?))
    });

    let [t0, t1, t2] = all.tiers;
    let mut routes = all.routes();
    routes.insert(String::from("compliant"), json!(passes.map(|(_, _, resolved)| resolved)));
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": resolved_window,
        "total_events": all.total,
        "judged_resources": first(target_res),
        "tiers": {
            "t0": { "count": t0, "pct": all.share(t0) },
            "t1": { "count": t1, "pct": all.share(t1) },
            "t2": { "count": t2, "pct": all.share(t2) }
        },
        "routes": routes,
        "deterministic_pct": if all.total > 0 { all.share(t0 + t1) } else { 0.0 },
        "policy_passes": passes.map(|(total, clean, resolved)| json!({
            "total": total, "clean": clean, "resolved": resolved,
        })),
        "domain_total": domain_total,
        "domain_breakdown": domain_breakdown,
        "recent_events": recent_events,
    })
}

#[cfg(test)]
mod pg_tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn a_record_without_a_name_is_called_by_the_end_of_its_id() {
        assert_eq!(name_from_ref("scope-1/providers/microsoft.compute/virtualmachines/vm-1"), "vm-1");
        assert_eq!(name_from_ref(""), "");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn judgments_are_counted_and_summaries_of_policy_passes_are_not() {
        let graph = TestGraph::create("trust_routing", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE audit_log (seq bigint, correlation_id text, actor text, mode text, \
                   action_kind text, entry jsonb, created_at timestamptz NOT NULL DEFAULT now()); \
                 INSERT INTO audit_log SELECT n, 'c' || n, 'Forseti', 'shadow', 'control_loop.t0_evaluate', \
                   '{\"gate_route\": \"hil\", \"resource_type\": \"compute.vm\", \"resource_ref\": \"a/vm-1\", \
                     \"route_reasons\": [\"approval_required\"]}'::jsonb FROM generate_series(1, 60) n; \
                 INSERT INTO audit_log VALUES \
                   (100, 'c', 'Forseti', 'shadow', 'control_loop.t2_evaluate', \
                    '{\"gate_route\": \"hil\", \"tier\": \"t2\", \"resource_type\": \"llm-endpoint\", \"resource_ref\": \"a/ai\", \"resource_name\": \"My AI\"}'), \
                   (101, 'c', 'x', 'shadow', 'control_loop.t1_evaluate', \
                    '{\"t1_outcome\": \"abstain\", \"resource_type\": \"inventory.arg-deep\", \"resource_ref\": \"scope-1/providers/Microsoft.Compute/virtualMachines/vm-2\"}'), \
                   (102, 'c', 'x', 'shadow', 'measurement.control_loop.v1', '{\"tier\": \"t0\", \"gate_route\": \"hil\"}'), \
                   (103, 'c', 'x', 'shadow', 'measurement.control_loop.v1', '{\"tier\": \"t0\", \"gate_route\": \"compliant\"}'), \
                   (104, 'c', 'x', 'shadow', 'control_loop.compliant', '{}'); \
                 INSERT INTO audit_log VALUES \
                   (105, 'c', 'Forseti', 'shadow', 'control_loop.t0_evaluate', '{\"gate_route\": \"auto\"}', now() - INTERVAL '3 days')",
            )
            .await;
        let all = fetch_trust_routing(&graph.db, None).await;
        let day = fetch_trust_routing(&graph.db, Some("24h")).await;
        graph.remove().await;

        assert_eq!(all["total_events"], 63, "{all}");
        assert_eq!(day["total_events"], 62);
        assert_eq!(all["tiers"]["t0"]["count"], 61);
        assert_eq!(all["tiers"]["t2"]["count"], 1);
        assert_eq!(all["routes"], json!({"abstain": 1, "auto": 1, "compliant": 1, "deny": 0, "hil": 61}));
        assert_eq!(all["judged_resources"], 3);
        assert_eq!(all["policy_passes"], json!({"total": 2, "clean": 1, "resolved": 1}));
        let vm = &all["domain_breakdown"][0];
        assert_eq!((&vm["domain"], &vm["total"], &vm["routes"]["hil"]), (&json!("compute.vm"), &json!(61), &json!(60)));
        // Forty rule judgments that wait for a person, and each rare kind.
        let recent = all["recent_events"].as_array().expect("recent");
        assert_eq!(recent.len(), 43);
        let ai = recent.iter().find(|event| event["tier"] == "T2").expect("the judgment with AI");
        assert_eq!((&ai["resource_name"], &ai["event_key"]), (&json!("My AI"), &json!("route-100")));
        assert!(recent.iter().any(|event| event["resource_name"] == "vm-1"));
    }
}
