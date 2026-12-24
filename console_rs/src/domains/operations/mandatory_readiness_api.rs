//! Mandatory 35-control readiness BFF (`/api/v1/operations/mandatory-monitoring-readiness`).
//!
//! The live report is owned by `core-control-plane` (`/api/v1/mandatory-monitoring/readiness`);
//! `operator-service` does not serve it. When Core is unconfigured, unreachable, or refuses the
//! call, the response is the offline catalog with `live_observer_connected = false`, never a
//! fabricated healthy state.

use super::*;
use crate::upstream::UpstreamClient;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring_readiness, MandatoryMonitoringPolicy,
    MandatoryMonitoringRuntimeContext,
};

const CORE_READINESS_PATH: &str = "/api/v1/mandatory-monitoring/readiness";

static CORE_CLIENT: OnceLock<Option<UpstreamClient>> = OnceLock::new();

fn core_client(operator_url: &str) -> Option<&'static UpstreamClient> {
    CORE_CLIENT
        .get_or_init(|| {
            crate::domains::agents::resolve_core_base_url(operator_url).map(UpstreamClient::new)
        })
        .as_ref()
}

/// Reads the live readiness report from Core. Service tokens are sent only when configured;
/// a loopback Core in `local-azure-cli` mode is authenticated by `UpstreamClient` itself.
pub(super) async fn fetch_core_readiness(
    core: &UpstreamClient,
    auth: Option<&str>,
    internal_token: Option<&str>,
    operator_token: Option<&str>,
) -> Option<Value> {
    let outcome = core
        .get_json_with_headers(
            CORE_READINESS_PATH,
            auth,
            &[
                ("x-fdai-internal-token", internal_token.unwrap_or_default().trim()),
                ("x-fdai-operator-token", operator_token.unwrap_or_default().trim()),
            ],
        )
        .await;
    if outcome.status != 200 {
        return None;
    }
    outcome
        .payload
        .filter(|v| v.get("total_controls_registered").is_some())
}

fn offline_catalog_readiness() -> Value {
    let report = evaluate_mandatory_monitoring_readiness(
        &MandatoryMonitoringPolicy::default(),
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: false,
            live_observer_connected: false,
            policy_source: String::from("offline_console_catalog"),
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    serde_json::to_value(report).unwrap_or_else(|_| {
        json!({
            "overall_status": "offline_catalog_only",
            "false_healthy_blocked": true,
            "live_observer_connected": false,
            "total_controls_registered": 35
        })
    })
}

pub(super) async fn api_operations_mandatory_monitoring_readiness(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Some(core) = core_client(&state.operator_url) {
        let internal = std::env::var("FDAI_INTERNAL_SERVICE_TOKEN").ok();
        let operator = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN").ok();
        if let Some(live) = fetch_core_readiness(
            core,
            auth_header_str(&headers),
            internal.as_deref(),
            operator.as_deref(),
        )
        .await
        {
            return json_no_store_response(StatusCode::OK, live);
        }
    }
    json_no_store_response(StatusCode::OK, offline_catalog_readiness())
}
