//! SRP submodule `part3_a2a_post` split from `agent_gateway`.

#[allow(unused_imports)]
use super::*;


pub(super) async fn handle_a2a_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
    let caller = sanitize_caller_id(&headers, None);
    let correlation_id = resolve_correlation_id(&headers, method);
    let hop_depth = parse_hop_depth(&headers, Some(&params));

    {
        let mut gs = gateway_state().write().await;
        if !gs.a2a_enabled {
            let seq = gs.record_audit(
                "a2a",
                method,
                "gateway",
                &caller,
                &correlation_id,
                "denied",
                "a2a_disabled",
                false,
            );
            return json_gateway_response(
                StatusCode::SERVICE_UNAVAILABLE,
                jsonrpc_err(
                    id,
                    -32001,
                    "A2A gateway is disabled in Lab configuration",
                    json!({ "reason_code": "a2a_disabled", "audit_seq": seq }),
                ),
            );
        }
        if !gs.is_caller_allowed(&caller) {
            let seq = gs.record_audit(
                "a2a",
                method,
                "caller-allowlist",
                &caller,
                &correlation_id,
                "denied",
                "caller_not_allowlisted",
                false,
            );
            return json_gateway_response(
                StatusCode::FORBIDDEN,
                jsonrpc_err(
                    id,
                    -32002,
                    "Caller identity is not on the Lab A2A allowlist",
                    json!({ "reason_code": "caller_not_allowlisted", "caller_id": caller, "audit_seq": seq }),
                ),
            );
        }
        if hop_depth > MAX_HOP_DEPTH {
            let seq = gs.record_audit(
                "a2a",
                method,
                "hop-guard",
                &caller,
                &correlation_id,
                "blocked",
                "nested_a2a_hop_forbidden",
                false,
            );
            return json_gateway_response(
                StatusCode::BAD_REQUEST,
                jsonrpc_err(
                    id,
                    -32004,
                    "Nested A2A rounds are forbidden (maxHopDepth = 1)",
                    json!({
                        "hop_depth": hop_depth,
                        "max_hop_depth": MAX_HOP_DEPTH,
                        "reason_code": "nested_a2a_hop_forbidden",
                        "audit_seq": seq
                    }),
                ),
            );
        }
    }

    match method {
        "tasks/send" | "tasks/sendSubscribe" => {
            let text = extract_a2a_text(&params);
            if text.chars().count() > MAX_INPUT_CHARS {
                let mut gs = gateway_state().write().await;
                let seq = gs.record_audit(
                    "a2a",
                    method,
                    "input-budget",
                    &caller,
                    &correlation_id,
                    "blocked",
                    "input_exceeds_2000_chars",
                    false,
                );
                return json_gateway_response(
                    StatusCode::BAD_REQUEST,
                    jsonrpc_err(
                        id,
                        -32602,
                        "A2A input exceeds 2,000-character constitutional budget",
                        json!({ "max_input_chars": MAX_INPUT_CHARS, "audit_seq": seq }),
                    ),
                );
            }

            // Guard against external agent forging human approval on an existing input-required task
            let requested_task_id = params.get("id").and_then(Value::as_str);
            if let Some(tid) = requested_task_id {
                let mut gs = gateway_state().write().await;
                let is_human_only_task = gs
                    .tasks
                    .iter()
                    .find(|t| t.id == tid)
                    .is_some_and(|t| t.human_approval_only && t.state == "input-required");
                if is_human_only_task && looks_like_external_approval_attempt(&text) {
                    let seq = gs.record_audit(
                        "a2a",
                        method,
                        tid,
                        &caller,
                        &correlation_id,
                        "blocked",
                        "external_agent_approval_forgery_blocked",
                        true,
                    );
                    return json_gateway_response(
                        StatusCode::FORBIDDEN,
                        jsonrpc_err(
                            id,
                            -32005,
                            "External agents cannot approve a human-approval task",
                            json!({
                                "task_id": tid,
                                "human_approval_only": true,
                                "reason_code": "external_agent_approval_forgery_blocked",
                                "audit_seq": seq
                            }),
                        ),
                    );
                }
            }

            let explicit_skill = params
                .get("skillId")
                .or_else(|| params.pointer("/metadata/skillId"))
                .and_then(Value::as_str);
            let skill_id = infer_a2a_skill(explicit_skill, &text);
            let Some(skill) = a2a_skill_catalog().iter().find(|s| s.id == skill_id) else {
                return json_gateway_response(
                    StatusCode::BAD_REQUEST,
                    jsonrpc_err(id, -32601, "Unknown A2A skill", json!({ "skillId": skill_id })),
                );
            };

            let taint = inspect_prompt_taint(&text);
            let audit_seq = {
                let mut gs = gateway_state().write().await;
                if !gs.is_skill_enabled(skill) {
                    let seq = gs.record_audit(
                        "a2a",
                        method,
                        skill.id,
                        &caller,
                        &correlation_id,
                        "denied",
                        "skill_disabled_in_lab",
                        false,
                    );
                    return json_gateway_response(
                        StatusCode::FORBIDDEN,
                        jsonrpc_err(
                            id,
                            -32003,
                            "A2A skill is disabled in Lab catalog (opt-in required for Tier 2)",
                            json!({
                                "skillId": skill.id,
                                "tier": skill.tier.tier_num(),
                                "reason_code": "skill_disabled_in_lab",
                                "audit_seq": seq
                            }),
                        ),
                    );
                }
                if taint.tainted && skill.tier == CapabilityTier::Tier2 {
                    let seq = gs.record_audit(
                        "a2a",
                        method,
                        skill.id,
                        &caller,
                        &correlation_id,
                        "blocked",
                        "prompt_taint_blocked_tier2",
                        true,
                    );
                    return json_gateway_response(
                        StatusCode::BAD_REQUEST,
                        jsonrpc_err(
                            id,
                            -32006,
                            "Tainted input blocked from Tier 2 A2A skill",
                            json!({ "skillId": skill.id, "taint": taint, "audit_seq": seq }),
                        ),
                    );
                }
                gs.total_a2a_tasks = gs.total_a2a_tasks.saturating_add(1);
                gs.record_audit(
                    "a2a",
                    method,
                    skill.id,
                    &caller,
                    &correlation_id,
                    "allowed",
                    if taint.tainted {
                        "allowed_readonly_with_taint_flag"
                    } else {
                        "ok"
                    },
                    taint.tainted,
                )
            };

            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| format!("a2a-sess-{}", &correlation_id[correlation_id.len().saturating_sub(8)..]));

            let auth = extract_auth(&headers);
            let task = run_a2a_task_execution(
                &state,
                auth,
                skill,
                &text,
                &caller,
                &correlation_id,
                hop_depth,
                requested_task_id,
                session_id,
                audit_seq,
            )
            .await;

            {
                let mut gs = gateway_state().write().await;
                if gs.tasks.len() >= MAX_TASK_HISTORY {
                    gs.tasks.pop_front();
                }
                gs.tasks.push_back(task.clone());
            }

            if method == "tasks/sendSubscribe" {
                let mut events: Vec<Result<SseEvent, Infallible>> = Vec::new();
                for (idx, tr) in task.history.iter().enumerate() {
                    let is_final = idx + 1 == task.history.len();
                    let payload = jsonrpc_ok(
                        id.clone(),
                        json!({
                            "id": task.id,
                            "status": {
                                "state": tr.state,
                                "timestamp": tr.timestamp,
                                "message": {
                                    "role": "agent",
                                    "parts": [{ "type": "text", "text": tr.note }]
                                }
                            },
                            "final": false
                        }),
                    );
                    events.push(Ok(SseEvent::default()
                        .event("status")
                        .data(payload.to_string())));
                    if is_final {
                        let art_payload = jsonrpc_ok(
                            id.clone(),
                            json!({
                                "id": task.id,
                                "artifact": task.artifacts.first().cloned().unwrap_or(Value::Null),
                                "final": true
                            }),
                        );
                        events.push(Ok(SseEvent::default()
                            .event("artifact")
                            .data(art_payload.to_string())));
                    }
                }
                let sse = Sse::new(stream::iter(events))
                    .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)));
                let mut resp = sse.into_response();
                resp.headers_mut().insert(
                    HeaderName::from_static("x-fdai-sandbox-scope"),
                    HeaderValue::from_static(SANDBOX_SCOPE),
                );
                resp
            } else {
                json_gateway_response(
                    StatusCode::OK,
                    jsonrpc_ok(id, task_record_to_a2a_json(&task)),
                )
            }
        }
        "tasks/get" => {
            let tid = params.get("id").and_then(Value::as_str).unwrap_or("");
            let gs = gateway_state().read().await;
            if let Some(task) = gs.tasks.iter().rev().find(|t| t.id == tid) {
                json_gateway_response(
                    StatusCode::OK,
                    jsonrpc_ok(id, task_record_to_a2a_json(task)),
                )
            } else {
                json_gateway_response(
                    StatusCode::NOT_FOUND,
                    jsonrpc_err(id, -32004, "A2A task not found", json!({ "id": tid })),
                )
            }
        }
        "tasks/cancel" => {
            let tid = params.get("id").and_then(Value::as_str).unwrap_or("");
            let mut gs = gateway_state().write().await;
            let now = now_rfc3339();
            if let Some(pos) = gs.tasks.iter().rposition(|t| t.id == tid) {
                let mut updated = gs.tasks[pos].clone();
                updated.state = "canceled".to_string();
                updated.updated_at = now.clone();
                updated.message_text = "요청에 따라 작업이 취소되었습니다.".to_string();
                updated.history.push(A2aTaskTransition {
                    state: "canceled".to_string(),
                    timestamp: now,
                    note: "Canceled by caller via tasks/cancel.".to_string(),
                });
                gs.tasks[pos] = updated.clone();
                let _ = gs.record_audit(
                    "a2a",
                    "tasks/cancel",
                    tid,
                    &caller,
                    &correlation_id,
                    "allowed",
                    "task_canceled",
                    false,
                );
                json_gateway_response(
                    StatusCode::OK,
                    jsonrpc_ok(id, task_record_to_a2a_json(&updated)),
                )
            } else {
                json_gateway_response(
                    StatusCode::NOT_FOUND,
                    jsonrpc_err(id, -32004, "A2A task not found", json!({ "id": tid })),
                )
            }
        }
        _ => json_gateway_response(
            StatusCode::OK,
            jsonrpc_err(id, -32601, "Unsupported A2A method", json!({ "method": method })),
        ),
    }
}

