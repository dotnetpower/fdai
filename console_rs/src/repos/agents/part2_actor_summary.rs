// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_actor_summary` split from `agents`.

#[allow(unused_imports)]
use super::*;

/// Events that each agent handled in the last 7 days, with the time of the newest one. Most of them need
/// no action and leave no audit record, so without this a working agent looks absent.
async fn fetch_handled_events(db: &DbHandle) -> BTreeMap<String, (i64, i64)> {
    let sql = "SELECT agent, count(*), \
               (EXTRACT(EPOCH FROM max(completed_at)) * 1000)::bigint \
               FROM agent_event_delivery \
               WHERE state = 'done' AND completed_at >= now() - interval '7 days' \
               GROUP BY agent";
    let Ok(res) = db.query_single_readonly(sql).await else {
        return BTreeMap::new();
    };
    res.rows
        .iter()
        .map(|row| {
            let count = cell_i64(row, 1).unwrap_or(0);
            (cell_str(row, 0), (count, cell_i64(row, 2).unwrap_or(0)))
        })
        .collect()
}

/// Whether each agent ran in the last two minutes, or `None` when that cannot be read. Core uses the
/// same limit (`STALE_AFTER_S`). An agent without a row never ran.
async fn fetch_running(db: &DbHandle) -> Option<BTreeMap<String, bool>> {
    let sql = "SELECT agent, COALESCE(last_seen_at > now() - interval '120 seconds', false)::text \
               FROM agent_runtime";
    let rows = db.query_single_readonly(sql).await.ok()?.rows;
    Some(rows.iter().map(|row| (cell_str(row, 0), cell_str(row, 1).starts_with('t'))).collect())
}

fn is_running(running: Option<&BTreeMap<String, bool>>, agent: &str) -> Option<bool> {
    running.map(|known| known.get(agent).copied().unwrap_or(false))
}

