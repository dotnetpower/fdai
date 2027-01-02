// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Turns a web page, or a page of Confluence, into Markdown text. Only text stays: no scripts, menus or styles.

/// One page as text, with the addresses it links to as they stand there.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Page {
    pub title: String,
    pub text: String,
    pub links: Vec<String>,
}

/// What these hold is not the text of a page.
const LEFT_OUT: [&str; 17] = [
    "script", "style", "noscript", "svg", "nav", "footer", "aside", "form", "template", "iframe", "button", "select", "title",
    "ac:parameter", "ac:task-id", "ac:task-status", "header",
];
/// These never have an end.
const ALONE: [&str; 12] = ["br", "hr", "img", "input", "meta", "link", "col", "source", "wbr", "ri:page", "ri:attachment", "ri:url"];
const BLOCKS: [&str; 24] = [
    "p", "div", "section", "article", "main", "ul", "ol", "li", "table", "tr", "blockquote", "dl", "dt", "dd", "figure", "figcaption",
    "details", "summary", "br", "hr", "ac:task", "ac:task-body", "ac:structured-macro", "ac:rich-text-body",
];

fn named(entity: &str) -> Option<char> {
    Some(match entity {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ', "ndash" => '\u{2013}', "mdash" => '-',
        "hellip" => '\u{2026}', "rarr" => '\u{2192}', "larr" => '\u{2190}', "middot" => '\u{b7}', "bull" => '\u{2022}', "copy" => '\u{a9}', "reg" => '\u{ae}',
        "lsquo" | "rsquo" => '\'', "ldquo" | "rdquo" => '"', "deg" => '\u{b0}', "times" => '\u{d7}', "le" => '\u{2264}', "ge" => '\u{2265}',
        _ => return None,
    })
}

