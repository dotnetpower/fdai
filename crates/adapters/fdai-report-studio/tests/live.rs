// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The report made from an investigation of the real rules.

#[allow(dead_code)]
#[path = "../../../../console_rs/src/pdf_engine.rs"]
mod pdf_engine;
mod world;

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::breach_investigation::{CoverageState, Label, InvestigationReport, Verdict as CoreVerdict};
use fdai_report_studio::figures::{change_of, Change, Derived};
use fdai_report_studio::live::{bundle, entered, nameless, Options};
use fdai_report_studio::model::{ActionState, Audience, Coverage, Locale, ReportBundle, StatementKind, Verdict};
use fdai_report_studio::{consistency, mask, pdf, pptx, validate, xlsx};
use world::{investigation, DAY, SUBS};

const NOW: i64 = 20_450 * DAY + 5 * 3_600_000;

fn options(l: Locale, a: Audience) -> Options {
    Options {
        locale: l, audience: a, organization: String::new(), from: (NOW - 30 * DAY) / 1000, to: NOW / 1000 + 3600, subscriptions: BTreeSet::new(), names: BTreeMap::new(), people: None,
        generated_at: NOW / 1000, utc_offset_minutes: 540, utc_offset_label: "KST".into(),
    }
}

/// All three files, compared with each other. Returns their text.
fn files(b: &ReportBundle) -> [String; 3] {
    let d = Derived::new(b);
    let assets: Vec<_> = pdf::files(b, &d).unwrap().into_iter().map(|(path, bytes)| pdf_engine::VirtualAsset { path: path.into(), bytes }).collect();
    let paper = pdf_engine::compile_typst_to_pdf(pdf::TEMPLATE, &assets).unwrap();
    let (book, slides) = (xlsx::render(b, &d).unwrap(), pptx::render(b, &d).unwrap());
    consistency::check(b, &d, &book, &paper, &slides).unwrap();
    [consistency::workbook_text(&book).unwrap(), consistency::pdf_text(&paper).unwrap(), consistency::slides_text(&slides).unwrap()]
}

fn checked(r: &InvestigationReport, o: &Options) -> ReportBundle {
    let mut b = bundle(r, o);
    assert!(validate::validate(&mut b).unwrap().dropped.is_empty());
    b
}

#[test]
fn an_investigation_becomes_three_files_that_agree() {
    let r = investigation(NOW, 0);
    // It travels as JSON between Core and the Console.
    let r: InvestigationReport = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    for (l, a) in [(Locale::Ko, Audience::Security), (Locale::En, Audience::Operator), (Locale::Ko, Audience::Executive)] {
        let b = checked(&r, &options(l, a));
        assert!(!b.incidents.is_empty() && b.findings.iter().any(|f| f.verdict == Verdict::Confirmed) && b.findings.iter().any(|f| f.verdict == Verdict::Normal));
        files(&b);
    }
}

#[test]
fn a_right_is_told_with_the_name_of_the_role_and_the_group() {
    let role = "00000000-0000-0000-0000-00000000ff0a";
    let group = "00000000-0000-0000-0000-00000000ff0b";
    let mut r = investigation(NOW, 0);
    let c = r.cases.iter_mut().find(|c| !c.reasons.is_empty() && c.verdict == CoreVerdict::ConfirmedBreach).unwrap();
    c.resource_id = format!("/providers/Microsoft.Management/managementGroups/{group}/providers/Microsoft.Authorization/roleAssignments/{role}");
    c.title = Some(Label { ko: format!("역할 부여: {group}"), en: format!("Role given: {group}") });
    c.reasons[0].values.insert("role".into(), role.to_uppercase());
    let mut o = options(Locale::Ko, Audience::Security);
    let unknown = serde_json::to_string(&bundle(&r, &o)).unwrap();
    assert!(unknown.contains(&format!("역할 {}", role.to_uppercase())));
    o.names.insert(role.into(), "Contributor".into());
    let b = bundle(&r, &o);
    let said = serde_json::to_string(&b).unwrap();
    assert!(said.contains("역할 Contributor") && !said.contains(&role.to_uppercase()));
    assert!(b.findings.iter().any(|f| f.title == "역할 부여: 관리 그룹 00000000…"), "{:?}", b.findings.iter().map(|f| &f.title).collect::<Vec<_>>());
    o.names.insert(group.into(), "mg-shop".into());
    assert!(bundle(&r, &o).findings.iter().any(|f| f.title == "역할 부여: mg-shop"));
}

