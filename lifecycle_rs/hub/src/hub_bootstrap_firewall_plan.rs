// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Completes the network plan so that one firewall request is enough.
//!
//! The rows for the product come from `fdai_contracts::firewall_needs`, the list that a repository
//! check compares with the code. This module adds what the resource rows do not know: the computers
//! of the people, the tools of the installing computer, the time when each row is needed, and the
//! features that the operator can choose before asking for the openings.

use fdai_contracts::firewall_needs::{FirewallFeature, FEATURES, GROUPS};
use serde_json::{json, Value};

use crate::hub_bootstrap_whitelist::rule_row;

const AI_MODELS: &str = "ai-models";

/// Rows that the network diagram looks up keep their own id.
fn row_id(feature: &FirewallFeature) -> String {
    match feature.id {
        AI_MODELS => String::from("optional-ai-provider"),
        "application-insights" => String::from("runtime-app-insights-ingestion"),
        id => format!("feature-{id}"),
    }
}

/// One row for each feature that a person can switch on.
pub(crate) fn feature_rules(source_en: &str, source_ko: &str) -> Vec<Value> {
    let notes = |own: &str, alternative: &str| {
        [own, alternative].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ")
    };
    FEATURES
        .iter()
        .map(|f| {
            let mut row = rule_row(
                &row_id(f),
                "outbound",
                "runtime-outbound",
                source_en,
                source_ko,
                f.name.1,
                f.purpose.1,
                f.purpose.0,
                f.hosts.iter().map(|host| host.to_string()).collect(),
                "Public Internet (dynamic IPs)",
                "Internet",
                f.ports,
                "optional",
                if f.own_address.1.is_empty() { "deterministic" } else { "dynamic-at-deploy" },
                &notes(f.own_address.1, f.alternative.1),
                &notes(f.own_address.0, f.alternative.0),
            );
            row["feature"] = json!(f.id);
            row["target_resource_ko"] = json!(f.name.0);
            row
        })
        .collect()
}

/// Addresses that a running Console needs and that the installation itself does not use.
const OPERATION_HOSTS: &[&str] = &["api.loganalytics.io", "login.microsoft.com", "sts.windows.net"];

/// Addresses that the network test tries besides the ones of the installation, so that a closed one
/// is known before the installation. A wildcard names no single server, so it cannot be tested.
/// An unknown feature is an error.
pub(crate) fn test_hosts(features: &[&str]) -> Result<Vec<&'static str>, &'static str> {
    let mut hosts = OPERATION_HOSTS.to_vec();
    for id in features {
        let feature = fdai_contracts::firewall_needs::feature(id).ok_or("unknown_firewall_feature")?;
        if feature.ports == "TCP 443" {
            hosts.extend(feature.hosts.iter().filter(|host| !host.contains('*')));
        }
    }
    hosts.sort_unstable();
    hosts.dedup();
    Ok(hosts)
}

/// Connections of the people and of the installing computer, which belong to no Azure resource.
fn people_rules(public_cloud: bool) -> Vec<Value> {
    if !public_cloud {
        return Vec::new();
    }
    vec![
        rule_row(
            "browser-sign-in",
            "outbound",
            "browser",
            "User computers and the installing computer",
            "사용자 PC와 설치하는 컴퓨터",
            "Microsoft sign-in page",
            "Sign in to the Console, and to Azure with az login",
            "콘솔 로그인과 az login",
            [
                "login.microsoftonline.com",
                "login.microsoft.com",
                "login.live.com",
                "*.msauth.net",
                "*.msftauth.net",
            ]
            .map(String::from)
            .to_vec(),
            "Microsoft Entra global IPs",
            "AzureActiveDirectory, AzureFrontDoor.Frontend",
            "TCP 443",
            "always-on",
            "deterministic",
            "Usually open already where Microsoft 365 is used. When az login cannot open the page on the installing computer, az login --use-device-code signs in from another computer, if your company allows it.",
            "Microsoft 365를 쓰는 회사는 대개 이미 열려 있습니다. 설치하는 컴퓨터에서 로그인 화면이 열리지 않으면, 회사 정책이 허용할 때 az login --use-device-code로 다른 PC에서 로그인할 수 있습니다.",
        ),
        rule_row(
            "deploy-host-tools",
            "outbound",
            "deploy-host",
            "Deploy host (fdai-hub / Jumpbox)",
            "배포 호스트 (fdai-hub / Jumpbox)",
            "Azure CLI extension",
            "Download the containerapp extension of the Azure CLI",
            "Azure CLI의 containerapp 확장 내려받기",
            vec![String::from("aka.ms"), String::from("azcliprod.blob.core.windows.net")],
            "Microsoft Cloud IPs",
            "Internet",
            "TCP 443",
            "deploy-only",
            "deterministic",
            "Not needed when the extension is installed already.",
            "확장이 이미 설치되어 있으면 필요 없습니다.",
        ),
    ]
}

/// When a row is needed: during the installation, while FDAI runs, or for an update.
fn phases(id: &str) -> &'static [&'static str] {
    match id {
        "hub-deploy-host" | "deploy-host-arm-entra" | "deploy-host-release-hub" | "deploy-host-tools"
        | "aks-deploy-api-server" | "deploy-pgvector-fallback" | "managed-pg-deploy-host" => &["install", "update"],
        "runtime-arm-monitor" | "runtime-ampls-private-link" | "optional-nat-gateway-fixed-egress"
        | "optional-lifecycle-agent-hub" => &["operate"],
        _ => &["install", "operate", "update"],
    }
}

