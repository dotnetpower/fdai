//! Pure-Rust Independent Effect Observation Gateway (`core-control-plane`, Constitution Principle 8).
//!
//! Closes the persistence and verification gap between post-action continuous verification
//! (`Heimdall` / `fdai_domain_core::change_verification`), PostgreSQL's `independent_effect_observation`
//! ledger (`0053_branches__core-control-plane__versions__20260913_core_effect_observation.sql`), and
//! `temporal_causal_worker`'s HOT ticket settlement consumer.
//!
//! - Strictly read/record-only (`execution_authority = false`, `self_reward = 0.0`).
//! - Fail-closed authentication (`x-fdai-operator-token` constant-time OR `OperatorAuthenticator`).
//! - Enforces 3-party identity separation (`observer != executor != source`) and hash-chain rules.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::change_verification::{
    evaluate_continuous_verification, ContinuousVerificationSample,
};
use fdai_http_runtime::axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::pg_adapter::effect_observation_pg::{
    build_fetch_recent_effect_observations_sql, record_independent_effect_observation,
    validate_independent_effect_observation, IndependentEffectObservationRecord,
    IndependentEffectOutcome,
};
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
    let auth = OperatorAuthenticator::from_env().map_err(|err| {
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

/// Parses and validates an incoming effect observation payload, optionally combining it with
/// Heimdall Continuous Verification (`evaluate_continuous_verification`) so failed/stale
/// canary telemetry can never be marked `verified`.
pub fn parse_and_validate_effect_observation_payload(
    payload: &Value,
) -> Result<(IndependentEffectObservationRecord, Option<Value>), &'static str> {
    let observation_id = payload
        .get("observation_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let observer_id = payload
        .get("observer_instance_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let executor_id = payload
        .get("executor_instance_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let source_id = payload
        .get("source_instance_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let sequence = payload
        .get("sequence")
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let sequence_i32 = i32::try_from(sequence).map_err(|_| "sequence out of i32 range")?;

    let mut cv_summary: Option<Value> = None;
    let outcome = if let Some(cv) = payload
        .get("continuous_verification")
        .and_then(Value::as_object)
    {
        let sample = ContinuousVerificationSample {
            stage_label: cv
                .get("stage_label")
                .and_then(Value::as_str)
                .unwrap_or("post_execution")
                .to_string(),
            traffic_pct: cv
                .get("traffic_pct")
                .and_then(Value::as_u64)
                .unwrap_or(100)
                .min(100) as u8,
            slo_delta_bps: cv
                .get("slo_delta_bps")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            max_slo_drop_bps: cv
                .get("max_slo_drop_bps")
                .and_then(Value::as_i64)
                .unwrap_or(100) as i32,
            error_rate_delta_bps: cv
                .get("error_rate_delta_bps")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            max_error_spike_bps: cv
                .get("max_error_spike_bps")
                .and_then(Value::as_i64)
                .unwrap_or(50) as i32,
            drift_detected: cv
                .get("drift_detected")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            telemetry_fresh: cv
                .get("telemetry_fresh")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        };
        let decision = evaluate_continuous_verification(&sample);
        cv_summary = Some(json!({
            "passed": decision.passed,
            "trigger_rollback": decision.trigger_rollback,
            "verdict": decision.verdict,
            "reasons": decision.reasons,
        }));
        if decision.passed {
            IndependentEffectOutcome::Verified
        } else if decision.trigger_rollback {
            IndependentEffectOutcome::Failed
        } else {
            IndependentEffectOutcome::Stale
        }
    } else {
        let raw_outcome = payload
            .get("outcome")
            .and_then(Value::as_str)
            .ok_or("outcome or continuous_verification is required")?;
        IndependentEffectOutcome::parse(raw_outcome).ok_or("unsupported outcome value")?
    };

    let receipt_obj = match payload.get("receipt") {
        Some(v) if v.is_object() => v.clone(),
        None => json!({
            "observation_id": observation_id,
            "outcome": outcome.slug(),
            "disposition": outcome.disposition(),
            "continuous_verification": cv_summary,
        }),
        _ => return Err("receipt must be a JSON object"),
    };
    let receipt_json = fdai_contracts::digest::canonical_json_string(&receipt_obj);

    let evidence_identity_digest = payload
        .get("evidence_identity_digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            fdai_contracts::digest::sha256_prefixed_hex(
                format!("fdai-effect-identity-v1|{observation_id}|{executor_id}|{source_id}")
                    .as_bytes(),
            )
        });
    let safeguard_bundle_digest = payload
        .get("safeguard_bundle_digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            fdai_contracts::digest::sha256_prefixed_hex(
                format!("fdai-safeguard-bundle-v1|{observation_id}|{executor_id}").as_bytes(),
            )
        });
    let receipt_digest = payload
        .get("receipt_digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            fdai_contracts::digest::sha256_prefixed_hex(
                format!(
                    "fdai-effect-receipt-v1|{evidence_identity_digest}|{sequence_i32}|{receipt_json}"
                )
                .as_bytes(),
            )
        });
    let prior_receipt_digest = payload
        .get("prior_receipt_digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let rec = IndependentEffectObservationRecord {
        evidence_identity_digest,
        sequence: sequence_i32,
        observation_id: observation_id.to_string(),
        receipt_digest,
        prior_receipt_digest,
        safeguard_bundle_digest,
        outcome,
        observer_instance_id: observer_id.to_string(),
        executor_instance_id: executor_id.to_string(),
        source_instance_id: source_id.to_string(),
        receipt_json,
    };
    validate_independent_effect_observation(&rec)?;
    Ok((rec, cv_summary))
}

