// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Feeds the investigation of a possible breach from what the lanes read, and looks up what they
//! cannot tell: why an act was allowed, and whether something that was left behind is still there.
//!
//! The logs stay in Azure. The database holds one small fact per act and day and the judgement about
//! it. Everything here only reads from Azure.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use fdai_contracts::subscription_security::AttackPathSeverity;
use fdai_domain_core::subscription_security_shield::breach_investigation::access::{action_covers, explain_access, RoleGrant};
use fdai_domain_core::subscription_security_shield::breach_investigation::coverage::{CoverageInput, CoverageState};
use fdai_domain_core::subscription_security_shield::breach_investigation::facts::{
    address_of, fact_from_activity, Actor, Fact, FactStore, Outcome, PersonSignIn, DAY_MS, KEEP_MS, OPERATION_REQUEST_WITH_IDENTITY,
    OPERATION_REQUEST_WITH_KEY, SOURCE_KEY_VAULT, SOURCE_RESOURCE_READ,
};
use fdai_domain_core::subscription_security_shield::breach_investigation::judge::{judge, FollowUp, JudgeContext};
use fdai_domain_core::subscription_security_shield::breach_investigation::operations::Act;
use fdai_domain_core::subscription_security_shield::breach_investigation::{
    AccessExplanation, AccountState, Case, Collection, RemediationState, Reported, StepNote, Topic, Verdict,
};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    AppDeploymentEvent, IdentityRecordKind, IdentityRecordSource, MandatoryArmEvent, MandatoryControlFinding,
    MandatoryEvaluationStatus, MandatoryNotificationChannel, MandatoryPriority,
};
use fdai_domain_core::subscription_security_shield::entra_signin_detector::EntraSignInRecord;
use fdai_domain_core::subscription_security_shield::{key_list_change, KeyListChange};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, Value};
use futures_util::stream::{self, StreamExt as _};
use tokio::time::Instant;

use super::activity_log_direct::{encode, read_activity_log_part, text, LogScope, MANAGEMENT_GROUPS};
use super::collectors::{format_iso_utc, map_activity_rows_to_arm_events, s, ts, u, COVERAGE_ARM_CONCURRENCY};
use super::lanes::{bounded, LaneRun, ARM_CONCURRENCY, ROWS_SEEN};
use super::telemetry_source::MandatoryTelemetrySource;
use super::{arm_event_hash, current_unix_ms, persistence, MandatoryMonitoringObserverState};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

const HOUR_MS: i64 = 3_600_000;
/// Resources looked at, and acts explained, per cycle.
const MAX_LOOKS: usize = 40;
const MAX_EXPLAINED: usize = 20;
/// How often the same resource is looked at again.
const LOOK_AGAIN_MS: i64 = HOUR_MS;
const MAX_FOLLOWED: usize = 200;
/// Uses of a key before it was read tell who used it anyway.
const USES_BEFORE_MS: i64 = 2 * DAY_MS;
const MAX_USES_BACK_MS: i64 = 30 * DAY_MS;
const HISTORY_PART_MS: i64 = 12 * HOUR_MS;
/// Parts of the past per log and cycle. Ninety days take about half a day this way.
const HISTORY_PARTS: usize = 4;
const HISTORY_BUDGET: Duration = Duration::from_secs(60);
const SOURCE_ABOVE: &str = "arm_activity_log_above";
const MAX_MANAGEMENT_GROUPS: usize = 50;
/// The log of a management group is short, and its records can be an hour late.
const ABOVE_OVERLAP_MS: i64 = HOUR_MS;
const SOURCE_KEY_USE: &str = "la_key_use";
const SOURCE_VAULT_READS: &str = "la_vault_reads";
const MAX_SUSPECTS: usize = 100;

/// Requests per day to resources whose key somebody read, with the kind of sign-in. AI services write
/// the caller as `objectId` and leave it empty for a key. Without that field the kind is not known.
pub(super) const LA_KEY_USE_KQL: &str = "\
let Ids = dynamic(__IDS__); \
union isfuzzy=true \
  (datatable(TimeGenerated:datetime, ResourceId:string, CallerIp:string, Kind:string, Status:string)[]), \
  (AzureDiagnostics \
     | where TimeGenerated >= __START__ and ResourceProvider == 'MICROSOFT.COGNITIVESERVICES' and Category == 'RequestResponse' \
     | extend ResourceId = tolower(_ResourceId), Status = tostring(ResultSignature), CallerIp = CallerIPAddress, \
         Who = parse_json(tostring(column_ifexists('properties_s', ''))).objectId \
     | extend Kind = case(isnotempty(coalesce(tostring(Who), tostring(column_ifexists('identity_claim_oid_g', '')), \
             tostring(column_ifexists('identity_claim_appid_g', '')))), 'identity', isnull(Who), 'other', 'key') \
     | project TimeGenerated, ResourceId, CallerIp, Kind, Status), \
  (union isfuzzy=true StorageBlobLogs, StorageFileLogs, StorageQueueLogs, StorageTableLogs \
     | where TimeGenerated >= __START__ \
     | extend ResourceId = extract('^(.*/storageaccounts/[^/]+)', 1, tolower(_ResourceId)), Status = tostring(StatusCode), \
         CallerIp = tostring(split(CallerIpAddress, ':')[0]), \
         Kind = case(AuthenticationType in~ ('AccountKey', 'SAS'), 'key', AuthenticationType =~ 'OAuth', 'identity', 'other') \
     | project TimeGenerated, ResourceId, CallerIp, Kind, Status) \
| where ResourceId in (Ids) \
| summarize Requests = countif(Status !in ('401', '403')), FirstTime = min(TimeGenerated), LastTime = max(TimeGenerated) \
    by ResourceId, CallerIp, Kind, Day = bin(TimeGenerated, 1d) \
| take 5000";

/// What suspects read inside Key Vaults, per day. Everybody else's reads are too many to keep and are
/// judged by `ex-09`.
pub(super) const LA_VAULT_READS_KQL: &str = "\
let Who = dynamic(__WHO__); \
union isfuzzy=true \
  (datatable(TimeGenerated:datetime, ResourceId:string, OperationName:string, Caller:string, CallerOid:string, CallerIp:string, Status:string)[]), \
  (AzureDiagnostics \
     | where TimeGenerated >= __START__ and ResourceProvider == 'MICROSOFT.KEYVAULT' \
     | extend ResourceId = tolower(_ResourceId), CallerIp = tostring(column_ifexists('CallerIPAddress', '')), \
         Status = tostring(column_ifexists('httpStatusCode_d', '')), \
         Caller = coalesce(tostring(column_ifexists('identity_claim_upn_s', '')), \
             tostring(column_ifexists('identity_claim_http_schemas_xmlsoap_org_ws_2005_05_identity_claims_upn_s', '')), tostring(column_ifexists('identity_claim_appid_g', ''))), \
         CallerOid = coalesce(tostring(column_ifexists('identity_claim_oid_g', '')), \
             tostring(column_ifexists('identity_claim_http_schemas_microsoft_com_identity_claims_objectidentifier_g', ''))) \
     | project TimeGenerated, ResourceId, OperationName, Caller, CallerOid, CallerIp, Status), \
  (AZKVAuditLogs \
     | where TimeGenerated >= __START__ \
     | extend ResourceId = tolower(_ResourceId), Claim = parse_json(tostring(Identity)).claim, Status = tostring(HttpStatusCode) \
     | project TimeGenerated, ResourceId, OperationName, \
         Caller = coalesce(tostring(Claim.upn), tostring(Claim['http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn']), tostring(Claim.appid)), \
         CallerOid = coalesce(tostring(Claim.oid), tostring(Claim['http://schemas.microsoft.com/identity/claims/objectidentifier'])), \
         CallerIp = CallerIpAddress, Status) \
| where OperationName in~ ('SecretGet', 'SecretBackup', 'KeyBackup', 'CertificateBackup') \
| where Caller in~ (Who) or CallerOid in~ (Who) \
| summarize Requests = count(), FirstTime = min(TimeGenerated), LastTime = max(TimeGenerated) \
    by ResourceId, OperationName, Caller, CallerOid, CallerIp, Status, Day = bin(TimeGenerated, 1d) \
| take 5000";

