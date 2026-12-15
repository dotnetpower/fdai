//! Pure-Rust Ontology Catalog Loader, Metamodel Validator, and Atomic PostgreSQL Syncer.
//!
//! Reads canonical declarations from `rule-catalog/vocabulary/` and `rule-catalog/action-types/`,
//! validates every declaration and cross-reference fail-closed via `fdai_domain_core::ontology_catalog`,
//! builds a deterministic content-addressed `OntologyRelease`, and persists the release plus
//! object/link type tables and graph projection KV into PostgreSQL atomically.

#![deny(clippy::all)]

use fdai_domain_core::ontology_catalog::{
    build_ontology_release, validate_catalog, ActionTypeDecl, CatalogValidationSummary,
    FunctionTypeDecl, InterfaceImplDecl, InterfaceTypeDecl, LinkTypeDecl, ObjectTypeDecl,
    OntologyCatalog, OntologyRelease, PropertyDecl, TimeSeriesSpecDecl,
};
use fdai_http_runtime::axum::{
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Router,
};
use fdai_http_runtime::pg_adapter::ontology_catalog_pg::{
    sync_ontology_catalog, OntologyCatalogSyncBundle, OntologyCatalogSyncReceipt,
    OntologyLinkTypeRow, OntologyObjectTypeRow, OntologyReleaseRow,
};
use fdai_http_runtime::pg_adapter::PgConnectionConfig;
use fdai_http_runtime::serde_json::{json, Map, Value};
use fdai_http_runtime::{AuthError, OperatorAuthenticator, OperatorRole};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_YAML_FILE_BYTES: u64 = 512 * 1024;
const MAX_YAML_FILES_PER_DIR: usize = 1024;

fn resolve_catalog_root() -> PathBuf {
    if let Ok(raw) = std::env::var("FDAI_RULE_CATALOG_DIR") {
        let p = PathBuf::from(raw.trim());
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(raw) = std::env::var("FDAI_REPO_ROOT") {
        let p = PathBuf::from(raw.trim()).join("rule-catalog");
        if p.join("vocabulary").is_dir() {
            return p;
        }
    }
    for candidate in [
        PathBuf::from("rule-catalog"),
        PathBuf::from("../rule-catalog"),
        PathBuf::from("../../rule-catalog"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../rule-catalog"),
    ] {
        if candidate.join("vocabulary").is_dir() {
            return candidate;
        }
    }
    PathBuf::from("rule-catalog")
}

fn unquote_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    trimmed.to_string()
}

fn parse_bool(raw: &str) -> bool {
    matches!(unquote_scalar(raw).to_ascii_lowercase().as_str(), "true" | "yes")
}

fn parse_flow_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Vec::new();
    };
    inner
        .split(',')
        .map(unquote_scalar)
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_inline_map(raw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return out;
    };
    let mut depth = 0_usize;
    let mut start = 0_usize;
    let bytes = inner.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                if let Some((k, v)) = inner[start..idx].split_once(':') {
                    out.insert(unquote_scalar(k), unquote_scalar(v));
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < inner.len() {
        if let Some((k, v)) = inner[start..].split_once(':') {
            out.insert(unquote_scalar(k), unquote_scalar(v));
        }
    }
    out
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

type ParsedTopLevelFields = (
    BTreeMap<String, String>,
    BTreeMap<String, Vec<String>>,
    Option<String>,
);

fn strip_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single
                && !in_double
                && (i == 0 || line.as_bytes()[i - 1].is_ascii_whitespace()) =>
            {
                return &line[..i];
            }
            _ => {}
        }
    }
    line
}

