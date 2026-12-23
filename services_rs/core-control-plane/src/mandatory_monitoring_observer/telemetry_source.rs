//! Read-only telemetry source abstraction for the Mandatory 35-Control observer lanes.
//!
//! `MandatoryTelemetrySource` isolates every network read (ARG query POST, Log Analytics query POST,
//! ARM GET, ARM `config/appsettings/list` POST, Kudu SCM GET) behind a small trait so lane logic is
//! unit-testable with mocks. `LiveAzureTelemetrySource` reuses the existing keyless clients:
//! - ARG: `subscription_shield_collector::{build_arg_query_body, send_arg_query_with_quota_headers}`
//!   (quota headers + bounded 429/503 retry)
//! - Log Analytics / ARM: `azure_log_observer::{http_json_request, AzureLogObserverState::acquire_cached_token}`
//!   (Managed Identity token cache, host allowlist, bounded retry)
//!
//! Strictly `execution_authority = false`: the only POSTs are ARG/LA query reads and the ARM
//! `appsettings/list` read action (values are reduced to a single boolean flag by the caller and
//! never logged). Kudu requests are GET-only by construction (`KuduGetRequest` carries no method)
//! and always use an Entra Bearer token — Basic auth is unrepresentable.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use fdai_http_runtime::http_body_util::{BodyExt as _, Empty, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::{json, Map, Value};
use tokio::sync::RwLock;

use super::arg_and_kudu::{build_arm_appsettings_list_url, validate_kudu_readonly_probe_target};
use crate::azure_log_observer::{
    http_json_request, is_auth_token_error, AzureLogObserverState, CachedToken, ARM_BASE_URL,
    ARM_SCOPE, LOG_ANALYTICS_BASE_URL, LOG_ANALYTICS_SCOPE,
};

/// Boxed `Send` future returned by every telemetry source call.
pub type SourceFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Maximum ARG `$skipToken` pages per query (bounded fan-out).
pub const MAX_ARG_PAGES_PER_QUERY: usize = 5;
/// Maximum ARG rows retained per query.
pub const MAX_ARG_ROWS_PER_QUERY: usize = 5_000;
/// Maximum Log Analytics rows retained per query.
pub const MAX_LA_ROWS_PER_QUERY: usize = 5_000;
/// Per-call Kudu GET timeout.
pub const KUDU_GET_TIMEOUT_SECS: u64 = 10;
/// Kudu response body cap (metadata listings only).
pub const KUDU_MAX_BODY_BYTES: usize = 1024 * 1024;

/// Fixed allowlist of Kudu SCM read-only metadata endpoints (design §4.3).
pub const KUDU_READONLY_GET_PATHS: [&str; 6] = [
    "/api/vfs/site/wwwroot/",
    "/api/vfs/site/jobs/",
    "/api/vfs/site/wwwroot/App_Data/jobs/",
    "/api/webjobs",
    "/api/processes",
    "/api/vfs/LogFiles/Application/",
];

/// Validated Kudu SCM metadata request. There is intentionally no method or auth-scheme field:
/// the only executable request is `GET` with an Entra `Bearer` token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KuduGetRequest {
    scm_base_url: String,
    path: &'static str,
}

impl KuduGetRequest {
    /// Builds a request after `validate_kudu_readonly_probe_target(base, "bearer")` and the fixed
    /// endpoint allowlist; any other path is rejected.
    pub fn new(scm_base_url: &str, path: &str) -> Result<Self, &'static str> {
        let base = validate_kudu_readonly_probe_target(scm_base_url, "bearer")?;
        let Some(allowed) = KUDU_READONLY_GET_PATHS.iter().find(|p| **p == path) else {
            return Err("kudu_probe_path_not_allowlisted");
        };
        Ok(Self {
            scm_base_url: base,
            path: allowed,
        })
    }

    #[must_use]
    pub const fn method(&self) -> &'static str {
        "GET"
    }

    #[must_use]
    pub const fn auth_scheme(&self) -> &'static str {
        "Bearer"
    }

    #[must_use]
    pub const fn path(&self) -> &'static str {
        self.path
    }

    #[must_use]
    pub fn url(&self) -> String {
        format!("{}{}", self.scm_base_url, self.path)
    }
}

