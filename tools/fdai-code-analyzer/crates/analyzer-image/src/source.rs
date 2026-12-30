// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which source an image was built from, and the source code that the image itself carries.
//!
//! The link to a repository comes only from what the build wrote down: a label, a build record, or the
//! commit inside a program. A similar name proves nothing and is never used.

use serde_json::Value;
use std::collections::BTreeMap;

use crate::extractors::MergedFile;
use crate::loader::{LoadedImageManifest, ReferrerArtifact};
use crate::programs::is_commit;

/// Repository and commit in the labels of [`crate::contents::KnownSystem::source_labels`].
pub const BUILT_FROM: &str = "provenance.source";
pub const BUILT_AT: &str = "provenance.revision";
/// The commit inside a program, followed by the path of the program.
pub const PROGRAM_COMMIT: &str = "program.revision:";
const MAX_REVISIONS: usize = 20;
const MAX_CODE_FILES: usize = 3_000;
const MAX_CODE_BYTES: usize = 12 * 1024 * 1024;
const MAX_CODE_FILE: usize = 512 * 1024;

pub(crate) fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut held, mut bits) = (Vec::with_capacity(text.len() * 3 / 4), 0_u32, 0);
    for b in text.bytes().filter(|b| *b != b'=' && !b.is_ascii_whitespace()) {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn commit(digest: Option<&Value>) -> Option<String> {
    let digest = digest?;
    let text = ["sha1", "gitCommit"].iter().find_map(|kind| digest.get(kind)?.as_str())?;
    is_commit(text).then(|| text.to_owned())
}

/// `git+https://host/org/app.git@refs/heads/main` without everything that is not the repository.
fn repository(uri: &str) -> Option<String> {
    let uri = uri.trim().trim_start_matches("git+");
    let uri = uri.split(['#', '?']).next()?;
    let path_from = uri.find("://")? + 3;
    // A sign-in in the address must never leave the image.
    let uri = match uri[path_from..].split_once('/') {
        Some((host, rest)) => format!("{}{}/{}", &uri[..path_from], host.rsplit('@').next()?, rest.split('@').next()?),
        None => return None,
    };
    (uri.starts_with("https://") || uri.starts_with("ssh://")).then(|| uri.trim_end_matches('/').to_owned())
}

/// Repository and commit in a build record: SLSA 0.2 and 1, as BuildKit and GitHub write it.
fn source_of(statement: &Value) -> Option<(Option<String>, Option<String>)> {
    let predicate = statement.get("predicate")?;
    let at = |path: &str| predicate.pointer(path);
    let text = |path: &str| at(path).and_then(Value::as_str);
    let vcs = ["/metadata/https:~1~1mobyproject.org~1buildkit@v1#metadata/vcs", "/runDetails/metadata/buildkit_metadata/vcs"]
        .iter()
        .find_map(|path| at(path));
    let vcs = |key: &str| vcs.and_then(|v| v.get(key)?.as_str());
    let places = ["/invocation/configSource", "/buildDefinition/externalParameters/configSource"];
    let config = places.iter().find_map(|path| at(path).filter(|c| c.get("uri").is_some()));
    // The first dependency of a GitHub build is the repository itself.
    let github = text("/buildDefinition/externalParameters/workflow/repository");
    let first = github.and_then(|_| at("/buildDefinition/resolvedDependencies/0"));
    let uri = vcs("source").or(github).or_else(|| config?.get("uri")?.as_str());
    let revision = vcs("revision").filter(|r| is_commit(r)).map(str::to_owned);
    let revision = revision.or_else(|| commit(first?.get("digest"))).or_else(|| commit(config?.get("digest")));
    Some((uri.and_then(repository), revision))
}

/// The repository and the commit that the records beside an image name.
pub(crate) fn built_from(records: &[ReferrerArtifact]) -> Vec<(String, String)> {
    let statement = |record: &ReferrerArtifact| -> Option<Value> {
        let content = record.payload_json.as_ref()?;
        let packed = content.pointer("/dsseEnvelope/payload").or_else(|| content.get("payload")).and_then(Value::as_str);
        match packed {
            Some(text) => serde_json::from_slice(&base64(text)?).ok(),
            None => Some(content.clone()),
        }
    };
    let found = records.iter().filter_map(statement).filter_map(|s| source_of(&s)).find(|(uri, commit)| uri.is_some() || commit.is_some());
    let Some((uri, commit)) = found else { return Vec::new() };
    [(BUILT_FROM, uri), (BUILT_AT, commit)].into_iter().filter_map(|(key, value)| Some((key.to_owned(), value?))).collect()
}

/// The commits inside the programs of the application. A library that somebody else built names its own
/// commit, so a .NET library counts only when it is a program: with its settings beside it.
pub(crate) fn revisions(files: &BTreeMap<String, MergedFile>) -> Vec<(String, String)> {
    files
        .iter()
        .filter(|(path, _)| !path.starts_with("usr/lib/") && !path.starts_with("usr/share/"))
        .filter_map(|(path, file)| {
            let commit = file.facts.as_ref()?.revision.as_ref()?;
            let library = path.to_ascii_lowercase().ends_with(".dll");
            let program = !library || files.contains_key(&format!("{}.runtimeconfig.json", &path[..path.len() - 4]));
            program.then(|| (format!("{PROGRAM_COMMIT}{path}"), commit.clone()))
        })
        .take(MAX_REVISIONS)
        .collect()
}

/// Whether the file is Python or JavaScript that the owner of the image wrote, and no library.
fn is_own_code(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    let code = [".py", ".js", ".mjs", ".cjs", ".ts"].iter().any(|end| low.ends_with(end)) && !low.ends_with(".min.js") && !low.ends_with(".d.ts");
    let system = ["usr/", "lib/", "lib64/", "etc/", "var/", "opt/yarn", "opt/conda", "opt/venv", "root/.", "proc/", "sys/"];
    let foreign = [
        "/node_modules/", "/site-packages/", "/dist-packages/", "/.venv/", "/venv/", "/bower_components/", "/vendor/", "/.yarn/",
        "/wwwroot/lib/", "/third_party/", "/jquery", "/bootstrap/",
        "/tests/", "/test/", "/__tests__/", "/lib/python",
    ];
    let shown = format!("/{low}");
    code && (low.starts_with("usr/src/") || !system.iter().any(|start| low.starts_with(start))) && !foreign.iter().any(|part| shown.contains(part))
}

/// The source code of the application inside an image, and how many files were left out for their size.
#[must_use]
pub fn application_code(manifest: &LoadedImageManifest) -> (Vec<(String, String)>, usize) {
    let (mut code, mut bytes, mut left_out) = (Vec::new(), 0, 0);
    for (path, file) in crate::extractors::build_merged_rootfs(manifest) {
        if !is_own_code(&path) || file.data.is_empty() {
            continue;
        }
        let Ok(text) = String::from_utf8(file.data) else { continue };
        // One very long line is a bundle that a tool wrote. Its findings would point nowhere.
        let bundle = text.lines().take(50).any(|line| line.len() > 5_000);
        if bundle || text.len() > MAX_CODE_FILE || code.len() >= MAX_CODE_FILES || bytes + text.len() > MAX_CODE_BYTES {
            left_out += 1;
            continue;
        }
        bytes += text.len();
        code.push((path, text));
    }
    (code, left_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn record(payload: Value) -> Vec<ReferrerArtifact> {
        vec![ReferrerArtifact { payload_json: Some(payload), ..ReferrerArtifact::default() }]
    }

    #[test]
    fn the_source_of_a_build_is_read_from_every_known_record() {
        let want = |uri: &str| vec![(BUILT_FROM.to_owned(), uri.to_owned()), (BUILT_AT.to_owned(), COMMIT.to_owned())];
        let buildkit = json!({"predicate": {"invocation": {"configSource": {"uri": "https://github.com/org/app.git#refs/heads/main", "digest": {"sha1": COMMIT}}}}});
        assert_eq!(built_from(&record(buildkit)), want("https://github.com/org/app.git"));
        let local = json!({"predicate": {"metadata": {"https://mobyproject.org/buildkit@v1#metadata": {"vcs": {"source": "https://user:secret@github.com/org/app", "revision": COMMIT}}}}});
        assert_eq!(built_from(&record(local)), want("https://github.com/org/app"), "a sign-in is left out");
        let github = json!({"predicate": {"buildDefinition": {"externalParameters": {"workflow": {"repository": "https://github.com/org/app"}},
            "resolvedDependencies": [{"uri": "git+https://github.com/org/app@refs/heads/main", "digest": {"gitCommit": COMMIT}}]}}});
        let text: Vec<u8> = github.to_string().into_bytes();
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let packed: String = text.chunks(3).flat_map(|c| {
            let n = c.iter().fold(0_u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            (0..=c.len()).map(move |i| table[(n >> (18 - 6 * i) & 63) as usize] as char)
        }).collect();
        assert_eq!(built_from(&record(json!({"dsseEnvelope": {"payload": packed}}))), want("https://github.com/org/app"));
        assert!(built_from(&record(json!({"predicate": {"metadata": {}}}))).is_empty());
        assert!(built_from(&record(json!("text"))).is_empty());
    }

    #[test]
    fn only_the_code_of_the_owner_is_checked() {
        for own in ["app/main.py", "usr/src/app/server.js", "home/site/wwwroot/a.py", "srv/api/index.mjs"] {
            assert!(is_own_code(own), "{own}");
        }
        for other in ["app/node_modules/a/index.js", "usr/lib/python3/os.py", "usr/local/lib/python3.12/os.py", "app/site-packages/a.py", "app/a.min.js", "app/wwwroot/lib/jquery/dist/jquery.js", "app/main.go", "opt/venv/lib/a.py"] {
            assert!(!is_own_code(other), "{other}");
        }
    }
}