pub async fn fetch_actor_summary(db: &DbHandle) -> Value {
    let totals_sql = "SELECT count(*), \
                      count(*) FILTER (WHERE mode = 'shadow'), \
                      count(*) FILTER (WHERE mode = 'enforce'), \
                      COALESCE(max(seq), 0), \
                      COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), ''), \
                      count(*) FILTER (WHERE created_at >= now() - interval '7 days'), \
                      COALESCE(min(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') \
                      FROM audit_log";
    let actors_sql = "SELECT actor, action_kind, count(*), \
                      COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), ''), \
                      COALESCE(string_agg(DISTINCT mode, ','), ''), \
                      COALESCE((EXTRACT(EPOCH FROM max(created_at)) * 1000)::bigint, 0), \
                      count(*) FILTER (WHERE created_at >= now() - interval '7 days') \
                      FROM audit_log \
                      GROUP BY actor, action_kind \
                      ORDER BY count(*) DESC \
                      LIMIT 80";

    let latest_events_sql = "SELECT COALESCE(correlation_id, ''), actor, action_kind, \
                             COALESCE(entry::text, '{}'), \
                             COALESCE((EXTRACT(EPOCH FROM created_at) * 1000)::bigint, 0) \
                             FROM audit_log \
                             ORDER BY seq DESC LIMIT 40";

    let (totals_q, actors_q, latest_q, handled, running, (supp_events, _, inv_telemetry)) = tokio::join!(
        db.query_single_readonly(totals_sql),
        db.query_single_readonly(actors_sql),
        db.query_single_readonly(latest_events_sql),
        fetch_handled_events(db),
        fetch_running(db),
        fetch_supplementary_activities(db),
    );
    let (Ok(totals_res), Ok(actors_res)) = (totals_q, actors_q) else {
        return db.not_measured("agents", "/api/v1/agents/summary", "postgres_unreachable");
    };

    let tr = totals_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let mut total_events = cell_i64(tr, 0).unwrap_or(0);
    let mut shadow_events = cell_i64(tr, 1).unwrap_or(0);
    let mut enforce_events = cell_i64(tr, 2).unwrap_or(0);
    let latest_seq = cell_i64(tr, 3).unwrap_or(0);
    let mut latest_audit_at = cell_str(tr, 4);
    let mut audit_7d_total = cell_i64(tr, 5).unwrap_or(0);
    let earliest_audit_at = cell_str(tr, 6);

    let mut pantheon_map: BTreeMap<&'static str, AgentAgg> = BTreeMap::new();
    for name in PANTHEON_NAMES {
        pantheon_map.insert(name, AgentAgg::default());
    }

    let mut raw_actor_totals: BTreeMap<String, (i64, String, BTreeSet<String>)> = BTreeMap::new();

    for row in &actors_res.rows {
        let actor = cell_str(row, 0);
        let action_kind = cell_str(row, 1);
        let count = cell_i64(row, 2).unwrap_or(0);
        let last_seen = cell_str(row, 3);
        let modes_csv = cell_str(row, 4);
        let last_seen_ms = cell_i64(row, 5).unwrap_or(0);
        let count_7d = cell_i64(row, 6).unwrap_or(0);

        let raw_entry = raw_actor_totals
            .entry(actor.clone())
            .or_insert_with(|| (0_i64, String::new(), BTreeSet::new()));
        raw_entry.0 = raw_entry.0.saturating_add(count);
        if last_seen > raw_entry.1 {
            raw_entry.1 = last_seen.clone();
        }
        for m in modes_csv
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            raw_entry.2.insert(m.to_string());
        }

        if let Some(canon) = attribute_pantheon_agent(&actor, &action_kind) {
            if let Some(agg) = pantheon_map.get_mut(canon) {
                if actor.eq_ignore_ascii_case(canon) {
                    agg.direct_count = agg.direct_count.saturating_add(count);
                } else {
                    agg.attributed_count = agg.attributed_count.saturating_add(count);
                }
                agg.count_7d = agg.count_7d.saturating_add(count_7d);
                if last_seen > agg.last_seen_at {
                    agg.last_seen_at = last_seen.clone();
                    agg.last_seen_epoch_ms = last_seen_ms;
                    agg.latest_action_kind = action_kind.clone();
                } else if last_seen_ms > agg.last_seen_epoch_ms {
                    agg.last_seen_epoch_ms = last_seen_ms;
                }
                for m in modes_csv
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    agg.modes.insert(m.to_string());
                }
                if agg.top_actions.len() < 6 {
                    agg.top_actions.push((action_kind, count));
                }
            }
        }
    }

    // Merge real operational activity from console-audit, inventory observer, and ontology projections.
    let now_ms = now_epoch_ms();
    let supp_groups = fetch_supplementary_groups(db, &supp_events, None).await;
    let mut supp_events_7d = 0_i64;
    let mut supp_top_counts: BTreeMap<(&'static str, String), i64> = BTreeMap::new();
    for group in &supp_groups {
        supp_events_7d = supp_events_7d.saturating_add(group.count);
        if group.mode == "enforce" {
            enforce_events = enforce_events.saturating_add(group.count);
        } else {
            shadow_events = shadow_events.saturating_add(group.count);
        }
        if group.last_seen_at > latest_audit_at {
            latest_audit_at = group.last_seen_at.clone();
        }
        let raw_entry = raw_actor_totals
            .entry(group.actor.clone())
            .or_insert_with(|| (0_i64, String::new(), BTreeSet::new()));
        raw_entry.0 = raw_entry.0.saturating_add(group.count);
        if group.last_seen_at > raw_entry.1 {
            raw_entry.1 = group.last_seen_at.clone();
        }
        if !group.mode.is_empty() {
            raw_entry.2.insert(group.mode.clone());
        }
        if let Some(agg) = pantheon_map.get_mut(group.canonical_agent) {
            agg.attributed_count = agg.attributed_count.saturating_add(group.count);
            agg.count_7d = agg.count_7d.saturating_add(group.count);
            if !group.mode.is_empty() {
                agg.modes.insert(group.mode.clone());
            }
        }
        *supp_top_counts
            .entry((group.canonical_agent, group.action_kind.clone()))
            .or_insert(0) += group.count;
    }
    for ev in &supp_events {
        if let Some(agg) = pantheon_map.get_mut(ev.canonical_agent) {
            if ev.created_at > agg.last_seen_at || ev.created_at_ms > agg.last_seen_epoch_ms {
                agg.last_seen_at = ev.created_at.clone();
                agg.last_seen_epoch_ms = ev.created_at_ms;
                agg.latest_action_kind = ev.action_kind.clone();
                agg.latest_target_name = ev.target_resource_name.clone();
                agg.latest_rule_id = ev.rule_id.clone();
                agg.latest_severity = ev.severity.clone();
                agg.latest_remediation_action.clear();
            }
        }
    }
    for group in &supp_groups {
        if let Some(agg) = pantheon_map.get_mut(group.canonical_agent) {
            if group.last_seen_ms > agg.last_seen_epoch_ms {
                agg.last_seen_at = group.last_seen_at.clone();
                agg.last_seen_epoch_ms = group.last_seen_ms;
                agg.latest_action_kind = group.action_kind.clone();
            }
        }
    }
    for ((canon, kind), cnt) in supp_top_counts {
        if let Some(agg) = pantheon_map.get_mut(canon) {
            if let Some(existing) = agg.top_actions.iter_mut().find(|(k, _)| k == &kind) {
                existing.1 = existing.1.saturating_add(cnt);
            } else if agg.top_actions.len() < 8 {
                agg.top_actions.push((kind, cnt));
            }
        }
    }
    total_events = total_events.saturating_add(supp_events_7d);
    audit_7d_total = audit_7d_total.saturating_add(supp_events_7d);

    let mut actors: Vec<Value> = raw_actor_totals
        .into_iter()
        .map(|(actor, (cnt, last_seen, modes))| {
            let modes_vec: Vec<String> = modes.into_iter().collect();
            json!({
                "actor": actor,
                "event_count": cnt,
                "last_seen_at": last_seen,
                "modes": modes_vec
            })
        })
        .collect();
    actors.sort_by(|a, b| {
        let ca = a["event_count"].as_i64().unwrap_or(0);
        let cb = b["event_count"].as_i64().unwrap_or(0);
        cb.cmp(&ca)
    });

    if let Ok(latest_res) = latest_q {
        let cids: BTreeSet<String> = latest_res
            .rows
            .iter()
            .map(|r| cell_str(r, 0))
            .filter(|cid| !cid.is_empty())
            .collect();
        let corr_enrichment = fetch_correlation_enrichment_for(db, &cids).await;
        for row in &latest_res.rows {
            let cid = cell_str(row, 0);
            let actor = cell_str(row, 1);
            let action_kind = cell_str(row, 2);
            let entry_raw = cell_str(row, 3);
            let row_ms = cell_i64(row, 4).unwrap_or(0);
            if let Some(canon) = attribute_pantheon_agent(&actor, &action_kind) {
                if let Some(agg) = pantheon_map.get_mut(canon) {
                    // Never back-fill an agent's newer supplementary event with stale audit_log rule/action metadata
                    if agg.last_seen_epoch_ms > 0 && row_ms + 60_000 < agg.last_seen_epoch_ms {
                        continue;
                    }
                    if !agg.latest_target_name.is_empty()
                        && !agg.latest_rule_id.is_empty()
                        && !agg.latest_remediation_action.is_empty()
                    {
                        continue;
                    }
                    let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
                    let mut ctx = extract_entry_event_context(&parsed);
                    if !cid.is_empty() {
                        if let Some(overlay) = corr_enrichment.get(&cid) {
                            merge_event_context(&mut ctx, overlay);
                        }
                    }
                    if agg.latest_target_name.is_empty() && !ctx.target_resource_name.is_empty() {
                        agg.latest_target_name = ctx.target_resource_name;
                    }
                    if agg.latest_rule_id.is_empty() && !ctx.rule_id.is_empty() {
                        agg.latest_rule_id = ctx.rule_id;
                    }
                    if agg.latest_remediation_action.is_empty()
                        && !ctx.remediation_action.is_empty()
                    {
                        agg.latest_remediation_action = ctx.remediation_action;
                    }
                    if agg.latest_severity.is_empty() && !ctx.severity.is_empty() {
                        agg.latest_severity = ctx.severity;
                    }
                }
            }
        }
    }

    let mut pantheon_activity = Map::new();
    let mut working_count = 0_usize;
    let mut watching_count = 0_usize;
    let mut idle_count = 0_usize;
    let mut unobserved_count = 0_usize;
    let mut stopped_count = 0_usize;

    for name in PANTHEON_NAMES {
        if let Some(agg) = pantheon_map.get(name) {
            let total = agg.direct_count.saturating_add(agg.attributed_count);
            let (handled_7d, handled_at_ms) = handled.get(name).copied().unwrap_or((0, 0));
            let status = status_with_live_state(
                status_with_handled_events(
                    classify_agent_status_with_recency(total, agg.last_seen_epoch_ms, now_ms),
                    handled_7d,
                ),
                is_running(running.as_ref(), name),
            );
            let last_active_ms = agg.last_seen_epoch_ms.max(handled_at_ms);
            let recent_24h = last_active_ms > 0
                && now_ms.saturating_sub(last_active_ms) <= RECENT_ACTIVE_WINDOW_MS;
            match status {
                "working" => working_count += 1,
                "watching" => watching_count += 1,
                "idle" => idle_count += 1,
                "stopped" => stopped_count += 1,
                _ => unobserved_count += 1,
            }
            let modes_vec: Vec<String> = agg.modes.iter().cloned().collect();
            let top_actions: Vec<Value> = agg
                .top_actions
                .iter()
                .map(|(k, c)| json!({ "action_kind": k, "count": c }))
                .collect();
            pantheon_activity.insert(
                name.to_string(),
                json!({
                    "agent": name,
                    "observed": total > 0 || handled_7d > 0,
                    "active_7d": agg.count_7d > 0,
                    "recent_24h": recent_24h,
                    "status": status,
                    "activity_label": activity_label_7d(agg.count_7d),
                    "event_count": total,
                    "event_count_7d": agg.count_7d,
                    "handled_event_count_7d": handled_7d,
                    "last_handled_epoch_ms": if handled_at_ms > 0 { json!(handled_at_ms) } else { Value::Null },
                    "direct_event_count": agg.direct_count,
                    "attributed_event_count": agg.attributed_count,
                    "last_seen_at": if agg.last_seen_at.is_empty() { Value::Null } else { json!(agg.last_seen_at) },
                    "last_seen_epoch_ms": if agg.last_seen_epoch_ms > 0 { json!(agg.last_seen_epoch_ms) } else { Value::Null },
                    "latest_action_kind": if agg.latest_action_kind.is_empty() { Value::Null } else { json!(agg.latest_action_kind) },
                    "latest_target_name": opt_nonempty(&agg.latest_target_name),
                    "latest_rule_id": opt_nonempty(&agg.latest_rule_id),
                    "latest_remediation_action": opt_nonempty(&agg.latest_remediation_action),
                    "latest_severity": opt_nonempty(&agg.latest_severity),
                    "modes": modes_vec,
                    "top_actions": top_actions
                }),
            );
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "audit_total": total_events,
        "audit_7d_total": audit_7d_total,
        "supplementary_7d_total": supp_events_7d,
        "audit_shadow": shadow_events,
        "audit_enforce": enforce_events,
        "latest_seq": latest_seq,
        "earliest_audit_at": if earliest_audit_at.is_empty() { Value::Null } else { json!(earliest_audit_at) },
        "latest_audit_at": latest_audit_at,
        "status_counts": {
            "working": working_count,
            "watching": watching_count,
            "idle": idle_count,
            "unobserved": unobserved_count,
            "stopped": stopped_count
        },
        "pantheon_activity": Value::Object(pantheon_activity),
        "actors": actors,
        "inventory_telemetry": inv_telemetry
    })
}

