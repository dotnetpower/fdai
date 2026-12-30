// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Looks up in the local vulnerability lists which version of a package removes a vulnerability.
//!
//! A scan result keeps the fix that was published when it ran, and an older version of the scanner kept
//! none. So a finding without a fix is looked up again whenever it is read. The answer says apart that no
//! fix is published yet and that nobody knows.

#[allow(unused_imports)]
use super::*;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::RwLock;

/// Entries of one package. The Linux kernel has the most, with about one megabyte.
const MAX_SLICE: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
struct Range {
    #[serde(default)]
    introduced: String,
    fixed: Option<String>,
    last_affected: Option<String>,
}

/// The part of a list entry that this lookup needs.
#[derive(Clone, Debug, Deserialize)]
struct Entry {
    id: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    ranges: Vec<Range>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Package {
    file: String,
    key: String,
}

/// The packages that were looked up, for one build of the lists.
type Known = (i64, HashMap<Package, Vec<Entry>>);
static KNOWN: RwLock<Option<Known>> = RwLock::new(None);

/// Compares the numbers of two versions from left to right, so 1.10 comes after 1.9.
fn numbers(version: &str) -> Vec<u64> {
    // An epoch such as `1:` orders versions of a distribution before everything else.
    let (epoch, rest) = version.split_once(':').unwrap_or(("0", version));
    let rest = rest.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok());
    let mut parts: Vec<u64> = std::iter::once(epoch.parse().unwrap_or(0)).chain(rest).collect();
    while parts.len() > 1 && parts.last() == Some(&0) {
        parts.pop();
    }
    parts
}

/// Where the lists keep a package. `language` is what the finding calls its kind of package.
fn package(language: &str, name: &str, version: &str) -> Option<Package> {
    let lower = name.trim().to_ascii_lowercase();
    let dashed = |separators: &[char]| {
        lower.split(|c| separators.contains(&c)).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
    };
    let (file, eco, name) = match language.trim().to_ascii_lowercase().as_str() {
        "python" | "pip" => ("pypi", "PyPI", dashed(&['-', '_', '.'])),
        "node.js" | "npm" => ("npm", "npm", name.trim().to_string()),
        "rust" | "cargo" => ("crates-io", "crates.io", lower.replace('_', "-")),
        "go" | "gomod" => ("go", "Go", name.trim().to_string()),
        "java" | "maven" => ("maven", "Maven", name.trim().to_string()),
        ".net" | "c#" | "nuget" => ("nuget", "NuGet", lower),
        "azurelinux" if version.contains(".azl3") => ("azurelinux-3", "Azure Linux", lower),
        "azurelinux" if version.contains(".cm2") => ("azurelinux-2", "Azure Linux", lower),
        _ => return None,
    };
    (!name.is_empty()).then(|| Package { file: format!("osv-index-{file}.json"), key: format!("{eco}::{name}") })
}

/// Reads the entries of the packages of one file. Its table says at which byte each package starts.
fn read_file(dir: &Path, file: &str, wanted: &BTreeSet<&str>) -> Option<HashMap<String, Vec<Entry>>> {
    let table = std::fs::read_to_string(dir.join(format!("{file}.off"))).ok()?;
    let mut source = std::fs::File::open(dir.join(file)).ok()?;
    let mut found = HashMap::new();
    for line in table.lines() {
        let mut cells = line.split('\t');
        let (Some(key), Some(start), Some(length)) = (cells.next(), cells.next(), cells.next()) else { continue };
        if !wanted.contains(key) {
            continue;
        }
        let (start, length) = (start.parse::<u64>().ok()?, length.parse::<usize>().ok().filter(|l| *l <= MAX_SLICE)?);
        let mut slice = vec![0; length];
        source.seek(SeekFrom::Start(start)).ok()?;
        source.read_exact(&mut slice).ok()?;
        found.insert(key.to_string(), serde_json::from_slice(&slice).ok()?);
    }
    Some(found)
}

