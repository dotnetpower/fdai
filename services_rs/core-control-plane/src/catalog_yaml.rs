// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Strict parser for the YAML subset used by the repository catalogs.
//!
//! Every construct is either parsed exactly or rejected with its line number, so a catalog value is
//! never dropped or truncated silently. Supported: block mappings and sequences, literal and folded
//! block scalars, plain and quoted scalars that wrap over several lines, flow collections,
//! comments, and an anchor or alias that is the whole value of a block key or item. Merge keys,
//! tags, and multiple documents are rejected.
//!
//! Two deliberate differences from YAML: block scalars never keep their final line break, because
//! catalog text is compared and displayed as trimmed text, and dates stay strings.

use fdai_http_runtime::serde_json::{Map, Number, Value};
use std::collections::HashMap;

const MAX_DEPTH: usize = 64;

pub fn parse(text: &str) -> Result<Value, String> {
    let mut parser = Parser {
        lines: text
            .strip_prefix('\u{feff}')
            .unwrap_or(text)
            .lines()
            .map(str::to_string)
            .collect(),
        idx: 0,
        depth: 0,
        anchors: HashMap::new(),
    };
    parser.skip_blank();
    if parser.current().is_some_and(|line| line.trim_end() == "---") {
        parser.idx += 1;
    }
    let value = parser.node(0)?;
    parser.skip_blank();
    if parser.current().is_some_and(|line| line.trim_end() == "...") {
        parser.idx += 1;
        parser.skip_blank();
    }
    match parser.current() {
        Some(_) => Err(parser.error("unexpected content")),
        None => Ok(value),
    }
}

struct Parser {
    lines: Vec<String>,
    idx: usize,
    depth: usize,
    anchors: HashMap<String, Value>,
}

impl Parser {
    fn error(&self, message: &str) -> String {
        format!("line {}: {message}", self.idx + 1)
    }

    fn current(&self) -> Option<&str> {
        self.lines.get(self.idx).map(String::as_str)
    }

    fn skip_blank(&mut self) {
        while self
            .current()
            .is_some_and(|line| is_blank_or_comment(line))
        {
            self.idx += 1;
        }
    }

    /// Replace everything before `col` with spaces so the rest of the line parses as its own node.
    fn blank_before(&mut self, col: usize) {
        if let Some(line) = self.lines.get_mut(self.idx) {
            let rest = line.get(col..).unwrap_or("").to_string();
            *line = format!("{}{rest}", " ".repeat(col));
        }
    }

