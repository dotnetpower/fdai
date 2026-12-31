// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a report asks of an investigation: the cases with the state of accounts and keys, the records
//! of one case read again from Azure, and what people entered.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use fdai_domain_core::subscription_security_shield::breach_investigation::coverage::source_coverage;
use fdai_domain_core::subscription_security_shield::breach_investigation::facts::{fact_from_activity, ActorKind, Fact, DAY_MS, KEEP_MS};
use fdai_domain_core::subscription_security_shield::breach_investigation::present::key_states;
use fdai_domain_core::subscription_security_shield::breach_investigation::{
    AccountState, ActivityRecord, Case, CaseRecords, Collection, DayCount, InvestigationReport, Reported, StepNote, Verdict, RECORDS_SCHEMA,
};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::IdentityRecordKind;
use fdai_http_runtime::axum::extract::Query;
use fdai_http_runtime::axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde::Deserialize;
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{is_scheduled_report, AuthError, OperatorAuthenticator, OperatorRole, VerifiedOperatorIdentity};
use futures_util::stream::{self, StreamExt as _};
use tokio::time::Instant;

use super::super::activity_log_direct::{encode, read_activity_log_part, text, DirectReadState, DirectReadTarget, LogScope, MANAGEMENT_GROUPS, SOURCE_ACTIVITY_LOG_DIRECT};
use super::super::collectors::{format_iso_utc, map_activity_rows_to_arm_events, LA_APP_SERVICE_AUDIT_10M_KQL, LA_KEYVAULT_15M_KQL};
use super::super::collectors::{LA_AUDIT_15M_KQL, LA_SIGNIN_15M_KQL};
use super::super::identity_logs::{APP_STATE, USER_STATE};
use super::super::lanes::{bounded, LaneRun, ARM_CONCURRENCY};
use super::super::telemetry_source::MandatoryTelemetrySource;
use super::super::{current_unix_ms, MandatoryMonitoringObserverState};
use super::{is_ai, is_guid, is_storage, key_use_fact, may_read_roles, HOUR_MS, LA_KEY_USE_KQL, ROLES_NOT_READABLE};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

const MAX_RECORDS: usize = 2_000;
const RECORDS_BUDGET: Duration = Duration::from_secs(50);
const PER_CALL: Duration = Duration::from_secs(20);
/// Accounts looked at per cycle, and in a report.
const MAX_ACCOUNTS: usize = 10;
const MAX_NOTES: usize = 5_000;
const MAX_OWNER: usize = 200;
const READERS: [OperatorRole; 4] = [OperatorRole::Reader, OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner];
const WRITERS: [OperatorRole; 3] = [OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner];

/// Codes of why a read is not whole. The answers of Azure can hold names, so they are not passed on.
pub(super) fn why_not(error: &str) -> &'static str {
    let e = error.to_ascii_lowercase();
    if ["401", "403", "forbidden", "authorizationfailed"].iter().any(|c| e.contains(c)) {
        "read_refused"
    } else if e.contains("timeout") || e.contains("deadline") {
        "out_of_time"
    } else {
        "read_failed"
    }
}

/// The REST call that reads a log, without the host.
pub(super) fn activity_log_query(scope: &LogScope, group: Option<&str>) -> String {
    let (start, version) = match scope {
        LogScope::Subscription(t) => (format!("/subscriptions/{}", t.subscription_id), "2015-04-01"),
        LogScope::Above(path) => (path.clone(), if path.is_empty() { "2015-04-01" } else { "2017-03-01-preview" }),
    };
    let group = group.map(|g| format!(" and resourceGroupName eq '{g}'")).unwrap_or_default();
    format!("GET {start}/providers/Microsoft.Insights/eventtypes/management/values?api-version={version}&$filter=eventTimestamp ge '<from>' and eventTimestamp le '<to>'{group}")
}

fn is_grave(c: &Case) -> bool {
    matches!(c.verdict, Verdict::ConfirmedBreach | Verdict::Suspected)
}

