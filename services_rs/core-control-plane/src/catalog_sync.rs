// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Content-addressed synchronization of the repository catalogs into PostgreSQL.
//!
//! The process builds every projection from the catalog files it was shipped with and hashes the
//! result. A run is needed when that digest differs from the one recorded in the database, when the
//! last run did not finish, or when a stored projection no longer matches. Every write is an upsert
//! or an atomic replacement, so an interrupted run is repaired by running it again.

use crate::catalog_materializer::{
    self as catalogs, CatalogMaterializeReceipt, CatalogSearchDoc, PgTextArray,
};
use crate::catalog_types::TypeGraph;
use crate::ontology_catalog_sync::load_sync_bundle;
use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_http_runtime::pg_adapter::ontology_catalog_pg::{
    sync_ontology_catalog, OntologyCatalogSyncBundle,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::path::Path;
use std::time::Duration;

const SYNC_STATE_KEY: &str = "catalog-sync:repository";
const ONTOLOGY_GRAPH_KEY: &str = "operator-projection:operations:ontology.graph";
/// Raise this when the way a projection is stored changes while its content does not.
const STORAGE_VERSION: u32 = 2;
const SYNC_ADVISORY_LOCK: i64 = 8_419_450_003;
/// Waits before each startup attempt; the database can come up after this process.
const STARTUP_ATTEMPT_DELAYS_SECS: [u64; 4] = [0, 15, 60, 300];

struct Projection {
    key: &'static str,
    revision: String,
    json: String,
}

/// Everything one run writes, derived only from files and environment settings.
pub(crate) struct CatalogBuild {
    projections: Vec<Projection>,
    workflows: Value,
    action_catalog_revision: String,
    curated_rules: Vec<Value>,
    /// False when a curated rule file could not be read, which forbids pruning Rule nodes.
    curated_rules_complete: bool,
    types: Result<TypeGraph, String>,
    search_documents: Vec<CatalogSearchDoc>,
    ontology: Result<OntologyCatalogSyncBundle, String>,
    receipt: CatalogMaterializeReceipt,
}

impl CatalogBuild {
    pub(crate) fn from_repository(root: &Path) -> Self {
        let (rules, curated_rules_count, collected_rules_count) =
            catalogs::build_rule_list_projection(root);
        let (best_practices, best_practices_count) = catalogs::build_best_practice_projection(root);
        let (wara, wara_count) = catalogs::build_wara_projection(root);
        let (mcsb, mcsb_assessment, mcsb_controls_count) = catalogs::build_mcsb_projections(root);
        let (caf, caf_count) = catalogs::build_caf_projection(root);
        let (action_types, action_types_count) = catalogs::build_action_types(root);
        let (workflows, workflows_count) = catalogs::build_workflow_catalog(root);
        let (stewardship, stewardship_agents_count) = catalogs::build_stewardship_projection(root);
        let (capabilities, capabilities_count) = catalogs::build_capabilities_projection(root);

        let curated_rules = rules_of(&rules);
        let search_documents = catalogs::build_catalog_search_documents(&rules);
        let projections: Vec<Projection> = [
            (catalogs::RULE_LIST_KEY, rules),
            (catalogs::BEST_PRACTICE_LIST_KEY, best_practices),
            (catalogs::WARA_LIST_KEY, wara),
            (catalogs::MCSB_LIST_KEY, mcsb),
            (catalogs::MCSB_ASSESSMENT_LIST_KEY, mcsb_assessment),
            (catalogs::CAF_LIST_KEY, caf),
            (catalogs::ACTION_TYPE_LIST_KEY, action_types),
            (catalogs::WORKFLOW_CATALOG_KEY, workflows.clone()),
            (catalogs::STEWARDSHIP_KEY, stewardship),
            (catalogs::CAPABILITY_LIST_KEY, capabilities),
        ]
        .into_iter()
        .map(|(key, doc)| stamp_revision(key, doc))
        .collect();
        let action_catalog_revision = projections
            .iter()
            .find(|p| p.key == catalogs::ACTION_TYPE_LIST_KEY)
            .map(|p| p.revision.clone())
            .unwrap_or_default();
        let ontology = load_sync_bundle();

        let mut build = Self {
            types: TypeGraph::from_repository(root, &curated_rules),
            workflows,
            action_catalog_revision,
            curated_rules,
            curated_rules_complete: catalogs::count_curated_rule_files(root) == curated_rules_count,
            search_documents,
            ontology,
            receipt: CatalogMaterializeReceipt {
                rules_count: curated_rules_count + collected_rules_count,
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
                ..Default::default()
            },
            projections,
        };
        build.receipt.catalog_digest = build.digest();
        build
    }

    fn digest(&self) -> String {
        let mut parts = vec![format!("storage:{STORAGE_VERSION}")];
        parts.extend(self.projections.iter().map(|p| format!("{}={}", p.key, p.revision)));
        // The remaining tables derive from these projections and from the ontology declarations.
        parts.push(match &self.ontology {
            Ok(bundle) => sha256_prefixed_hex(format!("{bundle:?}").as_bytes()),
            Err(err) => format!("invalid:{err}"),
        });
        parts.push(sha256_prefixed_hex(format!("{:?}", self.types).as_bytes()));
        sha256_prefixed_hex(parts.join("\n").as_bytes())
    }

    fn release_digest(&self) -> Option<&str> {
        self.ontology.as_ref().ok().map(|b| b.release.digest.as_str())
    }
}

/// The rules of the catalog that a policy decides.
pub(crate) fn rules_of(catalog: &Value) -> Vec<Value> {
    let rules = catalog["rules"].as_array().into_iter().flatten();
    rules.filter(|rule| rule["check_logic"]["kind"] == "rego").cloned().collect()
}

/// Derive the revision from the content, so readers can tell two versions of a projection apart.
fn stamp_revision(key: &'static str, mut doc: Value) -> Projection {
    if let Some(map) = doc.as_object_mut() {
        map.remove("_revision");
    }
    let revision = sha256_prefixed_hex(doc.to_string().as_bytes());
    if let Some(map) = doc.as_object_mut() {
        map.insert(String::from("_revision"), Value::String(revision.clone()));
    }
    Projection {
        key,
        revision,
        json: doc.to_string(),
    }
}

/// Write every catalog projection, whatever the database holds now.
pub async fn materialize(
    root: &Path,
    cfg: &PgConnectionConfig,
) -> Result<CatalogMaterializeReceipt, String> {
    synchronize(root, cfg, true).await.map(|(receipt, _)| receipt)
}

/// Returns the receipt and whether anything had to be written.
pub(crate) async fn synchronize(
    root: &Path,
    cfg: &PgConnectionConfig,
    force: bool,
) -> Result<(CatalogMaterializeReceipt, bool), String> {
    let owned_root = root.to_path_buf();
    let build = tokio::task::spawn_blocking(move || CatalogBuild::from_repository(&owned_root))
        .await
        .map_err(|e| format!("catalog build task failed: {e}"))?;
    if build.curated_rules.is_empty() {
        // Without its catalog files this process would replace good projections with empty ones.
        return Err(format!("no rule catalog found under {}", root.display()));
    }

    // One writer at a time: replicas of two releases must not interleave their projections.
    let mut lock = PgWireClient::connect(cfg).await?;
    lock.simple_query(&format!("SELECT pg_advisory_lock({SYNC_ADVISORY_LOCK})"))
        .await?;
    let result = async {
        if !force && is_current(cfg, &build).await? {
            return Ok((build.receipt.clone(), false));
        }
        let receipt = apply(cfg, &build).await?;
        Ok((receipt, true))
    }
    .await;
    let _ = lock.terminate().await;
    result
}

fn single_count(value: Option<&Option<String>>) -> usize {
    value
        .and_then(Option::as_deref)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

async fn is_current(cfg: &PgConnectionConfig, build: &CatalogBuild) -> Result<bool, String> {
    let state = PgWireClient::query_once(
        cfg,
        &format!(
            "SELECT value->>'catalog_digest', value->>'status' FROM state_kv WHERE key = {}",
            pg_quote_literal(SYNC_STATE_KEY)
        ),
    )
    .await?;
    let expected_state = [
        Some(build.receipt.catalog_digest.clone()),
        Some(String::from("complete")),
    ];
    if state.rows.first().map(Vec::as_slice) != Some(expected_state.as_slice()) {
        return Ok(false);
    }

    // The record alone does not prove that the rows are still there.
    let (Ok(ontology), Ok(types)) = (&build.ontology, &build.types) else {
        return Ok(false);
    };
    let keys: Vec<String> = build.projections.iter().map(|p| pg_quote_literal(p.key)).collect();
    let stored = PgWireClient::query_once(
        cfg,
        &format!(
            "SELECT key, value->>'_revision' FROM state_kv WHERE key IN ({}) \
             UNION ALL SELECT key, value->>'ontology_release_digest' FROM state_kv WHERE key = {}",
            keys.join(", "),
            pg_quote_literal(ONTOLOGY_GRAPH_KEY)
        ),
    )
    .await?;
    let has = |key: &str, revision: &str| {
        stored.rows.iter().any(|row| {
            matches!(row.as_slice(), [Some(k), Some(r)] if k == key && r == revision)
        })
    };
    if !build.projections.iter().all(|p| has(p.key, &p.revision))
        || !has(ONTOLOGY_GRAPH_KEY, &ontology.release.digest)
    {
        return Ok(false);
    }

    let counts = PgWireClient::query_once(
        cfg,
        &format!("SELECT (SELECT count(*) FROM ontology_object_type), \
                (SELECT count(*) FROM ontology_link_type), \
                (SELECT count(*) FROM ontology_resource WHERE object_type = 'Rule'), \
                (SELECT count(*) FROM catalog_search_generation_document d \
                   JOIN catalog_search_generation g USING (generation_id) \
                   WHERE g.corpus = 'active' AND g.state = 'active'), \
                (SELECT count(*) FROM workflow_definition WHERE origin = 'upstream'), {}",
            TypeGraph::stored_counts_sql()
        ),
    )
    .await?;
    let [type_nodes, type_links] = types.counts();
    let expected = [
        ontology.object_types.len(),
        ontology.link_types.len(),
        build.curated_rules.len(),
        build.search_documents.len(),
        build.receipt.workflows_count,
        type_nodes,
        type_links,
    ];
    let row = counts.rows.first().cloned().unwrap_or_default();
    Ok(expected
        .iter()
        .enumerate()
        .all(|(i, want)| single_count(row.get(i)) >= *want))
}

async fn apply(
    cfg: &PgConnectionConfig,
    build: &CatalogBuild,
) -> Result<CatalogMaterializeReceipt, String> {
    let mut receipt = build.receipt.clone();
    // Recorded before the first write, so an interrupted run never looks complete.
    record_state(cfg, &receipt, "running").await?;

    for projection in &build.projections {
        PgWireClient::query_once(
            cfg,
            &format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                pg_quote_literal(projection.key),
                pg_quote_literal(&projection.json)
            ),
        )
        .await
        .map_err(|e| format!("{}: {e}", projection.key))?;
        receipt.keys_written += 1;
    }

    let (seeded, first_error) = catalogs::seed_builtin_workflow_definitions(
        cfg,
        &build.workflows,
        &build.action_catalog_revision,
    )
    .await;
    receipt.workflow_definitions_seeded = seeded;
    if let Some(err) = first_error {
        receipt.failures.push(format!("workflow definitions: {err}"));
    }

    // Rule nodes refer to the Rule type and release, so the ontology comes first.
    let ontology = match &build.ontology {
        Ok(bundle) => sync_ontology_catalog(cfg, bundle).await,
        Err(err) => Err(err.clone()),
    };
    match ontology {
        Ok(synced) => {
            receipt.ontology_object_types = synced.object_types_synced;
            receipt.ontology_link_types = synced.link_types_synced;
        }
        Err(err) => receipt.failures.push(format!("ontology types: {err}")),
    }
    match sync_rule_nodes(cfg, build).await {
        Ok(count) => receipt.rule_nodes_synced = count,
        Err(err) => receipt.failures.push(format!("rule nodes: {err}")),
    }
    // The links of a rule need its node.
    let types = match &build.types {
        Ok(types) => types.store(cfg, build.release_digest()).await,
        Err(err) => Err(err.clone()),
    };
    if let Err(err) = types {
        receipt.failures.push(format!("resource types: {err}"));
    }
    match replace_search_generation(cfg, build).await {
        Ok(count) => receipt.catalog_documents_seeded = count,
        Err(err) => receipt.failures.push(format!("search documents: {err}")),
    }

    let status = if receipt.failures.is_empty() {
        "complete"
    } else {
        "incomplete"
    };
    record_state(cfg, &receipt, status).await?;
    Ok(receipt)
}

async fn record_state(
    cfg: &PgConnectionConfig,
    receipt: &CatalogMaterializeReceipt,
    status: &str,
) -> Result<(), String> {
    let value = json!({
        "schema_version": "1.0.0",
        "catalog_digest": receipt.catalog_digest,
        "status": status,
        "recorded_at": fdai_http_runtime::format_utc_rfc3339_now(),
        "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
    });
    PgWireClient::query_once(
        cfg,
        &format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(SYNC_STATE_KEY),
            pg_quote_literal(&value.to_string())
        ),
    )
    .await
    .map(|_| ())
    .map_err(|e| format!("failed to record catalog sync state: {e}"))
}

