// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Content-stream interpreter, O(N) glyph layout/column analyzer, geometric table detector,
//! cell-type verifier, and false-positive equation-fraction rejector.

use crate::export::{
    round4, BoundingBox, CellType, ExtractedBlock, ExtractedTable, ExtractedTableCell,
    PageExtractionRoute, ReviewFlag, StructuredPage,
};
use crate::fonts_cmap::{FontMapper, GlyphSource};
use crate::pdf_core::{parse_hex_string, parse_literal_string, skip_ws_and_comments, PdfVal};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct PositionedSpan {
    pub text: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub font_size: f64,
    pub unknown_chars: usize,
    pub total_chars: usize,
}

#[derive(Clone, Debug)]
pub struct RulingSegment {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub horizontal: bool,
}

#[derive(Clone, Debug)]
enum CsToken {
    Num(f64),
    Name(String),
    Str(Vec<u8>),
    Array(Vec<CsToken>),
    Op(String),
}

#[derive(Clone, Copy, Debug)]
struct TextState {
    font_size: f64,
    leading: f64,
    char_space: f64,
    word_space: f64,
    horiz_scale: f64,
    text_rise: f64,
    render_mode: i64,
    tm: [f64; 6],
    tlm: [f64; 6],
    ctm: [f64; 6],
}

impl Default for TextState {
    fn default() -> Self {
        Self {
            font_size: 12.0,
            leading: 14.0,
            char_space: 0.0,
            word_space: 0.0,
            horiz_scale: 1.0,
            text_rise: 0.0,
            render_mode: 0,
            tm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            tlm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }
}

struct StreamWalkCtx<'a> {
    doc: &'a crate::pdf_core::PdfDocument,
    visited_forms: Vec<String>,
    unsupported_filters: &'a mut Vec<String>,
    spans: Vec<PositionedSpan>,
    rulings: Vec<RulingSegment>,
}

/// Interpret a PDF page's content stream *and* recursively expand `/XObject` `/Subtype /Form`
/// invocations (`Do`) with full `/Matrix` CTM composition and nested `/Resources`.
pub fn interpret_page_content_recursive(
    doc: &crate::pdf_core::PdfDocument,
    page: &crate::pdf_core::PdfPageRef,
    unsupported_filters: &mut Vec<String>,
) -> (Vec<PositionedSpan>, Vec<RulingSegment>) {
    let resources = page
        .dict
        .get("Resources")
        .and_then(|v| doc.resolve_dict(v))
        .or_else(|| page.inherited_resources.clone())
        .unwrap_or_default();
    let content = collect_page_content_bytes(doc, page, unsupported_filters);
    let mut ctx = StreamWalkCtx {
        doc,
        visited_forms: Vec::new(),
        unsupported_filters,
        spans: Vec::new(),
        rulings: Vec::new(),
    };
    interpret_stream_with_resources(
        &mut ctx,
        &content,
        &resources,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        0,
    );
    (ctx.spans, ctx.rulings)
}

