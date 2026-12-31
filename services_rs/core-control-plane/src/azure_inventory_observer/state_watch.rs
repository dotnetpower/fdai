// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads only the state of the resources, every few seconds.
//!
//! The deep lane reads everything about every resource, so it takes longer the more subscriptions there
//! are. This lane asks Azure Resource Graph one small question for all subscriptions: the resources that
//! can be started and stopped, and every resource whose last deployment did not succeed. It compares the
//! answer with what it saw before and touches the database only for what changed.
//!
//! Replicas of Resource Graph disagree for some seconds after a change. A difference is therefore read a
//! second time before it is stored: from the virtual machine itself, or from Resource Graph again.

use super::cycle_lock::{CycleLock, STATE_LOCK};
use super::part1_resourcetyperule::raw_props_digest;
use super::*;
use futures_util::StreamExt as _;

/// When each subscription was last asked for the state of its resources, and what changed lately.
pub(super) const STATE_READ_KV_KEY: &str = "inventory-observer:state-read";

const DEFAULT_INTERVAL_SECS: u64 = 15;
const INTERVAL_RANGE_SECS: std::ops::RangeInclusive<u64> = 10..=120;
/// Pause while something is starting or stopping, so that its end is seen soon.
const MOVING_INTERVAL: Duration = Duration::from_secs(5);
/// How long a resource may be moving before the lane goes back to its normal pace.
const MOVING_FOR: Duration = Duration::from_secs(180);
const LONGEST_PAUSE: Duration = Duration::from_secs(120);
/// Each page beyond the first asks for this much more time between two reads.
/// Azure allows 15 questions within 5 seconds, and the deep lane asks at the same time.
const PAUSE_PER_PAGE: Duration = Duration::from_secs(2);
/// Up to so many pages the faster pace of a moving resource stays far below that limit.
const PAGES_WHILE_MOVING: usize = 3;
const SECOND_READ_AFTER: Duration = Duration::from_secs(2);
const MAX_DIRECT_READS: usize = 30;
const DIRECT_READS_AT_ONCE: usize = 6;
const IDS_PER_QUERY: usize = 200;
/// How long the deep lane must not undo a change of this lane with an older answer.
const RECENT_MS: i64 = 60_000;
const KEEP_RECENT_MS: i64 = 600_000;

/// Types that report whether they run, beside the result of their last deployment.
const TYPES_THAT_RUN: &[&str] = &[
    "microsoft.compute/virtualmachines",
    "microsoft.containerservice/managedclusters",
    "microsoft.dbforpostgresql/flexibleservers",
    "microsoft.dbformysql/flexibleservers",
    "microsoft.web/sites",
    "microsoft.web/sites/slots",
    "microsoft.app/containerapps",
    "microsoft.sql/servers/databases",
    "microsoft.sql/managedinstances",
    "microsoft.network/applicationgateways",
    "microsoft.kusto/clusters",
];
const VIRTUAL_MACHINE: &str = "microsoft.compute/virtualmachines";
/// Properties that [`extract_observed_state`] reads.
const STATE_KEYS: &[&str] = &[
    "provisioningState", "powerState", "extended", "instanceView", "runningStatus", "runningState",
    "operationalState", "state", "status",
];

/// What the lane knew after its last read.
#[derive(Default)]
pub(super) struct SeenStates {
    /// Provider id in lower case and its state as stored.
    states: HashMap<String, String>,
    moving_since: HashMap<String, Instant>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct StateReport {
    pub(super) changed: Vec<String>,
    pub(super) pages: usize,
}

fn interval() -> Duration {
    let secs = fdai_contracts::runtime_settings::var("FDAI_AZURE_STATE_OBSERVE_INTERVAL_SECS")
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_INTERVAL_SECS)
        .clamp(*INTERVAL_RANGE_SECS.start(), *INTERVAL_RANGE_SECS.end());
    Duration::from_secs(secs)
}

fn projection() -> String {
    let fields: Vec<String> = STATE_KEYS.iter().map(|key| format!("'{key}', properties.{key}")).collect();
    format!("project id, type, subscriptionId, resourceGroup, properties = pack({})", fields.join(", "))
}

