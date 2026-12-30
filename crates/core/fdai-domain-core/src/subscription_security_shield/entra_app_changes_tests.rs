// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_contracts::subscription_security::SecurityActivitySignal;
use serde_json::{json, Value};

use super::super::account_creation_burst::{
    classify_account_creation_operation, extract_account_creation_events_from_m365_audits,
};
use super::super::m365_audit_detector::{evaluate_m365_audit_records, parse_m365_audit_record_from_json, M365AuditRecord};

const UPDATE: &str = "Update application \u{2013} Certificates and secrets management ";
const CREATE: &str = "Create application \u{2013} Certificates and secrets management ";
const NOW_MS: i64 = 1_796_600_000_000;

fn list(keys: &[(&str, &str)]) -> String {
    let keys: Vec<String> = keys
        .iter()
        .map(|(id, name)| format!("[KeyIdentifier=0000000{id},KeyType=Password,KeyUsage=Verify,DisplayName={name}]"))
        .collect();
    json!(keys).to_string()
}

fn row(operation: &str, app: &str, properties: Value) -> Value {
    json!({"activityDateTime": "2026-12-07T05:10:00Z", "activityDisplayName": operation, "result": "success",
        "initiatedBy": {"user": {"userPrincipalName": "dev@example.invalid"}},
        "targetResources": [{"id": app, "type": "Application", "displayName": app, "modifiedProperties": properties}]})
}

fn keys(operation: &str, app: &str, old: &str, new: &str) -> M365AuditRecord {
    let properties = json!([{"displayName": "KeyDescription", "oldValue": old, "newValue": new},
        {"displayName": "Included Updated Properties", "oldValue": null, "newValue": "\"KeyDescription\""}]);
    parse_m365_audit_record_from_json(&row(operation, app, properties), NOW_MS)
}

fn found(records: &[M365AuditRecord]) -> Vec<SecurityActivitySignal> {
    evaluate_m365_audit_records(records, NOW_MS).signals
}

#[test]
fn a_key_list_without_a_new_key_is_no_finding() {
    let (one, two) = (list(&[("1", "ci")]), list(&[("1", "ci"), ("2", "tmp-debug")]));
    for (operation, old, new) in [(CREATE, "[]", "[]"), (UPDATE, &*one, "[]"), (UPDATE, &*two, &*one), (UPDATE, &*two, &*two)] {
        // Six applications in a row would be a burst.
        let records: Vec<M365AuditRecord> = (0..6).map(|i| keys(operation, &format!("app-{i}"), old, new)).collect();
        assert!(records.iter().all(M365AuditRecord::adds_no_key), "{operation} {old} {new}");
        assert!(extract_account_creation_events_from_m365_audits(&records, NOW_MS).is_empty());
        assert_eq!(found(&records), vec![], "{operation} {old} {new}");
    }
}

#[test]
fn a_new_key_is_always_found() {
    let (one, two) = (list(&[("1", "ci")]), list(&[("1", "ci"), ("2", "ci-next")]));
    let other = list(&[("2", "ci-next")]);
    for (operation, old, new) in
        [(CREATE, "[]", &*one), (UPDATE, "[]", &*one), (UPDATE, &*one, &*two), (UPDATE, &*one, &*other), (UPDATE, &*two, &*list(&[("3", "x")]))]
    {
        let records: Vec<M365AuditRecord> = (0..6).map(|i| keys(operation, &format!("app-{i}"), old, new)).collect();
        assert!(!records[0].adds_no_key());
        let ids: Vec<String> = found(&records).into_iter().map(|s| s.signal_id).collect();
        assert!(ids.iter().any(|id| id.starts_with("ual-entra-cred-")), "{operation} {old} {new}: {ids:?}");
        assert!(ids.iter().any(|id| id.contains("burst-credential_injection")), "{operation} {old} {new}: {ids:?}");
    }
}

#[test]
fn a_record_that_does_not_tell_its_keys_still_counts() {
    let one = list(&[("1", "ci")]);
    let cut = &one[..one.len() - 4];
    for properties in [
        json!([]),
        json!([{"displayName": "KeyDescription", "oldValue": null, "newValue": null}]),
        json!([{"displayName": "KeyDescription", "oldValue": one, "newValue": cut}]),
        json!([{"displayName": "KeyDescription", "oldValue": "[]", "newValue": "[\"[KeyType=Password]\"]"}]),
        // The key list is unchanged, but another credential of the application is not.
        json!([{"displayName": "KeyDescription", "oldValue": one, "newValue": one},
            {"displayName": "FederatedIdentityCredentials", "oldValue": "[]", "newValue": "[\"repo:org/app\"]"}]),
    ] {
        let rec = parse_m365_audit_record_from_json(&row(UPDATE, "app-1", properties.clone()), NOW_MS);
        assert!(!rec.adds_no_key(), "{properties}");
        assert!(!found(&[rec]).is_empty(), "{properties}");
    }
    // Only a record about the key list can be quiet because of it.
    let same = keys("Add service principal credentials", "app-1", &one, &one);
    assert!(!same.adds_no_key());
    assert!(!found(&[same]).is_empty());
}

#[test]
fn the_new_key_is_named_and_not_an_older_one() {
    let rec = keys(UPDATE, "app-1", &list(&[("1", "ci")]), &list(&[("1", "ci"), ("2", "next"), ("3", "tmp-debug")]));
    assert_eq!(rec.secret_key_id, "00000003");
    assert!(rec.secret_display_name.contains("DisplayName=tmp-debug"));
    assert!(found(&[rec]).iter().any(|s| s.signal_id.starts_with("ual-temp-secret-name-")));
    // `KeyUsage=Verify` is part of every key and no name.
    let usual = keys(UPDATE, "app-1", "[]", &list(&[("1", "ci")]));
    assert!(!found(&[usual]).iter().any(|s| s.signal_id.starts_with("ual-temp-secret-name-")));
}

#[test]
fn the_office_audit_form_reads_the_same() {
    let audit = |old: &str, new: &str| {
        let data = json!({"ModifiedProperties": [{"Name": "KeyDescription", "OldValue": old, "NewValue": new}]});
        let row = json!({"CreationDate": "2026-12-07T05:10:00Z", "UserIds": "dev@example.invalid", "Operations": UPDATE,
            "AuditData": data.to_string()});
        parse_m365_audit_record_from_json(&row, NOW_MS)
    };
    let one = list(&[("1", "ci")]);
    let spaced = one.replace("[\"", "[\r\n  \"").replace("\"]", "\"\r\n]");
    assert!(audit(&one, &spaced).adds_no_key());
    assert!(!audit("[]", &spaced).adds_no_key());
}

#[test]
fn an_app_role_counts_only_for_a_service_principal() {
    for (operation, counts) in [
        ("Add app role assignment to service principal", true),
        ("Add app role assignment", true),
        ("Add app role assignment grant to user", false),
        ("Add app role assignment to group", false),
    ] {
        let rec = parse_m365_audit_record_from_json(&row(operation, "app-1", json!([])), NOW_MS);
        assert_eq!(!found(&[rec]).is_empty(), counts, "{operation}");
        assert_eq!(classify_account_creation_operation(operation).is_some(), counts, "{operation}");
    }
}
