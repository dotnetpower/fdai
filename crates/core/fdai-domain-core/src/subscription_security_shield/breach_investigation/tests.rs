// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented identities, documentation addresses (RFC 5737), and made-up resources only.

use std::collections::{BTreeMap, BTreeSet};

use super::facts::*;
use super::judge::{Judgement, DEFAULT_BULK_READS};
use super::operations::*;
use super::*;
use crate::subscription_security_shield::mandatory_monitoring::{MandatoryArmEvent, MandatoryMonitoringPolicy};

const HOUR: i64 = 3_600_000;
const T0: i64 = 20_000 * DAY_MS + 12 * HOUR;
const SUB: &str = "00000000-0000-0000-0000-0000000000aa";
const USER: &str = "user-a@contoso.example";
const USER_ID: &str = "11111111-1111-1111-1111-111111111111";
const APP: &str = "22222222-2222-2222-2222-222222222222";
const APP_ID: &str = "33333333-3333-3333-3333-333333333333";
const STRANGER_IP: &str = "203.0.113.7";
const OFFICE_IP: &str = "198.51.100.20";

fn res(tail: &str) -> String {
    format!("/subscriptions/{SUB}/resourceGroups/rg-test/providers/{tail}")
}
fn storage(n: &str) -> String {
    res(&format!("Microsoft.Storage/storageAccounts/{n}"))
}
fn ai(n: &str) -> String {
    res(&format!("Microsoft.CognitiveServices/accounts/{n}"))
}

fn event(at: i64, who: (&str, &str), ip: &str, operation: &str, resource: &str) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: at, subscription_id: SUB.into(), caller: who.0.into(), caller_object_id: who.1.into(), caller_ip: ip.into(),
        operation: operation.into(), resource_id: resource.into(), status: "Succeeded".into(), ..Default::default()
    }
}
const PERSON: (&str, &str) = (USER, USER_ID);
const JOB: (&str, &str) = (APP, APP_ID);
const ADMIN: (&str, &str) = ("admin@contoso.example", "44444444-4444-4444-4444-444444444444");

struct World {
    store: FactStore,
    policy: MandatoryMonitoringPolicy,
    offices: Vec<String>,
    exists: BTreeMap<String, (bool, i64)>,
    ai: bool,
    entra: bool,
    now: i64,
}
impl World {
    fn new() -> Self {
        Self { store: FactStore::default(), policy: MandatoryMonitoringPolicy::default(), offices: vec!["198.51.100.0/24".into()], exists: BTreeMap::new(), ai: true, entra: true, now: T0 + 2 * HOUR }
    }
    fn see(&mut self, ev: MandatoryArmEvent) -> &mut Self {
        if let Some(f) = fact_from_activity(&ev) {
            self.store.add(f, self.now);
        }
        self
    }
    fn compromised(&mut self, who: (&str, &str), at: i64) -> &mut Self {
        let mut f = Fact::new(Act::IdentityCompromised, "entra_sign_ins", at);
        f.actor = Actor::new(who.0, who.1);
        self.store.add(f, self.now);
        self
    }
    fn used(&mut self, resource: &str, ip: &str, at: i64) -> &mut Self {
        let mut f = Fact::new(Act::KeyUsed, "ai_requests", at);
        f.resource = resource.to_lowercase();
        f.ip = ip.into();
        self.store.add(f, self.now);
        self
    }
    fn logs(&self) -> BTreeSet<String> {
        self.store.facts().map(|f| f.resource.clone()).filter(|r| self.ai && r.contains("/microsoft.cognitiveservices/")).collect()
    }
    fn judge(&self, previous: &[Case]) -> Judgement {
        judge(&self.store, &JudgeContext {
            now_ms: self.now, policy: &self.policy, office_ranges: &self.offices, request_logs: &self.logs(),
            sees_entra_changes: self.entra, exists: &self.exists,
        }, previous)
    }
    fn case(&self, topic: Topic) -> Case {
        let found: Vec<Case> = self.judge(&[]).cases.into_iter().filter(|c| c.topic == topic).collect();
        assert_eq!(found.len(), 1, "{topic:?}: {found:#?}");
        found.into_iter().next().unwrap()
    }
}
fn codes(c: &Case) -> BTreeSet<&str> {
    c.reasons.iter().map(|r| r.code.as_str()).collect()
}
fn with(mut ev: MandatoryArmEvent, key: &str, value: &str) -> MandatoryArmEvent {
    ev.request_scalars.insert(key.into(), value.into());
    ev
}
fn refused(mut ev: MandatoryArmEvent) -> MandatoryArmEvent {
    ev.status = "Failed".into();
    with(ev, REQ_ERROR_CODE, "Forbidden")
}

const LIST_STORAGE: &str = "Microsoft.Storage/storageAccounts/listKeys/action";
const LIST_AI: &str = "Microsoft.CognitiveServices/accounts/listKeys/action";

#[test]
fn every_secret_operation_is_known() {
    for op in [
        LIST_AI, LIST_STORAGE, "Microsoft.Storage/storageAccounts/listAccountSas/action", "Microsoft.Storage/storageAccounts/listServiceSas/action",
        "Microsoft.Network/connections/sharedKey/action", "Microsoft.Network/connections/vpnLinkConnections/sharedKeys/default/listSharedKey/action",
        "Microsoft.EventHub/namespaces/authorizationRules/listkeys/action", "Microsoft.EventHub/namespaces/eventhubs/authorizationRules/listkeys/action",
        "Microsoft.Devices/IotHubs/listkeys/action", "Microsoft.Devices/IotHubs/iotHubKeys/listkeys/action",
        "Microsoft.Devices/provisioningServices/listkeys/action", "Microsoft.Devices/provisioningServices/keys/listkeys/action",
        "Microsoft.Web/sites/host/listkeys/action", "Microsoft.Web/sites/functions/listkeys/action", "Microsoft.Web/sites/functions/listsecrets/action",
        "Microsoft.Web/sites/publishxml/action", "Microsoft.Web/sites/config/list/publishingcredentials/listPublishingCredentials/action",
        "Microsoft.ContainerService/managedClusters/listClusterUserCredential/action", "Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action",
        "Microsoft.OperationalInsights/workspaces/sharedKeys/action", "Microsoft.ContainerRegistry/registries/listCredentials/action",
        "Microsoft.DocumentDB/databaseAccounts/listConnectionStrings/action",
    ] {
        assert_eq!(classify_operation(op), Some(Act::SecretRead), "{op}");
    }
    for op in ["Microsoft.Storage/storageAccounts/read", "Microsoft.Compute/disks/write", "Microsoft.Web/sites/read"] {
        assert_eq!(classify_operation(op), None, "{op}");
    }
}

