//! Domain 6: 설정 (`settings`, 10 panels + SettingsOverlay modal).
//! Owned by the `settings` domain stream.


use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use hyper_util::rt::TokioExecutor;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::{repos, AppState};

mod part1_diagnostic_http_client;
pub use part1_diagnostic_http_client::{panel_ids, router, is_valid_iana_timezone, mask_webhook_url, has_distinct_t2_publishers};
#[allow(unused_imports)]
use part1_diagnostic_http_client::{PANELS, MAX_AUTH_HEADER_LEN, MAX_ID_LEN, MAX_REASON_LEN, MAX_QUERY_LEN, MAX_POLICY_DEPTH, MAX_POLICY_KEYS, MAX_POLICY_BYTES, MAX_CONCURRENT_DIAGNOSTIC_PROBES, ALLOWED_LOCALES, ALLOWED_ANSWER_DETAILS, ALLOWED_ANSWER_FORMATS, ALLOWED_AUTONOMY_PROFILES, ALLOWED_MEMORY_SCOPES, ALLOWED_IANA_AREAS, DIAG_HTTP_CLIENT, DIAG_SEMAPHORE, diagnostic_http_client, diagnostic_semaphore, settings_persistence_failure, is_empty_for_enrichment, enrich_json_object, enrich_json_value, models_needs_resolved_enrichment, settings_json_response, has_control_chars, extract_auth, extract_idempotency_key, sanitize_kv_segment, is_valid_email_addr, overlay_contract_json, is_blocked_ipv4, is_safe_webhook_url, validate_policy_object, page_settings, api_settings_overlay, api_settings_summary, api_settings_general_get, GeneralPatchRequest, api_settings_general_patch, api_settings_environment, api_settings_models, ModelsPatchRequest, api_settings_models_patch, ValidateT2Request, api_settings_models_validate_t2, ALLOWED_MODEL_PUBLISHERS, ALLOWED_MODEL_TIERS, ALLOWED_MODEL_ROLES, ALLOWED_MODEL_SKUS};
#[cfg(test)]
#[allow(unused_imports)]
use part1_diagnostic_http_client::{TEMPLATE};
mod part2_merge_models_catalog_and_ver;
#[allow(unused_imports)]
use part2_merge_models_catalog_and_ver::{merge_models_catalog_and_verifiers, ModelDeploymentCreateRequest, contains_secret_pattern, api_settings_models_deployment_create, ModelDeploymentDeleteRequest, api_settings_models_deployment_delete, ArmCatalogQuery, api_settings_models_arm_catalog, ModelProvisionPlanRequest, api_settings_models_provision_plan, ModelProvisionApplyRequest, api_settings_models_provision_apply, api_settings_models_provision_jobs, ModelProvisionCancelRequest, api_settings_models_provision_cancel, api_settings_models_t1_probe_get, T1ProbeConfigPatchRequest, api_settings_models_t1_probe_patch, T1ProbeRunRequest, api_settings_models_t1_probe_run, api_settings_runtime_get, RuntimePatchRequest, api_settings_runtime_patch, build_azure_iam_groups_payload, render_azure_iam_tfvars_preview, api_settings_telemetry_governance_get};
mod part3_settings_iam_azure_groups_ge;
#[allow(unused_imports)]
use part3_settings_iam_azure_groups_ge::{api_settings_iam_azure_groups_get, AzureIamGroupsPatchRequest, api_settings_iam_azure_groups_patch, api_settings_iam, IamDecisionRequest, api_settings_iam_decision, ASSIGNABLE_IAM_ROLES, PANTHEON_AGENT_NAMES, normalize_assignable_role, normalize_pantheon_agent, IamUserAssignRequest, api_settings_iam_user_assign, IamAccessRequestCreate, api_settings_iam_request_create, IamAssignmentUpsertRequest, api_settings_iam_assignment_upsert, api_settings_integrations_get, IntegrationsPatchRequest, api_settings_integrations_patch, IntegrationTestRequest, api_settings_integrations_test, probe_service_healthz};
mod part4_settings_diagnostics;
#[allow(unused_imports)]
use part4_settings_diagnostics::{api_settings_diagnostics, MemoryQuery, api_settings_memory, MemoryCreateRequest, api_settings_memory_create, MemoryExtendRequest, api_settings_memory_extend, MemoryDeleteRequest, api_settings_memory_delete};
mod part5_slack_oauth_and_webhooks;
mod part6_vm_forensic_danger_zone;
#[allow(unused_imports)]
use part6_vm_forensic_danger_zone::{
    VM_FORENSIC_DANGER_ZONE_KV_KEY, api_settings_iam_vm_forensic_get,
    api_settings_iam_vm_forensic_patch, VmForensicEvaluateRequest,
    api_settings_iam_vm_forensic_evaluate, verify_settings_mutation_auth,
    settings_auth_error_response,
};
#[allow(unused_imports)]
use part5_slack_oauth_and_webhooks::{
    SLACK_OAUTH_KV_KEY, A1_BIDIRECTIONAL_KV_KEY, WEBHOOKS_KV_KEY, SLACK_OAUTH_CALLBACK_PATH,
    SLACK_OAUTH_SCOPE, percent_encode_rfc3986, sanitize_manifest_app_name,
    is_safe_https_oauth_redirect_uri, is_valid_slack_client_id, mask_client_id,
    build_slack_manifest_yaml, build_slack_manifest_create_url, build_slack_oauth_summary,
    build_slack_bidirectional_manifest_yaml, build_a1_bidirectional_summary,
    detect_provider_from_url, env_var_name_for_provider, detect_env_notification_webhooks,
    detect_local_fdai_notification_webhooks, merge_configured_webhooks,
    api_settings_slack_oauth_config, SlackOauthConfigPatchRequest,
    api_settings_slack_oauth_config_patch, SlackOauthStartRequest, api_settings_slack_oauth_start,
    SlackOauthCallbackQuery, api_settings_slack_oauth_callback, WebhookRegisterRequest,
    api_settings_integrations_webhook_register, WebhookDeleteRequest,
    api_settings_integrations_webhook_delete, api_settings_a1_channel_get, A1ChannelPatchRequest,
    api_settings_a1_channel_patch,
};
mod part5b_slack_direct_tokens;
#[allow(unused_imports)]
use part5b_slack_direct_tokens::{
    is_valid_slack_app_id, is_valid_slack_team_id, mask_slack_secret_token,
    build_slack_app_settings_urls, normalize_and_validate_slack_app_token,
    normalize_and_validate_slack_bot_token, normalize_and_validate_slack_signing_secret,
    upsert_local_channel_edge_env_vars, SlackDirectTokensRequest,
    api_settings_a1_slack_tokens_post,
};
mod part7_azure_scope;
#[allow(unused_imports)]
use part7_azure_scope::{
    AZURE_SCOPE_KV_KEY, AzureScopeEntry, AzureScopeMode, api_settings_azure_scope_get,
    api_settings_azure_scope_put, api_settings_azure_scope_subscriptions,
    api_settings_azure_scope_resource_groups, api_settings_azure_scope_delete,
};

#[cfg(test)]
mod tests;