/// What survives a restart.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Kept {
    store: FactStore,
    /// Since when records are taken in as they arrive.
    started_ms: i64,
    /// `log -> read back to this time`.
    looked_back: BTreeMap<String, i64>,
    /// `resource -> (exists, when that was read)`.
    exists: BTreeMap<String, (bool, i64)>,
    /// `resource -> since when its request log was read`.
    uses_from: BTreeMap<String, i64>,
    /// `resource -> when its own request log had a record last`.
    request_logs: BTreeMap<String, i64>,
    uses_read_ms: i64,
    /// `code|case -> when people were told`.
    told: BTreeMap<String, i64>,
    /// `case|step -> what people entered`.
    notes: BTreeMap<String, StepNote>,
    /// `case -> how it stood in the last report`.
    reported: BTreeMap<String, Reported>,
    /// Accounts of grave cases.
    accounts: BTreeMap<String, AccountState>,
    tenant: String,
    /// `subscription -> (name, when that was read)`.
    subscriptions: BTreeMap<String, (String, i64)>,
}

#[derive(Default)]
pub(super) struct Investigation {
    kept: Kept,
    cases: Vec<Case>,
    shortened: bool,
    coverage: CoverageInput,
    judged_ms: i64,
    unsaved: bool,
    /// `role definition -> (name, actions, not actions, changed at)`, read once a day.
    roles: BTreeMap<String, (RoleGrant, Option<i64>, i64)>,
    above: (i64, Option<Vec<String>>),
    /// `source -> its latest reads`.
    collections: BTreeMap<&'static str, Vec<Collection>>,
    /// Whose reads inside Key Vaults were asked for, and when. Asked anew after a start.
    vault_readers: BTreeSet<String>,
    vaults_read_ms: i64,
}

impl Investigation {
    /// Resources whose request log arrives.
    fn request_logs(&self, now_ms: i64) -> BTreeSet<String> {
        self.kept.request_logs.iter().filter(|(_, at)| now_ms - **at <= 2 * DAY_MS).map(|(r, _)| r.clone()).collect()
    }
}

fn is_ai(resource: &str) -> bool {
    resource.contains("/microsoft.cognitiveservices/accounts/")
}

fn is_storage(resource: &str) -> bool {
    resource.contains("/microsoft.storage/storageaccounts/")
}

/// `404` is the only answer that proves an absence.
fn is_gone(error: &str) -> bool {
    error.starts_with("http 404") || error.starts_with("http_404")
}

const READ_ROLES: &str = "Microsoft.Authorization/roleAssignments/read";
const ROLES_NOT_READABLE: &str = "roles_not_readable_here";

/// Whether FDAI may see every role assignment at a place. Without that right Azure answers `200` and
/// leaves out what FDAI may not see, so an empty list alone proves nothing.
async fn may_read_roles(src: &dyn MandatoryTelemetrySource, per_call: Duration, scope: &str) -> Result<bool, String> {
    let own = bounded(per_call, src.arm_get(&format!("{scope}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01"))).await?;
    let covers = |p: &Value, list: &str| p.get(list).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).any(|a| action_covers(a, READ_ROLES));
    Ok(own.get("value").and_then(Value::as_array).into_iter().flatten().any(|p| covers(p, "actions") && !covers(p, "notActions")))
}

/// Path that shows the resource itself. `None` for kinds that no step asks about.
fn look_path(resource: &str) -> Option<String> {
    let version = [
        ("/roleassignments/", "2022-04-01"),
        ("/microsoft.cognitiveservices/accounts/", "2023-05-01"),
        ("/microsoft.storage/storageaccounts/", "2023-01-01"),
        ("/microsoft.compute/disks/", "2023-04-02"),
        ("/microsoft.compute/snapshots/", "2023-04-02"),
        ("/microsoft.managedidentity/userassignedidentities/", "2023-01-31"),
    ]
    .iter()
    .find_map(|(kind, version)| resource.contains(kind).then_some(*version))?;
    let id = match resource.split_once("/federatedidentitycredentials") {
        Some((identity, _)) => identity,
        None => resource,
    };
    Some(format!("{id}?api-version={version}"))
}

/// Control that people know this kind of act by.
fn control_of(case: &Case) -> &'static str {
    let op = case.evidence.first().map_or("", |e| e.operation.as_str());
    match case.topic {
        Topic::BulkRead => "fdai.mon.ex-03",
        Topic::TemporaryAccess => "fdai.mon.al-22",
        Topic::RoleAssignment => "fdai.mon.al-06",
        Topic::AiAccount => "fdai.mon.al-08",
        Topic::IdentityCredential if case.resource_id.contains("/userassignedidentities/") => "fdai.mon.al-26",
        Topic::IdentityCredential => "fdai.mon.ex-07",
        _ if op.starts_with("microsoft.cognitiveservices/") => "fdai.mon.al-19",
        _ if op.starts_with("microsoft.storage/") => "fdai.mon.al-21",
        _ if op.starts_with("microsoft.containerservice/") => "fdai.mon.al-23",
        _ if op.starts_with("microsoft.keyvault/") => "fdai.mon.ex-09",
        _ if op.starts_with("microsoft.web/") => "fdai.mon.al-04",
        _ => "fdai.mon.al-29",
    }
}

/// One finding for each identity and kind of message, whatever number of resources it is about.
fn follow_up_findings(told: &mut BTreeMap<String, i64>, follow_ups: &[FollowUp], cases: &[Case], not_before_ms: i64) -> Vec<MandatoryControlFinding> {
    let by_id: BTreeMap<&str, &Case> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut groups: BTreeMap<(&str, &str), Vec<(&Case, i64)>> = BTreeMap::new();
    for f in follow_ups {
        // The past that is read back after an installation is shown, not alerted.
        if f.at_ms < not_before_ms || told.contains_key(&format!("{}|{}", f.code, f.case_id)) {
            continue;
        }
        if let Some(case) = by_id.get(f.case_id.as_str()) {
            groups.entry((f.code, &case.actor.id)).or_default().push((case, f.at_ms));
        }
    }
    let mut out = Vec::new();
    for ((code, _), mut about) in groups {
        about.sort_by_key(|(case, at)| (*at, case.id.as_str()));
        let (case, at) = about[0];
        let (title_en, title_ko) = match code {
            "key_used_by_stranger" => ("A key was used from an unfamiliar network after it was read", "조회된 키가 처음 보는 네트워크에서 사용되었습니다"),
            "many_secrets_after_new_right" => ("An identity with a new role read many secrets", "최근 권한을 받은 주체가 비밀 값을 대량으로 조회했습니다"),
            _ => ("An exposed key or right is still open after a day", "노출된 키나 권한이 하루가 지나도 정리되지 않았습니다"),
        };
        out.push(MandatoryControlFinding {
            control_id: control_of(case).to_string(),
            priority: MandatoryPriority::High,
            severity: AttackPathSeverity::High,
            channel: MandatoryNotificationChannel::TeamsSms,
            direct_azure_alert_sms: false,
            status: MandatoryEvaluationStatus::Violated,
            actor: if case.actor.name.is_empty() { case.actor.id.clone() } else { case.actor.name.clone() },
            source_ip: case.source_ips.first().cloned().unwrap_or_default(),
            target_resource: if case.resource_id.is_empty() { format!("/subscriptions/{}", case.subscription_id) } else { case.resource_id.clone() },
            subscription_id: case.subscription_id.clone(),
            event_time_ms: at,
            title_en: title_en.to_string(),
            title_ko: title_ko.to_string(),
            evidence: vec![format!("investigation={code}"), format!("resources={}", about.len()), format!("case={}", case.id)],
            governance_proposal_hint: None,
        });
        for (case, _) in about {
            told.insert(format!("{code}|{}", case.id), at);
        }
    }
    out
}

