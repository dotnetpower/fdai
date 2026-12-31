// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sign-ins and directory changes from Microsoft Graph, for kinds that Log Analytics does not have.
//!
//! Every kind keeps its own read position, so each record is asked for once (plus an overlap for
//! records that show up late) and a failed read is made up for later. The filters leave out what no
//! rule looks at: ordinary token refreshes, and failed service principal sign-ins, whose addresses
//! must not become "known" either. Records are judged and forgotten; none is stored.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::entra_signin_detector::{
    parse_entra_signin_record_from_json, EntraSignInRecord,
};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    EntraRiskEventSample, IdentityRecordKind as Kind, IdentityRecordSource as Source, IdentitySourceStatus,
    SpSignInSample,
};
use fdai_http_runtime::serde_json::{json, Value};

use super::baselines::DAY_MS;
use super::collectors::{format_iso_utc, map_risk_event_rows, map_sp_signin_rows};
use super::lanes::{bounded, sanitize_error, LaneRun, ABSTAIN_CATCHING_UP, ABSTAIN_GAP_TOO_LONG, ABSTAIN_SOURCE_READ_PARTIAL, ROWS_SEEN};
use super::source_windows::{IngestionWindow, MAX_CATCH_UP_MS};
use super::telemetry_source::MandatoryTelemetrySource;
use super::MandatoryMonitoringObserverState;

const HOUR_MS: i64 = 60 * 60 * 1_000;
/// Graph shows most sign-ins within minutes, some later than half an hour.
const GRAPH_OVERLAP_MS: i64 = HOUR_MS;
/// A record is 3 to 5 KB, and one answer may have at most 4 MB.
const PAGE_SIZE: usize = 500;
const PAGES_PER_WINDOW: usize = 12;
/// Requests of one kind per cycle. Graph allows five every ten seconds for all of these reports.
const REQUESTS_PER_KIND: usize = 24;
const SLICE_MS: i64 = 6 * HOUR_MS;
/// How far back a sign-in from elsewhere can still make a trip impossible.
pub(crate) const TRAVEL_MEMORY_MS: i64 = 12 * HOUR_MS;
const TENANT: &str = "tenant";

pub(crate) const GRAPH_INTERACTIVE: &str = "graph_interactive";
const GRAPH_INTERACTIVE_V1: &str = "graph_interactive_v1";
pub(crate) const GRAPH_AUTOMATIC: &str = "graph_automatic";
pub(crate) const GRAPH_SERVICE_PRINCIPAL: &str = "graph_service_principal";
pub(crate) const GRAPH_MANAGED_IDENTITY: &str = "graph_managed_identity";
pub(crate) const GRAPH_DIRECTORY: &str = "graph_directory_changes";
const GRAPH_RISK: &str = "graph_risk_events";

struct GraphQuery {
    source: &'static str,
    path: &'static str,
    time_field: &'static str,
    filter: &'static str,
}

const INTERACTIVE: GraphQuery = GraphQuery {
    source: GRAPH_INTERACTIVE,
    path: "/beta/auditLogs/signIns",
    time_field: "createdDateTime",
    filter: " and signInEventTypes/any(t: t eq 'interactiveUser')",
};
const INTERACTIVE_V1: GraphQuery =
    GraphQuery { source: GRAPH_INTERACTIVE_V1, path: "/v1.0/auditLogs/signIns", time_field: "createdDateTime", filter: "" };
