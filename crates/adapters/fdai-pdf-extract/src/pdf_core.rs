// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust PDF core parser (zero copyleft dependencies, bounded memory/stream limits).
//!
//! Supports classic `xref`, `XRef` streams, `/ObjStm` compressed object streams,
//! `FlateDecode`, `ASCII85Decode`, `ASCIIHexDecode`, `LZWDecode`, PNG predictors,
//! and explicit `/Encrypt` / unsupported filter detection.

use flate2::read::ZlibDecoder;
use std::collections::BTreeMap;
use std::io::Read;

pub const MAX_PDF_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_INFLATED_STREAM_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_INDIRECT_OBJECTS: usize = 100_000;
pub const MAX_PAGES_DEFAULT: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum PdfVal {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Name(String),
    Str(Vec<u8>),
    Array(Vec<PdfVal>),
    Dict(BTreeMap<String, PdfVal>),
    Ref(u32, u16),
    Stream {
        dict: BTreeMap<String, PdfVal>,
        data: Vec<u8>,
    },
}

impl PdfVal {
    #[must_use]
    pub fn as_dict(&self) -> Option<&BTreeMap<String, PdfVal>> {
        match self {
            Self::Dict(d) | Self::Stream { dict: d, .. } => Some(d),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_array(&self) -> Option<&[PdfVal]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_name(&self) -> Option<&str> {
        match self {
            Self::Name(s) => Some(s.as_str()),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Real(v) => Some(*v as i64),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Real(v) => Some(*v),
            Self::Int(v) => Some(*v as f64),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_ref(&self) -> Option<(u32, u16)> {
        match self {
            Self::Ref(num, gen_num) => Some((*num, *gen_num)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PdfPageRef {
    pub page_number: usize,
    pub object_id: Option<(u32, u16)>,
    pub media_box: [f64; 4],
    pub dict: BTreeMap<String, PdfVal>,
    pub inherited_resources: Option<BTreeMap<String, PdfVal>>,
}

#[derive(Clone, Debug)]
pub struct PdfDocument {
    pub version: String,
    pub encrypted: bool,
    pub unsupported_filters: Vec<String>,
    pub objects: BTreeMap<u32, PdfVal>,
    pub trailer: BTreeMap<String, PdfVal>,
    pub pages: Vec<PdfPageRef>,
}

impl PdfDocument {
    pub fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() < 8 || !raw.starts_with(b"%PDF-") {
            return Err("invalid PDF header (%PDF- required)");
        }
        if raw.len() > MAX_PDF_BYTES {
            return Err("PDF payload exceeds 32 MiB safety bound");
        }
        let version = raw
            .get(5..8)
            .map(|b| String::from_utf8_lossy(b).trim().to_string())
            .unwrap_or_else(|| String::from("1.4"));

        let mut objects: BTreeMap<u32, PdfVal> = BTreeMap::new();
        let mut trailer: BTreeMap<String, PdfVal> = BTreeMap::new();
        let mut unsupported_filters: Vec<String> = Vec::new();

        scan_indirect_objects(raw, &mut objects, &mut trailer);

        // Expand /ObjStm compressed object streams so hidden objects are accessible.
        let objstm_ids: Vec<u32> = objects
            .iter()
            .filter_map(|(id, val)| {
                let d = val.as_dict()?;
                if d.get("Type").and_then(PdfVal::as_name) == Some("ObjStm") {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();

        for oid in objstm_ids {
            if let Some(PdfVal::Stream { dict, data }) = objects.get(&oid).cloned() {
                if let Ok(decoded) = decode_stream(&dict, &data, &mut unsupported_filters) {
                    expand_objstm(&dict, &decoded, &mut objects);
                }
            }
        }

        // Check XRef stream dict as trailer fallback when classic trailer is absent.
        if !trailer.contains_key("Root") {
            for val in objects.values() {
                if let Some(d) = val.as_dict() {
                    if d.get("Type").and_then(PdfVal::as_name) == Some("XRef")
                        && d.get("Root").is_some()
                    {
                        for (k, v) in d {
                            trailer.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                        break;
                    }
                }
            }
        }

        let encrypted = trailer.contains_key("Encrypt")
            || raw.windows(8).any(|w| w == b"/Encrypt");

        let mut doc = Self {
            version,
            encrypted,
            unsupported_filters,
            objects,
            trailer,
            pages: Vec::new(),
        };
        doc.pages = doc.collect_pages();
        Ok(doc)
    }

    #[must_use]
    pub fn resolve<'a>(&'a self, val: &'a PdfVal) -> &'a PdfVal {
        let mut current = val;
        for _ in 0..8 {
            match current {
                PdfVal::Ref(num, _) => match self.objects.get(num) {
                    Some(next) => current = next,
                    None => return current,
                },
                _ => return current,
            }
        }
        current
    }

    #[must_use]
    pub fn resolve_dict(&self, val: &PdfVal) -> Option<BTreeMap<String, PdfVal>> {
        self.resolve(val).as_dict().cloned()
    }

    pub fn decode_stream_val(
        &self,
        val: &PdfVal,
        unsupported_filters: &mut Vec<String>,
    ) -> Result<Vec<u8>, &'static str> {
        match self.resolve(val) {
            PdfVal::Stream { dict, data } => decode_stream(dict, data, unsupported_filters),
            _ => Err("value is not a PDF stream"),
        }
    }

    fn collect_pages(&self) -> Vec<PdfPageRef> {
        let mut pages = Vec::new();
        let root_ref = self.trailer.get("Root").and_then(PdfVal::as_ref).or_else(|| {
            self.objects.iter().find_map(|(id, v)| {
                let d = v.as_dict()?;
                if d.get("Type").and_then(PdfVal::as_name) == Some("Catalog") {
                    Some((*id, 0))
                } else {
                    None
                }
            })
        });

        if let Some((root_id, _)) = root_ref {
            if let Some(catalog) = self.objects.get(&root_id).and_then(PdfVal::as_dict) {
                if let Some(pages_val) = catalog.get("Pages") {
                    let mut visited = Vec::new();
                    self.walk_page_tree(
                        pages_val,
                        [0.0, 0.0, 612.0, 792.0],
                        None,
                        &mut visited,
                        &mut pages,
                    );
                }
            }
        }

        // Fallback: if page tree walk yielded nothing, collect indirect /Type /Page objects in id order.
        if pages.is_empty() {
            for (id, val) in &self.objects {
                if pages.len() >= MAX_PAGES_DEFAULT {
                    break;
                }
                if let Some(d) = val.as_dict() {
                    if d.get("Type").and_then(PdfVal::as_name) == Some("Page") {
                        let mb = extract_box(self, d, "MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
                        pages.push(PdfPageRef {
                            page_number: pages.len() + 1,
                            object_id: Some((*id, 0)),
                            media_box: mb,
                            dict: d.clone(),
                            inherited_resources: None,
                        });
                    }
                }
            }
        }
        pages
    }

    fn walk_page_tree(
        &self,
        node_val: &PdfVal,
        inherited_box: [f64; 4],
        inherited_res: Option<BTreeMap<String, PdfVal>>,
        visited: &mut Vec<u32>,
        out: &mut Vec<PdfPageRef>,
    ) {
        if out.len() >= MAX_PAGES_DEFAULT {
            return;
        }
        let obj_id = node_val.as_ref();
        if let Some((num, _)) = obj_id {
            if visited.contains(&num) {
                return;
            }
            visited.push(num);
        }
        let Some(dict) = self.resolve(node_val).as_dict() else {
            return;
        };
        let current_box = extract_box(self, dict, "CropBox")
            .or_else(|| extract_box(self, dict, "MediaBox"))
            .unwrap_or(inherited_box);
        let current_res = dict
            .get("Resources")
            .and_then(|v| self.resolve_dict(v))
            .or(inherited_res);

        let kind = dict.get("Type").and_then(PdfVal::as_name);
        if kind == Some("Page") || (!dict.contains_key("Kids") && dict.contains_key("Contents")) {
            out.push(PdfPageRef {
                page_number: out.len() + 1,
                object_id: obj_id,
                media_box: current_box,
                dict: dict.clone(),
                inherited_resources: current_res,
            });
            return;
        }
        if let Some(kids_val) = dict.get("Kids") {
            if let Some(kids) = self.resolve(kids_val).as_array() {
                for kid in kids {
                    self.walk_page_tree(kid, current_box, current_res.clone(), visited, out);
                    if out.len() >= MAX_PAGES_DEFAULT {
                        break;
                    }
                }
            }
        }
    }
}

fn extract_box(doc: &PdfDocument, dict: &BTreeMap<String, PdfVal>, key: &str) -> Option<[f64; 4]> {
    let arr = dict.get(key).and_then(|v| doc.resolve(v).as_array())?;
    if arr.len() < 4 {
        return None;
    }
    let x0 = arr.first()?.as_f64()?;
    let y0 = arr.get(1)?.as_f64()?;
    let x1 = arr.get(2)?.as_f64()?;
    let y1 = arr.get(3)?.as_f64()?;
    let w = (x1 - x0).abs();
    let h = (y1 - y0).abs();
    if w > 1.0 && h > 1.0 {
        Some([x0, y0, x1, y1])
    } else {
        None
    }
}

fn scan_indirect_objects(
    raw: &[u8],
    objects: &mut BTreeMap<u32, PdfVal>,
    trailer: &mut BTreeMap<String, PdfVal>,
) {
    let mut pos = 0usize;
    let len = raw.len();
    while pos < len && objects.len() < MAX_INDIRECT_OBJECTS {
        skip_ws_and_comments(raw, &mut pos);
        if pos >= len {
            break;
        }
        if raw[pos..].starts_with(b"trailer")
            && raw
                .get(pos + 7)
                .is_none_or(|b| b.is_ascii_whitespace() || *b == b'<')
        {
            pos += 7;
            skip_ws_and_comments(raw, &mut pos);
            if let Some(PdfVal::Dict(d)) = parse_value(raw, &mut pos, 0) {
                for (k, v) in d {
                    trailer.insert(k, v);
                }
            }
            continue;
        }

        // Check for `<int> <int> obj` header.
        let save = pos;
        if let Some((obj_num, next_pos)) = try_parse_obj_header(raw, pos) {
            pos = next_pos;
            if let Some(val) = parse_value(raw, &mut pos, 0) {
                let final_val = match val {
                    PdfVal::Dict(dict) => {
                        let before_stream = pos;
                        skip_ws_and_comments(raw, &mut pos);
                        if raw[pos..].starts_with(b"stream")
                            && raw
                                .get(pos + 6)
                                .is_some_and(|b| *b == b'\r' || *b == b'\n')
                        {
                            pos += 6;
                            if raw.get(pos) == Some(&b'\r') {
                                pos += 1;
                            }
                            if raw.get(pos) == Some(&b'\n') {
                                pos += 1;
                            }
                            let stream_start = pos;
                            let declared_len = dict
                                .get("Length")
                                .and_then(PdfVal::as_i64)
                                .and_then(|v| usize::try_from(v).ok());
                            let stream_end = find_stream_end(raw, stream_start, declared_len);
                            let data = raw
                                .get(stream_start..stream_end)
                                .map(|s| s.to_vec())
                                .unwrap_or_default();
                            pos = stream_end;
                            if let Some(rel) = find_bytes(&raw[pos..], b"endstream") {
                                pos += rel + 9;
                            }
                            PdfVal::Stream { dict, data }
                        } else {
                            pos = before_stream;
                            PdfVal::Dict(dict)
                        }
                    }
                    other => other,
                };
                objects.insert(obj_num, final_val);
                if let Some(rel) = find_bytes(&raw[pos..], b"endobj") {
                    pos += rel + 6;
                    continue;
                }
            } else {
                pos = save + 1;
            }
        } else {
            // Advance to next newline or delimiter quickly.
            if let Some(nl) = raw[pos..].iter().position(|b| *b == b'\n' || *b == b'\r') {
                pos += nl + 1;
            } else {
                break;
            }
        }
    }
}

fn find_stream_end(raw: &[u8], start: usize, declared_len: Option<usize>) -> usize {
    if let Some(dlen) = declared_len {
        if let Some(end) = start.checked_add(dlen) {
            if end <= raw.len() {
                let mut probe = end;
                while raw.get(probe).is_some_and(|b| *b == b'\r' || *b == b'\n' || *b == b' ') {
                    probe += 1;
                }
                if raw.get(probe..probe + 9) == Some(b"endstream") {
                    return end;
                }
            }
        }
    }
    if let Some(rel) = find_bytes(&raw[start..], b"endstream") {
        let mut end = start + rel;
        if end > start && raw.get(end - 1) == Some(&b'\n') {
            end -= 1;
        }
        if end > start && raw.get(end - 1) == Some(&b'\r') {
            end -= 1;
        }
        end
    } else {
        raw.len()
    }
}

fn expand_objstm(
    dict: &BTreeMap<String, PdfVal>,
    decoded: &[u8],
    objects: &mut BTreeMap<u32, PdfVal>,
) {
    let Some(n_objs) = dict
        .get("N")
        .and_then(PdfVal::as_i64)
        .and_then(|v| usize::try_from(v).ok())
    else {
        return;
    };
    let Some(first) = dict
        .get("First")
        .and_then(PdfVal::as_i64)
        .and_then(|v| usize::try_from(v).ok())
    else {
        return;
    };
    if first > decoded.len() || n_objs == 0 || n_objs > 10_000 {
        return;
    }
    let header_str = String::from_utf8_lossy(&decoded[..first]);
    let nums: Vec<usize> = header_str
        .split_whitespace()
        .filter_map(|s| s.parse::<usize>().ok())
        .collect();
    let pairs = (nums.len() / 2).min(n_objs);
    for i in 0..pairs {
        let Some(&oid_usize) = nums.get(i * 2) else {
            break;
        };
        let Some(&rel_off) = nums.get(i * 2 + 1) else {
            break;
        };
        let Ok(oid) = u32::try_from(oid_usize) else {
            continue;
        };
        let Some(mut p) = first.checked_add(rel_off) else {
            continue;
        };
        if p >= decoded.len() {
            continue;
        }
        if let Some(val) = parse_value(decoded, &mut p, 0) {
            objects.entry(oid).or_insert(val);
        }
    }
}

fn try_parse_obj_header(raw: &[u8], start: usize) -> Option<(u32, usize)> {
    let mut p = start;
    let obj_num = parse_u32_token(raw, &mut p)?;
    skip_inline_ws(raw, &mut p);
    let _gen_num = parse_u32_token(raw, &mut p)?;
    skip_inline_ws(raw, &mut p);
    if raw.get(p..p + 3) == Some(b"obj")
        && raw
            .get(p + 3)
            .is_none_or(|b| is_pdf_delim_or_ws(*b))
    {
        Some((obj_num, p + 3))
    } else {
        None
    }
}

fn parse_u32_token(raw: &[u8], pos: &mut usize) -> Option<u32> {
    let start = *pos;
    while raw.get(*pos).is_some_and(u8::is_ascii_digit) {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    std::str::from_utf8(raw.get(start..*pos)?).ok()?.parse::<u32>().ok()
}

fn skip_inline_ws(raw: &[u8], pos: &mut usize) {
    while raw.get(*pos).is_some_and(|b| *b == b' ' || *b == b'\t') {
        *pos += 1;
    }
}

pub(crate) fn skip_ws_and_comments(raw: &[u8], pos: &mut usize) {
    while *pos < raw.len() {
        let b = raw[*pos];
        if b.is_ascii_whitespace() || b == 0 {
            *pos += 1;
        } else if b == b'%' {
            while *pos < raw.len() && raw[*pos] != b'\n' && raw[*pos] != b'\r' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
}

fn is_pdf_delim_or_ws(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

pub(crate) fn parse_value(raw: &[u8], pos: &mut usize, depth: usize) -> Option<PdfVal> {
    if depth > 24 {
        return None;
    }
    skip_ws_and_comments(raw, pos);
    let b = *raw.get(*pos)?;

    // Dictionary `<< ... >>` or Hex string `< ... >`
    if b == b'<' {
        if raw.get(*pos + 1) == Some(&b'<') {
            *pos += 2;
            let mut dict = BTreeMap::new();
            loop {
                skip_ws_and_comments(raw, pos);
                if *pos >= raw.len() {
                    break;
                }
                if raw.get(*pos) == Some(&b'>') && raw.get(*pos + 1) == Some(&b'>') {
                    *pos += 2;
                    break;
                }
                let Some(PdfVal::Name(key)) = parse_value(raw, pos, depth + 1) else {
                    *pos += 1;
                    continue;
                };
                if let Some(val) = parse_value(raw, pos, depth + 1) {
                    dict.insert(key, val);
                } else {
                    break;
                }
            }
            return Some(PdfVal::Dict(dict));
        }
        return Some(PdfVal::Str(parse_hex_string(raw, pos)));
    }

    // Literal string `( ... )`
    if b == b'(' {
        return Some(PdfVal::Str(parse_literal_string(raw, pos)));
    }

    // Array `[ ... ]`
    if b == b'[' {
        *pos += 1;
        let mut items = Vec::new();
        loop {
            skip_ws_and_comments(raw, pos);
            if *pos >= raw.len() {
                break;
            }
            if raw[*pos] == b']' {
                *pos += 1;
                break;
            }
            if let Some(item) = parse_value(raw, pos, depth + 1) {
                items.push(item);
            } else {
                *pos += 1;
            }
        }
        return Some(PdfVal::Array(items));
    }

    // Name `/...`
    if b == b'/' {
        *pos += 1;
        let start = *pos;
        while *pos < raw.len() && !is_pdf_delim_or_ws(raw[*pos]) {
            *pos += 1;
        }
        let name = decode_pdf_name(&raw[start..*pos]);
        return Some(PdfVal::Name(name));
    }

    // Numbers or indirect references `N M R`
    if b.is_ascii_digit() || b == b'+' || b == b'-' || b == b'.' {
        let start = *pos;
        *pos += 1;
        while *pos < raw.len() && !is_pdf_delim_or_ws(raw[*pos]) {
            *pos += 1;
        }
        let tok = std::str::from_utf8(&raw[start..*pos]).ok()?;
        if let Ok(iv) = tok.parse::<i64>() {
            // Lookahead for `<gen> R`
            let save = *pos;
            skip_ws_and_comments(raw, pos);
            if let Some(gen_u) = parse_u32_token(raw, pos) {
                skip_ws_and_comments(raw, pos);
                if raw.get(*pos) == Some(&b'R')
                    && raw.get(*pos + 1).is_none_or(|c| is_pdf_delim_or_ws(*c))
                {
                    *pos += 1;
                    if let (Ok(obj_u), Ok(gen16)) = (u32::try_from(iv), u16::try_from(gen_u)) {
                        return Some(PdfVal::Ref(obj_u, gen16));
                    }
                }
            }
            *pos = save;
            return Some(PdfVal::Int(iv));
        }
        if let Ok(fv) = tok.parse::<f64>() {
            return Some(PdfVal::Real(fv));
        }
        return None;
    }

    // Keywords: true, false, null
    let start = *pos;
    while *pos < raw.len() && !is_pdf_delim_or_ws(raw[*pos]) {
        *pos += 1;
    }
    match &raw[start..*pos] {
        b"true" => Some(PdfVal::Bool(true)),
        b"false" => Some(PdfVal::Bool(false)),
        b"null" => Some(PdfVal::Null),
        _ => None,
    }
}

pub(crate) fn parse_literal_string(raw: &[u8], pos: &mut usize) -> Vec<u8> {
    if raw.get(*pos) != Some(&b'(') {
        return Vec::new();
    }
    *pos += 1;
    let mut out = Vec::new();
    let mut depth = 1usize;
    while *pos < raw.len() && depth > 0 {
        let b = raw[*pos];
        *pos += 1;
        if b == b'\\' && *pos < raw.len() {
            let esc = raw[*pos];
            *pos += 1;
            match esc {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0C),
                b'(' => out.push(b'('),
                b')' => out.push(b')'),
                b'\\' => out.push(b'\\'),
                b'\r' => {
                    if raw.get(*pos) == Some(&b'\n') {
                        *pos += 1;
                    }
                }
                b'\n' => {}
                b'0'..=b'7' => {
                    let mut val = u16::from(esc - b'0');
                    for _ in 0..2 {
                        if let Some(&d) = raw.get(*pos) {
                            if (b'0'..=b'7').contains(&d) {
                                val = val * 8 + u16::from(d - b'0');
                                *pos += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    out.push((val & 0xFF) as u8);
                }
                other => out.push(other),
            }
        } else if b == b'(' {
            depth += 1;
            out.push(b);
        } else if b == b')' {
            depth -= 1;
            if depth > 0 {
                out.push(b);
            }
        } else {
            out.push(b);
        }
    }
    out
}

pub(crate) fn parse_hex_string(raw: &[u8], pos: &mut usize) -> Vec<u8> {
    if raw.get(*pos) != Some(&b'<') {
        return Vec::new();
    }
    *pos += 1;
    let mut nibbles = Vec::new();
    while *pos < raw.len() {
        let b = raw[*pos];
        *pos += 1;
        if b == b'>' {
            break;
        }
        if let Some(n) = hex_val(b) {
            nibbles.push(n);
        }
    }
    if nibbles.len() % 2 == 1 {
        nibbles.push(0);
    }
    let mut out = Vec::with_capacity(nibbles.len() / 2);
    for pair in nibbles.as_chunks::<2>().0 {
        out.push((pair[0] << 4) | pair[1]);
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_pdf_name(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn decode_stream(
    dict: &BTreeMap<String, PdfVal>,
    data: &[u8],
    unsupported_filters: &mut Vec<String>,
) -> Result<Vec<u8>, &'static str> {
    let filters = extract_filters(dict);
    if filters.is_empty() {
        return Ok(data.to_vec());
    }
    let mut current = data.to_vec();
    for filter in filters {
        current = match filter.as_str() {
            "FlateDecode" | "Fl" => {
                let inflated = decode_flate_bounded(&current)?;
                apply_predictor_if_configured(dict, inflated)
            }
            "ASCIIHexDecode" | "AHx" => decode_ascii_hex(&current),
            "ASCII85Decode" | "A85" => decode_ascii85(&current)?,
            "LZWDecode" | "LZW" => {
                let decoded = decode_lzw(&current)?;
                apply_predictor_if_configured(dict, decoded)
            }
            other => {
                if !unsupported_filters.iter().any(|f| f == other) {
                    unsupported_filters.push(other.to_string());
                }
                return Err("unsupported PDF stream filter");
            }
        };
    }
    Ok(current)
}

fn extract_filters(dict: &BTreeMap<String, PdfVal>) -> Vec<String> {
    match dict.get("Filter") {
        Some(PdfVal::Name(n)) => vec![n.clone()],
        Some(PdfVal::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_name().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn decode_flate_bounded(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    let mut decoder = ZlibDecoder::new(data).take((MAX_INFLATED_STREAM_BYTES + 1) as u64);
    if decoder.read_to_end(&mut out).is_ok() && !out.is_empty() {
        if out.len() > MAX_INFLATED_STREAM_BYTES {
            return Err("inflated PDF stream exceeded safety bound");
        }
        return Ok(out);
    }
    // Fallback to raw deflate when zlib header is missing.
    out.clear();
    let mut raw_dec =
        flate2::read::DeflateDecoder::new(data).take((MAX_INFLATED_STREAM_BYTES + 1) as u64);
    raw_dec
        .read_to_end(&mut out)
        .map_err(|_| "FlateDecode decompression failed")?;
    if out.len() > MAX_INFLATED_STREAM_BYTES {
        return Err("inflated PDF stream exceeded safety bound");
    }
    Ok(out)
}

fn apply_predictor_if_configured(dict: &BTreeMap<String, PdfVal>, data: Vec<u8>) -> Vec<u8> {
    let Some(parms) = dict.get("DecodeParms").and_then(PdfVal::as_dict) else {
        return data;
    };
    let predictor = parms
        .get("Predictor")
        .and_then(PdfVal::as_i64)
        .unwrap_or(1);
    if predictor < 10 {
        return data;
    }
    let cols = parms
        .get("Columns")
        .and_then(PdfVal::as_i64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(1);
    let colors = parms
        .get("Colors")
        .and_then(PdfVal::as_i64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(1);
    let bpc = parms
        .get("BitsPerComponent")
        .and_then(PdfVal::as_i64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(8);
    let bpp = (colors * bpc).div_ceil(8);
    let row_bytes = (cols * colors * bpc).div_ceil(8);
    if row_bytes == 0 || bpp == 0 {
        return data;
    }
    let stride = row_bytes + 1;
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row_bytes];
    for chunk in data.chunks(stride) {
        if chunk.len() < 2 {
            break;
        }
        let filter_byte = chunk[0];
        let payload = &chunk[1..];
        let mut cur = vec![0u8; payload.len()];
        for i in 0..payload.len() {
            let left = if i >= bpp { cur[i - bpp] } else { 0 };
            let up = prev.get(i).copied().unwrap_or(0);
            let up_left = if i >= bpp {
                prev.get(i - bpp).copied().unwrap_or(0)
            } else {
                0
            };
            cur[i] = match filter_byte {
                0 => payload[i],
                1 => payload[i].wrapping_add(left),
                2 => payload[i].wrapping_add(up),
                3 => payload[i].wrapping_add(((u16::from(left) + u16::from(up)) / 2) as u8),
                4 => payload[i].wrapping_add(paeth(left, up, up_left)),
                _ => payload[i],
            };
        }
        out.extend_from_slice(&cur);
        if cur.len() == row_bytes {
            prev = cur;
        }
    }
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let ia = i32::from(a);
    let ib = i32::from(b);
    let ic = i32::from(c);
    let p = ia + ib - ic;
    let pa = (p - ia).abs();
    let pb = (p - ib).abs();
    let pc = (p - ic).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn decode_ascii_hex(data: &[u8]) -> Vec<u8> {
    let mut nibbles = Vec::new();
    for &b in data {
        if b == b'>' {
            break;
        }
        if let Some(n) = hex_val(b) {
            nibbles.push(n);
        }
    }
    if nibbles.len() % 2 == 1 {
        nibbles.push(0);
    }
    let mut out = Vec::with_capacity(nibbles.len() / 2);
    for pair in nibbles.as_chunks::<2>().0 {
        out.push((pair[0] << 4) | pair[1]);
    }
    out
}

fn decode_ascii85(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    let mut group = [0u32; 5];
    let mut count = 0usize;
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        i += 1;
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'~' {
            break;
        }
        if b == b'z' && count == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        if !(b'!'..=b'u').contains(&b) {
            return Err("invalid ASCII85 byte");
        }
        group[count] = u32::from(b - b'!');
        count += 1;
        if count == 5 {
            let val = group
                .iter()
                .try_fold(0u64, |acc, &d| acc.checked_mul(85)?.checked_add(u64::from(d)))
                .ok_or("ASCII85 overflow")?;
            let val32 = u32::try_from(val).map_err(|_| "ASCII85 u32 overflow")?;
            out.extend_from_slice(&val32.to_be_bytes());
            count = 0;
        }
    }
    if count >= 2 {
        for slot in group.iter_mut().skip(count) {
            *slot = 84;
        }
        let val = group
            .iter()
            .try_fold(0u64, |acc, &d| acc.checked_mul(85)?.checked_add(u64::from(d)))
            .ok_or("ASCII85 tail overflow")?;
        let val32 = u32::try_from(val).map_err(|_| "ASCII85 tail u32 overflow")?;
        let bytes = val32.to_be_bytes();
        out.extend_from_slice(&bytes[..count - 1]);
    }
    Ok(out)
}

fn decode_lzw(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    // PDF LZWDecode (MSB-first, EarlyChange=1 default).
    let mut bit_pos = 0usize;
    let total_bits = data.len() * 8;
    let mut code_size = 9usize;
    let mut table: Vec<Vec<u8>> = (0..=255u8).map(|b| vec![b]).collect();
    table.push(Vec::new()); // 256 = Clear
    table.push(Vec::new()); // 257 = EOD

    let read_code = |bit_pos: &mut usize, size: usize| -> Option<usize> {
        if *bit_pos + size > total_bits {
            return None;
        }
        let mut val = 0usize;
        for _ in 0..size {
            let byte = data[*bit_pos / 8];
            let bit = (byte >> (7 - (*bit_pos % 8))) & 1;
            val = (val << 1) | usize::from(bit);
            *bit_pos += 1;
        }
        Some(val)
    };

    let mut out = Vec::new();
    let mut prev: Option<Vec<u8>> = None;

    while let Some(code) = read_code(&mut bit_pos, code_size) {
        if code == 257 {
            break;
        }
        if code == 256 {
            table.truncate(258);
            code_size = 9;
            prev = None;
            continue;
        }
        let entry = if code < table.len() {
            table[code].clone()
        } else if code == table.len() {
            let Some(p) = &prev else {
                return Err("corrupt LZW stream");
            };
            let mut e = p.clone();
            if let Some(&first) = p.first() {
                e.push(first);
            }
            e
        } else {
            return Err("LZW code out of range");
        };
        if out.len() + entry.len() > MAX_INFLATED_STREAM_BYTES {
            return Err("LZW stream exceeded safety bound");
        }
        out.extend_from_slice(&entry);
        if let Some(p) = prev {
            if table.len() < 4096 {
                let mut combined = p;
                if let Some(&first) = entry.first() {
                    combined.push(first);
                }
                table.push(combined);
                // EarlyChange=1 step-up thresholds
                if table.len() == 511 && code_size < 10 {
                    code_size = 10;
                } else if table.len() == 1023 && code_size < 11 {
                    code_size = 11;
                } else if table.len() == 2047 && code_size < 12 {
                    code_size = 12;
                }
            }
        }
        prev = Some(entry);
    }
    Ok(out)
}
