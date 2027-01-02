// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What happens with an order that was given in chat.
//!
//! Chat carries nothing out. It prepares the request as a form with the values that the operator named,
//! and the operator sends it with one click to the same endpoint that the screen of that feature uses.
//! That endpoint checks the role, stores the request and, for a change, asks another person to approve.

use super::change_judgment::{app_name, apps_found, cluster_lines, offered, order_check, request_note, without_action, SOURCE as PERMISSION};
use super::*;
use crate::repos::chat::LookupResult;
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidencePlan, EvidencePlanCatalog};

/// The form under the answer, and what the answer has to say about the order.
#[derive(Default)]
pub(super) struct PlannedOrder {
    pub(super) form: Option<Value>,
    pub(super) statement_ko: String,
    pub(super) statement_en: String,
}

pub(super) fn field(key: &str, label: (&str, &str), kind: &str, value: &str) -> Value {
    json!({"key": key, "label_ko": label.0, "label_en": label.1, "type": kind, "value": value, "required": true})
}

pub(super) fn choice(key: &str, label: (&str, &str), value: &str, options: &[(&str, &str, &str)]) -> Value {
    let mut out = field(key, label, "select", value);
    out["options"] = options
        .iter()
        .map(|(v, ko, en)| json!({"value": v, "label_ko": ko, "label_en": en}))
        .collect();
    out
}

fn last_text<'a>(history: &'a [Value], role: &str) -> &'a str {
    history
        .iter()
        .rev()
        .find(|m| m["role"] == role)
        .and_then(|m| m["content"].as_str())
        .unwrap_or("")
        .trim()
}

