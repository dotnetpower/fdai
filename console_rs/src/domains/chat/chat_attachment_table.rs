// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The rows of an attached table for the model, only with the setting on. E-mail and IP addresses get a
//! number instead, the same one everywhere in the file, so that rows of one person still belong together.

use super::chat_attachment_document::{AttachedDocument, LINES};
use super::chat_attachment_log::{blocks_of, notable_rows};
use super::planned_evidence::post_to_operator;
use super::{redact_sensitive_text, SafeAuthHeaders};
use crate::repos::chat::LookupResult;
use crate::AppState;
use std::collections::BTreeMap;
use fdai_domain_core::conversation_grounding::table_math::{calculate, Table};
use serde_json::{json, Value};
use std::net::IpAddr;

pub(super) const TABLE_ROWS: &str = "FDAI_CHAT_TABLE_ROWS_TO_MODEL";
const MAX_COLUMNS: usize = 60;
const CELL_CHARS: usize = 300;
/// A column with more different values than this is described by its numbers or not at all.
const MAX_VALUES: usize = 20;
/// The rows that show how the values are written.
const SAMPLE_ROWS: usize = 3;
const CHOICE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(25);

#[derive(Default)]
struct Mask {
    known: BTreeMap<String, String>,
    emails: usize,
    addresses: usize,
}

impl Mask {
    fn number(&mut self, value: &str, email: bool) -> String {
        if let Some(name) = self.known.get(&value.to_lowercase()) {
            return name.clone();
        }
        let (count, word) = if email { (&mut self.emails, "email") } else { (&mut self.addresses, "IP") };
        *count += 1;
        let name = format!("[{word} {count}]");
        self.known.insert(value.to_lowercase(), name.clone());
        name
    }

    fn cell(&mut self, raw: &str) -> String {
        let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut out = String::with_capacity(text.len());
        let inside = |c: char| c.is_alphanumeric() || "@._%+-:'".contains(c);
        for piece in text.split_inclusive(|c: char| !inside(c)) {
            let word = piece.trim_end_matches(|c: char| !inside(c));
            let core = word.trim_matches(|c| ".:'-".contains(c));
            let start = word.find(core).unwrap_or(0);
            // `mailto:a@b.c`, `host:10.0.0.1:443` and `::1`.
            let email = core.rsplit(':').next().filter(|part| part.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.len() > 1));
            let address = [word, core].into_iter().chain(core.split(':')).find(|part| part.parse::<IpAddr>().is_ok() && part.len() > 2);
            match (email, address) {
                (Some(found), _) => {
                    let name = self.number(found, true);
                    out.push_str(&word[..start]);
                    out.push_str(&core.replacen(found, &name, 1));
                    out.push_str(&word[start + core.len()..]);
                }
                (_, Some(found)) => {
                    let name = self.number(found, false);
                    out.push_str(&word.replacen(found, &name, 1));
                }
                _ => out.push_str(word),
            }
            out.push_str(&piece[word.len()..]);
        }
        let safe = redact_sensitive_text(&out);
        if safe.chars().count() > CELL_CHARS { format!("{}…", safe.chars().take(CELL_CHARS).collect::<String>()) } else { safe }
    }
}

#[derive(Default)]
struct Column {
    values: BTreeMap<String, usize>,
    many: bool,
    filled: usize,
    numbers: usize,
    sum: f64,
    least: f64,
    most: f64,
}

impl Column {
    fn add(&mut self, value: &str) {
        if value.is_empty() {
            return;
        }
        self.filled += 1;
        if let Some(number) = value.replace(',', "").parse::<f64>().ok().filter(|n| n.is_finite()) {
            (self.least, self.most) = if self.numbers == 0 { (number, number) } else { (self.least.min(number), self.most.max(number)) };
            self.numbers += 1;
            self.sum += number;
        }
        if !self.many {
            *self.values.entry(value.to_string()).or_default() += 1;
            self.many = self.values.len() > MAX_VALUES;
        }
    }

    fn line(&self, name: &str, rows: usize) -> String {
        let mut line = format!("- column {name}: {} of {rows} rows filled", self.filled);
        if self.numbers > 0 && self.numbers == self.filled {
            line.push_str(&format!(", numbers from {} to {}, sum {}, average {:.3}", self.least, self.most, (self.sum * 1000.0).round() / 1000.0, self.sum / self.numbers as f64));
        }
        if !self.many && self.filled > 0 && (self.values.len() < self.filled || self.filled <= 5) {
            let mut values: Vec<(&String, &usize)> = self.values.iter().collect();
            values.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let shown: Vec<String> = values.iter().map(|(value, count)| format!("{}={count}", value.chars().take(60).collect::<String>())).collect();
            line.push_str(&format!(", values: {}", shown.join("; ")));
        } else if self.many {
            line.push_str(&format!(", more than {MAX_VALUES} different values"));
        }
        line
    }
}

