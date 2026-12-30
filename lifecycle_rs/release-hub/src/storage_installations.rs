// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::hub_routes::{check_same_origin_mutation, err_resp, json_resp};
use crate::hub_state::{CatalogError, ReleaseHubState};
use crate::installation_reports::{self, InstallationReport, InstallationReports};
use crate::storage_http::StorageHttp;
use fdai_http_runtime::axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Router,
};
use fdai_http_runtime::health_code::{self, HealthCode};
use fdai_http_runtime::model_provisioning::AzureAuthMode;
use fdai_http_runtime::{KeylessAzureAdapter, OperatorAuthenticator, OperatorPrincipalKind};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::OnceCell;

const READ_PATH: &str = "/v1/customer-installations/storage";
const PRODUCTION_ORIGIN: &str = "https://hub.msfdai.com";
const SCHEMA: &str = "fdai.release.installation-storage.v1";
const REPORTS_SCHEMA: &str = "fdai.release.installation-reports.v1";

#[derive(Deserialize, Serialize)]
struct Installation {
    installation_id: String,
    customer_principal: String,
    allowed_stencil_ids: Vec<String>,
    allowed_channels: Vec<String>,
    expires_at: String,
    registered_at: String,
}

#[derive(Deserialize)]
struct Snapshot {
    revision: u64,
    stencil_grants: BTreeMap<String, Installation>,
}

#[derive(Deserialize, Serialize)]
struct Readback {
    schema_version: String,
    source_origin: String,
    storage_backend: String,
    revision: u64,
    etag: String,
    installations: Vec<Installation>,
    has_more: bool,
}

#[derive(Deserialize, Serialize)]
struct ReportsReadback {
    schema_version: String,
    source_origin: String,
    reports: Vec<InstallationReport>,
    total: usize,
    /// What the causes in the status codes of this page mean, in Korean and in English.
    #[serde(default)]
    cause_meanings: BTreeMap<String, [String; 2]>,
}

fn cause_meanings(reports: &[InstallationReport]) -> BTreeMap<String, [String; 2]> {
    reports
        .iter()
        .filter_map(|report| HealthCode::parse(&report.status.as_ref()?.code))
        .flat_map(|code| code.findings)
        .filter_map(|cause| {
            let (_, area_ko, area_en) = health_code::area_of(&cause)?;
            let (_, ko, en) = health_code::meaning_of(&cause)?;
            Some((cause, [format!("{area_ko}: {ko}"), format!("{area_en}: {en}")]))
        })
        .collect()
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    #[serde(default)]
    offset: usize,
}

struct Reader {
    local: bool,
    hub: Arc<ReleaseHubState>,
    reports: Arc<InstallationReports>,
    http: StorageHttp,
    azure: Result<KeylessAzureAdapter, &'static str>,
    local_auth: OnceCell<OperatorAuthenticator>,
}

fn storage_url(container: &str, name: &str) -> Result<String, CatalogError> {
    let container = container.trim_end_matches('/');
    let uri: fdai_http_runtime::hyper::Uri = container
        .parse()
        .map_err(|_| CatalogError::unavailable("Invalid installation storage container."))?;
    if uri.scheme_str() != Some("https")
        || uri.authority().is_none_or(|a| a.as_str().contains('@'))
        || uri
            .host()
            .is_none_or(|h| !h.ends_with(".blob.core.windows.net"))
        || uri.query().is_some()
        || container.len() > 256
        || container.contains(['#', '%'])
        || uri.path().trim_matches('/').split('/').count() != 1
        || uri.path().trim_matches('/').is_empty()
        || name.is_empty()
        || name.len() > 160
        || name.contains("..")
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains("//")
        || name.split('/').any(|segment| segment == ".")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
    {
        return Err(CatalogError::unavailable(
            "Invalid installation storage location.",
        ));
    }
    Ok(format!("{container}/{name}"))
}

fn project(
    snapshot: Snapshot,
    origin: String,
    etag: String,
    offset: usize,
) -> Result<Readback, CatalogError> {
    if snapshot.stencil_grants.iter().any(|(key, row)| {
        key != &row.installation_id
            || key.is_empty()
            || row.customer_principal.is_empty()
            || row.expires_at.is_empty()
            || row.registered_at.is_empty()
    }) {
        return Err(CatalogError::unavailable(
            "Invalid installation records in production storage.",
        ));
    }
    let mut installations: Vec<_> = snapshot.stencil_grants.into_values().collect();
    installations.sort_by(|a, b| {
        b.registered_at
            .cmp(&a.registered_at)
            .then_with(|| a.installation_id.cmp(&b.installation_id))
    });
    let has_more = installations.len().saturating_sub(offset) > 20;
    Ok(Readback {
        schema_version: SCHEMA.to_string(),
        source_origin: origin,
        storage_backend: "blob".to_string(),
        revision: snapshot.revision,
        etag,
        installations: installations.into_iter().skip(offset).take(20).collect(),
        has_more,
    })
}

