#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs;

mod common;
use common::build_stored_zip;

#[test]
fn zip_archive_entry_limit_preserves_boundary_and_rejects_hidden_members() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("fdai-log-win-zip-limit-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut entries = vec![("ignored.log", &b""[..]); 100_000];
    entries[0] = ("visible.log", b"sample");
    let at_limit = dir.join("at-limit.zip");
    fs::write(&at_limit, build_stored_zip(&entries)).map_err(|e| e.to_string())?;
    let summaries = fdai_log_win::reader::stream_input_path(&at_limit, |_| {})?;
    assert_eq!(summaries.len(), 1);
    assert!(summaries[0].entry_id.ends_with("visible.log"));

    entries.push(("hidden.log", b"hidden"));
    let over_limit = dir.join("over-limit.zip");
    fs::write(&over_limit, build_stored_zip(&entries)).map_err(|e| e.to_string())?;
    let err = match fdai_log_win::reader::stream_input_path(&over_limit, |_| {}) {
        Err(err) => err,
        Ok(_) => return Err(String::from("an archive that omits entries must not report success")),
    };
    assert!(err.contains("exceeded entry limit (100000)"), "{err}");
    assert!(err.contains("over-limit.zip"), "{err}");
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(())
}
