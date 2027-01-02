// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One answer of the chat as a file. The words and the numbers are those of the answer: this module only
//! reads its Markdown and places it. Tables and charts stay real ones, so that people can change them.

use rust_xlsxwriter::Workbook;
use serde_json::Value;

use crate::brand::{ACCENT, ALARM, DETECTION, DONE, MUTED, POSSIBLE};
use crate::model::Locale;
use crate::pptx::{esc, Chart, XML};
use crate::StudioError;

pub(crate) const LINE_COLORS: [&str; 5] = [ACCENT, ALARM, DONE, DETECTION, POSSIBLE];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    Text(Vec<Span>),
    /// `mark` is the bullet or the number, as it stands in the answer.
    Item { mark: String, depth: usize, spans: Vec<Span> },
    Table { head: Vec<String>, rows: Vec<Vec<String>> },
    Code(String),
}

/// The course of one measurement, one line for each resource.
#[derive(Clone, Debug, PartialEq)]
pub struct LineChart {
    pub title: String,
    pub note: String,
    pub unit: String,
    pub slots: Vec<String>,
    pub lines: Vec<(String, Vec<(String, f64)>)>,
}

/// Rows of a calculated table in a file to read. The chat has the file with all of them.
const ROWS_TO_READ: usize = 50;

#[derive(Clone, Debug)]
pub struct Answer {
    pub locale: Locale,
    pub question: String,
    /// When it was answered, as a person reads it.
    pub answered: String,
    pub blocks: Vec<Block>,
    pub charts: Vec<LineChart>,
    /// Titles of the drawings that only the page can show.
    pub only_on_screen: Vec<String>,
}

impl Answer {
    /// From a stored turn: the Markdown of the answer and the drawings under it.
    #[must_use]
    pub fn new(locale: Locale, question: &str, answered: &str, markdown: &str, surfaces: &[Value]) -> Self {
        let title = |surface: &Value| surface[locale.t("title_en", "title_ko")].as_str().unwrap_or_default().to_string();
        let (charts, others): (Vec<&Value>, Vec<&Value>) = surfaces.iter().filter(|one| one["kind"] != "calculation").partition(|one| one["kind"] == "metric_line_chart");
        let mut blocks = blocks_of(markdown);
        surfaces.iter().filter(|one| one["kind"] == "calculation").for_each(|one| blocks.extend(calculated(&one["payload"], locale)));
        Self {
            locale,
            question: question.trim().to_string(),
            answered: answered.to_string(),
            blocks,
            charts: charts.into_iter().filter_map(|one| LineChart::of(one, locale)).collect(),
            only_on_screen: others.into_iter().map(title).filter(|title| !title.is_empty()).collect(),
        }
    }

    /// The first line of the question, short enough for a title.
    #[must_use]
    pub fn title(&self) -> String {
        let line = self.question.lines().next().unwrap_or_default();
        if line.chars().count() > 90 { format!("{}…", line.chars().take(90).collect::<String>()) } else { line.to_string() }
    }

    /// Where it comes from and when it was answered.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("{}  ·  {}", self.locale.t("Answer of FDAI", "FDAI 답변"), self.answered)
    }

    pub(crate) fn screen_note(&self) -> Option<String> {
        if self.only_on_screen.is_empty() {
            return None;
        }
        Some(format!("{}: {}", self.locale.t("Drawings that only the chat shows", "채팅에서만 볼 수 있는 그림"), self.only_on_screen.join(", ")))
    }
}

