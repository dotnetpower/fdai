// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Use of language models per account (`ex-10`), read from Azure platform metrics.
//!
//! Every Azure OpenAI and AI Services account reports tokens, requests, and refused calls without any
//! log setting, so a jump is found on all of them. The first read also takes the last 14 days, so the
//! comparison with the same hour of earlier days works at once. Request logs, where they exist, add
//! who called from which address.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    aoai_usage_jump, AoaiUsageWindowSample, MandatoryMonitoringPolicy,
};
use fdai_http_runtime::serde_json::Value;
use futures_util::{stream, StreamExt};

use super::baselines::{KstHourBaselineStore, BASELINE_WINDOW_DAYS, DAY_MS, QUARTER_HOUR_MS};
use super::collectors::{
    build_ai_refusals_path, build_metrics_path, parse_ai_refusals, parse_metric_series, ARG_AI_ACCOUNTS_KQL,
};
use super::lanes::{bounded, sanitize_error, LaneRun, ABSTAIN_COLLECTION_LIMIT, ABSTAIN_GAP_TOO_LONG};
use super::telemetry_source::MandatoryTelemetrySource;
use super::MandatoryMonitoringObserverState;

pub(crate) const SOURCE_AI_METRICS: &str = "metrics_ai_accounts";
const METRICS_CONCURRENCY: usize = 4;
/// One day more than the comparison needs, because the first and the last day are not whole.
const HISTORY_MS: i64 = (BASELINE_WINDOW_DAYS + 1) * DAY_MS;
/// Quarters judged again after an outage.
const MAX_CATCH_UP_MS: i64 = 2 * DAY_MS;
/// A jump that began within this time and still goes on is the same jump.
const SAME_JUMP_MS: i64 = 2 * 60 * 60 * 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AiAccount {
    pub resource_id: String,
    pub subscription_id: String,
    pub created_ms: Option<i64>,
}

