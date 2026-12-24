//! `fdai-hub start` must stop on an option that it does not know. An ignored `--network-mode`
//! typo would start setup in the public network mode.
#![allow(clippy::expect_used)]

use std::process::Command;

#[test]
fn start_rejects_unknown_and_misspelled_options() {
    let hub = std::env::var("CARGO_BIN_EXE_fdai-hub").expect("Cargo sets the fdai-hub binary path");
    for option in ["--network-mode=private-backends", "--netwrok-mode", "--hub-vnet"] {
        let out = Command::new(&hub)
            .args(["start", option, "private-backends"])
            .output()
            .expect("run fdai-hub");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{option}: {stderr}");
        assert!(stderr.contains(&format!("unknown option '{option}'")), "{stderr}");
    }
}
