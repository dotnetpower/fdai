// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the operating rules screen shows first: every rule that can be switched, what each one found,
//! and the findings that Azure Policy and Defender for Cloud reported beside the rule catalog.

use super::*;
use super::catalog_documents::BASELINE_PAIRS_SQL;
use super::rules_evaluation::resolve_shield_outcomes;
use super::shield_live_evaluator::ShieldOutcomes;
use crate::perf_http::SingleflightTtlCache;
use std::time::Duration;

/// Resources that the screen names for one rule. The count stays complete.
const NAMED_PER_RULE: usize = 200;

static MEASURED: OnceLock<SingleflightTtlCache<(u64, String), Arc<Measured>>> = OnceLock::new();

#[derive(Default)]
struct Measured {
    /// Resources in violation, resources checked, and the time of the last check, by rule.
    results: HashMap<String, (u64, u64, i64)>,
    hits: HashMap<String, Vec<Value>>,
    /// Title, source, severity and time of the open findings, by rule.
    findings: HashMap<String, Reported>,
}

struct Reported {
    observed: String,
    provider: String,
    severity: String,
    at_ms: i64,
}

/// The stored form of the subscription that the caller selected, or `None` for all of them.
fn selected_scope(raw: Option<&str>) -> Option<String> {
    let raw = clean_opt(raw).filter(|v| !v.eq_ignore_ascii_case("all"))?;
    Some(crate::repos::overview::subscription_scope_hash(raw))
}

fn in_scope(resource: &str, scope: Option<&str>) -> bool {
    scope.is_none_or(|s| resource == s || resource.strip_prefix(s).is_some_and(|rest| rest.starts_with('/')))
}

async fn measure(db: &DbHandle, scope: Option<&str>) -> Result<Measured, String> {
    let within = |column: &str| {
        scope.map(|s| format!(" WHERE split_part({column}, '/', 1) = {}", pg_quote_literal(s))).unwrap_or_default()
    };
    let results = format!(
        "{BASELINE_PAIRS_SQL} SELECT rule_id, count(*) FILTER (WHERE outcome = 'violated'), count(*), \
         COALESCE(max(EXTRACT(EPOCH FROM at)::bigint), 0) FROM pairs{} GROUP BY rule_id",
        within("resource_ref")
    );
    let hits = format!(
        "{BASELINE_PAIRS_SQL}, numbered AS ( \
           SELECT rule_id, resource_ref, outcome, \
                  row_number() OVER (PARTITION BY rule_id, outcome ORDER BY resource_ref) AS nr \
           FROM pairs{}) \
         SELECT n.rule_id, n.resource_ref, COALESCE(r.properties->>'type', r.object_type, ''), \
                COALESCE(r.properties->>'name', '') \
         FROM numbered n LEFT JOIN ontology_resource r ON r.id = n.resource_ref \
         WHERE n.outcome = 'violated' AND n.nr <= {NAMED_PER_RULE} ORDER BY n.rule_id, n.nr",
        within("resource_ref")
    );
    let findings = "SELECT regexp_replace(rule_id, '^rule:', ''), \
                (array_agg(COALESCE(details->>'observation', '') ORDER BY detected_at DESC))[1], \
                COALESCE(max(details->>'source_provider'), ''), \
                CASE min(CASE lower(severity) WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END) \
                  WHEN 0 THEN 'critical' WHEN 1 THEN 'high' WHEN 2 THEN 'medium' ELSE 'low' END, \
                COALESCE(max(EXTRACT(EPOCH FROM detected_at)::bigint), 0) \
         FROM ontology_finding WHERE lower(state) = 'open' GROUP BY 1";
    let (results, hits, findings) = tokio::try_join!(
        db.query_single_readonly(&results),
        db.query_single_readonly(&hits),
        db.query_single_readonly(findings),
    )?;
    let count = |row: &[Option<String>], i: usize| cell_i64(row, i).unwrap_or(0).max(0) as u64;
    let millis = |row: &[Option<String>], i: usize| cell_i64(row, i).unwrap_or(0) * 1000;
    let mut out = Measured::default();
    for row in &results.rows {
        out.results.insert(cell_str(row, 0), (count(row, 1), count(row, 2), millis(row, 3)));
    }
    for row in &hits.rows {
        let hit = named_resource(&cell_str(row, 1), &cell_str(row, 2), &cell_str(row, 3));
        out.hits.entry(cell_str(row, 0)).or_default().push(hit);
    }
    for row in &findings.rows {
        let reported = Reported {
            observed: cell_str(row, 1),
            provider: cell_str(row, 2),
            severity: cell_str(row, 3),
            at_ms: millis(row, 4),
        };
        out.findings.insert(cell_str(row, 0), reported);
    }
    Ok(out)
}

