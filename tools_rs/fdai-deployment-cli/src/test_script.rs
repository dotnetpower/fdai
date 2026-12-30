// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Writes scripts that a test runs right away.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Writes an executable script at `path` from a child process.
///
/// A test that writes the file itself can fail with "Text file busy". Tests run in threads of one
/// process, so a command that another test starts at that moment inherits the open file, and Linux
/// refuses to run a file that is open for writing. Here only the child opens it, and it has ended
/// when this function returns.
pub(crate) fn write_script(path: &Path, text: &str) {
    let mut child = Command::new("sh")
        .args(["-c", "cat >\"$1\" && chmod 700 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(
        child.wait().unwrap().success(),
        "cannot write {}",
        path.display()
    );
}
