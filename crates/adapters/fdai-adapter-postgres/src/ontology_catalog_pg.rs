// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL Ontology Catalog & Release Sync SQL Builders and Atomic Executor.
//!
//! Synchronizes validated ontology declarations (`ontology_object_type`, `ontology_link_type`,
//! `ontology_release`, and `state_kv['operator-projection:operations:ontology.graph']`) in a
//! single PostgreSQL transaction using injection-safe literal quoting (`pg_quote_literal`).

use crate::{pg_quote_literal, PgConnectionConfig, PgWireClient};

pub const CATALOG_SYNC_ADVISORY_LOCK: i64 = 8_419_450_002;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OntologyObjectTypeRow {
    pub name: String,
    pub version: String,
    pub key_field: String,
    pub properties_json: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OntologyLinkTypeRow {
    pub name: String,
    pub version: String,
    pub from_type: String,
    pub to_type: String,
    pub cardinality: String,
    pub is_transitive: bool,
    pub is_causal: bool,
    pub temporal_order: bool,
    pub order_by_property: Option<String>,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OntologyReleaseRow {
    pub digest: String,
    pub manifest_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OntologyCatalogSyncBundle {
    pub object_types: Vec<OntologyObjectTypeRow>,
    pub link_types: Vec<OntologyLinkTypeRow>,
    pub release: OntologyReleaseRow,
    pub graph_projection_json: String,
    pub prune_unreferenced_legacy_links: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OntologyCatalogSyncReceipt {
    pub object_types_synced: usize,
    pub link_types_synced: usize,
    pub release_digest: String,
    pub legacy_links_pruned: usize,
}

fn is_valid_sha256_digest(s: &str) -> bool {
    match s.strip_prefix("sha256:") {
        Some(hex) => {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

pub fn build_upsert_object_type_sql(row: &OntologyObjectTypeRow) -> Result<String, &'static str> {
    if row.name.trim().is_empty()
        || row.version.trim().is_empty()
        || row.key_field.trim().is_empty()
    {
        return Err("object_type name, version, and key_field must be non-empty");
    }
    let name_q = pg_quote_literal(row.name.trim());
    let ver_q = pg_quote_literal(row.version.trim());
    let key_q = pg_quote_literal(row.key_field.trim());
    let props_q = pg_quote_literal(if row.properties_json.trim().is_empty() {
        "{}"
    } else {
        row.properties_json.trim()
    });
    let desc_q = pg_quote_literal(row.description.trim());
    Ok(format!(
        "INSERT INTO ontology_object_type (name, version, key_field, properties, description) \
         VALUES ({name_q}, {ver_q}, {key_q}, {props_q}::jsonb, {desc_q}) \
         ON CONFLICT (name) DO UPDATE SET \
             version = EXCLUDED.version, \
             key_field = EXCLUDED.key_field, \
             properties = EXCLUDED.properties, \
             description = EXCLUDED.description"
    ))
}

pub fn build_upsert_link_type_sql(row: &OntologyLinkTypeRow) -> Result<String, &'static str> {
    if row.name.trim().is_empty()
        || row.version.trim().is_empty()
        || row.from_type.trim().is_empty()
        || row.to_type.trim().is_empty()
    {
        return Err("link_type name, version, from_type, and to_type must be non-empty");
    }
    if !matches!(
        row.cardinality.as_str(),
        "one_to_one" | "one_to_many" | "many_to_one" | "many_to_many"
    ) {
        return Err("link_type cardinality must be canonical");
    }
    let name_q = pg_quote_literal(row.name.trim());
    let ver_q = pg_quote_literal(row.version.trim());
    let from_q = pg_quote_literal(row.from_type.trim());
    let to_q = pg_quote_literal(row.to_type.trim());
    let card_q = pg_quote_literal(row.cardinality.trim());
    let desc_q = pg_quote_literal(row.description.trim());
    let ord_sql = match row
        .order_by_property
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(prop) => pg_quote_literal(prop),
        None => String::from("NULL"),
    };
    Ok(format!(
        "INSERT INTO ontology_link_type \
             (name, version, from_type, to_type, cardinality, is_transitive, is_causal, temporal_order, order_by_property, description) \
         VALUES ({name_q}, {ver_q}, {from_q}, {to_q}, {card_q}, {}, {}, {}, {ord_sql}, {desc_q}) \
         ON CONFLICT (name) DO UPDATE SET \
             version = EXCLUDED.version, \
             from_type = EXCLUDED.from_type, \
             to_type = EXCLUDED.to_type, \
             cardinality = EXCLUDED.cardinality, \
             is_transitive = EXCLUDED.is_transitive, \
             is_causal = EXCLUDED.is_causal, \
             temporal_order = EXCLUDED.temporal_order, \
             order_by_property = EXCLUDED.order_by_property, \
             description = EXCLUDED.description",
        row.is_transitive, row.is_causal, row.temporal_order
    ))
}

pub fn build_upsert_ontology_release_sql(row: &OntologyReleaseRow) -> Result<String, &'static str> {
    if !is_valid_sha256_digest(row.digest.trim()) {
        return Err("ontology_release digest must be sha256:<64hex>");
    }
    if row.manifest_json.trim().is_empty() {
        return Err("ontology_release manifest_json must be non-empty");
    }
    let dig_q = pg_quote_literal(row.digest.trim());
    let man_q = pg_quote_literal(row.manifest_json.trim());
    Ok(format!(
        "INSERT INTO ontology_release (digest, manifest) \
         VALUES ({dig_q}, {man_q}::jsonb) \
         ON CONFLICT (digest) DO NOTHING"
    ))
}

pub fn build_upsert_graph_projection_kv_sql(projection_json: &str) -> Result<String, &'static str> {
    if projection_json.trim().is_empty() {
        return Err("graph projection json must be non-empty");
    }
    let val_q = pg_quote_literal(projection_json.trim());
    Ok(format!(
        "INSERT INTO state_kv (key, value, updated_at) \
         VALUES ('operator-projection:operations:ontology.graph', {val_q}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
    ))
}

pub fn build_prune_unreferenced_link_type_sql(
    link_type_name: &str,
) -> Result<String, &'static str> {
    let trimmed = link_type_name.trim();
    if trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("invalid link_type name for legacy prune");
    }
    let name_q = pg_quote_literal(trimmed);
    Ok(format!(
        "DELETE FROM ontology_link_type \
         WHERE name = {name_q} \
           AND NOT EXISTS (SELECT 1 FROM ontology_link WHERE link_type = {name_q})"
    ))
}