fn states_kql() -> String {
    let types: Vec<String> = TYPES_THAT_RUN.iter().map(|kind| format!("'{kind}'")).collect();
    // The subscriptions show which of them answered. One without access is left out without an error.
    format!(
        "Resources | where type in~ ({}) or tostring(properties.provisioningState) !in~ ('', 'Succeeded') \
         | {} | union (ResourceContainers | where type =~ 'microsoft.resources/subscriptions' \
         | project id, type, subscriptionId)",
        types.join(", "),
        projection()
    )
}

fn by_id_kql(ids: &[String]) -> String {
    let ids: Vec<String> = ids.iter().map(|id| format!("'{}'", id.replace(['\'', '\\'], ""))).collect();
    format!("Resources | where id in~ ({}) | {}", ids.join(", "), projection())
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("").trim()
}

/// The state as it is stored. A failed deployment counts even while the resource runs.
fn state_of(properties: &Value) -> String {
    let state = extract_observed_state(properties).unwrap_or_default();
    let failed = properties["provisioningState"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("failed"));
    if failed { format!("{state}|failed") } else { state }
}

fn is_moving(state: &str) -> bool {
    let state = state.to_ascii_lowercase();
    ["starting", "stopping", "deallocating", "updating", "creating", "deleting", "provisioning", "inprogress", "scaling", "restarting"]
        .iter()
        .any(|word| state.strip_prefix("powerstate/").unwrap_or(&state).starts_with(word))
}

/// Puts the state fields of `read` into a stored record and leaves everything else as it is.
fn with_state(stored: &Value, read: &Value) -> Option<Value> {
    let mut envelope = stored.clone();
    let inner = envelope["properties"].as_object_mut()?;
    let truncated = inner.get("_truncated") == Some(&json!(true));
    let has_properties = inner.get("properties").and_then(Value::as_object).is_some_and(|p| !p.is_empty());
    // A new resource waits for the deep lane, and a record cut to its name has no place for a state.
    if !has_properties && !(truncated && inner.contains_key("state")) {
        return None;
    }
    let read = super::hidden_values::without_secrets(read);
    match extract_observed_state(&read) {
        Some(state) => {
            inner.insert(String::from("state"), json!(state));
            inner.insert(String::from("status"), json!(state));
        }
        None => {
            inner.remove("state");
            inner.remove("status");
        }
    }
    if has_properties {
        let mut properties = inner["properties"].clone();
        let fields = properties.as_object_mut()?;
        for key in STATE_KEYS {
            match read.get(*key).filter(|value| !value.is_null()) {
                Some(value) => fields.insert(String::from(*key), value.clone()),
                None => fields.remove(*key),
            };
        }
        // The same digest as of a full read, so the deep lane finds nothing more to change.
        let digest = raw_props_digest(
            &properties,
            inner.get("zones"),
            inner.get("identity_principal_id").and_then(Value::as_str),
        );
        inner.insert(String::from("properties"), properties);
        if !truncated {
            inner.insert(String::from("_raw_props_sha256"), json!(digest));
        }
    }
    Some(envelope)
}

struct Difference {
    provider_id: String,
    neutral_id: String,
    kind: String,
    /// The state fields that Azure returned.
    read: Value,
    /// Whether this is already the second answer.
    second_read: bool,
}

impl Difference {
    fn of(row: &Value) -> Self {
        let id = text(row, "id");
        Self {
            provider_id: id.to_ascii_lowercase(),
            neutral_id: to_neutral_id(id),
            kind: text(row, "type").to_ascii_lowercase(),
            read: row["properties"].clone(),
            second_read: false,
        }
    }

    fn is_vm(&self) -> bool {
        self.kind == VIRTUAL_MACHINE
    }
}

impl SeenStates {
    fn remember(&mut self, found: &Difference) {
        let state = state_of(&found.read);
        if is_moving(&state) {
            self.moving_since.entry(found.provider_id.clone()).or_insert_with(Instant::now);
        } else {
            self.moving_since.remove(&found.provider_id);
        }
        self.states.insert(found.provider_id.clone(), state);
    }

    /// The time from the start of one read to the start of the next one.
    fn pause(&self, pages: usize) -> Duration {
        let moving = self.moving_since.values().any(|since| since.elapsed() < MOVING_FOR);
        if moving && pages <= PAGES_WHILE_MOVING {
            return MOVING_INTERVAL;
        }
        let more = u32::try_from(pages.saturating_sub(1)).unwrap_or(u32::MAX);
        (interval() + PAUSE_PER_PAGE.saturating_mul(more)).min(LONGEST_PAUSE.max(interval()))
    }
}

