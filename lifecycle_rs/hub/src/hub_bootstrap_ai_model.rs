// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether an FDAI Console installation may create an Azure OpenAI account for Lifecycle Hub `/setup`.
//!
//! The installer always uses an account that already has a chat model first. The rules live in
//! `scripts/deployment/azure/deploy-console-azure.sh`; this module only carries the operator's choice.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::hub_bootstrap_naming::PlannedResourceName;
use crate::hub_bootstrap_whitelist::{find_planned, rule_row, NetworkWhitelistInput};

/// The default equals the installer default, so a checkpoint saved before this field existed
/// resumes with the same behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiModelMode {
    /// Create an account and one chat model when no usable one exists.
    #[default]
    Auto,
    /// Never create an account.
    Existing,
}

impl AiModelMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Existing => "existing",
        }
    }

    /// Reads `ai_model`. Returns `None` when the request does not name it.
    pub fn from_payload(payload: &Map<String, Value>) -> Result<Option<Self>, &'static str> {
        match payload.get("ai_model") {
            None | Some(Value::Null) => Ok(None),
            Some(value) => match value.as_str().map(str::trim) {
                Some("auto") => Ok(Some(Self::Auto)),
                Some("existing") => Ok(Some(Self::Existing)),
                _ => Err("invalid_ai_model"),
            },
        }
    }

    /// Reads the choice back from a reviewed target. A missing or unknown value keeps `fallback`.
    #[must_use]
    pub fn from_review_target(target: Option<&Value>, fallback: Self) -> Self {
        target
            .and_then(Value::as_object)
            .and_then(|map| Self::from_payload(map).ok().flatten())
            .unwrap_or(fallback)
    }

    /// Command-line options for `deploy-console-azure.sh`.
    #[must_use]
    pub fn cli_args(self) -> [String; 2] {
        [String::from("--ai-model"), self.as_str().to_string()]
    }

    /// Text appended to the equivalent CLI command.
    #[must_use]
    pub fn cli_suffix(self) -> String {
        format!(" --ai-model {}", self.as_str())
    }

    /// One-line plan summary.
    #[must_use]
    pub fn plan_summary(self) -> String {
        String::from(match self {
            Self::Auto => "AI model: use an existing Azure OpenAI account, otherwise create one with a chat model (billed per token; requests can be processed in any Azure region)",
            Self::Existing => "AI model: use an existing Azure OpenAI account only",
        })
    }

    /// Removes the AI resources from the planned names when the installation may not create them.
    pub fn filter_planned(self, planned: &mut Vec<PlannedResourceName>) {
        if self == Self::Existing {
            planned.retain(|row| !matches!(row.key.as_str(), "ai_account" | "pe_ai"));
        }
    }
}

/// Adds the Private Endpoint and the allow-list rule of the AI account that the installation can create.
/// There are none in the public mode, or when the operator turned the creation off.
pub(crate) fn push_network_rows(
    input: &NetworkWhitelistInput<'_>,
    pe_subnet: (&str, &str),
    dns_rg: &str,
    app_source: (&str, &str),
    private_endpoints: &mut Vec<Value>,
    rules: &mut Vec<Value>,
) {
    let ai_account = find_planned(input.planned_resources, "ai_account");
    if let (Some(account), Some(pe_name)) = (ai_account, find_planned(input.planned_resources, "pe_ai")) {
        let account_fqdn = format!("{account}-<hash>.openai.azure.com");
        let pe_act = input.actuals.and_then(|a| a.private_endpoints.get("pe_ai"));
        let assigned_ips = pe_act.map(|p| p.ips.clone()).unwrap_or_default();
        let ip_disp = if assigned_ips.is_empty() {
            format!("{} (1 private IP)", pe_subnet.1)
        } else {
            assigned_ips.join(", ")
        };
        private_endpoints.push(json!({
            "key": "pe_ai",
            "kind": "private-endpoint",
            "pe_name": pe_name,
            "psc_name": format!("psc-{account}-ai"),
            "target_resource": account,
            "target_type": "Azure OpenAI (AI chat model, only if the installation creates it)",
            "target_type_ko": "Azure OpenAI (AI 채팅 모델, 설치하면서 만들 때만)",
            "group_id": "account",
            "subnet_name": pe_subnet.0,
            "subnet_cidr": pe_subnet.1,
            "ip_count": 1,
            "assigned_ips": assigned_ips,
            "dns_zone": "privatelink.openai.azure.com",
            "dns_rg": dns_rg,
            "fqdns": [account_fqdn.clone()],
            "ports": "TCP 443",
            "public_access_disabled": true,
        }));
        rules.push(rule_row(
            "pe-ai",
            "internal",
            "runtime-pe",
            app_source.0,
            app_source.1,
            &format!("{pe_name} -> {account}"),
            "AI chat model calls by managed identity over Private Endpoint",
            "관리 ID로 AI 채팅 모델 호출 (Private Endpoint 경유)",
            vec![account_fqdn],
            &ip_disp,
            "VirtualNetwork",
            "TCP 443",
            "optional",
            if pe_act.is_some() { "observed" } else { "dynamic-at-deploy" },
            "Only when the installation creates the AI account. Public access and API keys are off.",
            "설치하면서 AI 계정을 만들 때만 사용합니다. Public 접근과 API 키는 꺼져 있습니다.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_is_read_strictly_and_defaults_to_the_installer_default() {
        let read = |v: Value| AiModelMode::from_payload(v.as_object().unwrap());
        assert_eq!(read(json!({})), Ok(None));
        assert_eq!(read(json!({"ai_model": null})), Ok(None));
        assert_eq!(read(json!({"ai_model": "auto"})), Ok(Some(AiModelMode::Auto)));
        assert_eq!(read(json!({"ai_model": "existing"})), Ok(Some(AiModelMode::Existing)));
        for bad in [json!("off"), json!(""), json!("auto --yes"), json!(true)] {
            assert_eq!(read(json!({"ai_model": bad})), Err("invalid_ai_model"));
        }
        assert_eq!(AiModelMode::default().cli_args(), ["--ai-model", "auto"]);
        let target = json!({"ai_model": "existing"});
        assert_eq!(AiModelMode::from_review_target(Some(&target), AiModelMode::Auto), AiModelMode::Existing);
        assert_eq!(AiModelMode::from_review_target(None, AiModelMode::Existing), AiModelMode::Existing);
    }
}