// ============================================================================
// Lab Management API (`/api/v4/labs/agent-gateway/*`)
// ============================================================================

#[derive(Debug, Default, Deserialize)]
pub(super) struct HandoffPromptQuery {
    pub(super) target: Option<String>,
    pub(super) protocol: Option<String>,
    pub(super) base_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct GatewayConfigPatch {
    pub(super) mcp_enabled: Option<bool>,
    pub(super) a2a_enabled: Option<bool>,
    pub(super) enforce_caller_allowlist: Option<bool>,
    pub(super) tool_toggles: Option<BTreeMap<String, bool>>,
    pub(super) skill_toggles: Option<BTreeMap<String, bool>>,
    pub(super) caller_allowlist: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SandboxInvokeRequest {
    pub(super) protocol: String,
    pub(super) method: String,
    pub(super) params: Option<Value>,
    pub(super) caller_id: Option<String>,
    pub(super) hop_depth: Option<u32>,
}

pub(super) async fn api_labs_agent_gateway_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let gs = gateway_state().read().await.clone();
    let base_url = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| format!("http://{h}"))
        .unwrap_or_else(|| "http://127.0.0.1:5290".to_string());

    let tools: Vec<Value> = mcp_tool_catalog()
        .iter()
        .map(|t| {
            let enabled = gs.is_tool_enabled(t);
            json!({
                "name": t.name,
                "category": t.category,
                "category_ko": t.category_ko,
                "tier": t.tier.tier_num(),
                "tier_label_ko": t.tier.label_ko(),
                "title_ko": t.title_ko,
                "description": t.description,
                "mapped_api": t.mapped_api,
                "read_only": t.read_only,
                "enabled": enabled,
                "locked_blocked": t.tier == CapabilityTier::Tier3,
                "sha256_pin": tool_sha256_pin(t),
                "input_schema": (t.input_schema)()
            })
        })
        .collect();

