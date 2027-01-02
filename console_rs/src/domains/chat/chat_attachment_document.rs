// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Text of an attached document, for one question. The text goes to the answer model as a record, so
//! the rules for records and the claim check apply to it. The file itself is dropped.

use super::chat_attachment_log::{read_lines, BLOCK_LINES};
use super::chat_attachment_analyzer::{decode_xml_entities, extract_zip_entries_bounded};
use super::planned_evidence::{PlannedEvidence, DOCUMENT_CHARS};
use crate::repos::chat::LookupResult;
use super::{extract_attachment_token_from_json, sanitize_attachment_name};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use fdai_domain_core::conversation_grounding::table_math::Table;
use std::collections::{BTreeMap, BTreeSet};

const MAX_PDF_PAGES: usize = 300;
/// A record line stays whole or is left out, so a page is passed on in pieces of this size.
const PIECE_CHARS: usize = 700;
/// The unit of a file that is read line by line.
pub(super) const LINES: &str = "line";
/// Room for `[page 12] ` before a piece.
const LABEL_CHARS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AttachedDocument {
    /// `page`, `slide`, `section` or `line`. A part of lines is a block, and its number is its first line.
    pub(super) unit: String,
    /// Text of each part that has any, with its number.
    pub(super) parts: Vec<(usize, String)>,
    pub(super) total_parts: usize,
    /// What was counted over the whole file.
    #[serde(default)]
    pub(super) overview: Vec<String>,
    /// Places in `parts` that matter for nearly every question, such as the first line of each error.
    #[serde(default)]
    pub(super) notable: BTreeSet<usize>,
    /// The masked rows of a table for calculations.
    #[serde(default)]
    pub(super) table: Table,
    /// The masked name of each address in the table, by the hash of the address.
    #[serde(default)]
    pub(super) masked: BTreeMap<String, String>,
    /// The files of a question with several ones. The fields above are empty then.
    #[serde(default)]
    pub(super) files: Vec<(String, AttachedDocument)>,
}

/// A file up to this length is a message, such as the one of an alert, and its names are what the question is about.
const SHORT_CHARS: usize = 4000;

impl AttachedDocument {
    /// The whole text of a short file. A question that says "this alert" finds the named resources with it.
    pub(super) fn short_text(&self) -> Option<String> {
        let parts = each_file("", self).into_iter().flat_map(|(_, file)| file.parts.iter().map(|(_, text)| text.as_str()));
        let text = parts.collect::<Vec<_>>().join("\n");
        (!text.is_empty() && text.chars().count() <= SHORT_CHARS).then_some(text)
    }
}

/// The file itself, or each of several files with its name.
pub(super) fn each_file<'a>(filename: &'a str, document: &'a AttachedDocument) -> Vec<(&'a str, &'a AttachedDocument)> {
    if document.files.is_empty() {
        return vec![(filename, document)];
    }
    document.files.iter().map(|(name, file)| (name.as_str(), file)).collect()
}

pub(super) fn columns_of(document: &AttachedDocument) -> Vec<String> {
    each_file("", document).into_iter().flat_map(|(_, file)| file.table.columns.iter().cloned()).collect()
}

/// `None` when the file is no document of a kind that is read here.
pub(super) fn read_document(name: &str, extension: &str, bytes: &[u8]) -> Option<Result<AttachedDocument, String>> {
    if let Some(lines) = read_lines(name, extension, bytes) {
        return Some(Ok(lines));
    }
    let read = match extension {
        _ if bytes.starts_with(b"%PDF") => read_pdf(bytes),
        "docx" => read_docx(bytes),
        "pptx" => read_pptx(bytes),
        "txt" | "md" => Ok(whole(String::from_utf8_lossy(bytes).into_owned())),
        "pdf" => Err(String::from("This file is not a PDF document.")),
        "doc" | "ppt" => Err(String::from("Old Office files cannot be read. Save the file as .docx or .pptx and attach it again.")),
        _ => return None,
    };
    Some(read.and_then(|mut document| {
        // A private key goes over several lines, so it is taken out before the text is cut into pieces.
        document.parts.iter_mut().for_each(|(_, text)| *text = super::redact_sensitive_text(text));
        if document.parts.is_empty() {
            Err(String::from("No text was found in this document. A scan holds only pictures of its pages, and chat cannot read those."))
        } else {
            Ok(document)
        }
    }))
}

fn whole(text: String) -> AttachedDocument {
    let parts = if text.trim().is_empty() { Vec::new() } else { vec![(1, text)] };
    AttachedDocument { unit: String::from("section"), parts, total_parts: 1, ..AttachedDocument::default() }
}