    /// Parse the node starting at the next content line, or null when it is indented too little.
    fn node(&mut self, min_indent: usize) -> Result<Value, String> {
        self.skip_blank();
        let Some(line) = self.current() else {
            return Ok(Value::Null);
        };
        let indent = indent_of(line);
        if indent < min_indent {
            return Ok(Value::Null);
        }
        let body = &line[indent..];
        if body.starts_with('\t') {
            return Err(self.error("tab indentation is not supported"));
        }
        let is_seq = is_dash(body);
        let is_map = !is_seq && split_key(body).map_err(|e| self.error(&e))?.is_some();
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error("nesting is too deep"));
        }
        let value = if is_seq {
            self.sequence(indent)
        } else if is_map {
            self.mapping(indent)
        } else {
            self.inline(min_indent)
        };
        self.depth -= 1;
        value
    }

    fn sequence(&mut self, indent: usize) -> Result<Value, String> {
        let mut items = Vec::new();
        loop {
            self.skip_blank();
            let Some(line) = self.current() else { break };
            let here = indent_of(line);
            if here < indent || (here == indent && !is_dash(&line[here..])) {
                break;
            }
            if here > indent {
                return Err(self.error("unexpected indentation in sequence"));
            }
            let after = &line[here + 1..];
            if is_blank_or_comment(after) {
                self.idx += 1;
            } else {
                self.blank_before(here + 1);
            }
            items.push(self.node(indent + 1)?);
        }
        Ok(Value::Array(items))
    }

    fn mapping(&mut self, indent: usize) -> Result<Value, String> {
        let mut map = Map::new();
        loop {
            self.skip_blank();
            let Some(line) = self.current() else { break };
            let here = indent_of(line);
            if here < indent || matches!(line.trim_end(), "---" | "...") {
                break;
            }
            if here > indent {
                return Err(self.error("unexpected indentation in mapping"));
            }
            let body = &line[here..];
            if is_dash(body) {
                return Err(self.error("sequence item where a mapping key was expected"));
            }
            let Some((key, offset)) = split_key(body).map_err(|e| self.error(&e))? else {
                return Err(self.error("expected `key: value`"));
            };
            if key == "<<" || body.starts_with(['&', '*', '!']) {
                return Err(self.error("merge keys and anchored or tagged keys are not supported"));
            }
            let value = if is_blank_or_comment(&body[offset..]) {
                self.idx += 1;
                self.skip_blank();
                match self.current() {
                    // A sequence may sit at the same indentation as its key.
                    Some(next) if indent_of(next) == indent && is_dash(&next[indent..]) => {
                        self.sequence(indent)?
                    }
                    _ => self.node(indent + 1)?,
                }
            } else {
                self.blank_before(here + offset);
                self.inline(indent + 1)?
            };
            if map.insert(key.clone(), value).is_some() {
                return Err(self.error(&format!("duplicate key `{key}`")));
            }
        }
        Ok(Value::Object(map))
    }

    /// Parse a scalar or flow collection that starts on the current line.
    fn inline(&mut self, min_indent: usize) -> Result<Value, String> {
        let line = self.current().unwrap_or("");
        let start = indent_of(line);
        match line.as_bytes().get(start) {
            Some(b'|' | b'>') => self.block_scalar(start, min_indent),
            Some(b'"' | b'\'' | b'[' | b'{') => {
                let mut flow = Flow {
                    parser: self,
                    col: start,
                    min_indent,
                };
                let value = flow.value(0)?;
                let col = flow.col;
                if !is_blank_or_comment(self.current().and_then(|l| l.get(col..)).unwrap_or("")) {
                    return Err(self.error("unexpected text after value"));
                }
                self.idx += 1;
                Ok(value)
            }
            Some(b'&') => self.anchored(start, min_indent),
            Some(b'*') => {
                let name = strip_plain_comment(&line[start + 1..]).trim();
                let Some(value) = self.anchors.get(name).cloned() else {
                    return Err(self.error("alias of an unknown anchor"));
                };
                self.idx += 1;
                Ok(value)
            }
            Some(b'!' | b'%' | b'@' | b'`') => {
                Err(self.error("tags and reserved indicators are not supported"))
            }
            _ => self.plain(min_indent),
        }
    }

    /// Parse the value behind `&name` and remember it for later aliases.
    fn anchored(&mut self, start: usize, min_indent: usize) -> Result<Value, String> {
        let after = &self.current().unwrap_or("")[start + 1..];
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        let name = after[..end].to_string();
        if name.is_empty() {
            return Err(self.error("anchor without a name"));
        }
        let value = if is_blank_or_comment(&after[end..]) {
            self.idx += 1;
            self.node(min_indent)?
        } else {
            self.blank_before(start + 1 + end);
            self.inline(min_indent)?
        };
        self.anchors.insert(name, value.clone());
        Ok(value)
    }

    fn plain(&mut self, min_indent: usize) -> Result<Value, String> {
        let mut text = String::new();
        let mut pending_blank = 0_usize;
        let first = self.idx;
        let mut resume = self.idx;
        while let Some(line) = self.current() {
            if line.trim().is_empty() {
                pending_blank += 1;
                self.idx += 1;
                continue;
            }
            if self.idx > first && (indent_of(line) < min_indent || is_blank_or_comment(line)) {
                break;
            }
            let content = strip_plain_comment(line);
            let has_comment = content.len() < line.trim_end().len();
            let content = content.trim();
            if content.ends_with(':') || content.contains(": ") {
                return Err(self.error("mapping is not allowed inside a plain scalar; quote it"));
            }
            if self.idx > first {
                push_fold(&mut text, pending_blank);
            }
            pending_blank = 0;
            text.push_str(content);
            self.idx += 1;
            resume = self.idx;
            if has_comment {
                break;
            }
        }
        let wrapped = resume > first + 1;
        self.idx = resume;
        Ok(if wrapped {
            Value::String(text)
        } else {
            resolve_plain(&text)
        })
    }

    fn block_scalar(&mut self, start: usize, min_indent: usize) -> Result<Value, String> {
        let header = strip_plain_comment(self.current().unwrap_or("")).trim_end();
        let folded = header.as_bytes().get(start) == Some(&b'>');
        let mut explicit = None;
        for ch in header.get(start + 1..).unwrap_or("").chars() {
            match ch {
                '-' | '+' => {}
                '1'..='9' => explicit = ch.to_digit(10),
                _ => return Err(self.error("invalid block scalar header")),
            }
        }
        self.idx += 1;
        let mut indent = explicit.map(|n| min_indent.saturating_sub(1) + n as usize);
        let mut body: Vec<String> = Vec::new();
        while let Some(line) = self.current() {
            if line.trim().is_empty() {
                // Spaces beyond the block indentation belong to the text.
                body.push(indent.and_then(|n| line.get(n..)).unwrap_or("").to_string());
            } else {
                let here = indent_of(line);
                let block = *indent.get_or_insert(here.max(min_indent));
                if here < block {
                    break;
                }
                body.push(line[block..].to_string());
            }
            self.idx += 1;
        }
        while body.last().is_some_and(|line| line.trim().is_empty()) {
            body.pop();
        }
        Ok(Value::String(if folded {
            fold_block(&body)
        } else {
            body.join("\n")
        }))
    }
}

