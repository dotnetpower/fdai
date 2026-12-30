// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The rules for source code, applied to the Python and JavaScript code that an image carries.
//!
//! This runs inside the isolated reader. The findings name a rule, a file and a line. The code itself
//! never leaves the reader. Compiled programs carry no source, so they are followed to their repository.

use crate::*;
use analyzer_frontends::SourceUnit;
use analyzer_edb::CoverageLimit;
use analyzer_image::forensics::ImageForensicFinding;
use analyzer_image::loader::LoadedImageBundle;

/// The category of these findings.
const CATEGORY: &str = "app_code";
const TIME_LIMIT_MS: u64 = 120_000;
const MOST_FINDINGS: usize = 2_000;

/// The rules use the levels of a code check, an image uses the ones of a vulnerability.
fn severity(level: &str) -> &'static str {
    match level.to_ascii_lowercase().as_str() {
        "critical" => "critical",
        "error" | "high" => "high",
        "warning" | "medium" => "medium",
        _ => "low",
    }
}

/// Findings in the code of the application, and what could not be checked. Every platform of an image is
/// built from the same source, so the first one stands for all.
pub(crate) fn check(bundle: &LoadedImageBundle) -> (Vec<ImageForensicFinding>, Vec<CoverageLimit>) {
    let Some(manifest) = bundle.manifests.first() else { return Default::default() };
    let (code, left_out) = analyzer_image::source::application_code(manifest);
    let mut limits = Vec::new();
    if left_out > 0 {
        limits.push(CoverageLimit::new("image.code_partial", format!("{left_out} source files are too large or were written by a tool")));
    }
    let texts: std::collections::BTreeMap<String, String> = code.into_iter().collect();
    let units: Vec<_> = texts.iter().filter_map(|(path, text)| SourceUnit::from_path_and_content(path.as_str(), text.as_str())).collect();
    if units.is_empty() {
        return (Vec::new(), limits);
    }
    let mut edb = extract_units_to_edb(&units);
    let _ = apply_alias_and_async_overlay(&mut edb);
    let budget = AnalysisBudget { timeout_ms: TIME_LIMIT_MS, ..AnalysisBudget::default() };
    let mut cache = IncrementalSummaryCache::new();
    let mut report = analyze_edb_with_rules_and_fdql(&edb, &MadCatalog::builtin_default(), &default_flow_rules(), &[], budget, &mut cache);
    apply_audited_suppressions(&mut report, &texts);
    limits.append(&mut report.coverage_limits);
    if report.findings.len() > MOST_FINDINGS {
        limits.push(CoverageLimit::new("image.code_partial", format!("only the first {MOST_FINDINGS} findings in the source code are kept")));
    }
    let found = report.findings.into_iter().take(MOST_FINDINGS).map(|f| ImageForensicFinding {
        rule_id: f.rule_id,
        cwe_id: f.cwe_id,
        severity: severity(&f.severity).to_owned(),
        category: CATEGORY.to_owned(),
        platform: manifest.platform.clone(),
        layer_index: None,
        layer_digest: String::new(),
        layer_created_by: String::new(),
        path: f.file,
        line: i64::from(f.line),
        ghost_deleted: false,
        masked_preview: String::new(),
        title: f.title,
        remediation: f.fix_summary,
    });
    (found.collect(), limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_image::loader::{ExtractedLayer, LoadedImageManifest, TarEntry};

    #[test]
    fn the_findings_name_the_place_and_carry_no_code() {
        let mut bundle = LoadedImageBundle::default();
        let code = "import os\nfrom flask import Flask, request\napp = Flask(__name__)\n@app.get('/run')\ndef run():\n    secret_word = request.args.get('q')\n    os.system('ls ' + secret_word)\n    return 'ok'\n";
        let file = |path: &str| TarEntry { path: path.to_owned(), data: code.as_bytes().to_vec(), size: code.len(), ..TarEntry::default() };
        let layer = ExtractedLayer {
            index: 0, digest: String::new(), created_by: String::new(), whiteouts: Vec::new(), opaque_dirs: Vec::new(),
            entries: vec![file("app/main.py"), file("usr/lib/python3/os.py")],
        };
        bundle.manifests.push(LoadedImageManifest { layers: vec![layer], ..LoadedImageManifest::default() });
        let (found, limits) = check(&bundle);
        assert!(found.iter().any(|f| f.cwe_id == "CWE-78" && f.path == "app/main.py" && f.line == 7), "{found:?}");
        assert!(found.iter().all(|f| f.path == "app/main.py" && f.category == CATEGORY));
        assert!(limits.is_empty(), "{limits:?}");
        assert!(!serde_json::to_string(&found).unwrap_or_default().contains("secret_word"));
    }
}
