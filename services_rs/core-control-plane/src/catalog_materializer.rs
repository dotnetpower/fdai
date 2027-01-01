// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Authoritative Repository Catalog Materializer for PostgreSQL `state_kv`.
//!
//! Reads canonical immutable declarations directly from `FDAI_REPO_ROOT` (`rule-catalog/`,
//! `config/agent-stewardship.yaml`, `policies/`) with zero Python/Node dependencies and
//! atomically upserts deterministic JSON projections into PostgreSQL `state_kv` so any fresh
//! Azure subscription gets full operational rules, framework catalogs, workflows, action types,
//! stewardship coverage, and ontology catalog parity on first boot.

#![deny(clippy::all)]

use fdai_contracts::digest::{sha256_hex_raw, sha256_prefixed_hex};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const RULE_LIST_KEY: &str = "operator-projection:workflow:rule.list";
pub const BEST_PRACTICE_LIST_KEY: &str = "operator-projection:workflow:best-practice.list";
pub const WARA_LIST_KEY: &str = "operator-projection:workflow:wara.list";
pub const MCSB_LIST_KEY: &str = "operator-projection:workflow:mcsb.list";
pub const MCSB_ASSESSMENT_LIST_KEY: &str = "operator-projection:workflow:mcsb-assessment.list";
pub const CAF_LIST_KEY: &str = "operator-projection:workflow:caf.list";
pub const ACTION_TYPE_LIST_KEY: &str = fdai_agents::promotion::ACTION_TYPES_KEY;
pub const WORKFLOW_CATALOG_KEY: &str = "operator-projection:workflow:workflow.catalog";
pub const STEWARDSHIP_KEY: &str = "operator-projection:operations:stewardship.coverage";
pub const CAPABILITY_LIST_KEY: &str = "operator-projection:operations:capabilities";

const MAX_YAML_BYTES: u64 = 4 * 1024 * 1024;
const MAX_JSON_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILES_WALK: usize = 20_000;

/// Spelled as in `config/agent-stewardship.yaml`, which is looked up by these names.
const PANTHEON_AGENTS: [&str; 15] = [
    "Odin", "Heimdall", "Huginn", "Muninn", "Mimir", "Forseti", "Freyr", "Var", "Thor", "Saga",
    "Bragi", "Njord", "Vidar", "Loki", "Norns",
];

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct CatalogMaterializeReceipt {
    pub rules_count: usize,
    pub curated_rules_count: usize,
    pub collected_rules_count: usize,
    pub best_practices_count: usize,
    pub wara_count: usize,
    pub mcsb_controls_count: usize,
    pub caf_count: usize,
    pub action_types_count: usize,
    pub workflows_count: usize,
    pub workflow_definitions_seeded: usize,
    pub capabilities_count: usize,
    pub stewardship_agents_count: usize,
    pub ontology_object_types: usize,
    pub ontology_link_types: usize,
    pub rule_nodes_synced: usize,
    pub catalog_documents_seeded: usize,
    pub keys_written: usize,
    pub catalog_digest: String,
    /// Parts that could not be stored. The next start retries while this is not empty.
    pub failures: Vec<String>,
}

