// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ecosystem-aware deterministic version parsing and range comparison
//! (SemVer for crates.io / npm / Go / NuGet, PEP 440 for PyPI, Maven comparator).

use std::cmp::Ordering;

pub const MAX_VERSION_STR_BYTES: usize = 256;
pub const MAX_VERSION_SEGMENTS: usize = 32;
pub const MAX_PACKAGE_NAME_BYTES: usize = 256;

/// Supported OSV.dev canonical ecosystem identifiers (App + Container OS).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum Ecosystem {
    CratesIo,
    Npm,
    PyPi,
    Go,
    Maven,
    NuGet,
    Packagist,
    RubyGems,
    Pub,
    Hex,
    SwiftURL,
    Alpine,
    Debian,
    Ubuntu,
    /// Red Hat Enterprise Linux, CentOS, Rocky Linux, and AlmaLinux.
    RedHat,
    Suse,
    AzureLinux,
    /// Windows, .NET Framework, and SQL Server, whose version is the build of the last update.
    Windows,
}

impl Ecosystem {
    /// Canonical OSV.dev ecosystem string.
    #[must_use]
    pub const fn osv_name(self) -> &'static str {
        match self {
            Self::CratesIo => "crates.io",
            Self::Npm => "npm",
            Self::PyPi => "PyPI",
            Self::Go => "Go",
            Self::Maven => "Maven",
            Self::NuGet => "NuGet",
            Self::Packagist => "Packagist",
            Self::RubyGems => "RubyGems",
            Self::Pub => "Pub",
            Self::Hex => "Hex",
            Self::SwiftURL => "SwiftURL",
            Self::Alpine => "Alpine",
            Self::Debian => "Debian",
            Self::Ubuntu => "Ubuntu",
            Self::RedHat => "Red Hat",
            Self::Suse => "SUSE",
            Self::AzureLinux => "Azure Linux",
            Self::Windows => "Windows",
        }
    }

    /// Package URL (purl) type string.
    #[must_use]
    pub const fn purl_type(self) -> &'static str {
        match self {
            Self::CratesIo => "cargo",
            Self::Npm => "npm",
            Self::PyPi => "pypi",
            Self::Go => "golang",
            Self::Maven => "maven",
            Self::NuGet => "nuget",
            Self::Packagist => "composer",
            Self::RubyGems => "gem",
            Self::Pub => "pub",
            Self::Hex => "hex",
            Self::SwiftURL => "swift",
            Self::Alpine => "apk",
            Self::Debian | Self::Ubuntu => "deb",
            Self::RedHat | Self::Suse | Self::AzureLinux => "rpm",
            Self::Windows => "generic",
        }
    }

    /// Human/console language/ecosystem label.
    #[must_use]
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::CratesIo => "cargo",
            Self::Npm => "npm",
            Self::PyPi => "pip",
            Self::Go => "gomod",
            Self::Maven => "maven",
            Self::NuGet => "nuget",
            Self::Packagist => "composer",
            Self::RubyGems => "rubygems",
            Self::Pub => "pub",
            Self::Hex => "hex",
            Self::SwiftURL => "swift",
            Self::Alpine => "alpine",
            Self::Debian => "debian",
            Self::Ubuntu => "ubuntu",
            Self::RedHat => "rpm",
            Self::Suse => "suse",
            Self::AzureLinux => "azurelinux",
            Self::Windows => "windows",
        }
    }

    #[must_use]
    pub fn from_osv_name(raw: &str) -> Option<Self> {
        let low = raw.trim().to_ascii_lowercase();
        let base = low.split(':').next().unwrap_or(low.as_str()).trim();
        match base {
            "crates.io" | "cargo" | "rust" => Some(Self::CratesIo),
            "npm" | "node" | "nodejs" => Some(Self::Npm),
            "pypi" | "pip" | "python" => Some(Self::PyPi),
            "go" | "golang" | "gomod" => Some(Self::Go),
            "maven" | "java" => Some(Self::Maven),
            "nuget" | "dotnet" | "csharp" => Some(Self::NuGet),
            "packagist" | "composer" | "php" => Some(Self::Packagist),
            "rubygems" | "gem" | "ruby" => Some(Self::RubyGems),
            "pub" | "dart" | "flutter" => Some(Self::Pub),
            "hex" | "elixir" | "erlang" => Some(Self::Hex),
            "swifturl" | "swift" => Some(Self::SwiftURL),
            "alpine" | "apk" => Some(Self::Alpine),
            "debian" | "deb" | "dpkg" => Some(Self::Debian),
            "ubuntu" => Some(Self::Ubuntu),
            "red hat" | "redhat" | "rhel" | "rpm" | "rocky linux" | "almalinux" => Some(Self::RedHat),
            "suse" | "opensuse" => Some(Self::Suse),
            "azure linux" | "azurelinux" | "mariner" => Some(Self::AzureLinux),
            "windows" => Some(Self::Windows),
            _ => None,
        }
    }
}