const AUTOMATIC: GraphQuery = GraphQuery {
    source: GRAPH_AUTOMATIC,
    path: "/beta/auditLogs/signIns",
    time_field: "createdDateTime",
    filter: " and signInEventTypes/any(t: t eq 'nonInteractiveUser') and (authenticationProtocol eq 'ropc' \
             or riskLevelDuringSignIn eq 'medium' or riskLevelDuringSignIn eq 'high' \
             or riskState eq 'atRisk' or riskState eq 'confirmedCompromised')",
};
const SERVICE_PRINCIPAL: GraphQuery = GraphQuery {
    source: GRAPH_SERVICE_PRINCIPAL,
    path: "/beta/auditLogs/signIns",
    time_field: "createdDateTime",
    filter: " and signInEventTypes/any(t: t eq 'servicePrincipal') and status/errorCode eq 0",
};
const MANAGED_IDENTITY: GraphQuery = GraphQuery {
    source: GRAPH_MANAGED_IDENTITY,
    path: "/beta/auditLogs/signIns",
    time_field: "createdDateTime",
    filter: " and signInEventTypes/any(t: t eq 'managedIdentity') and status/errorCode eq 0",
};
const DIRECTORY: GraphQuery = GraphQuery {
    source: GRAPH_DIRECTORY,
    path: "/v1.0/auditLogs/directoryAudits",
    time_field: "activityDateTime",
    filter: "",
};
const RISK: GraphQuery = GraphQuery {
    source: GRAPH_RISK,
    path: "/v1.0/identityProtection/riskDetections",
    time_field: "detectedDateTime",
    filter: "",
};

/// Whether an account is switched on, and since when its sign-ins count. One account, no other field.
pub(super) const USER_STATE: &str = "?$select=accountEnabled,signInSessionsValidFromDateTime";
pub(super) const APP_STATE: &str = "?$select=accountEnabled";

fn is_account_state(path: &str) -> bool {
    [("/v1.0/users/", USER_STATE), ("/v1.0/servicePrincipals/", APP_STATE)].iter().any(|(start, end)| {
        path.strip_prefix(start).and_then(|rest| rest.strip_suffix(end)).is_some_and(|id| {
            !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'@'))
        })
    })
}

/// Graph addresses this reader may use. Anything else is refused before a token is attached.
pub fn validate_graph_path(path_and_query: &str) -> Result<(), &'static str> {
    let allowed = [&INTERACTIVE, &INTERACTIVE_V1, &DIRECTORY, &RISK]
        .iter()
        .any(|q| path_and_query.strip_prefix(q.path).is_some_and(|rest| rest.starts_with('?')));
    let allowed = allowed || is_account_state(path_and_query);
    let odd = path_and_query.contains("..") || path_and_query.contains('#');
    if !allowed || odd || path_and_query.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("graph_path_not_allowed");
    }
    Ok(())
}

impl GraphQuery {
    fn first_page(&self, window: IngestionWindow, extra: &str) -> String {
        let field = self.time_field;
        let filter = format!(
            "{field} ge {} and {field} le {}{}{extra}",
            format_iso_utc(window.since_ms),
            format_iso_utc(window.until_ms),
            self.filter
        );
        let words: Vec<&str> = filter.split_whitespace().collect();
        format!("{}?$top={PAGE_SIZE}&$filter={}", self.path, words.join("%20"))
    }
}

/// The part of a `nextLink` behind the host. The host itself is never taken from an answer.
fn next_page(answer: &Value) -> Option<String> {
    let link = answer.get("@odata.nextLink")?.as_str()?;
    let at = link.find("/beta/").or_else(|| link.find("/v1.0/"))?;
    Some(link[at..].replace(' ', "%20"))
}

/// Interactive successes of the last hours, for trips between two reads.
#[derive(Default)]
pub(crate) struct RecentSignIns {
    /// Successes are known without a gap up to here.
    through_ms: i64,
    /// The latest per person, address, and hour.
    successes: BTreeMap<(String, String, i64), EntraSignInRecord>,
}

impl RecentSignIns {
    fn remember(&mut self, r: EntraSignInRecord) {
        let key = (r.user_principal_name.to_ascii_lowercase(), r.ip_address.clone(), r.timestamp_ms.div_euclid(HOUR_MS));
        match self.successes.get(&key) {
            Some(known) if known.timestamp_ms >= r.timestamp_ms => {}
            _ => {
                self.successes.insert(key, r);
            }
        }
    }
}

