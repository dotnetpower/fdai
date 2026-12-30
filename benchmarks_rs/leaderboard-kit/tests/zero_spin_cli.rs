// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::process::{Command, Output};

fn check(args: &[&str]) -> Output {
    let bin = option_env!("CARGO_BIN_EXE_fdai-leaderboard-kit")
        .map(String::from)
        .or_else(|| std::env::var("CARGO_BIN_EXE_fdai-leaderboard-kit").ok())
        .expect("CARGO_BIN_EXE_fdai-leaderboard-kit must be set by Cargo when running integration tests");
    Command::new(bin)
        .args(["check-zero-spin", "--task", "admission", "--sha", "current"])
        .args(args)
        .arg("--json")
        .output()
        .expect("zero-spin CLI must run")
}

#[test]
fn malformed_failure_counts_cannot_become_default_admission() {
    for flag in ["--failures", "--max-failures"] {
        for value in ["invalid", "-1", "184467440737095516160", ""] {
            let output = check(&[flag, value]);
            assert!(!output.status.success(), "{flag}={value:?}");
            assert!(output.stdout.is_empty(), "invalid input emitted a decision");
            assert!(String::from_utf8_lossy(&output.stderr).contains(flag));
        }
        let missing = check(&[flag]);
        assert!(!missing.status.success(), "missing value for {flag}");
        let duplicate = check(&[flag, "1", flag, "2"]);
        assert!(!duplicate.status.success(), "duplicate {flag}");
    }
}

#[test]
fn explicit_empty_historical_sha_is_not_a_first_run() {
    let output = check(&["--last-sha", ""]);
    assert!(output.status.success());
    let decision: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(decision["allowed"], false);
    assert!(decision["reason"].as_str().unwrap().contains("missing"));
}

#[test]
fn valid_first_runs_and_failure_thresholds_keep_their_decisions() {
    for (args, allowed) in [
        (vec![], true),
        (vec!["--last-sha", "current", "--failures", "1"], true),
        (vec!["--last-sha", "current", "--failures", "2"], false),
        (
            vec![
                "--last-sha",
                "current",
                "--failures",
                "1",
                "--max-failures",
                "1",
            ],
            false,
        ),
    ] {
        let output = check(&args);
        assert!(output.status.success(), "{args:?}");
        let decision: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(decision["allowed"], allowed, "{args:?}");
    }
}
