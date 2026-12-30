// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Returns a container app to an earlier revision, see [`fdai_agents::revision`].

use super::*;
use fdai_agents::revision;
use fdai_contracts::digest::now_unix_secs;

impl Azure {
    /// One revision, or `None` when Azure does not keep it any more.
    async fn revision(&self, scope: &str, name: &str) -> Result<Option<Value>, ProviderError> {
        match self.get(&format!("{scope}/revisions/{name}?api-version={APP_API}")).await {
            Err(ProviderError::Refused(reason)) if reason.starts_with("azure_404") => Ok(None),
            answer => answer.map(Some),
        }
    }

    pub(super) async fn read_revision(&self, scope: &str, to: &str) -> Result<Seen, ProviderError> {
        let app = self.get(&format!("{scope}?api-version={APP_API}")).await?;
        let properties = &app["properties"];
        let missing = || ProviderError::Unknown(String::from("azure_revision_missing_in_answer"));
        let mut value = revision::state(properties).ok_or_else(missing)?;
        let ended = matches!(properties["provisioningState"].as_str(), None | Some("Succeeded" | "Failed" | "Canceled"));
        let mut settled = ended;
        if let Some(newest) = revision::waiting(properties) {
            let now = i64::try_from(now_unix_secs()).unwrap_or(i64::MAX);
            let broken = self.revision(scope, newest).await?.is_some_and(|one| {
                let made = one["properties"]["createdTime"].as_str().and_then(parse_rfc3339_epoch_secs);
                revision::is_broken(&one, made.map(|made| now - made))
            });
            settled = ended && broken;
            if broken {
                value["broken"] = json!(newest);
            }
        }
        let target = self.revision(scope, to).await?;
        value["target_ready"] = json!(target.is_some_and(|one| revision::can_serve(properties, &one)));
        Ok(Seen::new(value, settled))
    }

    /// The request that makes `value` true.
    pub(super) async fn revision_body(&self, scope: &str, value: &Value) -> Result<Value, ProviderError> {
        if value["traffic"].is_array() {
            let traffic = revision::traffic_to_send(value);
            return Ok(json!({"properties": {"configuration": {"ingress": {"traffic": traffic}}}}));
        }
        let version = value["version"].as_str().unwrap_or("");
        let app = self.get(&format!("{scope}?api-version={APP_API}")).await?;
        let all = self.list(&format!("{scope}/revisions?api-version={APP_API}")).await?;
        let earlier = revision::source(&all, version)
            .ok_or_else(|| ProviderError::Refused(String::from("the_revision_is_gone_or_never_worked")))?;
        let suffix = revision::copy_suffix(version, now_unix_secs());
        Ok(json!({"properties": {"template": revision::template_to_send(&app, earlier, &suffix)}}))
    }
}
