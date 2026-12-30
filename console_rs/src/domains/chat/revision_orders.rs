// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An order to return a container app to an earlier revision. Core reads the revisions from Azure just
//! before, because the records hold only the newest one. The person chooses, and another one approves.

use super::change_judgment::{order_check, said, Said, SOURCE as PERMISSION};
use super::planned_orders::{action_name, choice, field, PlannedOrder, APPROVAL_REQUEST, SEVERITIES};
use super::*;
use fdai_agents::revision::{REVISION, ROLLBACK};
use fdai_domain_core::conversation_grounding::evidence_plan::EvidencePlan;

const MOST_SHOWN: usize = 12;

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

/// Whether the order asks for this. The plan names the action twice, and sometimes only once.
pub(super) fn is_meant(plan: &EvidencePlan) -> bool {
    let checked = || plan.lookups.iter().any(|lookup| lookup.source == PERMISSION && lookup.act == ROLLBACK);
    plan.intent == "change_resource" && (plan.order.action == ROLLBACK || plan.order.action.is_empty() && checked())
}

/// Whether Azure told the revisions, so there is nothing left to look for.
pub(super) fn is_read(judged: Option<&Value>) -> bool {
    judged.is_some_and(|judged| list(&judged["targets"]).iter().any(|target| target["revisions"].is_object()))
}

/// `web--a (2026-12-10 09:00, web:10)`.
fn label(one: &Value) -> Said {
    // Twelve digits tell two digests apart, and all 64 hide the rest of the line.
    let short = |image: &str| match image.split_once("@sha256:") {
        Some((name, digest)) => format!("{name}@{}", digest.get(..12).unwrap_or(digest)),
        None => image.to_string(),
    };
    let image = list(&one["images"]).iter().map(|image| short(text(image).rsplit('/').next().unwrap_or(""))).collect::<Vec<_>>().join(", ");
    let (name, made) = (text(&one["name"]), text(&one["created"]));
    said(
        format!("{name} ({}, {image})", format_iso_utc_to_kst(made)),
        format!("{name} ({}, {image})", crate::repos::chat::format_iso_utc_to_kst_en(made)),
    )
}

/// What the app serves now and what came before it.
pub(super) fn revision_lines(target: &Value) -> Vec<Said> {
    let seen = &target["revisions"];
    if !seen.is_object() {
        return Vec::new();
    }
    let all = list(&seen["revisions"]);
    let mut out: Vec<Said> = all.iter().filter(|one| one["share"].as_i64() > Some(0)).map(|one| {
        let ((ko, en), share) = (label(one), &one["share"]);
        said(format!("지금 요청의 {share}%를 처리하는 리비전: `{ko}`"), format!("Revision that serves {share}% of the requests now: `{en}`"))
    }).collect();
    if let Some(waiting) = seen["waiting"].as_str() {
        out.push(said(
            format!("가장 최근에 배포한 `{waiting}`은(는) 아직 요청을 처리하지 않습니다. 그 앞의 리비전이 계속 처리하고 있습니다."),
            format!("The newest deployment `{waiting}` does not serve yet. The revision before it still does."),
        ));
    }
    let fits: Vec<&Value> = all.iter().filter(|one| one["fits"] == true).collect();
    if fits.is_empty() {
        out.push(if seen["mode"] == "Multiple" {
            said("돌아갈 수 있는 리비전이 없습니다. 여러 리비전을 함께 쓰는 앱에서는 켜져 있는 리비전으로만 바로 옮길 수 있습니다. 꺼진 리비전이면 Azure Portal에서 먼저 활성화해 주세요.",
                "There is no revision to return to. An app with several revisions can move only to one that is active. Activate an inactive one in the Azure portal first.")
        } else {
            said("돌아갈 수 있는 이전 리비전이 Azure에 남아 있지 않습니다.", "Azure keeps no earlier revision to return to.")
        });
    } else {
        let labels: Vec<Said> = fits.iter().take(MOST_SHOWN).map(|one| label(one)).collect();
        let names = |pick: fn(&Said) -> &String| labels.iter().map(|label| format!("`{}`", pick(label))).collect::<Vec<_>>().join(", ");
        out.push(said(format!("돌아갈 수 있는 리비전: {}", names(|l| &l.0)), format!("Revisions to return to: {}", names(|l| &l.1))));
    }
    out
}

