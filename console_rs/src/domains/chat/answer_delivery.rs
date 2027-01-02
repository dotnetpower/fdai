// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One stored answer leaves the chat: as a Word or PowerPoint file, by mail, or as a message in Teams.
//! The server reads the answer from its own record, so that nobody can send other words in its name.

use super::*;
use crate::domains::settings::{has_teams_address, send_teams_card};
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::evidence::email_attachment_sender::{inspect_mail_transport_status, send_email_with_attachments, EmailAttachment, EmailMessage};
use crate::repos::evidence::report_schedules::is_valid_schedule_email;
use crate::repos::operations::investigations::new_id;
use fdai_domain_core::azure_support_ticket::redact_support_payload_secrets;
use fdai_report_studio::answer::{Answer, Block, Span};
use fdai_report_studio::answer_pdf;
use fdai_report_studio::model::Locale;
use std::fmt::Write as _;

const MOST_RECIPIENTS: usize = 10;
const MAX_NOTE: usize = 500;
/// A whole Teams message may take 28 KB.
const CARD_BYTES: usize = 20_000;
const CARD_ROWS: usize = 20;
const CARD_COLUMNS: usize = 5;

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code, "execution_authority": false }))
}

pub(super) fn language(text: Option<&str>) -> Locale {
    if text == Some("en") { Locale::En } else { Locale::Ko }
}

/// "2027-01-02 09:00 KST" in both languages.
pub(super) fn minute(iso: &str) -> String {
    let text = crate::repos::chat::format_iso_utc_to_kst_en(iso);
    text.rsplit_once(" KST").map_or(text.clone(), |(time, _)| format!("{} KST", time.get(..16).unwrap_or(time)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Word,
    Slides,
    /// For the engineers of a support request: secrets are hidden, and the sources stand at the end.
    Paper,
}

impl FileKind {
    fn of(text: &str) -> Option<Self> {
        match text {
            "docx" => Some(Self::Word),
            "pptx" => Some(Self::Slides),
            "pdf" => Some(Self::Paper),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Word => "docx",
            Self::Slides => "pptx",
            Self::Paper => "pdf",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Word => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Self::Slides => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            Self::Paper => "application/pdf",
        }
    }

    async fn written(self, answer: Answer) -> Option<Vec<u8>> {
        let write = move || match self {
            Self::Word => fdai_report_studio::docx::render(&answer),
            Self::Slides => fdai_report_studio::pptx::render_answer(&answer),
            Self::Paper => paper(&answer),
        };
        match tokio::task::spawn_blocking(write).await {
            Ok(Ok(bytes)) => Some(bytes),
            Ok(Err(reason)) => {
                eprintln!("[fdai-console] the file of an answer was not written: {reason:?}");
                None
            }
            Err(_) => None,
        }
    }
}

fn paper(answer: &Answer) -> Result<Vec<u8>, fdai_report_studio::StudioError> {
    let assets: Vec<_> = answer_pdf::files(answer)?.into_iter().map(|(path, bytes)| crate::pdf_engine::VirtualAsset { path: path.into(), bytes }).collect();
    crate::pdf_engine::compile_typst_to_pdf(answer_pdf::TEMPLATE, &assets).map_err(fdai_report_studio::StudioError::Render)
}

/// The answer for somebody outside: without secrets, and with the sources that its numbers in brackets name.
fn evidence_of(turn: &Value, locale: Locale) -> Answer {
    let clean = |key: &str| redact_support_payload_secrets(turn[key].as_str().unwrap_or_default()).0;
    let mut text = clean("assistant_answer");
    let sources: Vec<String> = turn["citations"].as_array().into_iter().flatten()
        .filter_map(|one| Some(format!("- [{}] {}", one["id"].as_u64()?, one["title"].as_str().filter(|title| !title.is_empty())?))).collect();
    if !sources.is_empty() {
        let _ = write!(text, "\n\n## {}\n{}", locale.t("Sources", "확인한 자료"), sources.join("\n"));
    }
    let surfaces = turn["surfaces"].as_array().map_or(&[][..], Vec::as_slice);
    Answer::new(locale, &clean("user_message"), &minute(turn["recorded_at"].as_str().unwrap_or_default()), &text, surfaces)
}

/// The findings of one answer as a PDF for a support request.
pub(super) async fn support_evidence(turn: &Value, locale: Locale) -> Option<Vec<u8>> {
    FileKind::Paper.written(evidence_of(turn, locale)).await
}

/// A turn of a conversation that the viewer may see.
pub(super) async fn turn_of(state: &AppState, store: &SharedChatStore, headers: &HeaderMap, session: &str, turn: u64) -> Option<Value> {
    let viewer = private_data_viewer(state, headers).await;
    let session = session_for(state, store, &viewer, &sanitize_session_id(Some(session), "")).await?;
    let found = session["turns"].as_array()?.iter().find(|one| one["turn_index"].as_u64() == Some(turn))?.clone();
    found["assistant_answer"].as_str().is_some_and(|text| !text.trim().is_empty()).then_some(found)
}

/// The newest turn with these words as its answer.
pub(super) async fn turn_with(state: &AppState, store: &SharedChatStore, headers: &HeaderMap, session: &str, text: &str) -> Option<Value> {
    let viewer = private_data_viewer(state, headers).await;
    let session = session_for(state, store, &viewer, &sanitize_session_id(Some(session), "")).await?;
    session["turns"].as_array()?.iter().rev().find(|one| one["assistant_answer"].as_str().is_some_and(|answer| !answer.is_empty() && answer.trim() == text.trim())).cloned()
}

fn answer_of(turn: &Value, locale: Locale) -> Answer {
    let text = |key: &str| turn[key].as_str().unwrap_or_default();
    let surfaces = turn["surfaces"].as_array().map_or(&[][..], Vec::as_slice);
    Answer::new(locale, text("user_message"), &minute(text("recorded_at")), text("assistant_answer"), surfaces)
}

#[derive(Deserialize)]
pub(super) struct FileQuery {
    format: Option<String>,
    lang: Option<String>,
}

pub(super) async fn file_response(answer: Answer, kind: &str) -> Response {
    let Some(kind) = FileKind::of(kind) else { return refusal(StatusCode::BAD_REQUEST, "unknown_format") };
    let Some(bytes) = kind.written(answer).await else { return refusal(StatusCode::INTERNAL_SERVER_ERROR, "file_not_written") };
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind.content_type()));
    if let Ok(name) = HeaderValue::from_str(&format!("attachment; filename=\"fdai-answer.{}\"", kind.name())) {
        headers.insert(header::CONTENT_DISPOSITION, name);
    }
    apply_security_headers(headers, None);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) async fn api_answer_file(
    State(state): State<AppState>, Extension(store): Extension<SharedChatStore>, headers: HeaderMap,
    Path((session, turn)): Path<(String, u64)>, Query(asked): Query<FileQuery>,
) -> Response {
    let Some(turn) = turn_of(&state, &store, &headers, &session, turn).await else { return refusal(StatusCode::NOT_FOUND, "answer_not_found") };
    let (format, locale) = (asked.format.as_deref().unwrap_or_default(), language(asked.lang.as_deref()));
    let answer = if format == "pdf" { evidence_of(&turn, locale) } else { answer_of(&turn, locale) };
    file_response(answer, format).await
}