#[test]
fn success_and_refusal_are_different_cases() {
    let mut w = World::new();
    w.see(refused(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one"))));
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.verdict, c.succeeded, c.refused), (Verdict::Attempt, 0, 1));
    assert_eq!(c.remediation.state, RemediationState::NotNeeded);
    w.see(event(T0 + HOUR, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")));
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.verdict, c.succeeded, c.refused), (Verdict::NeedsReview, 1, 1));
    assert!(codes(&c).contains("succeeded_after_refusal"));
    // Another error is no refusal.
    let mut w = World::new();
    w.see(with(MandatoryArmEvent { status: "Failed".into(), ..event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")) }, REQ_ERROR_CODE, "ResourceNotFound"));
    let c = w.case(Topic::SecretExposure);
    assert!(c.refused == 0 && codes(&c).contains("ended_with_error"));
}

#[test]
fn both_keys_have_to_be_replaced() {
    let mut w = World::new();
    let r = ai("model");
    w.compromised(PERSON, T0 - HOUR).see(event(T0, PERSON, STRANGER_IP, LIST_AI, &r));
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.verdict, c.certainty, c.remediation.state), (Verdict::ConfirmedBreach, Certainty::Fact, RemediationState::Open));
    let regen = |at, who, key| with(event(at, who, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &r), REQ_KEY_NAME, key);
    w.see(regen(T0 + HOUR, ADMIN, "Key1"));
    let c = w.case(Topic::SecretExposure);
    assert_eq!(c.remediation.state, RemediationState::Partial);
    assert_eq!(c.remediation.steps[1].state, RemediationState::Open);
    w.see(regen(T0 + HOUR + 1, ADMIN, "Key2"));
    assert_eq!(w.case(Topic::SecretExposure).remediation.state, RemediationState::Done);
    let response = w.case(Topic::Countermeasure);
    assert_eq!(response.verdict, Verdict::Response);
    // Read again afterwards: the new keys are exposed as well.
    w.see(event(T0 + 90 * 60_000, PERSON, STRANGER_IP, LIST_AI, &r));
    assert_eq!(w.case(Topic::SecretExposure).remediation.state, RemediationState::Open);
}

#[test]
fn a_replacement_without_key_name_or_by_the_suspect_proves_nothing() {
    let r = ai("model");
    let regen = |who| event(T0 + HOUR, who, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &r);
    let mut w = World::new();
    w.compromised(PERSON, T0).see(event(T0, PERSON, STRANGER_IP, LIST_AI, &r)).see(regen(ADMIN));
    assert_eq!(w.case(Topic::SecretExposure).remediation.state, RemediationState::Unknown);
    let mut w = World::new();
    w.compromised(PERSON, T0).see(event(T0, PERSON, STRANGER_IP, LIST_AI, &r)).see(regen(PERSON));
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.remediation.state, c.remediation.steps[0].basis.as_str()), (RemediationState::Open, "replaced_by_suspect"));
}

#[test]
fn services_without_a_record_of_replacement_stay_unknown() {
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, "Microsoft.Devices/IotHubs/listkeys/action", &res("Microsoft.Devices/IotHubs/hub")));
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.remediation.state, c.remediation.steps[0].basis.as_str()), (RemediationState::Unknown, "replacement_not_recorded"));
    w.see(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.Devices/IotHubs/Delete", &res("Microsoft.Devices/IotHubs/hub")));
    assert_eq!(w.case(Topic::SecretExposure).remediation.state, RemediationState::Done);
}

#[test]
fn vpn_key_is_followed_through_its_replacement() {
    let connection = res("Microsoft.Network/connections/site");
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, "Microsoft.Network/connections/sharedKey/action", &connection));
    assert_eq!(w.case(Topic::SecretExposure).remediation.state, RemediationState::Open);
    w.see(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.Network/connections/sharedKey/write", &format!("{connection}/sharedKey")));
    assert_eq!(w.case(Topic::SecretExposure).remediation.state, RemediationState::Done);
}

#[test]
fn first_use_by_a_new_network_after_the_read_is_suspicious() {
    let r = ai("model");
    let mut w = World::new();
    w.used(&r, "192.0.2.10", T0 - 5 * DAY_MS).see(event(T0, PERSON, STRANGER_IP, LIST_AI, &r));
    assert_eq!(w.case(Topic::SecretExposure).verdict, Verdict::NeedsReview);
    // The application that always used it is no stranger.
    w.used(&r, "192.0.2.10", T0 + HOUR);
    assert_eq!(w.case(Topic::SecretExposure).verdict, Verdict::NeedsReview);
    w.used(&r, "203.0.113.99", T0 + HOUR).used(&r, "203.0.113.99", T0 + HOUR + 1_000);
    let result = w.judge(&[]);
    let c = result.cases.iter().find(|c| c.topic == Topic::SecretExposure).unwrap();
    assert_eq!((c.verdict, c.certainty), (Verdict::Suspected, Certainty::Estimate));
    assert!(codes(c).is_superset(&BTreeSet::from(["first_use_after_read", "calls_go_on"])));
    assert!(result.follow_ups.iter().any(|f| f.code == "key_used_by_stranger"));
    // Without request logs FDAI says that it does not know.
    w.ai = false;
    assert!(w.case(Topic::SecretExposure).unknowns.contains(&"use_of_the_key_not_visible".to_string()));
}

