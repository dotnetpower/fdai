// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An answer as a Word document: headings that Word lists, real tables and real charts.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::answer::{Answer, Block, LineChart, Span};
use crate::brand::{INK, LINE, MUTED, RULE, SOFT};
use crate::model::Locale;
use crate::pptx::{esc, relationships, theme, REL, XML};
use crate::StudioError;

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"";
/// A4 in twentieths of a point with margins of 2 cm.
const PAGE: (u32, u32, u32) = (11_906, 16_838, 1_134);
const TEXT_WIDTH: u32 = PAGE.0 - 2 * PAGE.2;
/// 17 cm by 7.5 cm in English Metric Units.
const CHART: (u32, u32) = (6_120_000, 2_700_000);

fn run(text: &str, look: &str) -> String {
    // A line break is its own element in Word.
    let parts: Vec<String> = text.split('\n').map(|line| format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(line))).collect();
    format!("<w:r><w:rPr>{look}</w:rPr>{}</w:r>", parts.join("<w:br/>"))
}

fn runs(spans: &[Span]) -> String {
    spans.iter().map(|span| {
        let code = if span.code { format!("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{SOFT}\"/>") } else { String::new() };
        // The order of these elements is fixed in the format.
        let look = if span.code { code.replacen("<w:shd", if span.bold { "<w:b/><w:shd" } else { "<w:shd" }, 1) } else if span.bold { String::from("<w:b/>") } else { code };
        run(&span.text, &look)
    }).collect()
}

fn paragraph(style: &str, extra: &str, content: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{extra}</w:pPr>{content}</w:p>")
}

/// Columns as wide as their longest words need, within limits.
fn widths(head: &[String], rows: &[Vec<String>], total: f64) -> Vec<f64> {
    let need: Vec<f64> = (0..head.len()).map(|n| {
        rows.iter().map(|row| &row[n]).chain([&head[n]]).map(|cell| text_width(cell)).fold(0.0, f64::max).clamp(6.0, 46.0)
    }).collect();
    let sum: f64 = need.iter().sum();
    need.iter().map(|one| one / sum * total).collect()
}

/// The width in letters. A Korean letter takes the room of two Latin ones.
pub(crate) fn text_width(text: &str) -> f64 {
    text.chars().map(|c| if c as u32 > 0x1100 { 2.0 } else { 1.0 }).sum()
}

pub(crate) fn column_widths(head: &[String], rows: &[Vec<String>], total: f64) -> Vec<f64> {
    widths(head, rows, total)
}

fn table(head: &[String], rows: &[Vec<String>]) -> String {
    let columns: Vec<u32> = widths(head, rows, f64::from(TEXT_WIDTH)).into_iter().map(|w| w as u32).collect();
    let line = |texts: &[String], is_head: bool| {
        let cells: String = texts.iter().zip(&columns).map(|(text, width)| format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/><w:tcBorders><w:bottom w:val=\"single\" w:sz=\"{}\" w:space=\"0\" w:color=\"{}\"/></w:tcBorders></w:tcPr>{}</w:tc>",
            if is_head { 8 } else { 4 }, if is_head { RULE } else { LINE },
            paragraph("Cell", "", &run(text, if is_head { "<w:b/>" } else { "" }))
        )).collect();
        format!("<w:tr><w:trPr><w:cantSplit/>{}</w:trPr>{cells}</w:tr>", if is_head { "<w:tblHeader/>" } else { "" })
    };
    format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"{TEXT_WIDTH}\" w:type=\"dxa\"/><w:tblLayout w:type=\"fixed\"/><w:tblCellMar><w:left w:w=\"70\" w:type=\"dxa\"/><w:right w:w=\"70\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid>{}{}</w:tbl>{}",
        columns.iter().map(|w| format!("<w:gridCol w:w=\"{w}\"/>")).collect::<String>(), line(head, true), rows.iter().map(|row| line(row, false)).collect::<String>(),
        // Two tables in a row would become one.
        paragraph("Cell", "", "")
    )
}

