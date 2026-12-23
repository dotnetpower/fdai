//! Embedded `scripts/deployment/azure/update-console-azure.sh` resolver for `fdai-hub update-console`.

use std::fs;
use std::path::{Path, PathBuf};

pub const EMBEDDED_UPDATE_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/update-console-azure.sh");

fn validate_script_file(path: &Path) -> Result<PathBuf, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "update_script_not_found")?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("update_script_must_be_regular_file");
    }
    fs::canonicalize(path).map_err(|_| "update_script_not_found")
}

fn materialize_embedded_update_script() -> Result<PathBuf, &'static str> {
    let dir = std::env::temp_dir().join(format!("fdai-hub-update-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|_| "update_script_materialize_failed")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    let script_path = dir.join("update-console-azure.sh");
    fs::write(&script_path, EMBEDDED_UPDATE_SCRIPT)
        .map_err(|_| "update_script_materialize_failed")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700));
    }
    validate_script_file(&script_path)
}

fn use_local_scripts_override() -> bool {
    std::env::var("FDAI_BOOTSTRAP_USE_LOCAL_SCRIPTS")
        .ok()
        .as_deref()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

pub fn resolve_update_script_path() -> Result<PathBuf, &'static str> {
    if let Ok(explicit) = std::env::var("FDAI_BOOTSTRAP_UPDATE_SCRIPT") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return validate_script_file(Path::new(trimmed));
        }
    }
    let allow_drifted_local = use_local_scripts_override();
    for candidate in [
        "scripts/deployment/azure/update-console-azure.sh",
        "../scripts/deployment/azure/update-console-azure.sh",
        "../../scripts/deployment/azure/update-console-azure.sh",
    ] {
        if let Ok(valid) = validate_script_file(Path::new(candidate)) {
            let matches_embedded = fs::read_to_string(&valid)
                .map(|content| content == EMBEDDED_UPDATE_SCRIPT)
                .unwrap_or(false);
            if allow_drifted_local || matches_embedded {
                return Ok(valid);
            }
        }
    }
    materialize_embedded_update_script()
}
