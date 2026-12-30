// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live read-only Microsoft Graph + Azure Log Analytics multi-surface telemetry collectors with
//! explicit epistemic coverage receipts (`MultiSurfaceCollectReceipt`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::SecurityActivitySignal;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;

use crate::subscription_shield_collector::read_windows::{cut_at, plan, read_window, Plan, ReadPositions, WasCut, MINUTE_MS};
use futures_util::StreamExt as _;
use super::identity_watch::{with_watch, IdentityWatch, LookBack, FIRST_LOOK_BACK_HOURS, WIDE_HOURS};
use super::ddos_detector::{
    parse_azure_ddos_protection_logs, parse_l7_http_flood_aggregates,
    DDOS_PROTECTION_LOG_ANALYTICS_KQL, L7_HTTP_FLOOD_AGGREGATE_KQL,
};
use super::entra_and_xdr::{
    extract_ai_agent_telemetry_deltas, extract_dataplane_pii_harvest_signals,
    merge_and_prune_ai_agent_telemetry_deltas, parse_ai_agent_discovery_telemetry_logs,
    parse_ai_llm_and_mcp_logs, parse_defender_xdr_and_edr_alerts,
    parse_entra_and_graph_agentic_logs, parse_k8s_and_supply_chain_logs,
};

pub const K8S_AUDIT_AND_SUPPLY_CHAIN_KQL: &str = concat!(
    "union isfuzzy=true ",
    "(union isfuzzy=true AKSAudit, AKSAuditAdmin | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ ",
    "| extend Resource=tostring(ObjectRef.resource), Part=tostring(ObjectRef.subresource) ",
    "| where Verb !in~ ('get', 'list', 'watch') or Part in~ ('exec', 'attach', 'portforward', 'proxy') or Resource =~ 'secrets' ",
    "| where Resource !in~ ('leases', 'events', 'endpoints', 'endpointslices', 'tokenreviews', 'subjectaccessreviews', 'selfsubjectaccessreviews') and Part !in~ ('status', 'token') ",
    "| summarize arg_max(TimeGenerated, *) by AuditId ",
    "| project TimeGenerated, actor=tostring(User.username), resource=strcat(ObjectRef.namespace, '/', Resource, '/', ObjectRef.name), Verb, Part, RequestUri, UserAgent, _ResourceId, Text=substring(tostring(RequestObject), 0, 6000)), ",
    "(ContainerLogV2 | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ ",
    "| project TimeGenerated, pod=PodName, namespace=PodNamespace, _ResourceId, Text=substring(tostring(LogMessage), 0, 6000)) ",
    "| where Text matches regex '__WORDS__' or RequestUri matches regex '__WORDS__' ",
    "| order by TimeGenerated desc | take 3000"
);

/// Zero-Content L1 Positive Projection KQL for discovering workload AI agent loops across
/// App Service, Function App, Container Apps, and AKS using only approved `AppDependencies`
/// columns (never selects `Data`, query strings, or request/response bodies).
pub const AI_AGENT_APP_DEPENDENCIES_LOOP_KQL: &str = concat!(
    "AppDependencies ",
    "| where TimeGenerated > ago(24h) ",
    "| project TimeGenerated, AppRoleName, DependencyType, Target, ResultCode, Success, DurationMs, OperationId, _ResourceId ",
    "| summarize call_count=count(), distinct_targets=dcount(Target), targets=make_set(Target, 16), ",
    "   throttle_errors=countif(ResultCode in ('429','503')), p95_duration_ms=percentile(DurationMs, 95) ",
    "   by AppRoleName, OperationId, _ResourceId ",
    "| where call_count >= 2 ",
    "| order by call_count desc | take 500"
);

/// Zero-Content L1 Positive Projection KQL for Managed Identity cognitive / AI Foundry token activity.
pub const AI_AGENT_MI_COGNITIVE_SIGNIN_KQL: &str = concat!(
    "AADManagedIdentitySignInLogs ",
    "| where TimeGenerated > ago(24h) ",
    "| where ResourceDisplayName has_any ('Cognitive Services','Azure AI','Machine Learning','OpenAI') ",
    "| project TimeGenerated, ServicePrincipalId, ResourceDisplayName, ResultType, AppId ",
    "| summarize token_requests=count(), TimeGenerated=max(TimeGenerated) by ServicePrincipalId, ResourceDisplayName ",
    "| order by token_requests desc | take 500"
);

