// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! File access for walks over a repository that nobody vouches for: opening a file without following
//! a link, and telling the code of the scanned repository from what only lies in its folder: linked
//! git worktrees and files that git ignores.

use std::collections::BTreeSet;
use std::fs;
use std::io::{Error, ErrorKind, Read as _, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(unix)]
const fn platform_o_nofollow() -> i32 {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
    ))]
    {
        0o100_000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
    ))]
    {
        0o400_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0100
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

#[cfg(unix)]
const fn platform_o_nonblock() -> i32 {
    #[cfg(target_os = "linux")]
    {
        0o4_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0004
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

/// Opens `path` for reading. Fails on a symbolic link and does not wait on a pipe.
pub fn open_no_follow(path: &Path) -> Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(platform_o_nofollow() | platform_o_nonblock());
    }
    opts.open(path)
}

/// Reads a regular UTF-8 file of at most `max_bytes`. Every check is made on the opened file, so
/// exchanging the path between a check and the read gains nothing.
pub fn read_text_no_follow(path: &Path, max_bytes: u64) -> Result<String> {
    let file = open_no_follow(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return Err(Error::new(ErrorKind::InvalidData, "not a regular file, or too large"));
    }
    let mut text = String::new();
    file.take(max_bytes + 1).read_to_string(&mut text)?;
    if text.len() as u64 > max_bytes {
        return Err(Error::new(ErrorKind::InvalidData, "grew while it was read"));
    }
    Ok(text)
}

/// A `.git` file and the files of a worktree entry hold one path.
const MAX_POINTER_BYTES: u64 = 4096;

/// What lies in the folder of a repository but is no part of it: the worktrees that git registered,
/// each another checkout of the same code, and the files that git ignores.
#[derive(Debug, Default)]
pub struct NotInRepo {
    /// Ignored files and folders. Git never lists a committed file here, so a rule in the scanned
    /// repository cannot hide its code.
    ignored: BTreeSet<PathBuf>,
    /// `<git directory>/worktrees`, resolved.
    registry: Option<PathBuf>,
}

impl NotInRepo {
    /// Finds the repository that `root` is in. `root` may itself be a worktree or a folder in one.
    #[must_use]
    pub fn of(root: &Path) -> Self {
        let registry = fs::canonicalize(root).ok().and_then(|root| {
            let dir = root.ancestors().find(|d| fs::symlink_metadata(d.join(".git")).is_ok())?;
            let git = dir.join(".git");
            let git = if git.is_dir() { git } else { git_dir_named_by(&git)? };
            let common = match read_text_no_follow(&git.join("commondir"), MAX_POINTER_BYTES) {
                Ok(c) => git.join(c.trim()),
                Err(_) => git,
            };
            fs::canonicalize(common.join("worktrees")).ok()
        });
        Self { registry, ignored: ignored_by_git(root) }
    }

    /// True for a path that git ignores, and for a worktree of this repository.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.ignored.contains(path) || self.is_worktree(path)
    }

    /// The `.git` file alone proves nothing: its entry must be in this repository's registry and
    /// point back to `dir`.
    fn is_worktree(&self, dir: &Path) -> bool {
        let Some(registry) = &self.registry else { return false };
        let pointer = dir.join(".git");
        let Some(entry) = git_dir_named_by(&pointer) else { return false };
        entry.parent() == Some(registry.as_path())
            && entry.join("HEAD").is_file()
            && read_text_no_follow(&entry.join("gitdir"), MAX_POINTER_BYTES)
                .ok()
                .and_then(|back| fs::canonicalize(entry.join(back.trim())).ok())
                .is_some_and(|back| fs::canonicalize(&pointer).is_ok_and(|p| p == back))
    }
}

