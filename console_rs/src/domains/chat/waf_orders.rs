// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An order to protect web servers against a known vulnerability before the update is installed.
//!
//! The inventory decides what fits. Where an application gateway with a firewall policy stands in front,
//! the order adds the reviewed rule to that policy. Where nothing stands in front, it deploys a gateway
//! that has the rule and stays closed to the internet. The rule itself never comes from a model.

use super::change_judgment::{order_check, said, Said, SOURCE as PERMISSION};
use super::planned_orders::{action_name, choice, field, PlannedOrder, APPROVAL_REQUEST, SEVERITIES};
use super::*;
use crate::repos::chat::waf::{Firewall, Network, Protection, CHECK, SOURCE};
use fdai_agents::waf_gateway::{self, DEPLOY, MAX_SERVERS, SUBNET};
use fdai_agents::waf_rules::{self, Effect, Mitigation, ADD};
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan};

/// The list price in Korea Central, read from the price list of Azure on 2026-12-29.
const PRICE: (&str, &str) = (
    "고정 요금만 한 달에 약 355 USD(시간당 0.486 USD)이고, 처리량에 따라 더 늘어납니다. 2026-12-29에 확인한 한국 중부 정가이고, 리전마다 다릅니다.",
    "The fixed fee alone is about 355 USD a month (0.486 USD an hour), and traffic adds to it. This is the list price of Korea Central, read on 2026-12-29. Other regions differ.",
);
const MAKE_POLICY: &str = "https://learn.microsoft.com/azure/web-application-firewall/ag/create-waf-policy-ag";
const MAKE_GATEWAY: &str = "https://learn.microsoft.com/azure/web-application-firewall/ag/application-gateway-web-application-firewall-portal";

/// Whether the order is about such a rule. Then the plan reads what stands in front of the servers and
/// needs no look into Azure, because the executor reads the policy again before it changes anything.
///
/// A smaller model can make the plan of a busy moment and leave this source out. An order that writes the
/// number of a vulnerability can mean nothing else, so the number decides then.
pub(super) fn claim(plan: &mut EvidencePlan, question: &str) -> bool {
    let action = plan.order.action.as_str();
    let reads_it = plan.lookups.iter().any(|lookup| lookup.source == SOURCE);
    let is_meant = [ADD, DEPLOY].contains(&action) || action.is_empty() && (reads_it || !written_numbers(question).is_empty());
    if plan.intent != "change_resource" || !is_meant {
        return false;
    }
    if !reads_it {
        let target = plan.lookups.iter().find(|lookup| lookup.source == "resource").cloned().unwrap_or_default();
        plan.lookups.push(EvidenceLookup {
            source: String::from(SOURCE), names: target.names, resource_groups: target.resource_groups, ..EvidenceLookup::default()
        });
    }
    plan.lookups.retain(|lookup| lookup.source != PERMISSION);
    plan.live = false;
    true
}

/// The numbers of vulnerabilities in the question, in capital letters.
fn written_numbers(question: &str) -> Vec<String> {
    let mut numbers: Vec<String> = Vec::new();
    for word in question.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        let word = word.trim_matches('-').to_ascii_uppercase();
        let mut parts = word.split('-');
        let is_number = |part: Option<&str>, least: usize| part.is_some_and(|part| part.len() >= least && part.bytes().all(|b| b.is_ascii_digit()));
        if parts.next() == Some("CVE") && is_number(parts.next(), 4) && is_number(parts.next(), 4) && parts.next().is_none() && !numbers.contains(&word) {
            numbers.push(word);
        }
    }
    numbers
}

/// Takes the numbers that the question itself writes. A number is exact, so it wins over the reading of
/// the model, and one without a reviewed rule is told instead of being replaced by another.
pub(super) fn bind_numbers(plan: &mut EvidencePlan, question: &str) {
    let numbers = written_numbers(question);
    if numbers.is_empty() {
        return;
    }
    for lookup in plan.lookups.iter_mut().filter(|lookup| lookup.source == SOURCE) {
        lookup.unmatched.retain(|name| !name.to_ascii_uppercase().starts_with("CVE-"));
        let (known, unknown): (Vec<String>, Vec<String>) = numbers.iter().cloned().partition(|cve| waf_rules::find(cve).is_some());
        lookup.kinds = known;
        lookup.unmatched.extend(unknown);
    }
}

/// The action whose right a question asks about, such as "can FDAI add the rule?". The record of the
/// servers then says which policy or network is meant.
pub(super) fn asked_right(plan: &mut EvidencePlan) -> Option<String> {
    if !plan.lookups.iter().any(|lookup| lookup.source == SOURCE) {
        return None;
    }
    let at = plan.lookups.iter().position(|lookup| lookup.source == PERMISSION && [ADD, DEPLOY].contains(&lookup.act.as_str()))?;
    Some(plan.lookups.remove(at).act)
}

/// One place where the order can be carried out.
struct Target<'a> {
    id: &'a str,
    label: Said,
    /// For a new gateway: the inventory ids of the servers behind it.
    servers: Vec<&'a str>,
}

struct Prepared<'a> {
    action: &'static str,
    targets: Vec<Target<'a>>,
    /// The choices of vulnerabilities that at least one target can take.
    choices: Vec<Vec<&'static Mitigation>>,
    effects: Vec<Effect>,
    /// Why a place can't be used, or needs nothing.
    refused: Vec<Said>,
}

fn last(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

fn quoted<'a>(names: impl IntoIterator<Item = &'a String>) -> String {
    names.into_iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
}

