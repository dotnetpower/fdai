//! SRP Submodule `azure_inventory_observer::delta_changes`:
//! Consumes Azure Resource Graph `resourcechanges` delta rows (`RESOURCE_CHANGES_DELTA_KQL`)
//! into first-class `Change` ontology nodes (`change_targets_resource` links strictly when the
//! target exists -> zero dangling links), `azure_telemetry_series` change signals with true
//! `changeTime` valid_at, and normalized changed resource IDs for Huginn ingress relay.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedArmDeltaChange {
    pub neutral_resource_id: String,
    pub scope_prefix: String,
    pub change_type: String,
    pub change_time_iso: String,
}

pub(super) const DEFAULT_ARG_DELTA_MAX_ROWS: usize = 4_096;
pub(super) const MAX_ARG_DELTA_MAX_ROWS: usize = 16_384;

#[must_use]
pub(super) fn resolve_arg_delta_max_rows() -> usize {
    std::env::var("FDAI_ARG_DELTA_MAX_ROWS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(DEFAULT_ARG_DELTA_MAX_ROWS, |n| {
            n.clamp(64, MAX_ARG_DELTA_MAX_ROWS)
        })
}

#[must_use]
pub(super) fn parse_arg_delta_change_rows_bounded(
    rows: &[Value],
    fallback_now_iso: &str,
    max_rows: usize,
) -> (Vec<ParsedArmDeltaChange>, usize) {
    let cap = max_rows.clamp(1, MAX_ARG_DELTA_MAX_ROWS);
    let overflow_count = rows.len().saturating_sub(cap);
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
    for row in rows.iter().take(cap) {
        let target_raw = row
            .get("targetResourceId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if target_raw.len() < 20 || !target_raw.to_ascii_lowercase().starts_with("/subscriptions/") {
            continue;
        }
        let neutral_id = to_neutral_id(target_raw);
        if neutral_id.is_empty() {
            continue;
        }
        let scope_prefix = neutral_id
            .split('/')
            .next()
            .unwrap_or("scope-default")
            .to_string();
        let change_type = row
            .get("changeType")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Update")
            .to_ascii_lowercase();
        let change_time_iso = row
            .get("changeTime")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|ts| {
                ts.len() >= 19
                    && ts.len() <= 40
                    && ts.as_bytes()[4] == b'-'
                    && ts.as_bytes()[7] == b'-'
                    && !ts.chars().any(|c| c.is_control() || matches!(c, '\'' | ';' | '\\'))
            })
            .unwrap_or(fallback_now_iso)
            .to_string();
        if seen.insert((neutral_id.clone(), change_type.clone(), change_time_iso.clone())) {
            out.push(ParsedArmDeltaChange {
                neutral_resource_id: neutral_id,
                scope_prefix,
                change_type,
                change_time_iso,
            });
        }
    }
    (out, overflow_count)
}

#[cfg(test)]
#[must_use]
pub(super) fn parse_arg_delta_change_rows(
    rows: &[Value],
    fallback_now_iso: &str,
) -> Vec<ParsedArmDeltaChange> {
    parse_arg_delta_change_rows_bounded(rows, fallback_now_iso, resolve_arg_delta_max_rows()).0
}

fn is_security_critical_arm_resource(neutral_resource_id: &str) -> bool {
    let low = neutral_resource_id.to_ascii_lowercase();
    [
        "roleassignments",
        "roledefinitions",
        "authorization/locks",
        "policyassignments",
        "diagnosticsettings",
        "userassignedidentities",
        "networksecuritygroups",
        "privateendpoints",
        "azurefirewalls",
        "firewallpolicies",
        "keyvault",
        "dbforpostgresql",
        "sql/servers",
        "storageaccounts",
        "cognitiveservices",
        "containerregistries",
        "applicationgateways",
        "frontdoor",
        "managedclusters",
        "virtualmachines/extensions",
        "runcommand",
    ]
    .iter()
    .any(|needle| low.contains(needle))
}