/// Drops the kept results, because Core has just judged the rules again.
pub async fn forget_rule_results() {
    if let Some(cache) = MEASURED.get() {
        cache.invalidate_all().await;
    }
    super::rules_evaluation::forget_shield_outcomes();
    if let Some(Ok(mut index)) = ONTOLOGY_INDEX_CACHE.get().map(|cache| cache.write()) {
        *index = None;
    }
    invalidate_rule_enrichment_cache();
}

fn named_resource(id: &str, kind: &str, name: &str) -> Value {
    let name = if name.trim().is_empty() { id.rsplit('/').next().unwrap_or(id) } else { name };
    let group = extract_resource_group_from_id(id, &json!({}));
    let group = if group == "subscription-root" { String::new() } else { group };
    json!({ "id": id, "name": name, "type": kind, "group": group })
}

async fn measured(db: &DbHandle, scope: Option<&str>) -> Result<Arc<Measured>, String> {
    let cache = MEASURED.get_or_init(|| SingleflightTtlCache::new(Duration::from_secs(20), 16));
    let key = (db.cache_scope_key(), scope.unwrap_or_default().to_string());
    cache.get_or_try_load(key, false, || async { measure(db, scope).await.map(Arc::new) }).await
}

/// Every rule that can be switched with its result, the outside findings, and the affected resources.
pub async fn fetch_rules_index(
    db: &DbHandle,
    subscription: Option<&str>,
    reported: Option<&ShieldOutcomes>,
) -> Value {
    let unread = |reason: &str| db.not_measured("governance", "/api/v1/governance/rules/index", reason);
    let scope = selected_scope(subscription);
    let scope = scope.as_deref();
    let (measured, snapshot, overrides, shield, inventory, rechecks) = tokio::join!(
        measured(db, scope),
        load_rule_catalog_snapshot(db),
        load_rule_overrides(db),
        resolve_shield_outcomes(db, reported),
        load_governance_ontology_index(db),
        super::rule_rechecks::load_rechecks(db, None),
    );
    let (measured, snapshot, overrides) = match (measured, snapshot, overrides) {
        (Ok(measured), Ok(snapshot), Ok(overrides)) => (measured, snapshot, overrides),
        (Err(reason), ..) => return unread(&reason),
        (_, Err(_), _) => return unread("rule_catalog_not_read"),
        (.., Err(reason)) => return unread(reason),
    };
    let stored = |id: &str| overrides.get(id).and_then(|o| o.get("enabled")).and_then(Value::as_bool);

    let mut rules = Vec::new();
    let mut hits = Map::new();
    let mut last_check = 0;
    for rule in load_subscription_security_operational_rules() {
        let outcome = shield.get(&rule.signature_id).filter(|o| o.evaluated);
        let found: Vec<&String> = outcome.map_or_else(Vec::new, |o| {
            o.sample_violated_resources.iter().filter(|id| in_scope(id, scope)).collect()
        });
        // The guard counts over all subscriptions, so one subscription counts what it names.
        let (violated, checked) = match (outcome, scope) {
            (None, _) => (0, None),
            (Some(o), None) => (o.violated, Some(o.total_evaluated)),
            (Some(_), Some(_)) => (found.len() as u64, None),
        };
        let at = outcome.map_or(0, |o| o.observed_at_ms);
        last_check = last_check.max(at);
        if !found.is_empty() {
            let named = |id: &String| match inventory.by_id.get(id).map(|i| &inventory.resources[*i]) {
                Some(seen) => named_resource(id, &seen.resource_type, &seen.name),
                None => named_resource(id, &rule.resource_type, ""),
            };
            let named = found.into_iter().map(named).collect();
            hits.insert(rule.id.clone(), Value::Array(named));
        }
        rules.push(json!({
            "id": rule.id, "title_ko": rule.title_ko, "title_en": rule.title_en,
            "type": rule.resource_type, "source": "subscription-shield", "severity": rule.severity,
            "detect_only": true, "exemption_allowed": rule.exemption_allowed,
            "on": shield_rule_on(rule, &overrides),
            "judged": outcome.is_some(), "violated": violated, "checked": checked, "at_ms": at,
        }));
    }
    for rule in snapshot.details.iter().filter(|rule| rule.has_evaluator()) {
        let result = measured.results.get(&rule.rule_id);
        let (violated, checked, at) = result.copied().unwrap_or_default();
        last_check = last_check.max(at);
        if let Some(named) = measured.hits.get(&rule.rule_id) {
            hits.insert(rule.rule_id.clone(), json!(named));
        }
        rules.push(json!({
            "id": rule.rule_id, "title_ko": rule.title_ko, "title_en": rule.title_en,
            "type": rule.resource_type_raw, "source": rule.source, "severity": rule.severity_lower,
            "detect_only": rule.detect_only(), "proof": rule.proof(), "exemption_allowed": false,
            "on": rule.activation(stored(&rule.rule_id)).enabled,
            "judged": result.is_some(), "violated": violated, "checked": checked, "at_ms": at,
        }));
    }

    let known: HashSet<&str> = snapshot.details.iter().map(|rule| rule.rule_id.as_str()).collect();
    let policy_names = azure_policy_names(&snapshot);
    let mut findings = Vec::new();
    for (id, reported) in &measured.findings {
        let open = measured.results.get(id).map_or(0, |r| r.0);
        if known.contains(id.as_str()) || find_subscription_shield_rule(id).is_some() || open == 0 {
            continue;
        }
        let policy = id.strip_prefix("azure-policy.").and_then(|guid| policy_names.get(&guid.to_ascii_lowercase()));
        let observed = reported.observed.trim();
        let observed = observed.strip_prefix("Azure Policy NonCompliant: ").unwrap_or(observed);
        let title = policy.map(String::as_str).filter(|t| !t.is_empty()).unwrap_or(observed);
        findings.push(json!({
            "id": id, "title": if title.is_empty() { id.as_str() } else { title },
            "source": finding_facts::provider_label(id, &reported.provider),
            "severity": reported.severity, "count": open, "at_ms": reported.at_ms,
        }));
        if let Some(named) = measured.hits.get(id) {
            hits.insert(id.clone(), json!(named));
        }
    }
    findings.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    json!({
        "measurement_status": "measured", "scope": scope, "checked_at_ms": last_check,
        "rules": rules, "findings": findings, "hits": hits, "named_per_rule": NAMED_PER_RULE,
        // Without them the screen only misses when somebody asked to check a rule again.
        "rechecks": rechecks.unwrap_or_default(),
    })
}