impl LineChart {
    fn of(surface: &Value, l: Locale) -> Option<Self> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let drawn = &surface["payload"];
        let slots: Vec<String> = drawn["slots"].as_array()?.iter().map(text).collect();
        let lines: Vec<(String, Vec<(String, f64)>)> = drawn["lines"].as_array()?.iter().map(|line| {
            let points = line["points"].as_array().into_iter().flatten().filter_map(|p| Some((text(&p["at"]), p["value"].as_f64()?))).collect();
            (text(&line["label"]), points)
        }).collect();
        (slots.len() > 1 && !lines.is_empty()).then(|| Self {
            title: text(&surface[l.t("title_en", "title_ko")]),
            note: text(&surface[l.t("subtitle_en", "subtitle_ko")]),
            unit: text(&drawn["unit"]),
            slots,
            lines,
        })
    }

    /// The chart with its numbers in an own small workbook, which Word and PowerPoint open for "Edit data".
    /// A time without a value stays a gap.
    pub(crate) fn part(&self) -> Result<Chart, StudioError> {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("Data")?;
        let row = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        for (n, slot) in self.slots.iter().enumerate() {
            ws.write_string(row(n + 1), 0, slot)?;
        }
        let (n, last) = (self.slots.len(), self.slots.len() + 1);
        let categories: String = self.slots.iter().enumerate().map(|(i, slot)| format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(slot))).collect();
        let mut series = String::new();
        for (i, (label, points)) in self.lines.iter().enumerate().take(25) {
            let column = u16::try_from(i + 1).unwrap_or(u16::MAX);
            ws.write_string(0, column, label)?;
            let mut values = String::new();
            for (at, value) in points {
                let Some(slot) = self.slots.iter().position(|slot| slot == at) else { continue };
                ws.write_number(row(slot + 1), column, *value)?;
                values.push_str(&format!("<c:pt idx=\"{slot}\"><c:v>{value}</c:v></c:pt>"));
            }
            // A value between two gaps would be invisible without a dot.
            let dots = if points.len() < n || n <= 30 { "<c:symbol val=\"circle\"/><c:size val=\"4\"/>" } else { "<c:symbol val=\"none\"/>" };
            let col = char::from(b'B' + u8::try_from(i).unwrap_or(24));
            series.push_str(&format!(
                "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx><c:strRef><c:f>Data!${col}$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>\
                 <c:spPr><a:ln w=\"22225\" cap=\"rnd\"><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill><a:round/></a:ln></c:spPr><c:marker>{dots}<c:spPr><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:marker>\
                 <c:cat><c:strRef><c:f>Data!$A$2:$A${last}</c:f><c:strCache><c:ptCount val=\"{n}\"/>{categories}</c:strCache></c:strRef></c:cat>\
                 <c:val><c:numRef><c:f>Data!${col}$2:${col}${last}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"{n}\"/>{values}</c:numCache></c:numRef></c:val><c:smooth val=\"0\"/></c:ser>",
                esc(label), color = LINE_COLORS[i % LINE_COLORS.len()]
            ));
        }
        let text = format!("<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1000\"><a:solidFill><a:srgbClr val=\"{MUTED}\"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>");
        let format = if self.unit.is_empty() { String::from("General") } else { format!("General\" {}\"", self.unit.replace('"', "")) };
        let grid = format!("<c:majorGridlines><c:spPr><a:ln w=\"6350\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:ln></c:spPr></c:majorGridlines>", crate::brand::LINE);
        let xml = format!(
            "{XML}<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><c:roundedCorners val=\"0\"/>\
             <c:chart><c:autoTitleDeleted val=\"1\"/><c:plotArea><c:layout/><c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{series}<c:marker val=\"1\"/><c:axId val=\"111\"/><c:axId val=\"112\"/></c:lineChart>\
             <c:catAx><c:axId val=\"111\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"low\"/>{text}<c:crossAx val=\"112\"/><c:crosses val=\"autoZero\"/><c:tickLblSkip val=\"{skip}\"/></c:catAx>\
             <c:valAx><c:axId val=\"112\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/>{grid}<c:numFmt formatCode=\"{format}\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>{text}<c:crossAx val=\"111\"/><c:crosses val=\"autoZero\"/></c:valAx></c:plotArea>\
             <c:legend><c:legendPos val=\"t\"/><c:overlay val=\"0\"/>{text}</c:legend><c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData></c:chartSpace>",
            skip = n.div_ceil(6).max(1), format = esc(&format)
        );
        Ok(Chart { xml, workbook: wb.save_to_buffer()? })
    }
}

/// The tables of a calculation, which the words of the answer do not repeat.
fn calculated(payload: &Value, l: Locale) -> Vec<Block> {
    let texts = |list: &Value| list.as_array().into_iter().flatten().map(|cell| cell.as_str().unwrap_or_default().to_string()).collect::<Vec<_>>();
    let mut out = Vec::new();
    for table in payload["tables"].as_array().into_iter().flatten() {
        let head = texts(&table["columns"]);
        let rows: Vec<Vec<String>> = table["rows"].as_array().into_iter().flatten().take(ROWS_TO_READ).map(|row| {
            let mut row = texts(row);
            row.resize(head.len(), String::new());
            row
        }).collect();
        if head.is_empty() || rows.is_empty() {
            continue;
        }
        let (shown, total) = (rows.len(), table["total_rows"].as_u64().unwrap_or_default());
        out.push(Block::Heading(table["title"].as_str().unwrap_or_default().to_string()));
        out.push(Block::Table { head, rows });
        if total > shown as u64 {
            let note = if matches!(l, Locale::Ko) { format!("전체 {total}줄 가운데 앞의 {shown}줄입니다. 나머지는 채팅에서 CSV로 받을 수 있습니다.") } else { format!("The first {shown} of {total} rows. The chat has the rest as a CSV file.") };
            out.push(Block::Text(vec![Span { text: note, ..Span::default() }]));
        }
    }
    out
}