/// Reads what is not known yet. A package without an entry is remembered as well.
fn learn(dir: &Path, built_at: i64, packages: &BTreeSet<Package>) {
    let missing: BTreeSet<&Package> = {
        let known = KNOWN.read().ok();
        let known = known.as_ref().and_then(|k| k.as_ref()).filter(|(at, _)| *at == built_at);
        packages.iter().filter(|p| known.is_none_or(|(_, seen)| !seen.contains_key(p))).collect()
    };
    let mut read = Vec::new();
    for file in missing.iter().map(|p| p.file.as_str()).collect::<BTreeSet<_>>() {
        let keys: BTreeSet<&str> = missing.iter().filter(|p| p.file == file).map(|p| p.key.as_str()).collect();
        let Some(mut found) = read_file(dir, file, &keys) else { continue };
        for key in keys {
            let package = Package { file: file.to_string(), key: key.to_string() };
            read.push((package, found.remove(key).unwrap_or_default()));
        }
    }
    if let Ok(mut known) = KNOWN.write() {
        if known.as_ref().is_none_or(|(at, _)| *at != built_at) {
            *known = Some((built_at, HashMap::new()));
        }
        if let Some((_, seen)) = known.as_mut() {
            seen.extend(read);
        }
    }
}

/// `Some(Some(version))` with the first version that removes the vulnerability, `Some(None)` when the
/// list names the vulnerability without a fix, and `None` when it does not name it for this version.
fn published_fix(entries: &[Entry], ids: &BTreeSet<String>, installed: &str) -> Option<Option<String>> {
    let installed = numbers(installed);
    let mut answer: Option<Option<String>> = None;
    for entry in entries.iter().filter(|e| std::iter::once(&e.id).chain(&e.aliases).any(|id| ids.contains(&id.to_ascii_uppercase()))) {
        for range in entry.ranges.iter().filter(|r| r.introduced.is_empty() || numbers(&r.introduced) <= installed) {
            if let Some(fixed) = &range.fixed {
                if numbers(fixed) > installed {
                    let first = match answer.take().flatten() {
                        Some(other) if numbers(&other) <= numbers(fixed) => other,
                        _ => fixed.clone(),
                    };
                    answer = Some(Some(first));
                }
            } else if range.last_affected.as_ref().is_none_or(|last| numbers(last) >= installed) {
                answer.get_or_insert(None);
            }
        }
    }
    answer
}

/// Name and installed version. An older result keeps both in one text: `name==1.2` or `@scope/name@1.2`.
fn installed_package(issue: &Map<String, Value>) -> (String, String) {
    let text = |key: &str| issue.get(key).and_then(Value::as_str).map_or("", str::trim);
    let raw = if text("package_name").is_empty() { text("package") } else { text("package_name") };
    let (name, tail) = match raw.split_once("==") {
        Some(parts) => parts,
        None => raw.rfind('@').filter(|at| *at > 0).map_or((raw, ""), |at| (&raw[..at], &raw[at + 1..])),
    };
    let version = if text("installed_version").is_empty() { tail } else { text("installed_version") };
    (name.to_string(), version.trim_start_matches('v').to_string())
}

/// Fills `fixed_version` and `fix_state`: `fixed`, `none_published` or `unknown`.
fn complete(issues: &mut [Value], dir: Option<(PathBuf, i64)>) {
    let located: Vec<Option<(Package, String)>> = issues
        .iter()
        .map(|issue| {
            let issue = issue.as_object()?;
            if issue.get("fixed_version").and_then(Value::as_str).is_some_and(|v| !v.is_empty()) {
                return None;
            }
            let (name, version) = installed_package(issue);
            let language = issue.get("language").and_then(Value::as_str).unwrap_or("");
            Some((package(language, &name, &version)?, version)).filter(|(_, version)| !version.is_empty())
        })
        .collect();
    let built_at = dir.map(|(dir, built_at)| {
        learn(&dir, built_at, &located.iter().flatten().map(|(package, _)| package.clone()).collect());
        built_at
    });
    let known = KNOWN.read().ok();
    let known = known.as_ref().and_then(|k| k.as_ref()).filter(|(at, _)| Some(*at) == built_at);
    for (issue, place) in issues.iter_mut().zip(located) {
        let Some(issue) = issue.as_object_mut() else { continue };
        let ids = super::advisory_facts::advisory_ids(issue);
        if ids.is_empty() {
            continue;
        }
        let has_fix = issue.get("fixed_version").and_then(Value::as_str).is_some_and(|v| !v.is_empty());
        let found = place.and_then(|(package, version)| {
            published_fix(known?.1.get(&package)?, &ids.into_iter().collect(), &version)
        });
        // The scanner of this product asks the lists itself, and it names the version that it looked at.
        let scanned = issue.get("installed_version").and_then(Value::as_str).is_some_and(|v| !v.is_empty());
        let state = match found {
            _ if has_fix => "fixed",
            Some(Some(version)) => {
                issue.insert(String::from("fixed_version"), json!(version));
                "fixed"
            }
            Some(None) => "none_published",
            None if scanned => "none_published",
            None => "unknown",
        };
        issue.insert(String::from("fix_state"), json!(state));
    }
}

