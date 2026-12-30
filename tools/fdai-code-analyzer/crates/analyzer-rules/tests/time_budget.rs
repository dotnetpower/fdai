// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A scan that runs out of time still reports what it has and names what it left out.
#![forbid(unsafe_code)]

use analyzer_datalog_ifds::IncrementalSummaryCache;
use analyzer_edb::{AnalysisBudget, Language};
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, AnalysisReport, MadCatalog};

fn scan(files: usize, timeout_ms: u64) -> AnalysisReport {
    let source = "import subprocess\n@app.get('/run')\ndef go(req):\n    return subprocess.run(req.args['c'], shell=True)\n";
    let rust = "pub fn run(req: &Request) {\n    let c = req.param(\"c\");\n    std::process::Command::new(\"sh\").arg(\"-c\").arg(&c).status();\n}\n";
    let mut units: Vec<SourceUnit> = (0..files)
        .map(|i| SourceUnit { path: format!("app{i}/run.py"), language: Language::Python, content: source.to_owned() })
        .collect();
    units.push(SourceUnit { path: String::from("src/run.rs"), language: Language::Rust, content: rust.to_owned() });
    let edb = extract_units_to_edb(&units);
    analyze_edb_with_rules(
        &edb,
        &MadCatalog::builtin_default(),
        &default_flow_rules(),
        AnalysisBudget { timeout_ms, ..AnalysisBudget::default() },
        &mut IncrementalSummaryCache::new(),
    )
}

#[test]
fn an_exceeded_time_budget_gives_partial_findings_and_a_coverage_limit() {
    let late = scan(400, 0);
    let limit = late.coverage_limits.iter().find(|l| l.code == "budget.timeout_exceeded" && l.detail.contains("skipped passes"));
    assert!(limit.is_some_and(|l| l.detail.contains("rust")), "{:?}", late.coverage_limits);
    assert!(!late.findings.is_empty(), "the passes that did run have to be reported");

    let in_time = scan(4, 600_000);
    assert!(in_time.coverage_limits.iter().all(|l| l.code != "budget.timeout_exceeded"), "{:?}", in_time.coverage_limits);
    assert!(in_time.findings.iter().any(|f| f.file == "src/run.rs"));
}