fn interpret_stream_with_resources(
    ctx: &mut StreamWalkCtx<'_>,
    stream: &[u8],
    resources: &BTreeMap<String, PdfVal>,
    initial_ctm: [f64; 6],
    depth: usize,
) {
    if depth > 8 || stream.is_empty() {
        return;
    }
    let fonts = extract_fonts_from_resources(ctx.doc, resources, ctx.unsupported_filters);
    let xobjects = resources
        .get("XObject")
        .and_then(|v| ctx.doc.resolve_dict(v))
        .unwrap_or_default();

    let tokens = tokenize_content_stream(stream);
    let mut operands: Vec<CsToken> = Vec::new();
    let mut state = TextState {
        ctm: initial_ctm,
        ..TextState::default()
    };
    let mut ctm_stack: Vec<[f64; 6]> = Vec::new();
    let mut active_font = String::new();
    let default_mapper = FontMapper::default();
    let mut cur_path_pt: Option<(f64, f64)> = None;

    for tok in tokens {
        match tok {
            CsToken::Op(op) => {
                match op.as_str() {
                    "q" => {
                        if ctm_stack.len() < 32 {
                            ctm_stack.push(state.ctm);
                        }
                    }
                    "Q" => {
                        if let Some(prev) = ctm_stack.pop() {
                            state.ctm = prev;
                        }
                    }
                    "cm" => {
                        if operands.len() >= 6 {
                            let m = last_six_nums(&operands);
                            state.ctm = mat_mul(m, state.ctm);
                        }
                    }
                    "Tc" => {
                        if let Some(CsToken::Num(v)) = operands.last() {
                            state.char_space = *v;
                        }
                    }
                    "Tw" => {
                        if let Some(CsToken::Num(v)) = operands.last() {
                            state.word_space = *v;
                        }
                    }
                    "Tz" => {
                        if let Some(CsToken::Num(v)) = operands.last() {
                            state.horiz_scale = (*v / 100.0).clamp(0.1, 4.0);
                        }
                    }
                    "Ts" => {
                        if let Some(CsToken::Num(v)) = operands.last() {
                            state.text_rise = *v;
                        }
                    }
                    "Tr" => {
                        if let Some(CsToken::Num(v)) = operands.last() {
                            state.render_mode = *v as i64;
                        }
                    }
                    "Do" => {
                        if let Some(CsToken::Name(xname)) = operands.last() {
                            if let Some(xval) = xobjects.get(xname) {
                                let key = format!("{depth}:{xname}");
                                if !ctx.visited_forms.contains(&key) {
                                    if let PdfVal::Stream { dict, data } = ctx.doc.resolve(xval) {
                                        if dict.get("Subtype").and_then(PdfVal::as_name)
                                            == Some("Form")
                                        {
                                            ctx.visited_forms.push(key.clone());
                                            let form_matrix = dict
                                                .get("Matrix")
                                                .and_then(|v| ctx.doc.resolve(v).as_array())
                                                .and_then(array_to_matrix)
                                                .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                                            let next_ctm = mat_mul(form_matrix, state.ctm);
                                            let child_res = dict
                                                .get("Resources")
                                                .and_then(|v| ctx.doc.resolve_dict(v))
                                                .unwrap_or_else(|| resources.clone());
                                            if let Ok(form_bytes) = crate::pdf_core::decode_stream(
                                                dict,
                                                data,
                                                ctx.unsupported_filters,
                                            ) {
                                                interpret_stream_with_resources(
                                                    ctx,
                                                    &form_bytes,
                                                    &child_res,
                                                    next_ctm,
                                                    depth + 1,
                                                );
                                            }
                                            ctx.visited_forms.pop();
                                        }
                                    }
                                }
                            }
                        }
                    }
                    "BT" => {
                        state.tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                        state.tlm = state.tm;
                    }
                    "Tf" => {
                        if operands.len() >= 2 {
                            if let Some(CsToken::Name(fname)) = operands.get(operands.len() - 2) {
                                active_font = fname.clone();
                            }
                            if let Some(CsToken::Num(sz)) = operands.last() {
                                if *sz > 0.1 && *sz < 400.0 {
                                    state.font_size = *sz;
                                }
                            }
                        }
                    }
                    "TL" => {
                        if let Some(CsToken::Num(lead)) = operands.last() {
                            state.leading = *lead;
                        }
                    }
                    "Tm" => {
                        if operands.len() >= 6 {
                            let m = last_six_nums(&operands);
                            state.tm = m;
                            state.tlm = m;
                        }
                    }
                    "Td" | "TD" => {
                        if operands.len() >= 2 {
                            let tx = num_at(&operands, operands.len() - 2).unwrap_or(0.0);
                            let ty = num_at(&operands, operands.len() - 1).unwrap_or(0.0);
                            if op == "TD" {
                                state.leading = -ty;
                            }
                            let next = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], state.tlm);
                            state.tlm = next;
                            state.tm = next;
                        }
                    }
                    "T*" => {
                        let next = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], state.tlm);
                        state.tlm = next;
                        state.tm = next;
                    }
                    "Tj" | "'" | "\"" => {
                        if op == "'" || op == "\"" {
                            let next =
                                mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], state.tlm);
                            state.tlm = next;
                            state.tm = next;
                        }
                        if let Some(CsToken::Str(bytes)) = operands.last() {
                            let mapper = fonts.get(&active_font).unwrap_or(&default_mapper);
                            emit_span(bytes, mapper, &mut state, &mut ctx.spans);
                        }
                    }
                    "TJ" => {
                        if let Some(CsToken::Array(items)) = operands.last() {
                            let mapper = fonts.get(&active_font).unwrap_or(&default_mapper);
                            emit_tj_array(items, mapper, &mut state, &mut ctx.spans);
                        }
                    }
                    "re" => {
                        if operands.len() >= 4 {
                            emit_rect_rulings(&operands, state.ctm, &mut ctx.rulings);
                        }
                    }
                    "m" => {
                        if operands.len() >= 2 {
                            let n = operands.len();
                            let x = num_at(&operands, n - 2).unwrap_or(0.0);
                            let y = num_at(&operands, n - 1).unwrap_or(0.0);
                            cur_path_pt = Some(transform_pt(x, y, state.ctm));
                        }
                    }
                    "l" if operands.len() >= 2 => {
                        let n = operands.len();
                        let x = num_at(&operands, n - 2).unwrap_or(0.0);
                        let y = num_at(&operands, n - 1).unwrap_or(0.0);
                        let next_pt = transform_pt(x, y, state.ctm);
                        if let Some(prev) = cur_path_pt {
                            let dx = (next_pt.0 - prev.0).abs();
                            let dy = (next_pt.1 - prev.1).abs();
                            if dx >= 16.0 && dy <= 2.0 {
                                ctx.rulings.push(RulingSegment {
                                    x0: prev.0.min(next_pt.0),
                                    y0: (prev.1 + next_pt.1) * 0.5,
                                    x1: prev.0.max(next_pt.0),
                                    y1: (prev.1 + next_pt.1) * 0.5,
                                    horizontal: true,
                                });
                            } else if dy >= 12.0 && dx <= 2.0 {
                                ctx.rulings.push(RulingSegment {
                                    x0: (prev.0 + next_pt.0) * 0.5,
                                    y0: prev.1.min(next_pt.1),
                                    x1: (prev.0 + next_pt.0) * 0.5,
                                    y1: prev.1.max(next_pt.1),
                                    horizontal: false,
                                });
                            }
                        }
                        cur_path_pt = Some(next_pt);
                    }
                    _ => {}
                }
                operands.clear();
            }
            other => {
                if operands.len() < 32 {
                    operands.push(other);
                }
            }
        }
    }
}

fn array_to_matrix(arr: &[PdfVal]) -> Option<[f64; 6]> {
    if arr.len() < 6 {
        return None;
    }
    Some([
        arr.first()?.as_f64()?,
        arr.get(1)?.as_f64()?,
        arr.get(2)?.as_f64()?,
        arr.get(3)?.as_f64()?,
        arr.get(4)?.as_f64()?,
        arr.get(5)?.as_f64()?,
    ])
}

