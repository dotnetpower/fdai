use fdai_http_runtime::axum::extract::State;
use fdai_http_runtime::axum::http::{header, HeaderMap, HeaderValue};
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::{Json, Router};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::time::Duration;

const FRESH_NOTICE: &str = "
    SELECT json_build_object('notice', CASE WHEN notice = 'none' AND trial_expires_at <= statement_timestamp()
            THEN 'evaluation-ended' ELSE notice END,
        'observed_at', to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
        'trial_expires_at', to_char(trial_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'))::text
    FROM licensing_entitlement_state
    WHERE singleton AND observed_at <= statement_timestamp()
      AND observed_at > statement_timestamp() - interval '5 minutes'";

async fn fresh_notice(database: &PgConnectionConfig) -> Result<Option<Value>, &'static str> {
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        PgWireClient::query_once(database, FRESH_NOTICE),
    )
    .await
    .map_err(|_| "Timed out reading the licensing projection.")?
    .map_err(|_| "Licensing projection storage is unavailable.")?;
    let Some(raw) = result
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(Option::as_deref)
    else {
        return Ok(None);
    };
    let document: Value =
        serde_json::from_str(raw).map_err(|_| "Licensing projection is invalid.")?;
    if !matches!(
        document.get("notice").and_then(Value::as_str),
        Some("none" | "evaluation-ended" | "not-activated")
    ) || document
        .get("observed_at")
        .and_then(Value::as_str)
        .is_none()
    {
        return Err("Licensing projection has an invalid notice or observation time.");
    }
    Ok(Some(document))
}

async fn get_notice(
    State(database): State<Option<PgConnectionConfig>>,
) -> (HeaderMap, Json<Value>) {
    let notice = match database.as_ref() {
        Some(database) => match fresh_notice(database).await {
            Ok(Some(notice)) => notice,
            Ok(None) => json!({"notice": "not-activated", "observed_at": null}),
            Err(error) => {
                eprintln!("operator licensing notice read failed: {error}");
                json!({"notice": "not-activated", "observed_at": null})
            }
        },
        None => json!({"notice": "not-activated", "observed_at": null}),
    };
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (headers, Json(notice))
}

pub(crate) fn routes() -> Router {
    let database =
        std::env::var("FDAI_STATE_STORE_DSN").or_else(|_| std::env::var("FDAI_DATABASE_URL"));
    let database = match database {
        Ok(dsn) => match PgConnectionConfig::from_dsn(&dsn) {
            Ok(database) => Some(database),
            Err(_) => {
                eprintln!("operator licensing notice: database configuration is invalid");
                None
            }
        },
        Err(_) => None,
    };
    Router::new()
        .route("/v1/licensing/notice", get(get_notice))
        .with_state(database)
}
