// Copyright (c) FDAI contributors.
// Licensed under the Business Source License 1.1. See LICENSE in the repository root.

//! Which model a deployment really runs, so that its use counts at the right price.
//!
//! A deployment can have any name. The account lists the model of each deployment, and every answer names
//! the model that wrote it. Until one of both is known, only the name of the deployment is left.

use crate::{AzureOpenAiConfig, KeylessAzureAdapter};
use fdai_domain_core::llm_guardrails::ModelPricingCatalog;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// A chat waits no longer than this for the list. The answer names the model anyway.
const LIST_WAIT: Duration = Duration::from_secs(3);
/// An account that did not answer is not asked again before this time.
const NEXT_TRY: Duration = Duration::from_secs(600);
const MAX_KNOWN: usize = 2_048;

type Key = (String, String);

fn known() -> &'static Mutex<HashMap<Key, String>> {
    static KNOWN: OnceLock<Mutex<HashMap<Key, String>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default)
}

/// When each account was asked last. The lock also keeps calls that start together from asking twice.
fn asked() -> &'static tokio::sync::Mutex<HashMap<String, Instant>> {
    static ASKED: OnceLock<tokio::sync::Mutex<HashMap<String, Instant>>> = OnceLock::new();
    ASKED.get_or_init(tokio::sync::Mutex::default)
}

/// Where the price of a deployment comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceBasis {
    /// Azure named the model.
    Azure,
    /// Only the name of the deployment tells the model.
    Name,
    /// The model or its price is unknown, so the highest price counts.
    Highest,
}

impl PriceBasis {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Azure => "azure",
            Self::Name => "name",
            Self::Highest => "highest",
        }
    }
}

/// A deployment and the model that Azure named for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BilledModel {
    key: Key,
    deployment: String,
    model: Option<String>,
}

impl BilledModel {
    /// What is known without asking Azure.
    #[must_use]
    pub fn of(cfg: &AzureOpenAiConfig) -> Self {
        let endpoint = cfg.endpoint.trim().trim_end_matches('/').to_ascii_lowercase();
        let key = (endpoint, cfg.deployment.trim().to_ascii_lowercase());
        let model = known().lock().unwrap_or_else(PoisonError::into_inner).get(&key).cloned();
        Self { key, deployment: cfg.deployment.clone(), model }
    }

    /// The model that Azure named, or `None`.
    #[must_use]
    pub fn actual(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// The name that decides the price.
    #[must_use]
    pub fn priced_as(&self) -> &str {
        self.model.as_deref().unwrap_or(&self.deployment)
    }

    #[must_use]
    pub fn basis(&self) -> PriceBasis {
        if ModelPricingCatalog::limit_rates(self.priced_as(), None).unpriced_model_warning {
            PriceBasis::Highest
        } else if self.model.is_some() {
            PriceBasis::Azure
        } else {
            PriceBasis::Name
        }
    }

    /// Azure named the model of this deployment. The latest word counts, because a deployment can change its model.
    pub fn learn(&mut self, model: &str) {
        let model = model.trim();
        if model.is_empty() || self.model.as_deref() == Some(model) {
            return;
        }
        self.model = Some(model.to_string());
        remember(self.key.clone(), model);
    }
}

fn remember(key: Key, model: &str) {
    let mut known = known().lock().unwrap_or_else(PoisonError::into_inner);
    if known.len() < MAX_KNOWN || known.contains_key(&key) {
        known.insert(key, model.to_string());
    }
}

/// The deployments of an account with their models.
fn models_in(list: &Value) -> Vec<(String, String)> {
    let text = |item: &Value, field: &str| item[field].as_str().unwrap_or("").trim().to_string();
    list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| (text(item, "id").to_ascii_lowercase(), text(item, "model")))
        .filter(|(id, model)| !id.is_empty() && !model.is_empty())
        .collect()
}

impl KeylessAzureAdapter {
    /// The model of a deployment. Asks the account once when no answer named the model yet.
    pub async fn billed_model(&self, cfg: &AzureOpenAiConfig) -> BilledModel {
        let billed = BilledModel::of(cfg);
        // A plain local address is a test server, not an Azure account.
        if billed.model.is_some() || !billed.key.0.starts_with("https://") {
            return billed;
        }
        let account = billed.key.0.clone();
        let mut asked = asked().lock().await;
        if asked.get(&account).is_none_or(|at| at.elapsed() >= NEXT_TRY) {
            if let Ok(Ok(list)) = tokio::time::timeout(LIST_WAIT, self.deployment_list(cfg)).await {
                for (id, model) in models_in(&list) {
                    remember((account.clone(), id), &model);
                }
            }
            asked.insert(account, Instant::now());
        }
        drop(asked);
        BilledModel::of(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg(endpoint: &str, deployment: &str) -> AzureOpenAiConfig {
        AzureOpenAiConfig {
            endpoint: endpoint.to_string(),
            deployment: deployment.to_string(),
            api_version: String::from("2024-10-21"),
            token_endpoint_override: None,
        }
    }

    #[test]
    fn the_model_that_azure_named_decides_the_price_and_not_the_name() {
        let hidden = cfg("https://one.example/", "main-chat");
        let mut billed = BilledModel::of(&hidden);
        assert_eq!(billed.basis(), PriceBasis::Highest, "a name without a model counts as the most expensive");
        billed.learn("gpt-6-luna-2026-09-22");
        assert_eq!(billed.basis(), PriceBasis::Azure);
        let again = BilledModel::of(&cfg("https://ONE.example", "Main-Chat"));
        assert_eq!(again.actual(), Some("gpt-6-luna-2026-09-22"));
        let elsewhere = BilledModel::of(&cfg("https://two.example", "main-chat"));
        assert_eq!(elsewhere.actual(), None, "another account can use the same name for another model");

        let mut wrong = BilledModel::of(&cfg("https://one.example", "gpt-4.1-mini"));
        assert_eq!(wrong.basis(), PriceBasis::Name);
        wrong.learn("");
        assert_eq!(wrong.actual(), None);
        wrong.learn("claude-opus-4");
        assert_eq!(BilledModel::of(&cfg("https://one.example", "gpt-4.1-mini")).priced_as(), "claude-opus-4");
        wrong.learn("a-model-of-next-year");
        assert_eq!(wrong.basis(), PriceBasis::Highest, "a known model without a price counts as the most expensive");
    }

    /// The installation names a deployment after its model, so its price is right without the list of Azure.
    #[test]
    fn a_deployment_of_the_installation_has_its_price_without_the_list() {
        for model in ["gpt-6-luna", "gpt-5.6-luna", "gpt-5.4-nano", "gpt-5.4-mini", "gpt-4.1-mini", "gpt-4.1-nano", "gpt-4o-mini", "gpt-6-sol", "gpt-5.6-sol", "gpt-5.4"] {
            let billed = BilledModel::of(&cfg("https://unread.example", &format!("fdai-t1-{model}")));
            assert_eq!(billed.basis(), PriceBasis::Name, "{model}");
            let price = |name: &str| ModelPricingCatalog::limit_rates(name, None);
            assert_eq!(price(billed.priced_as()), price(model), "{model}");
        }
    }

    #[test]
    fn the_list_of_an_account_gives_each_model() {
        let list = json!({"data": [
            {"id": "Main-Chat", "model": "gpt-6-luna", "status": "succeeded"},
            {"id": "broken"}
        ]});
        assert_eq!(models_in(&list), [(String::from("main-chat"), String::from("gpt-6-luna"))]);
        assert!(models_in(&json!({"error": {}})).is_empty());
    }
}