/// A stored change.
struct Change {
    neutral_id: String,
    neutral_type: String,
    scope: String,
    state: String,
}

async fn stored_rows(client: &mut PgWireClient, ids: &[String], lock: bool) -> Result<HashMap<String, Value>, String> {
    let mut rows = HashMap::new();
    for chunk in ids.chunks(IDS_PER_QUERY) {
        let list: Vec<String> = chunk.iter().map(|id| pg_quote_literal(id)).collect();
        let sql = format!(
            "SELECT id, properties::text FROM ontology_resource WHERE object_type = 'Resource' AND id IN ({}) ORDER BY id{}",
            list.join(", "),
            if lock { " FOR UPDATE" } else { "" }
        );
        for row in client.simple_query(&sql).await?.rows {
            let (Some(Some(id)), Some(Some(raw))) = (row.first(), row.get(1)) else { continue };
            if let Ok(envelope) = serde_json::from_str(raw) {
                rows.insert(id.clone(), envelope);
            }
        }
    }
    Ok(rows)
}

fn stored_state(envelope: &Value) -> String {
    let inner = &envelope["properties"];
    let state = inner["state"].as_str().unwrap_or("");
    let failed = inner["properties"]["provisioningState"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("failed"));
    if failed { format!("{state}|failed") } else { String::from(state) }
}

/// Resources that this lane changed during the last minute, with the time of the change.
pub(super) async fn recently_changed(client: &mut PgWireClient, since_ms: i64) -> BTreeSet<String> {
    let sql = format!(
        "SELECT r.key FROM state_kv k, jsonb_each_text(COALESCE(k.value->'recent', '{{}}'::jsonb)) r \
         WHERE k.key = {} AND r.value::bigint >= {}",
        pg_quote_literal(STATE_READ_KV_KEY),
        since_ms - RECENT_MS
    );
    let found = client.simple_query(&sql).await.map(|result| result.rows).unwrap_or_default();
    found.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect()
}

impl AzureInventoryObserverState {
    pub(super) fn spawn_state_watch(&self) {
        let state = self.clone();
        crate::keep_running::keep_running("azure-state-watch", move || {
            let state = state.clone();
            async move {
                let mut seen = SeenStates::default();
                let mut failures = 0_u32;
                loop {
                    let started = Instant::now();
                    let pause = match state.watch_states_once(&mut seen).await {
                        Ok(report) => {
                            failures = 0;
                            let report = report.unwrap_or_default();
                            if !report.changed.is_empty() {
                                eprintln!("[azure-state-watch] {} resource state(s) changed", report.changed.len());
                            }
                            seen.pause(report.pages)
                        }
                        Err(error) => {
                            let summary = super::outcome::ObserverFailure::classify(&error).summary();
                            if failures == 0 {
                                eprintln!("[azure-state-watch] states not read: {summary}");
                            }
                            failures = failures.saturating_add(1);
                            (interval() * 2_u32.saturating_pow(failures.min(4))).min(LONGEST_PAUSE)
                        }
                    };
                    let rest = pause.saturating_sub(started.elapsed()).max(Duration::from_secs(1));
                    tokio::time::sleep(rest).await;
                }
            }
        });
    }

    /// One read. `None` when another process does this work.
    pub(super) async fn watch_states_once(&self, seen: &mut SeenStates) -> Result<Option<StateReport>, String> {
        let dsn = self.config.database_url.as_deref().ok_or("no database is configured")?;
        let Some(lock) = CycleLock::try_acquire(dsn, STATE_LOCK).await? else {
            seen.states.clear();
            return Ok(None);
        };
        let result = self.watch_states_locked(seen, dsn).await;
        lock.release().await;
        result.map(Some)
    }

    async fn read_by_id(
        &self,
        arm_base: &str,
        token: &str,
        subscriptions: &[String],
        ids: &[String],
    ) -> Result<Vec<Value>, String> {
        let mut rows = Vec::new();
        for chunk in ids.chunks(IDS_PER_QUERY) {
            rows.extend(query_arg_paginated(arm_base, token, subscriptions, &by_id_kql(chunk)).await?.rows);
        }
        Ok(rows)
    }

