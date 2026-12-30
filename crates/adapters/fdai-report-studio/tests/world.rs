// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An investigation made by the real rules from invented records: documentation addresses (RFC 5737) and
//! made-up names only.

#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::breach_investigation::facts::{fact_from_activity, FactStore, REQ_ERROR_CODE, REQ_KEY_NAME};
use fdai_domain_core::subscription_security_shield::breach_investigation::present::key_states;
use fdai_domain_core::subscription_security_shield::breach_investigation::{
    judge, source_coverage, AccessExplanation, AccessState, AccessWay, AccountState, Act, Actor, ActorKind, Collection, CoverageInput, CoverageState, Fact,
    InvestigationReport, JudgeContext, Priority, Reported, Topic, Verdict,
};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{MandatoryArmEvent, MandatoryMonitoringPolicy};

pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 24 * HOUR;
pub const SUBS: [(&str, &str); 3] = [
    ("00000000-0000-0000-0000-0000000000aa", "sub-example-prod"),
    ("00000000-0000-0000-0000-0000000000bb", "sub-example-data"),
    ("00000000-0000-0000-0000-0000000000cc", "sub-example-dev"),
];
type Who = (&'static str, &'static str);
const THIEF: Who = ("user-a@contoso.example", "11111111-1111-1111-1111-111111111111");
const BACKUP: Who = ("22222222-2222-2222-2222-222222222222", "33333333-3333-3333-3333-333333333333");
const ADMIN: Who = ("admin@contoso.example", "44444444-4444-4444-4444-444444444444");
const OTHER: Who = ("user-b@contoso.example", "55555555-5555-5555-5555-555555555555");
const STRANGER: &str = "203.0.113.7";
const OFFICE: &str = "198.51.100.20";

fn resource(sub: usize, tail: &str) -> String {
    format!("/subscriptions/{}/resourceGroups/rg-example/providers/{tail}", SUBS[sub].0)
}

fn event(at: i64, who: Who, ip: &str, operation: &str, resource: &str) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: at, subscription_id: resource.split('/').nth(2).unwrap_or("").into(), caller: who.0.into(), caller_object_id: who.1.into(), caller_ip: ip.into(),
        operation: operation.into(), resource_id: resource.into(), status: "Succeeded".into(), ..Default::default()
    }
}

