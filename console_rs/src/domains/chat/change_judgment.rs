// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether FDAI could make a change, asked before anybody approves it. Core reads the locks, Azure
//! Policy and the rights of the executor. This module says what that means, once for the model that
//! writes an answer and once for the fixed sentence of an order. What was not read is named as unread.

use super::application_log_lines::ask_core;
use super::*;
use crate::repos::chat::LookupResult;
use fdai_agents::change;
use fdai_agents::workload::Workload;
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan, PlanOrder};

pub(super) const SOURCE: &str = "permission";
const NOT_READ: &str = "Whether FDAI could make this change could not be checked now. That is no permission and no refusal: say that it is unknown.";

/// The same sentence in Korean and in English.
pub(super) type Said = (String, String);

pub(super) fn said(ko: impl Into<String>, en: impl Into<String>) -> Said {
    (ko.into(), en.into())
}

/// An order to change a resource is always checked, also when the plan forgot to ask for it.
pub(super) fn judge_every_order(plan: &mut EvidencePlan) {
    if plan.intent != "change_resource" {
        return;
    }
    let target = plan.lookups.iter().find(|l| l.source == "resource").cloned().unwrap_or_default();
    if !plan.lookups.iter().any(|l| l.source == SOURCE) {
        plan.lookups.push(EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() });
    }
    for lookup in plan.lookups.iter_mut().filter(|l| l.source == SOURCE) {
        if lookup.names.is_empty() && lookup.resource_groups.is_empty() {
            lookup.names.clone_from(&target.names);
            lookup.resource_groups.clone_from(&target.resource_groups);
        }
        if !plan.order.action.is_empty() {
            lookup.act.clone_from(&plan.order.action);
        }
    }
}

/// The role that the identity of changes lacks at each resource of an order, when FDAI could make the change with it.
/// An action that only records changes nothing, so it needs no right.
pub(super) fn missing_rights(judged: Option<&Value>) -> Vec<Value> {
    judged.map(|j| list(&j["targets"])).unwrap_or_default().iter().filter_map(|target| {
        let executor = &target["executor"];
        let only_the_role = target["fdai_has_action"] == true && target["action_mode"] == "enforce" && target["stopped"].is_null()
            && !list(&executor["missing"]).is_empty() && list(&executor["denied_by"]).is_empty();
        let (principal, role) = (executor["principal_id"].as_str()?, target["usual_role"].as_str()?);
        only_the_role.then(|| json!({
            "principal": principal, "role": role, "scope": target["target"], "action": executor["missing"][0],
            "is_person": false, "lendable": false, "only_lent": false, "for_change": true
        }))
    }).take(4).collect()
}

/// `Microsoft.Network/applicationGateways korea central` names a type and a region.
fn type_and_region(text: &str) -> (String, String) {
    let (kind, region) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
    let is_type = kind.split_once('/').is_some_and(|(provider, name)| provider.contains('.') && !name.is_empty())
        && kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '/');
    let is_region = region.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ');
    (
        if is_type { kind.to_string() } else { String::new() },
        if is_type && is_region { region.trim().to_string() } else { String::new() },
    )
}

/// The record for the model, and the answer of Core for the sentence of an order.
pub(super) async fn judge(state: &AppState, auth: &SafeAuthHeaders, lookup: &EvidenceLookup, order: &PlanOrder) -> (LookupResult, Option<Value>) {
    let (kind, region) = type_and_region(&lookup.text);
    let body = json!({
        "names": lookup.names.iter().take(6).collect::<Vec<_>>(),
        "groups": lookup.resource_groups.iter().take(6).collect::<Vec<_>>(),
        "act": lookup.act, "type": kind, "location": region, "app": order.app, "count": order.count,
    });
    let answer = ask_core(state, auth, "/internal/change/judge", &body).await;
    (record_of(lookup, answer.as_ref()), answer)
}

