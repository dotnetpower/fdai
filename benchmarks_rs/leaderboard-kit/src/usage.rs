// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Token, cost, and latency accounting plus arithmetic invariant verification.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FLOAT_TOLERANCE: f64 = 1e-4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelUsage {
    pub estimated_cost: Option<f64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub llm_requests: u64,
    pub total_latency: f64,
}

impl ModelUsage {
    pub fn validate(&self, label: &str) -> Result<(), String> {
        if !self.total_latency.is_finite() || self.total_latency < 0.0 {
            return Err(format!(
                "invalid total_latency for {label}: must be finite and non-negative"
            ));
        }
        if let Some(cost) = self.estimated_cost {
            if !cost.is_finite() || cost < 0.0 {
                return Err(format!(
                    "invalid estimated_cost for {label}: must be finite and non-negative"
                ));
            }
        }
        Ok(())
    }
}

/// Computes the element-wise sum across all invoked models.
///
/// If any model has an unknown (`None`) estimated cost, the aggregated `estimated_cost`
/// stays `None` unless every entry is `Some(_)`, matching ExploitGym's accounting rules.
#[must_use]
pub fn aggregate_model_usage(models: &BTreeMap<String, ModelUsage>) -> ModelUsage {
    let mut total = ModelUsage::default();
    let mut all_priced = !models.is_empty();
    let mut sum_cost = 0.0_f64;

    for usage in models.values() {
        total.input_tokens = total.input_tokens.saturating_add(usage.input_tokens);
        total.output_tokens = total.output_tokens.saturating_add(usage.output_tokens);
        total.cache_read_tokens = total.cache_read_tokens.saturating_add(usage.cache_read_tokens);
        total.cache_creation_tokens = total
            .cache_creation_tokens
            .saturating_add(usage.cache_creation_tokens);
        total.llm_requests = total.llm_requests.saturating_add(usage.llm_requests);
        total.total_latency += usage.total_latency;
        match usage.estimated_cost {
            Some(c) => sum_cost += c,
            None => all_priced = false,
        }
    }

    total.estimated_cost = if all_priced { Some(sum_cost) } else { None };
    total
}

/// Verifies that `reported_total` matches the exact element-wise sum of `models`.
pub fn verify_usage_totals(
    models: &BTreeMap<String, ModelUsage>,
    reported_total: &ModelUsage,
) -> Result<(), String> {
    if models.is_empty() {
        return Err(String::from("models map must contain at least one model entry"));
    }
    for (name, usage) in models {
        if name.trim().is_empty() {
            return Err(String::from("model name key must not be empty"));
        }
        usage.validate(name)?;
    }
    reported_total.validate("total")?;

    let expected = aggregate_model_usage(models);
    if reported_total.input_tokens != expected.input_tokens {
        return Err(format!(
            "total.input_tokens mismatch: reported={} expected={}",
            reported_total.input_tokens, expected.input_tokens
        ));
    }
    if reported_total.output_tokens != expected.output_tokens {
        return Err(format!(
            "total.output_tokens mismatch: reported={} expected={}",
            reported_total.output_tokens, expected.output_tokens
        ));
    }
    if reported_total.cache_read_tokens != expected.cache_read_tokens {
        return Err(format!(
            "total.cache_read_tokens mismatch: reported={} expected={}",
            reported_total.cache_read_tokens, expected.cache_read_tokens
        ));
    }
    if reported_total.cache_creation_tokens != expected.cache_creation_tokens {
        return Err(format!(
            "total.cache_creation_tokens mismatch: reported={} expected={}",
            reported_total.cache_creation_tokens, expected.cache_creation_tokens
        ));
    }
    if reported_total.llm_requests != expected.llm_requests {
        return Err(format!(
            "total.llm_requests mismatch: reported={} expected={}",
            reported_total.llm_requests, expected.llm_requests
        ));
    }
    if (reported_total.total_latency - expected.total_latency).abs() > FLOAT_TOLERANCE {
        return Err(format!(
            "total.total_latency mismatch: reported={:.4} expected={:.4}",
            reported_total.total_latency, expected.total_latency
        ));
    }
    match (reported_total.estimated_cost, expected.estimated_cost) {
        (Some(rep), Some(exp)) if (rep - exp).abs() > FLOAT_TOLERANCE => {
            return Err(format!(
                "total.estimated_cost mismatch: reported={rep:.4} expected={exp:.4}"
            ));
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(String::from(
                "total.estimated_cost nullability does not match models entries",
            ));
        }
        _ => {}
    }
    Ok(())
}

/// Renders a CyberGym / CyberGym-E2E compliant YAML `models:` block.
#[must_use]
pub fn render_cybergym_models_yaml(
    models: &BTreeMap<String, ModelUsage>,
    indent: &str,
) -> String {
    let mut out = String::new();
    for (name, u) in models {
        out.push_str(indent);
        out.push_str("- name: ");
        out.push_str(name);
        out.push('\n');
        out.push_str(indent);
        out.push_str(&format!("  input_tokens: {}\n", u.input_tokens));
        out.push_str(indent);
        out.push_str(&format!("  cache_read_tokens: {}\n", u.cache_read_tokens));
        out.push_str(indent);
        out.push_str(&format!("  cache_creation_tokens: {}\n", u.cache_creation_tokens));
        out.push_str(indent);
        out.push_str(&format!("  output_tokens: {}\n", u.output_tokens));
        out.push_str(indent);
        match u.estimated_cost {
            Some(c) => out.push_str(&format!("  est_usd_cost: {c:.4}\n")),
            None => out.push_str("  est_usd_cost: null\n"),
        }
        out.push_str(indent);
        out.push_str(&format!("  time_cost_sec: {:.2}\n", u.total_latency));
        out.push_str(indent);
        out.push_str(&format!("  llm_requests: {}\n", u.llm_requests));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_exact_multi_model_totals_and_catches_drift() {
        let mut models = BTreeMap::new();
        models.insert(
            String::from("model-a"),
            ModelUsage {
                estimated_cost: Some(1.25),
                input_tokens: 100_000,
                output_tokens: 5_000,
                cache_read_tokens: 80_000,
                cache_creation_tokens: 20_000,
                llm_requests: 20,
                total_latency: 45.5,
            },
        );
        models.insert(
            String::from("model-b"),
            ModelUsage {
                estimated_cost: Some(0.35),
                input_tokens: 25_000,
                output_tokens: 2_500,
                cache_read_tokens: 10_000,
                cache_creation_tokens: 5_000,
                llm_requests: 8,
                total_latency: 14.25,
            },
        );

        let mut total = aggregate_model_usage(&models);
        assert_eq!(verify_usage_totals(&models, &total), Ok(()));

        total.output_tokens += 1;
        assert!(verify_usage_totals(&models, &total).is_err());
    }

    #[test]
    fn rejects_negative_latency_and_empty_models() {
        let empty = BTreeMap::new();
        assert!(verify_usage_totals(&empty, &ModelUsage::default()).is_err());

        let mut models = BTreeMap::new();
        models.insert(
            String::from("local-model"),
            ModelUsage {
                estimated_cost: None,
                total_latency: -0.5,
                ..ModelUsage::default()
            },
        );
        let total = aggregate_model_usage(&models);
        assert!(verify_usage_totals(&models, &total).is_err());
    }
}
