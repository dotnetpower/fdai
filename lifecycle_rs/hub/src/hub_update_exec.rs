// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Embedded `scripts/deployment/azure/update-console-azure.sh` resolver for `fdai-hub update-console`.

use std::fs;
use std::path::{Path, PathBuf};

pub const EMBEDDED_UPDATE_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/update-console-azure.sh");

/// Shared helper library sourced by the update script as `lib/az-common.sh` (relative to the
/// script directory); it is materialized next to the script so the embedded copy is runnable.
pub const EMBEDDED_AZ_COMMON_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/az-common.sh");

/// Creates reader identities and read-only access for Core; sourced as `lib/observer-access.sh`.
pub const EMBEDDED_OBSERVER_ACCESS_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/observer-access.sh");

/// Stores application secrets in Key Vault; sourced as `lib/key-vault.sh`.
pub const EMBEDDED_KEY_VAULT_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/key-vault.sh");

/// Finds changes made by hand since the last run; sourced as `lib/manual-changes.sh`.
pub const EMBEDDED_MANUAL_CHANGES_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/manual-changes.sh");

/// Creates the private endpoint and DNS entry of a new AI account; sourced as `lib/private-endpoint.sh`.
pub const EMBEDDED_PRIVATE_ENDPOINT_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/private-endpoint.sh");

/// Records the rights and other acts of the installation; sourced as `lib/access-record.sh`.
const EMBEDDED_ACCESS_RECORD_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/access-record.sh");

/// Finds or creates the AI model of an installation; sourced as `lib/ai-model.sh`.
pub const EMBEDDED_AI_MODEL_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/ai-model.sh");

/// Checks the database before a change; sourced by `lib/az-common.sh` as `lib/database-guard.sh`.
pub const EMBEDDED_DATABASE_GUARD_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/database-guard.sh");

/// The edition choice; sourced as `lib/edition.sh`.
const EMBEDDED_EDITION_LIB: &str = include_str!("../../../scripts/deployment/azure/lib/edition.sh");

/// Disk facts, result and progress of the database job; sourced as `lib/database-update.sh`.
pub const EMBEDDED_DATABASE_UPDATE_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/database-update.sh");

/// The database job of an update and the way back; sourced as `lib/update-database-job.sh`.
pub const EMBEDDED_DATABASE_JOB_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/update-database-job.sh");
/// Going back to the stored data from before an update; sourced as `lib/update-return.sh`.
const EMBEDDED_RETURN_LIB: &str = include_str!("../../../scripts/deployment/azure/lib/update-return.sh");

/// The return point of the database; sourced by `lib/database-guard.sh`.
pub const EMBEDDED_RETURN_POINT_LIB: &str =
    include_str!("../../../scripts/deployment/azure/lib/database-return-point.sh");

/// Tries whether the apps can get images through their network; sourced as `lib/pull-check.sh`.
const EMBEDDED_PULL_CHECK_LIB: &str = include_str!("../../../scripts/deployment/azure/lib/pull-check.sh");

/// Proves that the backups of the database can be read; sourced as `lib/restore-drill.sh`.
const EMBEDDED_RESTORE_DRILL_LIB: &str = include_str!("../../../scripts/deployment/azure/lib/restore-drill.sh");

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

