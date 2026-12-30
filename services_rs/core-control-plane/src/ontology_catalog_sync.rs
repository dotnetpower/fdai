// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

fn text(doc: &Value, key: &str) -> Option<String> {
    match doc.get(key)? {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn flag(doc: &Value, key: &str) -> bool {
    doc.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn number<T: TryFrom<u64>>(doc: &Value, key: &str) -> Option<T> {
    doc.get(key)?.as_u64().and_then(|n| T::try_from(n).ok())
}

fn text_list(doc: &Value, key: &str) -> Vec<String> {
    doc.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn provenance_hash(doc: &Value) -> Option<String> {
    text(doc.get("provenance")?, "content_hash").filter(|h| !h.is_empty())
}

fn property_decls(doc: &Value) -> BTreeMap<String, PropertyDecl> {
    let Some(properties) = doc.get("properties").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    properties
        .iter()
        .map(|(name, body)| {
            let decl = PropertyDecl {
                prop_type: text(body, "type").unwrap_or_else(|| String::from("string")),
                required: flag(body, "required"),
                access_scope: text(body, "access_scope").unwrap_or_else(|| String::from("reader")),
                purpose_binding: text_list(body, "purpose_binding"),
                query_terms: text_list(body, "query_terms"),
                description: text(body, "description").unwrap_or_default(),
            };
            (name.clone(), decl)
        })
        .collect()
}

fn parse_yaml_file(path: &Path) -> Result<Value, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
    if meta.len() > MAX_YAML_FILE_BYTES {
        return Err(format!(
            "file {} exceeds max YAML byte cap ({MAX_YAML_FILE_BYTES})",
            path.display()
        ));
    }
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    crate::catalog_yaml::parse(&content).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_yaml_files(dir: &Path) -> Result<Vec<Value>, String> {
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
    paths.iter().map(|path| parse_yaml_file(path)).collect()
}

/// Load the complete ontology catalog from `rule-catalog/` on disk.
pub fn load_catalog_from_dir(catalog_root: &Path) -> Result<OntologyCatalog, String> {
    let vocab = catalog_root.join("vocabulary");
    let mut catalog = OntologyCatalog::default();

    for doc in read_yaml_files(&vocab.join("object-types"))? {
        catalog.object_types.push(ObjectTypeDecl {
            name: text(&doc, "name").unwrap_or_default(),
            version: text(&doc, "version").unwrap_or_default(),
            key_field: text(&doc, "key").unwrap_or_default(),
            description: text(&doc, "description").unwrap_or_default(),
            properties: property_decls(&doc),
            query_terms: text_list(&doc, "query_terms"),
            provenance_hash: provenance_hash(&doc),
        });
    }

    for doc in read_yaml_files(&vocab.join("link-types"))? {
        catalog.link_types.push(LinkTypeDecl {
            name: text(&doc, "name").unwrap_or_default(),
            version: text(&doc, "version").unwrap_or_default(),
            from_type: text(&doc, "from_type").unwrap_or_default(),
            to_type: text(&doc, "to_type").unwrap_or_default(),
            cardinality: text(&doc, "cardinality").unwrap_or_default(),
            is_transitive: flag(&doc, "is_transitive"),
            is_causal: flag(&doc, "is_causal"),
            temporal_order: flag(&doc, "temporal_order"),
            order_by_property: text(&doc, "order_by_property"),
            forward_role: text(&doc, "forward_role"),
            reverse_role: text(&doc, "reverse_role"),
            semantic_traits: text_list(&doc, "semantic_traits"),
            description: text(&doc, "description").unwrap_or_default(),
            causal_polarity: text(&doc, "causal_polarity"),
            mechanism_kind: text(&doc, "mechanism_kind"),
            propagation_lag_seconds: number(&doc, "propagation_lag_seconds"),
            unless_guard_predicates: text_list(&doc, "unless_guard_predicates"),
            provenance_hash: provenance_hash(&doc),
        });
    }

    for doc in read_yaml_files(&vocab.join("interface-types"))? {
        catalog.interface_types.push(InterfaceTypeDecl {
            name: text(&doc, "name").unwrap_or_default(),
            version: text(&doc, "version").unwrap_or_default(),
            required_properties: property_decls(&doc)
                .into_iter()
                .filter_map(|(name, decl)| decl.required.then_some(name))
                .collect(),
            required_links: text_list(&doc, "required_links"),
            supported_actions: text_list(&doc, "supported_actions"),
            extends: text_list(&doc, "extends"),
            description: text(&doc, "description").unwrap_or_default(),
            provenance_hash: provenance_hash(&doc),
        });
    }

    for doc in read_yaml_files(&vocab.join("interface-implementations"))? {
        catalog.interface_implementations.push(InterfaceImplDecl {
            interface: text(&doc, "interface").unwrap_or_default(),
            object_types: text_list(&doc, "object_types"),
        });
    }

    for doc in read_yaml_files(&vocab.join("function-types"))? {
        catalog.function_types.push(FunctionTypeDecl {
            name: text(&doc, "name").unwrap_or_default(),
            version: text(&doc, "version").unwrap_or_default(),
            kind: text(&doc, "kind").unwrap_or_default(),
            artifact_digest: text(&doc, "artifact_digest").unwrap_or_default(),
            publisher: text(&doc, "publisher").unwrap_or_default(),
            execution_authority: flag(&doc, "execution_authority"),
            timeout_seconds: number(&doc, "timeout_seconds").unwrap_or(30),
            max_output_bytes: number(&doc, "max_output_bytes").unwrap_or(262_144),
            network_allowed: flag(&doc, "network_allowed"),
            credentials_allowed: flag(&doc, "credentials_allowed"),
            required_role: text(&doc, "required_role").unwrap_or_else(|| String::from("reader")),
            provenance_hash: provenance_hash(&doc),
        });
    }

    for doc in read_yaml_files(&catalog_root.join("action-types"))? {
        catalog.action_types.push(ActionTypeDecl {
            name: text(&doc, "name").unwrap_or_default(),
            version: text(&doc, "version").unwrap_or_default(),
            operation: text(&doc, "operation").unwrap_or_default(),
            rollback_contract: text(&doc, "rollback_contract").unwrap_or_default(),
            irreversible: flag(&doc, "irreversible"),
            default_mode: text(&doc, "default_mode").unwrap_or_else(|| String::from("shadow")),
            provenance_hash: provenance_hash(&doc),
        });
    }

    let ts_path = vocab.join("time-series-specs.yaml");
    if ts_path.is_file() {
        let doc = parse_yaml_file(&ts_path)?;
        for spec in doc.get("specs").and_then(Value::as_array).into_iter().flatten() {
            catalog.time_series_specs.push(TimeSeriesSpecDecl {
                concept: text(spec, "concept").unwrap_or_default(),
                version: text(spec, "version").unwrap_or_default(),
                aggregation: text(spec, "aggregation").unwrap_or_default(),
                unit: text(spec, "unit").unwrap_or_default(),
                cadence_seconds: number(spec, "cadence_seconds").unwrap_or(0),
                allow_interpolation: flag(spec, "allow_interpolation"),
                hot_retention_days: number(spec, "hot_retention_days").unwrap_or(0),
                warm_retention_days: number(spec, "warm_retention_days").unwrap_or(0),
                cold_retention_days: number(spec, "cold_retention_days").unwrap_or(0),
            });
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

pub(crate) fn load_sync_bundle() -> Result<OntologyCatalogSyncBundle, String> {
    let catalog = load_catalog_from_dir(&resolve_catalog_root())?;
    build_sync_bundle(&catalog).map(|(_, _, bundle)| bundle)
}

pub async fn sync_catalog_to_postgres_from_env() -> Result<OntologyCatalogSyncReceipt, String> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .map_err(|_| String::from("FDAI_DATABASE_URL is not configured"))?;
    let cfg = PgConnectionConfig::from_dsn(&dsn)?;
    sync_ontology_catalog(&cfg, &load_sync_bundle()?).await
}

async fn authenticate_request(
    headers: &HeaderMap,
    required_roles: &[OperatorRole],
) -> Result<(), Response> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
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
        assert!(summary.interface_type_count >= 9);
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