fn decoded(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(end, _)| end);
        let found = end.and_then(|end| {
            let entity = &rest[1..end];
            let sign = match entity.strip_prefix('#') {
                Some(number) => {
                    let code = number.strip_prefix(['x', 'X']).map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                    code.and_then(char::from_u32).filter(|c| !c.is_control() || *c == '\n')
                }
                None => named(entity),
            };
            sign.map(|sign| (sign, end))
        });
        match found {
            Some((sign, end)) => {
                out.push(sign);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The end of a tag. A `>` inside quotes does not end it.
fn tag_end(html: &str) -> Option<usize> {
    let mut quote = None;
    html.char_indices().find_map(|(at, c)| {
        match (quote, c) {
            (None, '>') => return Some(at),
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
        None
    })
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let at = low.find(&format!(" {name}="))? + name.len() + 2;
    let rest = &tag[at..];
    let value = match rest.chars().next()? {
        quote @ ('"' | '\'') => rest[1..].split(quote).next()?,
        _ => rest.split(|c: char| c.is_whitespace() || c == '>').next()?,
    };
    Some(decoded(value))
}

/// The part that holds the text, when the page says where it is.
fn main_part(html: &str, low: &str) -> Option<(usize, usize)> {
    ["main", "article"].iter().find_map(|name| {
        let start = low.match_indices(&format!("<{name}")).map(|(at, _)| at).find(|at| low[at + name.len() + 1..].starts_with(|c: char| c == '>' || c.is_whitespace()))?;
        let end = low.rfind(&format!("</{name}>"))?;
        (end > start && html[start..end].len() > 200).then_some((start, end))
    })
}

#[derive(Default)]
struct Writer {
    out: String,
    is_code: bool,
}

impl Writer {
    fn line(&mut self) {
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn text(&mut self, raw: &str) {
        let text = decoded(raw);
        if self.is_code {
            self.out.push_str(&text);
            return;
        }
        for (n, word) in text.split_whitespace().enumerate() {
            let apart = n > 0 || text.starts_with(char::is_whitespace);
            if apart && !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
                self.out.push(' ');
            }
            self.out.push_str(word);
        }
        if text.ends_with(char::is_whitespace) && !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
            self.out.push(' ');
        }
    }

    fn code(&mut self, begins: bool) {
        self.line();
        self.out.push_str("```\n");
        self.is_code = begins;
    }
}

/// Empty lines and empty list signs add nothing for a reader.
fn tidy(raw: &str) -> String {
    let (mut out, mut is_code) = (String::with_capacity(raw.len()), false);
    for line in raw.lines() {
        if line.starts_with("```") {
            is_code = !is_code;
        }
        let line = if is_code { line.trim_end() } else { line.trim().trim_end_matches('|').trim_end() };
        if !is_code && (line.is_empty() || line.chars().all(|c| "-#| ".contains(c))) {
            continue;
        }
        if line.starts_with('#') && !is_code && !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

pub(super) fn read(html: &str) -> Page {
    // Only ASCII letters change, so the places stay the same.
    let low = html.to_ascii_lowercase();
    let whole_title = low.find("<title").and_then(|at| {
        let begin = at + low[at..].find('>')? + 1;
        Some(decoded(&html[begin..begin + low[begin..].find("</title")?]))
    });
    let (start, end) = main_part(html, &low).unwrap_or((0, html.len()));
    let has_main = start > 0;
    let (html, low) = (&html[start..end], &low[start..end]);
    let (mut w, mut links, mut first_heading, mut at) = (Writer::default(), Vec::new(), None, 0);
    while let Some(next) = html[at..].find('<') {
        w.text(&html[at..at + next]);
        at += next;
        let rest = &html[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            at += comment.find("-->").map_or(rest.len(), |end| end + 7);
            continue;
        }
        if let Some(raw) = rest.strip_prefix("<![CDATA[") {
            let end = raw.find("]]>").unwrap_or(raw.len());
            w.code(true);
            w.out.push_str(&raw[..end]);
            w.code(false);
            at = (at + 9 + end + 3).min(html.len());
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let tag = &rest[1..end];
        at += end + 1;
        let is_end = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_ascii_lowercase();
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            // A plain `<` in the text, or `<!doctype>`.
            continue;
        }
        let is_alone = tag.ends_with('/') || ALONE.contains(&name.as_str());
        if LEFT_OUT.contains(&name.as_str()) && !(name == "header" && has_main) {
            if !is_end && !is_alone {
                at = after(low, at, &name);
            }
            continue;
        }
        match name.as_str() {
            "pre" => w.code(!is_end),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                w.line();
                let level = usize::from(name.as_bytes()[1] - b'0');
                if is_end {
                    if level == 1 && first_heading.is_none() {
                        first_heading = w.out.lines().last().map(|line| line.trim_start_matches('#').trim().to_string());
                    }
                } else {
                    w.out.push_str(&"#".repeat(level));
                    w.out.push(' ');
                }
            }
            "td" | "th" if is_end => w.out.push_str(" | "),
            "a" if !is_end => links.extend(attribute(tag, "href")),
            _ if BLOCKS.contains(&name.as_str()) => {
                if !(w.is_code && name == "br") {
                    w.line();
                } else {
                    w.out.push('\n');
                }
                if name == "li" && !is_end {
                    w.out.push_str("- ");
                }
            }
            _ => {}
        }
    }
    if at < html.len() {
        w.text(&html[at..]);
    }
    let clean = |title: String| title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = whole_title.map(clean).filter(|t| !t.is_empty()).or(first_heading).unwrap_or_default();
    Page { title, text: tidy(&w.out), links }
}

/// The place after the end of an element, also when it holds others of the same name.
fn after(low: &str, from: usize, name: &str) -> usize {
    let (open, close) = (format!("<{name}"), format!("</{name}"));
    let (mut at, mut depth) = (from, 1);
    while depth > 0 {
        let Some(end) = low[at..].find(&close) else { return low.len() };
        depth += low[at..at + end].matches(&open).count();
        depth -= 1;
        at += end + close.len();
    }
    low[at..].find('>').map_or(low.len(), |end| at + end + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_becomes_text_without_its_menus_and_scripts() {
        let page = read(
            "<!doctype html><html><head><title>Disk &amp; logs - Wiki</title><style>p{}</style></head><body><header>Menu</header>\
             <nav><a href='/home'>Home</a></nav><h1>Disk full</h1><p>Call the\n  <b>first</b> line.<br>Then wait.</p>\
             <script>if (a < b) { x('</p>') }</script><ul><li>Check <code>df -h</code></li><li></li></ul>\
             <pre>az vm list\n  --all</pre><table><tr><th>Who</th><th>When</th></tr><tr><td>Kim</td><td>Monday</td></tr></table>\
             <a href=\"next?a=1&amp;b=2\">Next</a><div><div>5 &lt; 6 &#50; &nope;</div></div><footer>2026</footer></body></html>",
        );
        assert_eq!(page.title, "Disk & logs - Wiki");
        assert_eq!(
            page.text,
            "# Disk full\nCall the first line.\nThen wait.\n- Check df -h\n```\naz vm list\n  --all\n```\nWho | When\nKim | Monday\nNext\n5 < 6 2 &nope;"
        );
        assert_eq!(page.links, ["next?a=1&b=2"]);
    }

    #[test]
    fn the_main_part_wins_and_a_page_of_confluence_keeps_its_code() {
        let long = "word ".repeat(60);
        let page = read(&format!("<div>Left menu</div><main><header><h1>Guide</h1></header><p>{long}</p></main><div>Right</div>"));
        assert!(page.text.starts_with("# Guide\nword") && !page.text.contains("menu") && !page.text.contains("Right"), "{}", page.text);
        assert_eq!(page.title, "Guide");
        let page = read("<p>Run</p><ac:structured-macro ac:name=\"code\"><ac:parameter ac:name=\"language\">bash</ac:parameter><ac:plain-text-body><![CDATA[if [ $a > 1 ]; then\n  echo <b>\nfi]]></ac:plain-text-body></ac:structured-macro><p>End</p>");
        assert_eq!(page.text, "Run\n```\nif [ $a > 1 ]; then\n  echo <b>\nfi\n```\nEnd");
    }

    #[test]
    fn a_broken_page_never_stops_the_reading() {
        for html in ["", "<", "<p", "<script>", "<!-- open", "<![CDATA[x", "a < b and c", "<p title=\"a>b\">x</p>", "한글 <b>굵게", "</nav></nav>x", "<nav><nav></nav>y"] {
            let _ = read(html);
        }
        assert_eq!(read("<p title=\"a>b\">한글</p>").text, "한글");
    }
}