pub async fn fetch_agent_detail(db: &DbHandle, agent_name: &str, limit: Option<usize>) -> Value {
    let lim = clamp_limit(limit, 20, 100);
    let where_clause = build_agent_where_clause(agent_name);

    let count_sql = format!(
        "SELECT count(*), \
         COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), ''), \
         COALESCE(string_agg(DISTINCT mode, ','), ''), \
         COALESCE((EXTRACT(EPOCH FROM max(created_at)) * 1000)::bigint, 0), \
         count(*) FILTER (WHERE created_at >= now() - interval '7 days') \
         FROM audit_log WHERE {where_clause}"
    );
    let list_sql = format!(
        "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         COALESCE(entry_hash, ''), \
         COALESCE(entry->>'stage', ''), \
         COALESCE(entry->>'reason', ''), \
         COALESCE(entry->>'source', ''), \
         COALESCE(entry->>'tier', ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
         COALESCE(entry::text, '{{}}') \
         FROM audit_log WHERE seq IN (SELECT seq FROM audit_log WHERE {where_clause} \
                                      ORDER BY created_at DESC, seq DESC LIMIT {lim}) \
         ORDER BY seq DESC"
    );

    let (cnt_q, list_q, (supp_events, _, _)) = tokio::join!(
        db.query_single_readonly(&count_sql),
        db.query_single_readonly(&list_sql),
        fetch_supplementary_activities(db),
    );
    let (Ok(cnt_res), Ok(list_res)) = (cnt_q, list_q) else {
        return db.not_measured("agents", "/api/v1/agents/pantheon", "postgres_unreachable");
    };
    let detail_cids: BTreeSet<String> = list_res
        .rows
        .iter()
        .map(|r| cell_str(r, 1))
        .filter(|cid| !cid.is_empty())
        .collect();
    let corr_enrichment = fetch_correlation_enrichment_for(db, &detail_cids).await;

    let cr = cnt_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let mut event_count = cell_i64(cr, 0).unwrap_or(0);
    let mut last_seen_at = cell_str(cr, 1);
    let modes_csv = cell_str(cr, 2);
    let mut last_seen_epoch_ms = cell_i64(cr, 3).unwrap_or(0);
    let mut event_count_7d = cell_i64(cr, 4).unwrap_or(0);
    let mut modes_set: BTreeSet<String> = modes_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();

    let mut items: Vec<Value> = list_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
            let entry_raw = cell_str(row, 12);
            let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
            let mut ctx = extract_entry_event_context(&parsed);
            if !cid.is_empty() {
                if let Some(overlay) = corr_enrichment.get(&cid) {
                    merge_event_context(&mut ctx, overlay);
                }
            }
            json!({
                "seq": cell_i64(row, 0),
                "correlation_id": cid,
                "actor": cell_str(row, 2),
                "canonical_agent": agent_name,
                "action_kind": cell_str(row, 3),
                "mode": cell_str(row, 4),
                "entry_hash": cell_str(row, 5),
                "stage": cell_str(row, 6),
                "reason": cell_str(row, 7),
                "source": cell_str(row, 8),
                "tier": cell_str(row, 9),
                "created_at": cell_str(row, 10),
                "created_at_ms": cell_i64(row, 11),
                "target_resource_name": opt_nonempty(&ctx.target_resource_name),
                "target_resource_ref": opt_nonempty(&ctx.target_resource_ref),
                "rule_id": opt_nonempty(&ctx.rule_id),
                "remediation_action": opt_nonempty(&ctx.remediation_action),
                "severity": opt_nonempty(&ctx.severity),
                "incident_number": opt_nonempty(&ctx.incident_number),
                "incident_state": opt_nonempty(&ctx.incident_state)
            })
        })
        .collect();

    let now_ms = now_epoch_ms();
    for group in fetch_supplementary_groups(db, &supp_events, None)
        .await
        .iter()
        .filter(|g| g.canonical_agent.eq_ignore_ascii_case(agent_name))
    {
        event_count = event_count.saturating_add(group.count);
        event_count_7d = event_count_7d.saturating_add(group.count);
        if group.last_seen_ms > last_seen_epoch_ms {
            last_seen_at = group.last_seen_at.clone();
            last_seen_epoch_ms = group.last_seen_ms;
        }
        if !group.mode.is_empty() {
            modes_set.insert(group.mode.clone());
        }
    }
    items.extend(
        supp_events
            .iter()
            .filter(|e| e.canonical_agent.eq_ignore_ascii_case(agent_name))
            .map(SupplementaryActivity::to_activity_json),
    );
    items.sort_by(|a, b| {
        let ta = a["created_at_ms"].as_i64().unwrap_or(0);
        let tb = b["created_at_ms"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });
    items.truncate(lim);
    let modes: Vec<String> = modes_set.into_iter().collect();
    let (handled_7d, handled_at_ms) =
        fetch_handled_events(db).await.get(agent_name).copied().unwrap_or((0, 0));
    let running = fetch_running(db).await;
    let last_active_ms = last_seen_epoch_ms.max(handled_at_ms);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "agent": agent_name,
        "observed": event_count > 0 || handled_7d > 0,
        "active_7d": event_count_7d > 0,
        "recent_24h": last_active_ms > 0 && now_ms.saturating_sub(last_active_ms) <= RECENT_ACTIVE_WINDOW_MS,
        "status": status_with_live_state(
            status_with_handled_events(
                classify_agent_status_with_recency(event_count, last_seen_epoch_ms, now_ms),
                handled_7d,
            ),
            is_running(running.as_ref(), agent_name),
        ),
        "activity_label": activity_label_7d(event_count_7d),
        "event_count": event_count,
        "event_count_7d": event_count_7d,
        "handled_event_count_7d": handled_7d,
        "last_seen_at": if last_seen_at.is_empty() { Value::Null } else { json!(last_seen_at) },
        "last_seen_epoch_ms": if last_seen_epoch_ms > 0 { json!(last_seen_epoch_ms) } else { Value::Null },
        "modes": modes,
        "items": items
    })
}

