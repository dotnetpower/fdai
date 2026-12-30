// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure Policy that only reports. FDAI assigns built-in policies with an effect that never blocks and
//! never changes a resource. The page may send only the bodies of this module.

use serde_json::{json, Value};

pub(super) const NAME: &str = "fdai-audit";
pub(super) const API: &str = "2023-04-01";
pub(super) const SUFFIX: &str = "/providers/Microsoft.Authorization/policyAssignments";
/// The assignments of the subscription and of the management groups above it.
pub(super) const LIST_QUERY: &str = "$filter=atScope()";

struct Check {
    key: &'static str,
    /// The built-in policy of Azure.
    policy: &'static str,
    effect: &'static str,
    title: &'static str,
    /// The Microsoft cloud security benchmark holds the same policy.
    in_benchmark: bool,
}

const fn check(key: &'static str, policy: &'static str, effect: &'static str, title: &'static str, in_benchmark: bool) -> Check {
    Check { key, policy, effect, title, in_benchmark }
}

const CHECKS: [Check; 9] = [
    check("storage-public", "4fa4b6c0-31ca-4c0d-b10d-24b96f62a751", "Audit", "Storage account public access should be disallowed", true),
    check("storage-key", "8c6a50c6-9ffd-4ae7-986f-5fa6111f9a54", "Audit", "Storage accounts should prevent shared key access", true),
    check("kv-purge", "0b60c0b2-2dc2-4e1c-b5c9-abbed971de53", "Audit", "Key vaults should have deletion protection enabled", true),
    check("app-ftp", "871b205b-57cf-4e1e-a234-492616998bf7", "AuditIfNotExists", "App Service apps should have local authentication disabled for FTP", false),
    check("app-scm", "aede300b-d67f-480a-ae26-4b3dfb1a1fdc", "AuditIfNotExists", "App Service apps should have local authentication disabled for SCM", false),
    check("app-https", "a4af4a39-4135-47fb-b175-47fbdf85311d", "Audit", "App Service apps should only be accessible over HTTPS", true),
    check("ai-key", "71ef260a-8f18-47b7-abcb-62d0673d94dc", "Audit", "Azure AI Services resources should have key access disabled", true),
    check("sql-public", "1b8ca024-1d5c-4dec-8995-b1a932b41780", "Audit", "Public network access on Azure SQL Database should be disabled", true),
    check("pg-public", "5e1de0e3-42cb-4ebc-a86d-61d0c619ca48", "Audit", "Public network access should be disabled for PostgreSQL servers", false),
];

impl Check {
    fn name(&self) -> String {
        format!("{NAME}-{}", self.key)
    }

    fn body(&self) -> Value {
        json!({ "properties": {
            "displayName": format!("FDAI audit: {}", self.title),
            "policyDefinitionId": format!("/providers/Microsoft.Authorization/policyDefinitions/{}", self.policy),
            "enforcementMode": "Default",
            "parameters": { "effect": { "value": self.effect } },
            "metadata": { "assignedBy": "FDAI Console" }
        } })
    }
}

pub(super) fn checks() -> Value {
    CHECKS.iter().map(|c| json!({ "key": c.key, "name": c.name(), "in_benchmark": c.in_benchmark, "body": c.body() })).collect()
}

pub(super) fn is_check(key: &str) -> bool {
    CHECKS.iter().any(|c| c.key == key)
}

/// Whether a request reads the assignments of a planned subscription, or makes or removes one of FDAI.
pub(super) fn allowed(targets: &[Value], method: &str, path: &str, body: &Value) -> bool {
    let Some(rest) = targets.iter().find_map(|t| path.strip_prefix(t["path"].as_str()?)) else {
        return false;
    };
    if rest.is_empty() {
        return method == "GET";
    }
    let ours = rest.strip_prefix('/').and_then(|name| CHECKS.iter().find(|c| c.name() == name));
    ours.is_some_and(|check| match method {
        "GET" | "DELETE" => true,
        "PUT" => *body == check.body(),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_policies_that_report_can_be_assigned() {
        let base = format!("/subscriptions/00000000-0000-0000-0000-000000000001{SUFFIX}");
        let targets = [json!({ "path": base })];
        let ours = format!("{base}/fdai-audit-kv-purge");
        let good = CHECKS[2].body();
        for check in &CHECKS {
            assert!(["Audit", "AuditIfNotExists"].contains(&check.effect) && check.name().len() <= 64, "{}", check.key);
            assert!(allowed(&targets, "PUT", &format!("{base}/{}", check.name()), &check.body()));
        }
        assert!(allowed(&targets, "GET", &base, &Value::Null) && allowed(&targets, "DELETE", &ours, &Value::Null));

        let changed = |pointer: &str, value: Value| {
            let mut body = good.clone();
            *body.pointer_mut(pointer).unwrap() = value;
            body
        };
        for (method, path, body) in [
            ("PUT", ours.clone(), changed("/properties/parameters/effect/value", json!("Deny"))),
            ("PUT", ours.clone(), changed("/properties/policyDefinitionId", json!("/providers/Microsoft.Authorization/policyDefinitions/x"))),
            ("PUT", ours.clone(), changed("/properties/parameters", json!({}))),
            ("PUT", format!("{base}/fdai-audit-app-ftp"), good.clone()),
            ("PUT", format!("{base}/theirs"), good.clone()),
            ("PUT", ours.replace("0001/", "0002/"), good.clone()),
            ("DELETE", format!("{base}/theirs"), Value::Null),
            ("DELETE", format!("{ours}-2"), Value::Null),
            ("DELETE", base.clone(), Value::Null),
        ] {
            assert!(!allowed(&targets, method, &path, &body), "{method} {path} {body}");
        }
    }
}
