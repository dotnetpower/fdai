// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Builds the sharded advisory index with little memory.
//!
//! The advisories of all ecosystems together need several gigabytes, more than a Console container
//! has. So only one ecosystem is in memory at a time, already as the text that goes into the file,
//! and each file is written while it is made.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};

use super::{
    ecosystem_index_filename, ecosystem_release_index_filename, extract_canonical_cve,
    for_each_json_in_zip, parse_osv_advisory_json, pkg_index_key, severity_of_score, sha256_hex_bytes,
    rpm_lists, ubuntu_list, CompactAdvisory, CompactOsvIndexMeta, Sha256, MAX_SINGLE_ENTRY_BYTES,
};
use super::windows_list::WindowsList;
use crate::version::Ecosystem;

pub(super) type Packages = BTreeMap<String, Vec<PackedAdvisory>>;

/// An advisory as it stands in the index file. This needs a third of the memory of the parsed form.
#[derive(PartialEq, Eq)]
pub(super) struct PackedAdvisory {
    release: Option<Box<str>>,
    json: Box<[u8]>,
}

impl PackedAdvisory {
    pub(super) fn new(adv: &CompactAdvisory) -> Option<Self> {
        Some(Self {
            release: adv.ecosystem_release.as_deref().map(Into::into),
            json: serde_json::to_vec(adv).ok()?.into_boxed_slice(),
        })
    }

    #[cfg(test)]
    pub(super) fn json(&self) -> &[u8] {
        &self.json
    }
}

fn json_list(advs: &[&PackedAdvisory]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + advs.iter().map(|adv| adv.json.len() + 1).sum::<usize>());
    out.push(b'[');
    for (idx, adv) in advs.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        out.extend_from_slice(&adv.json);
    }
    out.push(b']');
    out
}

/// Compiles all `<dir>/<Ecosystem>/all.zip` and `<dir>/**/*.json` advisory files into one index file
/// per ecosystem and per operating system release, plus `osv-index-meta.json` with their digests.
pub fn build_sharded_osv_index(db_dir: &Path) -> Result<CompactOsvIndexMeta, String> {
    build_index_with_windows(db_dir, None)
}

/// The same with the updates of Windows, which come in a form of their own.
pub fn build_index_with_windows(db_dir: &Path, windows: Option<&WindowsList>) -> Result<CompactOsvIndexMeta, String> {
    let built_at_unix_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut zip_paths: Vec<PathBuf> = Vec::new();
    let mut json_paths: Vec<PathBuf> = Vec::new();
    collect_db_files(db_dir, 0, &mut zip_paths, &mut json_paths);
    // Azure Linux comes last, because it takes missing scores from the others.
    zip_paths.sort_by_key(|p| (archive_ecosystem(p) == Some(Ecosystem::AzureLinux), p.clone()));
    json_paths.sort();
    let (rpm_paths, zip_paths): (Vec<PathBuf>, Vec<PathBuf>) = zip_paths.into_iter().partition(|p| rpm_lists::archive(p).is_some());
    let mut scores = Scores {
        needed: !rpm_paths.is_empty() || zip_paths.last().and_then(|p| archive_ecosystem(p)) == Some(Ecosystem::AzureLinux),
        by_cve: BTreeMap::new(),
    };

    // Advisories outside the archive of their own ecosystem. There are few of them.
    let mut others: BTreeMap<Ecosystem, Packages> = BTreeMap::new();
    for path in &json_paths {
        for adv in read_loose_advisories(path) {
            add_once(others.entry(adv.ecosystem).or_default(), &adv);
        }
    }
    for adv in windows.map(WindowsList::advisories).unwrap_or_default() {
        add_once(others.entry(adv.ecosystem).or_default(), &adv);
    }
    let with_archive: BTreeSet<Ecosystem> = zip_paths.iter().filter_map(|p| archive_ecosystem(p)).collect();

    let mut writer = IndexWriter::new(db_dir, built_at_unix_s);
    for path in &zip_paths {
        let own = archive_ecosystem(path);
        let mut packages = own.and_then(|eco| others.remove(&eco)).unwrap_or_default();
        let is_ubuntu = own == Some(Ecosystem::Ubuntu);
        let wants = |name: &str| !is_ubuntu || ubuntu_list::wants_entry(name);
        let read = for_each_json_in_zip(path, wants, |_name, bytes| {
            let part = if is_ubuntu { ubuntu_list::useful(bytes) } else { ubuntu_list::Useful::All };
            let bytes = match &part {
                ubuntu_list::Useful::All => bytes,
                ubuntu_list::Useful::Part(part) => part,
                ubuntu_list::Useful::Nothing => return,
            };
            for mut adv in parse_osv_advisory_json(bytes) {
                scores.exchange(&mut adv);
                if own == Some(adv.ecosystem) {
                    let list = packages.entry(pkg_index_key(adv.ecosystem, &adv.package_norm)).or_default();
                    list.extend(PackedAdvisory::new(&adv));
                } else if !with_archive.contains(&adv.ecosystem) {
                    add_once(others.entry(adv.ecosystem).or_default(), &adv);
                }
                // The archive of the other ecosystem has this advisory too.
            }
        });
        if let Err(reason) = read {
            // A scan then says that this list is missing.
            eprintln!("warning: {} left out: {reason}", path.display());
            continue;
        }
        if let Some(eco) = own {
            writer.write_ecosystem(eco, &packages)?;
        }
    }
    // These take their scores from all others. A distribution with only a part of its archives is one that a scan
    // calls missing, because the index then has no file for its releases.
    let mut rpm = rpm_lists::RpmLists::default();
    for path in &rpm_paths {
        if let Err(reason) = rpm.read(path) {
            eprintln!("warning: {} left out: {reason}", path.display());
        }
    }
    for eco in [Ecosystem::RedHat, Ecosystem::Suse] {
        writer.write_ecosystem(eco, &rpm.packages(eco, &scores.by_cve))?;
    }
    for (eco, packages) in &others {
        writer.write_ecosystem(*eco, packages)?;
    }
    writer.meta.windows_as_of = windows.map(|list| list.as_of().to_owned());
    writer.finish()
}