fn parse_top_level_fields(content: &str) -> ParsedTopLevelFields {
    let mut scalars: BTreeMap<String, String> = BTreeMap::new();
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut prov_hash: Option<String> = None;

    let mut active_key: Option<String> = None;
    let mut in_provenance = false;
    let mut in_block_scalar = false;

    for raw_line in content.lines() {
        let cleaned = strip_comment(raw_line);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = leading_spaces(cleaned);
        if indent == 0 {
            in_provenance = false;
            in_block_scalar = false;
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = unquote_scalar(k);
                let val = v.trim();
                if key == "provenance" {
                    in_provenance = true;
                    active_key = None;
                } else if val.starts_with('[') && val.ends_with(']') {
                    lists.insert(key.clone(), parse_flow_list(val));
                    active_key = None;
                } else if val == "|" || val == ">" || val == "|-" || val == ">-" {
                    in_block_scalar = true;
                    active_key = Some(key);
                } else if val.is_empty() {
                    active_key = Some(key);
                } else {
                    scalars.insert(key.clone(), unquote_scalar(val));
                    active_key = Some(key);
                }
            }
            continue;
        }
        if in_provenance {
            if let Some((k, v)) = trimmed.split_once(':') {
                if k.trim() == "content_hash" {
                    let h = unquote_scalar(v);
                    if !h.is_empty() {
                        prov_hash = Some(h);
                    }
                }
            }
            continue;
        }
        if let Some(ref key) = active_key {
            if in_block_scalar {
                let entry = scalars.entry(key.clone()).or_default();
                if !entry.is_empty() {
                    entry.push(' ');
                }
                entry.push_str(trimmed);
            } else if let Some(item) = trimmed.strip_prefix("- ") {
                lists.entry(key.clone()).or_default().push(unquote_scalar(item));
            } else if key == "description" && !trimmed.contains(':') {
                let entry = scalars.entry(key.clone()).or_default();
                if !entry.is_empty() {
                    entry.push(' ');
                }
                entry.push_str(&unquote_scalar(trimmed));
            }
        }
    }
    (scalars, lists, prov_hash)
}