fn is_secret_name(name: &str) -> bool {
    let name: String = name.to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    ["password", "passwd", "secret", "token", "apikey", "accesskey", "accountkey", "privatekey", "connectionstring"].iter().any(|word| name.contains(word))
}

pub(super) fn table_document(file: &str, headers: &[String], rows: &[Vec<String>]) -> AttachedDocument {
    let mut mask = Mask::default();
    let names: Vec<String> = headers.iter().take(MAX_COLUMNS).enumerate().map(|(n, name)| if name.trim().is_empty() { format!("column {}", n + 1) } else { mask.cell(name.trim_start_matches('\u{feff}')) }).collect();
    let mut columns: Vec<Column> = names.iter().map(|_| Column::default()).collect();
    let mut lines = Vec::with_capacity(rows.len());
    let mut table = Table { columns: names.clone(), rows: Vec::with_capacity(rows.len()) };
    for row in rows.iter().filter(|row| row.iter().any(|cell| !cell.trim().is_empty())) {
        let mut cells = Vec::new();
        let mut kept = Vec::with_capacity(names.len());
        for ((name, column), cell) in names.iter().zip(&mut columns).zip(row) {
            let value = if cell.trim().is_empty() {
                kept.push(String::new());
                continue;
            } else if is_secret_name(name) {
                String::from("[REDACTED]")
            } else {
                mask.cell(cell)
            };
            column.add(&value);
            cells.push(format!("{name}={value}"));
            kept.push(value);
        }
        table.rows.push(kept);
        lines.push(cells.join(" | "));
    }
    let mut overview = vec![
        format!("{file}: a table with {} rows and {} columns. Each numbered line below is one row, and the number is the row number without the header: row 1 is the first row under the header. Say row, not line.", lines.len(), headers.len()),
        String::from("E-mail and IP addresses are masked. The same number stands for the same address in the whole file. Secret columns are left out."),
    ];
    if headers.len() > MAX_COLUMNS {
        overview.push(format!("Only the first {MAX_COLUMNS} columns were read."));
    }
    overview.extend(names.iter().zip(&columns).map(|(name, column)| column.line(name, lines.len())));
    let notable = notable_rows(&lines, &mut overview);
    let (parts, notable) = blocks_of(&lines, &notable, &mut overview, true);
    AttachedDocument { unit: String::from(LINES), total_parts: parts.len(), parts, overview, notable, table, files: Vec::new(), masked: mask.known.into_iter().map(|(address, name)| (hash_of(&address), name)).collect() }
}

fn hash_of(address: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(address.as_bytes())
}

/// A question that names an address asks for rows that hold only its masked name.
fn with_masked_names(question: &str, masked: &BTreeMap<String, String>) -> String {
    let inside = |c: char| c.is_alphanumeric() || "@._%+-:'".contains(c);
    question.split_inclusive(|c: char| !inside(c)).map(|piece| {
        let word = piece.trim_end_matches(|c: char| !inside(c)).trim_matches(|c| ".:'-".contains(c));
        // `kim@contoso.example의` and `10.1.2.3에서` carry a Korean ending.
        let core = word.trim_end_matches(|c: char| !c.is_ascii());
        match masked.get(&hash_of(&core.to_lowercase())) {
            Some(name) => piece.replacen(core, name, 1),
            None => piece.to_string(),
        }
    }).collect()
}

pub(super) fn with_masked_names_of(question: &str, document: &AttachedDocument) -> String {
    with_masked_names(question, &document.masked)
}

