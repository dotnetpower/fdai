// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use fdai_http_runtime::http_body_util::{BodyExt as _, Empty, Full, Limited};
use futures_util::stream::{self, StreamExt as _};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::{json, Map, Value};
use tokio::sync::RwLock;

use super::flow_log_blobs::{ranges_of_service_tags, AddressRanges};
use super::arg_and_kudu::{build_arm_appsettings_list_url, validate_kudu_readonly_probe_target};
use crate::subscription_shield_collector::is_partial;
use crate::azure_log_observer::{
    http_json_request, is_auth_token_error, AzureLogObserverState, CachedToken, ARM_BASE_URL,
    ARM_SCOPE, LOG_ANALYTICS_BASE_URL, LOG_ANALYTICS_SCOPE,
};

/// Boxed `Send` future returned by every telemetry source call.
pub type SourceFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Maximum ARG `$skipToken` pages per query (bounded fan-out).
pub const MAX_ARG_PAGES_PER_QUERY: usize = 50;
/// Maximum ARG rows retained per query.
pub const MAX_ARG_ROWS_PER_QUERY: usize = 50_000;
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

/// Result of one Log Analytics query read in place across several workspaces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MultiWorkspaceRows {
    /// Rows from every workspace that answered (cross-group union, not deduplicated).
    pub rows: Vec<Value>,
    /// Workspaces whose data is included in `rows`.
    pub ok_workspaces: Vec<String>,
    /// Workspaces that could not be read -> sanitized reason (`unresolvable`, `http_403:<code>`, ...).
    pub failed_workspaces: BTreeMap<String, String>,
    /// Largest row count returned by a single LA request (truncation detection vs. the row cap).
    pub max_request_rows: usize,
    /// Number of LA requests issued (groups, retries, and per-workspace fallbacks).
    pub requests: usize,
}

/// Sanitized failure of one cross-workspace LA request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaGroupError {
    /// HTTP 400 `FailedToResolveResource`: these workspace ids could not be resolved.
    Unresolvable(Vec<String>),
    /// Any other failure (sanitized: status + error code only, never bodies or tokens).
    Other(String),
}

const UNRESOLVABLE: &str = "unresolvable";

fn sanitize_code(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(64)
        .collect()
}

/// Classifies a non-2xx LA query response into a sanitized [`LaGroupError`]. Only the status, the
/// error code and validated workspace ids from `FailedToResolveResource` details survive.
#[must_use]
pub fn classify_la_error_response(status: u16, body: &Value) -> LaGroupError {
    let err = body.get("error").unwrap_or(&Value::Null);
    let code = sanitize_code(err.get("code").and_then(Value::as_str).unwrap_or(""));
    let mut details: Vec<&Value> = err
        .get("details")
        .and_then(Value::as_array)
        .map(|d| d.iter().collect())
        .unwrap_or_default();
    if let Some(inner) = err.pointer("/innererror/details").and_then(Value::as_array) {
        details.extend(inner.iter());
    }
    let mut unresolved: Vec<String> = Vec::new();
    for d in details {
        if !d
            .get("code")
            .and_then(Value::as_str)
            .is_some_and(|c| c.eq_ignore_ascii_case("FailedToResolveResource"))
        {
            continue;
        }
        let from_value = d.get("value").and_then(Value::as_str).map(str::trim);
        let from_message = d.get("message").and_then(Value::as_str).and_then(|m| {
            let start = m.find('\'')? + 1;
            let len = m[start..].find('\'')?;
            Some(m[start..start + len].trim())
        });
        if let Some(id) = from_value.or(from_message) {
            if super::collectors::is_valid_workspace_id(id)
                && !unresolved.iter().any(|u| u.eq_ignore_ascii_case(id))
            {
                unresolved.push(id.to_string());
            }
        }
    }
    if status == 400 && !unresolved.is_empty() {
        return LaGroupError::Unresolvable(unresolved);
    }
    LaGroupError::Other(if code.is_empty() {
        format!("http_{status}")
    } else {
        format!("http_{status}:{code}")
    })
}