/// Half of the Azure Linux advisories have no score, but another distribution scores the same CVE.
struct Scores {
    needed: bool,
    by_cve: BTreeMap<String, f64>,
}

impl Scores {
    fn exchange(&mut self, adv: &mut CompactAdvisory) {
        if !self.needed {
            return;
        }
        let Some(cve) = extract_canonical_cve(&adv.id, &adv.aliases) else {
            return;
        };
        if let Some(score) = adv.cvss_score {
            self.by_cve.entry(cve).or_insert(score);
        } else if adv.ecosystem == Ecosystem::AzureLinux {
            if let Some(score) = self.by_cve.get(&cve) {
                adv.cvss_score = Some(*score);
                adv.severity = severity_of_score(*score).unwrap_or("medium").to_owned();
            }
        }
    }
}

/// The ecosystem whose complete archive this is: `<dir>/<Ecosystem>/all.zip`.
fn archive_ecosystem(path: &Path) -> Option<Ecosystem> {
    if path.file_name()? != "all.zip" {
        return None;
    }
    let folder = path.parent()?.file_name()?.to_str()?;
    Ecosystem::from_osv_name(folder).filter(|eco| eco.osv_name() == folder)
}

fn add_once(packages: &mut Packages, adv: &CompactAdvisory) {
    let list = packages.entry(pkg_index_key(adv.ecosystem, &adv.package_norm)).or_default();
    if let Some(packed) = PackedAdvisory::new(adv).filter(|packed| !list.contains(packed)) {
        list.push(packed);
    }
}

fn read_loose_advisories(path: &Path) -> Vec<CompactAdvisory> {
    if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        n.starts_with("osv-index") || n == "current.json" || n == "metadata.json"
    }) {
        return Vec::new();
    }
    match fs::symlink_metadata(path) {
        Ok(meta)
            if !meta.file_type().is_symlink()
                && meta.is_file()
                && meta.len() <= MAX_SINGLE_ENTRY_BYTES as u64 => {}
        _ => return Vec::new(),
    }
    fs::read(path).map_or_else(|_| Vec::new(), |bytes| parse_osv_advisory_json(&bytes))
}

pub(super) fn collect_db_files(dir: &Path, depth: usize, zips: &mut Vec<PathBuf>, jsons: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_db_files(&p, depth + 1, zips, jsons);
        } else if meta.is_file() {
            match p.extension().and_then(|e| e.to_str()) {
                Some("zip") => zips.push(p),
                Some("json") => jsons.push(p),
                _ => {}
            }
        }
    }
}

