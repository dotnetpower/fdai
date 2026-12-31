// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Chooses the Ubuntu advisories that say something about a container image or a virtual machine.
//!
//! The Ubuntu archive is ten times larger than all others together, because it repeats each kernel
//! problem for each of 200 kernel packages. Only the kernels that a machine in Azure starts stay in it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// `USN-…` and `LSN-…` notices repeat what `UBUNTU-CVE-…` says about each vulnerability.
pub(super) fn wants_entry(name: &str) -> bool {
    !name.starts_with("USN-") && !name.starts_with("LSN-")
}

/// What a scan can use of one document.
#[derive(Debug)]
pub(super) enum Useful {
    All,
    Nothing,
    /// A document about kernels alone, with those of Azure and without the list of every build.
    Part(Vec<u8>),
}

/// Replaces a downloaded archive of 1 GB by a small one with the entries that a scan can use.
pub fn shrink_ubuntu_archive(archive: &Path) -> std::io::Result<()> {
    let small = archive.with_extension("small");
    let done = super::zip_reader::copy_entries(archive, &small, wants_entry, useful)
        .and_then(|()| std::fs::rename(&small, archive));
    if done.is_err() {
        let _ = std::fs::remove_file(&small);
    }
    done
}

/// `linux`, `linux-aws`, `linux-hwe-6.8` and so on, but not a user program such as `linuxptp`.
#[must_use]
pub fn is_kernel_package(name: &str) -> bool {
    name == "linux"
        || name
            .strip_prefix("linux-")
            .is_some_and(|flavor| !flavor.starts_with("firmware") && flavor != "entra-sso")
}

/// Kernels between two long-term versions. Their support is over, so all that remains is to replace them, and
/// each one takes as much space as all programs of a release. A scan says that such a kernel has no list.
const ENDED: [&str; 10] = ["5.0", "5.3", "5.8", "5.11", "5.13", "5.19", "6.2", "6.5", "6.11", "6.14"];

/// The kernels of the Ubuntu images for Azure, and the normal one that a person can install instead.
pub(super) fn is_azure_kernel(name: &str) -> bool {
    let line = ["linux-azure-fde", "linux-azure", "linux-hwe", "linux"].iter().find_map(|kind| name.strip_prefix(kind));
    match line.and_then(|line| line.strip_prefix('-')) {
        Some(number) => number.starts_with(|c: char| c.is_ascii_digit()) && !ENDED.contains(&number),
        None => line == Some(""),
    }
}

/// Kernels of releases before 20.04 take a third of the list, and their support is over as well.
pub(super) fn keeps_kernel(name: &str, release: Option<&str>) -> bool {
    is_azure_kernel(name) && release.is_some_and(|release| release >= "20")
}

/// The parts of a document that the index keeps. A kernel document also lists 40,000 builds.
#[derive(Deserialize, Serialize)]
struct Document {
    id: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    withdrawn: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    aliases: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    upstream: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    severity: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    summary: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    details: Value,
    #[serde(default)]
    affected: Vec<Affected>,
}

#[derive(Deserialize, Serialize)]
struct Affected {
    package: Package,
    #[serde(default)]
    ranges: Value,
}

#[derive(Deserialize, Serialize)]
struct Package {
    name: String,
    ecosystem: String,
}

pub(super) fn useful(json: &[u8]) -> Useful {
    if names_other_package(json) {
        return Useful::All;
    }
    let Ok(mut document) = serde_json::from_slice::<Document>(json) else {
        // The index reads it once more and leaves it out by its own rules.
        return Useful::All;
    };
    document.affected.retain(|one| keeps_kernel(&one.package.name, release(one.package.ecosystem.strip_prefix("Ubuntu:").unwrap_or("")).as_deref()));
    if document.affected.is_empty() {
        return Useful::Nothing;
    }
    serde_json::to_vec(&document).map_or(Useful::All, Useful::Part)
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
    fn a_document_about_kernels_keeps_those_of_azure() {
        let one = |name: &str, release: &str| serde_json::json!({"package": {"name": name, "ecosystem": format!("Ubuntu:{release}")},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "6.8.0-60.63"}]}], "versions": ["6.8.0-31.31"]});
        let doc = |affected: Value| serde_json::json!({"id": "UBUNTU-CVE-2026-1", "upstream": ["CVE-2026-1"], "affected": affected}).to_string();
        let Useful::Part(kept) = useful(doc(serde_json::json!([one("linux-aws", "24.04:LTS"), one("linux-azure", "24.04:LTS"), one("linux-azure", "Pro:FIPS:22.04:LTS")])).as_bytes()) else {
            panic!("a part");
        };
        let found = super::super::parse_osv_advisory_json(&kept);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].package_norm.as_str(), found[0].ranges[0].fixed.as_deref()), ("linux-azure", Some("6.8.0-60.63")));
        assert!(matches!(useful(doc(serde_json::json!([one("linux-aws", "24.04:LTS")])).as_bytes()), Useful::Nothing));
        for (name, kept) in [("linux", true), ("linux-azure-6.8", true), ("linux-hwe-7.0", true), ("linux-azure-6.2", false), ("linux-azure-nvidia", false), ("linux-oem-6.8", false)] {
            assert_eq!(is_azure_kernel(name), kept, "{name}");
        }
        assert!(matches!(useful(doc(serde_json::json!([one("xen", "24.04:LTS")])).as_bytes()), Useful::All));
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
