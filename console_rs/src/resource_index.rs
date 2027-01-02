// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ultra-fast in-memory resource autocomplete index for FDAI Console v1.
//!
//! Eliminates per-keystroke multi-query PostgreSQL full scans by maintaining a
//! bounded, read-only, stale-while-revalidate snapshot of `ontology_resource`
//! with pre-normalized lowercase search keys and structured token matching
//! (`rg:`, `type:`, `tag:`, `env:`, `sub:`).

use crate::repos::{governance::access_rights, resource_kinds::{is_right_type, WITH_PARTS_SQL}};
use crate::db::{cell_str, DbHandle};
use crate::icon_catalog;
use crate::repos::overview::{
    effective_resource_state_sql, extract_rg_from_arm_id, resource_status_display,
    resource_icon_of, sanitize_resource_tags, state_reads::StateReads,
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Maximum rows cached in server memory (hard upper bound for predictable RAM).
pub const MAX_INDEX_ENTRIES: usize = 5_000;
/// Maximum rows returned to a browser prefetch index request.
pub const MAX_CLIENT_INDEX_ENTRIES: usize = 2_500;
/// Sort key that puts the objects inside a cluster after the Azure resources. Such objects are many and
/// change often, so a list that stops at a limit must lose them first.
pub(crate) const CLUSTER_OBJECTS_LAST: &str = "starts_with(COALESCE(properties->>'type', ''), 'kubernetes.')";
/// Freshness window before triggering a non-blocking background refresh.
const INDEX_TTL: Duration = Duration::from_secs(30);
/// Hard staleness ceiling after which callers wait for a refresh.
const INDEX_HARD_MAX_AGE: Duration = Duration::from_secs(300);

#[derive(Clone, Debug)]
pub struct ResourceIndexEntry {
    pub id: String,
    pub object_type: String,
    pub name: String,
    pub resource_type: String,
    pub provider_type: String,
    pub category: &'static str,
    pub subscription_id: String,
    pub rg: String,
    pub location: String,
    pub status_label: &'static str,
    pub tone: &'static str,
    pub icon: &'static str,
    pub tags: Value,
    // Pre-computed lowercase fields for sub-millisecond in-memory ranking.
    name_low: String,
    id_low: String,
    rg_low: String,
    sub_low: String,
    type_low: String,
    tags_low: String,
    hay_low: String,
    is_azure_resource: bool,
}

#[derive(Clone, Debug)]
struct CachedIndex {
    entries: Arc<Vec<ResourceIndexEntry>>,
    total_in_db: usize,
    truncated: bool,
    loaded_at: Instant,
}

#[derive(Clone, Debug)]
pub struct AutocompleteSearchOutcome {
    pub items: Vec<Value>,
    pub total_indexed: usize,
    pub truncated: bool,
    pub cache_hit: bool,
    pub measured: bool,
}

static RESOURCE_INDEX_CACHE: OnceLock<RwLock<Option<CachedIndex>>> = OnceLock::new();
static REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn cache_lock() -> &'static RwLock<Option<CachedIndex>> {
    RESOURCE_INDEX_CACHE.get_or_init(|| RwLock::new(None))
}

/// Spawn an asynchronous warmup so the very first search hits hot memory.
pub fn spawn_warmup(db: DbHandle) {
    if !db.is_configured() {
        return;
    }
    tokio::spawn(async move {
        let _ = refresh_index_now(&db).await;
    });
}

/// Search offers Azure resources. Internal objects (rules, controls, agents) open nothing on the
/// screens that use it. Access rights are found by their ID or the ID of their principal
/// ([`rights_of_id`]), because they have no other name.
fn is_searchable_resource(object_type: &str, resource_type: &str, provider_type: &str) -> bool {
    object_type == "Resource" && !is_right_type(resource_type) && !is_right_type(provider_type)
}