/// Upsert one `Rule` node per Rego rule and drop nodes of rules that left the catalog. The
/// repository catalog is the only writer of `Rule` nodes.
async fn sync_rule_nodes(cfg: &PgConnectionConfig, build: &CatalogBuild) -> Result<usize, String> {
    let field = |rule: &Value, key: &str, fallback: &str| {
        rule.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
            .to_string()
    };
    let mut ids = Vec::new();
    let mut rows = Vec::new();
    for rule in &build.curated_rules {
        let id = field(rule, "id", "");
        let resource_type = field(rule, "resource_type", "");
        if id.is_empty() || resource_type.is_empty() {
            return Err(format!("rule `{id}` has no id or resource_type"));
        }
        let properties = json!({
            "id": id,
            "version": field(rule, "version", "1.0.0"),
            "severity": field(rule, "severity", "medium"),
            "remediates": field(rule, "remediates", ""),
            "resource_type": resource_type,
        });
        rows.push(format!(
            "({}, {}::jsonb)",
            pg_quote_literal(&id),
            pg_quote_literal(&properties.to_string())
        ));
        ids.push(pg_quote_literal(&id));
    }
    if rows.is_empty() {
        return Err(String::from("the catalog holds no Rego rule"));
    }
    let digest = build
        .release_digest()
        .map_or_else(|| String::from("NULL"), pg_quote_literal);
    let mut sql = format!(
        "SELECT set_config('fdai.ontology_writer_protocol', '2', true); \
         INSERT INTO ontology_resource \
           (id, object_type, properties, type_version, catalog_digest, updated_at) \
         SELECT v.id, 'Rule', v.properties, \
                CASE WHEN {digest} IS NOT NULL THEN t.version END, {digest}, NOW() \
         FROM (VALUES {}) AS v(id, properties), ontology_object_type t WHERE t.name = 'Rule' \
         ON CONFLICT (id) DO UPDATE SET \
           properties = ontology_resource.properties || EXCLUDED.properties, \
           type_version = COALESCE(EXCLUDED.type_version, ontology_resource.type_version), \
           catalog_digest = COALESCE(EXCLUDED.catalog_digest, ontology_resource.catalog_digest), \
           updated_at = NOW() \
         WHERE ontology_resource.object_type = 'Rule'",
        rows.join(", ")
    );
    if build.curated_rules_complete {
        let kept = ids.join(", ");
        sql.push_str(&format!(
            "; DELETE FROM ontology_link l USING ontology_resource r \
               WHERE r.id IN (l.from_id, l.to_id) AND r.object_type = 'Rule' AND r.id NOT IN ({kept}); \
             DELETE FROM ontology_resource WHERE object_type = 'Rule' AND id NOT IN ({kept})"
        ));
    }
    PgWireClient::query_once(cfg, &sql).await?;
    Ok(rows.len())
}

