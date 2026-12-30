// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The documents describe the registry for people. These tests fail when the two differ.
#![allow(clippy::expect_used, clippy::panic)]

use fdai_agents::{Layer, SPECS};
use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repository().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The cells of the table row that starts with `first` and has `cells` cells.
fn row(text: &str, first: &str, cells: usize) -> Vec<String> {
    let rows = text.lines().filter(|line| line.starts_with('|')).map(|line| {
        line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect::<Vec<_>>()
    });
    let mut found = rows.filter(|row| row.len() == cells && row[0] == first);
    found.next().unwrap_or_else(|| panic!("no row for {first}"))
}

fn sorted<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = names.into_iter().map(|name| name.trim().to_string()).collect();
    names.sort();
    names
}

fn listed(cell: &str) -> Vec<String> {
    sorted(cell.split(',').map(|name| name.trim().trim_matches('`')))
}

/// `object.action-run` is the topic of the object type `ActionRun`.
fn object_type(topic: &str) -> String {
    let words = topic.trim_start_matches("object.").split('-');
    words.map(|word| word[..1].to_uppercase() + &word[1..]).collect()
}

#[test]
fn the_design_documents_list_the_real_agents_and_topics() {
    for path in ["docs/roadmap/agents/agent-pantheon.md", "docs/roadmap/agents/agent-pantheon-ko.md"] {
        let text = read(path);
        for spec in SPECS {
            let entry = row(&text, spec.name.as_str(), 6);
            let layer = match spec.layer {
                Layer::Domain => "1",
                Layer::Pipeline => "2",
                Layer::Governance => "3",
            };
            assert_eq!(entry[2], layer, "{path}: layer of {}", spec.name);
            let owned: Vec<String> = spec.owns.iter().map(|topic| object_type(topic)).collect();
            assert_eq!(listed(&entry[3]), sorted(owned.iter().map(String::as_str)), "{path}: {}", spec.name);
            for topic in spec.owns {
                let entry = row(&text, topic, 3);
                assert_eq!(entry[1], spec.name.as_str(), "{path}: {topic}");
                let readers = SPECS.iter().filter(|other| other.subscribes.contains(topic));
                assert_eq!(listed(&entry[2]), sorted(readers.map(|other| other.name.as_str())), "{path}: {topic}");
            }
        }
    }
}

#[test]
fn the_change_rules_list_the_real_agents_and_topics() {
    let text = read(".github/instructions/agent-pantheon.instructions.md");
    for spec in SPECS {
        let entry = row(&text, &format!("**{}**", spec.name), 8);
        assert_eq!(entry[2], format!("{:?}", spec.layer).to_lowercase(), "{}", spec.name);
        assert_eq!(listed(&entry[4]), sorted(spec.owns.iter().copied()), "{}", spec.name);
        if !spec.subscribes.is_empty() {
            assert_eq!(listed(&entry[5]), sorted(spec.subscribes.iter().copied()), "{}", spec.name);
        }
    }
}

#[test]
fn every_constitution_reference_exists_and_implemented_needs_a_test() {
    let register: serde_json::Value =
        serde_json::from_str(&read("config/constitution-traceability.json")).expect("JSON");
    let requirements = register["requirements"].as_array().expect("requirements");
    assert_eq!(requirements.len(), 10);
    for requirement in requirements {
        let id = requirement["id"].as_str().expect("id");
        for field in ["owner_docs", "implementation", "schemas", "tests", "runtime_evidence"] {
            for path in requirement[field].as_array().expect("list") {
                let path = path.as_str().expect("path");
                assert!(repository().join(path).exists(), "{id}: {field}: {path} does not exist");
            }
        }
        let has = |field: &str| requirement[field].as_array().is_some_and(|list| !list.is_empty());
        if requirement["status"] == "implemented" {
            assert!(has("implementation") && has("tests"), "{id} has no evidence");
        } else {
            assert!(requirement["gap"].is_string(), "{id} does not say what is missing");
        }
    }
}
