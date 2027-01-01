// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! External channel (Slack / Microsoft Teams) response formatter and console route linker.
//!
//! Responsibilities (SRP):
//! - Resolves the console public base URL (`FDAI_CONSOLE_PUBLIC_URL` -> origin of chat URL ->
//!   `http://127.0.0.1:5290` fallback) while rejecting unsafe schemes, userinfo, and control chars.
//! - Rewrites FDAI 8-domain allowlisted relative console paths (`/overview`, `/operations`,
//!   `/governance`, `/agents`, `/costs`, `/security`, `/evidence`, `/settings`) into clickable
//!   full URLs for Slack (`<url|label>`) and Microsoft Teams (`[label](url)`).
//! - Converts Markdown pipe tables into readable Slack bullet lines while preserving fenced
//!   code blocks verbatim.
//! - Builds Slack Block Kit `section` + read-only navigation `actions` URL buttons (up to 4
//!   deduplicated routes; never magic-link approvals).

use fdai_http_runtime::serde_json::{json, Value};

const ALLOWED_DOMAIN_PREFIXES: &[&str] = &[
    "/overview",
    "/operations",
    "/governance",
    "/agents",
    "/costs",
    "/security",
    "/evidence",
    "/settings",
];

const DEFAULT_LOCAL_CONSOLE_BASE_URL: &str = "http://127.0.0.1:5290";
const MAX_SLACK_SECTION_CHARS: usize = 2900;
const MAX_ACTION_BUTTONS: usize = 4;

