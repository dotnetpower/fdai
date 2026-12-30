// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::super::arg_and_kudu::{diff_arg_snapshots_to_infra_deltas, PAAS_QUERY_GENERATION};
use super::*;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring, MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
};
use fdai_http_runtime::serde_json::json;
use MandatoryEvaluationStatus::{Abstained, Compliant, Violated};

const T0: i64 = 1_790_000_000_000;

fn write(operation: &str, minute: i64) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: T0 + minute * 60_000,
        subscription_id: String::from("sub-1"),
        caller: String::from("someone@example.com"),
        operation: operation.to_string(),
        resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/P/t/Name"),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    }
}

fn verdict(control: &str, ev: &MandatoryArmEvent) -> MandatoryEvaluationStatus {
    let input = MandatoryMonitoringInput { now_ms: ev.timestamp_ms, arm_events: vec![ev.clone()], ..Default::default() };
    evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default()).control_statuses[control]
}

#[test]
fn a_write_without_a_recorded_request_is_judged_from_the_resource() {
    let open = json!({"properties": {"publicNetworkAccess": "Enabled"}});
    let closed = json!({"properties": {"publicNetworkAccess": "Disabled", "networkAcls": {"defaultAction": "Allow"}}});
    let selected = json!({"properties": {"networkAcls": {"defaultAction": "Deny"}}});
    let never_restricted = json!({"location": "koreacentral", "properties": {"sku": {}}});
    for (control, operation, resource, expected) in [
        ("fdai.mon.al-10", "Microsoft.KeyVault/vaults/write", &open, Violated),
        ("fdai.mon.al-10", "Microsoft.KeyVault/vaults/write", &closed, Compliant),
        ("fdai.mon.al-10", "Microsoft.KeyVault/vaults/write", &selected, Compliant),
        ("fdai.mon.al-10", "Microsoft.KeyVault/vaults/write", &never_restricted, Violated),
        ("fdai.mon.al-10", "Microsoft.CognitiveServices/accounts/write", &closed, Compliant),
        (
            "fdai.mon.al-10",
            "Microsoft.DBforPostgreSQL/flexibleServers/write",
            &json!({"properties": {"network": {"publicNetworkAccess": "Disabled"}}}),
            Compliant,
        ),
        (
            "fdai.mon.al-10",
            "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules/write",
            &json!({"properties": {"startIpAddress": "203.0.113.4", "endIpAddress": "203.0.113.4"}}),
            Compliant,
        ),
        ("fdai.mon.al-14", "Microsoft.Insights/actionGroups/write", &json!({"properties": {"enabled": false}}), Violated),
        ("fdai.mon.al-17", "Microsoft.Security/pricings/write", &json!({"properties": {"pricingTier": "Free"}}), Violated),
        ("fdai.mon.al-17", "Microsoft.Security/pricings/write", &json!({"properties": {"pricingTier": "Standard"}}), Compliant),
        (
            "fdai.mon.al-31",
            "Microsoft.Compute/virtualMachines/write",
            &json!({"properties": {"hardwareProfile": {"vmSize": "Standard_NC24ads_A100_v4"}}}),
            Violated,
        ),
        (
            "fdai.mon.al-31",
            "Microsoft.Compute/virtualMachines/write",
            &json!({"properties": {"hardwareProfile": {"vmSize": "Standard_B2s"}}}),
            Compliant,
        ),
    ] {
        for status in ["Succeeded", "SuccessNotConfirmed"] {
            let mut ev = MandatoryArmEvent { status: status.to_string(), is_new_resource: true, ..write(operation, 0) };
            assert!(needs_resource(&ev), "{operation}");
            if control != "fdai.mon.al-14" {
                assert_eq!(verdict(control, &ev), Abstained, "{operation} before the read");
            }
            apply_resource(&mut ev, resource);
            assert_eq!(verdict(control, &ev), expected, "{operation} {resource}");
            assert_eq!((ev.caller.as_str(), ev.is_new_resource), ("someone@example.com", true));
        }
    }
    let failed = MandatoryArmEvent { status: String::from("Failed"), ..write("Microsoft.KeyVault/vaults/write", 0) };
    assert!(!needs_resource(&failed), "a refused write changed nothing");
    let mut empty = write("Microsoft.KeyVault/vaults/write", 0);
    apply_resource(&mut empty, &json!({}));
    assert_eq!(verdict("fdai.mon.al-10", &empty), Abstained, "an empty answer proves nothing");
}