/// Splits `workspaces` (deduplicated case-insensitively) into groups of `group_size`.
#[must_use]
pub fn chunk_workspaces(workspaces: &[String], group_size: usize) -> Vec<Vec<String>> {
    let mut uniq: Vec<String> = Vec::new();
    super::collectors::merge_workspace_ids(&mut uniq, workspaces.iter().map(String::as_str));
    uniq.chunks(group_size.clamp(1, super::collectors::MAX_LA_GROUP_SIZE))
        .map(<[String]>::to_vec)
        .collect()
}

#[derive(Default)]
struct GroupOutcome {
    rows: Vec<Value>,
    ok: Vec<String>,
    failed: BTreeMap<String, String>,
    max_rows: usize,
    requests: usize,
}

impl GroupOutcome {
    fn succeed(&mut self, group: &[String], rows: Vec<Value>) {
        self.max_rows = self.max_rows.max(rows.len());
        self.rows.extend(rows);
        self.ok.extend(group.iter().cloned());
    }
}

async fn run_one_group<F, Fut>(group: Vec<String>, exec: &F) -> GroupOutcome
where
    F: Fn(Vec<String>) -> Fut,
    Fut: Future<Output = Result<Vec<Value>, LaGroupError>>,
{
    let mut out = GroupOutcome::default();
    out.requests += 1;
    let first = exec(group.clone()).await;
    let remainder = match first {
        Ok(rows) => {
            out.succeed(&group, rows);
            return out;
        }
        Err(LaGroupError::Unresolvable(ids)) => {
            let bad: Vec<String> = group
                .iter()
                .filter(|w| ids.iter().any(|i| i.eq_ignore_ascii_case(w)))
                .cloned()
                .collect();
            if bad.is_empty() {
                // Unresolvable ids we cannot attribute: isolate per workspace.
                group.clone()
            } else {
                for w in &bad {
                    out.failed.insert(w.clone(), String::from(UNRESOLVABLE));
                }
                let rest: Vec<String> = group.iter().filter(|w| !bad.contains(w)).cloned().collect();
                if rest.is_empty() {
                    return out;
                }
                // Retry the remainder exactly once as a group.
                out.requests += 1;
                match exec(rest.clone()).await {
                    Ok(rows) => {
                        out.succeed(&rest, rows);
                        return out;
                    }
                    Err(LaGroupError::Other(e)) if rest.len() == 1 => {
                        out.failed.insert(rest[0].clone(), e);
                        return out;
                    }
                    Err(LaGroupError::Unresolvable(_)) if rest.len() == 1 => {
                        out.failed.insert(rest[0].clone(), String::from(UNRESOLVABLE));
                        return out;
                    }
                    Err(_) => rest,
                }
            }
        }
        Err(LaGroupError::Other(e)) => {
            if group.len() == 1 {
                out.failed.insert(group[0].clone(), e);
                return out;
            }
            group.clone()
        }
    };
    // Per-workspace fallback isolates the failing workspace(s) without losing the others.
    for ws in remainder {
        out.requests += 1;
        match exec(vec![ws.clone()]).await {
            Ok(rows) => out.succeed(std::slice::from_ref(&ws), rows),
            Err(LaGroupError::Unresolvable(_)) => {
                out.failed.insert(ws, String::from(UNRESOLVABLE));
            }
            Err(LaGroupError::Other(e)) => {
                out.failed.insert(ws, e);
            }
        }
    }
    out
}