/// Converts high-risk ARM `resourcechanges` deltas (deletions and security-critical resource
/// create/update mutations across 50+ subscriptions) into immediate real-time admin alert signals.
#[must_use]
pub(super) fn build_admin_alerts_from_arg_deltas(
    changes: &[ParsedArmDeltaChange],
) -> Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> {
    let mut alerts = Vec::new();
    for ch in changes {
        let is_delete = ch.change_type.eq_ignore_ascii_case("delete");
        let is_sec_critical = is_security_critical_arm_resource(&ch.neutral_resource_id);
        if !is_delete && !is_sec_critical {
            continue;
        }
        let severity = if is_delete || ch.neutral_resource_id.to_ascii_lowercase().contains("roleassignments") {
            "critical"
        } else {
            "high"
        };
        alerts.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
            dedup_key: format!("arm-delta:{}:{}", ch.change_type, ch.neutral_resource_id),
            source: String::from("azure_inventory_observer"),
            severity: String::from(severity),
            scope: ch.scope_prefix.clone(),
            title: format!(
                "Real-time ARM {} detected on {}",
                ch.change_type.to_ascii_uppercase(),
                ch.neutral_resource_id.rsplit('/').next().unwrap_or("resource")
            ),
            body: format!(
                "ARM resourcechange ({}) observed at {} for {}",
                ch.change_type, ch.change_time_iso, ch.neutral_resource_id
            ),
            recommended_action: if is_delete {
                String::from("verify_deletion_change_ticket_and_restore_if_unplanned")
            } else {
                String::from("inspect_security_posture_delta_and_reconcile_policy")
            },
            requires_hil_approval: true,
        });
    }
    alerts
}

