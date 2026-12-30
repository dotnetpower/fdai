// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Real PostgreSQL (`PgWireClient`) query layer and Redpanda/Kafka (`KafkaWireClient`)
//! background consumer -> Axum SSE broadcast relay with bounded queries and safe fallback.


use fdai_adapter_kafka::{KafkaBrokerConfig, KafkaWireClient};
use fdai_adapter_postgres::temporal_causal_pg::{
    build_bitemporal_topology_as_of_sql, build_fetch_causal_edge_evidence_sql,
    build_tiered_telemetry_window_sql, build_upsert_causal_edge_evidence_sql,
    build_upsert_preventive_guard_gap_sql, CausalEdgeEvidenceRecord, PreventiveGuardGapRecord,
};
use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, RwLock, Semaphore};

use crate::auth::OperatorRole;
use crate::state_store::{
    is_mandatory_rule_severity, LiveStreamEvent, RuntimeStateStore, StoredRuleActivation,
};

mod part1_caller_role_rank;
#[allow(unused_imports)]
pub use part1_caller_role_rank::{caller_role_rank, access_scope_for_rank, LiveInfraHandle};
#[allow(unused_imports)]
use part1_caller_role_rank::{MAX_ONTOLOGY_FILTER_LEN, MAX_CONCURRENT_LIVE_PG_QUERIES, LIVE_PG_QUERY_TIMEOUT, clamp_filter_query, effective_rule_enabled, quote_like_contains, RULE_ACTIVATIONS_KV_KEY, KAFKA_POLL_INTERVAL, KAFKA_MAX_FETCH_BYTES, RulesSummaryCache, RulesCatalogSnapshot, top_n_counts, build_rules_catalog_snapshot, rule_matches_query_filters, InfraStatusState};
mod incidents_query;
mod operator_reads;
mod part2;
pub(crate) use part2::event_broker_from_env;
mod part3_map_action_kind_to_stage;
pub(crate) use part3_map_action_kind_to_stage::url_decode_param;
#[allow(unused_imports)]
use part3_map_action_kind_to_stage::{map_action_kind_to_stage, normalize_kafka_record_to_stage_event, parse_query_params, cell_str, cell_u64, cell_i64, cell_rfc3339, opt_non_empty, non_empty_or, normalize_mode, utc_rfc3339_now};

#[cfg(test)]
mod tests;
