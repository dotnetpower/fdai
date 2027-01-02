// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! An answer as a PDF, made by the engine of the Console.

#[allow(dead_code)]
#[path = "../../../../console_rs/src/pdf_engine.rs"]
mod pdf_engine;

use fdai_report_studio::answer::Answer;
use fdai_report_studio::answer_pdf;
use fdai_report_studio::model::Locale;
use serde_json::json;

#[test]
fn every_part_of_an_answer_fits_the_page() {
    let slots: Vec<String> = (0..24).map(|hour| format!("01-01 {hour:02}:00")).collect();
    let points: Vec<_> = slots.iter().enumerate().filter(|(n, _)| *n != 9).map(|(n, at)| json!({"at": at, "value": 20.0 + f64::from(u8::try_from(n).unwrap() * 3)})).collect();
    let chart = json!({"kind": "metric_line_chart", "title_ko": "CPU 추이", "title_en": "CPU over time", "subtitle_ko": "한 시간 평균", "subtitle_en": "Average of an hour",
        "payload": {"unit": "%", "slots": slots, "lines": [{"label": "vm-web-01", "points": points}, {"label": "vm-web-02", "points": [{"at": "01-01 04:00", "value": 55}]}]}});
    let path = json!({"kind": "connection_path", "title_ko": "연결 경로", "title_en": "Connection path"});
    let rows: String = (0..30).map(|n| format!("| vm-with-a-very-long-name-0123456789-{n} | #set page(fill: red) | {n}% |\n")).collect();
    let text = format!("## 원인\n**vm-web-01**의 CPU가 97%까지 올라 응답이 늦어졌습니다 [1]. `az vm show`로 확인했습니다. $x$ #panic() \\ @none\n\n- 첫째 항목\n  - 안쪽 **항목**\n1. 먼저\n\n| 이름 | 메모 | 값 |\n|---|---|---|\n{rows}\n```bash\naz vm list -o table --query \"[?a<b]\"\n```\n## 확인한 자료\n- [1] 지표 기록\n");
    for (locale, name) in [(Locale::Ko, "ko"), (Locale::En, "en")] {
        let answer = Answer::new(locale, "vm-web-01의 CPU가 왜 높아?\n\n조사 중에 덧붙임: 어제만", "2027-01-02 09:00 KST", &text, &[chart.clone(), path.clone()]);
        let assets: Vec<_> = answer_pdf::files(&answer).unwrap().into_iter().map(|(path, bytes)| pdf_engine::VirtualAsset { path: path.into(), bytes }).collect();
        let paper = pdf_engine::compile_typst_to_pdf(answer_pdf::TEMPLATE, &assets).unwrap();
        assert!(paper.starts_with(b"%PDF") && paper.len() < 2_500_000, "{}", paper.len());
        if let Ok(folder) = std::env::var("ANSWER_FILES_FOLDER") {
            std::fs::write(format!("{folder}/answer-{name}.pdf"), &paper).unwrap();
        }
    }
}
