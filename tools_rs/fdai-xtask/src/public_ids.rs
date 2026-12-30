// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps ids of real cloud accounts out of this public repository.
//!
//! Tenant, subscription, principal, and application ids are GUIDs, and so are many public Microsoft
//! ids. Nothing in the shape tells them apart. An id therefore passes only when it is an obvious
//! placeholder, comes from the collected public catalogs, or is listed with its meaning in
//! `config/public-ids.txt`. The rule is in `.github/instructions/generic-scope.instructions.md`.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::ops::list_git_tracked_files;

const PUBLIC_IDS: &str = "config/public-ids.txt";
/// Copies of public Microsoft catalogs. Every id in them is public.
const COLLECTED: &str = "rule-catalog/collected/";
/// Generated bundles. Their sources are checked instead.
const GENERATED: [&str; 3] = [
    "lifecycle_rs/hub/ui/dist/",
    "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/",
    "lifecycle_rs/release-hub/ui/dist/",
];
const ID_LEN: usize = 36;

/// Returns the byte offset of each GUID in `bytes`.
fn id_offsets(bytes: &[u8]) -> Vec<usize> {
    let is_id = |id: &[u8]| {
        id.iter().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at + ID_LEN <= bytes.len() {
        let starts = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        let ends = bytes.get(at + ID_LEN).is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if starts && ends && bytes[at + 8] == b'-' && is_id(&bytes[at..at + ID_LEN]) {
            found.push(at);
            at += ID_LEN;
        } else {
            at += 1;
        }
    }
    found
}

/// Whether anybody can see that `id` (in lower case) was made up. A random id practically never has
/// so few different digits, or three middle groups of one repeated digit each.
fn is_placeholder(id: &str) -> bool {
    let digits: BTreeSet<char> = id.chars().filter(|c| *c != '-').collect();
    let repeats = |group: &str| group.chars().all(|c| group.starts_with(c));
    id.starts_with("00000000-0000-")
        || digits.len() <= 6
        || id.split('-').skip(1).take(3).all(repeats)
}

/// Reads the listed public ids. Each line is an id, a space, and what the id is.
fn listed_ids(text: &str) -> Result<BTreeSet<String>, String> {
    let mut listed = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (id, meaning) = line.split_once(' ').unwrap_or((line, ""));
        if id_offsets(id.as_bytes()) != [0] || id.len() != ID_LEN || meaning.trim().is_empty() {
            return Err(format!("{PUBLIC_IDS}:{}: write an id, a space, and what it is", index + 1));
        }
        if !listed.insert(id.to_ascii_lowercase()) {
            return Err(format!("{PUBLIC_IDS}:{}: this id is listed twice", index + 1));
        }
    }
    Ok(listed)
}

/// Returns `file:line` for each id that is neither public nor a placeholder. The id itself is left
/// out, because the output of a public CI run is public too.
fn unknown_ids(files: &BTreeMap<String, Vec<u8>>, listed: &BTreeSet<String>) -> Vec<String> {
    let id_at = |bytes: &[u8], at: usize| {
        String::from_utf8_lossy(&bytes[at..at + ID_LEN]).to_ascii_lowercase()
    };
    let mut public = listed.clone();
    for (_, bytes) in files.iter().filter(|(path, _)| path.starts_with(COLLECTED)) {
        public.extend(id_offsets(bytes).into_iter().map(|at| id_at(bytes, at)));
    }
    let mut unknown = Vec::new();
    for (path, bytes) in files.iter().filter(|(path, _)| !path.starts_with(COLLECTED)) {
        for at in id_offsets(bytes) {
            let id = id_at(bytes, at);
            if !is_placeholder(&id) && !public.contains(&id) {
                let line = bytes[..at].iter().filter(|byte| **byte == b'\n').count() + 1;
                unknown.push(format!("{path}:{line}"));
            }
        }
    }
    unknown
}

/// Fails when a tracked file holds an id that could belong to a real environment.
///
/// # Errors
///
/// Returns the places of the unknown ids, or a reason why the files could not be read.
pub fn check_public_ids(root: &Path) -> Result<usize, String> {
    let list = fs::read_to_string(root.join(PUBLIC_IDS))
        .map_err(|error| format!("{PUBLIC_IDS} could not be read: {error}"))?;
    let listed = listed_ids(&list)?;
    // The shapes of a drawing have ids of their own.
    let is_checked = |path: &String| {
        !path.ends_with(".svg")
            && path != PUBLIC_IDS
            && !GENERATED.iter().any(|folder| path.starts_with(folder))
    };
    let files: BTreeMap<String, Vec<u8>> = list_git_tracked_files(root)?
        .into_iter()
        .filter(is_checked)
        .filter_map(|path| fs::read(root.join(&path)).ok().map(|bytes| (path, bytes)))
        .collect();
    let unknown = unknown_ids(&files, &listed);
    if unknown.is_empty() {
        return Ok(files.len());
    }
    Err(format!(
        "{} ids could belong to a real environment:\n  {}\nUse 00000000-0000-0000-0000-000000000000 \
         or another obvious placeholder. Add only an id that Microsoft or a standard publishes to \
         {PUBLIC_IDS}, with its meaning.",
        unknown.len(),
        unknown.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Built from parts, so that this file passes its own check.
    fn random_id() -> String {
        ["7c9e6679", "7425", "40de", "944b", "e07fc1f90ae7"].join("-")
    }

    fn check(path: &str, text: &str, listed: &str) -> Vec<String> {
        let files = BTreeMap::from([(path.to_string(), text.as_bytes().to_vec())]);
        unknown_ids(&files, &listed_ids(listed).expect("a valid list"))
    }

    #[test]
    fn an_unknown_id_is_found_in_any_case_and_inside_other_text() {
        let id = random_id();
        for text in [
            format!("one\nsubscription = \"{id}\""),
            format!("one\n/subscriptions/{}/resourceGroups/rg", id.to_uppercase()),
            format!("one\nstate-{id}-backup"),
        ] {
            assert_eq!(check("docs/a.md", &text, ""), ["docs/a.md:2"], "{text}");
        }
    }

    #[test]
    fn placeholders_and_longer_hex_values_pass() {
        for text in [
            "00000000-0000-0000-0000-00000000a060",
            "11111111-1111-4111-8111-111111111111",
            "1a2b3c4d-1111-2222-3333-5e6f7a8b9c0d",
            "7c9e66797425-40de-944b-e07fc1f90ae7",
        ] {
            assert!(check("docs/a.md", text, "").is_empty(), "{text}");
        }
        assert!(check("docs/a.md", &format!("ab{}", random_id()), "").is_empty());
    }

    #[test]
    fn a_listed_id_needs_a_meaning_and_appears_once() {
        let id = random_id();
        assert!(check("docs/a.md", &id, &format!("# Roles\n{id} Reader role")).is_empty());
        assert!(listed_ids(&id).is_err());
        assert!(listed_ids(&format!("{id} Reader\n{} Reader", id.to_uppercase())).is_err());
    }

    #[test]
    fn ids_of_the_collected_catalogs_are_public_everywhere() {
        let id = random_id().into_bytes();
        let files = BTreeMap::from([
            (format!("{COLLECTED}policy.yaml"), id.clone()),
            (String::from("docs/a.md"), id),
        ]);
        assert!(unknown_ids(&files, &BTreeSet::new()).is_empty());
    }
}
