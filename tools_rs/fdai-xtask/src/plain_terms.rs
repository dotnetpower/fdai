// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps hard words out of the screens, messages, and Korean documents.
//!
//! `config/plain-terms.json` holds the words that FDAI does not show and what it says instead.
//! `plain-terms` rewrites the repository from that list and can run again on a newer commit.
//! `check-plain-terms` reports what is left. Both use the same matching, so a repository that was
//! just rewritten passes.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::ops::list_git_tracked_files;

const TERMS: &str = "config/plain-terms.json";
/// Written from the list: the English of the concept names, and their former names for the search.
const CONCEPT_NAMES: &str = "console_rs/assets/js/i18n-catalog/22-concept-names.js";
const FORMER_NAMES: &str = "console_rs/templates/governance/scripts/ontology/00-former-names.js";
const SHOWN: usize = 40;

/// Korean particles: the form after a final consonant, and the form after a vowel.
const PARTICLES: [(&str, &str); 9] = [
    ("이라는", "라는"),
    ("이라고", "라고"),
    ("이란", "란"),
    ("이나", "나"),
    ("은", "는"),
    ("이", "가"),
    ("을", "를"),
    ("과", "와"),
    ("으로", "로"),
];

struct Concept {
    kind: String,
    ko: String,
    en: String,
    former: Vec<String>,
}

struct Allowed {
    path: String,
    text: String,
}

struct Terms {
    concepts: Vec<Concept>,
    /// What stands before the name of a concept in a map, and the name.
    name_keys: Vec<(String, String)>,
    /// First character of a phrase, then the phrases from long to short.
    korean: HashMap<char, Vec<(String, String)>>,
    english: Vec<(String, String)>,
    english_words: Vec<String>,
    /// The letters that all the English words share.
    english_hint: String,
    english_paths: Vec<String>,
    skip: Vec<String>,
    allow: Vec<Allowed>,
}

fn is_hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

/// The final consonant of the last syllable: 0 for none, 8 for the one that keeps "로".
fn final_consonant(word: &str) -> Option<u32> {
    let last = word.chars().next_back().filter(|c| is_hangul(*c))?;
    Some((u32::from(last) - 0xac00) % 28)
}

/// Returns the particle at the start of `rest` in the form that fits after `word`, and its length.
fn fitting_particle(word: &str, rest: &str) -> Option<(&'static str, usize)> {
    let last = final_consonant(word)?;
    for (closed, open) in PARTICLES {
        for form in [closed, open] {
            let Some(after) = rest.strip_prefix(form) else {
                continue;
            };
            let next = after.chars().next();
            // "로" also stands before another particle, as in "로는" and "로도".
            let ends = next
                .is_none_or(|c| !is_hangul(c) || (open == "로" && "는도서만부의써".contains(c)));
            if !ends {
                continue;
            }
            let takes_open = last == 0 || (open == "로" && last == 8);
            return Some((if takes_open { open } else { closed }, form.len()));
        }
    }
    None
}

/// The length of the bold marks, code marks, or link target right after a word.
fn closing_marks(rest: &str) -> usize {
    if rest.starts_with("](") {
        return rest.find(')').map_or(0, |end| end + 1);
    }
    ["**", "`"]
        .iter()
        .find(|mark| rest.starts_with(**mark))
        .map_or(0, |mark| mark.len())
}