#[must_use]
pub fn resolve_repo_root() -> PathBuf {
    if let Ok(raw) = std::env::var("FDAI_REPO_ROOT") {
        let p = PathBuf::from(raw.trim());
        if p.join("rule-catalog").is_dir() {
            return p;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors() {
            if anc.join("rule-catalog").is_dir() {
                return anc.to_path_buf();
            }
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo) = manifest.parent().and_then(Path::parent) {
        if repo.join("rule-catalog").is_dir() {
            return repo.to_path_buf();
        }
    }
    PathBuf::from(".")
}

fn fnv1a_hex_revision(bytes: &[u8]) -> String {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0xaf63_dc4c_8601_ec8c;
    for (i, &b) in bytes.iter().enumerate() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 ^= u64::from(b).wrapping_add((i as u64) & 0xff);
        h2 = h2.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("fnv1a128:{h1:016x}{h2:016x}")
}

/// Read one catalog file. A file that cannot be read or parsed is reported and left out, so one
/// broken declaration never hides the rest.
fn load_yaml_document(path: &Path) -> Option<(String, Value)> {
    let result = fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|raw| crate::catalog_yaml::parse(&raw).map(|doc| (raw, doc)));
    match result {
        Ok(loaded) => Some(loaded),
        Err(err) => {
            eprintln!("CATALOG_FILE_SKIPPED {}: {err}", path.display());
            None
        }
    }
}

fn collect_yaml_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() || out.len() >= MAX_FILES_WALK {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if out.len() >= MAX_FILES_WALK {
            break;
        }
        if path.is_dir() {
            collect_yaml_files_recursive(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
        {
            out.push(path);
        }
    }
}

fn humanize_rule_id(rule_id: &str) -> String {
    let tail = rule_id.rsplit('.').next().unwrap_or(rule_id);
    tail.split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), cs.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

/// Rule files that `build_rule_list_projection` must turn into curated rules.
pub(crate) fn count_curated_rule_files(repo_root: &Path) -> usize {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/catalog"), &mut files);
    files.len()
}

pub(crate) fn build_rule_list_projection(repo_root: &Path) -> (Value, usize, usize) {
    let catalog_root = repo_root.join("rule-catalog");
    let mut curated_files = Vec::new();
    collect_yaml_files_recursive(&catalog_root.join("catalog"), &mut curated_files);

    let mut collected_files = Vec::new();
    for sub in ["azure-builtin", "kube-bench", "azure-monitor", "azure-arg"] {
        collect_yaml_files_recursive(
            &catalog_root.join("collected").join(sub),
            &mut collected_files,
        );
    }

    let mut by_id: BTreeMap<String, (Value, Value, bool)> = BTreeMap::new();
    for (is_curated, files) in [(true, curated_files), (false, collected_files)] {
        let origin = if is_curated { "active" } else { "collected" };
        for path in files {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.len() > MAX_YAML_BYTES {
                continue;
            }
            let Some((_, doc)) = load_yaml_document(&path) else {
                continue;
            };
            let id = str_field(&doc, "id");
            if id.is_empty() {
                continue;
            }
            let version = {
                let v = str_field(&doc, "version");
                if v.is_empty() {
                    String::from("1.0.0")
                } else {
                    v
                }
            };
            let source = {
                let s = str_field(&doc, "source");
                if s.is_empty() {
                    String::from("fdai")
                } else {
                    s
                }
            };
            let severity = {
                let s = str_field(&doc, "severity");
                if s.is_empty() {
                    String::from("medium")
                } else {
                    s
                }
            };
            let category = {
                let c = str_field(&doc, "category");
                if c.is_empty() {
                    String::from("security")
                } else {
                    c
                }
            };
            let resource_type = str_field(&doc, "resource_type");
            let remediates = str_field(&doc, "remediates");
            let params = doc.get("parameters").cloned().unwrap_or(Value::Null);
            let provenance = doc.get("provenance").cloned().unwrap_or_else(|| json!({}));
            let check_logic = doc.get("check_logic").cloned().unwrap_or_else(|| json!({}));
            let remediation = doc.get("remediation").cloned().unwrap_or_else(|| json!({}));

            // Extract human title/description from parameters or explanation or rule ID
            let title = doc
                .pointer("/explanation/title")
                .and_then(Value::as_str)
                .or_else(|| {
                    params
                        .get("azure_policy_display_name")
                        .and_then(Value::as_str)
                })
                .or_else(|| params.get("display_name").and_then(Value::as_str))
                .or_else(|| params.get("title").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| humanize_rule_id(&id));
            let description = doc
                .pointer("/explanation/description")
                .and_then(Value::as_str)
                .or_else(|| {
                    params
                        .get("azure_policy_description")
                        .and_then(Value::as_str)
                })
                .or_else(|| params.get("kube_bench_audit").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| title.clone());

            let applies_to_list: Vec<Value> = match doc.get("applies_to") {
                Some(Value::Array(arr)) if !arr.is_empty() => arr.clone(),
                _ if !resource_type.is_empty() => vec![Value::String(resource_type.clone())],
                _ => Vec::new(),
            };

            let check_ref = check_logic
                .get("reference")
                .and_then(Value::as_str)
                .unwrap_or("");
            let check_logic_body =
                if check_ref.starts_with("policies/") && check_ref.ends_with(".rego") {
                    fs::read_to_string(repo_root.join(check_ref)).unwrap_or_default()
                } else {
                    String::new()
                };

            let brief = json!({
                "id": id,
                "origin": origin,
                "source": source,
                "version": version,
                "category": category,
                "severity": severity,
                "resource_type": resource_type,
                "parameters": params,
                "provenance": provenance,
                "remediates": remediates,
                "triggered_by": doc.get("triggered_by").cloned().unwrap_or(Value::Null),
                "evaluates": doc.get("evaluates").cloned().unwrap_or(Value::Null),
                "action_parameters": if remediates.is_empty() { Value::Null } else { params.clone() },
                "check_logic": check_logic,
                "remediation": remediation,
            });
            let detail = json!({
                "id": id,
                "rule_id": id,
                "origin": origin,
                "source": source,
                "version": version,
                "category": category,
                "severity": severity,
                "resource_type": resource_type,
                "applies_to": { "resource_types": applies_to_list },
                "parameters": params,
                "provenance": provenance,
                "remediates": remediates,
                "check_logic": check_logic,
                "check_logic_body": check_logic_body,
                "remediation": remediation,
                "explanation": {
                    "title": title,
                    "description": description,
                    "details": {
                        "title_ko": "",
                        "description_ko": "",
                        "remediation_action": remediates,
                    }
                }
            });
            by_id.insert(id, (brief, detail, is_curated));
        }
    }

    let mut rules_arr = Vec::with_capacity(by_id.len());
    let mut details_map = Map::with_capacity(by_id.len());
    let mut curated_cnt = 0_usize;
    let mut collected_cnt = 0_usize;
    for (id, (brief, detail, is_curated)) in by_id {
        if is_curated {
            curated_cnt += 1;
        } else {
            collected_cnt += 1;
        }
        rules_arr.push(brief);
        details_map.insert(id, detail);
    }
    let doc = json!({
        "rules": rules_arr,
        "details": details_map,
    });
    (doc, curated_cnt, collected_cnt)
}

pub(crate) fn build_best_practice_projection(repo_root: &Path) -> (Value, usize) {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/best-practices"), &mut files);
    let mut controls = Vec::new();
    for path in files {
        let Some((_, doc)) = load_yaml_document(&path) else {
            continue;
        };
        let id = str_field(&doc, "id");
        if id.is_empty() {
            continue;
        }
        let pillar = id.split('.').nth(1).unwrap_or("operational-excellence");
        let framework = {
            let f = str_field(&doc, "framework");
            if f.is_empty() {
                String::from("azure-waf")
            } else {
                f
            }
        };
        controls.push(json!({
            "id": id,
            "control_id": str_field(&doc, "control_id"),
            "title": str_field(&doc, "title"),
            "rationale": str_field(&doc, "rationale"),
            "framework": framework,
            "pillar": pillar,
            "category": str_field(&doc, "category"),
            "severity": str_field(&doc, "severity"),
            "version": str_field(&doc, "version"),
            "status": "active",
            "owner": "mimir",
            "source_url": doc.pointer("/provenance/source_url").and_then(Value::as_str).unwrap_or(""),
        }));
    }
    let count = controls.len();
    let doc = json!({
        "framework_id": "azure-waf",
        "framework_version": "2026-08-31",
        "evaluation_source": "repository-catalog",
        "controls": controls,
    });
    (doc, count)
}

pub(crate) fn build_wara_projection(repo_root: &Path) -> (Value, usize) {
    let wara_path = repo_root.join("rule-catalog/collected/wara-aprl/azure-wara.json");
    let mut controls = Vec::new();
    let mut inventory = json!({});
    let mut source_rev = String::new();
    if let Ok(meta) = fs::metadata(&wara_path) {
        if meta.len() <= MAX_JSON_BYTES {
            if let Ok(raw) = fs::read_to_string(&wara_path) {
                if let Ok(doc) = fdai_http_runtime::serde_json::from_str::<Value>(&raw) {
                    if let Some(inv) = doc.get("inventory") {
                        inventory = inv.clone();
                    }
                    source_rev = doc
                        .pointer("/sources/0/resolved_ref")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(areas) = doc.get("areas").and_then(Value::as_array) {
                        for area in areas {
                            let area_id = area.get("id").and_then(Value::as_str).unwrap_or("");
                            let area_url =
                                area.get("source_url").and_then(Value::as_str).unwrap_or("");
                            if let Some(arr) = area.get("controls").and_then(Value::as_array) {
                                for c in arr {
                                    // The source keeps retired recommendations for its history.
                                    if c.pointer("/wara/state").and_then(Value::as_str)
                                        == Some("Disabled")
                                    {
                                        continue;
                                    }
                                    let mut obj = c.as_object().cloned().unwrap_or_default();
                                    obj.entry(String::from("area"))
                                        .or_insert_with(|| Value::String(area_id.to_string()));
                                    obj.entry(String::from("source_url"))
                                        .or_insert_with(|| Value::String(area_url.to_string()));
                                    controls.push(Value::Object(obj));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let count = controls.len();
    let doc = json!({
        "controls": controls,
        "inventory": inventory,
        "source_revision": source_rev,
        "evaluation_source": "repository-catalog",
    });
    (doc, count)
}

pub(crate) fn build_mcsb_projections(repo_root: &Path) -> (Value, Value, usize) {
    let mut catalogs = Vec::new();
    let mut assess_controls = Vec::new();
    for ver in ["v1", "v2-preview"] {
        let p = repo_root.join(format!("rule-catalog/compliance/mcsb/{ver}/controls.yaml"));
        let Some((_, doc)) = load_yaml_document(&p) else {
            continue;
        };
        let controls = doc
            .get("controls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if ver == "v1" {
            for c in &controls {
                let cid = str_field(c, "id");
                let domain = str_field(c, "domain");
                let title = str_field(c, "title");
                assess_controls.push(json!({
                    "control_id": cid,
                    "id": cid,
                    "area": domain,
                    "title": title,
                    "severity": "high",
                    "enablement": "automated",
                    "owner_slot": "heimdall",
                    "profile_id": "mcsb-v1",
                }));
            }
        }
        catalogs.push(json!({
            "benchmark": format!("mcsb-{ver}"),
            "benchmark_version": ver,
            "title": str_field(&doc, "title"),
            "controls": controls,
        }));
    }
    let count = assess_controls.len();
    let mcsb_doc = json!({
        "catalogs": catalogs,
        "evaluation_source": "catalog-crosswalk",
    });
    let assess_doc = json!({
        "framework_id": "azure-mcsb",
        "framework_version": "2026-07-29",
        "evaluation_source": "repository-catalog",
        "controls": assess_controls,
    });
    (mcsb_doc, assess_doc, count)
}

pub(crate) fn build_caf_projection(repo_root: &Path) -> (Value, usize) {
    let p = repo_root.join("rule-catalog/frameworks/azure-caf.yaml");
    let mut controls = Vec::new();
    if let Some((_, doc)) = load_yaml_document(&p) {
        if let Some(arr) = doc.get("controls").and_then(Value::as_array) {
            for c in arr {
                controls.push(c.clone());
            }
        }
    }
    let count = controls.len();
    let doc = json!({
        "framework_id": "azure-caf",
        "framework_version": "2026-08-31",
        "evaluation_source": "repository-catalog",
        "controls": controls,
    });
    (doc, count)
}

pub(crate) fn build_action_types(repo_root: &Path) -> (Value, usize) {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/action-types"), &mut files);
    let mut action_types = Vec::new();
    for path in files {
        let Some((_, doc)) = load_yaml_document(&path) else {
            continue;
        };
        let name = str_field(&doc, "name");
        if name.is_empty() {
            continue;
        }
        let targets = fdai_agents::change::targets(&name);
        let default_mode = {
            let m = str_field(&doc, "default_mode");
            if m.is_empty() {
                String::from("shadow")
            } else {
                m
            }
        };
        action_types.push(json!({
            "name": name,
            "version": str_field(&doc, "version"),
            "operation": str_field(&doc, "operation"),
            "category": name.split('.').next().unwrap_or("ops"),
            "default_mode": default_mode,
            "irreversible": doc.get("irreversible").and_then(Value::as_bool).unwrap_or(false),
            // What the executor of this release can do, and not what the declaration promises.
            "support": if targets.is_empty() { "not_executable" } else { "executable" },
            "provider_types": targets,
            // Where somebody saw the change work on Azure.
            "proven_types": fdai_agents::proof::proven_types(&name),
            // What happens to an action that this release cannot carry out.
            "outlook": fdai_agents::outlook::of(&name),
            "rollback_contract": str_field(&doc, "rollback_contract"),
            // Thor and the isolated executor read their limits from these declarations.
            "stop_conditions": doc.get("stop_conditions").cloned().unwrap_or(Value::Null),
            // What a request may carry. Thor and the console check it before anything runs.
            "argument_schema": doc.get("argument_schema").cloned().unwrap_or(Value::Null),
            // The risk table asks whether the change touches data.
            "interfaces": doc.get("interfaces").cloned().unwrap_or(Value::Null),
            "blast_radius": doc.get("blast_radius").cloned().unwrap_or(Value::Null),
            "preconditions": doc.get("preconditions").cloned().unwrap_or(Value::Null),
            "t0_max_autonomy": doc.pointer("/ceiling_by_tier/t0/max_autonomy").cloned().unwrap_or(Value::Null),
            "t1_max_autonomy": doc.pointer("/ceiling_by_tier/t1/max_autonomy").cloned().unwrap_or(Value::Null),
            "min_shadow_samples": doc.pointer("/promotion_gate/min_samples").cloned().unwrap_or(Value::Null),
            "min_accuracy": doc.pointer("/promotion_gate/min_accuracy").cloned().unwrap_or(Value::Null),
            "min_shadow_days": doc.pointer("/promotion_gate/min_shadow_days").cloned().unwrap_or(Value::Null),
            "description": str_field(&doc, "description"),
        }));
    }
    let count = action_types.len();
    let at_doc = json!({
        "count": count,
        "action_types": action_types,
    });
    (at_doc, count)
}

pub(crate) fn build_workflow_catalog(repo_root: &Path) -> (Value, usize) {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/workflows"), &mut files);
    let mut workflows = Vec::new();
    for path in files {
        let Some((raw, doc)) = load_yaml_document(&path) else {
            continue;
        };
        let name = str_field(&doc, "name");
        if name.is_empty() {
            continue;
        }
        let steps = doc
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        workflows.push(json!({
            "name": name,
            "version": str_field(&doc, "version"),
            "description": str_field(&doc, "description"),
            "default_mode": str_field(&doc, "default_mode"),
            "trigger": doc.get("trigger").cloned().unwrap_or_else(|| json!({})),
            "promotion_gate": doc.get("promotion_gate").cloned().unwrap_or_else(|| json!({})),
            "step_count": steps.len(),
            "steps": steps,
            "yaml": raw,
        }));
    }
    let count = workflows.len();
    let doc = json!({
        "count": count,
        "workflows": workflows,
    });
    (doc, count)
}

/// The people or groups of an agent entry, without the all-zero ids of an unconfigured map.
fn assigned_steward_count(entry: &Value) -> usize {
    entry.get("stewards").and_then(Value::as_array).map_or(0, |stewards| {
        stewards
            .iter()
            .filter_map(|s| s.get("id").and_then(Value::as_str))
            .filter(|id| !id.trim().is_empty() && !id.trim().starts_with("00000000-0000-0000-0000-"))
            .count()
    })
}

/// What is wrong with the assignments of one agent, or `None`.
fn stewardship_finding(agent: &str, entry: &Value) -> Option<Value> {
    let (code, message) = match assigned_steward_count(entry) {
        0 if entry.get("accept_autonomous").is_some() => return None,
        0 => ("missing_steward", "No person or group is assigned to this agent."),
        1 => ("backup_missing", "Only one person or group is assigned to this agent."),
        _ => return None,
    };
    Some(json!({ "agent": agent, "code": code, "severity": "warn", "message": message }))
}

pub(crate) fn build_stewardship_projection(repo_root: &Path) -> (Value, usize) {
    let cfg_path = repo_root.join("config/agent-stewardship.yaml");
    let parsed = load_yaml_document(&cfg_path).map_or(Value::Null, |(_, doc)| doc);
    let root = parsed.get("stewardship").unwrap_or(&parsed);

    let env_maintainers: Vec<String> = fdai_contracts::runtime_settings::var("FDAI_MAINTAINERS")
        .ok()
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let maintainers: Vec<Value> = if !env_maintainers.is_empty() {
        env_maintainers
            .iter()
            .map(|oid| json!({ "oid": oid, "source": "env" }))
            .collect()
    } else {
        root.get("maintainers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };

    let mut agents_map = Map::new();
    let mut autonomous_agents = Vec::new();
    let mut findings = Vec::new();
    let agents_yaml = root.get("agents").and_then(Value::as_object);
    for agent in PANTHEON_AGENTS {
        let env_key = format!("FDAI_STEWARD_{}", agent.to_ascii_uppercase());
        let env_stewards: Vec<Value> = std::env::var(&env_key)
            .ok()
            .map(|s| {
                s.split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|tok| {
                        let (kind, oid) = tok.split_once(':').unwrap_or(("user", tok));
                        json!({ "kind": kind, "id": oid.trim(), "oid": oid.trim() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let entry = if !env_stewards.is_empty() {
            json!({
                "agent": agent,
                "primary": env_stewards.first().cloned().unwrap_or(Value::Null),
                "secondary": env_stewards.get(1).cloned().unwrap_or(Value::Null),
                "stewards": env_stewards,
                "status": "assigned",
            })
        } else if let Some(yaml_entry) = agents_yaml.and_then(|m| m.get(agent)) {
            yaml_entry.clone()
        } else {
            json!({
                "agent": agent,
                "stewards": [],
                "status": "unassigned",
            })
        };
        if entry.get("accept_autonomous").is_some() && assigned_steward_count(&entry) == 0 {
            autonomous_agents.push(Value::String(agent.to_string()));
        }
        findings.extend(stewardship_finding(agent, &entry));
        agents_map.insert(agent.to_string(), entry);
    }

    let doc = json!({
        "map": {
            "version": 1,
            "maintainer_count": maintainers.len(),
            "maintainers": maintainers,
            "agents": agents_map,
            "over_assigned_max": 5,
            "hop_timeout_seconds": 900,
        },
        "coverage": {
            "total_agents": PANTHEON_AGENTS.len(),
            "maintainer_count": maintainers.len(),
            "autonomous_agents": autonomous_agents,
            "is_clean": findings.is_empty(),
            "findings": findings,
        },
        // Nothing looks the ids up in Entra, so their state is not known.
        "identity_health": {
            "status": "not_configured",
            "checked_at": Value::Null,
        },
    });
    (doc, PANTHEON_AGENTS.len())
}

pub(crate) fn build_capabilities_projection(repo_root: &Path) -> (Value, usize) {
    let p = repo_root.join("config/capability-catalog.json");
    if let Ok(meta) = fs::metadata(&p) {
        if meta.len() <= MAX_JSON_BYTES {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(doc) = fdai_http_runtime::serde_json::from_str::<Value>(&raw) {
                    let count = doc
                        .get("capabilities")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    if count > 0 {
                        return (doc, count);
                    }
                }
            }
        }
    }
    let fallback = json!({
        "source": "default-capability-catalog",
        "count": 0,
        "execution_eligibility": false,
        "capabilities": [],
    });
    (fallback, 0)
}

/// Returns how many definitions were stored and the first error met.
pub(crate) async fn seed_builtin_workflow_definitions(
    cfg: &PgConnectionConfig,
    wf_doc: &Value,
    action_catalog_digest: &str,
) -> (usize, Option<String>) {
    let Some(workflows) = wf_doc.get("workflows").and_then(Value::as_array) else {
        return (0, None);
    };
    let mut seeded = 0_usize;
    let mut first_error = None;
    for wf in workflows {
        let Some(obj) = wf.as_object() else { continue };
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("").trim();
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("1.0.0")
            .trim();
        if name.is_empty() {
            continue;
        }
        let mut clean_doc = obj.clone();
        clean_doc.remove("step_count");
        clean_doc.remove("yaml");
        clean_doc
            .entry(String::from("schema_version"))
            .or_insert_with(|| Value::String(String::from("1.0.0")));
        let schema_version = clean_doc
            .get("schema_version")
            .and_then(Value::as_str)
            .unwrap_or("1.0.0")
            .to_string();
        let doc_json = fdai_http_runtime::serde_json::to_string(&Value::Object(clean_doc))
            .unwrap_or_else(|_| String::from("{}"));
        let definition_id = format!("workflow-definition:upstream:{name}:{version}");
        let definition_hash = fnv1a_hex_revision(doc_json.as_bytes());
        let source_ref = format!("rule-catalog/workflows/{name}.yaml");

        // Extract action_type_ref map from steps
        let mut action_versions = Map::new();
        if let Some(steps) = obj.get("steps").and_then(Value::as_array) {
            for s in steps {
                if let Some(aref) = s.get("action_type_ref").and_then(Value::as_str) {
                    if !aref.trim().is_empty() {
                        action_versions.insert(
                            aref.trim().to_string(),
                            Value::String(String::from("1.0.0")),
                        );
                    }
                }
            }
        }
        let action_versions_json =
            fdai_http_runtime::serde_json::to_string(&Value::Object(action_versions))
                .unwrap_or_else(|_| String::from("{}"));

        let sql = format!(
            "INSERT INTO workflow_definition (\
                definition_id, workflow_name, workflow_version, schema_version, \
                definition_hash, action_catalog_digest, resolved_action_versions, \
                workflow_document, origin, visibility, lifecycle, owner_ref, \
                derived_from, source_ref, created_at\
            ) VALUES (\
                {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb, \
                'upstream', 'global', 'shadow', NULL, NULL, {}, NOW()\
            ) ON CONFLICT (definition_id) DO UPDATE SET \
                definition_hash = EXCLUDED.definition_hash, \
                action_catalog_digest = EXCLUDED.action_catalog_digest, \
                resolved_action_versions = EXCLUDED.resolved_action_versions, \
                workflow_document = EXCLUDED.workflow_document, \
                lifecycle = 'shadow', \
                source_ref = EXCLUDED.source_ref \
            WHERE workflow_definition.origin = 'upstream'",
            pg_quote_literal(&definition_id),
            pg_quote_literal(name),
            pg_quote_literal(version),
            pg_quote_literal(&schema_version),
            pg_quote_literal(&definition_hash),
            pg_quote_literal(action_catalog_digest),
            pg_quote_literal(&action_versions_json),
            pg_quote_literal(&doc_json),
            pg_quote_literal(&source_ref),
        );
        match PgWireClient::query_once(cfg, &sql).await {
            Ok(_) => seeded += 1,
            Err(err) => {
                first_error.get_or_insert_with(|| format!("{name}: {err}"));
            }
        }
    }
    (seeded, first_error)
}

#[derive(Clone, Debug)]
pub(crate) struct CatalogSearchDoc {
    pub(crate) ordinal: usize,
    pub(crate) rule_id: String,
    pub(crate) text: String,
    pub(crate) neighbor_ids: Vec<String>,
    pub(crate) content_hash: String,
    pub(crate) surface_digest: String,
    pub(crate) manifest_digest: String,
    pub(crate) embedding_literal: String,
}

fn deterministic_384_embedding_literal(text: &str) -> String {
    const DIM: usize = 384;
    let mut vec = [0.0_f64; DIM];
    let mut tokens: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .map(str::to_ascii_lowercase)
        .filter(|t| t.len() >= 2)
        .collect();
    if tokens.is_empty() {
        tokens.push(String::from("rule"));
    }
    for tok in &tokens {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in tok.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let idx = (h as usize) % DIM;
        let sign = if (h >> 63) == 0 { 1.0_f64 } else { -1.0_f64 };
        vec[idx] += sign;
    }
    let norm = vec.iter().map(|v| v * v).sum::<f64>().sqrt();
    let scale = if norm > 1e-12 { 1.0 / norm } else { 1.0 };
    let mut out = String::with_capacity(DIM * 10 + 2);
    out.push('[');
    for (i, v) in vec.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let val = if norm > 1e-12 {
            v * scale
        } else if i == 0 {
            1.0
        } else {
            0.0
        };
        out.push_str(&format!("{val:.6}"));
    }
    out.push(']');
    out
}

pub(crate) fn build_catalog_search_documents(rule_doc: &Value) -> Vec<CatalogSearchDoc> {
    let Some(rules) = rule_doc.get("rules").and_then(Value::as_array) else {
        return Vec::new();
    };
    let details = rule_doc.get("details").and_then(Value::as_object);

    let mut curated: Vec<(
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    )> = Vec::new();
    for r in rules {
        let origin = r.get("origin").and_then(Value::as_str).unwrap_or("");
        if origin != "active" {
            continue;
        }
        let id = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() {
            continue;
        }
        let rt = r
            .get("resource_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("azure-resource");
        let cat = r
            .get("category")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("general");
        let sev = r
            .get("severity")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("medium");
        let detail = details.and_then(|m| m.get(id));
        let title = detail
            .and_then(|d| d.pointer("/explanation/title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| humanize_rule_id(id));
        let desc = detail
            .and_then(|d| d.pointer("/explanation/description"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let remediates = r
            .get("remediates")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let rem_summary = r
            .pointer("/remediation/summary")
            .or_else(|| r.pointer("/remediation/description"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        curated.push((
            id.to_string(),
            rt.to_string(),
            cat.to_string(),
            sev.to_string(),
            title,
            desc.to_string(),
            remediates.to_string(),
            rem_summary.to_string(),
        ));
    }
    curated.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::with_capacity(curated.len());
    for (ordinal, (id, rt, cat, sev, title, desc, remediates, rem_summary)) in
        curated.iter().enumerate()
    {
        let mut lines = vec![
            id.as_str(),
            rt.as_str(),
            cat.as_str(),
            sev.as_str(),
            title.as_str(),
        ];
        if !desc.is_empty() {
            lines.push(desc.as_str());
        }
        if !remediates.is_empty() {
            lines.push(remediates.as_str());
        }
        if !rem_summary.is_empty() {
            lines.push(rem_summary.as_str());
        }
        let text = lines.join("\n");
        let neighbor_ids: Vec<String> = curated
            .iter()
            .filter(|other| other.0 != *id && (other.1 == *rt || other.2 == *cat))
            .take(6)
            .map(|other| other.0.clone())
            .collect();
        let content_hash = sha256_hex_raw(text.as_bytes());
        let surface_digest = sha256_prefixed_hex(format!("surface:{id}:{content_hash}").as_bytes());
        let manifest_digest =
            sha256_prefixed_hex(format!("manifest:{id}:{ordinal}:{content_hash}").as_bytes());
        let embedding_literal = deterministic_384_embedding_literal(&text);
        out.push(CatalogSearchDoc {
            ordinal,
            rule_id: id.clone(),
            text,
            neighbor_ids,
            content_hash,
            surface_digest,
            manifest_digest,
            embedding_literal,
        });
    }
    out
}

/// Renders a PostgreSQL `text[]` literal.
pub(crate) struct PgTextArray<'a>(pub(crate) &'a [String]);

impl std::fmt::Display for PgTextArray<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let items: Vec<String> = self.0.iter().map(|s| pg_quote_literal(s)).collect();
        write!(f, "ARRAY[{}]::text[]", items.join(","))
    }
}

pub(crate) async fn seed_initial_azure_scope_if_absent(cfg: &PgConnectionConfig) -> Result<bool, String> {
    let mut sub_ids: Vec<String> = Vec::new();
    for key in [
        "FDAI_AZURE_SUBSCRIPTION_IDS",
        "FDAI_AZURE_SUBSCRIPTION_ID",
        "AZURE_SUBSCRIPTION_ID",
    ] {
        if let Ok(raw) = std::env::var(key) {
            for item in raw.split([',', ';', ' ']) {
                let trimmed = item.trim().to_ascii_lowercase();
                if !trimmed.is_empty() && !sub_ids.iter().any(|s| s == &trimmed) {
                    sub_ids.push(trimmed);
                }
            }
            if !sub_ids.is_empty() {
                break;
            }
        }
    }
    if sub_ids.is_empty() {
        return Ok(false);
    }
    let payload = crate::observed_subscriptions::initial_scope_from_env(&sub_ids)?;
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) ON CONFLICT (key) DO NOTHING",
        pg_quote_literal(crate::observed_subscriptions::AZURE_SCOPE_KV_KEY),
        pg_quote_literal(&payload.to_string()),
    );
    PgWireClient::query_once(cfg, &sql)
        .await
        .map_err(|e| format!("failed to seed initial azure scope: {e}"))?;
    Ok(true)
}

pub async fn materialize_from_env() -> Result<CatalogMaterializeReceipt, String> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .map_err(|_| String::from("FDAI_DATABASE_URL is not set"))?;
    let cfg = PgConnectionConfig::from_dsn(&dsn)?;
    let root = resolve_repo_root();
    if let Err(err) = seed_initial_azure_scope_if_absent(&cfg).await {
        eprintln!("CATALOG_BOOTSTRAP_SCOPE_WARN: {err}");
    }
    crate::catalog_sync::materialize(&root, &cfg).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `config/action-type-runtime-support.json` says for people and tools what each action can do. It
    /// comes from the code, so it cannot promise more. Write it again with
    /// `FDAI_WRITE_ACTION_SUPPORT=1 cargo test -p fdai-core-control-plane --lib the_support_list`.
    #[test]
    fn the_support_list_says_what_the_code_can_do() {
        let root = resolve_repo_root();
        let (catalog, _) = build_action_types(&root);
        let actions: BTreeMap<String, Value> = catalog["action_types"].as_array().expect("entries").iter()
            .map(|entry| {
                let name = format!("{}@{}", str_field(entry, "name"), str_field(entry, "version"));
                let mut support = json!({"support": entry["support"], "provider_types": entry["provider_types"],
                    "proven_types": entry["proven_types"]});
                let has_outlook = entry["outlook"]["plan"].is_string();
                assert_eq!(has_outlook, entry["support"] == "not_executable", "{name}: crates/core/fdai-agents/src/action_outlook.json");
                if has_outlook {
                    support["plan"] = entry["outlook"]["plan"].clone();
                    support["reason"] = entry["outlook"]["en"].clone();
                }
                (name, support)
            })
            .collect();
        let executable = actions.values().filter(|action| action["support"] == "executable").count();
        let lost: Vec<_> = fdai_agents::change::EXECUTABLE_ACTIONS.iter()
            .filter(|action| fdai_agents::change::targets(action).is_empty() || !actions.keys().any(|name| name.split('@').next() == Some(**action)))
            .collect();
        assert_eq!((executable, lost), (fdai_agents::change::EXECUTABLE_ACTIONS.len(), vec![]));
        let list = json!({
            "schema_version": "2.2.0",
            "description": "What the isolated executor of this source can change. Generated from crates/core/fdai-agents/src/change.rs. proven_types names the types on which the change was seen to work on Azure. plan and reason say what happens to an action that cannot be carried out. It says nothing about a deployment.",
            "catalog_root": "rule-catalog/action-types",
            "actions": actions,
        });
        let text = fdai_http_runtime::serde_json::to_string_pretty(&list).expect("json") + "\n";
        let file = root.join("config/action-type-runtime-support.json");
        if std::env::var_os("FDAI_WRITE_ACTION_SUPPORT").is_some() {
            fs::write(&file, &text).expect("write");
        }
        assert!(fs::read_to_string(&file).expect("support list") == text, "{} is older than the code", file.display());
    }

    /// Without a limit that can be evaluated, Thor and the executor refuse the action type.
    #[test]
    fn every_executable_action_type_declares_limits_that_can_be_evaluated() {
        use fdai_agents::safeguard::{ImpactScope, StopCondition};
        let (catalog, _) = build_action_types(&resolve_repo_root());
        let entries = catalog["action_types"].as_array().expect("entries");
        for action in fdai_agents::change::EXECUTABLE_ACTIONS {
            let entry = entries.iter().find(|entry| entry["name"] == *action);
            let entry = entry.unwrap_or_else(|| panic!("{action} is not in the catalog"));
            let stop = StopCondition::from_catalog(entry);
            let stop = stop.unwrap_or_else(|code| panic!("{action}: {code}"));
            assert_eq!(StopCondition::parse(&stop.to_value()), Ok(stop), "{action}");
            assert!(ImpactScope::from_catalog(entry).is_ok(), "{action}");
        }
    }

    /// The declared arguments are what the executor reads, so a request with other ones is a mistake.
    #[test]
    fn every_value_that_a_change_needs_is_a_declared_argument() {
        use fdai_agents::{arguments, change};
        let root = resolve_repo_root();
        let (catalog, _) = build_action_types(&root);
        let entries = catalog["action_types"].as_array().expect("entries");
        let schema_of = |action: &str| {
            entries.iter().find(|entry| entry["name"] == action).map_or(&Value::Null, |entry| &entry["argument_schema"])
        };
        for action in change::EXECUTABLE_ACTIONS {
            let schema = schema_of(action);
            assert!(schema.is_object(), "{action} declares no arguments");
            assert_eq!(arguments::unknown_keyword(schema), None, "{action}");
            for kind in change::targets(action) {
                let resource = format!("scope-1/resource-group/rg/providers/{kind}/x");
                let example = change::example_parameters(action, &resource);
                let missing = arguments::problem(schema, &example).filter(|code| !code.starts_with("argument_missing"));
                assert_eq!(missing, None, "{action} on {kind}");
            }
        }
        let (projection, _, _) = build_rule_list_projection(&root);
        for rule in projection["rules"].as_array().expect("rules") {
            let action = str_field(rule, "remediates");
            if change::EXECUTABLE_ACTIONS.contains(&action.as_str()) {
                let missing = arguments::problem(schema_of(&action), &rule["action_parameters"]);
                assert_eq!(missing, None, "{} for {action}", str_field(rule, "id"));
            }
        }
    }

    /// The Console marks these rules "detect only". When the executor learns the change of one of
    /// them, remove that rule here.
    #[test]
    fn these_rules_only_detect_because_the_executor_cannot_make_their_change() {
        let (projection, _, _) = build_rule_list_projection(&resolve_repo_root());
        let rules = projection["rules"].as_array().expect("rules");
        let text = |rule: &Value, field: &str| rule[field].as_str().unwrap_or("").to_string();
        let mut found: Vec<String> = rules
            .iter()
            .filter(|rule| rule["origin"] == "active" && rule["check_logic"]["kind"] == "rego")
            .filter(|rule| {
                let (action, kind) = (text(rule, "remediates"), text(rule, "resource_type"));
                !fdai_agents::change::carries_out(&action, &kind, &rule["parameters"])
            })
            .map(|rule| text(rule, "id"))
            .collect();
        found.sort();
        let expected = [
            "cache.zone-redundant",
            "compute.vm-scale-set.zone-redundancy",
            "disk.snapshot-policy.required",
            "kubernetes-cluster.network-policy",
            "kubernetes-cluster.private-cluster",
            "kubernetes-cluster.rbac-enabled",
            "kubernetes-node-pool.multi-zone",
            "llm-endpoint.t2-proposer-unavailable",
            "network.vnet.ddos-plan.required",
            "object-storage.encryption-at-rest.required",
            "ops.change-summary",
            "postgresql-server.encryption-at-rest",
            "resource-group.role-assignment.owner-count-within-limit",
            "secret-store.rotation-overdue",
            "secret-store.soft-delete.enabled",
            "subscription.role-assignment.no-guest-privileged",
            "subscription.role-assignment.no-standing-privileged-access",
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn yaml_parser_and_catalog_builder_load_repository_catalogs() {
        let root = resolve_repo_root();
        let (rule_doc, curated, collected) = build_rule_list_projection(&root);
        assert!(curated >= 50, "expected >= 50 curated rules, got {curated}");
        assert!(
            collected >= 8000,
            "expected >= 8000 collected rules, got {collected}"
        );
        let arr = rule_doc
            .get("rules")
            .and_then(Value::as_array)
            .expect("rules array");
        assert_eq!(arr.len(), curated + collected);
        let rego_with_rt = arr
            .iter()
            .filter(|r| {
                r.pointer("/check_logic/kind").and_then(Value::as_str) == Some("rego")
                    && !r
                        .get("resource_type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .is_empty()
            })
            .count();
        assert!(
            rego_with_rt >= 50,
            "expected >= 50 rego rules with non-empty resource_type in brief rules[], got {rego_with_rt}"
        );

        let (_bp, bp_cnt) = build_best_practice_projection(&root);
        assert!(bp_cnt >= 50, "expected >= 50 best practices, got {bp_cnt}");

        let (wara, wara_cnt) = build_wara_projection(&root);
        assert_eq!(
            Some(wara_cnt as u64),
            wara.pointer("/inventory/active_controls").and_then(Value::as_u64),
            "the list holds the recommendations in use, without the retired ones"
        );

        let (_mcsb, _assess, mcsb_cnt) = build_mcsb_projections(&root);
        assert!(
            mcsb_cnt >= 70,
            "expected >= 70 MCSB controls, got {mcsb_cnt}"
        );

        let (_at, at_cnt) = build_action_types(&root);
        assert!(at_cnt >= 50, "expected >= 50 action types, got {at_cnt}");

        let (_wf, wf_cnt) = build_workflow_catalog(&root);
        assert!(wf_cnt >= 10, "expected >= 10 workflows, got {wf_cnt}");

        let (stew, stew_cnt) = build_stewardship_projection(&root);
        assert_eq!(stew_cnt, 15);
        // The repository ships placeholder ids, which are no assignment, and leaves Loki open on purpose.
        assert_eq!(stew["map"]["agents"]["Odin"]["stewards"].as_array().map(Vec::len), Some(1));
        assert_eq!(stew["coverage"]["is_clean"], false);
        assert_eq!(stew["coverage"]["autonomous_agents"], json!(["Loki"]));
        assert_eq!(stew["coverage"]["findings"].as_array().map(Vec::len), Some(14));
        assert_eq!(stew["identity_health"]["status"], "not_configured");

        let (_caps, cap_cnt) = build_capabilities_projection(&root);
        assert!(cap_cnt >= 50, "expected >= 50 capabilities, got {cap_cnt}");
    }

    #[test]
    fn a_stewardship_finding_names_what_an_agent_lacks() {
        let person = |id: &str| json!({ "kind": "user", "id": id });
        let zero = "00000000-0000-0000-0000-000000000000";
        let code = |entry: Value| {
            stewardship_finding("Thor", &entry).map(|f| f["code"].as_str().unwrap_or("").to_string())
        };
        assert_eq!(code(json!({ "stewards": [person(zero)] })).as_deref(), Some("missing_steward"));
        assert_eq!(code(json!({ "stewards": [person("a"), person(zero)] })).as_deref(), Some("backup_missing"));
        assert_eq!(code(json!({ "stewards": [person("a"), person("b")] })), None);
        assert_eq!(code(json!({ "stewards": [], "accept_autonomous": { "reason": "r" } })), None);
    }

    #[test]
    fn catalog_search_documents_builder_satisfies_schema_and_contract() {
        let root = resolve_repo_root();
        let (rule_doc, curated, _collected) = build_rule_list_projection(&root);
        let docs = build_catalog_search_documents(&rule_doc);
        assert_eq!(docs.len(), curated);
        assert!(
            docs.len() >= 50,
            "expected >= 50 curated catalog docs, got {}",
            docs.len()
        );
        assert!(docs.iter().any(|d| d.rule_id == "cache.zone-redundant"));
        for (idx, doc) in docs.iter().enumerate() {
            assert_eq!(doc.ordinal, idx);
            let lines: Vec<&str> = doc.text.lines().collect();
            assert!(
                lines.len() >= 5,
                "catalog_documents.rs expects >= 5 header lines for {}",
                doc.rule_id
            );
            assert_eq!(lines[0], doc.rule_id);
            assert_eq!(doc.content_hash.len(), 64);
            assert_eq!(doc.manifest_digest.len(), 71);
            assert!(doc.manifest_digest.starts_with("sha256:"));
            let dims = doc
                .embedding_literal
                .trim_matches(['[', ']'])
                .split(',')
                .count();
            assert_eq!(dims, 384);
        }
    }
}