fn materialize_update_script_bytes(content: &[u8]) -> Result<ResolvedUpdateScript, &'static str> {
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
        file.write_all(content)
            .map_err(|_| "update_script_materialize_failed")?;
        file.sync_all()
            .map_err(|_| "update_script_materialize_failed")?;
        let lib_dir = dir.join("lib");
        let mut dir_opts = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            dir_opts.mode(0o700);
        }
        dir_opts
            .create(&lib_dir)
            .map_err(|_| "update_script_materialize_failed")?;
        for (name, body) in [
            ("az-common.sh", EMBEDDED_AZ_COMMON_LIB),
            ("observer-access.sh", EMBEDDED_OBSERVER_ACCESS_LIB),
            ("key-vault.sh", EMBEDDED_KEY_VAULT_LIB),
            ("manual-changes.sh", EMBEDDED_MANUAL_CHANGES_LIB),
            ("private-endpoint.sh", EMBEDDED_PRIVATE_ENDPOINT_LIB),
            ("access-record.sh", EMBEDDED_ACCESS_RECORD_LIB),
            ("ai-model.sh", EMBEDDED_AI_MODEL_LIB),
            ("database-guard.sh", EMBEDDED_DATABASE_GUARD_LIB),
            ("database-update.sh", EMBEDDED_DATABASE_UPDATE_LIB),
            ("update-database-job.sh", EMBEDDED_DATABASE_JOB_LIB),
            ("database-return-point.sh", EMBEDDED_RETURN_POINT_LIB),
            ("update-return.sh", EMBEDDED_RETURN_LIB),
            ("pull-check.sh", EMBEDDED_PULL_CHECK_LIB),
            ("restore-drill.sh", EMBEDDED_RESTORE_DRILL_LIB),
            ("edition.sh", EMBEDDED_EDITION_LIB),
        ] {
            let mut lib_opts = fs::OpenOptions::new();
            lib_opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                lib_opts.mode(0o600);
            }
            let mut lib_file = lib_opts
                .open(lib_dir.join(name))
                .map_err(|_| "update_script_materialize_failed")?;
            lib_file
                .write_all(body.as_bytes())
                .map_err(|_| "update_script_materialize_failed")?;
            lib_file
                .sync_all()
                .map_err(|_| "update_script_materialize_failed")?;
        }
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

fn materialize_embedded_update_script() -> Result<ResolvedUpdateScript, &'static str> {
    materialize_update_script_bytes(EMBEDDED_UPDATE_SCRIPT.as_bytes())
}

fn use_local_scripts_override() -> bool {
    std::env::var("FDAI_BOOTSTRAP_USE_LOCAL_SCRIPTS")
        .ok()
        .as_deref()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

const MAX_UPDATE_SCRIPT_BYTES: u64 = 4 * 1024 * 1024;

/// Open a candidate script exactly once (no symlinks) and read its bytes from that handle, so
/// the content that is verified is the content that is executed (no check-then-exec TOCTOU).
fn read_script_once(path: &Path) -> Result<Vec<u8>, &'static str> {
    use std::io::Read as _;
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(libc_o_nofollow());
    }
    let file = opts.open(path).map_err(|_| "update_script_not_found")?;
    let meta = file.metadata().map_err(|_| "update_script_not_found")?;
    if !meta.is_file() {
        return Err("update_script_must_be_regular_file");
    }
    if meta.len() > MAX_UPDATE_SCRIPT_BYTES {
        return Err("update_script_too_large");
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    file.take(MAX_UPDATE_SCRIPT_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| "update_script_not_found")?;
    Ok(buf)
}

#[cfg(unix)]
const fn libc_o_nofollow() -> i32 {
    // O_NOFOLLOW: Linux 0o400000, macOS/BSD 0x0100.
    if cfg!(target_os = "linux") || cfg!(target_os = "android") {
        0o400_000
    } else {
        0x0100
    }
}

fn is_remote_hub_mode() -> bool {
    fdai_http_runtime::HubRemotePolicy::from_env("hub").is_remote_mode()
}

/// Validate an explicit `FDAI_BOOTSTRAP_UPDATE_SCRIPT` override against the
/// `FDAI_BOOTSTRAP_UPDATE_SCRIPT_SHA256` pin. Without a pin the override is refused in remote
/// mode; locally it is accepted only when it is byte-identical to the embedded script.
fn verify_override_content(content: &[u8], pin: Option<&str>, remote: bool) -> Result<(), &'static str> {
    let actual = crate::hub_state::sha256_hex(content);
    match pin.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => {
            let p = p.strip_prefix("sha256:").unwrap_or(p);
            if p.eq_ignore_ascii_case(&actual) {
                Ok(())
            } else {
                Err("update_script_sha256_mismatch")
            }
        }
        None if remote => Err("update_script_override_requires_sha256_pin"),
        None if content == EMBEDDED_UPDATE_SCRIPT.as_bytes() || use_local_scripts_override() => Ok(()),
        None => Err("update_script_override_requires_sha256_pin"),
    }
}