/// Where an answer can go to from here.
pub(super) async fn api_answer_channels(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mail = inspect_mail_transport_status();
    let may = require_chat_action_role(&state, &headers, MutationAuthPolicy::operator_write()).await.is_ok();
    secure_json_response(StatusCode::OK, json!({
        "mail": mail["configured"] == true, "sender": mail["sender_masked"], "teams": has_teams_address(&state), "can_send": may, "most_recipients": MOST_RECIPIENTS,
    }))
}

fn esc(raw: &str) -> String {
    raw.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn html_spans(spans: &[Span]) -> String {
    spans.iter().map(|span| {
        let text = if span.code { format!("<code style=\"background:#f5f8fd;padding:1px 4px\">{}</code>", esc(&span.text)) } else { esc(&span.text) };
        if span.bold { format!("<b>{text}</b>") } else { text }
    }).collect()
}

/// Mail programs read little CSS, so everything stands at its element.
fn html(answer: &Answer, note: &str) -> String {
    let mut out = String::from("<div style=\"font-family:'Segoe UI','Malgun Gothic',sans-serif;font-size:14px;line-height:1.55;color:#0f1b33;max-width:760px\">");
    if !note.is_empty() {
        let _ = write!(out, "<p>{}</p><hr style=\"border:0;border-top:1px solid #e1e6ef\">", esc(note).replace('\n', "<br>"));
    }
    let _ = write!(out, "<h1 style=\"font-size:20px;margin:12px 0 4px\">{}</h1><p style=\"color:#5a6780;font-size:12px;margin:0 0 12px\">{}</p>", esc(&answer.title()), esc(&answer.origin()));
    html_blocks(&mut out, answer);
    out + "</div>"
}

fn html_blocks(out: &mut String, answer: &Answer) {
    for block in &answer.blocks {
        let _ = match block {
            Block::Heading(text) => write!(out, "<h2 style=\"font-size:16px;margin:20px 0 6px\">{}</h2>", esc(text)),
            Block::Text(spans) => write!(out, "<p style=\"margin:0 0 10px\">{}</p>", html_spans(spans)),
            Block::Item { mark, depth, spans } => write!(out, "<p style=\"margin:0 0 4px {}px\">{} {}</p>", 4 + depth * 18, esc(mark), html_spans(spans)),
            Block::Code(text) => write!(out, "<pre style=\"background:#f5f8fd;padding:10px;font-size:12px;white-space:pre-wrap\">{}</pre>", esc(text)),
            Block::Table { head, rows } => {
                let row = |cells: &[String], tag: &str, line: &str| {
                    let cells: String = cells.iter().map(|cell| format!("<{tag} style=\"text-align:left;vertical-align:top;padding:5px 12px 5px 0;border-bottom:1px solid {line}\">{}</{tag}>", esc(cell))).collect();
                    format!("<tr>{cells}</tr>")
                };
                write!(out, "<table style=\"border-collapse:collapse;font-size:13px;margin:0 0 14px\">{}{}</table>", row(head, "th", "#9aa8c0"), rows.iter().map(|cells| row(cells, "td", "#e1e6ef")).collect::<String>())
            }
        };
    }
}

/// A Markdown text for a service that stores HTML.
pub(super) fn markdown_as_html(text: &str) -> String {
    let mut out = String::new();
    html_blocks(&mut out, &Answer::new(Locale::En, "", "", text, &[]));
    out
}

/// Teams reads Markdown in a card, so a name with marks must not turn into a link or a format.
fn card_text(raw: &str) -> String {
    raw.chars().flat_map(|c| matches!(c, '*' | '[' | ']' | '`' | '\\' | '~' | '_').then_some('\\').into_iter().chain([c])).collect()
}

fn card(answer: &Answer, note: &str) -> Value {
    let l = answer.locale;
    let line = |text: String| json!({ "type": "TextBlock", "text": text, "wrap": true });
    let small = |text: String| json!({ "type": "TextBlock", "text": text, "wrap": true, "isSubtle": true, "size": "Small" });
    let spans = |spans: &[Span]| spans.iter().map(|span| {
        let text = card_text(&span.text);
        // Marks around a space are shown as they are.
        if span.bold && !text.is_empty() && text.trim() == text { format!("**{text}**") } else { text }
    }).collect::<String>();
    let mut body = Vec::new();
    if !note.is_empty() {
        body.push(line(card_text(note)));
    }
    body.push(json!({ "type": "TextBlock", "text": card_text(&answer.title()), "wrap": true, "weight": "Bolder", "size": "Large", "separator": !note.is_empty() }));
    body.push(small(card_text(&answer.origin())));
    let mut is_cut = false;
    for block in &answer.blocks {
        let next = match block {
            Block::Heading(text) => vec![json!({ "type": "TextBlock", "text": card_text(text), "wrap": true, "weight": "Bolder", "spacing": "Large" })],
            Block::Text(text) => vec![line(spans(text))],
            Block::Item { mark, depth, spans: text } => vec![json!({ "type": "TextBlock", "text": format!("{}{mark} {}", "\u{2003}".repeat(*depth), spans(text)), "wrap": true, "spacing": "Small" })],
            Block::Code(text) => vec![json!({ "type": "TextBlock", "text": card_text(text), "wrap": true, "fontType": "Monospace", "size": "Small" })],
            Block::Table { head, rows } => {
                is_cut |= rows.len() > CARD_ROWS || head.len() > CARD_COLUMNS;
                std::iter::once((head, true)).chain(rows.iter().take(CARD_ROWS).map(|row| (row, false))).map(|(cells, is_head)| json!({
                    "type": "ColumnSet", "spacing": "Small", "separator": !is_head,
                    "columns": cells.iter().take(CARD_COLUMNS).map(|cell| json!({ "type": "Column", "width": "stretch", "items": [
                        { "type": "TextBlock", "text": if cell.is_empty() { String::from("-") } else { card_text(cell) }, "wrap": true, "size": "Small", "isSubtle": is_head }
                    ] })).collect::<Vec<_>>(),
                })).collect()
            }
        };
        if json!(body).to_string().len() + json!(next).to_string().len() > CARD_BYTES {
            is_cut = true;
            break;
        }
        body.extend(next);
    }
    if is_cut {
        body.push(small(l.t("This is a part of the answer. The whole answer is in the FDAI chat.", "답변의 일부입니다. 전체 답변은 FDAI 채팅에 있습니다.").to_string()));
    }
    if !answer.charts.is_empty() {
        body.push(small(l.t("The charts of the answer are in the FDAI chat.", "답변의 차트는 FDAI 채팅에서 볼 수 있습니다.").to_string()));
    }
    json!({ "type": "message", "attachments": [{
        "contentType": "application/vnd.microsoft.card.adaptive", "contentUrl": null,
        "content": { "$schema": "http://adaptivecards.io/schemas/adaptive-card.json", "type": "AdaptiveCard", "version": "1.4", "msteams": { "width": "Full" }, "body": body },
    }] })
}

/// Where a request wants the answer to go.
enum Way {
    Mail { to: Vec<String>, file: Option<FileKind> },
    Teams,
}

fn way_of(body: &Value) -> Result<(Way, String), &'static str> {
    let note = redact_sensitive_text(body["note"].as_str().unwrap_or_default().trim());
    if note.chars().count() > MAX_NOTE {
        return Err("invalid_note");
    }
    match body["to"].as_str() {
        Some("teams") => Ok((Way::Teams, note)),
        Some("mail") => {
            let mut to: Vec<String> = Vec::new();
            for one in body["recipients"].as_array().ok_or("invalid_recipients")? {
                let one = one.as_str().map(str::trim).filter(|one| is_valid_schedule_email(one)).ok_or("invalid_recipients")?;
                if !to.iter().any(|known| known.eq_ignore_ascii_case(one)) {
                    to.push(one.to_string());
                }
            }
            if to.is_empty() || to.len() > MOST_RECIPIENTS {
                return Err("invalid_recipients");
            }
            let file = match body["format"].as_str().unwrap_or_default() {
                "" => None,
                kind => Some(FileKind::of(kind).ok_or("unknown_format")?),
            };
            Ok((Way::Mail { to, file }, note))
        }
        _ => Err("unknown_channel"),
    }
}

