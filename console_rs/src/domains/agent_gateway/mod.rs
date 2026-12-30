// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
use futures_util::stream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    convert::Infallible,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::RwLock;

use crate::{
    db::{cell_i64, cell_str},
    domains::agents::PANTHEON_CATALOG,
    AppState,
};

mod part1_mcptoolspec;
#[allow(unused_imports)]
use part1_mcptoolspec::{
    a2a_skill_catalog, build_agent_card_json, compute_manifest_digest,
    evaluate_change_safety_dry_run, extract_auth, fetch_db_audit_tail, fetch_db_overview_snapshot,
    fetch_db_resources, gateway_state, is_invisible_char, is_private_or_metadata_host,
    json_gateway_response, lab_isolation_boundary, mcp_prompt_catalog, mcp_resource_catalog,
    mcp_tool_catalog, now_rfc3339, now_unix_secs, parse_hop_depth, resolve_correlation_id,
    may_use_task, sanitize_base_url, sanitize_caller_id, verified_caller, schema_blast_radius, schema_bragi_query,
    schema_change_eval, schema_doc_search, schema_draft_proposal, schema_empty_obj,
    schema_incident_id, schema_mcp_audit, schema_scope_filter, schema_taint_check, tool_sha256_pin,
    verify_external_mcp_tool, A2aSkillSpec, A2aTaskRecord, A2aTaskTransition, GatewayAuditEvent,
    GatewayState, McpPromptSpec, McpResourceSpec, McpToolSpec, A2A_PROTOCOL_VERSION, GATEWAY_STATE,
    MAX_AUDIT_EVENTS, MAX_BASE_URL_LEN, MAX_CALLER_ALLOWLIST, MAX_HOP_DEPTH, MAX_INPUT_CHARS,
    MAX_TASK_HISTORY, MCP_PROTOCOL_VERSION, SANDBOX_SCOPE, SCHEMA_VERSION,
};
pub use part1_mcptoolspec::{
    inspect_prompt_taint, sha256_hex, strip_invisible_for_matching, CapabilityTier,
    PromptTaintCheck,
};
mod part2_execute_mcp_tool;
#[allow(unused_imports)]
use part2_execute_mcp_tool::{
    build_handoff_prompt, execute_mcp_tool, extract_a2a_text, handle_a2a_agent_card,
    handle_mcp_get, handle_mcp_post, infer_a2a_skill, jsonrpc_err, jsonrpc_ok,
    looks_like_external_approval_attempt, read_mcp_resource, run_a2a_task_execution,
    task_record_to_a2a_json,
};
mod part2b_handoff_prompt_en;
mod part3_a2a_post;
pub use part3_a2a_post::router;
#[allow(unused_imports)]
use part3_a2a_post::{
    api_labs_agent_gateway_config_patch, api_labs_agent_gateway_handoff_prompt,
    api_labs_agent_gateway_sandbox_invoke, api_labs_agent_gateway_summary, handle_a2a_post,
    GatewayConfigPatch, HandoffPromptQuery, SandboxInvokeRequest,
};

#[cfg(test)]
mod tests;