fn emit_tj_array(
    items: &[CsToken],
    mapper: &FontMapper,
    state: &mut TextState,
    spans: &mut Vec<PositionedSpan>,
) {
    let mut buf_text = String::new();
    let mut unknown = 0usize;
    let mut total = 0usize;
    let start_xy = transform_pt(state.tm[4], state.tm[5] + state.text_rise, state.ctm);
    let tm_scale = (state.tm[3].abs().max(state.tm[0].abs())).max(0.01);
    let ctm_scale = (state.ctm[3].abs().max(state.ctm[0].abs())).max(0.01);
    let eff_size = (state.font_size * tm_scale * ctm_scale).clamp(4.0, 144.0);
    let mut advance_text_space = 0.0_f64;

    for item in items {
        match item {
            CsToken::Str(bytes) => {
                for dc in mapper.decode_bytes(bytes) {
                    if dc.source == GlyphSource::Unknown {
                        unknown += 1;
                    }
                    total += 1;
                    let w = (dc.width_1000 / 1000.0) * state.font_size * state.horiz_scale
                        + state.char_space
                        + if dc.text == " " { state.word_space } else { 0.0 };
                    advance_text_space += w;
                    buf_text.push_str(&dc.text);
                }
            }
            CsToken::Num(kern) => {
                let shift = (-kern / 1000.0) * state.font_size * state.horiz_scale;
                if shift > state.font_size * 0.22 && !buf_text.ends_with(' ') {
                    buf_text.push(' ');
                }
                advance_text_space += shift;
            }
            _ => {}
        }
    }
    let end_xy = transform_pt(
        state.tm[4] + advance_text_space * tm_scale,
        state.tm[5] + state.text_rise,
        state.ctm,
    );
    if !buf_text.trim().is_empty() {
        spans.push(PositionedSpan {
            text: buf_text,
            x0: start_xy.0.min(end_xy.0),
            y0: start_xy.1,
            x1: start_xy.0.max(end_xy.0).max(start_xy.0 + eff_size * 0.4),
            y1: start_xy.1 + eff_size,
            font_size: eff_size,
            unknown_chars: unknown,
            total_chars: total,
        });
    }
    state.tm[4] += advance_text_space * tm_scale;
}

fn emit_rect_rulings(operands: &[CsToken], ctm: [f64; 6], rulings: &mut Vec<RulingSegment>) {
    let n = operands.len();
    let x = num_at(operands, n - 4).unwrap_or(0.0);
    let y = num_at(operands, n - 3).unwrap_or(0.0);
    let w = num_at(operands, n - 2).unwrap_or(0.0);
    let h = num_at(operands, n - 1).unwrap_or(0.0);
    let p0 = transform_pt(x, y, ctm);
    let p1 = transform_pt(x + w, y + h, ctm);
    let rw = (p1.0 - p0.0).abs();
    let rh = (p1.1 - p0.1).abs();
    if rw >= 16.0 && rh <= 3.0 {
        rulings.push(RulingSegment {
            x0: p0.0.min(p1.0),
            y0: (p0.1 + p1.1) * 0.5,
            x1: p0.0.max(p1.0),
            y1: (p0.1 + p1.1) * 0.5,
            horizontal: true,
        });
    } else if rh >= 12.0 && rw <= 3.0 {
        rulings.push(RulingSegment {
            x0: (p0.0 + p1.0) * 0.5,
            y0: p0.1.min(p1.1),
            x1: (p0.0 + p1.0) * 0.5,
            y1: p0.1.max(p1.1),
            horizontal: false,
        });
    } else if rw >= 30.0 && rh >= 12.0 {
        let min_x = p0.0.min(p1.0);
        let max_x = p0.0.max(p1.0);
        let min_y = p0.1.min(p1.1);
        let max_y = p0.1.max(p1.1);
        rulings.push(RulingSegment {
            x0: min_x,
            y0: min_y,
            x1: max_x,
            y1: min_y,
            horizontal: true,
        });
        rulings.push(RulingSegment {
            x0: min_x,
            y0: max_y,
            x1: max_x,
            y1: max_y,
            horizontal: true,
        });
        rulings.push(RulingSegment {
            x0: min_x,
            y0: min_y,
            x1: min_x,
            y1: max_y,
            horizontal: false,
        });
        rulings.push(RulingSegment {
            x0: max_x,
            y0: min_y,
            x1: max_x,
            y1: max_y,
            horizontal: false,
        });
    }
}