pub(super) struct IndexWriter<'a> {
    db_dir: &'a Path,
    pid: u32,
    meta: CompactOsvIndexMeta,
}

impl<'a> IndexWriter<'a> {
    pub(super) fn new(db_dir: &'a Path, built_at_unix_s: u64) -> Self {
        Self {
            db_dir,
            pid: std::process::id(),
            meta: CompactOsvIndexMeta {
                schema_version: 2,
                built_at_unix_s,
                sharded: true,
                ..CompactOsvIndexMeta::default()
            },
        }
    }

    /// Writes the file of one ecosystem and, for an operating system, one file per release.
    pub(super) fn write_ecosystem(&mut self, eco: Ecosystem, packages: &Packages) -> Result<(), String> {
        if packages.is_empty() {
            return Ok(());
        }
        let count: usize = packages.values().map(Vec::len).sum();
        let all = packages.iter().map(|(key, advs)| (key.as_str(), advs.iter().collect()));
        self.write_shard(&ecosystem_index_filename(eco), eco, count, all)?;
        self.meta.ecosystems.push(eco.osv_name().to_string());
        self.meta.total_advisories += count;
        self.meta.total_packages += packages.len();

        if matches!(eco, Ecosystem::Debian | Ecosystem::Alpine | Ecosystem::Ubuntu | Ecosystem::RedHat | Ecosystem::Suse | Ecosystem::AzureLinux) {
            let mut releases: BTreeMap<&str, BTreeMap<&str, Vec<&PackedAdvisory>>> = BTreeMap::new();
            for (key, advs) in packages {
                for adv in advs {
                    if let Some(rel) = adv.release.as_deref() {
                        if !rel.is_empty() && rel.len() <= 16 {
                            releases.entry(rel).or_default().entry(key).or_default().push(adv);
                        }
                    }
                }
            }
            for (rel, of_release) in releases {
                let count: usize = of_release.values().map(Vec::len).sum();
                let fname = ecosystem_release_index_filename(eco, rel);
                let _ = self.write_shard(&fname, eco, count, of_release.into_iter());
            }
        }
        Ok(())
    }