fn build_baseline_stewardship_projection() -> Value {
    const PANTHEON_ORDER: [&str; 15] = [
        "Odin", "Thor", "Forseti", "Huginn", "Heimdall", "Vidar", "Var", "Bragi", "Saga", "Mimir",
        "Muninn", "Norns", "Njord", "Freyr", "Loki",
    ];
    let maintainers: Vec<String> = fdai_contracts::runtime_settings::var("FDAI_MAINTAINERS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !is_zero_placeholder_id(s))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut agents = Vec::with_capacity(PANTHEON_ORDER.len());
    let mut assigned = 0usize;
    let mut unassigned = 0usize;
    let mut single_point = 0usize;
    let mut findings: Vec<Value> = Vec::new();

    for name in PANTHEON_ORDER {
        let env_key = format!("FDAI_STEWARD_{}", name.to_ascii_uppercase());
        let env_stewards: Vec<Value> = std::env::var(&env_key)
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .filter_map(|tok| {
                        let id = tok
                            .strip_prefix("user:")
                            .or_else(|| tok.strip_prefix("group:"))
                            .unwrap_or(tok)
                            .trim();
                        if is_zero_placeholder_id(id) {
                            None
                        } else {
                            Some(json!({ "duty": "primary", "id": id }))
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let autonomous = name == "Loki";
        let stewards = if !env_stewards.is_empty() {
            env_stewards
        } else if !autonomous && !maintainers.is_empty() {
            maintainers
                .iter()
                .enumerate()
                .map(|(i, oid)| {
                    json!({
                        "duty": if i == 0 { "primary" } else { "backup" },
                        "id": oid,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };

        let bf = stewards.len();
        if bf == 0 {
            if !autonomous {
                unassigned += 1;
                findings.push(json!({
                    "agent": name,
                    "code": "missing_steward",
                    "severity": "medium",
                    "message": "No assigned human steward; configure via Settings or FDAI_STEWARD_<AGENT>."
                }));
            }
        } else {
            assigned += 1;
            if bf == 1 {
                single_point += 1;
            }
        }

        agents.push(json!({
            "name": name,
            "autonomous": autonomous,
            "accept_autonomous_reason": if autonomous {
                json!("Chaos proposals are always HIL; no standing domain owner upstream.")
            } else {
                Value::Null
            },
            "stewards": stewards,
            "bus_factor": bf,
            "escalation_sla": "15m",
            "persisted_override": false
        }));
    }

    json!({
        "_revision": 1,
        "map": {
            "version": 1,
            "hop_timeout_seconds": 900,
            "maintainers": maintainers,
            "agents": agents,
        },
        "coverage": {
            "total_agents": PANTHEON_ORDER.len(),
            "assigned_agents": assigned,
            "unassigned_agents": unassigned,
            "single_point_agents": single_point,
            "ready": unassigned == 0 && single_point == 0,
            "findings": findings,
        },
        "identity_health": {
            "status": "baseline-config",
            "maintainers_configured": !maintainers.is_empty(),
        }
    })
}

fn normalize_stewardship_map(parsed: &Value) -> Value {
    const PANTHEON_ORDER: [&str; 15] = [
        "Odin", "Thor", "Forseti", "Huginn", "Heimdall", "Vidar", "Var", "Bragi", "Saga", "Mimir",
        "Muninn", "Norns", "Njord", "Freyr", "Loki",
    ];
    let Some(map_obj) = parsed.get("map").and_then(Value::as_object) else {
        return parsed.get("map").cloned().unwrap_or(Value::Null);
    };
    if map_obj.get("agents").is_some_and(Value::is_array) {
        return Value::Object(map_obj.clone());
    }
    let Some(agent_map) = map_obj.get("agents").and_then(Value::as_object) else {
        return Value::Object(map_obj.clone());
    };
    let mut normalized_agents = Vec::with_capacity(PANTHEON_ORDER.len());
    for canon_name in PANTHEON_ORDER {
        let lower = canon_name.to_ascii_lowercase();
        let entry = agent_map
            .get(canon_name)
            .or_else(|| agent_map.get(&lower))
            .and_then(Value::as_object);
        let stewards: Vec<Value> = entry
            .and_then(|e| e.get("stewards"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let valid_cnt = stewards
            .iter()
            .filter_map(|s| s.get("id").and_then(Value::as_str))
            .filter(|id| !is_zero_placeholder_id(id))
            .count();
        let autonomous = entry
            .and_then(|e| e.get("autonomous").and_then(Value::as_bool))
            .unwrap_or(canon_name == "Loki");
        let sla = entry
            .and_then(|e| e.get("escalation_sla").and_then(Value::as_str))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("15m");
        normalized_agents.push(json!({
            "name": canon_name,
            "autonomous": autonomous,
            "stewards": stewards,
            "bus_factor": valid_cnt,
            "escalation_sla": sla,
            "persisted_override": entry
                .and_then(|e| e.get("persisted_override").and_then(Value::as_bool))
                .unwrap_or(false),
        }));
    }
    let mut out_map = map_obj.clone();
    out_map.insert(String::from("agents"), Value::Array(normalized_agents));
    out_map
        .entry(String::from("hop_timeout_seconds"))
        .or_insert_with(|| json!(900));
    Value::Object(out_map)
}

pub async fn fetch_handover_stewardship(db: &DbHandle) -> Value {
    let key = pg_quote_literal("operator-projection:operations:stewardship.coverage");
    let kv_sql = format!(
        "SELECT value::text, \
         COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM state_kv WHERE key = {key} LIMIT 1"
    );
    let obs_sql = format!(
        "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         COALESCE(entry_hash, ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM audit_log \
         WHERE action_kind = {} \
         ORDER BY seq DESC LIMIT 5",
        pg_quote_literal("handover.readiness.observed")
    );
    let obs_cnt_sql = format!(
        "SELECT count(*) FROM audit_log WHERE action_kind = {}",
        pg_quote_literal("handover.readiness.observed")
    );

    let Ok(kv_res) = db.query_single_readonly(&kv_sql).await else {
        return db.not_measured("agents", "/api/v1/agents/handover", "postgres_unreachable");
    };
    let (parsed, updated_at, source_tag) = if let Some(first_row) = kv_res.rows.first() {
        let raw_json = cell_str(first_row, 0);
        let ts = cell_str(first_row, 1);
        match serde_json::from_str::<Value>(&raw_json) {
            Ok(v) => (v, ts, "postgres-direct"),
            Err(_) => (
                build_baseline_stewardship_projection(),
                String::new(),
                "stewardship-baseline",
            ),
        }
    } else {
        (
            build_baseline_stewardship_projection(),
            String::new(),
            "stewardship-baseline",
        )
    };

    let obs_count = db
        .query_single_readonly(&obs_cnt_sql)
        .await
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let readiness_observations: Vec<Value> = db
        .query_single_readonly(&obs_sql)
        .await
        .map(|res| {
            res.rows
                .iter()
                .map(|row| {
                    json!({
                        "seq": cell_i64(row, 0),
                        "correlation_id": cell_str(row, 1),
                        "actor": cell_str(row, 2),
                        "action_kind": cell_str(row, 3),
                        "mode": cell_str(row, 4),
                        "entry_hash": cell_str(row, 5),
                        "created_at": cell_str(row, 6)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut out = json!({
        "measurement_status": "measured",
        "source": source_tag,
        "projection_key": "operator-projection:operations:stewardship.coverage",
        "updated_at": updated_at,
        "revision": parsed.get("_revision").cloned().unwrap_or(Value::Null),
        "map": normalize_stewardship_map(&parsed),
        "coverage": parsed.get("coverage").cloned().unwrap_or(Value::Null),
        "identity_health": parsed.get("identity_health").cloned().unwrap_or(Value::Null),
        "readiness_observation_count": obs_count,
        "readiness_observations": readiness_observations
    });
    apply_handover_steward_overrides(db, &mut out).await;
    out
}

pub const HANDOVER_STEWARD_OVERRIDES_KV_KEY: &str = "runtime:agents:stewardship:overrides:v1";

/// The access settings screen saves one steward per agent and duty under this prefix.
const IAM_STEWARD_ASSIGNMENT_KV_PREFIX: &str = "settings:iam:assignment:";

/// Two screens can assign stewards. The later change wins for each agent and duty.
fn merge_iam_steward_assignments(agents: &mut Map<String, Value>, assignments: &[(Value, String)]) {
    for (record, saved_at) in assignments {
        let text = |key: &str| record.get(key).and_then(Value::as_str).map_or("", str::trim);
        let duty = text("duty");
        let agent = PANTHEON_NAMES.iter().find(|n| n.eq_ignore_ascii_case(text("agent")));
        let (Some(agent), "primary" | "backup") = (agent, duty) else {
            continue;
        };
        let current = agents.entry((*agent).to_string()).or_insert_with(|| json!({}));
        let changed_later = current
            .get("updated_at")
            .and_then(Value::as_str)
            // Compare whole seconds: one of the two times can have a fraction.
            .is_some_and(|at| at.get(..19) > saved_at.get(..19));
        if changed_later {
            continue;
        }
        let revoked = record.get("revoked") == Some(&Value::Bool(true));
        let name = if text("assignee_name").is_empty() { text("assignee_id") } else { text("assignee_name") };
        current[duty] = json!(if revoked { "" } else { name });
    }
    // An agent without any steward falls back to the stewards of the deployment.
    agents.retain(|_, entry| {
        ["primary", "backup"]
            .iter()
            .any(|duty| entry.get(*duty).and_then(Value::as_str).is_some_and(|n| !n.trim().is_empty()))
    });
}

#[cfg(test)]
mod steward_assignment_tests {
    use super::*;

    fn assignment(duty: &str, name: &str, revoked: bool, at: &str) -> (Value, String) {
        let record = json!({"agent": "thor", "duty": duty, "assignee_id": name, "revoked": revoked});
        (record, at.to_string())
    }

    #[test]
    fn the_later_assignment_wins_and_a_revoked_one_disappears() {
        let saved = json!({"primary": "first", "backup": "second", "updated_at": "2026-01-02T00:00:00.5Z"});
        let mut agents = Map::from_iter([(String::from("Thor"), saved)]);
        merge_iam_steward_assignments(
            &mut agents,
            &[
                assignment("primary", "older", false, "2026-01-01T00:00:00Z"),
                assignment("backup", "newer", false, "2026-01-03T00:00:00Z"),
            ],
        );
        assert_eq!((&agents["Thor"]["primary"], &agents["Thor"]["backup"]), (&json!("first"), &json!("newer")));

        let mut only_revoked = Map::new();
        let revoked = [assignment("primary", "gone", true, "2026-01-01T00:00:00Z")];
        merge_iam_steward_assignments(&mut only_revoked, &revoked);
        assert!(only_revoked.is_empty());
    }
}

fn sanitize_steward_field(raw: &str, max_len: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect()
}

fn is_zero_placeholder_id(raw: &str) -> bool {
    let t = raw.trim();
    t.is_empty()
        || t == "미지정"
        || t == "미배정"
        || t == "unassigned"
        || t == "00000000-0000-0000-0000-000000000000"
        || t.starts_with("00000000-0000-0000-0000-")
}

/// Merges PostgreSQL-persisted human stewardship & escalation assignments
/// (`runtime:agents:stewardship:overrides:v1`) into a handover projection payload.
/// Never alters agent names, role bindings, RBAC, approval, or execution authority.
pub async fn apply_handover_steward_overrides(db: &DbHandle, payload: &mut Value) {
    if !db.is_configured() {
        return;
    }
    let ov_sql = format!(
        "SELECT key, value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE key = {} OR starts_with(key, {})",
        pg_quote_literal(HANDOVER_STEWARD_OVERRIDES_KV_KEY),
        pg_quote_literal(IAM_STEWARD_ASSIGNMENT_KV_PREFIX)
    );
    let Ok(qr) = db.query_single_readonly(&ov_sql).await else {
        return;
    };
    let mut ov_agents = Map::new();
    let mut iam_assignments = Vec::new();
    let mut ov_updated_at = String::new();
    for row in &qr.rows {
        let Ok(doc) = serde_json::from_str::<Value>(&cell_str(row, 1)) else {
            continue;
        };
        let saved_at = cell_str(row, 2);
        if cell_str(row, 0) == HANDOVER_STEWARD_OVERRIDES_KV_KEY {
            if let Some(agents) = doc.get("agents").and_then(Value::as_object) {
                ov_agents.clone_from(agents);
            }
        } else {
            iam_assignments.push((doc, saved_at.clone()));
        }
        if saved_at > ov_updated_at {
            ov_updated_at = saved_at;
        }
    }
    merge_iam_steward_assignments(&mut ov_agents, &iam_assignments);
    let ov_agents = &ov_agents;
    if ov_agents.is_empty() {
        return;
    }
    if let Some(map_agents) = payload
        .pointer_mut("/map/agents")
        .and_then(Value::as_array_mut)
    {
        for entry in map_agents.iter_mut() {
            let ag_name = entry
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(ov) = ov_agents.get(&ag_name).and_then(Value::as_object) else {
                continue;
            };
            let primary = ov
                .get("primary")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let backup = ov
                .get("backup")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let sla = ov
                .get("sla")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let mut stewards = Vec::new();
            if !primary.is_empty() {
                stewards.push(json!({ "duty": "primary", "id": primary }));
            }
            if !backup.is_empty() {
                stewards.push(json!({ "duty": "backup", "id": backup }));
            }
            if let Some(obj) = entry.as_object_mut() {
                let bf = stewards.len();
                obj.insert(String::from("stewards"), Value::Array(stewards));
                obj.insert(String::from("bus_factor"), json!(bf));
                if !sla.is_empty() {
                    obj.insert(String::from("escalation_sla"), json!(sla));
                }
                obj.insert(String::from("persisted_override"), json!(true));
            }
        }
    }
    // Recompute truthful coverage summary from merged map.agents
    let mut assigned_agents: usize = 0;
    let mut unassigned_agents: usize = 0;
    let mut single_point_agents: usize = 0;
    let mut total_agents: usize = 0;
    let mut assigned_set: BTreeSet<String> = BTreeSet::new();
    let mut dual_set: BTreeSet<String> = BTreeSet::new();
    if let Some(map_agents) = payload.pointer("/map/agents").and_then(Value::as_array) {
        total_agents = map_agents.len();
        for entry in map_agents {
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
            let autonomous = entry
                .get("autonomous")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let stewards = entry
                .get("stewards")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let valid_stewards: Vec<&str> = stewards
                .iter()
                .filter_map(|s| s.get("id").and_then(Value::as_str))
                .filter(|id| !is_zero_placeholder_id(id))
                .collect();
            if valid_stewards.is_empty() {
                if !autonomous {
                    unassigned_agents += 1;
                }
            } else {
                assigned_agents += 1;
                assigned_set.insert(name.to_string());
                if valid_stewards.len() == 1 {
                    single_point_agents += 1;
                } else {
                    dual_set.insert(name.to_string());
                }
            }
        }
    }
    if let Some(cov) = payload.get_mut("coverage").and_then(Value::as_object_mut) {
        cov.insert(String::from("total_agents"), json!(total_agents));
        cov.insert(String::from("assigned_agents"), json!(assigned_agents));
        cov.insert(String::from("unassigned_agents"), json!(unassigned_agents));
        cov.insert(
            String::from("single_point_agents"),
            json!(single_point_agents),
        );
        cov.insert(
            String::from("ready"),
            json!(unassigned_agents == 0 && single_point_agents == 0),
        );
        if let Some(findings) = cov.get_mut("findings").and_then(Value::as_array_mut) {
            findings.retain(|f| {
                let ag = f.get("agent").and_then(Value::as_str).unwrap_or("");
                let code = f.get("code").and_then(Value::as_str).unwrap_or("");
                if assigned_set.contains(ag)
                    && (code == "missing_steward" || code == "placeholder_steward")
                {
                    return false;
                }
                if dual_set.contains(ag)
                    && (code == "backup_missing"
                        || code == "single_point_risk"
                        || code == "bus_factor_one")
                {
                    return false;
                }
                true
            });
        }
    }
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            String::from("steward_overrides"),
            Value::Object(ov_agents.clone()),
        );
        if !ov_updated_at.is_empty() {
            obj.insert(String::from("updated_at"), json!(ov_updated_at));
        }
    }
}

/// Persists a validated human steward assignment (primary, optional backup, escalation SLA)
/// for one of the 15 fixed Pantheon agents into PostgreSQL `state_kv` with audit logging.
/// Grants zero execution authority and never alters agent roles or RBAC.
pub async fn upsert_handover_steward_assignment(
    db: &DbHandle,
    agent: &str,
    primary: &str,
    backup: &str,
    sla: &str,
    actor: &str,
) -> (u16, Value) {
    let clean_agent = agent.trim();
    let Some(&canonical_agent) = PANTHEON_NAMES
        .iter()
        .find(|n| n.eq_ignore_ascii_case(clean_agent))
    else {
        return (
            400,
            json!({
                "ok": false,
                "error": "invalid_agent_name",
                "message": "Agent must be one of the 15 fixed Pantheon agents.",
                "grants_execution_authority": false
            }),
        );
    };
    let clean_primary = sanitize_steward_field(primary, 80);
    let clean_backup = sanitize_steward_field(backup, 80);
    let clean_sla = sanitize_steward_field(sla, 80);
    if clean_primary.chars().count() < 2 || is_zero_placeholder_id(&clean_primary) {
        return (
            400,
            json!({
                "ok": false,
                "error": "invalid_primary_steward",
                "message": "Primary steward name must be at least 2 characters.",
                "grants_execution_authority": false
            }),
        );
    }
    if !clean_backup.is_empty() && clean_primary.eq_ignore_ascii_case(&clean_backup) {
        return (
            400,
            json!({
                "ok": false,
                "error": "duplicate_primary_and_backup",
                "message": "Primary and backup stewards must be different people.",
                "grants_execution_authority": false
            }),
        );
    }
    if !db.is_configured() {
        return (
            503,
            json!({
                "ok": false,
                "error": "postgres_unconfigured",
                "grants_execution_authority": false
            }),
        );
    }
    if !db.mutations_allowed() {
        return (
            403,
            json!({
                "ok": false,
                "error": "db_writes_disabled",
                "grants_execution_authority": false
            }),
        );
    }

    let read_sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(HANDOVER_STEWARD_OVERRIDES_KV_KEY)
    );
    let mut agents_map: Map<String, Value> = db
        .query_single_readonly(&read_sql)
        .await
        .ok()
        .and_then(|qr| qr.rows.first().map(|r| cell_str(r, 0)))
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("agents").and_then(Value::as_object).cloned())
        .unwrap_or_default();

    let clean_actor = if actor.trim().is_empty() {
        "console-operator"
    } else {
        actor.trim()
    };
    let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
    let effective_sla = if clean_sla.is_empty() {
        String::from("15분 내 2차 호출")
    } else {
        clean_sla
    };
    agents_map.insert(
        canonical_agent.to_string(),
        json!({
            "primary": clean_primary,
            "backup": clean_backup,
            "sla": effective_sla,
            "updated_at": now_iso,
            "updated_by": clean_actor
        }),
    );

    let payload = json!({
        "schema_version": "fdai.stewardship-overrides.v1",
        "accountability_only": true,
        "grants_execution_authority": false,
        "updated_at": now_iso,
        "agents": Value::Object(agents_map)
    });
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let idem_key = format!("agents-handover-steward:{canonical_agent}:{now_unix}");
    match db
        .execute_audited_kv_mutation(
            HANDOVER_STEWARD_OVERRIDES_KV_KEY,
            &payload.to_string(),
            clean_actor,
            "agents.handover.steward_assign",
            &idem_key,
        )
        .await
    {
        Ok(_) => {
            let updated = fetch_handover_stewardship(db).await;
            (
                200,
                json!({
                    "ok": true,
                    "persisted": true,
                    "agent": canonical_agent,
                    "primary": clean_primary,
                    "backup": clean_backup,
                    "sla": effective_sla,
                    "updated_at": now_iso,
                    "grants_execution_authority": false,
                    "data": updated
                }),
            )
        }
        Err(err) => (
            500,
            json!({
                "ok": false,
                "error": "steward_persist_failed",
                "message": err.to_string(),
                "grants_execution_authority": false
            }),
        ),
    }
}

/// Most activity records one request returns.
pub const ACTIVITY_MAX_ROWS: usize = 1000;

/// What the activity list shows. Totals and the heatmap ignore `window_ms` and `limit`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ActivityScope<'a> {
    pub agent: Option<&'a str>,
    pub correlation_id: Option<&'a str>,
    pub limit: Option<usize>,
    /// `[from, to)` in epoch milliseconds: the time slot chosen on the heatmap.
    pub window_ms: Option<(i64, i64)>,
}

pub async fn fetch_activity(db: &DbHandle, scope: ActivityScope<'_>) -> Value {
    let ActivityScope {
        agent,
        correlation_id,
        limit,
        window_ms,
    } = scope;
    let lim = clamp_limit(limit, 120, ACTIVITY_MAX_ROWS);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ag) = agent.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(build_agent_where_clause(ag));
    }
    if let Some(cid) = correlation_id.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(format!("correlation_id = {}", pg_quote_literal(cid)));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let list_where = match window_ms {
        None => where_sql.clone(),
        Some(window) => {
            let (from, to): (i64, i64) = window;
            let slot = format!(
                "created_at >= to_timestamp({from} / 1000.0) AND created_at < to_timestamp({to} / 1000.0)"
            );
            if where_sql.is_empty() {
                format!("WHERE {slot}")
            } else {
                format!("{where_sql} AND {slot}")
            }
        }
    };
    let list_sql = format!(
        "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         COALESCE(entry_hash, ''), \
         COALESCE(entry->>'stage', ''), \
         COALESCE(entry->>'reason', ''), \
         COALESCE(entry->>'source', ''), \
         COALESCE(entry->>'tier', ''), \
         COALESCE(entry->>'t1_outcome', ''), \
         COALESCE(entry->>'resource_id', COALESCE(entry->>'target', '')), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
         COALESCE(entry::text, '{{}}') \
         FROM audit_log {list_where} \
         ORDER BY seq DESC LIMIT {lim}"
    );
    let total_sql = format!(
        "SELECT count(*), count(*) FILTER (WHERE created_at >= now() - interval '7 days'), \
         (SELECT (EXTRACT(EPOCH FROM created_at) * 1000)::bigint FROM audit_log ORDER BY seq ASC LIMIT 1) \
         FROM audit_log {where_sql}"
    );
    // The newest flows are among the newest records, so only their own records are counted.
    let corr_sql = "SELECT latest.correlation_id, flow.events, flow.last_at, latest.last_seq \
                    FROM (SELECT correlation_id, max(seq) AS last_seq \
                      FROM (SELECT correlation_id, seq FROM audit_log WHERE correlation_id <> '' \
                            ORDER BY seq DESC LIMIT 20000) AS newest \
                      GROUP BY correlation_id ORDER BY max(seq) DESC LIMIT 16) AS latest \
                    CROSS JOIN LATERAL (SELECT count(*) AS events, \
                      max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) AS last_at \
                      FROM audit_log one WHERE one.correlation_id = latest.correlation_id) AS flow \
                    ORDER BY latest.last_seq DESC";
    let heatmap_where = if clauses.is_empty() {
        String::from("WHERE created_at >= now() - interval '7 days'")
    } else {
        format!(
            "WHERE created_at >= now() - interval '7 days' AND {}",
            clauses.join(" AND ")
        )
    };
    let heatmap_sql = format!(
        "SELECT EXTRACT(ISODOW FROM created_at AT TIME ZONE 'UTC')::int AS dow, \
         (EXTRACT(HOUR FROM created_at AT TIME ZONE 'UTC')::int / 2) AS slot, \
         count(*) \
         FROM audit_log \
         {heatmap_where} \
         GROUP BY 1, 2 \
         ORDER BY 1, 2"
    );
    let heatmap_buckets_sql = format!(
        "SELECT to_char(date_trunc('hour', created_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') AS bucket_utc, \
         count(*) \
         FROM audit_log \
         {heatmap_where} \
         GROUP BY 1 \
         ORDER BY 1 ASC \
         LIMIT 200"
    );

    let (list_q, total_q, corr_q, hm_q, hm_buckets_q, (supp_events, _, inv_telemetry)) = tokio::join!(
        db.query_single_readonly(&list_sql),
        db.query_single_readonly(&total_sql),
        db.query_single_readonly(corr_sql),
        db.query_single_readonly(&heatmap_sql),
        db.query_single_readonly(&heatmap_buckets_sql),
        fetch_supplementary_activities_in(db, lim, None),
    );
    let (Ok(list_res), Ok(total_res)) = (list_q, total_q) else {
        return db.not_measured("agents", "/api/v1/agents/activity", "postgres_unreachable");
    };

    let mut total_matching = total_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);
    let mut total_7d_matching = total_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 1))
        .unwrap_or(0);

    let activity_cids: BTreeSet<String> = list_res
        .rows
        .iter()
        .map(|r| cell_str(r, 1))
        .filter(|cid| !cid.is_empty())
        .collect();
    let corr_enrichment = fetch_correlation_enrichment_for(db, &activity_cids).await;

    let mut uncorrelated_count: usize = 0;
    let mut items: Vec<Value> = list_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
            if cid.is_empty() {
                uncorrelated_count += 1;
            }
            let actor = cell_str(row, 2);
            let action_kind = cell_str(row, 3);
            let attributed_agent = attribute_pantheon_agent(&actor, &action_kind);
            let entry_raw = cell_str(row, 14);
            let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
            let mut ctx = extract_entry_event_context(&parsed);
            if !cid.is_empty() {
                if let Some(overlay) = corr_enrichment.get(&cid) {
                    merge_event_context(&mut ctx, overlay);
                }
            }
            let target_col = cell_str(row, 11);
            if ctx.target_resource_name.is_empty() && !target_col.is_empty() {
                ctx.target_resource_name = extract_resource_name(&target_col);
            }
            if ctx.target_resource_ref.is_empty() && !target_col.is_empty() {
                ctx.target_resource_ref = target_col.clone();
            }
            let decision = first_json_str(
                &parsed,
                &[
                    &["decision"],
                    &["verdict", "decision"],
                    &["verdict", "outcome"],
                    &["outcome"],
                    &["t1_outcome"],
                ],
            );
            let summary = first_json_str(
                &parsed,
                &[
                    &["summary"],
                    &["message"],
                    &["rationale"],
                    &["explanation"],
                    &["detail"],
                ],
            );
            let resource_type = first_json_str(
                &parsed,
                &[
                    &["resource_type"],
                    &["target_resource_type"],
                    &["object_type"],
                ],
            );
            let event_type = first_json_str(
                &parsed,
                &[&["event_type"], &["signal_type"], &["trigger_type"]],
            );
            let event_id = first_json_str(&parsed, &[&["event_id"], &["id"]]);
            let duration_ms = first_json_i64(&parsed, &["duration_ms", "latency_ms", "elapsed_ms"]);
            let inputs = extract_kv_pairs(
                parsed.get("inputs").or_else(|| parsed.get("input")),
                10,
                &[],
            );
            let outputs = extract_kv_pairs(
                parsed.get("outputs").or_else(|| parsed.get("output")),
                10,
                &[],
            );
            let conversation = extract_conversation_turns(&parsed);
            let entry_fields = extract_kv_pairs(
                Some(&parsed),
                16,
                &[
                    "inputs",
                    "input",
                    "outputs",
                    "output",
                    "conversation",
                    "messages",
                    "turns",
                    "correlation_id",
                    "entry_hash",
                    "previous_hash",
                ],
            );
            json!({
                "seq": cell_i64(row, 0),
                "correlation_id": cid,
                "actor": actor,
                "canonical_agent": attributed_agent,
                "attributed": attributed_agent.is_some(),
                "action_kind": action_kind,
                "mode": cell_str(row, 4),
                "entry_hash": cell_str(row, 5),
                "stage": cell_str(row, 6),
                "reason": cell_str(row, 7),
                "source": cell_str(row, 8),
                "tier": cell_str(row, 9),
                "outcome": cell_str(row, 10),
                "decision": opt_nonempty(&decision),
                "summary": opt_nonempty(&summary),
                "duration_ms": duration_ms,
                "resource_type": opt_nonempty(&resource_type),
                "event_type": opt_nonempty(&event_type),
                "event_id": opt_nonempty(&event_id),
                "inputs": inputs,
                "outputs": outputs,
                "conversation": conversation,
                "entry_fields": entry_fields,
                "target": target_col,
                "target_resource_name": opt_nonempty(&ctx.target_resource_name),
                "target_resource_ref": opt_nonempty(&ctx.target_resource_ref),
                "rule_id": opt_nonempty(&ctx.rule_id),
                "remediation_action": opt_nonempty(&ctx.remediation_action),
                "severity": opt_nonempty(&ctx.severity),
                "incident_number": opt_nonempty(&ctx.incident_number),
                "incident_state": opt_nonempty(&ctx.incident_state),
                "created_at": cell_str(row, 12),
                "created_at_ms": cell_i64(row, 13)
            })
        })
        .collect();

    let agent_filter_norm = agent.map(str::trim).filter(|s| !s.is_empty());
    let corr_filter_norm = correlation_id.map(str::trim).filter(|s| !s.is_empty());

    let mut corr_map: BTreeMap<String, (i64, String, i64)> = BTreeMap::new();
    if let Ok(res) = corr_q {
        for row in &res.rows {
            let cid = cell_str(row, 0);
            if cid.is_empty() {
                continue;
            }
            corr_map.insert(
                cid,
                (
                    cell_i64(row, 1).unwrap_or(0),
                    cell_str(row, 2),
                    cell_i64(row, 3).unwrap_or(0),
                ),
            );
        }
    }

    let mut grid: [[i64; 12]; 7] = [[0; 12]; 7];
    if let Ok(hm_res) = hm_q {
        for row in &hm_res.rows {
            let dow = cell_i64(row, 0).unwrap_or(0);
            let slot = cell_i64(row, 1).unwrap_or(-1);
            let cnt = cell_i64(row, 2).unwrap_or(0);
            if (1..=7).contains(&dow) && (0..12).contains(&slot) {
                if let (Ok(di), Ok(si)) = (usize::try_from(dow - 1), usize::try_from(slot)) {
                    grid[di][si] = cnt;
                }
            }
        }
    }
    let mut bucket_map: BTreeMap<String, i64> = BTreeMap::new();
    if let Ok(res) = hm_buckets_q {
        for row in &res.rows {
            let b = cell_str(row, 0);
            let c = cell_i64(row, 1).unwrap_or(0);
            if !b.is_empty() {
                *bucket_map.entry(b).or_insert(0) += c;
            }
        }
    }

    let supp_groups = fetch_supplementary_groups(db, &supp_events, corr_filter_norm).await;
    let mut first_record_ms = total_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 2))
        .unwrap_or(i64::MAX);
    for ms in supp_events.iter().map(|e| e.created_at_ms) {
        if ms > 0 {
            first_record_ms = first_record_ms.min(ms);
        }
    }
    for group in &supp_groups {
        if group.first_seen_ms > 0 {
            first_record_ms = first_record_ms.min(group.first_seen_ms);
        }
        if agent_filter_norm.is_some_and(|ag| !group.canonical_agent.eq_ignore_ascii_case(ag)) {
            continue;
        }
        total_matching = total_matching.saturating_add(group.count);
        total_7d_matching = total_7d_matching.saturating_add(group.count);
        if !group.hour_bucket_utc.is_empty() {
            *bucket_map.entry(group.hour_bucket_utc.clone()).or_insert(0) += group.count;
        }
        if (1..=7).contains(&group.dow) && (0..12).contains(&group.slot) {
            if let (Ok(di), Ok(si)) = (usize::try_from(group.dow - 1), usize::try_from(group.slot))
            {
                grid[di][si] = grid[di][si].saturating_add(group.count);
            }
        }
    }
    let list_events = match window_ms {
        Some(window) => {
            fetch_supplementary_activities_in(db, lim, Some(window))
                .await
                .0
        }
        None => supp_events,
    };
    for ev in &list_events {
        if !ev.correlation_id.is_empty() {
            let entry = corr_map
                .entry(ev.correlation_id.clone())
                .or_insert_with(|| (0_i64, String::new(), 0_i64));
            entry.0 = entry.0.saturating_add(1);
            if ev.created_at > entry.1 {
                entry.1 = ev.created_at.clone();
            }
            if ev.seq > entry.2 {
                entry.2 = ev.seq;
            }
        }
        if let Some(ag) = agent_filter_norm {
            if !ev.canonical_agent.eq_ignore_ascii_case(ag) {
                continue;
            }
        }
        if let Some(cid) = corr_filter_norm {
            if ev.correlation_id != cid {
                continue;
            }
        }
        if ev.correlation_id.is_empty() {
            uncorrelated_count += 1;
        }
        items.push(ev.to_activity_json());
    }

    items.sort_by(|a, b| {
        let ta = a["created_at_ms"].as_i64().unwrap_or(0);
        let tb = b["created_at_ms"].as_i64().unwrap_or(0);
        tb.cmp(&ta).then_with(|| {
            b["seq"]
                .as_i64()
                .unwrap_or(0)
                .cmp(&a["seq"].as_i64().unwrap_or(0))
        })
    });
    items.truncate(lim);

    let mut corr_rows: Vec<(String, i64, String, i64)> = corr_map
        .into_iter()
        .map(|(cid, (cnt, last_seen, seq))| (cid, cnt, last_seen, seq))
        .collect();
    corr_rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.3.cmp(&a.3)));
    corr_rows.truncate(24);
    let correlations: Vec<Value> = corr_rows
        .into_iter()
        .map(|(cid, cnt, last_seen, seq)| {
            json!({
                "correlation_id": cid,
                "event_count": cnt,
                "last_seen_at": last_seen,
                "latest_seq": seq
            })
        })
        .collect();

    let heatmap_buckets: Vec<Value> = bucket_map
        .into_iter()
        .map(|(bucket_utc, count)| {
            json!({
                "bucket_utc": bucket_utc,
                "count": count
            })
        })
        .collect();
    let mut active_slots = 0_usize;
    for row in &grid {
        for &v in row {
            if v > 0 {
                active_slots += 1;
            }
        }
    }
    let heatmap_rows: Vec<Vec<i64>> = grid.iter().map(|r| r.to_vec()).collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "total_matching": total_matching,
        "total_7d_matching": total_7d_matching,
        "uncorrelated_count": uncorrelated_count,
        "activity_label": activity_label_7d(total_7d_matching),
        "returned": items.len(),
        "list_max": ACTIVITY_MAX_ROWS,
        "first_record_at_ms": if first_record_ms == i64::MAX { Value::Null } else { json!(first_record_ms) },
        "items": items,
        "correlations": correlations,
        "heatmap_active_slots": active_slots,
        "heatmap": heatmap_rows,
        "heatmap_buckets": heatmap_buckets,
        "inventory_telemetry": inv_telemetry
    })
}

