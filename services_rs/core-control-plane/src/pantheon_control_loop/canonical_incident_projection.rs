//! Canonical Incident Projection Reconciler for the Pure-Rust Pantheon Control Loop.
//!
//! Correlates active `ontology_finding` violations (`critical`/`high`/`medium`) into
//! deterministic, bounded canonical incident lifecycle envelopes (`incident.open` and
//! evidence-governed `incident.transition` -> `resolved`) published by `Forseti` onto
//! `object.verdict` for `Saga` (the sole writer of the hash-chained `audit_log`).
//!
//! PostgreSQL triggers (`0008`, `0012`, `0071`) project canonical `incident.open` and
//! `incident.transition` entries automatically into `operator_incident_projection`.

use super::*;

pub const MAX_AUTO_CANONICAL_INCIDENTS: usize = 25;
pub const AUTO_INCIDENT_CORRELATION_PREFIX: &str = "inc-corr-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedFindingInput {
    pub rule_id: String,
    pub resource_ref: String,
    pub severity: String,
    pub state: String,
    pub evaluator: String,
    pub category: String,
    pub title: String,
    pub observation: String,
    pub detected_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingCanonicalProjection {
    pub correlation_id: String,
    pub projected_state: String,
    pub canonical_incident_id: String,
    pub canonical_incident_number: String,
    pub rule_id: String,
    pub scope_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalIncidentGroup {
    pub correlation_id: String,
    pub incident_id: String,
    pub incident_number: String,
    pub rule_id: String,
    pub scope_key: String,
    pub subscription: String,
    pub severity: String,
    pub vertical: String,
    pub evaluator: String,
    pub actor: String,
    pub title: String,
    pub summary: String,
    pub primary_resource_ref: String,
    pub affected_resource_count: usize,
    pub earliest_detected_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanonicalIncidentPlan {
    pub to_open: Vec<CanonicalIncidentGroup>,
    pub to_resolve: Vec<ExistingCanonicalProjection>,
}

#[must_use]
pub fn extract_scope_key(resource_ref: &str) -> String {
    let trimmed = resource_ref.trim();
    if trimmed.is_empty() {
        return String::from("scope-default");
    }
    let first = trimmed.split('/').next().unwrap_or(trimmed).trim();
    if first.is_empty() {
        String::from("scope-default")
    } else {
        first.to_ascii_lowercase()
    }
}

#[must_use]
pub fn scope_hash_for_subscription(subscription: &str) -> String {
    let norm = subscription.trim().to_ascii_lowercase();
    if norm.starts_with("scope-") && norm.len() > 6 {
        return norm;
    }
    let hex = sha256_hex(norm.as_bytes());
    format!("scope-{}", &hex[..16])
}

#[must_use]
pub fn canonical_incident_identity(rule_id: &str, scope_key: &str) -> (String, String, String) {
    let preimage = format!(
        "canonical-incident|v1|{}|{}",
        rule_id.trim().to_ascii_lowercase(),
        scope_key.trim().to_ascii_lowercase()
    );
    let digest = sha256_hex(preimage.as_bytes());
    let correlation_id = format!("{AUTO_INCIDENT_CORRELATION_PREFIX}{}", &digest[..16]);
    let incident_id = format!("inc-{}", &digest[..12]);
    let num_seed = u32::from_str_radix(&digest[..6], 16).unwrap_or(0);
    let incident_number = format!("INC-{:05}", 10_000 + (num_seed % 90_000));
    (correlation_id, incident_id, incident_number)
}

#[must_use]
pub fn map_vertical_bucket(category: &str, rule_id: &str) -> &'static str {
    let cat = category.trim().to_ascii_lowercase().replace('-', "_");
    let rid = rule_id.trim().to_ascii_lowercase();
    if matches!(
        cat.as_str(),
        "resilience" | "dr" | "reliability" | "chaos" | "availability" | "sre"
    ) || rid.contains("backup")
        || rid.contains("availability")
        || rid.contains("redundancy")
        || rid.contains("failover")
        || rid.contains("restart")
        || rid.contains("health")
    {
        "resilience"
    } else if matches!(cat.as_str(), "cost" | "cost_governance" | "finops")
        || rid.contains("cost")
        || rid.contains("budget")
        || rid.contains("unused")
        || rid.contains("orphan")
        || rid.contains("idle")
    {
        "cost_governance"
    } else {
        "change_safety"
    }
}

#[must_use]
fn signal_priority_rank(evaluator: &str, rule_id: &str) -> u8 {
    let eval_low = evaluator.trim().to_ascii_lowercase();
    let rid_low = rule_id.trim().to_ascii_lowercase();
    if eval_low.contains("forseti") {
        0
    } else if !rid_low.starts_with("azure-policy.") {
        1
    } else {
        2
    }
}

#[must_use]
fn leaf_resource_label(resource_ref: &str) -> String {
    let leaf = resource_ref
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(resource_ref.trim())
        .trim();
    if leaf.is_empty() {
        String::from("target-resource")
    } else {
        leaf.to_string()
    }
}

#[must_use]
fn normalize_actionable_severity(raw: &str) -> Option<&'static str> {
    match normalize_severity(raw).as_str() {
        "critical" => Some("critical"),
        "high" => Some("high"),
        "medium" => Some("medium"),
        _ => None,
    }
}