#[test]
fn empty_items_are_named_with_a_reason_and_never_shown_as_a_value() {
    let b = checked(&investigation(NOW, 0), &options(Locale::Ko, Audience::Security));
    let names: Vec<&str> = b.gaps.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["기간의 앞부분", "담당과 기한", "탐지까지 걸린 시간", "구독의 용도와 리소스 수", "Azure가 기록하지 않는 내용"]);
    assert!(b.gaps.iter().all(|g| g.reason.chars().count() > 10));
    // Without an owner or a date the action says so, and is not late.
    let free = b.actions.iter().find(|a| a.owner.is_empty() && a.due.is_none()).unwrap();
    assert_eq!(free.owner_label(Locale::Ko), "지정 필요");
    assert_eq!(Derived::new(&b).get("overdue"), 1);
    // A source that is not connected names what is missing and how to add it.
    let s = b.sources.iter().find(|s| s.name.contains("저장소")).unwrap();
    assert!(s.coverage == Coverage::Missing && s.rows.is_none() && s.gap.contains("확인이 제한된 내용") && s.gap.contains("보완 방법"), "{}", s.gap);
    assert!(b.sources[0].gap.contains("읽을 권한이 없습니다 (sub-example-dev)."), "{}", b.sources[0].gap);
    for text in files(&b) {
        assert!(text.contains("비어 있는 항목"));
    }
}

/// A read of many secrets shares its records with the findings of each resource.
#[test]
fn a_record_of_two_findings_counts_for_both() {
    let mut r = investigation(NOW, 0);
    let shared = r.cases[0].evidence[0].clone();
    let other = r.cases.iter().position(|c| c.id != r.cases[0].id && !c.evidence.is_empty() && !c.evidence.iter().any(|e| e.id == shared.id)).unwrap();
    r.cases[other].evidence = vec![shared.clone()];
    let b = checked(&r, &options(Locale::Ko, Audience::Security));
    let row = b.activities.iter().find(|a| a.findings.len() == 2).unwrap();
    assert_eq!(row.count, shared.count);
    assert!(files(&b)[0].contains(&row.findings.join(", ")));
}

/// "Within the due date" needs a due date, and no source may be missing from the slides.
#[test]
fn the_slides_claim_no_due_date_and_list_every_source() {
    let mut r = investigation(NOW, 0);
    r.cases.iter_mut().flat_map(|c| &mut c.remediation.steps).for_each(|s| s.entered = Default::default());
    r.coverage.iter_mut().for_each(|s| s.state = CoverageState::NotConnected);
    r.coverage.iter_mut().for_each(|s| s.collections.clear());
    let b = checked(&r, &options(Locale::Ko, Audience::Security));
    let slides = &files(&b)[2];
    assert!(slides.contains("기한 지정이 필요합니다") && !slides.contains("모두 기한 안에") && slides.contains("자료 10종 모두"));
    assert!(b.sources.iter().all(|s| slides.contains(&s.name)));
}

/// The same name in two resource groups, as in two installations of one product.
#[test]
fn resources_with_the_same_name_are_told_apart() {
    let mut r = investigation(NOW, 0);
    let o = options(Locale::Ko, Audience::Security);
    let first = r.cases.iter().find(|c| c.resource_id.contains("rg-example/") && c.verdict == fdai_domain_core::subscription_security_shield::breach_investigation::Verdict::NeedsReview).unwrap().clone();
    let mut twin = first.clone();
    twin.id = "twin".into();
    twin.evidence.clear();
    twin.resource_id = twin.resource_id.replace("rg-example", "rg-other");
    assert_ne!(twin.resource_id, first.resource_id);
    r.cases.push(twin);
    let mut b = checked(&r, &o);
    let titles: BTreeSet<&str> = b.findings.iter().map(|f| f.title.as_str()).filter(|t| t.ends_with("(rg-example)") || t.ends_with("(rg-other)")).collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    b = mask::mask(&b).unwrap();
    assert!(files(&b).iter().all(|text| !text.contains("rg-other")));
}

