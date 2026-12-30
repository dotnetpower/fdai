// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Attached logs, settings and code, read line by line. The counts cover every line of the file and are
//! made here, never by the model. Of the lines themselves, those that matter most for the question are
//! shown with their numbers.

use super::chat_attachment_document::{AttachedDocument, LINES};
use super::redact_sensitive_text;
use std::collections::{BTreeMap, BTreeSet};

/// Lines of one block. A block is shown whole or not at all.
pub(super) const BLOCK_LINES: usize = 20;
/// Characters of the blocks that wait for the question. The counts are made before this cut.
const KEPT_CHARS: usize = 3_000_000;
const LINE_CHARS: usize = 600;
const SHOWN_GROUPS: usize = 15;
const SHOWN_PERIODS: usize = 24;
/// A message that came at most this often is rare.
const RARE: usize = 3;
/// More kinds of messages than this are no groups anymore.
const MAX_GROUPS: usize = 5_000;

const LOGS: [&str; 5] = ["log", "out", "err", "trace", "stdout"];
const SETTINGS: [&str; 26] = [
    "yaml", "yml", "tf", "tfvars", "hcl", "bicep", "xml", "ini", "conf", "cfg", "config", "toml", "properties", "sh", "ps1", "kql",
    "sql", "py", "js", "ts", "go", "rs", "java", "cs", "dockerfile", "diff",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Error,
    Warning,
    Other,
}

/// `error=0` and `err: null` are no errors.
fn says_none(rest: &str) -> bool {
    let rest = rest.trim_start_matches(['"', '\'', ' ']);
    let Some(value) = rest.strip_prefix([':', '=']) else { return false };
    let value = value.trim_start_matches(['"', '\'', ' ']).to_ascii_lowercase();
    ["0", "none", "null", "false", "nil", "\"", ",", "}"].iter().any(|none| {
        value.strip_prefix(none).is_some_and(|after| !after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.'))
    })
}

/// The first word that names a level decides. A line without one counts by the words of a failure.
fn level_of(line: &str) -> Level {
    let mut failed = false;
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_alphabetic() {
            at += 1;
            continue;
        }
        let end = bytes[at..].iter().position(|b| !b.is_ascii_alphanumeric()).map_or(bytes.len(), |n| at + n);
        let word = line[at..end].to_ascii_lowercase();
        match word.as_str() {
            "error" | "err" | "fatal" | "critical" | "crit" | "panic" | "severe" | "emerg" if !says_none(&line[end..]) => return Level::Error,
            "warn" | "warning" if !says_none(&line[end..]) => return Level::Warning,
            "info" | "debug" | "trace" | "notice" | "information" | "verbose" => return Level::Other,
            "failed" | "failure" | "traceback" | "panicked" | "oomkilled" => failed |= !says_none(&line[end..]),
            _ => failed |= word.len() > 9 && word.ends_with("exception"),
        }
        at = end;
    }
    // `"GET /x HTTP/1.1" 503 12` of a web server.
    let status = line.split("\" ").nth(1).and_then(|rest| rest.split(' ').next()).filter(|s| s.len() == 3 && line.contains("HTTP/"));
    match status.and_then(|s| s.parse::<u16>().ok()) {
        Some(500..=599) => Level::Error,
        _ if failed => Level::Error,
        _ => Level::Other,
    }
}

/// `2026-12-29 10:23` as the line writes it, and where the time ends.
fn time_of(line: &str) -> Option<(String, usize)> {
    let bytes = line.as_bytes();
    let form = b"dddd-dd-ddTdd:dd";
    let fits = |at: usize| {
        bytes[at..at + form.len()].iter().zip(form).all(|(b, f)| match f {
            b'd' => b.is_ascii_digit(),
            b'T' => matches!(b, b'T' | b' '),
            f => b == f,
        })
    };
    let at = (0..bytes.len().min(200).saturating_sub(form.len() - 1)).find(|at| fits(*at))?;
    let end = bytes[at + form.len()..].iter().position(|b| !(b.is_ascii_digit() || b":.,Z+".contains(b))).map_or(bytes.len(), |n| at + form.len() + n);
    Some((line[at..at + form.len()].replace('T', " "), end))
}