/// Sign-in anomalies that end with somebody being in.
const TAKEOVER_SIGNS: [&str; 16] = [
    "entra-risk", "entra-ip-spray-compromise", "entra-breakout", "entra-mfa-fatigue-compromise", "entra-impossible-travel",
    "entra-ropc-bypass", "entra-xtenant-ropc-bypass", "entra-mfa-block-then-sf", "entra-cog-token", "entra-device-code",
    "entra-sp-revoked-secret", "entra-sp-multi-ip-replay", "entra-sp-key-reuse", "entra-sp-cross-sweep",
    "entra-proxy-pool-takeover", "entra-mfa-xcountry-jump",
];

/// What another control found out about an account. Only what speaks about the account itself: an
/// unusual act makes nobody a suspect.
fn identity_fact(f: &MandatoryControlFinding) -> Option<Fact> {
    if f.status != MandatoryEvaluationStatus::Violated || f.control_id != "fdai.mon.ex-01" || f.priority != MandatoryPriority::High {
        return None;
    }
    // Only signs that the account itself may be in other hands: a victim of failed guesses is no suspect.
    let is_sign = !f.title_en.contains("(entra-") || TAKEOVER_SIGNS.iter().any(|sign| f.title_en.contains(&format!("({sign}-")));
    if !is_sign {
        return None;
    }
    let text = f.evidence.join(" ").to_ascii_lowercase();
    // The password was wrong, or the sign-in was stopped: nobody got in.
    if text.contains("outcome=failure") && !text.contains("confirmedcompromised") {
        return None;
    }
    let act = if text.contains("confirmedcompromised") { Act::IdentityCompromised } else { Act::IdentitySuspected };
    let mut fact = Fact::new(act, "entra_sign_ins", f.event_time_ms);
    fact.actor = Actor::new(&f.actor, "");
    fact.ip.clone_from(&f.source_ip);
    fact.values.insert(String::from("control"), f.control_id.clone());
    fact.actor.is_known().then_some(fact)
}

/// Changes of the secrets of applications in the Entra audit log.
fn credential_fact(row: &Value, now_ms: i64) -> Option<Fact> {
    let op = s(row, "OperationName").to_ascii_lowercase();
    let is_list = op.contains("certificates and secrets");
    if !is_list && !op.contains("service principal credentials") && !op.contains("federated identity credential") {
        return None;
    }
    let act = if is_list {
        let targets: Vec<Value> = serde_json::from_str(&s(row, "Targets")).unwrap_or_default();
        let properties = targets.iter().filter_map(|t| t.get("modifiedProperties").and_then(Value::as_array)).flatten();
        if key_list_change(properties) == KeyListChange::NoneAdded { Act::CredentialRemoved } else { Act::CredentialAdded }
    } else if op.starts_with("remove") || op.starts_with("delete") {
        Act::CredentialRemoved
    } else {
        Act::CredentialAdded
    };
    let target = s(row, "TargetId").to_ascii_lowercase();
    if target.is_empty() {
        return None;
    }
    let mut fact = Fact::new(act, "entra_changes", ts(row, "TimeGenerated", now_ms));
    if !matches!(s(row, "Result").to_ascii_lowercase().as_str(), "" | "success") {
        fact.outcome = Outcome::Failed;
    }
    fact.actor = Actor::new(&s(row, "Actor"), &s(row, "ActorId"));
    fact.ip = s(row, "ActorIp");
    fact.operation = op;
    // The audit log names the application; its service principal acts. Both share the application ID.
    let app = s(row, "TargetAppId").to_ascii_lowercase();
    fact.values.insert(String::from("principal"), if app.is_empty() { target.clone() } else { app });
    fact.resource = target;
    Some(fact)
}

fn publishing_fact(d: &AppDeploymentEvent) -> Fact {
    let mut fact = Fact::new(Act::PublishingAccess, "publishing", d.timestamp_ms);
    fact.actor = Actor::new(&d.caller, "");
    fact.ip.clone_from(&d.caller_ip);
    fact.resource = d.resource_id.trim_end_matches('/').to_ascii_lowercase();
    fact.subscription.clone_from(&d.subscription_id);
    fact.operation.clone_from(&d.method);
    fact
}

fn key_use_fact(row: &Value, now_ms: i64) -> Option<Fact> {
    let kind = s(row, "Kind");
    let count = u32::try_from(u(row, "Requests")).unwrap_or(u32::MAX);
    if count == 0 || !matches!(kind.as_str(), "key" | "identity") {
        return None;
    }
    let resource = s(row, "ResourceId").to_ascii_lowercase();
    let mut fact = Fact::new(Act::KeyUsed, if is_ai(&resource) { "ai_requests" } else { "storage_requests" }, ts(row, "FirstTime", now_ms));
    fact.last_ms = ts(row, "LastTime", now_ms);
    fact.count = count;
    fact.ip = s(row, "CallerIp");
    if address_of(&fact.ip).is_none() {
        fact.ip.clear();
    }
    fact.operation = String::from(if kind == "key" { OPERATION_REQUEST_WITH_KEY } else { OPERATION_REQUEST_WITH_IDENTITY });
    fact.subscription = resource.split('/').nth(2).unwrap_or("").to_string();
    fact.resource = resource;
    Some(fact)
}

fn vault_read_fact(row: &Value, now_ms: i64) -> Option<Fact> {
    let resource = s(row, "ResourceId").to_ascii_lowercase();
    let actor = Actor::new(&s(row, "Caller"), &s(row, "CallerOid"));
    if resource.is_empty() || !actor.is_known() {
        return None;
    }
    let mut fact = Fact::new(Act::SecretRead, SOURCE_KEY_VAULT, ts(row, "FirstTime", now_ms));
    // Azure writes the code as a number or as text such as `403.0`.
    let status = row.get("Status").map(|v| v.as_str().map_or_else(|| v.to_string(), String::from)).unwrap_or_default();
    fact.outcome = match status.split('.').next().unwrap_or("") {
        "401" | "403" => Outcome::Refused,
        code if code.starts_with('4') || code.starts_with('5') => Outcome::Failed,
        "" => Outcome::Unconfirmed,
        _ => Outcome::Succeeded,
    };
    fact.actor = actor;
    fact.last_ms = ts(row, "LastTime", now_ms);
    fact.count = u32::try_from(u(row, "Requests")).unwrap_or(u32::MAX).max(1);
    fact.ip = s(row, "CallerIp");
    if address_of(&fact.ip).is_none() {
        fact.ip.clear();
    }
    fact.operation = format!("microsoft.keyvault/{}", s(row, "OperationName").to_ascii_lowercase());
    fact.subscription = resource.split('/').nth(2).unwrap_or("").to_string();
    fact.resource = resource;
    Some(fact)
}