#[test]
fn issued_disk_access_needs_an_end() {
    let disk = res("Microsoft.Compute/disks/data");
    let issue = "Microsoft.Compute/disks/beginGetAccess/action";
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, issue, &disk));
    let c = w.case(Topic::TemporaryAccess);
    assert_eq!((c.verdict, c.remediation.state), (Verdict::NeedsReview, RemediationState::Open));
    assert!(codes(&c).contains("no_revoke_record") && c.unknowns.contains(&"download_not_visible".to_string()));
    w.see(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.Compute/disks/endGetAccess/action", &disk));
    assert_eq!(w.case(Topic::TemporaryAccess).remediation.state, RemediationState::Done);
    // A link that ran out needs no record of an end, but a longer one does.
    let mut w = World::new();
    w.see(with(event(T0, PERSON, STRANGER_IP, issue, &disk), REQ_ACCESS_SECONDS, "3600"));
    assert_eq!(w.case(Topic::TemporaryAccess).remediation.steps[0].basis, "expired");
    w.see(with(event(T0 + 1, PERSON, STRANGER_IP, issue, &disk), REQ_ACCESS_SECONDS, "86400"));
    assert_eq!(w.case(Topic::TemporaryAccess).remediation.state, RemediationState::Open);
}

#[test]
fn backup_that_ends_every_access_is_normal() {
    let mut w = World::new();
    for n in ["a", "b"] {
        let snapshot = res(&format!("Microsoft.Compute/snapshots/{n}"));
        w.see(event(T0, JOB, "", "Microsoft.Compute/snapshots/beginGetAccess/action", &snapshot));
        w.see(event(T0 + HOUR, JOB, "", "Microsoft.Compute/snapshots/endGetAccess/action", &snapshot));
    }
    let cases = w.judge(&[]).cases;
    assert!(cases.iter().all(|c| c.verdict == Verdict::PresumedNormal && c.normal_reason == Some(NormalReason::Backup) && c.certainty == Certainty::Estimate), "{cases:#?}");
    // One link left open is not what a backup does.
    w.see(event(T0 + HOUR, JOB, "", "Microsoft.Compute/snapshots/beginGetAccess/action", &res("Microsoft.Compute/snapshots/c")));
    let open: Vec<Case> = w.judge(&[]).cases.into_iter().filter(|c| c.verdict == Verdict::NeedsReview).collect();
    assert!(open.len() == 1 && open[0].resource_id.ends_with("/c"));
    // A compromised application is not excused by tidy habits.
    w.compromised(JOB, T0);
    assert!(w.judge(&[]).cases.iter().filter(|c| c.topic == Topic::TemporaryAccess).all(|c| c.verdict == Verdict::ConfirmedBreach));
}

#[test]
fn role_and_ai_account_left_by_a_suspect() {
    let assignment = res("Microsoft.Authorization/roleAssignments/r1");
    let friend = "55555555-5555-5555-5555-555555555555";
    let mut w = World::new();
    let grant = |who| MandatoryArmEvent { target_principal_id: friend.into(), role_definition: "Owner".into(), ..event(T0, who, STRANGER_IP, "Microsoft.Authorization/roleAssignments/write", &assignment) };
    w.see(grant(ADMIN));
    assert!(w.judge(&[]).cases.is_empty(), "ordinary role assignments belong to their own control");
    let mut w = World::new();
    w.compromised(PERSON, T0).see(grant(PERSON));
    w.see(MandatoryArmEvent { is_new_resource: true, ..event(T0, PERSON, STRANGER_IP, "Microsoft.CognitiveServices/accounts/write", &ai("new")) });
    w.used(&ai("new"), "203.0.113.50", T0 + HOUR);
    w.see(event(T0 + HOUR, (friend, friend), "192.0.2.77", LIST_STORAGE, &storage("one")));
    assert_eq!(w.case(Topic::RoleAssignment).remediation.state, RemediationState::Open);
    let account = w.case(Topic::AiAccount);
    assert_eq!((account.verdict, account.remediation.state), (Verdict::ConfirmedBreach, RemediationState::Open));
    assert!(codes(&account).contains("requests_to_account"));
    // Whoever got the role is suspected, not proven.
    let hop = w.case(Topic::SecretExposure);
    assert!(hop.verdict == Verdict::Suspected && codes(&hop).contains("prepared_by_suspect"));
    // The current state in Azure proves that both are gone.
    w.exists.insert(assignment.to_lowercase(), (false, T0 + HOUR));
    w.see(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.CognitiveServices/accounts/delete", &ai("new")));
    assert_eq!(w.case(Topic::RoleAssignment).remediation.steps[0].basis, "resource_read");
    assert_eq!(w.case(Topic::AiAccount).remediation.state, RemediationState::Done);
}

#[test]
fn many_reads_after_a_new_right() {
    let run = |granted: Option<i64>, count: usize| {
        let mut w = World::new();
        if let Some(at) = granted {
            w.see(MandatoryArmEvent { target_principal_id: USER_ID.into(), ..event(at, ADMIN, OFFICE_IP, "Microsoft.Authorization/roleAssignments/write", &res("Microsoft.Authorization/roleAssignments/r")) });
        }
        for n in 0..count {
            w.see(event(T0 + n as i64, PERSON, STRANGER_IP, LIST_STORAGE, &storage(&format!("s{n}"))));
        }
        w.judge(&[])
    };
    let bulk = |j: &Judgement| j.cases.iter().find(|c| c.topic == Topic::BulkRead).cloned();
    let fresh = run(Some(T0 - DAY_MS), DEFAULT_BULK_READS);
    assert_eq!(bulk(&fresh).unwrap().verdict, Verdict::Suspected);
    assert_eq!(fresh.follow_ups.iter().filter(|f| f.code == "many_secrets_after_new_right").count(), 1, "one message for all resources");
    assert_eq!(bulk(&run(Some(T0 - 20 * DAY_MS), DEFAULT_BULK_READS)).unwrap().verdict, Verdict::NeedsReview);
    assert!(bulk(&run(Some(T0 - DAY_MS), DEFAULT_BULK_READS - 1)).is_none());
}

#[test]
fn commands_and_wide_changes() {
    let cluster = res("Microsoft.ContainerService/managedClusters/c");
    let mut w = World::new();
    w.compromised(PERSON, T0)
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.ContainerService/managedClusters/runCommand/action", &cluster))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Compute/virtualMachines/runCommand/action", &res("Microsoft.Compute/virtualMachines/v")))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Subscription/cancel/action", &format!("/subscriptions/{SUB}")))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Authorization/elevateAccess/action", "/providers/Microsoft.Authorization"))
        .see(with(event(T0, PERSON, STRANGER_IP, "Microsoft.Authorization/policyAssignments/write", "/providers/Microsoft.Management/managementGroups/root/providers/Microsoft.Authorization/policyAssignments/deny"), REQ_POLICY_EFFECT, "Audit"))
        .see(with(event(T0, PERSON, STRANGER_IP, "Microsoft.Authorization/policyAssignments/write", "/providers/Microsoft.Management/managementGroups/root/providers/Microsoft.Authorization/policyAssignments/other"), REQ_POLICY_EFFECT, "Deny"));
    let cases = w.judge(&[]).cases;
    let of = |t: Topic| cases.iter().filter(|c| c.topic == t).collect::<Vec<_>>();
    assert_eq!(of(Topic::RemoteCommand).len(), 2);
    let changes: BTreeSet<&str> = of(Topic::ControlChange).into_iter().flat_map(codes).collect();
    assert!(changes.is_superset(&BTreeSet::from(["subscription_canceled", "access_elevated", "policy_changed"])));
    assert_eq!(of(Topic::ControlChange).len(), 3, "a policy that keeps blocking is no weakening");
    assert!(cases.iter().all(|c| c.verdict == Verdict::ConfirmedBreach && c.remediation.state != RemediationState::Done));
}