pub fn interpret_content_stream(
    stream: &[u8],
    fonts: &BTreeMap<String, FontMapper>,
) -> (Vec<PositionedSpan>, Vec<RulingSegment>) {
    let tokens = tokenize_content_stream(stream);
    let mut operands: Vec<CsToken> = Vec::new();
    let mut state = TextState::default();
    let mut ctm_stack: Vec<[f64; 6]> = Vec::new();
    let mut active_font = String::new();
    let default_mapper = FontMapper::default();
    let mut spans: Vec<PositionedSpan> = Vec::new();
    let mut rulings: Vec<RulingSegment> = Vec::new();
    let mut cur_path_pt: Option<(f64, f64)> = None;

    for tok in tokens {
        match tok {
            CsToken::Op(op) => {
                match op.as_str() {
                    "q" => {
                        if ctm_stack.len() < 32 {
                            ctm_stack.push(state.ctm);
                        }
                    }
                    "Q" => {
                        if let Some(prev) = ctm_stack.pop() {
                            state.ctm = prev;
                        }
                    }
                    "cm" if operands.len() >= 6 => {
                        state.ctm = mat_mul(last_six_nums(&operands), state.ctm);
                    }
                    "BT" => {
                        state.tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                        state.tlm = state.tm;
                    }
                    "Tf" if operands.len() >= 2 => {
                        if let Some(CsToken::Name(fname)) = operands.get(operands.len() - 2) {
                            active_font = fname.clone();
                        }
                        if let Some(CsToken::Num(sz)) = operands.last() {
                            if *sz > 0.1 && *sz < 400.0 {
                                state.font_size = *sz;
                            }
                        }
                    }
                    "TL" => {
                        if let Some(CsToken::Num(lead)) = operands.last() {
                            state.leading = *lead;
                        }
                    }
                    "Tm" if operands.len() >= 6 => {
                        let m = last_six_nums(&operands);
                        state.tm = m;
                        state.tlm = m;
                    }
                    "Td" | "TD" if operands.len() >= 2 => {
                        let tx = num_at(&operands, operands.len() - 2).unwrap_or(0.0);
                        let ty = num_at(&operands, operands.len() - 1).unwrap_or(0.0);
                        if op == "TD" {
                            state.leading = -ty;
                        }
                        let next = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], state.tlm);
                        state.tlm = next;
                        state.tm = next;
                    }
                    "T*" => {
                        let next = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], state.tlm);
                        state.tlm = next;
                        state.tm = next;
                    }
                    "Tj" | "'" | "\"" => {
                        if op == "'" || op == "\"" {
                            let next =
                                mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], state.tlm);
                            state.tlm = next;
                            state.tm = next;
                        }
                        if let Some(CsToken::Str(bytes)) = operands.last() {
                            let mapper = fonts.get(&active_font).unwrap_or(&default_mapper);
                            emit_span(bytes, mapper, &mut state, &mut spans);
                        }
                    }
                    "TJ" => {
                        if let Some(CsToken::Array(items)) = operands.last() {
                            let mapper = fonts.get(&active_font).unwrap_or(&default_mapper);
                            emit_tj_array(items, mapper, &mut state, &mut spans);
                        }
                    }
                    "re" if operands.len() >= 4 => emit_rect_rulings(&operands, state.ctm, &mut rulings),
                    "m" if operands.len() >= 2 => {
                        let n = operands.len();
                        let x = num_at(&operands, n - 2).unwrap_or(0.0);
                        let y = num_at(&operands, n - 1).unwrap_or(0.0);
                        cur_path_pt = Some(transform_pt(x, y, state.ctm));
                    }
                    "l" if operands.len() >= 2 => {
                        let n = operands.len();
                        let x = num_at(&operands, n - 2).unwrap_or(0.0);
                        let y = num_at(&operands, n - 1).unwrap_or(0.0);
                        let next_pt = transform_pt(x, y, state.ctm);
                        if let Some(prev) = cur_path_pt {
                            let dx = (next_pt.0 - prev.0).abs();
                            let dy = (next_pt.1 - prev.1).abs();
                            if dx >= 16.0 && dy <= 2.0 {
                                rulings.push(RulingSegment {
                                    x0: prev.0.min(next_pt.0),
                                    y0: (prev.1 + next_pt.1) * 0.5,
                                    x1: prev.0.max(next_pt.0),
                                    y1: (prev.1 + next_pt.1) * 0.5,
                                    horizontal: true,
                                });
                            } else if dy >= 12.0 && dx <= 2.0 {
                                rulings.push(RulingSegment {
                                    x0: (prev.0 + next_pt.0) * 0.5,
                                    y0: prev.1.min(next_pt.1),
                                    x1: (prev.0 + next_pt.0) * 0.5,
                                    y1: prev.1.max(next_pt.1),
                                    horizontal: false,
                                });
                            }
                        }
                        cur_path_pt = Some(next_pt);
                    }
                    _ => {}
                }
                operands.clear();
            }
            other => {
                if operands.len() < 32 {
                    operands.push(other);
                }
            }
        }
    }

    (spans, rulings)
}

fn emit_span(
    bytes: &[u8],
    mapper: &FontMapper,
    state: &mut TextState,
    spans: &mut Vec<PositionedSpan>,
) {
    let decoded = mapper.decode_bytes(bytes);
    if decoded.is_empty() {
        return;
    }
    let tm_scale = (state.tm[3].abs().max(state.tm[0].abs())).max(0.01);
    let ctm_scale = (state.ctm[3].abs().max(state.ctm[0].abs())).max(0.01);
    let eff_size = (state.font_size * tm_scale * ctm_scale).clamp(4.0, 144.0);
    let mut text = String::new();
    let mut unknown = 0usize;
    let mut total = 0usize;
    let mut width_text_space = 0.0_f64;

    for dc in decoded {
        if dc.source == GlyphSource::Unknown {
            unknown += 1;
        }
        total += 1;
        let w = (dc.width_1000 / 1000.0) * state.font_size * state.horiz_scale
            + state.char_space
            + if dc.text == " " { state.word_space } else { 0.0 };
        width_text_space += w;
        text.push_str(&dc.text);
    }
    let start_xy = transform_pt(state.tm[4], state.tm[5] + state.text_rise, state.ctm);
    let end_xy = transform_pt(
        state.tm[4] + width_text_space * tm_scale,
        state.tm[5] + state.text_rise,
        state.ctm,
    );
    state.tm[4] += width_text_space * tm_scale;
    if text.trim().is_empty() {
        return;
    }
    spans.push(PositionedSpan {
        text,
        x0: start_xy.0.min(end_xy.0),
        y0: start_xy.1,
        x1: start_xy.0.max(end_xy.0).max(start_xy.0 + eff_size * 0.4),
        y1: start_xy.1 + eff_size,
        font_size: eff_size,
        unknown_chars: unknown,
        total_chars: total,
    });
}

