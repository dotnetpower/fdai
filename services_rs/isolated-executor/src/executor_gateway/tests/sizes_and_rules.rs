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
