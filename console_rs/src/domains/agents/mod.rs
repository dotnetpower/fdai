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
use futures_util::stream::{self, StreamExt};
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Bytes;
use hyper::Request as HyperRequest;
use hyper_util::client::legacy::{connect::HttpConnector, Client as HyperClient};
use hyper_util::rt::TokioExecutor;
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

use crate::{
    repos,
    AppState, SseLeaseDropGuard,
};

mod part1_pantheonagentmeta;
pub use part1_pantheonagentmeta::{PantheonAgentMeta, PANTHEON_CATALOG, panel_ids, router};
#[allow(unused_imports)]
use part1_pantheonagentmeta::{PANELS, LIFECYCLE_PHASES, CAPABILITY_FIVE_STATES, MAX_AUTH_HEADER_LEN, MAX_SSE_HEARTBEATS, SSE_POLL_BASE_SECS, SSE_POLL_BACKOFF_SECS, X_ACCEL_BUFFERING, ActivityQuery, json_no_store, extract_auth, canonical_pantheon_agent, canonical_pantheon_name, sanitize_query_token, unix_epoch_secs, unix_epoch_ms, utc_iso_from_unix_secs, pantheon_invariants, org_tree_snapshot, render_agents_shell, page_agents, page_agents_deliberations, page_agents_deliberations_one, is_db_measured, AGENT_DB_COUNT_KEYS, has_non_empty_array, upstream_summary_needs_db_enrichment, upstream_activity_needs_db_enrichment, payload_missing_inventory_telemetry, upstream_agent_detail_needs_db_enrichment, merge_db_value_recursive, merge_agents_db_enrichment, api_agents_summary, api_agents_pantheon, api_agents_pantheon_one, api_agents_handover, api_agents_activity, AgentsProbeResult, resolve_stream_probe, stream_audit_total, OBSERVER_RELAY_CAPACITY, OBSERVER_RELAY_MAX_BUFFER, OBSERVER_RELAY_TX, OBSERVER_RELAY_STARTED, observer_relay_sender, resolve_core_observer_stream_url, ensure_observer_relay_started, MAX_AGENTS_SSE_CONNECTIONS, AGENTS_SSE_LIMITER, agents_sse_limiter};
mod part2_agents_stream;
#[allow(unused_imports)]
use part2_agents_stream::{api_agents_stream, api_agents_skills, api_agents_capabilities, DeliberationsListQuery, resolve_core_base_url, MAX_CORE_DELIB_RESP_BYTES, MAX_DELIB_REQ_JSON_BYTES, CORE_DELIB_HTTP_CLIENT, core_delib_http_client, is_loopback_origin, require_deliberation_write_guard, core_json_request, normalize_deliberation_artifact_routes, api_agents_deliberations, api_agents_deliberation_one, api_agents_deliberation_feedback, MAX_DELIB_SSE_PROXY_LEASES, DELIB_SSE_ACTIVE_LEASES, DelibSseProxyLease, LeaseGuardedBody, api_agents_deliberation_stream, api_agents_deliberation_intervene, api_agents_deliberation_policy_get, api_agents_deliberation_policy_put, api_agents_deliberation_run, api_agents_deliberation_calibrate};

#[cfg(test)]
mod tests;