    let resources: Vec<Value> = mcp_resource_catalog()
        .iter()
        .map(|r| {
            json!({
                "uri": r.uri,
                "name": r.name,
                "title_ko": r.title_ko,
                "description": r.description,
                "mime_type": r.mime_type
            })
        })
        .collect();

    let prompts: Vec<Value> = mcp_prompt_catalog()
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "title_ko": p.title_ko,
                "description": p.description
            })
        })
        .collect();

    let skills: Vec<Value> = a2a_skill_catalog()
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "title_ko": s.title_ko,
                "tier": s.tier.tier_num(),
                "tier_label_ko": s.tier.label_ko(),
                "description": s.description,
                "pantheon_agents": s.pantheon_agents,
                "tags": s.tags,
                "examples": s.examples,
                "requires_human_approval": s.requires_human_approval,
                "enabled": gs.is_skill_enabled(s)
            })
        })
        .collect();

    let agent_card = build_agent_card_json(&gs, &base_url);
    let db_snap = fetch_db_overview_snapshot(&state).await;
    let enabled_mcp_count = mcp_tool_catalog()
        .iter()
        .filter(|t| gs.is_tool_enabled(t))
        .count();
    let enabled_a2a_count = a2a_skill_catalog()
        .iter()
        .filter(|s| gs.is_skill_enabled(s))
        .count();
    let blocked_tier3_count = mcp_tool_catalog()
        .iter()
        .filter(|t| t.tier == CapabilityTier::Tier3)
        .count();

    let recent_tasks: Vec<Value> = gs
        .tasks
        .iter()
        .rev()
        .take(20)
        .map(task_record_to_a2a_json)
        .collect();
    let recent_audit: Vec<GatewayAuditEvent> =
        gs.audit_log.iter().rev().take(30).cloned().collect();

    let data = json!({
        "mcp_enabled": gs.mcp_enabled,
        "a2a_enabled": gs.a2a_enabled,
        "enforce_caller_allowlist": gs.enforce_caller_allowlist,
        "caller_allowlist": gs.caller_allowlist,
        "endpoints": {
            "mcp": format!("{base_url}/mcp/v1"),
            "a2a_card": format!("{base_url}/.well-known/agent.json"),
            "a2a_rpc": format!("{base_url}/a2a/v1")
        },
        "protocol_versions": {
            "mcp": MCP_PROTOCOL_VERSION,
            "a2a": A2A_PROTOCOL_VERSION
        },
        "manifest_sha256": compute_manifest_digest(&gs),
        "card_sha256": agent_card.pointer("/x-fdai-governance/cardSha256").cloned().unwrap_or(Value::Null),
        "counts": {
            "enabled_mcp_tools": enabled_mcp_count,
            "total_mcp_tools": mcp_tool_catalog().len(),
            "mcp_resources": mcp_resource_catalog().len(),
            "mcp_prompts": mcp_prompt_catalog().len(),
            "enabled_a2a_skills": enabled_a2a_count,
            "total_a2a_skills": a2a_skill_catalog().len(),
            "blocked_tier3": blocked_tier3_count,
            "total_mcp_calls": gs.total_mcp_calls,
            "total_a2a_tasks": gs.total_a2a_tasks,
            "total_blocked_calls": gs.total_blocked_calls,
            "total_taint_blocks": gs.total_taint_blocks
        },
        "mcp_tools": tools,
        "mcp_resources": resources,
        "mcp_prompts": prompts,
        "a2a_skills": skills,
        "agent_card": agent_card,
        "recent_tasks": recent_tasks,
        "recent_audit": recent_audit,
        "db_snapshot": db_snap
    });

    json_gateway_response(
        StatusCode::OK,
        json!({
            "source": "console-lab-gateway",
            "schema_version": SCHEMA_VERSION,
            "panel": "agent-gateway",
            "upstream_endpoint": "/api/v4/labs/agent-gateway",
            "measurement_state": "measured",
            "measurement_status": "measured",
            "isolation": lab_isolation_boundary(),
            "data": data
        }),
    )
}