pub async fn fetch_skills(db: &DbHandle) -> Value {
    let at_key = pg_quote_literal("operator-projection:workflow:workflow.action-type-list");
    let at_sql = format!(
        "SELECT value::text, \
         COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM state_kv WHERE key = {at_key} LIMIT 1"
    );
    let wf_sql = "SELECT definition_id, workflow_name, workflow_version, \
                  COALESCE(origin, ''), COALESCE(visibility, ''), COALESCE(lifecycle, ''), \
                  COALESCE(owner_ref, ''), COALESCE(definition_hash, ''), \
                  COALESCE(resolved_action_versions::text, '{}'), \
                  COALESCE(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                  FROM workflow_definition \
                  ORDER BY workflow_name ASC \
                  LIMIT 100";

    let (at_q, wf_q) = tokio::join!(
        db.query_single_readonly(&at_sql),
        db.query_single_readonly(wf_sql),
    );
    let (Ok(at_res), Ok(wf_res)) = (at_q, wf_q) else {
        return db.not_measured("agents", "/api/v1/agents/skills", "postgres_unreachable");
    };

    let (action_types, action_types_revision, action_types_updated_at) =
        if let Some(row) = at_res.rows.first() {
            let raw = cell_str(row, 0);
            let updated = cell_str(row, 1);
            match serde_json::from_str::<Value>(&raw) {
                Ok(parsed) => {
                    let list = parsed
                        .get("action_types")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let rev = parsed.get("_revision").cloned().unwrap_or(Value::Null);
                    (list, rev, updated)
                }
                Err(_) => (Vec::new(), Value::Null, updated),
            }
        } else {
            (Vec::new(), Value::Null, String::new())
        };

    let workflows: Vec<Value> = wf_res
        .rows
        .iter()
        .map(|row| {
            let resolved_raw = cell_str(row, 8);
            let resolved_actions =
                serde_json::from_str::<Value>(&resolved_raw).unwrap_or_else(|_| json!({}));
            json!({
                "definition_id": cell_str(row, 0),
                "workflow_name": cell_str(row, 1),
                "workflow_version": cell_str(row, 2),
                "origin": cell_str(row, 3),
                "visibility": cell_str(row, 4),
                "lifecycle": cell_str(row, 5),
                "owner_ref": cell_str(row, 6),
                "definition_hash": cell_str(row, 7),
                "resolved_action_versions": resolved_actions,
                "created_at": cell_str(row, 9),
                "read_only_boundary": true,
                "authority_escalation": "not_applicable"
            })
        })
        .collect();

    if action_types.is_empty() && workflows.is_empty() {
        return db.not_measured("agents", "/api/v1/agents/skills", "skills_catalog_empty");
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "read_only_boundary": true,
        "authority_escalation": "not_applicable",
        "grants_execution_authority": false,
        "workflow_count": workflows.len(),
        "action_type_count": action_types.len(),
        "action_types_revision": action_types_revision,
        "action_types_updated_at": action_types_updated_at,
        "workflows": workflows,
        "action_types": action_types
    })
}