/// What the times of the file mean, from the end of the first one.
fn zone_of(time: &str) -> String {
    let time = time.trim_end_matches([',', '.', ':']);
    let offset = time.rfind('+').map(|at| &time[at..]).filter(|o| o.len() >= 3);
    match offset {
        _ if time.ends_with('Z') => String::from("All times of the file are UTC. Write UTC next to them, or convert them and name the zone."),
        Some(offset) if offset[1..].bytes().all(|b| b == b'0' || b == b':') => String::from("All times of the file are UTC. Write UTC next to them, or convert them and name the zone."),
        Some(offset) => format!("All times of the file are UTC{offset}. Name that zone next to them."),
        None => String::from("The file does not say its time zone, so name none, and never call it Korean time or UTC."),
    }
}

/// The message without what changes from line to line.
fn kind_of(line: &str) -> String {
    let rest = time_of(line).map_or(line, |(_, end)| line.get(end..).unwrap_or(line));
    let mut out = String::new();
    for word in rest.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        // `request=1231232a87` and `/orders/1f0c…` hold an id behind a sign.
        for token in word.split_inclusive(|c: char| "=/:,;\"'()[]{}<>|@".contains(c)) {
            let core = token.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
            let digits = core.bytes().filter(u8::is_ascii_digit).count();
            let id = digits > 0 && ((core.len() >= 8 && core.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')) || (core.len() >= 16 && digits >= 4));
            if id {
                out.push('#');
                out.push_str(&token[core.len()..]);
                continue;
            }
            let mut last = ' ';
            for c in token.chars() {
                let c = if c.is_ascii_digit() { '#' } else { c };
                if c != '#' || last != '#' {
                    out.push(c);
                }
                last = c;
            }
        }
        if out.len() > 200 {
            break;
        }
    }
    out.chars().take(200).collect()
}

/// A program or a server that gives up says so once, among thousands of smaller errors.
fn is_fatal(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .take(40)
        .any(|word| ["fatal", "critical", "crit", "panic", "panicked", "emerg", "oomkilled"].iter().any(|w| word.eq_ignore_ascii_case(w)))
}

struct Group {
    count: usize,
    first: usize,
    last: usize,
    from: String,
    to: String,
    fatal: bool,
}

fn cut(line: &str, chars: usize) -> String {
    if line.chars().count() <= chars { line.to_string() } else { format!("{}…", line.chars().take(chars).collect::<String>()) }
}

fn group_lines(name: &str, groups: &BTreeMap<String, Group>, lines: &[&str], total: usize) -> Vec<String> {
    if total == 0 {
        return vec![format!("{name}: 0 lines")];
    }
    let mut ranked: Vec<&Group> = groups.values().collect();
    ranked.sort_by(|a, b| b.fatal.cmp(&a.fatal).then(b.count.cmp(&a.count)).then(a.first.cmp(&b.first)));
    let fatal: usize = ranked.iter().filter(|g| g.fatal).map(|g| g.count).sum();
    let split = if fatal > 0 { format!(" ({} at the level error, {fatal} fatal, critical or panic)", total - fatal) } else { String::new() };
    let mut out = vec![format!("{name}: {total} lines{split} in {} kinds of messages, {}the most frequent first", ranked.len(), if fatal > 0 { "the fatal ones and then " } else { "" })];
    for group in ranked.iter().take(SHOWN_GROUPS) {
        let times = if group.from.is_empty() { String::new() } else { format!(", from {} to {}", group.from, group.to) };
        let fatal = if group.fatal { "FATAL, " } else { "" };
        out.push(format!("- {fatal}{} times, lines {} to {}{times}: {}", group.count, group.first, group.last, cut(lines[group.first - 1].trim(), 260)));
    }
    if ranked.len() > SHOWN_GROUPS {
        let rest: usize = ranked[SHOWN_GROUPS..].iter().map(|g| g.count).sum();
        out.push(format!("- {rest} more lines of {} other kinds", ranked.len() - SHOWN_GROUPS));
    }
    out
}

fn is_a_log(lines: &[&str]) -> bool {
    let sample = lines.iter().filter(|l| !l.trim().is_empty()).take(200);
    let (mut all, mut dated) = (0, 0);
    for line in sample {
        all += 1;
        dated += usize::from(time_of(line).is_some_and(|(_, end)| end < 60));
    }
    all >= 5 && dated * 3 >= all
}

/// Every line without the secrets that are known by their form. The number of lines stays the same,
/// because an answer names them.
fn without_secrets(text: &str) -> Vec<String> {
    const MASK: &str = "[REDACTED]";
    // A Kubernetes secret holds only secrets, whatever their names are.
    let mut secret_parts = text.split("\n---").map(|part| part.lines().any(|line| line.trim_end() == "kind: Secret"));
    let mut in_secret = secret_parts.next().unwrap_or(false);
    let (mut in_key, mut data_at, mut secret_name) = (false, None, false);
    let masked_value = |line: &str| line.split_once(':').filter(|(_, value)| !value.trim().is_empty()).map(|(name, _)| format!("{name}: {MASK}"));
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if n > 0 && line.starts_with("---") {
            (in_secret, data_at) = (secret_parts.next().unwrap_or(false), None);
        }
        if in_key {
            in_key = !line.contains("-----END");
            out.push(String::from(MASK));
            continue;
        }
        if line.contains("PRIVATE KEY-----") && line.contains("-----BEGIN") {
            in_key = !line.contains("-----END");
            out.push(String::from("[REDACTED_PRIVATE_KEY]"));
            continue;
        }
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if in_secret && matches!(trimmed.trim_end(), "data:" | "stringData:") {
            data_at = Some(indent);
        } else if let Some(at) = data_at {
            if indent > at {
                out.push(masked_value(line).unwrap_or_else(|| String::from(MASK)));
                continue;
            }
            data_at = if trimmed.is_empty() { data_at } else { None };
        }
        // `- name: DB_PASSWORD` with `value: x` on the next line.
        if secret_name && trimmed.starts_with("value:") {
            secret_name = false;
            out.push(masked_value(line).unwrap_or_else(|| line.to_string()));
            continue;
        }
        if let Some(name) = trimmed.trim_start_matches("- ").strip_prefix("name:") {
            let name = name.to_ascii_lowercase();
            secret_name = ["password", "passwd", "secret", "token", "key", "credential", "connection"].iter().any(|word| name.contains(word));
        }
        out.push(redact_sensitive_text(line).replace('\n', " "));
    }
    out
}