pub(super) fn sign_in_of(row: &Value, now_ms: i64) -> Option<PersonSignIn> {
    let is_new = row.get("EarlierSignIn").is_none_or(|v| !(v == &Value::Bool(true) || v.as_str() == Some("true")));
    (s(row, "ResultType") == "0" && is_new).then(|| PersonSignIn {
        at_ms: ts(row, "TimeGenerated", now_ms),
        user: s(row, "UserPrincipalName"),
        user_id: s(row, "UserId"),
        ip: s(row, "IPAddress"),
        carrier: s(row, "AutonomousSystemNumber"),
        country: s(row, "Location"),
    })
}

/// Microsoft Graph names no carrier in the version that every tenant may read.
pub(super) fn sign_in_from_graph(r: &EntraSignInRecord) -> Option<PersonSignIn> {
    (r.error_code == Some(0) && !r.is_context()).then(|| PersonSignIn {
        at_ms: r.timestamp_ms,
        user: r.user_principal_name.clone(),
        user_id: String::new(),
        ip: r.ip_address.clone(),
        carrier: String::new(),
        country: r.country_or_region.clone(),
    })
}

/// A copy of the event as a first, incomplete record of it would have been.
pub(super) fn without_details(ev: &MandatoryArmEvent) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: ev.timestamp_ms,
        subscription_id: ev.subscription_id.clone(),
        caller: ev.caller.clone(),
        caller_object_id: ev.caller_object_id.clone(),
        caller_ip: ev.caller_ip.clone(),
        operation: ev.operation.clone(),
        resource_id: ev.resource_id.clone(),
        status: ev.status.clone(),
        ..MandatoryArmEvent::default()
    }
}

/// What the baseline lane gives to an investigation.
#[derive(Default)]
pub(super) struct BaselineRecords {
    pub sign_ins: Vec<PersonSignIn>,
    /// Entra audit rows, from Log Analytics or Microsoft Graph.
    pub directory_rows: Vec<Value>,
}

impl MandatoryMonitoringObserverState {
    /// Takes new Activity Log events and findings in. `false` when that could not be saved, so the
    /// caller must not mark the events as read yet.
    pub(super) async fn investigate_events(
        &self,
        events: &[MandatoryArmEvent],
        replaced: &[MandatoryArmEvent],
        findings: &[MandatoryControlFinding],
        now_ms: i64,
    ) -> bool {
        let mut guard = self.investigation.lock().await;
        let inv = &mut *guard;
        for ev in events {
            let fact = fact_from_activity(ev);
            let key = arm_event_hash(ev);
            if let Some(old) = replaced.iter().find(|old| arm_event_hash(old) == key) {
                match fact_from_activity(old) {
                    Some(earlier) => inv.kept.store.replace(&earlier, fact, now_ms),
                    None => {
                        fact.map(|f| inv.kept.store.add(f, now_ms));
                    }
                }
                inv.unsaved = true;
                continue;
            }
            if let Some(fact) = fact {
                inv.unsaved |= inv.kept.store.add(fact, now_ms);
            } else if !ev.caller_ip.is_empty() && !fdai_domain_core::subscription_security_shield::mandatory_monitoring::is_failed_activity(&ev.status) {
                inv.unsaved |= inv.kept.store.observe_address(&ev.caller, &ev.caller_object_id, &ev.caller_ip, ev.timestamp_ms);
            }
        }
        for fact in findings.iter().filter_map(identity_fact) {
            inv.unsaved |= inv.kept.store.add_later(fact, now_ms);
        }
        self.judge_and_save(inv, now_ms).await
    }

    pub(super) async fn investigate_publishing(&self, deployments: &[AppDeploymentEvent], now_ms: i64) {
        let mut inv = self.investigation.lock().await;
        for d in deployments {
            let added = inv.kept.store.add_later(publishing_fact(d), now_ms);
            inv.unsaved |= added;
        }
    }

    /// Judges what is known and queues what people should hear of.
    async fn judge_and_save(&self, inv: &mut Investigation, now_ms: i64) -> bool {
        if inv.kept.started_ms == 0 {
            inv.kept.started_ms = now_ms;
            inv.unsaved = true;
        }
        // Without a change only time passes, and for that once an hour is enough.
        if !inv.unsaved && now_ms - inv.judged_ms < HOUR_MS {
            return true;
        }
        inv.kept.store.prune(now_ms);
        let policy = self.policy();
        let request_logs = inv.request_logs(now_ms);
        let judgement = judge(
            &inv.kept.store,
            &JudgeContext {
                now_ms,
                policy: &policy,
                office_ranges: &[],
                request_logs: &request_logs,
                sees_entra_changes: inv.coverage.entra_changes == CoverageState::Observed,
                exists: &inv.kept.exists,
            },
            &inv.cases,
        );
        inv.shortened = judgement.shortened;
        inv.kept.told.retain(|_, at| now_ms - *at <= KEEP_MS);
        let findings = follow_up_findings(&mut inv.kept.told, &judgement.follow_ups, &judgement.cases, inv.kept.started_ms);
        inv.cases = judgement.cases;
        inv.judged_ms = now_ms;
        let queued = findings.is_empty() || self.enqueue_findings(&findings).await;
        let saved = self.save_investigation(inv, now_ms).await;
        inv.unsaved = !saved;
        queued && saved
    }

    async fn save_investigation(&self, inv: &Investigation, now_ms: i64) -> bool {
        if !self.persistence.is_pg_configured() {
            return true;
        }
        let (Ok(kept), Ok(cases)) = (serde_json::to_value(&inv.kept), serde_json::to_value(&inv.cases)) else { return false };
        // The facts come first: cases can be judged again from them, but not the other way round.
        self.save_blob(persistence::INVESTIGATION_FACTS_BLOB_KEY, &kept, now_ms).await
            && self.save_blob(persistence::INVESTIGATION_CASES_BLOB_KEY, &cases, now_ms).await
    }

    pub(super) async fn hydrate_investigation(&self, now_ms: i64) -> Result<(), String> {
        let load = |key| self.persistence.load_state_blobs(key, false, now_ms);
        let first = |blobs: Vec<(String, Value)>| blobs.into_iter().next().map(|(_, blob)| blob);
        let (facts, cases) = (first(load(persistence::INVESTIGATION_FACTS_BLOB_KEY).await?), first(load(persistence::INVESTIGATION_CASES_BLOB_KEY).await?));
        let mut inv = self.investigation.lock().await;
        if inv.kept.started_ms != 0 {
            return Ok(());
        }
        if let Some(kept) = facts.and_then(|blob| serde_json::from_value(blob).ok()) {
            inv.kept = kept;
        }
        // One by one, so that a case of an older shape costs only its own history.
        if let Some(Value::Array(cases)) = cases {
            inv.cases = cases.into_iter().filter_map(|c| serde_json::from_value(c).ok()).collect();
        }
        Ok(())
    }

    // ---------------------------------------------------------------------------------------------
    // Logs above the subscriptions
    // ---------------------------------------------------------------------------------------------

