// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! English rule guidance: what is wrong, the recommended setting, the benefit, and how to verify.
//!
//! The rule catalog keeps this guidance in Korean only and its files are pinned by digest, so the
//! English text for the console lives in `rule_guidance_en.json`. Rules without their own text get
//! sentences built from their English title, description, and check metadata.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::{Map, Value};

use super::{utf8_truncate, BaselineRuleOutcome};

const RULE_GUIDANCE_EN_JSON: &str = include_str!("rule_guidance_en.json");

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuleGuidanceEn {
    pub(super) current_state: String,
    pub(super) recommended_config: String,
    pub(super) benefit: String,
    pub(super) verify: String,
}

pub(super) struct RuleGuidanceEnInput<'a> {
    pub(super) rule_id: &'a str,
    pub(super) title_en: &'a str,
    pub(super) description_en: &'a str,
    pub(super) resource_type: &'a str,
    pub(super) evaluated_properties: &'a str,
    pub(super) remediation_action: &'a str,
    pub(super) check_logic_ref: &'a str,
    pub(super) params: &'a Value,
    pub(super) outcome: Option<&'a BaselineRuleOutcome>,
}

/// Hand-written English guidance of one rule.
pub(super) fn rule_guidance_en(rule_id: &str) -> Option<&'static RuleGuidanceEn> {
    static TABLE: OnceLock<HashMap<String, RuleGuidanceEn>> = OnceLock::new();
    TABLE
        .get_or_init(|| serde_json::from_str(RULE_GUIDANCE_EN_JSON).unwrap_or_default())
        .get(rule_id.trim())
}

