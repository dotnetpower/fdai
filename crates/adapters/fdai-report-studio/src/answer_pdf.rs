// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An answer as a PDF, for people who have no FDAI, such as the engineers of a support request. The page
//! template is fixed and the answer is only data for it.

use serde_json::{json, Value};

use crate::answer::{Answer, Block, LineChart, Span, LINE_COLORS};
use crate::brand;
use crate::docx::column_widths;
use crate::StudioError;

/// The template. Give it to the PDF engine together with [`files`].
pub const TEMPLATE: &str = include_str!("answer.typ");
const TICKS: u32 = 4;

fn spans(all: &[Span]) -> Value {
    all.iter().map(|one| json!({ "text": one.text, "bold": one.bold, "code": one.code })).collect()
}

fn block(one: &Block) -> Value {
    match one {
        Block::Heading(text) => json!({ "kind": "heading", "text": text }),
        Block::Text(all) => json!({ "kind": "text", "spans": spans(all) }),
        Block::Item { mark, depth, spans: all } => json!({ "kind": "item", "mark": mark, "depth": depth, "spans": spans(all) }),
        Block::Table { head, rows } => json!({ "kind": "table", "head": head, "rows": rows, "widths": column_widths(head, rows, 100.0) }),
        Block::Code(text) => json!({ "kind": "code", "text": text }),
    }
}

/// The step between two lines of the grid: 1, 2, 2.5 or 5 times a power of ten.
fn step(most: f64) -> f64 {
    let rough = most / f64::from(TICKS);
    let base = 10_f64.powf(rough.log10().floor());
    [1.0, 2.0, 2.5, 5.0].into_iter().map(|n| n * base).find(|step| *step >= rough * 0.999).unwrap_or(10.0 * base)
}

fn short(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Where every point stands, from 0 to 1 in both directions. A time without a value parts the line.
fn chart(one: &LineChart) -> Option<Value> {
    let values = || one.lines.iter().flat_map(|(_, points)| points.iter().map(|(_, value)| *value)).filter(|value| value.is_finite());
    let most = values().fold(0.0_f64, f64::max);
    // A measurement below zero does not fit an axis that begins at zero.
    let least = values().fold(0.0_f64, f64::min);
    if values().next().is_none() {
        return None;
    }
    let step = if most - least > 0.0 { step(most - least) } else { 1.0 };
    let (low, high) = ((least / step).floor() * step, ((most / step).ceil() * step).max(step));
    let span = high - low;
    let count = (span / step).round() as u32;
    let label = |value: f64| format!("{}{}", short(value), if one.unit == "%" { "%" } else { "" });
    let ticks: Vec<Value> = (0..=count).map(|n| json!({ "at": f64::from(n) / f64::from(count), "label": label(low + f64::from(n) * step) })).collect();
    let last = one.slots.len().saturating_sub(1).max(1) as f64;
    let lines: Vec<Value> = one.lines.iter().enumerate().map(|(n, (name, points))| {
        let mut parts: Vec<Vec<[f64; 2]>> = vec![Vec::new()];
        for (at, slot) in one.slots.iter().enumerate() {
            match points.iter().find(|(time, value)| time == slot && value.is_finite()) {
                Some((_, value)) => if let Some(part) = parts.last_mut() { part.push([at as f64 / last, (value - low) / span]) },
                None if parts.last().is_some_and(|part| !part.is_empty()) => parts.push(Vec::new()),
                None => {}
            }
        }
        parts.retain(|part| !part.is_empty());
        json!({ "label": name, "color": LINE_COLORS[n % LINE_COLORS.len()], "parts": parts })
    }).collect();
    let note = if one.unit.is_empty() || one.unit == "%" { one.note.clone() } else { [one.note.as_str(), one.unit.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("  ·  ") };
    Some(json!({ "title": one.title, "note": note, "ticks": ticks, "lines": lines, "from": one.slots.first(), "to": one.slots.last() }))
}

/// The files that the template reads.
///
/// # Errors
/// Fails only when the values cannot be written as JSON.
pub fn files(a: &Answer) -> Result<Vec<(&'static str, Vec<u8>)>, StudioError> {
    let title = a.title();
    let more = a.question.strip_prefix(title.as_str()).unwrap_or(&a.question).trim();
    let data = json!({
        "title": title, "more": more, "origin": a.origin(), "lang": a.locale.t("en", "ko"),
        "colors": { "ink": brand::INK, "muted": brand::MUTED, "line": brand::LINE, "rule": brand::RULE, "soft": brand::SOFT },
        "blocks": a.blocks.iter().map(block).collect::<Vec<_>>(),
        "charts": a.charts.iter().filter_map(chart).collect::<Vec<_>>(),
        "note": a.screen_note().unwrap_or_default(),
    });
    Ok(vec![(crate::pdf::DATA_FILE, serde_json::to_vec(&data)?), ("logo.png", brand::LOCKUP.to_vec())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_a_gap_where_nothing_was_measured() {
        let drawn = chart(&crate::answer::tests::sample().charts[0]).expect("a chart");
        assert_eq!(drawn["lines"][0]["parts"], json!([[[0.0, 0.125]], [[1.0, 0.91]]]));
        assert_eq!(drawn["ticks"].as_array().map(Vec::len), Some(5));
        assert_eq!(drawn["ticks"][4]["label"], "100%");
        let level = LineChart { lines: vec![(String::from("a"), vec![(String::from("x"), 0.0)])], slots: vec![String::from("x"), String::from("y")], ..crate::answer::tests::sample().charts[0].clone() };
        assert_eq!(chart(&level).expect("a chart")["lines"][0]["parts"], json!([[[0.0, 0.0]]]));
        assert_eq!((step(3.0), step(91.0), step(0.03)), (1.0, 25.0, 0.01));
    }
}