pub async fn fetch_capabilities(db: &DbHandle) -> Value {
    let key = pg_quote_literal("operator-projection:operations:capabilities");
    let sql = format!(
        "SELECT value::text, \
         COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM state_kv WHERE key = {key} LIMIT 1"
    );

    let Ok(res) = db.query_single_readonly(&sql).await else {
        return db.not_measured(
            "agents",
            "/api/v1/agents/capabilities",
            "postgres_unreachable",
        );
    };
    let Some(row) = res.rows.first() else {
        return db.not_measured(
            "agents",
            "/api/v1/agents/capabilities",
            "capabilities_projection_not_found",
        );
    };
    let raw = cell_str(row, 0);
    let updated_at = cell_str(row, 1);
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return db.not_measured(
            "agents",
            "/api/v1/agents/capabilities",
            "capabilities_projection_invalid_json",
        );
    };

    let caps = parsed
        .get("capabilities")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut mutating_count = 0_usize;
    for cap in &caps {
        let cat = cap
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("other")
            .to_string();
        let entry = category_counts.entry(cat).or_insert(0);
        *entry += 1;
        let side_effect = cap
            .get("side_effect_class")
            .and_then(Value::as_str)
            .unwrap_or("read");
        if matches!(
            side_effect.to_ascii_lowercase().as_str(),
            "execute" | "approve" | "mutate" | "write"
        ) {
            mutating_count += 1;
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "projection_key": "operator-projection:operations:capabilities",
        "updated_at": updated_at,
        "catalog_source": parsed.get("source").cloned().unwrap_or_else(|| json!("default-capability-catalog")),
        "revision": parsed.get("_revision").cloned().unwrap_or(Value::Null),
        "count": caps.len(),
        "mutating_count": mutating_count,
        "execution_eligibility": false,
        "grants_execution_authority": false,
        "category_counts": category_counts,
        "capabilities": caps
    })
}