#[test]
fn credential_of_a_taken_over_app() {
    let mut w = World::new();
    w.compromised(JOB, T0).see(event(T0 + 1, JOB, STRANGER_IP, LIST_STORAGE, &storage("one")));
    let secret = |act, at, who: (&str, &str)| {
        let mut f = Fact::new(act, "entra_changes", at);
        f.actor = Actor::new(who.0, who.1);
        f.resource = APP_ID.into();
        f.values.insert("principal".into(), APP_ID.into());
        f
    };
    let app = w.case(Topic::IdentityCredential);
    assert_eq!((app.resource_id.as_str(), app.remediation.state), (APP_ID, RemediationState::Open));
    w.entra = false;
    assert_eq!(w.case(Topic::IdentityCredential).remediation.state, RemediationState::Unknown);
    w.entra = true;
    w.store.add(secret(Act::CredentialRemoved, T0 + HOUR, ADMIN), w.now);
    assert_eq!(w.case(Topic::IdentityCredential).remediation.state, RemediationState::Done);
    // A trusted issuer added by a stranger.
    let credential = res("Microsoft.ManagedIdentity/userAssignedIdentities/i/federatedIdentityCredentials/f");
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, "Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/write", &credential));
    assert_eq!(w.case(Topic::IdentityCredential).remediation.state, RemediationState::Open);
    w.see(event(T0 + 1, ADMIN, OFFICE_IP, "Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/delete", &credential));
    assert_eq!(w.case(Topic::IdentityCredential).remediation.state, RemediationState::Done);
}

#[test]
fn normal_work_is_presumed_and_never_stated() {
    let verdict = |w: &World| {
        let c = w.case(Topic::SecretExposure);
        assert!(c.verdict != Verdict::PresumedNormal || c.certainty == Certainty::Estimate);
        (c.verdict, c.normal_reason)
    };
    // The office.
    let mut w = World::new();
    w.see(event(T0, PERSON, OFFICE_IP, LIST_STORAGE, &storage("one")));
    assert_eq!(verdict(&w), (Verdict::PresumedNormal, Some(NormalReason::User)));
    // The usual address at home: three earlier days, whatever program is used.
    let mut w = World::new();
    for day in 1..=3 {
        w.store.observe_address(USER, USER_ID, STRANGER_IP, T0 - day * DAY_MS);
    }
    w.see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")));
    assert_eq!(verdict(&w), (Verdict::PresumedNormal, Some(NormalReason::User)));
    // The same address on one earlier day only is not usual.
    let mut w = World::new();
    w.store.observe_address(USER, USER_ID, STRANGER_IP, T0 - DAY_MS);
    w.see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")));
    assert_eq!(verdict(&w).0, Verdict::NeedsReview);
    // A registered pipeline, and one that nobody registered but that runs every day.
    let mut w = World::new();
    w.policy.cicd_principals = vec![APP.to_uppercase()];
    w.see(event(T0, JOB, STRANGER_IP, LIST_STORAGE, &storage("one")));
    assert_eq!(verdict(&w), (Verdict::PresumedNormal, Some(NormalReason::Automation)));
    let mut w = World::new();
    for day in 0..=3 {
        w.see(event(T0 - day * DAY_MS, JOB, &format!("192.0.{day}.9"), LIST_STORAGE, &storage("one")));
    }
    assert_eq!(verdict(&w), (Verdict::PresumedNormal, Some(NormalReason::Automation)));
    let mut w = World::new();
    w.see(event(T0, ("Microsoft.Test", ""), "", LIST_STORAGE, &storage("one")));
    assert_eq!(verdict(&w), (Verdict::PresumedNormal, Some(NormalReason::Service)));
    // Nobody recorded: never normal.
    let mut w = World::new();
    w.see(event(T0, ("", ""), "", LIST_STORAGE, &storage("one")));
    let c = w.case(Topic::SecretExposure);
    assert!(c.verdict == Verdict::NeedsReview && c.unknowns.contains(&"caller_not_recorded".into()) && c.unknowns.contains(&"address_not_recorded".into()));
}

#[test]
fn shared_office_exit_does_not_spread_suspicion() {
    let mut w = World::new();
    w.compromised(PERSON, T0).see(event(T0, PERSON, OFFICE_IP, LIST_STORAGE, &storage("one"))).see(event(T0 + 1, ADMIN, OFFICE_IP, LIST_STORAGE, &storage("two")));
    let two = |w: &World| w.judge(&[]).cases.into_iter().find(|c| c.resource_id.ends_with("/two")).unwrap();
    assert_eq!(two(&w).verdict, Verdict::PresumedNormal);
    let mut w = World::new();
    w.compromised(PERSON, T0).see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one"))).see(event(T0 + 1, ADMIN, STRANGER_IP, LIST_STORAGE, &storage("two")));
    assert_eq!(two(&w).verdict, Verdict::Suspected);
    assert!(codes(&two(&w)).contains("same_address_as_suspect"));
}

