// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts before a certificate, a secret or a key ends.
//!
//! Azure Resource Manager gives the end dates of the certificates of App Service, Container Apps and
//! API Management, and of everything in a key vault. It never gives a value. What Azure renews itself
//! is new again before the first alert, so an alert also means that a renewal did not work.
//!
//! People hear about each one when 30 days are left, when 7 days are left, and when it ended. Something
//! with a short life gets its first alert when a sixth of that life is left, because an automatic
//! renewal starts at a fifth. What ended more than 30 days ago is not in use any more, so it never
//! starts an alert.
//!
//! Not covered: secrets of applications in Microsoft Entra ID, certificates inside a machine or a
//! container, and certificates that were uploaded to an Application Gateway.

use crate::observation_campaign_collectors::{arm_get_paginated_values_bounded, arm_request_json, ARM_BASE_URL, CAMPAIGN_PROBE_CONCURRENCY};
use crate::operational_alert_dispatcher::{alert_id, AlertSeverity, OperationalAlertEvent};
use crate::standing_alerts::{keep_standing_alerts, Sent, Standing};
use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use fdai_http_runtime::pg_adapter::PgWireClient;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};
use futures_util::{stream, StreamExt};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicI64, Ordering};

pub(crate) const ALERT_KIND: &str = "credential_expiring";
const ALERT_SOURCE: &str = "observation_campaign_expiry";
const DAY: i64 = 86_400;
const FIRST_NOTICE: i64 = 30 * DAY;
const LAST_NOTICE: i64 = 7 * DAY;
const FORGOTTEN: i64 = 30 * DAY;
const READ_EVERY: i64 = DAY / 4;
const READ_AGAIN_AFTER_A_FAILURE: i64 = DAY / 48;
const MAX_GRAPH_PAGES: usize = 20;
const CERTIFICATES: &str = "certificates";
const SECRETS: &str = "secrets";
const KEYS: &str = "keys";

/// Certificates that are resources of their own, and API Management with the ones of its host names.
pub(crate) const CERTIFICATES_QUERY: &str = "resources \
    | where type in~ ('microsoft.web/certificates', 'microsoft.app/managedenvironments/certificates', 'microsoft.apimanagement/service') \
    | project id, type, name, resourceGroup, ends = tostring(properties.expirationDate), \
        starts = tostring(coalesce(properties.issueDate, properties.validFrom)), \
        subject = tostring(properties.subjectName), hosts = properties.hostnameConfigurations";
pub(crate) const VAULTS_QUERY: &str =
    "resources | where type =~ 'microsoft.keyvault/vaults' | project id, name, resourceGroup";

/// One certificate, secret or key with an end date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ending {
    /// The vault that holds it, or the certificate itself.
    pub holder: String,
    pub what: &'static str,
    pub name: String,
    pub ends: i64,
    /// When it became valid, if Azure says so.
    pub starts: Option<i64>,
}

