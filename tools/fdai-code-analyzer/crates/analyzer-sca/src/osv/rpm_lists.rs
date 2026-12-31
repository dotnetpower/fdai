// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The advisories of Red Hat, Rocky Linux, AlmaLinux, and SUSE.
//!
//! One advisory of these publishers is an update that removes many vulnerabilities from many packages. An
//! operator asks for one vulnerability, so the index has one entry for each vulnerability of a source package.
//!
//! A release gets the same fix more than once: one for the newest minor release, and others for machines that
//! stay on an older one (`el9_4`). Comparing such a machine with the newest fix alone would call it vulnerable
//! after its own update.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use super::index_build::{PackedAdvisory, Packages};
use super::{parse_cvss_score, pkg_index_key, severity_of_score, zip_reader, CompactAdvisory, VersionRangeEvent};
use crate::version::{compare_rpm_versions, normalize_package_name, Ecosystem};

/// The archives and the ecosystem whose index holds them.
const ARCHIVES: [(&str, Ecosystem); 5] = [
    ("Red Hat", Ecosystem::RedHat),
    ("Rocky Linux", Ecosystem::RedHat),
    ("AlmaLinux", Ecosystem::RedHat),
    ("SUSE", Ecosystem::Suse),
    ("openSUSE", Ecosystem::Suse),
];
/// An update of the SUSE kernel names each of its builds and has up to 20 MB.
const MAX_ENTRY_BYTES: usize = 48 * 1024 * 1024;

/// The folder of one of these archives, `<dir>/Red Hat/all.zip`.
pub(super) fn archive(path: &Path) -> Option<Ecosystem> {
    let folder = path.parent()?.file_name()?.to_str()?;
    ARCHIVES.iter().find(|(name, _)| path.file_name().is_some_and(|file| file == "all.zip") && *name == folder).map(|(_, eco)| *eco)
}

/// Whether the advisories of this ecosystem need the way of this module.
#[must_use]
pub const fn is_rpm_family(eco: Ecosystem) -> bool {
    matches!(eco, Ecosystem::RedHat | Ecosystem::Suse)
}

/// Which release of the lists an operating system uses: `8`, `rocky-9`, `alma-9`, `15.5`, `leap-15.6`.
/// Red Hat and its rebuilds number their updates in one line for each major release.
#[must_use]
pub fn release_of(distro_id: &str, version: &str) -> String {
    let major = version.split('.').next().unwrap_or(version);
    match distro_id {
        "rhel" | "centos" => major.to_owned(),
        "rocky" => format!("rocky-{major}"),
        "almalinux" => format!("alma-{major}"),
        "opensuse-leap" => format!("leap-{version}"),
        _ => version.to_owned(),
    }
}

/// A kernel package of these systems. Only the one that runs counts.
#[must_use]
pub fn is_rpm_kernel(name: &str) -> bool {
    name == "kernel" || (name.starts_with("kernel-") && !name.contains("-macros"))
}

/// The release of a product, and whether it is a stream that only stays on an older minor release.
fn stream(ecosystem: &str) -> Option<(Ecosystem, String, bool)> {
    let (publisher, product) = ecosystem.split_once(':')?;
    let major = |text: &str| {
        let number: String = text.chars().take_while(char::is_ascii_digit).collect();
        (number.parse::<u32>().ok()? >= 7).then_some(number)
    };
    match publisher {
        "Red Hat" => {
            let (product, release) = product.split_once(':')?;
            let staying = match product {
                "enterprise_linux" => false,
                "enterprise_linux_eus" | "rhel_eus" | "rhel_e4s" | "rhel_aus" | "rhel_tus" | "rhel_els" | "rhel_eus_long_life" => true,
                _ if product.starts_with("rhel_extras") => false,
                _ => return None,
            };
            Some((Ecosystem::RedHat, major(release)?, staying))
        }
        "Rocky Linux" => Some((Ecosystem::RedHat, format!("rocky-{}", major(product)?), false)),
        "AlmaLinux" => Some((Ecosystem::RedHat, format!("alma-{}", major(product)?), false)),
        "openSUSE" => {
            let release = product.strip_prefix("Leap ")?;
            release.starts_with(|c: char| c.is_ascii_digit()).then(|| (Ecosystem::Suse, format!("leap-{release}"), false))
        }
        "SUSE" => {
            const PARTS: [&str; 4] = ["Linux Enterprise Server for SAP Applications ", "Linux Enterprise Server for SAP applications ", "Linux Enterprise Server ", "Linux Enterprise Module for "];
            let rest = PARTS.iter().find_map(|part| product.strip_prefix(part))?;
            // `15 SP5-LTSS`, `16.0`, `Basesystem 15 SP5`.
            let at = rest.match_indices(' ').map(|(at, _)| at + 1).chain([0]).find(|at| rest[*at..].starts_with("1"))?;
            let mut words = rest[at..].split([' ', '-']);
            let release = words.next().filter(|word| word.bytes().all(|b| b.is_ascii_digit() || b == b'.'))?;
            let pack = words.next().and_then(|word| word.strip_prefix("SP")).filter(|n| n.bytes().all(|b| b.is_ascii_digit()));
            Some((Ecosystem::Suse, pack.map_or_else(|| release.to_owned(), |pack| format!("{release}.{pack}")), false))
        }
        _ => None,
    }
}

