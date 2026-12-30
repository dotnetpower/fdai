// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shows the recent independent effect observations.
//!
//! Only Heimdall writes them, in the transaction that publishes the observation. No request can
//! add one, because a caller that writes its own evidence could verify its own change.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::get,
    Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::pg_adapter::effect_observation_pg::build_fetch_recent_effect_observations_sql;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::{AuthError, OperatorAuthenticator, OperatorRole};

const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

fn pg_config_from_env() -> Result<PgConnectionConfig, String> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .map_err(|_| String::from("FDAI_DATABASE_URL is not configured"))?;
    PgConnectionConfig::from_dsn(&dsn)
}

const READ_ROLES: &[OperatorRole] = &[
    OperatorRole::Reader,
    OperatorRole::Contributor,
    OperatorRole::Approver,
    OperatorRole::Owner,
];

pub(crate) async fn require_internal_control_operator(
    headers: &HeaderMap,
) -> Result<(), Response> {
    const WRITE_ROLES: &[OperatorRole] = &[
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    require_effect_auth(headers, WRITE_ROLES).await
}

pub(crate) async fn require_internal_reader(headers: &HeaderMap) -> Result<(), Response> {
    require_effect_auth(headers, READ_ROLES).await
}

pub(crate) async fn require_internal_control_owner(
    headers: &HeaderMap,
) -> Result<(), Response> {
    const OWNER_ROLES: &[OperatorRole] = &[OperatorRole::Owner];
    require_effect_auth(headers, OWNER_ROLES).await
}

async fn require_effect_auth(
    headers: &HeaderMap,
    required_roles: &[OperatorRole],
) -> Result<(), Response> {
    if let Ok(expected) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN") {
        let trimmed = expected.trim();
        if !trimmed.is_empty() {
            if let Some(provided) = headers
                .get(HEADER_OPERATOR_TOKEN)
                .and_then(|v| v.to_str().ok())
            {
                if constant_time_eq_str(provided, trimmed) {
                    return Ok(());
                }
                return Err(fdai_http_runtime::json_no_store(
                    StatusCode::FORBIDDEN,
                    json!({
                        "status": "denied",
                        "execution_authority": false,
                        "error": "invalid operator control token"
                    }),
                ));
            }
        }
    }
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
        fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "auth_unavailable",
                "execution_authority": false,
                "error": err
            }),
        )
    })?;
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    auth.require_any(auth_header, required_roles)
        .await
        .map(|_| ())
        .map_err(|err| {
            let status = match err {
                AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
                AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
            };
            fdai_http_runtime::json_no_store(
                status,
                json!({
                    "status": "denied",
                    "execution_authority": false,
                    "error": err.message()
                }),
            )
        })
}

async fn handle_recent_effect_observations(headers: HeaderMap) -> Response {
    if let Err(resp) = require_effect_auth(&headers, READ_ROLES).await {
        return resp;
    }
    let cfg = match pg_config_from_env() {
        Ok(c) => c,
        Err(err) => {
            return fdai_http_runtime::json_no_store(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "status": "store_unavailable",
                    "execution_authority": false,
                    "error": err
                }),
            );
        }
    };
    let sql = build_fetch_recent_effect_observations_sql(50);
    match PgWireClient::query_once(&cfg, &sql).await {
        Ok(qr) => {
            let items: Vec<Value> = qr
                .rows
                .iter()
                .map(|r| {
                    let s = |idx: usize| {
                        r.get(idx)
                            .and_then(|c| c.as_deref())
                            .unwrap_or("")
                            .to_string()
                    };
                    json!({
                        "evidence_identity_digest": s(0),
                        "sequence": s(1).parse::<i32>().unwrap_or(0),
                        "observation_id": s(2),
                        "receipt_digest": s(3),
                        "outcome": s(4),
                        "disposition": s(5),
                        "effect_verified": matches!(s(6).as_str(), "t" | "true"),
                        "observer_instance_id": s(7),
                        "executor_instance_id": s(8),
                        "source_instance_id": s(9),
                        "recorded_at": s(10)
                    })
                })
                .collect();
            fdai_http_runtime::json_no_store(
                StatusCode::OK,
                json!({
                    "status": "measured",
                    "execution_authority": false,
                    "count": items.len(),
                    "observations": items
                }),
            )
        }
        Err(err) => fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "store_unavailable",
                "execution_authority": false,
                "error": err
            }),
        ),
    }
}

pub fn build_effect_observation_routes() -> Router {
    Router::new()
        .route(
            "/internal/effect-observations/recent",
            get(handle_recent_effect_observations),
        )
}