fn tokenize_content_stream(raw: &[u8]) -> Vec<CsToken> {
    let mut tokens = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() && tokens.len() < 120_000 {
        skip_ws_and_comments(raw, &mut pos);
        if pos >= raw.len() {
            break;
        }
        let b = raw[pos];
        if b == b'(' {
            tokens.push(CsToken::Str(parse_literal_string(raw, &mut pos)));
        } else if b == b'<' {
            if raw.get(pos + 1) == Some(&b'<') {
                pos += 2;
                let mut depth = 1usize;
                while pos + 1 < raw.len() && depth > 0 {
                    if raw[pos] == b'<' && raw[pos + 1] == b'<' {
                        depth += 1;
                        pos += 2;
                    } else if raw[pos] == b'>' && raw[pos + 1] == b'>' {
                        depth -= 1;
                        pos += 2;
                    } else {
                        pos += 1;
                    }
                }
            } else {
                tokens.push(CsToken::Str(parse_hex_string(raw, &mut pos)));
            }
        } else if b == b'[' {
            pos += 1;
            let mut arr = Vec::new();
            while pos < raw.len() {
                skip_ws_and_comments(raw, &mut pos);
                if pos >= raw.len() {
                    break;
                }
                if raw[pos] == b']' {
                    pos += 1;
                    break;
                }
                if raw[pos] == b'(' {
                    arr.push(CsToken::Str(parse_literal_string(raw, &mut pos)));
                } else if raw[pos] == b'<' {
                    arr.push(CsToken::Str(parse_hex_string(raw, &mut pos)));
                } else {
                    let start = pos;
                    while pos < raw.len() && !is_cs_delim(raw[pos]) {
                        pos += 1;
                    }
                    if let Ok(s) = std::str::from_utf8(&raw[start..pos]) {
                        if let Ok(n) = s.parse::<f64>() {
                            arr.push(CsToken::Num(n));
                        }
                    }
                }
            }
            tokens.push(CsToken::Array(arr));
        } else if b == b'/' {
            pos += 1;
            let start = pos;
            while pos < raw.len() && !is_cs_delim(raw[pos]) {
                pos += 1;
            }
            tokens.push(CsToken::Name(
                String::from_utf8_lossy(&raw[start..pos]).into_owned(),
            ));
        } else {
            let start = pos;
            while pos < raw.len() && !is_cs_delim(raw[pos]) {
                pos += 1;
            }
            if pos == start {
                pos += 1;
                continue;
            }
            let tok = String::from_utf8_lossy(&raw[start..pos]);
            if let Ok(n) = tok.parse::<f64>() {
                tokens.push(CsToken::Num(n));
            } else {
                tokens.push(CsToken::Op(tok.into_owned()));
            }
        }
    }
    tokens
}

fn is_cs_delim(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'/' | b'%')
}

fn num_at(ops: &[CsToken], idx: usize) -> Option<f64> {
    match ops.get(idx) {
        Some(CsToken::Num(v)) => Some(*v),
        _ => None,
    }
}

fn last_six_nums(ops: &[CsToken]) -> [f64; 6] {
    let n = ops.len();
    [
        num_at(ops, n.saturating_sub(6)).unwrap_or(1.0),
        num_at(ops, n.saturating_sub(5)).unwrap_or(0.0),
        num_at(ops, n.saturating_sub(4)).unwrap_or(0.0),
        num_at(ops, n.saturating_sub(3)).unwrap_or(1.0),
        num_at(ops, n.saturating_sub(2)).unwrap_or(0.0),
        num_at(ops, n.saturating_sub(1)).unwrap_or(0.0),
    ]
}