    /// Writes one index file and its table of byte positions (`<fname>.off`, one line per package:
    /// `<pkg_key>\t<byte_start>\t<byte_len>\t<slice_sha256_16>`), and records both digests.
    fn write_shard<'b>(
        &mut self,
        fname: &str,
        eco: Ecosystem,
        count: usize,
        packages: impl Iterator<Item = (&'b str, Vec<&'b PackedAdvisory>)>,
    ) -> Result<(), String> {
        let tmp_p = self.db_dir.join(format!("{fname}.tmp.{}", self.pid));
        let fin_p = self.db_dir.join(fname);
        if is_symlink(&tmp_p) || is_symlink(&fin_p) {
            return Err(format!("refused symlink shard target: {fname}"));
        }
        let to_json = |e: serde_json::Error| format!("failed serializing {fname}: {e}");
        let eco_json = serde_json::to_string(&[eco.osv_name()]).map_err(to_json)?;

        let written = (|| -> Result<(String, String), String> {
            let file = fs::File::create(&tmp_p).map_err(|e| format!("failed writing {fname}: {e}"))?;
            let mut out = DigestFile { file: BufWriter::new(file), digest: Sha256::new(), len: 0 };
            let to_file = |e: std::io::Error| format!("failed writing {fname}: {e}");
            out.put(
                format!(
                    "{{\"schema_version\":{},\"built_at_unix_s\":{},\"ecosystems\":{eco_json},\"total_advisories\":{count},\"by_package\":{{",
                    self.meta.schema_version, self.meta.built_at_unix_s
                )
                .as_bytes(),
            )
            .map_err(to_file)?;
            let mut offsets = String::new();
            for (idx, (key, advs)) in packages.enumerate() {
                if idx > 0 {
                    out.put(b",").map_err(to_file)?;
                }
                out.put(&serde_json::to_vec(key).map_err(to_json)?).map_err(to_file)?;
                out.put(b":").map_err(to_file)?;
                let slice = json_list(&advs);
                let start = out.len;
                out.put(&slice).map_err(to_file)?;
                let sha16 = &sha256_hex_bytes(&slice)[..16];
                offsets.push_str(&format!("{key}\t{start}\t{}\t{sha16}\n", slice.len()));
            }
            out.put(b"}}").map_err(to_file)?;
            out.file.flush().map_err(to_file)?;
            Ok((out.digest.finish(), offsets))
        })();
        let (digest, offsets) = match written {
            Ok(done) => done,
            Err(reason) => {
                // A full disk must not keep the unfinished file.
                let _ = fs::remove_file(&tmp_p);
                return Err(reason);
            }
        };
        fs::rename(&tmp_p, &fin_p).map_err(|e| format!("failed committing {fname}: {e}"))?;
        self.meta.shard_sha256.insert(fname.to_owned(), digest);

        let off_fname = format!("{fname}.off");
        let off_tmp = self.db_dir.join(format!("{off_fname}.tmp.{}", self.pid));
        let off_fin = self.db_dir.join(&off_fname);
        if !is_symlink(&off_tmp)
            && !is_symlink(&off_fin)
            && fs::write(&off_tmp, offsets.as_bytes()).is_ok()
            && fs::rename(&off_tmp, &off_fin).is_ok()
        {
            self.meta.shard_sha256.insert(off_fname, sha256_hex_bytes(offsets.as_bytes()));
        }
        Ok(())
    }

    /// Writes `osv-index-meta.json`. Until then a reader refuses the new files, because their digests differ.
    pub(super) fn finish(mut self) -> Result<CompactOsvIndexMeta, String> {
        self.meta.ecosystems.sort();
        let meta_tmp = self.db_dir.join(format!("osv-index-meta.json.tmp.{}", self.pid));
        let meta_fin = self.db_dir.join("osv-index-meta.json");
        for path in [&meta_tmp, &meta_fin] {
            if is_symlink(path) {
                return Err(format!("refused symlink meta target: {}", path.display()));
            }
        }
        let bytes = serde_json::to_vec_pretty(&self.meta)
            .map_err(|e| format!("failed serializing osv-index-meta.json: {e}"))?;
        fs::write(&meta_tmp, &bytes).map_err(|e| format!("failed writing osv-index-meta.json: {e}"))?;
        fs::rename(&meta_tmp, &meta_fin)
            .map_err(|e| format!("failed committing osv-index-meta.json: {e}"))?;
        // An older version wrote one large file. This call never follows a link and never removes a folder.
        let _ = fs::remove_file(self.db_dir.join("osv-index.json"));
        Ok(self.meta)
    }
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// A file that knows its length and digest while it is written.
struct DigestFile {
    file: BufWriter<fs::File>,
    digest: Sha256,
    len: u64,
}

