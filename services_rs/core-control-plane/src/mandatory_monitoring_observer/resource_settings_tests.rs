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
        let _ = known.mark_repeats(&mut events, &none, false);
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
    let _ = known.mark_repeats(&mut batch, &none, false);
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
            let _ = known.mark_repeats(&mut events, &BTreeMap::new(), false);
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
        let _ = known.mark_repeats(&mut events, &BTreeMap::new(), false);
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
        let _ = KnownSettings::default().mark_repeats(&mut events, &snapshot(open_before), false);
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

/// A company policy turns a plan on, and a few minutes later somebody else turns it off again.
#[test]
fn two_writers_in_a_row_are_not_mixed_up() {
    let op = "Microsoft.Security/pricings/write";
    let by = |who: &str, minute: i64| MandatoryArmEvent { caller: String::from(who), ..write(op, minute) };
    let free = json!({"properties": {"pricingTier": "Free"}});
    let judged = |events: &[MandatoryArmEvent]| events.iter().map(|ev| verdict("fdai.mon.al-17", ev)).collect::<Vec<_>>();
    let mut known = KnownSettings::default();
    let mut read = |events: &mut [MandatoryArmEvent], read_minute: i64| {
        mark_replaced(events, &known);
        for ev in events.iter_mut().filter(|ev| needs_resource(ev)) {
            apply_resource(ev, &free);
            ev.request_scalars.insert(String::from(REQ_READ_FROM_RESOURCE), (T0 + read_minute * 60_000).to_string());
        }
        let _ = known.mark_repeats(events, &BTreeMap::new(), false);
    };

    // Both are read after the second write: only the second one is known to have set `Free`.
    for round in [0, 360, 720] {
        let mut events = [by("policy", round), by("guard", round + 3)];
        read(&mut events, round + 5);
        assert_eq!(judged(&events), [Abstained, Violated], "round {round}");
        assert_eq!(events[1].request_scalars[REQ_ALSO_CHANGED_BY], "policy");
        assert!(!has_request_details(&events[0]), "a copy with the request can still be judged");
    }
    // The second record comes later, although the first was read after both writes.
    let mut first = [by("policy", 1080)];
    read(&mut first, 1085);
    let mut second = [by("guard", 1083)];
    read(&mut second, 1090);
    assert_eq!(judged(&second), [Violated]);
    assert_eq!(second[0].request_scalars[REQ_ALSO_CHANGED_BY], "policy");
    // The first record comes later.
    let mut late = [by("policy", 1082)];
    read(&mut late, 1095);
    assert_eq!(judged(&late), [Abstained]);
    // One person who writes the same twice, and another who repeats it much later, change nothing.
    let mut same = [by("guard", 1100), by("GUARD", 1101)];
    read(&mut same, 1105);
    assert_eq!(judged(&same), [Compliant, Compliant]);
    let mut other = [by("somebody", 1200)];
    read(&mut other, 1205);
    assert_eq!(judged(&other), [Compliant]);
}

#[test]
fn a_storage_account_that_leaves_the_defender_plan_is_reported() {
    let op = "Microsoft.Security/defenderForStorageSettings/write";
    let after = |on: bool, own: bool| {
        let mut ev = write(op, 0);
        assert!(needs_resource(&ev));
        apply_resource(&mut ev, &json!({"properties": {"isEnabled": on, "overrideSubscriptionLevelSettings": own}}));
        verdict("fdai.mon.al-17", &ev)
    };
    assert_eq!((after(false, true), after(false, false), after(true, true)), (Violated, Compliant, Compliant));
    assert_eq!(verdict("fdai.mon.al-17", &write(op, 0)), Abstained);
}

#[test]
fn an_action_group_with_a_known_maker_is_still_read() {
    let mut ev = write("Microsoft.Insights/actionGroups/write", 0);
    ev.request_scalars.insert(String::from(REQ_INSTALLER_APP_ID), String::from("maker"));
    assert!(needs_resource(&ev));
    apply_resource(&mut ev, &json!({"properties": {"enabled": true}}));
    assert_eq!(ev.is_enabled_after, Some(true));
    assert_eq!(ev.request_scalars[REQ_INSTALLER_APP_ID], "maker");
}

