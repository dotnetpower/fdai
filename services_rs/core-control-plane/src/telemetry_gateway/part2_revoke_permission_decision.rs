// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_revoke_permission_decision` split from `telemetry_gateway`.

#[allow(unused_imports)]
use super::*;


pub(super) async fn handle_revoke_permission_decision(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
    Json(req): Json<PermissionRevokeRequest>,
) -> impl IntoResponse {
    let decided_by = match authenticate_roles(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(sub) => sub,
        Err(err) => return err.into_response(),
    };

    if let Some(dsn) = state.config.database_url.as_deref() {
        let cfg = match PgConnectionConfig::from_dsn(dsn) {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "denial_ledger_persist_failed" })),
                )
                    .into_response();
            }
        };
        let mut client = match PgWireClient::connect(&cfg).await {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "denial_ledger_persist_failed" })),
                )
                    .into_response();
            }
        };
        let sql = format!(
            "UPDATE telemetry_permission_decision_ledger \
             SET disposition = 'revoked', decided_by = {}, reason = {}, updated_at = NOW() \
             WHERE permission_fingerprint = {} \
               AND LOWER(tenant_id) = LOWER({})",
            pg_quote_literal(&decided_by),
            pg_quote_literal(&req.reason),
            pg_quote_literal(&req.permission_fingerprint),
            pg_quote_literal(&state.config.envelope.tenant_id),
        );
        let write_ok = client.simple_query(&sql).await.is_ok();
        let _ = client.terminate().await;
        if !write_ok {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "denial_ledger_persist_failed" })),
            )
                .into_response();
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "revoked",
            "permission_fingerprint": req.permission_fingerprint,
            "decided_by": decided_by
        })),
    )
        .into_response()
}

