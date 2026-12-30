// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DomainInlineAssets {
    pub html: String,
    pub css: String,
    pub js: String,
}

fn find_tag_start(haystack: &str, from: usize, tag: &str) -> Option<usize> {
    haystack
        .get(from..)?
        .to_ascii_lowercase()
        .find(tag)
        .map(|offset| from + offset)
}

fn next_extractable_tag(raw: &str, from: usize) -> Option<(usize, &str, &str)> {
    let style = find_tag_start(raw, from, "<style");
    let script = find_tag_start(raw, from, "<script");
    let (start, name, closing) = match (style, script) {
        (Some(a), Some(b)) if a <= b => (a, "style", "</style>"),
        (Some(a), None) => (a, "style", "</style>"),
        (None, Some(b)) | (Some(_), Some(b)) => (b, "script", "</script>"),
        (None, None) => return None,
    };
    let boundary = raw.get(start + name.len() + 1..)?.chars().next();
    if !matches!(boundary, Some('>' | ' ' | '\t' | '\r' | '\n')) {
        return next_extractable_tag(raw, start + name.len() + 1);
    }
    Some((start, name, closing))
}

fn push_block(out: &mut String, block: &str) {
    if block.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(block.trim());
    out.push('\n');
}

#[must_use]
pub fn extract_domain_inline_assets(raw_html: &str) -> DomainInlineAssets {
    let mut html = String::with_capacity(raw_html.len());
    let mut css = String::new();
    let mut js = String::new();
    let mut cursor = 0;
    let mut search = 0;

    loop {
        let Some((start, name, closing)) = next_extractable_tag(raw_html, search) else {
            break;
        };
        let Some(relative_open_end) = raw_html.get(start..).and_then(|s| s.find('>')) else {
            return original(raw_html);
        };
        let open_end = start + relative_open_end + 1;
        let opening = &raw_html[start..open_end];
        let Some(relative_close) = raw_html
            .get(open_end..)
            .and_then(|s| s.to_ascii_lowercase().find(closing))
        else {
            return original(raw_html);
        };
        let close_start = open_end + relative_close;
        let close_end = close_start + closing.len();

        if name == "script"
            && opening
                .to_ascii_lowercase()
                .split_whitespace()
                .any(|part| part == "src" || part.starts_with("src="))
        {
            search = close_end;
            continue;
        }

        html.push_str(&raw_html[cursor..start]);
        let body = &raw_html[open_end..close_start];
        if name == "style" {
            push_block(&mut css, body);
        } else {
            push_block(&mut js, body);
        }
        cursor = close_end;
        search = close_end;
    }

    html.push_str(&raw_html[cursor..]);
    DomainInlineAssets { html, css, js }
}

fn original(raw_html: &str) -> DomainInlineAssets {
    DomainInlineAssets {
        html: raw_html.to_string(),
        css: String::new(),
        js: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::extract_domain_inline_assets;

    #[test]
    fn extracts_inline_blocks_without_touching_external_scripts() {
        let raw = "<html><style>.a{color:red}</style><script defer src=\"shell.js\"></script><script>boot()</script></html>";
        let out = extract_domain_inline_assets(raw);
        assert_eq!(out.css, ".a{color:red}\n");
        assert_eq!(out.js, "boot()\n");
        assert_eq!(
            out.html,
            "<html><script defer src=\"shell.js\"></script></html>"
        );
    }

    #[test]
    fn malformed_block_fails_closed() {
        let raw = "<html><script>broken";
        let out = extract_domain_inline_assets(raw);
        assert_eq!(out.html, raw);
        assert!(out.css.is_empty());
        assert!(out.js.is_empty());
    }
}