pub(super) async fn persist_arg_delta_changes(
    pg_cfg: &PgConnectionConfig,
    rows: &[Value],
    cycle_seq: u64,
    now_iso: &str,
) -> Vec<String> {
    let max_rows = resolve_arg_delta_max_rows();
    let (parsed, overflow_count) = parse_arg_delta_change_rows_bounded(rows, now_iso, max_rows);
    if parsed.is_empty() && overflow_count == 0 {
        return Vec::new();
    }
    let mut delta_alerts = build_admin_alerts_from_arg_deltas(&parsed);
    if overflow_count > 0 {
        delta_alerts.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
            dedup_key: format!("arm-delta:overflow:cycle-{cycle_seq}"),
            source: String::from("azure_inventory_observer"),
            severity: String::from("critical"),
            scope: String::from("multi-subscription"),
            title: format!("ARM delta burst exceeded batch cap ({overflow_count} rows deferred)"),
            body: format!(
                "Observed {} ARM delta rows exceeding cap {max_rows}; triggering full reconcile to prevent silent drop.",
                rows.len()
            ),
            recommended_action: String::from("trigger_full_inventory_reconcile_and_inspect_burst"),
            requires_hil_approval: false,
        });
    }
    if !delta_alerts.is_empty() {
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&delta_alerts);
    }
    let mut changed_ids = Vec::with_capacity(parsed.len());
    if let Ok(mut client) = PgWireClient::connect(pg_cfg).await {
        for (idx, ch) in parsed.iter().enumerate() {
            let chg_id = format!(
                "change:arg:{cycle_seq}:{idx}:{}",
                &sha256_hex(ch.neutral_resource_id.as_bytes())[..12]
            );
            let props = json!({
                "name": format!("ARM {} {}", ch.change_type, ch.neutral_resource_id.rsplit('/').next().unwrap_or("resource")),
                "type": format!("arm.resourcechange.{}", ch.change_type),
                "target_resource_id": ch.neutral_resource_id,
                "change_type": ch.change_type,
                "effective_at": ch.change_time_iso,
                "source": OBSERVER_SOURCE_IDENTITY,
            });
            let cid_q = pg_quote_literal(&chg_id);
            let props_q = pg_quote_literal(&props.to_string());
            let rid_q = pg_quote_literal(&ch.neutral_resource_id);
            // Insert Change node + change_targets_resource link ONLY when target exists (0 dangling links)
            let sql = format!(
                "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
                 SELECT {cid_q}, 'Change', {props_q}::jsonb, NOW(), NOW() \
                 WHERE EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = {rid_q}) \
                 ON CONFLICT (id) DO NOTHING; \
                 INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
                 SELECT 'change_targets_resource', {cid_q}, r.id, '{{}}'::jsonb \
                 FROM ontology_resource r \
                 WHERE r.id = {rid_q} \
                   AND EXISTS (SELECT 1 FROM ontology_resource c WHERE c.id = {cid_q}) \
                 ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
            );
            let _ = client.simple_query(&sql).await;
            let val = if ch.change_type == "delete" { -1.0 } else { 1.0 };
            crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                &mut client,
                &ch.scope_prefix,
                &ch.neutral_resource_id,
                "arm.resourcechange",
                &format!("arm_change_{}", ch.change_type),
                &ch.change_time_iso,
                val,
                "ok",
                Some(&chg_id),
            )
            .await;
            // Reconcile against approved `change_request` windows; record unmatched changes as
            // `unauthorized_change_finding` (0003_change_management.sql) and emit operational alert.
            let finding_id = format!("unchg:{}", &sha256_hex(chg_id.as_bytes())[..24]);
            let fid_q = pg_quote_literal(&finding_id);
            let sev = if ch.change_type == "delete" { "critical" } else { "high" };
            let sev_q = pg_quote_literal(sev);
            let unchg_sql = format!(
                "INSERT INTO unauthorized_change_finding (finding_id, resource_id, actor_principal, source_feed, severity) \
                 SELECT {fid_q}, {rid_q}, 'azure-arm-delta', 'azure_inventory_observer', {sev_q} \
                 WHERE NOT EXISTS ( \
                     SELECT 1 FROM change_request cr \
                     WHERE cr.state IN ('approved', 'implementing', 'verifying', 'closed') \
                       AND ({rid_q} = cr.target_scope OR {rid_q} LIKE cr.target_scope || '%') \
                 ) \
                 ON CONFLICT (finding_id) DO NOTHING \
                 RETURNING finding_id;"
            );
            let is_unauthorized = client
                .simple_query(&unchg_sql)
                .await
                .is_ok_and(|q| !q.rows.is_empty());
            if is_unauthorized {
                let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                    Some(&mut client),
                    crate::operational_alert_dispatcher::OperationalAlertEvent {
                        source: String::from("azure_inventory_observer"),
                        alert_kind: String::from("unauthorized_change"),
                        severity: if ch.change_type == "delete" {
                            crate::operational_alert_dispatcher::AlertSeverity::Critical
                        } else {
                            crate::operational_alert_dispatcher::AlertSeverity::High
                        },
                        subscription_id: ch.scope_prefix.clone(),
                        resource_id: ch.neutral_resource_id.clone(),
                        title: format!("Unauthorized ARM {} detected", ch.change_type),
                        summary: format!(
                            "Observed ARM {} on {} with no matching approved change_request",
                            ch.change_type, ch.neutral_resource_id
                        ),
                        recommended_guard: Some(String::from("azure_policy_change_gate_and_drift_alert")),
                        evidence_digest: finding_id,
                        observed_at: ch.change_time_iso.clone(),
                    },
                )
                .await;
            }
            changed_ids.push(ch.neutral_resource_id.clone());
        }
        let _ = client.terminate().await;
    }
    changed_ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_changes_parser_extracts_valid_arm_change_time_and_dedups() {
        let rows = vec![
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-1",
                "changeType": "Update",
                "changeTime": "2026-12-09T01:02:03Z"
            }),
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-1",
                "changeType": "Update",
                "changeTime": "2026-12-09T01:02:03Z"
            }),
            json!({
                "targetResourceId": "invalid-ref",
                "changeType": "Delete",
                "changeTime": "2026-12-09T01:02:03Z"
            }),
        ];
        let parsed = parse_arg_delta_change_rows(&rows, "2026-12-09T02:00:00Z");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].change_type, "update");
        assert_eq!(parsed[0].change_time_iso, "2026-12-09T01:02:03Z");
    }

    #[test]
    fn arm_delta_alert_builder_flags_deletions_and_security_critical_mutations_only() {
        let changes = vec![
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-prod/microsoft.compute/virtualmachines/vm-1"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-13T01:00:00Z"),
            },
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-prod/microsoft.compute/virtualmachines/vm-2"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("delete"),
                change_time_iso: String::from("2026-12-13T01:01:00Z"),
            },
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-02/rg-sec/microsoft.network/networksecuritygroups/nsg-edge"),
                scope_prefix: String::from("sub-02"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-13T01:02:00Z"),
            },
        ];
        let alerts = build_admin_alerts_from_arg_deltas(&changes);
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].severity, "critical");
        assert_eq!(alerts[1].severity, "high");
        assert!(alerts.iter().all(|a| a.requires_hil_approval));
    }

    #[test]
    fn delta_changes_parser_does_not_truncate_at_64_for_multi_subscription_bursts() {
        let rows: Vec<Value> = (0..120)
            .map(|i| {
                json!({
                    "targetResourceId": format!(
                        "/subscriptions/00000000-0000-0000-0000-00000000{:04}/resourceGroups/rg-prod/providers/Microsoft.Network/networkSecurityGroups/nsg-{i}",
                        (i % 60) + 1
                    ),
                    "changeType": if i % 5 == 0 { "Delete" } else { "Update" },
                    "changeTime": "2026-12-14T05:00:00Z"
                })
            })
            .collect();
        let (parsed, overflow) =
            parse_arg_delta_change_rows_bounded(&rows, "2026-12-14T05:01:00Z", DEFAULT_ARG_DELTA_MAX_ROWS);
        assert_eq!(overflow, 0);
        assert_eq!(parsed.len(), 120);
        let alerts = build_admin_alerts_from_arg_deltas(&parsed);
        assert_eq!(alerts.len(), 120);

        let (capped, capped_overflow) =
            parse_arg_delta_change_rows_bounded(&rows, "2026-12-14T05:01:00Z", 100);
        assert_eq!(capped.len(), 100);
        assert_eq!(capped_overflow, 20);
    }
}