    /// Management groups that this identity may read; `None` when the list was refused.
    async fn management_groups(&self, src: &dyn MandatoryTelemetrySource, per_call: Duration, now_ms: i64) -> Option<Vec<String>> {
        let known = self.investigation.lock().await.above.clone();
        if known.0 != 0 && now_ms - known.0 < HOUR_MS {
            return known.1;
        }
        let answer = bounded(per_call, src.arm_get("/providers/Microsoft.Management/managementGroups?api-version=2020-05-01")).await;
        let groups = answer.ok().map(|answer| {
            let list = answer.get("value").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut groups: Vec<String> = list.iter().map(|g| text(g, "/name")).filter(|n| !n.is_empty()).map(|n| format!("{MANAGEMENT_GROUPS}{n}")).collect();
            groups.sort();
            groups
        });
        self.investigation.lock().await.above = (now_ms, groups.clone());
        groups
    }

    /// The records of the subscriptions, followed by those of the logs above them. In this order a
    /// record that is in both keeps its subscription.
    pub(super) async fn with_logs_above(&self, mut rows: Vec<Value>, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, now_ms: i64) -> Vec<Value> {
        rows.extend(self.read_logs_above(src, run, now_ms).await);
        rows
    }

    /// Reads the logs of the management groups and of the tenant. Without the right to do so the
    /// report names the gap; the lane itself stays healthy, because subscriptions do not depend on it.
    async fn read_logs_above(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, now_ms: i64) -> Vec<Value> {
        // Without a monitored subscription there is nothing these logs would add to.
        if !self.collection.activity_log_direct || self.monitored_scopes(current_unix_ms()).await.is_empty() {
            return Vec::new();
        }
        let per_call = run.per_call;
        let deadline = Instant::now() + run.remaining().unwrap_or_default() / 4;
        let groups = self.management_groups(src, per_call, now_ms).await;
        let mut scopes: Vec<LogScope> = groups.iter().flatten().take(MAX_MANAGEMENT_GROUPS).cloned().map(LogScope::Above).collect();
        scopes.push(LogScope::Above(String::new()));
        let reads: Vec<(LogScope, i64)> = {
            let positions = self.source_positions.read().await;
            scopes.into_iter().map(|scope| {
                let from = positions.start(SOURCE_ABOVE, &scope.key(), now_ms, ABOVE_OVERLAP_MS).since_ms;
                (scope, from)
            }).collect()
        };
        let answers: Vec<(LogScope, i64, Result<Vec<Value>, String>)> = stream::iter(reads)
            .map(|(scope, from)| async move {
                let answer = read_activity_log_part(src, &scope, (from, now_ms), per_call, deadline).await;
                (scope, from, answer)
            })
            .buffered(COVERAGE_ARM_CONCURRENCY)
            .collect()
            .await;
        let (mut rows, mut read, mut refused) = (Vec::new(), 0_usize, 0_usize);
        let mut tenant = CoverageState::NotConnected;
        let (mut group_reads, mut tenant_reads) = (Vec::new(), Vec::new());
        for (scope, from, answer) in answers {
            let is_tenant = matches!(&scope, LogScope::Above(path) if path.is_empty());
            let read_of = Collection {
                scope: scope.key(),
                query: report::activity_log_query(&scope, None),
                from_ms: from,
                to_ms: now_ms,
                rows: answer.as_ref().ok().map(|rows| rows.len() as u64),
                complete: answer.is_ok(),
                why_not: answer.as_ref().err().map_or("", |e| report::why_not(e)).to_string(),
            };
            if is_tenant { tenant_reads.push(read_of) } else { group_reads.push(read_of) }
            match answer {
                Ok(found) => {
                    rows.extend(found);
                    run.advances.push((String::from(SOURCE_ABOVE), scope.key(), now_ms));
                    if is_tenant { tenant = CoverageState::Observed } else { read += 1 }
                }
                Err(_) if is_tenant => {}
                Err(_) => refused += 1,
            }
        }
        let too_many = groups.as_ref().is_some_and(|g| g.len() > MAX_MANAGEMENT_GROUPS);
        let mut inv = self.investigation.lock().await;
        inv.collections.insert("management_group_log", group_reads);
        inv.collections.insert("tenant_log", tenant_reads);
        inv.coverage.tenant_log = tenant;
        inv.coverage.management_group_log = match (read, refused) {
            (0, _) => CoverageState::NotConnected,
            (_, 0) if !too_many => CoverageState::Observed,
            _ => CoverageState::Partial,
        };
        rows
    }

    // ---------------------------------------------------------------------------------------------
    // Every quarter of an hour: sign-ins, use of keys, the state of resources, reasons, and the past
    // ---------------------------------------------------------------------------------------------

    pub(super) async fn investigate_baseline(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        workspaces: &[String],
        records: BaselineRecords,
        now_ms: i64,
    ) {
        {
            let mut guard = self.investigation.lock().await;
            let inv = &mut *guard;
            let before = inv.kept.store.clone();
            let mut sign_ins = records.sign_ins;
            sign_ins.sort_by_key(|s| s.at_ms);
            for s in &sign_ins {
                inv.kept.store.observe_sign_in(s, now_ms);
            }
            for fact in records.directory_rows.iter().filter_map(|r| credential_fact(r, now_ms)) {
                inv.kept.store.add_later(fact, now_ms);
            }
            inv.unsaved |= inv.kept.store != before;
        }
        self.read_key_use(src, run, workspaces, now_ms).await;
        self.read_vaults_of_suspects(src, run, workspaces, now_ms).await;
        self.look_at_resources(src, run, now_ms).await;
        self.explain_acts(src, run, now_ms).await;
        self.look_at_accounts(src, run, now_ms).await;
        self.name_subscriptions(src, run, now_ms).await;
        self.note_coverage(run, now_ms).await;
        self.read_the_past(src, run, now_ms).await;
        let mut inv = self.investigation.lock().await;
        self.judge_and_save(&mut inv, now_ms).await;
    }