#[test]
fn late_records_correct_the_verdict_and_leave_a_trace() {
    let mut w = World::new();
    w.see(event(T0, PERSON, OFFICE_IP, LIST_AI, &ai("model")));
    let before = w.judge(&[]).cases;
    assert_eq!(before[0].verdict, Verdict::PresumedNormal);
    w.compromised(PERSON, T0 - HOUR);
    let after = w.judge(&before).cases;
    let c = after.iter().find(|c| c.id == before[0].id).unwrap();
    let change = &c.history[0];
    assert_eq!((change.from.as_str(), change.to.as_str(), change.was_wrong), ("presumed_normal", "confirmed_breach", true));
    assert_eq!(change.because, vec!["identity_compromised".to_string()]);
    // Judging again without news adds nothing.
    assert_eq!(w.judge(&after).cases, after);
    // A fix is a later event, not an error of the earlier judgement.
    for (n, key) in ["Key1", "Key2"].into_iter().enumerate() {
        w.see(with(event(T0 + HOUR + n as i64, ADMIN, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &ai("model")), REQ_KEY_NAME, key));
    }
    let fixed = w.judge(&after).cases;
    let c = fixed.iter().find(|c| c.id == before[0].id).unwrap();
    let change = c.history.last().unwrap();
    assert_eq!((change.field.as_str(), change.to.as_str(), change.was_wrong), ("remediation", "done", false));
}

