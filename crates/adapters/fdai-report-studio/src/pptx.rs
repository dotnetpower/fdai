// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The PowerPoint file: real tables, real charts and real shapes, so that people can change them.
//!
//! The parts are written directly as Office Open XML. Charts carry their own small workbook, which is what
//! PowerPoint opens for "Edit data". Each slide has speaker notes with the IDs of its records.

use std::io::{Cursor, Write};

use rust_xlsxwriter::Workbook;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::brand::{
    ACCENT, ALARM, CLOSED, DETECTION, DONE, INK, LINE, LOCKUP, LOCKUP_RATIO, MUTED, PANEL_TALL, POSSIBLE, RULE, SOFT, WHITE,
};
use crate::figures::{
    change_of, is_open, is_overdue, ordered, ordered_actions, statements, timing, timing_text, urgent_actions, Change, Derived,
};
use crate::layout::place;
use crate::model::{
    Action, ActionState, Audience, Coverage, Locale, Priority, Reach, ReportBundle, StatementKind, StepKind,
};
use crate::pdf::{basis, card_note, due_date, left, thousands};
use crate::xlsx::marks;
use crate::StudioError;

mod answer_slides;
pub use answer_slides::render_answer;

/// English Metric Units in one point.
const PT: f64 = 12_700.0;
/// 13.333 x 7.5 inches in points.
const W: f64 = 960.0;
const H: f64 = 540.0;
const MARGIN: f64 = 44.0;
const BODY: f64 = W - 2.0 * MARGIN;

pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(' '),
            // XML 1.0 has no other control characters.
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

fn emu(v: f64) -> i64 {
    (v * PT).round() as i64
}

/// A piece of text with one look.
#[derive(Clone)]
struct Run {
    text: String,
    size: f64,
    color: &'static str,
    bold: bool,
    /// A lighter face for large numbers.
    light: bool,
}

fn run(text: impl Into<String>, size: f64) -> Run {
    Run { text: text.into(), size, color: INK, bold: false, light: false }
}

impl Run {
    fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    fn light(mut self) -> Self {
        self.light = true;
        self
    }

    fn color(mut self, c: &'static str) -> Self {
        self.color = c;
        self
    }

    fn xml(&self, lang: &str) -> String {
        format!(
            "<a:r><a:rPr lang=\"{lang}\" sz=\"{}\" b=\"{}\" dirty=\"0\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>{}</a:rPr><a:t>{}</a:t></a:r>",
            (self.size * 100.0) as i64, u8::from(self.bold), self.color,
            if self.light { "<a:latin typeface=\"Segoe UI Semilight\"/>" } else { "" }, esc(&self.text)
        )
    }
}

type Para = Vec<Run>;