/// Cursor over quoted scalars and flow collections, which may span lines.
struct Flow<'a> {
    parser: &'a mut Parser,
    col: usize,
    min_indent: usize,
}

impl Flow<'_> {
    fn peek(&self) -> Option<char> {
        self.parser
            .current()
            .and_then(|line| line.get(self.col..))
            .and_then(|rest| rest.chars().next())
    }

    fn next_line(&mut self) -> Result<(), String> {
        self.parser.idx += 1;
        self.col = 0;
        match self.parser.current() {
            None => Err(self.parser.error("unterminated quoted scalar or flow collection")),
            Some(line) if !line.trim().is_empty() && indent_of(line) < self.min_indent => {
                Err(self.parser.error("continuation line is indented too little"))
            }
            Some(_) => Ok(()),
        }
    }

    fn skip_space(&mut self) -> Result<(), String> {
        loop {
            let rest = self
                .parser
                .current()
                .and_then(|line| line.get(self.col..))
                .unwrap_or("");
            let after_space = self.col == 0
                || self
                    .parser
                    .current()
                    .and_then(|line| line.as_bytes().get(self.col - 1))
                    .is_some_and(|b| b.is_ascii_whitespace());
            let trimmed = rest.trim_start();
            if trimmed.is_empty()
                || (trimmed.starts_with('#') && (after_space || trimmed.len() < rest.len()))
            {
                self.next_line()?;
            } else {
                self.col += rest.len() - trimmed.len();
                return Ok(());
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_DEPTH {
            return Err(self.parser.error("nesting is too deep"));
        }
        match self.peek() {
            Some(quote @ ('"' | '\'')) => self.quoted(quote).map(Value::String),
            Some('[') => {
                self.col += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_space()?;
                    if self.peek() == Some(']') {
                        self.col += 1;
                        return Ok(Value::Array(items));
                    }
                    items.push(self.value(depth + 1)?);
                    self.separator(']')?;
                }
            }
            Some('{') => {
                self.col += 1;
                let mut map = Map::new();
                loop {
                    self.skip_space()?;
                    if self.peek() == Some('}') {
                        self.col += 1;
                        return Ok(Value::Object(map));
                    }
                    let key = match self.peek() {
                        Some(quote @ ('"' | '\'')) => self.quoted(quote)?,
                        _ => self.plain()?,
                    };
                    self.skip_space()?;
                    if self.peek() != Some(':') {
                        return Err(self.parser.error("expected `:` in flow mapping"));
                    }
                    self.col += 1;
                    self.skip_space()?;
                    let value = if matches!(self.peek(), Some(',' | '}')) {
                        Value::Null
                    } else {
                        self.value(depth + 1)?
                    };
                    if map.insert(key.clone(), value).is_some() {
                        return Err(self.parser.error(&format!("duplicate key `{key}`")));
                    }
                    self.separator('}')?;
                }
            }
            Some('&' | '*' | '!' | '|' | '>' | '%' | '@' | '`') => {
                Err(self.parser.error("unsupported indicator in flow collection"))
            }
            _ => {
                let line = self.parser.idx;
                let text = self.plain()?;
                Ok(if self.parser.idx > line {
                    Value::String(text)
                } else {
                    resolve_plain(&text)
                })
            }
        }
    }

    fn separator(&mut self, close: char) -> Result<(), String> {
        self.skip_space()?;
        match self.peek() {
            Some(',') => {
                self.col += 1;
                Ok(())
            }
            Some(ch) if ch == close => Ok(()),
            _ => Err(self.parser.error(&format!("expected `,` or `{close}`"))),
        }
    }

    fn plain(&mut self) -> Result<String, String> {
        let mut text = String::new();
        loop {
            let line = self.parser.current().unwrap_or("");
            let rest = line.get(self.col..).unwrap_or("");
            let mut end = rest.len();
            let mut previous = ' ';
            for (i, ch) in rest.char_indices() {
                let next = rest[i + ch.len_utf8()..].chars().next();
                let is_colon = ch == ':'
                    && next.is_none_or(|n| n.is_whitespace() || matches!(n, ',' | '[' | ']' | '{' | '}'));
                if matches!(ch, ',' | '[' | ']' | '{' | '}')
                    || is_colon
                    || (ch == '#' && previous.is_whitespace())
                {
                    end = i;
                    break;
                }
                previous = ch;
            }
            let piece = rest[..end].trim();
            if !piece.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(piece);
            }
            let stopped_at_indicator = end < rest.len() && !rest[end..].starts_with('#');
            self.col += end;
            if stopped_at_indicator {
                break;
            }
            self.next_line()?;
        }
        if text.is_empty() {
            return Err(self.parser.error("empty entry in flow collection"));
        }
        Ok(text)
    }

    fn quoted(&mut self, quote: char) -> Result<String, String> {
        self.col += 1;
        let mut text = String::new();
        loop {
            let Some(ch) = self.peek() else {
                // Line folding: trim around the break, one break is a space, extra breaks stay.
                let kept = text.trim_end_matches([' ', '\t']).len();
                text.truncate(kept);
                let mut blank = 0_usize;
                loop {
                    self.next_line()?;
                    let line = self.parser.current().unwrap_or("");
                    if !line.trim().is_empty() {
                        self.col = line.len() - line.trim_start().len();
                        break;
                    }
                    blank += 1;
                }
                push_fold(&mut text, blank);
                continue;
            };
            self.col += ch.len_utf8();
            if ch == quote {
                if quote == '\'' && self.peek() == Some('\'') {
                    self.col += 1;
                    text.push('\'');
                    continue;
                }
                return Ok(text);
            }
            if ch != '\\' || quote == '\'' {
                text.push(ch);
                continue;
            }
            let Some(escape) = self.peek() else {
                // An escaped line break joins the lines without a space.
                self.next_line()?;
                self.col = self.parser.current().map_or(0, indent_of);
                continue;
            };
            self.col += escape.len_utf8();
            match escape {
                '0' => text.push('\0'),
                'a' => text.push('\u{7}'),
                'b' => text.push('\u{8}'),
                't' | '\t' => text.push('\t'),
                'n' => text.push('\n'),
                'v' => text.push('\u{b}'),
                'f' => text.push('\u{c}'),
                'r' => text.push('\r'),
                'e' => text.push('\u{1b}'),
                ' ' | '"' | '/' | '\\' => text.push(escape),
                'N' => text.push('\u{85}'),
                '_' => text.push('\u{a0}'),
                'L' => text.push('\u{2028}'),
                'P' => text.push('\u{2029}'),
                'x' => text.push(self.unicode_escape(2)?),
                'u' => text.push(self.unicode_escape(4)?),
                'U' => text.push(self.unicode_escape(8)?),
                _ => return Err(self.parser.error("unknown escape in double-quoted scalar")),
            }
        }
    }

    fn unicode_escape(&mut self, digits: usize) -> Result<char, String> {
        let decoded = self
            .parser
            .current()
            .and_then(|line| line.get(self.col..self.col + digits))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        self.col += digits;
        decoded.ok_or_else(|| self.parser.error("invalid unicode escape"))
    }
}