#[must_use]
pub fn build_canonical_incident_plan(
    findings: &[ObservedFindingInput],
    existing: &[ExistingCanonicalProjection],
    scope_to_subscription: &BTreeMap<String, String>,
    max_incidents: usize,
) -> CanonicalIncidentPlan {
    struct Acc {
        rule_id: String,
        scope_key: String,
        severity: String,
        evaluator: String,
        category: String,
        title: String,
        observation: String,
        resources: BTreeSet<String>,
        earliest_detected_at: String,
    }

    let mut open_groups: BTreeMap<(String, String), Acc> = BTreeMap::new();
    let mut resolved_pairs: BTreeSet<(String, String)> = BTreeSet::new();

    for f in findings {
        let rule_id = f.rule_id.trim();
        let resource_ref = f.resource_ref.trim();
        if rule_id.is_empty() || resource_ref.is_empty() {
            continue;
        }
        let scope_key = extract_scope_key(resource_ref);
        let state_low = f.state.trim().to_ascii_lowercase();
        if state_low == "resolved" || state_low == "closed" {
            resolved_pairs.insert((rule_id.to_string(), scope_key));
            continue;
        }
        if state_low != "open" {
            continue;
        }
        let Some(sev) = normalize_actionable_severity(&f.severity) else {
            continue;
        };

        let key = (rule_id.to_string(), scope_key.clone());
        let entry = open_groups.entry(key).or_insert_with(|| Acc {
            rule_id: rule_id.to_string(),
            scope_key,
            severity: sev.to_string(),
            evaluator: f.evaluator.trim().to_string(),
            category: f.category.trim().to_string(),
            title: f.title.trim().to_string(),
            observation: f.observation.trim().to_string(),
            resources: BTreeSet::new(),
            earliest_detected_at: f.detected_at.trim().to_string(),
        });
        if severity_rank(sev) < severity_rank(&entry.severity) {
            entry.severity = sev.to_string();
        }
        if signal_priority_rank(&f.evaluator, rule_id)
            < signal_priority_rank(&entry.evaluator, rule_id)
        {
            entry.evaluator = f.evaluator.trim().to_string();
        }
        if entry.title.is_empty() && !f.title.trim().is_empty() {
            entry.title = f.title.trim().to_string();
        }
        if entry.observation.is_empty() && !f.observation.trim().is_empty() {
            entry.observation = f.observation.trim().to_string();
        }
        if entry.category.is_empty() && !f.category.trim().is_empty() {
            entry.category = f.category.trim().to_string();
        }
        if !f.detected_at.trim().is_empty()
            && (entry.earliest_detected_at.is_empty()
                || f.detected_at.trim() < entry.earliest_detected_at.as_str())
        {
            entry.earliest_detected_at = f.detected_at.trim().to_string();
        }
        entry.resources.insert(resource_ref.to_string());
    }

    let mut ranked: Vec<Acc> = open_groups.into_values().collect();
    ranked.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| {
                signal_priority_rank(&a.evaluator, &a.rule_id)
                    .cmp(&signal_priority_rank(&b.evaluator, &b.rule_id))
            })
            .then_with(|| b.resources.len().cmp(&a.resources.len()))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
            .then_with(|| a.scope_key.cmp(&b.scope_key))
    });

    let open_existing_corrs: BTreeSet<String> = existing
        .iter()
        .filter(|e| {
            let st = e.projected_state.trim().to_ascii_lowercase();
            st != "resolved" && st != "closed"
        })
        .map(|e| e.correlation_id.clone())
        .collect();

    let cap = max_incidents.max(1);
    let mut to_open: Vec<CanonicalIncidentGroup> = Vec::new();
    let mut active_open_pairs: BTreeSet<(String, String)> = BTreeSet::new();

    for acc in &ranked {
        active_open_pairs.insert((acc.rule_id.clone(), acc.scope_key.clone()));
    }

    for acc in ranked.into_iter().take(cap) {
        let (correlation_id, incident_id, incident_number) =
            canonical_incident_identity(&acc.rule_id, &acc.scope_key);
        if open_existing_corrs.contains(&correlation_id) {
            continue;
        }
        let primary_resource_ref = acc
            .resources
            .iter()
            .next()
            .cloned()
            .unwrap_or_else(|| acc.scope_key.clone());
        let affected_count = acc.resources.len().max(1);
        let sample_names: Vec<String> = acc
            .resources
            .iter()
            .take(3)
            .map(|r| leaf_resource_label(r))
            .collect();
        let subscription = scope_to_subscription
            .get(&acc.scope_key)
            .cloned()
            .unwrap_or_else(|| acc.scope_key.clone());
        let base_title = if !acc.title.is_empty() {
            acc.title.clone()
        } else if !acc.observation.is_empty() {
            acc.observation.chars().take(120).collect()
        } else {
            format!("Policy violation: {}", acc.rule_id)
        };
        let title = if affected_count > 1 {
            format!("{base_title} ({affected_count} resources)")
        } else {
            format!("{base_title} ({})", leaf_resource_label(&primary_resource_ref))
        };
        let summary = if !acc.observation.is_empty() {
            format!(
                "{} | Rule: {} | Affected resources ({}): {}",
                acc.observation,
                acc.rule_id,
                affected_count,
                sample_names.join(", ")
            )
        } else {
            format!(
                "Active {} violation detected for rule {} affecting {} resource(s): {}",
                acc.severity,
                acc.rule_id,
                affected_count,
                sample_names.join(", ")
            )
        };
        let actor = if acc.evaluator.to_ascii_lowercase().contains("forseti") {
            String::from("Forseti")
        } else {
            String::from("Heimdall")
        };
        let vertical = map_vertical_bucket(&acc.category, &acc.rule_id).to_string();
        to_open.push(CanonicalIncidentGroup {
            correlation_id,
            incident_id,
            incident_number,
            rule_id: acc.rule_id,
            scope_key: acc.scope_key,
            subscription,
            severity: acc.severity,
            vertical,
            evaluator: acc.evaluator,
            actor,
            title,
            summary,
            primary_resource_ref,
            affected_resource_count: affected_count,
            earliest_detected_at: acc.earliest_detected_at,
        });
    }

    // Evidence-governed resolution: ONLY transition an auto-correlated incident to `resolved`
    // when zero open findings remain AND at least one explicitly verified `resolved` finding
    // exists for the exact `(rule_id, scope_key)` pair.
    let mut to_resolve: Vec<ExistingCanonicalProjection> = Vec::new();
    for proj in existing {
        if !proj
            .correlation_id
            .starts_with(AUTO_INCIDENT_CORRELATION_PREFIX)
        {
            continue;
        }
        let st = proj.projected_state.trim().to_ascii_lowercase();
        if st == "resolved" || st == "closed" {
            continue;
        }
        if proj.rule_id.is_empty() || proj.scope_key.is_empty() {
            continue;
        }
        let key = (proj.rule_id.clone(), proj.scope_key.clone());
        if !active_open_pairs.contains(&key) && resolved_pairs.contains(&key) {
            to_resolve.push(proj.clone());
        }
    }

    CanonicalIncidentPlan {
        to_open,
        to_resolve,
    }
}