fn parse_properties_block(content: &str) -> BTreeMap<String, PropertyDecl> {
    let mut props = BTreeMap::new();
    let mut in_props = false;
    let mut prop_indent: Option<usize> = None;
    let mut current_prop: Option<String> = None;
    let mut current_sublist: Option<String> = None;

    for raw_line in content.lines() {
        let cleaned = strip_comment(raw_line);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = leading_spaces(cleaned);
        if indent == 0 {
            if trimmed == "properties:" || trimmed.starts_with("properties:") {
                in_props = true;
                prop_indent = None;
                current_prop = None;
                current_sublist = None;
            } else {
                in_props = false;
                current_prop = None;
                current_sublist = None;
            }
            continue;
        }
        if !in_props {
            continue;
        }
        let expected_prop_indent = *prop_indent.get_or_insert(indent);
        if indent == expected_prop_indent {
            current_sublist = None;
            if let Some((k, v)) = trimmed.split_once(':') {
                let pname = unquote_scalar(k);
                let val = v.trim();
                let mut decl = PropertyDecl {
                    prop_type: String::from("string"),
                    access_scope: String::from("reader"),
                    ..Default::default()
                };
                if val.starts_with('{') && val.ends_with('}') {
                    let imap = parse_inline_map(val);
                    if let Some(t) = imap.get("type") {
                        decl.prop_type = t.clone();
                    }
                    if let Some(r) = imap.get("required") {
                        decl.required = parse_bool(r);
                    }
                    if let Some(a) = imap.get("access_scope") {
                        decl.access_scope = a.clone();
                    }
                    if let Some(d) = imap.get("description") {
                        decl.description = d.clone();
                    }
                }
                props.insert(pname.clone(), decl);
                current_prop = Some(pname);
            }
        } else if indent > expected_prop_indent {
            let Some(ref pname) = current_prop else {
                continue;
            };
            let Some(decl) = props.get_mut(pname) else {
                continue;
            };
            if let Some(item) = trimmed.strip_prefix("- ") {
                if current_sublist.as_deref() == Some("purpose_binding") {
                    decl.purpose_binding.push(unquote_scalar(item));
                } else if current_sublist.as_deref() == Some("query_terms") {
                    decl.query_terms.push(unquote_scalar(item));
                }
                continue;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = unquote_scalar(k);
                let val = v.trim();
                current_sublist = None;
                match key.as_str() {
                    "type" if !val.is_empty() => decl.prop_type = unquote_scalar(val),
                    "required" => decl.required = parse_bool(val),
                    "access_scope" if !val.is_empty() => decl.access_scope = unquote_scalar(val),
                    "description" if !val.is_empty() => decl.description = unquote_scalar(val),
                    "purpose_binding" => {
                        if val.starts_with('[') && val.ends_with(']') {
                            decl.purpose_binding = parse_flow_list(val);
                        } else {
                            current_sublist = Some(String::from("purpose_binding"));
                        }
                    }
                    "query_terms" => {
                        if val.starts_with('[') && val.ends_with(']') {
                            decl.query_terms = parse_flow_list(val);
                        } else {
                            current_sublist = Some(String::from("query_terms"));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    props
}

fn read_yaml_files(dir: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|ent| ent.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("yaml"))
        .collect();
    if paths.len() > MAX_YAML_FILES_PER_DIR {
        return Err(format!(
            "directory {} exceeds max YAML file cap ({MAX_YAML_FILES_PER_DIR})",
            dir.display()
        ));
    }
    paths.sort();
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let meta = std::fs::metadata(&p)
            .map_err(|e| format!("failed to stat {}: {e}", p.display()))?;
        if meta.len() > MAX_YAML_FILE_BYTES {
            return Err(format!(
                "file {} exceeds max YAML byte cap ({MAX_YAML_FILE_BYTES})",
                p.display()
            ));
        }
        let content = std::fs::read_to_string(&p)
            .map_err(|e| format!("failed to read {}: {e}", p.display()))?;
        out.push((p, content));
    }
    Ok(out)
}

/// Load the complete ontology catalog from `rule-catalog/` on disk.
pub fn load_catalog_from_dir(catalog_root: &Path) -> Result<OntologyCatalog, String> {
    let vocab = catalog_root.join("vocabulary");
    let mut catalog = OntologyCatalog::default();

    for (_path, content) in read_yaml_files(&vocab.join("object-types"))? {
        let (sc, ls, prov) = parse_top_level_fields(&content);
        let properties = parse_properties_block(&content);
        catalog.object_types.push(ObjectTypeDecl {
            name: sc.get("name").cloned().unwrap_or_default(),
            version: sc.get("version").cloned().unwrap_or_default(),
            key_field: sc.get("key").cloned().unwrap_or_default(),
            description: sc.get("description").cloned().unwrap_or_default(),
            properties,
            query_terms: ls.get("query_terms").cloned().unwrap_or_default(),
            provenance_hash: prov,
        });
    }

    for (_path, content) in read_yaml_files(&vocab.join("link-types"))? {
        let (sc, ls, prov) = parse_top_level_fields(&content);
        catalog.link_types.push(LinkTypeDecl {
            name: sc.get("name").cloned().unwrap_or_default(),
            version: sc.get("version").cloned().unwrap_or_default(),
            from_type: sc.get("from_type").cloned().unwrap_or_default(),
            to_type: sc.get("to_type").cloned().unwrap_or_default(),
            cardinality: sc.get("cardinality").cloned().unwrap_or_default(),
            is_transitive: sc.get("is_transitive").is_some_and(|v| parse_bool(v)),
            is_causal: sc.get("is_causal").is_some_and(|v| parse_bool(v)),
            temporal_order: sc.get("temporal_order").is_some_and(|v| parse_bool(v)),
            order_by_property: sc.get("order_by_property").cloned(),
            forward_role: sc.get("forward_role").cloned(),
            reverse_role: sc.get("reverse_role").cloned(),
            semantic_traits: ls.get("semantic_traits").cloned().unwrap_or_default(),
            description: sc.get("description").cloned().unwrap_or_default(),
            causal_polarity: sc.get("causal_polarity").cloned(),
            mechanism_kind: sc.get("mechanism_kind").cloned(),
            propagation_lag_seconds: sc
                .get("propagation_lag_seconds")
                .and_then(|v| v.parse::<u32>().ok()),
            unless_guard_predicates: ls
                .get("unless_guard_predicates")
                .cloned()
                .unwrap_or_default(),
            provenance_hash: prov,
        });
    }

    for (_path, content) in read_yaml_files(&vocab.join("interface-types"))? {
        let (sc, ls, prov) = parse_top_level_fields(&content);
        let props = parse_properties_block(&content);
        let required_properties: Vec<String> = props
            .into_iter()
            .filter_map(|(k, v)| if v.required { Some(k) } else { None })
            .collect();
        catalog.interface_types.push(InterfaceTypeDecl {
            name: sc.get("name").cloned().unwrap_or_default(),
            version: sc.get("version").cloned().unwrap_or_default(),
            required_properties,
            required_links: ls.get("required_links").cloned().unwrap_or_default(),
            supported_actions: ls.get("supported_actions").cloned().unwrap_or_default(),
            extends: ls.get("extends").cloned().unwrap_or_default(),
            description: sc.get("description").cloned().unwrap_or_default(),
            provenance_hash: prov,
        });
    }

    for (_path, content) in read_yaml_files(&vocab.join("interface-implementations"))? {
        let (sc, ls, _prov) = parse_top_level_fields(&content);
        catalog.interface_implementations.push(InterfaceImplDecl {
            interface: sc.get("interface").cloned().unwrap_or_default(),
            object_types: ls.get("object_types").cloned().unwrap_or_default(),
        });
    }

    for (_path, content) in read_yaml_files(&vocab.join("function-types"))? {
        let (sc, _ls, prov) = parse_top_level_fields(&content);
        catalog.function_types.push(FunctionTypeDecl {
            name: sc.get("name").cloned().unwrap_or_default(),
            version: sc.get("version").cloned().unwrap_or_default(),
            kind: sc.get("kind").cloned().unwrap_or_default(),
            artifact_digest: sc.get("artifact_digest").cloned().unwrap_or_default(),
            publisher: sc.get("publisher").cloned().unwrap_or_default(),
            execution_authority: sc.get("execution_authority").is_some_and(|v| parse_bool(v)),
            timeout_seconds: sc
                .get("timeout_seconds")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(30),
            max_output_bytes: sc
                .get("max_output_bytes")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(262_144),
            network_allowed: sc.get("network_allowed").is_some_and(|v| parse_bool(v)),
            credentials_allowed: sc.get("credentials_allowed").is_some_and(|v| parse_bool(v)),
            required_role: sc
                .get("required_role")
                .cloned()
                .unwrap_or_else(|| String::from("reader")),
            provenance_hash: prov,
        });
    }

    for (_path, content) in read_yaml_files(&catalog_root.join("action-types"))? {
        let (sc, _ls, prov) = parse_top_level_fields(&content);
        catalog.action_types.push(ActionTypeDecl {
            name: sc.get("name").cloned().unwrap_or_default(),
            version: sc.get("version").cloned().unwrap_or_default(),
            operation: sc.get("operation").cloned().unwrap_or_default(),
            rollback_contract: sc.get("rollback_contract").cloned().unwrap_or_default(),
            irreversible: sc.get("irreversible").is_some_and(|v| parse_bool(v)),
            default_mode: sc
                .get("default_mode")
                .cloned()
                .unwrap_or_else(|| String::from("shadow")),
            provenance_hash: prov,
        });
    }

    let ts_path = vocab.join("time-series-specs.yaml");
    if ts_path.is_file() {
        let ts_content = std::fs::read_to_string(&ts_path)
            .map_err(|e| format!("failed to read {}: {e}", ts_path.display()))?;
        let mut in_specs = false;
        let mut cur: Option<TimeSeriesSpecDecl> = None;
        for raw_line in ts_content.lines() {
            let cleaned = strip_comment(raw_line);
            let trimmed = cleaned.trim();
            if trimmed.is_empty() {
                continue;
            }
            if leading_spaces(cleaned) == 0 {
                in_specs = trimmed == "specs:";
                continue;
            }
            if !in_specs {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("- ") {
                if let Some(prev) = cur.take() {
                    catalog.time_series_specs.push(prev);
                }
                let mut decl = TimeSeriesSpecDecl::default();
                if let Some((k, v)) = rest.split_once(':') {
                    if k.trim() == "concept" {
                        decl.concept = unquote_scalar(v);
                    }
                }
                cur = Some(decl);
            } else if let (Some(ref mut decl), Some((k, v))) = (cur.as_mut(), trimmed.split_once(':')) {
                match unquote_scalar(k).as_str() {
                    "concept" => decl.concept = unquote_scalar(v),
                    "version" => decl.version = unquote_scalar(v),
                    "aggregation" => decl.aggregation = unquote_scalar(v),
                    "unit" => decl.unit = unquote_scalar(v),
                    "cadence_seconds" => decl.cadence_seconds = unquote_scalar(v).parse().unwrap_or(0),
                    "allow_interpolation" => decl.allow_interpolation = parse_bool(v),
                    "hot_retention_days" => decl.hot_retention_days = unquote_scalar(v).parse().unwrap_or(0),
                    "warm_retention_days" => decl.warm_retention_days = unquote_scalar(v).parse().unwrap_or(0),
                    "cold_retention_days" => decl.cold_retention_days = unquote_scalar(v).parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        if let Some(last) = cur.take() {
            catalog.time_series_specs.push(last);
        }
    }

    Ok(catalog)
}

/// Build an atomic PostgreSQL synchronization bundle from a validated `OntologyCatalog`.
pub fn build_sync_bundle(
    catalog: &OntologyCatalog,
) -> Result<(CatalogValidationSummary, OntologyRelease, OntologyCatalogSyncBundle), String> {
    let summary = validate_catalog(catalog).map_err(|errs| errs.join("; "))?;
    let release = build_ontology_release(catalog);

    let object_types: Vec<OntologyObjectTypeRow> = catalog
        .object_types
        .iter()
        .map(|ot| {
            let mut pmap = Map::new();
            for (k, p) in &ot.properties {
                pmap.insert(
                    k.clone(),
                    json!({
                        "type": p.prop_type,
                        "required": p.required,
                        "access_scope": if p.access_scope.is_empty() { "reader" } else { p.access_scope.as_str() },
                        "purpose_binding": p.purpose_binding,
                        "query_terms": p.query_terms
                    }),
                );
            }
            OntologyObjectTypeRow {
                name: ot.name.clone(),
                version: ot.version.clone(),
                key_field: ot.key_field.clone(),
                properties_json: Value::Object(pmap).to_string(),
                description: ot.description.clone(),
            }
        })
        .collect();

    let link_types: Vec<OntologyLinkTypeRow> = catalog
        .link_types
        .iter()
        .map(|lt| OntologyLinkTypeRow {
            name: lt.name.clone(),
            version: lt.version.clone(),
            from_type: lt.from_type.clone(),
            to_type: lt.to_type.clone(),
            cardinality: lt.cardinality.clone(),
            is_transitive: lt.is_transitive,
            is_causal: lt.is_causal,
            temporal_order: lt.temporal_order,
            order_by_property: lt.order_by_property.clone(),
            description: lt.description.clone(),
        })
        .collect();

    let nodes: Vec<Value> = catalog
        .object_types
        .iter()
        .map(|ot| {
            json!({
                "id": ot.name,
                "label": ot.name,
                "version": ot.version,
                "key_field": ot.key_field,
                "description": ot.description,
                "property_count": ot.properties.len()
            })
        })
        .collect();
    let edges: Vec<Value> = catalog
        .link_types
        .iter()
        .map(|lt| {
            json!({
                "name": lt.name,
                "from": lt.from_type,
                "to": lt.to_type,
                "cardinality": lt.cardinality,
                "is_causal": lt.is_causal,
                "is_transitive": lt.is_transitive,
                "forward_role": lt.forward_role,
                "reverse_role": lt.reverse_role,
                "semantic_traits": lt.semantic_traits
            })
        })
        .collect();

    let graph_projection = json!({
        "schema_version": "1.0.0",
        "ontology_release_digest": release.digest,
        "object_type_count": catalog.object_types.len(),
        "link_type_count": catalog.link_types.len(),
        "action_type_count": catalog.action_types.len(),
        "interface_type_count": catalog.interface_types.len(),
        "function_type_count": catalog.function_types.len(),
        "nodes": nodes,
        "edges": edges
    });

    let bundle = OntologyCatalogSyncBundle {
        object_types,
        link_types,
        release: OntologyReleaseRow {
            digest: release.digest.clone(),
            manifest_json: release.to_manifest_json().to_string(),
        },
        graph_projection_json: graph_projection.to_string(),
        prune_unreferenced_legacy_links: vec![String::from("follows")],
    };
    Ok((summary, release, bundle))
}

pub fn validate_catalog_on_disk() -> Result<(CatalogValidationSummary, OntologyRelease), String> {
    let root = resolve_catalog_root();
    let catalog = load_catalog_from_dir(&root)?;
    let (summary, release, _bundle) = build_sync_bundle(&catalog)?;
    Ok((summary, release))
}

pub async fn sync_catalog_to_postgres_from_env() -> Result<OntologyCatalogSyncReceipt, String> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .map_err(|_| String::from("FDAI_DATABASE_URL is not configured"))?;
    let cfg = PgConnectionConfig::from_dsn(&dsn)?;
    let root = resolve_catalog_root();
    let catalog = load_catalog_from_dir(&root)?;
    let (_summary, _release, bundle) = build_sync_bundle(&catalog)?;
    sync_ontology_catalog(&cfg, &bundle).await
}

async fn authenticate_request(
    headers: &HeaderMap,
    required_roles: &[OperatorRole],
) -> Result<(), Response> {
    let auth = OperatorAuthenticator::from_env().map_err(|err| {
        fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "auth_unavailable",
                "execution_authority": false,
                "error": err
            }),
        )
    })?;
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    auth.require_any(auth_header, required_roles)
        .await
        .map(|_| ())
        .map_err(|err| {
            let status = match err {
                AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
                AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
            };
            fdai_http_runtime::json_no_store(
                status,
                json!({
                    "status": "denied",
                    "execution_authority": false,
                    "error": err.message()
                }),
            )
        })
}

async fn handle_validate_catalog(headers: HeaderMap) -> Response {
    const VALIDATE_ROLES: &[OperatorRole] = &[
        OperatorRole::Reader,
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = authenticate_request(&headers, VALIDATE_ROLES).await {
        return resp;
    }
    match validate_catalog_on_disk() {
        Ok((summary, release)) => fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({
                "status": "valid",
                "execution_authority": false,
                "ontology_release_digest": release.digest,
                "declaration_count": release.declarations.len(),
                "object_type_count": summary.object_type_count,
                "link_type_count": summary.link_type_count,
                "interface_type_count": summary.interface_type_count,
                "function_type_count": summary.function_type_count,
                "action_type_count": summary.action_type_count,
                "isolated_object_types": summary.isolated_object_types
            }),
        ),
        Err(err) => fdai_http_runtime::json_no_store(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "status": "invalid",
                "execution_authority": false,
                "error": err
            }),
        ),
    }
}

async fn handle_sync_catalog(headers: HeaderMap) -> Response {
    const SYNC_ROLES: &[OperatorRole] = &[OperatorRole::Approver, OperatorRole::Owner];
    if let Err(resp) = authenticate_request(&headers, SYNC_ROLES).await {
        return resp;
    }
    match sync_catalog_to_postgres_from_env().await {
        Ok(receipt) => fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({
                "status": "synced",
                "execution_authority": false,
                "object_types_synced": receipt.object_types_synced,
                "link_types_synced": receipt.link_types_synced,
                "ontology_release_digest": receipt.release_digest,
                "legacy_links_pruned": receipt.legacy_links_pruned
            }),
        ),
        Err(err) => fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "sync_failed",
                "execution_authority": false,
                "error": err
            }),
        ),
    }
}

pub fn build_ontology_catalog_routes() -> Router {
    Router::new()
        .route("/ontology/catalog/validate", get(handle_validate_catalog))
        .route("/ontology/catalog/sync", post(handle_sync_catalog))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_validates_live_repository_rule_catalog() -> Result<(), String> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../rule-catalog");
        let catalog = load_catalog_from_dir(&root)?;
        let (summary, release, bundle) = build_sync_bundle(&catalog)?;
        assert!(summary.object_type_count >= 95);
        assert!(summary.link_type_count >= 145);
        assert_eq!(summary.interface_type_count, 7);
        assert!(summary.function_type_count >= 6);
        assert!(summary.action_type_count >= 58);
        assert!(
            summary.isolated_object_types.is_empty(),
            "expected zero isolated ObjectTypes, got: {:?}",
            summary.isolated_object_types
        );
        assert!(release.digest.starts_with("sha256:"));
        assert_eq!(bundle.object_types.len(), summary.object_type_count);
        assert_eq!(bundle.link_types.len(), summary.link_type_count);
        Ok(())
    }
}