fn indent_of(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn is_blank_or_comment(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty() || trimmed.starts_with('#')
}

fn is_dash(body: &str) -> bool {
    body.strip_prefix('-')
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// Cut a trailing comment from text that holds no quoted scalar.
fn strip_plain_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'#' && i > 0 && bytes[i - 1].is_ascii_whitespace() {
            return line[..i].trim_end();
        }
    }
    line.trim_end()
}

/// Split `key: value`, returning the key and the offset of the first value character.
fn split_key(body: &str) -> Result<Option<(String, usize)>, String> {
    let quoted = body.starts_with(['"', '\'']);
    let (key, colon) = if quoted {
        let mut single = Parser {
            lines: vec![body.to_string()],
            idx: 0,
            depth: 0,
            anchors: HashMap::new(),
        };
        let mut flow = Flow {
            parser: &mut single,
            col: 0,
            min_indent: 0,
        };
        let quote = if body.starts_with('"') { '"' } else { '\'' };
        // A quoted scalar that does not close on this line is a value, not a key.
        let Ok(key) = flow.quoted(quote) else {
            return Ok(None);
        };
        let after = &body[flow.col..];
        let colon = flow.col + (after.len() - after.trim_start().len());
        if !body[colon..].starts_with(':') {
            return Ok(None);
        }
        (key, colon)
    } else {
        if body.starts_with(['[', '{', '|', '>', '#']) {
            return Ok(None);
        }
        let text = strip_plain_comment(body);
        let bytes = text.as_bytes();
        let Some(colon) = (0..bytes.len()).find(|&i| {
            bytes[i] == b':' && bytes.get(i + 1).is_none_or(|next| next.is_ascii_whitespace())
        }) else {
            return Ok(None);
        };
        (text[..colon].trim_end().to_string(), colon)
    };
    let rest = &body[colon + 1..];
    if quoted && !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return Ok(None);
    }
    if key.is_empty() || (!quoted && key.starts_with(['&', '*', '!', '?', '%', '@', '`'])) {
        return Err(String::from("unsupported mapping key"));
    }
    Ok(Some((key, body.len() - rest.trim_start().len())))
}