#[must_use]
pub fn build_incident_open_envelope(
    group: &CanonicalIncidentGroup,
    now_iso: &str,
) -> PantheonEnvelope {
    let opened_at = if group.earliest_detected_at.is_empty() {
        now_iso.to_string()
    } else {
        group.earliest_detected_at.clone()
    };
    let event_id = deterministic_uuid_v4(&format!(
        "incident-open:{}:{now_iso}",
        group.correlation_id
    ));
    PantheonEnvelope {
        event_id,
        correlation_id: group.correlation_id.clone(),
        idempotency_key: format!("incident:open:{}:{}", group.incident_id, now_iso),
        topic: String::from(topic::VERDICT),
        publisher: String::from("Forseti"),
        emitted_at: now_iso.to_string(),
        payload: json!({
            "kind": "incident.open",
            "action_kind": "incident.open",
            "actor": group.actor,
            "producer_principal": "Forseti",
            "incident_id": group.incident_id,
            "incident_number": group.incident_number,
            "opened_at": opened_at,
            "state": "open",
            "vertical": group.vertical,
            "severity": group.severity,
            "title": group.title,
            "summary": group.summary,
            "resource_id": group.primary_resource_ref,
            "target_ref": group.primary_resource_ref,
            "target_resource_ref": group.primary_resource_ref,
            "resource_ref": group.primary_resource_ref,
            "rule_id": group.rule_id,
            "scope_key": group.scope_key,
            "subscription": group.subscription,
            "affected_resource_count": group.affected_resource_count,
            "evaluator": group.evaluator,
            "gate_route": "hil",
            "tier": "t0",
            "mode": "shadow",
            "execution_authority": false,
        }),
    }
}

