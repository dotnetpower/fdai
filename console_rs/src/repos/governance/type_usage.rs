// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which declared object and link types FDAI writes today.

use fdai_http_runtime::serde_json::{self, Value};
use std::sync::LazyLock;

static USAGE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../config/ontology-type-usage.json")).unwrap_or_default()
});

/// The whole list: `object_types` with `stored`, `own_table` and `unused`, and `link_types` with `stored`.
pub(crate) fn all() -> Value {
    USAGE.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn names(list: &Value) -> BTreeSet<String> {
        list.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
    }

    fn declared(folder: &str) -> BTreeSet<String> {
        std::fs::read_dir(root().join("rule-catalog/vocabulary").join(folder))
            .expect("folder")
            .filter_map(|file| std::fs::read_to_string(file.ok()?.path()).ok())
            .filter_map(|text| Some(text.lines().find_map(|line| line.strip_prefix("name:"))?.trim().trim_matches(['"', '\'']).to_string()))
            .collect()
    }

    /// The text of every program without its tests.
    fn programs() -> Vec<String> {
        let mut folders: Vec<PathBuf> =
            ["services_rs", "crates", "console_rs/src"].iter().map(|folder| root().join(folder)).collect();
        let mut texts = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("folder").flatten() {
                let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
                if path.is_dir() {
                    if name != "tests" && name != "target" {
                        folders.push(path);
                    }
                } else if name.ends_with(".rs") && !name.contains("test") && name != "type_usage.rs" {
                    let text = std::fs::read_to_string(&path).expect("program");
                    texts.push(text.split("#[cfg(test)]\nmod ").next().unwrap_or_default().to_string());
                }
            }
        }
        texts
    }

    #[test]
    fn every_declared_type_says_whether_it_is_written() {
        let objects = &USAGE["object_types"];
        let own: BTreeSet<String> = objects["own_table"].as_object().expect("own tables").keys().cloned().collect();
        let (stored, unused) = (names(&objects["stored"]), names(&objects["unused"]));
        assert_eq!(stored.len() + own.len() + unused.len(), declared("object-types").len(), "a type stands twice or is missing");
        let all: BTreeSet<String> = stored.union(&own).chain(&unused).cloned().collect();
        assert_eq!(all, declared("object-types"));
        assert!(names(&USAGE["link_types"]["stored"]).is_subset(&declared("link-types")));
    }

    #[test]
    fn what_is_called_written_has_a_program_that_writes_it() {
        let programs = programs();
        let writes_graph = |text: &&String| {
            ["INTO ontology_resource", "INTO ontology_link", "add_node(", "ontology_link"].iter().any(|word| text.contains(word))
        };
        let objects = &USAGE["object_types"];
        let missing: Vec<String> = names(&objects["stored"])
            .into_iter()
            .chain(names(&USAGE["link_types"]["stored"]))
            .filter(|name| {
                let quoted = [format!("\"{name}\""), format!("'{name}'"), format!("\"{name}\\")];
                !programs.iter().filter(writes_graph).any(|text| quoted.iter().any(|word| text.contains(word)))
            })
            .collect();
        assert!(missing.is_empty(), "no program writes {missing:?}");
        for (name, table) in objects["own_table"].as_object().expect("own tables") {
            let table = table.as_str().expect("table");
            let writes = [format!("INSERT INTO {table} "), format!("INSERT INTO {table}("), format!("UPDATE {table} ")];
            assert!(programs.iter().any(|text| writes.iter().any(|word| text.contains(word))), "{name}: nothing writes {table}");
        }
    }
}
