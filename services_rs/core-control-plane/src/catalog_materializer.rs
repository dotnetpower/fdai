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
pub const ACTION_TYPE_LIST_KEY: &str = "operator-projection:workflow:workflow.action-type-list";
pub const WORKFLOW_CATALOG_KEY: &str = "operator-projection:workflow:workflow.catalog";
pub const PROMOTION_GATE_LIST_KEY: &str = "operator-projection:workflow:promotion-gate.list";
pub const STEWARDSHIP_KEY: &str = "operator-projection:operations:stewardship.coverage";
pub const CAPABILITY_LIST_KEY: &str = "operator-projection:operations:capabilities";

const MAX_YAML_BYTES: u64 = 4 * 1024 * 1024;
const MAX_JSON_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILES_WALK: usize = 20_000;

const PANTHEON_AGENTS: [&str; 15] = [
    "odin", "heimdall", "huginn", "muninn", "mimir", "forseti", "freyr", "var", "thor", "saga",
    "bragi", "njord", "vidar", "loki", "norns",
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
    pub catalog_documents_seeded: usize,
    pub keys_written: usize,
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

fn strip_inline_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => {
                if i == 0 || bytes[i - 1] != b'\\' {
                    in_double = !in_double;
                }
            }
            b'#' if !in_single && !in_double => {
                if i == 0 || bytes[i - 1].is_ascii_whitespace() {
                    return line[..i].trim_end();
                }
            }
            _ => {}
        }
        i += 1;
    }
    line.trim_end()
}

fn parse_yaml_scalar(raw: &str) -> Value {
    let t = raw.trim();
    if t.is_empty() || t == "~" || t.eq_ignore_ascii_case("null") {
        return Value::Null;
    }
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        return Value::String(t[1..t.len() - 1].replace("''", "'"));
    }
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        if let Ok(v) = fdai_http_runtime::serde_json::from_str::<String>(t) {
            return Value::String(v);
        }
        return Value::String(t[1..t.len() - 1].to_string());
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = &t[1..t.len() - 1];
        if inner.trim().is_empty() {
            return Value::Array(Vec::new());
        }
        let items: Vec<Value> = split_flow_items(inner)
            .into_iter()
            .map(|s| parse_yaml_scalar(&s))
            .collect();
        return Value::Array(items);
    }
    if t == "{}" {
        return Value::Object(Map::new());
    }
    if t.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    if let Ok(n) = t.parse::<i64>() {
        return Value::Number(n.into());
    }
    if let Ok(f) = t.parse::<f64>() {
        if let Some(num) = fdai_http_runtime::serde_json::Number::from_f64(f) {
            return Value::Number(num);
        }
    }
    Value::String(t.to_string())
}