async fn sent(state: &AppState, answer: Answer, way: &Way, note: &str) -> Result<(), &'static str> {
    match way {
        Way::Teams => send_teams_card(state, &card(&answer, note)).await,
        Way::Mail { to, file } => {
            if inspect_mail_transport_status()["configured"] != true {
                return Err("mail_not_configured");
            }
            let (subject, html_body) = (format!("[FDAI] {}", answer.title().replace(['\r', '\n'], " ")), html(&answer, note));
            let plain: Vec<String> = answer.blocks.iter().map(|block| match block {
                Block::Heading(text) | Block::Code(text) => text.clone(),
                Block::Text(spans) => spans.iter().map(|span| span.text.as_str()).collect(),
                Block::Item { mark, spans, .. } => format!("{mark} {}", spans.iter().map(|span| span.text.as_str()).collect::<String>()),
                Block::Table { head, rows } => std::iter::once(head).chain(rows).map(|row| row.join(" | ")).collect::<Vec<_>>().join("\n"),
            }).collect();
            let text_body = [note, &answer.title(), &answer.origin(), &plain.join("\n")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
            let attachments = match file {
                None => Vec::new(),
                Some(kind) => vec![EmailAttachment {
                    filename: format!("fdai-answer.{}", kind.name()), content_type: kind.content_type().to_string(),
                    bytes: kind.written(answer).await.ok_or("file_not_written")?,
                }],
            };
            let outcome = send_email_with_attachments(&EmailMessage { recipients: to.clone(), subject, text_body, html_body, attachments }).await;
            if outcome.status == "sent" {
                return Ok(());
            }
            // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
            eprintln!("[fdai-console] an answer was not sent by mail: {}", outcome.detail.escape_debug());
            Err("mail_not_sent")
        }
    }
}

