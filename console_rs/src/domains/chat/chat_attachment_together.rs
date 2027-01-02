// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Several files for one question. Each file is read on its own, and the page then asks for one result
//! that holds all of them, so that a question, a further question and another console use them as one.

use super::chat_attachment_analyzer::{allocate_ephemeral_token, document_analysis, keep_analysis, ChatAttachmentAnalysis};
use super::chat_attachment_document::AttachedDocument;
use super::chat_attachment_render::render_attachment_analysis_markdown;
use super::{extract_attachment_token_from_json, secure_json_response, take_attachment_analysis, validate_same_origin_write_request};
use crate::AppState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::time::Instant;

pub(super) const MAX_FILES: usize = 5;

/// What the model has to know about a file of which it gets only counts. Without this it says that the
/// rows are not in the file.
fn held_back(analysis: &ChatAttachmentAnalysis) -> String {
    let name = &analysis.filename;
    if analysis.general_summary.is_some() {
        format!(
            "The file {name} HAS its rows, but they were not given to you: this Console does not send table rows to the AI model, by a setting that is off. \
             Only the counts below were given. Never say that the file has no such rows or that it lacks them. When the question needs them, say that \
             table rows are not given to the AI model with the present setting, and that an Owner can turn on \
             \"첨부한 표의 행을 AI 모델에 보내기\" (in English \"Send rows of attached tables to the AI model\") under 설정 > 실행 환경 · 수집기 \
             (Settings > Environment and collectors), and then attach the file again.\n\n"
        )
    } else {
        format!(
            "The file {name} HAS its rows, but FDAI gives only counts of a log about persons to the AI model, whatever the settings are. \
             Never say that the file has no such rows. When the question needs them, say this.\n\n"
        )
    }
}

/// A log about persons and a table without its rows have only counts. Their counts are the text then.
fn text_of(analysis: ChatAttachmentAnalysis) -> (String, AttachedDocument) {
    let counts = || AttachedDocument {
        unit: String::from("section"),
        parts: vec![(1, format!("{}{}", held_back(&analysis), render_attachment_analysis_markdown(&analysis, "", true)))],
        total_parts: 1,
        ..AttachedDocument::default()
    };
    let document = analysis.document.clone().unwrap_or_else(counts);
    (analysis.filename, document)
}

/// One result of several. Two files with one name get a number, because the answer names its source.
fn joined(all: Vec<ChatAttachmentAnalysis>, started: Instant) -> ChatAttachmentAnalysis {
    let mut files: Vec<(String, AttachedDocument)> = Vec::new();
    for (name, document) in all.into_iter().map(text_of) {
        let same = files.iter().filter(|(known, _)| *known == name || known.starts_with(&format!("{name} ("))).count();
        files.push((if same == 0 { name } else { format!("{name} ({})", same + 1) }, document));
    }
    let names = files.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
    let document = AttachedDocument { unit: String::from("file"), total_parts: files.len(), files, ..AttachedDocument::default() };
    document_analysis(names, String::from("files"), document, started)
}

fn refused(status: StatusCode, code: &str, message: &str) -> Response {
    secure_json_response(status, json!({ "ok": false, "error": { "status": status.as_u16(), "code": code, "message": message } }))
}

/// `{"tokens": ["att-...", ...]}` of this person, in the order of the files.
pub(super) async fn api_chat_join_attachments(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(StatusCode::FORBIDDEN, json!({ "error": code, "execution_authority": false }));
    }
    let started = Instant::now();
    let asked = body["tokens"].as_array().map(Vec::as_slice).unwrap_or_default();
    let tokens: Vec<String> = asked.iter().filter_map(|token| extract_attachment_token_from_json(&json!({ "attachment_analysis_token": token }))).collect();
    if tokens.len() != asked.len() || !(2..=MAX_FILES).contains(&tokens.len()) {
        return refused(StatusCode::BAD_REQUEST, "attachment_count", "One question can have up to 5 files.");
    }
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    let mut all = Vec::with_capacity(tokens.len());
    for token in &tokens {
        let Some(analysis) = take_attachment_analysis(&state.db, &viewer, token).await else {
            return refused(StatusCode::GONE, "attachment_result_expired", "The result of an attached file is no longer available. Attach the files again.");
        };
        all.push(analysis);
    }
    let Some((now_s, token)) = allocate_ephemeral_token() else {
        return refused(StatusCode::INTERNAL_SERVER_ERROR, "attachment_token_failed", "could not create a download token");
    };
    let analysis = joined(all, started);
    let filename = analysis.filename.clone();
    keep_analysis(&state, now_s, &super::chat_attachment_analyzer::sealed_for(&viewer, &token), analysis).await;
    secure_json_response(StatusCode::OK, json!({ "ok": true, "analysis_token": token, "filename": filename, "files": tokens.len(), "more_questions": true }))
}

