// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, Zero-I/O Microsoft 365 / Purview Unified Audit Log (UAL) Normalizer & Behavioral
//! Threat Detector.
//!
//! Supports:
//! 1. Localized (Korean/English) flattened M365 Unified Audit Log CSV/TSV/XLSX exports containing
//!    an embedded `auditData` / `AuditData` JSON column (`시각(UTC)`/`CreationDate`, `계정`/`UserIds`,
//!    `작업`/`Operations`, `서비스`/`Workload`, `레코드유형`/`RecordType`, `결과`/`ResultStatus`, `IP`)
//! 2. Raw Microsoft Purview / Graph Audit Log JSON arrays & JSONL records
//!
//! Detects 6 high-impact cloud-identity and data-exfiltration threat pillars with noise suppression:
//! - Entra ID persistence & OAuth privilege abuse (App cert/secret add, OAuth consent, delegated
//!   permission grant, app role assignment, privileged role escalation, SPN creation)
//! - Exchange BEC (`MailItemsAccessed` mass mailbox harvest, `New-InboxRule`/`Set-InboxRule`/`Set-Mailbox`
//!   forwarding or hiding rules)
//! - SharePoint/OneDrive mass exfiltration (`FileDownloaded` burst), mass/permanent deletion
//!   (`HardDelete`, `Purge`, mass delete burst), and risky external sharing / inheritance breaks
//! - Office restricted-mode macro/add-in blocks (`HighestRiskVBABlocked`, `XLMBlocked`,
//!   `HKCUAddinBlocked`, `FileBlocked` bursts)
//! - DLP rule matches (`DLPRuleMatch`) and sensitivity-labeled file access bursts
//! - Entra STS `UserLoginFailed` noise filtering (suppressing benign MFA/consent/SSO interrupts
//!   while catching genuine credential/lockout bursts & IP-fanout spray)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde_json::Value;

use super::entra_app_changes::{is_app_role_for_people, key_list_change, KeyListChange};
use super::entra_signin_detector::parse_iso8601_utc_ms;

pub const MAX_M365_AUDIT_SIGNALS: usize = 2_048;
pub const MAX_M365_AUDIT_ROWS: usize = 250_000;
pub const MAX_TRACKED_UAL_ACTORS: usize = 32_768;

pub const MAIL_ACCESS_EVENT_BURST_THRESHOLD: usize = 200;
pub const MAIL_ACCESS_ITEM_BURST_THRESHOLD: usize = 1_000;
pub const MAIL_ACCESS_ITEM_CRITICAL_THRESHOLD: usize = 5_000;
pub const FILE_DOWNLOAD_BURST_THRESHOLD: usize = 50;
pub const FILE_DOWNLOAD_CRITICAL_THRESHOLD: usize = 200;
pub const MASS_DELETE_BURST_THRESHOLD: usize = 100;
pub const MACRO_BLOCK_BURST_THRESHOLD: usize = 10;
pub const SENSITIVITY_OPEN_BURST_THRESHOLD: usize = 10;
pub const UAL_CRED_FAIL_USER_THRESHOLD: usize = 10;
pub const UAL_CRED_FAIL_IP_SPRAY_THRESHOLD: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct M365AuditRecord {
    pub timestamp_ms: i64,
    pub event_id: String,
    pub actor: String,
    pub operation: String,
    pub workload: String,
    pub record_type: String,
    pub result_status: String,
    pub client_ip: String,
    pub user_agent: String,
    pub target_hint: String,
    pub target_user_or_object: String,
    pub initiator_is_sync_service: bool,
    pub logon_error: String,
    pub mail_items_count: usize,
    pub mail_access_type: String,
    pub has_forwarding_or_hide_rule: bool,
    pub secret_display_name: String,
    pub target_app_id: String,
    pub is_secret_removal: bool,
    pub secret_key_id: String,
    pub target_display_name: String,
    pub modified_properties_summary: String,
    /// Names and identifiers of everything the change touched, in lower case.
    pub target_names: Vec<String>,
    /// The record lists the keys of an application and every one was there before.
    pub no_key_added: bool,
}

