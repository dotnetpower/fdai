//! Single Credential-Holding Governed Telemetry Query Gateway (`core-control-plane`).
//!
//! Enforces Wave 1 invariants before any provider I/O:
//! - Approved tenant/subscription/RG envelope + fixed official host allowlist (Discovery != Authority)
//! - Persistent operator denial ledger (`telemetry_permission_decision_ledger`), strictly separating
//!   human denials from transient HTTP 401/429/5xx failures
//! - Pre-query L0-L4 privacy governance (positive L1 projection, k-anonymity L2, fail-closed L3)
//! - Deterministic `QueryMode::ReviewedRecipe` & `QueryMode::SchemaAst` KQL compilation/validation
//! - HTTP 200 `PartialError` detection, post-read `UntrustedLogPayload` redaction, and durable
//!   `telemetry_query_receipt` persistence (no raw PII stored).
#![deny(clippy::all)]


use fdai_domain_core::telemetry_governance::{
    apply_monotonic_privacy_downgrade, classify_source_privacy, compile_schema_ast_kql,
    compute_permission_fingerprint, evaluate_permission_suppression,
    is_transient_non_denial_http_status, is_valid_canonical_arm_resource_id,
    load_embedded_telemetry_privacy_policy, parse_log_analytics_response_health_with_limit,
    pseudonymize_with_session_key, redact_untrusted_log_payload, resolve_cross_rg_query_route,
    suppress_small_cohorts, AuthorizedScopeEnvelope, CrossRgQueryRoute, DenialDisposition,
    PermissionDecisionRecord, PermissionSuppressionOutcome, PrivacyAccessLevel, QueryMode,
    SchemaAstKqlSpec, ScopeMembership, TelemetryBackendKind, TelemetryPlanTier,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use fdai_http_runtime::hyper_util::{
    client::legacy::{connect::HttpConnector, Client},
    rt::TokioExecutor,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{
    format_utc_rfc3339_now, AuthError, KeylessAzureAdapter, OperatorAuthenticator, OperatorRole,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{RwLock, Semaphore};

mod part1_shared_https_client;
#[allow(unused_imports)]
pub use part1_shared_https_client::{POLICY_REVISION_DEFAULT, TelemetryGatewayConfig, TelemetryGatewayState, TelemetryQueryRequest, TelemetryQueryResponse, PermissionDecisionRequest, PermissionRevokeRequest, SchemaRefreshRequest, build_telemetry_gateway_routes, execute_governed_query};
#[allow(unused_imports)]
pub(crate) use part1_shared_https_client::{shared_https_client, authenticate_roles, authenticate_roles_with_role};
#[allow(unused_imports)]
use part1_shared_https_client::{RECEIPT_SEQ, SHARED_HTTPS_CLIENT, LOG_ANALYTICS_API_ORIGIN, LOG_ANALYTICS_SCOPE, GATEWAY_HTTP_TIMEOUT_SECS, GATEWAY_MAX_RESPONSE_BYTES, TOKEN_CACHE_TTL, TOKEN_EXPIRY_SAFETY_MARGIN_SECS, MAX_L2_BUDGET_TRACKER_ENTRIES, MAX_CONCURRENT_QUERIES_PER_WORKSPACE, CachedToken, handle_gateway_status, handle_governed_query, empty_gateway_response, handle_list_permission_decisions, handle_record_permission_decision};
mod part2_revoke_permission_decision;
#[allow(unused_imports)]
pub use part2_revoke_permission_decision::{approved_columns_for_table, parse_metadata_tables};
#[allow(unused_imports)]
pub(crate) use part2_revoke_permission_decision::{resolve_workspace_arm_from_pg, load_matching_permission_decision};
#[allow(unused_imports)]
use part2_revoke_permission_decision::{handle_revoke_permission_decision, handle_schema_refresh, is_valid_workspace_id, is_reviewed_recipe_allowed, table_requires_positive_projection, CachedTableMetadata, resolve_workspace_requires_ws_perm_from_pg, load_cached_table_metadata_from_pg, load_resource_tags_from_pg, record_and_return, is_l1_pseudonymized_column, sanitize_log_analytics_rows, http_post_log_analytics, http_get_log_analytics, compute_jwt_cache_ttl, decode_base64url_no_pad, sha256_hex_str, current_unix_secs};

#[cfg(test)]
mod tests;