impl DigestFile {
    fn put(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.digest.update(bytes);
        self.len += bytes.len() as u64;
        self.file.write_all(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advisory(id: &str, affected: &[(&str, &str)]) -> String {
        let affected: Vec<_> = affected
            .iter()
            .map(|(eco, name)| {
                serde_json::json!({
                    "package": {"ecosystem": eco, "name": name},
                    "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "2.0.0"}]}]
                })
            })
            .collect();
        serde_json::json!({"id": id, "summary": id, "affected": affected}).to_string()
    }

    /// A zip archive with stored (not compressed) entries.
    fn zip(entries: &[(&str, String)]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, body) in entries {
            let offset = out.len() as u32;
            let (size, name_len) = (body.len() as u32, name.len() as u16);
            out.extend(0x0403_4b50_u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(size.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend(name_len.to_le_bytes());
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(body.as_bytes());
            central.extend(0x0201_4b50_u32.to_le_bytes());
            central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend(size.to_le_bytes());
            central.extend(size.to_le_bytes());
            central.extend(name_len.to_le_bytes());
            central.extend([0; 12]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&central);
        out.extend(0x0605_4b50_u32.to_le_bytes());
        out.extend([0; 4]);
        out.extend((entries.len() as u16).to_le_bytes());
        out.extend((entries.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn each_advisory_is_indexed_once_whichever_archive_has_it() {
        let dir = std::env::temp_dir().join(format!("fdai_osv_build_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let shared = advisory("GHSA-shared", &[("npm", "both"), ("PyPI", "both"), ("RubyGems", "both")]);
        let debian = advisory("DEBIAN-CVE-2026-1", &[("Debian:12", "openssl"), ("Debian:13", "openssl")]);
        for (eco, entries) in [
            ("npm", vec![("a.json", shared.clone())]),
            ("PyPI", vec![("a.json", shared)]),
            ("Debian", vec![("d.json", debian)]),
        ] {
            assert!(fs::create_dir_all(dir.join(eco)).is_ok());
            assert!(fs::write(dir.join(eco).join("all.zip"), zip(&entries)).is_ok());
        }
        assert!(fs::write(dir.join("own.json"), advisory("OWN-1", &[("npm", "left")])).is_ok());

        let meta = build_sharded_osv_index(&dir).unwrap_or_default();
        assert_eq!(meta.ecosystems, ["Debian", "PyPI", "RubyGems", "npm"]);
        assert_eq!((meta.total_advisories, meta.total_packages), (6, 5));
        for name in ["osv-index-debian-12.json", "osv-index-debian-13.json", "osv-index-npm.json"] {
            let bytes = fs::read(dir.join(name)).unwrap_or_default();
            assert_eq!(meta.shard_sha256.get(name), Some(&sha256_hex_bytes(&bytes)), "{name}");
            assert!(serde_json::from_slice::<super::super::CompactOsvIndex>(&bytes).is_ok(), "{name}");
        }
        let left_over = fs::read_dir(&dir).into_iter().flatten().flatten();
        assert!(!left_over.into_iter().any(|e| e.file_name().to_string_lossy().contains(".tmp.")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn azure_linux_and_ubuntu_lists_are_ready_to_match() {
        let dir = std::env::temp_dir().join(format!("fdai_osv_distros_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let affected = |eco: &str, name: &str| {
            serde_json::json!({
                "package": {"ecosystem": eco, "name": name},
                "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"last_affected": "3.3.0-1"}]}]
            })
        };
        let azure = serde_json::json!({
            "id": "AZL-1", "upstream": ["CVE-2026-1000"], "affected": [affected("Azure Linux:3", "openssl")]
        });
        let debian = serde_json::json!({
            "id": "DEBIAN-CVE-2026-1000", "affected": [affected("Debian:12", "openssl")],
            "severity": [{"type": "CVSS_V3", "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}]
        });
        let ubuntu = serde_json::json!({
            "id": "UBUNTU-CVE-2026-1000", "severity": [{"type": "Ubuntu", "score": "negligible"}],
            "affected": [
                affected("Ubuntu:24.04:LTS", "openssl"), affected("Ubuntu:24.04:LTS", "linux-aws"),
                affected("Ubuntu:Pro:FIPS:22.04:LTS", "openssl")
            ]
        });
        for (eco, name, body) in [
            ("Azure Linux", "AZL-1.json", &azure),
            ("Debian", "DEBIAN-CVE-2026-1000.json", &debian),
            ("Ubuntu", "UBUNTU-CVE-2026-1000.json", &ubuntu),
        ] {
            assert!(fs::create_dir_all(dir.join(eco)).is_ok());
            let archive = zip(&[(name, body.to_string()), ("USN-1.json", ubuntu.to_string())]);
            assert!(fs::write(dir.join(eco).join("all.zip"), archive).is_ok());
        }
        let archive = dir.join("Ubuntu").join("all.zip");
        let before = fs::metadata(&archive).map_or(0, |m| m.len());
        assert!(super::super::shrink_ubuntu_archive(&archive).is_ok());
        assert!(fs::metadata(&archive).map_or(before, |m| m.len()) < before, "without the notice");
        assert!(build_sharded_osv_index(&dir).is_ok());
        let index = |name: &str| {
            let bytes = fs::read(dir.join(name)).unwrap_or_default();
            serde_json::from_slice::<super::super::CompactOsvIndex>(&bytes).unwrap_or_default().by_package
        };
        let azure = index("osv-index-azurelinux-3.json");
        let advisory = &azure["Azure Linux::openssl"][0];
        assert_eq!(advisory.severity, "critical", "the score of Debian");
        assert_eq!(advisory.aliases, ["CVE-2026-1000"]);
        assert!(super::super::match_advisory_version(advisory, "3.3.0-1.azl3").is_some());
        assert!(super::super::match_advisory_version(advisory, "3.3.0-2.azl3").is_none());

        let ubuntu = index("osv-index-ubuntu-24.04.json");
        assert_eq!(ubuntu.keys().collect::<Vec<_>>(), ["Ubuntu::openssl"], "no kernel");
        assert_eq!(ubuntu["Ubuntu::openssl"].len(), 1, "no notice, no special build");
        assert_eq!(ubuntu["Ubuntu::openssl"][0].severity, "low");
        assert!(!dir.join("osv-index-ubuntu-22.04.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