/// Display names of the Azure Policy definitions in the catalog, by definition id.
fn azure_policy_names(snapshot: &RuleCatalogSnapshot) -> HashMap<String, String> {
    let text = |rule: &CachedRuleDetail, key: &str| rule.params_val.get(key).and_then(Value::as_str).map(str::trim).map(String::from);
    snapshot
        .details
        .iter()
        .filter_map(|rule| {
            let id = text(rule, "azure_policy_name")?.to_ascii_lowercase();
            Some((id, text(rule, "azure_policy_display_name")?))
        })
        .collect()
}

/// The catalog rules that FDAI does not evaluate, in a short form, because there are thousands.
pub async fn fetch_reference_rules(db: &DbHandle) -> Value {
    let Ok(snapshot) = load_rule_catalog_snapshot(db).await else {
        return db.not_measured("governance", "/api/v1/governance/rules/reference", "rule_catalog_not_read");
    };
    let rows: Vec<Value> = snapshot
        .details
        .iter()
        .filter(|rule| !rule.has_evaluator())
        .map(|r| {
            // Many Korean titles only repeat the English one.
            let ko = if r.title_ko == r.title_en { "" } else { r.title_ko.as_str() };
            json!([r.rule_id, r.title_en, ko, r.resource_type_raw, r.source, r.severity_lower])
        })
        .collect();
    json!({
        "measurement_status": "measured",
        "columns": ["id", "title_en", "title_ko", "type", "source", "severity"], "rows": rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_index_names_what_each_rule_found_in_the_selected_subscription() {
        let graph = TestGraph::create("rules_index", &[], &[]).await;
        let guid = "0a9fbe0d-c5c4-4da8-87d8-f4fd77338835";
        let rule = |id: &str, kind: &str| {
            json!({ "id": id, "severity": "high", "origin": "active", "category": "security",
                    "resource_type": "object-storage", "check_logic": { "kind": kind },
                    "explanation": { "title": format!("Title of {id}") },
                    "parameters": { "azure_policy_name": guid, "azure_policy_display_name": "Named policy" } })
        };
        let rules = json!({ "rules": [], "details": { "a": rule("judged", "rego"), "b": rule("reference", "expression") } });
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv VALUES ('{RULE_LIST_KV_KEY}', '{rules}'), \
                   ('operator-state:governance:rule-activation:judged', '{{\"enabled\": false}}'); \
                 INSERT INTO state_kv SELECT 'baseline-evaluation:outcomes:' || n, jsonb_build_object( \
                   'rule_ref', 'rule:judged', 'resource_ref', 'resource:scope-' || (n % 2 + 1) || '/resource-group/rg/st-' || n, \
                   'outcome', CASE WHEN n < 4 THEN 'violated' ELSE 'compliant' END) FROM generate_series(1, 6) n; \
                 ALTER TABLE ontology_finding ADD COLUMN details jsonb DEFAULT '{{}}'; \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) VALUES \
                   ('azure-policy.{guid}', 'scope-1/resource-group/rg/vm-1', 'medium', 'open', '{{}}', now()), \
                   ('defender.x', 'scope-2/resource-group/rg/vm-2', 'high', 'open', \
                    '{{\"observation\": \"Seen by Defender\", \"source_provider\": \"defender_for_cloud\"}}', now()), \
                   ('defender.closed', 'scope-2/resource-group/rg/vm-2', 'high', 'resolved', '{{}}', now())"
            ))
            .await;
        let all = fetch_rules_index(&graph.db, None, None).await;
        let one = fetch_rules_index(&graph.db, Some("scope-1"), None).await;
        let reference = fetch_reference_rules(&graph.db).await;
        graph.remove().await;

        let judged = |index: &Value| {
            let found = index["rules"].as_array().unwrap().iter().find(|r| r["id"] == "judged").unwrap().clone();
            (found["violated"].clone(), found["checked"].clone(), found["on"].clone())
        };
        assert_eq!(judged(&all), (json!(3), json!(6), json!(false)));
        assert_eq!(judged(&one), (json!(1), json!(3), json!(false)));
        assert_eq!(all["hits"]["judged"].as_array().map(Vec::len), Some(3));
        assert_eq!(one["hits"]["judged"][0]["name"], "st-2");
        assert_eq!(one["hits"]["judged"][0]["group"], "rg");
        let named = |index: &Value| -> Vec<String> {
            let list = index["findings"].as_array().unwrap();
            list.iter().map(|f| format!("{}: {} {}", f["source"], f["title"], f["count"]).replace('"', "")).collect()
        };
        assert_eq!(named(&all), ["Azure Policy: Named policy 1", "Defender for Cloud: Seen by Defender 1"]);
        assert_eq!(named(&one), ["Azure Policy: Named policy 1"]);
        assert_eq!(all["rules"].as_array().map(Vec::len), Some(65));
        assert_eq!(reference["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(reference["rows"][0][0], "reference");
    }

    #[test]
    fn a_scope_covers_the_subscription_and_everything_in_it() {
        assert!(in_scope("scope-1", Some("scope-1")) && in_scope("scope-1/x", Some("scope-1")));
        assert!(!in_scope("scope-12/x", Some("scope-1")) && in_scope("scope-12/x", None));
        assert_eq!(selected_scope(Some("all")), None);
        assert_eq!(selected_scope(Some("scope-1")).as_deref(), Some("scope-1"));
    }
}