/// Adds the published fixes to the findings about vulnerabilities.
pub(super) async fn add(issues: &mut Vec<Value>) {
    let mut work = std::mem::take(issues);
    let kept = work.clone();
    let done = tokio::task::spawn_blocking(move || {
        let lists = read_osv_db_freshness();
        let dir = resolve_offline_osv_db_dir().map(|dir| (dir, lists["built_at_unix_s"].as_i64().unwrap_or(0)));
        complete(&mut work, dir);
        work
    });
    *issues = done.await.unwrap_or(kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<Entry> {
        serde_json::from_value(json!([
            { "id": "GHSA-1", "aliases": ["CVE-2026-1"], "ranges": [
                { "introduced": "0", "fixed": "1.9.4" }, { "introduced": "2.0", "fixed": "2.10.0" }] },
            { "id": "AZL-2", "aliases": ["CVE-2026-2"], "ranges": [{ "introduced": "0", "last_affected": "3.12.9-2" }] },
        ]))
        .unwrap()
    }

    #[test]
    fn the_fix_belongs_to_the_installed_line_of_versions() {
        let fix = |id: &str, version: &str| published_fix(&entries(), &BTreeSet::from([id.to_string()]), version);
        assert_eq!(fix("CVE-2026-1", "1.2"), Some(Some(String::from("1.9.4"))));
        assert_eq!(fix("GHSA-1", "2.9.9"), Some(Some(String::from("2.10.0"))));
        assert_eq!(fix("CVE-2026-1", "2.10.0"), None);
        assert_eq!(fix("CVE-2026-2", "3.12.9-2.azl3"), None, "the release is newer than the entry");
        assert_eq!(fix("CVE-2026-2", "3.12.9-1"), Some(None));
        assert_eq!(fix("CVE-2026-3", "1.0"), None);
    }

    #[test]
    fn an_unpublished_fix_and_an_unknown_one_are_told_apart() {
        let dir = std::env::temp_dir().join(format!("fdai-fixes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let slice = json!([{ "id": "GHSA-9", "ranges": [{ "introduced": "0", "fixed": "12.2.1" }] }]).to_string();
        std::fs::write(dir.join("osv-index-pypi.json"), format!("ab{slice}")).unwrap();
        std::fs::write(dir.join("osv-index-pypi.json.off"), format!("PyPI::pil-low\t2\t{}\tx\n", slice.len())).unwrap();
        let mut issues = vec![
            json!({ "advisory_ids": ["GHSA-9"], "language": "Python", "package": "Pil_Low==12.2.0" }),
            json!({ "advisory_ids": ["GHSA-9"], "language": "Python" }),
            json!({ "advisory_ids": ["CVE-2026-9"], "language": "alpine", "package_name": "musl", "installed_version": "1.2" }),
            json!({ "rule_id": "sql-injection" }),
        ];
        complete(&mut issues, Some((dir.clone(), 7)));
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!((&issues[0]["fixed_version"], &issues[0]["fix_state"]), (&json!("12.2.1"), &json!("fixed")));
        assert_eq!(issues[1]["fix_state"], "unknown");
        assert_eq!(issues[2]["fix_state"], "none_published");
        assert_eq!(issues[3]["fix_state"], Value::Null);
    }
}
