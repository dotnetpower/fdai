// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 3: 에이전트 (`agents`, 6 panels).
//! Owned by the `agents` domain stream.
//! Pure-Rust + Axum 0.8 endpoints with upstream-locked 15-agent Pantheon metadata,
//! safe `not-measured` fallback semantics, and native SSE streaming.

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, HeaderName, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::{build_service_http_client, ServiceHttpConnector};
use futures_util::stream::{self, StreamExt};
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Bytes;
use hyper::Request as HyperRequest;
use hyper_util::client::legacy::Client as HyperClient;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::broadcast;

use crate::{repos, AppState, SseLeaseDropGuard};

mod controls;
mod part1_pantheonagentmeta;
#[allow(unused_imports)]
use part1_pantheonagentmeta::{
    agents_sse_limiter, api_agents_activity, api_agents_handover, api_agents_pantheon,
    api_agents_pantheon_one, api_agents_summary, canonical_pantheon_agent, canonical_pantheon_name,
    ensure_observer_relay_started, extract_auth, has_non_empty_array, is_db_measured,
    json_no_store, merge_agents_db_enrichment, merge_db_value_recursive, observer_relay_sender,
    org_tree_snapshot, page_agents, page_agents_deliberations, page_agents_deliberations_one,
    pantheon_invariants, payload_missing_inventory_telemetry, render_agents_shell,
    resolve_core_observer_stream_url, resolve_stream_probe, sanitize_query_token,
    stream_audit_total, unix_epoch_ms, unix_epoch_secs, upstream_activity_needs_db_enrichment,
    upstream_agent_detail_needs_db_enrichment, upstream_summary_needs_db_enrichment,
    utc_iso_from_unix_secs, ActivityQuery, AgentsProbeResult, AGENTS_SSE_LIMITER,
    AGENT_DB_COUNT_KEYS, CAPABILITY_FIVE_STATES, LIFECYCLE_PHASES, MAX_AGENTS_SSE_CONNECTIONS,
    MAX_AUTH_HEADER_LEN, MAX_SSE_HEARTBEATS, OBSERVER_RELAY_CAPACITY, OBSERVER_RELAY_MAX_BUFFER,
    OBSERVER_RELAY_STARTED, OBSERVER_RELAY_TX, PANELS, SSE_POLL_BACKOFF_SECS, SSE_POLL_BASE_SECS,
    X_ACCEL_BUFFERING,
};
pub use part1_pantheonagentmeta::{panel_ids, router, PantheonAgentMeta, PANTHEON_CATALOG};
mod part2_agents_stream;
pub(crate) use part2_agents_stream::resolve_core_base_url;
#[allow(unused_imports)]
use part2_agents_stream::{
    api_agents_capabilities, api_agents_deliberation_calibrate, api_agents_deliberation_feedback,
    api_agents_deliberation_intervene, api_agents_deliberation_one,
    api_agents_deliberation_policy_get, api_agents_deliberation_policy_put,
    api_agents_deliberation_run, api_agents_deliberation_stream, api_agents_deliberations,
    api_agents_skills, api_agents_stream, core_delib_http_client, core_json_request,
    normalize_deliberation_artifact_routes, require_deliberation_write_guard,
    DelibSseProxyLease, DeliberationsListQuery, LeaseGuardedBody,
    CORE_DELIB_HTTP_CLIENT, DELIB_SSE_ACTIVE_LEASES, MAX_CORE_DELIB_RESP_BYTES,
    MAX_DELIB_REQ_JSON_BYTES, MAX_DELIB_SSE_PROXY_LEASES,
};

#[cfg(test)]
mod tests;