fn paras(ps: &[Para], align: &str, after: f64, lang: &str) -> String {
    if ps.is_empty() {
        return "<a:p><a:endParaRPr/></a:p>".into();
    }
    // Latin words stay whole. Without this, PowerPoint for Korean cuts them at the edge.
    ps.iter()
        .map(|p| {
            format!(
                "<a:p><a:pPr algn=\"{align}\" eaLnBrk=\"1\" latinLnBrk=\"0\"><a:spcAft><a:spcPts val=\"{}\"/></a:spcAft></a:pPr>{}</a:p>",
                (after * 100.0) as i64,
                p.iter().map(|r| r.xml(lang)).collect::<String>()
            )
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn area(x: f64, y: f64, w: f64, h: f64) -> Area {
    Area { x, y, w, h }
}

impl Area {
    fn xfrm(self, tag: &str) -> String {
        format!(
            "<{tag}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}>",
            emu(self.x), emu(self.y), emu(self.w), emu(self.h)
        )
    }
}

#[derive(Clone, Copy)]
struct Look {
    fill: Option<&'static str>,
    line: Option<(&'static str, f64, bool)>,
    round: bool,
    anchor: &'static str,
    align: &'static str,
    inset: f64,
    after: f64,
}

const PLAIN: Look = Look { fill: None, line: None, round: false, anchor: "t", align: "l", inset: 0.0, after: 0.0 };

pub(crate) struct Chart {
    pub(crate) xml: String,
    pub(crate) workbook: Vec<u8>,
}

struct Slide {
    lang: &'static str,
    title: String,
    shapes: String,
    next: u32,
    chart: Option<Chart>,
    notes: Vec<String>,
}

struct TableCell {
    paras: Vec<Para>,
    fill: Option<&'static str>,
}

fn cell(r: Run) -> TableCell {
    TableCell { paras: vec![vec![r]], fill: None }
}

fn two(a: Run, b: Run) -> TableCell {
    TableCell { paras: vec![vec![a], vec![b]], fill: None }
}

impl Slide {
    fn new(l: Locale, title: impl Into<String>) -> Self {
        Self { lang: l.t("en-US", "ko-KR"), title: title.into(), shapes: String::new(), next: 10, chart: None, notes: Vec::new() }
    }

    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn text(&mut self, name: &str, a: Area, look: Look, ps: &[Para]) -> u32 {
        let id = self.id();
        let fill = look.fill.map_or("<a:noFill/>".into(), |c| format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>"));
        let line = look.line.map_or("<a:ln><a:noFill/></a:ln>".into(), |(c, w, dash)| {
            format!("<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>{}</a:ln>", emu(w), if dash { "<a:prstDash val=\"dash\"/>" } else { "" })
        });
        let geometry = if look.round {
            "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 6000\"/></a:avLst></a:prstGeom>"
        } else {
            "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>"
        };
        let i = emu(look.inset);
        self.shapes.push_str(&format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{geometry}{fill}{line}</p:spPr>\
             <p:txBody><a:bodyPr wrap=\"square\" lIns=\"{i}\" tIns=\"{i}\" rIns=\"{i}\" bIns=\"{i}\" anchor=\"{}\"><a:normAutofit/></a:bodyPr><a:lstStyle/>{}</p:txBody></p:sp>",
            esc(name), a.xfrm("a:xfrm"), look.anchor, paras(ps, look.align, look.after, self.lang)
        ));
        id
    }

    /// A line that stays attached when someone moves one of the two boxes.
    fn connect(&mut self, from: (u32, Area), to: (u32, Area), color: &str, dashed: bool) {
        let id = self.id();
        let (x1, y1) = (from.1.x + from.1.w, from.1.y + from.1.h / 2.0);
        let (x2, y2) = (to.1.x, to.1.y + to.1.h / 2.0);
        let flip = if y2 < y1 { " flipV=\"1\"" } else { "" };
        let straight = (y2 - y1).abs() < 0.5;
        self.shapes.push_str(&format!(
            "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"{id}\" name=\"line {id}\"/><p:cNvCxnSpPr><a:stCxn id=\"{}\" idx=\"3\"/><a:endCxn id=\"{}\" idx=\"1\"/></p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr>\
             <p:spPr><a:xfrm{flip}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>\
             <a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill>{}<a:tailEnd type=\"triangle\"/></a:ln></p:spPr></p:cxnSp>",
            from.0, to.0, emu(x1), emu(y1.min(y2)), emu(x2 - x1), if straight { 0 } else { emu((y2 - y1).abs()) },
            if straight { "straightConnector1" } else { "bentConnector3" }, emu(1.25), if dashed { "<a:prstDash val=\"dash\"/>" } else { "" }
        ));
    }

    fn bar(&mut self, a: Area, color: &'static str) {
        self.text("mark", a, Look { fill: Some(color), ..PLAIN }, &[]);
    }

    #[allow(clippy::too_many_arguments)]
    fn table(&mut self, name: &str, x: f64, y: f64, widths: &[f64], head: &[&str], rows: &[Vec<TableCell>], row_height: f64) {
        let id = self.id();
        let edge = |side: &str, c: &str, w: f64| format!("<a:{side} w=\"{}\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:{side}>", emu(w));
        let none = |side: &str| format!("<a:{side} w=\"0\"><a:noFill/></a:{side}>");
        let tc = |body: String, fill: Option<&str>, bottom: String| {
            format!(
                "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{body}</a:txBody><a:tcPr marL=\"{m}\" marR=\"{m}\" marT=\"{t}\" marB=\"{t}\" anchor=\"ctr\">{}{}{}{bottom}{}</a:tcPr></a:tc>",
                none("lnL"), none("lnR"), none("lnT"),
                fill.map_or("<a:noFill/>".into(), |c| format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>")),
                m = emu(5.0), t = emu(3.0)
            )
        };
        let mut xml = String::new();
        xml.push_str(&format!("<a:tr h=\"{}\">", emu(24.0)));
        for h in head {
            xml.push_str(&tc(paras(&[vec![run(*h, 11.0).bold().color(MUTED)]], "l", 0.0, self.lang), None, edge("lnB", RULE, 0.75)));
        }
        xml.push_str("</a:tr>");
        for r in rows {
            xml.push_str(&format!("<a:tr h=\"{}\">", emu(row_height)));
            for c in r {
                xml.push_str(&tc(paras(&c.paras, "l", 0.0, self.lang), c.fill, edge("lnB", LINE, 0.5)));
            }
            xml.push_str("</a:tr>");
        }
        let a = area(x, y, widths.iter().sum(), 24.0 + row_height * rows.len() as f64);
        self.shapes.push_str(&format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}\
             <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\"/><a:tblGrid>{}</a:tblGrid>{xml}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
            esc(name), a.xfrm("p:xfrm"), widths.iter().map(|w| format!("<a:gridCol w=\"{}\"/>", emu(*w))).collect::<String>()
        ));
    }

    fn place_chart(&mut self, name: &str, alt: &str, a: Area, chart: Chart) {
        let id = self.id();
        self.shapes.push_str(&format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"{}\" descr=\"{}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{}\
             <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"rId3\"/></a:graphicData></a:graphic></p:graphicFrame>",
            esc(name), esc(alt), a.xfrm("p:xfrm")
        ));
        self.chart = Some(chart);
    }

    /// One line under a table that does not hold every row. The workbook holds them all.
    fn more<'a>(&mut self, rest: impl Iterator<Item = &'a str>) {
        let ids: Vec<&str> = rest.collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        let mut list = ids.into_iter().take(10).collect::<Vec<_>>().join(", ");
        if n > 10 {
            list.push_str(", ...");
        }
        let text = if self.lang == "ko-KR" { format!("그 밖에 {n}건: {list}") } else { format!("{n} more: {list}") };
        self.text("more", area(MARGIN, 492.0, BODY, 14.0), PLAIN, &[vec![run(text, 10.5).color(MUTED)]]);
    }

    fn note(&mut self, s: impl Into<String>) {
        self.notes.push(s.into());
    }
}

/// Stacked columns with the numbers in an embedded workbook.
fn trend_chart(b: &ReportBundle) -> Result<Chart, StudioError> {
    let l = b.meta.locale;
    let n = b.history.len();
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Data")?;
    ws.write_string(0, 0, l.t("Period", "기간"))?;
    for (r, h) in b.history.iter().enumerate() {
        ws.write_string(r as u32 + 1, 0, &h.label)?;
    }
    let categories: String = b.history.iter().enumerate().map(|(i, h)| format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(&h.label))).collect();
    let mut series = String::new();
    for (i, p) in Priority::ALL.iter().enumerate() {
        ws.write_string(0, i as u16 + 1, p.code())?;
        let mut points = String::new();
        for (r, h) in b.history.iter().enumerate() {
            let v = h.values()[i];
            ws.write_number(r as u32 + 1, i as u16 + 1, f64::from(v))?;
            points.push_str(&format!("<c:pt idx=\"{r}\"><c:v>{v}</c:v></c:pt>"));
        }
        let col = char::from(b'B' + i as u8);
        let ink = if *p <= Priority::P2 { WHITE } else { INK };
        series.push_str(&format!(
            "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx><c:strRef><c:f>Data!${col}$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>\
             <c:spPr><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill></a:ln></c:spPr><c:invertIfNegative val=\"0\"/>\
             <c:dLbls><c:numFmt formatCode=\"0;;\" sourceLinked=\"0\"/><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1100\"><a:solidFill><a:srgbClr val=\"{ink}\"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>\
             <c:showLegendKey val=\"0\"/><c:showVal val=\"1\"/><c:showCatName val=\"0\"/><c:showSerName val=\"0\"/><c:showPercent val=\"0\"/><c:showBubbleSize val=\"0\"/></c:dLbls>\
             <c:cat><c:strRef><c:f>Data!$A$2:$A${last}</c:f><c:strCache><c:ptCount val=\"{n}\"/>{categories}</c:strCache></c:strRef></c:cat>\
             <c:val><c:numRef><c:f>Data!${col}$2:${col}${last}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"{n}\"/>{points}</c:numCache></c:numRef></c:val></c:ser>",
            p.code(), p.color(), last = n + 1
        ));
    }
    let text = |size: u32| format!("<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{size}\"><a:solidFill><a:srgbClr val=\"{MUTED}\"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>");
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><c:roundedCorners val=\"0\"/>\
         <c:chart><c:autoTitleDeleted val=\"1\"/><c:plotArea><c:layout/><c:barChart><c:barDir val=\"col\"/><c:grouping val=\"stacked\"/><c:varyColors val=\"0\"/>{series}<c:gapWidth val=\"55\"/><c:overlap val=\"100\"/><c:axId val=\"111\"/><c:axId val=\"112\"/></c:barChart>\
         <c:catAx><c:axId val=\"111\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"9AA5B1\"/></a:solidFill></a:ln></c:spPr>{}<c:crossAx val=\"112\"/><c:crosses val=\"autoZero\"/><c:auto val=\"0\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx>\
         <c:valAx><c:axId val=\"112\"/><c:scaling><c:orientation val=\"minMax\"/><c:min val=\"0\"/></c:scaling><c:delete val=\"1\"/><c:axPos val=\"l\"/><c:numFmt formatCode=\"0\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"111\"/><c:crosses val=\"autoZero\"/></c:valAx></c:plotArea>\
         <c:legend><c:legendPos val=\"t\"/><c:overlay val=\"0\"/>{}</c:legend><c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData></c:chartSpace>",
        text(1100), text(1100)
    );
    Ok(Chart { xml, workbook: wb.save_to_buffer()? })
}