fn infer_category(resource_type: &str, provider_type: &str, object_type: &str) -> &'static str {
    let low = format!(
        "{} {} {}",
        resource_type.to_ascii_lowercase(),
        provider_type.to_ascii_lowercase(),
        object_type.to_ascii_lowercase()
    );
    if (low.contains("virtual-machine")
        || low.contains("virtualmachine")
        || low.contains("compute.vm")
        || low.contains("vm-scale-set")
        || low.contains("vmss")
        || low.contains("virtualmachines"))
        && !low.contains("/extensions")
        && !low.contains("vm-extension")
    {
        "vm"
    } else if low.contains("aks")
        || low.contains("kubernetes")
        || low.contains("container")
        || low.contains("managedcluster")
    {
        "aks"
    } else if low.contains("postgres")
        || low.contains("redis")
        || low.contains("sql")
        || low.contains("cosmos")
        || low.contains("database")
    {
        "db"
    } else if low.contains("network")
        || low.contains("nsg")
        || low.contains("vnet")
        || low.contains("subnet")
        || low.contains("dns")
        || low.contains("gateway")
        || low.contains("loadbalancer")
        || low.contains("publicip")
    {
        "network"
    } else if low.contains("identity")
        || low.contains("authorization")
        || low.contains("vault")
        || low.contains("security")
        || low.contains("policy")
        || low.contains("frameworkcontrol")
    {
        "security"
    } else if low.contains("storage") || low.contains("disk") {
        "storage"
    } else if low.contains("monitor")
        || low.contains("insight")
        || low.contains("loganalytics")
        || low.contains("diagnostic")
    {
        "telemetry"
    } else {
        "other"
    }
}

fn build_tags_search_string(tags: &Value) -> String {
    let Some(obj) = tags.as_object() else {
        return String::new();
    };
    let mut parts = Vec::with_capacity(obj.len());
    for (k, v) in obj {
        let vs = match v {
            Value::String(s) if s != "[REDACTED]" => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => String::new(),
        };
        if !vs.is_empty() {
            parts.push(format!("{k}={vs}"));
        } else {
            parts.push(k.clone());
        }
    }
    parts.join(" ").to_ascii_lowercase()
}

fn build_entry(
    id: String,
    object_type: String,
    name: String,
    resource_type: String,
    provider_type: String,
    subscription_id: String,
    rg_raw: String,
    location_raw: String,
    prov_state: String,
    tags_raw: String,
    reads: &StateReads,
) -> ResourceIndexEntry {
    let rg = if rg_raw.is_empty() {
        extract_rg_from_arm_id(&id).unwrap_or_default()
    } else {
        rg_raw
    };
    let location = if location_raw.is_empty() {
        String::from("global")
    } else {
        location_raw
    };
    let tags_parsed: Value = serde_json::from_str(&tags_raw)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let tags = sanitize_resource_tags(&tags_parsed);
    let (_status, status_label, tone) =
        resource_status_display(&object_type, &resource_type, &prov_state, reads.is_late(&id));
    let icon = resource_icon_of(&id, &resource_type, &provider_type, &object_type);
    let category = infer_category(&resource_type, &provider_type, &object_type);

    let name_low = name.to_ascii_lowercase();
    let id_low = id.to_ascii_lowercase();
    let rg_low = rg.to_ascii_lowercase();
    let sub_low = subscription_id.to_ascii_lowercase();
    let type_low = format!(
        "{} {} {} {} {}",
        icon_catalog::product_of_ref(&id).map_or("", |p| p.name.as_str()).to_ascii_lowercase(),
        resource_type.to_ascii_lowercase(),
        provider_type.to_ascii_lowercase(),
        object_type.to_ascii_lowercase(),
        category
    );
    let tags_low = build_tags_search_string(&tags);
    let hay_low = format!(
        "{name_low} {id_low} {rg_low} {sub_low} {type_low} {} {tags_low}",
        location.to_ascii_lowercase()
    );
    let is_azure_resource = object_type == "Resource";

    ResourceIndexEntry {
        id,
        object_type,
        name,
        resource_type,
        provider_type,
        category,
        subscription_id,
        rg,
        location,
        status_label,
        tone,
        icon,
        tags,
        name_low,
        id_low,
        rg_low,
        sub_low,
        type_low,
        tags_low,
        hay_low,
        is_azure_resource,
    }
}