fn chart(n: usize, chart: &LineChart) -> String {
    let (w, h) = CHART;
    let drawing = format!(
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:docPr id=\"{n}\" name=\"chart {n}\" descr=\"{}\"/><wp:cNvGraphicFramePr/>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"chart{n}\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>",
        esc(&chart.title)
    );
    paragraph("Heading2", "", &run(&chart.title, "")) + &paragraph("Small", "<w:keepNext/>", &run(&chart.note, "")) + &paragraph("Normal", "", &drawing)
}

fn body(a: &Answer) -> String {
    let mut out = paragraph("Title", "", &run(&a.title(), "")) + &paragraph("Small", "", &run(&a.origin(), ""));
    // The title is the first line of the question. What follows it stands below.
    let more = a.question.strip_prefix(a.title().as_str()).unwrap_or(&a.question).trim();
    if !more.is_empty() {
        out.push_str(&paragraph("Small", "", &run(more, "")));
    }
    for block in &a.blocks {
        out.push_str(&match block {
            Block::Heading(text) => paragraph("Heading1", "", &run(text, "")),
            Block::Text(spans) => paragraph("Normal", "", &runs(spans)),
            Block::Item { mark, depth, spans } => {
                let left = 360 * (depth + 1);
                paragraph("Normal", &format!("<w:tabs><w:tab w:val=\"left\" w:pos=\"{left}\"/></w:tabs><w:spacing w:after=\"40\"/><w:ind w:left=\"{left}\" w:hanging=\"360\"/>"),
                    &(format!("<w:r><w:t>{}</w:t><w:tab/></w:r>", esc(mark)) + &runs(spans)))
            }
            Block::Table { head, rows } => table(head, rows),
            Block::Code(text) => paragraph("Code", "", &run(text, "")),
        });
    }
    for (n, one) in a.charts.iter().enumerate() {
        out.push_str(&chart(n + 1, one));
    }
    if let Some(note) = a.screen_note() {
        out.push_str(&paragraph("Small", "", &run(&note, "")));
    }
    out
}

fn styles(l: Locale) -> String {
    let font = l.t("Segoe UI", "맑은 고딕");
    let style = |id: &str, name: &str, para: &str, size: u32, look: &str| format!(
        "<w:style w:type=\"paragraph\"{} w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{}<w:qFormat/><w:pPr>{para}</w:pPr><w:rPr>{look}<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
        if id == "Normal" { " w:default=\"1\"" } else { "" }, if id == "Normal" { "" } else { "<w:basedOn w:val=\"Normal\"/>" }
    );
    let bold = format!("<w:b/><w:color w:val=\"{INK}\"/>");
    let muted = format!("<w:color w:val=\"{MUTED}\"/>");
    format!(
        "{XML}<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:eastAsia=\"맑은 고딕\"/><w:color w:val=\"{INK}\"/><w:sz w:val=\"21\"/><w:lang w:val=\"en-US\" w:eastAsia=\"ko-KR\"/></w:rPr></w:rPrDefault></w:docDefaults>{}{}{}{}{}{}{}</w:styles>",
        style("Normal", "Normal", "<w:spacing w:after=\"120\" w:line=\"276\" w:lineRule=\"auto\"/>", 21, ""),
        style("Title", "Title", "<w:keepNext/><w:spacing w:after=\"80\"/>", 36, &bold),
        style("Heading1", "heading 1", "<w:keepNext/><w:spacing w:before=\"280\" w:after=\"100\"/><w:outlineLvl w:val=\"0\"/>", 27, &bold),
        style("Heading2", "heading 2", "<w:keepNext/><w:spacing w:before=\"240\" w:after=\"40\"/><w:outlineLvl w:val=\"1\"/>", 23, &bold),
        style("Small", "Small text", "", 18, &muted),
        style("Cell", "Table text", "<w:spacing w:before=\"40\" w:after=\"40\"/>", 19, ""),
        style("Code", "Code", &format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{SOFT}\"/><w:spacing w:after=\"160\" w:line=\"252\" w:lineRule=\"auto\"/>"), 18, "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/>"),
    )
}