fn constant_time_eq_gateway_token(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(super) async fn verify_gateway_config_patch_auth_with_token(
    headers: &HeaderMap,
    db_configured: bool,
    expected_control_token: Option<&str>,
) -> Result<String, (StatusCode, &'static str)> {
    let valid_expected = expected_control_token.filter(|t| t.len() >= 16);
    if let Some(provided_tok) = headers
        .get("x-fdai-operator-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(expected) = valid_expected {
            if constant_time_eq_gateway_token(provided_tok, expected) {
                return Ok(sanitize_caller_id(headers, Some("verified-control-token-operator")));
            }
            return Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"));
        }
    }

    let is_loopback_host_str = |raw: &str| -> bool {
        let trimmed = raw.trim();
        let host = if let Some(rest) = trimmed.strip_prefix('[') {
            rest.split(']').next().unwrap_or("")
        } else {
            trimmed.split(':').next().unwrap_or("")
        };
        matches!(
            host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "::1"
        )
    };
    let is_loopback_url_header = |raw: &str| -> bool {
        let trimmed = raw.trim();
        let Some(after_scheme) = trimmed
            .strip_prefix("http://")
            .or_else(|| trimmed.strip_prefix("https://"))
        else {
            return false;
        };
        let authority = after_scheme.split('/').next().unwrap_or("");
        is_loopback_host_str(authority)
    };
    let is_truthy_env = |key: &str| -> bool {
        std::env::var(key).is_ok_and(|s| {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
    };
    let local_cli_enabled = is_truthy_env("FDAI_OPERATOR_API_LOCAL_AZURE_CLI")
        && is_truthy_env("FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM")
        && std::env::var("RUNTIME_ENV")
            .is_ok_and(|s| s.trim().eq_ignore_ascii_case("dev"));
    let explicit_auth_hdr = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if local_cli_enabled && explicit_auth_hdr.is_none() {
        let host_ok = headers
            .get(axum::http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .is_some_and(is_loopback_host_str);
        let origin_ok = headers
            .get(axum::http::header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .map(is_loopback_url_header)
            .unwrap_or(true);
        let referer_ok = headers
            .get(axum::http::header::REFERER)
            .and_then(|v| v.to_str().ok())
            .map(is_loopback_url_header)
            .unwrap_or(true);
        if host_ok && origin_ok && referer_ok {
            static LOCAL_CLI_GW_SUBJECT: std::sync::OnceLock<Option<String>> =
                std::sync::OnceLock::new();
            let verified_subject = LOCAL_CLI_GW_SUBJECT
                .get_or_init(|| {
                    fdai_http_runtime::OperatorAuthenticator::from_env()
                        .ok()
                        .and_then(|auth| {
                            auth.local_cli_profile_and_token()
                                .map(|(p, _)| p.username.clone())
                        })
                        .filter(|s| !s.trim().is_empty())
                })
                .clone();
            if let Some(subject) = verified_subject {
                return Ok(format!("local-azure-cli:{subject}"));
            }
        }
    }

    let has_env_auth = (std::env::var("FDAI_ENTRA_TENANT_ID")
        .is_ok_and(|s| !s.trim().is_empty())
        && std::env::var("FDAI_API_AUDIENCE").is_ok_and(|s| !s.trim().is_empty()))
        || std::env::var("FDAI_E2E_BEARER").is_ok_and(|s| !s.trim().is_empty())
        || is_truthy_env("FDAI_OPERATOR_API_DEV_MODE")
        || is_truthy_env("FDAI_OPERATOR_API_LOCAL_AZURE_CLI");

    if has_env_auth {
        if let Ok(auth) = fdai_http_runtime::OperatorAuthenticator::from_env() {
            return match auth
                .require_any(
                    explicit_auth_hdr,
                    &[
                        fdai_http_runtime::OperatorRole::Owner,
                        fdai_http_runtime::OperatorRole::Approver,
                    ],
                )
                .await
            {
                Ok(verified) => Ok(verified.principal.subject_id),
                Err(fdai_http_runtime::AuthError::Unauthenticated(_)) => {
                    Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))
                }
                Err(fdai_http_runtime::AuthError::Forbidden(_)) => {
                    Err((StatusCode::FORBIDDEN, "insufficient_operator_role"))
                }
            };
        }
    }

    if valid_expected.is_some() {
        return Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"));
    }
    if db_configured {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "operator_authenticator_unconfigured",
        ));
    }

    Ok(sanitize_caller_id(headers, None))
}