fn has_control_or_ws(s: &str) -> bool {
    s.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn is_loopback_host(host_lower: &str) -> bool {
    host_lower == "localhost"
        || host_lower == "::1"
        || host_lower == "[::1]"
        || host_lower.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

fn extract_origin_if_safe(raw: &str) -> Option<(String, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 || has_control_or_ws(trimmed) {
        return None;
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else {
        let r = trimmed.strip_prefix("http://")?;
        ("http", r)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host_only = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .map(|h| format!("{h}]"))
            .unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    };
    if host_only.is_empty()
        || !host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    {
        return None;
    }
    let is_local = is_loopback_host(&host_only.to_ascii_lowercase());
    Some((format!("{scheme}://{authority}"), is_local))
}

/// Resolves `(normalized_base_url, is_local_loopback)` for external channel deep links.
#[must_use]
pub fn resolve_console_public_base_url(
    public_url_opt: Option<&str>,
    chat_url: &str,
) -> (String, bool) {
    if let Some(pub_raw) = public_url_opt {
        if let Some(origin) = extract_origin_if_safe(pub_raw) {
            return origin;
        }
    }
    if let Some(origin) = extract_origin_if_safe(chat_url) {
        return origin;
    }
    (String::from(DEFAULT_LOCAL_CONSOLE_BASE_URL), true)
}

/// Strict allowlist check for FDAI's 8 console domain routes.
/// Rejects path traversal (`..`), schemes, whitespace, control chars, and mrkdwn delimiters.
#[must_use]
pub fn is_allowlisted_console_route(path: &str) -> bool {
    let p = path.trim();
    if p.len() < 2 || p.len() > 256 || !p.starts_with('/') {
        return false;
    }
    if p.contains("..")
        || p.contains("//")
        || p.contains('\\')
        || p.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '<' | '>' | '|' | '"' | '\'' | '`')
        })
    {
        return false;
    }
    let path_only = p.split(['?', '#']).next().unwrap_or("");
    ALLOWED_DOMAIN_PREFIXES.iter().any(|prefix| {
        path_only == *prefix
            || path_only
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn escape_slack_label(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('|', "/")
}

/// The answer of the Console for a messenger, cut to `most` characters. The Console shows a card for a right that was
/// missing. Here one sentence with a link to that right stands at its place, and the cut never takes it away.
pub(crate) fn answer_with_rights(answer: &str, reply: &Value, korean: bool, most: usize) -> String {
    let needs = reply["session_insight"]["access_needs"].as_array().map(Vec::as_slice).unwrap_or_default();
    let say = |ko: &str, en: &str| String::from(if korean { ko } else { en });
    let is_key = |need: &&Value| need["key"].as_str().is_some_and(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let role = |need: &Value| {
        let place = need["place"][if korean { "ko" } else { "en" }].as_str().unwrap_or_default();
        format!("**{}** ({place})", need["role"].as_str().unwrap_or_default())
    };
    let note = if let Some(need) = needs.iter().find(is_key) {
        let more = needs.iter().filter(is_key).count() - 1;
        let more = if more == 0 { String::new() } else if korean { format!(" 외 {more}개") } else { format!(" and {more} more") };
        let link = format!("/settings/iam?tab=identities&right={}", need["key"].as_str().unwrap_or_default());
        say("FDAI에 권한이 없어 읽지 못한 부분이 있습니다. 필요한 역할: ", "FDAI could not read a part, because a role is missing: ") + &role(need) + &more
            + &say(&format!(". [권한 주기]({link})"), &format!(". [Give the role]({link})"))
    } else if let Some(need) = needs.iter().find(|need| need["settling"] == true) {
        say("방금 준 역할을 Azure가 적용하는 중입니다. 몇 분 뒤에 다시 물어보세요: ", "Azure still applies a role that was just given. Ask again in some minutes: ") + &role(need)
    } else if let Some(need) = needs.iter().find(|need| need["entra"] == true) {
        say("Entra 읽기 권한이 없어 일부를 읽지 못했습니다: ", "FDAI could not read a part, because a read permission in Entra is missing: ") + &role(need)
            + &say(". 콘솔 채팅에서 같은 질문을 하면 Entra 관리자에게 보낼 명령이 나옵니다.", ". Ask the same in the chat of the Console to get the command for an Entra administrator.")
    } else if needs.iter().any(|need| need["lendable"] == true) {
        say("콘솔 채팅에서 같은 질문을 하면 본인의 Azure 권한으로 한 번 더 읽을 수 있습니다.", "Ask the same in the chat of the Console to read more once with your own Azure rights.")
    } else {
        String::new()
    };
    if note.is_empty() {
        return answer.chars().take(most).collect();
    }
    let kept: String = answer.chars().take(most.saturating_sub(note.chars().count() + 2)).collect();
    format!("{}\n\n{note}", kept.trim_end())
}

fn default_label_for_route(route: &str) -> &'static str {
    let base = route.split(['?', '#']).next().unwrap_or(route);
    match base {
        "/governance/scope" => "거버넌스 스코프",
        "/governance/rules" => "거버넌스 규칙",
        "/governance/ontology" => "온톨로지 탐색",
        "/operations/hil-queue" => "승인 대기열",
        "/operations/live" => "실시간 운영",
        "/operations/incidents" => "인시던트",
        "/overview/dashboard" | "/overview/operating-outcomes" => "전체 현황",
        "/agents" | "/agents/capabilities" => "에이전트",
        "/costs" | "/costs/overview" => "비용 거버넌스",
        "/security" | "/security/posture" => "보안 현황",
        "/evidence" | "/evidence/reports" => "증적 · 보고서",
        "/settings/integrations" => "외부 연동 설정",
        "/settings/iam" => "접근 권한",
        _ if base.starts_with("/governance") => "거버넌스",
        _ if base.starts_with("/operations") => "운영",
        _ if base.starts_with("/overview") => "전체 현황",
        _ if base.starts_with("/agents") => "에이전트",
        _ if base.starts_with("/costs") => "비용",
        _ if base.starts_with("/security") => "보안",
        _ if base.starts_with("/evidence") => "증적",
        _ if base.starts_with("/settings") => "설정",
        _ => "FDAI 콘솔",
    }
}

fn is_route_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '?' | '=' | '&' | '%' | ':')
}

fn trim_route_trailing_punct(raw: &str) -> (&str, &str) {
    let mut end = raw.len();
    for (idx, ch) in raw.char_indices().rev() {
        if matches!(ch, '.' | ',' | ';' | ':' | ')' | ']' | '}' | '!' | '?') {
            end = idx;
        } else {
            break;
        }
    }
    (&raw[..end], &raw[end..])
}

pub(crate) fn is_markdown_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return false;
    }
    let cells: Vec<&str> = trimmed
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect();
    !cells.is_empty()
        && cells.iter().all(|cell| {
            !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':' | ' ')) && cell.contains('-')
        })
}

