// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CISA KEV (Known Exploited Vulnerabilities) & EPSS Offline Intelligence Engine (`kev.rs`).
//!
//! 100% Pure-Rust, zero extra dependencies, fail-closed bounded file loading.
//! Loads offline CISA KEV (`kev-catalog.json`) and EPSS (`epss-scores.json`) snapshots from
//! the local cache directory, and provides composite exploitability risk scoring (0.0..=100.0)
//! combining CVSS + Code/Entrypoint Reachability + CISA KEV + EPSS.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_INTEL_FILE_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB safety cap
const MAX_INTEL_ENTRIES: usize = 250_000; // Anti-OOM entry cap

#[cfg(unix)]
const fn intel_o_nofollow_nonblock() -> i32 {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
    ))]
    {
        0o100_000 | 0o4_000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
    ))]
    {
        0o400_000 | 0o4_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0100 | 0x0004
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

/// Opens a regular non-symlink intelligence file with `O_NOFOLLOW | O_NONBLOCK`, verifies `fstat`
/// regular file and byte cap, and reads at most `MAX_INTEL_FILE_BYTES` bytes.
fn read_intel_file_bounded(path: &Path) -> Option<String> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(intel_o_nofollow_nonblock());
    }
    let file = opts.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_INTEL_FILE_BYTES {
        return None;
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0).min(1024 * 1024));
    file.take(MAX_INTEL_FILE_BYTES + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_INTEL_FILE_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}