async fn handle_record_effect_observation(
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    const WRITE_ROLES: &[OperatorRole] = &[
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = require_effect_auth(&headers, WRITE_ROLES).await {
        return resp;
    }
    let (rec, cv_summary) = match parse_and_validate_effect_observation_payload(&payload) {
        Ok(pair) => pair,
        Err(err) => {
            return fdai_http_runtime::json_no_store(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "status": "invalid_effect_observation",
                    "execution_authority": false,
                    "error": err
                }),
            );
        }
    };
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
    match record_independent_effect_observation(&cfg, &rec).await {
        Ok(()) => fdai_http_runtime::json_no_store(
            StatusCode::CREATED,
            json!({
                "status": "recorded",
                "execution_authority": false,
                "evidence_identity_digest": rec.evidence_identity_digest,
                "sequence": rec.sequence,
                "observation_id": rec.observation_id,
                "receipt_digest": rec.receipt_digest,
                "outcome": rec.outcome.slug(),
                "disposition": rec.outcome.disposition(),
                "effect_verified": rec.outcome.effect_verified(),
                "continuous_verification": cv_summary
            }),
        ),
        Err(err) => fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "record_failed",
                "execution_authority": false,
                "error": err
            }),
        ),
    }
}

async fn handle_recent_effect_observations(headers: HeaderMap) -> Response {
    const READ_ROLES: &[OperatorRole] = &[
        OperatorRole::Reader,
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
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
            "/internal/effect-observations",
            post(handle_record_effect_observation),
        )
        .route(
            "/internal/effect-observations/recent",
            get(handle_recent_effect_observations),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_verification_maps_fresh_pass_stale_hold_and_slo_breach_recovery() {
        let base = |fresh: bool, slo_delta: i32| {
            json!({
                "observation_id": "obs-aks-scale-01",
                "observer_instance_id": "heimdall-verifier-prod",
                "executor_instance_id": "thor-executor-prod",
                "source_instance_id": "azure-monitor-metrics",
                "continuous_verification": {
                    "stage_label": "canary-15m",
                    "traffic_pct": 25,
                    "slo_delta_bps": slo_delta,
                    "max_slo_drop_bps": 50,
                    "error_rate_delta_bps": 0,
                    "max_error_spike_bps": 25,
                    "drift_detected": false,
                    "telemetry_fresh": fresh
                }
            })
        };

        let (rec_ok, _) =
            parse_and_validate_effect_observation_payload(&base(true, 0)).expect("pass");
        assert_eq!(rec_ok.outcome, IndependentEffectOutcome::Verified);
        assert!(rec_ok.outcome.effect_verified());
        assert_eq!(rec_ok.outcome.disposition(), "effect_verified");

        let (rec_stale, _) =
            parse_and_validate_effect_observation_payload(&base(false, 0)).expect("stale");
        assert_eq!(rec_stale.outcome, IndependentEffectOutcome::Stale);
        assert!(!rec_stale.outcome.effect_verified());
        assert_eq!(rec_stale.outcome.disposition(), "unknown_hold");

        let (rec_fail, _) =
            parse_and_validate_effect_observation_payload(&base(true, -120)).expect("fail");
        assert_eq!(rec_fail.outcome, IndependentEffectOutcome::Failed);
        assert!(!rec_fail.outcome.effect_verified());
        assert_eq!(rec_fail.outcome.disposition(), "recovery_required");

        // Self-verification (observer == executor) MUST be rejected fail-closed
        let self_verify = json!({
            "observation_id": "obs-self-01",
            "observer_instance_id": "thor-executor-prod",
            "executor_instance_id": "thor-executor-prod",
            "source_instance_id": "azure-monitor-metrics",
            "outcome": "verified"
        });
        assert!(parse_and_validate_effect_observation_payload(&self_verify).is_err());
    }
}