fn refs(v: &[String]) -> Run {
    run(v.join(", "), 10.0).color(ACCENT)
}

fn priority_cell(p: Priority) -> TableCell {
    // A dot instead of a filled cell keeps the table quiet; the code beside it says the same without colour.
    TableCell { paras: vec![vec![run("●  ", 11.0).color(p.color()), run(p.code(), 12.0).bold()]], fill: None }
}

/// The slides in the order in which a meeting needs them. A slide without content is left out.
#[allow(clippy::too_many_lines)]
fn slides(b: &ReportBundle, d: &Derived) -> Result<Vec<Slide>, StudioError> {
    let l = b.meta.locale;
    let ko = l == Locale::Ko;
    let m = &b.meta;
    let detail = m.audience != Audience::Executive;
    let order = ordered(b);
    let mut out = Vec::new();

    // Cover.
    let mut s = Slide::new(l, m.title.clone());
    s.note(l.t("Every number and ID is the same as in the Excel and PDF files of this report.", "모든 숫자와 ID는 같은 보고서의 엑셀, PDF 파일과 같습니다."));
    out.push(s);

    // Conclusion.
    let (open, p1) = (d.get("open"), d.get("open_p1"));
    let mut s = Slide::new(l, match (ko, p1) {
        (true, 0) => format!("남은 위험은 {open}건이며, 우선 조치가 필요한 항목은 없습니다"),
        (true, _) => format!("남은 위험 {open}건 가운데 {p1}건은 우선 조치를 권장합니다"),
        (false, 0) => format!("{open} risks are open, and none needs action today"),
        (false, _) => format!("{p1} of {open} open risks are recommended first"),
    });
    let gap = 16.0;
    let cw = (BODY - 3.0 * gap) / 4.0;
    for (i, key) in ["open", "open_p1", "overdue", "sources_gap"].iter().enumerate() {
        let Some(f) = d.figure(key) else { continue };
        let x = MARGIN + i as f64 * (cw + gap);
        s.bar(area(x, 106.0, cw, 1.5), if i == 0 { ACCENT } else { INK });
        s.text(f.label, area(x, 116.0, cw, 92.0), PLAIN, &[
            vec![run(f.label, 13.0).color(MUTED)],
            vec![run(thousands(f.value), 38.0).light()],
            vec![run(card_note(b, d, key), 11.0).color(MUTED)],
        ]);
    }
    let lines = &d.headlines;
    let step = 268.0 / lines.len().max(1) as f64;
    for (i, h) in lines.iter().enumerate() {
        let y = 228.0 + i as f64 * step;
        s.text("title", area(MARGIN, y, 120.0, step - 6.0), PLAIN, &[vec![run(&h.title, 14.0).bold()]]);
        let shown: Vec<String> = h.refs.iter().take(8).cloned().collect();
        s.text("line", area(MARGIN + 128.0, y, BODY - 128.0, step - 6.0), PLAIN, &[vec![run(&h.text, 14.0)], vec![refs(&shown)]]);
    }
    s.note(l.t("Start with the first line, then discuss the owner and the schedule.", "첫 줄부터 설명한 뒤 담당과 일정을 함께 논의합니다."));
    out.push(s);

    // Change.
    if b.previous.is_some() && !b.history.is_empty() {
        let mut s = Slide::new(l, match (ko, d.trend(b).unwrap_or(0)) {
            (true, 0) => "남은 위험의 수는 지난 보고서와 같습니다".into(),
            (true, t) if t > 0 => format!("남은 위험이 지난 보고서보다 {t}건 늘었습니다"),
            (true, t) => format!("남은 위험이 지난 보고서보다 {}건 줄었습니다", -t),
            (false, 0) => "As many open risks as in the last report".into(),
            (false, t) if t > 0 => format!("{t} more open risks than in the last report"),
            (false, t) => format!("{} fewer open risks than in the last report", -t),
        });
        s.place_chart(l.t("Open risks by period", "기간별 남은 위험"), l.t("Stacked columns: open risks by period and priority", "기간별 남은 위험을 우선순위로 쌓은 그래프"),
            area(MARGIN, 106.0, 480.0, 386.0), trend_chart(b)?);
        let x = MARGIN + 512.0;
        let mut y = 112.0;
        for (key, list) in [("added", &d.changes.added), ("resolved", &d.changes.resolved), ("corrected", &d.changes.corrected)] {
            let Some(f) = d.figure(key) else { continue };
            s.text(f.label, area(x, y, 96.0, 54.0), PLAIN, &[vec![run(f.label, 13.0).color(MUTED)], vec![run(thousands(f.value), 28.0).light()]]);
            let names: Vec<Para> = list.iter().take(4).filter_map(|id| b.finding(id))
                .map(|f| vec![run(format!("{}  ", f.id), 10.0).color(ACCENT), run(&f.title, 11.5)])
                .chain((list.len() > 4).then(|| vec![run(if ko { format!("그 밖에 {}건", list.len() - 4) } else { format!("and {} more", list.len() - 4) }, 11.0).color(MUTED)]))
                .collect();
            s.text("items", area(x + 100.0, y + 3.0, BODY - 612.0, 120.0), Look { after: 3.0, ..PLAIN }, &names);
            y += 128.0;
        }
        s.note(l.t("The chart holds its own data: right-click it and choose Edit data.", "그래프는 고칠 수 있습니다. 마우스 오른쪽 단추로 데이터 편집을 고르세요."));
        out.push(s);
    }

    // Risks: at most seven rows on one slide.
    let open_findings: Vec<_> = order.iter().filter(|f| is_open(f)).collect();
    if !open_findings.is_empty() {
        let shown = open_findings.len().min(7);
        let mut s = Slide::new(l, if ko { format!("남은 위험 {open}건, 우선순위 순") } else { format!("The {open} open risks, in order of priority") });
        let rows: Vec<_> = open_findings.iter().take(shown).map(|f| vec![
            cell(run(&f.id, 11.0).color(ACCENT)), priority_cell(f.priority), two(run(&f.title, 13.0).bold(), run(&f.plain, 10.5).color(MUTED)),
            cell(run(f.verdict.label(l), 12.0)), cell(run(change_of(b, f).label(l), 12.0)),
        ]).collect();
        s.table(l.t("Open risks", "남은 위험"), MARGIN, 104.0, &[54.0, 58.0, BODY - 292.0, 90.0, 90.0],
            &["ID", l.t("Priority", "순위"), l.t("Risk", "위험"), l.t("Verdict", "판정"), l.t("Change", "지난번 대비")], &rows, 49.0);
        // The notes name all of them.
        s.more(open_findings.iter().skip(shown).map(|f| f.id.as_str()));
        for f in &open_findings {
            let e: Vec<String> = f.statements.iter().flat_map(|s| s.evidence.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            s.note(format!("{}: {}", f.id, e.join(", ")));
        }
        out.push(s);
    }

    // Incident: time, reach.
    if detail {
        for i in &b.incidents {
            let title = timing(i).map_or_else(|| i.title.clone(), |t| {
                let x = crate::figures::duration(l, t.to_detection);
                if ko { format!("{}: {x} 만에 탐지", i.title) } else { format!("{}: detected after {x}", i.title) }
            });
            let mut s = Slide::new(l, title);
            if let Some(t) = timing(i) {
                s.text("timing", area(MARGIN, 92.0, BODY, 18.0), PLAIN, &[vec![run(timing_text(l, t), 13.0).color(MUTED)]]);
            }
            let n = i.steps.len().max(1) as f64;
            let h = (376.0 / n).min(46.0);
            s.bar(area(MARGIN + 100.0, 126.0 + h / 2.0, 1.5, h * (n - 1.0)), LINE);
            for (k, st) in i.steps.iter().enumerate() {
                let y = 126.0 + k as f64 * h;
                let color = match st.kind { StepKind::Attack => INK, StepKind::Detection => DETECTION, StepKind::Response => DONE };
                let at = m.local(st.at);
                let mid = Look { anchor: "ctr", ..PLAIN };
                s.text("time", area(MARGIN, y, 90.0, h), mid, &[vec![run(format!("{} {}", at.short_date(), at.time()), 12.0).color(MUTED)]]);
                s.bar(area(MARGIN + 96.0, y + h / 2.0 - 4.75, 9.5, 9.5), color);
                s.text("event", area(MARGIN + 120.0, y, 560.0, h), mid, &[vec![run(&st.title, 14.0).bold(), run(format!("   {}", st.detail), 12.0).color(MUTED)]]);
                s.text("kind", area(MARGIN + 690.0, y, 72.0, h), mid, &[vec![run(st.kind.label(l), 12.0).bold().color(color)]]);
                s.text("record", area(MARGIN + 766.0, y, BODY - 766.0, h), mid, &[vec![refs(&st.evidence)]]);
            }
            s.note(i.steps.iter().map(|x| format!("{}: {}", x.title, x.evidence.join(", "))).collect::<Vec<_>>().join("; "));
            out.push(s);

            let count = |r: Reach| i.nodes.iter().filter(|n| n.reach == r).count();
            let unknown = count(Reach::Unknown);
            let mut s = Slide::new(l, if unknown > 0 {
                l.t("Scope of impact and limits of the records", "영향 범위와 확인이 제한된 부분").to_string()
            } else { l.t("Scope of impact", "영향 범위").to_string() });
            let (x0, y0, w, h) = (MARGIN, 108.0, BODY, 330.0);
            let mut boxes = Vec::new();
            for p in place(i) {
                let Some(n) = i.nodes.iter().find(|n| n.id == p.id) else { continue };
                let a = area(x0 + p.x * w, y0 + p.y * h, p.w * w, p.h * h);
                let id = s.text(&n.label, a, reach_look(n.reach), &[
                    vec![run(&n.label, 13.0).bold().color(if n.reach == Reach::Used { WHITE } else { INK })],
                    vec![run(&n.detail, 11.0).color(if n.reach == Reach::Used { LINE } else { MUTED })],
                ]);
                boxes.push((n.id.clone(), n.reach, id, a));
            }
            for e in &i.edges {
                let find = |id: &str| boxes.iter().find(|x| x.0 == id);
                if let (Some(a), Some(z)) = (find(&e.from), find(&e.to)) {
                    let used = z.1 == Reach::Used;
                    s.connect((a.2, a.3), (z.2, z.3), if used { INK } else { POSSIBLE }, !used);
                }
            }
            for (k, r) in Reach::ALL.iter().enumerate() {
                let x = MARGIN + k as f64 * (BODY / 4.0);
                s.text("key", area(x, 464.0, 22.0, 12.0), reach_look(*r), &[]);
                s.text("meaning", area(x + 28.0, 462.0, BODY / 4.0 - 32.0, 18.0), PLAIN, &[vec![run(r.label(l), 11.0).color(MUTED)]]);
            }
            for q in &i.questions {
                s.note(format!("{} {} {} {} ({})", q.question, q.fact, q.judgement, q.limit, q.evidence.join(", ")));
            }
            out.push(s);
        }
    }

    // Causes.
    let causes: Vec<_> = order.iter().filter(|f| is_open(f)).filter_map(|f| {
        let v: Vec<_> = statements(f, StatementKind::WhyAllowed).collect();
        (!v.is_empty()).then_some((f, v))
    }).collect();
    if !causes.is_empty() {
        let mut s = Slide::new(l, l.t("Background: related rights and settings", "허용된 배경: 관련 권한과 설정"));
        let rows: Vec<_> = causes.iter().take(5).map(|(f, v)| {
            let e: std::collections::BTreeSet<String> = v.iter().flat_map(|s| s.evidence.clone()).collect();
            vec![cell(run(&f.id, 11.0).color(ACCENT)), cell(run(&f.title, 13.0).bold()),
                TableCell { paras: v.iter().take(2).map(|s| vec![run(&s.text, 11.0)])
                    .chain((v.len() > 2).then(|| vec![run(if ko { format!("그 밖에 {}건", v.len() - 2) } else { format!("{} more", v.len() - 2) }, 10.5).color(MUTED)])).collect(), fill: None },
                cell(refs(&e.into_iter().collect::<Vec<_>>()))]
        }).collect();
        s.table(l.t("Causes", "허용된 배경"), MARGIN, 104.0, &[54.0, 270.0, BODY - 394.0, 70.0],
            &["ID", l.t("What happened", "확인 사항"), l.t("Background", "허용된 배경"), l.t("Record", "근거")], &rows, (370.0 / rows.len() as f64).min(72.0));
        s.more(causes.iter().skip(rows.len()).map(|(f, _)| f.id.as_str()));
        s.note(l.t("Adjusting the right or setting, together with the actions, helps to prevent similar cases.", "조치와 함께 권한과 설정도 조정하면 비슷한 일을 예방하는 데 도움이 됩니다."));
        out.push(s);
    }

    // Actions.
    let actions: Vec<&Action> = ordered_actions(b).into_iter().filter(|a| a.state != ActionState::Verified).collect();
    if !actions.is_empty() {
        let overdue = d.get("overdue");
        let undated = actions.iter().filter(|a| a.due.is_none()).count();
        let mut s = Slide::new(l, match (ko, overdue) {
            (true, 0) if undated == actions.len() => format!("남은 조치 {undated}건, 기한 지정이 필요합니다"),
            (true, 0) if undated > 0 => format!("남은 조치 {}건, 이 가운데 {undated}건은 기한 지정이 필요합니다", actions.len()),
            (false, 0) if undated > 0 => format!("{} actions remain, {undated} without a due date", actions.len()),
            (true, 0) => format!("남은 조치 {}건, 모두 기한 안에 있습니다", actions.len()),
            (true, _) => format!("남은 조치 {}건, 이 가운데 {overdue}건은 기한 경과", actions.len()),
            (false, 0) => format!("{} actions remain, all within their due dates", actions.len()),
            (false, _) => format!("{} actions remain, {overdue} of them past the due date", actions.len()),
        });
        let shown = actions.len().min(8);
        let rows: Vec<_> = actions.iter().take(shown).map(|a| {
            let late = is_overdue(b, a.due, a.state);
            vec![cell(run(&a.id, 11.0).color(ACCENT)), cell(run(&a.title, 13.0).bold()), cell(run(a.owner_label(l), 12.0)),
                cell(if matches!(a.state, ActionState::Contradicted | ActionState::Claimed) { run(a.state.label(l), 12.0).bold().color(ALARM) } else { run(a.state.label(l), 12.0) }),
                TableCell { paras: vec![vec![run(format!("{}  ", a.due.map_or_else(|| due_date(b, a), |due| m.local(due).short_date())), 12.0), run(left(b, a), 11.0).color(if late { ALARM } else { MUTED })]], fill: None }]
        }).collect();
        s.table(l.t("Actions", "조치"), MARGIN, 104.0, &[54.0, BODY - 508.0, 140.0, 160.0, 154.0],
            &["ID", l.t("What to do", "조치 내용"), l.t("Owner", "담당"), l.t("State", "상태"), l.t("Due", "기한")], &rows, (356.0 / rows.len() as f64).min(46.0));
        s.more(actions.iter().skip(shown).map(|a| a.id.as_str()));
        for a in &actions {
            s.note(format!("{} {}: {} {}", a.id, a.title, l.t("confirm with", "완료 확인:"), a.check));
        }
        out.push(s);
    }

    // Completion by record.
    let checked: Vec<&Action> = b.actions.iter().filter(|a| matches!(a.state, ActionState::Verified | ActionState::Contradicted | ActionState::Claimed)).collect();
    if !checked.is_empty() {
        let mut checked = checked;
        checked.sort_by_key(|a| (a.state == ActionState::Verified, a.id.clone()));
        let bad = checked.iter().filter(|a| a.state != ActionState::Verified).count();
        let mut s = Slide::new(l, match (ko, bad) {
            (true, 0) => format!("기록으로 완료를 확인한 조치 {}건", checked.len()),
            (true, n) => format!("완료 보고된 조치 {}건 가운데 {n}건은 추가 확인이 필요합니다", checked.len()),
            (false, 0) => format!("Actions that records confirm as done: {}", checked.len()),
            (false, n) => format!("{n} of {} actions reported as done need a further check", checked.len()),
        });
        let rows: Vec<_> = checked.iter().take(8).map(|a| vec![
            cell(run(&a.id, 11.0).color(ACCENT)), cell(run(&a.title, 13.0).bold()),
            cell(if a.state == ActionState::Verified { run(a.state.label(l), 12.0).color(DONE) } else { run(a.state.label(l), 12.0).bold().color(ALARM) }),
            cell(run(&a.check_result, 12.0)), cell(refs(&a.check_evidence)),
        ]).collect();
        s.table(l.t("Completion", "완료 확인"), MARGIN, 104.0, &[54.0, 270.0, 160.0, BODY - 594.0, 110.0],
            &["ID", l.t("Action", "조치"), l.t("State", "상태"), l.t("What the check saw", "확인 결과"), l.t("Record", "근거")], &rows, (372.0 / rows.len() as f64).min(50.0));
        s.more(checked.iter().skip(rows.len()).map(|a| a.id.as_str()));
        s.note(l.t("An action counts as done only when a record shows it.", "기록으로 확인된 조치만 완료로 셉니다."));
        out.push(s);
    }

    // Corrections and things that are fine.
    let settled: Vec<_> = order.iter().filter(|f| change_of(b, f) == Change::Corrected || !f.verdict.is_risk()).collect();
    if !settled.is_empty() {
        let mut s = Slide::new(l, match (ko, d.get("corrected")) {
            (true, 0) => "조치가 필요 없다고 판단한 항목과 근거".into(),
            (true, n) => format!("판정 정정 {n}건과 조치가 필요 없는 항목의 근거"),
            (false, 0) => "Items that need no action, and the reasons".into(),
            (false, n) => format!("{n} earlier verdicts corrected, and items that need no action"),
        });
        let rows: Vec<_> = settled.iter().take(6).map(|f| {
            let from = b.previous.as_ref().and_then(|p| p.findings.iter().find(|x| x.id == f.id)).filter(|p| p.verdict != f.verdict).map(|p| p.verdict.label(l));
            let why = statements(f, StatementKind::Correction).nth(1).or_else(|| basis(f));
            let mut v = Vec::new();
            if let Some(x) = from {
                v.push(run(format!("{x} → "), 12.0).color(MUTED));
            }
            v.push(run(f.verdict.label(l), 12.0).bold());
            vec![cell(run(&f.id, 11.0).color(ACCENT)), cell(run(&f.title, 13.0).bold()), TableCell { paras: vec![v], fill: None },
                cell(run(why.map_or("", |s| s.text.as_str()), 12.0)), cell(refs(why.map_or(&[][..], |s| &s.evidence[..])))]
        }).collect();
        s.table(l.t("Corrections", "정정"), MARGIN, 104.0, &[54.0, 270.0, 140.0, BODY - 584.0, 120.0],
            &["ID", l.t("Item", "항목"), l.t("Verdict", "판정"), l.t("Reason", "이유"), l.t("Record", "근거")], &rows, (354.0 / rows.len() as f64).min(56.0));
        s.more(settled.iter().skip(rows.len()).map(|f| f.id.as_str()));
        s.note(l.t("Presumed normal is an estimate. The reason is on the slide so that it can be reviewed.", "정상 추정은 기록에 근거한 추정입니다. 함께 검토할 수 있도록 이유를 적었습니다."));
        out.push(s);
    }

    // Limits.
    let gaps: Vec<_> = b.sources.iter().filter(|s| s.coverage != Coverage::Complete).collect();
    let title = match (ko, gaps.len()) {
        (true, 0) => "필요한 자료를 모두 확인했습니다".to_string(),
        (true, n) if n == b.sources.len() => format!("자료 {n}종 모두 확인이 제한됐습니다"),
        (true, n) => format!("자료 {}종 가운데 {n}종은 확인이 제한됐습니다", b.sources.len()),
        (false, 0) => "Every source could be read".to_string(),
        (false, n) => format!("{n} of {} sources had limited data", b.sources.len()),
    };
    let list = if gaps.is_empty() { b.sources.iter().collect::<Vec<_>>() } else { gaps };
    // Six fit on one slide. More are divided, so that none is left out.
    let per_slide = if list.len() <= 6 { 6 } else { list.len().div_ceil(list.len().div_ceil(6)) };
    for (i, part) in list.chunks(per_slide).enumerate() {
        let mut s = Slide::new(l, if i == 0 { title.clone() } else { format!("{title}{}", l.t(" (continued)", " (계속)")) });
        let rows: Vec<_> = part.iter().map(|x| vec![
            cell(run(&x.id, 11.0).color(ACCENT)), cell(run(&x.name, 13.0).bold()),
            cell(run(x.coverage.label(l), 12.0).color(if x.coverage == Coverage::Complete { INK } else { DETECTION })), cell(run(&x.gap, 12.0)),
        ]).collect();
        s.table(l.t("Sources", "자료"), MARGIN, 104.0, &[54.0, 190.0, 110.0, BODY - 354.0],
            &["ID", l.t("Source", "자료"), l.t("Coverage", "확인 정도"), l.t("Limit, and how to complete the data", "확인이 제한된 내용과 보완 방법")], &rows, 54.0);
        let y = 104.0 + 24.0 + 54.0 * rows.len() as f64 + 22.0;
        s.text("meaning", area(MARGIN, y, BODY, 22.0), PLAIN, &[vec![run(l.t("Where data is limited, these records alone cannot show whether a risk exists.",
            "확인이 제한된 범위는 이 자료만으로 위험 여부를 판단할 수 없습니다."), 13.0).color(MUTED)]]);
        out.push(s);
    }

    // Nobody should read an empty place as "none".
    for (i, part) in b.gaps.chunks(7).enumerate() {
        let mut s = Slide::new(l, if i == 0 { l.t("Empty items and the reasons", "비어 있는 항목과 이유") } else { l.t("Empty items and the reasons (continued)", "비어 있는 항목과 이유 (계속)") });
        let rows: Vec<_> = part.iter().map(|g| vec![cell(run(&g.name, 13.0).bold()), cell(run(&g.reason, 12.0))]).collect();
        s.table(l.t("Empty items", "비어 있는 항목"), MARGIN, 104.0, &[230.0, BODY - 230.0], &[l.t("Item", "항목"), l.t("Reason", "이유")], &rows, 50.0);
        out.push(s);
    }

    // Close with the decisions.
    let urgent = urgent_actions(b);
    if !urgent.is_empty() {
        let mut s = Slide::new(l, l.t("For discussion: owners and schedule", "논의 사항: 조치별 담당과 일정"));
        let n = urgent.len().min(5);
        let h = (380.0 / n as f64).min(76.0);
        for (i, a) in urgent.iter().take(n).enumerate() {
            let y = 110.0 + i as f64 * h;
            s.bar(area(MARGIN, y, 3.0, h - 12.0), if is_overdue(b, a.due, a.state) { ALARM } else { ACCENT });
            s.text("decision", area(MARGIN + 16.0, y, BODY - 260.0, h - 12.0), Look { anchor: "ctr", after: 2.0, ..PLAIN }, &[
                vec![run(format!("{}  ", a.id), 11.0).color(ACCENT), run(&a.title, 16.0).bold()],
                vec![run(format!("{}: {}", l.t("Effect", "영향"), a.impact), 12.0).color(MUTED)],
            ]);
            s.text("owner", area(W - MARGIN - 230.0, y, 230.0, h - 12.0), Look { anchor: "ctr", align: "r", ..PLAIN }, &[
                vec![run(a.owner_label(l), 13.0)],
                vec![run(format!("{}  {}", due_date(b, a), left(b, a)), 12.0).color(if is_overdue(b, a.due, a.state) { ALARM } else { MUTED })],
            ]);
        }
        s.note(l.t("Write the names and dates here during the meeting.", "회의에서 정한 담당과 날짜를 여기에 적을 수 있습니다."));
        out.push(s);
    }
    Ok(out)
}

fn reach_look(r: Reach) -> Look {
    let base = Look { round: true, anchor: "ctr", inset: 8.0, ..PLAIN };
    match r {
        Reach::Used => Look { fill: Some(INK), ..base },
        Reach::Reachable => Look { fill: Some(WHITE), line: Some((ACCENT, 1.25, false)), ..base },
        Reach::Blocked => Look { fill: Some(CLOSED), line: Some((RULE, 0.75, false)), ..base },
        Reach::Unknown => Look { fill: Some(WHITE), line: Some((POSSIBLE, 1.25, true)), ..base },
    }
}

const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
pub(crate) const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
const GROUP: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";
const MAP: &str = "bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"";
pub(crate) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(crate) fn theme(l: Locale) -> String {
    let c = |n: &str, v: &str| format!("<a:{n}><a:srgbClr val=\"{v}\"/></a:{n}>");
    let font = l.t("Segoe UI", "맑은 고딕");
    let fonts = |t: &str| format!("<a:{t}><a:latin typeface=\"{font}\"/><a:ea typeface=\"맑은 고딕\"/><a:cs typeface=\"\"/></a:{t}>");
    let solid = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{solid}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "{XML}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"FDAI\"><a:themeElements><a:clrScheme name=\"FDAI\">{}{}{}{}{}{}{}{}{}{}{}{}</a:clrScheme>\
         <a:fontScheme name=\"FDAI\">{}{}</a:fontScheme><a:fmtScheme name=\"FDAI\"><a:fillStyleLst>{solid}{solid}{solid}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{solid}{solid}{solid}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        c("dk1", INK), c("lt1", WHITE), c("dk2", MUTED), c("lt2", SOFT), c("accent1", ACCENT), c("accent2", ALARM), c("accent3", Priority::P1.color()),
        c("accent4", Priority::P3.color()), c("accent5", DONE), c("accent6", DETECTION), c("hlink", ACCENT), c("folHlink", MUTED), fonts("majorFont"), fonts("minorFont")
    )
}

