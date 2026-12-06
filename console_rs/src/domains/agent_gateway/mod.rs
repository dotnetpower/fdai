//! Pure-Rust Inbound MCP (Streamable HTTP) & A2A (Agent-to-Agent) Gateway for Domain 7 Labs.
//!
//! Enforces FDAI Constitutional boundaries inside `lab-sandbox`:
//! - Tier 1 (Read-Only Grounded Intelligence & Dry-Run): enabled by default, zero mutation.
//! - Tier 2 (Guided Draft / Human-Approval Queue): opt-in disabled by default, `mutation_authority: "none"`.
//! - Tier 3 (Approval decisions, IAM grants, policy promotion, direct execution, chaos): permanently denied.
//! - Anti-Rug-Pull SHA-256 pinning (`ring::digest::SHA256`) over MCP tools, manifest, and A2A Agent Card.
//! - Bidirectional Taint Guard (invisible Unicode stripping + prompt injection / exfil URL detection).
//! - Internal Pantheon A2A invariants (`maxHopDepth = 1`, `2,000` char input cap, unknown caller/skill denial,
//!   `human_approval_only` guard against external agent approval forgery, hash-chained audit events).
//! - Developer Handoff Prompt generator for GitHub Copilot, Claude Code, Azure AI Foundry, and universal agents.


use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{
        sse::{Event as SseEvent, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, patch, post},
    Json, Router,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    convert::Infallible,
    sync::{Arc, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::RwLock;

use crate::{
    db::{cell_i64, cell_str},
    domains::agents::PANTHEON_CATALOG,
    AppState,
};

mod part1_mcptoolspec;
pub use part1_mcptoolspec::{CapabilityTier, PromptTaintCheck, sha256_hex, strip_invisible_for_matching, inspect_prompt_taint};
#[allow(unused_imports)]
use part1_mcptoolspec::{SANDBOX_SCOPE, SCHEMA_VERSION, MCP_PROTOCOL_VERSION, A2A_PROTOCOL_VERSION, MAX_INPUT_CHARS, MAX_HOP_DEPTH, MAX_AUDIT_EVENTS, MAX_TASK_HISTORY, MAX_CALLER_ALLOWLIST, MAX_BASE_URL_LEN, McpToolSpec, McpResourceSpec, McpPromptSpec, A2aSkillSpec, A2aTaskTransition, A2aTaskRecord, GatewayAuditEvent, GatewayState, GATEWAY_STATE, gateway_state, now_unix_secs, now_rfc3339, is_invisible_char, is_private_or_metadata_host, verify_external_mcp_tool, sanitize_caller_id, parse_hop_depth, resolve_correlation_id, sanitize_base_url, extract_auth, lab_isolation_boundary, json_gateway_response, schema_empty_obj, schema_scope_filter, schema_blast_radius, schema_change_eval, schema_incident_id, schema_mcp_audit, schema_taint_check, schema_doc_search, schema_bragi_query, schema_draft_proposal, mcp_tool_catalog, mcp_resource_catalog, mcp_prompt_catalog, a2a_skill_catalog, tool_sha256_pin, compute_manifest_digest, build_agent_card_json, fetch_db_overview_snapshot, fetch_db_resources, fetch_db_audit_tail, evaluate_change_safety_dry_run};
mod part2_execute_mcp_tool;
#[allow(unused_imports)]
use part2_execute_mcp_tool::{execute_mcp_tool, read_mcp_resource, build_handoff_prompt, jsonrpc_ok, jsonrpc_err, handle_mcp_get, handle_mcp_post, handle_a2a_agent_card, extract_a2a_text, infer_a2a_skill, looks_like_external_approval_attempt, task_record_to_a2a_json, run_a2a_task_execution};
mod part3_a2a_post;
pub use part3_a2a_post::{router};
#[allow(unused_imports)]
use part3_a2a_post::{handle_a2a_post, HandoffPromptQuery, GatewayConfigPatch, SandboxInvokeRequest, api_labs_agent_gateway_summary, api_labs_agent_gateway_config_patch, api_labs_agent_gateway_handoff_prompt, api_labs_agent_gateway_sandbox_invoke};

#[cfg(test)]
mod tests;
