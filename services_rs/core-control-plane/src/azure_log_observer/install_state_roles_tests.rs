// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::serde_json::json;

use super::*;

const BLOB_OWNER: &str = "b7e6dc6d-f1e8-4753-8033-0f276bb0955b";
const ACCOUNT: &str = "00000000-0000-0000-0000-0000000000c1";
const RUNNER: &str = "00000000-0000-0000-0000-0000000000a1";
const SUB: &str = "/subscriptions/00000000-0000-0000-0000-0000000000aa";

fn path(id: usize) -> String {
    format!("{SUB}/resourceGroups/rg-fdai/providers/Microsoft.Storage/storageAccounts/stfdaicase/providers/Microsoft.Authorization/roleAssignments/00000000-0000-0000-0000-{id:012}")
}

fn request(account: &str, role: &str) -> String {
    json!({ "properties": { "description": "", "principalId": account, "principalType": "ServicePrincipal",
        "roleDefinitionId": format!("{SUB}/providers/Microsoft.Authorization/roleDefinitions/{role}") } })
    .to_string()
}

fn record(id: usize, verb: &str, status: &str, second: usize, request: Option<String>) -> InstallRecord {
    let item = json!({
        "correlationId": format!("c{id}-{verb}"), "operationName": { "value": format!("Microsoft.Authorization/roleAssignments/{verb}") },
        "status": { "value": status }, "eventTimestamp": format!("2026-12-30T10:00:{second:02}Z"), "resourceId": path(id),
        "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": RUNNER },
        "properties": request.map_or_else(|| json!({}), |body| json!({ "requestbody": body }))
    });
    *InstallRecord::read(&item).unwrap_or_default()
}

fn given(id: usize, account: &str, role: &str) -> Vec<InstallRecord> {
    vec![record(id, "write", "Started", 1, Some(request(account, role))), record(id, "write", "Succeeded", 3, None)]
}

fn proven(proofs: &str, records: &[InstallRecord]) -> Vec<Own> {
    Proofs::read(proofs).confirm(&records.iter().collect::<Vec<_>>()).into_iter().map(|done| done.own).collect()
}

fn proof_of(id: usize, account: &str, role: &str) -> String {
    proof(&path(id).to_ascii_lowercase(), account, role)
}

#[test]
fn the_proof_is_the_one_that_terraform_writes() {
    // terraform console: substr(sha256(lower("<assignment>|<account>|<role>")), 0, 32). See infra/tests/installation_role_proofs.tftest.hcl.
    assert_eq!(proof("/subscriptions/s/providers/microsoft.authorization/roleassignments/a", "p", "r"), "e3bcf3178de4838ae31c4813fcffafed");
}

#[test]
fn a_role_from_the_state_of_the_installation_is_its_own() {
    let proofs = format!("{},{}", proof_of(1, ACCOUNT, BLOB_OWNER), proof_of(9, ACCOUNT, BLOB_OWNER));
    assert_eq!(proven(&proofs, &given(1, ACCOUNT, BLOB_OWNER)), [Own::Role("Storage Blob Data Owner")]);
}

#[test]
fn every_other_assignment_stays_critical() {
    let proofs = proof_of(1, ACCOUNT, BLOB_OWNER);
    assert!(proven("", &given(1, ACCOUNT, BLOB_OWNER)).is_empty(), "without a proof");
    assert!(proven(&proofs, &given(2, ACCOUNT, BLOB_OWNER)).is_empty(), "the same role once more");
    assert!(proven(&proofs, &given(1, RUNNER, BLOB_OWNER)).is_empty(), "another account");
    assert!(proven(&proofs, &given(1, ACCOUNT, ROLES[0].0)).is_empty(), "another role");
    let mut again = given(1, ACCOUNT, BLOB_OWNER);
    again.insert(1, record(1, "delete", "Succeeded", 2, None));
    assert!(proven(&proofs, &again).is_empty(), "somebody touched it again");
    assert!(proven(&proofs, &given(1, ACCOUNT, BLOB_OWNER)[1..]).is_empty(), "without the request");
    assert!(proven(&format!("{proofs},x"), &given(1, ACCOUNT, BLOB_OWNER)).is_empty(), "a list that nobody can read");
}

#[test]
fn a_role_that_can_give_roles_is_never_accepted() {
    for role in ["8e3af657-a8ff-443c-a75c-2fe8c4bcb635", "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9", "f58310d9-a9f6-439a-9e8d-f62e7b41a168", "b24988ac-6180-42a0-ab88-20f7382dd24c"] {
        assert!(proven(&proof_of(1, ACCOUNT, role), &given(1, ACCOUNT, role)).is_empty(), "{role}");
    }
}

#[test]
fn a_request_that_can_be_read_in_two_ways_proves_nothing() {
    let proofs = proof_of(1, ACCOUNT, BLOB_OWNER);
    let plain = request(ACCOUNT, BLOB_OWNER);
    for body in [
        plain.replace("\"description\":\"\"", "\"PrincipalId\":\"x\""),
        plain.replace("\"description\":\"\"", "\"delegatedManagedIdentityResourceId\":\"x\""),
        plain.replace("\"description\":\"\"", "\"description\":\"\\u0061\""),
    ] {
        let records = [record(1, "write", "Started", 1, Some(body)), record(1, "write", "Succeeded", 3, None)];
        assert!(proven(&proofs, &records).is_empty());
    }
}
