// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure Zero-I/O Governed Telemetry Observability Kernel.
//!
//! Enforces:
//! - Discovery != Authority (approved tenant/subscription/RG envelope + host allowlist + pinned OSS)
//! - Query trust modes separated from runtime tiers (`ReviewedRecipe`, `SchemaAst`, `GuardedAdhoc`)
//! - Five-level pre-query privacy governance (`L0`-`L4`: positive allowlist projections, k-anonymity
//!   aggregates, fail-closed L3 for unclassified sources, and fully isolated L4 break-glass)
//! - Deterministic KQL / PromQL / LogQL guards and HTTP 200 `PartialError` detection
//! - Persistent operator permission denial ledger separating human denials from transient 401/429/5xx
//! - Session-keyed HMAC-SHA256 pseudonymization and post-read PII/secret redaction
#![deny(clippy::all)]


use crate::code_security_enterprise::sha256_hex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

mod part1_telemetryprivacypolicy;
#[allow(unused_imports)]
pub use part1_telemetryprivacypolicy::{TelemetryPrivacyPolicy, load_embedded_telemetry_privacy_policy, parse_telemetry_privacy_policy_yaml, DEFAULT_MIN_COHORT_SIZE, DEFAULT_MIN_L2_BIN_MINUTES, DEFAULT_MAX_L2_QUERIES_PER_INVESTIGATION, DEFAULT_MAX_ROWS_CAP, DEFAULT_DIAGNOSTIC_WARMING_SECS, DEFAULT_MAX_PROMQL_DATA_POINTS, DEFAULT_L4_MAX_TTL_SECS, OFFICIAL_AZURE_TELEMETRY_HOSTS, DEFAULT_DENIED_PII_TABLES, DEFAULT_PII_COLUMN_HEURISTICS, DEFAULT_L2_APPROVED_DIMENSIONS, QueryMode, PrivacyAccessLevel, TelemetryPlanTier, TelemetryBackendKind, AuthorizedScopeEnvelope, ScopeMembership, DiagnosticSettingBinding, CrossRgQueryRoute, resolve_cross_rg_query_route, is_valid_canonical_arm_resource_id, is_diagnostic_warming_up, build_mode_transition_table_expr, classify_source_privacy, SchemaAstKqlSpec, compile_schema_ast_kql, validate_kql_query, validate_promql_query, validate_logql_query, validate_loki_label_value_enumeration, L4BreakGlassSessionPolicy, validate_l4_breakglass_isolation, LogAnalyticsResponseHealth, parse_log_analytics_response_health, parse_log_analytics_response_health_with_limit, suppress_small_cohorts, apply_monotonic_privacy_downgrade, pseudonymize_with_session_key, LogRedactionResult, redact_untrusted_log_payload, DenialDisposition, PermissionDecisionRecord, PermissionSuppressionOutcome, is_transient_non_denial_http_status, compute_permission_fingerprint, evaluate_permission_suppression, map_workspace_table_to_classic_app_insights, TelemetryNetworkPosture, classify_telemetry_network_posture, TelemetryDeltaKind, classify_telemetry_delta_operation};
#[allow(unused_imports)]
use part1_telemetryprivacypolicy::{EMBEDDED_PRIVACY_POLICY_YAML, CACHED_EMBEDDED_POLICY, normalize_kql_whitespace, has_unbounded_regex_matcher, extract_arm_segment, extract_https_origin, is_cgnat_100_64, is_non_dotted_or_obfuscated_ip, is_private_or_metadata_origin, is_valid_kql_identifier, contains_spaced_call, sha256_bytes, looks_like_email, looks_like_kr_rrn, looks_like_phone_number, looks_like_payment_card};
mod part2_dcrtransformanalysis;
#[allow(unused_imports)]
pub use part2_dcrtransformanalysis::{DcrTransformAnalysis, analyze_dcr_transform_kql, parse_arm_diagnostic_settings, WorkspaceTablePlanInfo, parse_arm_workspace_tables, requires_archive_search_job, validate_traceql_query, is_valid_app_insights_app_id, validate_guarded_adhoc_kql, TelemetryRecipeCandidateDraft, validate_recipe_promotion_transition, TelemetryPreflightStatus};
#[allow(unused_imports)]
use part2_dcrtransformanalysis::{parse_kql_time_bin_minutes};

#[cfg(test)]
mod tests;
