// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the three finished files back and compares them with the facts and with each other.
//!
//! This does not trust the writers: the numbers of the workbook are counted again from its cells, the PDF
//! is read as text, and the slides are read from their parts. A report that fails must not be handed out.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use fdai_pdf_extract::{extract_pdf_document, PdfExtractOptions};
use zip::ZipArchive;

use crate::figures::{is_open, Derived};
use crate::model::{ActionState, Audience, Coverage, Priority, ReportBundle};
use crate::pdf::thousands;
use crate::StudioError;

fn parts(bytes: &[u8]) -> Result<BTreeMap<String, String>, StudioError> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let name = f.name()?.to_string();
        if name.ends_with(".xml") {
            let mut s = String::new();
            f.read_to_string(&mut s)?;
            out.insert(name, s);
        }
    }
    Ok(out)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Text between each `<tag ...>` and `</tag>`.
fn texts<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        // `<a:t` also starts `<a:tab`.
        if !after.starts_with(['>', ' ', '/']) {
            rest = after;
            continue;
        }
        let Some(j) = after.find('>') else { break };
        if after[..j].ends_with('/') {
            out.push("");
            rest = &after[j + 1..];
            continue;
        }
        let Some(k) = after.find(&close) else { break };
        out.push(&after[j + 1..k]);
        rest = &after[k + close.len()..];
    }
    out
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let i = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[i..].split('"').next()
}

/// Cells of one sheet by reference, as shown.
fn cells(xml: &str, shared: &[String]) -> BTreeMap<(u32, String), String> {
    let mut out = BTreeMap::new();
    for part in xml.split("<c ").skip(1) {
        let Some(end) = part.find('>') else { continue };
        let tag = format!(" {}", &part[..end]);
        let Some(at) = attribute(&tag, "r") else { continue };
        let column: String = at.chars().take_while(char::is_ascii_alphabetic).collect();
        let Ok(row) = at[column.len()..].parse::<u32>() else { continue };
        let body = part.split("</c>").next().unwrap_or("");
        let Some(v) = texts(body, "v").first().copied() else { continue };
        let value = match attribute(&tag, "t") {
            Some("s") => v.parse::<usize>().ok().and_then(|i| shared.get(i)).cloned().unwrap_or_default(),
            _ => unescape(v),
        };
        out.insert((row, column), value);
    }
    out
}

/// IDs such as `F-001` in a text.
fn ids(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let bytes = text.as_bytes();
    for (i, _) in text.match_indices('-') {
        if i == 0 || !b"FAEQISUKT".contains(&bytes[i - 1]) || (i > 1 && (bytes[i - 2].is_ascii_alphanumeric() || bytes[i - 2] == b'-')) {
            continue;
        }
        let digits: String = text[i + 1..].chars().take_while(char::is_ascii_digit).collect();
        let next = bytes.get(i + 1 + digits.len());
        let width = match bytes[i - 1] {
            b'E' => 5,
            b'F' | b'A' => 3,
            _ => 2,
        };
        if digits.len() >= width && !next.is_some_and(|c| c.is_ascii_alphabetic() || *c == b'-') {
            out.insert(format!("{}-{digits}", char::from(bytes[i - 1])));
        }
    }
    out
}

/// All text without spaces, because each program breaks lines in its own way.
fn squeeze(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Everything a reader can see in a file, for this check and for the search for hidden names.
///
/// # Errors
/// Fails when the file cannot be read.
pub fn workbook_text(bytes: &[u8]) -> Result<String, StudioError> {
    let p = parts(bytes)?;
    Ok(p.values().map(|x| unescape(x)).collect::<Vec<_>>().join("\n"))
}

/// Text of all slides, notes and charts, one line for each piece.
///
/// # Errors
/// Fails when the file cannot be read.
pub fn slides_text(bytes: &[u8]) -> Result<String, StudioError> {
    let p = parts(bytes)?;
    let mut out = String::new();
    for (name, x) in &p {
        if name.starts_with("ppt/slides/") || name.starts_with("ppt/notesSlides/") || name.starts_with("ppt/charts/") || name.starts_with("docProps/") {
            for t in texts(x, "a:t").into_iter().chain(texts(x, "c:v")).chain(texts(x, "dc:title")) {
                out.push_str(&unescape(t));
                out.push('\n');
            }
        }
    }
    Ok(out)
}

/// Text of the PDF.
///
/// # Errors
/// Fails when the file cannot be read.
pub fn pdf_text(bytes: &[u8]) -> Result<String, StudioError> {
    let options = PdfExtractOptions { max_pages: 400 };
    let doc = extract_pdf_document(bytes, &options).map_err(|e| StudioError::Render(e.into()))?;
    // The template puts break marks into long names. A name must be found all the same.
    Ok(serde_json::to_string(&doc)?.replace('\u{200b}', "").replace("\\u200b", ""))
}

/// The text and the attributes of a part that a reader can see, without the words of the file format.
fn seen_in_part(xml: &str, out: &mut String) {
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        out.push_str(&unescape(&rest[..i]));
        out.push('\n');
        // The writer escapes `>` in attributes, so the next one ends the tag.
        let Some(j) = rest[i..].find('>') else { return };
        let tag = &rest[i..i + j];
        for name in ["name", "display", "tooltip", "location", "descr", "title", "prompt", "Target"] {
            if let Some(v) = attribute(tag, name) {
                out.push_str(&unescape(v));
                out.push('\n');
            }
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(&unescape(rest));
}

fn seen_in_pdf(v: &serde_json::Value, out: &mut String) {
    match v {
        serde_json::Value::String(s) => {
            out.push_str(&s.replace('\u{200b}', ""));
            out.push('\n');
        }
        serde_json::Value::Array(a) => a.iter().for_each(|v| seen_in_pdf(v, out)),
        // These hold the words of the PDF reader, not of the page.
        serde_json::Value::Object(o) => o
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "id" | "kind" | "route" | "source_route" | "cell_type" | "code" | "severity" | "message"))
            .for_each(|(_, v)| seen_in_pdf(v, out)),
        _ => {}
    }
}