pub async fn fetch_stream_snapshot(db: &DbHandle) -> Value {
    let started = Instant::now();
    let summary_sql = "SELECT count(*), COALESCE(max(seq), 0), \
                       COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') \
                       FROM audit_log";
    let recent_sql = "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
                      to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                      (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
                      COALESCE(entry_hash, ''), \
                      COALESCE(entry->>'stage', ''), \
                      COALESCE(entry->>'reason', ''), \
                      COALESCE(entry->>'source', ''), \
                      COALESCE(entry->>'tier', ''), \
                      COALESCE(entry->>'t1_outcome', ''), \
                      COALESCE(entry->>'resource_id', COALESCE(entry->>'target', '')), \
                      COALESCE(entry::text, '{}') \
                      FROM audit_log ORDER BY seq DESC LIMIT 16";

    let (sum_q, rec_q, (supp_events, supp_total_7d, inv_telemetry)) = tokio::join!(
        db.query_single_readonly(summary_sql),
        db.query_single_readonly(recent_sql),
        fetch_supplementary_activities(db),
    );
    let (Ok(sum_res), Ok(rec_res)) = (sum_q, rec_q) else {
        return db.not_measured("agents", "/api/v1/agents/stream", "postgres_unreachable");
    };
    let stream_cids: BTreeSet<String> = rec_res
        .rows
        .iter()
        .map(|r| cell_str(r, 1))
        .filter(|cid| !cid.is_empty())
        .collect();
    let corr_enrichment = fetch_correlation_enrichment_for(db, &stream_cids).await;
    let db_latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let sr = sum_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let extra_total = supp_total_7d.max(i64::try_from(supp_events.len()).unwrap_or(0));
    let total_events = cell_i64(sr, 0).unwrap_or(0).saturating_add(extra_total);
    let mut latest_seq = cell_i64(sr, 1).unwrap_or(0);
    let mut latest_audit_at = cell_str(sr, 2);

    let mut recent: Vec<Value> = rec_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
            let actor = cell_str(row, 2);
            let action_kind = cell_str(row, 3);
            let attributed_agent = attribute_pantheon_agent(&actor, &action_kind);
            let entry_raw = cell_str(row, 14);
            let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
            let mut ctx = extract_entry_event_context(&parsed);
            if !cid.is_empty() {
                if let Some(overlay) = corr_enrichment.get(&cid) {
                    merge_event_context(&mut ctx, overlay);
                }
            }
            let target_col = cell_str(row, 13);
            if ctx.target_resource_name.is_empty() && !target_col.is_empty() {
                ctx.target_resource_name = extract_resource_name(&target_col);
            }
            if ctx.target_resource_ref.is_empty() && !target_col.is_empty() {
                ctx.target_resource_ref = target_col.clone();
            }
            json!({
                "seq": cell_i64(row, 0),
                "correlation_id": cid,
                "actor": actor,
                "canonical_agent": attributed_agent,
                "attributed": attributed_agent.is_some(),
                "action_kind": action_kind,
                "mode": cell_str(row, 4),
                "created_at": cell_str(row, 5),
                "created_at_ms": cell_i64(row, 6),
                "entry_hash": cell_str(row, 7),
                "stage": cell_str(row, 8),
                "reason": cell_str(row, 9),
                "source": cell_str(row, 10),
                "tier": cell_str(row, 11),
                "outcome": cell_str(row, 12),
                "target": target_col,
                "target_resource_name": opt_nonempty(&ctx.target_resource_name),
                "target_resource_ref": opt_nonempty(&ctx.target_resource_ref),
                "rule_id": opt_nonempty(&ctx.rule_id),
                "remediation_action": opt_nonempty(&ctx.remediation_action),
                "severity": opt_nonempty(&ctx.severity),
                "incident_number": opt_nonempty(&ctx.incident_number),
                "incident_state": opt_nonempty(&ctx.incident_state)
            })
        })
        .collect();

    for ev in supp_events.iter().take(16) {
        if ev.created_at > latest_audit_at {
            latest_audit_at = ev.created_at.clone();
        }
        if ev.seq > latest_seq {
            latest_seq = ev.seq;
        }
        recent.push(ev.to_activity_json());
    }
    recent.sort_by(|a, b| {
        let ta = a["created_at_ms"].as_i64().unwrap_or(0);
        let tb = b["created_at_ms"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });
    recent.truncate(16);

    // Only mark agents observed within the last 24h as currently live-active so stale days-old
    // audit bursts never mechanically lock the constellation focus rings.
    let now_ms = now_epoch_ms();
    let mut active_agents: BTreeSet<String> = BTreeSet::new();
    for item in &recent {
        let ts_ms = item["created_at_ms"].as_i64().unwrap_or(0);
        if ts_ms > 0 && now_ms.saturating_sub(ts_ms) <= RECENT_ACTIVE_WINDOW_MS {
            if let Some(nm) = item["canonical_agent"].as_str() {
                if !nm.is_empty() {
                    active_agents.insert(nm.to_string());
                }
            }
        }
    }
    let active_list: Vec<String> = active_agents.into_iter().collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "db_latency_ms": db_latency_ms,
        "audit_total": total_events,
        "latest_seq": latest_seq,
        "latest_audit_at": latest_audit_at,
        "active_agents_recent": active_list,
        "recent": recent,
        "inventory_telemetry": inv_telemetry
    })
}