    /// Who used the services whose keys were read. Whole days are read again, so a day is replaced.
    async fn read_key_use(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, workspaces: &[String], now_ms: i64) {
        let (new, known) = {
            let inv = self.investigation.lock().await;
            let mut read_at: BTreeMap<String, i64> = BTreeMap::new();
            for f in inv.kept.store.facts() {
                if matches!(f.act, Act::SecretRead | Act::AiAccountCreated) && f.outcome.took_effect() && (is_ai(&f.resource) || is_storage(&f.resource)) {
                    let at = read_at.entry(f.resource.clone()).or_insert(f.first_ms);
                    *at = (*at).min(f.first_ms);
                }
            }
            // The latest reads first, should there be more than one query can take.
            let mut followed: Vec<(String, i64)> = read_at.into_iter().collect();
            followed.sort_by_key(|(r, at)| (std::cmp::Reverse(*at), r.clone()));
            followed.truncate(MAX_FOLLOWED);
            let is_known = |r: &str, at: i64| inv.kept.uses_from.get(r).is_some_and(|from| *from <= at - USES_BEFORE_MS || *from <= now_ms - MAX_USES_BACK_MS + DAY_MS);
            let (known, new): (Vec<_>, Vec<_>) = followed.into_iter().partition(|(r, at)| is_known(r, *at));
            let is_due = now_ms - inv.kept.uses_read_ms >= HOUR_MS;
            (new, if is_due { known } else { Vec::new() })
        };
        if workspaces.is_empty() {
            return;
        }
        let day = |ms: i64| ms.div_euclid(DAY_MS) * DAY_MS;
        let oldest = new.iter().map(|(_, at)| *at - USES_BEFORE_MS).min().unwrap_or(now_ms).max(now_ms - MAX_USES_BACK_MS);
        for (list, from, is_regular) in [(new, day(oldest), false), (known, day(now_ms - DAY_MS), true)] {
            if list.is_empty() {
                continue;
            }
            let ids: Vec<&str> = list.iter().map(|(r, _)| r.as_str()).filter(|r| !r.contains(['\'', '\\'])).collect();
            let kql = LA_KEY_USE_KQL
                .replace("__IDS__", &serde_json::to_string(&ids).unwrap_or_else(|_| String::from("[]")))
                .replace("__START__", &format!("datetime({})", format_iso_utc(from)));
            let timespan = format!("{}/{}", format_iso_utc(from), format_iso_utc(now_ms + 10 * 60_000));
            let Some(rows) = self.la_multi(run, src, workspaces, SOURCE_KEY_USE, &kql, &timespan).await else { continue };
            // A failed workspace may hold the only uses, and a cut answer lost some of them.
            let is_whole = run.gap_of(SOURCE_KEY_USE).is_none();
            let mut guard = self.investigation.lock().await;
            let inv = &mut *guard;
            for (code, of) in [("ai_requests", is_ai as fn(&str) -> bool), ("storage_requests", is_storage)] {
                if ids.iter().any(|r| of(r)) {
                    let count = rows.iter().filter(|row| of(&s(row, "ResourceId").to_ascii_lowercase())).count();
                    inv.collections.insert(code, vec![Collection {
                        scope: String::new(), query: kql.clone(), from_ms: from, to_ms: now_ms, rows: Some(count as u64), complete: is_whole,
                        why_not: String::from(if is_whole { "" } else { "answer_was_cut" }),
                    }]);
                }
            }
            for row in &rows {
                let resource = s(row, "ResourceId").to_ascii_lowercase();
                let at = ts(row, "LastTime", now_ms);
                let seen = inv.kept.request_logs.entry(resource).or_insert(at);
                *seen = (*seen).max(at);
                if let Some(fact) = key_use_fact(row, now_ms) {
                    inv.kept.store.set(fact, now_ms);
                }
            }
            if is_whole {
                if is_regular {
                    inv.kept.uses_read_ms = now_ms;
                } else {
                    for (r, _) in list {
                        inv.kept.uses_from.insert(r, from);
                    }
                }
            }
            inv.kept.request_logs.retain(|_, at| now_ms - *at <= KEEP_MS);
            inv.unsaved = true;
        }
    }

    /// What suspects read inside Key Vaults since they became suspects. Asked again every hour, and at
    /// once for a new suspect; whole days are read, so a day is replaced.
    async fn read_vaults_of_suspects(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, workspaces: &[String], now_ms: i64) {
        let (who, since) = {
            let inv = self.investigation.lock().await;
            let grave = inv.cases.iter().filter(|c| matches!(c.verdict, Verdict::ConfirmedBreach | Verdict::Suspected)).map(|c| (&c.actor, c.first_ms));
            let signs = inv.kept.store.facts().filter(|f| matches!(f.act, Act::IdentityCompromised | Act::IdentitySuspected)).map(|f| (&f.actor, f.first_ms));
            let mut found: BTreeMap<&str, i64> = BTreeMap::new();
            for (actor, at) in grave.chain(signs) {
                for name in [&actor.id, &actor.name] {
                    if !name.is_empty() && !name.contains(['\'', '\\', '[']) {
                        let first = found.entry(name).or_insert(at);
                        *first = (*first).min(at);
                    }
                }
            }
            let mut found: Vec<(&str, i64)> = found.into_iter().collect();
            found.sort_by_key(|(name, at)| (std::cmp::Reverse(*at), *name));
            found.truncate(MAX_SUSPECTS);
            let who: BTreeSet<String> = found.iter().map(|(name, _)| (*name).to_string()).collect();
            if who.is_empty() || workspaces.is_empty() || (now_ms - inv.vaults_read_ms < HOUR_MS && who.is_subset(&inv.vault_readers)) {
                return;
            }
            (who, found.iter().map(|(_, at)| *at).min().unwrap_or(now_ms))
        };
        let from = (since - DAY_MS).max(now_ms - MAX_USES_BACK_MS).div_euclid(DAY_MS) * DAY_MS;
        let kql = LA_VAULT_READS_KQL
            .replace("__WHO__", &serde_json::to_string(&who).unwrap_or_else(|_| String::from("[]")))
            .replace("__START__", &format!("datetime({})", format_iso_utc(from)));
        let timespan = format!("{}/{}", format_iso_utc(from), format_iso_utc(now_ms + 10 * 60_000));
        let Some(rows) = self.la_multi(run, src, workspaces, SOURCE_VAULT_READS, &kql, &timespan).await else { return };
        let is_whole = run.gap_of(SOURCE_VAULT_READS).is_none();
        let mut guard = self.investigation.lock().await;
        let inv = &mut *guard;
        let read = Collection {
            scope: String::new(), query: kql, from_ms: from, to_ms: now_ms, rows: Some(rows.len() as u64), complete: is_whole,
            why_not: String::from(if is_whole { "" } else { "answer_was_cut" }),
        };
        inv.collections.insert(SOURCE_KEY_VAULT, vec![read]);
        for fact in rows.iter().filter_map(|row| vault_read_fact(row, now_ms)) {
            inv.kept.store.set(fact, now_ms);
            inv.unsaved = true;
        }
        if is_whole {
            inv.vaults_read_ms = now_ms;
            inv.vault_readers = who;
        }
    }

    /// Looks at the resources of open cases: an assignment that is gone, a replaced key, or a link
    /// that ended is proof even without its own record.
    async fn look_at_resources(&self, src: &dyn MandatoryTelemetrySource, run: &LaneRun, now_ms: i64) {
        let wanted: Vec<(String, String)> = {
            let inv = self.investigation.lock().await;
            let last = |r: &str| inv.kept.exists.get(r).map_or(0, |(_, at)| *at);
            let open = inv.cases.iter().filter(|c| {
                matches!(c.verdict, Verdict::ConfirmedBreach | Verdict::Suspected | Verdict::NeedsReview)
                    && c.remediation.steps.iter().any(|s| matches!(s.state, RemediationState::Open | RemediationState::Unknown))
            });
            let mut all: BTreeSet<&str> = open.map(|c| c.resource_id.as_str()).collect();
            all.extend(inv.kept.store.facts().filter(|f| f.act == Act::CredentialAdded && f.value("principal").is_empty()).map(|f| f.resource.as_str()));
            let mut due: Vec<&str> = all.into_iter().filter(|r| now_ms - last(r) >= LOOK_AGAIN_MS).collect();
            due.sort_by_key(|r| last(r));
            due.into_iter().filter_map(|r| Some((r.to_string(), look_path(r)?))).take(MAX_LOOKS).collect()
        };
        if wanted.is_empty() || run.remaining().is_none() {
            return;
        }
        let per_call = run.per_call;
        let answers: Vec<(String, Result<Value, String>)> = stream::iter(wanted)
            .map(|(r, path)| async move { (r, bounded(per_call, src.arm_get(&path)).await) })
            .buffer_unordered(ARM_CONCURRENCY)
            .collect()
            .await;
        let mut guard = self.investigation.lock().await;
        let inv = &mut *guard;
        for (resource, answer) in answers {
            let found = match answer {
                Ok(found) => found,
                Err(e) if is_gone(&e) => {
                    inv.kept.exists.insert(resource, (false, now_ms));
                    inv.unsaved = true;
                    continue;
                }
                Err(_) => continue,
            };
            inv.kept.exists.insert(resource.clone(), (true, now_ms));
            inv.unsaved = true;
            if is_storage(&resource) {
                for slot in ["1", "2"] {
                    let Some(at) = parse_iso8601_utc_ms(&text(&found, &format!("/properties/keyCreationTime/key{slot}"))) else { continue };
                    // A record of the replacement tells more: a suspect may have done it.
                    let on_record = inv.kept.store.facts().any(|f| f.act == Act::SecretReplaced && f.resource == resource && (f.last_ms - at).abs() <= HOUR_MS);
                    if !on_record {
                        let mut fact = Fact::new(Act::SecretReplaced, SOURCE_RESOURCE_READ, at);
                        fact.resource.clone_from(&resource);
                        fact.values.insert(String::from("slot"), String::from(slot));
                        inv.kept.store.add_later(fact, now_ms);
                    }
                }
            }
            let disk = text(&found, "/properties/diskState").to_ascii_lowercase();
            if !disk.is_empty() && !disk.starts_with("activesas") {
                let mut fact = Fact::new(Act::AccessEnded, SOURCE_RESOURCE_READ, now_ms);
                fact.resource.clone_from(&resource);
                inv.kept.store.add_later(fact, now_ms);
            }
            let principal = text(&found, "/properties/principalId");
            if resource.contains("/userassignedidentities/") && !principal.is_empty() {
                inv.kept.store.name_principal(&resource, &principal);
            }
        }
        let cutoff = now_ms - KEEP_MS;
        inv.kept.exists.retain(|_, (_, at)| *at >= cutoff);
    }