/// Azure can record the write in between after the later one.
#[test]
fn a_late_record_brings_back_the_write_that_looked_like_a_repetition() {
    let op = "Microsoft.Security/pricings/write";
    let set = |who: &str, minute: i64, tier: &str| MandatoryArmEvent {
        caller: String::from(who),
        pricing_tier: String::from(tier),
        ..write(op, minute)
    };
    let none = BTreeMap::new();
    let first = |known: &mut KnownSettings| {
        assert!(known.mark_repeats(&mut [set("guard", 0, "Free")], &none, false).is_empty());
        let mut later = [set("guard", 360, "Free")];
        assert!(known.mark_repeats(&mut later, &none, false).is_empty());
        assert_eq!(verdict("fdai.mon.al-17", &later[0]), Compliant, "it looks like a repetition");
    };
    // The late record says what it set, or it was overwritten before it could be read.
    let unread = {
        let mut ev = set("policy", 357, "");
        ev.request_scalars.insert(String::from(REQ_REPLACED_BEFORE_READ), String::from("true"));
        ev
    };
    for late in [set("policy", 357, "Standard"), unread] {
        let mut known = KnownSettings::default();
        first(&mut known);
        // The state is saved and read again in between.
        let saved = fdai_http_runtime::serde_json::to_value(&known).unwrap();
        let mut known: KnownSettings = fdai_http_runtime::serde_json::from_value(saved).unwrap();
        let again = known.mark_repeats(&mut [late.clone()], &none, false);
        assert_eq!(again.len(), 1);
        assert_eq!((again[0].caller.as_str(), again[0].timestamp_ms), ("guard", T0 + 360 * 60_000));
        assert_eq!(verdict("fdai.mon.al-17", &again[0]), Violated);
        assert_eq!(again[0].request_scalars[REQ_ALSO_CHANGED_BY], "policy");
        assert!(known.mark_repeats(&mut [late], &none, false).is_empty(), "told once");
        assert!(known.mark_repeats(&mut [set("other", 356, "Standard")], &none, false).is_empty(), "also for a second late record");
    }
    // Late records that change nothing: the same setting, or from before the last change.
    let mut known = KnownSettings::default();
    first(&mut known);
    assert!(known.mark_repeats(&mut [set("policy", 200, "Free"), set("policy", -5, "Standard")], &none, false).is_empty());
    // A write that was alerted itself is not told again.
    let mut known = KnownSettings::default();
    let _ = known.mark_repeats(&mut [set("guard", 0, "Standard"), set("guard", 5, "Free")], &none, false);
    assert!(known.mark_repeats(&mut [set("policy", 3, "Standard")], &none, false).is_empty());
}

/// Writes of one storage account as `(minute, access, account)`, judged in the given batches. Returns the
/// minutes that were found as an opening, in the order of the findings.
fn openings(batches: &[&[(i64, &str, &str)]]) -> Vec<i64> {
    let none = BTreeMap::new();
    let mut known = KnownSettings::default();
    let mut found = Vec::new();
    for (i, batch) in batches.iter().enumerate() {
        let mut events: Vec<_> = batch
            .iter()
            .map(|(minute, access, who)| MandatoryArmEvent {
                caller: String::from(*who),
                public_network_access: String::from(*access),
                ..write("Microsoft.Storage/storageAccounts/write", *minute)
            })
            .collect();
        // The first batch is from before the stop.
        let is_missing = i > 0;
        let again = known.mark_repeats(&mut events, &none, is_missing);
        found.extend(events.iter().chain(&again).filter(|ev| verdict("fdai.mon.al-10", ev) == Violated).map(|ev| (ev.timestamp_ms - T0) / 60_000));
        // What is known is saved between two cycles.
        known = fdai_http_runtime::serde_json::from_value(fdai_http_runtime::serde_json::to_value(&known).unwrap()).unwrap();
    }
    found
}

