// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Chooses the Ubuntu advisories that say something about a container image.
//!
//! The Ubuntu archive is ten times larger than all others together, because it repeats each kernel
//! problem for each of 200 kernel packages. A container uses the kernel of its host.

use std::path::Path;

/// `USN-…` and `LSN-…` notices repeat what `UBUNTU-CVE-…` says about each vulnerability.
pub(super) fn wants_entry(name: &str) -> bool {
    !name.starts_with("USN-") && !name.starts_with("LSN-")
}

/// Replaces a downloaded archive of 1 GB by one of about 60 MB with the entries that a scan can use.
pub fn shrink_ubuntu_archive(archive: &Path) -> std::io::Result<()> {
    let small = archive.with_extension("small");
    let done = super::zip_reader::copy_entries(archive, &small, wants_entry, names_other_package)
        .and_then(|()| std::fs::rename(&small, archive));
    if done.is_err() {
        let _ = std::fs::remove_file(&small);
    }
    done
}

/// `linux`, `linux-aws`, `linux-hwe-6.8` and so on, but not a user program such as `linuxptp`.
pub(super) fn is_kernel_package(name: &str) -> bool {
    name == "linux"
        || name
            .strip_prefix("linux-")
            .is_some_and(|flavor| !flavor.starts_with("firmware") && flavor != "entra-sso")
}

/// Whether an advisory names a package other than a kernel. Reads the text and not the JSON, because
/// 93% of the 10 GB are advisories without one.
pub(super) fn names_other_package(json: &[u8]) -> bool {
    const KEY: &[u8] = b"\"name\"";
    let mut rest = json;
    while let Some(at) = find(rest, KEY) {
        rest = &rest[at + KEY.len()..];
        let value = rest
            .iter()
            .position(|b| !matches!(b, b' ' | b':' | b'\n' | b'\r' | b'\t'))
            .map_or(rest, |start| &rest[start..]);
        let Some(text) = value.strip_prefix(b"\"") else {
            continue;
        };
        let end = text.iter().position(|b| *b == b'"').unwrap_or(text.len());
        if !std::str::from_utf8(&text[..end]).is_ok_and(is_kernel_package) {
            return true;
        }
    }
    false
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

/// The release of `Ubuntu:24.04:LTS` or `Ubuntu:Pro:24.04:LTS`: `24.04`. `None` for special builds such as
/// `Ubuntu:Pro:FIPS-updates:22.04:LTS`, whose version numbers mean nothing for the normal packages.
pub(super) fn release(qualifier: &str) -> Option<String> {
    let parts: Vec<&str> = qualifier.split(':').map(str::trim).filter(|part| !part.is_empty()).collect();
    let is_release = |part: &str| part.starts_with(|c: char| c.is_ascii_digit());
    let release = parts.iter().find(|part| is_release(part))?;
    let normal = parts.iter().all(|part| {
        is_release(part) || part.eq_ignore_ascii_case("lts") || part.eq_ignore_ascii_case("pro")
    });
    normal.then(|| (*release).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_document_about_kernels_alone_is_left_out() {
        let doc = |names: &[&str]| {
            let affected: Vec<_> =
                names.iter().map(|n| serde_json::json!({"package": {"name": n, "ecosystem": "Ubuntu:24.04:LTS"}})).collect();
            serde_json::json!({"id": "UBUNTU-CVE-2026-1", "affected": affected}).to_string()
        };
        assert!(!names_other_package(doc(&["linux", "linux-aws", "linux-hwe-6.8"]).as_bytes()));
        for other in ["xen", "linuxptp", "linux-firmware"] {
            assert!(names_other_package(doc(&["linux", other]).as_bytes()), "{other}");
        }
    }

    #[test]
    fn special_builds_have_no_release() {
        for (qualifier, expected) in [
            ("24.04:LTS", Some("24.04")),
            ("Pro:20.04:LTS", Some("20.04")),
            ("25.10", Some("25.10")),
            ("Pro:FIPS-updates:22.04:LTS", None),
            ("Nvidia-BlueField:22.04:LTS", None),
        ] {
            assert_eq!(release(qualifier).as_deref(), expected, "{qualifier}");
        }
    }
}
