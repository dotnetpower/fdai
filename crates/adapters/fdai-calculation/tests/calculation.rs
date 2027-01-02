// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::panic, clippy::unwrap_used)]

use fdai_calculation::{calculate, Found, Input, Problem, Request, MAX_ROWS};
use std::path::Path;

async fn run(program: &str, inputs: Vec<Input>) -> Result<Found, Problem> {
    let request = Request { program: program.into(), now: "2027-01-02T00:00:00Z".into(), inputs };
    calculate(Path::new(&std::env::var("CARGO_BIN_EXE_fdai-calculation").unwrap()), &[], &request).await
}

fn costs() -> Input {
    let rows = [("2026-12-01", "$1,000.50"), ("2026-12-02", "$1,100.50"), ("2026-12-03", "$1,200.50")];
    Input { name: "costs".into(), columns: vec!["day".into(), "cost".into()], rows: rows.iter().map(|(day, cost)| vec![(*day).into(), (*cost).into()]).collect(), lines: Vec::new() }
}

#[tokio::test]
async fn a_program_reads_its_input_and_gives_back_lines_and_tables() {
    let found = run("const rows = rowsOf(input.inputs[0]); const xs = rows.map((r) => time(r.day) / 86400), ys = rows.map((r) => num(r.cost)); const fit = line(xs, ys); \
        return { lines: [`next: ${round(fit.base + fit.slope * (xs[2] + 1))}`], tables: [{ title: 't', columns: ['day', 'cost'], rows: rows.map((r, i) => [r.day, ys[i] + 0.1 + 0.2]) }] };", vec![costs()]).await.unwrap();
    assert_eq!(found.lines, ["next: 1300.5"]);
    assert_eq!((found.tables[0].rows[0].clone(), found.tables[0].total_rows), (vec!["2026-12-01".to_string(), "1000.8".to_string()], 3));
}

#[tokio::test]
async fn a_wrong_program_says_what_is_wrong() {
    for (program, words) in [("return {lines: [missing]};", "missing"), ("return {", ""), ("", "returned nothing"), ("return {lines: [`${num('x')}`]};", "no value"), ("return {lines: [String(Math.random())]};", "every time"), ("return {};", "found nothing"), ("return {tables: [{columns: ['a'], rows: [1]}]};", "columns")] {
        let Err(Problem::Program(said)) = run(program, Vec::new()).await else { panic!("{program}") };
        assert!(said.contains(words), "{program}: {said}");
    }
}

#[tokio::test]
async fn nothing_of_the_outside_is_within_reach() {
    let names = "['fetch','XMLHttpRequest','require','process','Deno','WebSocket','setTimeout','console','importScripts']";
    let found = run(&format!("return {{lines: [{names}.filter((name) => typeof globalThis[name] !== 'undefined').join(' ') || 'none']}};"), Vec::new()).await.unwrap();
    assert_eq!(found.lines, ["none"]);
    assert!(matches!(run("return import('fs').then(() => 1);", Vec::new()).await, Ok(_) | Err(Problem::Program(_))));
}

#[tokio::test]
async fn a_program_without_end_and_a_hungry_one_are_stopped() {
    let endless = run("while (true) {}", Vec::new()).await;
    assert!(matches!(endless, Err(Problem::TooSlow | Problem::Program(_))), "{endless:?}");
    let hungry = run("const all = []; while (true) all.push(new Array(1e6).fill(all.length));", Vec::new()).await;
    assert!(matches!(hungry, Err(Problem::TooLarge | Problem::TooSlow)), "{hungry:?}");
    let deep = run("const f = (n) => f(n + 1) + 1; return {lines: [f(0)]};", Vec::new()).await;
    assert!(matches!(deep, Err(Problem::Program(_))), "{deep:?}");
}

#[tokio::test]
async fn a_large_result_is_cut_and_says_so() {
    let found = run("return {tables: [{title: 'n', columns: ['n'], rows: Array.from({length: 5000}, (_, i) => [i])}]};", Vec::new()).await.unwrap();
    assert_eq!((found.tables[0].rows.len(), found.tables[0].total_rows), (MAX_ROWS, 5000));
}
