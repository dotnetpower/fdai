// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a rule uses, as graph nodes: the action that fixes it, its policy, its signals and the
//! properties it reads. The controls of the advisory frameworks come from the same catalog.
//!
//! The chat, the coverage counts and the ontology screen read these nodes. Nodes of declarations
//! that a later catalog lacks stay stored and are marked as retired.
#![deny(clippy::all)]

use crate::catalog_types::{text, TypeGraph};
use fdai_contracts::digest::sha256_hex_raw;
use fdai_http_runtime::serde_json::{self, json, Map, Value};
use std::path::{Path, PathBuf};

const SIGNALS_FILE: &str = "rule-catalog/vocabulary/signal-types.yaml";
const SEMANTICS_FILE: &str = "rule-catalog/vocabulary/property-semantics.yaml";
const ACTIONS_DIR: &str = "rule-catalog/action-types";
const FRAMEWORK_FILES: [&str; 3] = [
    "rule-catalog/frameworks/azure-caf.yaml",
    "rule-catalog/frameworks/azure-waf.yaml",
    "rule-catalog/collected/wara-aprl/azure-wara.json",
];
/// The declarations of this module. One that the catalog no longer has is retired, never deleted.
pub(crate) const NODE_TYPES: [&str; 6] =
    ["ActionType", "PolicyArtifact", "SignalType", "Property", "Framework", "FrameworkControl"];
pub(crate) const LINK_TYPES: [&str; 6] = ["remediates", "triggered_by", "implemented_by_policy", "evaluates",
    "framework_contains_control", "action_applies_to_type"];

