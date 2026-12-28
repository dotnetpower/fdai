//! Firewall rows for public addresses that the running product uses but the installation does not.
//!
//! The hosts come from the list that the running Console tests, so both name the same addresses.

use fdai_contracts::outbound_addresses::{UsedWhen, OUTBOUND_ADDRESSES};
use serde_json::Value;

use crate::hub_bootstrap_whitelist::rule_row;

pub(crate) fn rules(source_en: &str, source_ko: &str) -> Vec<Value> {
    let public_information = OUTBOUND_ADDRESSES
        .iter()
        .filter(|a| a.used_when == UsedWhen::PublicFeeds || a.id == "azure-prices")
        .map(|a| a.host.to_string())
        .collect();
    vec![
        rule_row(
            "runtime-public-information",
            "outbound",
            "runtime-outbound",
            source_en,
            source_ko,
            "Public vulnerability lists and Azure prices",
            "Read new vulnerabilities and Azure list prices",
            "새 취약점 목록과 Azure 가격표 조회",
            public_information,
            "Public Internet (dynamic IPs)",
            "Internet",
            "TCP 443",
            "optional",
            "deterministic",
            "The installation works without it. While it is closed, new vulnerabilities do not appear and costs are not estimated, and the Console shows a notice.",
            "막혀 있어도 설치는 됩니다. 막힌 동안에는 새 취약점이 나타나지 않고 예상 비용을 계산하지 못하며, 콘솔웹이 알림으로 알려 줍니다.",
        ),
        rule_row(
            "optional-alert-channels",
            "outbound",
            "runtime-outbound",
            source_en,
            source_ko,
            "Slack, Teams and mail alerts",
            "Send alerts and approval requests to the channels that you connect",
            "연결한 채널로 알림과 승인 요청 전송",
            ["slack.com", "hooks.slack.com", "*.webhook.office.com", "*.logic.azure.com"].map(String::from).to_vec(),
            "Public Internet (dynamic IPs)",
            "Internet",
            "TCP 443",
            "optional",
            "dynamic-at-deploy",
            "Open only the hosts of the channels that you connect. The Console shows the exact host when it is blocked.",
            "연결할 채널의 주소만 여세요. 막혀 있으면 콘솔웹이 정확한 주소를 보여 줍니다.",
        ),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::hub_bootstrap_whitelist::tests::make_manifest;

    #[test]
    fn every_address_that_the_running_product_tests_is_on_the_list() {
        for (rt, db) in [("container-apps", "postgres-aca"), ("aks", "postgres-aks")] {
            for mode in ["public", "private-backends", "full-private"] {
                let m = make_manifest("console", rt, db, mode, None, None);
                let listed: Vec<&str> = m["rules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| r["direction"] == "outbound")
                    .flat_map(|r| r["fqdns"].as_array().unwrap())
                    .filter_map(Value::as_str)
                    .collect();
                for host in OUTBOUND_ADDRESSES.iter().map(|a| a.host).filter(|h| !h.is_empty()) {
                    let covered = listed.iter().any(|l| {
                        *l == host || l.strip_prefix('*').is_some_and(|suffix| host.ends_with(suffix))
                    });
                    assert!(covered, "{host} is missing for {rt} {mode}");
                }
            }
        }
    }
}