#[derive(Clone, Default)]
struct Entry {
    advisory: Box<str>,
    summary: Box<str>,
    score: Option<f64>,
    fixes: BTreeSet<Box<str>>,
    staying: BTreeSet<Box<str>>,
}

/// What the archives say, for each package, release, and vulnerability.
#[derive(Default)]
pub(super) struct RpmLists {
    found: BTreeMap<(Ecosystem, Box<str>), Entries>,
    /// The source packages that each built package of SUSE came from.
    built_from: BTreeMap<Box<str>, BTreeSet<Box<str>>>,
}

/// By release and vulnerability.
type Entries = BTreeMap<(Box<str>, Box<str>), Entry>;

impl RpmLists {
    pub(super) fn read(&mut self, archive: &Path) -> Result<usize, String> {
        zip_reader::for_each_json_up_to(archive, MAX_ENTRY_BYTES, |_| true, |_, json| self.take(json))
    }

    pub(super) fn take(&mut self, json: &[u8]) {
        let Ok(doc) = serde_json::from_slice::<Value>(json) else { return };
        let Some(id) = doc["id"].as_str().filter(|_| doc["withdrawn"].as_str().is_none_or(str::is_empty)) else { return };
        let named = |key: &str| -> Vec<&str> {
            doc[key].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|name| name.starts_with("CVE-")).collect()
        };
        let cves = Some(named("upstream")).filter(|cves| !cves.is_empty()).unwrap_or_else(|| named("related"));
        if cves.is_empty() {
            return;
        }
        let mut updates: BTreeMap<(Ecosystem, String, bool), BTreeMap<String, &str>> = BTreeMap::new();
        let mut built: BTreeMap<String, BTreeMap<&str, &str>> = BTreeMap::new();
        for part in doc["affected"].as_array().into_iter().flatten() {
            let Some((eco, release, staying)) = part.pointer("/package/ecosystem").and_then(Value::as_str).and_then(stream) else { continue };
            let Some(name) = part.pointer("/package/name").and_then(Value::as_str) else { continue };
            let name = normalize_package_name(eco, name);
            if is_rpm_kernel(&name) && !["kernel", "kernel-rt", "kernel-default", "kernel-azure"].contains(&name.as_str()) {
                continue;
            }
            if eco == Ecosystem::Suse {
                let names = part.pointer("/ecosystem_specific/binaries").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).flatten();
                built.entry(release.clone()).or_default().extend(names.filter_map(|(name, version)| Some((name.as_str(), version.as_str()?))));
            }
            let events = part["ranges"].as_array().into_iter().flatten().flat_map(|range| range["events"].as_array().into_iter().flatten());
            if let Some(fixed) = events.filter_map(|event| event["fixed"].as_str()).map(str::trim).find(|fixed| !fixed.is_empty()) {
                updates.entry((eco, release, staying)).or_default().insert(name, fixed.strip_prefix("0:").unwrap_or(fixed));
            }
        }
        self.note_sources(&updates, &built);
        let score = doc["severity"].as_array().into_iter().flatten().filter_map(|s| parse_cvss_score(&s["score"])).reduce(f64::max);
        let summary: String = doc["summary"].as_str().unwrap_or(id).lines().next().unwrap_or(id).trim().chars().take(160).collect();
        for ((eco, release, staying), packages) in &updates {
            for (name, fixed) in packages {
                // `openssl-libs` is a part of `openssl`, and an installed package names its source. SUSE names sources only.
                let part_of_another = *eco != Ecosystem::Suse && name.match_indices('-').any(|(at, _)| packages.get(&name[..at]) == Some(fixed));
                if part_of_another {
                    continue;
                }
                let of_package = self.found.entry((*eco, name.as_str().into())).or_default();
                for cve in &cves {
                    let entry = of_package.entry((release.as_str().into(), (*cve).into())).or_default();
                    // The first advisory of the newest line is the one to name.
                    if entry.advisory.is_empty() || (entry.fixes.is_empty() && !staying) {
                        (entry.advisory, entry.summary, entry.score) = (id.into(), summary.as_str().into(), score);
                    }
                    (if *staying { &mut entry.staying } else { &mut entry.fixes }).insert((*fixed).into());
                }
            }
        }
    }

    /// SUSE lists the built packages of the whole update. The ones with the version of a source are from it, and the
    /// shortest name is the source itself: `gcc16` and not `cross-arm-gcc16`.
    fn note_sources(&mut self, updates: &BTreeMap<(Ecosystem, String, bool), BTreeMap<String, &str>>, built: &BTreeMap<String, BTreeMap<&str, &str>>) {
        for ((_, release, _), packages) in updates {
            let mut source_of: BTreeMap<&str, &str> = BTreeMap::new();
            for (name, fixed) in packages {
                let source = source_of.entry(fixed).or_insert(name);
                if name.len() < source.len() {
                    *source = name;
                }
            }
            for (part, version) in built.get(release).into_iter().flatten() {
                if let Some(source) = source_of.get(version).filter(|source| !is_rpm_kernel(source)) {
                    self.built_from.entry((*part).into()).or_default().insert((*source).into());
                }
            }
        }
    }

    /// SUSE replaces `libgcc_s1` of `gcc14` with the one of `gcc16`, and then names only `gcc16`. A part that
    /// came from more than one version of a source has the entries of each of them under its own name.
    fn moved_parts(&self) -> BTreeMap<Box<str>, Entries> {
        let source = |name: &str| self.found.get(&(Ecosystem::Suse, name.into()));
        // `gcc14` and `gcc16`, and not the drivers that every build of the kernel brings along.
        let family = |name: &str| name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '_')).to_owned();
        let one_family = |sources: &BTreeSet<Box<str>>| sources.iter().map(|name| family(name)).collect::<BTreeSet<_>>().len() == 1;
        let moved = self.built_from.iter().filter(|(built, sources)| sources.len() > 1 && one_family(sources) && source(built).is_none());
        moved
            .map(|(built, sources)| {
                let mut all = Entries::new();
                for (key, entry) in sources.iter().filter_map(|name| source(name)).flatten() {
                    let known = all.entry(key.clone()).or_insert_with(|| entry.clone());
                    known.fixes.extend(entry.fixes.iter().cloned());
                }
                (built.clone(), all)
            })
            .collect()
    }

    /// The packages of one ecosystem. The score of one vulnerability from another publisher comes before the score
    /// of the whole update.
    pub(super) fn packages(&self, eco: Ecosystem, scores: &BTreeMap<String, f64>) -> Packages {
        let mut packages = Packages::new();
        let moved = if eco == Ecosystem::Suse { self.moved_parts() } else { BTreeMap::new() };
        let sources = self.found.iter().filter(|((of, _), _)| *of == eco).map(|((_, name), entries)| (name, entries));
        for (name, entries) in sources.chain(&moved) {
            let list = entries.iter().filter_map(|((release, cve), entry)| {
                let score = scores.get(cve.as_ref()).copied().or(entry.score);
                let fixed = |fix: &str| VersionRangeEvent { introduced: String::from("0"), fixed: Some(fix.to_owned()), last_affected: None };
                PackedAdvisory::new(&CompactAdvisory {
                    id: entry.advisory.to_string(),
                    aliases: vec![cve.to_string()],
                    ecosystem: eco,
                    ecosystem_release: Some(release.to_string()),
                    package_norm: name.to_string(),
                    severity: score.and_then(severity_of_score).unwrap_or("medium").to_owned(),
                    cvss_score: score,
                    cwe_ids: Vec::new(),
                    summary: entry.summary.to_string(),
                    unmaintained: false,
                    ranges: entry.fixes.iter().map(|fix| fixed(fix)).collect(),
                    exact_versions: Vec::new(),
                    staying_fixes: entry.staying.iter().map(ToString::to_string).collect(),
                })
            });
            packages.insert(pkg_index_key(eco, name), list.collect());
        }
        packages
    }
}