pub(crate) fn parse_markdown_table_row(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') || !trimmed.ends_with('|') || trimmed.len() < 3 {
        return None;
    }
    let cells: Vec<String> = trimmed
        .trim_matches('|')
        .split('|')
        .map(|c| c.trim().to_string())
        .collect();
    if cells.len() >= 2 && cells.iter().any(|c| !c.is_empty()) {
        Some(cells)
    } else {
        None
    }
}

fn convert_bold_and_heading(line: &str) -> String {
    let trimmed = line.trim_start();
    let heading_converted = if let Some(rest) = trimmed
        .strip_prefix("### ")
        .or_else(|| trimmed.strip_prefix("## "))
        .or_else(|| trimmed.strip_prefix("# "))
    {
        format!("*{}*", rest.trim())
    } else {
        line.to_string()
    };
    let chars: Vec<char> = heading_converted.chars().collect();
    let mut buf = String::with_capacity(heading_converted.len());
    let mut i = 0;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            buf.push('*');
            i += 2;
        } else {
            buf.push(chars[i]);
            i += 1;
        }
    }
    buf
}

fn format_route_link(
    label: &str,
    route: &str,
    base_url: &str,
    is_local: bool,
    for_slack: bool,
) -> String {
    let full_url = format!("{}{route}", base_url.trim_end_matches('/'));
    if for_slack {
        let safe_lbl = escape_slack_label(label);
        if is_local {
            format!("<{full_url}|{safe_lbl} (로컬)>")
        } else {
            format!("<{full_url}|{safe_lbl}>")
        }
    } else {
        format!("[{label}]({full_url})")
    }
}