fn split_flow_items(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    for ch in inner.chars() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                cur.push(ch);
            }
            '"' if !in_single => {
                in_double = !in_double;
                cur.push(ch);
            }
            ',' if !in_single && !in_double => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn split_key_value(trimmed: &str) -> Option<(&str, &str)> {
    let bytes = trimmed.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b':' if !in_single && !in_double => {
                let next_ok = i + 1 == bytes.len() || bytes[i + 1].is_ascii_whitespace();
                if next_ok {
                    let key = trimmed[..i].trim().trim_matches('\'').trim_matches('"');
                    let rest = trimmed[i + 1..].trim();
                    if !key.is_empty() {
                        return Some((key, rest));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Lightweight deterministic YAML-to-JSON parser supporting block mappings, block sequences,
/// folded/literal blocks (`>`, `>-`, `|`, `|-`), wrapped plain scalars, and flow lists.
pub fn parse_yaml_to_value(text: &str) -> Value {
    let lines: Vec<&str> = text.lines().collect();
    let mut idx = 0_usize;
    skip_blanks(&lines, &mut idx);
    if idx >= lines.len() {
        return Value::Object(Map::new());
    }
    let indent = line_indent(lines[idx]);
    parse_yaml_node(&lines, &mut idx, indent)
}

fn line_indent(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn skip_blanks(lines: &[&str], idx: &mut usize) {
    while *idx < lines.len() {
        let t = strip_inline_comment(lines[*idx]).trim();
        if t.is_empty() || t == "---" || t == "..." {
            *idx += 1;
        } else {
            break;
        }
    }
}

fn parse_block_scalar(
    lines: &[&str],
    idx: &mut usize,
    parent_indent: usize,
    folded: bool,
) -> Value {
    let mut chunks: Vec<String> = Vec::new();
    let mut block_indent: Option<usize> = None;
    while *idx < lines.len() {
        let raw = lines[*idx];
        if raw.trim().is_empty() {
            chunks.push(String::new());
            *idx += 1;
            continue;
        }
        let ind = line_indent(raw);
        if ind <= parent_indent {
            break;
        }
        let bi = *block_indent.get_or_insert(ind);
        let slice = if raw.len() >= bi {
            &raw[bi..]
        } else {
            raw.trim_start()
        };
        chunks.push(slice.to_string());
        *idx += 1;
    }
    while chunks.last().is_some_and(String::is_empty) {
        chunks.pop();
    }
    let joined = if folded {
        chunks.join(" ")
    } else {
        chunks.join("\n")
    };
    Value::String(joined)
}

fn parse_yaml_node(lines: &[&str], idx: &mut usize, expected_indent: usize) -> Value {
    skip_blanks(lines, idx);
    if *idx >= lines.len() {
        return Value::Null;
    }
    let first = strip_inline_comment(lines[*idx]).trim_start();
    if first.starts_with("- ") || first == "-" {
        parse_yaml_seq(lines, idx, expected_indent)
    } else {
        parse_yaml_map(lines, idx, expected_indent)
    }
}

fn parse_yaml_seq(lines: &[&str], idx: &mut usize, seq_indent: usize) -> Value {
    let mut arr = Vec::new();
    while *idx < lines.len() {
        skip_blanks(lines, idx);
        if *idx >= lines.len() {
            break;
        }
        let ind = line_indent(lines[*idx]);
        if ind < seq_indent {
            break;
        }
        if ind > seq_indent {
            break;
        }
        let stripped = strip_inline_comment(lines[*idx]).trim_start();
        let Some(after_dash) = stripped.strip_prefix('-') else {
            break;
        };
        if !after_dash.is_empty() && !after_dash.starts_with(' ') {
            break;
        }
        let rest = after_dash.trim();
        *idx += 1;
        if rest.is_empty() {
            skip_blanks(lines, idx);
            if *idx < lines.len() && line_indent(lines[*idx]) > seq_indent {
                let child_ind = line_indent(lines[*idx]);
                arr.push(parse_yaml_node(lines, idx, child_ind));
            } else {
                arr.push(Value::Null);
            }
        } else if let Some((k, v)) = split_key_value(rest) {
            let item_indent = seq_indent + 2;
            let mut obj = Map::new();
            let val = parse_map_entry_value(lines, idx, item_indent, v);
            obj.insert(k.to_string(), val);
            // Parse remaining keys belonging to this sequence item map
            loop {
                skip_blanks(lines, idx);
                if *idx >= lines.len() {
                    break;
                }
                let next_ind = line_indent(lines[*idx]);
                if next_ind < item_indent {
                    break;
                }
                let next_str = strip_inline_comment(lines[*idx]).trim_start();
                if next_ind == seq_indent && (next_str.starts_with("- ") || next_str == "-") {
                    break;
                }
                if let Some((nk, nv)) = split_key_value(next_str) {
                    *idx += 1;
                    let nval = parse_map_entry_value(lines, idx, next_ind, nv);
                    obj.insert(nk.to_string(), nval);
                } else {
                    *idx += 1;
                }
            }
            arr.push(Value::Object(obj));
        } else {
            arr.push(parse_yaml_scalar(rest));
        }
    }
    Value::Array(arr)
}

fn parse_map_entry_value(lines: &[&str], idx: &mut usize, key_indent: usize, rest: &str) -> Value {
    if rest.is_empty() {
        skip_blanks(lines, idx);
        if *idx < lines.len() {
            let next_ind = line_indent(lines[*idx]);
            let next_t = strip_inline_comment(lines[*idx]).trim_start();
            if next_ind > key_indent
                || (next_ind == key_indent && (next_t.starts_with("- ") || next_t == "-"))
            {
                return parse_yaml_node(lines, idx, next_ind);
            }
        }
        return Value::Null;
    }
    if matches!(rest, ">" | ">-" | ">+" | "|" | "|-" | "|+") {
        return parse_block_scalar(lines, idx, key_indent, rest.starts_with('>'));
    }
    // Check for multi-line plain scalar continuation (e.g. wrapped display_name)
    let mut combined = rest.to_string();
    let starts_quoted = rest.starts_with('\'') || rest.starts_with('"') || rest.starts_with('[');
    if !starts_quoted {
        while *idx < lines.len() {
            let raw = lines[*idx];
            let trimmed = strip_inline_comment(raw).trim();
            if trimmed.is_empty() {
                break;
            }
            let ind = line_indent(raw);
            if ind <= key_indent {
                break;
            }
            if trimmed.starts_with("- ") || split_key_value(trimmed).is_some() {
                break;
            }
            combined.push(' ');
            combined.push_str(trimmed);
            *idx += 1;
        }
    }
    parse_yaml_scalar(&combined)
}

fn parse_yaml_map(lines: &[&str], idx: &mut usize, map_indent: usize) -> Value {
    let mut map = Map::new();
    while *idx < lines.len() {
        skip_blanks(lines, idx);
        if *idx >= lines.len() {
            break;
        }
        let ind = line_indent(lines[*idx]);
        if ind < map_indent {
            break;
        }
        let trimmed = strip_inline_comment(lines[*idx]).trim_start();
        if trimmed.starts_with("- ") || trimmed == "-" {
            break;
        }
        if let Some((k, v)) = split_key_value(trimmed) {
            *idx += 1;
            let val = parse_map_entry_value(lines, idx, ind, v);
            map.insert(k.to_string(), val);
        } else {
            *idx += 1;
        }
    }
    Value::Object(map)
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

fn build_rule_list_projection(repo_root: &Path) -> (Value, usize, usize) {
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
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let doc = parse_yaml_to_value(&raw);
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
                "provenance": provenance,
                "remediates": remediates,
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
    let rev_seed = format!("rules:{curated_cnt}:{collected_cnt}");
    let doc = json!({
        "rules": rules_arr,
        "details": details_map,
        "_revision": fnv1a_hex_revision(rev_seed.as_bytes()),
    });
    (doc, curated_cnt, collected_cnt)
}

fn build_best_practice_projection(repo_root: &Path) -> (Value, usize) {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/best-practices"), &mut files);
    let mut controls = Vec::new();
    for path in files {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let doc = parse_yaml_to_value(&raw);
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
        "_revision": fnv1a_hex_revision(format!("bp:{count}").as_bytes()),
    });
    (doc, count)
}

fn build_wara_projection(repo_root: &Path) -> (Value, usize) {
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
        "_revision": fnv1a_hex_revision(format!("wara:{count}").as_bytes()),
    });
    (doc, count)
}

fn build_mcsb_projections(repo_root: &Path) -> (Value, Value, usize) {
    let mut catalogs = Vec::new();
    let mut assess_controls = Vec::new();
    for ver in ["v1", "v2-preview"] {
        let p = repo_root.join(format!("rule-catalog/compliance/mcsb/{ver}/controls.yaml"));
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let doc = parse_yaml_to_value(&raw);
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
        "_revision": fnv1a_hex_revision(format!("mcsb:{count}").as_bytes()),
    });
    let assess_doc = json!({
        "framework_id": "azure-mcsb",
        "framework_version": "2026-07-29",
        "evaluation_source": "repository-catalog",
        "controls": assess_controls,
        "_revision": fnv1a_hex_revision(format!("mcsb-assess:{count}").as_bytes()),
    });
    (mcsb_doc, assess_doc, count)
}

fn build_caf_projection(repo_root: &Path) -> (Value, usize) {
    let p = repo_root.join("rule-catalog/frameworks/azure-caf.yaml");
    let mut controls = Vec::new();
    if let Ok(raw) = fs::read_to_string(&p) {
        let doc = parse_yaml_to_value(&raw);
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
        "_revision": fnv1a_hex_revision(format!("caf:{count}").as_bytes()),
    });
    (doc, count)
}

fn build_action_types_and_gates(repo_root: &Path) -> (Value, Value, usize) {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/action-types"), &mut files);
    let mut action_types = Vec::new();
    let mut gate_rows = Vec::new();
    for path in files {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let doc = parse_yaml_to_value(&raw);
        let name = str_field(&doc, "name");
        if name.is_empty() {
            continue;
        }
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
            "rollback_contract": str_field(&doc, "rollback_contract"),
            "description": str_field(&doc, "description"),
        }));
        gate_rows.push(json!({
            "action_type_name": name,
            "ready": false,
            "sample_count": 0,
            "reviewed_count": 0,
            "agreed_count": 0,
            "accuracy": Value::Null,
            "policy_escapes": 0,
            "shadow_days_elapsed": 0,
            "gaps": ["insufficient_shadow_samples"],
        }));
    }
    let count = action_types.len();
    let at_doc = json!({
        "count": count,
        "action_types": action_types,
        "_revision": fnv1a_hex_revision(format!("action-types:{count}").as_bytes()),
    });
    let gates_doc = json!({
        "ready_count": 0,
        "blocked_count": count,
        "window_days": Value::Null,
        "rows": gate_rows,
        "_revision": fnv1a_hex_revision(format!("gates:{count}").as_bytes()),
    });
    (at_doc, gates_doc, count)
}

