// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Secret-free sign-in to a resource in another Entra tenant.
//!
//! A managed identity cannot get a token for another tenant. It can prove itself to a multitenant
//! app registration in its own tenant through a federated identity credential, and that app can
//! then sign in to every tenant it is provisioned in. No client secret or certificate exists.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::time::Duration;

use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{body::Bytes, Method, Request};

use crate::model_provisioning::AzureAuthMode;
use crate::{form_encode, KeylessAzureAdapter, MAX_TOKEN_RESPONSE_BYTES};

/// Audience that Entra requires on a managed identity token used as a federated credential.
pub const TOKEN_EXCHANGE_AUDIENCE: &str = "api://AzureADTokenExchange";
const DEFAULT_AUTHORITY: &str = "https://login.microsoftonline.com";

/// Why the app sign-in to the other tenant failed. Never carries a token or the provider's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FederatedSignInError {
    /// The tenant ID or app ID is not a GUID, or the authority is not allowed.
    InvalidInput(&'static str),
    /// Entra could not be reached or did not answer in time.
    Transport(&'static str),
    /// Entra answered with an error. `aadsts` is the numeric AADSTS code when it sent one.
    Rejected {
        http_status: u16,
        aadsts: Option<u32>,
    },
    /// Entra answered with success but without a usable token.
    InvalidResponse,
}

pub(crate) fn is_guid(raw: &str) -> bool {
    raw.len() == 36
        && raw.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn is_allowed_authority(raw: &str) -> bool {
    raw.starts_with("https://") || raw.starts_with("http://127.0.0.1:")
}

fn aadsts_code(body: &[u8]) -> Option<u32> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    json.get("error_codes")
        .and_then(serde_json::Value::as_array)
        .and_then(|codes| codes.first())
        .and_then(serde_json::Value::as_u64)
        .and_then(|code| u32::try_from(code).ok())
}

impl KeylessAzureAdapter {
    /// Gets the managed identity token that proves this workload to a federated app registration.
    /// Never falls back to the Azure CLI: Entra does not accept a user token as a credential.
    pub async fn acquire_federation_assertion(
        &self,
        imds_override: Option<&str>,
    ) -> Result<String, String> {
        self.acquire_bearer_token_for_mode(
            TOKEN_EXCHANGE_AUDIENCE,
            AzureAuthMode::FdaiExecutionIdentity,
            None,
            imds_override,
        )
        .await
        .map(|(token, _via)| token)
    }

    /// Signs the app `client_id` in to `tenant_id` with `assertion` and returns a token for
    /// `resource`. The token is not cached, so a check always sees the current permissions.
    pub async fn acquire_federated_app_token(
        &self,
        tenant_id: &str,
        client_id: &str,
        assertion: &str,
        resource: &str,
        authority_override: Option<&str>,
    ) -> Result<String, FederatedSignInError> {
        let (tenant_id, client_id) = (tenant_id.trim(), client_id.trim());
        if !is_guid(tenant_id) {
            return Err(FederatedSignInError::InvalidInput("tenant_id"));
        }
        if !is_guid(client_id) {
            return Err(FederatedSignInError::InvalidInput("client_id"));
        }
        let authority = authority_override
            .map(String::from)
            .or_else(|| std::env::var("AZURE_AUTHORITY_HOST").ok())
            .map(|raw| raw.trim().trim_end_matches('/').to_string())
            .filter(|raw| !raw.is_empty())
            .unwrap_or_else(|| String::from(DEFAULT_AUTHORITY));
        if !is_allowed_authority(&authority) {
            return Err(FederatedSignInError::InvalidInput("authority"));
        }
        let form = format!(
            "client_id={}&scope={}&grant_type=client_credentials&client_assertion_type={}&client_assertion={}",
            form_encode(client_id),
            form_encode(&format!("{}/.default", resource.trim_end_matches('/'))),
            form_encode("urn:ietf:params:oauth:client-assertion-type:jwt-bearer"),
            form_encode(assertion.trim()),
        );
        let req = Request::builder()
            .method(Method::POST)
            .uri(format!("{authority}/{tenant_id}/oauth2/v2.0/token"))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(Full::new(Bytes::from(form)))
            .map_err(|_| FederatedSignInError::InvalidInput("authority"))?;
        let resp = tokio::time::timeout(Duration::from_secs(10), self.http_client.request(req))
            .await
            .map_err(|_| FederatedSignInError::Transport("timeout"))?
            .map_err(|_| FederatedSignInError::Transport("connection_failed"))?;
        let status = resp.status();
        let body = tokio::time::timeout(
            Duration::from_secs(10),
            Limited::new(resp.into_body(), MAX_TOKEN_RESPONSE_BYTES).collect(),
        )
        .await
        .map_err(|_| FederatedSignInError::Transport("timeout"))?
        .map_err(|_| FederatedSignInError::Transport("body_read_failed"))?
        .to_bytes();
        if !status.is_success() {
            return Err(FederatedSignInError::Rejected {
                http_status: status.as_u16(),
                aadsts: aadsts_code(&body),
            });
        }
        serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|json| Some(json.get("access_token")?.as_str()?.trim().to_string()))
            .filter(|token| !token.is_empty())
            .ok_or(FederatedSignInError::InvalidResponse)
    }
}