/// Normalizes package names according to ecosystem rules (e.g. PEP 503 for PyPI,
/// hyphen/underscore equivalence for crates.io, case-insensitivity for NuGet/PyPI/OS),
/// enforcing strict byte-length cap and stripping ASCII/Unicode control characters.
#[must_use]
pub fn normalize_package_name(ecosystem: Ecosystem, raw: &str) -> String {
    let sanitized: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_PACKAGE_NAME_BYTES)
        .collect();
    let trimmed = sanitized.as_str();
    match ecosystem {
        Ecosystem::PyPi => {
            // PEP 503: lowercase and collapse runs of '-', '_', '.' into '-'.
            let mut out = String::with_capacity(trimmed.len());
            let mut prev_sep = false;
            for ch in trimmed.chars() {
                if matches!(ch, '-' | '_' | '.') {
                    if !prev_sep && !out.is_empty() {
                        out.push('-');
                    }
                    prev_sep = true;
                } else {
                    out.push(ch.to_ascii_lowercase());
                    prev_sep = false;
                }
            }
            out.trim_end_matches('-').to_string()
        }
        Ecosystem::CratesIo => trimmed.to_ascii_lowercase().replace('_', "-"),
        Ecosystem::NuGet
        | Ecosystem::Packagist
        | Ecosystem::RubyGems
        | Ecosystem::Pub
        | Ecosystem::Hex
        | Ecosystem::SwiftURL
        | Ecosystem::Alpine
        | Ecosystem::Debian
        | Ecosystem::Ubuntu
        | Ecosystem::RedHat
        | Ecosystem::Suse
        | Ecosystem::AzureLinux
        | Ecosystem::Windows => trimmed.to_ascii_lowercase(),
        Ecosystem::Npm | Ecosystem::Go | Ecosystem::Maven => trimmed.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedVersion {
    epoch: u64,
    nums: Vec<u64>,
    prerelease: Option<Vec<PreToken>>,
    post: Option<u64>,
    dev: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreToken {
    Num(u64),
    Text(String),
}

impl Ord for PreToken {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Num(a), Self::Num(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Num(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Num(_)) => Ordering::Greater,
        }
    }
}

impl PartialOrd for PreToken {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_pre_tokens(raw: &str) -> Vec<PreToken> {
    let mut tokens: Vec<PreToken> = Vec::new();
    let mut cur_num = String::new();
    let mut cur_txt = String::new();
    let flush = |num: &mut String, txt: &mut String, out: &mut Vec<PreToken>| {
        if !num.is_empty() {
            if let Ok(n) = num.parse::<u64>() {
                out.push(PreToken::Num(n));
            }
            num.clear();
        }
        if !txt.is_empty() {
            let norm = match txt.as_str() {
                "a" | "alpha" => String::from("alpha"),
                "b" | "beta" => String::from("beta"),
                "c" | "rc" | "cr" | "pre" | "preview" => String::from("rc"),
                _ => txt.clone(),
            };
            out.push(PreToken::Text(norm));
            txt.clear();
        }
    };
    for ch in raw.chars() {
        if tokens.len() >= MAX_VERSION_SEGMENTS {
            break;
        }
        if ch.is_ascii_digit() {
            if !cur_txt.is_empty() {
                flush(&mut cur_num, &mut cur_txt, &mut tokens);
            }
            cur_num.push(ch);
        } else if ch.is_ascii_alphabetic() {
            if !cur_num.is_empty() {
                flush(&mut cur_num, &mut cur_txt, &mut tokens);
            }
            cur_txt.push(ch.to_ascii_lowercase());
        } else {
            flush(&mut cur_num, &mut cur_txt, &mut tokens);
        }
    }
    flush(&mut cur_num, &mut cur_txt, &mut tokens);
    tokens
}

fn parse_version(raw: &str) -> ParsedVersion {
    let bounded = if raw.len() > MAX_VERSION_STR_BYTES {
        let mut end = MAX_VERSION_STR_BYTES;
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        &raw[..end]
    } else {
        raw
    };
    let mut s = bounded.trim();
    // Strip leading 'v' or 'V' (Go / git tags).
    if let Some(rest) = s.strip_prefix('v').or_else(|| s.strip_prefix('V')) {
        if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            s = rest;
        }
    }
    // Strip build metadata (+...).
    if let Some((before_plus, _)) = s.split_once('+') {
        s = before_plus;
    }

    // Optional PEP 440 (`1!2.3.4`) or Debian/RPM (`1:3.0.11-1~deb12u2`) epoch.
    let mut epoch = 0_u64;
    if let Some((ep, rest)) = s.split_once('!').or_else(|| s.split_once(':')) {
        if !ep.is_empty() && ep.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(e) = ep.parse::<u64>() {
                epoch = e;
                s = rest;
            }
        }
    }

    // Split numeric release prefix vs suffix (prerelease / post / dev).
    let mut nums: Vec<u64> = Vec::new();
    let mut rest_idx = s.len();
    let bytes = s.as_bytes();
    let mut idx = 0_usize;
    while idx < bytes.len() && nums.len() < MAX_VERSION_SEGMENTS {
        let start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx > start {
            if let Ok(n) = s[start..idx].parse::<u64>() {
                nums.push(n);
            }
            if idx < bytes.len() && bytes[idx] == b'.' {
                // Only advance over '.' if followed by another digit.
                if idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_digit() {
                    idx += 1;
                    continue;
                }
            }
            rest_idx = idx;
            break;
        }
        rest_idx = start;
        break;
    }

    if nums.is_empty() {
        nums.push(0);
    }

    let suffix = s[rest_idx..].trim_start_matches(['.', '-', '_']);
    let mut prerelease: Option<Vec<PreToken>> = None;
    let mut post: Option<u64> = None;
    let mut dev: Option<u64> = None;

    if !suffix.is_empty() {
        let low = suffix.to_ascii_lowercase();
        if let Some(d_rest) = low.strip_prefix("dev") {
            let digits: String = d_rest
                .trim_start_matches(['.', '-', '_'])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            dev = Some(digits.parse::<u64>().unwrap_or(0));
        } else if let Some(p_rest) = low.strip_prefix("post") {
            let digits: String = p_rest
                .trim_start_matches(['.', '-', '_'])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            post = Some(digits.parse::<u64>().unwrap_or(0));
        } else {
            let toks = parse_pre_tokens(&low);
            if !toks.is_empty() {
                prerelease = Some(toks);
            }
        }
    }

    ParsedVersion {
        epoch,
        nums,
        prerelease,
        post,
        dev,
    }
}