    /// Asks Azure which roles of an identity reach the resource, and compares them with the act.
    async fn explain_acts(&self, src: &dyn MandatoryTelemetrySource, run: &LaneRun, now_ms: i64) {
        let wanted: Vec<(String, String, String)> = {
            let inv = self.investigation.lock().await;
            let mut open: Vec<&Fact> = inv
                .kept
                .store
                .facts()
                .filter(|f| {
                    matches!(f.act, Act::SecretRead | Act::AccessIssued | Act::RemoteCommand | Act::RoleGranted | Act::PolicyWeakened)
                        && f.outcome.took_effect() && f.access.is_none() && f.source != SOURCE_KEY_VAULT && is_guid(&f.actor.id)
                        && (f.resource.starts_with("/subscriptions/") || f.resource.starts_with("/providers/microsoft.management/managementgroups/"))
                })
                .collect();
            open.sort_by_key(|f| std::cmp::Reverse(f.last_ms));
            let mut seen = BTreeSet::new();
            open.into_iter()
                .map(|f| (f.actor.id.clone(), f.operation.clone(), f.resource.clone()))
                .filter(|k| seen.insert(k.clone()))
                .take(MAX_EXPLAINED)
                .collect()
        };
        if wanted.is_empty() {
            return;
        }
        let per_call = run.per_call;
        let mut read = false;
        let mut failed = false;
        for (actor, operation, resource) in wanted {
            if run.remaining().is_none() {
                break;
            }
            match self.explain_act(src, per_call, (&actor, &operation, &resource), now_ms).await {
                Ok(why) => {
                    let mut inv = self.investigation.lock().await;
                    inv.kept.store.explain(&actor, &operation, &resource, &why);
                    inv.unsaved = true;
                    let is_blind = why.notes.iter().any(|n| n == ROLES_NOT_READABLE);
                    read |= !is_blind;
                    failed |= is_blind;
                }
                Err(_) => failed = true,
            }
        }
        self.investigation.lock().await.coverage.roles = match (read, failed) {
            (true, false) => CoverageState::Observed,
            (true, true) => CoverageState::Partial,
            _ => CoverageState::NotConnected,
        };
    }

    async fn explain_act(
        &self,
        src: &dyn MandatoryTelemetrySource,
        per_call: Duration,
        (actor, operation, resource): (&str, &str, &str),
        now_ms: i64,
    ) -> Result<AccessExplanation, String> {
        // An assignment is asked about at the place where it was given.
        let scope = resource.split("/providers/microsoft.authorization/").next().unwrap_or(resource);
        let ask = |kind: &str, version: &str, filter: String| format!("{scope}/providers/Microsoft.Authorization/{kind}?api-version={version}&$filter={}", encode(&filter));
        // `assignedTo` includes the roles of every group that the identity belongs to.
        let with_groups = bounded(per_call, src.arm_get(&ask("roleAssignments", "2022-04-01", format!("assignedTo('{actor}')")))).await;
        let (answer, knows_groups) = match with_groups {
            Ok(answer) => (answer, true),
            // A deleted resource answers no more; what was allowed then stays unknown.
            Err(e) if is_gone(&e) => (Value::Null, false),
            Err(_) => (bounded(per_call, src.arm_get(&ask("roleAssignments", "2022-04-01", format!("principalId eq '{actor}'")))).await?, false),
        };
        let list = answer.get("value").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut grants = Vec::new();
        let mut created: BTreeMap<String, i64> = BTreeMap::new();
        let mut changed: BTreeMap<String, i64> = BTreeMap::new();
        for a in &list {
            let role = text(a, "/properties/roleDefinitionId").to_ascii_lowercase();
            let (content, changed_at) = self.role_content(src, per_call, &role, now_ms).await?;
            let assignment_id = text(a, "/id").to_ascii_lowercase();
            if let Some(at) = parse_iso8601_utc_ms(&text(a, "/properties/createdOn")) {
                created.insert(assignment_id.clone(), at);
            }
            if let Some(at) = changed_at {
                changed.insert(assignment_id.clone(), at);
            }
            grants.push(RoleGrant { assignment_id, principal_id: text(a, "/properties/principalId").to_ascii_lowercase(), scope: text(a, "/properties/scope"), ..content });
        }
        let groups: BTreeSet<String> = grants.iter().map(|g| g.principal_id.clone()).filter(|p| !p.eq_ignore_ascii_case(actor)).collect();
        let mut why = explain_access(&grants, actor, knows_groups.then_some(&groups), operation, resource, now_ms);
        if why.ways.is_empty() && !answer.is_null() {
            let may_read = match may_read_roles(src, per_call, scope).await {
                Err(e) if is_gone(&e) || report::why_not(&e) == "read_refused" => false,
                // A fault that passes says nothing about the rights, so the next cycle asks again.
                answer => answer?,
            };
            if !may_read {
                why.notes.push(String::from(ROLES_NOT_READABLE));
            }
        }
        // Whether a role is switched on for a limited time needs a licence, so a refusal is no error.
        let active = if why.ways.is_empty() {
            Value::Null
        } else {
            bounded(per_call, src.arm_get(&ask("roleAssignmentScheduleInstances", "2020-10-01", format!("assignedTo('{actor}')")))).await.unwrap_or(Value::Null)
        };
        let active: Vec<Value> = active.get("value").and_then(Value::as_array).cloned().unwrap_or_default();
        for way in &mut why.ways {
            way.granted_at_ms = created.get(&way.assignment_id).copied();
            way.role_changed_at_ms = changed.get(&way.assignment_id).copied();
            way.activated = active
                .iter()
                .find(|i| text(i, "/properties/originRoleAssignmentId").eq_ignore_ascii_case(&way.assignment_id))
                .map(|i| text(i, "/properties/assignmentType").eq_ignore_ascii_case("activated"));
        }
        Ok(why)
    }

