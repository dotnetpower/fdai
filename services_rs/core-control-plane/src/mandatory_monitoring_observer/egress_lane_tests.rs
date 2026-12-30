// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The whole collection cycle with invented networks and firewall records.
#![allow(clippy::expect_used)]

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{EgressWatch, WayOut};

use super::super::firewall_logs::{LA_CLOUD_NGFW_15M_KQL, LA_FIREWALL_15M_KQL, LA_FIREWALL_SYSLOG_15M_KQL};
use super::super::network_egress::{
    holders_kql, ARG_EGRESS_ROUTES_KQL, ARG_FLOW_LOGS_KQL, ARG_EGRESS_SUBNETS_KQL, ARG_OWN_SERVICES_KQL, LA_AZURE_EGRESS_15M_KQL,
    LA_EGRESS_SEEN_15M_KQL,
};
use super::super::virtual_hubs::{ARG_REMOTE_GATEWAYS_KQL, ARG_VIRTUAL_HUBS_KQL};
use super::super::collectors::LA_EGRESS_15M_KQL;
use super::super::flow_log_blobs::tests::{tuple, LOG};
use super::*;

const EX_04: &str = "fdai.mon.ex-04";
const AL_30: &str = "fdai.mon.al-30";
const NET: &str = "/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.network/virtualnetworks/app";
const FIREWALL_VM: &str = "/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.compute/virtualmachines/fw";
const STORAGE: &str = "/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.storage/storageaccounts/mine";
const STEP: i64 = 15 * 60_000;

fn networks(src: &MockSource, names: &[(&str, &str)]) {
    let rows = names
        .iter()
        .map(|(net, prefix)| json!({"network": net, "subnet": "s", "prefix": prefix, "routeTable": "/rt", "delegation": ""}))
        .collect();
    src.set_arg(ARG_EGRESS_SUBNETS_KQL, Ok(rows));
}

fn route(src: &MockSource, kind: &str, hop: &str) {
    let routes = json!([{"properties": {"addressPrefix": "0.0.0.0/0", "nextHopType": kind, "nextHopIpAddress": hop}}]);
    src.set_arg(ARG_EGRESS_ROUTES_KQL, Ok(vec![json!({"id": "/rt", "routes": routes})]));
}

fn behind_a_firewall() -> (Arc<MockSource>, MandatoryMonitoringObserverState) {
    let src = Arc::new(MockSource::default());
    networks(&src, &[(NET, "10.1.0.0/24")]);
    route(&src, "VirtualAppliance", "10.0.0.4");
    let hops = std::iter::once(String::from("10.0.0.4")).collect();
    src.set_arg(
        &holders_kql(&hops),
        Ok(vec![json!({"id": "/nic", "type": "microsoft.network/networkinterfaces", "address": "10.0.0.4", "machine": FIREWALL_VM, "pools": ""})]),
    );
    let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
    (src, state)
}

fn seen(allowed: u64, blocked: u64) -> Value {
    json!({"Kind": "seen", "Source": "10.1.0.8", "Rows": allowed, "Blocked": blocked})
}

#[tokio::test]
async fn a_third_party_firewall_that_records_allowed_traffic_makes_the_network_watched() {
    let (src, state) = behind_a_firewall();
    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![seen(0, 9)]));
    let r = state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    assert_ne!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
    let path = state.egress_state.read().await.paths[0].clone();
    assert_eq!((path.way_out, path.watch, path.guard_id.as_str()), (WayOut::Appliance, EgressWatch::BlockedOnly, FIREWALL_VM));

    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![seen(4, 9)]));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + STEP).await.expect("report");
    assert_eq!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);

    // A quiet quarter of an hour is not a lost connection, a quiet day is.
    src.set_la(LA_FIREWALL_15M_KQL, Ok(Vec::new()));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + 2 * STEP).await.expect("report");
    assert_eq!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + 2 * DAY_MS).await.expect("report");
    assert_ne!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
}