/// What one subscription answered.
#[derive(Clone, Debug, Default)]
pub(crate) struct ExpiryRead {
    pub subscription_id: String,
    pub endings: Vec<Ending>,
    /// The certificates were read completely, so one that is not listed does not exist.
    pub certificates_complete: bool,
    /// The list of vaults was read completely.
    pub vaults_complete: bool,
    /// Lists of a vault that were not read completely, as `(SECRETS or KEYS, vault)`. Azure refuses the
    /// keys of a vault that takes private connections only, and still gives its secrets.
    pub unread_lists: BTreeSet<(&'static str, String)>,
}

pub(crate) fn text(row: &Value, key: &str) -> String {
    row[key].as_str().unwrap_or_default().trim().to_string()
}

fn seconds(raw: &str) -> Option<i64> {
    // Some services give a date without a zone. All of them mean UTC.
    let day_and_time = raw.get(..19)?;
    parse_rfc3339_epoch_secs(&format!("{day_and_time}Z"))
}

/// The certificates of [`CERTIFICATES_QUERY`]. A certificate that has a successor for the same name in
/// the same place is not in use any more.
pub(crate) fn certificates(rows: &[Value]) -> Vec<Ending> {
    let mut newest: BTreeMap<(String, String, String), i64> = BTreeMap::new();
    let mut found: Vec<(Option<(String, String, String)>, Ending)> = Vec::new();
    for row in rows {
        let (id, kind) = (text(row, "id"), text(row, "type").to_ascii_lowercase());
        if id.is_empty() {
            continue;
        }
        for host in row["hosts"].as_array().into_iter().flatten() {
            let Some(ends) = host["certificate"]["expiry"].as_str().and_then(seconds) else { continue };
            // Azure owns the certificate of the built-in name and renews the managed one.
            if ["BuiltIn", "Managed"].iter().any(|own| text(host, "certificateSource").eq_ignore_ascii_case(own)) {
                continue;
            }
            let name = text(host, "hostName");
            found.push((None, Ending { holder: id.clone(), what: "certificate", name, ends, starts: None }));
        }
        let Some(ends) = seconds(&text(row, "ends")) else { continue };
        let subject = text(row, "subject").to_ascii_lowercase();
        let place = (!subject.is_empty()).then(|| (kind, text(row, "resourceGroup").to_ascii_lowercase(), subject));
        if let Some(place) = &place {
            let last = newest.entry(place.clone()).or_insert(ends);
            *last = ends.max(*last);
        }
        let starts = seconds(&text(row, "starts"));
        found.push((place, Ending { holder: id, what: "certificate", name: text(row, "name"), ends, starts }));
    }
    let is_last = |place: &Option<_>, ends| place.as_ref().is_none_or(|place| newest[place] == ends);
    found.into_iter().filter(|(place, ending)| is_last(place, ending.ends)).map(|(_, ending)| ending).collect()
}

/// The secrets and keys of one vault. A certificate shows up as a secret and as a key of the same name.
pub(crate) fn of_vault(vault: &str, secrets: &[Value], keys: &[Value]) -> Vec<Ending> {
    let mut names = BTreeSet::new();
    let mut found = Vec::new();
    for (row, is_key) in secrets.iter().map(|row| (row, false)).chain(keys.iter().map(|row| (row, true))) {
        let name = text(row, "name");
        let properties = &row["properties"];
        let attributes = &properties["attributes"];
        if name.is_empty() || (is_key && names.contains(&name)) {
            continue;
        }
        names.insert(name.clone());
        let Some(ends) = attributes["exp"].as_i64() else { continue };
        // Nobody can use what is switched off.
        if attributes["enabled"] == false {
            continue;
        }
        let holds = text(properties, "contentType").to_ascii_lowercase();
        let what = match is_key {
            true => "key",
            false if holds.contains("pkcs12") || holds.contains("pem-file") => "certificate",
            false => "secret",
        };
        let starts = attributes["nbf"].as_i64().or_else(|| attributes["created"].as_i64());
        found.push(Ending { holder: vault.to_string(), what, name, ends, starts });
    }
    found
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    First,
    Last,
    Ended,
    /// It ended so long ago that nothing new has to be said about it.
    Old,
}

fn stage(ending: &Ending, now: i64) -> Option<Stage> {
    let left = ending.ends - now;
    let life = ending.starts.map(|starts| ending.ends - starts).filter(|life| *life > 0);
    // A secret that lives for a week and is replaced every five days needs no alert before that.
    let share = |notice: i64, part: i64| life.map_or(notice, |life| notice.min(life / part));
    match left {
        _ if left <= -FORGOTTEN => Some(Stage::Old),
        _ if left <= 0 => Some(Stage::Ended),
        _ if left <= share(LAST_NOTICE, 12) => Some(Stage::Last),
        _ if left <= share(FIRST_NOTICE, 6) => Some(Stage::First),
        _ => None,
    }
}

pub(crate) fn scope_of(subscription_id: &str) -> String {
    format!("scope-{}", short_digest(subscription_id))
}

pub(crate) fn short_digest(text: &str) -> String {
    sha256_prefixed_hex(text.as_bytes())[7..23].to_string()
}

fn evidence(scope: &str, list: &str, holder: &str) -> String {
    format!("{ALERT_KIND}:{scope}:{list}:{}", short_digest(&holder.to_ascii_lowercase()))
}

/// The list that has to be read again before anybody knows that this one was renewed.
fn list_of(ending: &Ending) -> &'static str {
    match ending.holder.to_ascii_lowercase().contains("/microsoft.keyvault/vaults/") {
        true if ending.what == "key" => KEYS,
        true => SECRETS,
        false => CERTIFICATES,
    }
}