#[test]
fn a_repeated_write_is_judged_once_and_every_change_again() {
    let mut known = KnownSettings::default();
    let none = BTreeMap::new();
    let mut judge = |minute: i64, access: &str, new: bool| {
        let mut ev = write("Microsoft.Storage/storageAccounts/write", minute);
        ev.public_network_access = access.to_string();
        ev.is_new_resource = new;
        let mut events = [ev];
        known.mark_repeats(&mut events, &none);
        verdict("fdai.mon.al-10", &events[0])
    };
    assert_eq!(judge(0, "Enabled", false), Violated);
    assert_eq!(judge(30, "Enabled", false), Compliant, "nothing changed");
    assert_eq!(judge(60, "Disabled", false), Compliant);
    assert_eq!(judge(90, "Enabled", false), Violated, "opened again");
    assert_eq!(judge(120, "Enabled", true), Violated, "a new resource under the old name");
    assert_eq!(judge(10, "Enabled", false), Violated, "an older record that arrives late");
    assert_eq!(judge(150, "Enabled", false), Compliant);
    assert_eq!(judge(180, "", false), Abstained, "unknown settings are never a repeat");

    // Order inside one batch is the order of time, not of the list.
    let mut batch = [write("Microsoft.Storage/storageAccounts/write", 220), write("Microsoft.Storage/storageAccounts/write", 210)];
    batch[0].public_network_access = String::from("Enabled");
    batch[1].public_network_access = String::from("Disabled");
    known.mark_repeats(&mut batch, &none);
    assert_eq!(verdict("fdai.mon.al-10", &batch[0]), Violated);

    let saved = fdai_http_runtime::serde_json::to_value(&known).unwrap();
    let mut restored = KnownSettings::default();
    restored.hydrate(fdai_http_runtime::serde_json::from_value(saved).unwrap());
    assert_eq!(restored, known);
}

#[test]
fn acts_are_never_treated_as_repeated_settings() {
    let mut known = KnownSettings::default();
    for (control, operation) in [
        ("fdai.mon.al-07", "Microsoft.Compute/virtualMachines/runCommand/action"),
        ("fdai.mon.al-14", "Microsoft.Insights/diagnosticSettings/delete"),
        ("fdai.mon.al-15", "Microsoft.Authorization/policyExemptions/write"),
        ("fdai.mon.al-25", "Microsoft.KeyVault/vaults/accessPolicies/write"),
    ] {
        for minute in [0, 20, 40] {
            let mut events = [write(operation, minute)];
            events[0].location = String::from("koreacentral");
            known.mark_repeats(&mut events, &BTreeMap::new());
            assert_eq!(verdict(control, &events[0]), Violated, "{operation}");
        }
    }
}

#[test]
fn whole_requests_are_compared_without_noise() {
    let op = "Microsoft.Network/networkSecurityGroups/write";
    let group = |ports: &str, etag: &str| {
        let rule = json!({"name": "r", "etag": etag, "properties": {
            "provisioningState": etag, "direction": "Inbound", "access": "Allow",
            "sourceAddressPrefix": "*", "destinationPortRange": ports}});
        json!({"properties": {"securityRules": [rule]}})
    };
    let mut known = KnownSettings::default();
    let mut judge = |minute, resource: Value| {
        let mut events = [write(op, minute)];
        apply_resource(&mut events[0], &resource);
        known.mark_repeats(&mut events, &BTreeMap::new());
        verdict("fdai.mon.al-10", &events[0])
    };
    assert_eq!(judge(0, group("443", "a")), Violated);
    assert_eq!(judge(20, group("443", "b")), Compliant);
    assert_eq!(judge(40, group("22", "b")), Violated, "the source is the same, the open port is not");
    assert!(digest_column("Microsoft.KeyVault/vaults/write", &group("1", "a")).is_none());
}

