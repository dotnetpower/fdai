// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sizes, redundancy and single security rules come back as they were.

use super::*;

#[tokio::test]
async fn an_app_gets_half_its_size_and_the_same_one_back() {
    let app = json!({"properties": {
        "provisioningState": "Succeeded", "workloadProfileName": "Consumption",
        "configuration": {"activeRevisionsMode": "Single"},
        "template": {"scale": {"minReplicas": 1}, "containers": [{"name": "web", "image": "shop:1",
            "env": [{"name": "MODE", "value": "a"}], "resources": {"cpu": 1.0, "memory": "2Gi"}}]},
    }});
    let (changed, restored) = there_and_back("remediate.right-size", APP, Value::Null, app.clone()).await;
    let only = &changed["properties"]["template"]["containers"][0];
    assert_eq!(only["resources"], json!({"cpu": 0.5, "memory": "1Gi"}));
    assert_eq!((&only["image"], &only["env"]), (&json!("shop:1"), &app["properties"]["template"]["containers"][0]["env"]));
    assert_eq!(restored["properties"]["template"]["containers"], app["properties"]["template"]["containers"]);

    let plan = json!({"sku": {"name": "S1", "capacity": 2}, "properties": {}});
    let (changed, restored) = there_and_back("remediate.right-size", APP_PLAN, Value::Null, plan.clone()).await;
    assert_eq!((&changed["sku"]["capacity"], restored), (&json!(1), plan));
}

#[tokio::test]
async fn databases_are_spread_over_zones_and_return() {
    let action = "remediate.enable-zone-redundancy";
    let database = json!({"sku": {"name": "P1", "tier": "Premium"}, "properties": {"status": "Online", "zoneRedundant": false}});
    let (changed, restored) = there_and_back(action, SQL_DATABASE, Value::Null, database.clone()).await;
    assert_eq!((&changed["properties"]["zoneRedundant"], restored), (&json!(true), database));
    let server = json!({"sku": {"name": "Standard_D2ds_v5", "tier": "GeneralPurpose"},
        "properties": {"state": "Ready", "highAvailability": {"mode": "Disabled", "state": "NotEnabled"}}});
    let (changed, restored) = there_and_back(action, POSTGRES, Value::Null, server.clone()).await;
    assert_eq!((&changed["properties"]["highAvailability"]["mode"], restored), (&json!("ZoneRedundant"), server));
}

#[tokio::test]
async fn one_rule_is_written_or_deleted_and_the_others_stay() {
    let before = security_group();
    let count = before["properties"]["securityRules"].as_array().expect("rules").len();
    let rule = json!({"access": "Deny", "direction": "Inbound", "protocol": "Tcp", "priority": 4000,
        "source_address_prefix": "Internet", "source_port_range": "*",
        "destination_address_prefix": "*", "destination_port_range": "8080"});
    let named = json!({"rule_name": "close-8080", "rule": rule});
    let (changed, restored) = there_and_back("ops.upsert-network-rule", NSG, named, before.clone()).await;
    let rules = changed["properties"]["securityRules"].as_array().expect("rules");
    assert_eq!((rules.len(), &rules[count]["properties"]["access"]), (count + 1, &json!("Deny")));
    assert_eq!(rules[..count], before["properties"]["securityRules"].as_array().expect("rules")[..]);
    assert_eq!(restored["properties"]["securityRules"], before["properties"]["securityRules"]);

    let last = before["properties"]["securityRules"][count - 1]["name"].clone();
    let (changed, restored) = there_and_back("ops.delete-network-rule", NSG, json!({"rule_name": last}), before).await;
    assert_eq!(changed["properties"]["securityRules"].as_array().expect("rules").len(), count - 1);
    assert_eq!(restored["properties"]["securityRules"][count - 1]["name"], last);
}

#[tokio::test]
async fn a_failover_whose_answer_was_lost_is_never_sent_again() {
    let lab = Lab::new().await;
    let healthy = server("Healthy", &json!("1"), &json!("2"));
    let request =
        lab.approved("ops.failover-primary", POSTGRES, Value::Null, healthy.clone()).await;
    let (status, first) = lab.call("execute", request.clone()).await;
    assert_eq!(status, 202, "{first}");
    // The server looks as before, so nobody can tell whether the failover will still happen.
    *lab.azure.resource.lock().expect("resource") = healthy;
    assert_eq!(lab.call("execute", request.clone()).await.0, 202);
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);
    // After the time limit, the independent observer decides.
    let Store::Memory(memory) = &*lab.state.store else { panic!("memory store") };
    let id = first["execution_id"].as_str().expect("id");
    memory.lock().expect("memory").values.get_mut(&format!("isolated-executor:exec:{id}"))
        .expect("record")["dispatched_at_s"] = json!(1);
    let (status, handed_over) = lab.call("execute", request).await;
    assert_eq!((status, &handed_over["status"]), (200, &json!(AWAITING_VERIFICATION)));
    assert!(handed_over["stopped_by"].as_str().is_some_and(|by| by.starts_with("time_box_exceeded")));
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);
}

/// The zones of a server show the change minutes before Azure's own work on it ends.
#[tokio::test]
async fn a_failover_that_azure_turned_away_goes_out_again_also_as_the_undo() {
    let lab = Lab::new().await;
    let sent = || lab.azure.changes.load(Ordering::SeqCst);
    let healthy = server("Healthy", &json!("1"), &json!("2"));
    let request = lab.approved("ops.failover-primary", POSTGRES, Value::Null, healthy.clone()).await;
    lab.azure.busy.store(1, Ordering::SeqCst);
    assert_eq!((lab.call("execute", request.clone()).await.0, sent()), (502, 0));
    assert_eq!((lab.call("execute", request.clone()).await.0, sent()), (202, 1));
    let changed = server("Healthy", &json!("2"), &json!("1"));
    *lab.azure.resource.lock().expect("resource") = changed.clone();
    let (_, done) = lab.call("execute", request).await;
    assert_eq!(done["status"], AWAITING_VERIFICATION, "{done}");

    let order = lab.order_rollback(&done).await;
    lab.azure.busy.store(2, Ordering::SeqCst);
    for _ in 0..2 {
        assert_eq!((lab.call("rollback", order.clone()).await.0, sent()), (502, 1));
    }
    lab.call("rollback", order.clone()).await;
    assert_eq!(sent(), 2);
    // Azure took this one. The server still looks unchanged, and it must not go out twice.
    *lab.azure.resource.lock().expect("resource") = changed;
    lab.call("rollback", order.clone()).await;
    assert_eq!(sent(), 2);
    *lab.azure.resource.lock().expect("resource") = healthy;
    assert_eq!(lab.call("rollback", order).await.1["status"], "rolled_back");
}