/// What a reader can see in the three files, for the search for hidden names. A resource can be called
/// `core` or `center`, which are also words of the file formats, so those words are left out here.
///
/// # Errors
/// Fails when a file cannot be read.
pub fn seen_text(xlsx: &[u8], pdf: &[u8], pptx: &[u8]) -> Result<String, StudioError> {
    let mut out = String::new();
    for (name, xml) in parts(xlsx)? {
        // Types, fonts and colours. No fact is written there.
        if name != "[Content_Types].xml" && name != "xl/styles.xml" && !name.starts_with("xl/theme/") {
            seen_in_part(&xml, &mut out);
        }
    }
    seen_in_pdf(&serde_json::from_str(&pdf_text(pdf)?)?, &mut out);
    out.push_str(&slides_text(pptx)?);
    Ok(out)
}

fn check_workbook(b: &ReportBundle, d: &Derived, bytes: &[u8], bad: &mut Vec<String>) -> Result<(), StudioError> {
    let l = b.meta.locale;
    let p = parts(bytes)?;
    let shared: Vec<String> = p.get("xl/sharedStrings.xml").map_or(Vec::new(), |x| {
        texts(x, "si").into_iter().map(|si| texts(si, "t").into_iter().map(unescape).collect()).collect()
    });
    let workbook = p.get("xl/workbook.xml").cloned().unwrap_or_default();
    let sheets: Vec<String> = workbook.split("<sheet ").skip(1).filter_map(|x| attribute(&format!(" {x}"), "name").map(unescape)).collect();
    // The writer numbers the parts in the order of the sheets.
    let sheet = |name: &str| sheets.iter().position(|s| s == name).and_then(|i| p.get(&format!("xl/worksheets/sheet{}.xml", i + 1))).map(|x| cells(x, &shared));
    let column = |s: &BTreeMap<(u32, String), String>, c: &str| -> Vec<String> {
        s.iter().filter(|((r, x), _)| *r > 4 && x == c).map(|(_, v)| v.clone()).collect()
    };
    let mut expect = |what: &str, got: u64, key: &str| {
        if got != d.get(key) {
            bad.push(format!("Excel, {what}: the cells give {got}, the facts give {}", d.get(key)));
        }
    };
    let findings = sheet(l.t("Findings", "확인 사항")).unwrap_or_default();
    let (state, priority, change) = (column(&findings, "D"), column(&findings, "B"), column(&findings, "E"));
    let open = l.t("Open", "남음");
    expect("open", state.iter().filter(|s| *s == open).count() as u64, "open");
    expect("P1", state.iter().zip(&priority).filter(|(s, p)| *s == open && *p == Priority::P1.code()).count() as u64, "open_p1");
    for (key, c) in [("added", crate::figures::Change::Added), ("resolved", crate::figures::Change::Resolved), ("corrected", crate::figures::Change::Corrected)] {
        expect(key, change.iter().filter(|x| *x == c.label(l)).count() as u64, key);
    }
    let actions = sheet(l.t("Actions", "조치")).unwrap_or_default();
    let state = column(&actions, "B");
    expect("actions", state.len() as u64, "actions");
    expect("verified", state.iter().filter(|s| *s == ActionState::Verified.label(l)).count() as u64, "verified");
    expect("contradicted", state.iter().filter(|s| *s == ActionState::Contradicted.label(l)).count() as u64, "contradicted");
    // Days left and the verdict on them come from the due date and the report date in the cells.
    let summary = sheet(l.t("Summary", "요약")).unwrap_or_default();
    let today = summary.get(&(2, "L".into())).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let late = column(&actions, "F").iter().zip(&state)
        .filter(|(due, s)| due.parse::<f64>().is_ok_and(|x| x < today) && *s != ActionState::Verified.label(l)).count();
    expect("overdue", late as u64, "overdue");
    let sources = sheet(l.t("What was read", "자료 범위")).unwrap_or_default();
    expect("sources", column(&sources, "B").iter().filter(|s| *s != Coverage::Complete.label(l)).count() as u64, "sources_gap");
    if b.meta.audience != Audience::Executive {
        let rows = sheet(l.t("Activity", "활동 기록")).unwrap_or_default();
        expect("activities", column(&rows, "I").iter().filter_map(|v| v.parse::<u64>().ok()).sum(), "activities");
    }
    for (c, key) in [("B", "open"), ("D", "open_p1"), ("F", "overdue"), ("H", "contradicted"), ("J", "verified"), ("L", "sources_gap")] {
        let shown = summary.get(&(6, c.into())).cloned().unwrap_or_default();
        if shown != d.get(key).to_string() {
            bad.push(format!("Excel summary, {key}: shows {shown}, the facts give {}", d.get(key)));
        }
    }
    Ok(())
}