/// `**bold**`, `` `code` `` and `[words](link)`. Anything else stays as it is written.
fn spans_of(line: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut plain = String::new();
    let mut bold = false;
    let mut rest = line;
    let flush = |plain: &mut String, bold: bool, out: &mut Vec<Span>| {
        if !plain.is_empty() {
            out.push(Span { text: std::mem::take(plain), bold, code: false });
        }
    };
    while let Some(first) = rest.chars().next() {
        if rest.starts_with("**") && (bold || rest[2..].contains("**")) {
            flush(&mut plain, bold, &mut out);
            bold = !bold;
            rest = &rest[2..];
        } else if let Some(end) = rest.strip_prefix('`').and_then(|after| after.find('`')).filter(|end| *end > 0) {
            flush(&mut plain, bold, &mut out);
            out.push(Span { text: rest[1..=end].to_string(), bold, code: true });
            rest = &rest[end + 2..];
        } else if let Some((words, after)) = link(rest) {
            plain.push_str(words);
            rest = after;
        } else {
            plain.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    flush(&mut plain, bold, &mut out);
    out
}

fn link(text: &str) -> Option<(&str, &str)> {
    let (words, after) = text.strip_prefix('[')?.split_once("](")?;
    let (_, after) = after.split_once(')')?;
    (!words.contains(['[', ']', '\n'])).then_some((words, after))
}

fn plain(line: &str) -> String {
    spans_of(line).into_iter().map(|span| span.text).collect()
}

/// `|` splits the cells, `\|` does not.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim().trim_start_matches('|');
    let line = line.strip_suffix('|').unwrap_or(line).replace("\\|", "\u{1}");
    line.split('|').map(|cell| plain(&cell.trim().replace('\u{1}', "|"))).collect()
}

fn is_rule(line: &str) -> bool {
    line.contains('-') && line.contains('|') && line.chars().all(|c| "|-: \t".contains(c))
}

fn item(line: &str) -> Option<Block> {
    let depth = (line.len() - line.trim_start().len()) / 2;
    let text = line.trim_start();
    let (mark, words) = if let Some(words) = ["- ", "* ", "• "].iter().find_map(|mark| text.strip_prefix(mark)) {
        (String::from("•"), words)
    } else {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let words = text[digits..].strip_prefix(". ").or_else(|| text[digits..].strip_prefix(") "))?;
        ((1..=3).contains(&digits)).then(|| (format!("{}.", &text[..digits]), words))?
    };
    Some(Block::Item { mark, depth: depth.min(3), spans: spans_of(words.trim()) })
}

/// The Markdown that an answer uses. A kind of block that is not known here stays a line of text.
#[must_use]
pub fn blocks_of(markdown: &str) -> Vec<Block> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out: Vec<Block> = Vec::new();
    let mut n = 0;
    while n < lines.len() {
        let line = lines[n];
        let text = line.trim();
        n += 1;
        if text.starts_with("```") {
            let end = lines[n..].iter().position(|one| one.trim().starts_with("```")).map_or(lines.len(), |at| n + at);
            out.push(Block::Code(lines[n..end].join("\n")));
            n = end + 1;
        } else if text.is_empty() || ["---", "***", "___"].contains(&text) {
        } else if text.starts_with('#') && text.trim_start_matches('#').starts_with(' ') {
            out.push(Block::Heading(plain(text.trim_start_matches('#').trim())));
        } else if text.contains('|') && lines.get(n).is_some_and(|next| is_rule(next)) {
            let head = cells(text);
            n += 1;
            let mut rows = Vec::new();
            while let Some(row) = lines.get(n).filter(|row| row.contains('|') && !row.trim().is_empty()) {
                let mut row = cells(row);
                row.resize(head.len(), String::new());
                rows.push(row);
                n += 1;
            }
            out.push(Block::Table { head, rows });
        } else if let Some(one) = item(line) {
            out.push(one);
        } else {
            out.push(Block::Text(spans_of(text.trim_start_matches('>').trim())));
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn sample() -> Answer {
        let text = "## 요약\n**vm-web-01**의 CPU가 높습니다 [1]. `az vm list` 로 봅니다.\n\n- 첫째 항목\n  - 안쪽 **항목**\n1. 먼저\n2. 다음\n\n\
            | 이름 | 값 |\n|---|---:|\n| `vm-web-01` | 91% |\n| a\\|b | |\n\n### 명령\n```bash\naz vm list -o table\n  --query \"[?a<b]\"\n```\n> 참고 [화면](/chat) 보기\n";
        let chart = json!({"kind": "metric_line_chart", "title_ko": "CPU 추이", "title_en": "CPU over time", "subtitle_ko": "오전", "payload": {
            "unit": "%", "slots": ["01-01 09:00", "01-01 10:00", "01-01 11:00"],
            "lines": [{"label": "vm-web-01", "points": [{"at": "01-01 09:00", "value": 12.5}, {"at": "01-01 11:00", "value": 91.0}]}]}});
        let path = json!({"kind": "connection_path", "title_ko": "연결 경로"});
        Answer::new(Locale::Ko, "vm-web-01의 CPU가 왜 높아?\n\n조사 중에 덧붙임: 어제만", "2027-01-02 09:00", text, &[chart, path])
    }

    #[test]
    fn the_markdown_of_an_answer_becomes_blocks() {
        let blocks = sample().blocks;
        assert_eq!(blocks[0], Block::Heading(String::from("요약")));
        let Block::Text(first) = &blocks[1] else { panic!("{blocks:?}") };
        assert!(first[0].bold && first[0].text == "vm-web-01" && first.iter().any(|span| span.code && span.text == "az vm list"), "{first:?}");
        assert!(matches!(&blocks[3], Block::Item { mark, depth: 1, .. } if mark == "•"), "{blocks:?}");
        assert!(matches!(&blocks[5], Block::Item { mark, .. } if mark == "2."));
        let Block::Table { head, rows } = &blocks[6] else { panic!("{blocks:?}") };
        assert_eq!((head.as_slice(), rows[0].as_slice(), rows[1].as_slice()), (&["이름", "값"].map(String::from)[..], &["vm-web-01", "91%"].map(String::from)[..], &["a|b", ""].map(String::from)[..]));
        assert_eq!(blocks[8], Block::Code(String::from("az vm list -o table\n  --query \"[?a<b]\"")));
        assert_eq!(blocks[9], Block::Text(vec![Span { text: String::from("참고 화면 보기"), ..Span::default() }]));
    }

    #[test]
    fn broken_markdown_loses_no_words() {
        for text in ["**not closed", "a ` b", "[1] and [x](no end", "| a | b |", "1.5 GB", "``", "한국어 **굵게** 끝**"] {
            let words: String = blocks_of(text).iter().map(|block| match block {
                Block::Text(spans) => spans.iter().map(|span| span.text.as_str()).collect::<String>(),
                other => panic!("{other:?}"),
            }).collect();
            assert!(words.chars().count() + 4 >= text.chars().count(), "{text} -> {words}");
        }
        assert_eq!(blocks_of("```\nopen"), [Block::Code(String::from("open"))]);
    }

    #[test]
    fn a_calculated_table_is_part_of_the_file() {
        let rows: Vec<Value> = (0..60).map(|n| json!([n.to_string()])).collect();
        let sheet = json!({"kind": "calculation", "title_ko": "계산 결과", "payload": {"program": "return 1;", "tables": [{"title": "월별", "columns": ["월", "비용"], "rows": rows, "total_rows": 900}, {"title": "빈 표", "columns": ["a"], "rows": []}]}});
        let answer = Answer::new(Locale::Ko, "q", "2027-01-02 09:00", "끝", &[sheet]);
        assert!(answer.only_on_screen.is_empty() && answer.blocks.len() == 4, "{:?}", answer.blocks.len());
        let Block::Table { head, rows } = &answer.blocks[2] else { panic!("no table") };
        assert_eq!((head.len(), rows.len(), rows[0].len()), (2, 50, 2));
        assert!(matches!(&answer.blocks[3], Block::Text(spans) if spans[0].text.contains("900줄 가운데 앞의 50줄")));
    }

    #[test]
    fn a_chart_keeps_its_numbers_and_gaps() {
        let answer = sample();
        assert_eq!(answer.only_on_screen, ["연결 경로"]);
        let part = answer.charts[0].part().unwrap();
        assert!(part.xml.contains("<c:pt idx=\"2\"><c:v>91</c:v></c:pt>") && part.xml.matches("<c:pt idx=\"1\">").count() == 1, "{}", part.xml);
        assert!(part.workbook.starts_with(b"PK"));
        assert_eq!(answer.title(), "vm-web-01의 CPU가 왜 높아?");
    }
}