/// What Microsoft Graph added this cycle.
#[derive(Default)]
pub(crate) struct GraphIdentityRecords {
    pub signins: Vec<EntraSignInRecord>,
    pub risk_events: Vec<EntraRiskEventSample>,
    pub sp_signins: Vec<SpSignInSample>,
    /// In the shape of Log Analytics `AuditLogs` rows.
    pub directory_rows: Vec<Value>,
    pub status: IdentitySourceStatus,
}

fn text(value: &Value, pointer: &str) -> String {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn first_text(value: &Value, pointers: &[&str]) -> String {
    pointers.iter().map(|p| text(value, p)).find(|t| !t.is_empty()).unwrap_or_default()
}

fn directory_row(record: &Value) -> Value {
    json!({
        "TimeGenerated": text(record, "/activityDateTime"),
        "OperationName": text(record, "/activityDisplayName"),
        "Result": text(record, "/result"),
        "ResultReason": text(record, "/resultReason"),
        "Actor": first_text(record, &["/initiatedBy/user/userPrincipalName", "/initiatedBy/app/displayName", "/initiatedBy/app/servicePrincipalId"]),
        "ActorIp": text(record, "/initiatedBy/user/ipAddress"),
        "TargetId": text(record, "/targetResources/0/id"),
        "TargetName": text(record, "/targetResources/0/displayName"),
        "ActorId": first_text(record, &["/initiatedBy/user/id", "/initiatedBy/app/servicePrincipalId"]),
        "TargetAppId": record["additionalDetails"].as_array().into_iter().flatten().find(|d| d["key"] == "AppId").map(|d| text(d, "/value")).unwrap_or_default(),
        "Targets": record.get("targetResources").map(Value::to_string).unwrap_or_default(),
    })
}

fn risk_row(record: &Value) -> Value {
    json!({
        "TimeGenerated": first_text(record, &["/activityDateTime", "/detectedDateTime"]),
        "UserPrincipalName": text(record, "/userPrincipalName"),
        "IpAddress": text(record, "/ipAddress"),
        "RiskEventType": text(record, "/riskEventType"),
        "RiskLevel": text(record, "/riskLevel"),
        "RiskState": text(record, "/riskState"),
    })
}

/// One row per identity, address, and resource, as the Log Analytics query returns them.
fn sp_rows(records: &[Value], managed: bool) -> Vec<Value> {
    let mut latest: BTreeMap<[String; 4], String> = BTreeMap::new();
    for r in records {
        let key = ["/servicePrincipalId", "/ipAddress", "/resourceDisplayName", "/federatedCredentialId"].map(|p| text(r, p));
        let at = text(r, "/createdDateTime");
        let seen = latest.entry(key).or_default();
        if at > *seen {
            *seen = at;
        }
    }
    latest
        .into_iter()
        .map(|([id, ip, resource, federated], at)| {
            json!({"FederatedCredentialId": federated, "TimeGenerated": at, "ServicePrincipalId": id, "IPAddress": ip, "ResourceDisplayName": resource, "IsMi": managed})
        })
        .collect()
}

/// Drops the second copy of a sign-in that two queries or both sources returned.
pub(crate) fn dedupe_signins(records: Vec<EntraSignInRecord>) -> Vec<EntraSignInRecord> {
    let mut seen = BTreeSet::new();
    records.into_iter().filter(|r| r.event_id.is_empty() || seen.insert(r.event_id.clone())).collect()
}

impl MandatoryMonitoringObserverState {
    /// Reads every kind that is not in `in_log_analytics`.
    pub(crate) async fn read_identity_from_graph(
        &self,
        run: &mut LaneRun,
        src: &dyn MandatoryTelemetrySource,
        in_log_analytics: &BTreeSet<Kind>,
        now_ms: i64,
    ) -> GraphIdentityRecords {
        let mut out = GraphIdentityRecords::default();
        for kind in Kind::ALL {
            if in_log_analytics.contains(&kind) {
                out.status.set(kind, Source::LogAnalytics, None);
                continue;
            }
            let mut source = Source::GraphBeta;
            let read = match kind {
                Kind::Interactive => {
                    let beta = self.graph_signins(run, src, &INTERACTIVE, now_ms).await;
                    match beta {
                        Ok(records) => Ok(out.signins.extend(records)),
                        // beta keeps its own position, so what v1.0 cannot tell is judged later.
                        Err(first) => {
                            source = Source::GraphV1;
                            match self.graph_signins(run, src, &INTERACTIVE_V1, now_ms).await {
                                Ok(records) => {
                                    run.incomplete.insert(String::from(GRAPH_INTERACTIVE), ABSTAIN_SOURCE_READ_PARTIAL);
                                    run.errors.remove(GRAPH_INTERACTIVE);
                                    Ok(out.signins.extend(records))
                                }
                                Err(_) => Err(first),
                            }
                        }
                    }
                }
                Kind::Automatic => self.graph_new(run, src, &AUTOMATIC, now_ms).await.map(|rows| {
                    out.signins.extend(rows.iter().map(|r| {
                        // A refresh reports a single factor even when the session began with MFA.
                        EntraSignInRecord { authentication_requirement: String::new(), ..parse_entra_signin_record_from_json(r, now_ms) }
                    }));
                }),
                Kind::ServicePrincipal => self.graph_new(run, src, &SERVICE_PRINCIPAL, now_ms).await.map(|rows| {
                    out.sp_signins.extend(map_sp_signin_rows(&sp_rows(&rows, false), now_ms));
                }),
                Kind::ManagedIdentity => self.graph_new(run, src, &MANAGED_IDENTITY, now_ms).await.map(|rows| {
                    out.sp_signins.extend(map_sp_signin_rows(&sp_rows(&rows, true), now_ms));
                }),
                Kind::DirectoryChange => {
                    source = Source::GraphV1;
                    self.graph_new(run, src, &DIRECTORY, now_ms).await.map(|rows| {
                        out.directory_rows = rows.iter().map(directory_row).collect();
                    })
                }
                Kind::RiskEvent => {
                    source = Source::GraphV1;
                    self.graph_new(run, src, &RISK, now_ms).await.map(|rows| {
                        let rows: Vec<Value> = rows.iter().map(risk_row).collect();
                        out.risk_events = map_risk_event_rows(&rows, now_ms);
                    })
                }
            };
            match read {
                Ok(()) => out.status.set(kind, source, None),
                Err(e) => {
                    // An export that only had nothing to report for a day is still connected.
                    let quiet = self.source_positions.read().await.read_through(ROWS_SEEN, kind.table()).is_some();
                    out.status.set(kind, if quiet { Source::LogAnalytics } else { Source::None }, Some(e));
                }
            }
        }
        out
    }

    /// Interactive sign-ins, plus the earlier successes of the same people.
    async fn graph_signins(
        &self,
        run: &mut LaneRun,
        src: &dyn MandatoryTelemetrySource,
        query: &GraphQuery,
        now_ms: i64,
    ) -> Result<Vec<EntraSignInRecord>, String> {
        let plan = self.source_positions.read().await.plan(query.source, TENANT, now_ms, GRAPH_OVERLAP_MS);
        let since = plan.since_ms;
        let rows = self.graph_new(run, src, query, now_ms).await?;
        let mut fresh: Vec<EntraSignInRecord> =
            rows.iter().map(|r| parse_entra_signin_record_from_json(r, now_ms)).collect();
        let people: BTreeSet<String> = fresh
            .iter()
            .filter(|r| r.error_code == Some(0))
            .map(|r| r.user_principal_name.to_ascii_lowercase())
            .collect();
        let mut recent = self.recent_signins.lock().await;
        // Where people were before a part that is read late belongs to their journey as well.
        let read_late = run.covers.iter().filter(|(source, _, _, to)| source == query.source && *to <= plan.from_ms);
        let before: Vec<i64> = read_late.map(|(_, _, from, _)| (*from).max(now_ms - MAX_CATCH_UP_MS) - GRAPH_OVERLAP_MS).collect();
        let mut before_past = Vec::new();
        for until_ms in before.into_iter().filter(|_| !people.is_empty()) {
            let window = IngestionWindow { since_ms: until_ms - TRAVEL_MEMORY_MS, until_ms };
            match graph_pages(run, src, query, window, " and status/errorCode eq 0", &mut 0).await {
                Ok(Some(rows)) => before_past.extend(rows.iter().map(|r| parse_entra_signin_record_from_json(r, now_ms))),
                _ => {
                    run.incomplete.insert(String::from(query.source), ABSTAIN_SOURCE_READ_PARTIAL);
                }
            }
        }
        if !people.is_empty() && recent.through_ms < since {
            let window = IngestionWindow { since_ms: since - TRAVEL_MEMORY_MS, until_ms: since };
            let mut requests = 0;
            match graph_pages(run, src, query, window, " and status/errorCode eq 0", &mut requests).await {
                Ok(Some(rows)) => {
                    for r in rows.iter().map(|r| parse_entra_signin_record_from_json(r, now_ms)) {
                        recent.remember(r);
                    }
                }
                _ => {
                    run.incomplete.insert(String::from(query.source), ABSTAIN_SOURCE_READ_PARTIAL);
                }
            }
        }
        let new: BTreeSet<String> = fresh.iter().map(|r| r.event_id.clone()).collect();
        let earlier: Vec<EntraSignInRecord> = recent
            .successes
            .values()
            .chain(&before_past)
            .filter(|r| !new.contains(&r.event_id) && people.contains(&r.user_principal_name.to_ascii_lowercase()))
            .map(|r| EntraSignInRecord { context_only: true, ..r.clone() })
            .collect();
        if !people.is_empty() || recent.through_ms >= since {
            for r in fresh.iter().filter(|r| r.error_code == Some(0)) {
                recent.remember(r.clone());
            }
            if run.gap_of(query.source).is_none() {
                recent.through_ms = now_ms;
            }
        }
        recent.successes.retain(|_, r| r.timestamp_ms > now_ms - TRAVEL_MEMORY_MS - GRAPH_OVERLAP_MS);
        fresh.extend(earlier);
        Ok(fresh)
    }

    /// What is new since the last complete read. A kind that never worked is not connected, which is
    /// no failed read; one that worked within a day and fails now is.
    async fn graph_new(
        &self,
        run: &mut LaneRun,
        src: &dyn MandatoryTelemetrySource,
        query: &GraphQuery,
        now_ms: i64,
    ) -> Result<Vec<Value>, String> {
        let source = String::from(query.source);
        let (plan, worked) = {
            let positions = self.source_positions.read().await;
            let worked = positions.newest(query.source, TENANT).is_some_and(|at| now_ms - at <= DAY_MS);
            (positions.plan(query.source, TENANT, now_ms, GRAPH_OVERLAP_MS), worked)
        };
        // The newest part comes first, then what is missing before it, oldest first.
        let newest = (IngestionWindow::open_ended(plan.since_ms, now_ms), plan.from_ms, now_ms);
        let past = plan.unread.iter().map(|part| {
            let window = IngestionWindow { since_ms: part.since_ms - GRAPH_OVERLAP_MS, until_ms: (part.until_ms + GRAPH_OVERLAP_MS).min(now_ms) };
            (window, part.from_ms, part.until_ms)
        });
        let mut windows = Vec::new();
        for (whole, from_ms, end_ms) in std::iter::once(newest).chain(past) {
            let mut at = whole.since_ms;
            while at < whole.until_ms {
                let until_ms = if whole.until_ms - at <= SLICE_MS + HOUR_MS { whole.until_ms } else { at + SLICE_MS };
                windows.push((IngestionWindow { since_ms: at, until_ms }, from_ms, end_ms));
                at = until_ms;
            }
        }
        windows.reverse();
        let mut rows = Vec::new();
        let mut covers: Vec<(i64, i64)> = Vec::new();
        let mut requests = 0;
        while let Some((window, from_ms, end_ms)) = windows.pop() {
            match graph_pages(run, src, query, window, "", &mut requests).await {
                Ok(Some(found)) => {
                    rows.extend(found);
                    covers.push((from_ms, window.until_ms.min(end_ms)));
                    if requests >= REQUESTS_PER_KIND && !windows.is_empty() {
                        run.incomplete.insert(source.clone(), ABSTAIN_CATCHING_UP);
                        break;
                    }
                }
                // Too many records for one window.
                Ok(None) => match window.halves() {
                    Some((older, newer)) if requests < REQUESTS_PER_KIND => {
                        windows.push((newer, from_ms, end_ms));
                        windows.push((older, from_ms, end_ms));
                    }
                    Some(_) => {
                        run.incomplete.insert(source.clone(), ABSTAIN_CATCHING_UP);
                        break;
                    }
                    None => {
                        run.truncated.insert(source.clone());
                        covers.push((from_ms, window.until_ms.min(end_ms)));
                    }
                },
                Err(e) if covers.is_empty() => {
                    let e = sanitize_error(&e);
                    if worked {
                        run.errors.insert(source, e.clone());
                    }
                    return Err(e);
                }
                Err(e) => {
                    run.errors.insert(source.clone(), sanitize_error(&e));
                    break;
                }
            }
        }
        let mut ids = self.account_ids.write().await;
        for r in &rows {
            ids.learn(&text(r, "/userPrincipalName"), &text(r, "/userId"));
            ids.learn(&text(r, "/initiatedBy/user/userPrincipalName"), &text(r, "/initiatedBy/user/id"));
        }
        drop(ids);
        if plan.gap_too_long {
            run.incomplete.insert(source.clone(), ABSTAIN_GAP_TOO_LONG);
        }
        run.covers.extend(covers.into_iter().map(|(from, to)| (source.clone(), String::from(TENANT), from, to)));
        run.ok.insert(source);
        let mut seen = BTreeSet::new();
        rows.retain(|r| {
            let id = text(r, "/id");
            id.is_empty() || seen.insert(id)
        });
        Ok(rows)
    }
}

/// All pages of one window, or `None` when there are more records than one window may have.
async fn graph_pages(
    run: &LaneRun,
    src: &dyn MandatoryTelemetrySource,
    query: &GraphQuery,
    window: IngestionWindow,
    extra: &str,
    requests: &mut usize,
) -> Result<Option<Vec<Value>>, String> {
    let mut rows = Vec::new();
    let mut page = Some(query.first_page(window, extra));
    for _ in 0..PAGES_PER_WINDOW {
        let Some(path) = page.take() else { break };
        let budget = run.remaining().ok_or_else(|| String::from("lane_deadline_exceeded"))?;
        *requests += 1;
        let answer = bounded(budget, src.graph_get(&path)).await?;
        let found = answer.get("value").and_then(Value::as_array).ok_or_else(|| String::from("graph_answer_not_readable"))?;
        rows.extend(found.iter().cloned());
        page = next_page(&answer);
        if answer.get("@odata.nextLink").is_some() && page.is_none() {
            return Err(String::from("graph_answer_not_readable"));
        }
    }
    Ok(page.is_none().then_some(rows))
}

#[cfg(test)]
#[path = "identity_logs_tests.rs"]
mod tests;