#[tokio::test]
async fn one_recorded_network_does_not_vouch_for_another() {
    let (src, state) = behind_a_firewall();
    networks(&src, &[(NET, "10.1.0.0/24"), (&NET.replace("/app", "/other"), "10.2.0.0/24")]);
    src.set_la(LA_EGRESS_SEEN_15M_KQL, Ok(vec![json!({"Kind": "vnet_flow_log", "Key": NET, "Allowed": 7, "Blocked": 0})]));
    let r = state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    assert_ne!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
    let watches: Vec<EgressWatch> = state.egress_state.read().await.paths.iter().map(|p| p.watch).collect();
    assert_eq!(watches, [EgressWatch::Watched, EgressWatch::Unwatched]);
}

#[tokio::test]
async fn threats_of_the_firewall_raise_an_alert() {
    let (src, state) = behind_a_firewall();
    let row = json!({"Kind": "threat", "Vendor": "Fortinet", "Product": "Fortigate", "Class": "16384", "Activity": "utm:ips signature",
        "Severity": "7", "Act": "detected", "Inside": true, "Source": "10.1.0.9", "Destination": "203.0.113.9", "Rows": 2});
    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![row, seen(4, 0)]));
    let r = state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    assert_eq!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Violated);
}

#[tokio::test]
async fn cloud_ngfw_records_watch_a_network_even_when_the_common_table_fails() {
    let (src, state) = behind_a_firewall();
    src.set_la(LA_FIREWALL_15M_KQL, Err(String::from("LA HTTP 503")));
    src.set_la(LA_CLOUD_NGFW_15M_KQL, Ok(vec![seen(4, 0)]));
    state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    assert_eq!(state.egress_state.read().await.paths[0].watch, EgressWatch::Watched);
}

#[tokio::test]
async fn a_firewall_that_cannot_be_read_is_never_reported_as_watched() {
    let (src, state) = behind_a_firewall();
    let unread = json!({"Kind": "seen", "Source": "10.1.0.8", "Rows": 0, "Blocked": 0, "Unread": 9});
    let product = json!({"Kind": "source", "Vendor": "New Maker", "Product": "Wall", "Flows": 9, "Leaves": 9, "Readable": 0, "Unknown": 9, "Act": "zugelassen"});
    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![unread, product]));
    src.set_la(LA_FIREWALL_SYSLOG_15M_KQL, Ok(vec![json!({"Kind": "syslog", "Vendor": "Cisco", "Rows": 9})]));
    let r = state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    assert_ne!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
    let kept = state.egress_state.read().await.clone();
    assert_eq!(kept.paths[0].watch, EgressWatch::Unreadable);
    let names: Vec<(&str, &str)> = kept.unread.iter().map(|u| (u.source.as_str(), u.reason.as_str())).collect();
    assert_eq!(names, [("Cisco", "syslog"), ("New Maker Wall", "unknown_action")]);

    // Once the words are known, the notice goes away by itself.
    let fixed = json!({"Kind": "source", "Vendor": "New Maker", "Product": "Wall", "Flows": 9, "Leaves": 9, "Readable": 9, "Unknown": 0});
    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![seen(9, 0), fixed]));
    src.set_la(LA_FIREWALL_SYSLOG_15M_KQL, Ok(Vec::new()));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + STEP).await.expect("report");
    assert_ne!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant, "the plain syslog is still unread");
    let left: Vec<String> = state.egress_state.read().await.unread.iter().map(|u| u.source.clone()).collect();
    assert_eq!(left, ["Cisco"]);
    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![seen(9, 0)]));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + STEP + DAY_MS + 60_000).await.expect("report");
    assert_eq!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
}

#[tokio::test]
async fn a_network_of_a_secured_hub_is_behind_the_hub_firewall() {
    let (src, state) = behind_a_firewall();
    let hub = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Network/virtualHubs/h";
    let firewall = "/subscriptions/sub-1/providers/microsoft.network/azurefirewalls/hub";
    src.set_arg(ARG_EGRESS_ROUTES_KQL, Ok(vec![json!({"id": "/rt", "routes": []})]));
    src.set_arg(ARG_REMOTE_GATEWAYS_KQL, Ok(vec![json!({"network": NET})]));
    src.set_arg(ARG_VIRTUAL_HUBS_KQL, Ok(vec![json!({"id": hub})]));
    src.set_arm(&format!("{hub}/hubVirtualNetworkConnections"), Ok(json!({"value": [
        {"properties": {"remoteVirtualNetwork": {"id": NET}, "enableInternetSecurity": true}}]})));
    let intent = format!("{hub}/routingIntent");
    src.set_arm(&intent, Ok(json!({"value": [{"properties": {"routingPolicies": [{"destinations": ["Internet"], "nextHop": firewall}]}}]})));
    state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    let path = state.egress_state.read().await.paths[0].clone();
    assert_eq!((path.way_out, path.guard_id.as_str()), (WayOut::AzureFirewall, firewall));

    src.set_arm(&intent, Err(String::from("ARM HTTP 503")));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + STEP).await.expect("report");
    assert_ne!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated, "a hub that did not answer is no bypass");
    src.set_arm(&intent, Ok(json!({"value": []})));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + 2 * STEP).await.expect("report");
    assert_eq!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated, "the hub no longer sends it to the firewall");
}