/// Compares the three files.
///
/// # Errors
/// Returns every difference found, or why a file could not be read.
pub fn check(b: &ReportBundle, d: &Derived, xlsx: &[u8], pdf: &[u8], pptx: &[u8]) -> Result<(), StudioError> {
    let mut bad = Vec::new();
    check_workbook(b, d, xlsx, &mut bad)?;

    let known: BTreeSet<&str> = b.findings.iter().map(|x| x.id.as_str())
        .chain(b.actions.iter().map(|x| x.id.as_str())).chain(b.activities.iter().map(|x| x.id.as_str()))
        .chain(b.sources.iter().map(|x| x.id.as_str())).chain(b.incidents.iter().map(|x| x.id.as_str()))
        .chain(b.subscriptions.iter().map(|x| x.id.as_str())).chain(b.principals.iter().map(|x| x.id.as_str()))
        .chain(b.ai_keys.iter().map(|x| x.id.as_str())).chain(b.tenants.iter().map(|x| x.id.as_str())).collect();
    // Names from Azure can look like an ID of the report.
    let named = ids(&serde_json::to_string(b)?);
    let known: BTreeSet<&str> = known.into_iter().chain(named.iter().map(String::as_str)).collect();
    let (book, paper, slides) = (workbook_text(xlsx)?, pdf_text(pdf)?, slides_text(pptx)?);
    let open: Vec<&str> = b.findings.iter().filter(|f| is_open(f)).map(|f| f.id.as_str()).collect();
    let pending: Vec<&str> = b.actions.iter().filter(|a| a.state != ActionState::Verified).map(|a| a.id.as_str()).collect();
    for (file, text) in [("Excel", &book), ("PDF", &paper), ("PowerPoint", &slides)] {
        let mut found = ids(text);
        // The PDF reader can glue a digit of the next column to an ID: `A-009` and `4` become `A-0094`.
        let glued: Vec<String> = found.iter().filter(|id| file == "PDF" && !known.contains(id.as_str())).cloned().collect();
        for id in glued {
            if let Some(real) = (1..=3).map(|n| &id[..id.len().saturating_sub(n)]).find(|x| known.contains(x)) {
                found.insert(real.to_string());
                found.remove(&id);
            }
        }
        for id in found.iter().filter(|id| !known.contains(id.as_str())) {
            bad.push(format!("{file} names {id}, which is not in the facts"));
        }
        for id in open.iter().chain(&pending).filter(|id| !found.contains(**id)) {
            bad.push(format!("{file} does not name {id}"));
        }
    }

    let (paper, slides) = (squeeze(&paper), squeeze(&slides));
    let book = squeeze(&book);
    for g in &b.gaps {
        for (file, text) in [("Excel", &book), ("PDF", &paper), ("PowerPoint", &slides)] {
            if !text.contains(&squeeze(&g.name)) {
                bad.push(format!("{file} does not say that \"{}\" is empty", g.name));
            }
        }
    }
    for f in &d.figures {
        if !paper.contains(&squeeze(&format!("{}{}", f.label, thousands(f.value)))) && !paper_row(&paper, f.label, f.value) {
            bad.push(format!("PDF does not show \"{}\" as {}", f.label, f.value));
        }
    }
    let mut on_slides = vec!["open", "open_p1", "overdue", "sources_gap"];
    if b.previous.is_some() && !b.history.is_empty() {
        on_slides.extend(["added", "resolved", "corrected"]);
    }
    for f in on_slides.iter().filter_map(|k| d.figure(k)) {
        if !slides.contains(&squeeze(&format!("{}{}", f.label, thousands(f.value)))) {
            bad.push(format!("PowerPoint does not show \"{}\" as {}", f.label, f.value));
        }
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(StudioError::Mismatch(bad))
    }
}

/// The reader may put cells of a table row into separate fields; then the value follows the label closely.
fn paper_row(paper: &str, label: &str, value: u64) -> bool {
    let (label, value) = (squeeze(label), thousands(value));
    paper.match_indices(&label).any(|(i, _)| {
        let after: String = paper[i + label.len()..].chars().take(40).collect();
        let number: String = after.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == ',').collect();
        number.trim_end_matches(',') == value
    })
}
