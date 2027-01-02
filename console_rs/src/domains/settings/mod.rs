// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 6: 설정 (`settings`, 10 panels + SettingsOverlay modal).
//! Owned by the `settings` domain stream.

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::{build_service_http_client, ServiceHttpConnector};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::Client;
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
#[cfg(test)]
#[allow(unused_imports)]
use part1_diagnostic_http_client::TEMPLATE;
#[allow(unused_imports)]
use part1_diagnostic_http_client::{
    api_settings_environment, api_settings_general_get, api_settings_general_patch,
    api_settings_models, api_settings_models_patch, api_settings_models_validate_t2,
    api_settings_overlay, api_settings_summary, diagnostic_http_client, diagnostic_semaphore,
    enrich_json_object, enrich_json_value, extract_auth, extract_idempotency_key,
    has_control_chars, is_blocked_ipv4, is_empty_for_enrichment, is_safe_webhook_url,
    is_valid_email_addr, models_needs_resolved_enrichment, overlay_contract_json, page_settings,
    sanitize_kv_segment, settings_json_response, settings_persistence_failure,
    validate_policy_object, GeneralPatchRequest, ModelsPatchRequest, ValidateT2Request,
    ALLOWED_ANSWER_DETAILS, ALLOWED_ANSWER_FORMATS, ALLOWED_AUTONOMY_PROFILES, ALLOWED_IANA_AREAS,
    ALLOWED_LOCALES, ALLOWED_MEMORY_SCOPES, ALLOWED_MODEL_PUBLISHERS, ALLOWED_MODEL_ROLES,
    ALLOWED_MODEL_SKUS, ALLOWED_MODEL_TIERS, DIAG_HTTP_CLIENT, DIAG_SEMAPHORE, MAX_AUTH_HEADER_LEN,
    MAX_CONCURRENT_DIAGNOSTIC_PROBES, MAX_ID_LEN, MAX_POLICY_BYTES, MAX_POLICY_DEPTH,
    MAX_POLICY_KEYS, MAX_QUERY_LEN, MAX_REASON_LEN, PANELS,
};
pub use part1_diagnostic_http_client::{
    has_distinct_t2_publishers, is_valid_iana_timezone, mask_webhook_url, panel_ids, router,
};
mod part2_merge_models_catalog_and_ver;
pub(crate) use part2_merge_models_catalog_and_ver::contains_secret_pattern;
#[allow(unused_imports)]
use part2_merge_models_catalog_and_ver::{
    api_settings_models_arm_catalog, api_settings_models_provision_apply,
    api_settings_models_provision_cancel, api_settings_models_provision_jobs,
    api_settings_models_provision_plan, api_settings_models_t1_probe_get,
    api_settings_models_t1_probe_patch, api_settings_models_t1_probe_run, api_settings_runtime_get,
    api_settings_runtime_patch, api_settings_telemetry_governance_get,
    build_azure_iam_groups_payload, merge_models_catalog_and_verifiers,
    render_azure_iam_tfvars_preview, ArmCatalogQuery, ModelProvisionApplyRequest, ModelProvisionCancelRequest,
    ModelProvisionPlanRequest, RuntimePatchRequest, T1ProbeConfigPatchRequest, T1ProbeRunRequest,
};
mod part14_model_connection;
mod part15_log_setup;
use part14_model_connection::{
    api_settings_models_azure_deployments, api_settings_models_deployment_create,
    api_settings_models_deployment_delete, use_for_chat, use_for_deep, ANALYSIS, CHECK,
};
mod part11_environment_settings;
use part11_environment_settings::{
    api_settings_environment_variables, api_settings_environment_variables_patch,
    save_channel_settings,
};
mod part3_settings_iam_azure_groups_ge;
#[allow(unused_imports)]
use part3_settings_iam_azure_groups_ge::{
    api_settings_iam, api_settings_iam_assignment_upsert, api_settings_iam_azure_groups_get,
    api_settings_iam_azure_groups_patch, api_settings_iam_decision,
    api_settings_iam_request_create, api_settings_iam_user_assign, api_settings_integrations_get,
    api_settings_integrations_patch, api_settings_integrations_test, normalize_assignable_role,
    normalize_pantheon_agent, optional_reason, probe_service_healthz, AzureIamGroupsPatchRequest,
    IamAccessRequestCreate, IamAssignmentUpsertRequest, IamDecisionRequest, IamUserAssignRequest,
    IntegrationTestRequest, IntegrationsPatchRequest, ASSIGNABLE_IAM_ROLES, PANTHEON_AGENT_NAMES,
};
mod part3b_iam_lifecycle;
#[allow(unused_imports)]
use part3b_iam_lifecycle::{
    api_settings_iam_assignment_revoke, api_settings_iam_user_revoke,
    enrich_iam_self_and_session_principals, generate_iam_request_id, highest_iam_role,
    is_iam_record_revoked, is_placeholder_dev_principal,
    parse_signed_in_azure_principal_from_claims_and_account, validate_authoritative_decision,
    validate_user_revocation, IamAssignmentRevokeRequest,
    IamUserRevokeRequest, ResolvedDecisionSubjects,
};
pub(crate) use part11_environment_settings::save_environment_setting;
pub(crate) use part3b_iam_lifecycle::resolve_cached_local_azure_principal;
mod part3d_saved_roles;
mod part3e_channel_access;
mod part4_settings_diagnostics;
#[allow(unused_imports)]
use part4_settings_diagnostics::{
    api_settings_diagnostics, api_settings_memory, api_settings_memory_create,
    api_settings_memory_delete, api_settings_memory_extend, MemoryCreateRequest,
    MemoryDeleteRequest, MemoryExtendRequest, MemoryQuery,
};
mod part5_slack_oauth_and_webhooks;
mod slack_sign_in_state;
mod part6_vm_forensic_danger_zone;
mod part7_ocr_benchmark;
#[allow(unused_imports)]
use part5_slack_oauth_and_webhooks::{
    api_settings_a1_channel_get, api_settings_a1_channel_patch,
    api_settings_integrations_webhook_delete, api_settings_integrations_webhook_register,
    api_settings_slack_oauth_callback, api_settings_slack_oauth_config,
    api_settings_slack_oauth_config_patch, api_settings_slack_oauth_start,
    build_a1_bidirectional_summary, build_slack_bidirectional_manifest_yaml,
    build_slack_manifest_create_url, build_slack_manifest_yaml, build_slack_oauth_summary,
    detect_env_notification_webhooks, detect_local_fdai_notification_webhooks,
    detect_provider_from_url, env_var_name_for_provider, is_safe_https_oauth_redirect_uri,
    is_valid_slack_channel_id, is_valid_slack_client_id, mask_client_id, merge_configured_webhooks,
    parse_env_file_value, percent_encode_rfc3986, resolve_slack_oauth_state,
    sanitize_manifest_app_name, A1ChannelPatchRequest, SlackOauthCallbackQuery,
    SlackOauthConfigPatchRequest, SlackOauthStartRequest, WebhookDeleteRequest,
    WebhookRegisterRequest, A1_BIDIRECTIONAL_KV_KEY, SLACK_OAUTH_CALLBACK_PATH, SLACK_OAUTH_KV_KEY,
    SLACK_OAUTH_SCOPE, WEBHOOKS_KV_KEY,
};
#[allow(unused_imports)]
use part6_vm_forensic_danger_zone::{
    api_settings_iam_vm_forensic_evaluate, api_settings_iam_vm_forensic_get,
    api_settings_iam_vm_forensic_patch, settings_auth_error_response,
    verify_settings_mutation_auth, VmForensicEvaluateRequest, VM_FORENSIC_DANGER_ZONE_KV_KEY,
};
#[allow(unused_imports)]
use part7_ocr_benchmark::{
    api_settings_integrations_ocr_benchmark, api_settings_integrations_ocr_samples,
};
mod part5b_slack_direct_tokens;
mod part5d_graph_mail;
mod part5e_mail_sign_in;
mod part5f_alert_mail;
use part5f_alert_mail::api_settings_alert_mail_preview;
use part5e_mail_sign_in::{
    api_settings_mail_sign_in_check, api_settings_mail_sign_in_get, api_settings_mail_sign_in_link,
    api_settings_mail_sign_in_live, api_settings_mail_sign_in_patch, console_origin,
};
use part5d_graph_mail::{
    api_settings_graph_mail_check, api_settings_graph_mail_get, api_settings_graph_mail_patch,
    api_settings_graph_mail_test, page_graph_mail_approval,
};
#[allow(unused_imports)]
use part5b_slack_direct_tokens::{
    api_settings_a1_slack_auto_map_self_post, api_settings_a1_slack_channel_select_post,
    api_settings_a1_slack_channels_get, api_settings_a1_slack_send_test_post,
    api_settings_a1_slack_tokens_post, build_slack_app_settings_urls, build_slack_channel_url,
    compute_missing_slack_scopes, enrich_a1_bidirectional_live, extract_app_id_from_xapp_token,
    is_valid_slack_app_id, is_valid_slack_team_id, lookup_local_slack_bot_token,
    lookup_slack_live_channel_meta, mask_slack_secret_token,
    normalize_and_validate_slack_app_token, normalize_and_validate_slack_bot_token,
    normalize_and_validate_slack_signing_secret, normalize_test_webhook_url,
    upsert_local_channel_edge_env_vars, SlackAutoMapSelfRequest, SlackChannelSelectRequest,
    SlackDirectTokensRequest, SlackLiveChannelMeta, SlackSendTestRequest,
};
mod part5c_teams_setup;
pub(crate) use part5c_teams_setup::{has_teams_address, send_teams_card};
#[allow(unused_imports)]
use part5c_teams_setup::{
    api_settings_a1_teams_config_post, api_settings_a1_teams_parse_link_post,
    api_settings_a1_teams_send_test_post, build_teams_summary, parse_teams_channel_link,
    ParsedTeamsChannelLink, TeamsConfigRequest, TeamsParseLinkRequest, TeamsSendTestRequest,
};
mod part5g_telegram_setup;
use part5g_telegram_setup::{
    api_settings_a1_telegram_chats_post, api_settings_a1_telegram_config_post,
    api_settings_a1_telegram_send_test_post, build_telegram_summary,
};
mod part7_azure_scope;
mod part7b_azure_subscription_listing;
mod part7c_azure_scope_record;
mod part7d_azure_role_lookup;
mod part8_azure_scope_proxy;
#[allow(unused_imports)]
use part7_azure_scope::{
    api_settings_azure_scope_delete, api_settings_azure_scope_get, api_settings_azure_scope_put,
    api_settings_azure_scope_resource_groups, api_settings_azure_scope_subscriptions,
    AzureScopeEntry, AzureScopeMode, AZURE_SCOPE_KV_KEY,
};
mod part8_deployment_identities;
mod part8b_vault_secrets;
mod part8c_own_installation;
mod part9_deployment_identity_audit;
mod part10_discovery_readiness;
mod part12_first_discovery;
mod part13_self_observation;
mod part14_self_health;
pub use part14_self_health::{product_version, spawn_status_code_log};
mod part14b_self_health_checks;
mod part14c_state_for_chat;
mod part14d_limit_prices;
mod part14e_own_backup;
pub(crate) use part14c_state_for_chat::state_for_chat;
pub(crate) use part15_log_setup::{access_needs_for_chat, access_rows, own_identities_for_chat};
pub(crate) use part7_azure_scope::extract_jwt_oid;
mod part15_diagnostic_file;
mod part15b_aliases;
mod part16_vulnerability_data;
mod part17_firewall_needs;
mod part18_mcp_connections;
mod part19_alert_desks;
pub(crate) use part18_mcp_connections::{connected_for_chat, keep_listing_for_chat, outside_tool_rows, ChatConnections, ConnectedServer};
pub use part18_mcp_connections::spawn_outside_tool_watch;
#[allow(unused_imports)]
use part8_deployment_identities::{
    api_settings_iam_identities_export, api_settings_iam_identities_get, resolve_azure_role_name,
};
#[allow(unused_imports)]
use part10_discovery_readiness::api_settings_discovery_readiness;
pub(crate) use part10_discovery_readiness::graph_grant_command;

#[cfg(test)]
mod tests;