fn standing_of(scope: &str, ending: &Ending, stage: Stage, now_iso: &str) -> Standing {
    let resource = crate::azure_inventory_observer::to_neutral_id(&ending.holder);
    let Ending { what, name, .. } = ending;
    let day = fdai_http_runtime::format_utc_rfc3339(ending.ends.max(0).unsigned_abs());
    let parts: Vec<&str> = resource.split('/').collect();
    let holder = parts.last().copied().unwrap_or(&resource);
    let group = parts.iter().position(|part| *part == "resource-group").and_then(|at| parts.get(at + 1)).copied();
    // A certificate that is a resource of its own has no other holder than its resource group.
    let place = if holder.eq_ignore_ascii_case(name) { group.unwrap_or(holder) } else { holder }.to_string();
    let has_ended = stage == Stage::Ended || stage == Stage::Old;
    let (state, verb) = if has_ended { ("has ended", "ended") } else { ("ends soon", "ends") };
    Standing {
        event: OperationalAlertEvent {
            source: String::from(ALERT_SOURCE),
            alert_kind: String::from(ALERT_KIND),
            severity: if stage == Stage::First { AlertSeverity::Medium } else { AlertSeverity::High },
            subscription_id: scope.to_string(),
            resource_id: resource,
            title: format!("The {what} {state}: {name}"),
            summary: format!("The {what} {name} ({place}) {verb} at {day}."),
            recommended_guard: Some(String::from("renew_and_check_who_uses_it")),
            evidence_digest: evidence(scope, list_of(ending), &ending.holder),
            observed_at: now_iso.to_string(),
        },
        part: format!("{what}|{}", name.to_ascii_lowercase()),
        occurrence: None,
        // The end is news, although the severity stays the same.
        reach: if has_ended { vec![String::from("ended")] } else { Vec::new() },
        group_title: "Certificates, secrets and keys that end soon or have ended",
        line: format!("{name} ({place}): {what}, {verb} {day}"),
    }
}

/// Whether an open alert is over when nothing reports it any more. What was not read proves nothing.
fn is_over(reads: &[ExpiryRead], evidence_digest: &str) -> bool {
    let known = evidence_digest.split(['#', '@']).next().unwrap_or(evidence_digest);
    reads.iter().any(|read| {
        let scope = scope_of(&read.subscription_id);
        if known.starts_with(&format!("{ALERT_KIND}:{scope}:{CERTIFICATES}:")) {
            return read.certificates_complete;
        }
        known.starts_with(&format!("{ALERT_KIND}:{scope}:"))
            && read.vaults_complete
            && !read.unread_lists.iter().any(|(list, vault)| known == evidence(&scope, list, vault))
    })
}

/// All rows of a Resource Graph query, and whether nothing is missing.
pub(crate) async fn graph(subscription_id: &str, query: &str, token: &str) -> Result<(Vec<Value>, bool), String> {
    let url = format!("{ARM_BASE_URL}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let (mut rows, mut options) = (Vec::new(), json!({"resultFormat": "objectArray", "$top": 1000}));
    for _ in 0..MAX_GRAPH_PAGES {
        let body = json!({"subscriptions": [subscription_id], "query": query, "options": options}).to_string();
        let page = arm_request_json(Method::POST, &url, token, Some(body)).await?;
        rows.extend(page["data"].as_array().ok_or("resource graph answered without rows")?.iter().cloned());
        match page["$skipToken"].as_str().filter(|next| !next.is_empty()) {
            Some(next) => options["$skipToken"] = json!(next),
            None => return Ok((rows, page["resultTruncated"] != "true")),
        }
    }
    Ok((rows, false))
}

/// The rows of the resource groups that the operator chose. Nothing chosen means every group.
pub(crate) fn in_scope(rows: Vec<Value>, groups: &[String]) -> Vec<Value> {
    let is_chosen = |row: &Value| groups.is_empty() || groups.iter().any(|group| group.eq_ignore_ascii_case(&text(row, "resourceGroup")));
    rows.into_iter().filter(is_chosen).collect()
}

async fn read_vault(id: String, token: &str) -> (String, Vec<Ending>, &'static [&'static str]) {
    let list = |kind: &str| {
        let url = format!("{ARM_BASE_URL}{id}/{kind}?api-version=2023-07-01");
        async move { arm_get_paginated_values_bounded(&url, token).await }
    };
    let (secrets, keys) = tokio::join!(list(SECRETS), list(KEYS));
    // Without all secrets nobody knows which key belongs to a certificate.
    let Ok((secrets, false)) = secrets else {
        let found = secrets.map(|(some, _)| of_vault(&id, &some, &[])).unwrap_or_default();
        return (id, found, &[SECRETS, KEYS]);
    };
    let (keys, is_cut) = keys.unwrap_or((Vec::new(), true));
    let found = of_vault(&id, &secrets, &keys);
    (id, found, if is_cut { &[KEYS] } else { &[] })
}