    /// What a role allows, and when a custom role was changed last.
    async fn role_content(&self, src: &dyn MandatoryTelemetrySource, per_call: Duration, id: &str, now_ms: i64) -> Result<(RoleGrant, Option<i64>), String> {
        if let Some((role, changed, at)) = self.investigation.lock().await.roles.get(id) {
            if now_ms - at < DAY_MS {
                return Ok((role.clone(), *changed));
            }
        }
        let found = bounded(per_call, src.arm_get(&format!("{id}?api-version=2022-04-01"))).await?;
        let mut role = RoleGrant { role_name: text(&found, "/properties/roleName"), role_definition_id: id.to_string(), ..RoleGrant::default() };
        for p in found.pointer("/properties/permissions").and_then(Value::as_array).into_iter().flatten() {
            let list = |name: &str| p.get(name).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
            role.actions.extend(list("actions"));
            role.not_actions.extend(list("notActions"));
        }
        let is_custom = text(&found, "/properties/type").eq_ignore_ascii_case("customrole");
        let changed = parse_iso8601_utc_ms(&text(&found, "/properties/updatedOn")).filter(|_| is_custom);
        self.investigation.lock().await.roles.insert(id.to_string(), (role.clone(), changed, now_ms));
        Ok((role, changed))
    }

    /// Which logs answered. A log that was never seen with a record counts as not connected.
    async fn note_coverage(&self, run: &LaneRun, now_ms: i64) {
        let positions = self.source_positions.read().await.clone();
        let delivers = |source: &str| {
            let is_recent = |at: i64| now_ms - at <= DAY_MS;
            run.advances.iter().any(|(s, k, _)| s == ROWS_SEEN && k == source) || positions.read_through(ROWS_SEEN, source).is_some_and(is_recent)
        };
        let log = |source: &str| match (delivers(source), run.gap_of(source)) {
            (false, _) => CoverageState::NotConnected,
            (true, None) => CoverageState::Observed,
            (true, Some(_)) => CoverageState::Partial,
        };
        let identity = self.identity_sources.read().await.clone();
        let entra = |kinds: &[IdentityRecordKind]| {
            let read = kinds.iter().filter(|k| identity.source_of(**k) != IdentityRecordSource::None).count();
            if read == 0 { CoverageState::NotConnected } else if read < kinds.len() { CoverageState::Partial } else { CoverageState::Observed }
        };
        let direct = self.current_direct_read().await.map(|r| r.status);
        let mut guard = self.investigation.lock().await;
        let inv = &mut *guard;
        inv.coverage.activity_log = match direct {
            Some(d) if d.all_ok() => CoverageState::Observed,
            Some(d) if d.any_ok() => CoverageState::Partial,
            _ if delivers("la_azure_activity_10m") => CoverageState::Partial,
            _ => CoverageState::NotConnected,
        };
        inv.coverage.entra_sign_ins = entra(&[IdentityRecordKind::Interactive, IdentityRecordKind::Automatic]);
        inv.coverage.entra_changes = entra(&[IdentityRecordKind::DirectoryChange]);
        inv.coverage.key_vault = log("la_keyvault_15m");
        inv.coverage.publishing = log("la_app_service_audit_10m");
        // Request logs are switched on for each resource, so those with an exposed key are counted.
        let kept = &inv.kept;
        let followed = |of: fn(&str) -> bool| {
            let all: BTreeSet<&str> = kept.store.facts().filter(|f| matches!(f.act, Act::SecretRead | Act::AiAccountCreated) && f.outcome.took_effect() && of(&f.resource)).map(|f| f.resource.as_str()).collect();
            let read = all.iter().filter(|r| kept.request_logs.get(**r).is_some_and(|at| now_ms - at <= 2 * DAY_MS)).count();
            (all.len(), read)
        };
        let of_keys = |(all, read): (usize, usize)| match read {
            0 => CoverageState::NotConnected,
            n if n < all => CoverageState::Partial,
            _ => CoverageState::Observed,
        };
        inv.coverage.ai_requests = match followed(is_ai) {
            (0, _) => log("la_aoai_15m"),
            some => of_keys(some),
        };
        inv.coverage.storage_requests = match followed(is_storage) {
            (0, _) => CoverageState::Unknown,
            some => of_keys(some),
        };
    }

    /// Reads the Activity Log backwards for as long as Azure keeps it, a few parts each time. What is
    /// found there becomes a case, but no alert.
    async fn read_the_past(&self, src: &dyn MandatoryTelemetrySource, run: &LaneRun, now_ms: i64) {
        let Some(left) = run.remaining().filter(|_| self.collection.activity_log_direct) else { return };
        let deadline = Instant::now() + (left / 2).min(HISTORY_BUDGET);
        let mut scopes: Vec<LogScope> = self.monitored_scopes(current_unix_ms()).await.into_iter().map(LogScope::Subscription).collect();
        let per_call = run.per_call;
        let oldest = now_ms - KEEP_MS + HOUR_MS;
        let work: Vec<(LogScope, i64)> = {
            let mut inv = self.investigation.lock().await;
            let connected = matches!(inv.coverage.management_group_log, CoverageState::Observed | CoverageState::Partial);
            if let Some(groups) = inv.above.1.clone().filter(|_| connected) {
                scopes.extend(groups.into_iter().take(MAX_MANAGEMENT_GROUPS).map(LogScope::Above));
            }
            if inv.coverage.tenant_log == CoverageState::Observed {
                scopes.push(LogScope::Above(String::new()));
            }
            let names: BTreeSet<String> = scopes.iter().map(LogScope::key).collect();
            inv.kept.looked_back.retain(|name, _| names.contains(name));
            scopes
                .into_iter()
                .map(|scope| {
                    let back_to = *inv.kept.looked_back.entry(scope.key()).or_insert(now_ms);
                    (scope, back_to)
                })
                .filter(|(_, back_to)| *back_to > oldest)
                .collect()
        };
        for step in 0..HISTORY_PARTS {
            let step = i64::try_from(step).unwrap_or(0);
            let parts: Vec<(LogScope, i64, i64)> = work
                .iter()
                .map(|(scope, back_to)| (scope.clone(), (back_to - (step + 1) * HISTORY_PART_MS).max(oldest), back_to - step * HISTORY_PART_MS))
                .filter(|(_, from, to)| from < to)
                .collect();
            if parts.is_empty() || Instant::now() >= deadline {
                return;
            }
            let answers: Vec<(String, i64, i64, Result<Vec<Value>, String>)> = stream::iter(parts)
                .map(|(scope, from, to)| async move {
                    let answer = read_activity_log_part(src, &scope, (from, to), per_call, deadline).await;
                    (scope.key(), from, to, answer)
                })
                .buffered(COVERAGE_ARM_CONCURRENCY)
                .collect()
                .await;
            let mut guard = self.investigation.lock().await;
            let inv = &mut *guard;
            for (name, from, to, answer) in answers {
                // A part that failed is read again next time, and nothing older before it.
                if inv.kept.looked_back.get(&name) != Some(&to) {
                    continue;
                }
                let Ok(rows) = answer else { continue };
                for ev in map_activity_rows_to_arm_events(&rows, now_ms) {
                    // Around the start the lanes read the same records.
                    let may_be_known = ev.timestamp_ms >= inv.kept.started_ms - 2 * HOUR_MS;
                    match fact_from_activity(&ev) {
                        Some(fact) if may_be_known && inv.kept.store.has(&fact) => {}
                        Some(fact) => {
                            inv.kept.store.add(fact, now_ms);
                        }
                        None => {
                            inv.kept.store.observe_address(&ev.caller, &ev.caller_object_id, &ev.caller_ip, ev.timestamp_ms);
                        }
                    }
                }
                inv.kept.looked_back.insert(name, from);
                inv.unsaved = true;
            }
        }
    }
}

fn is_guid(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

#[path = "breach_investigation_report.rs"]
pub(super) mod report;

#[cfg(test)]
#[path = "breach_investigation_tests.rs"]
mod tests;