#[test]
fn order_of_records_does_not_matter() {
    let events = [
        event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")),
        event(T0 + 5, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")),
        event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.Storage/storageAccounts/delete", &storage("one")),
        refused(event(T0 - 5, PERSON, STRANGER_IP, LIST_STORAGE, &storage("two"))),
    ];
    let mut forward = World::new();
    events.iter().for_each(|e| { forward.see(e.clone()); });
    let mut backward = World::new();
    events.iter().rev().for_each(|e| { backward.see(e.clone()); });
    assert_eq!(forward.judge(&[]), backward.judge(&[]));
    // Saved and read again, nothing is lost.
    let saved = serde_json::to_string(&forward.store).unwrap();
    assert_eq!(serde_json::from_str::<FactStore>(&saved).unwrap(), forward.store);
    assert_eq!(serde_json::from_str::<FactStore>("{}").unwrap(), FactStore::default());
}

#[test]
fn why_it_was_allowed() {
    let grant = |principal: &str, role: &str, scope: &str, actions: &[&str], not: &[&str]| RoleGrant {
        assignment_id: format!("/a/{role}"), principal_id: principal.into(), role_name: role.into(), scope: scope.into(),
        actions: actions.iter().map(|s| (*s).into()).collect(), not_actions: not.iter().map(|s| (*s).into()).collect(), ..Default::default()
    };
    let target = storage("one");
    let subscription = format!("/subscriptions/{SUB}");
    let groups = BTreeSet::from(["g1".to_string()]);
    let grants = [
        grant(USER_ID, "Limited", &subscription, &["*"], &["Microsoft.Storage/storageAccounts/listKeys/action"]),
        grant("g1", "Data Reader Plus", &subscription, &["Microsoft.Storage/*/listKeys/action"], &[]),
        grant(USER_ID, "Elsewhere", &storage("two"), &["*"], &[]),
        grant("other", "Owner", &subscription, &["*"], &[]),
    ];
    let why = explain_access(&grants, USER_ID, Some(&groups), LIST_STORAGE, &target, T0);
    assert_eq!((why.state, why.ways.len()), (AccessState::Explained, 1));
    assert!(why.ways[0].through_group && why.ways[0].inherited);
    assert_eq!(why.notes, vec!["not_actions_do_not_deny".to_string()]);
    // The same without the groups: FDAI does not guess.
    let why = explain_access(&grants, USER_ID, None, LIST_STORAGE, &target, T0);
    assert_eq!(why.state, AccessState::Unknown);
    assert!(["excluded_by_not_actions", "groups_not_known", "no_known_role_allows_it"].iter().all(|n| why.notes.iter().any(|x| x == n)));
    // A role named for reading that hands out keys is never normal, not even at the office.
    let mut w = World::new();
    w.see(event(T0, PERSON, OFFICE_IP, LIST_STORAGE, &target));
    let why = explain_access(&grants[1..2], USER_ID, Some(&groups), LIST_STORAGE, &target, T0);
    w.store.explain(USER_ID, &LIST_STORAGE.to_lowercase(), &target.to_lowercase(), &why);
    let c = w.case(Topic::SecretExposure);
    assert!(c.verdict == Verdict::NeedsReview && codes(&c).contains("role_named_for_reading_allows_it"));
}

#[test]
fn changed_role_before_the_read() {
    let definition = "/providers/microsoft.authorization/roledefinitions/helper";
    let mut w = World::new();
    w.see(event(T0 - DAY_MS, ADMIN, OFFICE_IP, "Microsoft.Authorization/roleDefinitions/write", definition)).see(event(T0, PERSON, OFFICE_IP, LIST_STORAGE, &storage("one")));
    let why = explain_access(&[RoleGrant { principal_id: USER_ID.into(), role_name: "Helper".into(), role_definition_id: definition.into(), actions: vec!["*".into()], ..Default::default() }], USER_ID, None, LIST_STORAGE, &storage("one"), T0);
    w.store.explain(USER_ID, &LIST_STORAGE.to_lowercase(), &storage("one").to_lowercase(), &why);
    let c = w.case(Topic::SecretExposure);
    assert!(c.verdict == Verdict::NeedsReview && codes(&c).contains("role_changed_before_use"), "{c:#?}");
}

#[test]
fn sign_in_of_a_user_with_little_history() {
    let sign_in = |day: i64, user: &str, ip: &str, carrier: &str| PersonSignIn { at_ms: T0 - day * DAY_MS, user: user.into(), user_id: String::new(), ip: ip.into(), carrier: carrier.into(), country: "KR".into() };
    let mut store = FactStore::default();
    assert!(!store.observe_sign_in(&sign_in(30, USER, "192.0.2.1", "64500"), T0), "nothing is new on the first day");
    assert!(!store.observe_sign_in(&sign_in(25, USER, "192.0.2.1", "64500"), T0));
    for day in 1..20 {
        store.observe_sign_in(&sign_in(day, "busy@contoso.example", "192.0.2.2", "64500"), T0);
    }
    assert!(!store.observe_sign_in(&sign_in(0, USER, "198.51.100.9", "64500"), T0), "another address of the same carrier");
    assert!(!store.observe_sign_in(&sign_in(0, "busy@contoso.example", STRANGER_IP, "64501"), T0), "much history");
    assert!(store.observe_sign_in(&sign_in(0, USER, STRANGER_IP, "64501"), T0));
    let mut w = World::new();
    w.store = store;
    let c = w.case(Topic::UnfamiliarSignIn);
    assert_eq!((c.verdict, c.certainty), (Verdict::NeedsReview, Certainty::Estimate));
}

#[test]
fn a_missing_source_never_reads_as_nothing_found() {
    let all = CoverageState::Observed;
    let full = CoverageInput { activity_log: all, management_group_log: all, tenant_log: all, entra_sign_ins: all, entra_changes: all, ai_requests: all, storage_requests: all, key_vault: all, publishing: all, roles: all };
    let report = |input| InvestigationReport::new(T0, 0, false, Vec::new(), source_coverage(&input));
    assert!(report(full).may_say_nothing_found());
    let r = report(CoverageInput { ai_requests: CoverageState::NotConnected, ..full });
    assert!(!r.may_say_nothing_found());
    let ai = r.coverage.iter().find(|s| s.source == "ai_requests").unwrap();
    assert!(!ai.open_questions.is_empty() && !ai.enable.is_empty());
    assert!(!report(CoverageInput::default()).may_say_nothing_found(), "not tried yet is not fine");
    assert!(r.coverage.iter().any(|s| s.never_shows.iter().any(|n| n == "plain_get_requests")));
}

/// Every code in the sources has a sentence in both languages.
#[test]
fn every_code_has_a_sentence() {
    let not_codes: BTreeSet<&str> = BTreeSet::from(["remediation", "same_address_as_reader", "granted_by", "snake_case"]);
    for source in [include_str!("judge.rs"), include_str!("coverage.rs"), include_str!("access.rs"), include_str!("present.rs")] {
        for text in source.split('"').skip(1).step_by(2) {
            let is_code = text.contains('_') && !text.ends_with('_') && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            if is_code && !not_codes.contains(text) {
                assert!(labels::label(text).is_some(), "no sentence for {text}");
            }
        }
    }
}

#[test]
fn memory_stays_bounded() {
    let mut w = World::new();
    for n in 0..8_100_i64 {
        w.used(&ai("model"), &format!("203.{}.{}.1", n / 250, n % 250), T0 - n);
    }
    w.see(event(T0 - DAY_MS, PERSON, STRANGER_IP, LIST_AI, &ai("model")));
    w.store.prune(w.now);
    assert!(w.store.len() <= 8_000 && w.store.dropped);
    assert!(w.store.facts().any(|f| f.act == Act::SecretRead), "uses of a key go first");
    w.store.prune(w.now + 91 * DAY_MS);
    assert!(w.store.is_empty());
}

#[test]
fn a_better_copy_of_a_record_replaces_the_first() {
    let mut w = World::new();
    let bare = event(T0, PERSON, STRANGER_IP, "Microsoft.Authorization/policyAssignments/write", &format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/policyAssignments/p"));
    w.see(bare.clone());
    assert_eq!(w.store.len(), 1, "without its request it may be a weakening");
    let earlier = fact_from_activity(&bare).unwrap();
    let better = fact_from_activity(&with(bare, REQ_ENFORCEMENT_MODE, "Default"));
    assert_eq!(better, None);
    w.store.replace(&earlier, better, w.now);
    assert!(w.store.is_empty());

    let read = event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one"));
    w.see(read.clone()).see(event(T0 + 1, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")));
    let fact = fact_from_activity(&read).unwrap();
    w.store.replace(&fact, Some(fact.clone()), w.now);
    assert_eq!(w.store.facts().map(|f| f.count).collect::<Vec<_>>(), [2]);
    assert!(w.store.has(&fact));
}

#[test]
fn a_masked_address_is_compared_by_its_network() {
    assert_eq!(network_of("203.0.113.***"), network_of(STRANGER_IP));
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("one"))).used(&ai("one"), "203.0.113.***", T0 + HOUR);
    let c = w.case(Topic::SecretExposure);
    let first = c.reasons.iter().find(|r| r.code == "first_use_after_read").expect("used");
    assert_eq!(first.values["same_address_as_reader"], "true");
}

#[test]
fn requests_with_an_identity_are_no_use_of_the_key() {
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("one")));
    let mut f = Fact::new(Act::KeyUsed, "ai_requests", T0 + HOUR);
    f.resource = ai("one").to_lowercase();
    f.ip = "192.0.2.9".into();
    f.operation = OPERATION_REQUEST_WITH_IDENTITY.into();
    w.store.set(f, w.now);
    assert!(!codes(&w.case(Topic::SecretExposure)).contains("first_use_after_read"));
}

fn report(cases: Vec<Case>) -> InvestigationReport {
    InvestigationReport::new(T0, T0 - DAY_MS, false, cases, source_coverage(&CoverageInput::default()))
}