fn mat_mul(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn transform_pt(x: f64, y: f64, m: [f64; 6]) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

pub fn analyze_page_layout_and_tables(
    page_number: usize,
    media_box: [f64; 4],
    spans: Vec<PositionedSpan>,
    rulings: &[RulingSegment],
    elapsed_ms: u64,
    review_flags: &mut Vec<ReviewFlag>,
) -> (StructuredPage, Vec<ExtractedTable>) {
    let page_w = (media_box[2] - media_box[0]).abs().max(1.0);
    let page_h = (media_box[3] - media_box[1]).abs().max(1.0);

    let column_count = estimate_columns_fast(&spans, page_w);
    let lines = group_spans_into_lines(&spans, page_w, column_count);
    let tables = detect_tables_on_page(page_number, page_w, page_h, &spans, rulings, review_flags);

    let mut total_chars = 0usize;
    let mut unknown_chars = 0usize;
    let mut hangul_chars = 0usize;
    let mut latin_chars = 0usize;
    let mut numeric_chars = 0usize;

    for sp in &spans {
        unknown_chars += sp.unknown_chars;
        for ch in sp.text.chars() {
            if ch.is_whitespace() {
                continue;
            }
            total_chars += 1;
            if is_hangul(ch) {
                hangul_chars += 1;
            } else if ch.is_ascii_alphabetic() {
                latin_chars += 1;
            } else if ch.is_ascii_digit() {
                numeric_chars += 1;
            }
        }
    }

    let denom = total_chars.max(1) as f64;
    let unknown_ratio = round4((unknown_chars as f64 / denom).clamp(0.0, 1.0));
    let hangul_ratio = round4((hangul_chars as f64 / denom).clamp(0.0, 1.0));
    let latin_ratio = round4((latin_chars as f64 / denom).clamp(0.0, 1.0));
    let numeric_ratio = round4((numeric_chars as f64 / denom).clamp(0.0, 1.0));

    let mut blocks = Vec::new();
    let mut text_lines = Vec::new();
    for (idx, ln) in lines.iter().enumerate() {
        let trimmed = ln.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        text_lines.push(trimmed.to_string());
        let kind = if ln.max_font_size >= 15.0 && trimmed.chars().count() <= 120 {
            String::from("heading")
        } else {
            String::from("paragraph")
        };
        blocks.push(ExtractedBlock {
            id: format!("p{page_number}-b{}", idx + 1),
            page: page_number,
            kind,
            text: trimmed.to_string(),
            bbox: BoundingBox::from_page_points(ln.x0, ln.y0, ln.x1, ln.y1, page_w, page_h),
            source_route: PageExtractionRoute::NativeText,
            confidence: round4((1.0 - unknown_ratio * 0.85).clamp(0.15, 0.99)),
        });
    }

    let page_text = text_lines.join("\n");
    let char_count = page_text.chars().count();
    let needs_ocr_fallback = char_count < 16 || unknown_ratio >= 0.15;

    if char_count == 0 {
        review_flags.push(ReviewFlag {
            id: format!("rev-p{page_number}-empty"),
            page: page_number,
            code: String::from("blank_or_scanned_page"),
            severity: String::from("medium"),
            message: format!(
                "Page {page_number} has no native text operators; OCR fallback is required."
            ),
            bbox: None,
        });
    } else if unknown_ratio >= 0.15 {
        review_flags.push(ReviewFlag {
            id: format!("rev-p{page_number}-glyph"),
            page: page_number,
            code: String::from("high_unknown_glyph_ratio"),
            severity: String::from("high"),
            message: format!(
                "Page {page_number} has {:.1}% unmapped glyphs; routed for OCR verification.",
                unknown_ratio * 100.0
            ),
            bbox: None,
        });
    }

    let reading_order_score = if lines.is_empty() {
        0.0
    } else {
        round4((0.96 - (column_count.saturating_sub(1) as f64) * 0.04).clamp(0.75, 0.99))
    };

    let page = StructuredPage {
        page_number,
        width: round4(page_w),
        height: round4(page_h),
        column_count,
        route: if needs_ocr_fallback {
            PageExtractionRoute::OcrFallback
        } else {
            PageExtractionRoute::NativeText
        },
        line_count: text_lines.len(),
        char_count,
        unknown_glyph_ratio: unknown_ratio,
        hangul_ratio,
        latin_ratio,
        numeric_ratio,
        reading_order_score,
        needs_ocr_fallback,
        elapsed_ms,
        preview_data_url: None,
        text: page_text,
        blocks,
    };

    (page, tables)
}

fn estimate_columns_fast(spans: &[PositionedSpan], page_w: f64) -> usize {
    if spans.len() < 8 {
        return 1;
    }
    let mut bins = [0usize; 32];
    for sp in spans {
        let mid_x = ((sp.x0 + sp.x1) * 0.5 / page_w).clamp(0.0, 0.999);
        let b = (mid_x * 32.0) as usize;
        if let Some(slot) = bins.get_mut(b) {
            *slot += 1;
        }
    }
    let left_mass: usize = bins[2..14].iter().sum();
    let mid_gutter: usize = bins[14..18].iter().sum();
    let right_mass: usize = bins[18..30].iter().sum();
    if left_mass >= 4 && right_mass >= 4 && mid_gutter == 0 {
        return 2;
    }
    let c1: usize = bins[1..10].iter().sum();
    let g1: usize = bins[10..12].iter().sum();
    let c2: usize = bins[12..20].iter().sum();
    let g2: usize = bins[20..22].iter().sum();
    let c3: usize = bins[22..31].iter().sum();
    if c1 >= 3 && c2 >= 3 && c3 >= 3 && g1 == 0 && g2 == 0 {
        return 3;
    }
    1
}

struct GroupedLine {
    text: String,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    max_font_size: f64,
}

fn group_spans_into_lines(
    spans: &[PositionedSpan],
    page_w: f64,
    column_count: usize,
) -> Vec<GroupedLine> {
    if spans.is_empty() {
        return Vec::new();
    }
    let mut indexed: Vec<(usize, &PositionedSpan)> = spans
        .iter()
        .map(|s| {
            let col = if column_count >= 2 {
                let cx = ((s.x0 + s.x1) * 0.5 / page_w).clamp(0.0, 0.999);
                (cx * column_count as f64) as usize
            } else {
                0
            };
            (col, s)
        })
        .collect();

    indexed.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.y0.total_cmp(&a.1.y0))
            .then_with(|| a.1.x0.total_cmp(&b.1.x0))
    });

    let mut lines: Vec<GroupedLine> = Vec::new();
    for (col, sp) in indexed {
        let y_tol = (sp.font_size * 0.45).clamp(2.5, 8.0);
        let merged = if let Some(last) = lines.last_mut() {
            let same_col = if column_count >= 2 {
                let last_col = (((last.x0 + last.x1) * 0.5 / page_w).clamp(0.0, 0.999)
                    * column_count as f64) as usize;
                last_col == col
            } else {
                true
            };
            if same_col && (last.y0 - sp.y0).abs() <= y_tol {
                let gap = sp.x0 - last.x1;
                if gap > sp.font_size * 0.18 && !last.text.ends_with(' ') && !sp.text.starts_with(' ')
                {
                    last.text.push(' ');
                }
                last.text.push_str(&sp.text);
                last.x0 = last.x0.min(sp.x0);
                last.y0 = last.y0.min(sp.y0);
                last.x1 = last.x1.max(sp.x1);
                last.y1 = last.y1.max(sp.y1);
                last.max_font_size = last.max_font_size.max(sp.font_size);
                true
            } else {
                false
            }
        } else {
            false
        };
        if !merged {
            lines.push(GroupedLine {
                text: sp.text.clone(),
                x0: sp.x0,
                y0: sp.y0,
                x1: sp.x1,
                y1: sp.y1,
                max_font_size: sp.font_size,
            });
        }
    }
    lines
}

type CellBox = (f64, f64, f64, f64, String);
type CellRow = (f64, Vec<CellBox>);
type LogicalCell = (usize, f64, f64, f64, f64, String);

fn detect_tables_on_page(
    page_number: usize,
    page_w: f64,
    page_h: f64,
    spans: &[PositionedSpan],
    rulings: &[RulingSegment],
    review_flags: &mut Vec<ReviewFlag>,
) -> Vec<ExtractedTable> {
    if spans.len() < 4 {
        return Vec::new();
    }
    let mut sorted: Vec<&PositionedSpan> = spans.iter().collect();
    sorted.sort_by(|a, b| b.y0.total_cmp(&a.y0).then_with(|| a.x0.total_cmp(&b.x0)));

    let mut rows: Vec<Vec<&PositionedSpan>> = Vec::new();
    for sp in sorted {
        let y_tol = (sp.font_size * 0.45).clamp(2.5, 7.0);
        if let Some(last_row) = rows.last_mut() {
            if let Some(first) = last_row.first() {
                if (first.y0 - sp.y0).abs() <= y_tol {
                    last_row.push(sp);
                    continue;
                }
            }
        }
        rows.push(vec![sp]);
    }

    let mut cell_rows: Vec<CellRow> = Vec::new();
    for row in rows {
        let mut cells: Vec<CellBox> = Vec::new();
        for sp in row {
            let trimmed = sp.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(prev) = cells.last_mut() {
                let gap = sp.x0 - prev.2;
                if gap <= (sp.font_size * 1.15).max(10.0) {
                    if gap > sp.font_size * 0.15 && !prev.4.ends_with(' ') {
                        prev.4.push(' ');
                    }
                    prev.4.push_str(trimmed);
                    prev.2 = prev.2.max(sp.x1);
                    prev.1 = prev.1.min(sp.y0);
                    prev.3 = prev.3.max(sp.y1);
                    continue;
                }
            }
            cells.push((sp.x0, sp.y0, sp.x1, sp.y1, trimmed.to_string()));
        }
        if !cells.is_empty() {
            let avg_y = cells.iter().map(|c| c.1).sum::<f64>() / cells.len() as f64;
            cell_rows.push((avg_y, cells));
        }
    }

    let mut tables = Vec::new();
    let mut i = 0usize;
    while i < cell_rows.len() {
        if cell_rows[i].1.len() < 2 {
            i += 1;
            continue;
        }
        let start = i;
        while i < cell_rows.len() && cell_rows[i].1.len() >= 2 {
            if i > start {
                let dy = (cell_rows[i - 1].0 - cell_rows[i].0).abs();
                if dy > 42.0 {
                    break;
                }
            }
            i += 1;
        }
        let slice = &cell_rows[start..i];
        if slice.len() >= 2 {
            if let Some(tbl) = build_verified_table(
                page_number,
                tables.len() + 1,
                page_w,
                page_h,
                slice,
                rulings,
                review_flags,
            ) {
                tables.push(tbl);
            }
        }
    }
    tables
}