pub(super) async fn handle_schema_refresh(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
    Json(req): Json<SchemaRefreshRequest>,
) -> impl IntoResponse {
    if let Err(err) = authenticate_roles(
        &headers,
        &[
            OperatorRole::Reader,
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    {
        return err.into_response();
    }

    let ws_id = req.workspace_id.trim();
    if !is_valid_workspace_id(ws_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_workspace_id" })),
        )
            .into_response();
    }
    // Enforce approved envelope & denial ledger before schema refresh network I/O.
    let canonical_ws_arm = match resolve_workspace_arm_from_pg(&state, ws_id).await {
        Ok(Some(found)) => found,
        Ok(None) => {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "workspace_arm_resolution_required_fail_closed" })),
            )
                .into_response();
        }
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
    };
    let eff_env = state.effective_envelope().await;
    if eff_env.check_arm_scope(&canonical_ws_arm) != ScopeMembership::InsideEnvelope {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "workspace_outside_approved_envelope" })),
        )
            .into_response();
    }
    let scope_candidates = vec![ws_id.to_string(), canonical_ws_arm.clone()];
    match load_matching_permission_decision(
        &state,
        &scope_candidates,
        TelemetryBackendKind::AzureLogAnalytics.as_str(),
    )
    .await
    {
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
        Ok(Some(dec)) => {
            if matches!(
                evaluate_permission_suppression(
                    &dec,
                    current_unix_secs(),
                    &state.config.policy_revision,
                    &state.config.role_assignment_etag,
                    None,
                ),
                PermissionSuppressionOutcome::SuppressPermanent
                    | PermissionSuppressionOutcome::SuppressUntilTtl
            ) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "suppressed_by_operator_denial" })),
                )
                    .into_response();
            }
        }
        Ok(None) => {}
    }

    let url = format!("{LOG_ANALYTICS_API_ORIGIN}/v1/workspaces/{ws_id}/metadata");
    if let Err(reason) = state
        .config
        .envelope
        .validate_endpoint_authority(&url, TelemetryBackendKind::AzureLogAnalytics)
    {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": reason }))).into_response();
    }

    let token = match state.acquire_log_analytics_token(false).await {
        Ok(t) => t,
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
    };

    let mut meta_resp = http_get_log_analytics(&url, &token).await;
    if let Err((401, _, _)) = meta_resp {
        if let Ok(refreshed) = state.acquire_log_analytics_token(true).await {
            meta_resp = http_get_log_analytics(&url, &refreshed).await;
        }
    }
    match meta_resp {
        Ok(payload) => {
            let discovered = parse_metadata_tables(&payload);
            // Enrich plan_tier & retention from ARM `/tables` when ARM token is available.
            let mut plan_map: BTreeMap<String, (String, Option<i32>, Option<i32>)> = BTreeMap::new();
            let arm_tables_url = format!(
                "https://management.azure.com{}/tables?api-version=2022-10-01",
                canonical_ws_arm.trim_end_matches('/')
            );
            if state
                .config
                .envelope
                .validate_endpoint_authority(&arm_tables_url, TelemetryBackendKind::AzureMonitorMetrics)
                .is_ok()
            {
                if let Ok(arm_tok) = state.acquire_scoped_token("https://management.azure.com/").await {
                    if let Ok(arm_payload) = http_get_log_analytics(&arm_tables_url, &arm_tok).await {
                        for tinfo in fdai_domain_core::telemetry_governance::parse_arm_workspace_tables(&arm_payload) {
                            plan_map.insert(
                                tinfo.table_name.to_ascii_lowercase(),
                                (
                                    tinfo.plan_tier.as_str().to_string(),
                                    tinfo.retention_days,
                                    tinfo.total_retention_days,
                                ),
                            );
                        }
                    }
                }
            }
            let mut persisted = 0usize;
            if let Some(dsn) = state.config.database_url.as_deref() {
                if let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) {
                    if let Ok(mut client) = PgWireClient::connect(&cfg).await {
                        let empty_tags = BTreeMap::new();
                        for (table_name, cols) in &discovered {
                            let known = !approved_columns_for_table(table_name).is_empty();
                            let level = classify_source_privacy(table_name, known, &empty_tags, cols);
                            let pii_flag = level >= PrivacyAccessLevel::L1PositiveProjection;
                            let cols_json = serde_json::to_string(cols).unwrap_or_else(|_| String::from("[]"));
                            let (plan_tier_str, ret_opt, tot_opt) = plan_map
                                .get(&table_name.to_ascii_lowercase())
                                .cloned()
                                .unwrap_or_else(|| (String::from("Analytics"), None, None));
                            let ret_sql = ret_opt.map(|d: i32| d.to_string()).unwrap_or_else(|| String::from("NULL"));
                            let tot_sql = tot_opt.map(|d: i32| d.to_string()).unwrap_or_else(|| String::from("NULL"));
                            let sql = format!(
                                "INSERT INTO telemetry_workspace_schema_cache \
                                 (workspace_id, table_name, plan_tier, retention_days, total_retention_days, \
                                  columns_json, privacy_level, pii_heuristic_flagged, policy_revision, observed_at, expires_at) \
                                 VALUES ({}, {}, {}, {}, {}, {}::jsonb, {}, {}, {}, NOW(), NOW() + INTERVAL '6 hours') \
                                 ON CONFLICT (workspace_id, table_name) DO UPDATE SET \
                                  plan_tier = EXCLUDED.plan_tier, \
                                  retention_days = EXCLUDED.retention_days, \
                                  total_retention_days = EXCLUDED.total_retention_days, \
                                  columns_json = EXCLUDED.columns_json, \
                                  privacy_level = EXCLUDED.privacy_level, \
                                  pii_heuristic_flagged = EXCLUDED.pii_heuristic_flagged, \
                                  policy_revision = EXCLUDED.policy_revision, \
                                  observed_at = NOW(), \
                                  expires_at = NOW() + INTERVAL '6 hours'",
                                pg_quote_literal(ws_id),
                                pg_quote_literal(table_name),
                                pg_quote_literal(&plan_tier_str),
                                ret_sql,
                                tot_sql,
                                pg_quote_literal(&cols_json),
                                pg_quote_literal(level.as_str()),
                                if pii_flag { "TRUE" } else { "FALSE" },
                                pg_quote_literal(&state.config.policy_revision),
                            );
                            if client.simple_query(&sql).await.is_ok() {
                                persisted += 1;
                            }
                        }
                        let _ = client.terminate().await;
                    }
                }
            }
            (
                StatusCode::OK,
                Json(json!({
                    "status": "refreshed",
                    "workspace_id": ws_id,
                    "tables_discovered": discovered.len(),
                    "tables_persisted": persisted,
                    "zero_row_metadata_only": true
                })),
            )
                .into_response()
        }
        Err((status, err, retry_after)) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "error": err,
                "upstream_status": status,
                "retry_after_secs": retry_after,
                "transient": is_transient_non_denial_http_status(status)
            })),
        )
            .into_response(),
    }
}

