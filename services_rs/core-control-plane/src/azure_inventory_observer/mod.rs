// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keyless Live Azure Inventory Observer (`Heimdall` -> PostgreSQL `ontology_resource`).
//!
//! Strictly read-only Azure Resource Graph collector that observes subscriptions,
//! resource groups (`ResourceContainers`), ARM resources (`Resources`, including nested
//! VNet subnets), and RBAC role assignments (`AuthorizationResources`) using
//! `fdai_http_runtime::KeylessAzureAdapter` (Managed Identity / Workload Identity / Azure CLI).
//!
//! Projects records into CSP-neutral IDs (`scope-<sha256[:16]>/resource-group/...`) and
//! canonical `resource-types.yaml` types, then persists deltas atomically to PostgreSQL
//! (`ontology_resource`, `ontology_link`, `inventory_observation_journal`, `state_kv`)
//! under `fdai.ontology_writer_protocol = '2'`.
#![deny(clippy::all)]


use fdai_http_runtime::axum::{
    extract::State,
    http::{header, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    routing::{get, post},
    Router,
};
use futures_util::stream;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_insert_bitemporal_topology_edge_sql,
    BitemporalTopologyEdgeRecord,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, KeylessAzureAdapter};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, RwLock};

/// How much of its running time the inventory observer really watched the resources.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ObserverWindow {
    pub(crate) elapsed_secs: f64,
    pub(crate) covered_secs: f64,
    pub(crate) poll_secs: f64,
    pub(crate) has_error: bool,
    pub(crate) lineage_valid: bool,
}

mod part1_resourcetyperule;
#[allow(unused_imports)]
pub(crate) use part1_resourcetyperule::observer_window;
pub use part1_resourcetyperule::{AZURE_ARM_BASE_URL, AZURE_ARM_RESOURCE_SCOPE, OBSERVER_SOURCE_IDENTITY, OBSERVER_STATUS_KV_KEY, DEFAULT_FAST_OBSERVE_INTERVAL_SECS, DEFAULT_SYNC_INTERVAL_SECS, LaneCycleRecord, ObserverLanesSnapshot, InventoryObserverSnapshot, InventoryStreamEvent, ObserverConfig, SyncLane, AzureInventoryObserverState, build_inventory_observer_routes, compute_inventory_observer_hot_health, parse_saved_azure_scope_subscription_ids, scope_prefix_for_subscription, to_neutral_id, parent_neutral_id, resolve_neutral_resource_type, ProjectedResource, ProjectedLink, project_arg_row};
use part3_topology_links::query_arg_pages;
#[allow(unused_imports)]
use part1_resourcetyperule::{MIN_FAST_OBSERVE_INTERVAL_SECS, MAX_FAST_OBSERVE_INTERVAL_SECS, MIN_SYNC_INTERVAL_SECS, MAX_SYNC_INTERVAL_SECS, ARG_PAGE_SIZE, ARG_MAX_PAGES, ARM_LIST_MAX_PAGES, SSE_BROADCAST_CAPACITY, MAX_RECENT_CYCLES, MAX_ARM_RESPONSE_BYTES, ARM_REQUEST_TIMEOUT, MAX_PROPS_BYTES, RESOURCE_TYPES_YAML, RESOURCE_CONTAINERS_KQL, RESOURCES_KQL, AUTHORIZATION_RESOURCES_KQL, NON_TOP_LEVEL_RESOURCE_TYPES, ResourceTypeRule, ARM_TYPE_CATALOG, arm_type_catalog, parse_inline_yaml_list, parse_resource_types_yaml, CachedArmToken, SubscriptionsCache, SyncFlightGuard, handle_observer_status, handle_observer_sync, handle_observer_stream, sha256_hex, extract_subscription_from_arm_id, extract_resource_group_from_arm_id, extract_observed_state, MAX_HIDDEN_LINKS_PER_RESOURCE, MAX_HINT_STR_LEN, sanitize_bounded_hint_str, extract_unverified_telemetry_hints, truncate_inner_props, compute_resource_fingerprint, TelemetrySeed, SyncCycleReport, ArgQueryPageResult, CycleError, ExistingRowMeta};
mod arm_request;
pub(crate) use arm_request::send_arm_json;
use arm_request::send_arm_json_later;
mod part2_existing_row_fingerprint;
#[allow(unused_imports)]
use part2_existing_row_fingerprint::{existing_row_fingerprint, CompletenessFlags, persist_observed_rows, build_journal_upsert_sql, build_journal_delete_sql, current_unix_ms};
pub(crate) mod agent_enrichment;
mod azure_reads;
mod metric_series;
mod change_judgment;
mod change_window;
mod arm_origin;
mod arm_pages;
use arm_pages::{list_arm_pages, list_arm_paginated};
pub use arm_origin::validate_arm_base_url;
use arm_origin::validate_arm_next_link;
mod cycle_lock;
pub use cycle_lock::CycleOutcome;
#[cfg(test)]
pub(crate) use part2_existing_row_fingerprint::store_cluster_snapshots;
mod defender_cves;
mod delta_changes;
mod discovery_progress;
pub use discovery_progress::DiscoveryProgress;
mod deletions;
mod hidden_values;
mod kubernetes_snapshot;
mod link_reconcile;
mod lost_rights;
mod exposure_alerts;
mod inherited_roles;
mod mapped_links;
mod outcome;
mod own_setup;
mod own_update;
mod part3_topology_links;
mod policy_names;
mod public_exposure;
mod read_again;
pub(crate) mod recovery_points;
mod software_inventory;
mod state_watch;
mod scope_proxy;
mod scope_spec;
mod setting_growth;
pub(crate) mod setting_reads;
mod tombstone_guard;
#[allow(unused_imports)]
pub use scope_spec::{
    apply_rg_filter_to_arg_kql, apply_rg_filter_to_containers_kql, filter_rows_by_scope_specs,
    is_valid_rg_name, parse_saved_azure_scope_specs, rg_allowlist_map, AuthorizedScopeSpec,
};
#[allow(unused_imports)]
use part3_topology_links::{discover_enabled_subscriptions, extract_effective_valid_from_iso, extract_observed_unless_inhibitors, extract_resource_topology_links, extract_subnet_topology_links, query_arg_paginated};

/// Enabled subscriptions Core's own identity can read right now.
pub(crate) async fn discover_readable_subscriptions() -> Result<Vec<String>, String> {
    let state = AzureInventoryObserverState::from_env();
    let token = state.acquire_cached_arm_token(false).await?;
    let arm_base = state.config.arm_base_url.trim_end_matches('/');
    discover_enabled_subscriptions(arm_base, &token, state.config.allow_loopback_test).await
}

/// One object inside an AKS cluster, read with Core's own identity. `cluster` is its Azure path.
pub(crate) async fn cluster_object(cluster: &str, path: &str) -> Result<Value, String> {
    static STATE: std::sync::OnceLock<AzureInventoryObserverState> = std::sync::OnceLock::new();
    let state = STATE.get_or_init(AzureInventoryObserverState::from_env);
    let token = state.acquire_cached_arm_token(false).await?;
    azure_reads::cluster::read_object(state.config.arm_base_url.trim_end_matches('/'), &token, cluster, path).await
}

#[cfg(test)]
mod tests;