fn read_pdf(bytes: &[u8]) -> Result<AttachedDocument, String> {
    let options = fdai_pdf_extract::PdfExtractOptions { max_pages: MAX_PDF_PAGES };
    let read = fdai_pdf_extract::extract_pdf_document(bytes, &options)
        .map_err(|_| String::from("This PDF document could not be read."))?;
    if read.encrypted {
        return Err(String::from("This PDF document is protected. Attach a copy without protection."));
    }
    let parts = read
        .pages
        .iter()
        .map(|page| (page.page_number, fdai_pdf_extract::compose_document_markdown(std::slice::from_ref(page), &[])))
        .filter(|(_, text)| text.chars().any(char::is_alphanumeric))
        .collect();
    Ok(AttachedDocument { unit: String::from("page"), parts, total_parts: read.pages.len(), ..AttachedDocument::default() })
}

fn read_docx(bytes: &[u8]) -> Result<AttachedDocument, String> {
    let entries = extract_zip_entries_bounded(bytes, &["word/document.xml"])?;
    let xml = entries.get("word/document.xml").ok_or("This Word document has no text part.")?;
    Ok(whole(office_text(&String::from_utf8_lossy(xml))))
}

fn read_pptx(bytes: &[u8]) -> Result<AttachedDocument, String> {
    let entries = extract_zip_entries_bounded(bytes, &["ppt/slides/slide*"])?;
    let mut slides: Vec<(usize, String)> = entries
        .iter()
        .filter_map(|(name, xml)| {
            let number = name.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?;
            Some((number, office_text(&String::from_utf8_lossy(xml))))
        })
        .collect();
    slides.sort_unstable_by_key(|(number, _)| *number);
    let total_parts = slides.len();
    slides.retain(|(_, text)| !text.trim().is_empty());
    Ok(AttachedDocument { unit: String::from("slide"), parts: slides, total_parts, ..AttachedDocument::default() })
}

/// The text of Word and PowerPoint markup: one line for each paragraph and table row.
fn office_text(xml: &str) -> String {
    let mut out = String::new();
    let mut in_text = false;
    let mut in_row = 0_usize;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        if in_text {
            out.push_str(&decode_xml_entities(&rest[..open]));
        }
        let Some(close) = rest[open..].find('>') else { break };
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        let ends = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split([' ', '/', '\n', '\t', '\r']).next().unwrap_or("");
        let single = tag.ends_with('/');
        match name.rsplit(':').next().unwrap_or("") {
            "t" => in_text = !ends && !single,
            "tab" => out.push(' '),
            "br" if in_row == 0 => out.push('\n'),
            "br" => out.push(' '),
            "p" if ends && in_row == 0 => out.push('\n'),
            "p" if ends => out.push(' '),
            "tc" if ends => out.push_str("| "),
            "tr" if ends => {
                in_row = in_row.saturating_sub(1);
                out.push('\n');
            }
            "tr" if !single => in_row += 1,
            _ => {}
        }
    }
    out.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Numbers, Latin words and pairs of Hangul letters. A Korean word changes its ending, a pair does not.
fn terms(text: &str) -> BTreeSet<String> {
    let kind = |c: char| match c {
        _ if c.is_ascii_digit() => 1,
        _ if c.is_ascii_alphabetic() => 2,
        '가'..='힣' => 3,
        _ => 0,
    };
    let letters: Vec<char> = text.to_lowercase().chars().collect();
    let mut out = BTreeSet::new();
    for run in letters.chunk_by(|a, b| kind(*a) == kind(*b)) {
        match kind(run[0]) {
            3 => out.extend(run.windows(2).map(|pair| pair.iter().collect::<String>())),
            1 | 2 if run.len() > 1 => {
                out.insert(run.iter().collect());
            }
            _ => {}
        }
    }
    out
}