pub(super) fn is_valid_workspace_id(ws_id: &str) -> bool {
    let trimmed = ws_id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(super) fn is_reviewed_recipe_allowed(table_name: &str) -> bool {
    !approved_columns_for_table(table_name).is_empty()
}

pub(super) fn table_requires_positive_projection(table_name: &str) -> bool {
    matches!(
        table_name.trim().to_ascii_lowercase().as_str(),
        "azureactivity"
            | "azurediagnostics"
            | "apprequests"
            | "appexceptions"
            | "appdependencies"
            | "apptraces"
            | "containerlogv2"
            | "kubeevents"
    )
}

#[derive(Clone, Debug)]
pub(super) struct CachedTableMetadata {
    pub(super) privacy_level: PrivacyAccessLevel,
    pub(super) plan_tier: TelemetryPlanTier,
    pub(super) columns: Vec<String>,
}

pub(crate) async fn resolve_workspace_arm_from_pg(
    state: &TelemetryGatewayState,
    ws_id: &str,
) -> Result<Option<String>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(None);
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("invalid database dsn: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("workspace lookup db connect failed: {e}"))?;
    let sql = format!(
        "SELECT COALESCE(\
            NULLIF(properties->'properties'->>'providerRef', ''), \
            CASE WHEN NULLIF(properties->'properties'->>'subscriptionId', '') IS NOT NULL \
                  AND NULLIF(properties->'properties'->>'resourceGroup', '') IS NOT NULL \
                  AND NULLIF(properties->>'name', '') IS NOT NULL \
                 THEN '/subscriptions/' || (properties->'properties'->>'subscriptionId') \
                   || '/resourceGroups/' || (properties->'properties'->>'resourceGroup') \
                   || '/providers/Microsoft.OperationalInsights/workspaces/' || (properties->>'name') \
                 ELSE '' END\
         ) \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
           AND LOWER(COALESCE(properties->'properties'->'properties'->>'customerId', '')) = LOWER({}) \
         LIMIT 1",
        pg_quote_literal(ws_id)
    );
    let res = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("workspace lookup query failed: {e}"))?;
    let found = res
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let _ = client.terminate().await;
    Ok(found)
}

pub(super) async fn resolve_workspace_requires_ws_perm_from_pg(
    state: &TelemetryGatewayState,
    ws_id: &str,
) -> Result<bool, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(false);
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("workspace perm lookup dsn error: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("workspace perm lookup connect error: {e}"))?;
    let sql = format!(
        "SELECT COALESCE(properties->'properties'->'properties'->'features'->>'enableLogAccessUsingOnlyResourcePermissions', 'false') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
           AND LOWER(COALESCE(properties->'properties'->'properties'->>'customerId', '')) = LOWER({}) \
         LIMIT 1",
        pg_quote_literal(ws_id)
    );
    let res = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("workspace perm lookup query error: {e}"))?;
    let allow_resource_only = res
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_deref())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"));
    let _ = client.terminate().await;
    // Fail-closed: if allow_resource_only is not explicitly true, assume workspace permissions required.
    Ok(!allow_resource_only)
}