/// Runs one KQL query across `workspaces` in place: groups of `group_size` (primary = first id,
/// the rest in the request `workspaces` list), at most `concurrency` groups in flight. A
/// `FailedToResolveResource` 400 drops the named ids (recorded `unresolvable`) and retries the
/// remainder once; any other group failure falls back to per-workspace requests so one bad
/// workspace never hides the others. `exec(group)` issues one LA request.
pub async fn run_multi_workspace_query<F, Fut>(
    workspaces: &[String],
    group_size: usize,
    concurrency: usize,
    exec: F,
) -> MultiWorkspaceRows
where
    F: Fn(Vec<String>) -> Fut,
    Fut: Future<Output = Result<Vec<Value>, LaGroupError>>,
{
    let groups = chunk_workspaces(workspaces, group_size);
    let exec_ref = &exec;
    let outcomes: Vec<GroupOutcome> = stream::iter(groups)
        .map(|g| run_one_group(g, exec_ref))
        .buffered(concurrency.max(1))
        .collect()
        .await;
    let mut out = MultiWorkspaceRows::default();
    for o in outcomes {
        out.rows.extend(o.rows);
        out.ok_workspaces.extend(o.ok);
        out.failed_workspaces.extend(o.failed);
        out.max_request_rows = out.max_request_rows.max(o.max_rows);
        out.requests += o.requests;
    }
    out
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

    /// Log Analytics query read in place across several workspaces with per-workspace failure
    /// isolation. `Err` only for configuration/credential failures; per-workspace failures are
    /// reported in [`MultiWorkspaceRows::failed_workspaces`]. The default implementation issues
    /// one `query_log_analytics` per workspace (bounded concurrency); the live source overrides
    /// it with cross-workspace groups.
    fn query_log_analytics_multi<'a>(
        &'a self,
        workspace_ids: &'a [String],
        kql: &'a str,
        timespan_iso: &'a str,
    ) -> SourceFuture<'a, MultiWorkspaceRows> {
        Box::pin(async move {
            if workspace_ids.is_empty() {
                return Err(String::from("needs_configuration: no workspaces"));
            }
            Ok(run_multi_workspace_query(workspace_ids, 1, super::collectors::LA_GROUP_CONCURRENCY, |g| async move {
                let ws = g.first().cloned().unwrap_or_default();
                self.query_log_analytics(&ws, kql, timespan_iso)
                    .await
                    .map_err(|e| LaGroupError::Other(sanitize_code(&e.replace(' ', "_"))))
            })
            .await)
        })
    }

    /// ARM GET for a `/subscriptions/...` path + query (Metrics, firewallRules, policies).
    fn arm_get<'a>(&'a self, path_and_query: &'a str) -> SourceFuture<'a, Value>;

    /// ARM `POST .../config/appsettings/list` (read-only list action) for an App Service / slot.
    fn arm_list_appsettings<'a>(&'a self, resource_id: &'a str) -> SourceFuture<'a, Value>;

    /// Microsoft Graph GET of sign-ins, directory changes, or risk detections.
    fn graph_get<'a>(&'a self, _path_and_query: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Err(String::from("graph_not_available")) })
    }

    /// GET from the Blob endpoint of a storage account, with an optional byte range `(first, last)`.
    fn storage_get<'a>(&'a self, _account: &'a str, _path_and_query: &'a str, _range: Option<(u64, u64)>) -> SourceFuture<'a, Vec<u8>> {
        Box::pin(async { Err(String::from("storage_not_available")) })
    }

    /// The public price list of Azure, for one filter.
    fn list_prices<'a>(&'a self, _filter: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Err(String::from("list_prices_not_available")) })
    }

    /// The public address ranges of Microsoft services.
    fn microsoft_addresses<'a>(&'a self, _subscription: &'a str, _location: &'a str) -> SourceFuture<'a, AddressRanges> {
        Box::pin(async { Err(String::from("microsoft_addresses_not_available")) })
    }

    /// Kudu SCM metadata GET (Entra Bearer only).
    fn kudu_get<'a>(&'a self, request: &'a KuduGetRequest) -> SourceFuture<'a, Value>;
}