fn has_hangul(text: &str) -> bool {
    text.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

pub(super) fn build_rule_guidance_en(inp: &RuleGuidanceEnInput<'_>) -> RuleGuidanceEn {
    let mut out = rule_guidance_en(inp.rule_id)
        .cloned()
        .unwrap_or_else(|| generic_guidance_en(inp));
    if let Some(o) = inp.outcome {
        if o.violated + o.compliant + o.abstained > 0 {
            let samples = if o.sample_violated.is_empty() {
                String::new()
            } else {
                format!(" · examples: {}", o.sample_violated.join(", "))
            };
            out.current_state.push_str(&format!(
                " [Live evaluation: {} violating · {} compliant · {} on hold{samples}]",
                o.violated, o.compliant, o.abstained
            ));
        }
    }
    out
}

fn generic_guidance_en(inp: &RuleGuidanceEnInput<'_>) -> RuleGuidanceEn {
    let param = |key: &str| inp.params.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let title = match inp.title_en.trim().trim_end_matches('.') {
        t if t.is_empty() || has_hangul(t) => inp.rule_id,
        t => t,
    };
    let check = match inp.check_logic_ref.trim() {
        "" => inp.rule_id,
        c => c,
    };
    let resource = match inp.resource_type.trim() {
        "" => "The resource".to_string(),
        r => format!("The `{r}` resource"),
    };
    let props = inp.evaluated_properties.trim();
    let policy = param("azure_policy_category");
    let kube = param("kube_bench_ruleset");
    let audit = param("kube_bench_audit");

    let current_state = if !policy.is_empty() {
        format!("{resource} does not meet the Azure Policy ({policy}) requirement \"{title}\".")
    } else if !kube.is_empty() {
        format!("{resource} does not meet the CIS Kubernetes benchmark ({kube}) item \"{title}\".")
    } else {
        format!("{resource} does not meet the requirement \"{title}\".")
    };
    let recommended_config = match inp.remediation_action.trim() {
        "" => format!("Change the resource settings to meet \"{title}\"."),
        action => format!("Use `{action}` to change the resource settings to meet \"{title}\"."),
    };
    let description = inp.description_en.trim();
    let benefit = if description.is_empty() || has_hangul(description) {
        String::new()
    } else {
        utf8_truncate(description, 240)
    };
    let verify = if !audit.is_empty() {
        format!(
            "Run the check command (`{}`), then confirm that `{check}` is compliant after the next inventory collection.",
            utf8_truncate(audit, 140)
        )
    } else if !props.is_empty() {
        format!("Check `{props}` in the latest inventory snapshot and confirm that `{check}` is compliant.")
    } else {
        format!("Confirm in the next inventory snapshot that `{check}` is compliant and has no active violations.")
    };
    RuleGuidanceEn { current_state, recommended_config, benefit, verify }
}

/// Adds the English guidance fields that `obj` does not have yet.
pub(super) fn insert_missing_guidance_en(obj: &mut Map<String, Value>, guidance: RuleGuidanceEn) {
    for (key, text) in [
        ("current_state_en", guidance.current_state),
        ("recommended_config_en", guidance.recommended_config),
        ("benefit_en", guidance.benefit),
        ("verify_en", guidance.verify),
    ] {
        let missing = obj
            .get(key)
            .and_then(Value::as_str)
            .map_or(true, |v| v.trim().is_empty());
        if missing {
            obj.insert(key.to_string(), Value::String(text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::governance::{
        active_rule_guidance_ko, load_subscription_security_operational_rules,
    };
    use serde_json::json;

    fn table() -> HashMap<String, RuleGuidanceEn> {
        serde_json::from_str(RULE_GUIDANCE_EN_JSON).expect("rule_guidance_en.json must parse")
    }

    #[test]
    fn every_entry_is_complete_english_for_a_rule_that_has_korean_guidance() {
        let shield = load_subscription_security_operational_rules();
        for (id, g) in table() {
            assert!(
                active_rule_guidance_ko(&id).is_some() || shield.iter().any(|r| r.id == id),
                "{id} has no Korean counterpart"
            );
            for text in [&g.current_state, &g.recommended_config, &g.benefit, &g.verify] {
                assert!(!text.trim().is_empty() && !has_hangul(text), "{id}: {text:?}");
            }
        }
    }

    #[test]
    fn every_rule_with_korean_guidance_has_english_guidance() {
        for rule in load_subscription_security_operational_rules() {
            assert!(rule_guidance_en(&rule.id).is_some(), "{} lacks English", rule.id);
        }
        // The Korean table is a `match`, so its rule ids are read from the source.
        let src = include_str!("assessment_interviews.rs");
        let body = &src[src.find("fn active_rule_guidance_ko(").expect("table")..];
        let body = &body[..body.find("\n}\n").expect("end of table")];
        let mut seen = 0;
        for word in body.split('"').skip(1).step_by(2) {
            if active_rule_guidance_ko(word).is_some() {
                seen += 1;
                assert!(rule_guidance_en(word).is_some(), "{word} lacks English");
            }
        }
        assert!(seen >= 50, "only {seen} rule ids were found in the Korean table");
    }

    #[test]
    fn rules_without_own_text_are_described_from_their_metadata() {
        let outcome = BaselineRuleOutcome {
            violated: 2,
            compliant: 1,
            abstained: 0,
            sample_violated: vec!["vm-a".into()],
            sample_compliant: Vec::new(),
            sample_abstained: Vec::new(),
            last_updated_secs: 0,
        };
        let params = json!({"azure_policy_category": "Storage"});
        let g = build_rule_guidance_en(&RuleGuidanceEnInput {
            rule_id: "azure-policy.example",
            title_en: "Storage accounts should use private link.",
            description_en: "",
            resource_type: "object-storage",
            evaluated_properties: "",
            remediation_action: "remediate.azure-policy-managed",
            check_logic_ref: "",
            params: &params,
            outcome: Some(&outcome),
        });
        assert_eq!(
            g.current_state,
            "The `object-storage` resource does not meet the Azure Policy (Storage) requirement \
             \"Storage accounts should use private link\". \
             [Live evaluation: 2 violating · 1 compliant · 0 on hold · examples: vm-a]"
        );
        assert!(g.recommended_config.contains("`remediate.azure-policy-managed`"));
        assert!(g.benefit.is_empty(), "no description means no invented benefit");
        assert!(g.verify.contains("`azure-policy.example`"));
    }
}
