// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Advisory execution lease beside the bootstrap checkpoint (`<checkpoint>.lock`).
//!
//! Prevents two Lifecycle Hub processes sharing one checkpoint (same host or shared Azure Files
//! state volume) from running overlapping deployments or clobbering each other's checkpoint.
//! The lease is an `O_EXCL` file holding `{hub_pid, start_token, host, job_id, acquired_at}`;
//! stale leases (dead pid, reused pid, or a foreign host older than the stale window) are reaped.

use super::*;
use std::path::{Path, PathBuf};

const FOREIGN_HOST_STALE_SECS: u64 = 6 * 3600;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LeaseRecord {
    pub hub_pid: u32,
    #[serde(default)]
    pub start_token: Option<String>,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub job_id: String,
    #[serde(default)]
    pub acquired_at: String,
    #[serde(default)]
    pub acquired_at_unix: u64,
}

impl LeaseRecord {
    fn for_self(job_id: &str) -> Self {
        let now = now_unix_secs();
        Self {
            hub_pid: std::process::id(),
            start_token: crate::hub_bootstrap_exec::process_start_token(std::process::id()),
            host: local_host_name(),
            job_id: job_id.to_string(),
            acquired_at: format_unix_rfc3339(now),
            acquired_at_unix: now,
        }
    }

    fn is_self(&self) -> bool {
        self.hub_pid == std::process::id() && self.host == local_host_name()
    }

    /// A lease is live when its owner process (same host) is alive with the same start token,
    /// or (foreign host) it is younger than the stale window.
    pub(super) fn is_live(&self) -> bool {
        if self.host != local_host_name() {
            return now_unix_secs().saturating_sub(self.acquired_at_unix) < FOREIGN_HOST_STALE_SECS;
        }
        if !crate::hub_bootstrap_exec::process_alive(self.hub_pid) {
            return false;
        }
        match (
            self.start_token.as_deref(),
            crate::hub_bootstrap_exec::process_start_token(self.hub_pid),
        ) {
            (Some(saved), Some(now)) => saved == now,
            _ => true,
        }
    }
}

fn local_host_name() -> String {
    static HOST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HOST.get_or_init(|| {
        std::env::var("HOSTNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| String::from("localhost"))
    })
    .clone()
}

#[must_use]
pub(super) fn lease_path_for(checkpoint: &Path) -> PathBuf {
    let mut os = checkpoint.as_os_str().to_os_string();
    os.push(".lock");
    PathBuf::from(os)
}

/// Owned lease; removes the lock file on drop if it still names this owner + job.
#[derive(Debug)]
pub(super) struct LeaseGuard {
    path: PathBuf,
    job_id: String,
}

impl Drop for LeaseGuard {
    fn drop(&mut self) {
        if read_lease(&self.path).is_some_and(|r| r.is_self() && r.job_id == self.job_id) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(super) fn read_lease(path: &Path) -> Option<LeaseRecord> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 16 * 1024 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Returns the live lease held by *another* Hub process, if any.
pub(super) fn foreign_live_lease(checkpoint: &Path) -> Option<LeaseRecord> {
    read_lease(&lease_path_for(checkpoint)).filter(|r| !r.is_self() && r.is_live())
}

fn write_new_lease(path: &Path, rec: &LeaseRecord) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    let bytes = serde_json::to_vec(rec).unwrap_or_default();
    f.write_all(&bytes)?;
    f.sync_all()
}

/// Acquires the lease for `job_id`; `Err(holder)` when another live Hub owns it.
pub(super) fn acquire(checkpoint: &Path, job_id: &str) -> Result<LeaseGuard, LeaseRecord> {
    let path = lease_path_for(checkpoint);
    let rec = LeaseRecord::for_self(job_id);
    for _ in 0..4 {
        match write_new_lease(&path, &rec) {
            Ok(()) => {
                return Ok(LeaseGuard {
                    path,
                    job_id: job_id.to_string(),
                })
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                match read_lease(&path) {
                    Some(holder) if !holder.is_self() && holder.is_live() => return Err(holder),
                    _ => {
                        // Stale, unparsable, or our own leftover lease: reap and retry.
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
            Err(err) => {
                eprintln!(
                    "WARN: bootstrap lease '{}' could not be written ({err}); continuing without cross-process lock.",
                    path.display()
                );
                return Ok(LeaseGuard {
                    path,
                    job_id: job_id.to_string(),
                });
            }
        }
    }
    Err(read_lease(&path).unwrap_or_default())
}

/// JSON error body for a busy lease.
pub(super) fn busy_error_json(holder: &LeaseRecord) -> Value {
    json!({
        "error": "bootstrap_checkpoint_locked",
        "message": format!(
            "Another Lifecycle Hub process (pid {} on {}, job {}) holds the bootstrap checkpoint lease since {}. Stop that Hub or wait for its deployment to finish before starting or resuming here.",
            holder.hub_pid, holder.host, holder.job_id, holder.acquired_at
        ),
        "message_ko": format!(
            "다른 Lifecycle Hub 프로세스(pid {}, 호스트 {}, 작업 {})가 {}부터 부트스트랩 체크포인트 잠금을 보유 중입니다. 해당 Hub를 종료하거나 배포가 끝날 때까지 기다린 뒤 시작/재개하세요.",
            holder.hub_pid, holder.host, holder.job_id, holder.acquired_at
        ),
        "lease": holder,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn lease_is_exclusive_reaps_stale_holders_and_releases_on_drop() {
        let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-lease-test").unwrap();
        let ckpt = dir.join("bootstrap-checkpoint.json");
        let lock = lease_path_for(&ckpt);
        assert!(lock.to_string_lossy().ends_with("bootstrap-checkpoint.json.lock"));

        let g = acquire(&ckpt, "job-a").expect("first acquire");
        assert_eq!(read_lease(&lock).unwrap().job_id, "job-a");
        assert!(foreign_live_lease(&ckpt).is_none(), "own lease is not foreign");
        drop(g);
        assert!(!lock.exists(), "lease released on drop");

        // A live foreign holder (same host, alive parent process) blocks with a clear error.
        let mut foreign = LeaseRecord::for_self("job-x");
        foreign.hub_pid = std::os::unix::process::parent_id();
        foreign.start_token = crate::hub_bootstrap_exec::process_start_token(foreign.hub_pid);
        std::fs::write(&lock, serde_json::to_vec(&foreign).unwrap()).unwrap();
        let holder = acquire(&ckpt, "job-b").expect_err("foreign live lease blocks");
        assert_eq!(holder.job_id, "job-x");
        assert_eq!(foreign_live_lease(&ckpt).map(|r| r.job_id).as_deref(), Some("job-x"));
        let body = busy_error_json(&holder);
        assert_eq!(body["error"], "bootstrap_checkpoint_locked");
        assert!(body["message"].as_str().unwrap().contains("job-x"));
        let _ = std::fs::remove_file(&lock);

        // Dead holder pid is stale and reaped.
        let mut dead = LeaseRecord::for_self("job-dead");
        dead.hub_pid = 4_000_000;
        std::fs::write(&lock, serde_json::to_vec(&dead).unwrap()).unwrap();
        let g2 = acquire(&ckpt, "job-c").expect("stale lease reaped");
        assert_eq!(read_lease(&lock).unwrap().job_id, "job-c");
        drop(g2);

        // Foreign host lease younger than stale window stays live.
        let mut remote = LeaseRecord::for_self("job-remote");
        remote.host = String::from("other-replica");
        assert!(remote.is_live());
        remote.acquired_at_unix = 1;
        assert!(!remote.is_live());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