async fn load_from_db(db: &DbHandle) -> Result<CachedIndex, String> {
    icon_catalog::refresh_image_products(db).await;
    let eff_state = effective_resource_state_sql();
    let fetch_lim = MAX_INDEX_ENTRIES + 1;
    let sql = format!(
        "SELECT id, object_type, \
         COALESCE(properties->>'name', properties->>'title', id), \
         COALESCE(properties->>'type', object_type), \
         COALESCE(properties->'properties'->>'providerType', properties->>'provider_type', object_type), \
         COALESCE(properties->'properties'->>'subscriptionId', ''), \
         COALESCE(NULLIF(properties->'properties'->>'resourceGroup', ''), NULLIF(properties->>'resource_group', ''), ''), \
         COALESCE(properties->>'location', properties->'properties'->>'location', ''), \
         {eff_state}, \
         COALESCE((properties->'properties'->'tags')::text, (properties->'tags')::text, '{{}}') \
         FROM ontology_resource \
         WHERE {WITH_PARTS_SQL} \
         ORDER BY {CLUSTER_OBJECTS_LAST}, updated_at DESC, id ASC \
         LIMIT {fetch_lim}"
    );
    let res = db.query_single_readonly(&sql).await?;
    let reads = StateReads::load(db).await;
    let truncated = res.rows.len() > MAX_INDEX_ENTRIES;
    let mut entries = Vec::with_capacity(res.rows.len().min(MAX_INDEX_ENTRIES));
    for row in res.rows.into_iter().take(MAX_INDEX_ENTRIES) {
        if !is_searchable_resource(&cell_str(&row, 1), &cell_str(&row, 3), &cell_str(&row, 4)) {
            continue;
        }
        entries.push(build_entry(
            cell_str(&row, 0),
            cell_str(&row, 1),
            cell_str(&row, 2),
            cell_str(&row, 3),
            cell_str(&row, 4),
            cell_str(&row, 5),
            cell_str(&row, 6),
            cell_str(&row, 7),
            cell_str(&row, 8),
            cell_str(&row, 9),
            &reads,
        ));
    }
    Ok(CachedIndex {
        total_in_db: entries.len(),
        entries: Arc::new(entries),
        truncated,
        loaded_at: Instant::now(),
    })
}

async fn refresh_index_now(db: &DbHandle) -> Option<CachedIndex> {
    if REFRESH_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return cache_lock().read().await.clone();
    }
    let loaded = load_from_db(db).await;
    REFRESH_IN_FLIGHT.store(false, Ordering::Release);
    match loaded {
        Ok(idx) => {
            let mut w = cache_lock().write().await;
            *w = Some(idx.clone());
            Some(idx)
        }
        Err(_) => cache_lock().read().await.clone(),
    }
}

async fn get_or_refresh_index(db: &DbHandle) -> Option<(CachedIndex, bool)> {
    if !db.is_configured() {
        return None;
    }
    let existing = cache_lock().read().await.clone();
    if let Some(snap) = existing {
        let age = snap.loaded_at.elapsed();
        if age <= INDEX_TTL {
            return Some((snap, true));
        }
        if age <= INDEX_HARD_MAX_AGE {
            // Stale-while-revalidate: serve immediately (<1ms) and refresh asynchronously.
            let db_clone = db.clone();
            tokio::spawn(async move {
                let _ = refresh_index_now(&db_clone).await;
            });
            return Some((snap, true));
        }
    }
    let fresh = refresh_index_now(db).await?;
    Some((fresh, false))
}

fn entry_matches_subscription(entry: &ResourceIndexEntry, subscription: &str) -> bool {
    let sub = subscription.trim();
    if sub.is_empty() || sub.eq_ignore_ascii_case("all") {
        return true;
    }
    let sub_low = sub.to_ascii_lowercase();
    entry.sub_low.contains(&sub_low) || entry.id_low.contains(&sub_low)
}

