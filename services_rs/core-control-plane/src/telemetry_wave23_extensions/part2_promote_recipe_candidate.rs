//! SRP submodule `part2_promote_recipe_candidate` split from `telemetry_wave23_extensions`.

#[allow(unused_imports)]
use super::*;


pub(super) async fn handle_promote_recipe_candidate(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<RecipePromoteRequest>,
) -> impl IntoResponse {
    let (approver, verified_role) = match authenticate_roles_with_role(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(pair) => pair,
        Err(err) => return err.into_response(),
    };

    if !req.promotion_event_id.trim().starts_with("evt-") {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "promotion_requires_canonical_event_bus_id" })),
        )
            .into_response();
    }

    let cfg = state.gateway.config();
    let Some(dsn) = cfg.database_url.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_db_unavailable" })),
        )
            .into_response();
    };

    let sel = format!(
        "SELECT workspace_id, table_name, autonomy_mode, requires_hil_approval, privacy_level, \
                COALESCE(approved_columns_json::text, '[]'), backtest_samples, proposed_by \
         FROM telemetry_recipe_candidate \
         WHERE candidate_id = {} AND LOWER(tenant_id) = LOWER({}) LIMIT 1",
        pg_quote_literal(req.candidate_id.trim()),
        pg_quote_literal(&cfg.envelope.tenant_id),
    );
    let Ok(res) = client.simple_query(&sel).await else {
        let _ = client.terminate().await;
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_query_failed" })),
        )
            .into_response();
    };
    let Some(row) = res.rows.first() else {
        let _ = client.terminate().await;
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "recipe_candidate_not_found" })),
        )
            .into_response();
    };
    let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
    let proposed_by = g(7);
    let single_op = std::env::var("FDAI_SINGLE_OPERATOR_PROFILE")
        .ok()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if !single_op && proposed_by.eq_ignore_ascii_case(&approver) {
        let _ = client.terminate().await;
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "promotion_independent_approver_required_no_self_promotion" })),
        )
            .into_response();
    }

    let draft = TelemetryRecipeCandidateDraft {
        candidate_id: req.candidate_id.clone(),
        workspace_id: g(0).to_string(),
        table_name: g(1).to_string(),
        autonomy_mode: g(2).to_string(),
        requires_hil_approval: g(3) == "t" || g(3) == "true",
        privacy_level: PrivacyAccessLevel::parse_level(g(4)),
        approved_columns: serde_json::from_str(g(5)).unwrap_or_default(),
        backtest_samples: g(6).parse::<u32>().unwrap_or(0),
    };

    if let Err(reason) = validate_recipe_promotion_transition(
        &draft,
        verified_role,
        &req.promotion_event_id,
    ) {
        let _ = client.terminate().await;
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": reason, "execution_authority": false })),
        )
            .into_response();
    }

    let upd = format!(
        "UPDATE telemetry_recipe_candidate \
         SET autonomy_mode = 'promoted', approved_by = {}, promotion_event_id = {}, updated_at = NOW() \
         WHERE candidate_id = {} AND LOWER(tenant_id) = LOWER({})",
        pg_quote_literal(&approver),
        pg_quote_literal(req.promotion_event_id.trim()),
        pg_quote_literal(req.candidate_id.trim()),
        pg_quote_literal(&cfg.envelope.tenant_id),
    );
    let ok = client.simple_query(&upd).await.is_ok();
    let _ = client.terminate().await;
    if !ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_update_failed" })),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "promoted",
            "candidate_id": req.candidate_id,
            "approved_by": approver,
            "promotion_event_id": req.promotion_event_id,
            "execution_authority": false
        })),
    )
        .into_response()
}

pub(super) fn parse_oss_backend_kind(raw: &str) -> Option<TelemetryBackendKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "prometheus" => Some(TelemetryBackendKind::Prometheus),
        "grafana_loki" => Some(TelemetryBackendKind::GrafanaLoki),
        "managed_grafana_proxy" => Some(TelemetryBackendKind::ManagedGrafanaProxy),
        "tempo" => Some(TelemetryBackendKind::Tempo),
        _ => None,
    }
}

pub(super) async fn http_json_call(
    method: Method,
    url: &str,
    bearer_token: &str,
    body_json: Option<String>,
) -> Result<Value, (u16, String)> {
    let client = shared_https_client();
    let has_body = body_json.is_some();
    let body = body_json
        .map(|s| Full::new(Bytes::from(s)))
        .unwrap_or_else(|| Full::new(Bytes::new()));
    let mut builder = Request::builder()
        .method(method)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
        .header(header::ACCEPT, "application/json");
    if has_body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let req = builder
        .body(body)
        .map_err(|e| (0u16, format!("request build failed: {e}")))?;

    let resp = tokio::time::timeout(
        Duration::from_secs(WAVE23_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| (408u16, String::from("request timed out")))?
    .map_err(|e| (503u16, format!("transport error: {e}")))?;

    let status = resp.status().as_u16();
    let bytes = Limited::new(resp.into_body(), WAVE23_MAX_BODY_BYTES)
        .collect()
        .await
        .map_err(|e| (502u16, format!("body limit/read error: {e}")))?
        .to_bytes();
    if !(200..300).contains(&status) {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
        let safe = redact_untrusted_log_payload(&preview).sanitized;
        return Err((status, format!("HTTP {status}: {safe}")));
    }
    serde_json::from_slice(&bytes).map_err(|e| (502u16, format!("invalid JSON: {e}")))
}

pub(super) fn sha256_hex_str(raw: &str) -> String {
    let d = digest(&SHA256, raw.as_bytes());
    let mut s = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub(super) fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