/// Makes the document in memory.
///
/// # Errors
/// Returns the reason when a part cannot be written.
pub fn render(a: &Answer) -> Result<Vec<u8>, StudioError> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut add = |name: &str, body: &[u8]| -> Result<(), StudioError> {
        zip.start_file(name, options)?;
        zip.write_all(body)?;
        Ok(())
    };
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let mut types = String::new();
    let mut rels = String::new();
    for (n, one) in a.charts.iter().enumerate() {
        let n = n + 1;
        let part = one.part()?;
        add(&format!("word/charts/chart{n}.xml"), part.xml.as_bytes())?;
        add(&format!("word/charts/_rels/chart{n}.xml.rels"), relationships(&[("package", format!("../embeddings/data{n}.xlsx"))]).as_bytes())?;
        add(&format!("word/embeddings/data{n}.xlsx"), &part.workbook)?;
        types.push_str(&format!("<Override PartName=\"/word/charts/chart{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"));
        rels.push_str(&format!("<Relationship Id=\"chart{n}\" Type=\"{REL}/chart\" Target=\"charts/chart{n}.xml\"/>"));
    }
    add("word/document.xml", format!(
        "{XML}<w:document {NS}><w:body>{}<w:sectPr><w:footerReference w:type=\"default\" r:id=\"footer1\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"/><w:pgMar w:top=\"{m}\" w:right=\"{m}\" w:bottom=\"{m}\" w:left=\"{m}\" w:header=\"600\" w:footer=\"600\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        body(a), PAGE.0, PAGE.1, m = PAGE.2).as_bytes())?;
    add("word/styles.xml", styles(a.locale).as_bytes())?;
    add("word/theme/theme1.xml", theme(a.locale).as_bytes())?;
    add("word/footer1.xml", format!(
        "{XML}<w:ftr {NS}>{}</w:ftr>",
        paragraph("Small", &format!("<w:tabs><w:tab w:val=\"right\" w:pos=\"{TEXT_WIDTH}\"/></w:tabs>"),
            &(run(&a.origin(), "") + "<w:r><w:tab/></w:r><w:fldSimple w:instr=\" PAGE \"><w:r><w:t>1</w:t></w:r></w:fldSimple>"))).as_bytes())?;
    add("word/_rels/document.xml.rels", format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"styles1\" Type=\"{REL}/styles\" Target=\"styles.xml\"/><Relationship Id=\"theme1\" Type=\"{REL}/theme\" Target=\"theme/theme1.xml\"/><Relationship Id=\"footer1\" Type=\"{REL}/footer\" Target=\"footer1.xml\"/>{rels}</Relationships>").as_bytes())?;
    add("docProps/core.xml", format!(
        "{XML}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title><dc:creator>FDAI</dc:creator></cp:coreProperties>", esc(&a.title())).as_bytes())?;
    add("_rels/.rels", format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>").as_bytes())?;
    add("[Content_Types].xml", format!(
        "{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Default Extension=\"xlsx\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"/><Override PartName=\"/word/document.xml\" ContentType=\"{word}.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"{word}.styles+xml\"/>\
         <Override PartName=\"/word/footer1.xml\" ContentType=\"{word}.footer+xml\"/><Override PartName=\"/word/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>{types}</Types>").as_bytes())?;
    Ok(zip.finish()?.into_inner())
}

#[allow(clippy::unwrap_used)]
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn the_document_holds_the_answer_and_its_chart() {
        let bytes = render(&crate::answer::tests::sample()).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = |name: &str| {
            let mut out = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
            out
        };
        let document = text("word/document.xml");
        for words in ["vm-web-01의 CPU가 왜 높아?", "a|b", "91%", "--query &quot;[?a&lt;b]&quot;", "채팅에서만 볼 수 있는 그림: 연결 경로", "r:id=\"chart1\"", "<w:tblHeader/>"] {
            assert!(document.contains(words), "{words}");
        }
        assert!(text("word/charts/chart1.xml").contains("CPU") || text("word/charts/chart1.xml").contains("vm-web-01"));
        assert!(text("[Content_Types].xml").contains("/word/charts/chart1.xml"));
    }
}