/// The audit log keeps who sent which answer to whom, and not the words.
async fn write_down(state: &AppState, person: &str, turn: &Value, way: &Way, outcome: Result<(), &'static str>) {
    let (channel, to, file) = match way {
        Way::Teams => ("teams", Vec::new(), None),
        Way::Mail { to, file } => ("mail", to.clone(), file.map(FileKind::name)),
    };
    let id = new_id();
    let record = json!({
        "id": id, "at": now_utc_iso(), "by": person, "channel": channel, "recipients": to, "format": file, "request_id": turn["request_id"],
        "question": turn["user_message"].as_str().unwrap_or_default().chars().take(200).collect::<String>(),
        "sent": outcome.is_ok(), "reason": outcome.err(),
    });
    // The last one stands in the record, and every one in the audit log.
    if let Err(reason) = state.db.execute_audited_kv_mutation("chat:last-sent-answer", &record.to_string(), person, "chat_answer_sent", &format!("chat-answer-sent:{id}")).await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] a sent answer is missing in the audit log: {}", reason.escape_debug());
    }
}

pub(super) async fn api_answer_send(
    State(state): State<AppState>, Extension(store): Extension<SharedChatStore>, headers: HeaderMap,
    Path((session, turn)): Path<(String, u64)>, body: Bytes,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return refusal(StatusCode::FORBIDDEN, code);
    }
    let person = match verify_mutation_actor(&headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await {
        Ok(person) => person.id,
        Err((status, code)) => return refusal(status, code),
    };
    // Without the audit log nobody could tell later what left the chat.
    if !state.db.mutations_allowed() {
        return refusal(StatusCode::FORBIDDEN, "db_writes_disabled");
    }
    let Some(_write_lease) = try_acquire_chat_write_lease() else { return refusal(StatusCode::TOO_MANY_REQUESTS, "busy") };
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (way, note) = match way_of(&body) {
        Ok(asked) => asked,
        Err(code) => return refusal(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let Some(turn) = turn_of(&state, &store, &headers, &session, turn).await else { return refusal(StatusCode::NOT_FOUND, "answer_not_found") };
    let outcome = sent(&state, answer_of(&turn, language(body["lang"].as_str())), &way, &note).await;
    write_down(&state, &person, &turn, &way, outcome).await;
    match outcome {
        Ok(()) => secure_json_response(StatusCode::OK, json!({ "sent": true })),
        Err(code) => refusal(if code.ends_with("not_configured") { StatusCode::CONFLICT } else { StatusCode::BAD_GATEWAY }, code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn() -> Value {
        json!({ "turn_index": 1, "user_message": "VM이 몇 대야?", "recorded_at": "2027-01-02T00:05:09Z",
            "assistant_answer": "## 요약\n**2대**입니다 [1]. <b>x</b>\n\n| 이름 | 값 |\n|---|---|\n| vm_a | 1 |\n\n```\naz vm list\n```" })
    }

    #[test]
    fn a_mail_shows_the_answer_and_no_markup_of_others() {
        let text = html(&answer_of(&turn(), Locale::Ko), "확인 부탁드립니다");
        for words in ["확인 부탁드립니다", "VM이 몇 대야?", "2027-01-02 09:05 KST", "<b>2대</b>", "&lt;b&gt;x&lt;/b&gt;", "vm_a</td>", "az vm list</pre>"] {
            assert!(text.contains(words), "{words}: {text}");
        }
    }

    #[tokio::test]
    async fn the_evidence_for_support_hides_secrets_and_names_its_sources() {
        let mut turn = turn();
        turn["assistant_answer"] = "It failed [1]. password=Sup3rSecretValue99 was in the log.".into();
        turn["citations"] = json!([{ "id": 1, "title": "Log of vm-web-01" }]);
        let answer = evidence_of(&turn, Locale::En);
        let text = format!("{:?}", answer.blocks);
        assert!(!text.contains("Sup3rSecretValue99") && text.contains("[1] Log of vm-web-01") && text.contains("Sources"), "{text}");
        assert!(support_evidence(&turn, Locale::Ko).await.is_some_and(|bytes| bytes.starts_with(b"%PDF")));
    }

    #[test]
    fn a_card_stays_within_the_limit_of_teams_and_says_what_is_missing() {
        let small = card(&answer_of(&turn(), Locale::Ko), "").to_string();
        assert!(small.contains("**2대**") && small.contains(r"vm\\_a") && !small.contains("일부입니다"), "{small}");
        let mut long = turn();
        long["assistant_answer"] = json!("긴 문장이 이어집니다. ".repeat(40).lines().cycle().take(100).collect::<Vec<_>>().join("\n"));
        let big = card(&answer_of(&long, Locale::Ko), "").to_string();
        assert!(big.len() < 28_000 && big.contains("일부입니다"), "{}", big.len());
    }

    #[test]
    fn only_real_addresses_get_an_answer() {
        let ask = |to: Value| way_of(&json!({ "to": "mail", "recipients": to, "format": "docx" })).map(|(way, _)| match way { Way::Mail { to, .. } => to.len(), Way::Teams => 0 });
        assert_eq!(ask(json!(["ops@example.com", "OPS@example.com", "a@example.com"])), Ok(2));
        for bad in [json!([]), json!(["ops"]), json!(["a@example.com\r\nBcc: b@example.com"]), json!((0..11).map(|n| format!("a{n}@example.com")).collect::<Vec<_>>()), json!("a@example.com")] {
            assert_eq!(ask(bad), Err("invalid_recipients"));
        }
        assert_eq!(way_of(&json!({ "to": "sms" })).err(), Some("unknown_channel"));
    }
}