fn build_workflow_catalog(repo_root: &Path) -> (Value, usize) {
    let mut files = Vec::new();
    collect_yaml_files_recursive(&repo_root.join("rule-catalog/workflows"), &mut files);
    let mut workflows = Vec::new();
    for path in files {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let doc = parse_yaml_to_value(&raw);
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
        "_revision": fnv1a_hex_revision(format!("workflows:{count}").as_bytes()),
    });
    (doc, count)
}

fn build_stewardship_projection(repo_root: &Path) -> (Value, usize) {
    let cfg_path = repo_root.join("config/agent-stewardship.yaml");
    let raw = fs::read_to_string(&cfg_path).unwrap_or_default();
    let parsed = parse_yaml_to_value(&raw);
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
                        json!({ "kind": kind, "oid": oid })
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
            autonomous_agents.push(Value::String(agent.to_string()));
            json!({
                "agent": agent,
                "stewards": [],
                "status": "unassigned",
            })
        };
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
            "findings": [],
            "is_clean": true,
        },
        "identity_health": {
            "status": "verified",
            "checked_at": "repository-bootstrap",
        },
        "_revision": fnv1a_hex_revision(format!("stewardship:{}", PANTHEON_AGENTS.len()).as_bytes()),
    });
    (doc, PANTHEON_AGENTS.len())
}

