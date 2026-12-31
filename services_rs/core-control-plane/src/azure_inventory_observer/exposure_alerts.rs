// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells people when a resource becomes reachable from the internet.
//!
//! Every full read compares what is open with what was open before, so it does not matter whether a
//! resource was created open, a rule was added later, or an address was attached to an open network.
//! The first read of a subscription only takes note of what is already open, except for resources that
//! changed just now.
use super::public_exposure::{openings, Opening, Rows};
use super::*;
use crate::realtime_admin_alert_bridge::AdminAlertSignal;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_domain_core::subscription_security_shield::{
    propose_sub5m_exposure_containment, ArmPublicExposureDelta, HIGH_RISK_DELTA_PORTS,
};

const KNOWN_PREFIX: &str = "runtime:azure-inventory:exposure:v1:";
/// What is open in one subscription: the ways in by resource.
type Known = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Change {
    time: String,
    kind: String,
    by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NewExposure {
    id: String,
    openings: Vec<Opening>,
    change: Option<Change>,
}

/// The newest change of each resource that still exists.
fn newest_changes<'a>(rows: impl Iterator<Item = &'a Value>) -> HashMap<String, Change> {
    let mut newest: HashMap<String, Change> = HashMap::new();
    for row in rows {
        let field = |name: &str| row[name].as_str().map(str::trim).filter(|text| !text.is_empty());
        let (Some(id), Some(time)) = (field("targetResourceId"), field("changeTime")) else { continue };
        let kind = field("changeType").unwrap_or("Update").to_ascii_lowercase();
        if kind == "delete" || parse_iso8601_utc_ms(time).is_none() {
            continue;
        }
        let change = Change { time: time.to_string(), kind, by: field("changedBy").map(String::from) };
        let known = newest.entry(to_neutral_id(id)).or_insert_with(|| change.clone());
        if parse_iso8601_utc_ms(&known.time) < parse_iso8601_utc_ms(&change.time) {
            *known = change;
        }
    }
    newest
}

/// Returns what became open, and what is open now in every subscription that was read. A resource that
/// cannot be judged, or that is missing from a read that is not complete, stays as it was.
fn compare(
    rows: &[Value],
    before: &BTreeMap<String, Known>,
    changes: &HashMap<String, Change>,
    read_scopes: &BTreeSet<String>,
    is_complete: bool,
) -> (Vec<NewExposure>, BTreeMap<String, Known>) {
    let by_id: Rows<'_> = rows
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?.trim().to_ascii_lowercase(), row)))
        .collect();
    let mut now: BTreeMap<String, Known> = read_scopes.iter().map(|scope| (scope.clone(), Known::new())).collect();
    let mut told = Vec::new();
    let mut told_ids: BTreeSet<String> = BTreeSet::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut ids: Vec<&String> = by_id.keys().collect();
    ids.sort_unstable();
    // Addresses come last, because a rule that was just reported is not reported again for an address.
    ids.sort_by_key(|id| id.contains("/publicipaddresses/"));
    for arm_id in ids {
        let id = to_neutral_id(arm_id);
        let scope = id.split('/').next().unwrap_or("").to_string();
        let Some(known) = now.get_mut(&scope) else { continue };
        let first_read = !before.contains_key(&scope);
        let old = before.get(&scope).and_then(|known| known.get(&id));
        let Some(open) = openings(by_id[arm_id], &by_id) else {
            if let Some(old) = old {
                seen.insert(id.clone());
                known.insert(id, old.clone());
            }
            continue;
        };
        seen.insert(id.clone());
        let new: Vec<Opening> = open.iter().filter(|way| old.is_none_or(|old| !old.contains(&way.key))).cloned().collect();
        if !open.is_empty() {
            known.insert(id.clone(), open.into_iter().map(|way| way.key).collect());
        }
        let change = changes.get(&id).cloned();
        if new.is_empty() || (first_read && change.is_none()) {
            continue;
        }
        if new.iter().all(|way| way.through.iter().any(|group| told_ids.contains(group))) {
            continue;
        }
        told_ids.insert(arm_id.clone());
        told.push(NewExposure { id, openings: new, change });
    }
    if !is_complete {
        for (scope, known) in &mut now {
            for (id, ways) in before.get(scope).into_iter().flatten().filter(|(id, _)| !seen.contains(*id)) {
                known.insert(id.clone(), ways.clone());
            }
        }
    }
    (told, now)
}

