// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts from Azure Resource Health, and their end when Azure reports the resource as available or
//! as deleted.
//!
//! An unavailable resource is not always an outage: people stop machines on purpose. Azure says
//! why a resource is unavailable, and only an unplanned cause becomes the alert that may open an
//! incident. An unknown cause stays a sign for a person to check.

use crate::operational_alert_dispatcher::{resolve_open_alerts, whole_alert_id, AlertSeverity, OperationalAlertEvent};
use crate::pantheon_control_loop::incident_promotion::RESOURCE_OUTAGE_KIND;
use crate::standing_alerts::{alerts_of_deleted_resources, keep_standing_alerts, short_name, Sent, Standing};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::Value;
use std::collections::BTreeSet;

const ALERT_SOURCE: &str = "observation_campaign_collectors";
const UNAVAILABLE_KIND: &str = "resource_health_unavailable";
const DEGRADED_KIND: &str = "resource_health_degraded";
const ALERT_KINDS: [&str; 3] = [RESOURCE_OUTAGE_KIND, UNAVAILABLE_KIND, DEGRADED_KIND];

/// The alert of the inventory about the state of a resource, which it reads within seconds.
pub(crate) const INVENTORY_SOURCE: &str = "azure_inventory_observer";
pub(crate) const INVENTORY_KIND: &str = "resource_state_degraded";
const INVENTORY_STOPPED: &str = ":stopped";

/// The health of one resource as Azure reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResourceHealth {
    pub subscription_id: String,
    pub arm_id: String,
    pub state: String,
    pub is_unplanned: bool,
    /// Azure says that a person or their automation asked for this state.
    pub is_requested: bool,
}

