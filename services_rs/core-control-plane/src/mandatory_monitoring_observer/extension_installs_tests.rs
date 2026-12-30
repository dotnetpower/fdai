// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::mandatory_monitoring_observer::activity_log_direct::activity_event_to_row;
use crate::mandatory_monitoring_observer::collectors::map_activity_rows_to_arm_events;
use crate::mandatory_monitoring_observer::telemetry_source::{KuduGetRequest, SourceFuture};
use fdai_http_runtime::serde_json::json;

const DEFENDER_APP: &str = "8edd93e1-2103-40b4-bd70-6e34e586362d";
const CLUSTER: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.ContainerService/managedClusters/one";
const IDENTITY: &str = "/subscriptions/sub-1/resourcegroups/rg/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-aks";
const NODES: &str = "/subscriptions/sub-1/resourceGroups/rg-nodes/providers/Microsoft.Compute/virtualMachineScaleSets/pool/extensions/AKSLinuxExtension";
const VMSS_WRITE: &str = "Microsoft.Compute/virtualMachineScaleSets/extensions/write";

/// Answers by the end of the path before the query; everything else is missing.
struct Arm(Vec<(&'static str, Value)>);

fn unused<'a, T: Send + 'a>() -> SourceFuture<'a, T> {
    Box::pin(async { Err(String::from("unused")) })
}

impl MandatoryTelemetrySource for Arm {
    fn query_resource_graph<'a>(&'a self, _: &'a [String], _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn query_log_analytics<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> SourceFuture<'a, Vec<Value>> {
        unused()
    }
    fn arm_get<'a>(&'a self, path: &'a str) -> SourceFuture<'a, Value> {
        let name = path.split('?').next().unwrap_or("");
        let reply = self.0.iter().find(|(end, _)| name.ends_with(end)).map(|(_, r)| r.clone());
        Box::pin(async move { reply.ok_or_else(|| String::from("http 404: none")) })
    }
    fn arm_list_appsettings<'a>(&'a self, _: &'a str) -> SourceFuture<'a, Value> {
        unused()
    }
    fn kudu_get<'a>(&'a self, _: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        unused()
    }
}

fn node_agent() -> (&'static str, Value) {
    ("/AKSLinuxExtension", json!({"properties": {"publisher": "Microsoft.AKS", "type": "Compute.AKS.Linux.AKSNode"}}))
}

fn cluster(node_group: &str, identity: &str) -> (&'static str, Value) {
    ("/managedClusters/one", json!({
        "identity": {"userAssignedIdentities": {identity: {}}}, "properties": {"nodeResourceGroup": node_group}
    }))
}

/// One Activity Log record through the same steps as in the fast lane.
async fn is_managed(claims: Value, resource: &str, arm: Vec<(&'static str, Value)>) -> bool {
    let record = json!({
        "eventTimestamp": "2026-06-01T00:00:00Z", "eventDataId": "e-1", "caller": "c-1", "claims": claims,
        "operationName": {"value": VMSS_WRITE}, "status": {"value": "Succeeded"}, "resourceId": resource,
    });
    let row = activity_event_to_row(&record, "sub-1").expect("row");
    let mut ev = map_activity_rows_to_arm_events(&[row], 0).pop().expect("event");
    confirm_install(&Arm(arm), Duration::from_secs(1), &mut ev).await;
    is_managed_extension_install(&ev)
}

#[tokio::test]
async fn an_agent_of_azure_is_confirmed_by_its_installer_and_its_publisher() {
    let own = json!({"idtyp": "app", "appid": "a-1", "xms_mirid": CLUSTER});
    let shared = json!({"idtyp": "app", "appid": "a-1", "xms_mirid": IDENTITY});
    let group = |by: &str| ("/rg-nodes", json!({"managedBy": by}));
    let script = ("/AKSLinuxExtension", json!({"properties": {"publisher": "Microsoft.Azure.Extensions", "type": "CustomScript"}}));

    assert!(is_managed(own.clone(), NODES, vec![node_agent()]).await);
    assert!(is_managed(shared.clone(), NODES, vec![node_agent(), group(CLUSTER), cluster("RG-nodes", IDENTITY)]).await);

    for (why, claims, arm) in [
        ("only the name is right", own.clone(), vec![script]),
        ("the extension is gone or unreadable", own, vec![]),
        ("the group belongs to nobody", shared.clone(), vec![node_agent(), group("")]),
        ("the cluster has other machines", shared.clone(), vec![node_agent(), group(CLUSTER), cluster("other", IDENTITY)]),
        ("the cluster runs as somebody else", shared.clone(), vec![node_agent(), group(CLUSTER), cluster("rg-nodes", "/x")]),
        ("the cluster could not be read", shared, vec![node_agent(), group(CLUSTER)]),
        ("a person", json!({"idtyp": "user", "appid": DEFENDER_APP, "xms_mirid": CLUSTER}), vec![node_agent()]),
        ("a token without a kind", json!({"appid": DEFENDER_APP, "xms_mirid": CLUSTER}), vec![node_agent()]),
    ] {
        assert!(!is_managed(claims, NODES, arm).await, "{why}");
    }
}

#[tokio::test]
async fn an_alert_from_azure_monitor_is_judged_the_same_way() {
    let id = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm/extensions/MDE.Linux";
    let alert = |app: &str, at: &str| json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": {"alertRule": "al-07", "monitorCondition": "Fired", "alertTargetIDs": [id]},
            "alertContext": {
                "operationName": "Microsoft.Compute/virtualMachines/extensions/write", "status": "Succeeded",
                "caller": "c-1", "resourceId": id, "eventTimestamp": at, "subscriptionId": "sub-1",
                // Azure sends the claims as text here.
                "claims": json!({"idtyp": "app", "appid": app}).to_string(),
            }
        }
    });
    let mde = json!({"properties": {"publisher": "Microsoft.Azure.AzureDefenderForServers", "type": "MDE.Linux"}});
    let mut config = crate::mandatory_monitoring_observer::MandatoryMonitoringObserverConfig::from_env();
    config.policy = Default::default();
    let state = MandatoryMonitoringObserverState::new(config).with_telemetry_source(std::sync::Arc::new(Arm(vec![("/MDE.Linux", mde)])));
    let now = 1_780_272_060_000;
    let own = state.ingest_azure_alert_webhook_at(&alert(DEFENDER_APP, "2026-06-01T00:00:00Z"), now).await;
    assert_eq!((own.dispatch_action.as_str(), own.reason.as_str()), ("suppressed", "extension_installed_by_azure_itself"));
    let other = state.ingest_azure_alert_webhook_at(&alert("a-2", "2026-06-01T00:00:30Z"), now).await;
    assert!(other.violated_control_ids.iter().any(|id| id == "fdai.mon.al-07"), "{other:?}");
}