/// Joins times that lie close to each other, so that a few reads cover them all.
fn joined(mut spans: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    spans.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (from, to) in spans {
        match out.last_mut() {
            Some(last) if from <= last.1 + HOUR_MS => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// Log that holds the acts on a resource, and its resource group.
fn log_of(f: &Fact) -> (LogScope, Option<String>) {
    let group = f.resource.split_once("/resourcegroups/").and_then(|(_, rest)| rest.split('/').next()).filter(|g| !g.is_empty()).map(String::from);
    if !f.subscription.is_empty() {
        let groups = group.clone().map(|g| vec![g]);
        return (LogScope::Subscription(DirectReadTarget { subscription_id: f.subscription.clone(), resource_groups: groups }), group);
    }
    let above = f.resource.strip_prefix(&MANAGEMENT_GROUPS.to_ascii_lowercase()).and_then(|rest| rest.split('/').next()).filter(|g| !g.is_empty());
    (LogScope::Above(above.map(|g| format!("{MANAGEMENT_GROUPS}{g}")).unwrap_or_default()), None)
}

/// One read that the records of a case need.
struct Wanted {
    scope: LogScope,
    group: Option<String>,
    spans: Vec<(i64, i64)>,
}

fn record_of(f: &Fact, evidence_id: String) -> ActivityRecord {
    ActivityRecord {
        evidence_id,
        at_ms: f.last_ms,
        source: f.source.clone(),
        subscription_id: f.subscription.clone(),
        actor_id: f.actor.id.clone(),
        actor_name: f.actor.name.clone(),
        operation: f.operation.clone(),
        resource_id: f.resource.clone(),
        outcome: f.outcome,
        address: f.ip.clone(),
        count: f.count,
    }
}

impl MandatoryMonitoringObserverState {
    /// Everything that a report or a screen reads.
    pub(crate) async fn investigation_report(&self) -> InvestigationReport {
        let now_ms = current_unix_ms();
        let direct = self.current_direct_read().await;
        let positions = self.source_positions.read().await.clone();
        let is_behind = |sub: &str| positions.newest(SOURCE_ACTIVITY_LOG_DIRECT, sub) != positions.read_through(SOURCE_ACTIVITY_LOG_DIRECT, sub);
        let workspaces = self.effective_workspace_ids().await;
        let inv = self.investigation.lock().await;
        let started = if inv.kept.started_ms == 0 { now_ms } else { inv.kept.started_ms };
        // Every log has to reach that far back, so the latest start counts.
        let looked_back = inv.kept.looked_back.values().copied().max().unwrap_or(started);
        let incomplete = inv.shortened || inv.kept.store.dropped || inv.judged_ms == 0;
        let mut cases = inv.cases.clone();
        for c in &mut cases {
            c.last_report = inv.kept.reported.get(&c.id).copied();
            for s in &mut c.remediation.steps {
                if let Some(note) = inv.kept.notes.get(&format!("{}|{}", c.id, s.code)) {
                    s.entered = note.clone();
                }
            }
        }
        let mut coverage = source_coverage(&inv.coverage);
        for source in &mut coverage {
            source.collections = match source.source.as_str() {
                "activity_log" => direct.iter().flat_map(|d| d.subscriptions.iter().map(|(sub, state)| Collection {
                    scope: sub.clone(),
                    query: activity_log_query(&LogScope::Subscription(DirectReadTarget { subscription_id: sub.clone(), resource_groups: None }), None),
                    from_ms: inv.kept.looked_back.get(&sub.to_ascii_lowercase()).copied().unwrap_or(started),
                    to_ms: d.read_at_ms,
                    rows: None,
                    // The workspace brings what a read of chosen resource groups leaves out.
                    complete: !is_behind(sub) && matches!(state, DirectReadState::Complete | DirectReadState::Routed),
                    why_not: String::from(match state {
                        _ if is_behind(sub) => "out_of_time",
                        DirectReadState::Complete | DirectReadState::Routed => "",
                        DirectReadState::Scoped => "only_some_resource_groups",
                        DirectReadState::Truncated => "answer_was_cut",
                        DirectReadState::Failed(e) => why_not(e),
                    }),
                })).collect(),
                code => match inv.collections.get(code) {
                    Some(reads) => reads.clone(),
                    None => {
                        let tables: Option<(&str, &str)> = match code {
                            "entra_sign_ins" => Some((IdentityRecordKind::Interactive.table(), LA_SIGNIN_15M_KQL)),
                            "entra_changes" => Some((IdentityRecordKind::DirectoryChange.table(), LA_AUDIT_15M_KQL)),
                            "key_vault" => Some(("la_keyvault_15m", LA_KEYVAULT_15M_KQL)),
                            "publishing" => Some(("la_app_service_audit_10m", LA_APP_SERVICE_AUDIT_10M_KQL)),
                            _ => None,
                        };
                        tables.into_iter().map(|(name, kql)| {
                            let seen = positions.read_through(super::ROWS_SEEN, name);
                            Collection {
                                scope: String::new(), query: kql.to_string(), from_ms: started, to_ms: seen.unwrap_or(started), rows: None,
                                complete: source.state == super::CoverageState::Observed,
                                why_not: String::from(match source.state {
                                    super::CoverageState::Observed => "",
                                    _ if workspaces.is_empty() && seen.is_none() => "no_workspace",
                                    super::CoverageState::Partial => "answer_was_cut",
                                    _ => "no_record_ever_arrived",
                                }),
                            }
                        }).collect()
                    }
                },
            };
        }
        let keys = key_states(&cases, &inv.kept.store, &inv.request_logs(now_ms));
        let mut accounts: BTreeMap<String, AccountState> = BTreeMap::new();
        for c in cases.iter().filter(|c| is_grave(c) && c.actor.is_known()) {
            accounts.entry(c.actor.id.clone()).or_insert_with(|| inv.kept.accounts.get(&c.actor.id).cloned().unwrap_or_else(|| AccountState {
                id: c.actor.id.clone(), name: c.actor.name.clone(), kind: c.actor.kind, not_known_because: vec![String::from("not_checked_yet")], ..AccountState::default()
            }));
        }
        let mut report = InvestigationReport::new(inv.judged_ms, looked_back.max(now_ms - KEEP_MS), incomplete, cases, coverage)
            .with_states(accounts.into_values().collect(), keys);
        report.tenant_id.clone_from(&inv.kept.tenant);
        report.subscriptions = inv.kept.subscriptions.iter().map(|(id, (name, _))| (id.clone(), name.clone())).collect();
        report
    }

    // ---------------------------------------------------------------------------------------------
    // Looked up with every baseline cycle
    // ---------------------------------------------------------------------------------------------

    /// Whether the accounts of grave cases are switched off, and which roles they still have.
    pub(super) async fn look_at_accounts(&self, src: &dyn MandatoryTelemetrySource, run: &LaneRun, now_ms: i64) {
        let wanted: Vec<AccountState> = {
            let inv = self.investigation.lock().await;
            let last = |id: &str| inv.kept.accounts.get(id).and_then(|a| a.checked_at_ms).unwrap_or(0);
            let mut all: BTreeMap<&str, &Case> = BTreeMap::new();
            for c in inv.cases.iter().filter(|c| is_grave(c) && c.actor.is_known() && c.actor.kind != ActorKind::AzureService) {
                all.entry(&c.actor.id).or_insert(c);
            }
            let mut due: Vec<&Case> = all.into_values().filter(|c| now_ms - last(&c.actor.id) >= HOUR_MS).collect();
            due.sort_by_key(|c| last(&c.actor.id));
            due.into_iter().take(MAX_ACCOUNTS)
                .map(|c| AccountState { id: c.actor.id.clone(), name: c.actor.name.clone(), kind: c.actor.kind, ..AccountState::default() })
                .collect()
        };
        if wanted.is_empty() {
            return;
        }
        let scopes: Vec<String> = self.monitored_scopes(current_unix_ms()).await.into_iter().map(|t| t.subscription_id).collect();
        for mut a in wanted {
            if run.remaining().is_none() {
                return;
            }
            let mut unknown: BTreeSet<&'static str> = BTreeSet::new();
            let is_person = a.kind == ActorKind::User;
            let path = if is_person { format!("/v1.0/users/{}{USER_STATE}", a.id) } else { format!("/v1.0/servicePrincipals/{}{APP_STATE}", a.id) };
            match bounded(run.per_call, src.graph_get(&path)).await {
                Ok(found) => {
                    a.enabled = found.get("accountEnabled").and_then(Value::as_bool);
                    a.sessions_revoked_at_ms = parse_iso8601_utc_ms(&text(&found, "/signInSessionsValidFromDateTime"));
                }
                Err(e) => {
                    unknown.insert(match why_not(&e) {
                        _ if e.contains("404") => "account_not_found",
                        _ if e == "graph_disabled" => "directory_reads_switched_off",
                        "read_refused" => "directory_read_refused",
                        _ => "directory_not_read_now",
                    });
                }
            }
            if !is_person {
                unknown.insert("sessions_not_applicable");
            }
            a.roles_left = match roles_left(src, run, &a.id, &scopes).await {
                Ok((roles, all_read)) => {
                    if !all_read {
                        unknown.insert("roles_of_some_subscriptions_only");
                    }
                    Some(roles)
                }
                Err(why) => {
                    unknown.insert(why);
                    None
                }
            };
            a.not_known_because = unknown.into_iter().map(String::from).collect();
            a.checked_at_ms = Some(now_ms);
            let mut inv = self.investigation.lock().await;
            inv.kept.accounts.insert(a.id.clone(), a);
            inv.kept.accounts.retain(|_, a| a.checked_at_ms.is_some_and(|at| now_ms - at <= KEEP_MS));
            inv.unsaved = true;
        }
    }

    /// Names of the subscriptions, and the tenant that they belong to. Once a day.
    pub(super) async fn name_subscriptions(&self, src: &dyn MandatoryTelemetrySource, run: &LaneRun, now_ms: i64) {
        let scopes: BTreeSet<String> = self.monitored_scopes(current_unix_ms()).await.into_iter().map(|t| t.subscription_id.trim().to_ascii_lowercase()).collect();
        let due: Vec<String> = {
            let inv = self.investigation.lock().await;
            scopes.iter().filter(|s| inv.kept.subscriptions.get(*s).is_none_or(|(_, at)| now_ms - at >= DAY_MS)).cloned().collect()
        };
        if due.is_empty() || run.remaining().is_none() {
            return;
        }
        let answers: Vec<(String, Result<Value, String>)> = stream::iter(due)
            .map(|s| async move {
                let answer = bounded(run.per_call, src.arm_get(&format!("/subscriptions/{s}?api-version=2021-01-01"))).await;
                (s, answer)
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .collect()
            .await;
        let mut inv = self.investigation.lock().await;
        for (sub, answer) in answers {
            let Ok(found) = answer else { continue };
            let tenant = text(&found, "/tenantId").to_ascii_lowercase();
            if !tenant.is_empty() {
                inv.kept.tenant = tenant;
            }
            inv.kept.subscriptions.insert(sub, (text(&found, "/displayName"), now_ms));
            inv.unsaved = true;
        }
        inv.kept.subscriptions.retain(|s, _| scopes.contains(s));
    }

    // ---------------------------------------------------------------------------------------------
    // Records of one case
    // ---------------------------------------------------------------------------------------------

    /// Reads the records behind a case again. Nothing of the answer is stored.
    pub(crate) async fn read_case_records(&self, src: &dyn MandatoryTelemetrySource, case_id: &str) -> Option<CaseRecords> {
        let now_ms = current_unix_ms();
        let deadline = Instant::now() + RECORDS_BUDGET;
        // The facts say on which days to look; that is far less than the time between the first and last.
        let (evidence, facts, store, tenant_id) = {
            let inv = self.investigation.lock().await;
            let case = inv.cases.iter().find(|c| c.id == case_id)?;
            let ids: BTreeSet<String> = case.evidence.iter().map(|e| e.id.clone()).collect();
            let facts: Vec<Fact> = inv.kept.store.facts().filter(|f| ids.contains(&f.evidence_id())).cloned().collect();
            (case.evidence.clone(), facts, inv.kept.store.clone(), inv.kept.tenant.clone())
        };
        let ids: BTreeSet<&str> = evidence.iter().map(|e| e.id.as_str()).collect();
        let mut answer = CaseRecords {
            schema: RECORDS_SCHEMA.to_string(), case_id: case_id.to_string(), read_at_ms: now_ms, tenant_id, records: Vec::new(), per_day: Vec::new(),
            collections: Vec::new(), complete: false, not_read_again: Vec::new(),
        };
        let can_read = |source: &str| matches!(source, "activity_log" | "ai_requests" | "storage_requests");
        answer.not_read_again = evidence.iter().filter(|e| !can_read(&e.source)).map(|e| e.id.clone()).collect();

        let mut wanted: Vec<Wanted> = Vec::new();
        for f in facts.iter().filter(|f| f.source == "activity_log") {
            let (scope, group) = log_of(f);
            // An act counts for a few minutes around its record.
            let span = (f.first_ms - 60_000, f.last_ms + 60_000);
            match wanted.iter_mut().find(|w| w.scope == scope) {
                Some(w) => w.spans.push(span),
                None => wanted.push(Wanted { scope, group, spans: vec![span] }),
            }
        }
        let reads: Vec<(LogScope, Option<String>, i64, i64)> = wanted
            .into_iter()
            .flat_map(|w| joined(w.spans).into_iter().map(move |(from, to)| (w.scope.clone(), w.group.clone(), from, to)).collect::<Vec<_>>())
            .collect();
        let activity: Vec<_> = stream::iter(reads)
            .map(|(scope, group, from, to)| async move {
                let found = if Instant::now() >= deadline { Err(String::from("deadline")) } else { read_activity_log_part(src, &scope, (from, to), PER_CALL, deadline).await };
                (scope, group, from, to, found)
            })
            .buffered(ARM_CONCURRENCY)
            .collect()
            .await;
        let mut found: Vec<ActivityRecord> = Vec::new();
        for (scope, group, from, to, rows) in activity {
            answer.collections.push(Collection {
                scope: scope.key(),
                query: activity_log_query(&scope, group.as_deref()),
                from_ms: from,
                to_ms: to,
                rows: rows.as_ref().ok().map(|r| r.len() as u64),
                complete: rows.is_ok(),
                why_not: rows.as_ref().err().map_or("", |e| why_not(e)).to_string(),
            });
            for ev in map_activity_rows_to_arm_events(&rows.unwrap_or_default(), now_ms) {
                let Some(mut fact) = fact_from_activity(&ev) else { continue };
                fact.actor.id = store.identity(&fact.actor.id);
                let id = fact.evidence_id();
                if ids.contains(id.as_str()) {
                    found.push(record_of(&fact, id));
                }
            }
        }
        self.read_requests_again(src, &facts, &ids, deadline, now_ms, &mut answer, &mut found).await;

        let mut days: BTreeMap<(String, i64), u32> = BTreeMap::new();
        for r in &found {
            let n = days.entry((r.evidence_id.clone(), r.at_ms.div_euclid(DAY_MS) * DAY_MS)).or_default();
            *n = n.saturating_add(r.count);
        }
        answer.per_day = days.into_iter().map(|((evidence_id, day_ms), count)| DayCount { evidence_id, day_ms, count }).collect();
        found.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then_with(|| a.evidence_id.cmp(&b.evidence_id)));
        // Every evidence has to show up again. Azure deletes its log after 90 days, for example.
        let shown: BTreeSet<&str> = found.iter().map(|r| r.evidence_id.as_str()).collect();
        let is_whole = evidence.iter().all(|e| shown.contains(e.id.as_str()));
        answer.complete = is_whole && found.len() <= MAX_RECORDS && answer.collections.iter().all(|c| c.complete);
        found.truncate(MAX_RECORDS);
        answer.records = found;
        Some(answer)
    }

    /// Requests to the resources whose keys were read, summed up by day and address.
    #[allow(clippy::too_many_arguments)]
    async fn read_requests_again(
        &self,
        src: &dyn MandatoryTelemetrySource,
        facts: &[Fact],
        ids: &BTreeSet<&str>,
        deadline: Instant,
        now_ms: i64,
        answer: &mut CaseRecords,
        found: &mut Vec<ActivityRecord>,
    ) {
        let uses: Vec<&Fact> = facts.iter().filter(|f| is_ai(&f.resource) || is_storage(&f.resource)).filter(|f| f.source.ends_with("_requests")).collect();
        let resources: BTreeSet<&str> = uses.iter().map(|f| f.resource.as_str()).filter(|r| !r.contains(['\'', '\\'])).collect();
        let (Some(from), Some(to)) = (uses.iter().map(|f| f.first_ms).min(), uses.iter().map(|f| f.last_ms).max()) else { return };
        let from = from.div_euclid(DAY_MS) * DAY_MS;
        let kql = LA_KEY_USE_KQL
            .replace("__IDS__", &serde_json::to_string(&resources).unwrap_or_else(|_| String::from("[]")))
            .replace("__START__", &format!("datetime({})", format_iso_utc(from)));
        let timespan = format!("{}/{}", format_iso_utc(from), format_iso_utc((to + 60_000).min(now_ms)));
        let workspaces = self.effective_workspace_ids().await;
        let left = deadline.saturating_duration_since(Instant::now());
        let rows = if workspaces.is_empty() {
            Err("no_workspace")
        } else {
            match tokio::time::timeout(left, src.query_log_analytics_multi(&workspaces, &kql, &timespan)).await {
                Err(_) => Err("out_of_time"),
                Ok(Err(e)) => Err(why_not(&e)),
                Ok(Ok(m)) if m.ok_workspaces.is_empty() => Err("read_failed"),
                Ok(Ok(m)) => Ok((m.failed_workspaces.is_empty() && m.max_request_rows < 5_000, m.rows)),
            }
        };
        answer.collections.push(Collection {
            scope: String::new(), query: kql, from_ms: from, to_ms: to, rows: rows.as_ref().ok().map(|(_, r)| r.len() as u64),
            complete: rows.as_ref().is_ok_and(|(whole, _)| *whole),
            why_not: String::from(match &rows { Ok((true, _)) => "", Ok(_) => "answer_was_cut", Err(e) => e }),
        });
        for fact in rows.map(|(_, r)| r).unwrap_or_default().iter().filter_map(|r| key_use_fact(r, now_ms)) {
            let id = fact.evidence_id();
            if ids.contains(id.as_str()) {
                found.push(record_of(&fact, id));
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // What people entered
    // ---------------------------------------------------------------------------------------------

    /// Saves who does a step until when, and whether somebody said that it is done. It never changes
    /// what FDAI found out itself.
    pub(super) async fn enter_step(&self, entry: &StepEntry, by: &str) -> Result<StepNote, StatusCode> {
        let now_ms = current_unix_ms();
        let owner = entry.owner.trim();
        if owner.chars().count() > MAX_OWNER || owner.chars().any(char::is_control) || entry.due_ms.is_some_and(|d| d <= 0) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut guard = self.investigation.lock().await;
        let inv = &mut *guard;
        if !inv.cases.iter().any(|c| c.id == entry.case_id && c.remediation.steps.iter().any(|s| s.code == entry.step)) {
            return Err(StatusCode::NOT_FOUND);
        }
        let key = format!("{}|{}", entry.case_id, entry.step);
        let before = inv.kept.notes.get(&key).cloned();
        // The first report counts; saving the owner again must not move it.
        let reported = entry.reported_done.then(|| {
            before.as_ref().and_then(|b| Some((b.reported_done_at_ms?, b.reported_by.clone()))).unwrap_or((now_ms, by.to_string()))
        });
        let note = StepNote {
            owner: owner.to_string(),
            due_ms: entry.due_ms,
            reported_done_at_ms: reported.as_ref().map(|(at, _)| *at),
            reported_by: reported.map(|(_, by)| by).unwrap_or_default(),
        };
        if before.is_none() && inv.kept.notes.len() >= MAX_NOTES {
            let known: BTreeSet<&str> = inv.cases.iter().map(|c| c.id.as_str()).collect();
            inv.kept.notes.retain(|k, _| k.split('|').next().is_some_and(|id| known.contains(id)));
        }
        if note.is_empty() {
            inv.kept.notes.remove(&key);
        } else {
            inv.kept.notes.insert(key.clone(), note.clone());
        }
        if self.save_investigation(inv, now_ms).await {
            return Ok(note);
        }
        // What was not saved must not look saved.
        match before {
            Some(old) => inv.kept.notes.insert(key, old),
            None => inv.kept.notes.remove(&key),
        };
        Err(StatusCode::SERVICE_UNAVAILABLE)
    }

    /// Notes how the cases stood when people received a report.
    pub(super) async fn note_report(&self, case_ids: &[String]) -> Result<usize, StatusCode> {
        let now_ms = current_unix_ms();
        let mut guard = self.investigation.lock().await;
        let inv = &mut *guard;
        let before = inv.kept.reported.clone();
        let mut noted = 0;
        for c in inv.cases.iter().filter(|c| if case_ids.is_empty() { c.verdict != Verdict::PresumedNormal } else { case_ids.contains(&c.id) }) {
            inv.kept.reported.insert(c.id.clone(), Reported { at_ms: now_ms, verdict: c.verdict, priority: c.priority });
            noted += 1;
        }
        inv.kept.reported.retain(|_, r| now_ms - r.at_ms <= 4 * KEEP_MS);
        if self.save_investigation(inv, now_ms).await {
            return Ok(noted);
        }
        inv.kept.reported = before;
        Err(StatusCode::SERVICE_UNAVAILABLE)
    }
}

/// Role assignments of an identity in the monitored subscriptions, and whether all of them answered.
/// When none did, the code of what to do about it: a missing right has to be given, another fault passes.
async fn roles_left(src: &dyn MandatoryTelemetrySource, run: &LaneRun, id: &str, subscriptions: &[String]) -> Result<(u32, bool), &'static str> {
    if !is_guid(id) {
        return Err("object_id_not_recorded");
    }
    let filter = encode(&format!("assignedTo('{id}')"));
    let answers: Vec<Result<Value, String>> = stream::iter(subscriptions.to_vec())
        .map(|sub| {
            let place = format!("/subscriptions/{sub}");
            let path = format!("{place}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01&$filter={filter}");
            async move {
                let (list, may_read) = tokio::join!(bounded(run.per_call, src.arm_get(&path)), may_read_roles(src, run.per_call, &place));
                if may_read? { list } else { Err(String::from(ROLES_NOT_READABLE)) }
            }
        })
        .buffer_unordered(ARM_CONCURRENCY)
        .collect()
        .await;
    // One given above the subscriptions shows up in each of them.
    let mut found: BTreeSet<String> = BTreeSet::new();
    let (mut read, mut failed, mut refused) = (0, 0, false);
    for answer in answers {
        match answer {
            Ok(list) => {
                read += 1;
                found.extend(list.get("value").and_then(Value::as_array).into_iter().flatten().map(|a| text(a, "/id").to_ascii_lowercase()));
                failed += usize::from(!text(&list, "/nextLink").is_empty());
            }
            Err(e) => {
                failed += 1;
                refused |= e == ROLES_NOT_READABLE || why_not(&e) == "read_refused";
            }
        }
    }
    match (read, refused) {
        (0, true) => Err("roles_read_refused"),
        (0, false) => Err("roles_not_read_now"),
        _ => Ok((u32::try_from(found.len()).unwrap_or(u32::MAX), failed == 0)),
    }
}

// -------------------------------------------------------------------------------------------------
// Addresses
// -------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default, deny_unknown_fields)]
pub(super) struct StepEntry {
    pub case_id: String,
    pub step: String,
    pub owner: String,
    pub due_ms: Option<i64>,
    pub reported_done: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default, deny_unknown_fields)]
pub(super) struct ReportMade {
    /// Empty: every case that is not presumed normal.
    case_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(super) struct RecordsQuery {
    case_id: String,
}

fn refusal(status: StatusCode, why: &str) -> Response {
    (status, Json(json!({"status": "denied", "execution_authority": false, "error": why}))).into_response()
}

async fn signed_in(headers: &HeaderMap, roles: &[OperatorRole]) -> Result<VerifiedOperatorIdentity, Response> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|e| refusal(StatusCode::SERVICE_UNAVAILABLE, &e))?;
    let sent = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    auth.require_any(sent, roles).await.map_err(|e| {
        refusal(if matches!(e, AuthError::Unauthenticated(_)) { StatusCode::UNAUTHORIZED } else { StatusCode::FORBIDDEN }, &e.message())
    })
}

/// The cases name people and addresses, so all of these need a signed-in operator. Only the cases
/// themselves are also read by the Console of this installation, for a scheduled report.
pub(in super::super) fn routes() -> Router<MandatoryMonitoringObserverState> {
    Router::new()
        .route("/api/v1/mandatory-monitoring/investigation", get(handle_investigation))
        .route("/api/v1/mandatory-monitoring/investigation/records", get(handle_records))
        .route("/api/v1/mandatory-monitoring/investigation/steps", post(handle_step))
        .route("/api/v1/mandatory-monitoring/investigation/reported", post(handle_reported))
}

pub(super) async fn handle_investigation(State(state): State<MandatoryMonitoringObserverState>, headers: HeaderMap) -> Response {
    // A scheduled report has no person. The Console of this installation reads the cases for it.
    // Everything else here, above all what people enter, still needs a person.
    if is_scheduled_report(&headers) {
        return Json(state.investigation_report().await).into_response();
    }
    match signed_in(&headers, &READERS).await {
        Ok(_) => Json(state.investigation_report().await).into_response(),
        Err(refused) => refused,
    }
}

pub(super) async fn handle_records(State(state): State<MandatoryMonitoringObserverState>, headers: HeaderMap, Query(asked): Query<RecordsQuery>) -> Response {
    if let Err(refused) = signed_in(&headers, &READERS).await {
        return refused;
    }
    let Some(src) = state.telemetry_source.clone() else { return refusal(StatusCode::SERVICE_UNAVAILABLE, "azure_is_not_connected") };
    // One at a time: every answer costs many reads, and Azure limits them for the monitoring too.
    let Ok(_turn) = state.record_reads.try_acquire() else { return refusal(StatusCode::TOO_MANY_REQUESTS, "another_case_is_being_read") };
    match state.read_case_records(src.as_ref(), &asked.case_id).await {
        Some(records) => Json(records).into_response(),
        None => refusal(StatusCode::NOT_FOUND, "case_not_found"),
    }
}

pub(super) async fn handle_step(State(state): State<MandatoryMonitoringObserverState>, headers: HeaderMap, Json(entry): Json<StepEntry>) -> Response {
    let by = match signed_in(&headers, &WRITERS).await {
        Ok(who) => who.username.unwrap_or(who.principal.subject_id),
        Err(refused) => return refused,
    };
    match state.enter_step(&entry, &by).await {
        Ok(note) => Json(note).into_response(),
        Err(status) => refusal(status, "not_saved"),
    }
}

pub(super) async fn handle_reported(State(state): State<MandatoryMonitoringObserverState>, headers: HeaderMap, Json(made): Json<ReportMade>) -> Response {
    if let Err(refused) = signed_in(&headers, &WRITERS).await {
        return refused;
    }
    match state.note_report(&made.case_ids).await {
        Ok(noted) => Json(json!({"noted": noted})).into_response(),
        Err(status) => refusal(status, "not_saved"),
    }
}