fn short_name(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// `name (resource group)`, because several resources can share a name.
pub(super) fn name_with_group(id: &str) -> String {
    if let Some(app) = app_name(id) {
        return app;
    }
    let mut parts = id.split('/').skip_while(|p| *p != "resource-group");
    match parts.nth(1) {
        Some(group) if group != short_name(id) => format!("{} ({group})", short_name(id)),
        _ => short_name(id).to_string(),
    }
}

/// The resources that the order means. A lookup that lost the type or group it was asked for lists every
/// resource, and none of those was asked for.
fn asked_targets(plan: &EvidencePlan, results: &[LookupResult]) -> Vec<String> {
    let mut lookups = plan.lookups.iter().filter(|l| l.source == "resource").peekable();
    let lists_everything = lookups.peek().is_some() && lookups.all(|l| l.names.is_empty() && !l.unmatched.is_empty());
    if lists_everything { Vec::new() } else { targets(results) }
}

/// An order to restart or scale something in AKS that names no app. Neither a cluster nor all of its apps can
/// be restarted at once, so there is nothing to look up before the app is known.
pub(super) fn lacks_its_app(question: &str, plan: &EvidencePlan) -> bool {
    const AKS: &str = "kubernetes-cluster";
    let question = question.to_lowercase();
    let about_aks = plan.lookups.iter().any(|l| l.source == "resource" && l.types.iter().chain(&l.unmatched).any(|t| t == AKS))
        || ["aks", "kubernetes", "쿠버네티스"].iter().any(|word| question.contains(word));
    let act = plan.lookups.iter().find(|l| l.source == PERMISSION).map_or("", |l| l.act.as_str());
    let of_an_app = |action: &str| {
        action == "ops.restart-service" || action == fdai_agents::app_version::ROLLBACK || action.starts_with("ops.scale-")
    };
    let asked = of_an_app(&plan.order.action) || of_an_app(act)
        || plan.order.action.is_empty() && ["재시작", "다시 시작", "restart"].iter().any(|word| question.contains(word));
    let other = plan.lookups.iter().any(|l| l.source == "resource" && (!l.names.is_empty() || l.types.iter().any(|t| t != AKS)));
    plan.intent == "change_resource" && plan.order.app.is_empty() && about_aks && asked && !other
}

/// Whether the question names exactly this resource, and not only the start of a longer name.
fn is_named(question: &str, id: &str) -> bool {
    let (question, name) = (question.to_lowercase(), id.rsplit('/').next().unwrap_or(id).to_lowercase());
    let inside = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    !name.is_empty()
        && question.match_indices(&name).any(|(at, found)| {
            !inside(question[..at].chars().next_back()) && !inside(question[at + found.len()..].chars().next())
        })
}

/// Core looks up every part of a named resource, such as all databases of a server. When the question
/// names some of them, the order is about those alone.
fn only_named(question: &str, judged: &Value) -> Value {
    let mut judged = judged.clone();
    let all = judged["targets"].as_array().cloned().unwrap_or_default();
    let named: Vec<Value> = all.into_iter().filter(|t| t["target"].as_str().is_some_and(|id| is_named(question, id))).collect();
    if !named.is_empty() {
        judged["targets"] = json!(named);
        judged["more_targets"] = json!(false);
    }
    judged
}

/// Whether the agents propose this action for the resource, with a value that a rule names.
fn is_proposed_with_a_value(action: &str, resource: &str) -> bool {
    use fdai_agents::{change, diagnostics};
    change::possible(resource).contains(&action)
        || action == diagnostics::ENABLE && diagnostics::logs(&change::azure_type(resource)).is_some()
}

/// The Azure resources that the records show for the names in the order.
fn targets(results: &[LookupResult]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in results.iter().filter(|r| r.source == "resource").flat_map(|r| &r.resource_ids) {
        if !out.contains(id) && out.len() < 12 {
            out.push(id.clone());
        }
    }
    out
}

/// The names of the actions, as the approval screen shows them.
const ACTION_NAMES: &[(&str, &str, &str)] = &[
    ("remediate.tag-add", "태그 추가", "Add a tag"),
    ("remediate.set-tls-policy", "HTTPS와 TLS 보안 연결만 허용", "Allow only secure HTTPS and TLS connections"),
    ("remediate.disable-public-access", "공개 접근 끄기", "Turn off public access"),
    ("remediate.enable-rbac", "역할 기반 접근 켜기", "Turn on role-based access"),
    ("remediate.enable-backup-protection", "백업 보호 켜기", "Turn on backup protection"),
    ("remediate.restrict-network-access", "네트워크 접근 제한", "Restrict network access"),
    ("remediate.enable-encryption", "암호화 켜기", "Turn on encryption"),
    ("remediate.enable-tde", "데이터베이스 암호화 켜기", "Turn on database encryption"),
    ("remediate.assign-identity", "관리 ID 부여", "Assign a managed identity"),
    ("ops.start-vm", "가상 머신 시작", "Start a virtual machine"),
    ("ops.restart-service", "서비스 재시작", "Restart a service"),
    ("ops.deallocate-vm", "가상 머신 중지", "Deallocate a virtual machine"),
    ("ops.scale-out", "처리 용량 늘리기", "Scale out"),
    ("ops.scale-in", "처리 용량 줄이기", "Scale in"),
    ("ops.failover-primary", "예비 서버로 전환", "Fail over to the standby"),
    ("remediate.add-waf-rule", "WAF에 취약점 차단 규칙 추가", "Add firewall rules against a vulnerability"),
    ("ops.rollback-kubernetes-rollout", "AKS 앱을 이전 버전으로 되돌리기", "Return an AKS app to an earlier version"),
    ("remediate.set-retention-policy", "로그 보관 기간 바꾸기", "Change how long logs are kept"),
    ("ops.rollback-container-app", "이전 리비전으로 되돌리기", "Return to an earlier revision"),
    ("remediate.enable-diagnostic-settings", "진단 로그 켜기", "Turn on diagnostic logs"),
    ("remediate.enable-zone-redundancy", "가용성 영역 이중화 켜기", "Turn on zone redundancy"),
    ("remediate.enable-purge-protection", "영구 삭제 방지 켜기", "Turn on purge protection"),
    ("remediate.right-size", "사용량에 맞게 크기 조정", "Resize to fit the load"),
    ("remediate.remove-orphan-resource", "쓰지 않는 리소스 삭제", "Delete an unused resource"),
    ("remediate.right-size-role", "과도한 역할 권한 줄이기", "Reduce excessive role permissions"),
    ("ops.upsert-network-rule", "네트워크 규칙 추가 또는 변경", "Add or change a network rule"),
    ("ops.delete-network-rule", "네트워크 규칙 삭제", "Delete a network rule"),
    ("ops.deploy-waf-gateway", "WAF가 있는 Application Gateway 배포", "Deploy an application gateway with a firewall"),
];

pub(super) const APPROVAL_REQUEST: &str = "/api/v1/operations/incidents/hil-request";

/// In an edition without the approval queue nobody could answer a request, so the chat offers none. The
/// conditions that were checked stay, because they also hold for a change by hand.
pub(super) fn without_approvals(order: &mut PlannedOrder) {
    if order.form.as_ref().is_none_or(|form| form["endpoint"] != APPROVAL_REQUEST) {
        return;
    }
    order.form = None;
    let checks = |text: &str| text.split_once("\n\n").map_or_else(String::new, |(_, checks)| format!("\n\n{checks}"));
    order.statement_ko = format!(
        "실행하지 않았습니다. 이 에디션에는 승인 화면이 없어서 채팅으로 변경을 요청할 수 없습니다. 이 작업은 Azure Portal이나 배포 코드에서 해 주세요.{}",
        checks(&order.statement_ko)
    );
    order.statement_en = format!(
        "Nothing was changed. This edition has no approval screen, so the chat cannot request a change. Do this in the Azure portal or in the deployment code.{}",
        checks(&order.statement_en)
    );
}

/// Says on the request card for a restart that an owner lets people approve their own one.
pub(super) fn with_own_approval(order: &mut PlannedOrder, policy: Option<&Value>) {
    let Some(form) = order.form.as_mut().filter(|form| form["endpoint"] == APPROVAL_REQUEST) else {
        return;
    };
    let fields = form["fields"].as_array().into_iter().flatten();
    let action = fields.filter(|f| f["key"] == "action_type").find_map(|f| f["value"].as_str()).unwrap_or_default();
    if fdai_agents::promotion::own_approval(policy, action).is_none() {
        return;
    }
    form["note_ko"] = json!("보내면 승인 요청 목록에 올라갑니다. 되돌릴 수 없는 조치입니다. 소유자가 허용해 두어서, 승인 권한이 있으면 요청한 본인도 승인할 수 있고 그 사실이 감사 기록에 남습니다. 승인 뒤에도 실행 조건을 통과해야 실제로 실행됩니다.");
    form["note_en"] = json!("This goes to the approval queue. Nothing can undo this action. An owner allows it, so you can approve it yourself if you have the approver role, and the audit log says so. It must still pass the execution checks.");
}

pub(crate) fn action_name(action: &str) -> (&str, &str) {
    ACTION_NAMES.iter().find(|(known, _, _)| *known == action).map_or((action, action), |(_, ko, en)| (*ko, *en))
}

fn change_order(
    req: &ParsedStreamRequest,
    plan: &EvidencePlan,
    results: &[LookupResult],
    actions: &[String],
    judged: Option<&Value>,
) -> PlannedOrder {
    let act = plan.lookups.iter().find(|l| l.source == PERMISSION).map_or("", |l| l.act.as_str());
    let judged = judged.map(|judged| only_named(&req.raw_prompt, judged));
    let judged = judged.as_ref();
    let check = |english: bool| order_check(judged, act, english);
    if act == "create" {
        return PlannedOrder {
            form: None,
            statement_ko: format!("아무것도 만들지 않았습니다. FDAI는 아직 이 리소스를 만들 수 없습니다. 만들 때 걸리는 조건은 다음과 같이 확인했습니다.\n\n{}", check(false)),
            statement_en: format!("Nothing was created. FDAI cannot create this resource yet. This is what was checked for creating it.\n\n{}", check(true)),
        };
    }
    if super::retention_orders::is_meant(plan) {
        return super::retention_orders::order(req, plan, &asked_targets(plan, results), judged);
    }
    if super::revision_orders::is_meant(plan) && !(apps_found(judged).is_empty() && lacks_its_app(&req.raw_prompt, plan)) {
        return super::revision_orders::order(req, plan, judged);
    }
    if let Some(action) = super::rule_orders::meant(plan) {
        return super::rule_orders::order(req, plan, action, &asked_targets(plan, results), judged);
    }
    let apps = apps_found(judged);
    if apps.is_empty() && lacks_its_app(&req.raw_prompt, plan) {
        return PlannedOrder {
            form: None,
            statement_ko: String::from("실행하지 않았습니다. AKS에서는 앱을 하나씩 재시작하거나 복제본 수를 바꾸거나 이전 버전으로 되돌릴 수 있는데, 어느 앱인지 질문에 없습니다. 앱 이름과 네임스페이스, 클러스터 이름을 알려 주세요."),
            statement_en: String::from("Nothing was changed. In AKS one app at a time can be restarted, scaled or returned to an earlier version, and the order names none. Give the name of the app, its namespace and the name of the cluster."),
        };
    }
    let mut targets = asked_targets(plan, results);
    // Without an answer about clusters, Core found the name among the Azure resources.
    let outside = judged.is_some_and(|j| j["apps"].is_null() && j["targets"].as_array().is_some_and(|all| !all.is_empty()));
    let in_cluster = (!plan.order.app.is_empty() && !outside) || (targets.is_empty() && !apps.is_empty());
    if in_cluster {
        targets = apps.iter().map(|(id, _)| id.clone()).collect();
        let shown = |english: bool| {
            let lines = cluster_lines(judged.map_or(&Value::Null, |j| &j["apps"]));
            lines.into_iter().map(|(ko, en)| format!("\n- {}", if english { en } else { ko })).collect::<String>()
        };
        let already = plan.order.count > 0 && act.starts_with("ops.scale-") && matches!(apps.as_slice(), [(_, Some(now))] if *now == plan.order.count);
        if already || targets.is_empty() {
            let (ko, en) = if already {
                ("복제본이 이미 요청한 개수입니다.", "It already has the wanted number of replicas.")
            } else {
                ("바꿀 앱을 찾지 못했습니다. 앱 이름과 네임스페이스, 클러스터 이름을 알려 주세요.", "The app was not found. Give its name, its namespace and the name of the cluster.")
            };
            return PlannedOrder {
                form: None,
                statement_ko: format!("실행하지 않았습니다. {ko}\n{}", shown(false)),
                statement_en: format!("Nothing was changed. {en}\n{}", shown(true)),
            };
        }
    }
    if targets.is_empty() && !outside {
        return PlannedOrder {
            form: None,
            statement_ko: String::from("실행하지 않았습니다. 바꿀 대상을 현재 인벤토리에서 찾지 못했습니다. 리소스 이름을 정확히 알려 주세요."),
            statement_en: String::from("Nothing was changed. The target is not in the current inventory. Give the exact name of the resource."),
        };
    }
    // The plan names the action twice. Sometimes only the check of the permission has it.
    let action = if plan.order.action.is_empty() { act } else { plan.order.action.as_str() };
    // The cluster knows how many copies run, so Core knows whether the wanted number is more or fewer.
    let action = judged.and_then(|j| j["act"].as_str()).filter(|act| in_cluster && !act.is_empty()).unwrap_or(action);
    let fits = |id: &String| offered(std::slice::from_ref(id), actions).contains(&action);
    if !in_cluster && !targets.iter().any(fits) {
        // Core looked further, for example for the databases of the named server.
        let found = judged.and_then(|j| j["targets"].as_array()).into_iter().flatten();
        let found: Vec<String> = found.filter_map(|t| t["target"].as_str().map(String::from)).filter(fits).collect();
        if !found.is_empty() {
            targets = found;
        }
    }
    let possible = offered(&targets, actions);
    let asked = targets.clone();
    targets.retain(|id| offered(std::slice::from_ref(id), actions).contains(&action));
    if targets.is_empty() && asked.iter().any(|id| is_proposed_with_a_value(action, id)) {
        return PlannedOrder {
            form: None,
            statement_ko: format!("실행하지 않았습니다. '{}' 조치는 바꿀 값을 정해야 해서 채팅으로는 요청할 수 없습니다. 에이전트가 점검에서 이 문제를 찾으면 값을 정해 승인 대기함에 올리니, 승인 대기함에서 확인해 주세요.\n\n{}", action_name(action).0, check(false)),
            statement_en: format!("Nothing was changed. \"{}\" needs a value, so the chat cannot request it. When the agents find this problem, they choose the value and put the change into the approval queue. Look there.\n\n{}", action_name(action).1, check(true)),
        };
    }
    if targets.is_empty() {
        let judged = without_action(judged);
        let check = |english: bool| order_check(judged.as_ref(), act, english);
        let names: Vec<(&str, &str)> = possible.iter().map(|a| action_name(a)).collect();
        let list_ko = names.iter().map(|(ko, _)| format!("'{ko}'")).collect::<Vec<_>>().join(", ");
        let list_en = names.iter().map(|(_, en)| format!("\"{en}\"")).collect::<Vec<_>>().join(", ");
        let (ko, en) = if names.is_empty() {
            (String::from("이 리소스에 요청할 수 있는 조치는 없습니다."), String::from("There is no action to request for this resource."))
        } else {
            (format!("이 리소스에 요청할 수 있는 조치는 {list_ko}입니다."), format!("The actions to request for this resource are {list_en}."))
        };
        return PlannedOrder {
            form: None,
            statement_ko: format!("실행하지 않았습니다. FDAI에는 이 요청을 그대로 처리하는 조치가 없어, 승인 요청도 만들 수 없습니다. {ko} 이 작업은 Azure Portal이나 배포 코드에서 해 주세요.\n\n{}", check(false)),
            statement_en: format!("Nothing was changed. FDAI has no action that does exactly this, so there is no approval request to make either. {en} Do this in the Azure portal or in the deployment code.\n\n{}", check(true)),
        };
    }
    let possible = offered(&targets, actions);
    let target_names: Vec<String> = targets.iter().map(|id| name_with_group(id)).collect();
    let target_options: Vec<(&str, &str, &str)> =
        targets.iter().zip(&target_names).map(|(id, name)| (id.as_str(), name.as_str(), name.as_str())).collect();
    let action_options: Vec<(&str, &str, &str)> = std::iter::once(action)
        .chain(possible.iter().copied().filter(|a| *a != action))
        .map(|a| {
            let (ko, en) = action_name(a);
            (a, ko, en)
        })
        .collect();
    // Nothing can undo a restart. One other person approves it.
    let forever = matches!(
        fdai_agents::change::plan(action, &targets[0], &fdai_agents::change::dated(action, &json!({}), 1)),
        Ok(Some(change)) if change.is_forward_only()
    );
    let (note_ko, note_en) = if forever {
        ("보내면 승인 요청 목록에 올라갑니다. 되돌릴 수 없는 조치이고, 요청한 사람이 아닌 다른 한 사람이 승인해야 합니다. 승인 뒤에도 실행 조건을 통과해야 실제로 실행됩니다.",
         "This goes to the approval queue. Nothing can undo this action, and one person other than you must approve it. It must still pass the execution checks.")
    } else {
        ("보내면 승인 요청 목록에 올라갑니다. 다른 사람이 승인해야 하고, 승인 뒤에도 실행 조건을 통과해야 실제로 바뀝니다.",
         "This goes to the approval queue. Another person must approve it, and the change must still pass the execution checks.")
    };
    let first = if targets.len() == 1 { targets[0].as_str() } else { "" };
    let mut fields = vec![
        choice("target_resource_ref", ("대상", "Target"), first, &target_options),
        choice("action_type", ("조치", "Action"), action, &action_options),
    ];
    if in_cluster && action.starts_with("ops.scale-") {
        let count = if plan.order.count > 0 { plan.order.count.to_string() } else { String::new() };
        let mut number = field("replica_count", ("복제본 수(비워 두면 1개씩 조절)", "Replicas (empty: one more or one fewer)"), "number", &count);
        (number["required"], number["min"], number["max"]) = (json!(false), json!(1), json!(fdai_agents::workload::MOST_REPLICAS));
        fields.push(number);
    }
    fields.extend([
        choice("mode", ("승인되면", "When approved"), "enforce", &[
            ("enforce", "실제로 실행", "Carry it out"),
            ("shadow", "실행하지 않고 결과만 기록", "Record the outcome without a change"),
        ]),
        choice("severity", ("중요도", "Severity"), "medium", &SEVERITIES),
        field("reason", ("이유", "Reason"), "textarea", req.raw_prompt.trim()),
    ]);
    let summary = |english| request_note(&if targets.len() == 1 { check(english) } else { String::new() }, english);
    let named = |id: &str| if in_cluster { name_with_group(id) } else { short_name(id).to_string() };
    PlannedOrder {
        form: Some(json!({
            "kind": "order",
            "order": plan.intent,
            "title_ko": "변경 승인 요청",
            "title_en": "Request approval for a change",
            "note_ko": note_ko,
            "note_en": note_en,
            "submit_ko": "승인 요청 보내기",
            "submit_en": "Send for approval",
            "endpoint": APPROVAL_REQUEST,
            "body": {
                "correlation_id": format!("chat-{}", req.request_id),
                "idempotency_key": format!("chat-order-{}", req.request_id),
                "title": plan.reading,
                // The queue shows these to the approver, so they say what is known and nothing more.
                "rollback_ref": format!("조치 유형 {action}에 정해진 방식"),
                "stop_condition": format!("조치 유형 {action}에 정해진 조건"),
                "blast_radius": "선택한 리소스 1개",
                "dry_run_summary": summary(false),
                "dry_run_summary_en": summary(true),
            },
            "fields": fields,
        })),
        statement_ko: format!(
            "아직 실행하지 않았습니다. 채팅은 리소스를 직접 바꾸지 않습니다. 아래에서 대상({})과 조치({})를 확인하고 보내면 승인 요청으로 등록됩니다.\n\n{}",
            if targets.len() == 1 { format!("`{}`", named(&targets[0])) } else { format!("후보 {}개", targets.len()) },
            action_name(action).0,
            check(false)
        ),
        statement_en: format!(
            "Nothing was changed yet, because chat never changes a resource itself. Check the target ({}) and the action ({}) below and send it to register an approval request.\n\n{}",
            if targets.len() == 1 { format!("`{}`", named(&targets[0])) } else { format!("{} candidates", targets.len()) },
            action_name(action).1,
            check(true)
        ),
    }
}

pub(super) const SEVERITIES: [(&str, &str, &str); 4] = [
    ("critical", "심각", "Critical"),
    ("high", "높음", "High"),
    ("medium", "보통", "Medium"),
    ("low", "낮음", "Low"),
];

fn incident_order(req: &ParsedStreamRequest, plan: &EvidencePlan, results: &[LookupResult]) -> PlannedOrder {
    let targets = targets(results);
    let resource = targets
        .first()
        .map(|id| short_name(id).to_string())
        .or_else(|| results.iter().flat_map(|r| &r.identifiers).next().cloned())
        .unwrap_or_default();
    let scope = results
        .iter()
        .flat_map(|r| &r.resource_ids)
        .filter_map(|id| id.split('/').next())
        .find(|s| s.starts_with("scope-"))
        .unwrap_or("default");
    PlannedOrder {
        form: Some(json!({
            "kind": "order",
            "order": plan.intent,
            "title_ko": "인시던트 등록",
            "title_en": "Register an incident",
            "note_ko": "등록하면 인시던트 목록에 올라가고 조사가 시작됩니다. 리소스는 바뀌지 않습니다.",
            "note_en": "This adds it to the incident list and starts the investigation. No resource is changed.",
            "submit_ko": "인시던트 등록",
            "submit_en": "Register",
            "endpoint": "/api/v1/operations/incidents",
            "body": {"subscription": scope, "idempotency_key": format!("chat-order-{}", req.request_id)},
            "fields": [
                field("title", ("제목", "Title"), "text", &plan.order.title),
                choice("severity", ("심각도", "Severity"), if plan.order.severity.is_empty() { "medium" } else { &plan.order.severity }, &SEVERITIES),
                choice("vertical", ("분야", "Area"), "sre", &[("sre", "운영", "Operations"), ("security", "보안", "Security"), ("finops", "비용", "Cost")]),
                field("resource", ("대상 리소스", "Resource"), "text", &resource),
                field("summary", ("상황", "What is known"), "textarea", &plan.order.note),
            ],
        })),
        statement_ko: String::from("아직 등록하지 않았습니다. 아래 내용을 확인하고 등록해 주세요."),
        statement_en: String::from("It is not registered yet. Check the form below and register it."),
    }
}

/// A question that FDAI asks again at a set time, in the words of the operator.
fn check_order(req: &ParsedStreamRequest, plan: &EvidencePlan, asked: &str) -> PlannedOrder {
    let at = if plan.order.at.is_empty() { "09:00" } else { &plan.order.at };
    let cadence = if plan.order.cadence.is_empty() { "daily" } else { &plan.order.cadence };
    let question = [&plan.order.note, &plan.reading].into_iter().find(|text| !text.trim().is_empty()).unwrap_or(&req.raw_prompt);
    let only_changes = ["달라", "바뀌", "변하", "변경되면", "only when", "only if", "changes", "different"].iter().any(|word| asked.contains(word));
    let days = [("1", "월요일", "Monday"), ("2", "화요일", "Tuesday"), ("3", "수요일", "Wednesday"), ("4", "목요일", "Thursday"), ("5", "금요일", "Friday"), ("6", "토요일", "Saturday"), ("0", "일요일", "Sunday")];
    let form = json!({
        "kind": "order",
        "order": plan.intent,
        "title_ko": "정기 점검 만들기",
        "title_en": "Create a regular check",
        "note_ko": "정한 시각마다 이 질문을 다시 실행해 한 대화에 모으고 알림함으로 알립니다. 조회만 하며 아무것도 바꾸지 않습니다.",
        "note_en": "FDAI asks this question again at the chosen time, keeps the answers in one conversation and tells you in the inbox. It only reads.",
        "submit_ko": "점검 만들기",
        "submit_en": "Create",
        "endpoint": "/api/v1/chat/checks",
        "body": {"lang": if is_english_dominant_prompt(&req.raw_prompt) { "en" } else { "ko" }, "timezone": "Asia/Seoul"},
        "fields": [
            field("question", ("반복할 질문", "Question to repeat"), "textarea", question),
            field("name", ("이름", "Name"), "text", &plan.order.title),
            choice("cadence", ("주기", "How often"), cadence, &[
                ("hourly", "매시간", "Hourly"), ("daily", "매일", "Daily"), ("weekdays", "평일", "Weekdays"), ("weekly", "매주", "Weekly"), ("monthly", "매월 1일", "Monthly, on day 1"),
            ]),
            field("at", ("시각(한국 시간)", "Time (KST)"), "time", at),
            choice("weekday", ("요일(매주일 때)", "Day (when weekly)"), "1", &days),
            choice("only_changes", ("알림", "Tell me"), if only_changes { "true" } else { "false" }, &[("false", "매번", "Every time"), ("true", "지난 결과와 달라졌을 때만", "Only when the result changed")]),
        ],
    });
    PlannedOrder {
        form: Some(form),
        statement_ko: String::from("아직 만들지 않았습니다. 아래에서 질문과 시각을 확인하고 점검을 만들어 주세요."),
        statement_en: String::from("Nothing is set up yet. Check the question and the time below and create the check."),
    }
}

fn schedule_order(req: &ParsedStreamRequest, plan: &EvidencePlan) -> PlannedOrder {
    let asked = req.raw_prompt.to_lowercase();
    // Only a report goes out as a file by mail. Everything else is a question to repeat.
    if !["보고서", "리포트", "메일", "pdf", "pptx", "엑셀", "report", "mail", "excel"].iter().any(|word| asked.contains(word)) {
        return check_order(req, plan, &asked);
    }
    let at = if plan.order.at.is_empty() { "09:00" } else { &plan.order.at };
    // A report goes out at most once a day.
    let cadence = if ["weekly", "monthly"].contains(&plan.order.cadence.as_str()) { plan.order.cadence.as_str() } else { "daily" };
    // The first record that the order is about says which report is meant. The operator can change it.
    let report = match plan.lookups.first().map(|l| l.source.as_str()) {
        Some("finding" | "vulnerability") => "security-posture-live",
        Some("audit") => "audit-governance-live",
        Some("resource") if plan.lookups.len() == 1 => "ontology-scope-inventory-live",
        _ => "executive-brief-live",
    };
    let form = json!({
        "kind": "order",
        "order": plan.intent,
        "title_ko": "정기 점검 보고서 예약",
        "title_en": "Schedule a check report",
        "note_ko": "고른 보고서를 정한 시각마다 만들어 메일로 보냅니다. 승인자 권한이 필요합니다.",
        "note_en": "The chosen report is made and mailed at the chosen time. It needs the approver role.",
        "submit_ko": "예약 등록",
        "submit_en": "Schedule",
        "endpoint": "/api/v1/evidence/reports/schedules",
        "body": {
            "name": plan.reading,
            "enabled": true,
            "attachments": ["pdf"],
            "lang": if is_english_dominant_prompt(&req.raw_prompt) { "en" } else { "ko" },
            "timezone": "Asia/Seoul",
        },
        "fields": [
            choice("report_id", ("보고서", "Report"), report, &[
                ("executive-brief-live", "운영 요약", "Operations brief"),
                ("security-posture-live", "보안 상태", "Security posture"),
                ("audit-governance-live", "감사 기록", "Audit"),
                ("ontology-scope-inventory-live", "리소스 목록", "Inventory"),
            ]),
            choice("cadence", ("주기", "How often"), cadence, &[("daily", "매일", "Daily"), ("weekly", "매주", "Weekly"), ("monthly", "매월", "Monthly")]),
            field("at", ("시각(한국 시간)", "Time (KST)"), "time", at),
            choice("window", ("대상 기간", "Period"), "24h", &[("24h", "최근 24시간", "24 hours"), ("7d", "최근 7일", "7 days"), ("30d", "최근 30일", "30 days")]),
            field("recipients", ("받는 메일 주소", "Mail to"), "emails", ""),
        ],
    });
    PlannedOrder {
        form: Some(form),
        statement_ko: String::from("아직 예약하지 않았습니다. 아래에서 보고서와 시각, 받는 사람을 확인하고 등록해 주세요."),
        statement_en: String::from("Nothing is scheduled yet. Check the report, the time and the recipients below and register it."),
    }
}

fn memory_order(req: &ParsedStreamRequest, plan: &EvidencePlan) -> PlannedOrder {
    PlannedOrder {
        form: Some(json!({
            "kind": "order",
            "order": plan.intent,
            "title_ko": "기억할 내용",
            "title_en": "Note to remember",
            "note_ko": "저장하면 내 다음 질문부터 참고합니다. 측정된 기록보다 앞서지 않고, 다른 사람에게는 보이지 않습니다.",
            "note_en": "Once saved, my next questions use it. It never overrides a measured record, and nobody else sees it.",
            "submit_ko": "기억하기",
            "submit_en": "Remember",
            "endpoint": "/api/v1/chat/memory",
            "body": {"session_id": req.session_id},
            "fields": [
                field("topic", ("대상", "About"), "text", &plan.order.title),
                field("learning", ("내용", "Note"), "textarea", &plan.order.note),
            ],
        })),
        statement_ko: String::from("아직 저장하지 않았습니다. 아래 내용을 확인하고 저장하면 다음 질문부터 참고합니다."),
        statement_en: String::from("It is not saved yet. Check the note below and save it, and the next questions will use it."),
    }
}

fn forget_order(plan: &EvidencePlan, notes: &[(String, String)]) -> PlannedOrder {
    if notes.is_empty() {
        return PlannedOrder {
            form: None,
            statement_ko: String::from("지울 내용이 없습니다. 채팅에 저장한 기억이 없습니다."),
            statement_en: String::from("There is nothing to forget. No note is saved for you."),
        };
    }
    let labels: Vec<(String, String)> =
        notes.iter().map(|(topic, text)| (topic.clone(), format!("{topic}: {text}"))).collect();
    let options: Vec<(&str, &str, &str)> =
        labels.iter().map(|(t, l)| (t.as_str(), l.as_str(), l.as_str())).collect();
    PlannedOrder {
        form: Some(json!({
            "kind": "order",
            "order": plan.intent,
            "title_ko": "기억 지우기",
            "title_en": "Delete a note",
            "note_ko": "지우면 다음 질문부터 참고하지 않습니다. 되돌릴 수 없습니다.",
            "note_en": "My next questions no longer use it. This cannot be undone.",
            "submit_ko": "지우기",
            "submit_en": "Delete",
            "endpoint": "/api/v1/chat/memory",
            "body": {"forget": true},
            "fields": [choice("topic", ("지울 내용", "Note"), if notes.len() == 1 { &notes[0].0 } else { "" }, &options)],
        })),
        statement_ko: String::from("아직 지우지 않았습니다. 아래에서 지울 내용을 확인해 주세요."),
        statement_en: String::from("Nothing was deleted yet. Check the note below."),
    }
}

fn report_order(req: &ParsedStreamRequest, plan: &EvidencePlan, history: &[Value]) -> PlannedOrder {
    let content = last_text(history, "assistant");
    if content.is_empty() {
        return PlannedOrder {
            form: None,
            statement_ko: String::from("만들지 않았습니다. 이 대화에 보고서로 만들 답변이 아직 없습니다. 먼저 내용을 물어본 뒤 다시 요청해 주세요."),
            statement_en: String::from("No report was made, because this chat has no answer to put in it yet. Ask for the content first, then ask for the report."),
        };
    }
    PlannedOrder {
        form: Some(json!({
            "kind": "order",
            "order": plan.intent,
            "title_ko": "보고서로 저장",
            "title_en": "Save as a report",
            "note_ko": "바로 앞 답변을 저장한 보고서에 넣습니다. 거기서 언제든 새로 고칠 수 있습니다. 메일이나 Teams로 보내려면 그 답변 아래 더 보기에서 '메일이나 Teams로 보내기'를 누르세요.",
            "note_en": "This adds the previous answer to the saved reports, where it can be refreshed at any time. To send it by mail or to Teams, choose Send by mail or Teams under More below that answer.",
            "submit_ko": "보고서 저장",
            "submit_en": "Save the report",
            "endpoint": "/api/v1/chat/reports",
            "body": {"session_id": req.session_id},
            "fields": [
                field("title", ("제목", "Title"), "text", if plan.order.title.is_empty() { &plan.reading } else { &plan.order.title }),
                field("content", ("내용", "Content"), "textarea", content),
            ],
        })),
        statement_ko: String::from("아직 저장하지도 보내지도 않았습니다. 아래에서 바로 앞 답변을 보고서로 저장할 수 있습니다. 메일이나 Teams로는 그 답변 아래 더 보기에서 보냅니다."),
        statement_en: String::from("Nothing was saved or sent yet. The form below saves the previous answer as a report. Mail and Teams are under More below that answer."),
    }
}

/// The form for an order, or an empty value for a question.
pub(super) fn planned_order(
    req: &ParsedStreamRequest,
    plan: &EvidencePlan,
    results: &[LookupResult],
    history: &[Value],
    notes: &[(String, String)],
    catalog: &EvidencePlanCatalog,
    judged: Option<&Value>,
) -> PlannedOrder {
    let mut order = order_form(req, plan, results, history, notes, catalog, judged);
    if let Some(form) = order.form.as_mut() {
        form["id"] = json!(format!("chat-order-{}", req.request_id));
    }
    order
}

fn order_form(
    req: &ParsedStreamRequest,
    plan: &EvidencePlan,
    results: &[LookupResult],
    history: &[Value],
    notes: &[(String, String)],
    catalog: &EvidencePlanCatalog,
    judged: Option<&Value>,
) -> PlannedOrder {
    match plan.intent.as_str() {
        // A look into Azure says more than a fixed sentence, so the answer comes from it.
        "change_resource" if results.iter().any(|r| r.source == super::azure_investigation::SOURCE) && asked_targets(plan, results).is_empty()
            && plan.order.app.is_empty() && apps_found(judged).is_empty() && !lacks_its_app(&req.raw_prompt, plan) => {
            PlannedOrder::default()
        }
        "change_resource" => change_order(req, plan, results, &catalog.action_types, judged),
        "open_incident" => incident_order(req, plan, results),
        "schedule_check" => schedule_order(req, plan),
        "remember" => memory_order(req, plan),
        "forget" => forget_order(plan, notes),
        "send_report" => report_order(req, plan, history),
        "support_request" => PlannedOrder {
            form: Some(json!({
                "kind": "order",
                "order": plan.intent,
                "title_ko": "Azure 지원 요청",
                "title_en": "Azure support request",
                "note_ko": "이 대화로 초안을 만들어 엽니다. 확인하기 전에는 Azure에 보내지 않습니다.",
                "note_en": "This opens a draft made from this chat. Nothing is sent to Azure before you confirm it.",
                "submit_ko": "초안 열기",
                "submit_en": "Open the draft",
                "endpoint": "support-draft",
                "body": {"user_text": last_text(history, "user"), "answer": last_text(history, "assistant")},
                "fields": [],
            })),
            statement_ko: String::from("아직 보내지 않았습니다. 아래에서 초안을 열어 확인한 뒤 보내 주세요."),
            statement_en: String::from("Nothing was sent yet. Open the draft below, check it and send it."),
        },
        _ => PlannedOrder::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_domain_core::conversation_grounding::evidence_plan::PlanOrder;

    fn order(intent: &str, order: PlanOrder, ids: &[&str], history: &[Value]) -> PlannedOrder {
        let req = parse_stream_request(&json!({"message": "vm-a 켜 줘", "request_id": "req-1", "session_id": "conv-1"}));
        let plan = EvidencePlan { intent: intent.to_string(), order, ..EvidencePlan::default() };
        let result = LookupResult {
            source: String::from("resource"),
            resource_ids: ids.iter().map(|s| (*s).to_string()).collect(),
            ..LookupResult::default()
        };
        let catalog = EvidencePlanCatalog { action_types: vec![String::from("ops.start-vm"), String::from("ops.deallocate-vm")], ..EvidencePlanCatalog::default() };
        planned_order(&req, &plan, &[result], history, &[], &catalog, None)
    }

    const VM_A: &str = "scope-1/resource-group/g/providers/microsoft.compute/virtualmachines/vm-a";
    const VM_B: &str = "scope-1/resource-group/h/providers/microsoft.compute/virtualmachines/vm-a";
    const VNET: &str = "scope-1/resource-group/g/providers/microsoft.network/virtualnetworks/vnet-a";

    #[test]
    fn a_change_with_a_look_into_azure_but_no_known_target_is_answered_from_the_look() {
        let req = parse_stream_request(&json!({"message": "vm-a 켜 줘", "request_id": "req-1", "session_id": "conv-1"}));
        let plan = EvidencePlan { intent: String::from("change_resource"), order: start_vm(), ..EvidencePlan::default() };
        let of = |source: &str| LookupResult { source: source.to_string(), ..LookupResult::default() };
        let order = |source: &str| planned_order(&req, &plan, &[of(source)], &[], &[], &EvidencePlanCatalog::default(), None);
        assert!(order("azure").statement_ko.is_empty());
        assert!(order("resource").statement_ko.contains("찾지 못했습니다"));
    }

    fn start_vm() -> PlanOrder {
        PlanOrder { action: String::from("ops.start-vm"), ..PlanOrder::default() }
    }

    #[test]
    fn a_change_becomes_a_request_for_approval_and_never_claims_a_dry_run() {
        let form = order("change_resource", start_vm(), &[VM_A], &[]).form.unwrap();
        assert_eq!(form["endpoint"], "/api/v1/operations/incidents/hil-request");
        assert_eq!(form["fields"][0]["value"], VM_A);
        assert_eq!(form["body"]["idempotency_key"], "chat-order-req-1");
        assert!(form["body"]["dry_run_summary"].as_str().unwrap().contains("하지 않았습니다"));
        let english = form["body"]["dry_run_summary_en"].as_str().unwrap();
        assert!(english.starts_with("The request came from chat") && !english.contains("요청"), "{english}");
    }

    #[test]
    fn without_an_approval_screen_the_chat_offers_no_request() {
        let mut change = order("change_resource", start_vm(), &[VM_A], &[]);
        without_approvals(&mut change);
        assert!(change.form.is_none() && change.statement_ko.contains("승인 화면이 없어서"), "{}", change.statement_ko);
        assert!(!change.statement_ko.contains("아래에서"));
        let mut other = order("remember", PlanOrder { title: String::from("a"), note: String::from("b"), ..PlanOrder::default() }, &[], &[]);
        let before = other.form.clone();
        without_approvals(&mut other);
        assert!(before.is_some() && other.form == before);
    }

    #[test]
    fn the_card_names_the_own_approval_only_for_a_restart_that_an_owner_allowed() {
        const APP: &str = "scope-1/resource-group/rg/providers/microsoft.app/containerapps/web";
        let policy = |enabled: bool| json!({"changes": {"own_restart_approval": {"enabled": enabled}}});
        let note = |action: &str, target: &str, policy: Option<&Value>| {
            let req = parse_stream_request(&json!({"message": "바꿔 줘", "request_id": "req-1", "session_id": "conv-1"}));
            let order = PlanOrder { action: action.to_string(), ..PlanOrder::default() };
            let plan = EvidencePlan { intent: String::from("change_resource"), order, ..EvidencePlan::default() };
            let found = LookupResult { source: String::from("resource"), resource_ids: vec![target.to_string()], ..LookupResult::default() };
            let catalog = EvidencePlanCatalog { action_types: vec![action.to_string()], ..EvidencePlanCatalog::default() };
            let mut asked = planned_order(&req, &plan, &[found], &[], &[], &catalog, None);
            with_own_approval(&mut asked, policy);
            asked.form.expect("form")["note_ko"].to_string().contains("본인도 승인")
        };
        assert!(note("ops.restart-service", APP, Some(&policy(true))));
        assert!(!note("ops.restart-service", APP, Some(&policy(false))) && !note("ops.restart-service", APP, None));
        assert!(!note("ops.start-vm", VM_A, Some(&policy(true))));
    }

    #[test]
    fn an_app_in_a_cluster_becomes_a_request_with_its_number_of_replicas() {
        const CLUSTER: &str = "scope-1/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks-1";
        let ask = |app: &str, count: i64, act: &str, found: &[(&str, i64)]| {
            let req = parse_stream_request(&json!({"message": "web 복제본을 5개로", "request_id": "req-1", "session_id": "conv-1"}));
            let order = PlanOrder { action: String::from("ops.scale-in"), app: app.to_string(), count, ..PlanOrder::default() };
            let look = fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup { source: PERMISSION.to_string(), act: String::from("ops.scale-in"), ..Default::default() };
            let plan = EvidencePlan { intent: String::from("change_resource"), order, lookups: vec![look], ..EvidencePlan::default() };
            // The lookup shows the cluster and never the app.
            let cluster = LookupResult { source: String::from("resource"), resource_ids: if app.is_empty() { Vec::new() } else { vec![CLUSTER.to_string()] }, ..LookupResult::default() };
            let known = ["ops.restart-service", "ops.scale-out", "ops.scale-in"].map(String::from).to_vec();
            let catalog = EvidencePlanCatalog { action_types: known, ..EvidencePlanCatalog::default() };
            let found: Vec<Value> = found.iter().map(|(space, now)| json!({"target": format!("{CLUSTER}/namespaces/{space}/deployments/web"), "replicas": now})).collect();
            let targets: Vec<Value> = found.iter().map(|app| json!({"target": app["target"], "verdict": "can", "fdai_has_action": true})).collect();
            let judged = json!({"act": act, "targets": targets, "apps": {"asked": "web", "found": found, "clusters": [{"cluster": CLUSTER, "found": 0, "problem": null}]}});
            planned_order(&req, &plan, &[cluster], &[], &[], &catalog, Some(&judged))
        };
        for app in ["web", ""] {
            let order = ask(app, 5, "ops.scale-out", &[("shop", 2)]);
            assert!(order.statement_ko.contains("`shop/web (aks-1)`"), "{}", order.statement_ko);
            let fields = order.form.expect("form")["fields"].clone();
            assert_eq!(fields[0]["value"], format!("{CLUSTER}/namespaces/shop/deployments/web"));
            assert_eq!(fields[1]["value"], "ops.scale-out", "five is more than the two that run");
            assert_eq!((&fields[2]["key"], &fields[2]["value"]), (&json!("replica_count"), &json!("5")));
        }
        let two = ask("web", 5, "ops.scale-out", &[("shop", 2), ("test", 2)]).form.expect("form");
        assert_eq!((&two["fields"][0]["value"], two["fields"][0]["options"].as_array().map(Vec::len)), (&json!(""), Some(2)));
        let same = ask("web", 5, "ops.scale-in", &[("shop", 5)]);
        assert!(same.form.is_none() && same.statement_ko.contains("이미 요청한 개수"), "{}", same.statement_ko);
        let none = ask("web", 5, "ops.scale-in", &[]);
        assert!(none.form.is_none() && none.statement_ko.contains("찾지 못했습니다"), "{}", none.statement_ko);
        let system = ask("web", 5, "ops.scale-out", &[("kube-system", 2)]);
        assert!(system.form.is_none(), "the cluster itself stays as it is");
    }

    #[test]
    fn a_change_that_needs_a_value_is_looked_for_in_the_approval_queue() {
        const STORAGE: &str = "scope-1/resource-group/rg/providers/microsoft.storage/storageaccounts/st";
        let ask = |action: &str| order("change_resource", PlanOrder { action: action.to_string(), ..PlanOrder::default() }, &[STORAGE], &[]);
        for action in ["remediate.set-tls-policy", "remediate.enable-diagnostic-settings"] {
            let order = ask(action);
            assert!(order.form.is_none() && order.statement_ko.contains("승인 대기함"), "{}", order.statement_ko);
        }
        assert!(!ask("remediate.enable-tde").statement_ko.contains("승인 대기함"));
    }

    #[test]
    fn of_several_parts_the_order_takes_the_one_that_the_question_names() {
        let judged = json!({"targets": [{"target": "s/servers/sql-1/databases/db"}, {"target": "s/servers/sql-1/databases/dbz"}], "more_targets": true});
        let count = |question: &str| only_named(question, &judged)["targets"].as_array().map_or(0, Vec::len);
        assert_eq!(count("sql-1의 db 데이터베이스 암호화해줘"), 1);
        assert_eq!(count("encrypt DB and dbz on sql-1"), 2);
        assert_eq!(count("sql-1 데이터베이스 암호화해줘"), 2, "without a name all of them are shown");
        assert!(!is_named("db-2를 암호화해줘", "s/databases/db"));
    }

    #[test]
    fn an_order_goes_to_what_core_found_further_on() {
        const SERVER: &str = "scope-1/resource-group/rg/providers/microsoft.sql/servers/sql-1";
        const APP: &str = "scope-1/resource-group/rg/providers/microsoft.app/containerapps/web";
        let ask = |action: &str, app: &str, shown: &[&str], found: &str| {
            let req = parse_stream_request(&json!({"message": "해 줘", "request_id": "req-1", "session_id": "conv-1"}));
            let order = PlanOrder { action: action.to_string(), app: app.to_string(), ..PlanOrder::default() };
            let plan = EvidencePlan { intent: String::from("change_resource"), order, ..EvidencePlan::default() };
            let shown = LookupResult { source: String::from("resource"), resource_ids: shown.iter().map(|id| (*id).to_string()).collect(), ..LookupResult::default() };
            let catalog = EvidencePlanCatalog { action_types: vec![action.to_string()], ..EvidencePlanCatalog::default() };
            let judged = json!({"act": action, "targets": [{"target": found, "verdict": "can", "fdai_has_action": true}], "apps": null});
            planned_order(&req, &plan, &[shown], &[], &[], &catalog, Some(&judged)).form.expect("form")["fields"][0]["value"].clone()
        };
        let database = format!("{SERVER}/databases/db");
        assert_eq!(ask("remediate.enable-tde", "", &[SERVER], &database), database, "the setting belongs to the database");
        assert_eq!(ask("ops.restart-service", "web", &[], APP), APP, "the app is not in a cluster");
    }

    #[test]
    fn an_order_for_aks_without_an_app_asks_for_it_and_never_offers_another_resource() {
        use fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup;
        let ask = |message: &str, resource: EvidenceLookup, action: &str| {
            let req = parse_stream_request(&json!({"message": message, "request_id": "req-1", "session_id": "conv-1"}));
            let look = EvidenceLookup { source: PERMISSION.to_string(), act: String::from("change"), ..Default::default() };
            let order = PlanOrder { action: action.to_string(), ..PlanOrder::default() };
            let plan = EvidencePlan { intent: String::from("change_resource"), order, lookups: vec![resource, look], ..EvidencePlan::default() };
            // Without its type the lookup lists every resource.
            let all = LookupResult { source: String::from("resource"), resource_ids: vec![VM_A.to_string(), VM_B.to_string()], ..LookupResult::default() };
            let known = ["ops.restart-service", "ops.deallocate-vm"].map(String::from).to_vec();
            planned_order(&req, &plan, &[all], &[], &[], &EvidencePlanCatalog { action_types: known, ..EvidencePlanCatalog::default() }, None)
        };
        let lost = |name: &str| EvidenceLookup { source: String::from("resource"), unmatched: vec![name.to_string()], ..Default::default() };
        let clusters = EvidenceLookup { source: String::from("resource"), types: vec![String::from("kubernetes-cluster")], ..Default::default() };
        for (message, resource, action) in [
            ("AKS 앱을 재시작해줘", lost("kubernetes-cluster"), "ops.restart-service"),
            ("AKS 앱을 이전 버전으로 되돌려줘", lost("kubernetes-cluster"), fdai_agents::app_version::ROLLBACK),
            ("AKS 재시작해줘", lost("kubernetes-cluster"), ""),
            ("AKS 클러스터 재시작해줘", clusters, ""),
        ] {
            let order = ask(message, resource, action);
            assert!(order.form.is_none() && order.statement_ko.contains("어느 앱인지"), "{message}: {}", order.statement_ko);
        }
        let stop = ask("AKS 클러스터를 중지해줘", lost("kubernetes-cluster"), "ops.deallocate-vm");
        assert!(stop.form.is_none() && stop.statement_ko.contains("찾지 못했습니다"), "{}", stop.statement_ko);
    }

    #[test]
    fn several_targets_leave_the_choice_open_and_no_target_or_action_gives_no_form() {
        let two = order("change_resource", start_vm(), &[VM_A, VM_B], &[]).form.unwrap();
        assert_eq!(two["fields"][0]["value"], "");
        assert!(order("change_resource", start_vm(), &[], &[]).form.is_none());
        assert!(order("change_resource", PlanOrder::default(), &[VM_A], &[]).form.is_none());
    }

    #[test]
    fn an_action_that_only_the_permission_check_names_still_gives_a_form() {
        use fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup;
        let req = parse_stream_request(&json!({"message": "vm-a 켜 줘", "request_id": "req-1", "session_id": "conv-1"}));
        let look = EvidenceLookup { source: PERMISSION.to_string(), act: String::from("ops.start-vm"), ..EvidenceLookup::default() };
        let plan = EvidencePlan { intent: String::from("change_resource"), lookups: vec![look], ..EvidencePlan::default() };
        let found = LookupResult { source: String::from("resource"), resource_ids: vec![VM_A.to_string()], ..LookupResult::default() };
        let catalog = EvidencePlanCatalog { action_types: vec![String::from("ops.start-vm")], ..EvidencePlanCatalog::default() };
        let form = planned_order(&req, &plan, &[found], &[], &[], &catalog, None).form.unwrap();
        assert_eq!(form["fields"][1]["value"], "ops.start-vm");
    }

    #[test]
    fn only_what_the_server_accepts_can_be_chosen() {
        let form = order("change_resource", start_vm(), &[VM_A], &[]).form.unwrap();
        let options: Vec<&str> = form["fields"][1]["options"].as_array().unwrap().iter().filter_map(|o| o["value"].as_str()).collect();
        assert_eq!(options, ["ops.start-vm", "ops.deallocate-vm"]);
        let network = order("change_resource", start_vm(), &[VNET], &[]);
        assert!(network.form.is_none() && network.statement_ko.contains("요청할 수 있는 조치는 없습니다"), "{}", network.statement_ko);
        let restart = order("change_resource", PlanOrder::default(), &[VM_A], &[]);
        assert!(restart.statement_ko.contains("'가상 머신 시작', '가상 머신 중지'"), "{}", restart.statement_ko);
    }

    #[test]
    fn a_report_needs_an_answer_and_a_question_has_no_form() {
        assert!(order("send_report", PlanOrder::default(), &[], &[]).form.is_none());
        let history = [json!({"role": "assistant", "content": "VM 5대"})];
        let form = order("send_report", PlanOrder::default(), &[], &history).form.unwrap();
        assert_eq!(form["fields"][1]["value"], "VM 5대");
        assert!(order("answer", PlanOrder::default(), &[VM_A], &[]).form.is_none());
    }

    #[test]
    fn a_schedule_starts_with_the_report_that_was_named() {
        let req = parse_stream_request(&json!({"message": "매일 보안 보고서", "request_id": "req-1", "session_id": "conv-1"}));
        for (source, report) in [("finding", "security-posture-live"), ("audit", "audit-governance-live"), ("subscription", "executive-brief-live")] {
            let lookup = fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup { source: source.to_string(), ..Default::default() };
            let plan = EvidencePlan { intent: String::from("schedule_check"), lookups: vec![lookup], ..EvidencePlan::default() };
            assert_eq!(schedule_order(&req, &plan).form.unwrap()["fields"][0]["value"], report);
        }
    }

    #[test]
    fn a_question_to_repeat_becomes_a_check_and_not_a_report() {
        let form_of = |message: &str, order: PlanOrder| {
            let req = parse_stream_request(&json!({"message": message, "request_id": "req-1", "session_id": "conv-1"}));
            schedule_order(&req, &EvidencePlan { intent: String::from("schedule_check"), order, ..EvidencePlan::default() }).form.unwrap()
        };
        let order = PlanOrder { note: String::from("백업이 실패한 리소스가 있어?"), cadence: String::from("weekdays"), at: String::from("08:30"), ..PlanOrder::default() };
        let form = form_of("평일 아침 8시 반마다 백업 실패를 확인하고 달라지면 알려줘", order);
        let value = |key: &str| form["fields"].as_array().unwrap().iter().find(|f| f["key"] == key).unwrap()["value"].clone();
        assert_eq!(form["endpoint"], "/api/v1/chat/checks");
        assert_eq!((value("question"), value("cadence"), value("at"), value("only_changes")), (json!("백업이 실패한 리소스가 있어?"), json!("weekdays"), json!("08:30"), json!("true")));
        let always = form_of("Every day, list the new alerts", PlanOrder::default());
        assert_eq!((&always["body"]["lang"], &always["fields"][5]["value"]), (&json!("en"), &json!("false")));
        assert_eq!(form_of("매시간 보고서를 메일로 보내줘", PlanOrder { cadence: String::from("hourly"), ..PlanOrder::default() })["fields"][1]["value"], "daily");
    }
}
