// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The process of one calculation by itself, for the tests of this crate. The Console starts its own
//! program for it instead.

fn main() -> std::process::ExitCode {
    fdai_calculation::inside()
}