/// `el8_6` of `4.18.0-372.9.1.el8_6` and `el8.6` of a module.
fn minor_mark(version: &str) -> Option<String> {
    let at = version.rfind("el").filter(|at| *at > 0 && matches!(version.as_bytes()[at - 1], b'.' | b'+' | b'_'))?;
    let mark: String = version[at + 2..].chars().take_while(|c| c.is_ascii_digit() || matches!(c, '_' | '.')).collect();
    let mut numbers = mark.split(['_', '.']).filter(|n| !n.is_empty());
    Some(format!("{}.{}", numbers.next()?, numbers.next()?))
}

fn is_module(version: &str) -> bool {
    version.contains(".module")
}

/// `18` and `18.20` of `1:18.20.4-1.module+el8.10.0`.
fn module_stream(version: &str) -> (Option<&str>, Option<&str>) {
    let plain = version.split_once(':').map_or(version, |(_, rest)| rest);
    let mut numbers = plain.split(['.', '-']);
    (numbers.next(), numbers.next())
}

/// The fix that this installed package still needs, and `None` when it has it or the update is for another line.
pub(super) fn missing_fix(adv: &CompactAdvisory, installed: &str) -> Option<String> {
    // The name of a source package has no epoch, so then it does not count in the fix either.
    let without_epoch = !installed.contains(':');
    let older = |a: &str, b: &str| {
        let b = if without_epoch { b.split_once(':').map_or(b, |(_, rest)| rest) } else { b };
        compare_rpm_versions(a, b)
    };
    let module = is_module(installed);
    let (major, minor) = module_stream(installed);
    let line = |fixes: Vec<&str>| -> Vec<String> {
        let same: Vec<&str> = fixes.into_iter().filter(|fix| is_module(fix) == module).collect();
        if !module {
            return same.into_iter().map(str::to_owned).collect();
        }
        // A module has several versions side by side, such as Node.js 18 and 20.
        let exact: Vec<String> = same.iter().filter(|fix| module_stream(fix) == (major, minor)).map(ToString::to_string).collect();
        if exact.is_empty() { same.into_iter().filter(|fix| module_stream(fix).0 == major).map(str::to_owned).collect() } else { exact }
    };
    let newest = line(adv.ranges.iter().filter_map(|range| range.fixed.as_deref()).collect());
    let staying = line(adv.staying_fixes.iter().map(String::as_str).collect());
    let mark = minor_mark(installed);
    let own: Vec<String> = newest.iter().chain(&staying).filter(|fix| mark.is_some() && minor_mark(fix) == mark).cloned().collect();
    let mut candidates = [own, newest, staying].into_iter().find(|fixes| !fixes.is_empty())?;
    // The step to a newer version can lose a fix, which then comes again for that version.
    let upstream = |version: &str| version.split_once(':').map_or(version, |(_, rest)| rest).split('-').next().map(str::to_owned);
    if candidates.iter().any(|fix| upstream(fix) == upstream(installed)) {
        candidates.retain(|fix| upstream(fix) == upstream(installed));
    }
    let first = candidates.into_iter().min_by(|a, b| compare_rpm_versions(a, b))?;
    // A module is built again as a whole. A package of it with the same version did not change.
    let before_build = |version: &str| version.split(".module").next().map(str::to_owned);
    if module && before_build(&first) == before_build(installed) {
        return None;
    }
    (older(installed, &first) == Ordering::Less).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advisory(newest: &[&str], staying: &[&str]) -> CompactAdvisory {
        let entry = |fixes: &[&str]| fixes.iter().map(|fix| Box::from(*fix)).collect();
        let entry = Entry { advisory: "RHSA-1".into(), fixes: entry(newest), staying: entry(staying), ..Entry::default() };
        let found = BTreeMap::from([((Ecosystem::RedHat, "p".into()), BTreeMap::from([(("9".into(), "CVE-2026-1000".into()), entry)]))]);
        let packages = RpmLists { found, ..RpmLists::default() }.packages(Ecosystem::RedHat, &BTreeMap::new());
        let bytes = packages["Red Hat::p"][0].json();
        serde_json::from_slice(bytes).unwrap()
    }

    #[test]
    fn a_machine_that_stays_on_a_minor_release_is_compared_with_its_own_update() {
        let adv = advisory(&["1:3.2.2-6.el9_5.1"], &["1:3.0.7-28.el9_4"]);
        assert_eq!(missing_fix(&adv, "1:3.0.7-27.el9_4").as_deref(), Some("1:3.0.7-28.el9_4"));
        assert_eq!(missing_fix(&adv, "1:3.0.7-28.el9_4"), None);
        assert_eq!(missing_fix(&adv, "1:3.0.7-27.el9").as_deref(), Some("1:3.2.2-6.el9_5.1"));
        assert_eq!(missing_fix(&adv, "1:3.2.2-6.el9_6"), None);
        // A source package without an epoch.
        assert_eq!(missing_fix(&adv, "3.2.2-7.el9_5"), None);
        assert!(missing_fix(&adv, "3.2.2-5.el9_5").is_some());
        // The fix came again after the step to a newer version.
        assert_eq!(missing_fix(&advisory(&["3.3.15-7.34.1", "3.3.17-7.42.1"], &[]), "3.3.17-7.39.1").as_deref(), Some("3.3.17-7.42.1"));
        // Only the older line has a fix.
        assert!(missing_fix(&advisory(&[], &["2.0-3.el7_9"]), "2.0-2.el7").is_some());
    }

    #[test]
    fn a_module_is_compared_with_its_own_version_line() {
        let adv = advisory(&["1:18.20.4-1.module+el8.10.0+1+a", "1:20.15.1-1.module+el8.10.0+2+b"], &[]);
        assert!(missing_fix(&adv, "1:18.12.0-1.module+el8.7.0+9+c").is_some());
        assert_eq!(missing_fix(&adv, "1:18.20.4-1.module+el8.10.0+1+a"), None);
        assert_eq!(missing_fix(&adv, "1:16.20.2-1.module+el8.8.0+1+a"), None, "no update for this line is known");
        assert_eq!(missing_fix(&adv, "1:16.20.2-1.el9_4"), None);
        assert_eq!(missing_fix(&adv, "1:18.20.4-1.module+el8.9.0+1+a"), None, "only built again");
    }

    #[test]
    fn one_update_becomes_an_entry_for_each_vulnerability_of_a_source_package() {
        let part = |eco: &str, name: &str, fix: &str| serde_json::json!({ "package": { "ecosystem": eco, "name": name }, "ranges": [{ "type": "ECOSYSTEM", "events": [{ "introduced": "0" }, { "fixed": fix }] }] });
        let mut lists = RpmLists::default();
        lists.take(serde_json::json!({ "id": "RHSA-2026:1", "summary": "Important: openssl", "upstream": ["CVE-2026-0001", "CVE-2026-0002"], "affected": [
            part("Red Hat:enterprise_linux:9::baseos", "openssl", "1:3.2.2-6.el9_5"), part("Red Hat:enterprise_linux:9::baseos", "openssl-libs", "1:3.2.2-6.el9_5"),
            part("Red Hat:rhel_eus:9.4::baseos", "openssl", "1:3.0.7-28.el9_4"), part("Red Hat:openshift:4.2::el9", "openssl", "9-9.el9"), part("Red Hat:enterprise_linux:6::server", "openssl", "0:1-1.el6") ] }).to_string().as_bytes());
        lists.take(serde_json::json!({ "id": "SUSE-1", "upstream": ["CVE-2026-0001"], "affected": [part("SUSE:Linux Enterprise Module for Basesystem 15 SP5", "openssl-3", "3.0.8-1"), part("openSUSE:Leap 15.6", "openssl-3", "3.1.4-1")] }).to_string().as_bytes());
        let packages = lists.packages(Ecosystem::RedHat, &BTreeMap::from([(String::from("CVE-2026-0001"), 9.8)]));
        assert_eq!(packages.keys().collect::<Vec<_>>(), ["Red Hat::openssl"]);
        let entries: Vec<CompactAdvisory> = packages["Red Hat::openssl"].iter().map(|p| serde_json::from_slice(p.json()).unwrap()).collect();
        assert_eq!(entries.iter().map(|a| (a.aliases[0].as_str(), a.severity.as_str(), a.ecosystem_release.as_deref())).collect::<Vec<_>>(), [("CVE-2026-0001", "critical", Some("9")), ("CVE-2026-0002", "medium", Some("9"))]);
        assert_eq!((entries[0].ranges.len(), entries[0].staying_fixes.len()), (1, 1));
        let releases: Vec<String> = lists.packages(Ecosystem::Suse, &BTreeMap::new())["SUSE::openssl-3"].iter().map(|p| serde_json::from_slice::<CompactAdvisory>(p.json()).unwrap().ecosystem_release.unwrap()).collect();
        assert_eq!(releases, ["15.5", "leap-15.6"]);
    }

    #[test]
    fn a_part_that_moved_to_another_source_is_found_by_its_own_name() {
        let part = |name: &str, fix: &str, built: &[&str]| {
            let built: serde_json::Map<String, Value> = built.iter().map(|name| ((*name).to_owned(), fix.into())).collect();
            serde_json::json!({ "package": { "ecosystem": "SUSE:Linux Enterprise Server 15 SP5-LTSS", "name": name }, "ecosystem_specific": { "binaries": [built] }, "ranges": [{ "events": [{ "introduced": "0" }, { "fixed": fix }] }] })
        };
        let mut lists = RpmLists::default();
        lists.take(serde_json::json!({ "id": "SUSE-1", "upstream": ["CVE-2026-0001"], "affected": [part("gcc14", "14.1-1", &["libgcc_s1", "cpp14"])] }).to_string().as_bytes());
        lists.take(serde_json::json!({ "id": "SUSE-2", "upstream": ["CVE-2026-0002"], "affected": [part("gcc16", "16.2-1", &["libgcc_s1"]), part("cross-arm-gcc16", "16.2-1", &["libgcc_s1"]), part("boost", "1-2", &[]), part("boost-base", "1-2", &[])] }).to_string().as_bytes());
        let packages = lists.packages(Ecosystem::Suse, &BTreeMap::new());
        assert_eq!(packages.keys().collect::<Vec<_>>(), ["SUSE::boost", "SUSE::boost-base", "SUSE::cross-arm-gcc16", "SUSE::gcc14", "SUSE::gcc16", "SUSE::libgcc_s1"]);
        let missing: Vec<Option<String>> = packages["SUSE::libgcc_s1"].iter().map(|p| missing_fix(&serde_json::from_slice(p.json()).unwrap(), "14.2-1")).collect();
        assert_eq!(missing, [None, Some(String::from("16.2-1"))]);
    }

    #[test]
    fn a_product_names_the_release_that_a_machine_reports() {
        for (ecosystem, release) in [
            ("Red Hat:enterprise_linux:10.2", Some("10")), ("Red Hat:rhel_e4s:9.2::baseos", Some("9")), ("Red Hat:satellite:6.16::el9", None),
            ("Rocky Linux:9", Some("rocky-9")), ("AlmaLinux:10", Some("alma-10")), ("SUSE:Linux Enterprise Server 15 SP5-LTSS", Some("15.5")),
            ("SUSE:Linux Enterprise Server for SAP applications 16.0", Some("16.0")), ("SUSE:Linux Enterprise Live Patching 15 SP5", None), ("openSUSE:Tumbleweed", None),
        ] {
            assert_eq!(stream(ecosystem).map(|(_, release, _)| release).as_deref(), release, "{ecosystem}");
        }
        assert_eq!([release_of("rhel", "8.10"), release_of("rocky", "9.4"), release_of("sles", "15.5"), release_of("opensuse-leap", "15.6")], ["8", "rocky-9", "15.5", "leap-15.6"]);
    }
}