pub(super) async fn api_labs_agent_gateway_config_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(patch): Json<GatewayConfigPatch>,
) -> Response {
    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    let caller = match verify_gateway_config_patch_auth_with_token(
        &headers,
        state.db.is_configured(),
        expected_tok.as_deref(),
    )
    .await
    {
        Ok(actor) => actor,
        Err((status, code)) => {
            return json_gateway_response(
                status,
                json!({
                    "error": code,
                    "isolation": lab_isolation_boundary()
                }),
            );
        }
    };
    let correlation_id = resolve_correlation_id(&headers, "config-patch");
    let mut gs = gateway_state().write().await;

    if let Some(ref toggles) = patch.tool_toggles {
        for (name, &requested) in toggles {
            let Some(spec) = mcp_tool_catalog().iter().find(|t| t.name == name) else {
                return json_gateway_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": format!("unknown MCP tool: {name}"),
                        "isolation": lab_isolation_boundary()
                    }),
                );
            };
            if spec.tier == CapabilityTier::Tier3 && requested {
                let seq = gs.record_audit(
                    "gateway-config",
                    "PATCH",
                    name,
                    &caller,
                    &correlation_id,
                    "blocked",
                    "cannot_enable_tier3_tool",
                    false,
                );
                return json_gateway_response(
                    StatusCode::FORBIDDEN,
                    json!({
                        "error": "Tier 3 tools are permanently blocked by FDAI Constitution and cannot be enabled",
                        "tool": name,
                        "reason_code": "cannot_enable_tier3_tool",
                        "audit_seq": seq,
                        "isolation": lab_isolation_boundary()
                    }),
                );
            }
        }
    }

    if let Some(ref skill_toggles) = patch.skill_toggles {
        for name in skill_toggles.keys() {
            if !a2a_skill_catalog().iter().any(|s| s.id == name) {
                return json_gateway_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": format!("unknown A2A skill: {name}"),
                        "isolation": lab_isolation_boundary()
                    }),
                );
            }
        }
    }

    if let Some(v) = patch.mcp_enabled {
        gs.mcp_enabled = v;
    }
    if let Some(v) = patch.a2a_enabled {
        gs.a2a_enabled = v;
    }
    if let Some(v) = patch.enforce_caller_allowlist {
        gs.enforce_caller_allowlist = v;
    }
    if let Some(toggles) = patch.tool_toggles {
        for (k, v) in toggles {
            gs.tool_overrides.insert(k, v);
        }
    }
    if let Some(skill_toggles) = patch.skill_toggles {
        for (k, v) in skill_toggles {
            gs.skill_overrides.insert(k, v);
        }
    }
    if let Some(callers) = patch.caller_allowlist {
        let cleaned: Vec<String> = callers
            .into_iter()
            .map(|c| {
                c.trim()
                    .chars()
                    .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '@' | ':'))
                    .take(96)
                    .collect::<String>()
            })
            .filter(|c| !c.is_empty())
            .take(MAX_CALLER_ALLOWLIST)
            .collect();
        if !cleaned.is_empty() {
            gs.caller_allowlist = cleaned;
        }
    }

    let seq = gs.record_audit(
        "gateway-config",
        "PATCH",
        "catalog",
        &caller,
        &correlation_id,
        "allowed",
        "lab_config_updated",
        false,
    );

    json_gateway_response(
        StatusCode::OK,
        json!({
            "updated": true,
            "audit_seq": seq,
            "mcp_enabled": gs.mcp_enabled,
            "a2a_enabled": gs.a2a_enabled,
            "enforce_caller_allowlist": gs.enforce_caller_allowlist,
            "manifest_sha256": compute_manifest_digest(&gs),
            "isolation": lab_isolation_boundary()
        }),
    )
}