pub(super) async fn load_cached_table_metadata_from_pg(
    state: &TelemetryGatewayState,
    ws_id: &str,
    table_name: &str,
) -> Result<Option<CachedTableMetadata>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(None);
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("schema_cache_lookup_failed_closed: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("schema_cache_lookup_failed_closed: {e}"))?;
    let sql = format!(
        "SELECT privacy_level, plan_tier, COALESCE(columns_json::text, '[]') \
         FROM telemetry_workspace_schema_cache \
         WHERE LOWER(workspace_id) = LOWER({}) AND LOWER(table_name) = LOWER({}) \
           AND expires_at > NOW() LIMIT 1",
        pg_quote_literal(ws_id),
        pg_quote_literal(table_name),
    );
    let res = match client.simple_query(&sql).await {
        Ok(r) => r,
        Err(e) => {
            let _ = client.terminate().await;
            return Err(format!("schema_cache_lookup_failed_closed: {e}"));
        }
    };
    let out = res.rows.first().map(|row| {
        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
        let cols: Vec<String> = serde_json::from_str(g(2)).unwrap_or_default();
        CachedTableMetadata {
            privacy_level: PrivacyAccessLevel::parse_level(g(0)),
            plan_tier: TelemetryPlanTier::parse_tier(g(1)),
            columns: cols,
        }
    });
    let _ = client.terminate().await;
    Ok(out)
}

pub(super) async fn load_resource_tags_from_pg(
    state: &TelemetryGatewayState,
    resource_arm_id: &str,
) -> Result<BTreeMap<String, String>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(BTreeMap::new());
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("resource_tags_lookup_failed_closed: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("resource_tags_lookup_failed_closed: {e}"))?;
    let sql = format!(
        "SELECT COALESCE(properties->'properties'->'tags', '{{}}'::jsonb)::text \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND LOWER(COALESCE(properties->'properties'->>'providerRef', '')) = LOWER({}) \
         LIMIT 1",
        pg_quote_literal(resource_arm_id)
    );
    let res = match client.simple_query(&sql).await {
        Ok(r) => r,
        Err(e) => {
            let _ = client.terminate().await;
            return Err(format!("resource_tags_lookup_failed_closed: {e}"));
        }
    };
    let mut tags = BTreeMap::new();
    if let Some(raw) = res.rows.first().and_then(|r| r.first()).and_then(|v| v.as_deref()) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    tags.insert(k, s.to_string());
                }
            }
        }
    }
    let _ = client.terminate().await;
    Ok(tags)
}

pub(crate) async fn load_matching_permission_decision(
    state: &TelemetryGatewayState,
    scope_candidates: &[String],
    backend: &str,
) -> Result<Option<PermissionDecisionRecord>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(None);
    };
    let clean_scopes: Vec<String> = scope_candidates
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if clean_scopes.is_empty() {
        return Ok(None);
    }
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("denial ledger dsn error: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("denial ledger connect error: {e}"))?;
    let in_list = clean_scopes
        .iter()
        .map(|s| pg_quote_literal(s))
        .collect::<Vec<_>>()
        .join(", ");
    // Active deny_permanent always takes precedence over any other row so a revoked row on another
    // alias can never shadow an active permanent denial.
    let sql = format!(
        "SELECT permission_fingerprint, disposition, COALESCE(downgraded_mode, ''), \
                policy_revision, role_assignment_etag, COALESCE(incident_id, ''), \
                COALESCE(EXTRACT(EPOCH FROM expires_at)::bigint, 0) \
         FROM telemetry_permission_decision_ledger \
         WHERE LOWER(tenant_id) = LOWER({}) \
           AND LOWER(scope_arm_id) IN ({in_list}) \
           AND LOWER(target_backend) = LOWER({}) \
         ORDER BY CASE disposition WHEN 'deny_permanent' THEN 1 \
                                   WHEN 'deny_until_ttl' THEN 2 \
                                   WHEN 'deny_with_downgrade' THEN 3 \
                                   WHEN 'deny_once' THEN 4 \
                                   ELSE 9 END ASC, \
                  updated_at DESC \
         LIMIT 1",
        pg_quote_literal(&state.config.envelope.tenant_id),
        pg_quote_literal(backend),
    );
    let res = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("denial ledger query error: {e}"))?;
    let mut out = None;
    if let Some(row) = res.rows.first() {
        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
        if let Some(disp) = DenialDisposition::parse_disposition(g(1)) {
            let downgraded = g(2).trim();
            let inc = g(5).trim();
            let exp_raw: i64 = g(6).parse().unwrap_or(0);
            out = Some(PermissionDecisionRecord {
                permission_fingerprint: g(0).to_string(),
                disposition: disp,
                downgraded_mode: if downgraded.is_empty() {
                    None
                } else {
                    Some(downgraded.to_string())
                },
                policy_revision: g(3).to_string(),
                role_assignment_etag: g(4).to_string(),
                incident_id: if inc.is_empty() {
                    None
                } else {
                    Some(inc.to_string())
                },
                expires_at_epoch_secs: if exp_raw > 0 { Some(exp_raw) } else { None },
            });
        }
    }
    let _ = client.terminate().await;
    Ok(out)
}