fn record_of(lookup: &EvidenceLookup, answer: Option<&Value>) -> LookupResult {
    let place = lookup.names.iter().chain(&lookup.resource_groups).cloned().collect::<Vec<_>>().join(", ");
    let mut record = LookupResult {
        source: String::from(SOURCE),
        what: format!(
            "whether FDAI can {} {}",
            if lookup.act.is_empty() { "make a change" } else { &lookup.act },
            if place.is_empty() { "in Azure" } else { &place }
        ),
        lines: vec![String::from(NOT_READ), String::from(NEVER)],
        ..LookupResult::default()
    };
    let Some(answer) = answer.filter(|a| a["targets"].is_array()) else {
        return record;
    };
    let targets = list(&answer["targets"]);
    record.total = i64::try_from(targets.len()).ok();
    record.listed = targets.len();
    record.observed_at = clean(&answer["checked_at"]);
    record.lines = vec![String::from(
        "Read from Azure and from the settings of FDAI just now. It is about FDAI itself, not about what a person may do. Give the reasons with their names, and never call an unchecked point fine.",
    )];
    record.lines.extend(cluster_lines(&answer["apps"]).into_iter().map(|(_, en)| en));
    if targets.is_empty() && !place.is_empty() && answer["apps"].is_null() {
        record.lines.push(format!("No resource or resource group named {place} is in the inventory, so nothing was checked there."));
    }
    for target in targets {
        let name = short(target);
        record.lines.push(format!("- {name}: {}", verdict_of(target).1));
        record.lines.extend(super::revision_orders::revision_lines(target).into_iter().map(|(_, en)| format!("  - {en}")));
        let revisions = list(&target["revisions"]["revisions"]);
        record.identifiers.extend(revisions.iter().map(|one| clean(&one["name"])));
        record.lines.extend(reasons(target, &lookup.act).into_iter().map(|(_, en)| format!("  - {en}")));
        record.identifiers.extend([name, clean(&target["usual_role"])]);
        for lock in list(&target["locks"]) {
            record.identifiers.extend([clean(&lock["name"]), clean(&lock["on"])]);
        }
        for rule in list(&target["policy"]["refusals"]).iter().chain(list(&target["policy"]["conditions"])) {
            record.identifiers.push(clean(&rule["policy"]));
        }
        record.identifiers.extend(list(&target["operations"]).iter().map(clean));
    }
    if answer["more_targets"] == true {
        record.lines.push(String::from("More resources have this name. Only the first ones were checked: ask which one is meant."));
    }
    record.lines.extend(abilities(&answer["fdai"]));
    record.identifiers.extend(list(&answer["fdai"]["actions"]).iter().map(|a| clean(&a["action"])));
    record.identifiers.retain(|name| name.len() >= 2);
    record.identifiers.dedup();
    record
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Names and notes come from Azure, so they stand in one line and can't end the code marks around them.
fn clean(value: &Value) -> String {
    let text = redact_sensitive_text(value.as_str().unwrap_or(""));
    text.replace('`', "'").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

fn short(target: &Value) -> String {
    let id = clean(&target["target"]);
    app_name(&id).unwrap_or_else(|| id.rsplit('/').next().unwrap_or("").to_string())
}

/// `namespace/name (cluster)` of an app inside a cluster.
pub(super) fn app_name(id: &str) -> Option<String> {
    let app = Workload::of(id)?;
    Some(format!("{}/{} ({})", app.namespace, app.name, app.cluster.rsplit('/').next().unwrap_or("")))
}

/// The apps that the clusters listed for the asked name, as their id and number of copies.
pub(super) fn apps_found(judged: Option<&Value>) -> Vec<(String, Option<i64>)> {
    let found = judged.map(|j| list(&j["apps"]["found"])).unwrap_or_default();
    found.iter().filter_map(|app| Some((app["target"].as_str()?.to_string(), app["replicas"].as_i64()))).collect()
}

/// What the look into the clusters showed. A cluster that could not be read may hold the app.
pub(super) fn cluster_lines(apps: &Value) -> Vec<Said> {
    if !apps.is_object() {
        return Vec::new();
    }
    let asked = clean(&apps["asked"]);
    let mut out: Vec<Said> = list(&apps["found"]).iter().map(|app| {
        let (name, copies) = (short(app), app["replicas"].as_i64().unwrap_or(0));
        said(format!("앱 `{name}`의 복제본은 지금 {copies}개입니다."), format!("The app `{name}` is told to have {copies} replicas now."))
    }).collect();
    if list(&apps["found"]).is_empty() {
        out.push(said(format!("AKS 클러스터에서 이름이 `{asked}`인 앱을 찾지 못했습니다."), format!("No AKS cluster that could be read has an app `{asked}`.")));
    }
    if list(&apps["clusters"]).is_empty() {
        out.push(said("인벤토리에 AKS 클러스터가 없습니다.", "The inventory holds no AKS cluster."));
    }
    for cluster in list(&apps["clusters"]).iter().filter(|cluster| cluster["problem"].is_string()) {
        let name = clean(&cluster["cluster"]).rsplit('/').next().unwrap_or("").to_string();
        let problem = clean(&cluster["problem"]);
        let (ko, en) = match problem.as_str() {
            "the_cluster_is_stopped" => ("클러스터가 중지돼 있습니다", "it is stopped"),
            "the_cluster_has_no_entra_sign_in" => ("Entra 로그인을 쓰지 않는 클러스터라서 FDAI가 들어가지 않습니다", "it has no Entra sign-in, so FDAI does not enter it"),
            other if other.contains("may not ask for the address of the cluster") => (
                "FDAI의 읽기 ID에 'Azure Kubernetes Service Cluster User Role' 역할이 없습니다",
                "the reader identity of FDAI has no role `Azure Kubernetes Service Cluster User Role` there",
            ),
            other if other.contains("API is not reachable") || other.contains("API did not answer in time") => (
                "클러스터의 API 서버에 연결하지 못했습니다. 방화벽에서 `*.hcp.<지역>.azmk8s.io`의 443 포트를 허용했는지 확인하세요",
                "its API server is not reachable. Check whether the firewall allows `*.hcp.<region>.azmk8s.io` on port 443",
            ),
            // The words of the service are for the log, and not for a person.
            _ => ("클러스터 안을 읽지 못했습니다", "the inside of the cluster could not be read"),
        };
        out.push(said(format!("`{name}` 클러스터는 확인하지 못했습니다: {ko}."), format!("The cluster `{name}` could not be checked: {en}.")));
    }
    out
}

fn joined(items: &[Value]) -> String {
    items.iter().map(|item| format!("`{}`", clean(item))).collect::<Vec<_>>().join(", ")
}

/// This follows from the program itself, so it holds also when nothing could be read.
const NEVER: &str = "The only thing that FDAI can create in Azure is an application gateway with a web application firewall in front of web servers (ops.deploy-waf-gateway), and it can delete that again. The only other thing that it can delete is a managed disk that no machine has used for a month, and it keeps a snapshot of it. It has no way to create or delete any other Azure resource, and it makes a change only after another person approved it.";

/// What FDAI can do at all, for the question what it can't.
fn abilities(fdai: &Value) -> Vec<String> {
    let of_mode = |mode: &str| {
        let actions: Vec<Value> = list(&fdai["actions"]).iter().filter(|a| a["mode"] == mode).map(|a| a["action"].clone()).collect();
        if actions.is_empty() { String::from("none") } else { joined(&actions) }
    };
    let mut out = vec![
        format!("{NEVER} It can make no other change than those in these two lists."),
        format!("Changes it may carry out now: {}", of_mode("enforce")),
        format!("Changes in shadow mode, which it only records and does not carry out: {}", of_mode("shadow")),
    ];
    if fdai["executor_connected"] != true {
        out.push(String::from("The service that carries out changes is not connected here, so at the moment it carries out none."));
    }
    if let Some(reason) = fdai["stopped"].as_str() {
        out.push(format!("A person stopped every change: {reason}"));
    }
    out
}

pub(super) fn verdict_of(target: &Value) -> Said {
    match target["verdict"].as_str() {
        Some("can") => said("확인한 범위에서는 막는 것이 없습니다.", "nothing that was checked stops it."),
        Some("cannot") => said("지금은 할 수 없습니다.", "not possible now."),
        Some("no_change_named") => said("어떤 변경인지 정해지지 않아 걸린 제한만 확인했습니다.", "no change was named, so only the limits that hold there were read."),
        _ => said("확인하지 못한 항목이 있어 가능한지 단정할 수 없습니다.", "unknown, because a check could not be read."),
    }
}

/// Every point that was checked for one resource, the obstacles with their names.
pub(super) fn reasons(target: &Value, act: &str) -> Vec<Said> {
    let mut out = Vec::new();
    if !act.is_empty() && target["fdai_has_action"] != true {
        out.push(match act {
            "create" => said("FDAI에는 아직 이 리소스를 만드는 기능이 없습니다.", "FDAI has no way to create this resource yet."),
            "delete" => said("FDAI에는 이 리소스를 삭제하는 기능이 없습니다.", "FDAI has no way to delete this resource."),
            _ => said("FDAI에는 이 리소스에 이 작업을 하는 조치가 없습니다.", "FDAI has no action that does this to this resource."),
        });
    }
    if let Some(reason) = target["stopped"].as_str() {
        out.push(said(format!("사람이 모든 변경 실행을 멈춰 두었습니다(`{reason}`)."), format!("A person stopped every change (`{reason}`).")));
    }
    if target["action_mode"] == "shadow" {
        out.push(said(
            "이 조치는 아직 결과만 기록하는 단계(shadow)라서, 승인해도 실제로 바뀌지 않습니다.",
            "This action is still in shadow mode: it records the outcome and changes nothing, even when it is approved.",
        ));
    }
    let role = Some(clean(&target["usual_role"])).filter(|role| !role.is_empty());
    out.extend(executor_reasons(&target["executor"], !list(&target["operations"]).is_empty(), role.as_deref()));
    out.extend(lock_reasons(&target["locks"], act));
    out.extend(policy_reasons(target));
    out
}

fn executor_reasons(executor: &Value, has_operation: bool, role: Option<&str>) -> Vec<Said> {
    let needed = role.map_or_else(Said::default, |role| {
        said(format!(" 이 작업에 보통 필요한 역할은 `{role}`입니다."), format!(" The usual role for this is `{role}`."))
    });
    if executor["connected"] != true {
        return vec![said(
            format!("변경을 실행하는 서비스가 이 환경에 연결돼 있지 않습니다. 그래서 그 계정의 권한은 확인하지 못했습니다.{}", needed.0),
            format!("The service that carries out changes is not connected here, so the rights of its identity were not checked.{}", needed.1),
        )];
    }
    if executor["read"] != true {
        return vec![said(
            format!("변경을 실행하는 계정의 권한을 읽지 못했습니다.{}", needed.0),
            format!("The rights of the identity that carries out changes could not be read.{}", needed.1),
        )];
    }
    if !has_operation {
        return if executor["has_any_role"] == true {
            Vec::new()
        } else {
            vec![said("변경을 실행하는 계정에 이 위치의 역할이 없습니다.", "The identity that carries out changes has no role here.")]
        };
    }
    let mut out = Vec::new();
    let (missing, denied) = (list(&executor["missing"]), list(&executor["denied_by"]));
    if !missing.is_empty() {
        out.push(said(
            format!("변경을 실행하는 계정에 권한이 없습니다: {}.{}", joined(missing), needed.0),
            format!("The identity that carries out changes lacks {}.{}", joined(missing), needed.1),
        ));
    }
    if !denied.is_empty() {
        out.push(said(format!("거부 할당 {} 때문에 막힙니다.", joined(denied)), format!("The deny assignment {} stops it.", joined(denied))));
    }
    if executor["deny_rules_unsure"] == true {
        out.push(said("거부 할당은 확인하지 못했습니다.", "Whether a deny assignment stops it could not be checked."));
    }
    if out.is_empty() {
        out.push(said("변경을 실행하는 계정에 필요한 권한이 있습니다.", "The identity that carries out changes has the rights for it."));
    }
    out
}

fn lock_reasons(locks: &Value, act: &str) -> Vec<Said> {
    let Some(locks) = locks.as_array() else {
        return vec![said("잠금을 읽지 못했습니다.", "The locks could not be read.")];
    };
    if locks.is_empty() {
        return vec![said("걸린 잠금이 없습니다.", "No lock holds here.")];
    }
    locks.iter().map(|lock| {
        let (name, on, level) = (clean(&lock["name"]), clean(&lock["on"]), clean(&lock["level"]));
        let forbids = if level.eq_ignore_ascii_case("ReadOnly") {
            ("변경과 삭제를", "changes and deletion")
        } else {
            ("삭제를", "deletion")
        };
        let effect = match (act.is_empty(), lock["stops"] == true) {
            (false, true) => ("이 작업을 막습니다", "stops this"),
            (false, false) => ("이 작업은 막지 않습니다", "does not stop this"),
            (true, _) => ("새 작업에도 적용됩니다", "holds for every request"),
        };
        let note = Some(clean(&lock["note"])).filter(|n| !n.is_empty());
        said(
            format!(
                "`{on}`에 걸린 잠금 `{name}`({level})은 {} 막는 잠금이며, {}.{}",
                forbids.0, effect.0, note.as_ref().map(|n| format!(" 잠금 메모: {n}")).unwrap_or_default()
            ),
            format!(
                "The lock `{name}` ({level}) on `{on}` forbids {} and {}.{}",
                forbids.1, effect.1, note.as_ref().map(|n| format!(" Its note: {n}")).unwrap_or_default()
            ),
        )
    }).collect()
}

fn policy_reasons(target: &Value) -> Vec<Said> {
    let writes = list(&target["operations"]).iter().any(|op| {
        op.as_str().is_some_and(|op| op.ends_with("/write") || op.ends_with("/delete"))
    });
    if target["policy_wanted"] != true {
        return if writes {
            vec![said("Azure Policy가 이 작업을 막는지는 확인하지 않았습니다.", "Whether Azure Policy stops this was not checked.")]
        } else {
            Vec::new()
        };
    }
    let offer = &target["offer"];
    let place = clean(&target["location"]);
    let mut out = Vec::new();
    if offer.is_null() {
        out.push(said("Azure가 이 종류를 제공하는지 읽지 못했습니다.", "Whether Azure offers this type could not be read."));
    } else if offer["type_known"] == false {
        out.push(said("Azure에 그런 리소스 종류가 없습니다. 종류 이름을 확인해 주세요.", "Azure has no such resource type. Check its name."));
        return out;
    } else {
        if offer["registered"] == false {
            out.push(said("이 구독에 해당 리소스 공급자가 등록돼 있지 않습니다.", "The resource provider is not registered in this subscription."));
        }
        if offer["in_region"] == false {
            out.push(said(format!("`{place}` 리전에서는 이 종류를 제공하지 않습니다."), format!("Azure does not offer this type in `{place}`.")));
        }
    }
    if target["policy_checked"] != true {
        out.push(said("Azure Policy를 확인하지 못했습니다.", "Azure Policy could not be checked."));
        return out;
    }
    let refusals = list(&target["policy"]["refusals"]);
    for rule in refusals {
        let (policy, reason) = (clean(&rule["policy"]), clean(&rule["reason"]));
        out.push(said(
            format!("Azure Policy `{policy}` 때문에 `{place}` 리전에는 만들 수 없습니다. 정책이 밝힌 이유: {reason}"),
            format!("Azure Policy `{policy}` refuses it in `{place}`: {reason}"),
        ));
    }
    for rule in list(&target["policy"]["conditions"]) {
        let (field, policy, result) = (clean(&rule["field"]), clean(&rule["policy"]), clean(&rule["result"]));
        out.push(said(
            format!("Azure Policy `{policy}`에 `{field}` 항목 조건이 있습니다({result})."),
            format!("Azure Policy `{policy}` has a condition for `{field}` ({result})."),
        ));
    }
    if refusals.is_empty() {
        out.push(said(
            format!("종류와 리전(`{place}`)만으로 확인했을 때 거부하는 Azure Policy는 없습니다. 세부 설정에 따라 달라질 수 있습니다."),
            format!("Checked with only the type and the region (`{place}`), no Azure Policy refuses it. The detailed settings can still change that."),
        ));
    }
    out
}

/// The check of one order as sentences, with the verdict first. Empty when Core gave no answer.
pub(super) fn order_check(judged: Option<&Value>, act: &str, english: bool) -> String {
    let pick = |(ko, en): Said| if english { en } else { ko };
    let targets = judged.map(|j| list(&j["targets"])).unwrap_or_default();
    if targets.is_empty() {
        return String::from(if english {
            "Whether FDAI could carry it out could not be checked."
        } else {
            "실행할 수 있는지는 확인하지 못했습니다."
        });
    }
    targets.iter().map(|target| {
        let head = pick(match target["verdict"].as_str() {
            Some("cannot") if target["fdai_has_action"] == true => said("지금 상태로는 승인돼도 실행되지 않습니다.", "As things stand, it would not be carried out even after approval."),
            _ => verdict_of(target),
        });
        let lines: String = reasons(target, act).into_iter().map(|r| format!("\n- {}", pick(r))).collect();
        format!("**{}**: {head}{lines}", short(target))
    }).collect::<Vec<_>>().join("\n\n")
}

/// What the approver reads about a request from chat. The dry run comes later, right before the change.
pub(super) fn request_note(check: &str, english: bool) -> String {
    let said = if english {
        "The request came from chat, without a dry run. The dry run happens right before the change."
    } else {
        "채팅에서 만든 요청이며, 요청할 때는 모의 실행을 하지 않았습니다. 모의 실행은 실행하기 직전에 합니다."
    };
    let checked = match (check.is_empty(), english) {
        (true, _) => String::new(),
        (_, true) => format!(" Checked at the request: {}", check.replace("**", "")),
        _ => format!(" 요청할 때 확인한 조건: {}", check.replace("**", "")),
    };
    format!("{said}{checked}").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(1500).collect()
}

/// The same check for an order that no action fits. What holds for another action of the resource, such
/// as its shadow mode, says nothing about this order.
pub(super) fn without_action(judged: Option<&Value>) -> Option<Value> {
    let mut judged = judged?.clone();
    for target in judged["targets"].as_array_mut().into_iter().flatten() {
        target["fdai_has_action"] = json!(false);
        target["action_mode"] = Value::Null;
        target["verdict"] = json!("cannot");
    }
    Some(judged)
}

/// What chat may offer for all of these resources. Anything else would be refused after sending.
pub(super) fn offered(ids: &[String], known: &[String]) -> Vec<&'static str> {
    let Some((first, others)) = ids.split_first() else {
        return Vec::new();
    };
    change::requestable(first)
        .into_iter()
        .filter(|a| known.iter().any(|k| k == a) && others.iter().all(|id| change::requestable(id).contains(a)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm(extra: Value) -> Value {
        let mut target = json!({
            "target": "scope-0/resource-group/rg-a/providers/microsoft.compute/virtualmachines/vm-a",
            "verdict": "cannot", "fdai_has_action": true, "location": "koreacentral",
            "operations": ["microsoft.compute/virtualmachines/start/action"],
            "executor": {"connected": true, "read": true, "missing": [], "denied_by": [], "deny_rules_unsure": false},
            "locks": [], "policy_wanted": false,
        });
        for (key, value) in extra.as_object().cloned().unwrap_or_default() {
            target[key] = value;
        }
        target
    }

    fn korean(target: &Value, act: &str) -> String {
        reasons(target, act).into_iter().map(|(ko, _)| ko).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn every_order_is_checked_with_its_action_and_target() {
        let mut plan = EvidencePlan { intent: String::from("change_resource"), ..EvidencePlan::default() };
        plan.order.action = String::from("ops.start-vm");
        plan.lookups = vec![EvidenceLookup { source: String::from("resource"), names: vec![String::from("vm-a")], ..EvidenceLookup::default() }];
        judge_every_order(&mut plan);
        assert_eq!((plan.lookups[1].source.as_str(), plan.lookups[1].act.as_str()), (SOURCE, "ops.start-vm"));
        assert_eq!(plan.lookups[1].names, ["vm-a"]);
        let mut question = EvidencePlan { intent: String::from("answer"), ..EvidencePlan::default() };
        judge_every_order(&mut question);
        assert!(question.lookups.is_empty());
    }

    #[test]
    fn a_type_and_its_region_are_read_and_other_text_is_not() {
        assert_eq!(type_and_region("Microsoft.Network/applicationGateways korea central"),
            (String::from("Microsoft.Network/applicationGateways"), String::from("korea central")));
        assert_eq!(type_and_region("application gateway"), (String::new(), String::new()));
        assert_eq!(type_and_region(""), (String::new(), String::new()));
    }

    #[test]
    fn a_missing_right_names_the_role_and_a_lock_names_itself() {
        let target = vm(json!({
            "executor": {"connected": true, "read": true, "missing": ["microsoft.compute/virtualmachines/delete"], "denied_by": [], "deny_rules_unsure": false},
            "operations": ["microsoft.compute/virtualmachines/delete"], "fdai_has_action": false,
            "usual_role": "Virtual Machine Contributor",
            "locks": [{"name": "keep", "level": "CanNotDelete", "note": "never `delete`", "on": "rg-a", "stops": true}],
        }));
        let text = korean(&target, "delete");
        for part in ["삭제하는 기능이 없습니다", "Virtual Machine Contributor", "`keep`", "이 작업을 막습니다", "never 'delete'", "Azure Policy가 이 작업을 막는지는 확인하지 않았습니다"] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }

    #[test]
    fn only_a_right_that_is_the_last_obstacle_is_offered() {
        let of = |more: Value| {
            let mut target = json!({"target": "/subscriptions/s/resourceGroups/g/providers/p/t/n", "fdai_has_action": true, "action_mode": "enforce", "stopped": null, "usual_role": "Virtual Machine Contributor",
                "executor": {"principal_id": "me", "missing": ["microsoft.compute/virtualmachines/start/action"], "denied_by": []}});
            more.as_object().expect("object").iter().for_each(|(key, value)| target[key] = value.clone());
            missing_rights(Some(&json!({"targets": [target]})))
        };
        let open = of(json!({}));
        assert_eq!((open.len(), &open[0]["role"], &open[0]["for_change"]), (1, &json!("Virtual Machine Contributor"), &json!(true)));
        for stopped in [json!({"action_mode": "shadow"}), json!({"fdai_has_action": false}), json!({"stopped": "holiday"}), json!({"executor": {"principal_id": "me", "missing": []}}), json!({"executor": {"principal_id": "me", "missing": ["x"], "denied_by": ["rule"]}})] {
            assert!(of(stopped.clone()).is_empty(), "{stopped}");
        }
        assert!(missing_rights(None).is_empty());
    }

    #[test]
    fn an_order_without_an_action_says_nothing_about_other_actions() {
        let judged = json!({"targets": [vm(json!({"action_mode": "shadow"}))]});
        assert!(order_check(Some(&judged), "change", false).contains("shadow"));
        let text = order_check(without_action(Some(&judged)).as_ref(), "change", false);
        assert!(text.contains("조치가 없습니다") && !text.contains("shadow") && !text.contains("승인돼도"), "{text}");
    }

    #[test]
    fn what_was_not_read_is_never_told_as_fine() {
        let text = korean(&vm(json!({"locks": null, "executor": {"connected": true, "read": false}})), "ops.start-vm");
        assert!(text.contains("잠금을 읽지 못했습니다") && text.contains("권한을 읽지 못했습니다"), "{text}");
        assert!(!text.contains("권한이 있습니다"), "{text}");
        let apart = korean(&vm(json!({"executor": {"connected": false}})), "ops.start-vm");
        assert!(apart.contains("연결돼 있지 않습니다"), "{apart}");
        let record = record_of(&EvidenceLookup { source: String::from(SOURCE), ..EvidenceLookup::default() }, None);
        assert_eq!((record.total, record.lines.len()), (None, 2));
        assert!(order_check(None, "ops.start-vm", false).contains("확인하지 못했습니다"));
    }

    #[test]
    fn a_policy_that_refuses_is_told_with_its_reason() {
        let target = vm(json!({
            "policy_wanted": true, "policy_checked": true, "fdai_has_action": false, "location": "westeurope",
            "offer": {"type_known": true, "registered": true, "in_region": true},
            "policy": {"refusals": [{"policy": "region-rule", "reason": "not in this region"}], "conditions": []},
        }));
        let text = korean(&target, "create");
        assert!(text.contains("`region-rule`") && text.contains("not in this region") && !text.contains("거부하는 Azure Policy는 없습니다"), "{text}");
        let unknown = vm(json!({"policy_wanted": true, "offer": {"type_known": false}}));
        assert!(korean(&unknown, "create").contains("그런 리소스 종류가 없습니다"));
    }

    #[test]
    fn the_record_lists_what_fdai_can_do_and_keeps_every_name() {
        let answer = json!({
            "targets": [vm(json!({"locks": [{"name": "keep", "level": "CanNotDelete", "on": "rg-a", "stops": false}]}))],
            "checked_at": "2026-12-29T00:00:00Z",
            "fdai": {"stopped": null, "executor_connected": true, "actions": [
                {"action": "ops.start-vm", "mode": "enforce"}, {"action": "ops.scale-out", "mode": "shadow"}]},
        });
        let lookup = EvidenceLookup { source: String::from(SOURCE), act: String::from("ops.start-vm"), ..EvidenceLookup::default() };
        let record = record_of(&lookup, Some(&answer));
        let text = record.lines.join("\n");
        assert!(text.contains("carry out now: `ops.start-vm`") && text.contains("does not carry out: `ops.scale-out`"), "{text}");
        for name in ["vm-a", "keep", "rg-a", "ops.start-vm"] {
            assert!(record.identifiers.iter().any(|i| i == name), "{name}");
        }
    }
}