fn push_fold(text: &mut String, blank_lines: usize) {
    if blank_lines == 0 {
        text.push(' ');
    } else {
        text.extend(std::iter::repeat_n('\n', blank_lines));
    }
}

/// Fold `>` text: single breaks become spaces except next to blank or more-indented lines.
fn fold_block(body: &[String]) -> String {
    let mut text = String::new();
    let mut previous: Option<&String> = None;
    let mut blank = 0_usize;
    for line in body {
        if line.is_empty() {
            blank += 1;
            continue;
        }
        let indented = |l: &str| l.starts_with([' ', '\t']);
        match previous {
            None => text.extend(std::iter::repeat_n('\n', blank)),
            Some(before) if indented(before) || indented(line) => {
                text.extend(std::iter::repeat_n('\n', blank + 1));
            }
            Some(_) => push_fold(&mut text, blank),
        }
        blank = 0;
        text.push_str(line);
        previous = Some(line);
    }
    text
}

fn resolve_plain(text: &str) -> Value {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return Value::String(text.to_string());
    }
    // A leading zero marks an identifier such as `007`, never a decimal number.
    let leading_zero = digits.len() > 1
        && digits.starts_with('0')
        && digits.as_bytes()[1].is_ascii_digit();
    if !leading_zero {
        if let Ok(n) = text.parse::<i64>() {
            return Value::Number(n.into());
        }
        if digits.contains('.') {
            if let Some(n) = text.parse::<f64>().ok().and_then(Number::from_f64) {
                return Value::Number(n);
            }
        }
    }
    Value::String(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;
    use std::path::{Path, PathBuf};

    #[test]
    fn wrapped_scalars_keep_their_full_text() {
        let doc = parse(concat!(
            "single: 'It''s first line\n  second: line  # kept\n\n  third'\n",
            "double: \"tab\\tend \\\n  joined\n  folded\"\n",
            "plain: don't stop\n  at the wrap # comment\n",
            "after: 1\n",
        ))
        .expect("parse");
        assert_eq!(
            doc,
            json!({
                "single": "It's first line second: line  # kept\nthird",
                "double": "tab\tend joined folded",
                "plain": "don't stop at the wrap",
                "after": 1,
            })
        );
    }

    #[test]
    fn collections_parse_in_block_and_flow_style() {
        let doc = parse(concat!(
            "same_indent:\n- a\n- name: b\n  tags: [x, \"y, z\",\n    w]\n",
            "nested:\n  - - 1\n    - 2\n  -\n    k: v\n",
            "flow: { type: string, required: true, terms: [a, b], none: , url: http://x }\n",
            "\"quoted key\": {}\nempty:\nversion: 1.0.0\ncode: 007\nratio: 0.5\n",
        ))
        .expect("parse");
        assert_eq!(
            doc,
            json!({
                "same_indent": ["a", {"name": "b", "tags": ["x", "y, z", "w"]}],
                "nested": [[1, 2], {"k": "v"}],
                "flow": {
                    "type": "string", "required": true, "terms": ["a", "b"],
                    "none": null, "url": "http://x",
                },
                "quoted key": {}, "empty": null, "version": "1.0.0", "code": "007", "ratio": 0.5,
            })
        );
    }

    #[test]
    fn block_scalars_follow_literal_and_folded_rules() {
        let doc = parse(concat!(
            "literal: |\n  a # not a comment\n    b\n\n  c\n\n",
            "folded: >-\n  one\n  two\n\n  three\n    code\n  four\n",
            "items:\n  - |\n    x\n    y\n  - >\n    p\n    q\n",
        ))
        .expect("parse");
        assert_eq!(
            doc,
            json!({
                "literal": "a # not a comment\n  b\n\nc",
                "folded": "one two\nthree\n  code\nfour",
                "items": ["x\ny", "p q"],
            })
        );
    }

    #[test]
    fn an_alias_repeats_the_anchored_value() {
        let doc = parse(concat!(
            "- map: &m # shared\n    k: 1\n    l: [a]\n  text: &t plain words\n",
            "- map: *m # same\n  text: *t\n- &item\n  k: 2\n- *item\n",
        ))
        .expect("parse");
        assert_eq!(
            doc,
            json!([
                {"map": {"k": 1, "l": ["a"]}, "text": "plain words"},
                {"map": {"k": 1, "l": ["a"]}, "text": "plain words"},
                {"k": 2},
                {"k": 2},
            ])
        );
    }

    #[test]
    fn unsupported_or_malformed_input_is_rejected_with_its_line() {
        for (text, line) in [
            ("a: 1\nb: *unknown\n", 2),
            ("a: &x\n  k: 1\nb:\n  <<: *x\n", 4),
            ("- &x k: 1\n", 1),
            ("a: [&x 1]\n", 1),
            ("a: 1\njust text\n", 2),
            ("a: 1\n  b: 2\n", 2),
            ("a: b: c\n", 1),
            ("a: 1\na: 2\n", 3),
            ("a: 'open\n", 2),
            ("a: [1, 2\nb: 3\n", 2),
            ("a: !tag x\n", 1),
            ("a: 1\n---\nb: 2\n", 2),
        ] {
            let error = parse(text).expect_err(text);
            assert!(error.starts_with(&format!("line {line}:")), "{text:?} -> {error}");
        }
    }

    #[test]
    fn every_catalog_file_that_the_runtime_reads_parses() {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("readable catalog directory") {
                let path = entry.expect("directory entry").path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "yaml" || e == "yml") {
                    out.push(path);
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = vec![
            root.join("config/agent-stewardship.yaml"),
            root.join("rule-catalog/frameworks/azure-caf.yaml"),
            root.join("rule-catalog/vocabulary/time-series-specs.yaml"),
        ];
        for dir in [
            "action-types",
            "best-practices",
            "catalog",
            "collected",
            "compliance/mcsb",
            "vocabulary/function-types",
            "vocabulary/interface-implementations",
            "vocabulary/interface-types",
            "vocabulary/link-types",
            "vocabulary/object-types",
            "vocabulary/provider-relationship-mappings",
            "workflows",
        ] {
            walk(&root.join("rule-catalog").join(dir), &mut files);
        }
        assert!(files.len() > 8_000);
        let failures: Vec<String> = files
            .iter()
            .filter_map(|path| {
                let text = std::fs::read_to_string(path).expect("readable catalog file");
                parse(&text).err().map(|e| format!("{}: {e}", path.display()))
            })
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
