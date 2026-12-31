// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The rules of the report: same numbers everywhere, no unsupported sentence, no hidden name left behind.

#[allow(dead_code)]
#[path = "../../../../console_rs/src/pdf_engine.rs"]
mod pdf_engine;

use fdai_report_studio::figures::Derived;
use fdai_report_studio::model::{ActionState, Audience, Author, Locale, ReportBundle, Statement, StatementKind};
use fdai_report_studio::{consistency, mask, pdf, pptx, sample, validate, xlsx, StudioError};

fn bundle(l: Locale, a: Audience) -> ReportBundle {
    let mut b = sample::bundle(l, a, 400).unwrap();
    assert!(validate::validate(&mut b).unwrap().dropped.is_empty(), "the sample must be supported by its records");
    b
}

fn files(b: &ReportBundle) -> (Derived, Vec<u8>, Vec<u8>, Vec<u8>) {
    let d = Derived::new(b);
    let assets: Vec<_> = pdf::files(b, &d).unwrap().into_iter().map(|(path, bytes)| pdf_engine::VirtualAsset { path: path.into(), bytes }).collect();
    let paper = pdf_engine::compile_typst_to_pdf(pdf::TEMPLATE, &assets).unwrap();
    let (book, slides) = (xlsx::render(b, &d).unwrap(), pptx::render(b, &d).unwrap());
    (d, book, paper, slides)
}

#[test]
fn the_three_files_agree_for_every_reader_and_language() {
    for (l, a) in [(Locale::Ko, Audience::Security), (Locale::Ko, Audience::Executive), (Locale::En, Audience::Operator)] {
        let b = bundle(l, a);
        let (d, book, paper, slides) = files(&b);
        consistency::check(&b, &d, &book, &paper, &slides).unwrap();
    }
}

#[test]
fn a_file_made_from_other_facts_is_refused() {
    let b = bundle(Locale::Ko, Audience::Security);
    let (d, book, paper, slides) = files(&b);
    let mut other = b.clone();
    other.actions.iter_mut().find(|a| a.id == "A-009").unwrap().state = ActionState::InProgress;
    other.findings.iter_mut().find(|f| f.id == "F-010").unwrap().state = fdai_report_studio::model::FindingState::Resolved;
    let changed = Derived::new(&other);
    let (_, other_book, other_paper, other_slides) = files(&other);
    for (x, y, z) in [(&other_book, &paper, &slides), (&book, &other_paper, &slides), (&book, &paper, &other_slides)] {
        assert!(matches!(consistency::check(&b, &d, x, y, z), Err(StudioError::Mismatch(_))));
    }
    assert_ne!(changed.get("open"), d.get("open"));
}

#[test]
fn a_model_sentence_needs_records_that_hold_its_numbers_and_names() {
    let mut b = sample::bundle(Locale::Ko, Audience::Security, 200).unwrap();
    let evidence = b.activities.iter().find(|a| a.findings.iter().any(|f| f == "F-008")).unwrap().id.clone();
    let say = |text: &str, evidence: Vec<String>| Statement { kind: StatementKind::Inference, text: text.into(), evidence, author: Author::Ai };
    let f = b.findings.iter_mut().find(|f| f.id == "F-008").unwrap();
    let before = f.statements.len();
    f.statements.extend([
        say("근거가 없는 문장입니다.", vec![]),
        say("없는 기록을 가리킵니다.", vec!["E-99999".into()]),
        say("비밀 값을 65번 읽었습니다.", vec![evidence.clone()]),
        say("patch-runner-example 앱이 읽었습니다.", vec![evidence.clone()]),
        say("비밀 값을 64번 읽었습니다.", vec![evidence]),
    ]);
    let checked = validate::validate(&mut b).unwrap();
    assert_eq!(checked.dropped.len(), 4, "{:?}", checked.dropped);
    assert_eq!(b.finding("F-008").unwrap().statements.len(), before + 1);
}

#[test]
fn facts_that_contradict_each_other_make_no_report() {
    let refused = |change: fn(&mut ReportBundle)| {
        let mut b = sample::bundle(Locale::Ko, Audience::Security, 200).unwrap();
        change(&mut b);
        assert!(matches!(validate::validate(&mut b), Err(StudioError::Facts(_))));
    };
    // Done without a record.
    refused(|b| b.actions[2].state = ActionState::Verified);
    // Normal without a reason.
    refused(|b| b.findings.iter_mut().find(|f| f.id == "F-007").unwrap().statements.clear());
    // A trend that does not fit the findings.
    refused(|b| b.history.last_mut().unwrap().p1 = 1);
    // An open risk of the last report that disappeared.
    refused(|b| b.findings.retain(|f| f.id != "F-010"));
    refused(|b| b.findings[0].statements[0].evidence.push("E-99999".into()));
}