#[tokio::test]
async fn deleting_the_firewall_machine_or_going_around_it_is_reported() {
    let (src, state) = behind_a_firewall();
    state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");

    let mut gone = activity_row(&format_iso_utc(T0 + 60_000));
    gone["ResourceId"] = json!(FIREWALL_VM);
    gone["OperationNameValue"] = json!("MICROSOFT.COMPUTE/VIRTUALMACHINES/DELETE");
    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![gone.clone()]));
    let r = state.run_fast_lane_with(src.as_ref(), T0 + 5 * 60_000).await.expect("report");
    assert_eq!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated);

    let (src, state) = behind_a_firewall();
    state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    gone["ResourceId"] = json!(FIREWALL_VM.replace("/fw", "/web"));
    src.set_la(LA_AZURE_ACTIVITY_10M_KQL, Ok(vec![gone]));
    let r = state.run_fast_lane_with(src.as_ref(), T0 + 5 * 60_000).await.expect("report");
    assert_ne!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated, "an ordinary machine");

    // A failed read is not a changed route.
    src.set_arg(ARG_EGRESS_ROUTES_KQL, Err(String::from("ARG HTTP 503")));
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + STEP).await.expect("report");
    assert_ne!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated);
    route(&src, "Internet", "");
    let r = state.run_baseline_lane_with(src.as_ref(), T0 + 2 * STEP).await.expect("report");
    assert_eq!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated);
}

#[tokio::test]
async fn a_large_transfer_to_azure_is_reported_unless_own_storage_received_it() {
    let bytes = 50_u64 * 1024 * 1024 * 1024;
    let row = json!({"Source": "10.1.0.9", "Destination": "20.60.0.1", "ResourceId": NET, "Bytes": bytes,
        "FirstTime": format_iso_utc(T0 - STEP), "LastTime": format_iso_utc(T0)});
    for (received, expected) in [(bytes, false), (1024, true)] {
        let (src, state) = behind_a_firewall();
        src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![seen(4, 0)]));
        src.set_la(LA_AZURE_EGRESS_15M_KQL, Ok(vec![row.clone()]));
        src.set_arg(ARG_OWN_SERVICES_KQL, Ok(vec![json!({"id": STORAGE, "type": "microsoft.storage/storageaccounts", "name": "mine"})]));
        src.set_arm(STORAGE, Ok(json!({"value": [{"name": {"value": "Ingress"}, "timeseries": [
            {"data": [{"timeStamp": format_iso_utc(T0 - STEP), "total": received}]}]}]})));
        let r = state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
        assert_eq!(r.control_statuses[EX_04] == MandatoryEvaluationStatus::Violated, expected, "received {received}");
    }
}

