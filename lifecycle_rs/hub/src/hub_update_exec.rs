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

pub struct ResolvedUpdateScript {
    path: PathBuf,
    cleanup_dir: Option<PathBuf>,
}

impl ResolvedUpdateScript {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ResolvedUpdateScript {
    fn drop(&mut self) {
        if let Some(dir) = self.cleanup_dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn materialize_embedded_update_script() -> Result<ResolvedUpdateScript, &'static str> {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-hub-update")
        .map_err(|_| "update_script_materialize_failed")?;
    let script_path = dir.join("update-console-azure.sh");
    let write_res = (|| -> Result<PathBuf, &'static str> {
        use std::io::Write as _;
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o700);
        }
        let mut file = opts
            .open(&script_path)
            .map_err(|_| "update_script_materialize_failed")?;
        file.write_all(EMBEDDED_UPDATE_SCRIPT.as_bytes())
            .map_err(|_| "update_script_materialize_failed")?;
        file.sync_all()
            .map_err(|_| "update_script_materialize_failed")?;
        validate_script_file(&script_path)
    })();
    match write_res {
        Ok(canonical) => Ok(ResolvedUpdateScript {
            path: canonical,
            cleanup_dir: Some(dir),
        }),
        Err(err) => {
            let _ = fs::remove_dir_all(&dir);
            Err(err)
        }
    }
}

fn use_local_scripts_override() -> bool {
    std::env::var("FDAI_BOOTSTRAP_USE_LOCAL_SCRIPTS")
        .ok()
        .as_deref()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

pub fn resolve_update_script() -> Result<ResolvedUpdateScript, &'static str> {
    if let Ok(explicit) = std::env::var("FDAI_BOOTSTRAP_UPDATE_SCRIPT") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Ok(ResolvedUpdateScript {
                path: validate_script_file(Path::new(trimmed))?,
                cleanup_dir: None,
            });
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
                return Ok(ResolvedUpdateScript {
                    path: valid,
                    cleanup_dir: None,
                });
            }
        }
    }
    materialize_embedded_update_script()
}

#[deprecated(note = "Use resolve_update_script() so the temporary directory is cleaned up on Drop")]
pub fn resolve_update_script_path() -> Result<PathBuf, &'static str> {
    let resolved = resolve_update_script()?;
    if resolved.cleanup_dir.is_some() {
        return Err("use_resolve_update_script_raii_guard");
    }
    Ok(resolved.path.clone())
}