#[test]
fn every_reason_and_step_points_to_evidence_of_its_case() {
    let mut w = World::new();
    w.compromised(PERSON, T0 - HOUR)
        .see(refused(event(T0 - 60_000, PERSON, STRANGER_IP, LIST_AI, &ai("model"))))
        .see(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("model")))
        .used(&ai("model"), "203.0.113.200", T0 + HOUR)
        .see(with(event(T0 + HOUR + 1, ADMIN, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &ai("model")), REQ_KEY_NAME, "Key1"));
    let c = w.case(Topic::SecretExposure);
    let ids: BTreeSet<&str> = c.evidence.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids.len(), c.evidence.len());
    for r in &c.reasons {
        assert!(!r.evidence.is_empty() && r.evidence.iter().all(|id| ids.contains(id.as_str())), "{r:?}");
    }
    let step = c.remediation.steps.iter().find(|s| s.state == RemediationState::Done).unwrap();
    let proof = c.evidence.iter().find(|e| e.id == step.evidence[0]).unwrap();
    assert_eq!((proof.actor_id.as_str(), proof.operation.as_str()), (ADMIN.1, "microsoft.cognitiveservices/accounts/regeneratekey/action"));
    let refusal = c.evidence.iter().find(|e| e.outcome == Outcome::Refused).unwrap();
    assert_eq!(refusal.addresses, [STRANGER_IP]);
    // The ID stays when more of the same happens on a later day.
    w.now = T0 + 2 * DAY_MS;
    w.see(event(T0 + DAY_MS, PERSON, STRANGER_IP, LIST_AI, &ai("model")));
    let reads = |c: &Case| c.evidence.iter().filter(|e| e.operation.ends_with("/listkeys/action")).map(|e| e.id.clone()).collect::<BTreeSet<_>>();
    assert_eq!(reads(&c), reads(&w.case(Topic::SecretExposure)));
}

#[test]
fn work_that_was_registered_names_no_record_as_its_reason() {
    let mut w = World::new();
    w.policy.cicd_principals = vec![APP.into()];
    w.see(event(T0, JOB, STRANGER_IP, LIST_AI, &ai("model")));
    let c = w.case(Topic::SecretExposure);
    assert!(c.reasons.iter().find(|r| r.code == "registered_work").unwrap().evidence.is_empty());
    assert_eq!((c.priority, c.incident_id.as_str()), (Priority::P4, ""));
}

#[test]
fn priority_follows_the_verdict_and_what_was_done() {
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("model")));
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.verdict, c.priority, c.priority_because[0].as_str()), (Verdict::NeedsReview, Priority::P3, "not_reviewed_yet"));
    w.compromised(PERSON, T0 - HOUR);
    assert_eq!(w.case(Topic::SecretExposure).priority, Priority::P1);
    for (n, key) in ["Key1", "Key2"].iter().enumerate() {
        w.see(with(event(T0 + HOUR + n as i64, ADMIN, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &ai("model")), REQ_KEY_NAME, key));
    }
    let c = w.case(Topic::SecretExposure);
    assert_eq!((c.priority, c.priority_because[0].as_str()), (Priority::P2, "breach_confirmed_but_fixed"));

    let mut w = World::new();
    w.see(refused(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("model"))));
    assert_eq!(w.case(Topic::SecretExposure).priority, Priority::P4);
    w.compromised(PERSON, T0 - HOUR);
    assert_eq!(w.case(Topic::SecretExposure).priority, Priority::P3);
}

#[test]
fn cases_of_one_suspect_are_one_incident_and_keep_its_id() {
    let mut w = World::new();
    w.compromised(PERSON, T0 - HOUR)
        .see(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("model")))
        .see(event(T0 + 5, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")))
        // Somebody else, with nothing in common.
        .see(event(T0 + 9, ("user-b@contoso.example", "55555555-5555-5555-5555-555555555555"), "192.0.2.9", LIST_STORAGE, &storage("two")));
    let first = w.judge(&[]).cases;
    let of = |cases: &[Case], name: &str| cases.iter().find(|c| c.resource_id.ends_with(name)).unwrap().incident_id.clone();
    assert_eq!(of(&first, "/model"), of(&first, "/one"));
    assert_ne!(of(&first, "/one"), of(&first, "/two"));
    // An older act of the same suspect joins, and the ID that people know stays.
    w.see(event(T0 - 60_000, PERSON, STRANGER_IP, LIST_STORAGE, &storage("zero")));
    // Who repairs it belongs to the event only with the repair.
    w.see(with(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &ai("model")), REQ_KEY_NAME, "Key1"));
    w.see(event(T0 + HOUR, ADMIN, "192.0.2.77", LIST_STORAGE, &storage("other")));
    let second = w.judge(&first).cases;
    assert_eq!(of(&second, "/zero"), of(&first, "/one"));
    let response = second.iter().find(|c| c.verdict == Verdict::Response).unwrap();
    assert_eq!(response.incident_id, of(&first, "/one"));
    assert_ne!(of(&second, "/other"), of(&first, "/one"));

    let r = report(second);
    assert_eq!((r.incidents.len(), r.incidents[0].priority), (3, Priority::P1));
    assert!(r.incidents[0].links.iter().any(|l| l.via == "management" && l.state == LinkState::Used && l.to.ends_with("/one")));
    // No storage log is connected here, so nobody may say that the key was not used.
    assert!(r.incidents[0].links.iter().any(|l| l.via == "key" && l.state == LinkState::Unknown && l.to.ends_with("/one")));
    assert!(r.incidents[0].links.iter().any(|l| l.via == "key" && l.state == LinkState::Reachable && l.to.ends_with("/model")));
}