/// Validates an ARM-relative path used by `arm_get` (SSRF / traversal defense).
pub fn validate_arm_relative_path(path_and_query: &str) -> Result<(), &'static str> {
    let p = path_and_query.trim();
    let lower = p.to_ascii_lowercase();
    // What applies above a subscription: management groups, the log of the tenant, and shared roles.
    const ABOVE: [&str; 5] = [
        "/subscriptions/",
        "/providers/microsoft.management/managementgroups",
        "/providers/microsoft.insights/eventtypes/management/values?",
        "/providers/microsoft.authorization/roledefinitions/",
        "/providers/microsoft.authorization/roleassignments/",
    ];
    if !ABOVE.iter().any(|start| lower.starts_with(start))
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

/// Per-request timeout for a cross-workspace LA query.
pub const LA_QUERY_TIMEOUT_SECS: u64 = 60;
/// LA response body cap (5,000 projected rows fit comfortably).
pub const LA_MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Time between two Graph requests.
const GRAPH_PAUSE: Duration = Duration::from_millis(2_100);
/// Attempts per LA request for 429/502/503/504 (bounded backoff via `Retry-After`).
const LA_MAX_ATTEMPTS: usize = 3;

/// Builds the cross-workspace query body: `group[0]` is the URL primary, the rest go in
/// `workspaces` (omitted for a single workspace).
#[must_use]
pub fn build_la_multi_query_body(group: &[String], kql: &str, timespan_iso: &str) -> Value {
    let mut body = json!({ "query": kql, "timespan": timespan_iso });
    if group.len() > 1 {
        body["workspaces"] = Value::from(group[1..].to_vec());
    }
    body
}

/// Live keyless Azure implementation (Managed Identity via `KeylessAzureAdapter`).
pub struct LiveAzureTelemetrySource {
    arm_token: RwLock<Option<CachedToken>>,
    la_token: RwLock<Option<CachedToken>>,
    kudu_token: RwLock<Option<CachedToken>>,
    graph_token: RwLock<Option<CachedToken>>,
    storage_token: RwLock<Option<CachedToken>>,
    /// When the latest Graph request started; the reports allow five requests every ten seconds.
    graph_last: tokio::sync::Mutex<Option<tokio::time::Instant>>,
    kudu_scope: String,
    la_group_size: usize,
}

impl Default for LiveAzureTelemetrySource {
    fn default() -> Self {
        Self {
            arm_token: RwLock::new(None),
            la_token: RwLock::new(None),
            kudu_token: RwLock::new(None),
            graph_token: RwLock::new(None),
            storage_token: RwLock::new(None),
            graph_last: tokio::sync::Mutex::new(None),
            kudu_scope: String::from(ARM_SCOPE),
            la_group_size: super::collectors::DEFAULT_LA_GROUP_SIZE,
        }
    }
}