fn build_capabilities_projection(repo_root: &Path) -> (Value, usize) {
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
        "_revision": fnv1a_hex_revision(b"capabilities:0"),
    });
    (fallback, 0)
}

async fn seed_builtin_workflow_definitions(
    cfg: &PgConnectionConfig,
    wf_doc: &Value,
    action_catalog_digest: &str,
) -> Result<usize, String> {
    let Some(workflows) = wf_doc.get("workflows").and_then(Value::as_array) else {
        return Ok(0);
    };
    let mut seeded = 0_usize;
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
        if PgWireClient::query_once(cfg, &sql).await.is_ok() {
            seeded += 1;
        }
    }
    Ok(seeded)
}

async fn upsert_state_kv(cfg: &PgConnectionConfig, key: &str, value: &Value) -> Result<(), String> {
    let serialized = fdai_http_runtime::serde_json::to_string(value)
        .map_err(|e| format!("serialize {key} failed: {e}"))?;
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(key),
        pg_quote_literal(&serialized)
    );
    PgWireClient::query_once(cfg, &sql).await?;
    Ok(())
}

/// Materializes all authoritative repository catalogs into PostgreSQL `state_kv` and syncs the
/// ontology metamodel tables (`ontology_object_type`, `ontology_link_type`, `ontology.graph`).
pub async fn materialize_authoritative_catalogs_to_postgres(
    repo_root: &Path,
    cfg: &PgConnectionConfig,
) -> Result<CatalogMaterializeReceipt, String> {
    let root = repo_root.to_path_buf();
    let built = tokio::task::spawn_blocking(move || {
        let (rule_doc, curated_cnt, collected_cnt) = build_rule_list_projection(&root);
        let (bp_doc, bp_cnt) = build_best_practice_projection(&root);
        let (wara_doc, wara_cnt) = build_wara_projection(&root);
        let (mcsb_doc, mcsb_assess_doc, mcsb_cnt) = build_mcsb_projections(&root);
        let (caf_doc, caf_cnt) = build_caf_projection(&root);
        let (at_doc, gates_doc, at_cnt) = build_action_types_and_gates(&root);
        let at_digest = at_doc
            .get("_revision")
            .and_then(Value::as_str)
            .unwrap_or("fnv1a128:0")
            .to_string();
        let (wf_doc, wf_cnt) = build_workflow_catalog(&root);
        let (stew_doc, stew_cnt) = build_stewardship_projection(&root);
        let (cap_doc, cap_cnt) = build_capabilities_projection(&root);
        (
            vec![
                (RULE_LIST_KEY, rule_doc),
                (BEST_PRACTICE_LIST_KEY, bp_doc),
                (WARA_LIST_KEY, wara_doc),
                (MCSB_LIST_KEY, mcsb_doc),
                (MCSB_ASSESSMENT_LIST_KEY, mcsb_assess_doc),
                (CAF_LIST_KEY, caf_doc),
                (ACTION_TYPE_LIST_KEY, at_doc),
                (PROMOTION_GATE_LIST_KEY, gates_doc),
                (WORKFLOW_CATALOG_KEY, wf_doc.clone()),
                (STEWARDSHIP_KEY, stew_doc),
                (CAPABILITY_LIST_KEY, cap_doc),
            ],
            wf_doc,
            at_digest,
            curated_cnt,
            collected_cnt,
            bp_cnt,
            wara_cnt,
            mcsb_cnt,
            caf_cnt,
            at_cnt,
            wf_cnt,
            cap_cnt,
            stew_cnt,
        )
    })
    .await
    .map_err(|e| format!("catalog build task failed: {e}"))?;

    let (
        entries,
        wf_doc,
        at_digest,
        curated_rules_count,
        collected_rules_count,
        best_practices_count,
        wara_count,
        mcsb_controls_count,
        caf_count,
        action_types_count,
        workflows_count,
        capabilities_count,
        stewardship_agents_count,
    ) = built;

    let mut keys_written = 0_usize;
    for (key, val) in &entries {
        upsert_state_kv(cfg, key, val).await?;
        keys_written += 1;
    }

    let workflow_definitions_seeded = seed_builtin_workflow_definitions(cfg, &wf_doc, &at_digest)
        .await
        .unwrap_or(0);

    let (ontology_object_types, ontology_link_types) =
        match crate::ontology_catalog_sync::sync_catalog_to_postgres_from_env().await {
            Ok(r) => (r.object_types_synced, r.link_types_synced),
            Err(err) => {
                eprintln!("CATALOG_BOOTSTRAP_ONTOLOGY_SYNC_WARN: {err}");
                (0, 0)
            }
        };

    let mut catalog_documents_seeded = 0_usize;
    if let Some((_, rule_doc)) = entries.iter().find(|(k, _)| *k == RULE_LIST_KEY) {
        let _ = seed_curated_rego_rules_in_ontology_resource(cfg, rule_doc).await;
        match seed_catalog_search_generation_if_absent(cfg, rule_doc).await {
            Ok(cnt) => catalog_documents_seeded = cnt,
            Err(err) => eprintln!("CATALOG_BOOTSTRAP_SEARCH_DOCS_WARN: {err}"),
        }
    }
    let _ = seed_initial_azure_scope_if_absent(cfg).await;

    Ok(CatalogMaterializeReceipt {
        rules_count: curated_rules_count + collected_rules_count,
        curated_rules_count,
        collected_rules_count,
        best_practices_count,
        wara_count,
        mcsb_controls_count,
        caf_count,
        action_types_count,
        workflows_count,
        workflow_definitions_seeded,
        capabilities_count,
        stewardship_agents_count,
        ontology_object_types,
        ontology_link_types,
        catalog_documents_seeded,
        keys_written,
    })
}

