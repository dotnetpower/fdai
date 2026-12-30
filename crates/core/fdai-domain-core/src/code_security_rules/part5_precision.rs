// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Facts that need more than one line, and audited exceptions.

use super::part3_js_html_flow::JsFile;
use super::part4_rust_flow::RustFile;
#[allow(unused_imports)]
use super::*;

/// The result of scanning one file, including what was left out and why.
#[derive(Debug, Clone, Default)]
pub struct FileScanOutcome {
    pub findings: Vec<RuleFinding>,
    /// Findings an `fdai-ignore: <rule> reason=<why>` comment accepted.
    pub suppressed: Vec<RuleFinding>,
    /// The per-file limit was reached, so later lines were not reported.
    pub truncated: bool,
}

/// What multi-line analysis says about one line.
#[derive(Default)]
pub(super) struct LineFacts {
    pub unsafe_html: Option<String>,
    pub unquoted_sql: Option<String>,
    pub dynamic_shell: bool,
    pub tls_bypass: bool,
}

pub(super) enum FileFlow<'a> {
    Js(Box<JsFile<'a>>),
    Rust(RustFile<'a>),
    None,
}

impl<'a> FileFlow<'a> {
    pub(super) fn new(lang: &str, content: &'a str) -> Self {
        match lang {
            "JavaScript" | "TypeScript"
                // A file that only defines `*Html` helpers for other files is checked as well.
                if ["HTML", "Html", "Svg", "SVG", "Markup"].iter().any(|name| content.contains(name)) =>
            {
                Self::Js(Box::new(JsFile::new(content)))
            }
            "Rust" => Self::Rust(RustFile::new(content)),
            _ => Self::None,
        }
    }

    pub(super) fn facts(&self, line: (usize, usize)) -> LineFacts {
        match self {
            Self::Js(file) => LineFacts {
                unsafe_html: file
                    .unsafe_html_assignment(line)
                    .or_else(|| file.unsafe_html_helper(line)),
                ..LineFacts::default()
            },
            Self::Rust(file) => LineFacts {
                unquoted_sql: file
                    .unquoted_sql_value(line)
                    .or_else(|| file.unsafe_sql_helper(line)),
                dynamic_shell: file.runs_dynamic_shell(line),
                tls_bypass: file.calls_tls_bypass(line),
                ..LineFacts::default()
            },
            Self::None => LineFacts::default(),
        }
    }
}

/// True when a PEM header is followed by key material, on the same line or the next few.
/// A header alone appears in parsers, redaction lists and error messages.
pub(super) fn has_pem_body(line: &str, following: &[&str]) -> bool {
    const MIN_BODY: usize = 40;
    let after = line
        .split_once("PRIVATE KEY-----")
        .map_or("", |(_, rest)| rest);
    let longest = |text: &str| {
        text.replace("\\n", " ")
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')))
            .map(str::len)
            .max()
            .unwrap_or(0)
    };
    longest(after) >= MIN_BODY || following.iter().take(4).any(|l| longest(l) >= MIN_BODY)
}

/// `missing_client_secret` is a name, not a secret: only lowercase words joined by `_`.
pub(super) fn is_word_identifier(value: &str) -> bool {
    value.matches('_').count() >= 2
        && value
            .split('_')
            .all(|w| w.len() >= 2 && w.bytes().all(|c| c.is_ascii_lowercase()))
}

/// True when `0.0.0.0/0` is the value of an address attribute rather than part of a query or text.
pub(super) fn opens_to_internet(code_low: &str) -> bool {
    code_low.match_indices("\"0.0.0.0/0\"").any(|(at, _)| {
        let before = &code_low[..at];
        let Some(eq) = before.rfind(['=', ':']) else {
            return false;
        };
        let name = before[..eq].trim_end().trim_end_matches('"');
        let name = name
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or("");
        ["cidr", "source_address_prefix", "ip_rules"]
            .iter()
            .any(|k| name.contains(k))
    })
}

/// Accepts a finding only through a comment that names the exact rule and gives a reason, on the
/// same line or on the comment line directly above. Secrets are never accepted this way.
pub(super) fn is_accepted(finding: &RuleFinding, lines: &[&str]) -> bool {
    if finding.category == "secret" {
        return false;
    }
    let Some(index) = usize::try_from(finding.start_line)
        .ok()
        .and_then(|n| n.checked_sub(1))
    else {
        return false;
    };
    let names_rule = |line: &str| {
        let Some((before, marker)) = line.split_once("fdai-ignore:") else {
            return false;
        };
        let in_comment = ["//", "#", "/*", "<!--"].iter().any(|c| before.contains(c));
        let Some((rule, reason)) = marker.trim_start().split_once(char::is_whitespace) else {
            return false;
        };
        in_comment
            && rule == finding.rule_id
            && reason
                .trim_start()
                .strip_prefix("reason=")
                .is_some_and(|r| r.trim().trim_end_matches("*/").trim().chars().count() >= 6)
    };
    let above = index
        .checked_sub(1)
        .and_then(|i| lines.get(i))
        .is_some_and(|line| {
            ["//", "#", "/*", "{/*", "<!--"]
                .iter()
                .any(|c| line.trim_start().starts_with(c))
                && names_rule(line)
        });
    above || lines.get(index).is_some_and(|line| names_rule(line))
}