    /// Keeps the differences that a second read shows as well.
    async fn confirm(
        &self,
        arm_base: &str,
        token: &str,
        subscriptions: &[String],
        differs: Vec<Difference>,
    ) -> Result<Vec<Difference>, String> {
        let (mut confirmed, rest): (Vec<_>, Vec<_>) = differs.into_iter().partition(|found| found.second_read);
        let (machines, mut others): (Vec<_>, Vec<_>) = rest.into_iter().partition(Difference::is_vm);
        if machines.len() > MAX_DIRECT_READS {
            others.extend(machines);
        } else {
            let asked = futures_util::stream::iter(machines.into_iter().map(|mut found| async move {
                let url = format!("{arm_base}{}/instanceView?api-version=2024-07-01", found.provider_id);
                match send_arm_json(Method::GET, &url, token, None).await {
                    Ok(view) => {
                        let power = view["statuses"]
                            .as_array()?
                            .iter()
                            .find(|status| text(status, "code").to_ascii_lowercase().starts_with("powerstate/"))?;
                        if !found.read["extended"]["instanceView"].is_object() {
                            found.read["extended"] = json!({"instanceView": {}});
                        }
                        found.read["extended"]["instanceView"]["powerState"] = json!({
                            "code": power["code"], "displayStatus": power["displayStatus"], "level": power["level"],
                        });
                        found.second_read = true;
                        Some(found)
                    }
                    // Without this right Resource Graph is asked again.
                    Err(_) => Some(found),
                }
            }))
            .buffer_unordered(DIRECT_READS_AT_ONCE)
            .filter_map(|found| async move { found })
            .collect::<Vec<_>>()
            .await;
            let (direct, again): (Vec<_>, Vec<_>) = asked.into_iter().partition(|found| found.second_read);
            confirmed.extend(direct);
            others.extend(again);
        }
        if !others.is_empty() {
            tokio::time::sleep(SECOND_READ_AFTER).await;
            let ids: Vec<String> = others.iter().map(|found| found.provider_id.clone()).collect();
            let second: HashMap<String, String> = self
                .read_by_id(arm_base, token, subscriptions, &ids)
                .await?
                .iter()
                .map(|row| (text(row, "id").to_ascii_lowercase(), state_of(&row["properties"])))
                .collect();
            confirmed.extend(others.into_iter().filter(|found| second.get(&found.provider_id) == Some(&state_of(&found.read))));
        }
        Ok(confirmed)
    }