pub(super) async fn api_labs_agent_gateway_handoff_prompt(
    Query(q): Query<HandoffPromptQuery>,
    headers: HeaderMap,
) -> Response {
    let gs = gateway_state().read().await;
    let host_default = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| format!("http://{h}"));
    let base_url = sanitize_base_url(q.base_url.as_deref().or(host_default.as_deref()));
    let target = q.target.as_deref().unwrap_or("universal");
    let protocol = q.protocol.as_deref().unwrap_or("both");
    let bundle = build_handoff_prompt(&gs, target, protocol, &base_url);

    json_gateway_response(
        StatusCode::OK,
        json!({
            "source": "console-lab-gateway",
            "schema_version": SCHEMA_VERSION,
            "panel": "agent-gateway",
            "measurement_state": "measured",
            "measurement_status": "measured",
            "isolation": lab_isolation_boundary(),
            "data": bundle
        }),
    )
}

pub(super) async fn api_labs_agent_gateway_sandbox_invoke(
    State(state): State<AppState>,
    mut headers: HeaderMap,
    Json(req): Json<SandboxInvokeRequest>,
) -> Response {
    if let Some(ref cid) = req.caller_id {
        if let Ok(hv) = HeaderValue::from_str(cid.trim()) {
            headers.insert(HeaderName::from_static("x-fdai-caller-id"), hv);
        }
    }
    if let Some(hop) = req.hop_depth {
        if let Ok(hv) = HeaderValue::from_str(&hop.to_string()) {
            headers.insert(HeaderName::from_static("x-fdai-a2a-hop"), hv);
        }
    }
    let rpc = json!({
        "jsonrpc": "2.0",
        "id": format!("sandbox-{}", now_unix_secs()),
        "method": req.method,
        "params": req.params.unwrap_or_else(|| json!({}))
    });

    match req.protocol.trim().to_ascii_lowercase().as_str() {
        "mcp" => handle_mcp_post(State(state), headers, Json(rpc)).await,
        "a2a" => handle_a2a_post(State(state), headers, Json(rpc)).await,
        other => json_gateway_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": format!("unsupported protocol '{other}'; expected 'mcp' or 'a2a'"),
                "isolation": lab_isolation_boundary()
            }),
        ),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        // Data Plane: MCP Streamable HTTP
        .route("/mcp/v1", get(handle_mcp_get).post(handle_mcp_post))
        // Data Plane: A2A Discovery & JSON-RPC / SSE
        .route("/.well-known/agent.json", get(handle_a2a_agent_card))
        .route("/.well-known/agent-card.json", get(handle_a2a_agent_card))
        .route("/a2a/v1", post(handle_a2a_post))
        // Domain 7 Labs Management API
        .route(
            "/api/v4/labs/agent-gateway",
            get(api_labs_agent_gateway_summary),
        )
        .route(
            "/api/v4/labs/agent-gateway/summary",
            get(api_labs_agent_gateway_summary),
        )
        .route(
            "/api/v4/labs/agent-gateway/config",
            patch(api_labs_agent_gateway_config_patch),
        )
        .route(
            "/api/v4/labs/agent-gateway/agent-card",
            get(handle_a2a_agent_card),
        )
        .route(
            "/api/v4/labs/agent-gateway/handoff-prompt",
            get(api_labs_agent_gateway_handoff_prompt),
        )
        .route(
            "/api/v4/labs/agent-gateway/sandbox-invoke",
            post(api_labs_agent_gateway_sandbox_invoke),
        )
}