/// Atomically make the current rule documents the only searchable ones of the active corpus.
/// Superseded generations keep their identity row as history but lose their documents, because
/// search reads the document table without a generation filter.
async fn replace_search_generation(
    cfg: &PgConnectionConfig,
    build: &CatalogBuild,
) -> Result<usize, String> {
    let docs = &build.search_documents;
    let count = docs.len();
    if count == 0 || count > 20_000 {
        return Err(format!("{count} documents is outside 1..=20000"));
    }
    let chunk_digests: Vec<String> = docs
        .chunks(256)
        .map(|chunk| {
            let joined: Vec<&str> = chunk.iter().map(|d| d.content_hash.as_str()).collect();
            sha256_prefixed_hex(joined.join(":").as_bytes())
        })
        .collect();
    let root = sha256_prefixed_hex(chunk_digests.join("|").as_bytes());
    let inline: Vec<String> = if count <= 256 {
        docs.iter().map(|d| format!("sha256:{}", d.content_hash)).collect()
    } else {
        Vec::new()
    };
    let catalog_digest =
        sha256_prefixed_hex(format!("catalog:active:{count}:{root}").as_bytes());
    let generation_digest = sha256_prefixed_hex(
        format!("generation:active:{catalog_digest}:rust-feature-hash-384:v1").as_bytes(),
    );
    let receipt_digest =
        sha256_prefixed_hex(format!("receipt:active:{generation_digest}:{root}").as_bytes());
    let schema_digest = sha256_prefixed_hex(b"fdai.semantic_schema.v1");
    let release_digest = build
        .release_digest()
        .map_or_else(|| sha256_prefixed_hex(b"fdai.ontology_release.v1"), str::to_string);
    let id = pg_quote_literal(&format!("rule-search:active:{}", &catalog_digest[7..31]));
    let rows: Vec<String> = docs
        .iter()
        .map(|d| {
            let text = pg_quote_literal(&d.text);
            format!(
                "({id}, {}, {text}, {}, to_tsvector('english', {text}), {}::vector(384), \
                  {}, {}, {}, {}, 'rule')",
                pg_quote_literal(&d.rule_id),
                PgTextArray(&d.neighbor_ids),
                pg_quote_literal(&d.embedding_literal),
                pg_quote_literal(&d.manifest_digest),
                pg_quote_literal(&d.surface_digest),
                pg_quote_literal(&d.content_hash),
                d.ordinal,
            )
        })
        .collect();
    // fdai-ignore: fdai-ql/rust-sqli-format reason=rows hold quoted literals, a number, and PgTextArray, which quotes each item
    let sql = format!(
        "UPDATE catalog_search_generation SET state = 'retired' \
           WHERE corpus = 'active' AND state = 'active' AND generation_id <> {id}; \
         DELETE FROM catalog_search_generation_document WHERE generation_id IN \
           (SELECT generation_id FROM catalog_search_generation WHERE corpus = 'active'); \
         INSERT INTO catalog_search_generation (\
           generation_id, generation_digest, corpus, catalog_digest, semantic_schema_digest, \
           ontology_release_digest, embedding_space_id, embedding_model_version, \
           embedding_dimension, state, validation_receipt_digest, document_count, activated_at, \
           document_digest_root, document_digest_chunks, inline_document_digests\
         ) VALUES (\
           {id}, {}, 'active', {}, {}, {}, 'fdai-lexical-hash-384', 'rust-feature-hash-v1', 384, \
           'active', {}, {count}, NOW(), {}, {}::jsonb, {}::jsonb\
         ) ON CONFLICT (generation_id) DO UPDATE SET \
           state = 'active', activated_at = NOW(), \
           embedding_space_id = EXCLUDED.embedding_space_id, \
           embedding_model_version = EXCLUDED.embedding_model_version, \
           ontology_release_digest = EXCLUDED.ontology_release_digest; \
         INSERT INTO catalog_search_generation_document (\
           generation_id, rule_id, text, neighbor_ids, search_vector, embedding, \
           manifest_digest, surface_digest, content_hash, ordinal, document_kind\
         ) VALUES {}",
        pg_quote_literal(&generation_digest),
        pg_quote_literal(&catalog_digest),
        pg_quote_literal(&schema_digest),
        pg_quote_literal(&release_digest),
        pg_quote_literal(&receipt_digest),
        pg_quote_literal(&root),
        pg_quote_literal(&json!(chunk_digests).to_string()),
        pg_quote_literal(&json!(inline).to_string()),
        rows.join(", "),
    );
    PgWireClient::query_once(cfg, &sql).await?;
    Ok(count)
}

