// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Per-UAMI `client_id` independent IMDS token acquisition & cache isolation for ARG pools.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::time::{SystemTime, UNIX_EPOCH};

use crate::model_provisioning::AzureAuthMode;
use crate::{
    fetch_imds_token, try_aca_identity_endpoint_token_for_client_id,
    try_workload_identity_token_for_client_id, KeylessAzureAdapter,
};

impl KeylessAzureAdapter {
    /// Acquires and independently caches a keyless Entra bearer token for a specific
    /// User-Assigned Managed Identity (`uami_client_id`), enabling up to 20 Hub UAMIs to
    /// shard Azure Resource Graph (ARG) per-identity throttling quotas without collisions.
    pub async fn acquire_bearer_token_for_uami(
        &self,
        resource: &str,
        uami_client_id: &str,
        imds_override: Option<&str>,
    ) -> Result<String, String> {
        let cid = uami_client_id.trim();
        if cid.is_empty()
            || cid.len() > 64
            || !cid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(String::from(
                "invalid uami_client_id: ASCII alphanumeric/hyphen only",
            ));
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let cache_key = (
            format!("uami:{cid}:{resource}"),
            AzureAuthMode::FdaiExecutionIdentity,
        );
        if let Some(tok) = self.token_cache.read().await.get(&cache_key) {
            if tok.expires_at_epoch > now + 300 {
                return Ok(tok.access_token.clone());
            }
        }
        let _guard = self.refresh_lock.lock().await;
        if let Some(tok) = self.token_cache.read().await.get(&cache_key) {
            if tok.expires_at_epoch > now + 300 {
                return Ok(tok.access_token.clone());
            }
        }
        let fetched = if let Some(base) = imds_override {
            let sep = if base.contains('?') { '&' } else { '?' };
            let imds_url =
                format!("{base}{sep}api-version=2018-02-01&resource={resource}&client_id={cid}");
            fetch_imds_token(&imds_url)
                .await
                .map_err(|e| format!("UAMI({cid}) IMDS token acquisition failed: {e}"))?
        } else if let Some(aca) =
            try_aca_identity_endpoint_token_for_client_id(resource, Some(cid)).await?
        {
            aca
        } else if let Some(wl) =
            try_workload_identity_token_for_client_id(resource, Some(cid)).await?
        {
            wl
        } else {
            let imds_url = format!(
                "http://169.254.169.254/metadata/identity/oauth2/token?api-version=2018-02-01&resource={resource}&client_id={cid}"
            );
            fetch_imds_token(&imds_url)
                .await
                .map_err(|e| format!("UAMI({cid}) IMDS token acquisition failed: {e}"))?
        };
        let access = fetched.access_token.clone();
        self.token_cache.write().await.insert(cache_key, fetched);
        Ok(access)
    }
}