impl Reader {
    async fn local_auth(&self) -> Result<&OperatorAuthenticator, CatalogError> {
        self.local_auth
            .get_or_try_init(|| async {
                let result = tokio::task::spawn_blocking(|| {
                    OperatorAuthenticator::from_env_map(
                        &BTreeMap::from([
                            ("RUNTIME_ENV".to_string(), "dev".to_string()),
                            (
                                "FDAI_OPERATOR_API_LOCAL_AZURE_CLI".to_string(),
                                "1".to_string(),
                            ),
                            (
                                "FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM".to_string(),
                                "1".to_string(),
                            ),
                        ]),
                        None,
                    )
                })
                .await
                .map_err(|_| {
                    CatalogError::unavailable("Local Azure identity resolution failed.")
                })?;
                result.map_err(|_| {
                    CatalogError::new(
                        401,
                        "An authenticated local Azure CLI identity is required.",
                    )
                })
            })
            .await
    }

    /// Lets a signed-in person read one page of the installations.
    async fn authorize(&self, headers: &HeaderMap, offset: usize) -> Result<(), CatalogError> {
        if offset > 10_000 {
            return Err(CatalogError::bad_request(
                "Installation page offset is out of range.",
            ));
        }
        let authorization = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                CatalogError::new(
                    401,
                    "Authenticated installation storage access is required.",
                )
            })?;
        let authenticator = if self.local {
            self.local_auth().await?
        } else {
            &self.hub.authenticator
        };
        let identity = authenticator
            .authenticate(Some(authorization))
            .await
            .map_err(|_| {
                CatalogError::new(
                    401,
                    "Authenticated installation storage access is required.",
                )
            })?;
        if identity.principal.principal_kind != OperatorPrincipalKind::Human
            || !identity.authenticated_via_credential
        {
            return Err(CatalogError::new(
                403,
                "Installation storage requires an authenticated human operator.",
            ));
        }
        Ok(())
    }

    fn azure(&self) -> Result<&KeylessAzureAdapter, CatalogError> {
        self.azure.as_ref().map_err(|_| {
            CatalogError::unavailable("Keyless installation storage authentication is unavailable.")
        })
    }

    /// Reads a page from the production Hub with the identity of the person at this workstation.
    async fn read_production<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        offset: usize,
    ) -> Result<T, CatalogError> {
        #[derive(Deserialize)]
        struct AuthConfig {
            origin: String,
            audience: String,
        }
        let (config, _): (AuthConfig, _) = self
            .http
            .get(&format!("{PRODUCTION_ORIGIN}/auth/config"), None, false)
            .await?;
        if config.origin != PRODUCTION_ORIGIN || config.audience.is_empty() {
            return Err(CatalogError::unavailable(
                "Invalid production Hub authentication configuration.",
            ));
        }
        let resource = if config.audience.starts_with("api://") {
            config.audience
        } else {
            format!("api://{}", config.audience)
        };
        let (bearer, _) = self
            .azure()?
            .acquire_bearer_token_for_mode(&resource, AzureAuthMode::SignedInUser, None, None)
            .await
            .map_err(|_| {
                CatalogError::new(
                    401,
                    "Cannot acquire the current user's production Hub credential.",
                )
            })?;
        let (readback, _) = self
            .http
            .get(
                &format!("{PRODUCTION_ORIGIN}{path}?offset={offset}"),
                Some(&bearer),
                false,
            )
            .await?;
        Ok(readback)
    }

    async fn read_reports(
        &self,
        headers: &HeaderMap,
        offset: usize,
    ) -> Result<ReportsReadback, CatalogError> {
        self.authorize(headers, offset).await?;
        if self.local {
            let readback: ReportsReadback =
                self.read_production(installation_reports::PATH, offset).await?;
            if readback.schema_version != REPORTS_SCHEMA
                || readback.source_origin != PRODUCTION_ORIGIN
                || readback.reports.len() > installation_reports::PAGE_SIZE
            {
                return Err(CatalogError::unavailable("Invalid production installation reports."));
            }
            return Ok(readback);
        }
        let (reports, total) = self.reports.list(offset).await?;
        Ok(ReportsReadback {
            schema_version: REPORTS_SCHEMA.to_string(),
            source_origin: self.hub.remote_policy.remote_origin.clone().unwrap_or_default(),
            cause_meanings: cause_meanings(&reports),
            reports,
            total,
        })
    }

    async fn read(&self, headers: &HeaderMap, offset: usize) -> Result<Readback, CatalogError> {
        self.authorize(headers, offset).await?;
        if self.local {
            let readback: Readback = self.read_production(READ_PATH, offset).await?;
            if readback.schema_version != SCHEMA
                || readback.source_origin != PRODUCTION_ORIGIN
                || readback.storage_backend != "blob"
                || readback.etag.is_empty()
                || readback.installations.len() > 20
            {
                return Err(CatalogError::unavailable(
                    "Invalid production installation readback.",
                ));
            }
            return Ok(readback);
        }
        let container = std::env::var("FDAI_RELEASE_HUB_BLOB_CONTAINER_URL").map_err(|_| {
            CatalogError::unavailable("Production installation Blob storage is not configured.")
        })?;
        let name = match std::env::var("FDAI_RELEASE_HUB_BLOB_STATE_NAME") {
            Ok(name) => name,
            Err(std::env::VarError::NotPresent) => "state/release-hub-state.json".to_string(),
            Err(_) => {
                return Err(CatalogError::unavailable(
                    "Invalid installation storage state name.",
                ))
            }
        };
        let url = storage_url(&container, &name)?;
        let (bearer, _) = self
            .azure()?
            .acquire_bearer_token_for_mode(
                "https://storage.azure.com/",
                AzureAuthMode::FdaiExecutionIdentity,
                None,
                None,
            )
            .await
            .map_err(|_| {
                CatalogError::unavailable(
                    "The Hub identity cannot authenticate to installation storage.",
                )
            })?;
        let (snapshot, etag) = self.http.get(&url, Some(&bearer), true).await?;
        let etag = etag.filter(|v| !v.is_empty()).ok_or_else(|| {
            CatalogError::unavailable("Installation storage returned no snapshot ETag.")
        })?;
        let origin = self
            .hub
            .remote_policy
            .remote_origin
            .clone()
            .ok_or_else(|| {
                CatalogError::unavailable("The production Hub origin is not configured.")
            })?;
        project(snapshot, origin, etag, offset)
    }

    fn respond<T: Serialize>(&self, result: Result<T, CatalogError>, headers: &HeaderMap) -> Response {
        match result {
            Ok(readback) => json_resp(
                StatusCode::OK,
                &json!(readback),
                &[("cache-control", "no-store".to_string())],
                false,
            ),
            Err(error) => {
                let correlation = fdai_http_runtime::resolve_or_generate_correlation_id(headers);
                fdai_http_runtime::log_structured_hub_event(
                    "release-hub",
                    "warn",
                    "installation_storage_read_failed",
                    &correlation,
                    &error.message,
                );
                err_resp(&error)
            }
        }
    }
}