/// `extra`: further accounts that nobody has reviewed, for the size of a large installation.
pub fn investigation(now: i64, extra: usize) -> InvestigationReport {
    const STORAGE: &str = "Microsoft.Storage/storageAccounts/listKeys/action";
    const AI: &str = "Microsoft.CognitiveServices/accounts/listKeys/action";
    let mut store = FactStore::default();
    let mut see = |mut ev: MandatoryArmEvent, more: &[(&str, &str)]| {
        for (k, v) in more {
            ev.request_scalars.insert((*k).into(), (*v).into());
        }
        if more.iter().any(|(k, _)| *k == REQ_ERROR_CODE) {
            ev.status = "Failed".into();
        }
        store.add(fact_from_activity(&ev).expect("a known operation"), now);
    };
    let storage = resource(0, "Microsoft.Storage/storageAccounts/stexampleorders");
    let model = resource(1, "Microsoft.CognitiveServices/accounts/ai-example-model");
    let disk = resource(0, "Microsoft.Compute/disks/disk-example-db");
    let t = now - 3 * DAY;
    see(event(t, THIEF, STRANGER, STORAGE, &storage), &[]);
    see(event(t + HOUR, THIEF, STRANGER, AI, &model), &[]);
    see(event(t + 2 * HOUR, THIEF, STRANGER, "Microsoft.Compute/disks/beginGetAccess/action", &disk), &[]);
    see(event(t + 3 * HOUR, THIEF, STRANGER, STORAGE, &resource(2, "Microsoft.Storage/storageAccounts/stexampledev")), &[(REQ_ERROR_CODE, "Forbidden")]);
    see(event(t + 30 * HOUR, ADMIN, OFFICE, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &model), &[(REQ_KEY_NAME, "Key1")]);
    see(event(t + 30 * HOUR, ADMIN, OFFICE, "Microsoft.CognitiveServices/accounts/regenerateKey/action", &model), &[(REQ_KEY_NAME, "Key2")]);
    see(event(t + 20 * HOUR, OTHER, "192.0.2.44", "Microsoft.Compute/virtualMachines/runCommand/action", &resource(1, "Microsoft.Compute/virtualMachines/vm-example-batch")), &[]);
    for day in 0..5 {
        let d = resource(0, "Microsoft.Compute/disks/disk-example-files");
        see(event(now - (6 - day) * DAY, BACKUP, "", "Microsoft.Compute/disks/beginGetAccess/action", &d), &[]);
        see(event(now - (6 - day) * DAY + HOUR, BACKUP, "", "Microsoft.Compute/disks/endGetAccess/action", &d), &[]);
    }
    for n in 0..extra {
        see(event(now - (n as i64 % 20) * DAY - HOUR, OTHER, "192.0.2.44", STORAGE, &resource(n % 3, &format!("Microsoft.Storage/storageAccounts/stexample{n:04}"))), &[]);
    }
    let mut taken = Fact::new(Act::IdentityCompromised, "entra_sign_ins", t - HOUR);
    taken.actor = Actor::new(THIEF.0, THIEF.1);
    store.add(taken, now);
    let mut used = Fact::new(Act::KeyUsed, "ai_requests", t + 5 * HOUR);
    used.resource = model.to_lowercase();
    used.ip = STRANGER.into();
    store.add(used, now);
    store.explain(THIEF.1, &STORAGE.to_lowercase(), &storage.to_lowercase(), &AccessExplanation {
        state: AccessState::Explained, checked_at_ms: now,
        ways: vec![AccessWay { role: "Storage Account Contributor".into(), assignment_id: "a".into(), scope: format!("/subscriptions/{}/resourcegroups/rg-example", SUBS[0].0),
            through_group: true, inherited: true, activated: None, granted_at_ms: Some(t - 40 * DAY), role_changed_at_ms: None }],
        notes: vec![],
    });

    let logs: BTreeSet<String> = [model.to_lowercase()].into();
    let judged = judge(&store, &JudgeContext {
        now_ms: now, policy: &MandatoryMonitoringPolicy::default(), office_ranges: &["198.51.100.0/24".into()], request_logs: &logs, sees_entra_changes: true, exists: &BTreeMap::new(),
    }, &[]);
    let mut cases = judged.cases;
    for c in &mut cases {
        match c.topic {
            Topic::SecretExposure if c.resource_id == storage.to_lowercase() => {
                c.last_report = Some(Reported { at_ms: now - 2 * DAY, verdict: Verdict::Suspected, priority: Priority::P2 });
                for (n, s) in c.remediation.steps.iter_mut().enumerate() {
                    s.entered.owner = "Platform team".into();
                    s.entered.due_ms = Some(now - DAY + 3 * DAY * n as i64);
                    s.entered.reported_done_at_ms = (n == 0).then_some(now - DAY);
                    s.entered.reported_by = if n == 0 { "operator-c@contoso.example".into() } else { String::new() };
                }
            }
            Topic::SecretExposure if c.resource_id == model.to_lowercase() => c.last_report = Some(Reported { at_ms: now - 2 * DAY, verdict: c.verdict, priority: Priority::P1 }),
            _ => {}
        }
    }
    let keys = key_states(&cases, &store, &logs);
    use CoverageState::{NotConnected, Observed, Partial, Unknown};
    let mut coverage = source_coverage(&CoverageInput {
        activity_log: Partial, management_group_log: Observed, tenant_log: NotConnected, entra_sign_ins: Observed, entra_changes: Observed,
        ai_requests: Observed, storage_requests: NotConnected, key_vault: Unknown, publishing: NotConnected, roles: Observed,
    });
    let read = |scope: &str, query: &str, complete: bool, why: &str| Collection {
        scope: scope.into(), query: query.into(), from_ms: now - 20 * DAY, to_ms: now, complete, why_not: why.into(), ..Collection::default()
    };
    coverage[0].collections = SUBS.iter().enumerate().map(|(i, s)| read(s.0, "GET /providers/microsoft.insights/eventtypes/management/values", i != 2, if i == 2 { "read_refused" } else { "" })).collect();
    coverage[5].collections = vec![read("", "AzureDiagnostics | where Category == \"RequestResponse\"", true, "")];
    let mut r = InvestigationReport::new(now, now - 20 * DAY, judged.shortened, cases, coverage).with_states(vec![AccountState {
        id: THIEF.1.into(), name: THIEF.0.into(), kind: ActorKind::User, enabled: Some(false), sessions_revoked_at_ms: Some(now - DAY), roles_left: Some(1), checked_at_ms: Some(now), not_known_because: vec![],
    }], keys);
    r.tenant_id = "66666666-6666-6666-6666-666666666666".into();
    r.subscriptions = SUBS.iter().map(|(id, name)| ((*id).to_string(), (*name).to_string())).collect();
    r
}