impl LiveAzureTelemetrySource {
    /// `FDAI_MANDATORY_KUDU_TOKEN_SCOPE` overrides the Entra audience used for Kudu SCM
    /// (default: ARM audience, which App Service SCM accepts for Entra-authenticated Kudu calls).
    /// `FDAI_MANDATORY_LA_GROUP_SIZE` sets workspaces per cross-workspace LA request (1..=50).
    #[must_use]
    pub fn from_env() -> Self {
        let kudu_scope = std::env::var("FDAI_MANDATORY_KUDU_TOKEN_SCOPE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("https://") && !s.chars().any(char::is_whitespace))
            .unwrap_or_else(|| String::from(ARM_SCOPE));
        let la_group_size = super::collectors::clamp_la_group_size(
            fdai_contracts::runtime_settings::var("FDAI_MANDATORY_LA_GROUP_SIZE").ok().as_deref(),
        );
        Self {
            kudu_scope,
            la_group_size,
            ..Self::default()
        }
    }

    /// One cross-workspace LA POST. Returns rows, or a sanitized [`LaGroupError`] (status + error
    /// code + unresolvable workspace ids only). Refreshes the token once on 401.
    async fn la_group_request(&self, group: &[String], kql: &str, timespan_iso: &str) -> Result<Vec<Value>, LaGroupError> {
        let Some(primary) = group.first() else {
            return Err(LaGroupError::Other(String::from("empty_group")));
        };
        if !group.iter().all(|w| super::collectors::is_valid_workspace_id(w)) {
            return Err(LaGroupError::Other(String::from("invalid_workspace_id")));
        }
        let url = format!("{LOG_ANALYTICS_BASE_URL}/v1/workspaces/{}/query", primary.trim());
        let body = build_la_multi_query_body(group, kql, timespan_iso).to_string();
        let mut refreshed = false;
        let mut attempt = 0_usize;
        loop {
            let token = AzureLogObserverState::acquire_cached_token(&self.la_token, LOG_ANALYTICS_SCOPE, refreshed)
                .await
                .map_err(|_| LaGroupError::Other(String::from("la_token_unavailable")))?;
            let (status, retry_after, bytes) = la_post(&url, &token, &body).await.map_err(LaGroupError::Other)?;
            let parsed: Value = fdai_http_runtime::serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            if (200..300).contains(&status) {
                return rows_of_answer(&parsed);
            }
            if status == 401 && !refreshed {
                refreshed = true;
                continue;
            }
            attempt += 1;
            if crate::azure_log_observer_telemetry::is_retryable_azure_status(status) && attempt < LA_MAX_ATTEMPTS {
                let wait = crate::azure_log_observer_telemetry::parse_retry_after_secs(retry_after.as_deref(), None, attempt);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            return Err(classify_la_error_response(status, &parsed));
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

const STORAGE_SCOPE: &str = "https://storage.azure.com/.default";
/// The list of Microsoft addresses is about 3 MB; a page of blob names is smaller.
const MAX_LIST_BYTES: usize = 16 * 1024 * 1024;

/// Bounded GET with a bearer token. Errors carry the status and the error code only.
async fn get_bytes(url: &str, token: &str, extra: &[(&str, String)], max_bytes: usize) -> Result<Bytes, String> {
    let limit = Duration::from_secs(LA_QUERY_TIMEOUT_SECS);
    let https = HttpsConnectorBuilder::new().with_webpki_roots().https_only().enable_http1().build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let mut attempt = 1;
    loop {
        let mut req = Request::builder().method(Method::GET).uri(url).header(header::AUTHORIZATION, format!("Bearer {token}"));
        for (name, value) in extra {
            req = req.header(*name, value);
        }
        let req = req.body(Full::new(Bytes::new())).map_err(|_| String::from("request_build_error"))?;
        let resp = tokio::time::timeout(limit, client.request(req))
            .await
            .map_err(|_| String::from("request_timeout"))?
            .map_err(|_| String::from("transport_error"))?;
        let status = resp.status().as_u16();
        let text = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
        let (retry_after, code) = (text("retry-after"), text("x-ms-error-code").unwrap_or_default());
        if (200..300).contains(&status) {
            let body = tokio::time::timeout(limit, Limited::new(resp.into_body(), max_bytes).collect()).await;
            return body
                .map_err(|_| String::from("request_timeout"))?
                .map(|b| b.to_bytes())
                .map_err(|_| String::from("body_read_error"));
        }
        if attempt == LA_MAX_ATTEMPTS || !crate::azure_log_observer_telemetry::is_retryable_azure_status(status) {
            return Err(match code.as_str() {
                "AuthorizationPermissionMismatch" => String::from("storage_role_missing"),
                "AuthorizationFailure" => String::from("storage_network_blocked"),
                _ => format!("http_{status} {}", sanitize_code(&code)),
            });
        }
        let wait = crate::azure_log_observer_telemetry::parse_retry_after_secs(retry_after.as_deref(), None, attempt);
        tokio::time::sleep(Duration::from_secs(wait)).await;
        attempt += 1;
    }
}

/// The rows of a successful answer. A partial result comes with 200 and an `error` next to the rows it
/// could return. A table that the workspace lacks is named the same way, although nothing is missing.
fn rows_of_answer(answer: &Value) -> Result<Vec<Value>, LaGroupError> {
    if is_partial(answer.get("error").unwrap_or(&Value::Null)) || !answer.get("tables").is_some_and(Value::is_array) {
        return Err(LaGroupError::Other(String::from("la_partial_result")));
    }
    Ok(log_analytics_response_to_rows(answer, MAX_LA_ROWS_PER_QUERY))
}

/// Bounded HTTPS POST to the fixed Log Analytics query host. Returns `(status, Retry-After, body)`;
/// transport errors are sanitized (no URL, token, or body echo).
async fn la_post(url: &str, token: &str, body: &str) -> Result<(u16, Option<String>, Bytes), String> {
    if !url.starts_with(&format!("{LOG_ANALYTICS_BASE_URL}/v1/workspaces/")) {
        return Err(String::from("blocked_non_allowlisted_url"));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let req = Request::builder()
        .method(Method::POST)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .map_err(|_| String::from("la_request_build_error"))?;
    let resp = tokio::time::timeout(Duration::from_secs(LA_QUERY_TIMEOUT_SECS), client.request(req))
        .await
        .map_err(|_| String::from("la_request_timeout"))?
        .map_err(|_| String::from("la_transport_error"))?;
    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let bytes = Limited::new(resp.into_body(), LA_MAX_BODY_BYTES)
        .collect()
        .await
        .map_err(|_| String::from("la_body_read_error"))?
        .to_bytes();
    Ok((status, retry_after, bytes))
}

impl MandatoryTelemetrySource for LiveAzureTelemetrySource {
    fn storage_get<'a>(&'a self, account: &'a str, path_and_query: &'a str, range: Option<(u64, u64)>) -> SourceFuture<'a, Vec<u8>> {
        Box::pin(async move {
            // The token goes to an address of Azure Storage only.
            let named = (3..=24).contains(&account.len()) && account.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            if !named || !path_and_query.starts_with('/') {
                return Err(String::from("storage_account_invalid"));
            }
            let token = AzureLogObserverState::acquire_cached_token(&self.storage_token, STORAGE_SCOPE, false)
                .await
                .map_err(|_| String::from("storage_token_unavailable"))?;
            let mut extra = vec![("x-ms-version", String::from("2023-11-03"))];
            let mut limit = MAX_LIST_BYTES;
            if let Some((first, last)) = range {
                extra.push(("x-ms-range", format!("bytes={first}-{last}")));
                limit = usize::try_from(last.saturating_sub(first)).unwrap_or(0) + 1;
            }
            let url = format!("https://{account}.blob.core.windows.net{path_and_query}");
            get_bytes(&url, &token, &extra, limit).await.map(|body| body.to_vec())
        })
    }

    fn list_prices<'a>(&'a self, filter: &'a str) -> SourceFuture<'a, Value> {
        crate::agent_runtime::list_prices(filter)
    }

    fn microsoft_addresses<'a>(&'a self, subscription: &'a str, location: &'a str) -> SourceFuture<'a, AddressRanges> {
        Box::pin(async move {
            let path = format!(
                "/subscriptions/{subscription}/providers/Microsoft.Network/locations/{location}/serviceTags?api-version=2024-05-01"
            );
            validate_arm_relative_path(&path)?;
            let token = AzureLogObserverState::acquire_cached_token(&self.arm_token, ARM_SCOPE, false).await?;
            let body = get_bytes(&format!("{ARM_BASE_URL}{path}"), &token, &[], MAX_LIST_BYTES).await?;
            let answer: Value =
                fdai_http_runtime::serde_json::from_slice(&body).map_err(|_| String::from("microsoft_addresses_unreadable"))?;
            Ok(ranges_of_service_tags(&answer))
        })
    }

    fn query_log_analytics_multi<'a>(
        &'a self,
        workspace_ids: &'a [String],
        kql: &'a str,
        timespan_iso: &'a str,
    ) -> SourceFuture<'a, MultiWorkspaceRows> {
        Box::pin(async move {
            if workspace_ids.is_empty() {
                return Err(String::from("needs_configuration: no workspaces"));
            }
            // Fail fast on credentials (otherwise every workspace would look individually broken).
            AzureLogObserverState::acquire_cached_token(&self.la_token, LOG_ANALYTICS_SCOPE, false)
                .await
                .map_err(|_| String::from("la_token_unavailable"))?;
            Ok(run_multi_workspace_query(
                workspace_ids,
                self.la_group_size,
                super::collectors::LA_GROUP_CONCURRENCY,
                |group| async move { self.la_group_request(&group, kql, timespan_iso).await },
            )
            .await)
        })
    }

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
            // A cut answer would make existing resources look new or gone in the comparison.
            if skip.is_some() {
                return Err(String::from("arg_result_truncated"));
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

    fn graph_get<'a>(&'a self, path_and_query: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            super::identity_logs::validate_graph_path(path_and_query).map_err(String::from)?;
            if !fdai_contracts::runtime_settings::var("FDAI_ENABLE_ENTRA_LIVE_COLLECT")
                .map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no" | "off"))
            {
                return Err(String::from("graph_disabled"));
            }
            let url = format!("{}{path_and_query}", crate::subscription_shield_collector::AZURE_GRAPH_BASE_URL);
            let mut last = self.graph_last.lock().await;
            let (mut refreshed, mut throttled) = (false, 0_u64);
            loop {
                let scope = crate::subscription_shield_collector::AZURE_GRAPH_RESOURCE_SCOPE;
                let token = AzureLogObserverState::acquire_cached_token(&self.graph_token, scope, refreshed)
                    .await
                    .map_err(|_| String::from("graph_token_unavailable"))?;
                if let Some(at) = *last {
                    tokio::time::sleep_until(at + GRAPH_PAUSE).await;
                }
                *last = Some(tokio::time::Instant::now());
                let answer = crate::subscription_shield_collector::send_arm_json(Method::GET, &url, &token, None).await;
                match answer {
                    Ok(v) => return Ok(v),
                    Err(e) if e.contains("HTTP 401") && !refreshed => refreshed = true,
                    Err(e) if e.contains("HTTP 429") && throttled < 2 => {
                        throttled += 1;
                        tokio::time::sleep(Duration::from_secs(10 * throttled)).await;
                    }
                    Err(e) => {
                        return Err(match e.split("HTTP ").nth(1).and_then(|c| c.get(..3)).filter(|c| c.bytes().all(|b| b.is_ascii_digit())) {
                            Some(code) => format!("graph_http_{code}"),
                            None => String::from("graph_not_reachable"),
                        });
                    }
                }
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_without_a_table_was_read() {
        let answer = |message: &str| {
            json!({"tables": [{"name": "PrimaryResult", "columns": [{"name": "Kind", "type": "string"}], "rows": [["seen"]]}],
                "error": {"code": "PartialError", "details": [{"code": "EngineError", "innererror": {"message": message}}]}})
        };
        // The answer of a real workspace that never received a record of a firewall.
        let missing = answer("'where' operator: Failed to resolve table or column expression named 'CommonSecurityLog'");
        assert_eq!(rows_of_answer(&missing).unwrap(), vec![json!({"Kind": "seen"})]);
        let cut = answer("Query result set has exceeded the internal record count limit");
        assert_eq!(rows_of_answer(&cut), Err(LaGroupError::Other(String::from("la_partial_result"))));
        assert!(rows_of_answer(&json!({"tables": null})).is_err());
    }
}