/// What the question needs from all rows of the table, calculated here. A model only chooses the
/// calculations. `None` when the question needs none or no model can choose.
pub(super) async fn calculated(state: &AppState, auth: &SafeAuthHeaders, file: &str, document: &AttachedDocument, question: &str, history: &str) -> Option<(LookupResult, Value)> {
    if document.table.rows.is_empty() {
        return None;
    }
    let asked = with_masked_names(question, &document.masked);
    let sample: Vec<String> = document.parts.first().map(|(_, text)| text.lines().take(SAMPLE_ROWS).map(String::from).collect()).unwrap_or_default();
    let columns = document.overview.join("\n");
    let (mut lines, mut problems, mut usage) = (Vec::new(), Vec::new(), Value::Null);
    // A wrong name of a column or a value is corrected once.
    for _ in 0..2 {
        let ask = json!({"question": asked, "history": history, "table_columns": columns, "table_rows": sample.join("\n"), "problem": problems.join("\n")});
        let reply = post_to_operator(&state.upstream, auth, "/chat/next-reads", &ask, CHOICE_DEADLINE).await.filter(|reply| reply["available"] == true);
        let Some(reply) = reply else { break };
        let mut sum = (!usage.is_null()).then(|| usage.clone());
        super::azure_investigation::add_usage(&mut sum, &reply["usage"]);
        usage = sum.unwrap_or(Value::Null);
        let outcomes = calculate(&document.table, reply["calculations"].as_array().map(Vec::as_slice).unwrap_or_default());
        lines = outcomes.iter().flat_map(|one| one.lines.clone()).collect();
        problems = outcomes.into_iter().filter_map(|one| one.problem).collect();
        if problems.is_empty() {
            break;
        }
    }
    if lines.is_empty() && problems.is_empty() {
        return None;
    }
    let mut record = LookupResult {
        source: String::from("attachment"),
        what: format!("calculations over every row of the attached table {file}"),
        lines: vec![String::from("FDAI calculated these figures from all rows of the file, not from the rows shown elsewhere. Take them as they are and never calculate them again from single rows. Times are written as in the file. Name a time zone only when the file does.")],
        ..LookupResult::default()
    };
    record.lines.extend(lines);
    record.lines.extend(problems.iter().map(|problem| format!("One figure could not be calculated: {problem}. Say so, and do not estimate it.")));
    if asked != question {
        record.lines.push(String::from("An address in the question stands in the table under its masked name."));
    }
    Some((record, usage))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn text(rows: &[&[&str]]) -> String {
        let table: Vec<Vec<String>> = rows.iter().map(|row| row.iter().map(|c| (*c).to_string()).collect()).collect();
        let document = table_document("jobs.csv", &table[0], &table[1..]);
        format!("{}\n{}", document.overview.join("\n"), document.parts.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join("\n"))
    }

    #[test]
    fn rows_keep_their_order_and_lose_addresses_and_secrets() {
        let all = text(&[
            &["job", "status", "owner", "from", "api_key", "seconds"],
            &["backup", "ok", "Kim <kim@contoso.example>", "10.1.2.3:443", "abc", "10"],
            &["sync", "failed: denied for kim@contoso.example", "KIM@contoso.example", "fe80::1", "def", "20.5"],
            &["sync", "ok", "", "10.1.2.3", "", "1"],
        ]);
        for hidden in ["contoso", "10.1.2.3", "fe80", "abc", "def"] {
            assert!(!all.to_lowercase().contains(hidden), "{hidden}: {all}");
        }
        assert!(all.contains("job=backup | status=ok | owner=Kim <[email 1]> | from=[IP 1]:443 | api_key=[REDACTED] | seconds=10"), "{all}");
        assert!(all.contains("status=failed: denied for [email 1] | owner=[email 1] | from=[IP 2]") && all.contains("from=[IP 1] | seconds=1"), "{all}");
        assert!(all.contains("numbers from 1 to 20.5, sum 31.5, average 10.500") && all.contains("values: sync=2; backup=1"), "{all}");
        assert!(all.contains("a table with 3 rows and 6 columns"), "{all}");
    }

    #[test]
    fn a_calculation_reads_masked_rows_and_a_question_finds_them() {
        let of = |row: &[&str]| row.iter().map(|c| (*c).to_string()).collect::<Vec<String>>();
        let rows = [of(&["Kim@contoso.example", "10.1.2.3", "", "2"]), of(&["", "", "", ""]), of(&["lee@contoso.example", "10.1.2.3", "x", "3"])];
        let document = table_document("a.csv", &of(&["who", "from", "token", "n"]), &rows);
        assert_eq!(document.table.rows, vec![of(&["[email 1]", "[IP 1]", "", "2"]), of(&["[email 2]", "[IP 1]", "[REDACTED]", "3"])]);
        let asked = with_masked_names("10.1.2.3에서 온 kim@contoso.example의 n 합계, 9.9.9.9는?", &document.masked);
        assert_eq!(asked, "[IP 1]에서 온 [email 1]의 n 합계, 9.9.9.9는?");
        let sealed = serde_json::to_string(&document).unwrap();
        assert!(!sealed.contains("contoso") && !sealed.contains("10.1.2.3"), "{sealed}");
        assert_eq!(serde_json::from_str::<AttachedDocument>(&sealed).unwrap(), document);
        let out = calculate(&document.table, &[json!({"where": [{"column": "from", "test": "equal", "values": ["[IP 1]"]}], "measures": [{"of": "sum", "column": "n"}]})]);
        assert!(out[0].lines.last().unwrap().ends_with("sum of n = 5"), "{out:?}");
    }

    #[test]
    fn times_versions_and_names_stay() {
        let mut mask = Mask::default();
        for same in ["2026-12-29T01:02:03Z", "12:30:05", "v1.2.3", "a:b", "@team", "https://x.example/a?b=1", "한국어 이름", "::"] {
            assert_eq!(mask.cell(same), same);
        }
    }
}
