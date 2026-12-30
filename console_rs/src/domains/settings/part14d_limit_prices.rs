// Copyright (c) FDAI contributors.
// Licensed under the Business Source License 1.1. See LICENSE in the repository root.

//! The price at which each model in use counts against the money limits.

use super::*;
use fdai_adapter_cloud::billed_model::BilledModel;
use fdai_adapter_cloud::{AzureOpenAiConfig, KeylessAzureAdapter};
use fdai_contracts::runtime_settings;
use fdai_domain_core::llm_guardrails::ModelPricingCatalog;

/// The deployments that the services call, each with its uses.
fn in_use(payload: &Value) -> Vec<(AzureOpenAiConfig, Vec<&'static str>)> {
    let mut found: Vec<(AzureOpenAiConfig, Vec<&'static str>)> = Vec::new();
    let mut add = |cfg: AzureOpenAiConfig, role: &'static str| {
        let same = |c: &AzureOpenAiConfig| {
            c.deployment.eq_ignore_ascii_case(&cfg.deployment)
                && c.endpoint.trim_end_matches('/').eq_ignore_ascii_case(cfg.endpoint.trim_end_matches('/'))
        };
        match found.iter_mut().find(|(c, _)| same(c)) {
            Some((_, roles)) if roles.contains(&role) => {}
            Some((_, roles)) => roles.push(role),
            None => found.push((cfg, vec![role])),
        }
    };
    for profile in ["t1.standard", "t1.fast", "t1.precise"] {
        if let Some(cfg) = AzureOpenAiConfig::from_env_for_profile(profile) {
            add(cfg, "t1.narrator");
        }
    }
    let Some(base) = AzureOpenAiConfig::from_env() else {
        return found;
    };
    let setting = |name: &str| runtime_settings::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    for (deployment, endpoint, role) in [
        ("FDAI_DELIBERATION_FRONTIER_DEPLOYMENT", "FDAI_DELIBERATION_FRONTIER_ENDPOINT", "t2.reasoner.primary"),
        ("FDAI_DELIBERATION_REASONER_DEPLOYMENT", "", "t2.reasoner.primary"),
        ("FDAI_DELIBERATION_CRITIC_DEPLOYMENT", "FDAI_DELIBERATION_CRITIC_ENDPOINT", "t2.reasoner.secondary"),
    ] {
        if let Some(deployment) = setting(deployment) {
            let endpoint = setting(endpoint).unwrap_or_else(|| base.endpoint.clone());
            add(AzureOpenAiConfig { deployment, endpoint, ..base.clone() }, role);
        }
    }
    if setting("FDAI_DELIBERATION_FRONTIER_DEPLOYMENT").is_none() {
        if let Some(cfg) = AzureOpenAiConfig::from_env_for_profile("t2.reasoning") {
            add(cfg, "t2.reasoner.primary");
        }
    }
    // The Core also analyzes with the deep models that the installation connected.
    for item in payload.get("capabilities").and_then(Value::as_array).into_iter().flatten() {
        let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or("").trim();
        if text("name").starts_with("t2") && text("status") == "resolved" && !text("deployment_name").is_empty() {
            add(AzureOpenAiConfig { deployment: text("deployment_name").to_string(), ..base.clone() }, "t2.reasoner.primary");
        }
    }
    found
}

fn row(billed: &BilledModel, cfg: &AzureOpenAiConfig, roles: &[&str]) -> Value {
    let rates = ModelPricingCatalog::limit_rates(billed.priced_as(), None);
    // Micro-dollars for 1,000 tokens are thousandths of a dollar for a million.
    let per_million = |rate: u64| rate as f64 / 1_000.0;
    json!({
        "deployment": cfg.deployment,
        "model": billed.actual(),
        "basis": billed.basis().as_str(),
        "roles": roles,
        "input_usd_per_million": per_million(rates.input_microusd_per_1k),
        "output_usd_per_million": per_million(rates.output_microusd_per_1k),
    })
}

/// The registration already read the model from Azure. It helps when the account cannot be read now.
fn registered_model<'a>(payload: &'a Value, cfg: &AzureOpenAiConfig) -> Option<&'a str> {
    let text = |record: &'a Value, key: &str| record.get(key).and_then(Value::as_str).unwrap_or("").trim();
    payload.get("custom_deployments")?.as_array()?.iter().find_map(|record| {
        let same = text(record, "deployment_name").eq_ignore_ascii_case(&cfg.deployment)
            && text(record, "endpoint").trim_end_matches('/').eq_ignore_ascii_case(cfg.endpoint.trim_end_matches('/'));
        Some(text(record, "family")).filter(|family| same && !family.is_empty())
    })
}

pub(super) async fn add_limit_prices(payload: &mut Value) {
    let adapter = KeylessAzureAdapter::try_new(None).ok();
    let mut rows = Vec::new();
    for (cfg, roles) in in_use(payload) {
        let mut billed = match &adapter {
            Some(adapter) => adapter.billed_model(&cfg).await,
            None => BilledModel::of(&cfg),
        };
        if billed.actual().is_none() {
            if let Some(model) = registered_model(payload, &cfg) {
                billed.learn(model);
            }
        }
        rows.push(row(&billed, &cfg, &roles));
    }
    if let Some(payload) = payload.as_object_mut() {
        payload.insert(String::from("limit_prices"), json!(rows));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_that_nobody_knows_is_shown_at_the_highest_price() {
        let cfg = AzureOpenAiConfig {
            endpoint: String::from("https://limit-price.example"),
            deployment: String::from("main-chat"),
            api_version: String::from("2024-10-21"),
            token_endpoint_override: None,
        };
        let mut billed = BilledModel::of(&cfg);
        let shown = row(&billed, &cfg, &["t1.narrator"]);
        assert_eq!((&shown["basis"], &shown["model"]), (&json!("highest"), &Value::Null));
        assert_eq!((&shown["input_usd_per_million"], &shown["output_usd_per_million"]), (&json!(15.0), &json!(75.0)));

        let payload = json!({"custom_deployments": [
            {"deployment_name": "main-chat", "endpoint": "https://other.example", "family": "gpt-4.1"},
            {"deployment_name": "Main-Chat", "endpoint": "https://limit-price.example/", "family": "gpt-6-luna"}
        ]});
        billed.learn(registered_model(&payload, &cfg).expect("the registered model"));
        let shown = row(&billed, &cfg, &["t1.narrator"]);
        assert_eq!((&shown["basis"], &shown["model"]), (&json!("azure"), &json!("gpt-6-luna")));
        assert_eq!(shown["input_usd_per_million"], json!(0.25));
    }
}