#[must_use]
pub fn build_incident_resolve_envelope(
    proj: &ExistingCanonicalProjection,
    now_iso: &str,
) -> PantheonEnvelope {
    let event_id = deterministic_uuid_v4(&format!(
        "incident-resolve:{}:{now_iso}",
        proj.correlation_id
    ));
    PantheonEnvelope {
        event_id,
        correlation_id: proj.correlation_id.clone(),
        idempotency_key: format!("incident:resolve:{}:{}", proj.canonical_incident_id, now_iso),
        topic: String::from(topic::VERDICT),
        publisher: String::from("Forseti"),
        emitted_at: now_iso.to_string(),
        payload: json!({
            "kind": "incident.transition",
            "action_kind": "incident.transition",
            "actor": "Forseti",
            "producer_principal": "Forseti",
            "incident_id": proj.canonical_incident_id,
            "incident_number": proj.canonical_incident_number,
            "from_state": proj.projected_state,
            "to_state": "resolved",
            "state": "resolved",
            "outcome": "resolved",
            "rule_id": proj.rule_id,
            "scope_key": proj.scope_key,
            "title": format!("Resolved: {}", proj.rule_id),
            "summary": format!(
                "Compliance verified for rule {} in scope {}; all correlated open findings resolved.",
                proj.rule_id, proj.scope_key
            ),
            "gate_route": "compliant",
            "tier": "t0",
            "mode": "shadow",
            "execution_authority": false,
        }),
    }
}