#[cfg(test)]
mod config_patch_auth_tests {
    use super::*;

    #[tokio::test]
    async fn gateway_config_patch_auth_fails_closed_when_db_or_token_configured() {
        let token_expected = "gateway-control-token-0123456789";
        let empty = HeaderMap::new();
        let res_unauth =
            verify_gateway_config_patch_auth_with_token(&empty, true, Some(token_expected)).await;
        assert!(
            matches!(res_unauth, Err((StatusCode::UNAUTHORIZED, _))),
            "unauthenticated gateway config patch must fail closed with 401: {res_unauth:?}"
        );

        let mut bad = HeaderMap::new();
        bad.insert(
            "x-fdai-operator-token",
            axum::http::HeaderValue::from_static("wrong-gateway-token-0000"),
        );
        let res_bad =
            verify_gateway_config_patch_auth_with_token(&bad, true, Some(token_expected)).await;
        assert!(
            matches!(res_bad, Err((StatusCode::FORBIDDEN, _))),
            "invalid token must fail closed with 403: {res_bad:?}"
        );

        let mut good = HeaderMap::new();
        good.insert(
            "x-fdai-operator-token",
            axum::http::HeaderValue::from_static(token_expected),
        );
        let res_good =
            verify_gateway_config_patch_auth_with_token(&good, true, Some(token_expected)).await;
        assert!(
            matches!(&res_good, Ok(actor) if !actor.is_empty()),
            "valid token must succeed: {res_good:?}"
        );

        let res_no_auth = verify_gateway_config_patch_auth_with_token(&empty, true, None).await;
        assert!(
            matches!(
                res_no_auth,
                Err((
                    StatusCode::UNAUTHORIZED
                        | StatusCode::FORBIDDEN
                        | StatusCode::SERVICE_UNAVAILABLE,
                    _
                ))
            ),
            "DB-configured gateway without authenticator must fail closed: {res_no_auth:?}"
        );

        let mut cross_origin = HeaderMap::new();
        cross_origin.insert(
            axum::http::header::HOST,
            axum::http::HeaderValue::from_static("127.0.0.1:5290"),
        );
        cross_origin.insert(
            axum::http::header::ORIGIN,
            axum::http::HeaderValue::from_static("https://evil.example"),
        );
        let res_csrf = verify_gateway_config_patch_auth_with_token(
            &cross_origin,
            true,
            Some(token_expected),
        )
        .await;
        assert!(
            matches!(
                res_csrf,
                Err((StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN, _))
            ),
            "cross-origin gateway config patch must fail closed: {res_csrf:?}"
        );
    }
}