/// The same traffic gives the same answer from the storage account as from a workspace.
#[tokio::test]
async fn a_flow_log_in_storage_is_judged_like_one_in_a_workspace() {
    let at = T0 - 5 * 60_000;
    for (to, bytes) in [("198.51.100.7", 4_000_u64), ("20.60.0.1", 4_000), ("20.60.0.1", 50 * 1024 * 1024 * 1024)] {
        let mut answers = Vec::new();
        for stored in [false, true] {
            let src = Arc::new(MockSource::default());
            networks(&src, &[(NET, "10.1.0.0/24")]);
            route(&src, "Internet", "");
            let state = state_with(MandatoryMonitoringPolicy::default(), src.clone());
            src.set_arg(ARG_FLOW_LOGS_KQL, Ok(vec![json!({"id": LOG, "target": NET, "storage": "/x/logs", "location": "westeurope", "analytics": !stored})]));
            if stored {
                src.flow_files.write(at, "AA", &[tuple(at, "10.1.0.9", to, "O,E", bytes)]);
            } else {
                let row = json!({"Source": "10.1.0.9", "Destination": to, "ResourceId": NET, "Bytes": bytes, "Telemetry": "vnet_flow_log",
                    "FirstTime": format_iso_utc(at), "LastTime": format_iso_utc(at)});
                src.set_la(if to.starts_with("20.") { LA_AZURE_EGRESS_15M_KQL } else { LA_EGRESS_15M_KQL }, Ok(vec![row]));
                src.set_la(LA_EGRESS_SEEN_15M_KQL, Ok(vec![json!({"Kind": "vnet_flow_log", "Key": NET, "Allowed": 1, "Blocked": 0})]));
            }
            let r = state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
            assert_eq!(state.egress_state.read().await.paths[0].watch, EgressWatch::Watched, "stored {stored}");
            let kept = fdai_http_runtime::serde_json::to_string(&*state.source_positions.read().await).expect("json");
            assert!(!kept.contains(to) && !kept.contains("10.1.0.9"));
            answers.push(r.control_statuses[EX_04]);
            // The next cycle does not read the record again.
            let r = state.run_baseline_lane_with(src.as_ref(), T0 + STEP).await.expect("report");
            if stored {
                assert_eq!(r.control_statuses[EX_04], MandatoryEvaluationStatus::Compliant);
            }
        }
        assert_eq!(answers[0], answers[1], "{to} {bytes}");
        assert_eq!(answers[1] == MandatoryEvaluationStatus::Compliant, to.starts_with("20.") && bytes == 4_000);
    }
}

/// What FDAI keeps is one small row per way out. No address, host, or record of traffic is in it.
#[tokio::test]
async fn no_traffic_is_kept() {
    let (src, state) = behind_a_firewall();
    let allowed = json!({"Kind": "allowed", "Vendor": "Fortinet", "Product": "Fortigate", "Act": "accept", "Inside": true,
        "Source": "10.1.0.77", "Destination": "198.51.100.77", "Host": "traffic.example.invalid", "Rows": 1, "Bytes": 10});
    src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![allowed, seen(4, 0)]));
    state.run_baseline_lane_with(src.as_ref(), T0).await.expect("report");
    let mut kept = fdai_http_runtime::serde_json::to_string(&*state.egress_state.read().await).expect("json");
    kept.push_str(&fdai_http_runtime::serde_json::to_string(&*state.source_positions.read().await).expect("json"));
    for word in ["10.1.0.77", "198.51.100.77", "traffic.example.invalid"] {
        assert!(!kept.contains(word), "{word}");
    }
    assert!(kept.len() < 4_000, "{}", kept.len());
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_restart_remembers_the_firewall_and_stores_no_traffic() {
    crate::test_database::with_test_database(|db| async move {
        let now = current_unix_ms();
        let (src, _) = behind_a_firewall();
        let allowed = json!({"Kind": "allowed", "Vendor": "V", "Product": "P", "Act": "accept", "Inside": true,
            "Source": "10.1.0.77", "Destination": "198.51.100.77", "Host": "login.microsoftonline.com", "Rows": 1, "Bytes": 10});
        src.set_la(LA_FIREWALL_15M_KQL, Ok(vec![allowed, seen(4, 0)]));
        let first = super::outage::state_on(db.cfg.clone(), &src);
        assert!(first.hydrate_from_persistence().await);
        first.run_baseline_lane_with(src.as_ref(), now - STEP).await.expect("report");
        drop(first);
        let kept = db.scalar("SELECT string_agg(blob_key || blob_json::text, ' ') FROM mandatory_monitoring_state_blobs").await;
        assert!(kept.contains("egress_paths") && !kept.contains("10.1.0.77") && !kept.contains("198.51.100.77"), "{kept}");

        route(&src, "Internet", "");
        let second = super::outage::state_on(db.cfg.clone(), &src);
        assert!(second.hydrate_from_persistence().await);
        assert!(second.egress_state.read().await.appliance_ids().contains(FIREWALL_VM));
        let r = second.run_baseline_lane_with(src.as_ref(), now).await.expect("report");
        assert_eq!(r.control_statuses[AL_30], MandatoryEvaluationStatus::Violated);
    })
    .await;
}
