// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::stencil_guard::OperatorStencilGuard;
use fdai_http_runtime::axum::extract::State;
use fdai_http_runtime::axum::http::{header, HeaderMap, HeaderValue};
use fdai_http_runtime::axum::routing::get;
use fdai_http_runtime::axum::{Json, Router};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::sync::Arc;
use std::time::Duration;

const FRESH_NOTICE: &str = "
    SELECT json_build_object('notice', CASE WHEN notice = 'none' AND trial_expires_at <= statement_timestamp()
            THEN 'evaluation-ended' ELSE notice END,
        'observed_at', to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
        'trial_expires_at', to_char(trial_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'))::text
    FROM licensing_entitlement_state
    WHERE singleton AND observed_at <= statement_timestamp()
      AND observed_at > statement_timestamp() - interval '5 minutes'";

#[derive(Clone)]
struct LicensingNoticeState {
    database: Option<PgConnectionConfig>,
    stencil: Arc<OperatorStencilGuard>,
}

fn lite_free_notice(observed_at: String) -> Value {
    json!({
        "notice": "none",
        "observed_at": observed_at,
        "trial_expires_at": Value::Null,
        "entitlement_mode": "lite-free"
    })
}

fn resolve_notice(
    core_notice: Option<Value>,
    stencil: &OperatorStencilGuard,
    now_utc: impl FnOnce() -> String,
) -> Value {
    if let Some(notice) = core_notice {
        if notice.get("notice").and_then(Value::as_str) == Some("none") {
            return notice;
        }
        if stencil.is_watermark_free_lite() {
            return lite_free_notice(now_utc());
        }
        return notice;
    }
    if stencil.is_watermark_free_lite() {
        return lite_free_notice(now_utc());
    }
    json!({"notice": "not-activated", "observed_at": null})
}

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

async fn get_notice(State(state): State<LicensingNoticeState>) -> (HeaderMap, Json<Value>) {
    let core_notice = match state.database.as_ref() {
        Some(database) => match fresh_notice(database).await {
            Ok(notice) => notice,
            Err(error) => {
                eprintln!("operator licensing notice read failed: {error}");
                None
            }
        },
        None => None,
    };
    let notice = resolve_notice(
        core_notice,
        &state.stencil,
        fdai_http_runtime::format_utc_rfc3339_now,
    );
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (headers, Json(notice))
}

pub(crate) fn routes(stencil: Arc<OperatorStencilGuard>) -> Router {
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
        .with_state(LicensingNoticeState { database, stencil })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strictly_lite_stencil_resolves_watermark_free_notice_without_core_grant() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        let notice = resolve_notice(None, &lite, || String::from("2026-12-23T10:00:00Z"));
        assert_eq!(notice["notice"], "none");
        assert_eq!(notice["observed_at"], "2026-12-23T10:00:00Z");
        assert!(notice["trial_expires_at"].is_null());
        assert_eq!(notice["entitlement_mode"], "lite-free");

        // Even when Core has no active grant (not-activated), strictly-Lite stays watermark-free.
        let unactivated = json!({
            "notice": "not-activated",
            "observed_at": "2026-12-23T09:59:00Z",
            "trial_expires_at": null
        });
        let from_unactivated =
            resolve_notice(Some(unactivated), &lite, || String::from("2026-12-23T10:00:00Z"));
        assert_eq!(from_unactivated["notice"], "none");
        assert_eq!(from_unactivated["entitlement_mode"], "lite-free");
    }

    #[test]
    fn non_lite_and_fail_closed_stencils_never_emit_lite_free_notice() {
        for guard in [
            OperatorStencilGuard::unscoped(),
            OperatorStencilGuard::from_env_values(Some("full-enterprise"), None, None),
            OperatorStencilGuard::from_env_values(Some("standard-sre"), None, None),
            OperatorStencilGuard::from_env_values(Some("spoofed-edition"), None, None),
            OperatorStencilGuard::from_env_values(None, Some("custom-ops"), Some("dashboard,audit,settings-general,hil-queue")),
            OperatorStencilGuard::from_env_values(None, Some("custom-bad"), Some("not-a-panel")),
        ] {
            let notice = resolve_notice(None, &guard, || String::from("2026-12-23T10:00:00Z"));
            assert_eq!(notice["notice"], "not-activated", "guard={guard:?}");
            assert!(notice.get("entitlement_mode").is_none(), "guard={guard:?}");
        }
    }

    #[test]
    fn active_core_notice_is_preserved_verbatim() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        let core_none = json!({
            "notice": "none",
            "observed_at": "2026-12-23T09:59:30Z",
            "trial_expires_at": null
        });
        let resolved =
            resolve_notice(Some(core_none.clone()), &lite, || String::from("2026-12-23T10:00:00Z"));
        assert_eq!(resolved, core_none);
    }
}