pub fn resolve_update_script() -> Result<ResolvedUpdateScript, &'static str> {
    if let Ok(explicit) = std::env::var("FDAI_BOOTSTRAP_UPDATE_SCRIPT") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            let content = read_script_once(Path::new(trimmed))?;
            let pin = std::env::var("FDAI_BOOTSTRAP_UPDATE_SCRIPT_SHA256").ok();
            verify_override_content(&content, pin.as_deref(), is_remote_hub_mode())?;
            return materialize_update_script_bytes(&content);
        }
    }
    let allow_drifted_local = use_local_scripts_override() && !is_remote_hub_mode();
    if allow_drifted_local {
        for candidate in [
            "scripts/deployment/azure/update-console-azure.sh",
            "../scripts/deployment/azure/update-console-azure.sh",
            "../../scripts/deployment/azure/update-console-azure.sh",
        ] {
            if let Ok(content) = read_script_once(Path::new(candidate)) {
                // Execute a private copy of exactly the bytes that were read.
                return materialize_update_script_bytes(&content);
            }
        }
    }
    // A cwd checkout identical to the embedded script is byte-equivalent to it, so always run
    // the embedded copy from a private 0700 directory instead of a cwd-relative path.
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

/// This program, for the scripts that verify signatures with it. The installer replaces the file while an
/// older Hub still runs; Linux then names the running file `<path> (deleted)`, which no script can start.
pub fn hub_program() -> std::io::Result<std::path::PathBuf> {
    std::env::current_exe().map(replaced_program)
}

fn replaced_program(exe: std::path::PathBuf) -> std::path::PathBuf {
    let current = exe.to_str().and_then(|path| path.strip_suffix(" (deleted)")).map(std::path::PathBuf::from);
    current.filter(|path| !exe.exists() && path.is_file()).unwrap_or(exe)
}

#[cfg(unix)]
async fn send_signal_to_process_group(pid: u32, sig_name: &str) {
    if let Ok(pgid) = i32::try_from(pid) {
        if pgid > 0 {
            let neg_pgid = format!("-{pgid}");
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::process::Command::new("kill")
                    .args(["-s", sig_name, "--", &neg_pgid])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status(),
            )
            .await;
        }
    }
}

/// Sends a signal to the script and to every program that it started.
pub async fn signal_update_group(child: &tokio::process::Child, sig_name: &str) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        send_signal_to_process_group(pid, sig_name).await;
    }
}

/// What the script writes, line by line, until it has ended.
pub fn update_output_lines(child: &mut tokio::process::Child) -> tokio::sync::mpsc::Receiver<(&'static str, String)> {
    let (tx, rx) = tokio::sync::mpsc::channel(256);
    if let Some(out) = child.stdout.take() {
        tokio::spawn(send_lines("stdout", out, tx.clone()));
    }
    if let Some(err) = child.stderr.take() {
        tokio::spawn(send_lines("stderr", err, tx));
    }
    rx
}