/// Adds the rows and fields of this module to the plan of the resources.
pub(crate) fn complete(mut plan: Value, private: bool, public_cloud: bool) -> Value {
    let console = plan["install_target"] != "lifecycle-hub";
    if let Some(rules) = plan["rules"].as_array_mut() {
        rules.extend(people_rules(public_cloud));
        for rule in rules {
            let when = if rule["feature"].is_string() { &["operate"][..] } else { phases(rule["id"].as_str().unwrap_or("")) };
            rule["phases"] = json!(when);
        }
    }
    let features: Vec<Value> = FEATURES
        .iter()
        .filter(|_| console)
        .map(|f| {
            json!({
                "id": f.id,
                "rule": row_id(f),
                "group": f.group,
                "name": f.name.1, "name_ko": f.name.0,
                "purpose": f.purpose.1, "purpose_ko": f.purpose.0,
                // A public installation reaches the AI account that it creates over its public address.
                "default_on": f.default_on || (f.id == AI_MODELS && !private),
                "own_address": f.own_address.1, "own_address_ko": f.own_address.0,
                "alternative": f.alternative.1, "alternative_ko": f.alternative.0,
                "inbound": f.inbound.1, "inbound_ko": f.inbound.0,
            })
        })
        .collect();
    plan["features"] = json!(features);
    plan["feature_groups"] =
        json!(GROUPS.iter().map(|(id, name)| json!({"id": id, "name": name.1, "name_ko": name.0})).collect::<Vec<_>>());
    plan
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::hub_bootstrap_whitelist::tests::make_manifest;
    use fdai_contracts::firewall_needs::{covers, REQUIRED_HOSTS};
    use fdai_contracts::outbound_addresses::OUTBOUND_ADDRESSES;
    use std::collections::BTreeSet;

    fn outbound_hosts(plan: &Value) -> Vec<String> {
        let rules = plan["rules"].as_array().unwrap();
        rules
            .iter()
            .filter(|r| r["direction"] == "outbound")
            .flat_map(|r| r["fqdns"].as_array().unwrap())
            .filter_map(|h| h.as_str().map(str::to_string))
            .collect()
    }

    #[test]
    fn every_address_that_the_running_product_tests_is_on_the_list() {
        for (rt, db) in [("container-apps", "postgres-aca"), ("aks", "postgres-aks")] {
            for mode in ["public", "private-backends", "full-private"] {
                let listed = outbound_hosts(&make_manifest("console", rt, db, mode, None, None));
                for host in OUTBOUND_ADDRESSES.iter().map(|a| a.host).filter(|h| !h.is_empty()) {
                    assert!(listed.iter().any(|l| covers(l, host)), "{host} is missing for {rt} {mode}");
                }
            }
        }
    }

    /// `REQUIRED_HOSTS` satisfies the repository check, so each entry must reach the request too.
    #[test]
    fn every_required_host_of_the_shared_list_has_a_row() {
        let mut listed = Vec::new();
        for (rt, db) in [("container-apps", "postgres-flex"), ("aks", "postgres-aks")] {
            for mode in ["public", "full-private"] {
                listed.extend(outbound_hosts(&make_manifest("console", rt, db, mode, None, None)));
            }
        }
        for host in REQUIRED_HOSTS {
            let sample = host.replace('*', "name");
            assert!(listed.iter().any(|l| l == host || covers(l, &sample) || l.ends_with(host.trim_start_matches('*'))), "{host}");
        }
    }

    #[test]
    fn each_row_says_when_it_is_needed_and_each_feature_has_its_row() {
        for (target, rt, db) in
            [("console", "container-apps", "postgres-flex"), ("console", "aks", "postgres-aks"), ("lifecycle-hub", "container-apps", "postgres-aca")]
        {
            for mode in ["public", "full-private"] {
                let plan = make_manifest(target, rt, db, mode, None, None);
                let rules = plan["rules"].as_array().unwrap();
                let ids: BTreeSet<&str> = rules.iter().map(|r| r["id"].as_str().unwrap()).collect();
                assert_eq!(ids.len(), rules.len(), "{target} {rt} {mode}: an id is used twice");
                assert!(rules.iter().all(|r| !r["phases"].as_array().unwrap().is_empty()));
                assert!(ids.contains("browser-sign-in"));
                let features = plan["features"].as_array().unwrap();
                assert_eq!(features.is_empty(), target == "lifecycle-hub");
                assert!(features.iter().all(|f| ids.contains(f["rule"].as_str().unwrap())));
                let on: Vec<&str> =
                    features.iter().filter(|f| f["default_on"] == true).filter_map(|f| f["id"].as_str()).collect();
                if target == "console" {
                    let expected: &[&str] = if mode == "public" {
                        &["vulnerability-lists", "azure-prices", "ai-models"]
                    } else {
                        &["vulnerability-lists", "azure-prices"]
                    };
                    assert_eq!(on, expected);
                }
            }
        }
    }
}
