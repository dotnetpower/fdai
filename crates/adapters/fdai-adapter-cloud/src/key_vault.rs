// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Writes console-entered secrets to Azure Key Vault and reads them back. Services read through this
//! path because the platform renews the mounted copy late; see `runtime_settings_store`.

use crate::KeylessAzureAdapter;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Bytes, Method, Request};
use std::time::Duration;

const API_VERSION: &str = "7.4";
const CALL_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
/// Vault DNS suffix and token audience of each Azure cloud.
const CLOUDS: [(&str, &str); 3] = [
    (".vault.azure.net", "https://vault.azure.net"),
    (".vault.azure.cn", "https://vault.azure.cn"),
    (".vault.usgovcloudapi.net", "https://vault.usgovcloudapi.net"),
];

/// A vault address that belongs to Azure Key Vault. The token audience follows the address, so a
/// wrong address can never receive a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyVaultAddress {
    origin: String,
    audience: &'static str,
}

impl KeyVaultAddress {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let host = raw.trim().trim_end_matches('/').strip_prefix("https://")?;
        let host = host.to_ascii_lowercase();
        CLOUDS.into_iter().find_map(|(suffix, audience)| {
            let vault = host.strip_suffix(suffix)?;
            let valid = (3..=24).contains(&vault.len())
                && vault.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            valid.then(|| Self { origin: format!("https://{host}"), audience })
        })
    }
}

impl KeylessAzureAdapter {
    /// Stores a new version of a secret. Errors never include the value or the response body.
    ///
    /// # Errors
    /// Returns a stable code when sign-in, the network or Key Vault refuses the write.
    pub async fn set_key_vault_secret(
        &self,
        vault: &KeyVaultAddress,
        object_name: &str,
        value: &str,
    ) -> Result<(), &'static str> {
        let body = serde_json::json!({ "value": value }).to_string();
        match self.key_vault_call(Method::PUT, vault, object_name, body).await? {
            (200..=299, _) => Ok(()),
            (401 | 403, _) => Err("key_vault_access_denied"),
            _ => Err("key_vault_write_rejected"),
        }
    }

    /// Reads the current version of a secret, or `None` when it does not exist.
    ///
    /// # Errors
    /// Returns a stable code when sign-in, the network or Key Vault refuses the read.
    pub async fn get_key_vault_secret(
        &self,
        vault: &KeyVaultAddress,
        object_name: &str,
    ) -> Result<Option<String>, &'static str> {
        match self.key_vault_call(Method::GET, vault, object_name, String::new()).await? {
            (200, body) => serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|secret| secret.get("value")?.as_str().map(str::to_string))
                .map(Some)
                .ok_or("key_vault_read_rejected"),
            (404, _) => Ok(None),
            (401 | 403, _) => Err("key_vault_access_denied"),
            _ => Err("key_vault_read_rejected"),
        }
    }

    async fn key_vault_call(
        &self,
        method: Method,
        vault: &KeyVaultAddress,
        object_name: &str,
        body: String,
    ) -> Result<(u16, Bytes), &'static str> {
        let valid_name = (1..=127).contains(&object_name.len())
            && object_name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !valid_name {
            return Err("invalid_secret_name");
        }
        let token = self
            .acquire_bearer_token(vault.audience, None)
            .await
            .map_err(|_| "key_vault_sign_in_failed")?;
        let request = Request::builder()
            .method(method)
            .uri(format!("{}/secrets/{object_name}?api-version={API_VERSION}", vault.origin))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(body)))
            .map_err(|_| "key_vault_request_invalid")?;
        let response = tokio::time::timeout(CALL_TIMEOUT, self.http_client.request(request))
            .await
            .map_err(|_| "key_vault_timeout")?
            .map_err(|_| "key_vault_unreachable")?;
        let status = response.status().as_u16();
        let body = tokio::time::timeout(
            CALL_TIMEOUT,
            Limited::new(response.into_body(), MAX_RESPONSE_BYTES).collect(),
        )
        .await
        .map_err(|_| "key_vault_timeout")?
        .map_err(|_| "key_vault_unreachable")?;
        Ok((status, body.to_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_azure_vault_addresses() {
        let vault = KeyVaultAddress::parse("https://My-Vault.vault.azure.net/").expect("vault");
        assert_eq!(vault.origin, "https://my-vault.vault.azure.net");
        assert_eq!(vault.audience, "https://vault.azure.net");
        for bad in [
            "http://my-vault.vault.azure.net",
            "https://my-vault.vault.azure.net.example.com",
            "https://example.com/.vault.azure.net",
            "https://a@b.vault.azure.net",
            "https://.vault.azure.net",
            "https://my-vault.vault.azure.net/secrets/x",
        ] {
            assert_eq!(KeyVaultAddress::parse(bad), None, "{bad}");
        }
    }
}