impl M365AuditRecord {
    /// A "certificates and secrets" record of a new application without a key or of a removed key.
    #[must_use]
    pub fn adds_no_key(&self) -> bool {
        self.no_key_added && super::entra_app_changes::is_key_list_operation(&self.operation)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EphemeralSecretWindow {
    pub actor: String,
    pub target_app_id: String,
    pub secret_display_name: String,
    pub valid_from_ms: i64,
    pub valid_to_ms: i64,
    pub lifetime_secs: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct M365AuditDetectionSummary {
    pub records_evaluated: usize,
    pub duplicate_rows_skipped: usize,
    pub distinct_workloads: usize,
    pub entra_persistence_events: usize,
    pub oauth_consent_and_grant_events: usize,
    pub role_escalation_events: usize,
    pub inbox_or_forwarding_rule_events: usize,
    pub mass_mail_harvest_users: usize,
    pub total_mail_items_accessed: usize,
    pub mass_file_download_users: usize,
    pub total_files_downloaded: usize,
    pub mass_delete_users: usize,
    pub hard_delete_events: usize,
    pub external_sharing_events: usize,
    pub macro_or_addin_blocked_events: usize,
    pub highest_risk_vba_events: usize,
    pub dlp_rule_match_events: usize,
    pub sensitivity_label_open_events: usize,
    pub login_failed_credential_events: usize,
    pub login_failed_noise_suppressed: usize,
    pub ephemeral_app_secret_chains: usize,
    pub suspicious_secret_naming_events: usize,
    pub risk_dismissal_events: usize,
    pub risk_dismissal_bursts: usize,
    pub mass_user_delete_bursts: usize,
    pub mass_user_restore_bursts: usize,
    pub pim_permanent_role_grants: usize,
    pub cross_tenant_policy_changes: usize,
    pub mass_app_mutation_bursts: usize,
    pub off_nat_admin_events: usize,
    pub mfa_method_deletions: usize,
    pub account_compromised_confirmations: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct M365AuditDetectionReport {
    pub signals: Vec<SecurityActivitySignal>,
    pub summary: M365AuditDetectionSummary,
    pub ephemeral_secret_windows: Vec<EphemeralSecretWindow>,
}

#[must_use]
pub fn is_m365_audit_headers(headers: &[String]) -> bool {
    let mut has_audit_data = false;
    let mut hits = 0_usize;
    let mut la_audit_strong = 0_usize;
    for h in headers {
        let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
        match low.as_str() {
            "auditdata" => {
                has_audit_data = true;
                hits += 1;
            }
            "recordid" | "recordtype" | "레코드유형" | "operations" | "operation" | "작업"
            | "workload" | "서비스" | "userids" | "계정" | "creationdate" | "creationtime"
            | "시각(utc)" | "시각(kst)" | "resultstatus" | "결과" => {
                hits += 1;
            }
            "initiatedby" | "targetresources" | "loggedbyservice" | "aadoperationtype"
            | "activitydisplayname" => {
                la_audit_strong += 1;
            }
            "operationname" | "additionaldetails" => {
                // Only strengthens when combined with an Entra AuditLogs marker above
                hits += 1;
            }
            _ => {}
        }
    }
    (has_audit_data && hits >= 3) || hits >= 5 || (la_audit_strong >= 2) || (la_audit_strong >= 1 && hits >= 1)
}

/// A change that Entra ID refused. Nothing was changed, so it is no finding about the new state.
#[must_use]
pub fn is_failed_directory_change(rec: &M365AuditRecord) -> bool {
    matches!(
        rec.result_status.trim().to_ascii_lowercase().as_str(),
        "failure" | "failed" | "fail" | "false" | "timeout" | "error"
    ) && !rec.operation.to_ascii_lowercase().contains("login")
}

/// A role switched on for some hours through Privileged Identity Management.
#[must_use]
pub fn is_role_activation(op: &str) -> bool {
    op.contains("pim activation")
}

/// Privileged Identity Management writes a second row, by `MS-PIM`, for a change it already reported.
/// An application that only calls itself so has no such report next to its row.
fn is_pim_echo(rec: &M365AuditRecord, op: &str, pim_times: &[i64]) -> bool {
    op == "add member to role"
        && rec.actor.trim().eq_ignore_ascii_case("ms-pim")
        && pim_times.iter().any(|t| (t - rec.timestamp_ms).abs() <= 15 * 60 * 1_000)
}

/// Rows that need no finding of their own: refused changes, role activations and their echo.
#[must_use]
pub fn quiet_directory_rows(records: &[M365AuditRecord]) -> Vec<bool> {
    let norm = super::account_creation_burst::normalize_entra_operation_name;
    let pim_times: Vec<i64> = records
        .iter()
        .filter(|r| norm(&r.operation).contains("pim"))
        .map(|r| r.timestamp_ms)
        .collect();
    records
        .iter()
        .map(|r| {
            let op = norm(&r.operation);
            is_failed_directory_change(r) || is_role_activation(&op) || is_pim_echo(r, &op, &pim_times)
        })
        .collect()
}

#[must_use]
pub fn is_entra_sync_service_actor(actor: &str) -> bool {
    let low = actor.trim().to_ascii_lowercase();
    if low.is_empty() {
        return true;
    }
    low.starts_with("sync_")
        || low.contains("connectsync")
        || low.contains("syncfabric")
        || low.contains("microsoft.azure.sync")
        || low.contains("dirsync")
        || low.contains("aad connect")
        || low.contains("entra connect")
        || low == "microsoft substrate management"
        || low == "microsoft.online.workflowservices"
}

fn parse_maybe_json_value(v: &Value) -> Option<Value> {
    match v {
        Value::Object(_) | Value::Array(_) => Some(v.clone()),
        Value::String(s) => {
            let t = s.trim();
            if (t.starts_with('{') && t.ends_with('}'))
                || (t.starts_with('[') && t.ends_with(']'))
            {
                serde_json::from_str::<Value>(t).ok()
            } else {
                None
            }
        }
        _ => None,
    }
}

fn classify_ual_logon_error_is_noise(err_low: &str) -> bool {
    err_low.contains("userstrongauth")
        || err_low.contains("consentnotsupported")
        || err_low.contains("ssoartifactexpired")
        || err_low.contains("userdeclinedconsent")
        || err_low.contains("keepmesignedin")
        || err_low.contains("delegationdoesnotexist")
}

fn classify_ual_logon_error_is_credential_attack(err_low: &str) -> bool {
    err_low.contains("invalidusernameorpassword")
        || err_low.contains("idslocked")
        || err_low.contains("invalidpassword")
        || err_low.contains("accountlocked")
        || err_low.contains("smartlockout")
        || err_low.contains("badpassword")
        || err_low.contains("passwordexpired")
        || err_low.contains("invalidclientsecret")
        || err_low.contains("unauthorizedclient")
}

fn enrich_record_from_audit_json(rec: &mut M365AuditRecord, ad: &Value, default_ts_ms: i64) {
    if rec.operation.is_empty() {
        if let Some(op) = ad.get("Operation").and_then(Value::as_str).map(str::trim) {
            rec.operation = op.to_string();
        }
    }
    if rec.workload.is_empty() {
        if let Some(wl) = ad.get("Workload").and_then(Value::as_str).map(str::trim) {
            rec.workload = wl.to_string();
        }
    }
    if rec.actor.is_empty() {
        if let Some(u) = ad
            .get("UserId")
            .or_else(|| ad.get("ActorInfoString"))
            .and_then(Value::as_str)
            .map(str::trim)
        {
            rec.actor = u.to_string();
        }
    }
    if rec.client_ip.is_empty() {
        if let Some(ip) = ad
            .get("ClientIP")
            .or_else(|| ad.get("ClientIPAddress"))
            .or_else(|| ad.get("ActorIpAddress"))
            .and_then(Value::as_str)
            .map(str::trim)
        {
            rec.client_ip = ip.to_string();
        }
    }
    if rec.result_status.is_empty() {
        if let Some(r) = ad.get("ResultStatus").and_then(Value::as_str).map(str::trim) {
            rec.result_status = r.to_string();
        }
    }
    if rec.timestamp_ms == default_ts_ms {
        if let Some(ct) = ad.get("CreationTime").and_then(Value::as_str) {
            if let Some(ms) = parse_iso8601_utc_ms(ct) {
                rec.timestamp_ms = ms;
            }
        }
    }
    if let Some(le) = ad.get("LogonError").and_then(Value::as_str).map(str::trim) {
        if !le.is_empty() {
            rec.logon_error = le.to_string();
        }
    }
    if let Some(props) = ad.get("OperationProperties").and_then(Value::as_array) {
        for p in props {
            if p.get("Name").and_then(Value::as_str) == Some("MailAccessType") {
                if let Some(v) = p.get("Value").and_then(Value::as_str) {
                    rec.mail_access_type = v.trim().to_string();
                }
            }
        }
    }
    if let Some(folders) = ad.get("Folders").and_then(Value::as_array) {
        let mut count = 0_usize;
        for fld in folders {
            if let Some(items) = fld.get("FolderItems").and_then(Value::as_array) {
                count = count.saturating_add(items.len());
            }
        }
        rec.mail_items_count = count.max(1);
    }
    if let Some(params) = ad.get("Parameters").and_then(Value::as_array) {
        for p in params {
            let pname = p
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if pname.contains("forward")
                || pname.contains("redirect")
                || pname.contains("movetofolder")
                || pname.contains("deletemessage")
                || pname.contains("markasread")
            {
                rec.has_forwarding_or_hide_rule = true;
                break;
            }
        }
    }
    if let Some(mods) = ad
        .get("ModifiedProperties")
        .or_else(|| ad.get("modifiedProperties"))
        .and_then(Value::as_array)
    {
        for prop in mods {
            let pname = prop
                .get("Name")
                .or_else(|| prop.get("displayName"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let new_val = prop
                .get("NewValue")
                .or_else(|| prop.get("newValue"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let old_val = prop
                .get("OldValue")
                .or_else(|| prop.get("oldValue"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if pname.contains("keyidentifier") || pname == "keyid" {
                let candidate = if !new_val.is_empty() && new_val != "[]" {
                    new_val
                } else {
                    old_val
                };
                if !candidate.is_empty() && rec.secret_key_id.is_empty() {
                    rec.secret_key_id = candidate.trim_matches('"').chars().take(96).collect();
                }
            }
            if pname.contains("keydescription")
                || pname.contains("passwordcredential")
                || pname.contains("keycredentials")
                || pname.contains("federatedidentitycredential")
            {
                let candidate = if !new_val.is_empty() && new_val != "[]" {
                    new_val
                } else {
                    old_val
                };
                if !candidate.is_empty() && rec.secret_display_name.is_empty() {
                    rec.secret_display_name = candidate.chars().take(160).collect();
                }
                if rec.secret_key_id.is_empty() {
                    if let Some(kid) = extract_key_id_from_credential_blob(candidate) {
                        rec.secret_key_id = kid;
                    }
                }
                if !old_val.is_empty() && old_val != "[]" && (new_val.is_empty() || new_val == "[]") {
                    rec.is_secret_removal = true;
                }
            }
            if pname.contains("signinaudience")
                || pname.contains("replyurl")
                || pname.contains("federatedidentitycredential")
                || pname.contains("ipranges")
                || pname.contains("namedlocation")
                || pname.contains("temporaryaccesspass")
            {
                let val_excerpt = if !new_val.is_empty() && new_val != "[]" {
                    new_val
                } else {
                    old_val
                };
                if !val_excerpt.is_empty() && rec.modified_properties_summary.len() < 320 {
                    if !rec.modified_properties_summary.is_empty() {
                        rec.modified_properties_summary.push(';');
                    }
                    let excerpt: String = val_excerpt.chars().take(120).collect();
                    rec.modified_properties_summary
                        .push_str(&format!("{pname}={excerpt}"));
                }
            }
            if (pname == "appid" || pname.contains("targetid") || pname.contains("objectid"))
                && !new_val.is_empty()
                && rec.target_app_id.is_empty()
            {
                rec.target_app_id = new_val.trim_matches('"').to_string();
            }
            if (pname == "displayname" || pname == "appdisplayname")
                && !new_val.is_empty()
                && rec.target_display_name.is_empty()
            {
                rec.target_display_name = new_val.trim_matches('"').chars().take(120).collect();
            }
        }
    }
    let parsed_targets = ad
        .get("Target")
        .or_else(|| ad.get("targetResources"))
        .or_else(|| ad.get("TargetResources"))
        .and_then(parse_maybe_json_value);
    if let Some(targets) = parsed_targets.as_ref().and_then(Value::as_array) {
        for tgt in targets {
            for k in ["id", "ID", "userPrincipalName", "displayName"] {
                if let Some(n) = tgt.get(k).and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()) {
                    if !n.is_empty() && rec.target_names.len() < 12 && !rec.target_names.contains(&n) {
                        rec.target_names.push(n);
                    }
                }
            }
            if rec.target_app_id.is_empty() {
                if let Some(id) = tgt
                    .get("ID")
                    .or_else(|| tgt.get("id"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    rec.target_app_id = id.to_string();
                }
            }
            if rec.target_user_or_object.is_empty() {
                // Graph fills the columns that do not apply with an empty text.
                if let Some(lbl) = ["userPrincipalName", "displayName", "id"]
                    .iter()
                    .filter_map(|k| tgt.get(*k).and_then(Value::as_str).map(str::trim))
                    .find(|s| !s.is_empty())
                {
                    rec.target_user_or_object = lbl.to_string();
                }
            }
            if rec.target_hint.is_empty() {
                if let Some(label) = tgt
                    .get("displayName")
                    .or_else(|| tgt.get("userPrincipalName"))
                    .or_else(|| tgt.get("id"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    rec.target_hint = label.to_string();
                }
            }
            if let Some(mods) = tgt
                .get("modifiedProperties")
                .or_else(|| tgt.get("ModifiedProperties"))
                .and_then(Value::as_array)
            {
                for prop in mods {
                    let pname = prop
                        .get("displayName")
                        .or_else(|| prop.get("Name"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let new_val = prop
                        .get("newValue")
                        .or_else(|| prop.get("NewValue"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let old_val = prop
                        .get("oldValue")
                        .or_else(|| prop.get("OldValue"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if pname.contains("keyidentifier") || pname == "keyid" {
                        let candidate = if !new_val.is_empty() && new_val != "[]" {
                            new_val
                        } else {
                            old_val
                        };
                        if !candidate.is_empty() && rec.secret_key_id.is_empty() {
                            rec.secret_key_id =
                                candidate.trim_matches('"').chars().take(96).collect();
                        }
                    }
                    if pname.contains("keydescription")
                        || pname.contains("passwordcredential")
                        || pname.contains("keycredentials")
                        || pname.contains("federatedidentitycredential")
                    {
                        let candidate = if !new_val.is_empty() && new_val != "[]" {
                            new_val
                        } else {
                            old_val
                        };
                        if !candidate.is_empty() && rec.secret_display_name.is_empty() {
                            rec.secret_display_name = candidate.chars().take(160).collect();
                        }
                        if rec.secret_key_id.is_empty() {
                            if let Some(kid) = extract_key_id_from_credential_blob(candidate) {
                                rec.secret_key_id = kid;
                            }
                        }
                        if !old_val.is_empty()
                            && old_val != "[]"
                            && (new_val.is_empty() || new_val == "[]")
                        {
                            rec.is_secret_removal = true;
                        }
                    }
                    if pname.contains("signinaudience")
                        || pname.contains("replyurl")
                        || pname.contains("federatedidentitycredential")
                        || pname.contains("ipranges")
                        || pname.contains("namedlocation")
                        || pname.contains("temporaryaccesspass")
                        || pname.contains("isdisabled")
                        || pname.contains("accountenabled")
                        || pname.contains("stsrefreshtokenvalidfrom")
                        || pname.contains("passwordprofile")
                        || pname.contains("crosstenant")
                        || pname.contains("multitenant")
                        || pname.contains("role.displayname")
                        || pname.contains("strongauthentication")
                    {
                        let val_excerpt = if !new_val.is_empty() && new_val != "[]" {
                            new_val
                        } else {
                            old_val
                        };
                        if !val_excerpt.is_empty() && rec.modified_properties_summary.len() < 480 {
                            if !rec.modified_properties_summary.is_empty() {
                                rec.modified_properties_summary.push(';');
                            }
                            let excerpt: String = val_excerpt.chars().take(120).collect();
                            rec.modified_properties_summary
                                .push_str(&format!("{pname}={excerpt}"));
                        }
                    }
                }
            }
            if rec.target_display_name.is_empty() {
                if let Some(dn) = tgt
                    .get("displayName")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    rec.target_display_name = dn.chars().take(120).collect();
                }
            }
        }
    }
    let own = ad.get("ModifiedProperties").or_else(|| ad.get("modifiedProperties"));
    let of_targets = parsed_targets.iter().filter_map(Value::as_array).flatten();
    let properties = own
        .into_iter()
        .chain(of_targets.filter_map(|t| t.get("modifiedProperties").or_else(|| t.get("ModifiedProperties"))))
        .filter_map(Value::as_array)
        .flatten();
    match key_list_change(properties) {
        KeyListChange::Added(key) => {
            // The first key of the list can be an old one.
            if let Some(id) = extract_key_id_from_credential_blob(&key) {
                rec.secret_key_id = id;
            }
            rec.secret_display_name = key.chars().take(160).collect();
        }
        KeyListChange::NoneAdded => rec.no_key_added = true,
        KeyListChange::Unknown => {}
    }
    if let Some(details) = ad
        .get("AdditionalDetails")
        .or_else(|| ad.get("additionalDetails"))
        .and_then(parse_maybe_json_value)
    {
        if let Some(arr) = details.as_array() {
            for item in arr {
                let k = item
                    .get("key")
                    .or_else(|| item.get("Key"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let v = item
                    .get("value")
                    .or_else(|| item.get("Value"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if k == "user-agent" || k == "useragent" {
                    if rec.user_agent.is_empty() && !v.is_empty() {
                        rec.user_agent = v.to_string();
                    }
                } else if (k == "ipaddress" || k == "clientip")
                    && rec.client_ip.is_empty()
                    && !v.is_empty()
                {
                    rec.client_ip = v.to_string();
                }
            }
        }
    }
}

fn extract_key_id_from_credential_blob(blob: &str) -> Option<String> {
    let low = blob.to_ascii_lowercase();
    for needle in ["keyidentifier=", "\"keyid\":", "keyid=", "\"keyidentifier\":"] {
        if let Some(idx) = low.find(needle) {
            let tail = &blob[idx + needle.len()..];
            let cleaned = tail.trim_start_matches([' ', '"', '\'', ':', '=']);
            let tok: String = cleaned
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(64)
                .collect();
            if tok.len() >= 8 {
                return Some(tok);
            }
        }
    }
    None
}

#[must_use]
pub fn parse_m365_audit_record_from_json(row: &Value, default_ts_ms: i64) -> M365AuditRecord {
    let mut rec = M365AuditRecord {
        timestamp_ms: default_ts_ms,
        ..M365AuditRecord::default()
    };
    for k in ["CreationTime", "CreationDate", "시각(UTC)", "activityDateTime", "TimeGenerated"] {
        if let Some(s) = row.get(k).and_then(Value::as_str) {
            if let Some(ms) = parse_iso8601_utc_ms(s) {
                rec.timestamp_ms = ms;
                break;
            }
        }
    }
    for k in ["Id", "id", "RecordId", "recordId"] {
        if let Some(s) = row.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                rec.event_id = s.to_string();
                break;
            }
        }
    }
    for k in ["UserId", "UserIds", "계정", "userPrincipalName", "ActorInfoString"] {
        if let Some(s) = row.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                rec.actor = s.to_string();
                break;
            }
        }
    }
    let initiated_parsed = row
        .get("initiatedBy")
        .or_else(|| row.get("InitiatedBy"))
        .and_then(parse_maybe_json_value);
    if rec.actor.is_empty() {
        if let Some(ref init_v) = initiated_parsed {
            for ptr in [
                "/user/userPrincipalName",
                "/user/displayName",
                "/user/id",
                "/app/displayName",
                "/app/servicePrincipalName",
                "/app/servicePrincipalId",
                "/app/appId",
            ] {
                if let Some(s) = init_v.pointer(ptr).and_then(Value::as_str).map(str::trim) {
                    if !s.is_empty() {
                        rec.actor = s.to_string();
                        break;
                    }
                }
            }
        }
    }
    for k in ["Operation", "Operations", "작업", "activityDisplayName", "OperationName"] {
        if let Some(s) = row.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                rec.operation = s.to_string();
                break;
            }
        }
    }
    for k in ["Workload", "서비스", "loggedByService", "LoggedByService", "Category"] {
        if let Some(s) = row.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                rec.workload = s.to_string();
                break;
            }
        }
    }
    for k in ["RecordType", "레코드유형", "AADOperationType"] {
        if let Some(v) = row.get(k) {
            if let Some(s) = v.as_str() {
                rec.record_type = s.trim().to_string();
                break;
            } else if let Some(n) = v.as_i64() {
                rec.record_type = n.to_string();
                break;
            }
        }
    }
    for k in ["ResultStatus", "결과", "result", "Result"] {
        if let Some(s) = row.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                rec.result_status = s.to_string();
                break;
            }
        }
    }
    for k in ["ClientIP", "ClientIPAddress", "ActorIpAddress", "IP", "ipAddress", "IPAddress"] {
        if let Some(s) = row.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                rec.client_ip = s.to_string();
                break;
            }
        }
    }
    if rec.client_ip.is_empty() {
        if let Some(ip) = initiated_parsed
            .as_ref()
            .and_then(|v| {
                v.pointer("/user/ipAddress")
                    .or_else(|| v.pointer("/app/ipAddress"))
            })
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            rec.client_ip = ip.to_string();
        }
    }
    if let Some(ua) = row.get("UserAgent").and_then(Value::as_str).map(str::trim) {
        rec.user_agent = ua.to_string();
    }
    if let Some(tgt) = row
        .get("대상")
        .or_else(|| row.get("ObjectId"))
        .and_then(Value::as_str)
        .map(str::trim)
    {
        rec.target_hint = tgt.to_string();
    }

    if let Some(ad_val) = row.get("auditData").or_else(|| row.get("AuditData")) {
        match ad_val {
            Value::Object(_) => enrich_record_from_audit_json(&mut rec, ad_val, default_ts_ms),
            Value::String(s) => {
                if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                    enrich_record_from_audit_json(&mut rec, &parsed, default_ts_ms);
                }
            }
            _ => {}
        }
    } else {
        enrich_record_from_audit_json(&mut rec, row, default_ts_ms);
    }
    rec.initiator_is_sync_service = is_entra_sync_service_actor(&rec.actor);
    rec
}

#[derive(Default)]
struct UalColMap {
    utc_time: Option<usize>,
    kst_time: Option<usize>,
    actor: Option<usize>,
    op: Option<usize>,
    workload: Option<usize>,
    rec_type: Option<usize>,
    result: Option<usize>,
    ip: Option<usize>,
    ua: Option<usize>,
    target: Option<usize>,
    audit_data: Option<usize>,
}

impl UalColMap {
    fn from_headers(headers: &[String]) -> Self {
        let mut m = Self::default();
        for (i, h) in headers.iter().enumerate() {
            let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
            match low.as_str() {
                "시각(utc)" | "creationdate" | "creationtime" | "activitydatetime" | "timegenerated" => {
                    m.utc_time = Some(i)
                }
                "시각(kst)" => m.kst_time = Some(i),
                "계정" | "userids" | "userid" | "userprincipalname" => m.actor = Some(i),
                "작업" | "operations" | "operation" | "activitydisplayname" => m.op = Some(i),
                "서비스" | "workload" | "loggedbyservice" => m.workload = Some(i),
                "레코드유형" | "recordtype" => m.rec_type = Some(i),
                "결과" | "resultstatus" | "result" => m.result = Some(i),
                "ip" | "clientip" | "ipaddress" => m.ip = Some(i),
                "useragent" => m.ua = Some(i),
                "대상" | "objectid" => m.target = Some(i),
                "auditdata" => m.audit_data = Some(i),
                _ => {}
            }
        }
        m
    }
}

fn col_slice(cols: &[String], idx: Option<usize>) -> &str {
    idx.and_then(|i| cols.get(i))
        .map(String::as_str)
        .unwrap_or("")
        .trim()
}

fn op_needs_audit_json(op_low: &str) -> bool {
    op_low == "mailitemsaccessed"
        || op_low == "userloginfailed"
        || op_low.contains("inboxrule")
        || op_low.contains("set-mailbox")
        || op_low.contains("transportrule")
        || op_low.contains("mailboxpermission")
        || op_low.contains("recipientpermission")
        || op_low.contains("credential")
        || op_low.contains("secret")
        || op_low.contains("certificate")
        || op_low.contains("application")
        || op_low.contains("service principal")
        || op_low.contains("consent")
        || op_low.contains("permission")
        || op_low.contains("role")
}

#[must_use]
pub fn is_suspicious_temp_secret_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if low.contains("diag-i") {
        return true;
    }
    let has_word = |text: &str| {
        text.split(|c: char| !c.is_ascii_alphanumeric()).any(|seg| {
            matches!(
                seg,
                "tmp" | "temp" | "subenum" | "verify" | "ephemeral" | "probe"
            )
        })
    };
    // A whole key description holds `KeyUsage=Verify` for every key, so only its names count.
    if low.contains("keyidentifier=") && low.contains("displayname=") {
        return low.split("displayname=").skip(1).any(|rest| has_word(rest.split(']').next().unwrap_or(rest)));
    }
    has_word(&low)
}

fn row_cells_to_ual_record(cols: &[String], cmap: &UalColMap, default_ts_ms: i64) -> M365AuditRecord {
    let ts = parse_iso8601_utc_ms(col_slice(cols, cmap.utc_time))
        .or_else(|| parse_iso8601_utc_ms(col_slice(cols, cmap.kst_time)))
        .unwrap_or(default_ts_ms);
    let mut rec = M365AuditRecord {
        timestamp_ms: ts,
        actor: col_slice(cols, cmap.actor).to_string(),
        operation: col_slice(cols, cmap.op).to_string(),
        workload: col_slice(cols, cmap.workload).to_string(),
        record_type: col_slice(cols, cmap.rec_type).to_string(),
        result_status: col_slice(cols, cmap.result).to_string(),
        client_ip: col_slice(cols, cmap.ip).to_string(),
        user_agent: col_slice(cols, cmap.ua).to_string(),
        target_hint: col_slice(cols, cmap.target).to_string(),
        ..M365AuditRecord::default()
    };
    let op_low = rec.operation.to_ascii_lowercase();
    let ad_raw = col_slice(cols, cmap.audit_data);
    if !ad_raw.is_empty()
        && (rec.operation.is_empty()
            || rec.workload.is_empty()
            || rec.actor.is_empty()
            || op_needs_audit_json(&op_low))
    {
        if let Ok(parsed) = serde_json::from_str::<Value>(ad_raw) {
            enrich_record_from_audit_json(&mut rec, &parsed, default_ts_ms);
        }
    }
    rec
}

#[must_use]
pub fn evaluate_m365_audit_rows(
    headers: &[String],
    data_rows: &[Vec<String>],
    default_ts_ms: i64,
) -> M365AuditDetectionReport {
    let cmap = UalColMap::from_headers(headers);
    let records: Vec<M365AuditRecord> = data_rows
        .iter()
        .take(MAX_M365_AUDIT_ROWS)
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .map(|r| row_cells_to_ual_record(r, &cmap, default_ts_ms))
        .collect();
    evaluate_m365_audit_records(&records, default_ts_ms)
}

#[must_use]
pub fn evaluate_m365_audit_csv(csv_text: &str, default_ts_ms: i64) -> M365AuditDetectionReport {
    let text = csv_text.trim_start_matches('\u{feff}');
    let mut chars = text.chars().peekable();
    let mut read_next_row = |out: &mut Vec<String>| -> bool {
        out.clear();
        let mut field = String::new();
        let mut in_quotes = false;
        let mut field_started = false;
        let mut any_char = false;

        while let Some(ch) = chars.next() {
            any_char = true;
            if in_quotes {
                if ch == '"' {
                    if chars.peek() == Some(&'"') {
                        let _ = chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                } else {
                    field.push(ch);
                }
                continue;
            }
            match ch {
                '"' if !field_started => {
                    in_quotes = true;
                    field_started = true;
                }
                ',' => {
                    out.push(std::mem::take(&mut field));
                    field_started = false;
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    out.push(std::mem::take(&mut field));
                    return true;
                }
                '\n' => {
                    out.push(std::mem::take(&mut field));
                    return true;
                }
                _ => {
                    field.push(ch);
                    field_started = true;
                }
            }
        }
        if any_char && (!out.is_empty() || !field.is_empty()) {
            out.push(field);
            true
        } else {
            false
        }
    };

    let mut row_buf: Vec<String> = Vec::with_capacity(16);
    if !read_next_row(&mut row_buf) {
        return M365AuditDetectionReport::default();
    }
    let cmap = UalColMap::from_headers(&row_buf);
    let mut records: Vec<M365AuditRecord> = Vec::new();
    while records.len() < MAX_M365_AUDIT_ROWS && read_next_row(&mut row_buf) {
        if row_buf.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        records.push(row_cells_to_ual_record(&row_buf, &cmap, default_ts_ms));
    }
    evaluate_m365_audit_records(&records, default_ts_ms)
}

#[derive(Default)]
struct UalUserStats {
    mail_events: usize,
    mail_items: usize,
    file_downloads: usize,
    delete_events: usize,
    hard_deletes: usize,
    macro_blocks: usize,
    sensitivity_opens: usize,
    cred_login_fails: usize,
    last_ts_ms: i64,
}

#[derive(Default)]
struct UalIpStats {
    cred_failed_users: BTreeSet<String>,
    cred_fail_count: usize,
    last_ts_ms: i64,
}

#[must_use]
pub fn evaluate_m365_audit_records(
    records: &[M365AuditRecord],
    default_ts_ms: i64,
) -> M365AuditDetectionReport {
    let mut summary = M365AuditDetectionSummary {
        records_evaluated: records.len(),
        ..M365AuditDetectionSummary::default()
    };
    let mut workloads: BTreeSet<String> = BTreeSet::new();
    let mut signals: Vec<SecurityActivitySignal> = Vec::new();
    let mut user_stats: BTreeMap<String, UalUserStats> = BTreeMap::new();
    let mut ip_stats: BTreeMap<String, UalIpStats> = BTreeMap::new();
    let mut dedup_events: BTreeSet<(String, String)> = BTreeSet::new();
    let mut seen_event_ids: BTreeSet<&str> = BTreeSet::new();
    let mut dismissal_ts_by_actor: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut delete_user_ts_by_actor: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut restore_user_ts_by_actor: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut app_mutation_by_actor: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    let quiet = quiet_directory_rows(records);

    for (idx, rec) in records.iter().enumerate() {
        let eid = rec.event_id.trim();
        if !eid.is_empty() && !seen_event_ids.insert(eid) {
            summary.duplicate_rows_skipped += 1;
            continue;
        }
        if quiet[idx] {
            continue;
        }
        let ts = if rec.timestamp_ms > 0 {
            rec.timestamp_ms
        } else {
            default_ts_ms
        };
        if !rec.workload.is_empty() {
            workloads.insert(rec.workload.to_ascii_lowercase());
        }
        let actor_low = rec.actor.trim().to_ascii_lowercase();
        let actor_label = if !actor_low.is_empty() {
            actor_low.as_str()
        } else if !rec.client_ip.is_empty() {
            rec.client_ip.as_str()
        } else {
            "unknown-ual-actor"
        };
        let op_low = super::account_creation_burst::normalize_entra_operation_name(&rec.operation);
        let op_clean = op_low.as_str();

        let is_app_cred = op_clean.contains("certificates and secrets management")
            || op_clean.contains("add application credentials")
            || op_clean.contains("add service principal credentials")
            || op_clean.contains("add service principal password")
            || op_clean.contains("add key credential")
            || op_clean.contains("add federated identity credential");
        let is_app_cred = is_app_cred && !rec.is_secret_removal && !rec.adds_no_key();
        if is_app_cred {
            summary.entra_persistence_events += 1;
            if dedup_events.insert((actor_label.to_string(), format!("app-cred:{op_clean}"))) {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-entra-cred-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("entra:applications"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 545,
                    detail: format!(
                        "M365 UAL Entra application certificate/secret mutation (`{}`)",
                        rec.operation
                    ),
                });
            }
        }

        let is_oauth_or_sp = op_clean == "consent to application"
            || op_clean.contains("add delegated permission grant")
            || (op_clean.contains("add app role assignment") && !is_app_role_for_people(op_clean))
            || op_clean == "add service principal";
        if is_oauth_or_sp {
            summary.oauth_consent_and_grant_events += 1;
            if dedup_events.insert((actor_label.to_string(), format!("oauth:{op_clean}"))) {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-oauth-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("entra:oauth-grants"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 520,
                    detail: format!(
                        "M365 UAL OAuth consent / delegated permission / SPN grant (`{}`)",
                        rec.operation
                    ),
                });
            }
        }

        let is_role_esc = op_clean.contains("add member to role")
            || op_clean.contains("add eligible member")
            || op_clean.contains("create role assignment")
            || op_clean.contains("add-rolegroupmember")
            || op_clean.contains("add-managementroleassignment")
            || op_clean.contains("set domain authentication");
        let is_pim_permanent_active = (op_clean.contains("add member to role")
            || op_clean.contains("create role assignment"))
            && !op_clean.contains("eligible")
            && (op_clean.contains("permanent") || op_clean == "add member to role");
        if is_role_esc {
            summary.role_escalation_events += 1;
            if is_pim_permanent_active {
                summary.pim_permanent_role_grants += 1;
            }
            let high_priv = rec.target_hint.to_ascii_lowercase().contains("global administrator")
                || rec.target_display_name.to_ascii_lowercase().contains("global administrator")
                || rec.modified_properties_summary.to_ascii_lowercase().contains("global administrator")
                || rec.target_hint.to_ascii_lowercase().contains("privileged role");
            if is_pim_permanent_active {
                if dedup_events.insert((actor_label.to_string(), format!("pim-perm:{}", rec.target_hint))) {
                    signals.push(SecurityActivitySignal {
                        signal_id: format!("entra-pim-permanent-role-{idx}-{ts}"),
                        event_time_ms: ts,
                        actor_id: actor_label.to_string(),
                        target_node_id: String::from("entra:directory-roles:pim-permanent"),
                        kind: ActivitySignalKind::RbacEscalation,
                        anomaly_score_x100: if high_priv { 660 } else { 595 },
                        detail: format!(
                            "Entra PIM permanent (standing active) role grant (`{}`, target=`{}`, high_priv={high_priv})",
                            rec.operation, rec.target_hint
                        ),
                    });
                }
            } else if dedup_events.insert((actor_label.to_string(), format!("role:{op_clean}"))) {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-role-esc-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("entra:directory-roles"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 580,
                    detail: format!("M365 UAL privileged role / domain escalation (`{}`)", rec.operation),
                });
            }
        }

        // Entra Conditional Access / Named Location / Cross-Tenant / MultiTenantOrg policy tampering
        let is_cross_tenant_policy = op_clean.contains("cross-tenant")
            || op_clean.contains("crosstenant")
            || op_clean.contains("multitenantorg")
            || op_clean.contains("multi-tenant organization")
            || op_clean.contains("b2b direct");
        if is_cross_tenant_policy {
            summary.cross_tenant_policy_changes += 1;
            if dedup_events.insert((actor_label.to_string(), format!("xtenant:{op_clean}"))) {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-cross-tenant-policy-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("entra:cross-tenant-access"),
                    kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                    anomaly_score_x100: 635,
                    detail: format!(
                        "Entra Cross-Tenant / MultiTenantOrg setting modified (`{}`, target=`{}`)",
                        rec.operation, rec.target_hint
                    ),
                });
            }
        }
        if (op_clean.contains("conditional access policy") || op_clean.contains("named location"))
            && dedup_events.insert((actor_label.to_string(), format!("ca-pol:{op_clean}")))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-ca-policy-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_label.to_string(),
                target_node_id: String::from("entra:conditional-access"),
                kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                anomaly_score_x100: if op_clean.contains("delete") { 640 } else { 585 },
                detail: format!(
                    "Entra Conditional Access / Named Location modified (`{}`, target=`{}`)",
                    rec.operation, rec.target_hint
                ),
            });
        }

        // Entra MFA / authentication method deletion (including platform & passwordless credentials)
        let is_own_method = op_clean.starts_with("user deleted")
            || (!actor_low.is_empty() && rec.target_user_or_object.trim().eq_ignore_ascii_case(&actor_low));
        let is_mfa_delete = !is_own_method && op_clean.contains("deleted security info")
            || op_clean.contains("delete platform credential")
            || op_clean.contains("delete passwordless")
            || op_clean.contains("delete authentication method")
            || op_clean.contains("disable strong authentication");
        if is_mfa_delete {
            summary.mfa_method_deletions += 1;
            if dedup_events.insert((actor_label.to_string(), format!("mfa-del:{op_clean}"))) {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-mfa-delete-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("entra:auth-methods"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    // One removal is a help desk's daily work and is only recorded; many of them, or one by
                    // a suspicious account, are findings of their own.
                    anomaly_score_x100: 480,
                    detail: format!(
                        "Entra MFA / authentication method deleted (`{}`, target=`{}`)",
                        rec.operation, rec.target_hint
                    ),
                });
            }
        }

        // Identity Protection risk dismissal & compromise confirmation tracking (C04 / C12)
        if op_clean == "confirmaccountcompromised" || op_clean.contains("confirm user compromised") {
            summary.account_compromised_confirmations += 1;
            let tgt = if !rec.target_user_or_object.trim().is_empty() {
                rec.target_user_or_object.trim()
            } else {
                rec.target_hint.trim()
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-account-compromised-confirmed-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_label.to_string(),
                target_node_id: if tgt.is_empty() {
                    String::from("entra:identity-protection")
                } else {
                    tgt.to_string()
                },
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 660,
                detail: format!(
                    "Identity Protection ConfirmAccountCompromised recorded (`{}`, target=`{tgt}`)",
                    rec.operation
                ),
            });
        }
        if op_clean == "dismissuser"
            || op_clean.contains("dismiss user")
            || op_clean.contains("confirm user safe")
        {
            summary.risk_dismissal_events += 1;
            dismissal_ts_by_actor
                .entry(actor_label.to_string())
                .or_default()
                .push(ts);
        }

        // Non-sync mass user delete / restore / app-state mutation staging (C09 / C10 / C11)
        if !rec.initiator_is_sync_service {
            if op_clean == "delete user" {
                delete_user_ts_by_actor
                    .entry(actor_label.to_string())
                    .or_default()
                    .push(ts);
            } else if op_clean == "restore user" {
                restore_user_ts_by_actor
                    .entry(actor_label.to_string())
                    .or_default()
                    .push(ts);
            } else if op_clean == "update application" || op_clean == "update service principal" {
                let target_k = if !rec.target_app_id.trim().is_empty() {
                    rec.target_app_id.trim().to_ascii_lowercase()
                } else {
                    rec.target_hint.trim().to_ascii_lowercase()
                };
                if !target_k.is_empty() {
                    app_mutation_by_actor
                        .entry(actor_label.to_string())
                        .or_default()
                        .push((ts, target_k));
                }
            }
        }

        let is_inbox_or_forward = op_clean == "new-inboxrule"
            || op_clean == "set-inboxrule"
            || op_clean == "enable-inboxrule"
            || op_clean == "update-inboxrule"
            || op_clean == "new-transportrule"
            || op_clean == "set-transportrule"
            || op_clean == "add-mailboxpermission"
            || op_clean == "add-recipientpermission"
            || op_clean == "add-mailboxfolderpermission"
            || (op_clean == "set-mailbox" && rec.has_forwarding_or_hide_rule);
        if is_inbox_or_forward {
            summary.inbox_or_forwarding_rule_events += 1;
            if dedup_events.insert((actor_label.to_string(), format!("bec-rule:{op_clean}"))) {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-bec-rule-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("m365:exchange-mailbox"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: if rec.has_forwarding_or_hide_rule { 600 } else { 535 },
                    detail: format!(
                        "M365 Exchange BEC persistence / forwarding / delegation rule (`{}`)",
                        rec.operation
                    ),
                });
            }
        }

        let is_sharing = op_clean == "anonymouslinkcreated"
            || op_clean == "companylinkcreated"
            || op_clean == "sharinginheritancebroken"
            || op_clean == "sharingset"
            || op_clean == "sharinglinkcreated"
            || op_clean == "addedtosecurelink";
        if is_sharing {
            summary.external_sharing_events += 1;
            if matches!(
                op_clean,
                "anonymouslinkcreated" | "sharinginheritancebroken" | "companylinkcreated"
            ) && dedup_events.insert((actor_label.to_string(), format!("share:{op_clean}")))
            {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-share-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("m365:sharepoint-onedrive"),
                    kind: ActivitySignalKind::PublicAccessEnabled,
                    anomaly_score_x100: if op_clean == "anonymouslinkcreated" { 530 } else { 465 },
                    detail: format!(
                        "M365 SharePoint/OneDrive risky sharing or inheritance change (`{}`)",
                        rec.operation
                    ),
                });
            }
        }

        if op_clean == "highestriskvbablocked" {
            summary.highest_risk_vba_events += 1;
            summary.macro_or_addin_blocked_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-vba-critical-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_label.to_string(),
                target_node_id: String::from("m365:office-endpoint"),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 550,
                detail: String::from("Office HighestRiskVBABlocked malicious macro execution attempt blocked"),
            });
        } else if op_clean == "xlmblocked"
            || op_clean == "hkcuaddinblocked"
            || op_clean == "fileblocked"
        {
            summary.macro_or_addin_blocked_events += 1;
        }

        if op_clean == "dlprulematch" || (op_clean.contains("dlp") && op_clean.contains("match")) {
            summary.dlp_rule_match_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-dlp-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_label.to_string(),
                target_node_id: String::from("m365:purview-dlp"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 540,
                detail: format!("Microsoft Purview DLP policy violation detected (`{}`)", rec.operation),
            });
        }

        if !actor_low.is_empty()
            && (user_stats.len() < MAX_TRACKED_UAL_ACTORS || user_stats.contains_key(&actor_low))
        {
            let u = user_stats.entry(actor_low.clone()).or_default();
            u.last_ts_ms = u.last_ts_ms.max(ts);
            if op_clean == "mailitemsaccessed" {
                let items = rec.mail_items_count.max(1);
                u.mail_events = u.mail_events.saturating_add(1);
                u.mail_items = u.mail_items.saturating_add(items);
                summary.total_mail_items_accessed =
                    summary.total_mail_items_accessed.saturating_add(items);
            } else if op_clean == "filedownloaded"
                || op_clean == "filesyncdownloadedfull"
                || op_clean == "filedownloadedbyapp"
            {
                u.file_downloads = u.file_downloads.saturating_add(1);
                summary.total_files_downloaded = summary.total_files_downloaded.saturating_add(1);
            } else if op_clean == "harddelete" || op_clean == "purge" {
                u.hard_deletes = u.hard_deletes.saturating_add(1);
                u.delete_events = u.delete_events.saturating_add(1);
                summary.hard_delete_events = summary.hard_delete_events.saturating_add(1);
            } else if op_clean == "softdelete"
                || op_clean == "listitemdeleted"
                || op_clean == "filedeleted"
                || op_clean == "movetodeleteditems"
            {
                u.delete_events = u.delete_events.saturating_add(1);
            } else if op_clean == "xlmblocked"
                || op_clean == "hkcuaddinblocked"
                || op_clean == "fileblocked"
                || op_clean == "highestriskvbablocked"
            {
                u.macro_blocks = u.macro_blocks.saturating_add(1);
            } else if op_clean == "sensitivitylabeledfileopened" {
                u.sensitivity_opens = u.sensitivity_opens.saturating_add(1);
                summary.sensitivity_label_open_events =
                    summary.sensitivity_label_open_events.saturating_add(1);
            } else if op_clean == "userloginfailed" {
                let le_low = rec.logon_error.to_ascii_lowercase();
                if classify_ual_logon_error_is_noise(&le_low) {
                    summary.login_failed_noise_suppressed =
                        summary.login_failed_noise_suppressed.saturating_add(1);
                } else if le_low.is_empty() || classify_ual_logon_error_is_credential_attack(&le_low) {
                    u.cred_login_fails = u.cred_login_fails.saturating_add(1);
                    summary.login_failed_credential_events =
                        summary.login_failed_credential_events.saturating_add(1);
                    if !rec.client_ip.is_empty()
                        && (ip_stats.len() < MAX_TRACKED_UAL_ACTORS
                            || ip_stats.contains_key(&rec.client_ip))
                    {
                        let ip_e = ip_stats.entry(rec.client_ip.clone()).or_default();
                        ip_e.last_ts_ms = ip_e.last_ts_ms.max(ts);
                        ip_e.cred_fail_count = ip_e.cred_fail_count.saturating_add(1);
                        ip_e.cred_failed_users.insert(actor_low.clone());
                    }
                } else {
                    summary.login_failed_noise_suppressed =
                        summary.login_failed_noise_suppressed.saturating_add(1);
                }
            }
        }
    }

    summary.distinct_workloads = workloads.len();

    for (user, st) in &user_stats {
        let ts = if st.last_ts_ms > 0 { st.last_ts_ms } else { default_ts_ms };
        if st.mail_events >= MAIL_ACCESS_EVENT_BURST_THRESHOLD
            || st.mail_items >= MAIL_ACCESS_ITEM_BURST_THRESHOLD
        {
            summary.mass_mail_harvest_users += 1;
            let score = if st.mail_items >= MAIL_ACCESS_ITEM_CRITICAL_THRESHOLD {
                610
            } else {
                535
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-mail-harvest-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("m365:exchange-mailbox"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: score,
                detail: format!(
                    "M365 Exchange mass MailItemsAccessed harvest ({} events, {} mail items accessed)",
                    st.mail_events, st.mail_items
                ),
            });
        }
        if st.file_downloads >= FILE_DOWNLOAD_BURST_THRESHOLD {
            summary.mass_file_download_users += 1;
            let score = if st.file_downloads >= FILE_DOWNLOAD_CRITICAL_THRESHOLD {
                595
            } else {
                510
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-file-exfil-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("m365:sharepoint-onedrive"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: score,
                detail: format!(
                    "M365 SharePoint/OneDrive bulk FileDownloaded exfiltration ({} files)",
                    st.file_downloads
                ),
            });
        }
        if st.delete_events >= MASS_DELETE_BURST_THRESHOLD || st.hard_deletes >= 3 {
            summary.mass_delete_users += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-mass-delete-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("m365:sharepoint-exchange"),
                kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                anomaly_score_x100: if st.hard_deletes >= 3 { 560 } else { 495 },
                detail: format!(
                    "M365 bulk deletion / purge activity ({} total deletes, {} hard deletes)",
                    st.delete_events, st.hard_deletes
                ),
            });
        }
        if st.macro_blocks >= MACRO_BLOCK_BURST_THRESHOLD {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-macro-burst-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("m365:office-endpoint"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 470,
                detail: format!(
                    "M365 repeated Office macro / add-in / restricted file blocks ({} events)",
                    st.macro_blocks
                ),
            });
        }
        if st.sensitivity_opens >= SENSITIVITY_OPEN_BURST_THRESHOLD {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-sensitivity-burst-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("m365:purview-sensitivity"),
                kind: ActivitySignalKind::AgenticPiiHarvestCadence,
                anomaly_score_x100: 460,
                detail: format!(
                    "M365 high-frequency sensitivity-labeled file access ({} files)",
                    st.sensitivity_opens
                ),
            });
        }
        if st.cred_login_fails >= UAL_CRED_FAIL_USER_THRESHOLD {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-cred-fail-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:sts"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 485,
                detail: format!(
                    "M365 UAL Entra STS credential/lockout failure burst ({} failures, MFA noise excluded)",
                    st.cred_login_fails
                ),
            });
        }
    }

    for (ip, st) in &ip_stats {
        if st.cred_failed_users.len() >= UAL_CRED_FAIL_IP_SPRAY_THRESHOLD {
            let ts = if st.last_ts_ms > 0 { st.last_ts_ms } else { default_ts_ms };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ual-ip-spray-{ip}-{ts}"),
                event_time_ms: ts,
                actor_id: ip.clone(),
                target_node_id: String::from("entra:sts"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 525,
                detail: format!(
                    "M365 UAL IP-fanout credential spray (distinct_failed_users={}, cred_fails={})",
                    st.cred_failed_users.len(),
                    st.cred_fail_count
                ),
            });
        }
    }

    // Ephemeral app secret lifecycle tracking (Add -> Remove within 45m) & suspicious temporary naming
    const EPHEMERAL_SECRET_MAX_LIFETIME_MS: i64 = 45 * 60 * 1_000;
    let mut secret_adds: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    let mut secret_removals: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    let mut ephemeral_secret_windows: Vec<EphemeralSecretWindow> = Vec::new();
    let mut seen_temp_name: BTreeSet<(String, String)> = BTreeSet::new();

    for (idx, rec) in records.iter().enumerate() {
        let ts = if rec.timestamp_ms > 0 { rec.timestamp_ms } else { default_ts_ms };
        let actor_low = rec.actor.trim().to_ascii_lowercase();
        let op_clean = rec.operation.trim().to_ascii_lowercase();
        let target_key = if !rec.target_app_id.trim().is_empty() {
            rec.target_app_id.trim().to_ascii_lowercase()
        } else if !rec.target_hint.trim().is_empty() {
            rec.target_hint.trim().to_ascii_lowercase()
        } else {
            actor_low.clone()
        };

        let is_add = op_clean.contains("add application credential")
            || op_clean.contains("add service principal credential")
            || op_clean.contains("add service principal password")
            || op_clean.contains("add key credential")
            || (op_clean.contains("certificates and secrets management")
                && !rec.is_secret_removal
                && !rec.adds_no_key());
        let is_remove = rec.is_secret_removal
            || op_clean.contains("remove application credential")
            || op_clean.contains("remove service principal credential")
            || op_clean.contains("remove service principal password")
            || op_clean.contains("delete application credential");

        if is_add {
            secret_adds.entry(target_key.clone()).or_default().push((
                ts,
                actor_low.clone(),
                rec.secret_display_name.clone(),
            ));
            if is_suspicious_temp_secret_name(&rec.secret_display_name)
                && seen_temp_name.insert((target_key.clone(), rec.secret_display_name.to_ascii_lowercase()))
            {
                summary.suspicious_secret_naming_events += 1;
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-temp-secret-name-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: if actor_low.is_empty() { target_key.clone() } else { actor_low.clone() },
                    target_node_id: format!("entra:application:{target_key}"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 590,
                    detail: format!(
                        "Suspicious ephemeral/scripted secret naming pattern `{}` added to Entra application `{target_key}`",
                        rec.secret_display_name
                    ),
                });
            }
        }
        if is_remove {
            secret_removals.entry(target_key).or_default().push((
                ts,
                actor_low,
                rec.secret_display_name.clone(),
            ));
        }
    }

    for (target_key, adds) in &secret_adds {
        let Some(rems) = secret_removals.get(target_key) else {
            continue;
        };
        for (add_ts, actor, sname) in adds {
            if let Some((rem_ts, _, rem_name)) = rems.iter().find(|(r_ts, _, _)| {
                *r_ts >= *add_ts && (*r_ts - *add_ts) <= EPHEMERAL_SECRET_MAX_LIFETIME_MS
            }) {
                let life_secs = (*rem_ts - *add_ts) / 1_000;
                let resolved_name = if !sname.is_empty() { sname.clone() } else { rem_name.clone() };
                summary.ephemeral_app_secret_chains += 1;
                ephemeral_secret_windows.push(EphemeralSecretWindow {
                    actor: actor.clone(),
                    target_app_id: target_key.clone(),
                    secret_display_name: resolved_name.clone(),
                    valid_from_ms: *add_ts,
                    valid_to_ms: *rem_ts,
                    lifetime_secs: life_secs,
                });
                let score = if life_secs <= 300 { 670 } else { 605 };
                signals.push(SecurityActivitySignal {
                    signal_id: format!("ual-ephemeral-secret-{target_key}-{rem_ts}"),
                    event_time_ms: *rem_ts,
                    actor_id: if actor.is_empty() { target_key.clone() } else { actor.clone() },
                    target_node_id: format!("entra:application:{target_key}"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: score,
                    detail: format!(
                        "Ephemeral Entra app secret lifecycle detected: added then removed in {life_secs}s on `{target_key}` (secret=`{resolved_name}`)"
                    ),
                });
            }
        }
    }

    // High-frequency Entra risk dismissal bursts (>=10 in 30m), mass user delete (>=20 in 15m),
    // mass user restore (>=20 in 15m), and mass app/SP mutation bursts (>=10 distinct apps in 60m)
    const RISK_DISMISS_WIN_MS: i64 = 30 * 60 * 1_000;
    const USER_OP_BURST_WIN_MS: i64 = 15 * 60 * 1_000;
    const APP_MUT_BURST_WIN_MS: i64 = 60 * 60 * 1_000;
    let max_window_burst = |ts_list: &mut Vec<i64>, win_ms: i64| -> (usize, i64) {
        ts_list.sort_unstable();
        let mut best_cnt = 0_usize;
        let mut best_ts = default_ts_ms;
        let mut left = 0_usize;
        for right in 0..ts_list.len() {
            while ts_list[right].saturating_sub(ts_list[left]) > win_ms {
                left += 1;
            }
            let cnt = right - left + 1;
            if cnt > best_cnt {
                best_cnt = cnt;
                best_ts = ts_list[right];
            }
        }
        (best_cnt, best_ts)
    };
    for (actor, mut ts_list) in dismissal_ts_by_actor {
        let (cnt, ev_ts) = max_window_burst(&mut ts_list, RISK_DISMISS_WIN_MS);
        if cnt >= 10 {
            summary.risk_dismissal_bursts += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-risk-dismissal-burst-{actor}-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: actor.clone(),
                target_node_id: String::from("entra:identity-protection"),
                kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                anomaly_score_x100: 670,
                detail: format!(
                    "Mass Identity Protection risk dismissal (DismissUser): `{actor}` dismissed {cnt} risky users within 30m"
                ),
            });
        }
    }
    for (actor, mut ts_list) in delete_user_ts_by_actor {
        let (cnt, ev_ts) = max_window_burst(&mut ts_list, USER_OP_BURST_WIN_MS);
        if cnt >= 20 {
            summary.mass_user_delete_bursts += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-mass-user-delete-{actor}-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: actor.clone(),
                target_node_id: String::from("entra:users"),
                kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                anomaly_score_x100: 665,
                detail: format!(
                    "Mass Entra directory user deletion burst (non-sync): `{actor}` deleted {cnt} users within 15m"
                ),
            });
        }
    }
    for (actor, mut ts_list) in restore_user_ts_by_actor {
        let (cnt, ev_ts) = max_window_burst(&mut ts_list, USER_OP_BURST_WIN_MS);
        if cnt >= 20 {
            summary.mass_user_restore_bursts += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-mass-user-restore-{actor}-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: actor.clone(),
                target_node_id: String::from("entra:users"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 575,
                detail: format!(
                    "Mass Entra directory user restoration burst (non-sync): `{actor}` restored {cnt} users within 15m"
                ),
            });
        }
    }
    for (actor, mut evs) in app_mutation_by_actor {
        evs.sort_by_key(|(t, _)| *t);
        let mut best_apps = 0_usize;
        let mut best_ts = default_ts_ms;
        let mut left = 0_usize;
        for right in 0..evs.len() {
            while evs[right].0.saturating_sub(evs[left].0) > APP_MUT_BURST_WIN_MS {
                left += 1;
            }
            let apps: BTreeSet<&str> = evs[left..=right].iter().map(|(_, a)| a.as_str()).collect();
            if apps.len() > best_apps {
                best_apps = apps.len();
                best_ts = evs[right].0;
            }
        }
        if best_apps >= 10 {
            summary.mass_app_mutation_bursts += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-mass-app-mutation-{actor}-{best_ts}"),
                event_time_ms: best_ts,
                actor_id: actor.clone(),
                target_node_id: String::from("entra:applications"),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 590,
                detail: format!(
                    "Mass Entra Application/SP state mutation burst: `{actor}` modified {best_apps} distinct apps/SPs within 60m"
                ),
            });
        }
    }

    // High-frequency account creation / privilege / credential burst detection
    let acct_events =
        super::account_creation_burst::extract_account_creation_events_from_m365_audits(
            records,
            default_ts_ms,
        );
    signals.extend(super::account_creation_burst::evaluate_account_creation_bursts(
        &acct_events,
        default_ts_ms,
    ));

    signals.sort_by(|a, b| {
        b.anomaly_score_x100
            .cmp(&a.anomaly_score_x100)
            .then_with(|| a.event_time_ms.cmp(&b.event_time_ms))
            .then_with(|| a.signal_id.cmp(&b.signal_id))
    });
    signals.truncate(MAX_M365_AUDIT_SIGNALS);

    M365AuditDetectionReport {
        signals,
        summary,
        ephemeral_secret_windows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_korean_and_english_m365_audit_headers() {
        let ko: Vec<String> = ["시각(KST)", "시각(UTC)", "계정", "작업", "서비스", "레코드유형", "auditData"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(is_m365_audit_headers(&ko));
        let en: Vec<String> = ["CreationDate", "UserIds", "Operations", "AuditData"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(is_m365_audit_headers(&en));
        let generic: Vec<String> = ["service", "latency_ms", "status"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(!is_m365_audit_headers(&generic));
    }

    #[test]
    fn parses_korean_ual_csv_with_embedded_auditdata_and_detects_all_6_pillars_with_noise_filter() {
        let mut csv = String::from(
            "\u{feff}시각(KST),시각(UTC),계정,작업,서비스,레코드유형,결과,IP,UserAgent,AppId,대상,auditData,RecordId\n",
        );
        csv.push_str("2026-12-03 10:00:00,2026-12-03 01:00:00,admin@example.invalid,Update application – Certificates and secrets management,AzureActiveDirectory,AzureActiveDirectory,Success,203.0.113.10,,,,\"{}\",r1\n");
        csv.push_str("2026-12-03 10:01:00,2026-12-03 01:01:00,admin@example.invalid,Consent to application.,AzureActiveDirectory,AzureActiveDirectory,Success,203.0.113.10,,,,\"{}\",r2\n");
        csv.push_str("2026-12-03 10:02:00,2026-12-03 01:02:00,victim@example.invalid,New-InboxRule,Exchange,ExchangeAdmin,Succeeded,198.51.100.5,,,,\"{\"\"Parameters\"\":[{\"\"Name\"\":\"\"ForwardTo\"\",\"\"Value\"\":\"\"ext@evil.invalid\"\"}]}\",r3\n");
        let mail_ad = r#""{""OperationProperties"":[{""Name"":""MailAccessType"",""Value"":""Bind""}],""Folders"":[{""FolderItems"":[{""Id"":""1""},{""Id"":""2""},{""Id"":""3""},{""Id"":""4""},{""Id"":""5""}]}]}""#;
        for i in 0..210 {
            csv.push_str(&format!(
                "2026-12-03 10:03:00,2026-12-03 01:03:00,victim@example.invalid,MailItemsAccessed,Exchange,ExchangeItemAggregated,Succeeded,198.51.100.5,,,,{mail_ad},rm{i}\n"
            ));
        }
        for i in 0..55 {
            csv.push_str(&format!(
                "2026-12-03 10:04:00,2026-12-03 01:04:00,exfil@example.invalid,FileDownloaded,SharePoint,SharePointFileOperation,,198.51.100.6,,,,\"{{}}\",rf{i}\n"
            ));
        }
        for i in 0..5 {
            csv.push_str(&format!(
                "2026-12-03 10:05:00,2026-12-03 01:05:00,wiper@example.invalid,HardDelete,Exchange,ExchangeItem,Succeeded,198.51.100.7,,,,\"{{}}\",rd{i}\n"
            ));
        }
        csv.push_str("2026-12-03 10:06:00,2026-12-03 01:06:00,sharer@example.invalid,AnonymousLinkCreated,SharePoint,SharePointSharingOperation,,198.51.100.8,,,,\"{}\",rs1\n");
        csv.push_str("2026-12-03 10:07:00,2026-12-03 01:07:00,macro@example.invalid,HighestRiskVBABlocked,PublicEndpoint,OfficeRestrictedModeAction,,198.51.100.9,,,,\"{}\",rv1\n");
        csv.push_str("2026-12-03 10:08:00,2026-12-03 01:08:00,dlp@example.invalid,DLPRuleMatch,SecurityComplianceCenter,ComplianceDLPSharePoint,,198.51.100.10,,,,\"{}\",rdlp1\n");
        let mfa_ad = r#""{""LogonError"":""UserStrongAuthClientAuthNRequired""}""#;
        for i in 0..20 {
            csv.push_str(&format!(
                "2026-12-03 10:09:00,2026-12-03 01:09:00,mfauser@example.invalid,UserLoginFailed,AzureActiveDirectory,AzureActiveDirectoryStsLogon,Failed,198.51.100.11,,,,{mfa_ad},rmfa{i}\n"
            ));
        }
        let brute_ad = r#""{""LogonError"":""InvalidUserNameOrPassword""}""#;
        for i in 0..12 {
            csv.push_str(&format!(
                "2026-12-03 10:10:00,2026-12-03 01:10:00,brute@example.invalid,UserLoginFailed,AzureActiveDirectory,AzureActiveDirectoryStsLogon,Failed,198.51.100.12,,,,{brute_ad},rbr{i}\n"
            ));
        }

        let report = evaluate_m365_audit_csv(&csv, 1_796_600_000_000);
        let s = &report.summary;
        assert_eq!(s.entra_persistence_events, 1);
        assert_eq!(s.oauth_consent_and_grant_events, 1);
        assert_eq!(s.inbox_or_forwarding_rule_events, 1);
        assert_eq!(s.mass_mail_harvest_users, 1);
        assert_eq!(s.total_mail_items_accessed, 1_050);
        assert_eq!(s.mass_file_download_users, 1);
        assert_eq!(s.mass_delete_users, 1);
        assert_eq!(s.hard_delete_events, 5);
        assert_eq!(s.external_sharing_events, 1);
        assert_eq!(s.highest_risk_vba_events, 1);
        assert_eq!(s.dlp_rule_match_events, 1);
        assert_eq!(s.login_failed_noise_suppressed, 20);
        assert_eq!(s.login_failed_credential_events, 12);
        assert!(report.signals.iter().any(|sig| sig.signal_id.starts_with("ual-bec-rule")));
        assert!(report.signals.iter().any(|sig| sig.signal_id.starts_with("ual-mail-harvest")));
        assert!(report.signals.iter().any(|sig| sig.signal_id.starts_with("ual-file-exfil")));
        assert!(report.signals.iter().any(|sig| sig.signal_id.starts_with("ual-cred-fail-brute@example.invalid")));
        assert!(!report.signals.iter().any(|sig| sig.actor_id == "mfauser@example.invalid"));
    }

    #[test]
    fn hardening_handles_malformed_auditdata_json_and_catches_recipient_permission_and_hard_delete_3() {
        let csv = concat!(
            "CreationDate,UserIds,Operations,Workload,AuditData\n",
            "2026-12-03T01:00:00Z,ops@example.invalid,Add-RecipientPermission,Exchange,\"{broken_json\"\n",
            "2026-12-03T01:01:00Z,wipe@example.invalid,HardDelete,Exchange,\"{}\"\n",
            "2026-12-03T01:02:00Z,wipe@example.invalid,HardDelete,Exchange,\"{}\"\n",
            "2026-12-03T01:03:00Z,wipe@example.invalid,HardDelete,Exchange,\"{}\"\n"
        );
        let report = evaluate_m365_audit_csv(csv, 1_796_600_000_000);
        assert_eq!(report.summary.records_evaluated, 4);
        assert_eq!(report.summary.inbox_or_forwarding_rule_events, 1);
        assert_eq!(report.summary.hard_delete_events, 3);
        assert_eq!(report.summary.mass_delete_users, 1);
    }

    #[test]
    fn parses_graph_directory_audit_initiated_by_and_nested_target_modified_properties() {
        let row = serde_json::json!({
            "activityDateTime": "2026-12-07T05:10:00Z",
            "activityDisplayName": "Update application - Certificates and secrets management",
            "loggedByService": "Core Directory",
            "result": "success",
            "initiatedBy": {
                "user": {
                    "userPrincipalName": "admin@example.invalid",
                    "ipAddress": "203.0.113.55"
                },
                "app": null
            },
            "targetResources": [{
                "id": "app-obj-1234",
                "displayName": "PayrollConnector",
                "type": "Application",
                "modifiedProperties": [{
                    "displayName": "KeyDescription",
                    "oldValue": "[]",
                    "newValue": "[KeyIdentifier=abcd,KeyType=Password,DisplayName=temp_debug_key]"
                }]
            }]
        });
        let rec = parse_m365_audit_record_from_json(&row, 0);
        assert!(rec.timestamp_ms > 1_700_000_000_000);
        assert_eq!(rec.actor, "admin@example.invalid");
        assert_eq!(rec.client_ip, "203.0.113.55");
        assert_eq!(rec.workload, "Core Directory");
        assert_eq!(rec.target_app_id, "app-obj-1234");
        assert_eq!(rec.target_hint, "PayrollConnector");
        assert!(rec.secret_display_name.contains("temp_debug_key"));
        assert!(is_suspicious_temp_secret_name("temp_debug_key"));
        assert!(is_suspicious_temp_secret_name("tmp-backdoor"));
        assert!(is_suspicious_temp_secret_name("service-secret-tmp"));
        assert!(is_suspicious_temp_secret_name("ephemeral_token"));
        // Normal words containing temp/tmp as substrings must not FP.
        assert!(!is_suspicious_temp_secret_name("template-prod-signing"));
        assert!(!is_suspicious_temp_secret_name("smtp-relay-credential"));
        assert!(!is_suspicious_temp_secret_name("attempt-counter-key"));
    }
}