/// A log that was connected in the middle of the period does not cover its beginning.
#[test]
fn a_source_that_begins_late_is_not_called_complete() {
    let mut r = investigation(NOW, 0);
    r.coverage[7].state = CoverageState::NotConnected;
    r.coverage[7].collections.clear();
    let o = options(Locale::Ko, Audience::Security);
    let b = checked(&r, &o);
    assert_eq!(b.sources[5].coverage, Coverage::Partial);
    assert!(b.sources[5].gap.contains("이전 기록은 읽지 않았습니다."), "{}", b.sources[5].gap);
    assert!(b.sources[7].gap.starts_with("연결되어 있지 않습니다."), "{}", b.sources[7].gap);
    for c in &mut r.coverage[5].collections {
        c.from_ms = o.from * 1000;
    }
    assert_eq!(checked(&r, &o).sources[5].coverage, Coverage::Complete);
    // The list of what was read is newer than a state that still says "not connected".
    r.coverage[5].state = CoverageState::NotConnected;
    let s = &checked(&r, &o).sources[5];
    assert!(s.coverage == Coverage::Complete && s.gap.is_empty(), "{}", s.gap);
}

#[test]
fn roles_that_may_not_be_read_are_not_shown_as_no_role() {
    let mut r = investigation(NOW, 0);
    let actor = r.cases.iter().find(|c| c.verdict == CoreVerdict::ConfirmedBreach).unwrap().actor.id.clone();
    for c in r.cases.iter_mut().filter(|c| c.actor.id == actor) {
        c.why_allowed = Some(serde_json::from_value(serde_json::json!({"state": "unknown", "checked_at_ms": NOW, "ways": [], "notes": ["no_known_role_allows_it", "roles_not_readable_here"]})).unwrap());
    }
    for a in r.accounts.iter_mut().filter(|a| a.id.eq_ignore_ascii_case(&actor)) {
        a.roles_left = None;
        a.not_known_because = vec!["roles_read_refused".into()];
    }
    let b = checked(&r, &options(Locale::Ko, Audience::Security));
    assert!(b.principals.iter().any(|p| p.roles == "권한이 없어 확인하지 못함"));
    let said: Vec<_> = b.findings.iter().flat_map(|f| &f.statements).collect();
    assert!(said.iter().any(|s| s.kind == StatementKind::Limit && s.text == "권한이 없어 이곳의 역할을 확인하지 못했습니다."));
    let text = files(&b).join(" ");
    assert!(text.contains("역할이 없다는 뜻이 아닙니다.") && !text.contains("남은 역할 0개") && !text.contains("roles_"));
}

#[test]
fn a_read_that_ran_out_of_time_does_not_ask_for_a_right() {
    let mut r = investigation(NOW, 0);
    let actor = r.cases.iter().find(|c| c.verdict == CoreVerdict::ConfirmedBreach).unwrap().actor.id.clone();
    for a in r.accounts.iter_mut().filter(|a| a.id.eq_ignore_ascii_case(&actor)) {
        a.roles_left = None;
        a.not_known_because = vec!["roles_not_read_now".into()];
    }
    let text = files(&checked(&r, &options(Locale::Ko, Audience::Security))).join(" ");
    assert!(text.contains("조회가 실패해 1개 계정의 역할을 확인하지 못했습니다.") && !text.contains("읽기 권한자") && !text.contains("roles_"));
}

#[test]
fn an_app_is_shown_by_name_when_somebody_looked_it_up() {
    let r = investigation(NOW, 0);
    let actor = r.cases.iter().find(|c| c.verdict == CoreVerdict::ConfirmedBreach).unwrap().actor.id.clone();
    let id = "77777777-7777-7777-7777-777777777777";
    let mut r: InvestigationReport = serde_json::from_str(&serde_json::to_string(&r).unwrap().replace(&actor, id)).unwrap();
    for name in r.cases.iter_mut().map(|c| &mut c.actor).filter(|a| a.id == id).map(|a| &mut a.name).chain(r.accounts.iter_mut().filter(|a| a.id == id).map(|a| &mut a.name)) {
        *name = id.into();
    }
    assert!(nameless(&r).contains_key(id));
    let mut o = options(Locale::Ko, Audience::Security);
    assert!(!files(&checked(&r, &o)).join(" ").contains("이름을 읽지 못해 ID로 표시했습니다"), "nobody looked");
    o.people = Some(BTreeMap::new());
    assert!(files(&checked(&r, &o)).join(" ").contains("2개 계정이나 앱은 Entra에서 이름을 읽지 못해 ID로 표시했습니다."));
    o.people = Some([(id.to_string(), String::from("nightly-copy (77777777)"))].into());
    let b = checked(&r, &o);
    assert!(b.principals.iter().any(|p| p.name == "nightly-copy (77777777)"));
    let text = files(&b).join(" ");
    assert!(text.contains("nightly-copy (77777777)") && !text.contains(id), "one name everywhere");
}