fn score_entry_for_tokens(
    entry: &ResourceIndexEntry,
    tokens: &[String],
    full_q_low: &str,
) -> Option<i32> {
    if tokens.is_empty() {
        return Some(if entry.is_azure_resource { 20 } else { 5 });
    }
    let mut score: i32 = if entry.is_azure_resource { 12 } else { 0 };
    for tok in tokens {
        if let Some((prefix, val)) = tok.split_once(':') {
            if !val.is_empty() {
                let matched = match prefix {
                    "rg" | "resource-group" | "group" => entry.rg_low.contains(val),
                    "type" | "kind" | "cat" | "category" => entry.type_low.contains(val),
                    "tag" | "tags" => entry.tags_low.contains(val),
                    "env" | "environment" => {
                        entry.tags_low.contains(&format!("env={val}"))
                            || entry.tags_low.contains(&format!("environment={val}"))
                            || entry.rg_low.contains(val)
                            || entry.name_low.contains(val)
                    }
                    "sub" | "subscription" => {
                        entry.sub_low.contains(val) || entry.id_low.contains(val)
                    }
                    "loc" | "region" | "location" => entry.hay_low.contains(val),
                    _ => entry.hay_low.contains(tok.as_str()),
                };
                if !matched {
                    return None;
                }
                score += 30;
                continue;
            }
        }
        if entry.name_low == *tok {
            score += 100;
        } else if entry.name_low.starts_with(tok.as_str()) {
            score += 80;
        } else if entry
            .name_low
            .split(|c: char| c == '-' || c == '_' || c == '/' || c == '.')
            .any(|seg| seg.starts_with(tok.as_str()))
        {
            score += 60;
        } else if entry.name_low.contains(tok.as_str()) {
            score += 45;
        } else if entry.rg_low.contains(tok.as_str()) {
            score += 32;
        } else if entry.type_low.contains(tok.as_str()) {
            score += 26;
        } else if entry.tags_low.contains(tok.as_str()) {
            score += 24;
        } else if entry.hay_low.contains(tok.as_str()) {
            score += 18;
        } else {
            return None;
        }
    }
    if !full_q_low.is_empty() {
        if entry.name_low == full_q_low {
            score += 60;
        } else if entry.name_low.starts_with(full_q_low) {
            score += 35;
        }
    }
    Some(score)
}

fn entry_to_autocomplete_json(e: &ResourceIndexEntry) -> Value {
    let sub_display = if !e.rg.is_empty() {
        e.rg.clone()
    } else if !e.subscription_id.is_empty() {
        let prefix: String = e.subscription_id.chars().take(8).collect();
        format!("sub-{prefix}")
    } else {
        e.object_type.clone()
    };
    json!({
        "id": e.id,
        "name": e.name,
        "resource_type": e.resource_type,
        "type": e.provider_type,
        "category": e.category,
        "rg": e.rg,
        "sub": sub_display,
        "subscription_id": e.subscription_id,
        "location": e.location,
        "statusLabel": e.status_label,
        "tone": e.tone,
        "icon": e.icon,
        "tags": e.tags,
    })
}