#[test]
fn openings_are_found_once_when_the_past_is_read_after_the_present() {
    const A: &str = "a@example.com";
    let (on, off) = ("Enabled", "Disabled");
    // Nothing changed at all.
    assert_eq!(openings(&[&[(0, on, A)], &[(300, on, A)], &[(100, on, A)], &[(200, on, A)]]), [0]);
    // Closed in the missed time and opened again by the write that looked like a repetition.
    assert_eq!(openings(&[&[(0, on, A)], &[(300, on, A)], &[(100, off, A)], &[(200, off, A)]]), [0, 300]);
    // Closed and opened again before it, so the newest write is a repetition after all.
    assert_eq!(openings(&[&[(0, on, A)], &[(300, on, A)], &[(100, off, A), (200, on, A)], &[]]), [0, 200]);
    // Open for an hour in the missed time only.
    assert_eq!(openings(&[&[(0, off, A)], &[(300, off, A)], &[(100, on, A)], &[(200, off, A)]]), [100]);
    // Opened twice in the missed time.
    assert_eq!(openings(&[&[(0, off, A)], &[(300, off, A)], &[(100, on, A), (150, off, A)], &[(200, on, A), (250, on, A)]]), [100, 200]);
    // The overlap returns nothing new: a change that was judged stays judged.
    assert_eq!(openings(&[&[(0, off, A)], &[(300, on, A)], &[(100, off, A)], &[(200, off, A)]]), [300]);
}

#[test]
fn a_resource_that_leaves_the_protection_is_reported() {
    let id = |rest: &str| format!("/subscriptions/sub-1/resourceGroups/rg/providers/{rest}");
    let at = |operation: &str, resource: &str| MandatoryArmEvent { resource_id: id(resource), ..write(operation, 0) };
    let after = |ev: &MandatoryArmEvent, properties: Value| {
        let mut ev = ev.clone();
        assert!(needs_resource(&ev), "{}", ev.operation);
        apply_resource(&mut ev, &json!({"properties": properties}));
        verdict("fdai.mon.al-17", &ev)
    };
    let atp = "Microsoft.Security/advancedThreatProtectionSettings/write";
    let cosmos = at(atp, "Microsoft.DocumentDB/databaseAccounts/db/providers/Microsoft.Security/advancedThreatProtectionSettings/current");
    assert_eq!((after(&cosmos, json!({"isEnabled": false})), after(&cosmos, json!({"isEnabled": true}))), (Violated, Compliant));
    assert!(resource_path(&cosmos).unwrap().ends_with("/advancedthreatprotectionsettings/current?api-version=2019-01-01"));

    // The older setting of a storage account says nothing, so the newer one is read.
    let store = at(atp, "Microsoft.Storage/storageAccounts/st/providers/Microsoft.Security/advancedThreatProtectionSettings/current");
    assert!(resource_path(&store).unwrap().ends_with("/st/providers/microsoft.security/defenderforstoragesettings/current?api-version=2022-12-01-preview"));
    let own = |on: bool, own: bool| json!({"isEnabled": on, "overrideSubscriptionLevelSettings": own});
    assert_eq!((after(&store, own(false, false)), after(&store, own(true, true)), after(&store, own(false, true))), (Compliant, Compliant, Violated));
    assert_eq!(after(&store, json!({"isEnabled": false})), Abstained);

    for operation in [
        "Microsoft.Sql/servers/advancedThreatProtectionSettings/write",
        "Microsoft.Sql/servers/databases/securityAlertPolicies/write",
        "Microsoft.DBforPostgreSQL/flexibleServers/advancedThreatProtectionSettings/write",
        "Microsoft.Synapse/workspaces/securityAlertPolicies/write",
    ] {
        let ev = at(operation, "Microsoft.Sql/servers/s/x/Default");
        assert_eq!((after(&ev, json!({"state": "Disabled"})), after(&ev, json!({"state": "Enabled"}))), (Violated, Compliant), "{operation}");
        // Defender switches each server together with the plan, which has its own alert.
        let with_app = |app: &str| {
            let mut ev = ev.clone();
            ev.request_scalars.insert(String::from(REQ_INSTALLER_APP_ID), String::from(app));
            after(&ev, json!({"state": "Disabled"}))
        };
        assert_eq!(with_app("4bf1d72f-eee1-495f-b12c-2e60a0cc3a5a"), Compliant);
        assert_eq!(with_app("00000000-0000-0000-0000-000000000001"), Violated);
    }
    // `state` means something else for a server.
    let mut server = at("Microsoft.DBforPostgreSQL/flexibleServers/write", "Microsoft.DBforPostgreSQL/flexibleServers/pg");
    apply_resource(&mut server, &json!({"properties": {"state": "Disabled", "network": {"publicNetworkAccess": "Disabled"}}}));
    assert_eq!(verdict("fdai.mon.al-17", &server), verdict("fdai.mon.al-17", &write("Microsoft.Web/sites/write", 0)));
    assert!(!server.request_scalars.values().any(|v| v == "Disabled"));
}