#[inline]
fn finite_score_or(val: Option<f64>, fallback: f64, lo: f64, hi: f64) -> f64 {
    match val {
        Some(v) if v.is_finite() => v.clamp(lo, hi),
        _ => fallback,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KevEntry {
    pub cve_id: String,
    pub vendor_project: String,
    pub product: String,
    pub date_added: String,
    pub known_ransomware_campaign_use: String,
}

#[derive(Clone, Debug, Default)]
pub struct ThreatIntelCatalog {
    pub kev_by_cve: BTreeMap<String, KevEntry>,
    pub epss_by_cve: BTreeMap<String, f64>,
    pub kev_source_loaded: bool,
    pub epss_source_loaded: bool,
}

impl ThreatIntelCatalog {
    /// Loads optional `kev-catalog.json` (CISA KEV official JSON schema) and `epss-scores.json`
    /// from `db_dir`, augmented with a small high-impact builtin KEV baseline so air-gapped scans
    /// immediately escalate iconic actively exploited CVEs (Log4Shell, OpenSSL, XZ, Curl, Spring4Shell).
    #[must_use]
    pub fn load_from_dir(db_dir: &Path) -> Self {
        let mut cat = Self::with_builtin_baseline();

        let kev_path = db_dir.join("kev-catalog.json");
        if let Some(raw) = read_intel_file_bounded(&kev_path) {
            if cat.ingest_cisa_kev_json(&raw) > 0 {
                cat.kev_source_loaded = true;
            }
        }

        let epss_path = db_dir.join("epss-scores.json");
        if let Some(raw) = read_intel_file_bounded(&epss_path) {
            if cat.ingest_epss_json(&raw) > 0 {
                cat.epss_source_loaded = true;
            }
        }

        cat
    }

    #[must_use]
    pub fn with_builtin_baseline() -> Self {
        let mut cat = Self::default();
        let baseline = [
            ("CVE-2021-44228", "Apache", "Log4j2", "2021-12-10", "Known"),
            ("CVE-2022-22965", "VMware", "Spring Framework", "2022-04-04", "Known"),
            ("CVE-2023-38545", "cURL", "libcurl", "2023-10-18", "Unknown"),
            ("CVE-2023-44487", "IETF", "HTTP/2 Rapid Reset", "2023-10-10", "Unknown"),
            ("CVE-2024-3094", "Tukaani", "XZ Utils", "2024-04-01", "Unknown"),
            ("CVE-2024-6387", "OpenBSD", "OpenSSH regreSSHion", "2024-07-02", "Unknown"),
            ("CVE-2021-3156", "Sudo", "Sudo Baron Samedit", "2021-11-03", "Known"),
            ("CVE-2023-4863", "Google", "libwebp", "2023-09-12", "Unknown"),
            ("CVE-2024-21626", "OpenContainers", "runc", "2024-02-01", "Unknown"),
            ("CVE-2023-22515", "Atlassian", "Confluence", "2023-10-05", "Known"),
        ];
        for (cve, vendor, product, added, ransomware) in baseline {
            cat.kev_by_cve.insert(
                cve.to_owned(),
                KevEntry {
                    cve_id: cve.to_owned(),
                    vendor_project: vendor.to_owned(),
                    product: product.to_owned(),
                    date_added: added.to_owned(),
                    known_ransomware_campaign_use: ransomware.to_owned(),
                },
            );
        }
        cat
    }

    /// Parses official CISA KEV JSON (`{"vulnerabilities": [{"cveID": "...", ...}]}`).
    pub fn ingest_cisa_kev_json(&mut self, json_text: &str) -> usize {
        let Ok(val) = serde_json::from_str::<Value>(json_text) else {
            return 0;
        };
        let Some(arr) = val.get("vulnerabilities").and_then(Value::as_array) else {
            return 0;
        };
        let mut count = 0_usize;
        for item in arr.iter().take(MAX_INTEL_ENTRIES) {
            let Some(cve) = item
                .get("cveID")
                .or_else(|| item.get("cve_id"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| s.starts_with("CVE-"))
            else {
                continue;
            };
            let entry = KevEntry {
                cve_id: cve.clone(),
                vendor_project: item
                    .get("vendorProject")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                product: item
                    .get("product")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                date_added: item
                    .get("dateAdded")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                known_ransomware_campaign_use: item
                    .get("knownRansomwareCampaignUse")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown")
                    .to_owned(),
            };
            self.kev_by_cve.insert(cve, entry);
            count += 1;
        }
        count
    }

    /// Parses offline EPSS JSON (`{"data": [{"cve": "CVE-...", "epss": "0.94"}]}` or `{"CVE-...": 0.94}`).
    pub fn ingest_epss_json(&mut self, json_text: &str) -> usize {
        let Ok(val) = serde_json::from_str::<Value>(json_text) else {
            return 0;
        };
        let mut count = 0_usize;
        if let Some(arr) = val.get("data").and_then(Value::as_array) {
            for item in arr.iter().take(MAX_INTEL_ENTRIES) {
                let Some(cve) = item
                    .get("cve")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_uppercase())
                else {
                    continue;
                };
                let score = item
                    .get("epss")
                    .and_then(|v| {
                        v.as_f64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                    });
                if let Some(s) = score {
                    if s.is_finite() && (0.0..=1.0).contains(&s) {
                        self.epss_by_cve.insert(cve, s);
                        count += 1;
                    }
                }
            }
        } else if let Some(obj) = val.as_object() {
            for (k, v) in obj.iter().take(MAX_INTEL_ENTRIES) {
                let cve = k.trim().to_ascii_uppercase();
                if !cve.starts_with("CVE-") {
                    continue;
                }
                if let Some(s) = v
                    .as_f64()
                    .or_else(|| v.as_str().and_then(|x| x.parse::<f64>().ok()))
                {
                    if s.is_finite() && (0.0..=1.0).contains(&s) {
                        self.epss_by_cve.insert(cve, s);
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// Matches an advisory ID or any of its aliases against CISA KEV.
    #[must_use]
    pub fn lookup_kev(&self, advisory_id: &str, aliases: &[String]) -> Option<&KevEntry> {
        let primary = advisory_id.trim().to_ascii_uppercase();
        if let Some(hit) = self.kev_by_cve.get(&primary) {
            return Some(hit);
        }
        for a in aliases {
            let norm = a.trim().to_ascii_uppercase();
            if let Some(hit) = self.kev_by_cve.get(&norm) {
                return Some(hit);
            }
        }
        None
    }

    /// Looks up EPSS probability (`0.0..=1.0`) by advisory ID or aliases.
    #[must_use]
    pub fn lookup_epss(&self, advisory_id: &str, aliases: &[String]) -> Option<f64> {
        let primary = advisory_id.trim().to_ascii_uppercase();
        if let Some(&s) = self.epss_by_cve.get(&primary) {
            return Some(s);
        }
        for a in aliases {
            let norm = a.trim().to_ascii_uppercase();
            if let Some(&s) = self.epss_by_cve.get(&norm) {
                return Some(s);
            }
        }
        None
    }
}

/// Computes a deterministic 0.0..=100.0 composite exploitability priority score combining:
/// - CVSS base score (0..=10 -> 0..=45 pts)
/// - CISA KEV active exploitation (+30 pts)
/// - EPSS probability (0..=1 -> 0..=15 pts)
/// - Code / Entrypoint reachability (+10 pts if reachable, -12 pts if provably unused)
#[must_use]
pub fn compute_composite_exploitability_score(
    cvss: Option<f64>,
    is_kev: bool,
    epss: Option<f64>,
    reachability: &str,
) -> f64 {
    let cvss_clean = finite_score_or(cvss, 5.0, 0.0, 10.0);
    let epss_clean = finite_score_or(epss, 0.0, 0.0, 1.0);
    let cvss_pts = (cvss_clean / 10.0) * 45.0;
    let kev_pts = if is_kev { 30.0 } else { 0.0 };
    let epss_pts = epss_clean * 15.0;
    let reach_pts = match reachability {
        "imported_and_called" | "entrypoint_reachable" => 10.0,
        "imported" | "runtime_loaded" => 6.0,
        "unused" | "dormant" => -12.0,
        _ => 0.0,
    };
    let raw = (cvss_pts + kev_pts + epss_pts + reach_pts).clamp(0.0, 100.0);
    if raw.is_finite() {
        (raw * 10.0).round() / 10.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kev_epss_ingestion_and_composite_score_work() {
        let mut cat = ThreatIntelCatalog::with_builtin_baseline();
        assert!(cat.lookup_kev("CVE-2021-44228", &[]).is_some());
        let added = cat.ingest_cisa_kev_json(
            r#"{"vulnerabilities":[{"cveID":"CVE-2026-99999","vendorProject":"Acme","product":"Widget","dateAdded":"2026-05-01","knownRansomwareCampaignUse":"Known"}]}"#,
        );
        assert_eq!(added, 1);
        assert!(cat.lookup_kev("GHSA-xxxx", &[String::from("CVE-2026-99999")]).is_some());

        let epss_added = cat.ingest_epss_json(r#"{"data":[{"cve":"CVE-2026-99999","epss":"0.92"}]}"#);
        assert_eq!(epss_added, 1);
        let epss = cat.lookup_epss("CVE-2026-99999", &[]);
        assert_eq!(epss, Some(0.92));

        let score_kev = compute_composite_exploitability_score(Some(9.8), true, epss, "imported_and_called");
        let score_unused = compute_composite_exploitability_score(Some(5.0), false, Some(0.02), "unused");
        assert!(score_kev >= 95.0, "KEV+high EPSS+reachable must be near 100: {score_kev}");
        assert!(score_unused < 20.0, "non-KEV unused medium must be deprioritized: {score_unused}");
    }

    #[test]
    fn nan_and_inf_inputs_never_poison_composite_score() {
        let s1 = compute_composite_exploitability_score(Some(f64::NAN), true, Some(f64::NAN), "imported_and_called");
        assert!(s1.is_finite() && (0.0..=100.0).contains(&s1));
        assert!(s1 >= 50.0);
        let s2 = compute_composite_exploitability_score(Some(f64::INFINITY), false, Some(f64::NEG_INFINITY), "unused");
        assert!(s2.is_finite() && (0.0..=100.0).contains(&s2));
    }
}