/// The alert for one resource, with the containment that FDAI would propose. Nothing is changed.
fn alert(exposure: &NewExposure, now_iso: &str) -> Option<AdminAlertSignal> {
    let time = exposure.change.as_ref().map_or(now_iso, |change| change.time.as_str());
    let age_ms = parse_iso8601_utc_ms(now_iso)? - parse_iso8601_utc_ms(time)?;
    let is_open = |port: u16| exposure.openings.iter().flat_map(|way| &way.ports).any(|(from, to)| (*from..=*to).contains(&port));
    let proposal = propose_sub5m_exposure_containment(&[ArmPublicExposureDelta {
        neutral_resource_id: exposure.id.clone(),
        scope_prefix: exposure.id.split('/').next().unwrap_or("").to_string(),
        change_type: exposure.change.as_ref().map_or("update", |change| change.kind.as_str()).to_string(),
        change_time_iso: time.to_string(),
        detected_latency_secs: age_ms.max(0).unsigned_abs() / 1_000,
        public_access_enabled: true,
        exposed_ports: HIGH_RISK_DELTA_PORTS.iter().copied().filter(|port| is_open(*port)).collect(),
    }])
    .pop()?;
    let name = exposure.id.rsplit('/').next().unwrap_or("resource");
    let minute = time.get(..16).unwrap_or(time).replace('T', " ");
    let by = exposure.change.as_ref().and_then(|change| change.by.as_deref());
    let ways = |pick: fn(&Opening) -> &str| exposure.openings.iter().map(pick).collect::<Vec<_>>().join(" | ");
    let is_changed = exposure.change.is_some();
    let korean = [
        Some(ways(|way| &way.korean)),
        Some(format!("{}(UTC): {minute}", if is_changed { "변경 시각" } else { "확인 시각" })),
        by.map(|by| format!("실행 계정: {by}")),
    ];
    let english = [
        Some(ways(|way| &way.english)),
        Some(format!("{} at {minute} UTC", if is_changed { "Changed" } else { "Seen" })),
        by.map(|by| format!("by {by}")),
        Some(format!("resource: {}", exposure.id)),
    ];
    let keys = exposure.openings.iter().map(|way| way.key.as_str()).collect::<Vec<_>>().join("\n");
    let change = exposure.change.as_ref().map_or("", |change| change.time.as_str());
    Some(AdminAlertSignal {
        dedup_key: format!("exposure:{}:{}", exposure.id, &sha256_hex(format!("{keys}|{change}").as_bytes())[..12]),
        source: String::from("azure_inventory_observer_easm_sub5m"),
        severity: String::from("high"),
        scope: proposal.scope_prefix,
        title: format!("Open to the internet: {name}"),
        body: english.into_iter().flatten().collect::<Vec<_>>().join(" | "),
        korean: Some((format!("공개로 노출됨: {name}"), korean.into_iter().flatten().collect::<Vec<_>>().join(" | "))),
        recommended_action: proposal.action_type,
        target: String::new(),
        requires_hil_approval: true,
    })
}

async fn load(client: &mut PgWireClient) -> Result<BTreeMap<String, Known>, String> {
    let sql = format!("SELECT key, value::text FROM state_kv WHERE starts_with(key, {})", pg_quote_literal(KNOWN_PREFIX));
    let mut known = BTreeMap::new();
    for row in client.simple_query(&sql).await?.rows {
        let cell = |column: usize| row.get(column).cloned().flatten();
        let (Some(key), Some(value)) = (cell(0), cell(1)) else { continue };
        let ways = serde_json::from_str(&value).map_err(|err| format!("{key} is not readable: {err}"))?;
        known.insert(key[KNOWN_PREFIX.len()..].to_string(), ways);
    }
    Ok(known)
}

async fn store(client: &mut PgWireClient, before: &BTreeMap<String, Known>, now: &BTreeMap<String, Known>) -> Result<(), String> {
    for (scope, known) in now.iter().filter(|(scope, known)| before.get(*scope) != Some(*known)) {
        client
            .simple_query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                pg_quote_literal(&format!("{KNOWN_PREFIX}{scope}")),
                pg_quote_literal(&json!(known).to_string())
            ))
            .await?;
    }
    Ok(())
}

/// Judges one full read and tells what became open. People are told before it is stored, so a stop in
/// between repeats an alert and loses none.
pub(super) async fn tell_new_exposures<'a>(
    pg_cfg: &PgConnectionConfig,
    rows: &[Value],
    changes: impl Iterator<Item = &'a Value>,
    read_scopes: &BTreeSet<String>,
    is_complete: bool,
    now_iso: &str,
) -> Result<usize, String> {
    let mut client = PgWireClient::checkout_pooled(pg_cfg).await?;
    let result = async {
        let before = load(&mut client).await?;
        let (told, now) = compare(rows, &before, &newest_changes(changes), read_scopes, is_complete);
        let alerts: Vec<AdminAlertSignal> = told.iter().filter_map(|exposure| alert(exposure, now_iso)).collect();
        if !alerts.is_empty() {
            let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&alerts);
        }
        store(&mut client, &before, &now).await?;
        Ok(alerts.len())
    }
    .await;
    PgWireClient::checkin_pooled(pg_cfg, client).await;
    result
}

#[cfg(test)]
#[path = "exposure_alerts_tests.rs"]
mod tests;
