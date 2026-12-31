// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which update of Windows, .NET Framework, and SQL Server fixes which vulnerability.
//!
//! No package list names them. Microsoft writes the first fixed build of each product into its CVE records,
//! which everybody may pass on, and into its own monthly documents, which are smaller and earlier. The first
//! source makes the list that comes with this program and with the vulnerability data package. The second
//! one adds the months since then, on an installation that reaches it.
//!
//! An update of these products contains all earlier ones, so a machine lacks every fix whose build is
//! higher than its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::zip_reader::for_each_json_in_zip;
use super::{parse_osv_advisory_json, CompactAdvisory};
use crate::version::{compare_versions, Ecosystem};

/// `None` for text that is no build of four numbers.
fn build(text: &str) -> Option<[u32; 4]> {
    let mut parts = text.trim().split('.');
    let mut out = [0; 4];
    for place in &mut out {
        *place = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn written(b: [u32; 4]) -> String {
    b.map(|n| n.to_string()).join(".")
}

/// The name of a Windows from its build. A server and a client share a build but get other updates.
#[must_use]
pub fn windows_name(server: bool, major: u32, minor: u32, number: u32) -> String {
    let known = match (server, number) {
        (true, 6002 | 6003) => "Server 2008",
        (true, 7601) => "Server 2008 R2",
        (true, 9200) => "Server 2012",
        (true, 9600) => "Server 2012 R2",
        (true, 14393) => "Server 2016",
        (true, 17763) => "Server 2019",
        (true, 20348) => "Server 2022",
        (true, 25398) => "Server 23H2",
        (true, 26100) => "Server 2025",
        (false, 10240) => "10 1507",
        (false, 14393) => "10 1607",
        (false, 17763) => "10 1809",
        (false, 19044) => "10 21H2",
        (false, 19045) => "10 22H2",
        (false, 22000) => "11 21H2",
        (false, 22621) => "11 22H2",
        (false, 22631) => "11 23H2",
        (false, 26100) => "11 24H2",
        (false, 26200) => "11 25H2",
        _ => return format!("Windows{} {major}.{minor}.{number}", if server { " Server" } else { "" }),
    };
    format!("Windows {known}")
}

/// The first build of the line of updates that a SQL Server follows. The security-only line and the
/// cumulative one have their own fixes, and the numbers tell them apart.
fn sql_line(b: [u32; 4]) -> [u32; 4] {
    let first = match (b[0], b[2]) {
        (13, 7000..) => 7000,
        (13, 6000..) => 6000,
        (13, 5000..) => 5000,
        (13, 4000..) => 4000,
        (14, 3000..) => 3000,
        (15.., 4000..) => 4000,
        _ => 0,
    };
    [b[0], b[1], first, 0]
}

#[must_use]
pub fn sql_name(version: &str) -> Option<String> {
    let year = match (build(version)?[0], build(version)?[1]) {
        (11, _) => 2012,
        (12, _) => 2014,
        (13, _) => 2016,
        (14, _) => 2017,
        (15, _) => 2019,
        (16, _) => 2022,
        (17, _) => 2025,
        _ => return None,
    };
    Some(format!("SQL Server {year}"))
}

/// The .NET Framework line of a file version: `4.8.4811.0` is 4.8 and `4.8.9363.0` is 4.8.1.
#[must_use]
pub fn framework_name(version: &str) -> Option<String> {
    let line = match build(version)? {
        [2, 0, 50727, _] => "3.5",
        [4, 8, files, _] if files >= 9000 => "4.8.1",
        [4, 8, ..] => "4.8",
        // One update serves 4.6.2 to 4.7.2, and its files say 4.7.
        [4, 7, ..] => "4.7",
        _ => return None,
    };
    Some(format!(".NET Framework {line}"))
}

/// `(name, first build of the line, fixed build)` of what one entry of a source says.
fn fixes(product: &str, fixed: &str) -> Vec<(String, [u32; 4], [u32; 4])> {
    let builds = || fixed.split([' ', ',', '&', ';']).filter_map(build);
    if product.contains(".NET Framework") {
        return builds().filter_map(|b| Some((framework_name(&written(b))?, [b[0], b[1], if b[..2] == [4, 8] && b[2] >= 9000 { 9000 } else { 0 }, 0], b))).collect();
    }
    if product.starts_with("Microsoft SQL Server 20") {
        return builds().filter_map(|b| Some((sql_name(&written(b))?, sql_line(b), b))).collect();
    }
    if !product.starts_with("Windows ") {
        return Vec::new();
    }
    let server = product.starts_with("Windows Server");
    let fits = |b: &[u32; 4]| matches!(b[0], 6 | 10) && b[2] >= 6000;
    builds().filter(fits).map(|b| (windows_name(server, b[0], b[1], b[2]), [b[0], b[1], b[2], 0], b)).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Fix {
    /// The first build of the line.
    from: [u32; 4],
    /// The first build in which it is fixed.
    fixed: [u32; 4],
    /// Lower builds that have the fix too: a hotpatch, or an earlier cumulative update with a security fix.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    also: BTreeSet<[u32; 4]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Problem {
    title: String,
    score: String,
    fixes: BTreeMap<String, Vec<Fix>>,
}

/// Everything that is known, for each vulnerability.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowsList {
    as_of: String,
    problems: BTreeMap<String, Problem>,
}

/// The same in a file: a title, a score and a set of vulnerabilities appear many times.
#[derive(Serialize, Deserialize)]
struct Kept {
    as_of: String,
    titles: Vec<String>,
    /// `[ID without CVE-, score, number of the title]`
    problems: Vec<(String, String, u32)>,
    /// `product → [(fix, places in problems, each as the distance to the one before)]`
    products: BTreeMap<String, Vec<(Fix, Vec<u32>)>>,
}

const MAX_KEPT_BYTES: usize = 64 * 1024 * 1024;

/// Days since `2026-12-31`, or `None` for text that is no day.
#[must_use]
pub fn age_in_days(day: &str) -> Option<i64> {
    let mut parts = day.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // Counts years from March, so that a leap day is the last day of its year.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let then = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 719_469;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() / 86_400;
    Some(now as i64 - then)
}

fn is_cve(id: &str) -> bool {
    id.strip_prefix("CVE-").is_some_and(|rest| rest.len() <= 16 && rest.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(180).collect::<String>().trim().to_owned()
}

impl WindowsList {
    #[must_use]
    pub fn as_of(&self) -> &str {
        &self.as_of
    }

    pub fn made_on(&mut self, day: &str) {
        day.clone_into(&mut self.as_of);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.problems.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.problems.is_empty()
    }

    fn add(&mut self, cve: &str, title: &str, score: &str, product: &str, fixed: &str, hotpatch: bool) {
        for (name, from, fixed) in fixes(product, fixed) {
            let problem = self.problems.entry(cve.to_owned()).or_default();
            if problem.title.is_empty() {
                problem.title = plain(title);
            }
            if problem.score.is_empty() {
                score.clone_into(&mut problem.score);
            }
            let lines = problem.fixes.entry(name).or_default();
            let place = lines.iter().position(|fix| fix.from == from).unwrap_or_else(|| {
                lines.push(Fix { from, ..Fix::default() });
                lines.len() - 1
            });
            let fix = &mut lines[place];
            if hotpatch {
                fix.also.insert(fixed);
            } else if fixed > fix.fixed {
                // Each cumulative update of SQL Server gets its own fix. A second Windows build corrects the first.
                if fix.fixed[2] != 0 && product.contains("SQL Server") {
                    fix.also.insert(fix.fixed);
                }
                fix.fixed = fixed;
            } else if fixed < fix.fixed && product.contains("SQL Server") {
                fix.also.insert(fixed);
            }
        }
    }

    /// Reads the archive of all CVE records and keeps those that Microsoft wrote.
    pub fn from_cve_records(archive: &Path, as_of: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Record {
            #[serde(rename = "cveMetadata")]
            about: About,
            containers: Containers,
        }
        #[derive(Deserialize)]
        struct About {
            #[serde(rename = "cveId")]
            id: String,
            #[serde(default)]
            state: String,
        }
        #[derive(Deserialize)]
        struct Containers {
            cna: Own,
        }
        #[derive(Deserialize)]
        struct Own {
            #[serde(rename = "providerMetadata")]
            by: By,
            #[serde(default)]
            title: String,
            #[serde(default)]
            affected: Vec<Affected>,
            #[serde(default)]
            metrics: Vec<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct By {
            #[serde(rename = "shortName", default)]
            name: String,
        }
        #[derive(Deserialize)]
        struct Affected {
            #[serde(default)]
            product: String,
            #[serde(default)]
            versions: Vec<Version>,
        }
        #[derive(Deserialize)]
        struct Version {
            #[serde(default)]
            status: String,
            #[serde(rename = "lessThan", default)]
            fixed: String,
        }
        let mut list = Self { as_of: as_of.to_owned(), ..Self::default() };
        // A build of four numbers is written since 2015. The products before that get no updates any more.
        let wants = |name: &str| name.rsplit('/').next().and_then(|file| file.strip_prefix("CVE-")?.get(..4)?.parse::<u32>().ok()).is_some_and(|year| year >= 2015);
        for_each_json_in_zip(archive, wants, |_, bytes| {
            if !bytes.windows(9).any(|part| part == b"microsoft") {
                return;
            }
            let Ok(record) = serde_json::from_slice::<Record>(bytes) else { return };
            let own = record.containers.cna;
            if own.by.name != "microsoft" || record.about.state != "PUBLISHED" || !is_cve(&record.about.id) {
                return;
            }
            let score = own.metrics.iter().find_map(|m| ["cvssV3_1", "cvssV4_0", "cvssV3_0"].iter().find_map(|kind| m[*kind]["baseScore"].as_f64())).map(|n| n.to_string()).unwrap_or_default();
            for affected in &own.affected {
                for version in affected.versions.iter().filter(|v| v.status == "affected") {
                    list.add(&record.about.id, &own.title, &score, &affected.product, &version.fixed, false);
                }
            }
        })?;
        if list.len() < 5_000 {
            return Err(format!("the archive names only {} vulnerabilities of Microsoft products", list.len()));
        }
        Ok(list)
    }

    /// Adds one monthly document of the Microsoft Security Response Center.
    pub fn add_month(&mut self, document: &[u8]) -> Result<usize, String> {
        #[derive(Deserialize)]
        struct Text {
            #[serde(rename = "Value", default)]
            value: Option<String>,
        }
        #[derive(Deserialize)]
        struct Document {
            #[serde(rename = "ProductTree")]
            tree: Tree,
            #[serde(rename = "Vulnerability")]
            found: Vec<Found>,
        }
        #[derive(Deserialize)]
        struct Tree {
            #[serde(rename = "FullProductName")]
            names: Vec<Name>,
        }
        #[derive(Deserialize)]
        struct Name {
            #[serde(rename = "ProductID")]
            id: String,
            #[serde(rename = "Value")]
            name: String,
        }
        #[derive(Deserialize)]
        struct Found {
            #[serde(rename = "CVE", default)]
            cve: Option<String>,
            #[serde(rename = "Title", default)]
            title: Option<Text>,
            #[serde(rename = "Remediations", default)]
            fixes: Vec<Remedy>,
            #[serde(rename = "CVSSScoreSets", default)]
            scores: Vec<Score>,
        }
        #[derive(Deserialize)]
        struct Remedy {
            #[serde(rename = "FixedBuild", default)]
            fixed: Option<String>,
            #[serde(rename = "SubType", default)]
            kind: Option<String>,
            #[serde(rename = "ProductID", default)]
            products: Vec<String>,
        }
        #[derive(Deserialize)]
        struct Score {
            #[serde(rename = "BaseScore", default)]
            base: f64,
        }
        let document: Document = serde_json::from_slice(document).map_err(|e| format!("not the expected document: {e}"))?;
        let names: BTreeMap<&str, &str> = document.tree.names.iter().map(|n| (n.id.as_str(), n.name.as_str())).collect();
        let mut added = 0;
        for found in &document.found {
            let Some(cve) = found.cve.as_deref().filter(|id| is_cve(id)) else { continue };
            let title = found.title.as_ref().and_then(|t| t.value.as_deref()).unwrap_or("");
            let score = found.scores.iter().map(|s| s.base).fold(0.0, f64::max);
            let score = if score > 0.0 { score.to_string() } else { String::new() };
            let before = self.problems.get(cve).cloned();
            for fix in &found.fixes {
                let Some(fixed) = fix.fixed.as_deref() else { continue };
                let hotpatch = fix.kind.as_deref().is_some_and(|kind| kind.contains("Hotpatch"));
                for product in fix.products.iter().filter_map(|id| names.get(id.as_str())) {
                    self.add(cve, title, &score, product, fixed, hotpatch);
                }
            }
            added += usize::from(self.problems.get(cve) != before.as_ref());
        }
        Ok(added)
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut titles: BTreeMap<&str, u32> = self.problems.values().map(|p| (p.title.as_str(), 0)).collect();
        for (number, place) in titles.values_mut().enumerate() {
            *place = number as u32;
        }
        let mut products: BTreeMap<&str, BTreeMap<(_, _, &BTreeSet<_>), Vec<u32>>> = BTreeMap::new();
        for (number, problem) in self.problems.values().enumerate() {
            for (name, lines) in &problem.fixes {
                for fix in lines.iter().filter(|fix| fix.fixed != [0; 4]) {
                    products.entry(name).or_default().entry((fix.from, fix.fixed, &fix.also)).or_default().push(number as u32);
                }
            }
        }
        let distances = |places: Vec<u32>| {
            let mut last = 0;
            places.into_iter().map(|place| place - std::mem::replace(&mut last, place)).collect()
        };
        let kept = Kept {
            as_of: self.as_of.clone(),
            problems: self.problems.iter().map(|(id, p)| (id[4..].to_owned(), p.score.clone(), titles[p.title.as_str()])).collect(),
            titles: titles.keys().map(|t| (*t).to_owned()).collect(),
            products: products
                .into_iter()
                .map(|(name, fixes)| (name.to_owned(), fixes.into_iter().map(|((from, fixed, also), places)| (Fix { from, fixed, also: also.clone() }, distances(places))).collect()))
                .collect(),
        };
        serde_json::to_string(&kept).unwrap_or_default()
    }

    pub fn from_json(text: &[u8]) -> Result<Self, String> {
        if text.len() > MAX_KEPT_BYTES {
            return Err(String::from("the list of Windows updates is too large"));
        }
        let kept: Kept = serde_json::from_slice(text).map_err(|e| format!("the list of Windows updates is damaged: {e}"))?;
        let mut problems: Vec<(String, Problem)> = kept
            .problems
            .into_iter()
            .map(|(id, score, title)| (format!("CVE-{id}"), Problem { title: kept.titles.get(title as usize).cloned().unwrap_or_default(), score, ..Problem::default() }))
            .collect();
        for (name, fixes) in kept.products {
            for (fix, distances) in fixes {
                let mut place = 0_usize;
                for distance in distances {
                    place = place.saturating_add(distance as usize);
                    let (_, problem) = problems.get_mut(place).ok_or("the list of Windows updates is damaged")?;
                    problem.fixes.entry(name.clone()).or_default().push(fix.clone());
                }
            }
        }
        Ok(Self { as_of: kept.as_of, problems: problems.into_iter().filter(|(id, _)| is_cve(id)).collect() })
    }

    /// The same as advisories, so that everything else treats an update like a package version.
    #[must_use]
    pub fn advisories(&self) -> Vec<CompactAdvisory> {
        self.problems.iter().flat_map(|(id, problem)| parse_osv_advisory_json(advisory(id, problem).to_string().as_bytes())).collect()
    }
}

fn advisory(id: &str, problem: &Problem) -> serde_json::Value {
    let event = |kind: &str, b: [u32; 4]| serde_json::json!({ kind: written(b) });
    let affected: Vec<_> = problem
        .fixes
        .iter()
        .map(|(name, lines)| {
            let events: Vec<_> = lines
                .iter()
                .filter(|fix| fix.fixed != [0; 4])
                .flat_map(|fix| {
                    let mut events = vec![event("introduced", fix.from)];
                    for b in fix.also.iter().filter(|b| **b > fix.from && **b < fix.fixed) {
                        events.push(event("fixed", *b));
                        events.push(event("introduced", [b[0], b[1], b[2], b[3].saturating_add(1)]));
                    }
                    events.push(event("fixed", fix.fixed));
                    events
                })
                .collect();
            serde_json::json!({ "package": { "ecosystem": Ecosystem::Windows.osv_name(), "name": name }, "ranges": [{ "type": "ECOSYSTEM", "events": events }] })
        })
        .collect();
    let title = if problem.title.is_empty() { id } else { &problem.title };
    let severity = if problem.score.is_empty() { serde_json::json!([]) } else { serde_json::json!([{ "type": "CVSS_V3", "score": problem.score }]) };
    serde_json::json!({ "id": id, "summary": title, "severity": severity, "affected": affected })
}

/// The build that an update brings, for the screens: a hotpatch is no update for a machine without it.
#[must_use]
pub fn next_full_fix(adv: &CompactAdvisory, installed: &str) -> Option<String> {
    let line = build(installed)?;
    let same = |b: &[u32; 4]| b[..2] == line[..2] && (sql_line(*b) == sql_line(line) || b[2] == line[2]);
    adv.ranges.iter().filter_map(|r| r.fixed.as_deref()).filter(|fixed| build(fixed).as_ref().is_some_and(same)).max_by(|a, b| compare_versions(a, b)).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::super::match_advisory_version;
    use super::*;

    fn list() -> WindowsList {
        let mut list = WindowsList { as_of: String::from("2026-11-30"), ..WindowsList::default() };
        let mut add = |cve: &str, product: &str, fixed: &str, hotpatch| list.add(cve, "Kernel problem", "7.8", product, fixed, hotpatch);
        add("CVE-2026-1", "Windows Server 2022", "10.0.20348.5761", false);
        add("CVE-2026-1", "Windows Server 2022 (Server Core installation)", "10.0.20348.5761", false);
        add("CVE-2026-2", "Windows Server 2025", "10.0.26100.34029", false);
        add("CVE-2026-2", "Windows Server 2025", "10.0.26100.33917", true);
        add("CVE-2026-2", "Windows 11 Version 24H2", "10.0.26100.10251", false);
        add("CVE-2026-3", "Microsoft .NET Framework 3.5 AND 4.8", "2.0.50727.9073 AND 3.0.30729.9070 AND 4.8.4811.0", false);
        add("CVE-2026-3", "Microsoft .NET Framework 4.8", "4.8.9334.0 and 4.8.4802.0", false);
        add("CVE-2026-4", "Microsoft SQL Server 2022 (GDR)", "16.0.1230.4", false);
        add("CVE-2026-4", "Microsoft SQL Server 2022 for x64-based Systems (CU28)", "16.0.4335.5", false);
        add("CVE-2026-4", "Microsoft SQL Server 2022 for x64-based Systems (CU27)", "16.0.4322.2", false);
        add("CVE-2026-5", "Microsoft Office 2019", "16.0.1.2", false);
        add("CVE-2026-5", "Windows Server 2012", "V1.002", false);
        list
    }

    fn affected(list: &WindowsList, name: &str, version: &str) -> Vec<String> {
        list.advisories().iter().filter(|a| a.package_norm == name.to_ascii_lowercase() && match_advisory_version(a, version).is_some()).map(|a| a.id.clone()).collect()
    }

    #[test]
    fn a_machine_lacks_the_fixes_above_its_build() {
        let list = list();
        assert_eq!(affected(&list, "Windows Server 2022", "10.0.20348.5760"), ["CVE-2026-1"]);
        assert!(affected(&list, "Windows Server 2022", "10.0.20348.5761").is_empty());
        // The hotpatch has the fix, and the preview between the two builds has not.
        assert!(affected(&list, "Windows Server 2025", "10.0.26100.33917").is_empty());
        assert_eq!(affected(&list, "Windows Server 2025", "10.0.26100.33920"), ["CVE-2026-2"]);
        assert_eq!(affected(&list, "Windows 11 24H2", "10.0.26100.10000"), ["CVE-2026-2"]);
        assert_eq!(list.len(), 4, "neither Office nor a number that is no build");
    }

    #[test]
    fn each_line_of_updates_has_its_own_fix() {
        let list = list();
        assert_eq!(affected(&list, ".NET Framework 4.8", "4.8.4810.0"), ["CVE-2026-3"]);
        assert!(affected(&list, ".NET Framework 4.8", "4.8.4811.0").is_empty());
        assert_eq!(affected(&list, ".NET Framework 4.8.1", "4.8.9300.0"), ["CVE-2026-3"]);
        assert_eq!(affected(&list, ".NET Framework 3.5", "2.0.50727.9000"), ["CVE-2026-3"]);
        let sql = |version| affected(&list, "SQL Server 2022", version).len();
        assert_eq!([sql("16.0.1220.3"), sql("16.0.1230.4"), sql("16.0.4300.1"), sql("16.0.4322.2"), sql("16.0.4335.5")], [1, 0, 1, 0, 0]);
        let advisories = list.advisories();
        let of = |name: &str| advisories.iter().find(|a| a.package_norm == name).unwrap();
        assert_eq!(next_full_fix(of("sql server 2022"), "16.0.4300.1").as_deref(), Some("16.0.4335.5"));
        assert_eq!(next_full_fix(of("sql server 2022"), "16.0.1100.1").as_deref(), Some("16.0.1230.4"));
        assert_eq!(next_full_fix(of("windows server 2025"), "10.0.26100.33000").as_deref(), Some("10.0.26100.34029"));
    }

    #[test]
    fn the_short_form_says_the_same() {
        let list = list();
        assert_eq!(WindowsList::from_json(list.to_json().as_bytes()), Ok(list));
        assert!(WindowsList::from_json(br#"{"as_of":"","titles":[],"problems":[],"products":{"x":[[{"from":[1,0,0,0],"fixed":[1,0,0,1]},[7]]]}}"#).is_err());
    }

    #[test]
    fn a_monthly_document_adds_what_is_new() {
        let month = serde_json::json!({
            "ProductTree": { "FullProductName": [{ "ProductID": "1", "Value": "Windows Server 2022" }, { "ProductID": "2", "Value": "Windows Server 2025" }] },
            "Vulnerability": [
                { "Title": { "Value": "New" }, "CVE": "CVE-2026-9", "CVSSScoreSets": [{ "BaseScore": 8.1 }], "Remediations": [
                    { "FixedBuild": "10.0.20348.6016", "SubType": "Security Update", "ProductID": ["1"] },
                    { "Description": { "Value": "5143584" }, "ProductID": ["1"] },
                    { "FixedBuild": "10.0.26100.33917", "SubType": "Security Hotpatch Update", "ProductID": ["2"] }] },
                { "Title": {}, "CVE": "CVE-2026-1", "Remediations": [{ "FixedBuild": "10.0.20348.5761", "ProductID": ["1"] }] },
                { "CVE": "ADV-1", "Remediations": [{ "FixedBuild": "10.0.20348.1", "ProductID": ["1"] }] }]
        });
        let mut list = list();
        assert_eq!(list.add_month(month.to_string().as_bytes()), Ok(1));
        assert_eq!(affected(&list, "Windows Server 2022", "10.0.20348.5800"), ["CVE-2026-9"]);
        // Only a hotpatch is known, so nobody can say from which build on it is fixed.
        assert!(affected(&list, "Windows Server 2025", "10.0.26100.35000").is_empty());
        assert!(list.add_month(b"<html>").is_err());
        let found = list.advisories().into_iter().find(|a| a.id == "CVE-2026-9").unwrap();
        assert_eq!((found.summary.as_str(), found.cvss_score, found.severity.as_str()), ("New", Some(8.1), "high"));
    }
}