#[test]
fn a_request_that_ended_with_an_error_is_counted_as_one() {
    let mut r = investigation(NOW, 0);
    let c = &mut r.cases[0];
    (c.succeeded, c.refused) = (0, 0);
    c.reasons = vec![serde_json::from_value(serde_json::json!({"code": "ended_with_error", "certainty": "fact", "values": {"count": "3"}, "evidence": []})).unwrap()];
    let b = checked(&r, &options(Locale::Ko, Audience::Security));
    assert!(b.findings.iter().flat_map(|f| &f.statements).any(|s| s.text.starts_with("기록에서 오류로 끝난 요청 3회를 확인했습니다.")));
    assert!(!b.findings.iter().flat_map(|f| &f.statements).any(|s| s.text.contains("성공 0회, 거부 0회")));
}

#[test]
fn a_report_of_the_owner_is_not_a_record() {
    let b = checked(&investigation(NOW, 0), &options(Locale::Ko, Audience::Security));
    let of = |s: ActionState| b.actions.iter().filter(|a| a.state == s).count();
    // One key was only reported; both keys of the AI account are on record.
    assert_eq!((of(ActionState::Claimed), of(ActionState::Verified)), (1, 2));
    let claimed = b.actions.iter().find(|a| a.state == ActionState::Claimed).unwrap();
    assert!(claimed.check_result.contains("담당자 보고"), "{}", claimed.check_result);
    assert!(b.actions.iter().filter(|a| a.state == ActionState::Verified).all(|a| !a.check_evidence.is_empty()));
}

#[test]
fn the_last_report_gives_the_comparison() {
    let b = checked(&investigation(NOW, 0), &options(Locale::Ko, Audience::Security));
    let changes: Vec<_> = b.findings.iter().map(|f| change_of(&b, f)).collect();
    assert_eq!(changes.iter().filter(|c| **c == Change::Corrected).count(), 1);
    let f = b.findings.iter().find(|f| change_of(&b, f) == Change::Corrected).unwrap();
    assert_eq!(f.statements.iter().filter(|s| s.kind == StatementKind::Correction).count(), 2);
    // Regular work is never counted as a new risk.
    assert!(b.findings.iter().filter(|f| change_of(&b, f) == Change::Added).all(fdai_report_studio::figures::is_open));
    assert_eq!(b.history.len(), 2);
    let mut r = investigation(NOW, 0);
    r.cases.iter_mut().for_each(|c| c.last_report = None);
    let b = checked(&r, &options(Locale::Ko, Audience::Security));
    assert!(b.previous.is_none() && b.gaps.iter().any(|g| g.name == "지난 보고서와의 비교"));
    files(&b);
}

#[test]
fn ids_stay_the_same_when_other_items_come_and_go() {
    let o = options(Locale::Ko, Audience::Security);
    let id = |b: &ReportBundle, title: &str| b.findings.iter().find(|f| f.title.contains(title)).map(|f| (f.id.clone(), f.actions.clone())).unwrap();
    let (few, many) = (checked(&investigation(NOW, 0), &o), checked(&investigation(NOW, 40), &o));
    for title in ["stexampleorders", "ai-example-model", "disk-example-db"] {
        assert_eq!(id(&few, title), id(&many, title));
    }
}

