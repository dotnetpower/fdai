// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Answers to network questions that the stored settings decide on their own, with the names that a
//! reader needs to act on them.

use super::*;

const LISTED: usize = 15;

fn table(header: [&str; 3], rows: Vec<[String; 3]>, total: usize, en: bool) -> String {
    let mut out = format!("| {} |\n| --- | --- | --- |", header.join(" | "));
    for row in &rows {
        out.push_str(&format!("\n| {} |", row.join(" | ")));
    }
    if total > rows.len() {
        let left = total - rows.len();
        out.push_str(&if en { format!("\n\n{left} more are not listed.") } else { format!("\n\n나머지 {left}개는 표에서 생략했습니다.") });
    }
    out
}

/// Two networks can have the same name in different resource groups.
fn network(name: &str, group: &Option<String>) -> String {
    group.as_ref().map_or_else(|| format!("`{name}`"), |g| format!("`{name}` ({g})"))
}

fn overlaps(net: &NetworkDeepPostureReport, en: bool) -> String {
    let total = net.cidr_overlaps.len();
    if total == 0 {
        return if en {
            format!("**No address ranges overlap** among the {} virtual networks in the inventory.", net.vnets_total)
        } else {
            format!("인벤토리의 가상 네트워크 {}개 중 **주소 대역이 겹치는 곳은 없습니다.**", net.vnets_total)
        };
    }
    let rows = net
        .cidr_overlaps
        .iter()
        .take(LISTED)
        .map(|o| {
            let relation = match (o.relation, en) {
                ("identical", true) => "same range",
                ("identical", false) => "같은 대역",
                ("contains", true) => "A contains B",
                ("contains", false) => "A가 B를 포함",
                ("contained_by", true) => "B contains A",
                ("contained_by", false) => "B가 A를 포함",
                (_, true) => "partly overlaps",
                (_, false) => "일부 겹침",
            };
            [format!("{} {}", network(&o.vnet_a, &o.group_a), o.cidr_a), format!("{} {}", network(&o.vnet_b, &o.group_b), o.cidr_b), relation.to_string()]
        })
        .collect();
    let (lead, header, note) = if en {
        (
            format!("**{total} pairs of virtual networks use overlapping address ranges** ({} networks checked).", net.vnets_total),
            ["Network A", "Network B", "Overlap"],
            "Two networks with overlapping ranges cannot be peered. If they never need to reach each other, no change is needed.",
        )
    } else {
        (
            format!("**주소 대역이 겹치는 가상 네트워크는 {total}쌍입니다**(가상 네트워크 {}개 점검).", net.vnets_total),
            ["네트워크 A", "네트워크 B", "겹치는 방식"],
            "대역이 겹치는 두 네트워크는 피어링할 수 없습니다. 서로 통신할 일이 없으면 바꾸지 않아도 됩니다.",
        )
    };
    format!("{lead}\n\n{}\n\n{note}", table(header, rows, total, en))
}

fn subnets_without_nsg(net: &NetworkDeepPostureReport, en: bool) -> String {
    let (exempt, open): (Vec<_>, Vec<_>) = net.subnets_without_nsg.iter().partition(|s| s.is_azure_exempt);
    let lead = match (open.len(), en) {
        (0, true) => format!("**No subnet needs an NSG that is missing** ({} subnets checked).", net.subnets_total),
        (0, false) => format!("**NSG가 필요한데 없는 서브넷은 없습니다**(서브넷 {}개 점검).", net.subnets_total),
        (n, true) => format!("**{n} subnets have no network security group** ({} subnets checked).", net.subnets_total),
        (n, false) => format!("**NSG가 없는 서브넷은 {n}개입니다**(서브넷 {}개 점검).", net.subnets_total),
    };
    let mut parts = vec![lead];
    if !open.is_empty() {
        let rows = open
            .iter()
            .take(LISTED)
            .map(|s| {
                let check = if en { "Attach an NSG" } else { "NSG 연결 검토" };
                [format!("`{}`", s.subnet_name), format!("`{}`", s.vnet_or_rg), check.to_string()]
            })
            .collect();
        let header = if en {
            ["Subnet", "Virtual network or resource group", "Next step"]
        } else {
            ["서브넷", "가상 네트워크 또는 리소스 그룹", "다음 단계"]
        };
        parts.push(table(header, rows, open.len(), en));
    }
    if !exempt.is_empty() {
        let names = exempt
            .iter()
            .take(LISTED)
            .map(|s| format!("`{}` ({})", s.subnet_name, s.vnet_or_rg))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(if en {
            format!("Not counted: {} subnets that Azure reserves for gateways, firewalls or Bastion: {names}.", exempt.len())
        } else {
            format!("게이트웨이·방화벽·Bastion 전용이라 제외한 서브넷은 {}개입니다: {names}.", exempt.len())
        });
    }
    parts.join("\n\n")
}

