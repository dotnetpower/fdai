// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave 2 + Wave 3 Governed Telemetry Runtime Extensions (`core-control-plane`).
//!
//! Provides:
//! - `GET  /internal/telemetry/preflight` (Access & AMPLS/RG/Denial/Warming-Up Preflight Matrix)
//! - `POST /internal/telemetry/diagnostics/sync` (Per-resource 1:N `diagnosticSettings` sync + `external_scope_stub`)
//! - `POST /internal/telemetry/delta/ingest` (3-way EventGrid / ARG `resourcechanges` / ActivityLog targeted invalidation)
//! - `GET  /internal/telemetry/oss/backends` & `POST /internal/telemetry/oss/enroll` (Explicitly pinned OSS enrollment)
//! - `POST /internal/telemetry/oss/query` (PromQL / LogQL / Managed Grafana Proxy / TraceQL bounded execution)
//! - `POST /internal/telemetry/adhoc/query` (`QueryMode::GuardedAdhoc` + Classic AppInsights + warming-up + Archive HIL)
//! - `POST /internal/telemetry/breakglass/request`, `/open` (another person) & `/query` (Isolated L4 Break-Glass)
//! - `GET  /internal/telemetry/catalog/candidates`, `POST /internal/telemetry/catalog/propose`,
//!   `POST /internal/telemetry/catalog/promote` (Shadow -> Approver/Owner HIL -> Event-Bus -> Promoted)
#![deny(clippy::all)]


use crate::telemetry_gateway::{
    approved_columns_for_table, authenticate_roles, authenticate_roles_with_role,
    load_matching_permission_decision, resolve_workspace_arm_from_pg, shared_https_client,
    TelemetryGatewayState,
};
use fdai_domain_core::telemetry_governance::{
    build_mode_transition_table_expr, classify_source_privacy, classify_telemetry_delta_operation,
    classify_telemetry_network_posture, evaluate_permission_suppression, is_diagnostic_warming_up,
    is_valid_app_insights_app_id, is_valid_canonical_arm_resource_id,
    map_workspace_table_to_classic_app_insights, parse_arm_diagnostic_settings,
    redact_untrusted_log_payload, requires_archive_search_job, validate_guarded_adhoc_kql,
    validate_l4_breakglass_isolation, validate_logql_query, validate_loki_label_value_enumeration,
    validate_promql_query, validate_recipe_promotion_transition, validate_traceql_query,
    L4BreakGlassSessionPolicy, PermissionSuppressionOutcome, PrivacyAccessLevel, ScopeMembership,
    TelemetryBackendKind, TelemetryDeltaKind, TelemetryNetworkPosture, TelemetryPlanTier,
    TelemetryPreflightStatus, TelemetryRecipeCandidateDraft,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};

use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::OperatorRole;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

mod part1_activel4breakglasssession;
#[allow(unused_imports)]
pub use part1_activel4breakglasssession::{TelemetryWave23State, DiagnosticSyncRequest, DeltaIngestRequest, OssBackendEnrollRequest, OssQueryRequest, GuardedAdhocQueryRequest, L4BreakGlassOpenRequest, L4BreakGlassRequest, L4BreakGlassQueryRequest, RecipeProposeRequest, RecipePromoteRequest, PreflightEntry, build_telemetry_wave23_routes, evaluate_oss_query_plan, evaluate_guarded_adhoc_query};
#[allow(unused_imports)]
use part1_activel4breakglasssession::{ARM_SCOPE, CLASSIC_APP_INSIGHTS_ORIGIN, WAVE23_HTTP_TIMEOUT_SECS, WAVE23_MAX_BODY_BYTES, MAX_ACTIVE_L4_SESSIONS, WAVE23_SEQ, ActiveL4BreakGlassSession, PendingL4Request, take_l4_request, handle_preflight_matrix, handle_diagnostics_sync, handle_delta_ingest, handle_list_oss_backends, handle_enroll_oss_backend, handle_oss_query, handle_guarded_adhoc_query, handle_l4_breakglass_open, handle_l4_breakglass_query, attach_l4_isolation_headers, handle_list_recipe_candidates, handle_propose_recipe_candidate};
mod part2_promote_recipe_candidate;
#[allow(unused_imports)]
use part2_promote_recipe_candidate::{handle_promote_recipe_candidate, parse_oss_backend_kind, http_json_call, sha256_hex_str, current_unix_secs};

#[cfg(test)]
mod tests;