impl Terms {
    fn parse(text: &str) -> Result<Self, String> {
        let json: Value =
            serde_json::from_str(text).map_err(|error| format!("{TERMS} is not JSON: {error}"))?;
        let word = |value: &Value, key: &str| {
            value[key]
                .as_str()
                .filter(|found| !found.is_empty())
                .map(String::from)
                .ok_or_else(|| format!("{TERMS}: an entry has no \"{key}\""))
        };
        let words = |value: &Value| -> Vec<String> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        };
        let pairs = |key: &str| -> Vec<(String, String)> {
            let mut found: Vec<_> = json[key]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(from, to)| Some((from.clone(), to.as_str()?.to_string())))
                .collect();
            found.sort_by_key(|(from, _)| std::cmp::Reverse(from.chars().count()));
            found
        };
        let mut concepts = Vec::new();
        for entry in json["concepts"].as_array().into_iter().flatten() {
            concepts.push(Concept {
                kind: word(entry, "type")?,
                ko: word(entry, "ko")?,
                en: word(entry, "en")?,
                former: words(&entry["former"]),
            });
        }
        let mut names = BTreeMap::new();
        for concept in &concepts {
            for name in [&concept.ko, &concept.en] {
                if let Some(other) = names.insert(name.clone(), &concept.kind) {
                    return Err(format!(
                        "{TERMS}: {other} and {} are both \"{name}\"",
                        concept.kind
                    ));
                }
            }
        }
        let mut korean: HashMap<char, Vec<(String, String)>> = HashMap::new();
        for (from, to) in pairs("korean") {
            if let Some(first) = from.chars().next() {
                korean.entry(first).or_default().push((from, to));
            }
        }
        let mut allow = Vec::new();
        for entry in json["allow"].as_array().into_iter().flatten() {
            word(entry, "reason")?;
            allow.push(Allowed {
                path: word(entry, "path")?,
                text: word(entry, "text")?,
            });
        }
        let name_keys = concepts
            .iter()
            .flat_map(|c| {
                [
                    (format!("{}: \"", c.kind), c.ko.clone()),
                    (format!("\"{}\" => \"", c.kind), c.ko.clone()),
                    (format!("\"{}\": \"", c.ko), c.en.clone()),
                ]
            })
            .collect();
        Ok(Self {
            concepts,
            name_keys,
            korean,
            english: pairs("english"),
            english_words: words(&json["english_words"]),
            english_hint: json["english_hint"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            english_paths: words(&json["english_paths"]),
            skip: json["skip"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(path, _)| path.clone())
                .collect(),
            allow,
        })
    }

    fn covers(&self, path: &str) -> bool {
        !self
            .skip
            .iter()
            .any(|start| path.starts_with(start.as_str()))
    }

    fn allows(&self, path: &str, line: &str) -> bool {
        self.allow
            .iter()
            .any(|a| a.path == path && line.contains(&a.text))
    }

    /// The longest phrase that starts at `rest`.
    fn phrase_at(&self, before: Option<char>, rest: &str) -> Option<&(String, String)> {
        let found = self
            .korean
            .get(&rest.chars().next()?)?
            .iter()
            .find(|(from, _)| rest.starts_with(from.as_str()))?;
        // "비인가 정책" and "승인가 결정" are other words.
        (!(found.0.starts_with("인가") && before.is_some_and(is_hangul))).then_some(found)
    }

    fn rewrite_korean(&self, line: &str) -> (String, Vec<String>) {
        let mut out = String::with_capacity(line.len());
        let mut found = Vec::new();
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if let Some((from, to)) = self.phrase_at(out.chars().next_back(), rest) {
                out.push_str(to);
                rest = &rest[from.len()..];
                // A phrase that stands for itself is an official name and stays, as in
                // "이벤트 바인딩".
                if from == to {
                    continue;
                }
                // Closing marks can stand between the word and its particle, as in "[word](page.md)을".
                let marks = closing_marks(rest);
                if marks > 0 && fitting_particle(to, &rest[marks..]).is_some() {
                    out.push_str(&rest[..marks]);
                    rest = &rest[marks..];
                }
                if let Some((particle, length)) = fitting_particle(to, rest) {
                    out.push_str(particle);
                    rest = &rest[length..];
                }
                found.push(from.clone());
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        (out, found)
    }

    /// Whether a person reads this quoted text and it still holds an English word from the list.
    /// Codes such as `config.drift` have no space and start with a small letter.
    fn is_hard_english(&self, text: &str) -> bool {
        let lower = text.to_ascii_lowercase();
        let mut words = lower
            .split(|c: char| !c.is_ascii_alphanumeric() && !"_-./".contains(c))
            .map(|word| word.trim_matches(['.', '-', '/']));
        (text.contains(' ') || text.starts_with(|c: char| c.is_ascii_uppercase()))
            && words.any(|word| self.english_words.iter().any(|hard| hard == word))
    }

    /// Rewrites the English text between quotes, and counts what had to go. A text before a colon is
    /// a key: often the exact words of a stored record, which stay as they are.
    fn rewrite_english(&self, line: &str) -> (String, usize) {
        let mut line = line.to_string();
        let mut found = 0;
        for quote in ['"', '`'] {
            let parts: Vec<&str> = line.split(quote).collect();
            let mut out = Vec::with_capacity(parts.len());
            for (index, part) in parts.iter().enumerate() {
                let is_text = index % 2 == 1;
                let is_key = parts
                    .get(index + 1)
                    .is_some_and(|next| next.starts_with(':'));
                let mut part = (*part).to_string();
                if is_text && !is_key && self.is_hard_english(&part) {
                    found += 1;
                    for (from, to) in &self.english {
                        part = part.replace(from.as_str(), to);
                    }
                }
                out.push(part);
            }
            line = out.join(&quote.to_string());
        }
        (line, found)
    }

    /// Gives a concept its name where a map from the type to a name, or from a name to its English,
    /// sets it.
    fn name_concepts(&self, line: &str) -> String {
        let mut line = line.to_string();
        for (key, name) in &self.name_keys {
            let Some(at) = line.find(key) else { continue };
            let start = at + key.len();
            let joined = line[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
            let Some(length) = line[start..].find('"') else {
                continue;
            };
            let value = &line[start..start + length];
            let is_name = !key.is_ascii() || value.chars().any(is_hangul);
            if !joined && is_name && value != name {
                line.replace_range(start..start + length, name);
            }
        }
        line
    }

    /// The new text of a file, and `line: word` for each word that had to go.
    fn rewrite(&self, path: &str, text: &str) -> (String, Vec<String>) {
        let english = self
            .english_paths
            .iter()
            .any(|start| path.starts_with(start.as_str()));
        let names = path.starts_with("console_rs/") && !path.starts_with("console_rs/tests/");
        let mut out = String::with_capacity(text.len());
        let mut found = Vec::new();
        for (index, line) in text.split_inclusive('\n').enumerate() {
            // Every phrase and every name holds Korean letters. The commit hook reads all files, so
            // a line without them must cost nothing.
            let plain = line.is_ascii();
            if plain && !(english && line.contains(self.english_hint.as_str()))
                || self.allows(path, line)
            {
                out.push_str(line);
                continue;
            }
            let (mut new, words) = self.rewrite_korean(line);
            found.extend(
                words
                    .into_iter()
                    .map(|word| format!("{}: {word}", index + 1)),
            );
            if english && new.contains(&self.english_hint) {
                let (plain, count) = self.rewrite_english(&new);
                found.extend((0..count).map(|_| format!("{}: a hard English word", index + 1)));
                new = plain;
            }
            if names && !plain {
                let named = self.name_concepts(&new);
                if named != new {
                    found.push(format!("{}: another name for a concept", index + 1));
                    new = named;
                }
            }
            out.push_str(&new);
        }
        (out, found)
    }

    fn concept_names_js(&self) -> String {
        let quote = |text: &str| Value::from(text).to_string();
        let mut out = format!(
            "// Written by `cargo run -p fdai-xtask -- plain-terms` from {TERMS}. Do not edit.\n\
             Object.assign(window.__FDAI_I18N_CATALOG__, {{\n"
        );
        for concept in &self.concepts {
            let _ = writeln!(out, "  {}: {},", quote(&concept.ko), quote(&concept.en));
        }
        out.push_str("});\n");
        out
    }

    /// What a concept was called before, so that the search on the ontology screen still finds it.
    fn former_names_js(&self) -> String {
        let quote = |text: &str| Value::from(text).to_string();
        let mut out = format!(
            "// Written by `cargo run -p fdai-xtask -- plain-terms` from {TERMS}. Do not edit.\n\
             const FORMER_NAMES = {{\n"
        );
        for concept in &self.concepts {
            let former: Vec<String> = concept.former.iter().map(|name| quote(name)).collect();
            let _ = writeln!(out, "  {}: [{}],", concept.kind, former.join(", "));
        }
        out.push_str("};\n");
        out
    }
}

fn load(root: &Path) -> Result<Terms, String> {
    let text = fs::read_to_string(root.join(TERMS))
        .map_err(|error| format!("{TERMS} could not be read: {error}"))?;
    Terms::parse(&text)
}

/// Every text file that the list covers. English documents only name the technical term.
fn covered_files(root: &Path, terms: &Terms) -> Result<Vec<(String, String)>, String> {
    Ok(list_git_tracked_files(root)?
        .into_iter()
        .filter(|path| {
            path != TERMS
                && ![CONCEPT_NAMES, FORMER_NAMES].contains(&path.as_str())
                && terms.covers(path)
        })
        .filter_map(|path| {
            fs::read_to_string(root.join(&path))
                .ok()
                .map(|text| (path, text))
        })
        .collect())
}

/// Runs the list over the files on all cores: the path, the old text, the new text, and the words.
fn rewrite_all(
    terms: &Terms,
    files: Vec<(String, String)>,
) -> Vec<(String, String, String, Vec<String>)> {
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let share = files.len().div_ceil(cores).max(1);
    std::thread::scope(|scope| {
        let runs: Vec<_> = files
            .chunks(share)
            .map(|part| {
                scope.spawn(move || {
                    let one = |(path, text): &(String, String)| {
                        let (new, found) = terms.rewrite(path, text);
                        (path.clone(), text.clone(), new, found)
                    };
                    part.iter()
                        .map(one)
                        .filter(|(_, old, new, found)| old != new || !found.is_empty())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        runs.into_iter()
            .flat_map(|run| run.join().expect("no file makes the check stop"))
            .collect()
    })
}

/// Rewrites the repository from the list and returns the number of changed files.
///
/// # Errors
///
/// Returns why the list or a file could not be read or written.
pub fn write_plain_terms(root: &Path) -> Result<usize, String> {
    let terms = load(root)?;
    let save = |path: &str, text: &str| {
        fs::write(root.join(path), text).map_err(|error| format!("{path}: {error}"))
    };
    let mut changed = 0;
    for (path, text, new, _) in rewrite_all(&terms, covered_files(root, &terms)?) {
        if new != text {
            save(&path, &new)?;
            changed += 1;
        }
    }
    save(CONCEPT_NAMES, &terms.concept_names_js())?;
    save(FORMER_NAMES, &terms.former_names_js())?;
    Ok(changed)
}

/// Fails when a screen, a message, or a Korean document holds a word that FDAI does not show.
///
/// # Errors
///
/// Returns the places of the words, or why the files could not be read.
pub fn check_plain_terms(root: &Path) -> Result<usize, String> {
    let terms = load(root)?;
    let files = covered_files(root, &terms)?;
    let checked = files.len();
    let mut places = Vec::new();
    for (path, _, _, found) in rewrite_all(&terms, files) {
        places.extend(found.into_iter().map(|place| format!("{path}:{place}")));
    }
    for (path, text) in [
        (CONCEPT_NAMES, terms.concept_names_js()),
        (FORMER_NAMES, terms.former_names_js()),
    ] {
        if fs::read_to_string(root.join(path)).ok() != Some(text) {
            places.push(format!("{path}: does not match {TERMS}"));
        }
    }
    if places.is_empty() {
        return Ok(checked);
    }
    let more = places.len().saturating_sub(SHOWN);
    let rest = if more == 0 {
        String::new()
    } else {
        format!("\n  and {more} more")
    };
    places.truncate(SHOWN);
    Err(format!(
        "FDAI does not show these words:\n  {}{rest}\nWrite the plain word from {TERMS}, or let \
         `cargo run -p fdai-xtask -- plain-terms` do it and read the sentences again.",
        places.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms() -> Terms {
        Terms::parse(
            r#"{
              "concepts": [{"type": "ReviewCase", "ko": "검토 건", "en": "Review", "former": ["검토 케이스"]}],
              "korean": {"드리프트": "달라진 설정", "드리프트 점검": "설정 점검", "인가 결정": "허용 여부 판단", "벤치마크": "시험 결과", "Pod 드리프트": "Pod 드리프트"},
              "english": {"Config drift": "Changed settings"},
              "english_words": ["drift"],
              "english_hint": "rift",
              "english_paths": ["console_rs/assets/"],
              "skip": {"eval/": "test questions"},
              "allow": [{"path": "a.rs", "text": "드리프트가 뭐야", "reason": "a question"}]
            }"#,
        )
        .expect("a valid list")
    }

    #[test]
    fn the_longest_phrase_wins_and_the_particle_follows_the_new_word() {
        for (old, new) in [
            ("드리프트 점검을 합니다", "설정 점검을 합니다"),
            (
                "드리프트가 있고 드리프트를 봅니다",
                "달라진 설정이 있고 달라진 설정을 봅니다",
            ),
            ("드리프트로는 모릅니다", "달라진 설정으로는 모릅니다"),
            ("[드리프트](a.md)를", "[달라진 설정](a.md)을"),
            ("**드리프트**가", "**달라진 설정**이"),
            ("드리프트라는 말", "달라진 설정이라는 말"),
            ("드리프트가격", "달라진 설정가격"),
            ("Pod 드리프트를 봅니다", "Pod 드리프트를 봅니다"),
            ("벤치마크를, 벤치마크로", "시험 결과를, 시험 결과로"),
            ("인가 결정은", "허용 여부 판단은"),
            ("비인가 결정은", "비인가 결정은"),
        ] {
            assert_eq!(terms().rewrite_korean(old).0, new, "{old}");
        }
    }

    #[test]
    fn a_rewritten_file_passes_the_check() {
        let old = "\"구성 드리프트\": \"Config drift\", // drift\n  ReviewCase: \"검토 케이스\",\n";
        let (new, found) = terms().rewrite("console_rs/assets/a.js", old);
        assert_eq!(
            new,
            "\"구성 달라진 설정\": \"Changed settings\", // drift\n  ReviewCase: \"검토 건\",\n"
        );
        assert_eq!(found.len(), 3);
        assert_eq!(
            terms().rewrite("console_rs/assets/a.js", &new),
            (new.clone(), Vec::new())
        );
    }

    #[test]
    fn codes_and_allowed_lines_stay() {
        for (path, line) in [
            (
                "console_rs/assets/a.js",
                "if (kind === \"drift\") return \"config.drift\";",
            ),
            ("a.rs", "\"드리프트가 뭐야?\","),
            ("docs/a.md", "\"Config drift\" in an English document"),
        ] {
            assert_eq!(terms().rewrite(path, line), (line.to_string(), Vec::new()));
        }
        assert!(!terms().covers("eval/questions.json"));
    }

    #[test]
    fn two_concepts_never_share_a_name() {
        let twice = r#"{"concepts": [
            {"type": "A", "ko": "기준", "en": "One"}, {"type": "B", "ko": "기준", "en": "Two"}]}"#;
        assert!(Terms::parse(twice).is_err());
    }
}