/// Pure in-memory ranking helper (also directly unit-testable without Postgres).
pub fn filter_and_rank_entries(
    entries: &[ResourceIndexEntry],
    raw_query: &str,
    subscription: &str,
    limit: usize,
) -> Vec<Value> {
    let cap = limit.clamp(1, 50);
    let q_clean: String = raw_query
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect();
    let q_low = q_clean.to_ascii_lowercase();
    let tokens: Vec<String> = q_low
        .split_whitespace()
        .take(6)
        .map(ToOwned::to_owned)
        .collect();

    let mut scored: Vec<(i32, usize, &ResourceIndexEntry)> = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        if !entry_matches_subscription(entry, subscription) {
            continue;
        }
        if let Some(sc) = score_entry_for_tokens(entry, &tokens, &q_low) {
            scored.push((sc, idx, entry));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(cap)
        .map(|(_, _, e)| entry_to_autocomplete_json(e))
        .collect()
}

/// The access rights behind an ID that someone pasted: the assignment itself, or what the principal
/// with this ID may do. Empty for every other text, so an ordinary search never reads them.
pub async fn rights_of_id(db: &DbHandle, raw_query: &str, limit: usize) -> Vec<Value> {
    let id = raw_query.trim().rsplit('/').next().unwrap_or_default();
    if !crate::account_profile::is_uuid(id) {
        return Vec::new();
    }
    let read = access_rights::fetch_rights_with_names(db).await.unwrap_or_default();
    let mut found: Vec<&Value> =
        read["items"].as_array().map(|all| all.iter().filter(|r| access_rights::is_of(r, id)).collect()).unwrap_or_default();
    found.sort_by_key(|r| std::cmp::Reverse(r["power"].as_u64()));
    found
        .into_iter()
        .take(limit)
        .map(|r| {
            let text = |key: &str| r[key].as_str().unwrap_or_default();
            let who = if text("who").is_empty() { text("principal_id") } else { text("who") };
            let scope = text("scope").trim_start_matches("/subscriptions/");
            json!({
                "id": text("id"), "name": format!("{who} · {}", text("role")),
                "resource_type": "authorization.role-assignment", "type": "microsoft.authorization/roleassignments",
                "category": "identity", "rg": scope.split('/').skip(2).collect::<Vec<_>>().join("/"), "sub": text("kind"),
                "subscription_id": "", "location": "", "statusLabel": text("role"),
                "tone": if r["power"].as_u64() == Some(2) { "tone-human" } else { "tone-neutral" },
                "icon": "/azure-icons/users.svg", "tags": {},
            })
        })
        .collect()
}

/// Sub-millisecond server-side resource autocomplete search.
pub async fn search_fast(
    db: &DbHandle,
    raw_query: &str,
    subscription: &str,
    limit: usize,
) -> AutocompleteSearchOutcome {
    let Some((snap, cache_hit)) = get_or_refresh_index(db).await else {
        return AutocompleteSearchOutcome {
            items: Vec::new(),
            total_indexed: 0,
            truncated: false,
            cache_hit: false,
            measured: false,
        };
    };
    let items = filter_and_rank_entries(&snap.entries, raw_query, subscription, limit);
    AutocompleteSearchOutcome {
        items,
        total_indexed: snap.total_in_db,
        truncated: snap.truncated,
        cache_hit,
        measured: true,
    }
}

/// The resources with these IDs, in this order. Unknown IDs are left out.
pub async fn by_ids(db: &DbHandle, ids: &[&str]) -> Vec<Value> {
    let Some((snap, _)) = get_or_refresh_index(db).await else { return Vec::new() };
    ids.iter().filter_map(|id| snap.entries.iter().find(|e| e.id.eq_ignore_ascii_case(id))).map(entry_to_autocomplete_json).collect()
}

/// The resource groups that hold a resource of each name, in small letters, and a key `group:<name>` for each
/// resource group that exists. `None` when the list was not read or is not complete.
pub(crate) async fn groups_of_names(db: &DbHandle, names: &BTreeSet<String>, groups: &BTreeSet<String>) -> Option<HashMap<String, BTreeSet<String>>> {
    let (snap, _) = get_or_refresh_index(db).await?;
    if snap.truncated || snap.entries.is_empty() {
        return None;
    }
    let mut found: HashMap<String, BTreeSet<String>> = HashMap::new();
    for entry in snap.entries.iter().filter(|e| e.is_azure_resource) {
        if names.contains(&entry.name_low) {
            let held = found.entry(entry.name_low.clone()).or_default();
            if !entry.rg_low.is_empty() {
                held.insert(entry.rg_low.clone());
            }
        }
        for group in [&entry.rg_low, &entry.name_low] {
            if groups.contains(group) {
                found.entry(format!("group:{group}")).or_default();
            }
        }
    }
    Some(found)
}

/// Export a compact, gzip-friendly client prefetch index for 0ms browser autocomplete.
pub async fn export_client_index(
    db: &DbHandle,
    subscription: &str,
    limit: usize,
) -> AutocompleteSearchOutcome {
    let Some((snap, cache_hit)) = get_or_refresh_index(db).await else {
        return AutocompleteSearchOutcome {
            items: Vec::new(),
            total_indexed: 0,
            truncated: false,
            cache_hit: false,
            measured: false,
        };
    };
    let cap = limit.clamp(1, MAX_CLIENT_INDEX_ENTRIES);
    let mut items = Vec::with_capacity(cap.min(snap.entries.len()));
    let mut matched_total = 0_usize;
    for e in snap.entries.iter() {
        if !entry_matches_subscription(e, subscription) {
            continue;
        }
        matched_total += 1;
        if items.len() < cap {
            items.push(entry_to_autocomplete_json(e));
        }
    }
    let truncated = snap.truncated || matched_total > items.len();
    AutocompleteSearchOutcome {
        items,
        total_indexed: snap.total_in_db,
        truncated,
        cache_hit,
        measured: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<ResourceIndexEntry> {
        vec![
            build_entry(
                "/subscriptions/sub-aaa/resourceGroups/rg-commerce-prod/providers/Microsoft.ContainerService/managedClusters/prod-aks-02".to_string(),
                "Resource".to_string(),
                "prod-aks-02".to_string(),
                "Microsoft.ContainerService/managedClusters".to_string(),
                "Microsoft.ContainerService/managedClusters".to_string(),
                "sub-aaa".to_string(),
                "rg-commerce-prod".to_string(),
                "koreacentral".to_string(),
                "Succeeded".to_string(),
                r#"{"env":"prod","secret_key":"should-redact"}"#.to_string(),
                &StateReads::default(),
            ),
            build_entry(
                "/subscriptions/sub-bbb/resourceGroups/rg-bench-sregym/providers/Microsoft.Compute/virtualMachines/aks-eval-vm-01".to_string(),
                "Resource".to_string(),
                "aks-eval-vm-01".to_string(),
                "Microsoft.Compute/virtualMachines".to_string(),
                "Microsoft.Compute/virtualMachines".to_string(),
                "sub-bbb".to_string(),
                "rg-bench-sregym".to_string(),
                "westus3".to_string(),
                "Running".to_string(),
                r#"{"env":"benchmark","workload":"sregym"}"#.to_string(),
                &StateReads::default(),
            ),
            build_entry(
                "policy/aks-baseline-rule".to_string(),
                "PolicyArtifact".to_string(),
                "aks-baseline-rule".to_string(),
                "policy".to_string(),
                "policy".to_string(),
                String::new(),
                String::new(),
                "global".to_string(),
                "Active".to_string(),
                "{}".to_string(),
                &StateReads::default(),
            ),
        ]
    }

    #[test]
    fn search_offers_azure_resources_only() {
        let vm = "Microsoft.Compute/virtualMachines";
        assert!(is_searchable_resource("Resource", "compute.vm", vm));
        assert!(!is_searchable_resource("PolicyArtifact", "policy", "policy"));
        assert!(!is_searchable_resource("Resource", "authorization.role-assignment", ""));
        assert!(!is_searchable_resource(
            "Resource",
            "authorization",
            "Microsoft.Authorization/roleAssignments"
        ));
    }

    #[test]
    fn prefix_match_and_azure_resource_outrank_substring_and_policy() {
        let entries = sample_entries();
        let hits = filter_and_rank_entries(&entries, "aks", "all", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0]["name"], "aks-eval-vm-01");
        assert_eq!(hits[1]["name"], "aks-baseline-rule");
        assert_eq!(hits[2]["name"], "prod-aks-02");
    }

    #[test]
    fn structured_tokens_and_subscription_scope_filter_accurately() {
        let entries = sample_entries();
        let rg_hits = filter_and_rank_entries(&entries, "rg:commerce", "all", 10);
        assert_eq!(rg_hits.len(), 1);
        assert_eq!(rg_hits[0]["name"], "prod-aks-02");
        assert_eq!(
            rg_hits[0]["tags"]["secret_key"], "[REDACTED]",
            "sensitive tags must remain redacted in autocomplete index"
        );

        let env_hits = filter_and_rank_entries(&entries, "env:benchmark type:vm", "all", 10);
        assert_eq!(env_hits.len(), 1);
        assert_eq!(env_hits[0]["name"], "aks-eval-vm-01");

        let sub_hits = filter_and_rank_entries(&entries, "aks", "sub-aaa", 10);
        assert_eq!(sub_hits.len(), 1);
        assert_eq!(sub_hits[0]["name"], "prod-aks-02");
    }
}
