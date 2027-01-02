// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An answer as slides. A heading of the answer starts a slide, and what does not fit goes on the next one.

use super::{area, cell, run, write, Deck, Look, Para, Slide, BODY, MARGIN, PLAIN};
use crate::answer::{Answer, Block, LineChart, Span};
use crate::brand::{ACCENT, MUTED, SOFT};
use crate::docx::{column_widths, text_width};
use crate::StudioError;

const TOP: f64 = 96.0;
const BOTTOM: f64 = 488.0;
const TEXT: f64 = 15.0;
const CELL: f64 = 11.5;
const CODE: f64 = 11.0;
/// The height of a line and the width of a Latin letter, as a part of the size of the text.
const LINE_HEIGHT: f64 = 1.45;
const LETTER: f64 = 0.55;

/// How many lines the text takes in this width.
fn lines(text: &str, size: f64, width: f64) -> f64 {
    text.lines().map(|line| (text_width(line) * size * LETTER / width).ceil().max(1.0)).sum::<f64>().max(1.0)
}

struct Filling<'a> {
    answer: &'a Answer,
    slides: Vec<Slide>,
    title: String,
    /// Text that waits for its box, with its top.
    waiting: Vec<Para>,
    from: f64,
    y: f64,
}

impl Filling<'_> {
    fn flush(&mut self) {
        let text = std::mem::take(&mut self.waiting);
        let (from, y) = (self.from, self.y);
        if let Some(slide) = self.slides.last_mut().filter(|_| !text.is_empty()) {
            slide.text("text", area(MARGIN, from, BODY, y - from), Look { after: 5.0, ..PLAIN }, &text);
        }
        self.from = self.y;
    }

    fn open(&mut self, title: String) {
        self.flush();
        self.slides.push(Slide::new(self.answer.locale, title));
        (self.from, self.y) = (TOP, TOP);
    }

    /// Opens the next slide when this much does not fit any more.
    fn need(&mut self, height: f64) {
        if self.slides.is_empty() {
            self.open(self.title.clone());
        } else if self.y > TOP && self.y + height > BOTTOM {
            let more = self.answer.locale.t("continued", "이어서");
            self.open(format!("{} ({more})", self.title));
        }
    }

    fn text(&mut self, para: Para, text: &str, indent: f64) {
        let height = lines(text, TEXT, BODY - indent) * TEXT * LINE_HEIGHT + 5.0;
        self.need(height);
        self.waiting.push(para);
        self.y += height;
    }

    fn table(&mut self, head: &[String], rows: &[Vec<String>]) {
        let widths = column_widths(head, rows, BODY);
        let heads: Vec<&str> = head.iter().map(String::as_str).collect();
        let height = |row: &Vec<String>| row.iter().zip(&widths).map(|(text, w)| lines(text, CELL, w - 10.0)).fold(1.0, f64::max) * CELL * LINE_HEIGHT + 6.0;
        let mut left = rows;
        loop {
            self.need(24.0 + left.first().map_or(0.0, height));
            self.flush();
            let mut used = 24.0;
            // One row at least, also when it alone is too high.
            let fits = left.iter().take_while(|row| { used += height(row); self.y + used <= BOTTOM }).count().max(1).min(left.len());
            let shown: Vec<Vec<super::TableCell>> = left[..fits].iter().map(|row| row.iter().map(|text| cell(run(text, CELL))).collect()).collect();
            let tallest = left[..fits].iter().map(height).fold(20.0, f64::max);
            let total: f64 = left[..fits].iter().map(height).sum();
            let even = if total > 0.0 { total / fits.max(1) as f64 } else { tallest };
            let y = self.y;
            if let Some(slide) = self.slides.last_mut() {
                slide.table("table", MARGIN, y, &widths, &heads, &shown, even);
            }
            self.y += 24.0 + total + 12.0;
            self.from = self.y;
            left = &left[fits..];
            if left.is_empty() {
                break;
            }
            self.y = BOTTOM;
        }
    }

    fn code(&mut self, text: &str) {
        let all: Vec<&str> = text.lines().collect();
        for part in all.chunks(20) {
            let text = part.join("\n");
            let height = lines(&text, CODE, BODY - 20.0) * CODE * LINE_HEIGHT + 20.0;
            self.need(height);
            self.flush();
            let paras: Vec<Para> = part.iter().map(|line| vec![run(*line, CODE)]).collect();
            let y = self.y;
            if let Some(slide) = self.slides.last_mut() {
                slide.text("code", area(MARGIN, y, BODY, height), Look { fill: Some(SOFT), inset: 10.0, ..PLAIN }, &paras);
            }
            self.y += height + 10.0;
            self.from = self.y;
        }
    }

    fn chart(&mut self, chart: &LineChart) -> Result<(), StudioError> {
        self.open(chart.title.clone());
        let part = chart.part()?;
        if let Some(slide) = self.slides.last_mut() {
            slide.text("note", area(MARGIN, 84.0, BODY, 16.0), PLAIN, &[vec![run(&chart.note, 11.0).color(MUTED)]]);
            slide.place_chart("chart", &chart.title, area(MARGIN, 108.0, BODY, BOTTOM - 108.0), part);
        }
        Ok(())
    }
}