fn collect_scope_subscriptions(val: &Value, out: &mut BTreeMap<String, String>) {
    let mut record = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
            return;
        }
        if !trimmed.starts_with("scope-") {
            let h = scope_hash_for_subscription(trimmed);
            out.entry(h).or_insert_with(|| trimmed.to_string());
        }
    };

    if let Some(entries) = val
        .get("monitoring")
        .and_then(|m| m.get("entries"))
        .and_then(Value::as_array)
    {
        for e in entries {
            for field in ["subscription", "address", "subscription_id"] {
                if let Some(s) = e.get(field).and_then(Value::as_str) {
                    record(s);
                }
            }
        }
    }
    if let Some(subs) = val.get("subscriptions").and_then(Value::as_array) {
        for s in subs {
            if let Some(id) = s.as_str() {
                record(id);
            } else if let Some(id) = s
                .get("subscription_id")
                .or_else(|| s.get("id"))
                .and_then(Value::as_str)
            {
                record(id);
            }
        }
    }
    if let Some(id) = val.get("subscription_id").and_then(Value::as_str) {
        record(id);
    }
}

/// A query that returns a row when the incident of this event is already open or was closed later.
/// Several replicas can detect the same incident before the first one is audited.
pub(crate) fn already_open_sql(event: &AgentEvent) -> Option<String> {
    if event.text("kind") != "incident.open"
        || !event.correlation_id.starts_with(AUTO_INCIDENT_CORRELATION_PREFIX)
    {
        return None;
    }
    let incident = pg_quote_literal(event.text("incident_id"));
    let correlation = pg_quote_literal(&event.correlation_id);
    let emitted = pg_quote_literal(&event.emitted_at);
    Some(format!(
        "SELECT 1 FROM operator_incident_projection \
         WHERE correlation_id = {correlation} AND canonical_incident_id = {incident} \
           AND valid_to_seq IS NULL AND has_canonical_incident AND (\
             projected_state NOT IN ('closed', 'resolved') OR EXISTS (SELECT 1 FROM audit_log \
               WHERE correlation_id = {correlation} AND action_kind = 'incident.transition' \
                 AND entry->>'incident_id' = {incident} \
                 AND entry->>'to_state' IN ('closed', 'resolved') \
                 AND (entry->>'recorded_at')::timestamptz >= {emitted}::timestamptz))"
    ))
}

