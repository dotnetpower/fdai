// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Calculations for a question that the fixed ones cannot do: a forecast, a split of an address range, a
//! cleaned table as a file. A model writes a short program, a closed process runs it, and the answer names
//! its figures. The program changes nothing and reaches nothing but what was read for the question.

use super::chat_attachment_document::AttachedDocument;
use super::chat_attachment_table::with_masked_names_of;
use super::planned_evidence::{post_to_operator, PlannedEvidence};
use super::*;
use crate::repos::chat::LookupResult;
use fdai_calculation::{calculate, Found, Input, Problem, Request as Calculation, ARGUMENT};
use fdai_domain_core::conversation_grounding::calculation_program::{figures_from_nowhere, may_need_a_program};

pub(super) const SOURCE: &str = "calculation";
const PROGRAM_DEADLINE: Duration = Duration::from_secs(45);
/// The description of the inputs for the model. The program itself gets every row.
const INPUT_CHARS: usize = 20_000;
const SAMPLE_ROWS: usize = 3;
/// Rows of a result table that the answer reads. The card below it has all of them.
const ROWS_IN_RECORD: usize = 25;
/// Characters of the tables of one answer. They are saved with the conversation, so that the file is there later.
const KEPT_CHARS: usize = 120_000;

pub(super) fn is_meant(question: &str) -> bool {
    may_need_a_program(question)
}

/// The attached tables with every row, and each record with its lines.
fn inputs_of(files: Option<&[(&str, &AttachedDocument)]>, results: &[LookupResult]) -> Vec<Input> {
    let tables = files.unwrap_or_default().iter().filter(|(_, file)| !file.table.rows.is_empty())
        .map(|(name, file)| Input { name: (*name).to_string(), columns: file.table.columns.clone(), rows: file.table.rows.clone(), lines: Vec::new() });
    let records = results.iter()
        .filter(|r| !["me", "product", "attachment", SOURCE].contains(&r.source.as_str()) && r.total.is_some_and(|n| n > 0) && !r.lines.is_empty())
        .map(|r| Input { name: format!("{}: {}", super::planned_evidence::source_label_en(&r.source), r.what), lines: r.lines.clone(), ..Input::default() });
    tables.chain(records).collect()
}

/// What the model sees of the inputs: the columns of a table with a few rows, and the lines of a record.
fn described(files: Option<&[(&str, &AttachedDocument)]>, inputs: &[Input]) -> String {
    let mut out = String::new();
    for (at, input) in inputs.iter().enumerate() {
        out.push_str(&format!("input.inputs[{at}] {}\n", input.name));
        if input.columns.is_empty() {
            input.lines.iter().for_each(|line| out.push_str(&format!("  {line}\n")));
            continue;
        }
        out.push_str(&format!("  a table with {} rows. columns: {}\n", input.rows.len(), json!(input.columns)));
        for row in input.rows.iter().take(SAMPLE_ROWS) {
            out.push_str(&format!("  row: {}\n", json!(row)));
        }
        let overview = files.unwrap_or_default().iter().find(|(name, _)| *name == input.name).map(|(_, file)| file.overview.join("\n  "));
        out.push_str(&format!("  {}\n", overview.unwrap_or_default()));
    }
    if out.chars().count() > INPUT_CHARS {
        out = out.chars().take(INPUT_CHARS).collect::<String>() + "\n(the rest is not shown here, but the program gets it)";
    }
    out
}

fn words_of(problem: &Problem) -> String {
    match problem {
        Problem::Program(words) => words.clone(),
        Problem::TooSlow => String::from("the program took longer than ten seconds"),
        Problem::TooLarge => String::from("the program needed too much memory"),
        Problem::NotRun => String::from("the program could not be started"),
    }
}

/// The figures as a record for the answer, with the tables for the card below it.
fn record_of(mut found: Found, program: &str) -> LookupResult {
    let mut left = KEPT_CHARS;
    for table in &mut found.tables {
        let fits = table.rows.iter().take_while(|row| {
            let size = row.iter().map(|cell| cell.chars().count() + 3).sum::<usize>();
            let fits = size <= left;
            left = if fits { left - size } else { 0 };
            fits
        }).count();
        table.rows.truncate(fits);
    }
    let mut lines = vec![String::from("FDAI calculated these figures in a closed space from the inputs of this question. Take them as they are, name what they rest on, and never calculate them again.")];
    lines.extend(found.lines.iter().cloned());
    for table in &found.tables {
        lines.push(format!("Table \"{}\" with {} rows. The person sees it below the answer and can download it as a file, so do not repeat it row by row.", table.title, table.total_rows));
        if table.rows.len() < table.total_rows {
            lines.push(format!("The file holds only the first {} of these rows. Say so.", table.rows.len()));
        }
        lines.extend(table.rows.iter().take(ROWS_IN_RECORD).map(|row| table.columns.iter().zip(row).filter(|(_, cell)| !cell.is_empty()).map(|(name, cell)| format!("{name}={cell}")).collect::<Vec<_>>().join(" | ")));
    }
    let count = lines.len() - 1;
    LookupResult {
        source: String::from(SOURCE), what: String::from("a calculation over what was read"), total: Some(i64::try_from(count).unwrap_or(1)), listed: count, lines,
        sheet: json!({ "program": program, "tables": found.tables }), ..LookupResult::default()
    }
}