/// The file line by line. `None` when it is no text that is read this way.
pub(super) fn read_lines(name: &str, extension: &str, bytes: &[u8]) -> Option<AttachedDocument> {
    let named_log = LOGS.contains(&extension);
    let settings = SETTINGS.contains(&extension);
    if !named_log && !settings && !matches!(extension, "txt" | "md") && extension != name.to_ascii_lowercase() {
        return None;
    }
    if bytes.iter().take(4_096).any(|b| *b == 0) {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    // Logs about persons have their own way, which shows no name and no address to the model.
    let head: String = text.chars().take(6_000).collect();
    if head.trim_start().starts_with(['{', '[']) && ["userPrincipalName", "UserId", "UserPrincipalName", "callerIpAddress"].iter().any(|key| head.contains(key)) {
        return None;
    }
    let safe = without_secrets(text);
    let lines: Vec<&str> = safe.iter().map(String::as_str).collect();
    let log = !settings && (named_log || is_a_log(&lines));
    if (!log && !settings) || text.trim().is_empty() {
        return None;
    }
    let (mut overview, mut notable) = (vec![format!("{name}: {} lines, {} KB", lines.len(), bytes.len().div_ceil(1024))], BTreeSet::new());
    if log {
        count(&lines, &mut overview, &mut notable);
    } else {
        overview.push(String::from("Each · at the beginning of a line stands for one space of its indentation. Write spaces when you quote it."));
    }
    let (parts, notable) = blocks_of(&lines, &notable, &mut overview, log);
    Some(AttachedDocument { unit: String::from(LINES), total_parts: parts.len(), parts, overview, notable, ..AttachedDocument::default() })
}

/// What a log says over all rows of a table, or the rows that tell of an error when it is no log.
pub(super) fn notable_rows(rows: &[String], overview: &mut Vec<String>) -> BTreeSet<usize> {
    let lines: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut notable = BTreeSet::new();
    if is_a_log(&lines) {
        count(&lines, overview, &mut notable);
    } else {
        let failed: Vec<usize> = (1..=lines.len()).filter(|n| level_of(lines[n - 1]) == Level::Error).collect();
        let shown: Vec<String> = failed.iter().take(60).map(ToString::to_string).collect();
        overview.push(format!("rows with a word for an error or a failure: {}{}{}", failed.len(), if shown.is_empty() { "" } else { ", rows " }, shown.join(", ")));
        notable.extend(failed.into_iter().take(200));
    }
    notable
}

/// The lines in blocks, those that matter first when not all can be kept, and which blocks are notable.
pub(super) fn blocks_of<T: AsRef<str>>(lines: &[T], notable: &BTreeSet<usize>, overview: &mut Vec<String>, log: bool) -> (Vec<(usize, String)>, BTreeSet<usize>) {
    let blocks: Vec<(usize, String)> = lines
        .chunks(BLOCK_LINES)
        .enumerate()
        .map(|(n, block)| {
            let shown: Vec<String> = block
                .iter()
                .map(|line| {
                    let line = line.as_ref().replace('\t', "  ");
                    let indent = if log { 0 } else { line.len() - line.trim_start_matches(' ').len() };
                    format!("{}{}", "·".repeat(indent.min(40)), cut(line.trim(), LINE_CHARS))
                })
                .collect();
            (n * BLOCK_LINES + 1, shown.join("\n"))
        })
        .collect();
    let total = blocks.len();
    let notable: BTreeSet<usize> = notable.iter().map(|line| (line - 1) / BLOCK_LINES).collect();
    let mut order: Vec<usize> = (0..total).collect();
    order.sort_by_key(|n| (!(*n < 2 || n + 2 >= total || notable.contains(n)), *n));
    let mut size = 0;
    let kept: BTreeSet<usize> = order
        .into_iter()
        .take_while(|n| {
            size += blocks[*n].1.len();
            size <= KEPT_CHARS || *n == 0
        })
        .collect();
    if kept.len() < total {
        overview.push(format!("The file is large: the counts cover all of it, but only {} of its {} lines can be shown for a question. Never say that something else is not in the file.", kept.len() * BLOCK_LINES, lines.len()));
    }
    let parts: Vec<(usize, String)> = blocks.into_iter().enumerate().filter(|(n, (_, text))| kept.contains(n) && !text.trim().is_empty()).map(|(_, block)| block).collect();
    let notable = parts.iter().enumerate().filter(|(_, (first, _))| notable.contains(&((first - 1) / BLOCK_LINES))).map(|(n, _)| n).collect();
    (parts, notable)
}

/// The levels, the kinds of messages and when they came. `notable` gets the first and last line of each kind.
fn count(lines: &[&str], overview: &mut Vec<String>, notable: &mut BTreeSet<usize>) {
    let mut groups: [BTreeMap<String, Group>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut totals = [0_usize; 2];
    let mut errors_at: BTreeMap<String, usize> = BTreeMap::new();
    let mut others: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let (mut oldest, mut newest, mut now) = (String::new(), String::new(), String::new());
    for (n, line) in lines.iter().enumerate() {
        if let Some((time, _)) = time_of(line) {
            if oldest.is_empty() || time < oldest {
                oldest.clone_from(&time);
            }
            if time > newest {
                newest.clone_from(&time);
            }
            now = time;
        }
        let which = match level_of(line) {
            Level::Error => 0,
            Level::Warning => 1,
            Level::Other => {
                note_other(&mut others, line, n + 1);
                continue;
            }
        };
        totals[which] += 1;
        if which == 0 && !now.is_empty() {
            *errors_at.entry(now.clone()).or_default() += 1;
        }
        let kind = kind_of(line);
        let known = &mut groups[which];
        let kind = if known.len() >= MAX_GROUPS && !known.contains_key(&kind) { String::from("(other)") } else { kind };
        let group = known.entry(kind).or_insert_with(|| Group { count: 0, first: n + 1, last: n + 1, from: now.clone(), to: now.clone(), fatal: which == 0 && is_fatal(line) });
        (group.count, group.last, group.to) = (group.count + 1, n + 1, now.clone());
    }
    if !oldest.is_empty() {
        let zone = lines.iter().find_map(|line| time_of(line).map(|(_, end)| zone_of(&line[..end]))).unwrap_or_default();
        overview.push(format!("time in the file: from {oldest} to {newest}. {zone}"));
    }
    overview.extend(group_lines("lines with an error", &groups[0], lines, totals[0]));
    overview.extend(group_lines("lines with a warning", &groups[1], lines, totals[1]));
    // By hour, or by minute when everything happened in a short time.
    let by = |chars: usize| {
        let mut sums: BTreeMap<&str, usize> = BTreeMap::new();
        for (time, count) in &errors_at {
            *sums.entry(&time[..chars]).or_default() += count;
        }
        sums
    };
    let (hours, minutes) = (by(13), by(16));
    let (unit, sums) = if hours.len() > 2 || minutes.len() > SHOWN_PERIODS * 2 { ("hour", hours) } else { ("minute", minutes) };
    if sums.len() > 1 {
        let mut most: Vec<(&str, usize)> = sums.into_iter().collect();
        let all = most.len();
        most.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        most.truncate(SHOWN_PERIODS);
        most.sort_unstable();
        let shown: Vec<String> = most.iter().map(|(time, count)| format!("{time}={count}")).collect();
        overview.push(format!("errors by {unit}{}: {}", if all > shown.len() { format!(" (the {} highest of {all})", shown.len()) } else { String::new() }, shown.join(", ")));
    }
    for group in groups[0].values() {
        notable.extend([group.first, group.last]);
    }
    let rare = rare_before_errors(&others, &groups[0]);
    if !rare.is_empty() {
        overview.push(String::from("rare messages without an error, those that came last before a kind of error began. A change of settings, a start or a stop among them is a likely cause, so check their time and what they change:"));
        overview.extend(rare.iter().map(|n| format!("- line {n}: {}", cut(lines[n - 1].trim(), 260))));
        notable.extend(rare);
    }
}

/// Where a kind of message without an error came. Of a frequent kind only that it is frequent matters.
fn note_other(others: &mut BTreeMap<String, Vec<usize>>, line: &str, number: usize) {
    if line.trim().is_empty() {
        return;
    }
    let kind = kind_of(line);
    if let Some(at) = others.get_mut(&kind) {
        if at.len() <= RARE {
            at.push(number);
        }
    } else if others.len() < MAX_GROUPS {
        others.insert(kind, vec![number]);
    }
}

/// The rare messages that are nearest before the first line of an error, in the order of the file.
fn rare_before_errors(others: &BTreeMap<String, Vec<usize>>, errors: &BTreeMap<String, Group>) -> BTreeSet<usize> {
    // In a file where nearly every line is a kind of its own, rare says nothing.
    if others.len() >= MAX_GROUPS {
        return BTreeSet::new();
    }
    let rare: BTreeSet<usize> = others.values().filter(|at| at.len() <= RARE).flatten().copied().collect();
    let mut ranked: Vec<&Group> = errors.values().collect();
    ranked.sort_by(|a, b| b.fatal.cmp(&a.fatal).then(b.count.cmp(&a.count)));
    ranked.iter().take(SHOWN_GROUPS / 3).flat_map(|group| rare.range(..group.first).rev().take(RARE)).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_read_from_its_word_and_not_from_a_zero() {
        for error in ["2026-12-29T01:00:00Z ERROR db timeout", "{\"level\":\"error\",\"msg\":\"x\"}", "System.TimeoutException: x", "1.2.3.4 - - [x] \"GET /a HTTP/1.1\" 503 12", "Traceback (most recent call last):", "job failed"] {
            assert_eq!(level_of(error), Level::Error, "{error}");
        }
        for fine in ["INFO finished errors=0", "done error=0", "{\"level\":\"info\",\"error\":null}", "INFO the last request failed and was repeated", "\"GET /a HTTP/1.1\" 200 500", "failed: 0", "한국어 줄"] {
            assert_eq!(level_of(fine), Level::Other, "{fine}");
        }
        assert_eq!(level_of("[WARN] slow"), Level::Warning);
    }

    #[test]
    fn a_long_log_is_counted_whole_and_its_rare_error_is_shown() {
        let mut lines: Vec<String> = (0..60_000).map(|n| format!("2026-12-29T{:02}:{:02}:00Z INFO request {n} ok", n / 3600, n / 60 % 60)).collect();
        for n in (0..500).map(|n| 20_000 + n * 7) {
            lines[n] = format!("2026-12-29T05:{:02}:01Z ERROR timeout after {n} ms at 10.0.0.{}", n % 60, n % 9);
        }
        lines[19_990] = String::from("2026-12-29T05:33:10Z INFO [config] reload: workers 4 -> 12");
        for n in 0..500 {
            lines[20_000 + n * 7].push_str(&format!(" request={:010x}", n * 7_654_321 + 0xa1));
        }
        lines[41_234] = String::from("2026-12-29T11:27:00Z FATAL disk is full on /data");
        let read = read_lines("app.log", "log", lines.join("\n").as_bytes()).expect("log");
        let all = read.overview.join("\n");
        assert!(all.contains("lines with an error: 501 lines (500 at the level error, 1 fatal, critical or panic) in 2 kinds") && all.contains("- line 19991: 2026-12-29T05:33:10Z INFO [config] reload") && all.contains("- 500 times, lines 20001 to 23494"), "{all}");
        assert!(all.contains("time in the file: from 2026-12-29 00:00 to 2026-12-29 16:39") && all.contains("2026-12-29 11=1"), "{all}");
        let shown = read.parts.iter().enumerate().filter(|(n, _)| read.notable.contains(n)).any(|(_, (_, text))| text.contains("disk is full"));
        assert!(shown);
    }

    #[test]
    fn secrets_are_gone_and_the_lines_keep_their_numbers() {
        let text = "kind: Deployment\nenv:\n  - name: DB_PASSWORD\n    value: hunter2\n  - name: MODE\n    value: fast\n---\nkind: Secret\ndata:\n  tls.crt: QUJD\n  long: |\n    WFla\ntype: Opaque\n---\nkey: |\n  -----BEGIN RSA PRIVATE KEY-----\n  MIIEabc\n  -----END RSA PRIVATE KEY-----\nlast: 1";
        let safe = without_secrets(text);
        assert_eq!(safe.len(), text.lines().count());
        let all = safe.join("\n");
        for secret in ["hunter2", "QUJD", "WFla", "MIIE"] {
            assert!(!all.contains(secret), "{all}");
        }
        assert!(all.contains("value: fast") && all.contains("type: Opaque") && all.ends_with("last: 1"), "{all}");
    }

    #[test]
    fn the_time_zone_comes_from_the_file() {
        let zone = |line: &str| zone_of(&line[..time_of(line).expect("a time").1]);
        assert!(zone("2026-12-29T01:00:00.123Z ERROR x").contains("are UTC. "));
        assert!(zone("[2026-12-29T01:00:00+00:00] x").contains("are UTC. "));
        assert!(zone("2026-12-29T01:00:00+09:00 x").contains("are UTC+09:00."));
        assert!(zone("2026-12-29 01:00:00,123 x").contains("does not say"));
    }

    #[test]
    fn settings_keep_their_lines_and_their_indentation() {
        let read = read_lines("deploy.yaml", "yaml", b"spec:\n  replicas: 2\n").expect("yaml");
        assert_eq!(read.parts, [(1, String::from("spec:\n··replicas: 2"))]);
        assert!(read_lines("Dockerfile", "dockerfile", b"FROM x").is_some());
        assert!(read_lines("notes.txt", "txt", "회의록\n내용\n".as_bytes()).is_none(), "a text without times stays a document");
        assert!(read_lines("table.csv", "csv", b"a,b\n1,2").is_none() && read_lines("x.log", "log", b"\0\x01").is_none());
    }
}