impl ResourceHealth {
    pub(crate) fn parse(subscription_id: &str, item: &Value) -> Option<Self> {
        let text = |field: &str| {
            item.pointer(&format!("/properties/{field}"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let state = text("availabilityState");
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let arm_id =
            id.split("/providers/Microsoft.ResourceHealth/availabilityStatuses").next().unwrap_or(id);
        if state.is_empty() || arm_id.is_empty() {
            return None;
        }
        let compact =
            |field: &str| text(field).to_ascii_lowercase().replace([' ', '-', '_'], "");
        let by_customer = ["reasonType", "healthEventCause", "context"]
            .iter()
            .any(|field| matches!(compact(field).as_str(), "userinitiated" | "customerinitiated"));
        let unplanned = ["reasonType", "healthEventCategory"]
            .iter()
            .any(|field| compact(field) == "unplanned");
        Some(Self {
            subscription_id: subscription_id.to_string(),
            arm_id: arm_id.to_string(),
            state,
            is_unplanned: unplanned && !by_customer,
            is_requested: by_customer,
        })
    }

    pub(crate) fn is_available(&self) -> bool {
        self.state.eq_ignore_ascii_case("Available")
    }

    pub(crate) fn is_unavailable(&self) -> bool {
        self.state.eq_ignore_ascii_case("Unavailable")
    }

    pub(crate) fn is_degraded(&self) -> bool {
        self.state.eq_ignore_ascii_case("Degraded")
    }

    /// The alert that this state calls for.
    fn alert_kind(&self) -> Option<&'static str> {
        match (self.is_unavailable(), self.is_unplanned) {
            (true, true) => Some(RESOURCE_OUTAGE_KIND),
            (true, false) => Some(UNAVAILABLE_KIND),
            _ if self.is_degraded() => Some(DEGRADED_KIND),
            _ => None,
        }
    }

    /// Severity, title, cause, and evidence mark of the alert. A machine that somebody stopped is
    /// worth a record, but nothing failed, so it does not look like an outage of unknown cause.
    fn wording(&self) -> (AlertSeverity, &'static str, &'static str, &'static str) {
        if self.is_degraded() {
            let severity = if self.is_requested { AlertSeverity::Low } else { AlertSeverity::High };
            (severity, "Azure Resource Health: degraded", "the resource runs with reduced performance", ":degraded")
        } else if self.is_unplanned {
            (AlertSeverity::High, "Azure Resource Health: unplanned outage", "unplanned", "")
        } else if self.is_requested {
            (AlertSeverity::Low, "Stopped on request, so it is not available", "a person or automation asked for it", ":requested")
        } else {
            (AlertSeverity::High, "Azure ResourceHealth Unavailable (Unavailable)", "planned or unknown", "")
        }
    }

    pub(crate) fn scope(&self) -> String {
        let digest = fdai_contracts::digest::sha256_prefixed_hex(self.subscription_id.as_bytes());
        format!("scope-{}", &digest[7..23])
    }

    /// The ID under which the inventory stores the resource.
    pub(crate) fn resource_ref(&self) -> String {
        let neutral = crate::azure_inventory_observer::to_neutral_id(&self.arm_id);
        if neutral.is_empty() {
            let digest = fdai_contracts::digest::sha256_prefixed_hex(self.arm_id.as_bytes());
            format!("{}/resource-health/{}", self.scope(), &digest[7..19])
        } else {
            neutral
        }
    }
}

/// IDs of the alerts that no longer match what Azure reports. A resource that Azure does not list,
/// or whose state is unknown, proves no recovery.
fn ended_alerts(observed: &[ResourceHealth]) -> BTreeSet<String> {
    observed
        .iter()
        .filter(|health| health.is_available() || health.alert_kind().is_some())
        .flat_map(|health| {
            let (resource, now) = (health.resource_ref(), health.alert_kind());
            ALERT_KINDS
                .into_iter()
                .filter(move |kind| Some(*kind) != now)
                .map(move |kind| whole_alert_id(ALERT_SOURCE, kind, &resource))
        })
        .collect()
}

fn standing(observed: &[ResourceHealth], now_iso: &str) -> Vec<Standing> {
    // Outages come first, so their message is the first to leave.
    let mut affected: Vec<_> =
        observed.iter().filter_map(|health| health.alert_kind().map(|kind| (kind, health))).collect();
    affected.sort_by_key(|(kind, health)| (*kind != RESOURCE_OUTAGE_KIND, health.is_requested));
    affected
        .into_iter()
        .map(|(kind, health)| {
            let (severity, title, cause, mark) = health.wording();
            let digest = fdai_contracts::digest::sha256_prefixed_hex(health.arm_id.as_bytes());
            let state = if health.is_degraded() { "Degraded" } else { "Unavailable" };
            let event = OperationalAlertEvent {
                source: String::from(ALERT_SOURCE),
                alert_kind: String::from(kind),
                severity,
                subscription_id: health.scope(),
                resource_id: health.resource_ref(),
                title: String::from(title),
                summary: format!("Resource reported {state} from Microsoft.ResourceHealth (cause: {cause})"),
                recommended_guard: Some(String::from("azure_health_probe_and_availability_alert")),
                evidence_digest: format!("rh:{}{mark}", &digest[7..23]),
                observed_at: now_iso.to_string(),
            };
            // Azure moves the time of the last change with every read, so it says nothing about a new outage.
            let group_title = match kind {
                RESOURCE_OUTAGE_KIND => "Azure Resource Health: unplanned outages",
                DEGRADED_KIND => "Azure Resource Health: degraded resources",
                _ if health.is_requested => "Resources stopped on request",
                _ => "Azure Resource Health: unavailable resources",
            };
            let line = short_name(&event.resource_id);
            Standing { event, part: String::new(), occurrence: None, reach: Vec::new(), group_title, line }
        })
        .collect()
}

/// Raises one alert for every resource that is down or impaired, ends the alerts of recovered and of
/// deleted ones, and returns those that people get now.
pub(crate) async fn apply_resource_health(
    client: &mut PgWireClient,
    observed: &[ResourceHealth],
    now_iso: &str,
) -> Result<Vec<Sent>, String> {
    let mut ended = ended_alerts(observed);
    // Azure stops listing a deleted resource, so its alert would stay open for ever.
    let listed: BTreeSet<String> = observed
        .iter()
        .flat_map(|health| ALERT_KINDS.map(|kind| whole_alert_id(ALERT_SOURCE, kind, &health.resource_ref())))
        .collect();
    match alerts_of_deleted_resources(client, ALERT_SOURCE, &ALERT_KINDS).await {
        Ok(deleted) => ended.extend(deleted.into_iter().filter(|id| !listed.contains(id))),
        Err(error) => eprintln!("[resource-health] deleted resources not read: {error}"),
    }
    let sent =
        keep_standing_alerts(client, ALERT_SOURCE, &ALERT_KINDS, standing(observed, now_iso), |id, _| ended.contains(id)).await?;
    // Resource Health also says why a machine stopped, so its alert replaces the one of the inventory.
    let mut told = BTreeSet::new();
    for health in observed.iter().filter(|health| health.is_unavailable()) {
        let resource = health.resource_ref();
        if is_told_by_resource_health(client, &resource).await {
            told.insert(whole_alert_id(INVENTORY_SOURCE, INVENTORY_KIND, &resource));
        }
    }
    if !told.is_empty() {
        let is_over = |id: &str, evidence: &str| told.contains(id) && evidence.ends_with(INVENTORY_STOPPED);
        resolve_open_alerts(client, INVENTORY_SOURCE, INVENTORY_KIND, is_over).await?;
    }
    Ok(sent)
}

/// Whether an alert is open that says that the resource is not available. An error counts as no.
pub(crate) async fn is_told_by_resource_health(client: &mut PgWireClient, resource: &str) -> bool {
    let keys: Vec<String> = [RESOURCE_OUTAGE_KIND, UNAVAILABLE_KIND]
        .iter()
        .map(|kind| pg_quote_literal(&format!("runtime:operational-alert:{}", whole_alert_id(ALERT_SOURCE, kind, resource))))
        .collect();
    let sql = format!(
        "SELECT 1 FROM state_kv WHERE key IN ({}) AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') LIMIT 1",
        keys.join(",")
    );
    client.simple_query(&sql).await.is_ok_and(|found| !found.rows.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    fn health(name: &str, properties: Value) -> ResourceHealth {
        let id = format!(
            "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/\
             Microsoft.Compute/virtualMachines/{name}/providers/Microsoft.ResourceHealth/\
             availabilityStatuses/current"
        );
        ResourceHealth::parse(
            "00000000-0000-0000-0000-000000000001",
            &json!({"id": id, "properties": properties}),
        )
        .unwrap()
    }

    #[test]
    fn only_an_unplanned_cause_is_an_outage() {
        let kind = |properties: Value| health("vm", properties).alert_kind();
        let down = |field: &str, value: &str| json!({"availabilityState": "Unavailable", field: value});
        assert_eq!(kind(down("reasonType", "Unplanned")), Some(RESOURCE_OUTAGE_KIND));
        assert_eq!(kind(down("healthEventCategory", "Unplanned")), Some(RESOURCE_OUTAGE_KIND));
        for reason in ["Planned", "User Initiated", "Customer Initiated", ""] {
            assert_eq!(kind(down("reasonType", reason)), Some(UNAVAILABLE_KIND), "{reason}");
        }
        assert_eq!(
            kind(json!({
                "availabilityState": "Unavailable",
                "healthEventCategory": "Unplanned",
                "healthEventCause": "UserInitiated",
            })),
            Some(UNAVAILABLE_KIND)
        );
        assert_eq!(kind(json!({"availabilityState": "Degraded", "reasonType": "Unplanned"})), Some(DEGRADED_KIND));
        assert_eq!(kind(json!({"availabilityState": "Unknown"})), None);
        assert_eq!(kind(json!({"availabilityState": "Available"})), None);
    }

    #[test]
    fn only_a_stop_that_somebody_asked_for_is_a_minor_alert() {
        let severity = |properties: Value| health("vm", properties).wording().0;
        for reason in ["User Initiated", "Customer Initiated", "UserInitiated"] {
            assert_eq!(severity(json!({"availabilityState": "Unavailable", "reasonType": reason})), AlertSeverity::Low);
        }
        for reason in ["Unplanned", "Planned", "", "Something new"] {
            assert_eq!(severity(json!({"availabilityState": "Unavailable", "reasonType": reason})), AlertSeverity::High, "{reason}");
        }
    }

    #[test]
    fn an_alert_ends_only_when_azure_reports_another_state() {
        let ends = |state: &str, reason: &str, kind: &str| {
            let vm = health("vm", json!({"availabilityState": state, "reasonType": reason}));
            ended_alerts(&[vm.clone()]).contains(&whole_alert_id(ALERT_SOURCE, kind, &vm.resource_ref()))
        };
        assert!(ends("Available", "", RESOURCE_OUTAGE_KIND));
        assert!(!ends("Unknown", "", RESOURCE_OUTAGE_KIND));
        assert!(ends("Unavailable", "User Initiated", RESOURCE_OUTAGE_KIND));
        assert!(!ends("Unavailable", "User Initiated", UNAVAILABLE_KIND));
        assert!(ends("Degraded", "Unplanned", RESOURCE_OUTAGE_KIND));
        assert!(ended_alerts(&[]).is_empty());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn every_resource_is_told_once_until_it_recovers_or_gets_worse() {
        use crate::operational_alert_dispatcher::forget_sent_alert;
        crate::test_database::with_test_database(|db| async move {
            let state = |name: &str, state: &str, reason: &str| health(name, json!({"availabilityState": state, "reasonType": reason}));
            let cycle = |observed: Vec<ResourceHealth>| {
                let cfg = db.cfg.clone();
                async move {
                    let mut client = PgWireClient::connect(&cfg).await.expect("connect");
                    let sent = apply_resource_health(&mut client, &observed, "2026-12-24T10:00:00Z").await.expect("cycle");
                    sent.into_iter().map(|sent| sent.event.resource_id.rsplit('/').next().unwrap_or("").to_string()).collect::<Vec<_>>()
                }
            };
            let down = |name: &str| state(name, "Unavailable", "Unplanned");
            assert_eq!(cycle(vec![down("rh-a"), state("rh-b", "Degraded", "")]).await, ["rh-a", "rh-b"]);
            for item in standing(&[down("rh-a"), state("rh-b", "Degraded", "")], "") {
                forget_sent_alert(&item.event, "");
            }
            assert!(cycle(vec![down("rh-a"), state("rh-b", "Degraded", "")]).await.is_empty(), "a restart repeats nothing");
            assert_eq!(cycle(vec![down("rh-a"), down("rh-c")]).await, ["rh-c"], "another resource is another alert");
            assert_eq!(cycle(vec![down("rh-b")]).await, ["rh-b"], "it got worse");

            // A machine that somebody stopped, and that later stays down for an unknown reason.
            assert_eq!(cycle(vec![state("rh-d", "Unavailable", "Customer Initiated")]).await, ["rh-d"]);
            assert_eq!(cycle(vec![state("rh-d", "Unavailable", "")]).await, ["rh-d"]);
            assert!(cycle(vec![state("rh-d", "Unavailable", "Customer Initiated")]).await.is_empty());

            // The inventory saw the stop first. Its alert ends when Azure says why, a failure stays.
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            let inventory = |name: &str, state: &str| {
                let resource_id = health(name, json!({"availabilityState": "Unavailable"})).resource_ref();
                OperationalAlertEvent {
                    source: String::from(INVENTORY_SOURCE),
                    alert_kind: String::from(INVENTORY_KIND),
                    severity: AlertSeverity::Medium,
                    subscription_id: String::from("scope"),
                    resource_id,
                    title: String::from("t"),
                    summary: String::from("s"),
                    recommended_guard: None,
                    evidence_digest: format!("inv-state:x:{state}"),
                    observed_at: String::from("2026-12-24T10:00:00Z"),
                }
            };
            for (name, state) in [("rh-s", "stopped"), ("rh-f", "failed")] {
                crate::operational_alert_dispatcher::dispatch_operational_alert(Some(&mut client), inventory(name, state)).await;
            }
            let stop = |name: &str| state(name, "Unavailable", "Customer Initiated");
            assert!(!is_told_by_resource_health(&mut client, &stop("rh-s").resource_ref()).await);
            assert_eq!(cycle(vec![stop("rh-s"), stop("rh-f")]).await, ["rh-s", "rh-f"]);
            assert!(is_told_by_resource_health(&mut client, &stop("rh-s").resource_ref()).await);
            let open = db.query("SELECT value->>'evidence_digest' FROM state_kv WHERE value->>'category' = 'resource_state_degraded' AND COALESCE(value->>'state', 'open') = 'open'").await;
            assert_eq!(open, [["inv-state:x:failed"]]);
            assert!(cycle(vec![state("rh-s", "Available", ""), state("rh-f", "Available", "")]).await.is_empty());
            assert!(!is_told_by_resource_health(&mut client, &stop("rh-s").resource_ref()).await, "started again");

            // Checked by a person, back, and down again.
            db.query("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%'").await;
            assert!(cycle(vec![down("rh-a")]).await.is_empty());
            assert!(cycle(vec![state("rh-a", "Unknown", "")]).await.is_empty());
            assert!(cycle(vec![state("rh-a", "Available", "")]).await.is_empty());
            assert_eq!(cycle(vec![down("rh-a")]).await, ["rh-a"]);

            // Everything that begins at once is told at once.
            let many: Vec<_> = (0..200).map(|n| down(&format!("rh-many-{n}"))).collect();
            assert_eq!(cycle(many.clone()).await.len(), 200);
            assert!(cycle(many).await.is_empty());
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_alert_ends_with_its_resource_only_when_azure_reported_the_deletion() {
        crate::test_database::with_test_database(|db| async move {
            let vm = |name: &str| health(name, json!({"availabilityState": "Unavailable", "reasonType": "Unplanned"}));
            let names = ["gone-a", "gone-b", "gone-c", "gone-d", "gone-e"];
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            let all: Vec<_> = names.iter().map(|name| vm(name)).collect();
            assert_eq!(apply_resource_health(&mut client, &all, "2026-12-24T10:00:00Z").await.expect("cycle").len(), 5);
            db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
                      VALUES ('Change', 'v1', 'id', '{}'), ('Resource', 'v1', 'id', '{}') ON CONFLICT DO NOTHING").await;
            let delete = |name: &str, time: &str| {
                let change = json!({"type": "arm.resourcechange.delete", "target_resource_id": vm(name).resource_ref(), "effective_at": time});
                format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('change-{name}', 'Change', '{change}')")
            };
            // Deleted; missing without a record; deleted before the alert; deleted and there again; still listed.
            for (name, time) in [("gone-a", "2026-12-24T10:05:00Z"), ("gone-c", "2026-12-24T09:00:00Z"), ("gone-d", "2026-12-24T10:05:00Z"), ("gone-e", "2026-12-24T10:05:00Z")] {
                db.query(&delete(name, time)).await;
            }
            db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{}', 'Resource', '{{}}')", vm("gone-d").resource_ref())).await;
            let sent = apply_resource_health(&mut client, &[health("gone-e", json!({"availabilityState": "Unknown"}))], "2026-12-24T10:10:00Z").await;
            assert!(sent.expect("cycle").is_empty());
            let ended = db.query("SELECT value->>'resource' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = 'resolved'").await;
            assert_eq!(ended.len(), 1, "{ended:?}");
            assert!(format!("{ended:?}").contains("gone-a"));
        })
        .await;
    }
}
