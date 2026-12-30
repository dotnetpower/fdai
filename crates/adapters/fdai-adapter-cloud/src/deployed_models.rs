// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds a second chat model on the Azure OpenAI account that is already connected.
//!
//! An installation connects one deployment. Some decisions need the answer of two different models,
//! and the role that an app already holds may list the deployments of its account.

use crate::{AzureOpenAiConfig, KeylessAzureAdapter};
use hyper::body::Bytes;
use serde_json::Value;
use http_body_util::{BodyExt, Full, Limited};
use hyper::Request;
use std::time::Duration;

/// The last data-plane version that lists deployments.
const LIST_VERSION: &str = "2022-12-01";
const MAX_LIST_BYTES: usize = 512 * 1024;

impl KeylessAzureAdapter {
    /// Another deployed chat model of the same account, or `None` when there is only one.
    ///
    /// # Errors
    /// Returns a message when the account cannot be read.
    pub async fn second_chat_model(
        &self,
        first: &AzureOpenAiConfig,
    ) -> Result<Option<AzureOpenAiConfig>, String> {
        let list = self.deployment_list(first).await?;
        Ok(pick(&list, &first.deployment)
            .map(|deployment| AzureOpenAiConfig { deployment, ..first.clone() }))
    }

    /// The deployments of the account that `first` names, as Azure lists them.
    pub(crate) async fn deployment_list(&self, first: &AzureOpenAiConfig) -> Result<Value, String> {
        let endpoint = first.endpoint.trim_end_matches('/');
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(endpoint) {
            return Err(String::from("Azure OpenAI endpoint must use HTTPS"));
        }
        let bearer = self
            .acquire_bearer_token(
                "https://cognitiveservices.azure.com",
                first.token_endpoint_override.as_deref(),
            )
            .await?;
        let request = Request::get(format!("{endpoint}/openai/deployments?api-version={LIST_VERSION}"))
            .header("Authorization", format!("Bearer {bearer}"))
            .body(Full::new(Bytes::new()))
            .map_err(|err| err.to_string())?;
        let read = async {
            let response =
                self.http_client.request(request).await.map_err(|err| err.to_string())?;
            let status = response.status();
            if !status.is_success() {
                return Err(format!("the model list answered with status {}", status.as_u16()));
            }
            let body = Limited::new(response.into_body(), MAX_LIST_BYTES)
                .collect()
                .await
                .map_err(|err| err.to_string())?;
            serde_json::from_slice::<Value>(&body.to_bytes()).map_err(|err| err.to_string())
        };
        tokio::time::timeout(Duration::from_secs(10), read)
            .await
            .map_err(|_| String::from("the model list did not answer in 10 s"))?
    }
}

/// The most capable chat deployment that runs another model than `first`.
fn pick(list: &Value, first: &str) -> Option<String> {
    let text = |item: &Value, field: &str| item[field].as_str().unwrap_or("").to_string();
    let deployed = list["data"].as_array()?;
    let model_of = |id: &str| {
        deployed
            .iter()
            .find(|item| text(item, "id").eq_ignore_ascii_case(id))
            .map(|item| text(item, "model").to_ascii_lowercase())
    };
    let known = model_of(first).unwrap_or_default();
    let mut others: Vec<(u8, String)> = deployed
        .iter()
        .filter(|item| text(item, "status") == "succeeded")
        .filter_map(|item| {
            let (id, model) = (text(item, "id"), text(item, "model").to_ascii_lowercase());
            let other = !id.eq_ignore_ascii_case(first) && model != known;
            other.then(|| rank(&model)).flatten().map(|rank| (rank, id))
        })
        .collect();
    others.sort();
    others.into_iter().next().map(|(_, id)| id)
}

/// Lower is better. `None` means that the model does not hold a plain text conversation.
fn rank(model: &str) -> Option<u8> {
    const OTHER_USE: [&str; 10] = [
        "embedding", "audio", "realtime", "transcribe", "tts", "image", "whisper", "codex",
        "instruct", "deep-research",
    ];
    if !model.starts_with("gpt-") || OTHER_USE.iter().any(|part| model.contains(part)) {
        return None;
    }
    // A "pro" model answers slowly and costs far more, and an alias can change its model any day.
    Some(match model {
        _ if model.contains("nano") => 3,
        _ if model.contains("-pro") || model.contains("latest") || model.contains("3.5") => 2,
        _ if model.contains("mini") => 1,
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn account(models: &[(&str, &str)]) -> Value {
        let items: Vec<Value> = models
            .iter()
            .map(|(id, model)| json!({"id": id, "model": model, "status": "succeeded"}))
            .collect();
        json!({ "data": items })
    }

    #[test]
    fn the_second_model_is_a_different_chat_model() {
        let all = account(&[
            ("search", "text-embedding-3-large"),
            ("chat", "gpt-5.4-mini"),
            ("chat-copy", "gpt-5.4-mini"),
            ("tiny", "gpt-5-nano"),
            ("small", "gpt-4.1-mini"),
            ("large", "gpt-5.4"),
        ]);
        assert_eq!(pick(&all, "chat").as_deref(), Some("large"));
        assert_eq!(pick(&all, "large").as_deref(), Some("chat"));
        let same = account(&[("search", "text-embedding-3-large"), ("a", "gpt-5.4"), ("b", "gpt-5.4")]);
        assert_eq!(pick(&same, "a"), None, "two deployments of one model are one opinion");
        assert_eq!(pick(&json!({"error": {}}), "a"), None);
        let building = json!({"data": [{"id": "new", "model": "gpt-5.4", "status": "running"}]});
        assert_eq!(pick(&building, "a"), None);
    }
}