pub(super) async fn record_and_return(
    state: &TelemetryGatewayState,
    caller_principal: &str,
    mut resp: TelemetryQueryResponse,
    target_scope: &str,
    lookback_minutes: u32,
) -> TelemetryQueryResponse {
    if let Some(dsn) = state.config.database_url.as_deref() {
        let mut persisted = false;
        if let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&cfg).await {
                let digest_hex = resp
                    .compiled_kql
                    .as_deref()
                    .map(sha256_hex_str)
                    .unwrap_or_else(|| String::from("none"));
                let safe_detail = resp
                    .detail
                    .as_deref()
                    .map(|d| redact_untrusted_log_payload(d).sanitized);
                let detail_json = json!({
                    "detail": safe_detail,
                    "cohorts_suppressed_k_anonymity": resp.cohorts_suppressed_k_anonymity,
                    "unredactable_routed_to_hil": resp.unredactable_routed_to_hil,
                    "recorded_at": format_utc_rfc3339_now(),
                })
                .to_string();
                let (row_count, redactions, duration_ms): (usize, usize, u64) =
                    (resp.row_count, resp.redactions_applied, resp.duration_ms);
                let sql = format!(
                    "INSERT INTO telemetry_query_receipt \
                     (receipt_id, principal_id, tenant_id, query_mode, backend, target_scope, \
                      privacy_level, outcome_code, query_digest, timespan, row_count, \
                      partial_error, truncated, redactions_applied, duration_ms, detail_json, recorded_at) \
                     VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, NOW())",
                    pg_quote_literal(&resp.receipt_id),
                    pg_quote_literal(caller_principal),
                    pg_quote_literal(&state.config.envelope.tenant_id),
                    pg_quote_literal(&resp.query_mode),
                    pg_quote_literal(&resp.backend),
                    pg_quote_literal(target_scope),
                    pg_quote_literal(&resp.privacy_level),
                    pg_quote_literal(&resp.outcome_code),
                    pg_quote_literal(&digest_hex),
                    pg_quote_literal(&format!("PT{}M", lookback_minutes)),
                    row_count,
                    if resp.partial_error { "TRUE" } else { "FALSE" },
                    if resp.truncated { "TRUE" } else { "FALSE" },
                    redactions,
                    duration_ms,
                    pg_quote_literal(&detail_json),
                );
                if client.simple_query(&sql).await.is_ok() {
                    persisted = true;
                }
                let _ = client.terminate().await;
            }
        }
        // Fail-closed: never return unaudited live telemetry rows if durable receipt persistence failed.
        if !persisted && !resp.rows.is_empty() {
            resp.rows.clear();
            resp.row_count = 0;
            resp.outcome_code = String::from("receipt_persistence_failed");
            resp.detail = Some(String::from(
                "Telemetry rows withheld because durable audit receipt persistence failed.",
            ));
        }
    }
    resp
}

