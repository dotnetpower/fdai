//! Live read-only Microsoft Graph + Azure Log Analytics multi-surface telemetry collectors with
//! explicit epistemic coverage receipts (`MultiSurfaceCollectReceipt`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::SecurityActivitySignal;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;

use super::entra_and_xdr::{
    extract_dataplane_pii_harvest_signals, parse_defender_xdr_and_edr_alerts,
    parse_entra_and_graph_agentic_logs,
};
use super::l7_and_deception::parse_l7_web_and_waf_logs;
use super::time_and_decode::{
    is_valid_log_analytics_workspace_id, validate_graph_base_url, validate_log_analytics_base_url,
};
use super::{
    AZURE_GRAPH_BASE_URL, AZURE_GRAPH_RESOURCE_SCOPE, AZURE_LOG_ANALYTICS_BASE_URL,
    AZURE_LOG_ANALYTICS_RESOURCE_SCOPE, DATAPLANE_PII_HARVEST_KQL,
    DEFENDER_XDR_AGENTIC_DETECTION_KQL, ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL,
    L7_WAF_AND_APP_HTTP_DETECTION_KQL, MAX_MULTI_SURFACE_SIGNALS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceObservationStatus {
    Observed,
    SkippedUnconfigured,
    TokenUnavailable,
    QueryFailed,
}

/// Epistemic coverage receipt separating genuinely clean surfaces (`Observed`, 0 signals)
/// from unconfigured or unreachable telemetry blind spots.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MultiSurfaceCollectReceipt {
    pub entra_graph_status: SurfaceObservationStatus,
    pub entra_la_status: SurfaceObservationStatus,
    pub l7_waf_status: SurfaceObservationStatus,
    pub defender_xdr_status: SurfaceObservationStatus,
    pub dataplane_pii_status: SurfaceObservationStatus,
    pub signals_collected: usize,
    pub blind_spots: Vec<String>,
    pub complete_coverage: bool,
}

impl MultiSurfaceCollectReceipt {
    fn finalize(mut self, signals_collected: usize) -> Self {
        self.signals_collected = signals_collected;
        self.blind_spots.clear();
        let surfaces = [
            ("entra_graph_api", self.entra_graph_status),
            ("entra_and_graph_log_analytics", self.entra_la_status),
            ("l7_waf_and_app_http", self.l7_waf_status),
            ("defender_xdr_edr_identity", self.defender_xdr_status),
            ("dataplane_pii_audit", self.dataplane_pii_status),
        ];
        for (name, st) in surfaces {
            if st != SurfaceObservationStatus::Observed {
                self.blind_spots.push(format!("{name}:{st:?}"));
            }
        }
        self.complete_coverage = self.blind_spots.is_empty();
        self
    }
}