/// Read-only telemetry source consumed by the observer lanes.
pub trait MandatoryTelemetrySource: Send + Sync {
    /// Azure Resource Graph query (read POST); returns flattened row objects (bounded).
    fn query_resource_graph<'a>(
        &'a self,
        subscriptions: &'a [String],
        kql: &'a str,
    ) -> SourceFuture<'a, Vec<Value>>;

    /// Log Analytics query (read POST); returns rows as `{column: value}` objects (bounded).
    fn query_log_analytics<'a>(
        &'a self,
        workspace_id: &'a str,
        kql: &'a str,
        timespan_iso: &'a str,
    ) -> SourceFuture<'a, Vec<Value>>;

    /// ARM GET for a `/subscriptions/...` path + query (Metrics, firewallRules, policies).
    fn arm_get<'a>(&'a self, path_and_query: &'a str) -> SourceFuture<'a, Value>;

    /// ARM `POST .../config/appsettings/list` (read-only list action) for an App Service / slot.
    fn arm_list_appsettings<'a>(&'a self, resource_id: &'a str) -> SourceFuture<'a, Value>;

    /// Kudu SCM metadata GET (Entra Bearer only).
    fn kudu_get<'a>(&'a self, request: &'a KuduGetRequest) -> SourceFuture<'a, Value>;
}

/// Validates an ARM-relative path used by `arm_get` (SSRF / traversal defense).
pub fn validate_arm_relative_path(path_and_query: &str) -> Result<(), &'static str> {
    let p = path_and_query.trim();
    if !p.to_ascii_lowercase().starts_with("/subscriptions/")
        || p.contains("..")
        || p.contains('#')
        || p.contains("://")
        || p.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("invalid_arm_relative_path");
    }
    Ok(())
}