fn rewrite_routes_in_line(line: &str, base_url: &str, is_local: bool, for_slack: bool) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 32);
    let mut i = 0;

    while i < len {
        // 0. Preserve existing Slack mrkdwn links `<https://...|...>` verbatim (prevent double wrapping).
        if bytes[i] == b'<'
            && (line[i..].starts_with("<https://") || line[i..].starts_with("<http://"))
        {
            if let Some(close_gt) = line[i + 1..].find('>') {
                out.push_str(&line[i..=i + 1 + close_gt]);
                i = i + 1 + close_gt + 1;
                continue;
            }
        }

        // 1. Markdown link `[label](/domain/...)`
        if bytes[i] == b'[' {
            if let Some(close_br) = line[i + 1..].find(']') {
                let close_br_abs = i + 1 + close_br;
                if close_br_abs + 1 < len && bytes[close_br_abs + 1] == b'(' {
                    if let Some(close_pa) = line[close_br_abs + 2..].find(')') {
                        let label = &line[i + 1..close_br_abs];
                        let target = line[close_br_abs + 2..close_br_abs + 2 + close_pa].trim();
                        if !label.is_empty() && is_allowlisted_console_route(target) {
                            out.push_str(&format_route_link(
                                label, target, base_url, is_local, for_slack,
                            ));
                            i = close_br_abs + 2 + close_pa + 1;
                            continue;
                        }
                    }
                }
            }
        }

        // 2. Backticked route `` `/domain/...` ``
        if bytes[i] == b'`' {
            if let Some(close_bt) = line[i + 1..].find('`') {
                let inner = line[i + 1..i + 1 + close_bt].trim();
                if is_allowlisted_console_route(inner) {
                    out.push_str(&format_route_link(
                        inner, inner, base_url, is_local, for_slack,
                    ));
                    i = i + 1 + close_bt + 1;
                    continue;
                }
                // Copy non-route inline code verbatim so paths inside code spans aren't mangled.
                out.push_str(&line[i..=i + 1 + close_bt]);
                i = i + 1 + close_bt + 1;
                continue;
            }
        }

        // 3. Bare or parenthesized route `/domain/...` (only at boundary, never inside URLs)
        if bytes[i] == b'/' {
            let prev_ok = i == 0 || {
                let prev_ch = line[..i].chars().next_back().unwrap_or(' ');
                prev_ch.is_whitespace() || matches!(prev_ch, '(' | '[' | ':' | ',' | '\u{00b7}')
            };
            if prev_ok {
                let mut end = i;
                for (off, ch) in line[i..].char_indices() {
                    if is_route_char(ch) {
                        end = i + off + ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let (candidate, trailing) = trim_route_trailing_punct(&line[i..end]);
                if is_allowlisted_console_route(candidate) {
                    out.push_str(&format_route_link(
                        candidate, candidate, base_url, is_local, for_slack,
                    ));
                    out.push_str(trailing);
                    i = end;
                    continue;
                }
            }
        }

        let Some(ch) = line[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Formats a console chat reply into Slack `mrkdwn` with full clickable console URLs
/// and Slack-friendly bullet lists in place of Markdown pipe tables.
#[must_use]
pub fn format_slack_reply(text: &str, base_url: &str, is_local: bool) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_code_fence = false;
    let mut idx = 0;

    while idx < lines.len() {
        let line = lines[idx];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            out_lines.push(line.to_string());
            idx += 1;
            continue;
        }
        if in_code_fence {
            out_lines.push(line.to_string());
            idx += 1;
            continue;
        }

        // Detect Markdown pipe table (`header` followed by `|---|---|` separator).
        if idx + 1 < lines.len()
            && parse_markdown_table_row(line).is_some()
            && is_markdown_table_separator(lines[idx + 1])
        {
            idx += 2; // Skip header & separator, render data rows as clean Slack bullets.
            while idx < lines.len() {
                if let Some(cells) = parse_markdown_table_row(lines[idx]) {
                    let mut parts: Vec<String> = Vec::with_capacity(cells.len());
                    for (col_i, cell) in cells.iter().enumerate() {
                        let cleaned = cell.trim().trim_matches('`').trim();
                        if cleaned.is_empty() {
                            continue;
                        }
                        let linked = rewrite_routes_in_line(cleaned, base_url, is_local, true);
                        let styled = convert_bold_and_heading(&linked);
                        if col_i == 0 {
                            parts.push(format!("*{styled}*"));
                        } else {
                            parts.push(styled);
                        }
                    }
                    if !parts.is_empty() {
                        out_lines.push(format!("• {}", parts.join(" · ")));
                    }
                    idx += 1;
                } else {
                    break;
                }
            }
            continue;
        }

        let bold_fixed = convert_bold_and_heading(line);
        let linked = rewrite_routes_in_line(&bold_fixed, base_url, is_local, true);
        out_lines.push(linked);
        idx += 1;
    }

    out_lines.join("\n")
}

/// Formats a console chat reply for Microsoft Teams (standard Markdown links).
#[must_use]
pub fn format_teams_reply(text: &str, base_url: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_code_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            out_lines.push(line.to_string());
            continue;
        }
        if in_code_fence {
            out_lines.push(line.to_string());
            continue;
        }
        out_lines.push(rewrite_routes_in_line(line, base_url, false, false));
    }
    out_lines.join("\n")
}

