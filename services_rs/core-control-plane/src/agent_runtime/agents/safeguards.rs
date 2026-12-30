// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Collects what must be known before a change may start: when it has to stop, which resources it
//! reaches, and whether an undo of the same kind was seen to work.
//!
//! Something that is not known keeps the change back. It never counts as harmless.

use super::*;
use fdai_agents::change::Change;
use fdai_agents::judge::can_roll_back;
use fdai_agents::workload::{home, Workload};
use fdai_agents::safeguard::{
    ImpactLimit, ImpactScope, StopCondition, UNDO_NOT_TESTED, UNDO_PROOF_LASTS_S,
};
use fdai_domain_core::impact_direction::IMPACT_TO_HOLDER;
use fdai_http_runtime::pg_adapter::impact_graph_pg::affected_resources_sql;
use fdai_http_runtime::serde_json::json;

/// Heimdall watches at most this many dependent resources, the nearest first.
const MAX_WATCHED: usize = 50;
const CATALOG_OLDER: &str = "the_catalog_is_not_updated_yet";
pub(super) const GRAPH_STALE: &str = "impact_graph_is_stale";

pub(super) enum Blocked {
    /// The reason can go away, so the change waits.
    Wait(&'static str),
    /// The change must not run.
    Refuse(String),
}

/// The checked safeguards of one change, as data for the executor, the approver, and the audit.
pub(super) struct Checked {
    pub(super) stop: StopCondition,
    /// `affected`, `limit`, the nearest `dependents`, and the age of the graph.
    pub(super) impact: Value,
}

type Outcome<T> = Result<Result<T, Blocked>, String>;

fn refuse<T>(reason: impl Into<String>) -> Outcome<T> {
    Ok(Err(Blocked::Refuse(reason.into())))
}

/// Reads the limits of the action type from the catalog and the impact from the resource graph.
pub(super) async fn check(tx: &mut AgentTx<'_>, action: &str, resource: &str) -> Outcome<Checked> {
    let Some(entry) = super::forseti::catalog_entry(tx, action).await? else {
        return refuse("the_catalog_has_no_such_action_type");
    };
    // Right after an update, the stored catalog is still the one of the older version.
    if entry.get("stop_conditions").is_none() || entry.get("blast_radius").is_none() {
        return Ok(Err(Blocked::Wait(CATALOG_OLDER)));
    }
    let limits = StopCondition::from_catalog(&entry)
        .and_then(|stop| ImpactScope::from_catalog(&entry).map(|scope| (stop, scope)));
    let (stop, scope) = match limits {
        Ok(limits) => limits,
        Err(code) => return refuse(code),
    };
    Ok(impact(tx, resource, &scope).await?.map(|impact| Checked { stop, impact }))
}

async fn impact(tx: &mut AgentTx<'_>, resource: &str, scope: &ImpactScope) -> Outcome<Value> {
    let key = crate::azure_inventory_observer::OBSERVER_STATUS_KV_KEY;
    let synced = shared_setting(tx, key).await?.and_then(|value| value["synced_epoch_ms"].as_i64());
    let age_s = synced.map(|at| tx.now_s - at / 1000);
    let Some(age_s) = age_s.filter(|age| *age <= scope.graph_fresh_s) else {
        return Ok(Err(Blocked::Wait(GRAPH_STALE)));
    };
    let known = format!(
        "SELECT 1 FROM ontology_resource WHERE id = {} AND object_type = 'Resource'",
        pg_quote_literal(home(resource))
    );
    if tx.sql(&known).await?.is_empty() {
        return refuse("target_is_not_in_the_resource_graph");
    }
    let (enough, links) = match scope.limit {
        ImpactLimit::Count(max) => (usize::try_from(max).unwrap_or(MAX_WATCHED), scope.links.as_slice()),
        _ => (MAX_WATCHED, [].as_slice()),
    };
    let rows = tx
        .sql(&affected_resources_sql(
            IMPACT_TO_HOLDER, resource, scope.depth, links, enough.max(MAX_WATCHED) + 1,
        ))
        .await?;
    // The graph does not hold what is behind an app in a cluster, so its cluster is watched.
    let cluster = Workload::of(resource).map(|app| app.cluster);
    let reached: Vec<&str> = cluster.into_iter().chain(rows.iter().map(|row| cell(row, 0))).collect();
    let found = u64::try_from(reached.len()).unwrap_or(u64::MAX);
    let (affected, limit) = match scope.limit {
        // The catalog says that the action stays on its target. The others are only watched.
        ImpactLimit::Target => (1, 1),
        ImpactLimit::Count(max) => (1 + found, max),
        ImpactLimit::ResourceGroup => {
            let group = resource.split_once("/providers/").map(|(group, _)| format!("{group}/"));
            let inside = |id: &&str| group.as_ref().is_some_and(|group| id.starts_with(group));
            if !reached.iter().all(inside) {
                return refuse("blast_radius_exceeded:it_leaves_the_resource_group");
            }
            // All of them must be watched, or nobody would notice that the drill goes too far.
            (1 + found, 1 + MAX_WATCHED as u64)
        }
    };
    if affected > limit {
        return refuse(format!("blast_radius_exceeded:{affected}_of_{limit}"));
    }
    Ok(Ok(json!({
        "affected": affected, "limit": limit, "graph_age_s": age_s,
        "dependents": reached.iter().take(MAX_WATCHED).collect::<Vec<_>>(),
        "more_dependents": reached.len() > MAX_WATCHED,
    })))
}

/// What is known about the undo of this change.
///
/// Only a run on a resource that its owner released for drills may start without evidence, because
/// that is how the evidence begins. The approver must then accept the untested undo by name.
pub(super) async fn undo(tx: &mut AgentTx<'_>, run: &Value, change: &Change) -> Outcome<Value> {
    if change.is_forward_only() {
        return Ok(Ok(json!({"kind": null, "possible": false})));
    }
    let kind = change.undo_kind(text(run, "resource_ref")).unwrap_or_default();
    if kind.is_empty() || !can_roll_back(text(run, "rollback_contract")) {
        return refuse("no_rollback_exists_for_this_change");
    }
    let proof = tx.state(&proof_key(&kind)).await?;
    let tested = proof
        .as_ref()
        .and_then(|proof| proof["at_s"].as_i64())
        .filter(|at| at + UNDO_PROOF_LASTS_S > tx.now_s);
    if tested.is_none() && run["drill"] != true {
        return Ok(Err(Blocked::Wait(UNDO_NOT_TESTED)));
    }
    Ok(Ok(json!({
        "kind": kind, "possible": true, "tested_at_s": tested,
        "tested_by": tested.and(proof).map(|proof| proof["run_id"].clone()),
        "untested_rehearsal": tested.is_none(),
    })))
}

pub(super) fn proof_key(kind: &str) -> String {
    format!("undo:{kind}")
}