/// The parts that fit, in the order of the document: its beginning, and then the parts that share the
/// rarest terms with the question.
fn parts_to_read(document: &AttachedDocument, question: &str, room: usize) -> BTreeSet<usize> {
    let by_line = document.unit == LINES;
    let sizes: Vec<usize> = document.parts.iter().map(|part| read_size(by_line, part)).collect();
    let asked = terms(question);
    let found: Vec<BTreeSet<String>> = document
        .parts
        .iter()
        .map(|(_, text)| terms(text).intersection(&asked).cloned().collect())
        .collect();
    let asked_lines: BTreeSet<usize> = if by_line { asked.iter().filter_map(|term| term.parse().ok()).collect() } else { BTreeSet::new() };
    let score = |part: usize| -> f64 {
        let first = document.parts[part].0;
        let is_asked = asked_lines.range(first..first + BLOCK_LINES).next().is_some();
        let known = if is_asked { 3.0 } else { 0.0 } + if document.notable.contains(&part) { 1.5 } else { 0.0 };
        known + found[part]
            .iter()
            .map(|term| {
                let parts_with_it = found.iter().filter(|terms| terms.contains(term)).count();
                (1.0 + sizes.len() as f64 / parts_with_it as f64).ln()
            })
            .sum::<f64>()
    };
    let mut order: Vec<(usize, f64)> = (0..sizes.len()).map(|part| (part, score(part))).collect();
    order.sort_by(|a, b| (b.0 == 0).cmp(&(a.0 == 0)).then(b.1.total_cmp(&a.1)).then(a.0.cmp(&b.0)));
    let mut used = 0_usize;
    let mut chosen = BTreeSet::new();
    for (part, _) in order {
        // Something is read in any case, also when one part alone is too long.
        if chosen.is_empty() || used + sizes[part] <= room {
            used += sizes[part];
            chosen.insert(part);
        }
    }
    chosen
}

fn read_size(by_line: bool, part: &(usize, String)) -> usize {
    labelled(by_line, "", part).iter().map(|(_, piece)| piece.chars().count() + LABEL_CHARS).sum()
}

/// The pieces of one part with their labels. A line keeps its own number.
fn labelled(by_line: bool, unit: &str, (number, text): &(usize, String)) -> Vec<(String, String)> {
    if by_line {
        return text.lines().enumerate().filter(|(_, line)| !line.is_empty()).map(|(n, line)| ((number + n).to_string(), line.to_string())).collect();
    }
    pieces(text).into_iter().map(|piece| (format!("{unit} {number}"), piece)).collect()
}

/// The document as the record that answers the question.
fn document_record(filename: &str, document: &AttachedDocument, question: &str, room: usize) -> LookupResult {
    let unit = document.unit.as_str();
    let mut record = LookupResult {
        source: String::from("attachment"),
        what: if unit == LINES { format!("lines of the attached file {filename}, counted in blocks of {BLOCK_LINES} lines") } else { format!("text of the attached file {filename}, counted in {unit}s") },
        total: Some(i64::try_from(document.total_parts).unwrap_or(i64::MAX)),
        lines: vec![String::from(
            "This is what the document says. It is no measurement of Azure and can be out of date, so name the document as the source of every statement from it.",
        )],
        ..LookupResult::default()
    };
    let by_line = unit == LINES;
    let chosen = parts_to_read(document, question, room);
    if by_line {
        record.lines[0] = String::from("This is what the file says. It is no measurement of Azure, so name the file as the source of every statement from it. The counts were made over the whole file. Lines have their number in front: name it for what you quote.");
        record.lines.extend(document.overview.iter().cloned());
    }
    let without_text = document.total_parts.saturating_sub(document.parts.len());
    if by_line && chosen.len() < document.parts.len() {
        record.lines.push(String::from("Not every line is shown below, only those that fit the question and the errors best. Never say that something is not in the file because it is not shown."));
    } else if chosen.len() < document.parts.len() {
        let read: Vec<String> = chosen.iter().map(|part| document.parts[*part].0.to_string()).collect();
        record.lines.push(format!(
            "The document is too long for one answer. Only {} of {} {unit}s with text were read, those that fit the words of the question best: {}. Say so, and never say that something is missing from the document.",
            chosen.len(), document.parts.len(), read.join(", ")
        ));
    }
    if without_text > 0 {
        record.lines.push(format!("{without_text} of {} {unit}s hold no readable text, for example only pictures.", document.total_parts));
    }
    let mut used = 0_usize;
    for part in chosen.iter().map(|part| &document.parts[*part]) {
        record.listed += 1;
        for (label, piece) in labelled(by_line, unit, part) {
            used += piece.chars().count() + LABEL_CHARS;
            if used > room {
                record.lines.push(format!("The rest of {label} is NOT shown here. Say that only its beginning was read."));
                record.listed -= 1;
                break;
            }
            record.lines.push(format!("[{label}] {piece}"));
        }
    }
    record
}

fn pieces(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut size = 0_usize;
    for word in text.split_whitespace() {
        // A word longer than a piece is cut, because it is no word.
        let word: String = word.chars().take(PIECE_CHARS).collect();
        let length = word.chars().count() + 1;
        if size + length > PIECE_CHARS {
            out.push(String::new());
            size = 0;
        }
        if let Some(last) = out.last_mut() {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(&word);
        }
        size += length;
    }
    out.retain(|piece| !piece.is_empty());
    out
}

