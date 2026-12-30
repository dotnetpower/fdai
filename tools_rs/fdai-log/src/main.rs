// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = fdai_log::run_cli(&args) {
        eprintln!("fdai-log error: {err}");
        std::process::exit(1);
    }
}
