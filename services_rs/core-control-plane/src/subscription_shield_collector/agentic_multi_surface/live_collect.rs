//! Live read-only Microsoft Graph + Azure Log Analytics multi-surface telemetry collectors with
//! explicit epistemic coverage receipts (`MultiSurfaceCollectReceipt`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::SecurityActivitySignal;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;

use super::ddos_detector::{
    parse_azure_ddos_protection_logs, parse_l7_http_flood_aggregates,
    DDOS_PROTECTION_LOG_ANALYTICS_KQL, L7_HTTP_FLOOD_AGGREGATE_KQL,
};
use super::entra_and_xdr::{
    extract_dataplane_pii_harvest_signals, parse_ai_llm_and_mcp_logs,
    parse_defender_xdr_and_edr_alerts, parse_entra_and_graph_agentic_logs,
    parse_k8s_and_supply_chain_logs,
};

pub const K8S_AUDIT_AND_SUPPLY_CHAIN_KQL: &str = concat!(
    "union isfuzzy=true AKSAudit, AKSAuditAdmin, ContainerLogV2 ",
    "| where TimeGenerated > ago(30m) ",
    "| take 200"
);

pub const AI_LLM_AND_MCP_TELEMETRY_KQL: &str = concat!(
    "union isfuzzy=true AzureDiagnostics, AppTraces ",
    "| where TimeGenerated > ago(30m) ",
    "| where ResourceProvider =~ 'MICROSOFT.COGNITIVESERVICES' ",
    "   or Category in ('RequestResponse','Audit','AzureOpenAIRequestUsage') ",
    "   or Message has_any ('prompt_injection','mcp_tool','rag_vector','jailbreak','a2a_agent') ",
    "| project TimeGenerated, ",
    "   ResourceId=coalesce(column_ifexists('_ResourceId', ''), column_ifexists('ResourceId', ''), ''), ",
    "   Category=coalesce(column_ifexists('Category', ''), ''), ",
    "   OperationName=coalesce(column_ifexists('OperationName', ''), ''), ",
    "   CallerIPAddress=coalesce(column_ifexists('CallerIPAddress', ''), ''), ",
    "   authType=coalesce(column_ifexists('authType_s', ''), column_ifexists('AuthType', ''), ''), ",
    "   StatusCode=coalesce(tostring(column_ifexists('ResultSignature', '')), tostring(column_ifexists('StatusCode', '')), ''), ",
    "   promptTokens=tolong(coalesce(column_ifexists('promptTokens_d', 0), column_ifexists('PromptTokens', 0), 0)), ",
    "   completionTokens=tolong(coalesce(column_ifexists('completionTokens_d', 0), column_ifexists('CompletionTokens', 0), 0)), ",
    "   Message=coalesce(column_ifexists('Message', ''), column_ifexists('properties_s', ''), '') ",
    "| take 1000"
);
use super::l7_and_deception::parse_l7_web_and_waf_logs;
use super::time_and_decode::{
    is_safe_graph_next_link, is_valid_log_analytics_workspace_id, validate_graph_base_url,
    validate_log_analytics_base_url,
};
use super::{
    AZURE_GRAPH_BASE_URL, AZURE_GRAPH_RESOURCE_SCOPE, AZURE_LOG_ANALYTICS_BASE_URL,
    AZURE_LOG_ANALYTICS_RESOURCE_SCOPE, DATAPLANE_PII_HARVEST_KQL,
    DEFENDER_XDR_AGENTIC_DETECTION_KQL, ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL,
    ENTRA_SIGNIN_AGGREGATE_DETECTION_KQL, L7_WAF_AND_APP_HTTP_DETECTION_KQL,
    MAX_GRAPH_SIGNIN_PAGES, MAX_MULTI_SURFACE_SIGNALS,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceObservationStatus {
    Observed,
    #[default]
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
    #[serde(default)]
    pub ddos_status: SurfaceObservationStatus,
    pub defender_xdr_status: SurfaceObservationStatus,
    pub dataplane_pii_status: SurfaceObservationStatus,
    pub discovered_workspaces: Vec<String>,
    pub signals_collected: usize,
    pub blind_spots: Vec<String>,
    pub complete_coverage: bool,
}

/// Extracts up to 4 valid Log Analytics Workspace customerIds (GUIDs) directly from an Azure
/// Resource Graph `SUBSCRIPTION_DEFENSE_KQL` JSON payload (`microsoft.operationalinsights/workspaces`).
#[must_use]
pub fn extract_log_analytics_workspace_ids_from_arg(rg_json: &Value) -> Vec<String> {
    let rows = rg_json
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut out: Vec<String> = Vec::new();
    for row in rows {
        let rtype = row
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if rtype != "microsoft.operationalinsights/workspaces" {
            continue;
        }
        if let Some(cid) = row
            .pointer("/properties/customerId")
            .and_then(Value::as_str)
            .map(str::trim)
        {
            if is_valid_log_analytics_workspace_id(cid)
                && !out.iter().any(|existing| existing.eq_ignore_ascii_case(cid))
            {
                out.push(cid.to_string());
                if out.len() >= 32 {
                    break;
                }
            }
        }
    }
    out
}

impl MultiSurfaceCollectReceipt {
    fn finalize(mut self, signals_collected: usize) -> Self {
        self.signals_collected = signals_collected;
        self.blind_spots.clear();
        let surfaces = [
            ("entra_graph_api", self.entra_graph_status),
            ("entra_and_graph_log_analytics", self.entra_la_status),
            ("l7_waf_and_app_http", self.l7_waf_status),
            ("ddos_l3_l4_and_l7_flood", self.ddos_status),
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

/// Live read-only multi-surface telemetry collector supporting zero-config multi-workspace
/// Log Analytics discovery (from ARG `microsoft.operationalinsights/workspaces`) plus Graph.
pub async fn collect_multi_surface_telemetry_live_for_workspaces(
    adapter: &KeylessAzureAdapter,
    imds_override: Option<&str>,
    now_ms: i64,
    graph_base_override: Option<&str>,
    log_analytics_base_override: Option<&str>,
    workspace_ids: &[String],
    allow_loopback_test: bool,
) -> (Vec<SecurityActivitySignal>, MultiSurfaceCollectReceipt) {
    let mut signals = Vec::new();
    let mut resolved_workspaces: Vec<String> = workspace_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| is_valid_log_analytics_workspace_id(s))
        .take(4)
        .collect();
    if resolved_workspaces.is_empty() {
        if let Ok(env_ws) = std::env::var("FDAI_LOG_ANALYTICS_WORKSPACE_ID") {
            if is_valid_log_analytics_workspace_id(&env_ws) {
                resolved_workspaces.push(env_ws.trim().to_string());
            }
        }
    }

    let mut receipt = MultiSurfaceCollectReceipt {
        entra_graph_status: SurfaceObservationStatus::SkippedUnconfigured,
        entra_la_status: SurfaceObservationStatus::SkippedUnconfigured,
        l7_waf_status: SurfaceObservationStatus::SkippedUnconfigured,
        ddos_status: SurfaceObservationStatus::SkippedUnconfigured,
        defender_xdr_status: SurfaceObservationStatus::SkippedUnconfigured,
        dataplane_pii_status: SurfaceObservationStatus::SkippedUnconfigured,
        discovered_workspaces: resolved_workspaces.clone(),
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
                    let mut ok_calls = 0_usize;
                    // Bounded @odata.nextLink pagination for /v1.0/auditLogs/signIns so cross-page
                    // IP-fanout Password Spray, Impossible Travel, MFA Fatigue, and Breakout are correlated.
                    let mut next_signin_url: Option<String> =
                        Some(format!("{graph_base}/v1.0/auditLogs/signIns?$top=200"));
                    let mut visited_urls: std::collections::BTreeSet<String> =
                        std::collections::BTreeSet::new();
                    let mut merged_signin_rows: Vec<Value> = Vec::new();
                    for _ in 0..MAX_GRAPH_SIGNIN_PAGES {
                        let Some(url) = next_signin_url.take() else {
                            break;
                        };
                        if !visited_urls.insert(url.clone()) {
                            break;
                        }
                        if let Ok(val) = crate::subscription_shield_collector::send_arm_json(
                            Method::GET,
                            &url,
                            &graph_token,
                            None,
                        )
                        .await
                        {
                            ok_calls += 1;
                            if let Some(arr) = val.get("value").and_then(Value::as_array) {
                                merged_signin_rows.extend(arr.iter().cloned());
                            }
                            if let Some(next_raw) =
                                val.get("@odata.nextLink").and_then(Value::as_str).map(str::trim)
                            {
                                if is_safe_graph_next_link(&graph_base, next_raw)
                                    && !visited_urls.contains(next_raw)
                                {
                                    next_signin_url = Some(next_raw.to_string());
                                }
                            }
                        } else {
                            break;
                        }
                    }
                    if !merged_signin_rows.is_empty() {
                        signals.extend(parse_entra_and_graph_agentic_logs(
                            &json!({ "value": merged_signin_rows }),
                            now_ms,
                        ));
                    }

                    // Paginate Graph directoryAudits via safe @odata.nextLink (bounded by MAX_GRAPH_SIGNIN_PAGES)
                    let mut next_audit_url: Option<String> =
                        Some(format!("{graph_base}/v1.0/auditLogs/directoryAudits?$top=200"));
                    let mut visited_audit_urls: std::collections::BTreeSet<String> =
                        std::collections::BTreeSet::new();
                    let mut merged_audit_rows: Vec<Value> = Vec::new();
                    for _ in 0..MAX_GRAPH_SIGNIN_PAGES {
                        let Some(url) = next_audit_url.take() else {
                            break;
                        };
                        if !visited_audit_urls.insert(url.clone()) {
                            break;
                        }
                        if let Ok(val) = crate::subscription_shield_collector::send_arm_json(
                            Method::GET,
                            &url,
                            &graph_token,
                            None,
                        )
                        .await
                        {
                            ok_calls += 1;
                            if let Some(arr) = val.get("value").and_then(Value::as_array) {
                                merged_audit_rows.extend(arr.iter().cloned());
                            }
                            if let Some(next_raw) =
                                val.get("@odata.nextLink").and_then(Value::as_str).map(str::trim)
                            {
                                if is_safe_graph_next_link(&graph_base, next_raw)
                                    && !visited_audit_urls.contains(next_raw)
                                {
                                    next_audit_url = Some(next_raw.to_string());
                                }
                            }
                        } else {
                            break;
                        }
                    }
                    if !merged_audit_rows.is_empty() {
                        signals.extend(parse_entra_and_graph_agentic_logs(
                            &json!({ "value": merged_audit_rows }),
                            now_ms,
                        ));
                    }

                    let risk_url =
                        format!("{graph_base}/v1.0/identityProtection/riskDetections?$top=100");
                    if let Ok(val) = crate::subscription_shield_collector::send_arm_json(
                        Method::GET,
                        &risk_url,
                        &graph_token,
                        None,
                    )
                    .await
                    {
                        ok_calls += 1;
                        signals.extend(parse_entra_and_graph_agentic_logs(&val, now_ms));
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

    let la_base_raw = log_analytics_base_override
        .map(String::from)
        .or_else(|| std::env::var("FDAI_LOG_ANALYTICS_BASE_URL").ok())
        .unwrap_or_else(|| String::from(AZURE_LOG_ANALYTICS_BASE_URL));
    if !resolved_workspaces.is_empty() {
        if let Ok(la_base) = validate_log_analytics_base_url(&la_base_raw, allow_loopback_test) {
            match adapter
                .acquire_bearer_token(AZURE_LOG_ANALYTICS_RESOURCE_SCOPE, imds_override)
                .await
            {
                Ok(la_token) => {
                    let kql_jobs: [(&str, fn(&Value, i64) -> Vec<SecurityActivitySignal>, u8); 9] = [
                        (L7_WAF_AND_APP_HTTP_DETECTION_KQL, parse_l7_web_and_waf_logs, 0),
                        (ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL, parse_entra_and_graph_agentic_logs, 1),
                        (ENTRA_SIGNIN_AGGREGATE_DETECTION_KQL, parse_entra_and_graph_agentic_logs, 1),
                        (DEFENDER_XDR_AGENTIC_DETECTION_KQL, parse_defender_xdr_and_edr_alerts, 2),
                        (DATAPLANE_PII_HARVEST_KQL, extract_dataplane_pii_harvest_signals, 3),
                        (DDOS_PROTECTION_LOG_ANALYTICS_KQL, parse_azure_ddos_protection_logs, 4),
                        (L7_HTTP_FLOOD_AGGREGATE_KQL, parse_l7_http_flood_aggregates, 4),
                        (K8S_AUDIT_AND_SUPPLY_CHAIN_KQL, parse_k8s_and_supply_chain_logs, 2),
                        (AI_LLM_AND_MCP_TELEMETRY_KQL, parse_ai_llm_and_mcp_logs, 0),
                    ];
                    for ws_id in &resolved_workspaces {
                        let query_url = format!("{la_base}/v1/workspaces/{ws_id}/query");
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
                            let target_slot = match slot {
                                0 => &mut receipt.l7_waf_status,
                                1 => &mut receipt.entra_la_status,
                                2 => &mut receipt.defender_xdr_status,
                                3 => &mut receipt.dataplane_pii_status,
                                _ => &mut receipt.ddos_status,
                            };
                            if *target_slot != SurfaceObservationStatus::Observed {
                                *target_slot = st;
                            }
                        }
                    }
                }
                Err(_) => {
                    receipt.l7_waf_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.entra_la_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.defender_xdr_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.dataplane_pii_status = SurfaceObservationStatus::TokenUnavailable;
                    receipt.ddos_status = SurfaceObservationStatus::TokenUnavailable;
                }
            }
        }
    }

    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    let final_receipt = receipt.finalize(signals.len());
    (signals, final_receipt)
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
    let explicit_ws: Vec<String> = match workspace_id_override {
        Some(ws) => {
            if is_valid_log_analytics_workspace_id(ws) {
                vec![ws.trim().to_string()]
            } else {
                let mut empty_receipt = MultiSurfaceCollectReceipt {
                    entra_graph_status: SurfaceObservationStatus::SkippedUnconfigured,
                    entra_la_status: SurfaceObservationStatus::SkippedUnconfigured,
                    l7_waf_status: SurfaceObservationStatus::SkippedUnconfigured,
                    ddos_status: SurfaceObservationStatus::SkippedUnconfigured,
                    defender_xdr_status: SurfaceObservationStatus::SkippedUnconfigured,
                    dataplane_pii_status: SurfaceObservationStatus::SkippedUnconfigured,
                    discovered_workspaces: Vec::new(),
                    signals_collected: 0,
                    blind_spots: Vec::new(),
                    complete_coverage: false,
                };
                let (mut g_sigs, g_rec) = collect_multi_surface_telemetry_live_for_workspaces(
                    adapter,
                    imds_override,
                    now_ms,
                    graph_base_override,
                    Some("https://invalid.override.blocked"),
                    &[],
                    allow_loopback_test,
                )
                .await;
                empty_receipt.entra_graph_status = g_rec.entra_graph_status;
                g_sigs.truncate(MAX_MULTI_SURFACE_SIGNALS);
                let fin = empty_receipt.finalize(g_sigs.len());
                return (g_sigs, fin);
            }
        }
        None => Vec::new(),
    };
    collect_multi_surface_telemetry_live_for_workspaces(
        adapter,
        imds_override,
        now_ms,
        graph_base_override,
        log_analytics_base_override,
        &explicit_ws,
        allow_loopback_test,
    )
    .await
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