/// Live read-only multi-surface telemetry collector returning both extracted signals and an
/// epistemic coverage receipt (`MultiSurfaceCollectReceipt`).
pub async fn collect_multi_surface_telemetry_live_with_receipt(
    adapter: &KeylessAzureAdapter,
    imds_override: Option<&str>,
    now_ms: i64,
    graph_base_override: Option<&str>,
    log_analytics_base_override: Option<&str>,
    workspace_id_override: Option<&str>,
    allow_loopback_test: bool,
) -> (Vec<SecurityActivitySignal>, MultiSurfaceCollectReceipt) {
    let mut signals = Vec::new();
    let mut receipt = MultiSurfaceCollectReceipt {
        entra_graph_status: SurfaceObservationStatus::SkippedUnconfigured,
        entra_la_status: SurfaceObservationStatus::SkippedUnconfigured,
        l7_waf_status: SurfaceObservationStatus::SkippedUnconfigured,
        defender_xdr_status: SurfaceObservationStatus::SkippedUnconfigured,
        dataplane_pii_status: SurfaceObservationStatus::SkippedUnconfigured,
        signals_collected: 0,
        blind_spots: Vec::new(),
        complete_coverage: false,
    };

    let entra_enabled = graph_base_override.is_some()
        || !std::env::var("FDAI_ENABLE_ENTRA_LIVE_COLLECT")
            .unwrap_or_default()
            .eq_ignore_ascii_case("false");
    let graph_base_raw = graph_base_override
        .map(String::from)
        .or_else(|| std::env::var("FDAI_GRAPH_BASE_URL").ok())
        .unwrap_or_else(|| String::from(AZURE_GRAPH_BASE_URL));
    if entra_enabled {
        if let Ok(graph_base) = validate_graph_base_url(&graph_base_raw, allow_loopback_test) {
            match adapter
                .acquire_bearer_token(AZURE_GRAPH_RESOURCE_SCOPE, imds_override)
                .await
            {
                Ok(graph_token) => {
                    let endpoints = [
                        format!("{graph_base}/v1.0/auditLogs/signIns?$top=200"),
                        format!("{graph_base}/v1.0/auditLogs/directoryAudits?$top=200"),
                        format!("{graph_base}/v1.0/identityProtection/riskDetections?$top=100"),
                    ];
                    let mut ok_calls = 0_usize;
                    for url in &endpoints {
                        if let Ok(val) =
                            crate::subscription_shield_collector::send_arm_json(
                                Method::GET,
                                url,
                                &graph_token,
                                None,
                            )
                            .await
                        {
                            ok_calls += 1;
                            signals.extend(parse_entra_and_graph_agentic_logs(&val, now_ms));
                        }
                    }
                    receipt.entra_graph_status = if ok_calls > 0 {
                        SurfaceObservationStatus::Observed
                    } else {
                        SurfaceObservationStatus::QueryFailed
                    };
                }
                Err(_) => {
                    receipt.entra_graph_status = SurfaceObservationStatus::TokenUnavailable;
                }
            }
        }
    }

    let ws_id = workspace_id_override
        .map(String::from)
        .or_else(|| std::env::var("FDAI_LOG_ANALYTICS_WORKSPACE_ID").ok())
        .unwrap_or_default();
    let la_base_raw = log_analytics_base_override
        .map(String::from)
        .or_else(|| std::env::var("FDAI_LOG_ANALYTICS_BASE_URL").ok())
        .unwrap_or_else(|| String::from(AZURE_LOG_ANALYTICS_BASE_URL));
    if is_valid_log_analytics_workspace_id(&ws_id) {
        if let Ok(la_base) = validate_log_analytics_base_url(&la_base_raw, allow_loopback_test) {
            match adapter
                .acquire_bearer_token(AZURE_LOG_ANALYTICS_RESOURCE_SCOPE, imds_override)
                .await
            {
                Ok(la_token) => {
                    let query_url = format!("{la_base}/v1/workspaces/{}/query", ws_id.trim());
                    let kql_jobs: [(&str, fn(&Value, i64) -> Vec<SecurityActivitySignal>, u8); 4] = [
                        (L7_WAF_AND_APP_HTTP_DETECTION_KQL, parse_l7_web_and_waf_logs, 0),
                        (ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL, parse_entra_and_graph_agentic_logs, 1),
                        (DEFENDER_XDR_AGENTIC_DETECTION_KQL, parse_defender_xdr_and_edr_alerts, 2),
                        (DATAPLANE_PII_HARVEST_KQL, extract_dataplane_pii_harvest_signals, 3),
                    ];
                    for (kql, parser, slot) in kql_jobs {
                        let body = json!({ "query": kql, "timespan": "PT30M" });
                        let st = match crate::subscription_shield_collector::send_arm_json(
                            Method::POST,
                            &query_url,
                            &la_token,
                            Some(body),
                        )
                        .await
                        {
                            Ok(val) => {
                                signals.extend(parser(&val, now_ms));
                                SurfaceObservationStatus::Observed
                            }
                            Err(_) => SurfaceObservationStatus::QueryFailed,
                        };
                        match slot {
                            0 => receipt.l7_waf_status = st,
                            1 => receipt.entra_la_status = st,
                            2 => receipt.defender_xdr_status = st,
                            _ => receipt.dataplane_pii_status = st,
                        }
                    }
                }
                Err(_) => {
                    receipt.l7_waf_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.entra_la_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.defender_xdr_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.dataplane_pii_status = SurfaceObservationStatus::TokenUnavailable;
                }
            }
        }
    }

    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    let final_receipt = receipt.finalize(signals.len());
    (signals, final_receipt)
}

/// Backward-compatible wrapper returning extracted live multi-surface signals.
pub async fn collect_multi_surface_telemetry_live(
    adapter: &KeylessAzureAdapter,
    imds_override: Option<&str>,
    now_ms: i64,
    graph_base_override: Option<&str>,
    log_analytics_base_override: Option<&str>,
    workspace_id_override: Option<&str>,
    allow_loopback_test: bool,
) -> Vec<SecurityActivitySignal> {
    collect_multi_surface_telemetry_live_with_receipt(
        adapter,
        imds_override,
        now_ms,
        graph_base_override,
        log_analytics_base_override,
        workspace_id_override,
        allow_loopback_test,
    )
    .await
    .0
}