async fn send_lines(
    stream: &'static str,
    pipe: impl tokio::io::AsyncRead + Unpin,
    tx: tokio::sync::mpsc::Sender<(&'static str, String)>,
) {
    use tokio::io::AsyncBufReadExt as _;
    let mut reader = tokio::io::BufReader::new(pipe).lines();
    while let Ok(Some(line)) = reader.next_line().await {
        if tx.send((stream, line)).await.is_err() {
            break;
        }
    }
}

pub async fn terminate_update_child_gracefully(child: &mut tokio::process::Child) -> i32 {
    #[cfg(unix)]
    {
        if let Some(pid) = child.id() {
            send_signal_to_process_group(pid, "TERM").await;
            if let Ok(Ok(status)) = tokio::time::timeout(
                std::time::Duration::from_secs(40),
                child.wait(),
            )
            .await
            {
                return status.code().unwrap_or(1);
            }
            send_signal_to_process_group(pid, "KILL").await;
        }
    }
    let _ = child.kill().await;
    match tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await {
        Ok(Ok(status)) => status.code().unwrap_or(1),
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_requires_matching_sha256_pin_or_embedded_identity() {
        let embedded = EMBEDDED_UPDATE_SCRIPT.as_bytes();
        let sha = crate::hub_state::sha256_hex(b"echo tampered");
        assert!(verify_override_content(b"echo tampered", Some(&sha), true).is_ok());
        assert!(verify_override_content(b"echo tampered", Some(&format!("sha256:{sha}")), false).is_ok());
        assert_eq!(
            verify_override_content(b"echo tampered", Some(&"0".repeat(64)), false),
            Err("update_script_sha256_mismatch")
        );
        assert_eq!(
            verify_override_content(embedded, None, true),
            Err("update_script_override_requires_sha256_pin")
        );
        assert!(verify_override_content(embedded, None, false).is_ok());
    }

    #[test]
    fn resolved_script_is_a_private_copy_and_symlinks_are_refused() {
        let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-hub-update-test").expect("tmp");
        let real = dir.join("real.sh");
        fs::write(&real, b"echo hi").expect("write");
        assert_eq!(read_script_once(&real).as_deref().ok(), Some(&b"echo hi"[..]));
        #[cfg(unix)]
        {
            let link = dir.join("link.sh");
            std::os::unix::fs::symlink(&real, &link).expect("symlink");
            assert!(read_script_once(&link).is_err());
        }
        let resolved = materialize_update_script_bytes(b"echo hi").expect("materialize");
        assert!(!resolved.path().starts_with(&dir));
        assert_eq!(fs::read(resolved.path()).ok().as_deref(), Some(&b"echo hi"[..]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_that_the_installer_replaced_is_still_found() {
        let dir = std::env::temp_dir().join(format!("fdai-hub-program-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let program = dir.join("fdai-hub");
        let replaced = std::path::PathBuf::from(format!("{} (deleted)", program.display()));
        assert_eq!(replaced_program(replaced.clone()), replaced, "nothing took its place");
        fs::write(&program, b"new").expect("write");
        assert_eq!(replaced_program(replaced), program);
        assert_eq!(replaced_program(program.clone()), program);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn embedded_update_script_is_materialized_with_its_shared_lib() {
        let resolved = materialize_embedded_update_script().expect("materialize");
        let lib = resolved.path().parent().expect("dir").join("lib/az-common.sh");
        assert_eq!(fs::read_to_string(&lib).ok().as_deref(), Some(EMBEDDED_AZ_COMMON_LIB));
        assert!(EMBEDDED_UPDATE_SCRIPT.contains("lib/az-common.sh"));
        let access = resolved.path().parent().expect("dir").join("lib/observer-access.sh");
        assert_eq!(fs::read_to_string(&access).ok().as_deref(), Some(EMBEDDED_OBSERVER_ACCESS_LIB));
        assert!(EMBEDDED_UPDATE_SCRIPT.contains("/observer-access.sh"));
        let vault = resolved.path().parent().expect("dir").join("lib/key-vault.sh");
        assert_eq!(fs::read_to_string(&vault).ok().as_deref(), Some(EMBEDDED_KEY_VAULT_LIB));
        // Every library that the script sources must be in the private copy, or the update cannot start.
        let mut sourced: Vec<String> =
            EMBEDDED_UPDATE_SCRIPT.lines().filter_map(|l| l.strip_prefix("# shellcheck source=")).map(String::from).collect();
        let of_common = EMBEDDED_AZ_COMMON_LIB.lines().filter_map(|l| l.strip_prefix("# shellcheck source="));
        sourced.extend(of_common.map(|name| format!("lib/{name}")));
        assert!(sourced.contains(&String::from("lib/database-guard.sh")), "{sourced:?}");
        assert!(sourced.contains(&String::from("lib/manual-changes.sh")), "{sourced:?}");
        for lib in sourced {
            assert!(resolved.path().parent().expect("dir").join(&lib).is_file(), "{lib} is not materialized");
        }
        let status = std::process::Command::new("bash")
            .arg("-n")
            .arg(resolved.path())
            .status()
            .expect("bash");
        assert!(status.success());
    }
}