/// Makes a text the attached file of a question that no person is typing. `None` when it cannot be read.
pub(super) async fn keep_text(state: &AppState, viewer: &crate::access_gate::PrivateDataViewer, name: &str, text: &str) -> Option<String> {
    let analysis = super::chat_attachment_analyzer::analyze_attachment(name, text.as_bytes(), 0, false).ok()?;
    let analysis = joined(vec![analysis], Instant::now());
    let (now_s, token) = allocate_ephemeral_token()?;
    keep_analysis(state, now_s, &super::chat_attachment_analyzer::sealed_for(viewer, &token), analysis).await;
    Some(token)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::chat_attachment_analyzer::analyze_attachment;
    use super::super::chat_attachment_document::{columns_of, with_document};
    use super::super::planned_evidence::PlannedEvidence;
    use super::*;

    #[test]
    fn several_files_are_read_as_one_with_their_names() {
        let read = |name: &str, text: &str| analyze_attachment(name, text.as_bytes(), 0, true).unwrap();
        let all = joined(
            vec![
                read("plan.md", "The release starts on Monday."),
                read("jobs.csv", "job,seconds\nbackup,10\nsync,20\n"),
                read("plan.md", "The release was moved to Friday."),
            ],
            Instant::now(),
        );
        assert_eq!(all.filename, "plan.md, jobs.csv, plan.md (2)");
        let document = all.document.unwrap();
        assert_eq!(columns_of(&document), ["job", "seconds"]);
        let planned = with_document(PlannedEvidence::unread(), &all.filename, &document, "When is the release?");
        let text = |n: usize| format!("{}\n{}", planned.results[n].what, planned.results[n].lines.join("\n"));
        assert_eq!(planned.results.len(), 3);
        assert!(text(0).contains("plan.md") && text(0).contains("Monday"), "{}", text(0));
        assert!(text(1).contains("jobs.csv") && text(1).contains("job=backup"), "{}", text(1));
        assert!(text(2).contains("plan.md (2)") && text(2).contains("Friday"), "{}", text(2));
    }

    #[test]
    fn a_table_without_its_rows_says_that_a_setting_holds_them_back() {
        let read = |name: &str, text: &str| analyze_attachment(name, text.as_bytes(), 0, false).unwrap();
        let all = joined(vec![read("a.csv", "host,cpu\nweb-1,91\nweb-2,12\n"), read("app.log", "12:00 web-1 timeout")], Instant::now());
        let planned = with_document(PlannedEvidence::unread(), &all.filename, all.document.as_ref().unwrap(), "Which host is the busiest?");
        let text = |n: usize| planned.results[n].lines.join("\n");
        assert!(text(0).contains("a.csv HAS its rows") && text(0).contains("첨부한 표의 행을 AI 모델에 보내기") && text(0).contains("Owner"), "{}", text(0));
        assert!(!text(0).contains("web-2"), "{}", text(0));
        assert!(text(1).contains("timeout") && !text(1).contains("HAS its rows"), "{}", text(1));
        let persons = joined(vec![read("signins.csv", "createdDateTime,userPrincipalName,ipAddress,resultType\n2027-01-01T00:00:00Z,kim@contoso.example,10.1.2.3,50126\n"), read("a.txt", "note")], Instant::now());
        let planned = with_document(PlannedEvidence::unread(), &persons.filename, persons.document.as_ref().unwrap(), "Who failed?");
        assert!(planned.results[0].lines.join("\n").contains("whatever the settings are"), "{:?}", planned.results[0].lines);
    }

    #[test]
    fn long_files_share_the_room_of_one_answer() {
        let long = "word of a line\n".repeat(800);
        let all = joined((0..MAX_FILES).map(|n| analyze_attachment(&format!("{n}.txt"), long.as_bytes(), 0, true).unwrap()).collect(), Instant::now());
        let planned = with_document(PlannedEvidence::unread(), &all.filename, all.document.as_ref().unwrap(), "word");
        let size: usize = planned.results.iter().flat_map(|record| &record.lines).map(|line| line.chars().count()).sum();
        assert!(size < super::super::planned_evidence::DOCUMENT_CHARS + 5_000, "{size}");
        assert!(planned.results.iter().all(|record| record.lines.iter().any(|line| line.contains("only its beginning"))));
    }

    #[test]
    fn a_log_about_persons_stays_a_summary() {
        let csv = "Date (UTC),User,IP address,Status\n2027-01-01T00:00:00Z,kim@contoso.example,10.1.2.3,Failure\n";
        let all = joined(vec![analyze_attachment("signins.csv", csv.as_bytes(), 0, false).unwrap(), analyze_attachment("a.txt", b"note", 0, false).unwrap()], Instant::now());
        let kept = serde_json::to_string(&all).unwrap();
        assert!(!kept.contains("contoso") && !kept.contains("10.1.2.3"), "{kept}");
        assert_eq!(all.document.unwrap().files.len(), 2);
    }
}