    async fn watch_states_locked(&self, seen: &mut SeenStates, dsn: &str) -> Result<StateReport, String> {
        let arm_base = validate_arm_base_url(&self.config.arm_base_url, self.config.allow_loopback_test)?;
        let token = self.acquire_cached_arm_token(false).await?;
        let subscriptions = self.resolve_subscriptions(&arm_base, &token).await?;
        if subscriptions.is_empty() {
            return Err(String::from("no enabled Azure subscriptions"));
        }
        let read_at = current_unix_ms();
        let page = match query_arg_paginated(&arm_base, &token, &subscriptions, &states_kql()).await {
            // The next read asks with a new token.
            Err(error) if error.contains("ARM HTTP 401") => {
                self.acquire_cached_arm_token(true).await?;
                return Err(error);
            }
            other => other?,
        };
        let answered: BTreeSet<String> = page
            .rows
            .iter()
            .map(|row| scope_prefix_for_subscription(text(row, "subscriptionId")))
            .collect();
        let monitored: BTreeSet<String> = subscriptions.iter().map(|id| scope_prefix_for_subscription(id)).collect();
        let read_scopes: Vec<String> = subscriptions
            .iter()
            .map(|id| scope_prefix_for_subscription(id))
            .filter(|scope| page.complete && answered.contains(scope))
            .collect();
        let pages = page.rows.len().div_ceil(ARG_PAGE_SIZE).max(1);
        let specs = self.load_saved_scope_specs().await;
        let rows = super::filter_rows_by_scope_specs(page.rows, &specs);

        let mut now: HashMap<String, Value> = HashMap::new();
        for row in rows {
            if row["properties"].is_object() && !text(&row, "id").is_empty() {
                now.insert(text(&row, "id").to_ascii_lowercase(), row);
            }
        }
        let mut open: Vec<Difference> = Vec::new();
        for (id, row) in &now {
            // Resource Graph can stay behind the machine, so a moving one is asked itself.
            let moving_vm = seen.moving_since.contains_key(id) && text(row, "type").eq_ignore_ascii_case(VIRTUAL_MACHINE);
            if moving_vm || seen.states.get(id).is_none_or(|before| *before != state_of(&row["properties"])) {
                open.push(Difference::of(row));
            }
        }
        // What had a failed deployment and is no longer listed has recovered or was deleted.
        let gone: Vec<String> = if page.complete {
            seen.states.keys().filter(|id| !now.contains_key(*id)).cloned().collect()
        } else {
            Vec::new()
        };
        let pg_cfg = PgConnectionConfig::from_dsn(dsn)?;
        let mut client = PgWireClient::connect(&pg_cfg).await?;
        let result = async {
            if !gone.is_empty() {
                for row in self.read_by_id(&arm_base, &token, &subscriptions, &gone).await? {
                    open.push(Difference { second_read: true, ..Difference::of(&row) });
                }
            }
            let ids: Vec<String> = open.iter().map(|found| found.neutral_id.clone()).collect();
            let stored = stored_rows(&mut client, &ids, false).await?;
            let mut differs = Vec::new();
            for found in open {
                let Some(envelope) = stored.get(&found.neutral_id) else { continue };
                let moving_vm = seen.moving_since.contains_key(&found.provider_id) && found.is_vm();
                if stored_state(envelope) == state_of(&found.read) && !moving_vm {
                    seen.remember(&found);
                } else {
                    differs.push(found);
                }
            }
            let confirmed = self.confirm(&arm_base, &token, &subscriptions, differs).await?;
            let changed = store_states(&mut client, &confirmed).await?;
            for found in &confirmed {
                seen.remember(found);
            }
            for id in &gone {
                seen.states.remove(id);
                seen.moving_since.remove(id);
            }
            store_read(&mut client, &monitored, &read_scopes, read_at, &changed).await?;
            for change in &changed {
                tell_state(&mut client, change).await;
            }
            Ok::<_, String>(changed.into_iter().map(|change| change.neutral_id).collect::<Vec<_>>())
        }
        .await;
        let _ = client.terminate().await;
        let changed = result?;
        if !changed.is_empty() {
            let _ = self.events_tx.send(InventoryStreamEvent {
                event_kind: String::from("inventory_delta"),
                lane: String::from("state"),
                emitted_at: format_utc_rfc3339_now(),
                delta_total: changed.len(),
                changed_resource_ids: changed.clone(),
                snapshot: self.snapshot.read().await.clone(),
            });
        }
        Ok(StateReport { changed, pages })
    }
}

/// Stores the states that differ. The deep lane writes the same rows, so each one is locked and read again.
async fn store_states(client: &mut PgWireClient, found: &[Difference]) -> Result<Vec<Change>, String> {
    if found.is_empty() {
        return Ok(Vec::new());
    }
    client.simple_query("BEGIN").await?;
    let stored = store_in_transaction(client, found).await;
    let ended = client.simple_query(if stored.is_ok() { "COMMIT" } else { "ROLLBACK" }).await;
    let changes = stored?;
    ended?;
    Ok(changes)
}