async fn within_deadline<T>(
    read: impl std::future::Future<Output = Result<T, CatalogError>>,
) -> Result<T, CatalogError> {
    tokio::time::timeout(Duration::from_secs(30), read)
        .await
        .unwrap_or_else(|_| {
            Err(CatalogError::unavailable(
                "Installation storage read exceeded its deadline.",
            ))
        })
}

async fn read(
    State(reader): State<Arc<Reader>>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Response {
    let result = within_deadline(reader.read(&headers, page.offset)).await;
    reader.respond(result, &headers)
}

async fn read_reports(
    State(reader): State<Arc<Reader>>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Response {
    let result = within_deadline(reader.read_reports(&headers, page.offset)).await;
    reader.respond(result, &headers)
}

async fn session(State(reader): State<Arc<Reader>>, headers: HeaderMap) -> Response {
    let result = async {
        if !reader.local {
            return Err(CatalogError::new(
                404,
                "Local installation storage sessions are unavailable on this Hub.",
            ));
        }
        if !headers.contains_key(header::ORIGIN) {
            return Err(CatalogError::new(
                403,
                "Same-origin local authentication is required.",
            ));
        }
        check_same_origin_mutation(&headers)?;
        let auth = reader.local_auth().await?;
        let (_, token) = auth.local_cli_profile_and_token().ok_or_else(|| {
            CatalogError::unavailable("Local Azure authentication is unavailable.")
        })?;
        Ok(json!({"session_token": token}))
    }
    .await;
    match result {
        Ok(body) => json_resp(
            StatusCode::OK,
            &body,
            &[("cache-control", "no-store".to_string())],
            false,
        ),
        Err(error) => err_resp(&error),
    }
}

pub(super) fn routes(
    hub: Arc<ReleaseHubState>,
    reports: Arc<InstallationReports>,
) -> Router<Arc<ReleaseHubState>> {
    let reader = Arc::new(Reader {
        local: !hub.remote_policy.is_remote_mode() && hub.remote_policy.remote_origin.is_none(),
        hub,
        reports: Arc::clone(&reports),
        http: StorageHttp::new(),
        azure: KeylessAzureAdapter::try_new(None),
        local_auth: OnceCell::new(),
    });
    Router::new()
        .route(READ_PATH, get(read))
        .route("/v1/customer-installations/storage/session", post(session))
        .route(installation_reports::PATH, get(read_reports))
        .with_state(reader)
        .merge(
            Router::new()
                .route(installation_reports::PATH, post(installation_reports::post_report))
                .with_state(reports),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unauthenticated_local_read_does_not_resolve_or_use_azure_identity() {
        let hub = ReleaseHubState::open_ephemeral();
        let reader = Reader {
            local: true,
            reports: Arc::new(InstallationReports::new(Arc::clone(&hub))),
            hub,
            http: StorageHttp::new(),
            azure: KeylessAzureAdapter::try_new(None),
            local_auth: OnceCell::new(),
        };
        assert!(reader.read(&HeaderMap::new(), 0).await.is_err());
        assert!(reader.read_reports(&HeaderMap::new(), 0).await.is_err());
        assert!(reader.local_auth.get().is_none());
        assert!(reader.read(&HeaderMap::new(), 10_001).await.is_err());
    }

    #[test]
    fn storage_location_rejects_credentials_traversal_and_non_azure_hosts() {
        assert!(storage_url(
            "https://example.blob.core.windows.net/release-hub",
            "state/release-hub-state.json"
        )
        .is_ok());
        for container in [
            "http://example.blob.core.windows.net/release-hub",
            "https://example.blob.core.windows.net/release-hub?sig=secret",
            "https://user@example.blob.core.windows.net/release-hub",
            "https://example.com/release-hub",
            "https://example.blob.core.windows.net/",
        ] {
            assert!(storage_url(container, "state/state.json").is_err());
        }
        assert!(storage_url(
            "https://example.blob.core.windows.net/release-hub",
            "../state.json"
        )
        .is_err());
    }

    #[test]
    fn storage_projection_keeps_grants_distinct_from_deployment_intake_and_omits_carriers(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "revision": 4, "deployment_requests": {"requested": {"subscription_id": "example"}},
            "stencil_grants": {"example-installation": {
                "installation_id": "example-installation", "customer_principal": "example",
                "allowed_stencil_ids": ["lite"], "allowed_channels": ["DEV"],
                "expires_at": "2027-01-01T00:00:00Z", "registered_at": "2026-01-01T00:00:00Z",
                "envelope": {"private": "must-not-be-returned"},
            }}
        }))?;
        let result = project(
            snapshot,
            PRODUCTION_ORIGIN.to_string(),
            "example-etag".to_string(),
            0,
        )
        .map_err(|error| error.message)?;
        let value = serde_json::to_value(result)?;
        assert_eq!(value["installations"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            value["installations"][0]["installation_id"],
            "example-installation"
        );
        assert!(value["installations"][0].get("envelope").is_none());
        assert!(value.get("deployment_requests").is_none());
        Ok(())
    }

    #[test]
    fn malformed_storage_is_not_an_empty_installation_result() {
        assert!(serde_json::from_value::<Snapshot>(json!({"revision": 1})).is_err());
        let snapshot = Snapshot {
            revision: 1,
            stencil_grants: BTreeMap::from([(
                "other".to_string(),
                Installation {
                    installation_id: "example".to_string(),
                    customer_principal: "example".to_string(),
                    allowed_stencil_ids: vec![],
                    allowed_channels: vec![],
                    expires_at: "2027-01-01T00:00:00Z".to_string(),
                    registered_at: "2026-01-01T00:00:00Z".to_string(),
                },
            )]),
        };
        assert!(project(
            snapshot,
            PRODUCTION_ORIGIN.to_string(),
            "etag".to_string(),
            0
        )
        .is_err());
    }
}
