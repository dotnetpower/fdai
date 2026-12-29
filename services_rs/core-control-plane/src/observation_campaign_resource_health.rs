//! Alerts from Azure Resource Health, and their end when Azure reports the resource as available.
//!
//! An unavailable resource is not always an outage: people stop machines on purpose. Azure says
//! why a resource is unavailable, and only an unplanned cause becomes the alert that may open an
//! incident. An unknown cause stays a sign for a person to check.

use crate::operational_alert_dispatcher::{
    dispatch_operational_alert, resolve_persisted_operational_alert, AlertSeverity,
    OperationalAlertEvent,
};
use crate::pantheon_control_loop::incident_promotion::RESOURCE_OUTAGE_KIND;
use fdai_http_runtime::pg_adapter::PgWireClient;
use fdai_http_runtime::serde_json::Value;
use std::collections::BTreeMap;

const ALERT_SOURCE: &str = "observation_campaign_collectors";
const UNAVAILABLE_KIND: &str = "resource_health_unavailable";
/// Alerts that one cycle raises.
const MAX_ALERTS_PER_CYCLE: usize = 64;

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

    /// The alert that this state calls for.
    fn alert_kind(&self) -> Option<&'static str> {
        match (self.is_unavailable(), self.is_unplanned) {
            (true, true) => Some(RESOURCE_OUTAGE_KIND),
            (true, false) => Some(UNAVAILABLE_KIND),
            _ => None,
        }
    }

    /// Severity, title, cause, and evidence mark of the alert. A machine that somebody stopped is
    /// worth a record, but nothing failed, so it does not look like an outage of unknown cause.
    fn wording(&self) -> (AlertSeverity, &'static str, &'static str, &'static str) {
        if self.is_unplanned {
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

/// Alerts, as `(resource_ref, kind)`, that no longer match what Azure reports. A resource that
/// Azure does not list, or whose state is unknown, proves no recovery.
fn ended_alerts(open: &[(String, String)], observed: &[ResourceHealth]) -> Vec<(String, String)> {
    if open.is_empty() {
        return Vec::new();
    }
    let now: BTreeMap<String, Option<&'static str>> = observed
        .iter()
        .filter(|health| health.is_available() || health.is_unavailable())
        .map(|health| (health.resource_ref(), health.alert_kind()))
        .collect();
    open.iter()
        .filter(|(resource, kind)| {
            now.get(resource).is_some_and(|current| *current != Some(kind.as_str()))
        })
        .cloned()
        .collect()
}

/// Raises an alert for every unavailable resource, and ends the alerts of recovered ones.
pub(crate) async fn apply_resource_health(
    client: &mut PgWireClient,
    observed: &[ResourceHealth],
    now_iso: &str,
) {
    let open_sql = format!(
        "SELECT value->>'resource_ref', value->>'category' FROM state_kv \
         WHERE key LIKE 'runtime:operational-alert:%' AND value->>'source_table' = '{ALERT_SOURCE}' \
           AND value->>'category' IN ('{UNAVAILABLE_KIND}', '{RESOURCE_OUTAGE_KIND}') \
           AND COALESCE(value->>'state', 'open') <> 'resolved'"
    );
    match client.simple_query(&open_sql).await {
        Ok(result) => {
            let open: Vec<(String, String)> = result
                .rows
                .iter()
                .filter_map(|row| Some((row.first()?.clone()?, row.get(1)?.clone()?)))
                .collect();
            for (resource, kind) in ended_alerts(&open, observed) {
                if let Err(error) =
                    resolve_persisted_operational_alert(client, ALERT_SOURCE, &kind, &resource).await
                {
                    eprintln!("[observation-campaign] resource health alert not ended: {error}");
                }
            }
        }
        Err(error) => eprintln!("[observation-campaign] resource health alerts not read: {error}"),
    }
    // Outages come first, so the bound never drops one in favor of a machine that somebody stopped.
    let mut unavailable: Vec<_> = observed
        .iter()
        .filter_map(|health| health.alert_kind().map(|kind| (kind, health)))
        .collect();
    unavailable.sort_by_key(|(kind, health)| (*kind != RESOURCE_OUTAGE_KIND, health.is_requested));
    for (kind, health) in unavailable.into_iter().take(MAX_ALERTS_PER_CYCLE) {
        let resource_id = health.resource_ref();
        let (severity, title, cause, mark) = health.wording();
        let digest = fdai_contracts::digest::sha256_prefixed_hex(health.arm_id.as_bytes());
        let _ = dispatch_operational_alert(
            Some(&mut *client),
            OperationalAlertEvent {
                source: String::from(ALERT_SOURCE),
                alert_kind: String::from(kind),
                severity,
                subscription_id: health.scope(),
                resource_id,
                title: String::from(title),
                summary: format!(
                    "Resource reported Unavailable from Microsoft.ResourceHealth (cause: {cause})"
                ),
                recommended_guard: Some(String::from("azure_health_probe_and_availability_alert")),
                evidence_digest: format!("rh:{}{mark}", &digest[7..23]),
                observed_at: now_iso.to_string(),
            },
        )
        .await;
    }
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
        assert_eq!(kind(json!({"availabilityState": "Degraded", "reasonType": "Unplanned"})), None);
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
        let vm = health("vm", json!({"availabilityState": "Available"}));
        let open = |kind: &str| vec![(vm.resource_ref(), kind.to_string())];
        assert_eq!(ended_alerts(&open(RESOURCE_OUTAGE_KIND), &[vm.clone()]).len(), 1);
        assert!(ended_alerts(&open(RESOURCE_OUTAGE_KIND), &[]).is_empty());

        let unknown = health("vm", json!({"availabilityState": "Unknown"}));
        assert!(ended_alerts(&open(RESOURCE_OUTAGE_KIND), &[unknown]).is_empty());

        let stopped =
            health("vm", json!({"availabilityState": "Unavailable", "reasonType": "User Initiated"}));
        assert_eq!(ended_alerts(&open(RESOURCE_OUTAGE_KIND), &[stopped.clone()]).len(), 1);
        assert!(ended_alerts(&open(UNAVAILABLE_KIND), &[stopped]).is_empty());
    }
}