/// Zero-Content L1 Positive Projection KQL for aggregate VNet flows toward self-hosted GPU
/// open-weight LLM serving ports (vLLM, Ollama, SGLang, TGI, LiteLLM, llama.cpp, Triton).
pub const AI_AGENT_GPU_VNET_FLOW_AGGREGATE_KQL: &str = concat!(
    "NTANetAnalytics ",
    "| where TimeGenerated > ago(24h) ",
    "| where FlowDirection startswith 'O' ",
    "| where DestPort in (8000, 8001, 11434, 30000, 8080, 4000, 1234, 9000, 8081) ",
    "| project TimeGenerated, DestIp, DestSubnet, DestPort, L7Protocol, AllowedOutFlows, BytesSrcToDest, BytesDestToSrc, SubType, FlowDirection, SrcSubnet, SrcVm, TargetResourceId ",
    "| summarize TimeGenerated=max(TimeGenerated), total_flows=sum(AllowedOutFlows), bytes_out=sum(BytesSrcToDest), bytes_in=sum(BytesDestToSrc) ",
    "   by VM_s=SrcVm, Subnet_s=SrcSubnet, DestIP=DestIp, DestSubnet_s=DestSubnet, DestPort, L7Protocol ",
    "| where total_flows > 0 ",
    "| order by total_flows desc | take 500"
);

/// Zero-Content L1 Positive Projection KQL for Azure OpenAI / Cognitive Services token counters
/// and auth posture (`promptTokens_d`, `completionTokens_d`, `authType_s`) using strictly approved
/// non-PII `AzureDiagnostics` columns (never selects `CallerIPAddress`, `Message`, or `Data`).
pub const AI_AGENT_DIAGNOSTICS_TOKEN_SERIES_KQL: &str = concat!(
    "AzureDiagnostics ",
    "| where TimeGenerated > ago(24h) ",
    "| where ResourceProvider =~ 'MICROSOFT.COGNITIVESERVICES' or Category in ('RequestResponse', 'AzureOpenAIRequestUsage') ",
    "| extend promptTokens_d=tolong(todouble(tostring(column_ifexists('promptTokens_d', '')))), completionTokens_d=tolong(todouble(tostring(column_ifexists('completionTokens_d', '')))), authType_s=tostring(column_ifexists('authType_s', '')) ",
    "| project TimeGenerated, ResourceProvider, Category, OperationName, ResultType, ResultSignature, DurationMs, _ResourceId, promptTokens_d, completionTokens_d, authType_s ",
    "| order by TimeGenerated desc ",
    "| take 500"
);

pub const AI_LLM_AND_MCP_TELEMETRY_KQL: &str = concat!(
    "union isfuzzy=true AzureDiagnostics, AppTraces ",
    "| where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ ",
    "| where ResourceProvider =~ 'MICROSOFT.COGNITIVESERVICES' ",
    "   or Category in ('RequestResponse','AzureOpenAIRequestUsage') ",
    "   or Message has_any ('prompt_injection','mcp_tool','rag_vector','jailbreak','a2a_agent') ",
    "| project TimeGenerated, ResourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', ''))), Category=tostring(column_ifexists('Category', '')), OperationName=tostring(column_ifexists('OperationName', '')), CallerIPAddress=tostring(column_ifexists('CallerIPAddress', '')), ",
    "   authType=case(isnotempty(tostring(column_ifexists('authType_s', ''))), tostring(column_ifexists('authType_s', '')), tostring(column_ifexists('AuthType', ''))), StatusCode=case(isnotempty(tostring(column_ifexists('ResultSignature', ''))), tostring(column_ifexists('ResultSignature', '')), tostring(column_ifexists('StatusCode', ''))), ",
    "   promptTokens=tolong(todouble(case(isnotempty(tostring(column_ifexists('promptTokens_d', ''))), tostring(column_ifexists('promptTokens_d', '')), tostring(column_ifexists('PromptTokens', ''))))), completionTokens=tolong(todouble(case(isnotempty(tostring(column_ifexists('completionTokens_d', ''))), tostring(column_ifexists('completionTokens_d', '')), tostring(column_ifexists('CompletionTokens', ''))))), ",
    "   Message=case(isnotempty(tostring(column_ifexists('Message', ''))), tostring(column_ifexists('Message', '')), tostring(column_ifexists('properties_s', ''))) ",
    "| order by TimeGenerated desc | take 3000"
);
/// Workspaces of one subscription that are read in one round. The rest is reported as not observed.
const MAX_WORKSPACES: usize = 32;