fn build_verified_table(
    page_number: usize,
    table_idx: usize,
    page_w: f64,
    page_h: f64,
    rows: &[CellRow],
    rulings: &[RulingSegment],
    review_flags: &mut Vec<ReviewFlag>,
) -> Option<ExtractedTable> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut x_anchors: Vec<f64> = Vec::new();
    for (_, cells) in rows {
        for (x0, y0, x1, y1, _) in cells {
            min_x = min_x.min(*x0);
            min_y = min_y.min(*y0);
            max_x = max_x.max(*x1);
            max_y = max_y.max(*y1);
            if !x_anchors.iter().any(|ax| (ax - *x0).abs() <= 18.0) {
                x_anchors.push(*x0);
            }
        }
    }
    x_anchors.sort_by(|a, b| a.total_cmp(b));
    let col_count = x_anchors.len();
    let row_count = rows.len();
    if col_count < 2 || row_count < 2 || col_count > 24 {
        return None;
    }

    let ruling_support = rulings
        .iter()
        .filter(|r| {
            r.x1 >= min_x - 16.0
                && r.x0 <= max_x + 16.0
                && r.y1 >= min_y - 16.0
                && r.y0 <= max_y + 16.0
        })
        .count();

    let header_word_3plus = rows
        .first()
        .map(|(_, cells)| {
            cells
                .iter()
                .filter(|(_, _, _, _, txt)| {
                    txt.chars()
                        .filter(|c| c.is_alphabetic() || is_hangul(*c))
                        .count()
                        >= 3
                })
                .count()
        })
        .unwrap_or(0);
    if ruling_support <= 2 && header_word_3plus < 2 && row_count <= 3 {
        return None;
    }

    // Merge wrapped continuation rows (e.g., multiline cell wrapping where col 0 is empty and dy is small)
    // and classify multi-row headers (top consecutive non-numeric text rows).
    let mut logical_rows: Vec<Vec<LogicalCell>> = Vec::new();
    for (ri, (row_y, cells)) in rows.iter().enumerate() {
        let mut mapped_cells = Vec::new();
        for (x0, y0, x1, y1, txt) in cells {
            let mut best_col = 0usize;
            let mut best_dist = f64::INFINITY;
            for (ci, ax) in x_anchors.iter().enumerate() {
                let d = (x0 - ax).abs();
                if d < best_dist {
                    best_dist = d;
                    best_col = ci;
                }
            }
            mapped_cells.push((best_col, *x0, *y0, *x1, *y1, txt.clone()));
        }
        let is_wrapped_cont = ri > 0
            && mapped_cells.len() < col_count
            && !mapped_cells.iter().any(|c| c.0 == 0)
            && rows
                .get(ri - 1)
                .is_some_and(|(prev_y, _)| (prev_y - row_y).abs() <= 15.0)
            && mapped_cells
                .iter()
                .all(|c| classify_cell_type(&c.5) == CellType::Text);
        if is_wrapped_cont {
            if let Some(prev_row) = logical_rows.last_mut() {
                for (col, x0, y0, x1, y1, txt) in mapped_cells {
                    if let Some(existing) = prev_row.iter_mut().find(|c| c.0 == col) {
                        existing.5.push(' ');
                        existing.5.push_str(&txt);
                        existing.1 = existing.1.min(x0);
                        existing.2 = existing.2.min(y0);
                        existing.3 = existing.3.max(x1);
                        existing.4 = existing.4.max(y1);
                    } else {
                        prev_row.push((col, x0, y0, x1, y1, txt));
                    }
                }
                continue;
            }
        }
        logical_rows.push(mapped_cells);
    }

    let row_count = logical_rows.len();
    let header_row_limit = if row_count >= 3
        && logical_rows
            .get(1)
            .is_some_and(|r| r.iter().all(|c| classify_cell_type(&c.5) == CellType::Text))
        && logical_rows
            .get(2)
            .is_some_and(|r| r.iter().any(|c| matches!(classify_cell_type(&c.5), CellType::Number | CellType::Percent | CellType::CountPercent)))
    {
        2
    } else {
        1
    };

    let mut extracted_cells = Vec::new();
    let mut non_empty = 0usize;
    let mut align_err_sum = 0.0_f64;

    for (ri, cells) in logical_rows.iter().enumerate() {
        for (best_col, x0, y0, x1, y1, txt) in cells {
            let ax = x_anchors.get(*best_col).copied().unwrap_or(*x0);
            align_err_sum += ((x0 - ax).abs() / page_w).clamp(0.0, 1.0);
            let ctype = classify_cell_type(txt);
            if ctype != CellType::Empty {
                non_empty += 1;
            }
            // Detect horizontal colspan when a header cell spans across subsequent column anchors.
            let mut col_span = 1usize;
            if ri < header_row_limit {
                for next_c in (*best_col + 1)..col_count {
                    if let Some(&next_ax) = x_anchors.get(next_c) {
                        let occupied = cells.iter().any(|c| c.0 == next_c);
                        if !occupied && *x1 > next_ax + 8.0 {
                            col_span += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            extracted_cells.push(ExtractedTableCell {
                row_index: ri,
                column_index: *best_col,
                row_span: 1,
                col_span,
                is_header: ri < header_row_limit,
                text: txt.clone(),
                cell_type: ctype,
                bbox: BoundingBox::from_page_points(*x0, *y0, *x1, *y1, page_w, page_h),
            });
        }
    }

    let total_slots = (row_count * col_count).max(1);
    let fill_ratio = round4((non_empty as f64 / total_slots as f64).clamp(0.0, 1.0));
    let mean_align_err = align_err_sum / non_empty.max(1) as f64;
    let alignment_homogeneity = round4((1.0 - mean_align_err * 8.0).clamp(0.0, 1.0));
    let ruling_bonus = if ruling_support >= 3 {
        0.18
    } else if ruling_support >= 1 {
        0.09
    } else {
        0.0
    };
    let confidence = round4(
        (0.45 * fill_ratio + 0.37 * alignment_homogeneity + ruling_bonus).clamp(0.0, 0.99),
    );
    let needs_review = confidence < 0.68 || fill_ratio < 0.55;
    let bbox = BoundingBox::from_page_points(min_x, min_y, max_x, max_y, page_w, page_h);

    if needs_review {
        review_flags.push(ReviewFlag {
            id: format!("rev-p{page_number}-t{table_idx}"),
            page: page_number,
            code: String::from("low_confidence_table"),
            severity: String::from("medium"),
            message: format!(
                "Table {table_idx} on page {page_number} has confidence {:.2} (fill {:.0}%); inspect cells.",
                confidence,
                fill_ratio * 100.0
            ),
            bbox: Some(bbox.clone()),
        });
    }

    Some(ExtractedTable {
        id: format!("p{page_number}-t{table_idx}"),
        page: page_number,
        row_count,
        column_count: col_count,
        fill_ratio,
        ruling_support,
        alignment_homogeneity,
        confidence,
        needs_review,
        bbox,
        cells: extracted_cells,
    })
}

#[must_use]
pub fn classify_cell_type(raw: &str) -> CellType {
    let t = raw.trim();
    if t.is_empty() || t == "-" || t == "—" {
        return CellType::Empty;
    }
    if t.contains('(') && t.contains("%)") {
        return CellType::CountPercent;
    }
    if t.ends_with('%')
        && t.trim_end_matches('%')
            .trim()
            .replace([',', '+'], "")
            .parse::<f64>()
            .is_ok()
    {
        return CellType::Percent;
    }
    if (t.contains("..") || t.contains('–') || t.contains('~') || t.contains(" - "))
        && t.chars().any(|c| c.is_ascii_digit())
    {
        return CellType::Interval;
    }
    let mut num_slice = t.trim_start_matches(['$', '€', '£', '¥', '₩', '+', '-']);
    for suf in ["GiB", "MiB", "KB", "MB", "GB", "ms", "s"] {
        if let Some(stripped) = num_slice.strip_suffix(suf) {
            num_slice = stripped;
            break;
        }
    }
    let clean_num = num_slice.replace(',', "");
    if !clean_num.is_empty() && clean_num.parse::<f64>().is_ok() {
        return CellType::Number;
    }
    CellType::Text
}

#[must_use]
pub fn is_hangul(ch: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&ch) || ('\u{3131}'..='\u{318E}').contains(&ch)
}

pub fn extract_fonts_from_resources(
    doc: &crate::pdf_core::PdfDocument,
    res_dict: &BTreeMap<String, PdfVal>,
    unsupported_filters: &mut Vec<String>,
) -> BTreeMap<String, FontMapper> {
    let mut out = BTreeMap::new();
    let Some(font_val) = res_dict.get("Font") else {
        return out;
    };
    let Some(font_map) = doc.resolve_dict(font_val) else {
        return out;
    };
    for (fname, fref) in font_map {
        if let Some(fdict) = doc.resolve_dict(&fref) {
            out.insert(
                fname,
                FontMapper::from_font_dict(doc, &fdict, unsupported_filters),
            );
        }
    }
    out
}

pub fn extract_page_fonts(
    doc: &crate::pdf_core::PdfDocument,
    page: &crate::pdf_core::PdfPageRef,
    unsupported_filters: &mut Vec<String>,
) -> BTreeMap<String, FontMapper> {
    let res = page
        .dict
        .get("Resources")
        .and_then(|v| doc.resolve_dict(v))
        .or_else(|| page.inherited_resources.clone());
    let Some(res_dict) = res else {
        return BTreeMap::new();
    };
    extract_fonts_from_resources(doc, &res_dict, unsupported_filters)
}

pub fn collect_page_content_bytes(
    doc: &crate::pdf_core::PdfDocument,
    page: &crate::pdf_core::PdfPageRef,
    unsupported_filters: &mut Vec<String>,
) -> Vec<u8> {
    let Some(contents) = page.dict.get("Contents") else {
        return Vec::new();
    };
    match doc.resolve(contents) {
        PdfVal::Stream { dict, data } => {
            crate::pdf_core::decode_stream(dict, data, unsupported_filters).unwrap_or_default()
        }
        PdfVal::Array(arr) => {
            let mut combined = Vec::new();
            for item in arr {
                if let Ok(part) = doc.decode_stream_val(item, unsupported_filters) {
                    combined.extend_from_slice(&part);
                    combined.push(b'\n');
                }
            }
            combined
        }
        _ => Vec::new(),
    }
}