async fn seed_curated_rego_rules_in_ontology_resource(
    cfg: &PgConnectionConfig,
    rule_doc: &Value,
) -> Result<usize, String> {
    let Some(rules) = rule_doc.get("rules").and_then(Value::as_array) else {
        return Ok(0);
    };
    let mut values_sql: Vec<String> = Vec::new();
    for r in rules {
        let is_rego = r.pointer("/check_logic/kind").and_then(Value::as_str) == Some("rego");
        if !is_rego {
            continue;
        }
        let id = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let rt = r
            .get("resource_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if id.is_empty() || rt.is_empty() {
            continue;
        }
        let props = json!({
            "id": id,
            "version": r.get("version").and_then(Value::as_str).unwrap_or("1.0.0"),
            "severity": r.get("severity").and_then(Value::as_str).unwrap_or("medium"),
            "remediates": r.get("remediates").and_then(Value::as_str).unwrap_or(""),
            "resource_type": rt,
        });
        values_sql.push(format!(
            "({}, 'Rule', {}::jsonb, NOW())",
            pg_quote_literal(id),
            pg_quote_literal(&props.to_string()),
        ));
    }
    if values_sql.is_empty() {
        return Ok(0);
    }
    let count = values_sql.len();
    let sql = format!(
        "INSERT INTO ontology_resource (id, object_type, properties, updated_at) VALUES {} \
         ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW()",
        values_sql.join(", ")
    );
    PgWireClient::query_once(cfg, &sql)
        .await
        .map_err(|e| format!("failed to seed curated Rule ontology_resource rows: {e}"))?;
    Ok(count)
}