/// How one query of a workspace is read.
#[derive(Clone, Copy)]
enum Reading {
    /// Windows of this many minutes, from where the last read ended.
    Windows { source: &'static str, minutes: i64, was_cut: WasCut },
    /// The state of the last day, counted anew every time.
    LastDay,
}

/// Log Analytics runs five queries of one identity at a time; one place stays free for the other readers.
const QUERIES_AT_ONCE: usize = 4;

/// What one query of one workspace gave in this round.
#[derive(Default)]
struct JobRead {
    /// One answer for each window. Each is judged by itself, because the rules count inside one window.
    answers: Vec<Result<Value, String>>,
    complete_through: Option<i64>,
    gave_up: bool,
    truncated: bool,
}

async fn read_job(query_url: &str, token: &str, kql: &str, planned: Option<(Plan, WasCut)>) -> JobRead {
    let mut job = JobRead::default();
    let Some((plan, was_cut)) = planned else {
        let body = json!({ "query": kql, "timespan": "PT24H" });
        job.answers.push(crate::subscription_shield_collector::send_arm_json(Method::POST, query_url, token, Some(body)).await);
        return job;
    };
    job.gave_up = plan.gave_up;
    let query = with_rule_words(kql);
    for (window, through) in plan.windows.into_iter().zip(plan.complete_through) {
        match read_window(query_url, token, &query, window, was_cut).await {
            Ok(read) => {
                job.truncated |= read.truncated;
                job.complete_through = through.or(job.complete_through);
                job.answers.push(Ok(json!({ "value": read.rows })));
            }
            // The next round starts here again.
            Err(e) => {
                job.answers.push(Err(e));
                break;
            }
        }
    }
    job
}

type RowParser = fn(&Value, i64) -> Vec<SecurityActivitySignal>;

const fn windows(source: &'static str, was_cut: WasCut) -> Reading {
    Reading::Windows { source, minutes: 30, was_cut }
}

/// Sign-ins that are left out are ordinary ones; of the other tables every row counts.
fn entra_rows_cut(rows: &[Value]) -> bool {
    let of = |table: &str| rows.iter().filter(|r| r.get("SourceTable").and_then(Value::as_str) == Some(table)).count();
    of("AuditLogs") >= 2_000 || of("AADServicePrincipalSignInLogs") >= 1_500
}

/// Fills the words of the signature rules into a query, so that the workspace chooses the rows.
fn with_rule_words(query: &str) -> String {
    use fdai_domain_core::subscription_security_shield::{threat_filter_words, ThreatSurface};
    if !query.contains("__WORDS__") {
        return query.to_string();
    }
    query.replace("__WORDS__", &format!("(?i)({})", threat_filter_words(ThreatSurface::KubernetesSupplyChain).join("|")))
}

use super::l7_and_deception::parse_l7_web_and_waf_logs;
use super::time_and_decode::{
    is_safe_graph_next_link, is_valid_log_analytics_workspace_id, validate_graph_base_url,
    validate_log_analytics_base_url,
};
use super::{
    AZURE_GRAPH_BASE_URL, AZURE_GRAPH_RESOURCE_SCOPE, AZURE_LOG_ANALYTICS_BASE_URL,
    AZURE_LOG_ANALYTICS_RESOURCE_SCOPE, DATAPLANE_PII_HARVEST_KQL,
    DEFENDER_XDR_AGENTIC_DETECTION_KQL, ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL,
    ENTRA_LOOK_BACK_KQL, ENTRA_SIGNIN_AGGREGATE_DETECTION_KQL, L7_WAF_AND_APP_HTTP_DETECTION_KQL,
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

/// Structured live multi-surface records extracted alongside normalized signals so
/// downstream 148-detector extended threats (`DET-001..DET-033`) and Cross-Plane Correlator
/// evaluate real Entra Sign-ins, Directory Audits, and AOAI Diagnostics instead of empty vectors.
#[derive(Clone, Debug, Default)]
pub struct MultiSurfaceLivePayload {
    pub entra_signins: Vec<fdai_domain_core::subscription_security_shield::EntraSignInRecord>,
    pub m365_audits: Vec<fdai_domain_core::subscription_security_shield::M365AuditRecord>,
    pub aoai_diagnostics: Vec<fdai_domain_core::subscription_security_shield::AoaiDiagnosticRecord>,
}

fn format_rfc3339_from_unix_secs(unix_secs: i64) -> String {
    let secs = unix_secs.max(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

async fn paginate_graph_collection_ex(
    graph_base: &str,
    initial_url: String,
    graph_token: &str,
    max_pages: usize,
) -> (bool, Vec<Value>, Option<String>) {
    let mut next_url = Some(initial_url);
    let mut visited: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut succeeded = false;
    let mut first_err: Option<String> = None;
    for _ in 0..max_pages.max(1) {
        let Some(url) = next_url.take() else {
            break;
        };
        if !visited.insert(url.clone()) {
            break;
        }
        match crate::subscription_shield_collector::send_arm_json(
            Method::GET,
            &url,
            graph_token,
            None,
        )
        .await
        {
            Ok(val) => {
                succeeded = true;
                if let Some(arr) = val.get("value").and_then(Value::as_array) {
                    rows.extend(arr.iter().cloned());
                }
                if let Some(next_raw) = val
                    .get("@odata.nextLink")
                    .and_then(Value::as_str)
                    .map(str::trim)
                {
                    if is_safe_graph_next_link(graph_base, next_raw)
                        && !visited.contains(next_raw)
                    {
                        next_url = Some(next_raw.to_string());
                    }
                }
            }
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(err);
                }
                break;
            }
        }
    }
    (succeeded, rows, first_err)
}

async fn paginate_graph_collection(
    graph_base: &str,
    initial_url: String,
    graph_token: &str,
    max_pages: usize,
) -> (bool, Vec<Value>) {
    let (ok, rows, _) =
        paginate_graph_collection_ex(graph_base, initial_url, graph_token, max_pages).await;
    (ok, rows)
}

/// Blind spot: password (ROPC) sign-ins cannot be told apart, or non-interactive ones were not read.
pub(crate) const LIMITED_SIGNINS: &str = "entra_graph_signins:ProtocolUnavailable";

/// Reads interactive sign-ins as `(read, with protocol, rows)`. Only the beta resource says which
/// protocol was used, so v1.0 is the fallback: it still shows failures, addresses, and accounts.
async fn read_interactive_signins(
    graph_base: &str,
    graph_token: &str,
    page_size: u32,
    since_iso: &str,
    max_pages: usize,
) -> (bool, bool, Vec<Value>) {
    let filter = format!("$top={page_size}&$filter=createdDateTime%20ge%20{since_iso}");
    let beta = format!(
        "{graph_base}/beta/auditLogs/signIns?{filter}%20and%20signInEventTypes/any(t:%20t%20eq%20'interactiveUser')"
    );
    let (ok, rows, error) = paginate_graph_collection_ex(graph_base, beta, graph_token, max_pages).await;
    if ok && error.is_none() {
        return (true, true, rows);
    }
    let v1 = format!("{graph_base}/v1.0/auditLogs/signIns?{filter}");
    let (v1_ok, v1_rows) = paginate_graph_collection(graph_base, v1, graph_token, max_pages).await;
    let mut seen: std::collections::BTreeSet<String> =
        rows.iter().filter_map(|r| r.get("id").and_then(Value::as_str).map(String::from)).collect();
    let mut merged = rows;
    merged.extend(
        v1_rows
            .into_iter()
            .filter(|r| r.get("id").and_then(Value::as_str).map_or(true, |id| seen.insert(id.to_string()))),
    );
    (ok || v1_ok, false, merged)
}

const MAX_IDENTITY_ROWS: usize = 8_192;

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
    let (signals, receipt, _payload) = collect_multi_surface_telemetry_live_detailed(
        adapter,
        imds_override,
        now_ms,
        graph_base_override,
        log_analytics_base_override,
        workspace_ids,
        allow_loopback_test,
    )
    .await;
    (signals, receipt)
}

/// Extended live multi-surface collector returning signals, honest coverage receipt, and
/// typed Entra/M365/AOAI records for 148-detector and Cross-Plane correlation.
pub async fn collect_multi_surface_telemetry_live_detailed(
    adapter: &KeylessAzureAdapter,
    imds_override: Option<&str>,
    now_ms: i64,
    graph_base_override: Option<&str>,
    log_analytics_base_override: Option<&str>,
    workspace_ids: &[String],
    allow_loopback_test: bool,
) -> (
    Vec<SecurityActivitySignal>,
    MultiSurfaceCollectReceipt,
    MultiSurfaceLivePayload,
) {
    let mut signals = Vec::new();
    let mut live_payload = MultiSurfaceLivePayload::default();
    let mut extra_blind_spots: Vec<String> = Vec::new();
    // Microsoft Graph gave sign-ins, but not every kind or not how the password was sent.
    let mut signins_limited = false;
    // A test against a local service must not share what this process remembers.
    let mut own_watch = allow_loopback_test.then(IdentityWatch::default);
    let mut positions = if allow_loopback_test {
        ReadPositions::of_test(Default::default())
    } else {
        ReadPositions::shared(now_ms).await
    };
    let mut look_backs: Vec<LookBack> = Vec::new();
    let mut ca_policies: Option<Vec<Value>> = None;
    let mut resolved_workspaces: Vec<String> = workspace_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| is_valid_log_analytics_workspace_id(s))
        .collect();
    if resolved_workspaces.len() > MAX_WORKSPACES {
        extra_blind_spots.push(format!("log_analytics:{}WorkspacesNotRead", resolved_workspaces.len() - MAX_WORKSPACES));
        resolved_workspaces.truncate(MAX_WORKSPACES);
    }
    if resolved_workspaces.is_empty() {
        if let Ok(env_ws) = fdai_contracts::runtime_settings::var("FDAI_LOG_ANALYTICS_WORKSPACE_ID") {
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
        || !fdai_contracts::runtime_settings::var("FDAI_ENABLE_ENTRA_LIVE_COLLECT")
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
                    // 45-minute sliding overlap covers Entra Graph 2-15m eventual consistency lag.
                    let since_iso = format_rfc3339_from_unix_secs((now_ms / 1_000).saturating_sub(2_700));
                    let audit_filter = format!("activityDateTime%20ge%20{since_iso}");

                    // 1a. Interactive user sign-ins.
                    let (signin_ok, has_protocol, mut merged_signin_rows) =
                        read_interactive_signins(&graph_base, &graph_token, 200, &since_iso, MAX_GRAPH_SIGNIN_PAGES).await;

                    // 1b. Non-interactive, Service Principal, and Managed Identity sign-ins, which only beta returns.
                    let beta_url = format!(
                        "{graph_base}/beta/auditLogs/signIns?$top=200&$filter=createdDateTime%20ge%20{since_iso}%20and%20signInEventTypes/any(t:%20t%20eq%20'nonInteractiveUser'%20or%20t%20eq%20'servicePrincipal'%20or%20t%20eq%20'managedIdentity')"
                    );
                    let (others_ok, beta_rows) = paginate_graph_collection(
                        &graph_base,
                        beta_url,
                        &graph_token,
                        MAX_GRAPH_SIGNIN_PAGES / 2,
                    )
                    .await;
                    signins_limited = signin_ok && !(has_protocol && others_ok);
                    let mut seen_ids: std::collections::BTreeSet<String> = merged_signin_rows
                        .iter()
                        .filter_map(|r| r.get("id").and_then(Value::as_str).map(String::from))
                        .collect();
                    // What was read before a failure still counts.
                    merged_signin_rows.extend(beta_rows.into_iter().filter(|r| {
                        r.get("id").and_then(Value::as_str).map_or(true, |id| seen_ids.insert(id.to_string()))
                    }));

                    if !merged_signin_rows.is_empty() {
                        for row in &merged_signin_rows {
                            if live_payload.entra_signins.len() < MAX_IDENTITY_ROWS {
                                live_payload.entra_signins.push(
                                    fdai_domain_core::subscription_security_shield::parse_entra_signin_record_from_json(
                                        row,
                                        now_ms,
                                    ),
                                );
                            }
                        }
                        signals.extend(parse_entra_and_graph_agentic_logs(
                            &json!({ "value": merged_signin_rows }),
                            now_ms,
                        ));
                    }

                    // 2. Directory Audits (/v1.0/auditLogs/directoryAudits) with time filter & pagination
                    let (audit_ok, merged_audit_rows) = paginate_graph_collection(
                        &graph_base,
                        format!("{graph_base}/v1.0/auditLogs/directoryAudits?$top=200&$filter={audit_filter}"),
                        &graph_token,
                        MAX_GRAPH_SIGNIN_PAGES,
                    )
                    .await;
                    if !merged_audit_rows.is_empty() {
                        for row in &merged_audit_rows {
                            if live_payload.m365_audits.len() < MAX_IDENTITY_ROWS {
                                let rec = fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(
                                    row,
                                    now_ms,
                                );
                                if !rec.operation.trim().is_empty() {
                                    live_payload.m365_audits.push(rec);
                                }
                            }
                        }
                        signals.extend(parse_entra_and_graph_agentic_logs(
                            &json!({ "value": merged_audit_rows }),
                            now_ms,
                        ));
                    }

                    // 2b. After a start, and every half hour for events that came late.
                    if let Some(hours) = with_watch(&mut own_watch, |w| w.wide_hours(now_ms)) {
                        let from = format_rfc3339_from_unix_secs((now_ms / 1_000).saturating_sub(hours * 3_600));
                        let signin_from = format_rfc3339_from_unix_secs((now_ms / 1_000).saturating_sub(WIDE_HOURS * 3_600));
                        // Failures and other unusual sign-ins are few enough; ordinary ones come from the workspace.
                        let (changes_ok, changes) = paginate_graph_collection(
                            &graph_base,
                            format!("{graph_base}/v1.0/auditLogs/directoryAudits?$top=999&$filter=activityDateTime%20ge%20{from}"),
                            &graph_token,
                            MAX_GRAPH_SIGNIN_PAGES,
                        )
                        .await;
                        let (_, _, late) =
                            read_interactive_signins(&graph_base, &graph_token, 999, &signin_from, MAX_GRAPH_SIGNIN_PAGES / 2).await;
                        look_backs.push(LookBack {
                            is_past: hours == FIRST_LOOK_BACK_HOURS,
                            audits: changes.iter().map(|r| {
                                fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(r, now_ms)
                            }).collect(),
                            signins: late.iter().map(|r| {
                                fdai_domain_core::subscription_security_shield::parse_entra_signin_record_from_json(r, now_ms)
                            }).collect(),
                        });
                        if changes_ok {
                            with_watch(&mut own_watch, |w| w.looked_wide(now_ms));
                        }
                    }

                    // 3. Identity Protection riskDetections (paginated!)
                    let (risk_ok, merged_risk_rows) = paginate_graph_collection(
                        &graph_base,
                        format!("{graph_base}/v1.0/identityProtection/riskDetections?$top=100"),
                        &graph_token,
                        4,
                    )
                    .await;
                    if !merged_risk_rows.is_empty() {
                        signals.extend(parse_entra_and_graph_agentic_logs(
                            &json!({ "value": merged_risk_rows }),
                            now_ms,
                        ));
                    }

                    // 4. Wave 1 Live Entra Posture & Identity Surfaces (paginated where collection-valued)
                    let wave1_paginated: [(&str, &str); 3] = [
                        ("oauth2PermissionGrants", "/v1.0/oauth2PermissionGrants?$top=100"),
                        ("conditionalAccessPolicies", "/v1.0/identity/conditionalAccess/policies"),
                        ("riskyUsers", "/v1.0/identityProtection/riskyUsers?$top=100"),
                    ];
                    for (wrapper_key, rel_path) in wave1_paginated {
                        let (ok, rows, err_opt) = paginate_graph_collection_ex(
                            &graph_base,
                            format!("{graph_base}{rel_path}"),
                            &graph_token,
                            4,
                        )
                        .await;
                        if ok {
                            if wrapper_key == "conditionalAccessPolicies" {
                                ca_policies = Some(rows.clone());
                            }
                            if !rows.is_empty() {
                                let wrapped = json!({ wrapper_key: rows });
                                signals.extend(parse_entra_and_graph_agentic_logs(&wrapped, now_ms));
                            }
                        } else if err_opt.as_deref().is_some_and(|e| {
                            e.contains("403")
                                || e.contains("Authorization_RequestDenied")
                                || e.to_ascii_lowercase().contains("forbidden")
                        }) {
                            extra_blind_spots.push(format!("entra_graph_{wrapper_key}:PermissionDenied"));
                        }
                    }
                    for (wrapper_key, rel_path) in [
                        ("authenticationMethodsPolicy", "/v1.0/policies/authenticationMethodsPolicy"),
                        ("authorizationPolicy", "/v1.0/policies/authorizationPolicy"),
                    ] {
                        let ep_url = format!("{graph_base}{rel_path}");
                        match crate::subscription_shield_collector::send_arm_json(
                            Method::GET,
                            &ep_url,
                            &graph_token,
                            None,
                        )
                        .await
                        {
                            Ok(val) => {
                                let wrapped = json!({ wrapper_key: val });
                                signals.extend(parse_entra_and_graph_agentic_logs(&wrapped, now_ms));
                            }
                            Err(err)
                                if err.contains("403")
                                    || err.contains("Authorization_RequestDenied")
                                    || err.to_ascii_lowercase().contains("forbidden") =>
                            {
                                extra_blind_spots
                                    .push(format!("entra_graph_{wrapper_key}:PermissionDenied"));
                            }
                            Err(_) => {}
                        }
                    }

                    // Which addresses the tenant trusts and which its policies block.
                    if ca_policies.is_some() {
                        let (ok, locations) = paginate_graph_collection(
                            &graph_base,
                            format!("{graph_base}/v1.0/identity/conditionalAccess/namedLocations?$top=200"),
                            &graph_token,
                            4,
                        )
                        .await;
                        if ok {
                            with_watch(&mut own_watch, |w| w.set_context(Some(&locations), ca_policies.as_deref()));
                        } else {
                            extra_blind_spots.push(String::from("entra_graph_named_locations:QueryFailed"));
                        }
                    }

                    // Honest epistemic status: do NOT mark Entra Graph `Observed` when BOTH core
                    // signIns and directoryAudits failed (e.g., 403 missing AuditLog.Read.All or 429).
                    if !signin_ok {
                        extra_blind_spots.push(String::from("entra_graph_signins:QueryFailed"));
                    }
                    if !audit_ok {
                        extra_blind_spots.push(String::from("entra_graph_directory_audits:QueryFailed"));
                    }
                    if !risk_ok {
                        extra_blind_spots.push(String::from("entra_graph_risk_detections:QueryFailed"));
                    }
                    receipt.entra_graph_status = if signin_ok || audit_ok {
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
                    let kql_jobs: [(&str, Reading, RowParser, u8, bool); 13] = [
                        (L7_WAF_AND_APP_HTTP_DETECTION_KQL, windows("l7", |r| cut_at(r, 5_000)), parse_l7_web_and_waf_logs, 0, false),
                        (ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL, Reading::Windows { source: "entra", minutes: 45, was_cut: entra_rows_cut }, parse_entra_and_graph_agentic_logs, 1, false),
                        (ENTRA_SIGNIN_AGGREGATE_DETECTION_KQL, Reading::Windows { source: "entra_counts", minutes: 45, was_cut: |_| false }, parse_entra_and_graph_agentic_logs, 1, false),
                        (DEFENDER_XDR_AGENTIC_DETECTION_KQL, windows("defender_xdr", |r| cut_at(r, 5_000)), parse_defender_xdr_and_edr_alerts, 2, false),
                        (DATAPLANE_PII_HARVEST_KQL, windows("dataplane", |_| false), extract_dataplane_pii_harvest_signals, 3, false),
                        (DDOS_PROTECTION_LOG_ANALYTICS_KQL, windows("ddos", |r| cut_at(r, 2_000)), parse_azure_ddos_protection_logs, 4, false),
                        (L7_HTTP_FLOOD_AGGREGATE_KQL, windows("l7_counts", |_| false), parse_l7_http_flood_aggregates, 4, false),
                        (K8S_AUDIT_AND_SUPPLY_CHAIN_KQL, windows("k8s", |r| cut_at(r, 3_000)), parse_k8s_and_supply_chain_logs, 2, false),
                        (AI_LLM_AND_MCP_TELEMETRY_KQL, windows("ai", |r| cut_at(r, 3_000)), parse_ai_llm_and_mcp_logs, 0, false),
                        (AI_AGENT_APP_DEPENDENCIES_LOOP_KQL, Reading::LastDay, parse_ai_agent_discovery_telemetry_logs, 0, true),
                        (AI_AGENT_MI_COGNITIVE_SIGNIN_KQL, Reading::LastDay, parse_ai_agent_discovery_telemetry_logs, 1, true),
                        (AI_AGENT_GPU_VNET_FLOW_AGGREGATE_KQL, Reading::LastDay, parse_ai_agent_discovery_telemetry_logs, 0, true),
                        (AI_AGENT_DIAGNOSTICS_TOKEN_SERIES_KQL, Reading::LastDay, parse_ai_agent_discovery_telemetry_logs, 0, true),
                    ];
                    let mut collected_agent_deltas = Vec::new();
                    // One after the other these reads would take longer than the pause between two rounds.
                    let mut waiting = Vec::new();
                    for ws_id in &resolved_workspaces {
                        for (kql, reading, ..) in kql_jobs {
                            let planned = match reading {
                                Reading::Windows { source, minutes, was_cut } => {
                                    Some((positions.with(|p| plan(p, source, ws_id, now_ms, minutes * MINUTE_MS)), was_cut))
                                }
                                Reading::LastDay => None,
                            };
                            let query_url = format!("{la_base}/v1/workspaces/{ws_id}/query");
                            let la_token = la_token.as_str();
                            waiting.push(async move {
                                ((ws_id.clone(), kql), read_job(&query_url, la_token, kql, planned).await)
                            });
                        }
                    }
                    let mut reads: std::collections::BTreeMap<(String, &str), JobRead> =
                        futures_util::stream::iter(waiting).buffer_unordered(QUERIES_AT_ONCE).collect().await;
                    for ws_id in &resolved_workspaces {
                        let query_url = format!("{la_base}/v1/workspaces/{ws_id}/query");
                        if with_watch(&mut own_watch, |w| w.needs_look_back(ws_id)) {
                            let body = json!({ "query": ENTRA_LOOK_BACK_KQL, "timespan": "P7D" });
                            let answer = crate::subscription_shield_collector::send_arm_json(
                                Method::POST,
                                &query_url,
                                &la_token,
                                Some(body),
                            )
                            .await;
                            if let Ok(val) = answer {
                                let mut look_back = LookBack { is_past: true, ..LookBack::default() };
                                for row in super::time_and_decode::normalize_telemetry_rows(&val) {
                                    if row.get("SourceTable").and_then(Value::as_str) == Some("AuditLogs") {
                                        look_back.audits.push(fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(&row, now_ms));
                                    } else {
                                        look_back.signins.push(fdai_domain_core::subscription_security_shield::parse_entra_signin_record_from_json(&row, now_ms));
                                    }
                                }
                                look_backs.push(look_back);
                                with_watch(&mut own_watch, |w| w.looked_back(ws_id));
                            }
                        }
                        for (kql, reading, parser, slot, is_agent_delta) in kql_jobs {
                            let surface_tag = match slot {
                                0 => "l7_waf",
                                1 => "entra_la",
                                2 => "defender_xdr",
                                3 => "dataplane_pii",
                                _ => "ddos",
                            };
                            let mut incomplete = |what: &str| {
                                let spot = format!("log_analytics_{surface_tag}:{what}");
                                if !extra_blind_spots.contains(&spot) {
                                    extra_blind_spots.push(spot);
                                }
                            };
                            let Some(read) = reads.remove(&(ws_id.clone(), kql)) else {
                                continue;
                            };
                            if read.gave_up {
                                incomplete("PauseTooLong");
                            }
                            if read.truncated {
                                incomplete("Truncated");
                            }
                            if let (Some(at), Reading::Windows { source, .. }) = (read.complete_through, reading) {
                                positions.with(|p| p.advance(source, ws_id, at));
                            }
                            let answers = read.answers;
                            for answer in answers {
                            let st = match answer {
                                Ok(val) => {
                                    signals.extend(parser(&val, now_ms));
                                    if is_agent_delta {
                                        collected_agent_deltas.extend(
                                            extract_ai_agent_telemetry_deltas(&val, now_ms),
                                        );
                                    }
                                    if slot == 1 && !is_agent_delta {
                                        for row in super::time_and_decode::normalize_telemetry_rows(&val) {
                                            let stbl = row
                                                .get("SourceTable")
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_ascii_lowercase();
                                            if stbl == "auditlogs" || stbl == "officeactivity" {
                                                if live_payload.m365_audits.len() < MAX_IDENTITY_ROWS {
                                                    let rec = fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(&row, now_ms);
                                                    if !rec.operation.trim().is_empty() {
                                                        live_payload.m365_audits.push(rec);
                                                    }
                                                }
                                            } else if row.get("distinctFailedUsers").is_none()
                                                && live_payload.entra_signins.len() < MAX_IDENTITY_ROWS
                                            {
                                                live_payload.entra_signins.push(
                                                    fdai_domain_core::subscription_security_shield::parse_entra_signin_record_from_json(&row, now_ms),
                                                );
                                            }
                                        }
                                    } else if kql == AI_LLM_AND_MCP_TELEMETRY_KQL
                                        || kql == AI_AGENT_DIAGNOSTICS_TOKEN_SERIES_KQL
                                    {
                                        for row in super::time_and_decode::normalize_telemetry_rows(&val) {
                                            if live_payload.aoai_diagnostics.len() < 2_048 {
                                                if let Some(rec) = fdai_domain_core::subscription_security_shield::parse_aoai_diagnostic_record_from_value(&row, now_ms) {
                                                    live_payload.aoai_diagnostics.push(rec);
                                                }
                                            }
                                        }
                                    }
                                    SurfaceObservationStatus::Observed
                                }
                                Err(err) => {
                                    let low = err.to_ascii_lowercase();
                                    let cls = if low.contains("publicnetworkaccess") || low.contains("privatelink") || low.contains("ampls") {
                                        "PrivateLinkRequired"
                                    } else if low.contains("403") || low.contains("insufficientaccess") || low.contains("forbidden") {
                                        "PermissionDenied"
                                    } else if low.contains("404") || low.contains("workspacenotfound") {
                                        "WorkspaceNotFound"
                                    } else {
                                        "QueryFailed"
                                    };
                                    incomplete(cls);
                                    SurfaceObservationStatus::QueryFailed
                                }
                            };
                            // Do NOT let secondary AI agent telemetry queries mask a failed primary
                            // Entra LA security query (slot 1).
                            if !(slot == 1 && is_agent_delta) {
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
                    }
                    positions.save(now_ms).await;
                    if !collected_agent_deltas.is_empty() {
                        if let Ok(dsn) = std::env::var("FDAI_DATABASE_URL") {
                            if let Ok(pg_cfg) =
                                fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(&dsn)
                            {
                                if let Ok(mut pg_client) =
                                    fdai_http_runtime::pg_adapter::PgWireClient::connect(&pg_cfg)
                                        .await
                                {
                                    let kv_key_lit = fdai_http_runtime::pg_adapter::pg_quote_literal(
                                        fdai_contracts::ai_agent_discovery::AI_AGENT_TELEMETRY_DELTA_KV_KEY,
                                    );
                                    let mut combined = match pg_client
                                        .simple_query(&format!(
                                            "SELECT value::text FROM state_kv WHERE key = {kv_key_lit} LIMIT 1"
                                        ))
                                        .await
                                    {
                                        Ok(res) => res
                                            .rows
                                            .first()
                                            .and_then(|r| r.first())
                                            .and_then(|v| v.as_deref())
                                            .and_then(|raw| fdai_http_runtime::serde_json::from_str::<Value>(raw).ok())
                                            .and_then(|val| {
                                                val.get("records")
                                                    .cloned()
                                                    .or(Some(val))
                                                    .and_then(|v| {
                                                        fdai_http_runtime::serde_json::from_value::<
                                                            Vec<fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord>,
                                                        >(v)
                                                        .ok()
                                                    })
                                            })
                                            .unwrap_or_default(),
                                        Err(_) => Vec::new(),
                                    };
                                    combined.extend(collected_agent_deltas);
                                    let merged =
                                        merge_and_prune_ai_agent_telemetry_deltas(combined, now_ms);
                                    let payload_val = json!({
                                        "schema_version": fdai_contracts::ai_agent_discovery::AI_AGENT_DISCOVERY_SCHEMA_VERSION,
                                        "updated_at_ms": now_ms,
                                        "records": merged,
                                    });
                                    let val_lit = fdai_http_runtime::pg_adapter::pg_quote_literal(
                                        &payload_val.to_string(),
                                    );
                                    let _ = pg_client
                                        .simple_query(&format!(
                                            "INSERT INTO state_kv (key, value, updated_at) VALUES ({kv_key_lit}, {val_lit}::jsonb, NOW()) \
                                             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
                                        ))
                                        .await;
                                    let _ = pg_client.terminate().await;
                                }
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

    with_watch(&mut own_watch, |w| {
        w.complete(&mut signals, &look_backs, &live_payload.entra_signins, &live_payload.m365_audits, now_ms);
    });
    // The list is long only in a busy tenant; what matters most must survive the cut.
    signals.sort_by(|a, b| b.anomaly_score_x100.cmp(&a.anomaly_score_x100));
    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    // The workspace tables carry the protocol of every kind of sign-in.
    if signins_limited && !live_payload.entra_signins.iter().any(|r| !r.authentication_protocol.trim().is_empty()) {
        extra_blind_spots.push(String::from(LIMITED_SIGNINS));
    }
    let mut final_receipt = receipt.finalize(signals.len());
    for spot in extra_blind_spots {
        if !final_receipt.blind_spots.contains(&spot) {
            final_receipt.blind_spots.push(spot);
        }
    }
    final_receipt.complete_coverage = final_receipt.blind_spots.is_empty();
    (signals, final_receipt, live_payload)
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
                let mut fin = empty_receipt.finalize(g_sigs.len());
                fin.blind_spots.extend(g_rec.blind_spots.into_iter().filter(|b| b.starts_with("entra_graph_")));
                fin.blind_spots.sort();
                fin.blind_spots.dedup();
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