/// The revision that the question names, whole or by its last part.
fn named<'a>(question: &str, all: &'a [Value]) -> Option<&'a Value> {
    let question = question.to_lowercase();
    let words: Vec<&str> = question.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map(|word| word.trim_matches('-')).collect();
    let suffix = |one: &Value| text(&one["name"]).split_once("--").map_or(String::new(), |(_, suffix)| suffix.to_string());
    let is_plain = |suffix: &str| suffix.len() >= 4 || suffix.chars().any(|c| c.is_ascii_digit()) && suffix.len() >= 2;
    all.iter().find(|one| words.contains(&text(&one["name"])))
        .or_else(|| all.iter().find(|one| is_plain(&suffix(one)) && words.contains(&suffix(one).as_str())))
}

fn refusal((ko, en): Said, more: &[Said]) -> PlannedOrder {
    let lines = |pick: fn(&Said) -> &String| more.iter().map(|line| format!("\n- {}", pick(line))).collect::<String>();
    PlannedOrder {
        form: None,
        statement_ko: format!("실행하지 않았습니다. {ko}\n{}", lines(|line| &line.0)).trim_end().to_string(),
        statement_en: format!("Nothing was changed. {en}\n{}", lines(|line| &line.1)).trim_end().to_string(),
    }
}

pub(super) fn order(req: &ParsedStreamRequest, plan: &EvidencePlan, judged: Option<&Value>) -> PlannedOrder {
    let targets = judged.map(|judged| list(&judged["targets"])).unwrap_or_default();
    if judged.is_none() {
        return refusal(said("지금은 앱과 리비전을 확인하지 못했습니다. 잠시 뒤 다시 요청해 주세요.", "The app and its revisions could not be read now. Ask again in a moment."), &[]);
    }
    if targets.is_empty() {
        return refusal(said("되돌릴 Container App을 현재 인벤토리에서 찾지 못했습니다. 앱 이름을 정확히 알려 주세요.", "The container app is not in the current inventory. Give its exact name."), &[]);
    }
    let apps: Vec<&Value> = targets.iter().filter(|target| target["fdai_has_action"] == true).collect();
    let app = match apps.as_slice() {
        [] => return refusal(said(
            "FDAI가 이전 버전으로 되돌릴 수 있는 것은 Container App뿐이고, 요청한 대상은 Container App이 아닙니다. 다른 앱은 배포 도구에서 되돌려 주세요.",
            "FDAI can return only a container app to an earlier version, and the target is none. Use the deployment tool for another kind of app.",
        ), &[]),
        [app] => *app,
        several => {
            let names: Vec<Said> = several.iter().map(|app| {
                let name = planned_orders::name_with_group(text(&app["target"]));
                (format!("`{name}`"), format!("`{name}`"))
            }).collect();
            return refusal(said("이름이 같은 앱이 여러 개입니다. 어느 리소스 그룹의 앱인지 알려 주세요.", "Several apps have this name. Say in which resource group the app is."), &names);
        }
    };
    let seen = &app["revisions"];
    if !seen.is_object() {
        return refusal(said("이 앱의 리비전 목록을 Azure에서 읽지 못했습니다. 잠시 뒤 다시 요청해 주세요.", "The revisions of this app could not be read from Azure. Ask again in a moment."), &[]);
    }
    let lines = revision_lines(app);
    let all = list(&seen["revisions"]);
    let fits: Vec<&Value> = all.iter().filter(|one| one["fits"] == true).collect();
    let asked = named(&req.raw_prompt, all);
    if let Some(asked) = asked.filter(|asked| asked["fits"] != true) {
        let name = text(&asked["name"]);
        let serves = asked["share"].as_i64() == Some(100);
        return refusal(if serves {
            said(format!("`{name}` 리비전이 이미 모든 요청을 처리하고 있습니다."), format!("The revision `{name}` already serves every request."))
        } else {
            said(format!("`{name}` 리비전으로는 돌아갈 수 없습니다. 시작에 실패했거나 꺼져 있거나, 지금 리비전과 설정이 같습니다."),
                format!("The app cannot return to `{name}`. It failed to start, is inactive, or has the same settings as the current one."))
        }, &lines);
    }
    if fits.is_empty() {
        return refusal(said("요청할 수 있는 조치가 없습니다.", "There is no action to request."), &lines);
    }
    let first = asked.map(|one| &one["name"]).unwrap_or(&seen["previous"]);
    let mut shown: Vec<&Value> = fits.iter().copied().take(MOST_SHOWN).collect();
    if let Some(asked) = asked.filter(|asked| !shown.contains(asked)) {
        shown.push(asked);
    }
    let labels: Vec<Said> = shown.iter().map(|one| label(one)).collect();
    let options: Vec<(&str, &str, &str)> = shown.iter().zip(&labels).map(|(one, label)| (text(&one["name"]), label.0.as_str(), label.1.as_str())).collect();
    let id = text(&app["target"]);
    let name = planned_orders::name_with_group(id);
    let (does_ko, does_en) = if seen["mode"] == "Multiple" {
        ("모든 요청을 선택한 리비전으로 옮깁니다. 다른 리비전은 그대로 켜 둡니다.", "All requests move to the chosen revision. The others stay active.")
    } else {
        ("선택한 리비전과 같은 설정으로 새 리비전을 만듭니다. 새 리비전이 준비될 때까지 지금 리비전이 계속 요청을 처리합니다.", "Azure starts a new revision with the settings of the chosen one. The current one keeps serving until the new one is ready.")
    };
    let summary = format!("채팅에서 만든 요청이며, 모의 실행은 하지 않았습니다. 요청할 때 확인한 조건: {}", order_check(judged, ROLLBACK, false).replace("**", ""));
    let form = json!({
        "kind": "order",
        "order": plan.intent,
        "title_ko": format!("{} 승인 요청", action_name(ROLLBACK).0),
        "title_en": format!("Request approval: {}", action_name(ROLLBACK).1),
        "note_ko": "보내면 승인 요청 목록에 올라갑니다. 다른 사람이 승인해야 하고, 승인 뒤에도 실행 조건을 통과해야 실제로 바뀝니다.",
        "note_en": "This goes to the approval queue. Another person must approve it, and the change must still pass the execution checks.",
        "submit_ko": "승인 요청 보내기",
        "submit_en": "Send for approval",
        "endpoint": APPROVAL_REQUEST,
        "body": {
            "correlation_id": format!("chat-{}", req.request_id),
            "idempotency_key": format!("chat-order-{}", req.request_id),
            "title": plan.reading,
            "action_type": ROLLBACK,
            "rollback_ref": "되돌리기 전에 요청을 처리하던 리비전으로 복원",
            "stop_condition": format!("조치 유형 {ROLLBACK}에 정해진 조건"),
            "blast_radius": "선택한 Container App 1개",
            "dry_run_summary": summary.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(1500).collect::<String>(),
            "parameters": {},
        },
        "fields": [
            choice("target_resource_ref", ("대상", "Target"), id, &[(id, &name, &name)]),
            choice(&format!("parameters.{REVISION}"), ("돌아갈 리비전", "Revision to return to"), text(first), &options),
            choice("mode", ("승인되면", "When approved"), "enforce", &[
                ("enforce", "실제로 실행", "Carry it out"),
                ("shadow", "실행하지 않고 결과만 기록", "Record the outcome without a change"),
            ]),
            choice("severity", ("중요도", "Severity"), "high", &SEVERITIES),
            field("reason", ("이유", "Reason"), "textarea", req.raw_prompt.trim()),
        ],
    });
    let bullets = |pick: fn(&Said) -> &String| lines.iter().map(|line| format!("\n- {}", pick(line))).collect::<String>();
    PlannedOrder {
        form: Some(form),
        statement_ko: format!(
            "아직 실행하지 않았습니다. 아래에서 `{name}` 앱이 돌아갈 리비전을 확인하고 보내면 승인 요청으로 등록됩니다.\n{}\n\n{does_ko} 이미지와 환경 변수, 복제본 범위가 함께 돌아가고, 비밀 값과 데이터베이스는 돌아가지 않습니다.\n\n{}",
            bullets(|line| &line.0), order_check(judged, ROLLBACK, false)
        ),
        statement_en: format!(
            "Nothing was changed yet. Check the revision for the app `{name}` below and send it to register an approval request.\n{}\n\n{does_en} The images, the environment variables and the replica limits return with it. Secret values and databases do not.\n\n{}",
            bullets(|line| &line.1), order_check(judged, ROLLBACK, true)
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use fdai_domain_core::conversation_grounding::evidence_plan::PlanOrder;

    const APP: &str = "scope-1/resource-group/rg/providers/microsoft.app/containerapps/web";

    fn app(id: &str, mode: &str, more: Value) -> Value {
        let one = |name: &str, share: i64, fits: bool| json!({"name": format!("web--{name}"), "created": "2026-12-10T00:00:00Z",
            "images": [format!("example.azurecr.io/shop/web:{name}")], "share": share, "fits": fits});
        let mut target = json!({"target": id, "verdict": "can", "fdai_has_action": true, "revisions": {
            "mode": mode, "waiting": null, "previous": "web--v2",
            "revisions": [one("v4", 0, false), one("v3", 100, false), one("v2", 0, true), one("v1", 0, true)],
        }});
        for (key, value) in more.as_object().cloned().unwrap_or_default() {
            target[key] = value;
        }
        target
    }

    fn ask(question: &str, targets: &[Value]) -> PlannedOrder {
        let req = parse_stream_request(&json!({"message": question, "request_id": "req-1", "session_id": "conv-1"}));
        let order = PlanOrder { action: String::from(ROLLBACK), ..PlanOrder::default() };
        let plan = EvidencePlan { intent: String::from("change_resource"), order, ..EvidencePlan::default() };
        assert!(is_meant(&plan));
        super::order(&req, &plan, Some(&json!({"targets": targets})))
    }

    #[test]
    fn the_revision_before_is_chosen_unless_the_question_names_another_one() {
        for (question, chosen) in [("web 앱을 이전 리비전으로 되돌려줘", "web--v2"), ("web을 v1로 되돌려줘", "web--v1"), ("roll web back to web--v1", "web--v1")] {
            let order = ask(question, &[app(APP, "Single", json!({}))]);
            let form = order.form.unwrap();
            assert_eq!((&form["fields"][1]["key"], &form["fields"][1]["value"]), (&json!("parameters.revision"), &json!(chosen)), "{question}");
            assert_eq!((&form["body"]["action_type"], &form["fields"][0]["value"]), (&json!(ROLLBACK), &json!(APP)));
            assert!(order.statement_ko.contains("`web--v3 (") && order.statement_ko.contains("web:v3)"), "{}", order.statement_ko);
            let parameters = json!({"revision": chosen});
            assert!(matches!(fdai_agents::change::plan(ROLLBACK, APP, &parameters), Ok(Some(_))));
        }
    }

    #[test]
    fn what_cannot_be_done_is_said_without_a_form() {
        let other = APP.replace("/rg/", "/other/");
        let none = app(APP, "Multiple", json!({"revisions": {"mode": "Multiple", "revisions": []}}));
        for (question, targets, reason) in [
            ("web을 v3로 되돌려줘", vec![app(APP, "Single", json!({}))], "이미 모든 요청을"),
            ("web을 v4로 되돌려줘", vec![app(APP, "Single", json!({}))], "돌아갈 수 없습니다"),
            ("web을 되돌려줘", vec![app(APP, "Single", json!({})), app(&other, "Single", json!({}))], "`web (other)`"),
            ("web을 되돌려줘", vec![app(APP, "Single", json!({"revisions": null}))], "읽지 못했습니다"),
            ("web을 되돌려줘", vec![app(APP, "Single", json!({"fdai_has_action": false}))], "Container App이 아닙니다"),
            ("web을 되돌려줘", vec![none], "먼저 활성화"),
            ("web을 되돌려줘", vec![], "찾지 못했습니다"),
        ] {
            let order = ask(question, &targets);
            assert!(order.form.is_none() && order.statement_ko.contains(reason), "{question}: {}", order.statement_ko);
        }
    }
}