#[test]
fn a_subscription_and_a_period_narrow_the_report() {
    let r = investigation(NOW, 0);
    let mut o = options(Locale::Ko, Audience::Security);
    o.subscriptions = [SUBS[1].0.to_uppercase()].into();
    let b = checked(&r, &o);
    assert_eq!(b.subscriptions.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), [SUBS[1].1]);
    assert!(b.findings.iter().all(|f| !f.title.contains("stexample")));
    assert!(!serde_json::to_string(&b.sources).unwrap().contains(SUBS[0].1), "a source shows only the chosen subscriptions");
    files(&b);
    // An open risk stays in the report although nothing new happened in the period.
    let mut o = options(Locale::Ko, Audience::Security);
    o.from = NOW / 1000 - 1800;
    let b = checked(&r, &o);
    assert!(b.findings.iter().any(|f| f.title.contains("stexampleorders")) && b.findings.iter().all(|f| f.verdict.is_risk()));
    files(&b);
}

#[test]
fn an_investigation_that_never_ran_says_so() {
    let r = InvestigationReport::new(0, 0, true, Vec::new(), Vec::new());
    for l in [Locale::Ko, Locale::En] {
        let b = checked(&r, &options(l, Audience::Security));
        assert!(b.gaps[0].reason.contains(l.t("does not mean that nothing happened", "문제가 없다는 뜻은 아닙니다")));
        assert_eq!(b.sources[0].coverage, Coverage::Missing);
        files(&b);
    }
}

#[test]
fn the_shared_edition_hides_every_name_of_the_investigation() {
    let mut r = investigation(NOW, 12);
    // A resource with the name of a state must not break the model.
    r.cases[0].evidence[0].resource_id = "/subscriptions/x/resourcegroups/fact/providers/microsoft.storage/storageaccounts/open".into();
    for (l, a) in [(Locale::Ko, Audience::Security), (Locale::En, Audience::Security)] {
        let original = checked(&r, &options(l, a));
        let b = mask::mask(&original).unwrap();
        let data = String::from_utf8(pdf::data_file(&b, &Derived::new(&b)).unwrap()).unwrap();
        for text in files(&b).into_iter().chain([data]) {
            for name in ["contoso", "stexample", "rg-example", "sub-example", "ai-example", "vm-example", "disk-example", "203.0.113", "192.0.2", "1111-1111", "0000-0000", "6666-6666", "Platform team"] {
                assert!(!text.contains(name), "{name}: {}", text.split(name).next().unwrap().chars().rev().take(80).collect::<String>().chars().rev().collect::<String>());
            }
        }
    }
}

#[test]
fn a_large_installation_still_gets_a_complete_report() {
    let t = std::time::Instant::now();
    let b = checked(&investigation(NOW, 500), &options(Locale::Ko, Audience::Security));
    assert!(b.findings.len() > 500);
    files(&b);
    println!("{} findings, {} actions, {:?}", b.findings.len(), b.actions.len(), t.elapsed());
}

#[test]
fn a_calm_tone_and_no_code_reach_the_reader() {
    for l in [Locale::Ko, Locale::En] {
        let b = checked(&investigation(NOW, 0), &options(l, Audience::Security));
        let words = String::from_utf8(pdf::data_file(&b, &Derived::new(&b)).unwrap()).unwrap();
        for harsh in ["급한 조치", "왜 ", "챙길", "침입자", "했나", "됐나", "urgent", "Why ", "Who ", "Was "] {
            assert!(!words.contains(harsh), "{harsh}: {}", words.split(harsh).nth(1).unwrap().chars().take(60).collect::<String>());
        }
        let text: Vec<&String> = b.findings.iter().flat_map(|f| &f.statements).map(|s| &s.text).chain(b.sources.iter().map(|s| &s.gap)).chain(b.gaps.iter().map(|g| &g.reason)).collect();
        for x in text {
            assert!(!x.split(|c: char| !(c.is_ascii_lowercase() || c == '_')).any(|w| w.contains('_')), "{x}");
        }
    }
}

#[test]
fn an_entry_belongs_to_the_action_with_the_same_id() {
    let (r, o) = (investigation(NOW, 0), options(Locale::Ko, Audience::Security));
    let (b, all) = (checked(&r, &o), entered(&r, &o));
    assert_eq!(b.actions.len(), all.len());
    for a in &b.actions {
        let e = &all[&a.id];
        assert_eq!((a.owner.as_str(), a.due, a.state == ActionState::Verified), (e.owner.as_str(), e.due_ms.map(|ms| ms / 1000), e.proven), "{}", a.id);
        assert!(r.cases.iter().any(|c| c.id == e.case_id && c.remediation.steps.iter().any(|s| s.code == e.step)));
    }
}
