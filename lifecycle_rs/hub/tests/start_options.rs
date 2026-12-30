// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

/// The invalid `--lang` stops the process after the egress options are checked, so no server starts.
#[test]
fn start_leaves_missing_udr_values_for_setup_and_rejects_malformed_ones() {
    let hub = std::env::var("CARGO_BIN_EXE_fdai-hub").expect("Cargo sets the fdai-hub binary path");
    let cases: [(&[&str], &str); 4] = [
        (&[], "invalid --lang value"),
        (&["--egress-next-hop-ip", "10.9.0.4"], "invalid --lang value"),
        (&["--egress-next-hop-ip", "20.1.2.3"], "invalid egress options (invalid_egress_next_hop_ip)"),
        (&["--hub-vnet-id", "vnet-hub"], "invalid egress options (invalid_hub_vnet_id)"),
    ];
    for (extra, expected) in cases {
        let out = Command::new(&hub)
            .args(["start", "--network-mode", "private-backends", "--egress-mode", "udr", "--lang", "xx"])
            .args(extra)
            .output()
            .expect("run fdai-hub");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{extra:?}: {stderr}");
        assert!(stderr.contains(expected), "{extra:?}: {stderr}");
    }
}

/// Both options also exist on the Hub, which used to answer them itself and skip the update.
#[test]
fn update_console_passes_help_and_version_to_the_update_script() {
    let hub = std::env::var("CARGO_BIN_EXE_fdai-hub").expect("Cargo sets the fdai-hub binary path");
    let run = |args: &[&str]| Command::new(&hub).args(args).output().expect("run fdai-hub");

    let help = run(&["update-console", "--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("--skip-migrations"), "{help:?}");

    // Without a resource group the script stops before it calls Azure.
    let update = run(&["update-console", "--version", "0.6.37"]);
    let stderr = String::from_utf8_lossy(&update.stderr);
    assert_eq!(update.status.code(), Some(2), "{update:?}");
    assert!(stderr.contains("--resource-group"), "{stderr}");

    for args in [&["--version"][..], &["start", "--version"][..]] {
        let version = run(args);
        assert!(String::from_utf8_lossy(&version.stdout).starts_with("fdai-hub "), "{version:?}");
    }
}