#[must_use]
pub fn approved_columns_for_table(table_name: &str) -> Vec<String> {
    let pol = load_embedded_telemetry_privacy_policy();
    let key = table_name.trim().to_ascii_lowercase();
    if let Some(cols) = pol.l1_approved_table_columns.get(&key) {
        if !cols.is_empty() {
            return cols.clone();
        }
    }
    Vec::new()
}

pub(super) fn is_l1_pseudonymized_column(col_name: &str) -> bool {
    matches!(
        col_name.trim().to_ascii_lowercase().as_str(),
        "operationid" | "problemid" | "podname" | "target" | "caller"
    )
}

pub(super) fn sanitize_log_analytics_rows(
    payload: &Value,
    privacy: PrivacyAccessLevel,
    session_hmac_key: &[u8],
) -> (Vec<Value>, usize, bool, bool) {
    let mut rows_out = Vec::new();
    let mut total_redactions = 0usize;
    let mut unredactable = false;

    let Some(first_table) = payload
        .get("tables")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    else {
        return (rows_out, 0, false, false);
    };
    let col_names: Vec<String> = first_table
        .get("columns")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| c.get("name").and_then(Value::as_str).unwrap_or("col").to_string())
                .collect()
        })
        .unwrap_or_default();
    let Some(raw_rows) = first_table.get("rows").and_then(Value::as_array) else {
        return (rows_out, 0, false, false);
    };

    if privacy == PrivacyAccessLevel::L2AggregateOnly {
        let count_col_idx = col_names.iter().position(|c| c.eq_ignore_ascii_case("cohort_count"))
            .unwrap_or_else(|| col_names.len().saturating_sub(1));
        let mut buckets = Vec::new();
        for row in raw_rows {
            if let Some(arr) = row.as_array() {
                let raw_label = arr
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != count_col_idx)
                    .map(|(_, v)| v.to_string())
                    .collect::<Vec<_>>()
                    .join("|");
                let red_label = redact_untrusted_log_payload(&raw_label);
                total_redactions += red_label.redactions_applied;
                if red_label.unredactable_sensitive_detected {
                    unredactable = true;
                }
                let count = arr
                    .get(count_col_idx)
                    .and_then(Value::as_i64)
                    .map(|n| if n < 0 { 0 } else { n as u64 })
                    .unwrap_or(0);
                buckets.push((red_label.sanitized, count));
            }
        }
        let (kept, dropped) = suppress_small_cohorts(&buckets, 5);
        for (label, count) in kept {
            rows_out.push(json!({
                "cohort": label,
                "count": count
            }));
        }
        return (rows_out, total_redactions, dropped > 0, unredactable);
    }

    for row in raw_rows.iter().take(500) {
        let Some(arr) = row.as_array() else {
            continue;
        };
        let mut obj = serde_json::Map::new();
        for (idx, cell) in arr.iter().enumerate() {
            let key = col_names
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("col_{idx}"));
            match cell {
                Value::String(s) => {
                    let red = redact_untrusted_log_payload(s);
                    total_redactions += red.redactions_applied;
                    if red.unredactable_sensitive_detected {
                        unredactable = true;
                    }
                    let final_val = if privacy == PrivacyAccessLevel::L1PositiveProjection
                        && is_l1_pseudonymized_column(&key)
                        && !red.sanitized.is_empty()
                    {
                        pseudonymize_with_session_key(session_hmac_key, &red.sanitized)
                    } else {
                        red.sanitized
                    };
                    obj.insert(key, Value::String(final_val));
                }
                other => {
                    obj.insert(key, other.clone());
                }
            }
        }
        rows_out.push(Value::Object(obj));
    }

    (rows_out, total_redactions, false, unredactable)
}