async fn store_in_transaction(client: &mut PgWireClient, found: &[Difference]) -> Result<Vec<Change>, String> {
    client
        .simple_query("SELECT set_config('fdai.ontology_writer_protocol', '2', true), set_config('lock_timeout', '500ms', true)")
        .await?;
    let ids: Vec<String> = found.iter().map(|one| one.neutral_id.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let stored = stored_rows(client, &ids, true).await?;
    let now_iso = format_utc_rfc3339_now();
    let run_rev = format!("azure-state:{}", current_unix_ms());
    let mut changes = Vec::new();
    for one in found {
        let Some(before) = stored.get(&one.neutral_id) else { continue };
        if stored_state(before) == state_of(&one.read) {
            continue;
        }
        let Some(envelope) = with_state(before, &one.read) else { continue };
        let raw = envelope.to_string();
        let id = pg_quote_literal(&one.neutral_id);
        client
            .simple_query(&format!(
                "UPDATE ontology_resource SET properties = {}::jsonb, updated_at = NOW(), revision = revision + 1 WHERE id = {id}",
                pg_quote_literal(&raw)
            ))
            .await?;
        let resource = ProjectedResource {
            neutral_id: one.neutral_id.clone(),
            neutral_type: String::from(envelope["type"].as_str().unwrap_or("")),
            scope_prefix: String::from(one.neutral_id.split('/').next().unwrap_or("")),
            parent_id: None,
            provider_ref: String::from(envelope["properties"]["providerRef"].as_str().unwrap_or(&one.provider_id)),
            compare_fingerprint: String::new(),
            envelope_json: envelope,
        };
        client.simple_query(&build_journal_upsert_sql(&resource, &raw, &now_iso, &run_rev)).await?;
        changes.push(Change {
            state: String::from(resource.envelope_json["properties"]["state"].as_str().unwrap_or("")),
            neutral_id: resource.neutral_id,
            neutral_type: resource.neutral_type,
            scope: resource.scope_prefix,
        });
    }
    Ok(changes)
}

/// One small record says when each subscription was read, so an unchanged resource needs no write.
/// A subscription that is no longer monitored leaves the record, so its old time does not look like a delay.
async fn store_read(
    client: &mut PgWireClient,
    monitored: &BTreeSet<String>,
    scopes: &[String],
    read_at: i64,
    changed: &[Change],
) -> Result<(), String> {
    let key = pg_quote_literal(STATE_READ_KV_KEY);
    let before = client.simple_query(&format!("SELECT value::text FROM state_kv WHERE key = {key}")).await?;
    let mut value: Value = before
        .rows
        .first()
        .and_then(|row| row.first()?.as_deref())
        .and_then(|raw| serde_json::from_str(raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    for field in ["scopes_read", "recent"] {
        if !value[field].is_object() {
            value[field] = json!({});
        }
    }
    value["checked_epoch_ms"] = json!(read_at);
    if let Some(read) = value["scopes_read"].as_object_mut() {
        read.retain(|scope, _| monitored.contains(scope));
    }
    for scope in scopes {
        value["scopes_read"][scope.as_str()] = json!(read_at);
    }
    let now = current_unix_ms();
    if let Some(recent) = value["recent"].as_object_mut() {
        recent.retain(|_, at| at.as_i64().is_some_and(|at| at >= now - KEEP_RECENT_MS));
        recent.extend(changed.iter().map(|change| (change.neutral_id.clone(), json!(now))));
    }
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(&value.to_string())
        ))
        .await?;
    Ok(())
}

async fn tell_state(client: &mut PgWireClient, change: &Change) {
    tell_resource_state(client, &change.neutral_id, &change.neutral_type, &change.scope, &change.state).await;
}

/// Raises or ends the alert about the state of a resource.
pub(super) async fn tell_resource_state(client: &mut PgWireClient, id: &str, neutral_type: &str, scope: &str, state: &str) {
    if !matches!(
        neutral_type,
        "compute.vm" | "compute.vm-scale-set" | "postgresql-server" | "kubernetes-cluster"
            | "app-service" | "database.sql" | "network.application-gateway"
    ) {
        return;
    }
    let state = state.trim().to_ascii_lowercase();
    let state = state.strip_prefix("powerstate/").unwrap_or(&state);
    if state == "stopped" && crate::observation_campaign_resource_health::is_told_by_resource_health(client, id).await {
        // Resource Health already says that it stopped, and why.
        return;
    }
    if matches!(state, "failed" | "degraded" | "unhealthy" | "stopped" | "error") {
        let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
            Some(client),
            crate::operational_alert_dispatcher::OperationalAlertEvent {
                source: String::from("azure_inventory_observer"),
                alert_kind: String::from("resource_state_degraded"),
                severity: if state == "failed" || state == "unhealthy" {
                    crate::operational_alert_dispatcher::AlertSeverity::High
                } else {
                    crate::operational_alert_dispatcher::AlertSeverity::Medium
                },
                subscription_id: String::from(scope),
                resource_id: String::from(id),
                title: format!("Resource {neutral_type} entered '{state}' state"),
                summary: format!("30s inventory sync observed {id} in state '{state}'"),
                recommended_guard: Some(String::from("azure_health_probe_and_availability_alert")),
                evidence_digest: format!("inv-state:{}:{state}", &sha256_hex(id.as_bytes())[..12]),
                observed_at: format_utc_rfc3339_now(),
            },
        )
        .await;
    } else if matches!(state, "running" | "succeeded" | "available" | "online") {
        let _ = crate::operational_alert_dispatcher::resolve_operational_alert(
            Some(client),
            "azure_inventory_observer",
            "resource_state_degraded",
            id,
        )
        .await;
    }
}

#[cfg(test)]
#[path = "state_watch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "state_load_tests.rs"]
mod load_tests;