/// Files and whole folders below `root` that git ignores, or nothing when `root` is in no repository.
fn ignored_by_git(root: &Path) -> BTreeSet<PathBuf> {
    // The scanned repository may name a program in `core.fsmonitor`, which must not run.
    let listed = Command::new("git")
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(root)
        .args(["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])
        .stderr(Stdio::null())
        .output();
    let Ok(listed) = listed else { return BTreeSet::new() };
    let text = String::from_utf8_lossy(&listed.stdout);
    let names: Vec<&str> = text.split('\0').filter(|name| !name.is_empty()).collect();
    // Someone who scans an ignored folder itself wants its files.
    if !listed.status.success() || names.contains(&"./") {
        return BTreeSet::new();
    }
    names.into_iter().map(|name| root.join(name.trim_end_matches('/'))).collect()
}

/// The directory a `.git` file names with `gitdir:`, resolved.
fn git_dir_named_by(pointer: &Path) -> Option<PathBuf> {
    let text = read_text_no_follow(pointer, MAX_POINTER_BYTES).ok()?;
    let named = text.strip_prefix("gitdir:")?.trim();
    fs::canonicalize(pointer.parent()?.join(named)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        assert!(path.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()));
        assert!(fs::write(path, text).is_ok());
    }

    #[test]
    fn only_a_registered_worktree_is_recognised() {
        let base = std::env::temp_dir().join(format!("fdai_worktrees_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let entry = repo.join(".git/worktrees/side");
        let side = repo.join(".work/side");
        write(&entry.join("HEAD"), "ref: refs/heads/side\n");
        write(&entry.join("commondir"), "../..\n");
        write(&entry.join("gitdir"), &format!("{}\n", side.join(".git").display()));
        write(&side.join(".git"), &format!("gitdir: {}\n", entry.display()));
        // Planted: names the entry of another worktree.
        write(&repo.join("src/.git"), &format!("gitdir: {}\n", entry.display()));
        // Planted: names a directory of its own making, inside the scanned tree.
        write(&repo.join("lib/meta/worktrees/lib/HEAD"), "ref: refs/heads/x\n");
        write(&repo.join("lib/meta/worktrees/lib/gitdir"), &repo.join("lib/.git").display().to_string());
        write(&repo.join("lib/.git"), "gitdir: meta/worktrees/lib\n");
        // A submodule is code of its own.
        write(&repo.join(".git/modules/dep/HEAD"), "ref: refs/heads/main\n");
        write(&repo.join("dep/.git"), "gitdir: ../.git/modules/dep\n");

        for root in [repo.clone(), repo.join(".work"), side.clone()] {
            let known = NotInRepo::of(&root);
            assert!(known.contains(&side), "from {}", root.display());
            for other in ["src", "lib", "dep", ".work", "."] {
                assert!(!known.contains(&repo.join(other)), "{other} from {}", root.display());
            }
        }
        assert!(!NotInRepo::of(&base).contains(&side));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_file_that_git_ignores_is_no_part_of_the_repository() {
        let repo = std::env::temp_dir().join(format!("fdai_ignored_{}", std::process::id()));
        let _ = fs::remove_dir_all(&repo);
        for file in ["src/a.rs", "src/kept.rs", "notes/package-lock.json", "out/b.rs"] {
            write(&repo.join(file), "x");
        }
        let git = |args: &[&str]| {
            assert!(Command::new("git").arg("-C").arg(&repo).args(args).output().is_ok_and(|o| o.status.success()));
        };
        git(&["init", "-q"]);
        git(&["add", "src/kept.rs"]);
        write(&repo.join(".gitignore"), "out/\nnotes/*\nkept.rs\n");
        let known = NotInRepo::of(&repo);
        assert!(known.contains(&repo.join("out")));
        assert!(known.contains(&repo.join("notes")) || known.contains(&repo.join("notes/package-lock.json")));
        for part in ["src", "src/a.rs", "src/kept.rs"] {
            assert!(!known.contains(&repo.join(part)), "{part}");
        }
        assert!(!NotInRepo::of(&repo.join("out")).contains(&repo.join("out/b.rs")));
        let _ = fs::remove_dir_all(&repo);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_or_a_large_file_is_not_read() {
        let base = std::env::temp_dir().join(format!("fdai_no_follow_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        write(&base.join("a.txt"), "hello");
        assert!(std::os::unix::fs::symlink(base.join("a.txt"), base.join("b.txt")).is_ok());
        assert_eq!(read_text_no_follow(&base.join("a.txt"), 5).ok().as_deref(), Some("hello"));
        assert!(read_text_no_follow(&base.join("a.txt"), 4).is_err());
        assert!(read_text_no_follow(&base.join("b.txt"), 64).is_err());
        assert!(read_text_no_follow(&base, 64).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