/// Bring the stored catalogs up to the release of this process without delaying startup.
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
        let root = catalogs::resolve_repo_root();
        for delay in STARTUP_ATTEMPT_DELAYS_SECS {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            if let Err(err) = catalogs::seed_initial_azure_scope_if_absent(&cfg).await {
                eprintln!("CATALOG_BOOTSTRAP_SCOPE_WARN: {err}");
            }
            match synchronize(&root, &cfg, force).await {
                Ok((receipt, false)) => {
                    eprintln!("CATALOG_BOOTSTRAP_CURRENT digest={}", receipt.catalog_digest);
                    return;
                }
                Ok((receipt, true)) if receipt.failures.is_empty() => {
                    let summary = serde_json::to_string(&receipt).unwrap_or_default();
                    eprintln!("CATALOG_BOOTSTRAP_OK {summary}");
                    return;
                }
                Ok((receipt, true)) => {
                    eprintln!("CATALOG_BOOTSTRAP_INCOMPLETE: {}", receipt.failures.join("; "));
                }
                Err(err) => eprintln!("CATALOG_BOOTSTRAP_WARN: {err}"),
            }
        }
        eprintln!("CATALOG_BOOTSTRAP_GAVE_UP: the next start tries again");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_follows_content_and_ignores_a_stale_revision() {
        let base = stamp_revision("k", json!({"rules": [{"id": "a"}], "_revision": "old"}));
        let same = stamp_revision("k", json!({"rules": [{"id": "a"}]}));
        let edited = stamp_revision("k", json!({"rules": [{"id": "b"}]}));
        assert_eq!(base.revision, same.revision);
        assert_ne!(base.revision, edited.revision);
        assert!(base.json.contains(&base.revision));
    }

    #[test]
    fn digest_is_stable_and_changes_with_any_stored_part() {
        let root = catalogs::resolve_repo_root();
        let mut build = CatalogBuild::from_repository(&root);
        let digest = build.receipt.catalog_digest.clone();
        assert_eq!(CatalogBuild::from_repository(&root).digest(), digest);
        assert!(build.curated_rules_complete, "every curated rule file must load");
        assert_eq!(build.projections.len(), 10);

        let bundle = build.ontology.as_mut().expect("valid ontology");
        bundle.link_types[0].description.push('!');
        assert_ne!(build.digest(), digest, "a link type change with the same counts");
        let bundle = build.ontology.as_mut().expect("valid ontology");
        bundle.link_types[0].description.pop();
        assert_eq!(build.digest(), digest);
        build.projections[0].revision = String::from("other");
        assert_ne!(build.digest(), digest, "a rule change with the same counts");
    }
}