#[test]
fn a_resource_that_was_open_before_is_not_reported_as_opened() {
    let mut ev = write("Microsoft.KeyVault/vaults/write", 0);
    apply_resource(&mut ev, &json!({"properties": {"publicNetworkAccess": "Enabled"}}));
    let snapshot = |open: bool| {
        let mut s = ArgSecuritySnapshot { paas_query: PAAS_QUERY_GENERATION, ..ArgSecuritySnapshot::default() };
        if open {
            s.paas_public_access_resources.insert(ev.resource_id.to_ascii_uppercase(), String::new());
        }
        BTreeMap::from([(String::from("sub-1"), s)])
    };
    for (open_before, new, expected) in [(true, false, Compliant), (false, false, Violated), (true, true, Violated)] {
        let mut events = [MandatoryArmEvent { is_new_resource: new, ..ev.clone() }];
        KnownSettings::default().mark_repeats(&mut events, &snapshot(open_before));
        assert_eq!(verdict("fdai.mon.al-10", &events[0]), expected);
    }
    // Snapshots of an older query are no evidence that something was opened since.
    let (before, after) = (snapshot(false)["sub-1"].clone(), snapshot(true)["sub-1"].clone());
    let deltas = |prev: &ArgSecuritySnapshot| diff_arg_snapshots_to_infra_deltas(prev, &after, &BTreeMap::new(), T0).len();
    assert_eq!(deltas(&before), 1);
    assert_eq!(deltas(&ArgSecuritySnapshot { paas_query: 0, ..before }), 0);
}

#[test]
fn a_resource_name_with_spaces_can_be_read() {
    let mut ev = write("Microsoft.Insights/actionGroups/write", 0);
    ev.resource_id = String::from("/subscriptions/sub-1/resourceGroups/rg/providers/microsoft.insights/actionGroups/Smart Detection?x");
    let path = resource_path(&ev).unwrap();
    assert!(path.ends_with("/actiongroups/smart%20detection%3Fx?api-version=2023-01-01"), "{path}");
    assert!(super::super::telemetry_source::validate_arm_relative_path(&path).is_ok());
    ev.resource_id = String::from("/subscriptions/sub-1/../x");
    assert!(resource_path(&ev).is_none());
}

/// Azure answers `OK`, not `Created`, for a new web app or slot (seen on 2026-12-29).
#[test]
fn a_new_app_is_told_from_an_updated_one_by_its_creation_time() {
    let app = "/subscriptions/sub-1/resourceGroups/RG/providers/Microsoft.Web/sites/App";
    let slot = format!("{app}/slots/blue");
    let at = |operation: &str, id: &str, minute: i64| MandatoryArmEvent {
        resource_id: id.to_string(),
        ..write(operation, minute)
    };
    let (site_op, slot_op) = ("Microsoft.Web/sites/write", "Microsoft.Web/sites/slots/write");
    let mut events = [
        at(site_op, app, 1),
        at(site_op, app, 3),
        at(slot_op, &slot, 2),
        at(site_op, "/subscriptions/sub-1/resourceGroups/RG/providers/Microsoft.Web/sites/Unread", 1),
    ];
    events[2].status = String::from("Success");
    assert_eq!(
        created_time_path(&events[2]).as_deref(),
        Some("/subscriptions/sub-1/resources?api-version=2021-04-01&$expand=createdTime&$filter=name%20eq%20%27app%2Fblue%27%20and%20resourceType%20eq%20%27Microsoft.Web%2Fsites%2Fslots%27"),
    );
    let created = BTreeMap::from([(app.to_lowercase(), T0), (slot.to_lowercase(), T0 + 90_000)]);
    mark_creations(&mut events, &created);
    assert_eq!(events.each_ref().map(|ev| ev.is_new_resource), [true, false, true, false]);
    assert_eq!(verdict("fdai.mon.al-09", &events[0]), Violated);
    assert_eq!(verdict("fdai.mon.al-09", &events[1]), Compliant);
    assert_eq!(verdict("fdai.mon.al-09", &events[2]), Violated);
    assert!(needs_created_time(&events[3]) && !needs_created_time(&events[1]), "only the unread one is read again");

    let mut old = [at(site_op, app, 60)];
    mark_creations(&mut old, &created);
    assert!(!old[0].is_new_resource, "an update an hour later creates nothing");
}