#[test]
fn every_case_has_a_title_a_sentence_and_a_way_to_fix_it() {
    let mut w = World::new();
    let role = format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleAssignments/66666666-6666-6666-6666-666666666666");
    w.compromised(PERSON, T0 - HOUR)
        .see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Compute/disks/beginGetAccess/action", &res("Microsoft.Compute/disks/data")))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Authorization/roleAssignments/write", &role))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Compute/virtualMachines/runCommand/action", &res("Microsoft.Compute/virtualMachines/web")))
        .see(event(T0, PERSON, STRANGER_IP, "Microsoft.Subscription/cancel/action", &format!("/subscriptions/{SUB}")))
        .see(refused(event(T0, JOB, "192.0.2.4", LIST_AI, &ai("model"))));
    let cases = w.judge(&[]).cases;
    assert!(cases.iter().all(|c| c.title.is_none()), "the database holds no sentences");
    let r = report(cases);
    assert_eq!(r.cases.len(), 6);
    for c in &r.cases {
        let (title, summary) = (c.title.as_ref().unwrap(), c.summary.as_ref().unwrap());
        assert!(!title.ko.is_empty() && title.ko != title.en && summary.ko.ends_with("다.") && summary.en.ends_with('.'), "{title:?} {summary:?}");
        assert_eq!(summary.ko.matches("다.").count(), 1, "one sentence: {}", summary.ko);
        assert!(c.remediation.steps.iter().all(|s| s.guide.is_some()), "{:?}", c.remediation.steps);
    }
    let commands: Vec<String> = r.cases.iter().flat_map(|c| &c.remediation.steps).map(|s| s.guide.clone().unwrap().command).collect();
    assert!(commands.contains(&format!("az storage account keys renew --account-name 'one' --key key2 --resource-group 'rg-test' --subscription '{SUB}'")), "{commands:#?}");
    assert!(commands.iter().any(|c| c.starts_with("az disk revoke-access --ids '/subscriptions/")));
    assert!(commands.iter().any(|c| c.starts_with("az role assignment delete --ids '/subscriptions/")));
    let attempt = r.cases.iter().find(|c| c.verdict == Verdict::Attempt).unwrap();
    assert!(attempt.summary.as_ref().unwrap().ko.ends_with("Azure가 거부했습니다."));
    for i in &r.incidents {
        assert!(i.links.iter().all(|l| r.labels.contains_key(&l.via)));
    }
    assert!(r.cases.iter().flat_map(|c| &c.priority_because).all(|code| r.labels.contains_key(code)));
}

#[test]
fn a_name_that_a_shell_could_run_gives_no_command() {
    let mut w = World::new();
    w.compromised(PERSON, T0 - HOUR).see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one';rm -rf $(x)")));
    let r = report(w.judge(&[]).cases);
    assert!(r.cases[0].remediation.steps.iter().all(|s| s.guide.as_ref().unwrap().command.is_empty()));
}

#[test]
fn keys_say_what_was_replaced_and_when_they_were_used() {
    let mut w = World::new();
    w.see(event(T0, PERSON, STRANGER_IP, LIST_AI, &ai("model")))
        .see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")))
        .used(&ai("model"), OFFICE_IP, T0 + 60_000)
        .see(with(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &ai("model")), REQ_KEY_NAME, "Key2"));
    let keys = present::key_states(&w.judge(&[]).cases, &w.store, &w.logs());
    let of = |name: &str| keys.iter().find(|k| k.resource_id.ends_with(name)).unwrap();
    assert_eq!((of("/model").use_is_visible, of("/model").last_used_ms), (true, Some(T0 + 60_000)));
    assert_eq!(of("/model").keys.iter().map(|k| (k.state, k.replaced_at_ms)).collect::<Vec<_>>(), [(RemediationState::Open, None), (RemediationState::Done, Some(T0 + HOUR))]);
    assert_eq!((of("/one").use_is_visible, of("/one").last_used_ms), (false, None));
}

#[test]
fn many_secrets_are_fixed_only_when_every_key_is_new() {
    let mut w = World::new();
    for n in 0..DEFAULT_BULK_READS {
        w.see(event(T0 + n as i64, PERSON, STRANGER_IP, LIST_STORAGE, &storage(&format!("s{n}"))));
    }
    let renew = |w: &mut World, n: usize| {
        for key in ["key1", "key2"] {
            w.see(with(event(T0 + HOUR, ADMIN, OFFICE_IP, "Microsoft.Storage/storageAccounts/regenerateKey/action", &storage(&format!("s{n}"))), REQ_KEY_NAME, key));
        }
    };
    (1..DEFAULT_BULK_READS).for_each(|n| renew(&mut w, n));
    assert_eq!(w.case(Topic::BulkRead).remediation.state, RemediationState::Open);
    renew(&mut w, 0);
    assert_eq!(w.case(Topic::BulkRead).remediation.state, RemediationState::Done);
}

/// The database of an earlier version, and the reader of a report, may know fewer fields.
#[test]
fn a_case_without_the_new_fields_is_still_read() {
    let mut w = World::new();
    w.compromised(PERSON, T0 - HOUR).see(event(T0, PERSON, STRANGER_IP, LIST_STORAGE, &storage("one")));
    let mut old = serde_json::to_value(w.case(Topic::SecretExposure)).unwrap();
    for key in ["priority", "priority_because", "incident_id"] {
        old.as_object_mut().unwrap().remove(key);
    }
    for e in old["evidence"].as_array_mut().unwrap() {
        ["id", "addresses", "actor_id", "resource_id"].iter().for_each(|k| { e.as_object_mut().unwrap().remove(*k); });
    }
    let old: Case = serde_json::from_value(old).unwrap();
    let new = w.judge(&[old]).cases;
    assert!(!new[0].incident_id.is_empty() && new[0].history.is_empty());
    let r = report(new);
    assert_eq!(serde_json::from_str::<InvestigationReport>(&serde_json::to_string(&r).unwrap()).unwrap(), r);
}

#[test]
fn a_full_store_is_judged_in_time() {
    let mut w = World::new();
    let who = |n: i64| (format!("user{n}@contoso.example"), format!("{n:08}-1111-1111-1111-111111111111"));
    for n in 0..8_000_i64 {
        let (name, id) = who(n);
        for day in 1..5 {
            w.store.observe_address(&name, &id, &format!("203.{}.{}.9", n / 250, n % 250), T0 - day * DAY_MS);
        }
    }
    for n in 0..200_i64 {
        let (name, id) = who(n);
        w.compromised((&name, &id), T0 - DAY_MS);
    }
    for n in 0..3_800_i64 {
        let (name, id) = who(n % 400);
        w.see(event(T0 - n * 1_000, (&name, &id), &format!("198.18.{}.{}", n % 90, n % 250), LIST_AI, &ai(&format!("model{}", n % 900))));
        w.used(&ai(&format!("model{}", n % 900)), &format!("198.19.{}.{}", n % 90, n % 250), T0 + n);
    }
    let started = std::time::Instant::now();
    let judged = w.judge(&[]);
    println!("WORST {:?} for {} records", started.elapsed(), w.store.len());
    assert!(judged.cases.len() > 300);
    assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
}