#[must_use]
pub fn parse_metadata_tables(payload: &Value) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let Some(tables) = payload.get("tables").and_then(Value::as_array) else {
        return out;
    };
    for tbl in tables {
        let Some(name) = tbl.get("name").and_then(Value::as_str) else {
            continue;
        };
        let cols: Vec<String> = tbl
            .get("columns")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("name").and_then(Value::as_str).map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        out.push((name.to_string(), cols));
    }
    out
}

pub(super) async fn http_post_log_analytics(
    url: &str,
    bearer_token: &str,
    body_json: &str,
) -> Result<Value, (u16, String, Option<u64>)> {
    let client = shared_https_client();
    let req = Request::builder()
        .method(Method::POST)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .header("Prefer", "wait=10")
        .body(Full::new(Bytes::from(body_json.to_string())))
        .map_err(|e| (0u16, format!("request build failed: {e}"), None))?;

    let resp = tokio::time::timeout(
        Duration::from_secs(GATEWAY_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| (408u16, String::from("log analytics request timed out"), None))?
    .map_err(|e| (503u16, format!("log analytics transport error: {e}"), None))?;

    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let collected = Limited::new(resp.into_body(), GATEWAY_MAX_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|e| (502u16, format!("response body limit/read error: {e}"), retry_after))?;
    let bytes = collected.to_bytes();
    if !(200..300).contains(&status) {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
        let redacted = redact_untrusted_log_payload(&preview).sanitized;
        return Err((status, format!("HTTP {status}: {redacted}"), retry_after));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| (502u16, format!("invalid JSON from Log Analytics: {e}"), retry_after))
}

pub(super) async fn http_get_log_analytics(
    url: &str,
    bearer_token: &str,
) -> Result<Value, (u16, String, Option<u64>)> {
    let client = shared_https_client();
    let req = Request::builder()
        .method(Method::GET)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
        .header(header::ACCEPT, "application/json")
        .body(Full::new(Bytes::new()))
        .map_err(|e| (0u16, format!("request build failed: {e}"), None))?;

    let resp = tokio::time::timeout(
        Duration::from_secs(GATEWAY_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| (408u16, String::from("log analytics metadata request timed out"), None))?
    .map_err(|e| (503u16, format!("log analytics metadata transport error: {e}"), None))?;

    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let collected = Limited::new(resp.into_body(), GATEWAY_MAX_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|e| (502u16, format!("metadata body limit/read error: {e}"), retry_after))?;
    let bytes = collected.to_bytes();
    if !(200..300).contains(&status) {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
        let redacted = redact_untrusted_log_payload(&preview).sanitized;
        return Err((status, format!("HTTP {status}: {redacted}"), retry_after));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| (502u16, format!("invalid JSON from metadata API: {e}"), retry_after))
}

pub(super) fn compute_jwt_cache_ttl(token: &str, now_secs: i64) -> Duration {
    let Some(payload_b64) = token.split('.').nth(1) else {
        return TOKEN_CACHE_TTL;
    };
    let decoded = decode_base64url_no_pad(payload_b64);
    let Ok(val) = serde_json::from_slice::<Value>(&decoded) else {
        return TOKEN_CACHE_TTL;
    };
    let Some(exp) = val.get("exp").and_then(Value::as_i64) else {
        return TOKEN_CACHE_TTL;
    };
    let remaining = exp.saturating_sub(now_secs).saturating_sub(TOKEN_EXPIRY_SAFETY_MARGIN_SECS);
    if remaining <= 0 {
        Duration::ZERO
    } else {
        Duration::from_secs((remaining as u64).min(TOKEN_CACHE_TTL.as_secs()))
    }
}

pub(super) fn decode_base64url_no_pad(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

pub(super) fn sha256_hex_str(raw: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(raw.as_bytes())
}

pub(super) fn current_unix_secs() -> i64 {
    fdai_contracts::digest::now_unix_secs_i64()
}