fn para(mark: Option<String>, spans: &[Span]) -> (Para, String) {
    let mut out: Para = mark.map(|mark| run(mark, TEXT).color(ACCENT)).into_iter().collect();
    for span in spans {
        let one = run(&span.text, TEXT);
        out.push(if span.bold || span.code { one.bold() } else { one });
    }
    let text = out.iter().map(|run| run.text.as_str()).collect();
    (out, text)
}

/// Makes the presentation in memory.
///
/// # Errors
/// Returns the reason when a part cannot be written.
pub fn render_answer(a: &Answer) -> Result<Vec<u8>, StudioError> {
    let l = a.locale;
    let mut on = Filling { answer: a, slides: Vec::new(), title: l.t("Answer", "답변").into(), waiting: Vec::new(), from: TOP, y: TOP };
    for block in &a.blocks {
        match block {
            Block::Heading(text) => {
                on.title.clone_from(text);
                on.open(text.clone());
            }
            Block::Text(spans) => {
                let (para, text) = para(None, spans);
                on.text(para, &text, 0.0);
            }
            Block::Item { mark, depth, spans } => {
                let (para, text) = para(Some(format!("{}{mark}  ", "\u{2003}".repeat(*depth))), spans);
                on.text(para, &text, 0.0);
            }
            Block::Table { head, rows } => on.table(head, rows),
            Block::Code(text) => on.code(text),
        }
    }
    if let Some(note) = a.screen_note() {
        on.need(40.0);
        let (para, text) = para(None, &[Span { text: note, ..Span::default() }]);
        on.text(para, &text, 0.0);
    }
    for chart in &a.charts {
        on.chart(chart)?;
    }
    on.flush();
    let mut slides = vec![Slide::new(l, a.title())];
    slides.append(&mut on.slides);
    slides[0].note(a.question.clone());
    write(&Deck { locale: l, slides, cover: vec![(a.origin(), MUTED)], footer: a.origin(), title: a.title(), subject: String::new() })
}

#[allow(clippy::unwrap_used)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slides_hold_the_answer_and_its_chart() {
        let bytes = render_answer(&crate::answer::tests::sample()).unwrap();
        let text = crate::consistency::slides_text(&bytes).unwrap();
        for words in ["CPU가 왜 높아?", "첫째 항목", "a|b", "91%", "az vm list -o table", "CPU 추이", "연결 경로"] {
            assert!(text.contains(words), "{words}: {text}");
        }
    }

    #[test]
    fn a_long_answer_goes_on_over_more_slides_and_loses_no_row() {
        let rows: String = (0..70).map(|n| format!("| vm-{n:03} | {} |\n", "긴 설명 ".repeat(n % 12))).collect();
        let long = format!("# 목록\n| 이름 | 설명 |\n|---|---|\n{rows}\n{}", "문장이 하나 있습니다. ".repeat(400));
        let answer = Answer::new(crate::model::Locale::Ko, "목록", "2027-01-02", &long, &[]);
        let bytes = render_answer(&answer).unwrap();
        let text = crate::consistency::slides_text(&bytes).unwrap();
        assert!((0..70).all(|n| text.contains(&format!("vm-{n:03}"))));
        assert!(text.matches("이어서").count() > 2);
    }
}