/// Converts a Log Analytics `{tables:[{columns, rows}]}` response into row objects.
#[must_use]
pub fn log_analytics_response_to_rows(resp: &Value, max_rows: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(table) = resp
        .get("tables")
        .and_then(Value::as_array)
        .and_then(|t| t.first())
    else {
        return out;
    };
    let cols: Vec<String> = table
        .get("columns")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .map(|col| {
                    col.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    for row in table
        .get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(max_rows)
    {
        let Some(cells) = row.as_array() else {
            continue;
        };
        let mut obj = Map::new();
        for (name, cell) in cols.iter().zip(cells.iter()) {
            if !name.is_empty() {
                obj.insert(name.clone(), cell.clone());
            }
        }
        out.push(Value::Object(obj));
    }
    out
}

/// Live keyless Azure implementation (Managed Identity via `KeylessAzureAdapter`).
#[derive(Default)]
pub struct LiveAzureTelemetrySource {
    arm_token: RwLock<Option<CachedToken>>,
    la_token: RwLock<Option<CachedToken>>,
    kudu_token: RwLock<Option<CachedToken>>,
    kudu_scope: String,
}

impl LiveAzureTelemetrySource {
    /// `FDAI_MANDATORY_KUDU_TOKEN_SCOPE` overrides the Entra audience used for Kudu SCM
    /// (default: ARM audience, which App Service SCM accepts for Entra-authenticated Kudu calls).
    #[must_use]
    pub fn from_env() -> Self {
        let kudu_scope = std::env::var("FDAI_MANDATORY_KUDU_TOKEN_SCOPE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("https://") && !s.chars().any(char::is_whitespace))
            .unwrap_or_else(|| String::from(ARM_SCOPE));
        Self {
            kudu_scope,
            ..Self::default()
        }
    }

    async fn arm_json(&self, method: Method, url: &str, body: Option<String>) -> Result<Value, String> {
        let token = AzureLogObserverState::acquire_cached_token(&self.arm_token, ARM_SCOPE, false).await?;
        match http_json_request(method.clone(), url, &token, body.clone()).await {
            Err(err) if is_auth_token_error(&err) => {
                let fresh =
                    AzureLogObserverState::acquire_cached_token(&self.arm_token, ARM_SCOPE, true).await?;
                http_json_request(method, url, &fresh, body).await
            }
            other => other,
        }
    }
}

impl MandatoryTelemetrySource for LiveAzureTelemetrySource {
    fn query_resource_graph<'a>(
        &'a self,
        subscriptions: &'a [String],
        kql: &'a str,
    ) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async move {
            if subscriptions.is_empty() {
                return Err(String::from("needs_configuration: no subscriptions"));
            }
            let token =
                AzureLogObserverState::acquire_cached_token(&self.arm_token, ARM_SCOPE, false).await?;
            let mut rows = Vec::new();
            let mut skip: Option<String> = None;
            for _ in 0..MAX_ARG_PAGES_PER_QUERY {
                let body = crate::subscription_shield_collector::build_arg_query_body(
                    subscriptions,
                    kql,
                    skip.as_deref(),
                );
                let (resp, _quota) = crate::subscription_shield_collector::send_arg_query_with_quota_headers(
                    ARM_BASE_URL,
                    &token,
                    &body,
                )
                .await
                .map_err(|e| e.chars().take(240).collect::<String>())?;
                if let Some(data) = resp.get("data").and_then(Value::as_array) {
                    for r in data {
                        if rows.len() >= MAX_ARG_ROWS_PER_QUERY {
                            break;
                        }
                        rows.push(r.clone());
                    }
                }
                skip = resp
                    .get("$skipToken")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .filter(|s| !s.trim().is_empty());
                if skip.is_none() || rows.len() >= MAX_ARG_ROWS_PER_QUERY {
                    break;
                }
            }
            Ok(rows)
        })
    }

    fn query_log_analytics<'a>(
        &'a self,
        workspace_id: &'a str,
        kql: &'a str,
        timespan_iso: &'a str,
    ) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let ws = workspace_id.trim();
            if ws.is_empty()
                || ws.len() > 64
                || !ws.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(String::from("invalid_workspace_id"));
            }
            let url = format!("{LOG_ANALYTICS_BASE_URL}/v1/workspaces/{ws}/query");
            let body = json!({ "query": kql, "timespan": timespan_iso }).to_string();
            let token =
                AzureLogObserverState::acquire_cached_token(&self.la_token, LOG_ANALYTICS_SCOPE, false)
                    .await?;
            let resp = match http_json_request(Method::POST, &url, &token, Some(body.clone())).await {
                Err(err) if is_auth_token_error(&err) => {
                    let fresh = AzureLogObserverState::acquire_cached_token(
                        &self.la_token,
                        LOG_ANALYTICS_SCOPE,
                        true,
                    )
                    .await?;
                    http_json_request(Method::POST, &url, &fresh, Some(body)).await
                }
                other => other,
            }?;
            Ok(log_analytics_response_to_rows(&resp, MAX_LA_ROWS_PER_QUERY))
        })
    }

    fn arm_get<'a>(&'a self, path_and_query: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            validate_arm_relative_path(path_and_query).map_err(String::from)?;
            let url = format!("{ARM_BASE_URL}{}", path_and_query.trim());
            self.arm_json(Method::GET, &url, None).await
        })
    }

    fn arm_list_appsettings<'a>(&'a self, resource_id: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            let url = build_arm_appsettings_list_url(resource_id).map_err(String::from)?;
            self.arm_json(Method::POST, &url, Some(String::from("{}"))).await
        })
    }

    fn kudu_get<'a>(&'a self, request: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            let token =
                AzureLogObserverState::acquire_cached_token(&self.kudu_token, &self.kudu_scope, false)
                    .await
                    .map_err(|e| format!("kudu_token_unavailable: {e}"))?;
            let https = HttpsConnectorBuilder::new()
                .with_webpki_roots()
                .https_only()
                .enable_http1()
                .build();
            let client: Client<_, Empty<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
            let req = Request::builder()
                .method(Method::GET)
                .uri(request.url())
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::ACCEPT, "application/json")
                .body(Empty::<Bytes>::new())
                .map_err(|e| format!("kudu_request_build_error: {e}"))?;
            let resp = tokio::time::timeout(Duration::from_secs(KUDU_GET_TIMEOUT_SECS), client.request(req))
                .await
                .map_err(|_| String::from("kudu_unreachable: timeout"))?
                .map_err(|e| format!("kudu_unreachable: transport error: {e}"))?;
            let status = resp.status().as_u16();
            let bytes = Limited::new(resp.into_body(), KUDU_MAX_BODY_BYTES)
                .collect()
                .await
                .map_err(|e| format!("kudu_body_read_error: {e}"))?
                .to_bytes();
            if status == 404 {
                // Endpoint/directory absent on this OS/stack (e.g. no WebJobs) => empty listing.
                return Ok(Value::Array(Vec::new()));
            }
            if !(200..300).contains(&status) {
                // Never echo Kudu bodies; status only (403 = private endpoint / RBAC).
                return Err(format!("kudu_unreachable: http {status}"));
            }
            fdai_http_runtime::serde_json::from_slice::<Value>(&bytes)
                .map_err(|e| format!("kudu_json_parse_error: {e}"))
        })
    }
}
