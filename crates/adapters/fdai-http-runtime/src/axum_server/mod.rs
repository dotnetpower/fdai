// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! True Axum 0.8 + Tokio + Tower-HTTP CORS + Native SSE + Console SPA + Auth/RBAC Runtime.


use crate::auth::{
    check_loopback_and_origin, AuthError, OperatorAuthenticator, OperatorRole,
    VerifiedOperatorIdentity, APPROVAL_ROLES, CONTRIBUTOR_ROLES, OWNER_ROLES, READER_ROLES,
};
use crate::console_routes::{build_console_get_projection, build_runtime_settings_json};
use crate::state_store::{
    RuleActivationUpdate, RuntimeStateStore,
};
use axum::body::{to_bytes, Body};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Router;
use futures_util::stream;
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tower_http::cors::{AllowOrigin, CorsLayer};

mod part1_serverruntimeconfig;
#[allow(unused_imports)]
pub use part1_serverruntimeconfig::{is_scheduled_report, SCHEDULED_QUESTION, SCHEDULED_REPORT, ServerRuntimeConfig, build_axum_router, build_axum_router_with_store, build_axum_router_with_store_and_infra, build_axum_router_with_routes, build_axum_router_with_routes_and_guard, serve_axum_http_with_routes, serve_axum_http_with_routes_and_guard, RouteGuard, serve_axum_http};
#[allow(unused_imports)]
use part1_serverruntimeconfig::{scheduled_question_reader, MAX_INTERVENTION_BODY_BYTES, MAX_TEMPORAL_BODY_BYTES, MAX_CHAT_BODY_BYTES, MAX_QUESTION_FORM_CONCURRENCY, MAX_GENERAL_BODY_BYTES, MAX_CONCURRENT_SSE_STREAMS, DEFAULT_LOOPBACK_ORIGINS, locate_default_spa_dist, canonical_causal_graph_digest, read_process_rss_mb, AppState, SseLeaseGuard, build_axum_router_with_store_infra_and_routes, build_cors_layer, serve_axum_http_inner, shutdown_signal};
mod part2_dispatch_axum_request;
#[allow(unused_imports)]
use part2_dispatch_axum_request::{dispatch_axum_request};
mod part2b_dispatch_axum_routes;
#[allow(unused_imports)]
use part2b_dispatch_axum_routes::{dispatch_axum_request_tail, parse_dynamical_causal_edges};
mod evidence_plan_route;
mod image_reading_route;
mod model_reach;
mod next_reads_route;
mod number_reading_route;
mod procedure_score_route;
mod result_change_route;
mod patient_model;
use evidence_plan_route::handle_evidence_plan;
use image_reading_route::handle_image_reading;
use next_reads_route::handle_next_reads;
use number_reading_route::handle_number_reading;
use procedure_score_route::handle_procedure_score;
use result_change_route::handle_result_change;
mod part3_auth_me_payload;
#[allow(unused_imports)]
pub use part3_auth_me_payload::{format_utc_rfc3339, format_utc_rfc3339_now};
#[allow(unused_imports)]
use part3_auth_me_payload::{build_auth_me_payload, build_channel_sse_response, build_single_shot_sse_response, build_live_broadcast_sse_response, decorate_sse_headers, serve_runtime_config_js, try_serve_static_spa, content_type_for_ext, header_str, auth_error_response, escape_prometheus_label, json_api_response, raw_bytes_response, handle_fallback_get_projection, handle_fallback_mutation, handle_metrics_endpoint};

#[cfg(test)]
mod tests;