/// Reads active `ontology_finding` rows and current `operator_incident_projection` state,
/// then builds canonical `incident.open` / `incident.transition` envelopes for Saga.
pub async fn build_canonical_incident_envelopes_from_db(
    dsn: &str,
    now_iso: &str,
) -> Result<Vec<PantheonEnvelope>, String> {
    let pg_cfg = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid dsn: {e}"))?;
    let mut client = PgWireClient::connect(&pg_cfg)
        .await
        .map_err(|e| format!("pg connect failed: {e}"))?;

    let findings_sql = "SELECT f.rule_id, f.resource_ref, COALESCE(f.severity, 'medium'), \
                        COALESCE(f.state, 'open'), \
                        COALESCE(f.details->>'evaluator', ''), \
                        COALESCE(NULLIF(f.details->>'category', ''), COALESCE(r.category, '')), \
                        COALESCE(NULLIF(r.title, ''), COALESCE(f.details->>'title', '')), \
                        COALESCE(f.details->>'observation', ''), \
                        COALESCE(to_char(f.detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                        FROM ontology_finding f \
                        LEFT JOIN operational_rules r ON r.id = f.rule_id \
                        WHERE (f.state = 'open' AND LOWER(COALESCE(f.severity, '')) IN ('critical', 'high', 'medium', 'sev1', 'sev2', 'sev3')) \
                           OR f.state = 'resolved' \
                        ORDER BY CASE WHEN f.state = 'open' THEN 0 ELSE 1 END, f.detected_at DESC \
                        LIMIT 5000";

    let findings_res = match client.simple_query(findings_sql).await {
        Ok(res) => res,
        Err(_) => {
            // Fallback when `operational_rules` table is absent in minimal test schemas.
            let fallback_sql = "SELECT rule_id, resource_ref, COALESCE(severity, 'medium'), \
                                COALESCE(state, 'open'), \
                                COALESCE(details->>'evaluator', ''), \
                                COALESCE(details->>'category', ''), \
                                COALESCE(details->>'title', ''), \
                                COALESCE(details->>'observation', ''), \
                                COALESCE(to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                                FROM ontology_finding \
                                WHERE (state = 'open' AND LOWER(COALESCE(severity, '')) IN ('critical', 'high', 'medium', 'sev1', 'sev2', 'sev3')) \
                                   OR state = 'resolved' \
                                ORDER BY CASE WHEN state = 'open' THEN 0 ELSE 1 END, detected_at DESC \
                                LIMIT 5000";
            client
                .simple_query(fallback_sql)
                .await
                .map_err(|e| format!("load ontology_finding failed: {e}"))?
        }
    };

    let mut findings: Vec<ObservedFindingInput> = Vec::with_capacity(findings_res.rows.len());
    for row in &findings_res.rows {
        let cell = |idx: usize| -> String {
            row.get(idx)
                .and_then(|v| v.as_deref())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        findings.push(ObservedFindingInput {
            rule_id: cell(0),
            resource_ref: cell(1),
            severity: cell(2),
            state: cell(3),
            evaluator: cell(4),
            category: cell(5),
            title: cell(6),
            observation: cell(7),
            detected_at: cell(8),
        });
    }

    let correlation_ids: BTreeSet<_> = findings
        .iter()
        .filter(|finding| !finding.rule_id.trim().is_empty() && !finding.resource_ref.trim().is_empty())
        .map(|finding| {
            let scope = extract_scope_key(finding.resource_ref.trim());
            canonical_incident_identity(&finding.rule_id, &scope).0
        })
        .collect();
    if correlation_ids.is_empty() {
        return Ok(Vec::new());
    }

    // The operator roster's latest rows are not authoritative for an older correlation.
    let projection_keys = correlation_ids
        .iter()
        .map(|id| pg_quote_literal(id))
        .collect::<Vec<_>>()
        .join(", ");
    let proj_sql = format!(
        "SELECT correlation_id, COALESCE(projected_state, 'open'), \
                    COALESCE(canonical_incident_id, ''), \
                    COALESCE(canonical_incident_number, ''), \
                    COALESCE(history->0->'entry'->>'rule_id', ''), \
                    COALESCE(history->0->'entry'->>'scope_key', '') \
                    FROM operator_incident_projection \
                    WHERE valid_to_seq IS NULL AND has_canonical_incident \
                    AND correlation_id IN ({projection_keys})"
    );
    let proj_res = client
        .simple_query(&proj_sql)
        .await
        .map_err(|_| String::from("canonical_incident_projection_read_failed"))?;
    let mut existing = Vec::with_capacity(proj_res.rows.len());
    for row in &proj_res.rows {
        let cell = |idx: usize| -> String {
            row.get(idx)
                .and_then(|v| v.as_deref())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let corr = cell(0);
        if !corr.is_empty() {
            existing.push(ExistingCanonicalProjection {
                correlation_id: corr,
                projected_state: cell(1),
                canonical_incident_id: cell(2),
                canonical_incident_number: cell(3),
                rule_id: cell(4),
                scope_key: cell(5),
            });
        }
    }

    let mut scope_to_sub: BTreeMap<String, String> = BTreeMap::new();
    let scope_sql = "SELECT value::text FROM state_kv \
                     WHERE key IN ('operator-projection:operations:scope.effective', 'settings:azure:scope') \
                     LIMIT 4";
    if let Ok(scope_res) = client.simple_query(scope_sql).await {
        for row in &scope_res.rows {
            if let Some(raw) = row.first().and_then(|v| v.as_deref()) {
                if let Ok(val) = serde_json::from_str::<Value>(raw) {
                    collect_scope_subscriptions(&val, &mut scope_to_sub);
                }
            }
        }
    }
    let _ = client.terminate().await;

    let plan = build_canonical_incident_plan(
        &findings,
        &existing,
        &scope_to_sub,
        MAX_AUTO_CANONICAL_INCIDENTS,
    );

    let mut envelopes: Vec<PantheonEnvelope> =
        Vec::with_capacity(plan.to_open.len() + plan.to_resolve.len());
    for grp in &plan.to_open {
        envelopes.push(build_incident_open_envelope(grp, now_iso));
    }
    for proj in &plan.to_resolve {
        envelopes.push(build_incident_resolve_envelope(proj, now_iso));
    }
    Ok(envelopes)
}