/// Extracts up to 4 deduplicated `(label, full_url)` read-only navigation shortcuts
/// from allowlisted console paths mentioned in `text`.
#[must_use]
pub fn extract_console_route_links(text: &str, base_url: &str) -> Vec<(String, String)> {
    let base_clean = base_url.trim_end_matches('/');
    let mut links: Vec<(String, String)> = Vec::new();
    let mut in_code_fence = false;

    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() && links.len() < MAX_ACTION_BUTTONS {
            if bytes[i] == b'/' {
                let prev_ok = i == 0 || {
                    let prev_ch = line[..i].chars().next_back().unwrap_or(' ');
                    prev_ch.is_whitespace() || matches!(prev_ch, '(' | '[' | '`' | ':' | ',')
                };
                if prev_ok {
                    let mut end = i;
                    for (off, ch) in line[i..].char_indices() {
                        if is_route_char(ch) {
                            end = i + off + ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    let (candidate, _) = trim_route_trailing_punct(&line[i..end]);
                    if is_allowlisted_console_route(candidate) {
                        let full = format!("{base_clean}{candidate}");
                        if !links.iter().any(|(_, u)| u == &full) {
                            let label = default_label_for_route(candidate).to_string();
                            links.push((label, full));
                        }
                        i = end;
                        continue;
                    }
                }
            }
            let Some(ch) = line[i..].chars().next() else {
                break;
            };
            i += ch.len_utf8();
        }
    }
    links
}

/// Truncates Slack section text safely on a line boundary without breaking `<url|label>` tokens.
fn truncate_slack_section_safe(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for line in text.lines() {
        let line_len = line.chars().count() + usize::from(!out.is_empty());
        if used + line_len > max_chars.saturating_sub(24) {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
        used += line_len;
    }
    if out.is_empty() {
        let mut sliced: String = text.chars().take(max_chars.saturating_sub(24)).collect();
        if let (Some(open), close) = (sliced.rfind('<'), sliced.rfind('>')) {
            if close.is_none_or(|c| open > c) {
                sliced.truncate(open);
            }
        }
        sliced.push_str("… (콘솔에서 전체 확인)");
        sliced
    } else {
        out.push_str("\n… (전체 내용은 콘솔에서 확인하세요)");
        out
    }
}

fn slack_section(text: &str) -> Value {
    json!({ "type": "section", "text": { "type": "mrkdwn", "text": truncate_slack_section_safe(text, MAX_SLACK_SECTION_CHARS) } })
}

/// The first table of an answer as a Slack table, with the lines before and after it. Slack takes one table
/// per message and limits its size. Other tables stay lists.
fn split_slack_table(raw: &str) -> Option<(String, Value, String)> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut in_code = false;
    let head = lines.iter().enumerate().position(|(i, line)| {
        in_code ^= line.trim_start().starts_with("```");
        !in_code && parse_markdown_table_row(line).is_some() && lines.get(i + 1).is_some_and(|next| is_markdown_table_separator(next))
    })?;
    let rows: Vec<Vec<String>> = std::iter::once(lines[head])
        .chain(lines[head + 2..].iter().copied())
        .map_while(parse_markdown_table_row)
        .collect();
    let columns = rows.iter().map(Vec::len).max()?;
    let cell = |text: Option<&String>| {
        let text = text.map(|t| table_cell_text(t)).filter(|t| !t.is_empty()).unwrap_or_else(|| String::from("-"));
        json!({ "type": "raw_text", "text": text })
    };
    let drawn: Vec<Value> = rows.iter().map(|row| (0..columns).map(|at| cell(row.get(at))).collect()).collect();
    let chars: usize = rows.iter().flatten().map(|c| c.chars().count()).sum();
    if columns > 20 || drawn.len() > 100 || chars > 9000 {
        return None;
    }
    let after = lines[head + 1 + rows.len()..].join("\n");
    Some((lines[..head].join("\n"), json!({ "type": "table", "rows": drawn }), after))
}

/// A cell holds text only, so a link leaves its label and marks disappear.
fn table_cell_text(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut rest = cell;
    while let Some(start) = rest.find('[') {
        let found = rest[start..].find("](").map(|m| start + m).and_then(|m| Some((m, m + rest[m..].find(')')?)));
        let Some((middle, end)) = found else { break };
        out.push_str(&rest[..start]);
        out.push_str(&rest[start + 1..middle]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "").trim().to_string()
}

/// Builds Slack Block Kit blocks (`section` mrkdwn + optional read-only URL `actions` buttons).
#[must_use]
pub fn build_slack_route_action_blocks(
    formatted_text: &str,
    raw_text: &str,
    base_url: &str,
    is_local: bool,
) -> Vec<Value> {
    let mut blocks = match split_slack_table(raw_text) {
        Some((before, table, after)) => {
            let text = |part: &str| Some(format_slack_reply(part.trim(), base_url, is_local)).filter(|t| !t.is_empty()).map(|t| slack_section(&t));
            [text(&before), Some(table), text(&after)].into_iter().flatten().collect()
        }
        None => vec![slack_section(formatted_text)],
    };

    let routes = extract_console_route_links(raw_text, base_url);
    if !routes.is_empty() {
        let elements: Vec<Value> = routes
            .into_iter()
            .enumerate()
            .map(|(idx, (label, url))| {
                let btn_text = if is_local {
                    format!("{label} 열기 (로컬)")
                } else {
                    format!("{label} 열기")
                };
                json!({
                    "type": "button",
                    "action_id": format!("fdai_nav_link_{idx}"),
                    "text": {
                        "type": "plain_text",
                        "text": btn_text,
                        "emoji": false
                    },
                    "url": url
                })
            })
            .collect();
        blocks.push(json!({
            "type": "actions",
            "elements": elements
        }));
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_right_ends_the_answer_with_a_link_that_survives_the_cut() {
        let reply = |need: Value| json!({ "session_insight": { "access_needs": [need] } });
        let place = json!({ "ko": "구독 운영", "en": "subscription ops" });
        let given = reply(json!({ "key": "0123abcdef012345", "role": "Monitoring Reader", "place": place }));
        let long = "가".repeat(500);
        let text = answer_with_rights(&long, &given, true, 300);
        assert!(text.chars().count() <= 300 && text.ends_with("[권한 주기](/settings/iam?tab=identities&right=0123abcdef012345)"), "{text}");
        assert!(text.contains("**Monitoring Reader** (구독 운영)"));
        assert_eq!(extract_console_route_links(&text, "https://console.example.com")[0].1, "https://console.example.com/settings/iam?tab=identities&right=0123abcdef012345");
        // A key is part of an address, so anything else gets no link.
        assert!(!answer_with_rights("x", &reply(json!({ "key": "a b)(", "role": "r", "place": place })), false, 300).contains("right="));
        assert!(answer_with_rights("x", &reply(json!({ "key": null, "only_lent": true, "lendable": true, "role": "r", "place": place })), false, 300).contains("your own Azure rights"));
        assert!(answer_with_rights("x", &reply(json!({ "key": null, "entra": true, "role": "User.ReadBasic.All", "place": place })), true, 300).contains("Entra 관리자"));
        assert_eq!(answer_with_rights("끝", &json!({}), true, 300), "끝");
    }

    #[test]
    fn local_lookalike_console_host_is_not_treated_as_local() {
        for (url, local) in [
            ("http://127.0.0.1:5290", true),
            ("http://127.8.0.1", true),
            ("http://[::1]:5290", true),
            ("https://127.evil.example", false),
            ("https://127.0.0.1.evil.example", false),
        ] {
            assert_eq!(extract_origin_if_safe(url), Some((String::from(url), local)));
        }
    }

    #[test]
    fn resolves_public_and_local_console_base_urls_safely() {
        assert_eq!(
            resolve_console_public_base_url(
                Some("https://console.example.com/overview"),
                "http://127.0.0.1:5290/api/v1/chat/messages",
            ),
            (String::from("https://console.example.com"), false)
        );
        assert_eq!(
            resolve_console_public_base_url(None, "http://127.0.0.1:5290/api/v1/chat/messages"),
            (String::from("http://127.0.0.1:5290"), true)
        );
        // Reject userinfo and non-http schemes, falling back cleanly.
        assert_eq!(
            resolve_console_public_base_url(
                Some("https://user:pass@evil.example.com"),
                "http://127.0.0.1:5290/api/v1/chat/messages",
            ),
            (String::from("http://127.0.0.1:5290"), true)
        );
        assert_eq!(
            resolve_console_public_base_url(Some("javascript:alert(1)"), "bad-url"),
            (String::from("http://127.0.0.1:5290"), true)
        );
    }

    #[test]
    fn enforces_strict_8_domain_console_route_allowlist() {
        assert!(is_allowlisted_console_route("/governance/scope"));
        assert!(is_allowlisted_console_route("/operations/hil-queue"));
        assert!(is_allowlisted_console_route("/settings/integrations?tab=delivery"));
        assert!(!is_allowlisted_console_route("/admin/secret"));
        assert!(!is_allowlisted_console_route("/governance/../etc/passwd"));
        assert!(!is_allowlisted_console_route("/governance/scope|evil"));
        assert!(!is_allowlisted_console_route("/governance/scope<script>"));
    }

    #[test]
    fn formats_slack_links_tables_and_preserves_code_fences() {
        let input = "\
### 실측 Azure 리소스 그룹 목록
| 리소스 그룹 | 리전 | 건수 |
|---|---|---|
| `rg-fdaiaks-dev-wus2` | 미국 서부 2 (`westus2`) | 1건 |
- 전체 스코프는 거버넌스 스코프(`/governance/scope`)에서 확인하세요.
- 승인 대기열([승인 대기열](/operations/hil-queue)) 및 비허용 `/admin/secret` 경로.
```bash
echo \"| keep | pipe | /governance/scope\"
```";
        let out = format_slack_reply(input, "https://console.example.com", false);
        assert!(out.contains("*실측 Azure 리소스 그룹 목록*"));
        assert!(out.contains("• *rg-fdaiaks-dev-wus2* · 미국 서부 2 (`westus2`) · 1건"));
        assert!(out.contains("<https://console.example.com/governance/scope|/governance/scope>"));
        assert!(out.contains("<https://console.example.com/operations/hil-queue|승인 대기열>"));
        assert!(!out.contains("https://console.example.com/admin/secret"));
        assert!(out.contains("echo \"| keep | pipe | /governance/scope\""));

        let local_out = format_slack_reply("확인: (`/governance/scope`)", "http://127.0.0.1:5290", true);
        assert!(local_out.contains("<http://127.0.0.1:5290/governance/scope|/governance/scope (로컬)>"));
    }

    #[test]
    fn the_first_table_of_an_answer_becomes_a_slack_table() {
        let raw = "## 요약\n| 이름 | 수 |\n|---|---|\n| **a** [열기](/operations/live) | 3 |\n| `b` | |\n끝\n| x | y |\n|---|---|\n| 1 | 2 |";
        let blocks = build_slack_route_action_blocks("", raw, "https://console.example.com", false);
        let kinds: Vec<_> = blocks.iter().filter_map(|b| b["type"].as_str()).collect();
        assert_eq!(kinds, ["section", "table", "section", "actions"]);
        let cells: Vec<Vec<&str>> = blocks[1]["rows"].as_array().into_iter().flatten()
            .map(|row| row.as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect()).collect();
        assert_eq!(cells, [["이름", "수"], ["a 열기", "3"], ["b", "-"]]);
        assert!(blocks[2]["text"]["text"].as_str().is_some_and(|t| t.starts_with("끝") && t.contains("• *1*")));
        assert!(split_slack_table("```\n| a | b |\n|---|---|\n```").is_none());
        let long = format!("| a | b |\n|---|---|\n{}", "| 1 | 2 |\n".repeat(100));
        assert!(split_slack_table(&long).is_none());
    }

    #[test]
    fn builds_deduplicated_block_kit_buttons_and_teams_links() {
        let raw = "거버넌스(`/governance/scope`), 중복(`/governance/scope`), 승인(`/operations/hil-queue`), 무시(`/internal/raw`)";
        let formatted = format_slack_reply(raw, "https://console.example.com", false);
        let blocks = build_slack_route_action_blocks(&formatted, raw, "https://console.example.com", false);
        assert_eq!(blocks.len(), 2);
        let elems = blocks[1].get("elements").and_then(Value::as_array);
        assert_eq!(elems.map(Vec::len), Some(2));
        assert_eq!(
            elems.and_then(|a| a.first()).and_then(|e| e.get("url")).and_then(Value::as_str),
            Some("https://console.example.com/governance/scope")
        );

        let teams = format_teams_reply("[거버넌스 스코프](/governance/scope) 및 `/operations/hil-queue`", "https://console.example.com");
        assert!(teams.contains("[거버넌스 스코프](https://console.example.com/governance/scope)"));
        assert!(teams.contains("[/operations/hil-queue](https://console.example.com/operations/hil-queue)"));

        // Hardening: idempotency on already-formatted Slack mrkdwn links & safe truncation.
        let already = "참고: <https://console.example.com/governance/scope|거버넌스>";
        assert_eq!(format_slack_reply(already, "https://console.example.com", false), already);
        let long_single = format!("{}<https://console.example.com/governance/scope|링크>", "a".repeat(2880));
        let truncated = truncate_slack_section_safe(&long_single, 2900);
        assert!(!truncated.ends_with("<https://console.example.com"));
        assert_eq!(truncated.matches('<').count(), truncated.matches('>').count());
    }
}