fn text(row: &Value, name: &str) -> String {
    row.get(name).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

pub(crate) fn map_ai_accounts(rows: &[Value]) -> Vec<AiAccount> {
    rows.iter()
        .filter(|r| !text(r, "id").is_empty())
        .map(|r| AiAccount {
            resource_id: text(r, "id"),
            subscription_id: text(r, "subscriptionId").to_ascii_lowercase(),
            created_ms: crate::subscription_shield_collector::parse_iso8601_utc_ms(&text(r, "created")),
        })
        .collect()
}

fn norm(id: &str) -> String {
    id.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// `quarter start -> what was used in it`
type Quarters = BTreeMap<i64, AoaiUsageWindowSample>;

/// Metric answers as one entry per quarter. Azure leaves out the metric of an idle account, so a
/// quarter without a value counts as no use, but only from the creation of the account on.
fn quarters_of(account: &AiAccount, usage: &Value, refusals: &Value, from: i64, until: i64) -> Quarters {
    let series = parse_metric_series(usage, from);
    let refused = parse_ai_refusals(refusals);
    let mut out = Quarters::new();
    let mut at = from;
    while at < until {
        let seen = series.get(&at);
        let value = |name: &str| seen.and_then(|m| m.get(name)).copied().unwrap_or(0.0).round() as u64;
        let existed = account.created_ms.is_some_and(|created| created <= at);
        if existed || value("ModelRequests") > 0 || value("TotalTokens") > 0 {
            let (http_401_count, http_429_count) = refused.get(&at).copied().unwrap_or_default();
            out.insert(at, AoaiUsageWindowSample {
                timestamp_ms: at,
                resource_id: account.resource_id.clone(),
                subscription_id: account.subscription_id.clone(),
                total_tokens: value("TotalTokens"),
                total_requests: value("ModelRequests"),
                http_401_count,
                http_429_count,
                ..AoaiUsageWindowSample::default()
            });
        }
        at += QUARTER_HOUR_MS;
    }
    out
}

/// Notes on a sample which jumps of the hours before still go on.
fn note_jumps_before(
    sample: &mut AoaiUsageWindowSample,
    quarters: &Quarters,
    store: &KstHourBaselineStore,
    policy: &MandatoryMonitoringPolicy,
) {
    let at = sample.timestamp_ms;
    for earlier in quarters.range(at - SAME_JUMP_MS..at).map(|(_, q)| q) {
        let mut earlier = earlier.clone();
        store.apply_aoai(&mut earlier);
        let jump = aoai_usage_jump(&earlier, policy);
        if jump.tokens {
            sample.jump_tokens_before = sample.jump_tokens_before.max(earlier.total_tokens);
        }
        if jump.requests {
            sample.jump_requests_before = sample.jump_requests_before.max(earlier.total_requests);
        }
        if jump.errors {
            let refused = earlier.http_401_count.saturating_add(earlier.http_429_count);
            sample.error_burst_before = sample.error_burst_before.max(refused);
        }
    }
}

impl MandatoryMonitoringObserverState {
    /// Samples to judge, one per account and quarter. `from_logs` holds the counts of the request logs.
    pub(crate) async fn read_ai_usage(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        subs: &[String],
        from_logs: Vec<AoaiUsageWindowSample>,
        win_end: i64,
    ) -> Vec<AoaiUsageWindowSample> {
        let mut accounts = if subs.is_empty() {
            Vec::new()
        } else {
            let rows = run.call("arg_ai_accounts", src.query_resource_graph(subs, ARG_AI_ACCOUNTS_KQL)).await;
            map_ai_accounts(&rows.unwrap_or_default())
        };
        let mut known: BTreeSet<String> = accounts.iter().map(|a| norm(&a.resource_id)).collect();
        for logged in &from_logs {
            if known.insert(norm(&logged.resource_id)) {
                accounts.push(AiAccount {
                    resource_id: logged.resource_id.clone(),
                    subscription_id: logged.subscription_id.clone(),
                    created_ms: None,
                });
            }
        }
        if accounts.len() > self.collection.max_aoai_metric_resources {
            run.incomplete.insert(String::from(SOURCE_AI_METRICS), ABSTAIN_COLLECTION_LIMIT);
            accounts.truncate(self.collection.max_aoai_metric_resources);
        }
        if accounts.is_empty() && run.ok.contains("arg_ai_accounts") {
            run.ok.insert(String::from(SOURCE_AI_METRICS));
        }

        // (account, first quarter to judge, first quarter to read)
        let mut plan = Vec::with_capacity(accounts.len());
        {
            let positions = self.source_positions.read().await;
            for account in accounts {
                let (judge, read) = match positions.read_through(SOURCE_AI_METRICS, &account.resource_id) {
                    Some(at) => {
                        let judge = at.max(win_end - MAX_CATCH_UP_MS);
                        if judge > at {
                            run.incomplete.insert(String::from(SOURCE_AI_METRICS), ABSTAIN_GAP_TOO_LONG);
                        }
                        // What was missed longer ago still belongs to the baseline.
                        (judge, at.min(judge - SAME_JUMP_MS).max(win_end - HISTORY_MS))
                    }
                    // The jumps before the first judged quarter would be unreported, so judge them too.
                    None => (win_end - SAME_JUMP_MS, win_end - HISTORY_MS),
                };
                plan.push((account, judge, read));
            }
        }
        let per_call = run.per_call;
        let answers: Vec<(AiAccount, i64, Result<Quarters, String>)> = stream::iter(plan)
            .map(|(account, judge, read)| async move {
                let usage = build_metrics_path(&account.resource_id, "TotalTokens,ModelRequests", read, win_end);
                let refusals = build_ai_refusals_path(&account.resource_id, judge - SAME_JUMP_MS, win_end);
                let answer = async {
                    let usage = bounded(per_call, src.arm_get(&usage)).await?;
                    let refusals = bounded(per_call, src.arm_get(&refusals)).await?;
                    Ok(quarters_of(&account, &usage, &refusals, read, win_end))
                }
                .await;
                (account, judge, answer)
            })
            .buffer_unordered(METRICS_CONCURRENCY)
            .collect()
            .await;

        let policy = &self.policy();
        let mut logs: BTreeMap<(String, i64), AoaiUsageWindowSample> =
            from_logs.into_iter().map(|s| ((norm(&s.resource_id), s.timestamp_ms), s)).collect();
        let mut store = self.baselines.write().await;
        let mut out = Vec::new();
        for (account, judge, answer) in answers {
            let quarters = match answer {
                Ok(quarters) => quarters,
                Err(e) => {
                    run.errors.insert(String::from(SOURCE_AI_METRICS), sanitize_error(&e));
                    continue;
                }
            };
            run.ok.insert(String::from(SOURCE_AI_METRICS));
            for quarter in quarters.values() {
                store.fold_aoai(quarter);
            }
            let key = norm(&account.resource_id);
            for (at, quarter) in quarters.range(judge..) {
                let mut sample = quarter.clone();
                if let Some(logged) = logs.remove(&(key.clone(), *at)) {
                    sample.total_requests = sample.total_requests.max(logged.total_requests);
                    sample.http_401_count = sample.http_401_count.max(logged.http_401_count);
                    sample.http_429_count = sample.http_429_count.max(logged.http_429_count);
                }
                store.apply_aoai(&mut sample);
                note_jumps_before(&mut sample, &quarters, &store, policy);
                out.push(sample);
            }
            // Log records of other quarters: the running one, or late records of a judged one, whose
            // requests were judged from the metrics.
            let others: Vec<(String, i64)> = logs.keys().filter(|(id, _)| *id == key).cloned().collect();
            for other in others {
                let Some(mut sample) = logs.remove(&other) else { continue };
                if other.1 < win_end {
                    sample.total_requests = 0;
                }
                store.apply_aoai(&mut sample);
                note_jumps_before(&mut sample, &quarters, &store, policy);
                out.push(sample);
            }
            run.advances.push((String::from(SOURCE_AI_METRICS), account.resource_id.clone(), win_end));
        }
        // Accounts whose metrics could not be read are judged from the logs alone.
        for (_, mut sample) in logs {
            store.apply_aoai(&mut sample);
            out.push(sample);
        }
        out
    }
}

#[cfg(test)]
#[path = "ai_usage_tests.rs"]
mod tests;