/// All of them together first, and then each alone.
fn subsets(against: &[&'static Mitigation]) -> Vec<Vec<&'static Mitigation>> {
    let all = (against.len() > 1).then(|| against.to_vec());
    all.into_iter().chain(against.iter().map(|one| vec![*one])).collect()
}

fn why(code: &str) -> Said {
    match code {
        "the_waf_policy_is_turned_off" => said("이 WAF 정책이 꺼져 있습니다. 먼저 정책을 켜야 규칙이 동작합니다.", "This firewall policy is turned off. It must be on before a rule works."),
        "no_published_rule_for_this_rule_set" => said("Microsoft가 이 정책의 관리 규칙 집합 버전에 맞는 규칙을 공개하지 않았습니다.", "Microsoft published no rule for the version of the managed rule set of this policy."),
        "another_rule_has_this_name" => said("같은 이름이지만 내용이 다른 규칙이 이미 있습니다. FDAI는 이 규칙을 덮어쓰지 않습니다.", "A rule with this name and another content is already there. FDAI does not overwrite it."),
        "no_free_priority_before_a_rule_that_allows" => said("모든 요청을 허용할 수 있는 기존 규칙보다 앞선 우선순위가 비어 있지 않습니다.", "No priority is free before an existing rule that allows requests."),
        "an_unfinished_gateway_is_in_this_network" => said(format!("이 네트워크에 끝나지 않은 배포가 남긴 서브넷 `{SUBNET}`이 있습니다. 먼저 확인하고 정리해야 합니다."), format!("A subnet `{SUBNET}` of an unfinished deployment is in this network. Check it and clean it up first.")),
        "no_free_address_range_for_the_gateway" => said("이 네트워크에 게이트웨이가 쓸 빈 주소 범위(/26 이상)가 없습니다. 주소 공간을 먼저 늘려야 합니다.", "This network has no free address range of /26 or more for the gateway. Extend its address space first."),
        _ => said("이 네트워크의 서브넷 기록이 없어 배포할 수 있는지 판단하지 못했습니다.", "The subnets of this network are not recorded, so whether a gateway fits is unknown."),
    }
}

fn rules_for<'a>(found: &'a Protection, firewalls: &[&'a Firewall]) -> Prepared<'a> {
    let mut out = Prepared { action: ADD, targets: Vec::new(), choices: Vec::new(), effects: Vec::new(), refused: Vec::new() };
    let subsets = subsets(&found.against);
    let mut useful: Vec<(usize, Effect)> = Vec::new();
    for firewall in firewalls {
        let name = last(&firewall.id);
        let mut refusal = None;
        let mut fits = false;
        for (at, wanted) in subsets.iter().enumerate() {
            let Some(now) = waf_rules::state(&firewall.properties, wanted) else {
                refusal = Some(said("이 정책의 설정이 기록에 없어 판단하지 못했습니다.", "The settings of this policy are not recorded, so it could not be judged."));
                continue;
            };
            for effect in [Effect::Log, Effect::Block] {
                match waf_rules::goal(&now, wanted, effect) {
                    Ok(Some(_)) => {
                        fits = true;
                        useful.push((at, effect));
                    }
                    Ok(None) => {}
                    Err(code) => refusal = Some(why(code)),
                }
            }
        }
        if fits {
            let behind = if firewall.servers.is_empty() { String::new() } else { format!(" · {}", firewall.servers.join(", ")) };
            let label = format!("{name}{behind}");
            out.targets.push(Target { id: &firewall.id, label: (label.clone(), label), servers: Vec::new() });
        } else {
            let (ko, en) = refusal.unwrap_or_else(|| said("요청한 규칙이 이미 차단으로 켜져 있어 더 할 일이 없습니다.", "The rules are already there and block, so nothing is left to do."));
            out.refused.push((format!("`{name}`: {ko}"), format!("`{name}`: {en}")));
        }
    }
    out.choices = subsets.into_iter().enumerate().filter(|(at, _)| useful.iter().any(|(known, _)| known == at)).map(|(_, wanted)| wanted).collect();
    out.effects = [Effect::Log, Effect::Block].into_iter().filter(|effect| useful.iter().any(|(_, known)| known == effect)).collect();
    out
}

fn gateways_for<'a>(found: &'a Protection, networks: &[&'a Network]) -> Prepared<'a> {
    let mut out = Prepared {
        action: DEPLOY, targets: Vec::new(), choices: subsets(&found.against), effects: vec![Effect::Log, Effect::Block], refused: Vec::new(),
    };
    for network in networks {
        let name = last(&network.id);
        let refused = |(ko, en): Said| (format!("`{name}`: {ko}"), format!("`{name}`: {en}"));
        let checked = waf_gateway::state(&network.properties).ok_or("unknown").and_then(|now| waf_gateway::goal(&now));
        match checked {
            Err(code) => out.refused.push(refused(why(code))),
            Ok(None) => out.refused.push(refused(said("FDAI가 만든 게이트웨이가 이미 이 네트워크에 있습니다.", "A gateway of FDAI is already in this network."))),
            Ok(Some(_)) => {
                let scope = network.id.split('/').next();
                let servers: Vec<_> = network.servers.iter().filter(|server| server.id.split('/').next() == scope).collect();
                if servers.len() < network.servers.len() {
                    out.refused.push(refused(said("이 네트워크와 다른 구독에 있는 서버는 제외했습니다.", "Servers in another subscription than this network are left out.")));
                }
                if (2..=MAX_SERVERS).contains(&servers.len()) {
                    let names = servers.iter().map(|server| server.name.as_str()).collect::<Vec<_>>().join(", ");
                    out.targets.push(Target {
                        id: &network.id,
                        label: said(format!("{names} 모두(같은 사이트일 때) · {name}"), format!("{names} together (when they serve the same site) · {name}")),
                        servers: servers.iter().map(|server| server.id.as_str()).collect(),
                    });
                }
                out.targets.extend(servers.iter().map(|server| {
                    let label = format!("{} · {name}", server.name);
                    Target { id: &network.id, label: (label.clone(), label), servers: vec![&server.id] }
                }));
            }
        }
    }
    out
}


/// The rules where a policy is there, and otherwise a gateway. An order for a gateway gets one only
/// where servers have none.
fn chosen<'a>(found: &'a Protection, asked: &str) -> Prepared<'a> {
    let networks: Vec<&Network> = found.networks.iter().collect();
    let firewalls: Vec<&Firewall> = found.firewalls.iter().collect();
    if firewalls.is_empty() || asked == DEPLOY && !networks.is_empty() {
        gateways_for(found, &networks)
    } else {
        rules_for(found, &firewalls)
    }
}

/// What Core has to judge for this order: the action and the resources that it changes.
pub(super) fn to_judge(found: &Protection, asked: &str) -> Option<EvidenceLookup> {
    let prepared = chosen(found, asked);
    let mut names: Vec<String> = prepared.targets.iter().map(|target| target.id.to_string()).collect();
    names.dedup();
    (!names.is_empty()).then(|| EvidenceLookup {
        source: String::from(PERMISSION), names, act: prepared.action.to_string(), ..EvidenceLookup::default()
    })
}

/// A list item in both languages.
fn item((ko, en): Said) -> Said {
    (format!("- {ko}\n"), format!("- {en}\n"))
}

fn few(names: &[String]) -> Said {
    const SHOWN: usize = 10;
    let shown = quoted(names.iter().take(SHOWN));
    match names.len().saturating_sub(SHOWN) {
        0 => (shown.clone(), shown),
        more => (format!("{shown} 외 {more}개"), format!("{shown} and {more} more")),
    }
}

fn vulnerabilities(found: &Protection) -> Vec<Said> {
    let known = found.against.iter().map(|one| said(
        format!("`{}`: {}. 해당 대상은 {}입니다. [Microsoft 안내]({})({} 갱신)", one.cve, one.title_ko, one.affects_ko, one.source, one.source_updated),
        format!("`{}`: {}. It concerns {}. [Microsoft guidance]({}) (updated {})", one.cve, one.title, one.affects, one.source, one.source_updated),
    ));
    let unknown = found.unknown.iter().map(|cve| said(
        format!("`{cve}`: FDAI에 검토된 WAF 규칙이 없습니다. 확인되지 않은 규칙은 만들거나 넣지 않습니다."),
        format!("`{cve}`: FDAI has no reviewed firewall rule for it, and it never makes up or adds an unverified one."),
    ));
    known.chain(unknown).map(item).collect()
}

/// The rules of a policy now, in both languages.
fn now_in_words(now: &Value, against: &[&'static Mitigation]) -> Said {
    let one = |mitigation: &&Mitigation| {
        let rule = &now[mitigation.rule_name()];
        let (ko, en) = match rule["action"].as_str() {
            None => ("규칙 없음", "no rule"),
            Some(_) if rule["enabled"] == false => ("규칙이 꺼져 있음", "a rule that is off"),
            Some("Block") => ("차단 규칙 있음", "a rule that blocks"),
            Some("Log") => ("기록만 하는 규칙 있음", "a rule that only logs"),
            Some(_) => ("다른 동작의 규칙 있음", "a rule with another action"),
        };
        (format!("{} {ko}", mitigation.cve), format!("{}: {en}", mitigation.cve))
    };
    let all: Vec<Said> = against.iter().map(one).collect();
    let join = |pick: fn(&Said) -> &String| all.iter().map(pick).cloned().collect::<Vec<_>>().join(", ");
    (join(|said| &said.0), join(|said| &said.1))
}

fn surroundings(found: &Protection) -> Vec<Said> {
    let mut out = Vec::new();
    let names: Vec<String> = found.servers.iter().map(|server| server.name.clone()).collect();
    if !names.is_empty() {
        let (ko, en) = few(&names);
        out.push(said(
            format!("Windows Server {}대: {ko}. IIS가 설치돼 있는지와 패치 상태는 FDAI 기록에 없어 확인하지 못했습니다. 서버에서 다음 명령으로 확인해 주세요: `{CHECK}`", names.len()),
            format!("Windows servers ({}): {en}. FDAI has no record of whether IIS is installed or which updates are there. Check it on the server: `{CHECK}`", names.len()),
        ));
    }
    if !found.not_windows.is_empty() {
        let (ko, en) = few(&found.not_windows);
        out.push(said(format!("{ko}: Windows가 아니어서 IIS 취약점의 대상이 아닙니다."), format!("{en}: no Windows machine, so a vulnerability of IIS does not concern it.")));
    }
    if !found.not_found.is_empty() {
        let (ko, en) = few(&found.not_found);
        out.push(said(format!("{ko}: 현재 인벤토리에서 찾지 못했습니다."), format!("{en}: not in the current inventory.")));
    }
    for one in &found.firewalls {
        let now = waf_rules::state(&one.properties, &found.against).unwrap_or(Value::Null);
        let (rules_ko, rules_en) = now_in_words(&now, &found.against);
        let gateways = few(&one.gateways);
        let detects = now["_mode"].as_str().is_some_and(|mode| mode.eq_ignore_ascii_case("Detection"));
        out.push(said(
            format!("Application Gateway {}의 WAF 정책 `{}`: {} 모드, {rules_ko}", if one.gateways.is_empty() { "연결 기록 없음" } else { &gateways.0 }, last(&one.id), if detects { "탐지" } else { "차단" }),
            format!("Firewall policy `{}` of application gateway {}: {} mode, {rules_en}", last(&one.id), if one.gateways.is_empty() { "(none recorded)" } else { &gateways.1 }, if detects { "detection" } else { "prevention" }),
        ));
        if detects {
            out.push(said(
                format!("`{}` 정책은 탐지 모드라서 차단 규칙을 넣어도 기록만 됩니다. 실제로 막으려면 정책을 차단 모드로 바꿔야 하는데, 다른 관리 규칙도 함께 차단을 시작하므로 이 요청에는 넣지 않았습니다.", last(&one.id)),
                format!("The policy `{}` is in detection mode, so even a rule that blocks only logs. Blocking needs prevention mode, which also makes every managed rule block, so this request does not include it.", last(&one.id)),
            ));
        }
        let wanted: Vec<String> = found.against.iter().flat_map(|one| one.managed_rules.clone()).collect();
        let off = waf_rules::managed_rules_off(&one.properties, &wanted);
        if !off.is_empty() {
            out.push(said(
                format!("Microsoft는 관리 규칙 {}도 켜 두라고 안내하지만, `{}` 정책에서는 꺼져 있습니다. 이 요청은 관리 규칙을 바꾸지 않습니다.", quoted(&off), last(&one.id)),
                format!("Microsoft also wants the managed rules {} on. They are off in `{}`, and this request does not change them.", quoted(&off), last(&one.id)),
            ));
        }
    }
    for one in &found.unguarded {
        let (ko, en) = few(&one.servers);
        out.push(if one.policy_not_recorded {
            said(format!("Application Gateway `{}`({ko} 앞)의 WAF 정책이 인벤토리에 없어 규칙을 준비하지 못했습니다.", one.gateway),
                format!("The firewall policy of application gateway `{}` (in front of {en}) is not in the inventory, so no rule could be prepared.", one.gateway))
        } else {
            said(format!("Application Gateway `{}`({}, {ko} 앞)에는 WAF 정책이 없습니다. WAF_v2 계층으로 바꾸고 [WAF 정책을 연결]({MAKE_POLICY})해야 규칙을 넣을 수 있고, FDAI는 이 작업을 대신하지 못합니다.", one.gateway, one.tier),
                format!("Application gateway `{}` ({}, in front of {en}) has no firewall policy. It needs the tier WAF_v2 and [a policy]({MAKE_POLICY}) before it takes a rule, and FDAI cannot do that.", one.gateway, one.tier))
        });
    }
    for one in &found.networks {
        let (ko, en) = few(&one.servers.iter().map(|server| server.name.clone()).collect::<Vec<_>>());
        out.push(said(format!("{ko} 앞에는 Application Gateway가 없습니다(네트워크 `{}`).", last(&one.id)), format!("No application gateway stands in front of {en} (network `{}`).", last(&one.id))));
    }
    if !found.without_network.is_empty() {
        let (ko, en) = few(&found.without_network);
        out.push(said(format!("{ko}: 네트워크 기록이 없어 앞단을 확인하지 못했습니다."), format!("{en}: the network is not recorded, so what stands in front is unknown.")));
    }
    if !found.gateways_by_name.is_empty() {
        let (ko, en) = few(&found.gateways_by_name);
        out.push(said(format!("Application Gateway {ko}는 서버를 주소가 아닌 이름으로 가리켜, 이 서버들의 앞단인지 확인하지 못했습니다."), format!("Application gateway {en} sends to a name and not to an address, so whether it stands in front of these servers is unknown.")));
    }
    if found.windows_scale_sets > 0 {
        let count = found.windows_scale_sets;
        out.push(said(format!("Windows 가상 머신 확장 집합 {count}개는 확인 대상에 넣지 않았습니다."), format!("{count} Windows scale sets were not checked.")));
    }
    out.into_iter().map(item).collect()
}

/// What the approved change does, and what it leaves alone.
fn effects(prepared: &Prepared<'_>, found: &Protection) -> Vec<Said> {
    let effect = said(
        "'먼저 기록만'은 공격처럼 보이는 요청을 통과시키고 WAF 로그에만 남깁니다. 정상 요청이 걸리는지 보고 다시 '바로 차단'으로 요청할 수 있습니다. '바로 차단'은 공격을 막지만, 비슷하게 생긴 정상 요청도 막을 수 있습니다.",
        "\"Log only first\" lets a request that looks like the attack pass and writes it to the firewall log. Look whether real requests match, and then ask for \"Block now\". That stops the attack, but it can also stop a real request that looks alike.",
    );
    let mut out = if prepared.action == ADD {
        vec![
            said("위 Microsoft 안내에 실린 규칙을 그대로 WAF 정책에 추가합니다. 이미 차단 중인 규칙을 약하게 바꾸지는 않습니다.", "The rule of the Microsoft page above is added to the firewall policy unchanged. A rule that already blocks is never made weaker."),
            effect,
            said("정책을 쓰는 모든 사이트에 적용됩니다. 되돌리면 추가한 규칙만 없어지고 다른 설정은 그대로입니다.", "It holds for every site that uses the policy. The undo removes only the added rules and leaves every other setting."),
        ]
    } else {
        let network = prepared.targets.first().map_or("", |target| target.id);
        let part = |kind: &str| waf_gateway::part_name(kind, network);
        vec![
            said(
                format!("서버와 같은 네트워크에 전용 서브넷 `{SUBNET}`, 고정 공인 IP, 규칙이 든 WAF 정책, WAF_v2 Application Gateway를 만듭니다."),
                format!("It makes a subnet of its own (`{SUBNET}`) in the network of the servers, a static public address, a firewall policy with the rules, and an application gateway with the tier WAF_v2."),
            ),
            effect,
            said(
                "처음에는 인터넷에서 접속할 수 없게 닫힌 상태로 만듭니다. 서버와 DNS는 바꾸지 않으므로 지금 접속에는 영향이 없지만, 트래픽을 옮기기 전까지는 보호도 되지 않습니다.",
                "It starts closed to the internet. No server and no DNS name changes, so nothing that works now breaks. Until the traffic moves to it, it also protects nothing.",
            ),
            said(
                "Microsoft 기본 관리 규칙은 처음부터 차단으로 동작합니다. 따옴표나 줄바꿈이 든 주소처럼 정상 요청도 막힐 수 있으니, 공개하기 전에 사이트를 시험해 주세요.",
                "The managed rules of Microsoft block from the start. They can also stop a real request, such as an address with a quotation mark or a line break, so test the site before it opens.",
            ),
            said(PRICE.0, PRICE.1),
            said("되돌리면 이 배포로 만든 것만 모두 지웁니다.", "The undo deletes everything that this deployment made, and nothing else."),
            said(
                format!("배포 뒤에 사람이 할 일: ① `{}`에서 내 IP만 80 포트로 허용해 사이트를 시험하고, ② HTTPS 인증서와 443 리스너를 등록하고, ③ 인터넷에 열고 DNS를 게이트웨이 주소로 바꾼 다음, ④ 서버로 바로 들어오는 경로를 닫습니다. 이 단계들은 이번 승인에 들어 있지 않습니다.", part("nsg")),
                format!("What a person does afterwards: (1) let in only your own address on port 80 in `{}` and test the site, (2) add the HTTPS certificate and a listener on port 443, (3) open it to the internet and point the DNS name to it, and (4) close the direct way to the servers. This approval covers none of these steps.", part("nsg")),
            ),
        ]
    };
    if prepared.action == ADD && !found.networks.is_empty() {
        out.push(said(
            "앞단이 없는 서버는 이 요청에 들어 있지 않습니다. 서버 이름과 함께 Application Gateway를 배포해 달라고 하면 따로 준비합니다.",
            "Servers without a gateway are not part of this request. Ask to deploy an application gateway for them by name, and it is prepared on its own.",
        ));
    }
    out.into_iter().map(item).collect()
}

fn updates(found: &Protection) -> Vec<Said> {
    found.against.iter().map(|one| item((format!("`{}`: {}", one.cve, one.fix_ko), format!("`{}`: {}", one.cve, one.fix)))).collect()
}

/// How a person does the same without FDAI.
fn by_hand(prepared: &Prepared<'_>, found: &Protection) -> Vec<Said> {
    let set = found.firewalls.iter()
        .find_map(|one| waf_rules::state(&one.properties, &found.against)?["_rule_set"].as_str().map(String::from))
        .unwrap_or_else(|| String::from("Microsoft_DefaultRuleSet 2.1"));
    let mut out = Vec::new();
    if prepared.action == DEPLOY {
        out.push(item(said(
            format!("[WAF가 있는 Application Gateway 만들기]({MAKE_GATEWAY})를 따라 서버와 같은 네트워크에 게이트웨이를 만듭니다. {}", PRICE.0),
            format!("Make a gateway in the network of the servers as in [create an application gateway with a firewall]({MAKE_GATEWAY}). {}", PRICE.1),
        )));
    }
    out.push(item(said(
        "Azure Portal에서 WAF 정책의 '사용자 지정 규칙'에 아래 규칙을 추가합니다. 처음에는 동작을 '로그'로 두고 정상 요청이 걸리지 않는지 확인한 뒤 '차단'으로 바꾸는 방법을 권합니다. 정책이 탐지 모드이면 차단되지 않습니다.",
        "Add the rules below under Custom rules of the firewall policy in the Azure portal. Start with the action Log, check that no real request matches, and then change it to Block. A policy in detection mode does not block.",
    )));
    for one in &found.against {
        let Some(rule) = one.rule_for(&set) else { continue };
        let text = serde_json::to_string_pretty(&rule.document).unwrap_or_default();
        out.push((format!("\n`{}` 규칙({}용):\n```json\n{text}\n```\n", one.cve, set), format!("\nThe rule for `{}` (for {}):\n```json\n{text}\n```\n", one.cve, set)));
    }
    out
}

fn form(req: &ParsedStreamRequest, plan: &EvidencePlan, prepared: &Prepared<'_>, judged: Option<&Value>) -> Value {
    let action = prepared.action;
    let cves: Vec<(String, Said)> = prepared.choices.iter().map(|wanted| {
        let numbers = wanted.iter().map(|one| one.cve.as_str()).collect::<Vec<_>>();
        let all = numbers.join(", ");
        (numbers.join(","), if numbers.len() > 1 { said(format!("모두 ({all})"), format!("All ({all})")) } else { (all.clone(), all) })
    }).collect();
    let cves: Vec<(&str, &str, &str)> = cves.iter().map(|(value, (ko, en))| (value.as_str(), ko.as_str(), en.as_str())).collect();
    let targets: Vec<Value> = prepared.targets.iter().enumerate().map(|(at, target)| {
        let mut set = json!({"target_resource_ref": target.id});
        if !target.servers.is_empty() {
            set["parameters.servers"] = json!(target.servers);
        }
        json!({"value": at.to_string(), "label_ko": target.label.0, "label_en": target.label.1, "set": set})
    }).collect();
    let mut target = field("_target", ("대상", "Target"), "select", if targets.len() == 1 { "0" } else { "" });
    target["options"] = json!(targets);
    let mut vulnerability = choice("parameters.cves", ("막을 취약점", "Vulnerability"), cves.first().map_or("", |one| one.0), &cves);
    vulnerability["list"] = json!(true);
    let effects: Vec<(&str, &str, &str)> = prepared.effects.iter().map(|effect| match effect {
        Effect::Log => ("log", "먼저 기록만 (막지 않음)", "Log only first (blocks nothing)"),
        Effect::Block => ("block", "바로 차단", "Block now"),
    }).collect();
    let summary = format!("채팅에서 만든 요청이며, 모의 실행은 하지 않았습니다. 요청할 때 확인한 조건: {}", order_check(judged, action, false).replace("**", ""));
    json!({
        "id": format!("chat-order-{}", req.request_id),
        "kind": "order",
        "order": plan.intent,
        "title_ko": format!("{} 승인 요청", action_name(action).0),
        "title_en": format!("Request approval: {}", action_name(action).1),
        "note_ko": "보내면 승인 요청 목록에 올라갑니다. 다른 사람이 승인해야 하고, 승인 뒤에도 실행 조건을 통과해야 실제로 바뀝니다. 끝난 뒤에는 이 채팅에서 결과를 물어볼 수 있습니다.",
        "note_en": "This goes to the approval queue. Another person must approve it, and the change must still pass the execution checks. Ask in this chat afterwards what became of it.",
        "submit_ko": "승인 요청 보내기",
        "submit_en": "Send for approval",
        "endpoint": APPROVAL_REQUEST,
        "body": {
            "correlation_id": format!("chat-{}", req.request_id),
            "idempotency_key": format!("chat-order-{}", req.request_id),
            "title": plan.reading,
            "action_type": action,
            "rollback_ref": if action == ADD { "추가한 규칙만 정책에서 제거" } else { "이 배포로 만든 리소스를 모두 삭제" },
            "stop_condition": format!("조치 유형 {action}에 정해진 조건"),
            "blast_radius": if action == ADD { "선택한 WAF 정책을 쓰는 모든 사이트" } else { "새 게이트웨이와 서브넷. 기존 서버와 DNS는 바뀌지 않음" },
            "dry_run_summary": summary.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(1500).collect::<String>(),
            "parameters": {},
        },
        "fields": [
            target,
            vulnerability,
            // The person decides between a mitigation that works at once and one that is watched first.
            choice("parameters.effect", ("공격처럼 보이는 요청은", "A request that looks like the attack"), if effects.len() == 1 { effects[0].0 } else { "" }, &effects),
            choice("mode", ("승인되면", "When approved"), "enforce", &[
                ("enforce", "실제로 실행", "Carry it out"),
                ("shadow", "실행하지 않고 결과만 기록", "Record the outcome without a change"),
            ]),
            choice("severity", ("중요도", "Severity"), "high", &SEVERITIES),
            field("reason", ("이유", "Reason"), "textarea", req.raw_prompt.trim()),
        ],
    })
}

/// The answer to the order, with the form where an approval can be asked for.
pub(super) fn order(req: &ParsedStreamRequest, plan: &EvidencePlan, found: &Protection, judged: Option<&Value>, approvals: bool) -> PlannedOrder {
    let done = |(statement_ko, statement_en): Said, form: Option<Value>| PlannedOrder { form, statement_ko, statement_en };
    if !found.is_read {
        return done(said(
            "실행하지 않았습니다. 지금은 인벤토리를 읽지 못해 서버와 앞단의 WAF를 확인할 수 없습니다. 잠시 뒤 다시 요청해 주세요.",
            "Nothing was changed. The inventory could not be read now, so the servers and the firewall in front of them are unknown. Ask again in a moment.",
        ), None);
    }
    let prepared = chosen(found, &plan.order.action);
    let form = (approvals && !found.against.is_empty() && !prepared.targets.is_empty()).then(|| form(req, plan, &prepared, judged));
    let lead = match (&form, approvals) {
        (Some(_), _) => said(
            "아직 실행하지 않았습니다. 확인한 내용을 읽고, 아래 양식에서 대상과 동작을 골라 보내면 승인 요청으로 등록됩니다.",
            "Nothing was changed yet. Read what was found, choose the target and the effect in the form below, and send it to register an approval request.",
        ),
        (None, true) => said(
            "실행하지 않았고, 지금 보낼 수 있는 승인 요청도 없습니다. 이유는 아래와 같습니다.",
            "Nothing was changed, and there is no approval request to send now. The reasons are below.",
        ),
        (None, false) => said(
            "실행하지 않았습니다. 이 에디션에는 승인 화면이 없어서 채팅으로 변경을 요청할 수 없습니다. 대신 권장 조치와 방법을 정리했습니다.",
            "Nothing was changed. This edition has no approval screen, so the chat cannot request a change. Here is what to do and how.",
        ),
    };
    let mut parts: Vec<(Said, Vec<Said>)> = vec![(said("취약점", "Vulnerability"), vulnerabilities(found))];
    let nothing = found.servers.is_empty() && found.firewalls.is_empty() && found.unguarded.is_empty();
    let mut around = surroundings(found);
    if nothing {
        around.push(item(said("보호할 Windows Server를 현재 인벤토리에서 찾지 못했습니다. 서버 이름을 정확히 알려 주세요.", "No Windows server to protect is in the current inventory. Give the exact name of the server.")));
    }
    around.extend(prepared.refused.iter().cloned().map(item));
    parts.push((said("서버와 앞단", "Servers and what stands in front"), around));
    if form.is_some() {
        parts.push((said("승인되면 하는 일", "What happens after the approval"), effects(&prepared, found)));
    } else if !approvals && !nothing && !found.against.is_empty() {
        parts.push((said("방법", "How to do it"), by_hand(&prepared, found)));
    }
    if !found.against.is_empty() {
        parts.push((said("패치는 따로 설치해야 합니다", "The update is still needed"), updates(found)));
    }
    let mut text = lead;
    for ((title_ko, title_en), lines) in parts.into_iter().filter(|(_, lines)| !lines.is_empty()) {
        text.0.push_str(&format!("\n\n**{title_ko}**\n"));
        text.1.push_str(&format!("\n\n**{title_en}**\n"));
        for (ko, en) in lines {
            text.0.push_str(&ko);
            text.1.push_str(&en);
        }
        text = (text.0.trim_end().to_string(), text.1.trim_end().to_string());
    }
    if form.is_some() {
        text.0.push_str(&format!("\n\n{}", order_check(judged, prepared.action, false)));
        text.1.push_str(&format!("\n\n{}", order_check(judged, prepared.action, true)));
    }
    done(text, form)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::repos::chat::waf::Server;
    use fdai_domain_core::conversation_grounding::evidence_plan::PlanOrder;

    const RG: &str = "scope-1/resource-group/rg/providers";

    fn server(name: &str) -> Server {
        Server { id: format!("{RG}/microsoft.compute/virtualmachines/{name}"), name: name.to_string(), ..Server::default() }
    }

    fn firewall(mode: &str, rules: Value) -> Firewall {
        Firewall {
            id: format!("{RG}/microsoft.network/applicationgatewaywebapplicationfirewallpolicies/waf-a"),
            gateways: vec![String::from("agw-a")], servers: vec![String::from("web-1")],
            properties: json!({"policySettings": {"state": "Enabled", "mode": mode}, "customRules": rules,
                "managedRules": {"managedRuleSets": [{"ruleSetType": "OWASP", "ruleSetVersion": "3.2"}]}}),
        }
    }

    fn network(servers: &[&str], space: &str) -> Network {
        Network {
            id: format!("{RG}/microsoft.network/virtualnetworks/vnet-a"), servers: servers.iter().map(|name| server(name)).collect(),
            properties: json!({"addressSpace": {"addressPrefixes": [space]}, "subnets": [{"name": "web", "properties": {"addressPrefix": "10.0.0.0/24"}}]}),
        }
    }

    fn found(firewalls: Vec<Firewall>, networks: Vec<Network>) -> Protection {
        Protection { against: waf_rules::mitigations().iter().collect(), servers: vec![server("web-1")], firewalls, networks, is_read: true, ..Protection::default() }
    }

    fn asked(found: &Protection, action: &str, approvals: bool) -> PlannedOrder {
        let req = parse_stream_request(&json!({"message": "IIS 취약점 WAF로 막아 줘", "request_id": "req-1", "session_id": "conv-1"}));
        let plan = EvidencePlan { intent: String::from("change_resource"), order: PlanOrder { action: action.to_string(), ..PlanOrder::default() }, ..EvidencePlan::default() };
        order(&req, &plan, found, None, approvals)
    }

    /// The request as the chat page sends it, with the first choice of every field.
    fn sent(form: &Value, target: usize) -> (String, String, Value) {
        let set = &form["fields"][0]["options"][target]["set"];
        let cves: Vec<&str> = form["fields"][1]["options"][0]["value"].as_str().unwrap().split(',').collect();
        let mut parameters = json!({"cves": cves, "effect": form["fields"][2]["options"][0]["value"]});
        if set["parameters.servers"].is_array() {
            parameters["servers"] = set["parameters.servers"].clone();
        }
        (form["body"]["action_type"].as_str().unwrap().to_string(), set["target_resource_ref"].as_str().unwrap().to_string(), parameters)
    }

    #[test]
    fn a_policy_in_front_gets_the_rule_and_the_server_accepts_the_request() {
        let done = asked(&found(vec![firewall("Prevention", json!([]))], Vec::new()), DEPLOY, true);
        let form = done.form.unwrap();
        let (action, target, parameters) = sent(&form, 0);
        assert_eq!((action.as_str(), last(&target)), (ADD, "waf-a"), "a gateway that is there is used, also when a new one was asked for");
        assert!(matches!(fdai_agents::change::plan(&action, &target, &parameters), Ok(Some(_))));
        assert_eq!((&form["fields"][0]["value"], &form["fields"][2]["value"]), (&json!("0"), &json!("")), "nobody chooses the effect for the person");
        for part in ["techcommunity.microsoft.com", "확인하지 못했습니다", "KB5143580", "차단 모드", "규칙 없음"] {
            assert!(done.statement_ko.contains(part), "{part}: {}", done.statement_ko);
        }
    }

    #[test]
    fn without_a_gateway_one_is_deployed_and_the_request_names_its_servers() {
        let form = asked(&found(Vec::new(), vec![network(&["web-1", "web-2"], "10.0.0.0/16")]), ADD, true).form.unwrap();
        let options = form["fields"][0]["options"].as_array().unwrap();
        assert_eq!((options.len(), &form["fields"][0]["value"]), (3, &json!("")), "both together or each alone");
        for (at, servers) in [(0, 2), (1, 1), (2, 1)] {
            let (action, target, parameters) = sent(&form, at);
            assert_eq!((action.as_str(), parameters["servers"].as_array().unwrap().len()), (DEPLOY, servers));
            assert!(matches!(fdai_agents::change::plan(&action, &target, &parameters), Ok(Some(_))));
        }
        let full = asked(&found(Vec::new(), vec![network(&["web-1"], "10.0.0.0/24")]), ADD, true);
        assert!(full.form.is_none() && full.statement_ko.contains("빈 주소 범위"), "{}", full.statement_ko);
    }

    #[test]
    fn an_order_for_a_gateway_is_for_the_servers_that_have_none() {
        let both = found(vec![firewall("Prevention", json!([]))], vec![network(&["web-2"], "10.0.0.0/16")]);
        assert_eq!(asked(&both, DEPLOY, true).form.unwrap()["body"]["action_type"], DEPLOY);
        let rules = asked(&both, ADD, true);
        assert_eq!(rules.form.unwrap()["body"]["action_type"], ADD);
        assert!(rules.statement_ko.contains("앞단이 없는 서버는 이 요청에 들어 있지 않습니다"));
        assert_eq!(to_judge(&both, ADD).unwrap().names, [both.firewalls[0].id.clone()]);
    }

    #[test]
    fn a_rule_that_already_blocks_needs_no_request_and_detection_mode_is_told() {
        let rules: Vec<Value> = waf_rules::mitigations().iter().map(|one| one.rule_for("OWASP 3.2").unwrap().document.clone()).collect();
        let done = asked(&found(vec![firewall("Prevention", json!(rules))], Vec::new()), ADD, true);
        assert!(done.form.is_none() && done.statement_ko.contains("이미 차단으로 켜져"), "{}", done.statement_ko);
        let watching = asked(&found(vec![firewall("Detection", json!([]))], Vec::new()), ADD, true);
        assert!(watching.form.is_some() && watching.statement_ko.contains("탐지 모드라서"));
    }

    #[test]
    fn an_edition_without_approvals_gets_the_rule_and_the_way_but_no_form() {
        let done = asked(&found(vec![firewall("Prevention", json!([]))], Vec::new()), ADD, false);
        assert!(done.form.is_none());
        for part in ["승인 화면이 없어서", "```json", "CVE2026105519", "사용자 지정 규칙", "KB5143580"] {
            assert!(done.statement_ko.contains(part), "{part}");
        }
        assert!(!done.statement_ko.contains("아래 양식"));
    }

    #[test]
    fn a_vulnerability_without_a_reviewed_rule_gets_no_rule() {
        let none = Protection { against: Vec::new(), unknown: vec![String::from("CVE-2020-1")], ..found(vec![firewall("Prevention", json!([]))], Vec::new()) };
        let done = asked(&none, ADD, true);
        assert!(done.form.is_none() && done.statement_ko.contains("검토된 WAF 규칙이 없습니다"), "{}", done.statement_ko);
        assert!(to_judge(&none, ADD).is_none());
        let unread = asked(&Protection::default(), ADD, true);
        assert!(unread.form.is_none() && unread.statement_ko.contains("읽지 못해"));
    }

    #[test]
    fn a_number_in_the_question_wins_over_the_reading_of_the_model() {
        let read = |question: &str, kinds: &[&str]| {
            let lookup = EvidenceLookup { source: String::from(SOURCE), kinds: kinds.iter().map(ToString::to_string).collect(), unmatched: vec![String::from("mon.x")], ..EvidenceLookup::default() };
            let mut plan = EvidencePlan { lookups: vec![lookup], ..EvidencePlan::default() };
            bind_numbers(&mut plan, question);
            (plan.lookups[0].kinds.clone(), plan.lookups[0].unmatched.clone())
        };
        let known = "CVE-2026-105519";
        assert_eq!(read("서버를 cve-2026-105519에서 보호해 줘", &[]).0, [known]);
        assert_eq!(read("CVE-2020-0601은?", &[known]), (Vec::new(), vec![String::from("mon.x"), String::from("CVE-2020-0601")]));
        assert_eq!(read("IIS 취약점", &[known]).0, [known]);
    }

    #[test]
    fn only_an_order_about_such_a_rule_is_claimed() {
        let plan = |intent: &str, action: &str, sources: &[&str]| EvidencePlan {
            intent: intent.to_string(), live: true, order: PlanOrder { action: action.to_string(), ..PlanOrder::default() },
            lookups: sources.iter().map(|source| EvidenceLookup { source: (*source).to_string(), names: vec![String::from("web-1")], ..EvidenceLookup::default() }).collect(),
            ..EvidencePlan::default()
        };
        let mut order = plan("change_resource", ADD, &["resource", PERMISSION]);
        assert!(claim(&mut order, "") && !order.live);
        assert_eq!(order.lookups.iter().map(|one| (one.source.as_str(), one.names.len())).collect::<Vec<_>>(), [("resource", 1), (SOURCE, 1)]);
        assert!(claim(&mut plan("change_resource", "", &[SOURCE]), ""));
        assert!(!claim(&mut plan("answer", "", &[SOURCE]), "") && !claim(&mut plan("change_resource", "ops.start-vm", &[SOURCE]), ""));
        assert!(!claim(&mut plan("change_resource", "", &["resource"]), "방화벽 규칙을 추가해 줘"));
        // A smaller model left the source out. The number in the question is enough.
        let mut left_out = plan("change_resource", "", &["resource", PERMISSION]);
        let question = "IIS 취약점 CVE-2026-105519를 패치 전까지 WAF로 막아줘";
        assert!(claim(&mut left_out, question));
        bind_numbers(&mut left_out, question);
        assert_eq!((left_out.lookups[1].source.as_str(), left_out.lookups[1].kinds.as_slice()), (SOURCE, [String::from("CVE-2026-105519")].as_slice()));
        assert!(!claim(&mut plan("answer", "", &["resource"]), question), "a question stays a question");
        let mut question = plan("answer", "", &[SOURCE, PERMISSION]);
        question.lookups[1].act = String::from(ADD);
        assert_eq!((asked_right(&mut question).as_deref(), question.lookups.len()), (Some(ADD), 1));
        assert_eq!(asked_right(&mut question), None);
    }
}