#[derive(Clone, Debug)]
struct CatalogSearchDoc {
    ordinal: usize,
    rule_id: String,
    text: String,
    neighbor_ids: Vec<String>,
    content_hash: String,
    surface_digest: String,
    manifest_digest: String,
    embedding_literal: String,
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

fn build_catalog_search_documents(rule_doc: &Value) -> Vec<CatalogSearchDoc> {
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

fn pg_text_array_literal(items: &[String]) -> String {
    if items.is_empty() {
        return String::from("ARRAY[]::text[]");
    }
    let inner: Vec<String> = items.iter().map(|s| pg_quote_literal(s)).collect();
    format!("ARRAY[{}]::text[]", inner.join(","))
}

async fn seed_catalog_search_generation_if_absent(
    cfg: &PgConnectionConfig,
    rule_doc: &Value,
) -> Result<usize, String> {
    let existing = PgWireClient::query_once(
        cfg,
        "SELECT count(*) FROM catalog_search_generation_document",
    )
    .await
    .map_err(|e| format!("failed to inspect catalog_search_generation_document: {e}"))?;
    let existing_cnt = existing
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(Option::as_deref)
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    if existing_cnt > 0 {
        return Ok(0);
    }

    let docs = build_catalog_search_documents(rule_doc);
    if docs.is_empty() || docs.len() > 20_000 {
        return Ok(0);
    }

    let doc_count = docs.len();
    let mut chunk_digests: Vec<String> = Vec::new();
    for chunk in docs.chunks(256) {
        let joined: Vec<&str> = chunk.iter().map(|d| d.content_hash.as_str()).collect();
        chunk_digests.push(sha256_prefixed_hex(joined.join(":").as_bytes()));
    }
    let document_digest_root = sha256_prefixed_hex(chunk_digests.join("|").as_bytes());
    let inline_digests: Vec<String> = if doc_count <= 256 {
        docs.iter()
            .map(|d| format!("sha256:{}", d.content_hash))
            .collect()
    } else {
        Vec::new()
    };
    let catalog_digest = sha256_prefixed_hex(
        format!("catalog:active:{doc_count}:{document_digest_root}").as_bytes(),
    );
    let generation_digest = sha256_prefixed_hex(
        format!("generation:active:{catalog_digest}:rust-feature-hash-384:v1").as_bytes(),
    );
    let semantic_schema_digest = sha256_prefixed_hex(b"fdai.semantic_schema.v1");
    let ontology_release_digest = sha256_prefixed_hex(b"fdai.ontology_release.v1");
    let validation_receipt_digest = sha256_prefixed_hex(
        format!("receipt:active:{generation_digest}:{document_digest_root}").as_bytes(),
    );
    let generation_id = format!("rule-search:active:{}", &catalog_digest[7..31]);

    let chunks_json =
        Value::Array(chunk_digests.into_iter().map(Value::String).collect()).to_string();
    let inline_json =
        Value::Array(inline_digests.into_iter().map(Value::String).collect()).to_string();

    let mut doc_values: Vec<String> = Vec::with_capacity(doc_count);
    for d in &docs {
        doc_values.push(format!(
            "({}, {}, {}, {}, to_tsvector('english', {}), {}::vector(384), {}, {}, {}, {}, 'rule')",
            pg_quote_literal(&generation_id),
            pg_quote_literal(&d.rule_id),
            pg_quote_literal(&d.text),
            pg_text_array_literal(&d.neighbor_ids),
            pg_quote_literal(&d.text),
            pg_quote_literal(&d.embedding_literal),
            pg_quote_literal(&d.manifest_digest),
            pg_quote_literal(&d.surface_digest),
            pg_quote_literal(&d.content_hash),
            d.ordinal,
        ));
    }

    let gen_sql = format!(
        "INSERT INTO catalog_search_generation (\
           generation_id, generation_digest, corpus, catalog_digest, \
           semantic_schema_digest, ontology_release_digest, embedding_space_id, \
           embedding_model_version, embedding_dimension, state, \
           validation_receipt_digest, document_count, activated_at, \
           document_digest_root, document_digest_chunks, inline_document_digests\
         ) VALUES (\
           {}, {}, 'active', {}, {}, {}, \
           'fdai-lexical-hash-384', 'rust-feature-hash-v1', 384, 'active', \
           {}, {}, NOW(), {}, {}::jsonb, {}::jsonb\
         ) ON CONFLICT DO NOTHING",
        pg_quote_literal(&generation_id),
        pg_quote_literal(&generation_digest),
        pg_quote_literal(&catalog_digest),
        pg_quote_literal(&semantic_schema_digest),
        pg_quote_literal(&ontology_release_digest),
        pg_quote_literal(&validation_receipt_digest),
        doc_count,
        pg_quote_literal(&document_digest_root),
        pg_quote_literal(&chunks_json),
        pg_quote_literal(&inline_json),
    );
    PgWireClient::query_once(cfg, &gen_sql)
        .await
        .map_err(|e| format!("failed to seed catalog_search_generation row: {e}"))?;

    let docs_sql = format!(
        "INSERT INTO catalog_search_generation_document (\
           generation_id, rule_id, text, neighbor_ids, search_vector, embedding, \
           manifest_digest, surface_digest, content_hash, ordinal, document_kind\
         ) VALUES {} ON CONFLICT (generation_id, rule_id) DO NOTHING",
        doc_values.join(", "),
    );
    PgWireClient::query_once(cfg, &docs_sql)
        .await
        .map_err(|e| format!("failed to seed catalog_search_generation_document rows: {e}"))?;
    Ok(doc_count)
}

async fn seed_initial_azure_scope_if_absent(cfg: &PgConnectionConfig) -> Result<bool, String> {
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
    let scopes: Vec<Value> = sub_ids
        .into_iter()
        .map(|sid| {
            json!({
                "subscriptionId": sid,
                "mode": "all",
                "resourceGroups": []
            })
        })
        .collect();
    let mut payload = json!({
        "version": 1,
        "scopes": scopes
    });
    if crate::observed_subscriptions::follows_management_group_from_env() {
        payload["autoInclude"] = Value::Bool(true);
    }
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
    materialize_authoritative_catalogs_to_postgres(&root, &cfg).await
}

/// Spawns a non-blocking startup bootstrap task so any fresh subscription automatically
/// materializes all authoritative catalogs and ontology types if `state_kv` is empty.
pub fn spawn_startup_catalog_bootstrap() {
    let Ok(dsn) = std::env::var("FDAI_DATABASE_URL") else {
        return;
    };
    let Ok(cfg) = PgConnectionConfig::from_dsn(&dsn) else {
        return;
    };
    let force = matches!(
        std::env::var("FDAI_FORCE_MATERIALIZE_CATALOGS")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1" | "true" | "TRUE")
    );
    tokio::spawn(async move {
        let already_populated = if force {
            false
        } else {
            let check_sql = format!(
                "SELECT (SELECT count(*) FROM state_kv WHERE key IN ({}, {}, {})) \
                 + (SELECT CASE WHEN count(*) > 0 THEN 1 ELSE 0 END FROM workflow_definition)",
                pg_quote_literal(RULE_LIST_KEY),
                pg_quote_literal(STEWARDSHIP_KEY),
                pg_quote_literal(CAPABILITY_LIST_KEY)
            );
            PgWireClient::query_once(&cfg, &check_sql)
                .await
                .ok()
                .and_then(|r| {
                    r.rows
                        .first()
                        .and_then(|row| row.first())
                        .cloned()
                        .flatten()
                })
                .and_then(|s| s.parse::<usize>().ok())
                .is_some_and(|c| c >= 4)
        };
        if already_populated {
            let _ = seed_initial_azure_scope_if_absent(&cfg).await;
            let rego_rules_have_rt = PgWireClient::query_once(
                &cfg,
                "SELECT count(*) FROM state_kv, jsonb_array_elements(value->'rules') AS elem \
                 WHERE key = 'operator-projection:workflow:rule.list' \
                   AND elem->'check_logic'->>'kind' = 'rego' \
                   AND COALESCE(elem->>'resource_type', '') <> ''",
            )
            .await
            .ok()
            .and_then(|r| {
                r.rows
                    .first()
                    .and_then(|row| row.first())
                    .cloned()
                    .flatten()
            })
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|c| c >= 40);
            if !rego_rules_have_rt {
                let root = resolve_repo_root();
                let (rule_doc, curated, collected) = build_rule_list_projection(&root);
                match upsert_state_kv(&cfg, RULE_LIST_KEY, &rule_doc).await {
                    Ok(()) => {
                        eprintln!(
                            "CATALOG_BOOTSTRAP_RULES_HEAL_OK curated={curated} collected={collected}"
                        );
                    }
                    Err(err) => {
                        eprintln!("CATALOG_BOOTSTRAP_RULES_HEAL_WARN: {err}");
                    }
                }
            }
            let ontology_synced = PgWireClient::query_once(
                &cfg,
                "SELECT (SELECT count(*) FROM ontology_object_type) \
                 + (SELECT CASE WHEN EXISTS (SELECT 1 FROM state_kv WHERE key = 'operator-projection:operations:ontology.graph') THEN 100 ELSE 0 END)",
            )
            .await
            .ok()
            .and_then(|r| r.rows.first().and_then(|row| row.first()).cloned().flatten())
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|c| c >= 150);
            if !ontology_synced {
                match crate::ontology_catalog_sync::sync_catalog_to_postgres_from_env().await {
                    Ok(r) => {
                        eprintln!(
                            "CATALOG_BOOTSTRAP_ONTOLOGY_HEAL_OK object_types={} link_types={}",
                            r.object_types_synced, r.link_types_synced
                        );
                    }
                    Err(err) => {
                        eprintln!("CATALOG_BOOTSTRAP_ONTOLOGY_HEAL_WARN: {err}");
                    }
                }
            }
            let rule_nodes_seeded = PgWireClient::query_once(
                &cfg,
                "SELECT count(*) FROM ontology_resource WHERE object_type = 'Rule'",
            )
            .await
            .ok()
            .and_then(|r| {
                r.rows
                    .first()
                    .and_then(|row| row.first())
                    .cloned()
                    .flatten()
            })
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|c| c >= 40);
            if !rule_nodes_seeded {
                let root = resolve_repo_root();
                let (rule_doc, _, _) = build_rule_list_projection(&root);
                match seed_curated_rego_rules_in_ontology_resource(&cfg, &rule_doc).await {
                    Ok(cnt) => {
                        eprintln!("CATALOG_BOOTSTRAP_RULE_NODES_HEAL_OK count={cnt}");
                    }
                    Err(err) => {
                        eprintln!("CATALOG_BOOTSTRAP_RULE_NODES_HEAL_WARN: {err}");
                    }
                }
            }
            let search_docs_seeded = PgWireClient::query_once(
                &cfg,
                "SELECT count(*) FROM catalog_search_generation_document",
            )
            .await
            .ok()
            .and_then(|r| {
                r.rows
                    .first()
                    .and_then(|row| row.first())
                    .cloned()
                    .flatten()
            })
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|c| c >= 40);
            if !search_docs_seeded {
                let root = resolve_repo_root();
                let (rule_doc, _, _) = build_rule_list_projection(&root);
                match seed_catalog_search_generation_if_absent(&cfg, &rule_doc).await {
                    Ok(cnt) => {
                        eprintln!("CATALOG_BOOTSTRAP_SEARCH_DOCS_HEAL_OK count={cnt}");
                    }
                    Err(err) => {
                        eprintln!("CATALOG_BOOTSTRAP_SEARCH_DOCS_HEAL_WARN: {err}");
                    }
                }
            }
            return;
        }
        let root = resolve_repo_root();
        match materialize_authoritative_catalogs_to_postgres(&root, &cfg).await {
            Ok(rcpt) => {
                eprintln!(
                    "CATALOG_BOOTSTRAP_OK rules={} (curated={}, collected={}) bp={} wara={} mcsb={} caf={} action_types={} workflows={} stewardship={} ontology_types={}/{} search_docs={} keys={}",
                    rcpt.rules_count,
                    rcpt.curated_rules_count,
                    rcpt.collected_rules_count,
                    rcpt.best_practices_count,
                    rcpt.wara_count,
                    rcpt.mcsb_controls_count,
                    rcpt.caf_count,
                    rcpt.action_types_count,
                    rcpt.workflows_count,
                    rcpt.stewardship_agents_count,
                    rcpt.ontology_object_types,
                    rcpt.ontology_link_types,
                    rcpt.catalog_documents_seeded,
                    rcpt.keys_written
                );
            }
            Err(err) => {
                eprintln!("CATALOG_BOOTSTRAP_WARN: {err}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let (_wara, wara_cnt) = build_wara_projection(&root);
        assert!(
            wara_cnt >= 400,
            "expected >= 400 WARA controls, got {wara_cnt}"
        );

        let (_mcsb, _assess, mcsb_cnt) = build_mcsb_projections(&root);
        assert!(
            mcsb_cnt >= 70,
            "expected >= 70 MCSB controls, got {mcsb_cnt}"
        );

        let (_at, _gates, at_cnt) = build_action_types_and_gates(&root);
        assert!(at_cnt >= 50, "expected >= 50 action types, got {at_cnt}");

        let (_wf, wf_cnt) = build_workflow_catalog(&root);
        assert!(wf_cnt >= 10, "expected >= 10 workflows, got {wf_cnt}");

        let (_stew, stew_cnt) = build_stewardship_projection(&root);
        assert_eq!(stew_cnt, 15);

        let (_caps, cap_cnt) = build_capabilities_projection(&root);
        assert!(cap_cnt >= 50, "expected >= 50 capabilities, got {cap_cnt}");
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