/// Extracts the 14-digit UTC timestamp (`YYYYMMDDHHMMSS`) from a Go pseudo-version
/// such as `v0.0.0-20260101120000-abcdef123456` or `v1.2.3-0.20260101120000-abcdef123456`.
fn go_pseudo_version_timestamp(raw: &str) -> Option<u64> {
    let (_, pre) = raw.trim().split_once('-')?;
    for seg in pre.split(['.', '-']) {
        if seg.len() == 14 && seg.bytes().all(|b| b.is_ascii_digit()) {
            return seg.parse::<u64>().ok();
        }
    }
    None
}

/// Compares two Debian/Ubuntu version strings strictly per Debian Policy §5.6.12 (`dpkg --compare-versions`):
/// `[epoch:]upstream_version[-debian_revision]`, where `~` sorts before everything (including empty string)
/// and `+` (e.g. `+deb12u14`) is preserved as a significant version component, never stripped as SemVer metadata.
#[must_use]
pub fn compare_debian_versions(a: &str, b: &str) -> Ordering {
    fn split_dpkg(raw: &str) -> (u64, &str, &str) {
        let s = raw.trim();
        let (epoch, rest) = match s.split_once(':') {
            Some((ep, r)) if !ep.is_empty() && ep.bytes().all(|c| c.is_ascii_digit()) => {
                (ep.parse::<u64>().unwrap_or(0), r)
            }
            _ => (0, s),
        };
        match rest.rsplit_once('-') {
            Some((up, rev)) => (epoch, up, rev),
            None => (epoch, rest, ""),
        }
    }

    fn dpkg_char_order(c: Option<u8>) -> i32 {
        match c {
            Some(b'~') => -1,
            None => 0,
            Some(b) if b.is_ascii_alphabetic() => i32::from(b),
            Some(b) => i32::from(b) + 256,
        }
    }

    fn cmp_dpkg_part(a: &str, b: &str) -> Ordering {
        let ab = a.as_bytes();
        let bb = b.as_bytes();
        let mut ia = 0_usize;
        let mut ib = 0_usize;
        while ia < ab.len() || ib < bb.len() {
            // 1. Compare non-digit prefix character-by-character using dpkg order (`~` < end < letters < punctuation).
            while (ia < ab.len() && !ab[ia].is_ascii_digit())
                || (ib < bb.len() && !bb[ib].is_ascii_digit())
            {
                let ca = if ia < ab.len() && !ab[ia].is_ascii_digit() {
                    let c = ab[ia];
                    ia += 1;
                    Some(c)
                } else {
                    None
                };
                let cb = if ib < bb.len() && !bb[ib].is_ascii_digit() {
                    let c = bb[ib];
                    ib += 1;
                    Some(c)
                } else {
                    None
                };
                let ord = dpkg_char_order(ca).cmp(&dpkg_char_order(cb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            // 2. Compare numeric segments by numeric magnitude (stripping leading zeros).
            while ia < ab.len() && ab[ia] == b'0' {
                ia += 1;
            }
            while ib < bb.len() && bb[ib] == b'0' {
                ib += 1;
            }
            let sa = ia;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            let sb = ib;
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let da = &ab[sa..ia];
            let db = &bb[sb..ib];
            let ord = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    }

    let (ea, ua, ra) = split_dpkg(a);
    let (eb, ub, rb) = split_dpkg(b);
    ea.cmp(&eb)
        .then_with(|| cmp_dpkg_part(ua, ub))
        .then_with(|| cmp_dpkg_part(ra, rb))
}

/// Compares two Alpine APK version strings per apk-tools specification:
/// `<version>[_<suffix>[<num>]][-r<rev>]`, where `_alpha < _beta < _pre < _rc < "" < _cvs < _svn < _git < _hg < _p`
/// and `-r2 < -r10` numerically.
#[must_use]
pub fn compare_alpine_versions(a: &str, b: &str) -> Ordering {
    fn split_apk(raw: &str) -> (&str, i8, u64, u64) {
        let s = raw.trim();
        let (base_with_suf, rev) = match s.rsplit_once("-r") {
            Some((lhs, r)) if !r.is_empty() && r.bytes().all(|c| c.is_ascii_digit()) => {
                (lhs, r.parse::<u64>().unwrap_or(0))
            }
            _ => (s, 0),
        };
        let suffix_table: &[(&str, i8)] = &[
            ("_alpha", -4),
            ("_beta", -3),
            ("_pre", -2),
            ("_rc", -1),
            ("_cvs", 1),
            ("_svn", 2),
            ("_git", 3),
            ("_hg", 4),
            ("_p", 5),
        ];
        for &(tag, rank) in suffix_table {
            if let Some((bpart, tail)) = base_with_suf.rsplit_once(tag) {
                let snum = tail.parse::<u64>().unwrap_or(0);
                return (bpart, rank, snum, rev);
            }
        }
        (base_with_suf, 0, 0, rev)
    }
    let (ba, sa, sna, ra) = split_apk(a);
    let (bb, sb, snb, rb) = split_apk(b);
    compare_versions(ba, bb)
        .then_with(|| sa.cmp(&sb))
        .then_with(|| sna.cmp(&snb))
        .then_with(|| ra.cmp(&rb))
}

/// Compares two versions of RPM packages, `[epoch:]version[-release]`, in the way of `rpm` itself. Its order differs from
/// the one of Debian: `553.200.1.el8` is newer than `553.el8`, because a number comes after a word.
#[must_use]
pub fn compare_rpm_versions(a: &str, b: &str) -> Ordering {
    let parts = |raw: &str| {
        let raw = raw.trim();
        let (epoch, rest) = raw
            .split_once(':')
            .and_then(|(epoch, rest)| Some((epoch.parse::<u64>().ok()?, rest)))
            .unwrap_or((0, raw));
        let (version, release) = rest.rsplit_once('-').unwrap_or((rest, ""));
        (epoch, version.to_owned(), release.to_owned())
    };
    let ((epoch_a, version_a, release_a), (epoch_b, version_b, release_b)) = (parts(a), parts(b));
    epoch_a.cmp(&epoch_b).then_with(|| compare_rpm_part(&version_a, &version_b)).then_with(|| {
        // An advisory without a release means every build of the version.
        if release_a.is_empty() || release_b.is_empty() { Ordering::Equal } else { compare_rpm_part(&release_a, &release_b) }
    })
}

fn compare_rpm_part(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    let skip = |text: &mut &[u8]| {
        while text.first().is_some_and(|c| !c.is_ascii_alphanumeric() && !matches!(c, b'~' | b'^')) {
            *text = &text[1..];
        }
    };
    loop {
        skip(&mut a);
        skip(&mut b);
        // `~` comes before everything, even before the end.
        match (a.first() == Some(&b'~'), b.first() == Some(&b'~')) {
            (true, true) => {
                (a, b) = (&a[1..], &b[1..]);
                continue;
            }
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        // `^` comes after the end, but before any other text.
        match (a.first() == Some(&b'^'), b.first() == Some(&b'^')) {
            (true, true) => {
                (a, b) = (&a[1..], &b[1..]);
                continue;
            }
            (true, false) => return if b.is_empty() { Ordering::Greater } else { Ordering::Less },
            (false, true) => return if a.is_empty() { Ordering::Less } else { Ordering::Greater },
            _ => {}
        }
        let (Some(first_a), Some(first_b)) = (a.first(), b.first()) else {
            return a.len().min(1).cmp(&b.len().min(1));
        };
        let number = first_a.is_ascii_digit();
        if number != first_b.is_ascii_digit() {
            return if number { Ordering::Greater } else { Ordering::Less };
        }
        let length = |text: &[u8]| text.iter().take_while(|c| c.is_ascii_alphanumeric() && c.is_ascii_digit() == number).count();
        let ((part_a, rest_a), (part_b, rest_b)) = (a.split_at(length(a)), b.split_at(length(b)));
        let order = if number {
            let plain = |text: &[u8]| text.iter().position(|c| *c != b'0').map_or(Vec::new(), |at| text[at..].to_vec());
            let (part_a, part_b) = (plain(part_a), plain(part_b));
            part_a.len().cmp(&part_b.len()).then_with(|| part_a.cmp(&part_b))
        } else {
            part_a.cmp(part_b)
        };
        if order != Ordering::Equal {
            return order;
        }
        (a, b) = (rest_a, rest_b);
    }
}

/// The advisories leave out the epoch and the release mark: they call `1:10.1.0-1.azl3` just `10.1.0-1`.
fn azure_linux_version(version: &str) -> &str {
    let version = version.trim();
    let version = version
        .split_once(':')
        .filter(|(epoch, _)| epoch.bytes().all(|b| b.is_ascii_digit()))
        .map_or(version, |(_, rest)| rest);
    version
        .rsplit_once('.')
        .filter(|(_, mark)| {
            mark.strip_prefix("azl")
                .or_else(|| mark.strip_prefix("cm"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map_or(version, |(rest, _)| rest)
}

/// Ecosystem-aware version comparator (dispatches Debian/Ubuntu -> dpkg §5.6.12, Alpine -> apk, RedHat -> rpm).
#[must_use]
pub fn compare_ecosystem_versions(ecosystem: Ecosystem, a: &str, b: &str) -> Ordering {
    match ecosystem {
        Ecosystem::Debian | Ecosystem::Ubuntu => compare_debian_versions(a, b),
        Ecosystem::Alpine => compare_alpine_versions(a, b),
        Ecosystem::RedHat | Ecosystem::Suse => compare_rpm_versions(a, b),
        Ecosystem::AzureLinux => compare_rpm_versions(azure_linux_version(a), azure_linux_version(b)),
        _ => compare_versions(a, b),
    }
}

/// Compares two package versions deterministically across SemVer / PEP 440 / Go / Maven / NuGet.
#[must_use]
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa = parse_version(a);
    let pb = parse_version(b);

    let ord = pa.epoch.cmp(&pb.epoch);
    if ord != Ordering::Equal {
        return ord;
    }

    let max_len = pa.nums.len().max(pb.nums.len());
    for i in 0..max_len {
        let na = pa.nums.get(i).copied().unwrap_or(0);
        let nb = pb.nums.get(i).copied().unwrap_or(0);
        let c = na.cmp(&nb);
        if c != Ordering::Equal {
            return c;
        }
    }

    // Compare Go pseudo-version 14-digit timestamps directly when both share the same numeric base.
    if let (Some(ta), Some(tb)) = (go_pseudo_version_timestamp(a), go_pseudo_version_timestamp(b)) {
        let t_ord = ta.cmp(&tb);
        if t_ord != Ordering::Equal {
            return t_ord;
        }
    }

    // dev < prerelease < final < post
    let stage = |p: &ParsedVersion| -> u8 {
        if p.dev.is_some() {
            0
        } else if p.prerelease.is_some() {
            1
        } else if p.post.is_some() {
            3
        } else {
            2
        }
    };
    let s_ord = stage(&pa).cmp(&stage(&pb));
    if s_ord != Ordering::Equal {
        return s_ord;
    }

    if let (Some(da), Some(db)) = (&pa.dev, &pb.dev) {
        return da.cmp(db);
    }
    if let (Some(ta), Some(tb)) = (&pa.prerelease, &pb.prerelease) {
        return ta.cmp(tb);
    }
    if let (Some(xa), Some(xb)) = (&pa.post, &pb.post) {
        return xa.cmp(xb);
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_pep440_and_go_versions_accurately() {
        assert_eq!(compare_versions("1.2.3", "1.2.4"), Ordering::Less);
        assert_eq!(compare_versions("v1.10.0", "v1.2.9"), Ordering::Greater);
        assert_eq!(compare_versions("2.0.0-rc.1", "2.0.0"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0a1", "2.0.0b1"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0", "2.0.0.post1"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0.dev1", "2.0.0a1"), Ordering::Less);
        assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Equal);
        assert_eq!(compare_versions("1!1.0.0", "9.9.9"), Ordering::Greater);
        // Go pseudo-version timestamp ordering.
        assert_eq!(
            compare_versions(
                "v0.0.0-20250601083000-111111111111",
                "v0.0.0-20260101120000-abcdef123456"
            ),
            Ordering::Less
        );
    }

    #[test]
    fn version_parser_bounds_length_and_strips_control_chars() {
        let huge = format!("1.{}", "0.".repeat(500));
        let parsed = parse_version(&huge);
        assert!(parsed.nums.len() <= MAX_VERSION_SEGMENTS);
        let dirty = format!("pkg\x00\r\n\t{}", "a".repeat(400));
        let norm = normalize_package_name(Ecosystem::Npm, &dirty);
        assert!(norm.len() <= MAX_PACKAGE_NAME_BYTES);
        assert!(!norm.chars().any(char::is_control));
    }

    #[test]
    fn go_pseudo_version_tie_check() {
        assert_eq!(
            compare_versions(
                "v0.0.0-20260101120000-abcdef123456",
                "v0.0.0-20251231235959-999999999999"
            ),
            Ordering::Greater
        );
        // Container OS ecosystems (Debian Policy §5.6.12, Alpine APK, RPM EVR).
        assert_eq!(compare_versions("1:1.0.0", "9.9.9"), Ordering::Greater);
        assert_eq!(
            compare_ecosystem_versions(Ecosystem::Alpine, "3.3.1-r2", "3.3.1-r10"),
            Ordering::Less
        );
        assert_eq!(
            compare_ecosystem_versions(Ecosystem::Alpine, "1.0.0_rc1-r0", "1.0.0-r0"),
            Ordering::Less
        );
        assert_eq!(
            compare_ecosystem_versions(Ecosystem::Alpine, "1.0.0-r0", "1.0.0_p1-r0"),
            Ordering::Less
        );
        assert_eq!(
            compare_ecosystem_versions(Ecosystem::RedHat, "1:1.1.1k-7.el9", "1:1.1.1k-12.el9"),
            Ordering::Less
        );
        for (older, newer) in [
            ("4.18.0-553.el8_10", "4.18.0-553.200.1.el8_10"), ("1.0~rc1-1", "1.0-1"), ("1.0-1", "1.0^git1-1"), ("1.0^git1-1", "1.0.1-1"),
            ("2.34-100.el9_4", "2.34-100.el9_4.2"), ("9.9-1", "1:1.0-1"), ("1.a-1", "1.1-1"), ("3.0.7-9.el9", "3.0.7-10.el9"),
        ] {
            assert_eq!((compare_rpm_versions(older, newer), compare_rpm_versions(newer, older)), (Ordering::Less, Ordering::Greater), "{older} {newer}");
        }
        assert_eq!(
            compare_ecosystem_versions(Ecosystem::Debian, "2.36-9+deb12u14", "2.36-9+deb12u3"),
            Ordering::Greater
        );
        assert_eq!(
            compare_ecosystem_versions(Ecosystem::Debian, "3.0.11-1~deb12u2", "3.0.11-1"),
            Ordering::Less
        );
        for (installed, advisory, expected) in [
            ("10.1.0-1.azl3", "10.1.0-1", Ordering::Equal),
            ("1:9.18.33-1.cm2", "9.18.33-2", Ordering::Less),
            ("5.15.200.1-1.azl3", "5.15.118.1-1", Ordering::Greater),
            ("1.2.azl", "1.2", Ordering::Greater),
        ] {
            assert_eq!(
                compare_ecosystem_versions(Ecosystem::AzureLinux, installed, advisory),
                expected,
                "{installed} {advisory}"
            );
        }
        assert_eq!(Ecosystem::from_osv_name("Azure Linux:3"), Some(Ecosystem::AzureLinux));
        assert_eq!(Ecosystem::from_osv_name("Alpine:v3.20"), Some(Ecosystem::Alpine));
        assert_eq!(Ecosystem::from_osv_name("Debian:12"), Some(Ecosystem::Debian));
        assert_eq!(Ecosystem::from_osv_name("Ubuntu:24.04"), Some(Ecosystem::Ubuntu));
    }

    #[test]
    fn normalizes_package_names_per_ecosystem() {
        assert_eq!(normalize_package_name(Ecosystem::PyPi, "PyYAML"), "pyyaml");
        assert_eq!(normalize_package_name(Ecosystem::PyPi, "typing_extensions"), "typing-extensions");
        assert_eq!(normalize_package_name(Ecosystem::CratesIo, "serde_json"), "serde-json");
        assert_eq!(normalize_package_name(Ecosystem::Npm, "@types/node"), "@types/node");
    }
}