async fn read_subscription(subscription_id: &str, groups: &[String], token: &str) -> Result<ExpiryRead, String> {
    let (any, certificate_rows, vault_rows) = tokio::join!(
        graph(subscription_id, "resources | project id | limit 1", token),
        graph(subscription_id, CERTIFICATES_QUERY, token),
        graph(subscription_id, VAULTS_QUERY, token),
    );
    // Without permission Resource Graph answers with no rows and no error.
    if any?.0.is_empty() {
        return Err(String::from("nothing in this subscription can be read"));
    }
    let ((certificate_rows, certificates_complete), (vault_rows, vaults_complete)) = (certificate_rows?, vault_rows?);
    let mut read = ExpiryRead {
        subscription_id: subscription_id.to_string(),
        endings: certificates(&in_scope(certificate_rows, groups)),
        certificates_complete,
        vaults_complete,
        unread_lists: BTreeSet::new(),
    };
    let mut waiting = Vec::new();
    for id in in_scope(vault_rows, groups).iter().map(|row| text(row, "id")).filter(|id| id.starts_with("/subscriptions/")) {
        waiting.push(read_vault(id, token));
    }
    let mut vaults = stream::iter(waiting).buffer_unordered(CAMPAIGN_PROBE_CONCURRENCY);
    while let Some((vault, found, unread)) = vaults.next().await {
        read.endings.extend(found);
        read.unread_lists.extend(unread.iter().map(|list| (*list, vault.clone())));
    }
    drop(vaults);
    Ok(read)
}

static NEXT_READ: AtomicI64 = AtomicI64::new(0);

/// Reads the end dates of the chosen subscriptions, every 6 hours. They change slowly.
pub(crate) async fn read_when_due(
    subscriptions: &[String],
    groups: &BTreeMap<String, Vec<String>>,
    token: Option<&str>,
    now: i64,
) -> Vec<ExpiryRead> {
    let Some(token) = token.filter(|_| now >= NEXT_READ.load(Ordering::Relaxed)) else { return Vec::new() };
    let mut waiting = Vec::new();
    for id in subscriptions {
        let groups = groups.get(&id.to_ascii_lowercase()).map(Vec::as_slice).unwrap_or_default();
        waiting.push(read_subscription(id, groups, token));
    }
    let answers: Vec<Result<ExpiryRead, String>> = stream::iter(waiting).buffer_unordered(4).collect().await;
    let has_failed = answers.iter().any(Result::is_err);
    NEXT_READ.store(now + if has_failed { READ_AGAIN_AFTER_A_FAILURE } else { READ_EVERY }, Ordering::Relaxed);
    let mut reads = Vec::new();
    for answer in answers {
        match answer {
            Ok(read) => {
                if !read.unread_lists.is_empty() {
                    eprintln!("[observation-campaign] source=expiry {} lists of key vaults not read completely", read.unread_lists.len());
                }
                reads.push(read);
            }
            Err(reason) => eprintln!("[observation-campaign] source=expiry subscription not read: {reason}"),
        }
    }
    reads
}

/// Lets the next cycle read again, because what was read could not be stored.
pub(crate) fn read_again() {
    NEXT_READ.store(0, Ordering::Relaxed);
}

/// Raises and ends the alerts, and returns those that people get now.
pub(crate) async fn apply_expiry(
    client: &mut PgWireClient,
    reads: &[ExpiryRead],
    now: i64,
    now_iso: &str,
) -> Result<Vec<Sent>, String> {
    if reads.is_empty() {
        return Ok(Vec::new());
    }
    let (mut standing, mut old) = (Vec::new(), BTreeSet::new());
    for read in reads {
        let scope = scope_of(&read.subscription_id);
        for ending in &read.endings {
            let Some(stage) = stage(ending, now) else { continue };
            let item = standing_of(&scope, ending, stage, now_iso);
            if stage == Stage::Old {
                // An alert that nobody handled stays open, because the certificate was not renewed.
                old.insert(alert_id(&item.event, &item.part));
            } else {
                standing.push(item);
            }
        }
    }
    let over = |id: &str, evidence: &str| !old.contains(id) && is_over(reads, evidence);
    keep_standing_alerts(client, ALERT_SOURCE, &[ALERT_KIND], standing, over).await
}

#[cfg(test)]
#[path = "observation_campaign_expiry_tests.rs"]
mod tests;