#[test]
fn the_shared_edition_holds_no_name_in_any_file() {
    let original = bundle(Locale::Ko, Audience::Security);
    let b = mask::mask(&original).unwrap();
    let (d, book, paper, slides) = files(&b);
    consistency::check(&b, &d, &book, &paper, &slides).unwrap();
    assert_eq!(d.figures, Derived::new(&original).figures, "hiding names must not change a number");
    for (file, text) in [
        ("xlsx", consistency::workbook_text(&book).unwrap()),
        ("pdf", consistency::pdf_text(&paper).unwrap()),
        ("pptx", consistency::slides_text(&slides).unwrap()),
        ("pdf data", String::from_utf8(pdf::data_file(&b, &d).unwrap()).unwrap()),
    ] {
        assert!(mask::leaks(&original, &text).is_empty(), "{file} shows {:?}", mask::leaks(&original, &text));
        assert!(!text.contains("example.com") && !text.contains("203.0.113"), "{file}");
    }
}

#[test]
fn a_name_that_is_also_a_word_of_the_file_format_can_be_hidden() {
    let mut original = bundle(Locale::Ko, Audience::Security);
    let words = ["core", "center", "text", "table", "theme", "minor"];
    for (a, word) in original.activities.iter_mut().zip(words) {
        a.target = word.into();
    }
    let (_, book, paper, slides) = files(&mask::mask(&original).unwrap());
    let text = consistency::seen_text(&book, &paper, &slides).unwrap();
    assert_eq!(mask::leaks(&original, &text), Vec::<String>::new());
    // The same search finds each of them, and all other names, when nothing was hidden.
    let (_, book, paper, slides) = files(&original);
    let found = mask::leaks(&original, &consistency::seen_text(&book, &paper, &slides).unwrap());
    for name in words.into_iter().chain(original.principals.iter().map(|p| p.name.as_str())) {
        assert!(found.iter().any(|f| f == name), "{name} is not found in {found:?}");
    }
}

#[test]
fn text_from_logs_cannot_become_a_formula_or_markup() {
    let mut b = bundle(Locale::Ko, Audience::Security);
    let evil = "=HYPERLINK(\"http://192.0.2.1\",\"x\")<a:t>&]]>#panic(\"x\")";
    b.activities[0].operation = evil.into();
    b.activities[1].target = "+1+cmd|' /C calc'!A0".into();
    b.findings[0].title = evil.into();
    b.meta.title = evil.into();
    let (d, book, paper, slides) = files(&b);
    consistency::check(&b, &d, &book, &paper, &slides).unwrap();
    let text = consistency::workbook_text(&book).unwrap();
    assert!(!text.contains("<f>HYPERLINK") && !text.contains("cmd|") || text.contains("'+1+cmd|"));
    assert!(text.contains("'=HYPERLINK("), "the text stays readable, but starts with an apostrophe");
    assert!(consistency::slides_text(&slides).unwrap().contains(evil));
}

#[test]
fn a_first_report_without_history_or_findings_still_works() {
    let mut b = bundle(Locale::Ko, Audience::Security);
    b.previous = None;
    b.history.clear();
    b.findings.clear();
    b.actions.clear();
    b.incidents.clear();
    b.activities.iter_mut().for_each(|a| a.findings.clear());
    validate::validate(&mut b).unwrap();
    let (d, book, paper, slides) = files(&b);
    consistency::check(&b, &d, &book, &paper, &slides).unwrap();
}

#[test]
fn every_file_carries_the_logo_and_a_calm_tone() {
    let has = |file: &[u8]| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
        (0..zip.len()).any(|i| {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut zip.by_index(i).unwrap(), &mut bytes).unwrap();
            bytes == fdai_report_studio::brand::LOCKUP
        })
    };
    for l in [Locale::Ko, Locale::En] {
        let b = bundle(l, Audience::Security);
        let (d, book, _, slides) = files(&b);
        assert!(has(&book) && has(&slides));
        assert!(pdf::files(&b, &d).unwrap().iter().any(|(_, bytes)| bytes == fdai_report_studio::brand::LOCKUP));
        // Words that press or accuse the reader do not belong in a report.
        let words = String::from_utf8(pdf::data_file(&b, &d).unwrap()).unwrap();
        for harsh in ["급한", "\"왜", "챙길", "틀렸", "막아야", "침입자", "나?", "urgent", "Why ", "Push these", "wrong", "nobody"] {
            assert!(!words.contains(harsh), "{harsh}");
        }
    }
}