/// Calculates what the question needs and puts it first among the records. `false` when it needs no
/// calculation, when figures are missing, or when no program worked.
pub(super) async fn add(
    state: &AppState,
    auth: &SafeAuthHeaders,
    req: &ParsedStreamRequest,
    history: &str,
    files: Option<&[(&str, &AttachedDocument)]>,
    planned: &mut PlannedEvidence,
    progress: Option<&tokio::sync::mpsc::Sender<Event>>,
) -> bool {
    let inputs = inputs_of(files, &planned.results);
    let question = files.unwrap_or_default().iter().fold(req.raw_prompt.clone(), |asked, (_, file)| with_masked_names_of(&asked, file));
    // A secret never leaves, and no line of a record can end the description or look like a rule.
    let (shown, question) = (sanitize_prompt_contract_markers(&redact_sensitive_text(&described(files, &inputs))), redact_sensitive_text(&question));
    let Ok(own) = std::env::current_exe() else { return false };
    if let Some(tx) = progress {
        let _ = tx.send(make_sse_event("status", &json!({ "label": "계산하는 중…" }))).await;
    }
    let mut problem = String::new();
    // A wrong program is corrected once.
    for _ in 0..2 {
        let ask = json!({ "calculation": true, "question": question, "history": history, "inputs": shown, "problem": problem });
        let reply = post_to_operator(&state.upstream, auth, "/chat/next-reads", &ask, PROGRAM_DEADLINE).await.filter(|reply| reply["available"] == true);
        let Some(reply) = reply else { return false };
        azure_investigation::add_usage(&mut planned.usage, &reply["usage"]);
        let program = reply["program"].as_str().unwrap_or("").trim().to_string();
        if program.is_empty() {
            return false;
        }
        let unknown = figures_from_nowhere(&program, &[&shown, &question, history]);
        if !unknown.is_empty() {
            problem = format!("these figures stand neither in the question nor in the inputs: {}. Read them from the input, or return an empty program", unknown.join(", "));
            continue;
        }
        let request = Calculation { program: program.clone(), now: now_utc_iso(), inputs: inputs.clone() };
        match calculate(&own, &[ARGUMENT], &request).await {
            Ok(found) => {
                planned.results.insert(0, record_of(found, &program));
                return true;
            }
            Err(found) => {
                problem = words_of(&found);
                if found == Problem::NotRun {
                    eprintln!("[fdai-console] the process of a calculation could not be started");
                    return false;
                }
            }
        }
    }
    planned.gaps.push(String::from("FDAI could not finish the calculation that the question asks for. Say so, and do not estimate its result."));
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_calculation::Table;

    fn document(rows: usize) -> AttachedDocument {
        let rows: Vec<Vec<String>> = (0..rows).map(|n| vec![format!("kim{n}@contoso.example"), n.to_string()]).collect();
        super::super::chat_attachment_table::table_document("people.csv", &["who".into(), "n".into()], &rows)
    }

    #[test]
    fn a_program_gets_every_row_and_the_model_sees_three() {
        let file = document(50);
        let files = [("people.csv", &file)];
        let record = |source: &str, total: Option<i64>| LookupResult { source: source.into(), what: "last 30 days".into(), total, lines: vec!["- 2026-12-01: 12.5 USD".into()], ..LookupResult::default() };
        let inputs = inputs_of(Some(&files), &[record("cost", Some(1)), record("metric", None), record("me", Some(1)), record("attachment", Some(1))]);
        assert_eq!((inputs.len(), inputs[0].rows.len(), inputs[1].name.as_str()), (2, 50, "Cost: last 30 days"));
        let shown = described(Some(&files), &inputs);
        assert!(shown.contains("a table with 50 rows") && shown.contains("  - 2026-12-01: 12.5 USD") && shown.matches("  row: ").count() == 3, "{shown}");
        assert!(!shown.contains("contoso") && inputs[0].rows[7][0].starts_with("[email "), "addresses are masked for both");
    }

    #[test]
    fn a_result_is_a_record_with_a_table_below_the_answer() {
        let rows: Vec<Vec<String>> = (0..40).map(|n| vec![n.to_string(), String::new()]).collect();
        let found = Found { lines: vec!["다음 달 비용: 1,300 USD".into()], tables: vec![Table { title: "월별".into(), columns: vec!["월".into(), "메모".into()], rows, total_rows: 3000 }] };
        let record = record_of(found, "return 1;");
        assert!(record.lines[1].contains("1,300") && record.lines[2].contains("3000 rows") && record.lines[3].contains("first 40"), "{:?}", record.lines);
        assert_eq!((record.lines.len(), record.lines[4].as_str()), (4 + ROWS_IN_RECORD, "월=0"));
        let surface = fdai_domain_core::ag_ui_surface::build_calculation_surface("c", &record.sheet, "").map(|s| s.to_json());
        assert_eq!(surface.map(|s| (s["kind"].clone(), s["payload"]["tables"][0]["rows"].as_array().map(Vec::len))), Some((json!("calculation"), Some(40))));
        assert!(fdai_domain_core::ag_ui_surface::build_calculation_surface("c", &Value::Null, "").is_none());
        let long = Table { title: "긴 표".into(), columns: vec!["a".into()], rows: vec![vec!["x".repeat(997)]; 500], total_rows: 500 };
        let kept = record_of(Found { lines: Vec::new(), tables: vec![long] }, "return 1;");
        assert_eq!(kept.sheet["tables"][0]["rows"].as_array().map(Vec::len), Some(120), "a conversation does not grow without a limit");
        assert!(kept.lines.iter().any(|line| line.contains("first 120")));
    }
}