/// Atomically synchronize the full ontology catalog, release row, and graph projection KV.
pub async fn sync_ontology_catalog(
    cfg: &PgConnectionConfig,
    bundle: &OntologyCatalogSyncBundle,
) -> Result<OntologyCatalogSyncReceipt, String> {
    let mut statements: Vec<String> = Vec::with_capacity(
        bundle.object_types.len()
            + bundle.link_types.len()
            + bundle.prune_unreferenced_legacy_links.len()
            + 2,
    );
    for ot in &bundle.object_types {
        statements.push(build_upsert_object_type_sql(ot).map_err(String::from)?);
    }
    for lt in &bundle.link_types {
        statements.push(build_upsert_link_type_sql(lt).map_err(String::from)?);
    }
    statements.push(build_upsert_ontology_release_sql(&bundle.release).map_err(String::from)?);
    statements.push(
        build_upsert_graph_projection_kv_sql(&bundle.graph_projection_json)
            .map_err(String::from)?,
    );
    let mut prune_sqls = Vec::with_capacity(bundle.prune_unreferenced_legacy_links.len());
    for legacy in &bundle.prune_unreferenced_legacy_links {
        prune_sqls.push(build_prune_unreferenced_link_type_sql(legacy).map_err(String::from)?);
    }

    let mut client = PgWireClient::connect(cfg).await?;
    client.simple_query("BEGIN").await?;
    let lock_sql = format!("SELECT pg_advisory_xact_lock({CATALOG_SYNC_ADVISORY_LOCK})");
    if let Err(err) = client.simple_query(&lock_sql).await {
        let _ = client.simple_query("ROLLBACK").await;
        let _ = client.terminate().await;
        return Err(err);
    }
    let exec_res: Result<(), String> = async {
        for sql in &statements {
            client.simple_query(sql).await?;
        }
        for psql in &prune_sqls {
            client.simple_query(psql).await?;
        }
        Ok(())
    }
    .await;

    match exec_res {
        Ok(()) => {
            client.simple_query("COMMIT").await?;
            let _ = client.terminate().await;
            Ok(OntologyCatalogSyncReceipt {
                object_types_synced: bundle.object_types.len(),
                link_types_synced: bundle.link_types.len(),
                release_digest: bundle.release.digest.clone(),
                legacy_links_pruned: prune_sqls.len(),
            })
        }
        Err(err) => {
            let _ = client.simple_query("ROLLBACK").await;
            let _ = client.terminate().await;
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ontology_catalog_sql_builders_enforce_safety_and_schema() -> Result<(), &'static str> {
        let ot_sql = build_upsert_object_type_sql(&OntologyObjectTypeRow {
            name: String::from("Incident"),
            version: String::from("1.0.0"),
            key_field: String::from("id"),
            properties_json: String::from("{\"id\":{\"type\":\"string\"}}"),
            description: String::from("Operational episode"),
        })?;
        assert!(ot_sql.contains("INSERT INTO ontology_object_type"));
        assert!(ot_sql.contains("ON CONFLICT (name) DO UPDATE"));

        let lt_sql = build_upsert_link_type_sql(&OntologyLinkTypeRow {
            name: String::from("incident_affects_resource"),
            version: String::from("1.0.0"),
            from_type: String::from("Incident"),
            to_type: String::from("Resource"),
            cardinality: String::from("many_to_many"),
            is_transitive: false,
            is_causal: false,
            temporal_order: false,
            order_by_property: None,
            description: String::from("Links Incident to Resource"),
        })?;
        assert!(lt_sql.contains("INSERT INTO ontology_link_type"));
        assert!(lt_sql.contains("'many_to_many'"));

        let bad_rel = build_upsert_ontology_release_sql(&OntologyReleaseRow {
            digest: String::from("not-a-digest"),
            manifest_json: String::from("{}"),
        });
        assert!(bad_rel.is_err());

        let ok_rel = build_upsert_ontology_release_sql(&OntologyReleaseRow {
            digest: String::from(
                "sha256:a265391091be25ee6137e619bf30baefc547b7b98602f582db66f3d960e512a5",
            ),
            manifest_json: String::from("{\"schema_version\":\"1.0.0\",\"digest\":\"sha256:a265391091be25ee6137e619bf30baefc547b7b98602f582db66f3d960e512a5\",\"declarations\":[]}"),
        })?;
        assert!(ok_rel.contains("INSERT INTO ontology_release"));

        let prune_sql = build_prune_unreferenced_link_type_sql("follows")?;
        assert!(prune_sql.contains("NOT EXISTS (SELECT 1 FROM ontology_link"));
        assert!(build_prune_unreferenced_link_type_sql("follows; DROP TABLE x").is_err());
        Ok(())
    }
}
