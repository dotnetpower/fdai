// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an image holds, without any vulnerability yet.
//!
//! The isolated reader answers with this. It names packages and places and carries no file, so it can be kept
//! and compared again when a new vulnerability appears. The lists of a virtual machine or a web app use the
//! same form.

use analyzer_edb::CoverageLimit;
use analyzer_sca::lockfiles::LockedDependency;
use analyzer_sca::version::{normalize_package_name, Ecosystem};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::extractors::DistroInfo;
use crate::forensics::{ImageForensicFinding, LibraryNameMatch};
use crate::provenance::ProvenanceVerificationReport;
use crate::{ImageHardeningSummary, LayerWasteSummary};

pub const CONTENTS_VERSION: u32 = 1;
const MAX_PLACES: usize = 16;
const MAX_PACKAGES: usize = 200_000;
const MAX_FINDINGS: usize = 100_000;
const MAX_SERVICES: usize = 5_000;
const MAX_NAME: usize = 512;
const MAX_TEXT: usize = 4_096;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownLayer {
    pub digest: String,
    pub created_by: String,
    pub base: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KnownPackage {
    pub ecosystem: Ecosystem,
    pub name: String,
    pub version: String,
    /// The file or folder that names the package.
    #[serde(default)]
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default)]
    pub purl: String,
    /// How the package was found, such as `os_dpkg` or `app_dotnet_shared_runtime`.
    #[serde(default)]
    pub tier: String,
    /// The source package, when an RPM package is a part of another one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default)]
    pub layer: usize,
    #[serde(default)]
    pub direct: bool,
    /// `entrypoint_reachable`, `code_reachable`, `installed_unused`, or empty when nobody could tell.
    #[serde(default)]
    pub used: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proof: Vec<String>,
    /// Class folders of a Java library that names no group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub class_roots: Vec<String>,
}

impl KnownPackage {
    #[must_use]
    pub fn dependency(&self) -> LockedDependency {
        let name = self.name.clone();
        LockedDependency {
            ecosystem: self.ecosystem,
            normalized_name: normalize_package_name(self.ecosystem, &name),
            purl: self.purl.clone(),
            name,
            version: self.version.clone(),
            lockfile_path: self.path.clone(),
            lockfile_line: 1,
            direct: self.direct,
            license_spdx: if self.license.is_empty() { String::from("UNKNOWN") } else { self.license.clone() },
        }
    }
}

/// A program that runs on a machine.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownService {
    /// The name of the service, or of the program when it is none.
    pub name: String,
    pub program: String,
    /// The file that `program` runs, such as `shop.dll`. Its other arguments never leave the machine.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file: String,
}

/// One image for one platform, or one machine.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownSystem {
    pub platform: String,
    pub digest: String,
    pub distro: DistroInfo,
    pub layers: Vec<KnownLayer>,
    pub packages: Vec<KnownPackage>,
    /// Labels that name the source of the image.
    pub source_labels: BTreeMap<String, String>,
    /// What runs on a machine.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<KnownService>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageContents {
    pub schema_version: u32,
    pub source_kind: String,
    pub target: String,
    /// What the registry returned for `target`. Another digest means another image under the same name.
    pub digest: String,
    pub systems: Vec<KnownSystem>,
    pub total_layers: usize,
    pub shared_layers: usize,
    pub programs: usize,
    pub hardening: ImageHardeningSummary,
    pub layer_waste: LayerWasteSummary,
    pub findings: Vec<ImageForensicFinding>,
    pub library_name_matches: Vec<LibraryNameMatch>,
    pub provenance: Vec<ProvenanceVerificationReport>,
    pub coverage_limits: Vec<CoverageLimit>,
}

/// A package name or version as all package tools write them. Anything else is no package.
fn is_plain(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_NAME && text.chars().all(|c| !c.is_control() && !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '\\'))
}

fn shorten(text: &mut String) {
    if text.chars().any(char::is_control) {
        text.retain(|c| !c.is_control());
    }
    if text.len() > MAX_TEXT {
        let cut = (0..=MAX_TEXT).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
        text.truncate(cut);
    }
}

impl ImageContents {
    /// Checks what the isolated reader answered, because the image may have taken it over.
    ///
    /// A value that no package tool writes is dropped and counted, so it can't hide anything silently.
    pub fn validated(mut self) -> Result<Self, String> {
        if self.schema_version != CONTENTS_VERSION {
            return Err(format!("the list has the unknown version {}", self.schema_version));
        }
        let packages: usize = self.systems.iter().map(|s| s.packages.len()).sum();
        if packages > MAX_PACKAGES || self.findings.len() > MAX_FINDINGS || self.systems.len() > 64 {
            return Err(String::from("the list is larger than any real image"));
        }
        [&mut self.source_kind, &mut self.target, &mut self.digest].into_iter().for_each(shorten);
        let mut dropped = 0;
        for system in &mut self.systems {
            [&mut system.platform, &mut system.digest].into_iter().for_each(shorten);
            system.packages.retain_mut(|package| {
                // The products of Microsoft have names of several words, all of them made here.
                let words = package.ecosystem == Ecosystem::Windows && package.name.len() <= 80 && package.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.'));
                let plain = (words || is_plain(&package.name)) && is_plain(&package.version) && package.layer <= system.layers.len();
                dropped += usize::from(!plain);
                [&mut package.path, &mut package.license, &mut package.purl, &mut package.tier, &mut package.used].into_iter().for_each(shorten);
                package.proof.truncate(MAX_PLACES);
                package.proof.iter_mut().for_each(shorten);
                package.class_roots.truncate(64);
                plain
            });
            system.services.truncate(MAX_SERVICES);
            system.services.iter_mut().for_each(|s| [&mut s.name, &mut s.program, &mut s.file].into_iter().for_each(shorten));
            system.layers.iter_mut().for_each(|layer| shorten(&mut layer.created_by));
            system.source_labels = std::mem::take(&mut system.source_labels).into_iter().take(64).map(|(mut key, mut value)| {
                [&mut key, &mut value].into_iter().for_each(shorten);
                (key, value)
            }).collect();
        }
        for finding in &mut self.findings {
            [&mut finding.rule_id, &mut finding.cwe_id, &mut finding.severity, &mut finding.category, &mut finding.path, &mut finding.title, &mut finding.masked_preview, &mut finding.remediation].into_iter().for_each(shorten);
        }
        self.coverage_limits.truncate(10_000);
        self.coverage_limits.iter_mut().for_each(|limit| shorten(&mut limit.detail));
        if dropped > 0 {
            self.coverage_limits.push(CoverageLimit {
                code: String::from("image.package_name_refused"),
                detail: format!("{dropped} packages have a name or a version that no package tool writes"),
            });
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_over_reader_can_not_send_markup_or_hide_packages() {
        let package = |name: &str| serde_json::json!({"ecosystem": "Npm", "name": name, "version": "1.0.0", "path": "a\u{1b}[2J"});
        let list = |version: u32, names: &[&str]| {
            let packages: Vec<_> = names.iter().map(|n| package(n)).collect();
            serde_json::from_value::<ImageContents>(serde_json::json!({"schema_version": version, "systems": [{"packages": packages}]})).unwrap_or_default()
        };
        let checked = list(CONTENTS_VERSION, &["left-pad", "<script>", "a b"]).validated().unwrap_or_default();
        assert_eq!(checked.systems[0].packages.len(), 1);
        assert_eq!(checked.systems[0].packages[0].path, "a[2J");
        assert!(checked.coverage_limits[0].detail.starts_with("2 packages"));
        assert!(list(9, &[]).validated().is_err());
    }
}