fn read(root: &Path, file: &str) -> Result<Value, String> {
    let raw = std::fs::read_to_string(root.join(file)).map_err(|err| format!("{file}: {err}"))?;
    if file.ends_with(".json") {
        return serde_json::from_str(&raw).map_err(|err| format!("{file}: {err}"));
    }
    crate::catalog_yaml::parse(&raw).map_err(|err| format!("{file}: {err}"))
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Leaves out what the source does not say, so that no reader takes an unknown value for a known one.
fn known(properties: Value) -> Value {
    let Value::Object(map) = properties else { return properties };
    Value::Object(map.into_iter().filter(|(_, value)| !value.is_null()).collect::<Map<_, _>>())
}

pub(crate) fn add(graph: &mut TypeGraph, root: &Path, rules: &[Value]) -> Result<(), String> {
    add_actions(graph, root)?;
    for signal in list(&read(root, SIGNALS_FILE)?["types"]) {
        let id = text(signal, "id").ok_or("a signal type has no id")?;
        let properties = json!({ "id": id, "description": signal["description"], "source": signal["source"],
            "dispatch_mode": signal["dispatch_mode"], "event_type_patterns": signal["event_type_patterns"] });
        graph.add_node("SignalType", id, known(properties))?;
    }
    let semantics = read(root, SEMANTICS_FILE)?;
    for rule in rules {
        let id = text(rule, "id").unwrap_or_default();
        if let Some(action) = text(rule, "remediates") {
            graph.add_link("remediates", id, action);
        }
        for signal in list(&rule["triggered_by"]).filter_map(Value::as_str) {
            graph.add_link("triggered_by", id, signal);
        }
        for property in list(&rule["evaluates"]).filter_map(Value::as_str) {
            if !graph.has(property) {
                graph.add_node("Property", property, property_of(graph, &semantics, property)?)?;
            }
            graph.add_link("evaluates", id, property);
        }
        if let Some(policy) = text(&rule["check_logic"], "reference") {
            if !graph.has(policy) {
                graph.add_node("PolicyArtifact", policy, policy_of(root, policy)?)?;
            }
            graph.add_link("implemented_by_policy", id, policy);
        }
    }
    FRAMEWORK_FILES.iter().try_for_each(|file| add_framework(graph, &read(root, file)?))
}

fn add_actions(graph: &mut TypeGraph, root: &Path) -> Result<(), String> {
    let folder = root.join(ACTIONS_DIR);
    let entries = std::fs::read_dir(&folder).map_err(|err| format!("{ACTIONS_DIR}: {err}"))?;
    let mut files: Vec<PathBuf> = entries.filter_map(|entry| Some(entry.ok()?.path())).collect();
    files.sort();
    for file in files.iter().filter(|file| file.extension().is_some_and(|end| end == "yaml")) {
        let name = file.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let action = read(root, &format!("{ACTIONS_DIR}/{name}"))?;
        let id = text(&action, "name").ok_or_else(|| format!("{name} has no action name"))?;
        let properties = json!({ "id": id, "version": action["version"], "category": action["category"],
            "operation": action["operation"] });
        graph.add_node("ActionType", id, properties)?;
        // The program knows what it can change, so the link never promises more than this release does.
        for provider in fdai_agents::change::targets(id) {
            let types = match provider {
                fdai_agents::workload::DEPLOYMENT => vec![String::from("kubernetes.deployment")],
                provider => graph.types_of_provider(provider),
            };
            if types.is_empty() {
                return Err(format!("{id} changes {provider}, and no resource type is declared for it"));
            }
            types.iter().for_each(|kind| graph.add_link("action_applies_to_type", id, kind));
        }
    }
    Ok(())
}

/// `property.<resource type>.<path>`. Both parts contain dots, so the longest declared type wins.
fn property_of(graph: &TypeGraph, semantics: &Value, id: &str) -> Result<Value, String> {
    let undeclared = || format!("{id} names no declared resource type");
    let rest = id.strip_prefix("property.").ok_or_else(undeclared)?;
    let (resource_type, path) = rest
        .match_indices('.')
        .map(|(at, _)| (&rest[..at], &rest[at + 1..]))
        .filter(|(kind, _)| graph.is_resource_type(kind))
        .last()
        .ok_or_else(undeclared)?;
    let meaning = list(&semantics["semantics"]).find(|semantic| {
        list(&semantic["equivalent_provider_paths"])
            .any(|same| same["resource_type"] == resource_type && same["path"] == path)
    });
    let mut properties = json!({ "id": id, "resource_type": resource_type, "path": path });
    if let Some(meaning) = meaning {
        for (ours, theirs) in [
            ("semantic_id", "semantic_id"),
            ("value_type", "value_type"),
            ("canonical_unit", "canonical_unit"),
            ("enum_values", "enum_values"),
            ("range", "range"),
            ("normalization_rule", "normalization_rule"),
            ("authority_policy", "authority"),
            ("freshness_policy", "freshness"),
            ("equivalent_provider_paths", "equivalent_provider_paths"),
        ] {
            properties[ours] = meaning[theirs].clone();
        }
        properties["normalized_equivalence"] = json!(true);
        properties["semantic_registry_version"] = semantics["version"].clone();
        properties["semantic_registry_digest"] = semantics["provenance"]["content_hash"].clone();
    }
    Ok(known(properties))
}

/// A policy describes itself in the `METADATA` comment at its top.
fn policy_of(root: &Path, reference: &str) -> Result<Value, String> {
    let raw = std::fs::read_to_string(root.join(reference)).map_err(|err| format!("{reference}: {err}"))?;
    let comment: Vec<&str> = raw
        .lines()
        .skip_while(|line| line.trim() != "# METADATA")
        .skip(1)
        .map_while(|line| line.strip_prefix('#'))
        .map(|line| line.strip_prefix(' ').unwrap_or(line))
        .collect();
    let about = match comment.is_empty() {
        true => Value::Null,
        false => crate::catalog_yaml::parse(&comment.join("\n")).map_err(|err| format!("{reference}: {err}"))?,
    };
    let package = raw.lines().find_map(|line| line.strip_prefix("package ")).map(str::trim);
    let package = package.ok_or_else(|| format!("{reference} has no package"))?;
    Ok(known(json!({
        "id": reference,
        "reference": reference,
        "package": package,
        "title": text(&about, "title").unwrap_or(package),
        "description": text(&about, "description").unwrap_or_default(),
        "content_digest": sha256_hex_raw(raw.as_bytes()),
        "decision_path": format!("data.{package}.deny"),
    })))
}

fn add_framework(graph: &mut TypeGraph, framework: &Value) -> Result<(), String> {
    let name = text(framework, "id").ok_or("a framework has no id")?;
    let version = text(framework, "version").ok_or_else(|| format!("{name} has no version"))?;
    let id = format!("framework:{name}@{version}");
    let properties = json!({ "id": id, "version": version, "name": framework["name"], "scope": framework["scope"],
        "advisory": framework["advisory"], "completeness_scope": framework["completeness_scope"] });
    graph.add_node("Framework", &id, properties)?;
    // One framework names the source of each control, and the others name it once for a whole area.
    let of_areas = list(&framework["areas"]).flat_map(|area| list(&area["controls"]).map(move |control| (area, control)));
    for (area, control) in list(&framework["controls"]).map(|control| (control, control)).chain(of_areas) {
        let control_id = text(control, "id").ok_or_else(|| format!("{name} has a control without id"))?;
        let node = format!("framework-control:{name}:{control_id}@{version}");
        let (assessed, whole_area) = (&control["wara"], !std::ptr::eq(area, control));
        let area_name = if whole_area { &area["id"] } else { &control["area"] };
        let properties = json!({
            "id": node, "framework_id": name, "control_id": control_id,
            "area": area_name.as_str().unwrap_or("methodology"),
            "title": control["title"], "mapping_status": control["mapping_status"],
            "best_practice_ref": control["best_practice_ref"],
            "source_url": area["source_url"], "source_version": area["source_version"],
            "resolved_ref": area["resolved_ref"],
            "recommendation_control": assessed["control"], "recommendation_impact": assessed["impact"],
            "resource_type": assessed["resource_type"], "metadata_state": assessed["state"],
            "product_group_verified": assessed["product_group_verified"],
            "automation_available": assessed["automation_available"], "tags": assessed["tags"],
            "potential_benefits": assessed["potential_benefits"], "query_digest": assessed["query_digest"],
        });
        graph.add_node("FrameworkControl", &node, known(properties))?;
        graph.add_link("framework_contains_control", &id, &node);
    }
    Ok(())
}