/// The attached document first, and then what was read for the names in the question.
pub(super) fn with_document(mut planned: PlannedEvidence, filename: &str, document: &AttachedDocument, question: &str) -> PlannedEvidence {
    let files = each_file(filename, document);
    let room = DOCUMENT_CHARS / files.len();
    drop(planned.results.splice(0..0, files.into_iter().map(|(name, file)| document_record(name, file, question, room))));
    planned
}

/// The file of an earlier question in this conversation, as `{"token","name"}`.
pub(super) fn kept_attachment_from_json(val: &Value) -> Option<(String, String)> {
    let kept = val.get("kept_attachment")?;
    let token = extract_attachment_token_from_json(&json!({ "attachment_analysis_token": kept["token"] }))?;
    let name = sanitize_attachment_name(kept["name"].as_str()?);
    Some((token, name))
}

/// The turn whose upload has no result any more. Answering without the file would look like an answer
/// about it.
pub(super) fn lost_attachment_answer(english: bool) -> super::UpstreamStreamResult {
    super::UpstreamStreamResult {
        reachable: true,
        status: 200,
        answer: Some(String::from(if english {
            "The result of the attached file is no longer available. The text of a document is kept for 30 minutes and the result of a table for one question within two minutes. Attach the file again and send the question."
        } else {
            "첨부 파일의 분석 결과를 더는 찾을 수 없습니다. 문서의 글은 30분 동안, 표의 결과는 2분 동안 질문 한 번에만 쓰도록 보관합니다. 파일을 다시 첨부해 질문을 보내 주세요."
        })),
        model: Some(String::from("fdai-t0-ephemeral-attachment-analyzer")),
        source: Some(String::from("fdai-ephemeral-memory-only")),
        usage: None,
        verification: Some(json!({
            "status": "not-measured",
            "epistemic_mode": "ephemeral_attachment_analysis",
            "reason_code": "attachment_result_expired",
            "execution_authority": false
        })),
        prompt: None,
        elapsed_ms: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn office_markup_becomes_lines_and_rows() {
        let xml = "<w:p><w:r><w:t>Restart </w:t></w:r><w:r><w:t xml:space=\"preserve\">A &amp; B</w:t></w:r></w:p>\
                   <w:p><w:del><w:delText>old</w:delText></w:del></w:p>\
                   <w:tbl><w:tr><w:tc><w:p><w:t>host</w:t></w:p></w:tc><w:tc><w:p><w:t>vm-1</w:t></w:p></w:tc></w:tr></w:tbl>";
        assert_eq!(office_text(xml), "Restart A & B\nhost | vm-1 |");
    }

    #[test]
    fn a_pdf_is_read_by_page() {
        let pdf = fdai_pdf_extract::samples::build_ko_en_runbook_pdf();
        let document = read_document("a.pdf", "pdf", &pdf).expect("a document").expect("text");
        assert_eq!(document.unit, "page");
        assert_eq!(document.parts[0].0, 1);
        let record = document_record("runbook.pdf", &document, "", DOCUMENT_CHARS);
        assert_eq!(record.total, Some(i64::try_from(document.total_parts).expect("small")));
        assert!(record.lines.iter().any(|line| line.starts_with("[page 1] ")));
    }

    #[test]
    fn a_long_document_says_what_was_not_read() {
        let document = AttachedDocument {
            unit: String::from("page"),
            parts: (1..=12).map(|n| (n, format!("구역 {}의 한도 {}", n + 20, "word ".repeat(2_000)))).collect(),
            total_parts: 14,
            ..AttachedDocument::default()
        };
        let record = document_record("long.pdf", &document, "구역 31은 한도가 얼마야?", DOCUMENT_CHARS);
        assert!(record.lines[1].contains("Only 2 of 12 pages with text were read") && record.lines[1].contains(": 1, 11."));
        assert_eq!(record.listed, 2);
        assert!(record.lines[2].starts_with("2 of 14 pages hold no readable text"));
        assert!(record.lines.iter().map(|l| l.chars().count()).sum::<usize>() < DOCUMENT_CHARS + 1_000);
    }

    #[test]
    fn files_without_text_are_refused_with_a_reason() {
        assert!(read_document("a.csv", "csv", b"a,b").is_none());
        assert!(read_document("a.pdf", "pdf", b"GIF89a").expect("refused").is_err());
        assert!(read_document("a.doc", "doc", b"\xd0\xcf").expect("refused").unwrap_err().contains(".docx"));
        assert!(read_document("a.txt", "txt", b"  \n").expect("refused").unwrap_err().contains("No text"));
    }
}