fn peerings(net: &NetworkDeepPostureReport, en: bool) -> String {
    let (ok, all) = (net.peerings_connected_synced, net.peerings_total);
    if en {
        format!("**{ok} of {all} virtual network peerings are connected and in sync.**")
    } else {
        format!("**가상 네트워크 피어링 {all}개 중 {ok}개가 연결되어 동기화된 상태입니다.**")
    }
}

/// The answer to an overlap, subnet NSG or peering question, or `None` when the question asks for
/// something that this report does not hold.
pub(super) fn network_answer(prompt: &str, net: &NetworkDeepPostureReport) -> Option<String> {
    let low = prompt.to_ascii_lowercase();
    let en = is_english_dominant_prompt(prompt);
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let mut parts = Vec::new();
    if has(&["겹치", "겹침", "겹친", "중첩", "중복", "overlap"]) {
        parts.push(overlaps(net, en));
    }
    if has(&["서브넷", "subnet"]) && has(&["nsg", "보안 그룹", "security group"]) {
        parts.push(subnets_without_nsg(net, en));
    }
    if has(&["피어링", "peering"]) {
        parts.push(peerings(net, en));
    }
    if parts.is_empty() {
        return None;
    }
    let source = if en {
        "Based on the network settings stored in the inventory. Traffic was not measured."
    } else {
        "인벤토리에 저장된 네트워크 설정 기준이며, 실제 트래픽은 측정하지 않았습니다."
    };
    parts.push(format!("> {source}"));
    Some(parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_domain_core::network_posture_analyzer::{CidrOverlapFinding, SubnetNoNsgFinding};

    fn report() -> NetworkDeepPostureReport {
        let subnet = |name: &str, exempt| SubnetNoNsgFinding {
            subnet_name: name.into(),
            vnet_or_rg: "vnet-sample".into(),
            is_azure_exempt: exempt,
        };
        NetworkDeepPostureReport {
            vnets_total: 3,
            subnets_total: 5,
            cidr_overlaps: vec![CidrOverlapFinding {
                vnet_a: "vnet-a".into(),
                cidr_a: "10.0.0.0/16".into(),
                vnet_b: "vnet-b".into(),
                cidr_b: "10.0.1.0/24".into(),
                relation: "contains",
                group_a: None,
                group_b: Some("rg-b".into()),
            }],
            subnets_without_nsg: vec![subnet("snet-app", false), subnet("GatewaySubnet", true)],
            ..Default::default()
        }
    }

    #[test]
    fn the_answer_names_what_the_question_asks_for() {
        let overlap = network_answer("VNet 주소 대역이 겹치는 곳이 있어?", &report()).unwrap();
        assert!(overlap.contains("1쌍") && overlap.contains("vnet-a") && overlap.contains("A가 B를 포함"));
        assert!(!overlap.contains("snet-app"));
        let subnets = network_answer("NSG가 없는 서브넷을 알려줘", &report()).unwrap();
        assert!(subnets.contains("서브넷은 1개") && subnets.contains("snet-app"));
        assert!(subnets.contains("제외한 서브넷은 1개") && !subnets.contains("vnet-b"));
    }

    #[test]
    fn a_question_that_the_report_cannot_answer_goes_to_the_model() {
        assert_eq!(network_answer("VNet 목록을 알려줘", &report()), None);
    }
}