fn placeholder(id: u32, kind: &str, name: &str, a: Option<Area>, body: &str, text: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody>{body}<a:lstStyle/>{text}</p:txBody></p:sp>",
        a.map_or(String::new(), |a| format!("{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", a.xfrm("a:xfrm")))
    )
}

/// A picture that belongs to a layout, so that nobody moves it by accident.
fn picture(id: u32, name: &str, rel: &str, a: Area) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{name}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr userDrawn=\"1\"/></p:nvPicPr>\
         <p:blipFill><a:blip r:embed=\"{rel}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
        a.xfrm("a:xfrm")
    )
}

fn hairline(id: u32, a: Area) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"line\"/><p:cNvSpPr/><p:nvPr userDrawn=\"1\"/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"{LINE}\"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>",
        a.xfrm("a:xfrm")
    )
}

pub(crate) fn relationships(items: &[(&str, String)]) -> String {
    let body: String = items.iter().enumerate()
        .map(|(i, (kind, target))| format!("<Relationship Id=\"rId{}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>", i + 1)).collect();
    format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{body}</Relationships>")
}

/// What is the same for every presentation: the cover, the lines at the foot and the slides between.
struct Deck {
    locale: Locale,
    /// The first one is the cover. Only its title and its notes count.
    slides: Vec<Slide>,
    /// Lines under the title of the cover, each with its color.
    cover: Vec<(String, &'static str)>,
    footer: String,
    title: String,
    subject: String,
}

/// Makes the presentation in memory.
///
/// # Errors
/// Returns the reason when a part cannot be written.
pub fn render(b: &ReportBundle, d: &Derived) -> Result<Vec<u8>, StudioError> {
    let m = &b.meta;
    let mark = marks(b).join(" · ");
    let footer = [m.report_id.clone(), m.period(), mark.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
    let mut cover = vec![
        (format!("{}  ·  {}", m.organization, m.period()), MUTED),
        (format!("{}  ·  {}  ·  {} {}", crate::xlsx::edition(b), m.report_id, m.local(m.generated_at).minute(), m.utc_offset_label), MUTED),
    ];
    if !mark.is_empty() {
        cover.push((mark, ACCENT));
    }
    write(&Deck { locale: m.locale, slides: slides(b, d)?, cover, footer, title: m.title.clone(), subject: m.report_id.clone() })
}

#[allow(clippy::too_many_lines)]
fn write(deck: &Deck) -> Result<Vec<u8>, StudioError> {
    let (l, slides) = (deck.locale, &deck.slides);
    let lang = l.t("en-US", "ko-KR");
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut add = |name: &str, body: &[u8]| -> Result<(), StudioError> {
        zip.start_file(name, options)?;
        zip.write_all(body)?;
        Ok(())
    };
    let body = "<a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" anchor=\"ctr\"><a:normAutofit/></a:bodyPr>";
    let one = |t: &str| format!("<a:p><a:r><a:rPr lang=\"{lang}\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>", esc(t));
    let title_area = area(MARGIN, 36.0, BODY, 46.0);
    let number_area = area(W - MARGIN - 80.0, 510.0, 80.0, 16.0);
    let footer_area = area(MARGIN, 510.0, BODY - 100.0, 16.0);
    // PowerPoint refuses the whole file when this id is all zeros.
    let field = format!("<a:p><a:fld id=\"{{11111111-1111-1111-1111-111111111111}}\" type=\"slidenum\"><a:rPr lang=\"{lang}\"/><a:t>‹#›</a:t></a:fld></a:p>");

    let mut types = String::new();
    let mut slide_ids = String::new();
    let mut rels: Vec<(&str, String)> = vec![("slideMaster", "slideMasters/slideMaster1.xml".into())];
    let mut charts = 0;
    for (i, s) in slides.iter().enumerate() {
        let n = i + 1;
        rels.push(("slide", format!("slides/slide{n}.xml")));
        slide_ids.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + i, i + 2));
        types.push_str(&format!("<Override PartName=\"/ppt/slides/slide{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/><Override PartName=\"/ppt/notesSlides/notesSlide{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml\"/>"));
        let content = if i == 0 {
            let line = |(t, c): &(String, &str)| format!("<a:p><a:r><a:rPr lang=\"{lang}\" dirty=\"0\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>", esc(t));
            let sub: String = deck.cover.iter().map(line).collect();
            placeholder(2, "type=\"ctrTitle\"", "Title", None, "<a:bodyPr/>", &one(&s.title)) + &placeholder(3, "type=\"subTitle\" idx=\"1\"", "Subtitle", None, "<a:bodyPr/>", &sub)
        } else {
            placeholder(2, "type=\"title\"", "Title", None, "<a:bodyPr/>", &one(&s.title))
                + &s.shapes
                + &placeholder(4, "type=\"ftr\" sz=\"quarter\" idx=\"11\"", "Footer", None, "<a:bodyPr/>", &one(&deck.footer))
                + &placeholder(5, "type=\"sldNum\" sz=\"quarter\" idx=\"12\"", "Number", None, "<a:bodyPr/>", &field)
        };
        add(&format!("ppt/slides/slide{n}.xml"), format!("{XML}<p:sld {NS}><p:cSld><p:spTree>{GROUP}{content}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>").as_bytes())?;
        let mut r = vec![("slideLayout", format!("../slideLayouts/slideLayout{}.xml", if i == 0 { 1 } else { 2 })), ("notesSlide", format!("../notesSlides/notesSlide{n}.xml"))];
        if let Some(c) = &s.chart {
            charts += 1;
            r.push(("chart", format!("../charts/chart{charts}.xml")));
            add(&format!("ppt/charts/chart{charts}.xml"), c.xml.as_bytes())?;
            add(&format!("ppt/charts/_rels/chart{charts}.xml.rels"), relationships(&[("package", format!("../embeddings/data{charts}.xlsx"))]).as_bytes())?;
            add(&format!("ppt/embeddings/data{charts}.xlsx"), &c.workbook)?;
            types.push_str(&format!("<Override PartName=\"/ppt/charts/chart{charts}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"));
        }
        add(&format!("ppt/slides/_rels/slide{n}.xml.rels"), relationships(&r).as_bytes())?;
        let notes: String = s.notes.iter().map(|x| one(x)).collect();
        let notes = if notes.is_empty() { "<a:p><a:endParaRPr/></a:p>".to_string() } else { notes };
        add(&format!("ppt/notesSlides/notesSlide{n}.xml"), format!(
            "{XML}<p:notes {NS}><p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>",
            placeholder(3, "type=\"body\" idx=\"1\"", "Notes", None, "<a:bodyPr/>", &notes)).as_bytes())?;
        add(&format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"), relationships(&[("notesMaster", "../notesMasters/notesMaster1.xml".into()), ("slide", format!("../slides/slide{n}.xml"))]).as_bytes())?;
    }
    let after = slides.len() + 2;
    rels.push(("notesMaster", "notesMasters/notesMaster1.xml".into()));
    rels.push(("theme", "theme/theme1.xml".into()));
    rels.push(("presProps", "presProps.xml".into()));
    add("ppt/_rels/presentation.xml.rels", relationships(&rels).as_bytes())?;
    add("ppt/presProps.xml", format!("{XML}<p:presentationPr {NS}/>").as_bytes())?;
    add("ppt/presentation.xml", format!(
        "{XML}<p:presentation {NS} saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id=\"rId{after}\"/></p:notesMasterIdLst><p:sldIdLst>{slide_ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", emu(W), emu(H)).as_bytes())?;

    // Master and layouts: titles, footers and numbers are placeholders, so a company theme can take over.
    let style = |name: &str, size: u32, bold: u8, color: &str| format!("<p:{name}><a:lvl1pPr algn=\"l\"><a:defRPr sz=\"{size}\" b=\"{bold}\"><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/></a:defRPr></a:lvl1pPr></p:{name}>");
    let sized = |id: u32, kind: &str, name: &str, a: Area, size: u32, bold: u8, color: &str, align: &str, text: &str| format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody>{body}<a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\" algn=\"{align}\"><a:buNone/><a:defRPr sz=\"{size}\" b=\"{bold}\"><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>{text}</p:txBody></p:sp>", a.xfrm("a:xfrm"));
    let title = |kind: &str, a: Area, size: u32| sized(2, kind, "Title", a, size, 1, INK, "l", &one(l.t("Title", "제목")));
    let foot = sized(4, "type=\"ftr\" sz=\"quarter\" idx=\"11\"", "Footer", footer_area, 1000, 0, MUTED, "l", "<a:p><a:endParaRPr/></a:p>")
        + &sized(5, "type=\"sldNum\" sz=\"quarter\" idx=\"12\"", "Number", number_area, 1000, 0, MUTED, "r", &field);
    add("ppt/slideMasters/slideMaster1.xml", format!(
        "{XML}<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{GROUP}{}{foot}</p:spTree></p:cSld><p:clrMap {MAP}/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/><p:sldLayoutId id=\"2147483650\" r:id=\"rId2\"/></p:sldLayoutIdLst><p:txStyles>{}{}{}</p:txStyles></p:sldMaster>",
        title("type=\"title\"", title_area, 2600), style("titleStyle", 2600, 1, INK), style("bodyStyle", 1400, 0, INK), style("otherStyle", 1400, 0, INK)).as_bytes())?;
    add("ppt/slideMasters/_rels/slideMaster1.xml.rels", relationships(&[("slideLayout", "../slideLayouts/slideLayout1.xml".into()), ("slideLayout", "../slideLayouts/slideLayout2.xml".into()), ("theme", "../theme/theme1.xml".into())]).as_bytes())?;
    let layouts = [
        ("title", l.t("Cover", "표지"), picture(20, "FDAI cover", "rId3", area(W - 360.0, 0.0, 360.0, H))
            + &picture(21, "FDAI", "rId2", area(MARGIN, 46.0, 30.0 * LOCKUP_RATIO, 30.0))
            + &title("type=\"ctrTitle\"", area(MARGIN, 172.0, 520.0, 104.0), 3800) + &sized(3, "type=\"subTitle\" idx=\"1\"", "Subtitle", area(MARGIN, 292.0, 520.0, 84.0), 1500, 0, MUTED, "l", &one(l.t("Subtitle", "부제목")))),
        ("titleOnly", l.t("Content", "본문"), title("type=\"title\"", title_area, 2600) + &foot + &hairline(22, area(MARGIN, 504.0, BODY, 0.5))
            + &picture(21, "FDAI", "rId2", area(W - MARGIN - 14.0 * LOCKUP_RATIO, 18.0, 14.0 * LOCKUP_RATIO, 14.0))),
    ];
    for (i, (kind, name, shapes)) in layouts.iter().enumerate() {
        add(&format!("ppt/slideLayouts/slideLayout{}.xml", i + 1), format!("{XML}<p:sldLayout {NS} type=\"{kind}\" preserve=\"1\"><p:cSld name=\"{name}\"><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>").as_bytes())?;
        add(&format!("ppt/slideLayouts/_rels/slideLayout{}.xml.rels", i + 1), relationships(&[("slideMaster", "../slideMasters/slideMaster1.xml".into()),
            ("image", "../media/logo.png".into()), ("image", "../media/cover.jpg".into())][..if i == 0 { 3 } else { 2 }]).as_bytes())?;
    }
    add("ppt/media/logo.png", LOCKUP)?;
    add("ppt/media/cover.jpg", PANEL_TALL)?;
    add("ppt/notesMasters/notesMaster1.xml", format!(
        "{XML}<p:notesMaster {NS}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg><p:spTree>{GROUP}\
         <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln w=\"9525\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp>{}</p:spTree></p:cSld><p:clrMap {MAP}/></p:notesMaster>",
        area(54.0, 90.0, 432.0, 243.0).xfrm("a:xfrm"), placeholder(3, "type=\"body\" sz=\"quarter\" idx=\"3\"", "Notes", Some(area(54.0, 360.0, 432.0, 300.0)), "<a:bodyPr/>", &one(l.t("Notes", "메모")))).as_bytes())?;
    add("ppt/notesMasters/_rels/notesMaster1.xml.rels", relationships(&[("theme", "../theme/theme2.xml".into())]).as_bytes())?;
    add("ppt/theme/theme1.xml", theme(l).as_bytes())?;
    add("ppt/theme/theme2.xml", theme(l).as_bytes())?;
    add("docProps/core.xml", format!("{XML}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title><dc:subject>{}</dc:subject><dc:creator>FDAI</dc:creator></cp:coreProperties>", esc(&deck.title), esc(&deck.subject)).as_bytes())?;
    add("_rels/.rels", format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"ppt/presentation.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>").as_bytes())?;
    let part = |name: &str, kind: &str| format!("<Override PartName=\"/ppt/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>");
    add("[Content_Types].xml", format!(
        "{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"xlsx\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>{}{}{}{}{}{}{}{}{types}</Types>",
        part("presentation.xml", "presentationml.presentation.main"), part("presProps.xml", "presentationml.presProps"), part("slideMasters/slideMaster1.xml", "presentationml.slideMaster"),
        part("slideLayouts/slideLayout1.xml", "presentationml.slideLayout"), part("slideLayouts/slideLayout2.xml", "presentationml.slideLayout"),
        part("notesMasters/notesMaster1.xml", "presentationml.notesMaster"), part("theme/theme1.xml", "theme"), part("theme/theme2.xml", "theme")).as_bytes())?;
    Ok(zip.finish()?.into_inner())
}
