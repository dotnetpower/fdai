// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL Bitemporal Ontology, Azure Telemetry Series, and Causal Evidence SQL Builders.
//!
//! Strictly enforces SQL literal escaping (`pg_quote_literal`), finite numeric invariants,
//! `as_of` cutoff bounds (no future-sample leakage), and identifier hygiene before querying
//! PostgreSQL through `PgWireClient`.

use crate::{pg_quote_literal, PgConnectionConfig, PgQueryResult, PgWireClient};
use fdai_ports::TemporalCausalStorePort;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct CausalEdgeEvidenceRecord {
    pub subscription_id: String,
    pub cause_concept: String,
    pub relation_type: String,
    pub effect_concept: String,
    pub evidence_grade: String,
    pub optimal_lag_seconds: i64,
    pub granger_r2_gain: f64,
    pub confounder_controlled: bool,
    pub counterfactual_verified: bool,
    pub evidence_cutoff_iso: String,
    pub graph_digest: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BitemporalTopologyEdgeRecord {
    pub subscription_id: String,
    pub source_ref: String,
    pub relation_type: String,
    pub target_ref: String,
    pub weight: f64,
    pub unless_inhibitors_json: String,
    pub graph_generation: i64,
    pub valid_from_iso: String,
}

fn is_valid_iso_ts(ts: &str) -> bool {
    let tr = ts.trim();
    tr.len() >= 19
        && tr.len() <= 40
        && tr.as_bytes()[4] == b'-'
        && tr.as_bytes()[7] == b'-'
        && !tr
            .chars()
            .any(|c| c.is_control() || matches!(c, '\'' | ';' | '\\'))
}

fn is_valid_concept_slug(s: &str) -> bool {
    let tr = s.trim();
    !tr.is_empty()
        && tr.len() <= 128
        && tr
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))
}

/// Build an injection-safe SQL query fetching the bitemporal ontology topology valid at
/// `(as_of_iso, effective_iso)` without mixing future edges or later graph generations.
pub fn build_bitemporal_topology_as_of_sql(
    subscription_id: &str,
    as_of_iso: &str,
    effective_iso: &str,
) -> Result<String, &'static str> {
    if subscription_id.trim().is_empty() || subscription_id.len() > 128 {
        return Err("subscription_id must be non-empty and <= 128 chars");
    }
    if !is_valid_iso_ts(as_of_iso) || !is_valid_iso_ts(effective_iso) {
        return Err("as_of_iso and effective_iso must be valid ISO-8601 timestamps");
    }
    if effective_iso.trim() > as_of_iso.trim() {
        return Err("effective_iso must not exceed as_of_iso");
    }
    let sub_q = pg_quote_literal(subscription_id.trim());
    let as_of_q = pg_quote_literal(as_of_iso.trim());
    let eff_q = pg_quote_literal(effective_iso.trim());
    Ok(format!(
        "SELECT source_ref, relation_type, target_ref, weight, unless_inhibitors, graph_generation \
         FROM ontology_topology_bitemporal \
         WHERE subscription_id = {sub_q} \
           AND recorded_at <= {as_of_q}::timestamptz \
           AND valid_from <= {eff_q}::timestamptz \
           AND (valid_to IS NULL OR valid_to > {eff_q}::timestamptz) \
         ORDER BY graph_generation ASC, recorded_at ASC"
    ))
}

/// Build an injection-safe SQL query fetching Azure resource change & metric telemetry
/// strictly bounded by `valid_at <= cutoff_iso` and `ingested_at <= cutoff_iso`.
pub fn build_azure_telemetry_window_sql(
    resource_id: &str,
    concept: &str,
    from_iso: &str,
    cutoff_iso: &str,
    limit: usize,
) -> Result<String, &'static str> {
    if resource_id.trim().is_empty() || resource_id.len() > 512 {
        return Err("resource_id must be non-empty and <= 512 chars");
    }
    if !is_valid_concept_slug(concept) {
        return Err("concept must be a clean ASCII slug");
    }
    if !is_valid_iso_ts(from_iso) || !is_valid_iso_ts(cutoff_iso) {
        return Err("from_iso and cutoff_iso must be valid ISO-8601 timestamps");
    }
    if from_iso.trim() > cutoff_iso.trim() {
        return Err("from_iso must not exceed cutoff_iso");
    }
    let res_q = pg_quote_literal(resource_id.trim());
    let con_q = pg_quote_literal(concept.trim());
    let from_q = pg_quote_literal(from_iso.trim());
    let cut_q = pg_quote_literal(cutoff_iso.trim());
    let lim = limit.clamp(1, 4096);
    Ok(format!(
        "SELECT (EXTRACT(EPOCH FROM valid_at) * 1000)::bigint AS valid_at_ms, value, status_tag \
         FROM azure_telemetry_series \
         WHERE resource_id = {res_q} \
           AND metric_or_change_concept = {con_q} \
           AND valid_at >= {from_q}::timestamptz \
           AND valid_at <= {cut_q}::timestamptz \
           AND ingested_at <= {cut_q}::timestamptz \
         ORDER BY valid_at ASC \
         LIMIT {lim}"
    ))
}

/// Build an injection-safe SQL upsert persisting an empirically verified causal edge
/// into `causal_edge_evidence` while rejecting polluted labels or non-finite scores.
pub fn build_upsert_causal_edge_evidence_sql(
    rec: &CausalEdgeEvidenceRecord,
) -> Result<String, &'static str> {
    if rec.subscription_id.trim().is_empty() || rec.subscription_id.len() > 128 {
        return Err("invalid subscription_id");
    }
    if !is_valid_concept_slug(&rec.cause_concept)
        || !is_valid_concept_slug(&rec.effect_concept)
        || !is_valid_concept_slug(&rec.relation_type)
        || !is_valid_concept_slug(&rec.evidence_grade)
    {
        return Err("polluted causal concept, relation, or grade rejected");
    }
    if !rec.granger_r2_gain.is_finite() || !(0.0..=1.0).contains(&rec.granger_r2_gain) {
        return Err("granger_r2_gain must be finite within 0.0..=1.0");
    }
    if rec.optimal_lag_seconds < 0 || !is_valid_iso_ts(&rec.evidence_cutoff_iso) {
        return Err("invalid lag or evidence_cutoff_iso");
    }
    if rec.graph_digest.trim().is_empty() || rec.graph_digest.len() > 128 {
        return Err("graph_digest must be non-empty and <= 128 chars");
    }
    let sub_q = pg_quote_literal(rec.subscription_id.trim());
    let cause_q = pg_quote_literal(rec.cause_concept.trim());
    let rel_q = pg_quote_literal(rec.relation_type.trim());
    let eff_q = pg_quote_literal(rec.effect_concept.trim());
    let grade_q = pg_quote_literal(rec.evidence_grade.trim());
    let cut_q = pg_quote_literal(rec.evidence_cutoff_iso.trim());
    let dig_q = pg_quote_literal(rec.graph_digest.trim());
    Ok(format!(
        "INSERT INTO causal_edge_evidence (\
             subscription_id, cause_concept, relation_type, effect_concept, evidence_grade, \
             optimal_lag_seconds, granger_r2_gain, confounder_controlled, counterfactual_verified, \
             evidence_cutoff, graph_digest, updated_at\
         ) VALUES (\
             {sub_q}, {cause_q}, {rel_q}, {eff_q}, {grade_q}, \
             {}, {:.6}, {}, {}, {cut_q}::timestamptz, {dig_q}, NOW()\
         ) \
         ON CONFLICT (subscription_id, cause_concept, relation_type, effect_concept) DO UPDATE SET \
             evidence_grade = EXCLUDED.evidence_grade, \
             optimal_lag_seconds = EXCLUDED.optimal_lag_seconds, \
             granger_r2_gain = EXCLUDED.granger_r2_gain, \
             confounder_controlled = EXCLUDED.confounder_controlled, \
             counterfactual_verified = EXCLUDED.counterfactual_verified, \
             evidence_cutoff = EXCLUDED.evidence_cutoff, \
             graph_digest = EXCLUDED.graph_digest, \
             updated_at = NOW()",
        rec.optimal_lag_seconds,
        rec.granger_r2_gain,
        rec.confounder_controlled,
        rec.counterfactual_verified,
    ))
}

/// PostgreSQL adapter implementing `TemporalCausalStorePort` over `PgWireClient`.
#[derive(Clone, Debug)]
pub struct PgTemporalCausalAdapter {
    pub config: PgConnectionConfig,
}

impl PgTemporalCausalAdapter {
    #[must_use]
    pub const fn new(config: PgConnectionConfig) -> Self {
        Self { config }
    }

    pub async fn fetch_topology_as_of(
        &self,
        subscription_id: &str,
        as_of_iso: &str,
        effective_iso: &str,
    ) -> Result<PgQueryResult, String> {
        let sql = build_bitemporal_topology_as_of_sql(subscription_id, as_of_iso, effective_iso)
            .map_err(String::from)?;
        PgWireClient::query_once(&self.config, &sql).await
    }

    pub async fn fetch_telemetry_window(
        &self,
        resource_id: &str,
        concept: &str,
        from_iso: &str,
        cutoff_iso: &str,
        limit: usize,
    ) -> Result<PgQueryResult, String> {
        let sql =
            build_azure_telemetry_window_sql(resource_id, concept, from_iso, cutoff_iso, limit)
                .map_err(String::from)?;
        PgWireClient::query_once(&self.config, &sql).await
    }

    pub async fn upsert_causal_edge_evidence(
        &self,
        rec: &CausalEdgeEvidenceRecord,
    ) -> Result<PgQueryResult, String> {
        let sql = build_upsert_causal_edge_evidence_sql(rec).map_err(String::from)?;
        PgWireClient::query_once(&self.config, &sql).await
    }

    pub async fn insert_bitemporal_topology_edge(
        &self,
        rec: &BitemporalTopologyEdgeRecord,
    ) -> Result<PgQueryResult, String> {
        let sql = build_insert_bitemporal_topology_edge_sql(rec).map_err(String::from)?;
        PgWireClient::query_once(&self.config, &sql).await
    }

    pub async fn fetch_causal_edge_evidence(
        &self,
        subscription_id: &str,
        limit: usize,
    ) -> Result<PgQueryResult, String> {
        let sql =
            build_fetch_causal_edge_evidence_sql(subscription_id, limit).map_err(String::from)?;
        PgWireClient::query_once(&self.config, &sql).await
    }
}

/// Build an injection-safe SQL insert projecting a verified ontology topology edge into
/// `ontology_topology_bitemporal` without duplicating an identical currently-open edge.
pub fn build_insert_bitemporal_topology_edge_sql(
    rec: &BitemporalTopologyEdgeRecord,
) -> Result<String, &'static str> {
    if rec.subscription_id.trim().is_empty() || rec.subscription_id.len() > 128 {
        return Err("invalid subscription_id");
    }
    if rec.source_ref.trim().is_empty()
        || rec.source_ref.len() > 512
        || rec.target_ref.trim().is_empty()
        || rec.target_ref.len() > 512
    {
        return Err("invalid source_ref or target_ref");
    }
    if rec.relation_type.trim().is_empty()
        || rec.relation_type.len() > 64
        || !rec
            .relation_type
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | ':' | '-'))
    {
        return Err("invalid relation_type slug");
    }
    if !rec.weight.is_finite() || !(-10.0..=10.0).contains(&rec.weight) {
        return Err("weight must be finite within -10.0..=10.0");
    }
    if rec.graph_generation < 1 || !is_valid_iso_ts(&rec.valid_from_iso) {
        return Err("invalid graph_generation or valid_from_iso");
    }
    let sub_q = pg_quote_literal(rec.subscription_id.trim());
    let src_q = pg_quote_literal(rec.source_ref.trim());
    let rel_q = pg_quote_literal(rec.relation_type.trim());
    let dst_q = pg_quote_literal(rec.target_ref.trim());
    let inh_q = pg_quote_literal(if rec.unless_inhibitors_json.trim().is_empty() {
        "[]"
    } else {
        rec.unless_inhibitors_json.trim()
    });
    let vf_q = pg_quote_literal(rec.valid_from_iso.trim());
    Ok(format!(
        "INSERT INTO ontology_topology_bitemporal (\
             subscription_id, source_ref, relation_type, target_ref, weight, \
             unless_inhibitors, graph_generation, valid_from\
         ) \
         SELECT {sub_q}, {src_q}, {rel_q}, {dst_q}, {:.6}, {inh_q}::jsonb, {}, {vf_q}::timestamptz \
         WHERE NOT EXISTS (\
             SELECT 1 FROM ontology_topology_bitemporal \
             WHERE subscription_id = {sub_q} \
               AND source_ref = {src_q} \
               AND relation_type = {rel_q} \
               AND target_ref = {dst_q} \
               AND valid_to IS NULL\
         )",
        rec.weight, rec.graph_generation
    ))
}

/// Build an injection-safe SQL update closing open bitemporal topology edges touching a deleted
/// resource by stamping `valid_to = valid_to_iso` (eliminating ghost edges).
pub fn build_close_bitemporal_topology_edges_sql(
    subscription_id: &str,
    resource_ref: &str,
    valid_to_iso: &str,
) -> Result<String, &'static str> {
    if subscription_id.trim().is_empty() || subscription_id.len() > 128 {
        return Err("invalid subscription_id");
    }
    if resource_ref.trim().is_empty() || resource_ref.len() > 512 {
        return Err("invalid resource_ref");
    }
    if !is_valid_iso_ts(valid_to_iso) {
        return Err("invalid valid_to_iso");
    }
    let sub_q = pg_quote_literal(subscription_id.trim());
    let res_q = pg_quote_literal(resource_ref.trim());
    let vt_q = pg_quote_literal(valid_to_iso.trim());
    Ok(format!(
        "UPDATE ontology_topology_bitemporal \
         SET valid_to = GREATEST({vt_q}::timestamptz, valid_from + INTERVAL '1 millisecond') \
         WHERE subscription_id = {sub_q} \
           AND (source_ref = {res_q} OR target_ref = {res_q}) \
           AND valid_to IS NULL"
    ))
}

/// Build an injection-safe SQL query fetching persisted `causal_edge_evidence` grades for a scope.
pub fn build_fetch_causal_edge_evidence_sql(
    subscription_id: &str,
    limit: usize,
) -> Result<String, &'static str> {
    if subscription_id.trim().is_empty() || subscription_id.len() > 128 {
        return Err("invalid subscription_id");
    }
    let sub_q = pg_quote_literal(subscription_id.trim());
    let lim = limit.clamp(1, 512);
    Ok(format!(
        "SELECT cause_concept, relation_type, effect_concept, evidence_grade, \
                optimal_lag_seconds, granger_r2_gain, confounder_controlled, \
                counterfactual_verified, \
                to_char(evidence_cutoff AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                graph_digest \
         FROM causal_edge_evidence \
         WHERE subscription_id = {sub_q} \
         ORDER BY updated_at DESC \
         LIMIT {lim}"
    ))
}

pub const ONTOLOGY_COMPACTION_ADVISORY_LOCK: i64 = 8_419_450_003;

#[derive(Clone, Debug, PartialEq)]
pub struct TelemetrySeriesInsertRecord {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub metric_or_change_concept: String,
    pub valid_at_iso: String,
    pub value: f64,
    pub status_tag: String,
    pub change_digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreventiveGuardGapRecord {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub failure_class: String,
    pub missing_guard: String,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotColdCompactionConfig {
    pub hot_retention_days: u32,
    pub warm_retention_days: u32,
    pub cold_retention_days: u32,
    pub closed_topology_hot_days: u32,
    pub max_hot_rows_per_scope: u64,
}

impl Default for HotColdCompactionConfig {
    fn default() -> Self {
        Self {
            hot_retention_days: 7,
            warm_retention_days: 90,
            cold_retention_days: 365,
            closed_topology_hot_days: 30,
            max_hot_rows_per_scope: 250_000,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HotColdCompactionReceipt {
    pub hot_to_warm_batches_run: usize,
    pub hot_rows_moved: u64,
    pub hot_cap_trim_run: bool,
    pub warm_to_cold_run: bool,
    pub bitemporal_to_cold_run: bool,
    pub cold_expired_run: bool,
    /// The time ran out before all due rows were moved. The next run continues with them.
    pub more_due: bool,
    /// Another process was cleaning up at the same time, so this run did nothing.
    pub skipped: bool,
    /// Steps that failed, with the reason. The other steps still ran.
    pub failures: Vec<String>,
}

/// Stores one point once. Reading the same moment again replaces the value, because the newest time
/// bucket of Azure Monitor is still filling. Events of one moment stay apart by `change_digest`.
/// The insert for one point. See [`build_insert_azure_telemetry_points_sql`].
pub fn build_insert_azure_telemetry_point_sql(
    rec: &TelemetrySeriesInsertRecord,
) -> Result<String, &'static str> {
    Ok(points_sql(&point_row(rec)?))
}

/// One statement for all points that are valid, and `None` when there is none. A metric read returns a
/// dozen points, and one statement for each of them costs a round trip, a transaction and an audit line.
#[must_use]
pub fn build_insert_azure_telemetry_points_sql(recs: &[TelemetrySeriesInsertRecord]) -> Option<String> {
    let rows: Vec<String> = recs.iter().filter_map(|rec| point_row(rec).ok()).collect();
    (!rows.is_empty()).then(|| points_sql(&rows.join(", ")))
}

fn point_row(rec: &TelemetrySeriesInsertRecord) -> Result<String, &'static str> {
    if rec.subscription_id.trim().is_empty() || rec.subscription_id.len() > 128 {
        return Err("invalid subscription_id");
    }
    if rec.resource_id.trim().is_empty() || rec.resource_id.len() > 512 {
        return Err("invalid resource_id");
    }
    if rec.resource_type.trim().is_empty() || rec.resource_type.len() > 256 {
        return Err("invalid resource_type");
    }
    if !is_valid_concept_slug(&rec.metric_or_change_concept) {
        return Err("invalid metric_or_change_concept");
    }
    if !is_valid_iso_ts(&rec.valid_at_iso) || !rec.value.is_finite() {
        return Err("invalid valid_at_iso or non-finite telemetry value");
    }
    let status = rec.status_tag.trim();
    if status.is_empty() || status.len() > 64 {
        return Err("invalid status_tag");
    }
    let sub_q = pg_quote_literal(rec.subscription_id.trim());
    let res_q = pg_quote_literal(rec.resource_id.trim());
    let rt_q = pg_quote_literal(rec.resource_type.trim());
    let con_q = pg_quote_literal(rec.metric_or_change_concept.trim());
    let vat_q = pg_quote_literal(rec.valid_at_iso.trim());
    let st_q = pg_quote_literal(status);
    let dig_sql = match rec
        .change_digest
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(d) if d.len() <= 128 => pg_quote_literal(d),
        Some(_) => return Err("change_digest exceeds 128 chars"),
        None => String::from("NULL"),
    };
    Ok(format!(
        "({sub_q}, {res_q}, {rt_q}, {con_q}, {vat_q}::timestamptz, {value:.8}::float8, {st_q}, {dig_sql}::text)",
        value = rec.value
    ))
}

fn points_sql(rows: &str) -> String {
    let same_point = "s.subscription_id = given.subscription_id AND s.resource_id = given.resource_id \
         AND s.metric_or_change_concept = given.concept AND s.valid_at = given.valid_at \
         AND COALESCE(s.change_digest, '') = COALESCE(given.change_digest, '')";
    // `ON CONFLICT` names no columns, so the statement also works before migration 0013 added the key.
    format!(
        "WITH given (subscription_id, resource_id, resource_type, concept, valid_at, value, status_tag, change_digest) \
             AS (VALUES {rows}), \
         revised AS (\
             UPDATE azure_telemetry_series s \
             SET value = given.value, status_tag = given.status_tag, resource_type = given.resource_type, ingested_at = NOW() \
             FROM given WHERE {same_point} \
               AND (s.value, s.status_tag, s.resource_type) IS DISTINCT FROM (given.value, given.status_tag, given.resource_type)\
         ) \
         INSERT INTO azure_telemetry_series (\
             subscription_id, resource_id, resource_type, metric_or_change_concept, \
             valid_at, value, status_tag, change_digest\
         ) SELECT * FROM given \
         WHERE NOT EXISTS (SELECT 1 FROM azure_telemetry_series s WHERE {same_point}) \
         ON CONFLICT DO NOTHING"
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct HotCalibrationStateRecord {
    pub domain_slug: String,
    pub rolling_brier_ema: f64,
    pub last_calibration_drift: f64,
    pub total_settlements: i64,
    pub total_hot_vetoes: i64,
    pub zero_gain_streak: i32,
    pub blind_repeat_streak: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HotForecastTicketRecord {
    pub ticket_id: i64,
    pub domain_slug: String,
    pub target_scope: String,
    pub action_type_id: String,
    pub pre_registered_s1_conf: f64,
    pub predicted_rel_gain: f64,
    pub predicted_outcome: f64,
    pub conformal_lower: f64,
    pub conformal_upper: f64,
    pub registered_unix_ms: i64,
    pub ttl_ms: i64,
}

pub fn build_upsert_hot_calibration_state_sql(
    rec: &HotCalibrationStateRecord,
) -> Result<String, &'static str> {
    if !is_valid_concept_slug(&rec.domain_slug) {
        return Err("invalid domain_slug");
    }
    if !rec.rolling_brier_ema.is_finite()
        || !(0.0..=1.0).contains(&rec.rolling_brier_ema)
        || !rec.last_calibration_drift.is_finite()
        || !(0.0..=1.0).contains(&rec.last_calibration_drift)
    {
        return Err("calibration metrics must be finite within 0.0..=1.0");
    }
    if rec.total_settlements < 0
        || rec.total_hot_vetoes < 0
        || !(0..=64).contains(&rec.zero_gain_streak)
        || !(0..=64).contains(&rec.blind_repeat_streak)
    {
        return Err("calibration counters out of valid range");
    }
    let dom_q = pg_quote_literal(rec.domain_slug.trim());
    Ok(format!(
        "INSERT INTO hot_domain_calibration_state (\
             domain_slug, rolling_brier_ema, last_calibration_drift, \
             total_settlements, total_hot_vetoes, zero_gain_streak, blind_repeat_streak, updated_at\
         ) VALUES (\
             {dom_q}, {:.6}, {:.6}, {}, {}, {}, {}, NOW()\
         ) ON CONFLICT (domain_slug) DO UPDATE SET \
             rolling_brier_ema = EXCLUDED.rolling_brier_ema, \
             last_calibration_drift = EXCLUDED.last_calibration_drift, \
             total_settlements = EXCLUDED.total_settlements, \
             total_hot_vetoes = EXCLUDED.total_hot_vetoes, \
             zero_gain_streak = EXCLUDED.zero_gain_streak, \
             blind_repeat_streak = EXCLUDED.blind_repeat_streak, \
             updated_at = NOW()",
        rec.rolling_brier_ema,
        rec.last_calibration_drift,
        rec.total_settlements,
        rec.total_hot_vetoes,
        rec.zero_gain_streak,
        rec.blind_repeat_streak
    ))
}

pub fn build_fetch_hot_calibration_state_sql(domain_slug: &str) -> Result<String, &'static str> {
    if !is_valid_concept_slug(domain_slug) {
        return Err("invalid domain_slug");
    }
    let dom_q = pg_quote_literal(domain_slug.trim());
    Ok(format!(
        "SELECT domain_slug, rolling_brier_ema, last_calibration_drift, \
                total_settlements, total_hot_vetoes, zero_gain_streak, blind_repeat_streak \
         FROM hot_domain_calibration_state \
         WHERE domain_slug = {dom_q} \
         LIMIT 1"
    ))
}

pub fn build_insert_hot_forecast_ticket_sql(
    rec: &HotForecastTicketRecord,
) -> Result<String, &'static str> {
    if rec.ticket_id < 1 || !is_valid_concept_slug(&rec.domain_slug) {
        return Err("invalid ticket_id or domain_slug");
    }
    if rec.target_scope.trim().is_empty()
        || rec.target_scope.len() > 512
        || rec.action_type_id.trim().is_empty()
        || rec.action_type_id.len() > 128
    {
        return Err("invalid target_scope or action_type_id");
    }
    if !rec.pre_registered_s1_conf.is_finite()
        || !(0.0..=1.0).contains(&rec.pre_registered_s1_conf)
        || !rec.predicted_rel_gain.is_finite()
        || !(0.0..=1.0).contains(&rec.predicted_rel_gain)
        || !rec.predicted_outcome.is_finite()
        || !rec.conformal_lower.is_finite()
        || !rec.conformal_upper.is_finite()
        || rec.conformal_upper < rec.conformal_lower
    {
        return Err("invalid non-finite or out-of-bounds forecast ticket values");
    }
    if rec.registered_unix_ms < 0 || rec.ttl_ms < 1_000 {
        return Err("invalid registered_unix_ms or ttl_ms");
    }
    let dom_q = pg_quote_literal(rec.domain_slug.trim());
    let scope_q = pg_quote_literal(rec.target_scope.trim());
    let act_q = pg_quote_literal(rec.action_type_id.trim());
    Ok(format!(
        "INSERT INTO hot_forecast_ticket (\
             ticket_id, domain_slug, target_scope, action_type_id, \
             pre_registered_s1_conf, predicted_rel_gain, predicted_outcome, \
             conformal_lower, conformal_upper, registered_unix_ms, ttl_ms\
         ) VALUES (\
             {}, {dom_q}, {scope_q}, {act_q}, {:.6}, {:.6}, {:.6}, {:.6}, {:.6}, {}, {}\
         ) ON CONFLICT (ticket_id) DO NOTHING",
        rec.ticket_id,
        rec.pre_registered_s1_conf,
        rec.predicted_rel_gain,
        rec.predicted_outcome,
        rec.conformal_lower,
        rec.conformal_upper,
        rec.registered_unix_ms,
        rec.ttl_ms
    ))
}

pub fn build_settle_hot_forecast_ticket_sql(
    ticket_id: i64,
    status: &str,
    observed_outcome: f64,
    brier_error: f64,
) -> Result<String, &'static str> {
    if ticket_id < 1 {
        return Err("invalid ticket_id");
    }
    let st = status.trim();
    if !matches!(st, "settled" | "vetoed" | "expired") {
        return Err("invalid settlement status");
    }
    if !observed_outcome.is_finite()
        || !brier_error.is_finite()
        || !(0.0..=1.0).contains(&brier_error)
    {
        return Err("invalid observed_outcome or brier_error");
    }
    let st_q = pg_quote_literal(st);
    Ok(format!(
        "UPDATE hot_forecast_ticket \
         SET settlement_status = {st_q}, \
             observed_outcome = {:.6}, \
             brier_error = {:.6}, \
             settled_at = NOW() \
         WHERE ticket_id = {} AND settlement_status = 'open'",
        observed_outcome, brier_error, ticket_id
    ))
}

pub fn build_fetch_latest_telemetry_by_resources_sql(
    resource_ids: &[String],
    max_age_minutes: i64,
    limit: usize,
) -> Result<String, &'static str> {
    if resource_ids.is_empty() || resource_ids.len() > 64 {
        return Err("resource_ids must contain 1..=64 items");
    }
    let mut quoted = Vec::with_capacity(resource_ids.len());
    for rid in resource_ids {
        let tr = rid.trim();
        if tr.is_empty() || tr.len() > 512 {
            return Err("invalid resource_id in telemetry lookup");
        }
        quoted.push(pg_quote_literal(tr));
    }
    let mins = max_age_minutes.clamp(1, 10_080);
    let lim = limit.clamp(1, 512);
    Ok(format!(
        "SELECT DISTINCT ON (resource_id, metric_or_change_concept) \
                resource_id, metric_or_change_concept, value, \
                (EXTRACT(EPOCH FROM valid_at) * 1000)::bigint AS valid_at_ms, \
                status_tag \
         FROM azure_telemetry_series \
         WHERE resource_id IN ({}) \
           AND valid_at >= NOW() - INTERVAL '{mins} minutes' \
         ORDER BY resource_id, metric_or_change_concept, valid_at DESC \
         LIMIT {lim}",
        quoted.join(", ")
    ))
}

pub fn build_upsert_preventive_guard_gap_sql(
    rec: &PreventiveGuardGapRecord,
) -> Result<String, &'static str> {
    if rec.subscription_id.trim().is_empty() || rec.subscription_id.len() > 128 {
        return Err("invalid subscription_id");
    }
    if rec.resource_id.trim().is_empty() || rec.resource_id.len() > 512 {
        return Err("invalid resource_id");
    }
    if rec.resource_type.trim().is_empty() || rec.resource_type.len() > 256 {
        return Err("invalid resource_type");
    }
    if rec.failure_class.is_empty()
        || rec.failure_class.len() > 64
        || !rec
            .failure_class
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("invalid failure_class slug");
    }
    if rec.missing_guard.is_empty()
        || rec.missing_guard.len() > 128
        || !rec
            .missing_guard
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("invalid missing_guard slug");
    }
    let sub_q = pg_quote_literal(rec.subscription_id.trim());
    let res_q = pg_quote_literal(rec.resource_id.trim());
    let rt_q = pg_quote_literal(rec.resource_type.trim());
    let fc_q = pg_quote_literal(rec.failure_class.trim());
    let mg_q = pg_quote_literal(rec.missing_guard.trim());
    let reason_q = pg_quote_literal(rec.reason.trim());
    Ok(format!(
        "INSERT INTO preventive_guard_gaps (\
             subscription_id, resource_id, resource_type, failure_class, missing_guard, reason\
         ) VALUES ({sub_q}, {res_q}, {rt_q}, {fc_q}, {mg_q}, {reason_q}) \
         ON CONFLICT (subscription_id, resource_id, failure_class, missing_guard) DO UPDATE SET \
             reason = EXCLUDED.reason, detected_at = NOW(), resolved_at = NULL"
    ))
}

/// Seamless Hot + Warm tiered telemetry window query enforcing `<= cutoff_iso` across both tiers.
pub fn build_tiered_telemetry_window_sql(
    resource_id: &str,
    concept: &str,
    from_iso: &str,
    cutoff_iso: &str,
    hot_retention_days: u32,
    limit: usize,
) -> Result<String, &'static str> {
    if resource_id.trim().is_empty() || resource_id.len() > 512 {
        return Err("resource_id must be non-empty and <= 512 chars");
    }
    if !is_valid_concept_slug(concept) {
        return Err("concept must be a clean ASCII slug");
    }
    if !is_valid_iso_ts(from_iso) || !is_valid_iso_ts(cutoff_iso) {
        return Err("from_iso and cutoff_iso must be valid ISO-8601 timestamps");
    }
    if from_iso.trim() > cutoff_iso.trim() {
        return Err("from_iso must not exceed cutoff_iso");
    }
    let hot_days = hot_retention_days.clamp(1, 30);
    let lim = limit.clamp(1, 4096);
    let concept_lc = concept.trim().to_ascii_lowercase();
    let warm_val_col = if concept_lc.contains("p95")
        || concept_lc.contains("p99")
        || concept_lc.contains("latency")
        || concept_lc.contains("max")
    {
        "p95_val"
    } else {
        "avg_val"
    };
    let res_q = pg_quote_literal(resource_id.trim());
    let con_q = pg_quote_literal(concept.trim());
    let from_q = pg_quote_literal(from_iso.trim());
    let cut_q = pg_quote_literal(cutoff_iso.trim());
    Ok(format!(
        "SELECT valid_at_ms, value, status_tag, tier FROM (\
             SELECT (EXTRACT(EPOCH FROM bucket_hour) * 1000)::bigint AS valid_at_ms, \
                    {warm_val_col} AS value, 'rollup_hourly' AS status_tag, 'warm' AS tier \
             FROM azure_telemetry_rollup_hourly \
             WHERE resource_id = {res_q} \
               AND metric_or_change_concept = {con_q} \
               AND bucket_hour >= {from_q}::timestamptz \
               AND bucket_hour < ({cut_q}::timestamptz - INTERVAL '{hot_days} days') \
               AND latest_ingested_at <= {cut_q}::timestamptz \
             UNION ALL \
             SELECT (EXTRACT(EPOCH FROM valid_at) * 1000)::bigint AS valid_at_ms, \
                    value, status_tag, 'hot' AS tier \
             FROM azure_telemetry_series \
             WHERE resource_id = {res_q} \
               AND metric_or_change_concept = {con_q} \
               AND valid_at >= GREATEST({from_q}::timestamptz, {cut_q}::timestamptz - INTERVAL '{hot_days} days') \
               AND valid_at <= {cut_q}::timestamptz \
               AND ingested_at <= {cut_q}::timestamptz\
         ) tiered \
         ORDER BY valid_at_ms ASC \
         LIMIT {lim}"
    ))
}

/// Fetch persisted Hot/Warm/Cold storage tier policy row by `policy_key`.
pub fn build_fetch_storage_tier_policy_sql(policy_key: &str) -> Result<String, &'static str> {
    let key = policy_key.trim();
    if key.is_empty() || key.len() > 64 {
        return Err("invalid policy_key");
    }
    let key_q = pg_quote_literal(key);
    Ok(format!(
        "SELECT hot_retention_days, warm_retention_days, cold_retention_days, \
                closed_topology_hot_days, max_hot_rows_per_scope \
         FROM ontology_storage_tier_policy \
         WHERE policy_key = {key_q} LIMIT 1"
    ))
}

/// Rows of one subscription that one batch moves, before the batch is extended to a whole hour.
pub const HOT_BATCH_ROWS: u64 = 20_000;

/// Every subscription that still has rows in `table`, read by jumping through its leading index column.
fn build_list_scopes_sql(table: &str) -> String {
    format!(
        "WITH RECURSIVE scopes AS (\
             (SELECT subscription_id FROM {table} ORDER BY subscription_id LIMIT 1) \
             UNION ALL \
             SELECT (SELECT t.subscription_id FROM {table} t WHERE t.subscription_id > scopes.subscription_id \
                     ORDER BY t.subscription_id LIMIT 1) \
             FROM scopes WHERE scopes.subscription_id IS NOT NULL\
         ) SELECT subscription_id FROM scopes WHERE subscription_id IS NOT NULL"
    )
}

/// Up to which time Hot rows of one subscription are due: older than the retention, or beyond the newest
/// `max_hot_rows_per_scope` rows. Whole hours, so that an hourly summary is computed from all its points.
pub fn build_hot_due_until_sql(subscription_id: &str, policy: HotColdCompactionConfig) -> String {
    let days = policy.hot_retention_days.clamp(1, 30);
    let cap = policy.max_hot_rows_per_scope.clamp(1_000, 50_000_000);
    let scope = pg_quote_literal(subscription_id);
    format!(
        "SELECT GREATEST(\
             date_trunc('hour', NOW() - INTERVAL '{days} days'), \
             (SELECT date_trunc('hour', valid_at) FROM azure_telemetry_series \
              WHERE subscription_id = {scope} ORDER BY valid_at DESC OFFSET {cap} LIMIT 1)\
         )::text"
    )
}

/// Move the oldest due Hot rows of one subscription into hourly Warm rollups: about `HOT_BATCH_ROWS`
/// rows, always whole hours, and never a row from `due_until` or later.
pub fn build_rollup_hot_to_warm_sql(subscription_id: &str, due_until: &str) -> String {
    let scope = pg_quote_literal(subscription_id);
    let due = pg_quote_literal(due_until);
    format!(
        "WITH batch AS (\
             SELECT LEAST({due}::timestamptz, \
                 (SELECT date_trunc('hour', valid_at) + INTERVAL '1 hour' FROM azure_telemetry_series \
                  WHERE subscription_id = {scope} ORDER BY valid_at OFFSET {HOT_BATCH_ROWS} LIMIT 1)) AS until\
         ), moved AS (\
             DELETE FROM azure_telemetry_series \
             WHERE subscription_id = {scope} AND valid_at < (SELECT until FROM batch) \
             RETURNING subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value, ingested_at\
         ), rolled AS (\
         INSERT INTO azure_telemetry_rollup_hourly (\
             subscription_id, resource_id, resource_type, metric_or_change_concept, \
             bucket_hour, sample_count, min_val, max_val, avg_val, p95_val, sum_sq, latest_ingested_at\
         ) \
         SELECT subscription_id, resource_id, max(resource_type), metric_or_change_concept, \
                date_trunc('hour', valid_at) AS bucket_hour, \
                count(*)::bigint, min(value), max(value), avg(value), \
                percentile_cont(0.95) WITHIN GROUP (ORDER BY value), \
                COALESCE(sum(power(value, 2)), 0.0), max(ingested_at) \
         FROM moved \
         GROUP BY subscription_id, resource_id, metric_or_change_concept, date_trunc('hour', valid_at) \
         ON CONFLICT (subscription_id, resource_id, metric_or_change_concept, bucket_hour) DO UPDATE SET \
             sample_count = azure_telemetry_rollup_hourly.sample_count + EXCLUDED.sample_count, \
             min_val = LEAST(azure_telemetry_rollup_hourly.min_val, EXCLUDED.min_val), \
             max_val = GREATEST(azure_telemetry_rollup_hourly.max_val, EXCLUDED.max_val), \
             avg_val = ((azure_telemetry_rollup_hourly.avg_val * azure_telemetry_rollup_hourly.sample_count) \
                        + (EXCLUDED.avg_val * EXCLUDED.sample_count)) \
                       / (azure_telemetry_rollup_hourly.sample_count + EXCLUDED.sample_count), \
             p95_val = GREATEST(azure_telemetry_rollup_hourly.p95_val, EXCLUDED.p95_val), \
             sum_sq = azure_telemetry_rollup_hourly.sum_sq + EXCLUDED.sum_sq, \
             latest_ingested_at = GREATEST(azure_telemetry_rollup_hourly.latest_ingested_at, EXCLUDED.latest_ingested_at)\
         ) \
         SELECT (SELECT count(*) FROM moved)"
    )
}

/// Summarize the oldest expired day of Warm rollups of one subscription into a content-addressed Cold
/// archive manifest and purge it from Warm.
pub fn build_archive_warm_to_cold_sql(
    subscription_id: &str,
    warm_retention_days: u32,
    cold_retention_days: u32,
) -> String {
    let warm = warm_retention_days.clamp(7, 365);
    let cold = cold_retention_days.clamp(warm, 3650);
    let scope = pg_quote_literal(subscription_id);
    format!(
        "WITH batch AS (\
             SELECT LEAST(NOW() - INTERVAL '{warm} days', \
                 (SELECT min(bucket_hour) + INTERVAL '1 day' FROM azure_telemetry_rollup_hourly \
                  WHERE subscription_id = {scope})) AS until\
         ), moved AS (\
             DELETE FROM azure_telemetry_rollup_hourly \
             WHERE subscription_id = {scope} AND bucket_hour < (SELECT until FROM batch) \
             RETURNING subscription_id, bucket_hour, sample_count, min_val, max_val, avg_val, p95_val\
         ), agg AS (\
             SELECT subscription_id, \
                    min(bucket_hour) AS win_start, \
                    max(bucket_hour) AS win_end, \
                    count(*)::bigint AS bucket_rows, \
                    COALESCE(sum(sample_count), 0)::bigint AS total_samples, \
                    min(min_val) AS min_v, max(max_val) AS max_v, avg(avg_val) AS avg_v, max(p95_val) AS max_p95 \
             FROM moved GROUP BY subscription_id\
         ) \
         INSERT INTO ontology_cold_archive_manifest (\
             archive_id, tier_source, subscription_id, window_start, window_end, \
             row_count, summary_json, payload_sha256, retention_until, legal_hold\
         ) \
         SELECT 'cold-tel-' || substr(encode(sha256((subscription_id || ':' || win_start::text || ':' || win_end::text)::bytea), 'hex'), 1, 24), \
                'telemetry_hourly', subscription_id, win_start, win_end, bucket_rows, \
                jsonb_build_object('total_samples', total_samples, 'min', min_v, 'max', max_v, 'avg', avg_v, 'max_p95', max_p95), \
                'sha256:' || encode(sha256((subscription_id || ':' || win_start::text || ':' || win_end::text || ':' || total_samples::text)::bytea), 'hex'), \
                NOW() + INTERVAL '{cold} days', FALSE \
         FROM agg \
         ON CONFLICT (archive_id) DO UPDATE SET \
             window_start = LEAST(ontology_cold_archive_manifest.window_start, EXCLUDED.window_start), \
             window_end = GREATEST(ontology_cold_archive_manifest.window_end, EXCLUDED.window_end), \
             row_count = ontology_cold_archive_manifest.row_count + EXCLUDED.row_count, \
             summary_json = EXCLUDED.summary_json, \
             payload_sha256 = EXCLUDED.payload_sha256, \
             retention_until = GREATEST(ontology_cold_archive_manifest.retention_until, EXCLUDED.retention_until), \
             archived_at = NOW()"
    )
}

/// Summarize expired closed bitemporal topology rows into Cold archive manifests and purge Hot.
pub fn build_archive_closed_bitemporal_to_cold_sql(
    closed_topology_hot_days: u32,
    cold_retention_days: u32,
) -> String {
    let closed_days = closed_topology_hot_days.clamp(1, 180);
    let cold = cold_retention_days.clamp(30, 3650);
    format!(
        "WITH moved AS (\
             DELETE FROM ontology_topology_bitemporal \
             WHERE valid_to IS NOT NULL AND valid_to < NOW() - INTERVAL '{closed_days} days' \
             RETURNING subscription_id, relation_type, valid_from, valid_to\
         ), agg AS (\
             SELECT subscription_id, min(valid_from) AS win_start, max(valid_to) AS win_end, \
                    count(*)::bigint AS edge_rows \
             FROM moved GROUP BY subscription_id\
         ) \
         INSERT INTO ontology_cold_archive_manifest (\
             archive_id, tier_source, subscription_id, window_start, window_end, \
             row_count, summary_json, payload_sha256, retention_until, legal_hold\
         ) \
         SELECT 'cold-topo-' || substr(encode(sha256((subscription_id || ':' || win_start::text || ':' || win_end::text)::bytea), 'hex'), 1, 24), \
                'bitemporal_topology', subscription_id, win_start, win_end, edge_rows, \
                jsonb_build_object('closed_edges', edge_rows), \
                'sha256:' || encode(sha256((subscription_id || ':' || win_start::text || ':' || win_end::text || ':' || edge_rows::text)::bytea), 'hex'), \
                NOW() + INTERVAL '{cold} days', FALSE \
         FROM agg \
         ON CONFLICT (archive_id) DO UPDATE SET \
             window_start = LEAST(ontology_cold_archive_manifest.window_start, EXCLUDED.window_start), \
             window_end = GREATEST(ontology_cold_archive_manifest.window_end, EXCLUDED.window_end), \
             row_count = ontology_cold_archive_manifest.row_count + EXCLUDED.row_count, \
             summary_json = EXCLUDED.summary_json, \
             payload_sha256 = EXCLUDED.payload_sha256, \
             retention_until = GREATEST(ontology_cold_archive_manifest.retention_until, EXCLUDED.retention_until), \
             archived_at = NOW()"
    )
}

/// Summarize old resolved `preventive_guard_gaps` rows into Cold archive manifests and purge Hot.
pub fn build_archive_resolved_gaps_to_cold_sql(
    closed_hot_days: u32,
    cold_retention_days: u32,
) -> String {
    let closed_days = closed_hot_days.clamp(1, 180);
    let cold = cold_retention_days.clamp(30, 3650);
    format!(
        "WITH moved AS (\
             DELETE FROM preventive_guard_gaps \
             WHERE resolved_at IS NOT NULL AND resolved_at < NOW() - INTERVAL '{closed_days} days' \
             RETURNING subscription_id, failure_class, detected_at, resolved_at\
         ), agg AS (\
             SELECT subscription_id, min(detected_at) AS win_start, max(resolved_at) AS win_end, \
                    count(*)::bigint AS gap_rows \
             FROM moved GROUP BY subscription_id\
         ) \
         INSERT INTO ontology_cold_archive_manifest (\
             archive_id, tier_source, subscription_id, window_start, window_end, \
             row_count, summary_json, payload_sha256, retention_until, legal_hold\
         ) \
         SELECT 'cold-gaps-' || substr(encode(sha256((subscription_id || ':' || win_start::text || ':' || win_end::text)::bytea), 'hex'), 1, 24), \
                'preventive_guard_gaps', subscription_id, win_start, win_end, gap_rows, \
                jsonb_build_object('resolved_gaps', gap_rows), \
                'sha256:' || encode(sha256((subscription_id || ':' || win_start::text || ':' || win_end::text || ':' || gap_rows::text)::bytea), 'hex'), \
                NOW() + INTERVAL '{cold} days', FALSE \
         FROM agg \
         ON CONFLICT (archive_id) DO UPDATE SET \
             window_start = LEAST(ontology_cold_archive_manifest.window_start, EXCLUDED.window_start), \
             window_end = GREATEST(ontology_cold_archive_manifest.window_end, EXCLUDED.window_end), \
             row_count = ontology_cold_archive_manifest.row_count + EXCLUDED.row_count, \
             summary_json = EXCLUDED.summary_json, \
             payload_sha256 = EXCLUDED.payload_sha256, \
             retention_until = GREATEST(ontology_cold_archive_manifest.retention_until, EXCLUDED.retention_until), \
             archived_at = NOW()"
    )
}

#[must_use]
pub fn build_expire_cold_archives_sql() -> &'static str {
    "DELETE FROM ontology_cold_archive_manifest WHERE legal_hold = FALSE AND retention_until < NOW()"
}

/// How long one run may take. A backlog after an update or an outage continues in the next run.
pub const COMPACTION_BUDGET: Duration = Duration::from_secs(300);
const STEP_TIMEOUT: Duration = Duration::from_secs(60);
/// Lets requests that wait for the database in between two batches.
const BATCH_PAUSE: Duration = Duration::from_millis(100);

/// Execute one serialized Hot -> Warm -> Cold compaction cycle in PostgreSQL.
///
/// Every batch is its own short transaction and handles one subscription. A run that is interrupted keeps
/// the finished batches, and a subscription that fails does not stop the others.
pub async fn run_ontology_hot_cold_compaction(
    cfg: &PgConnectionConfig,
    policy: HotColdCompactionConfig,
) -> Result<HotColdCompactionReceipt, String> {
    run_compaction_within(cfg, policy, COMPACTION_BUDGET).await
}

pub async fn run_compaction_within(
    cfg: &PgConnectionConfig,
    policy: HotColdCompactionConfig,
    budget: Duration,
) -> Result<HotColdCompactionReceipt, String> {
    let deadline = Instant::now() + budget;
    let mut client = PgWireClient::connect(cfg).await?;
    // The lock belongs to the session, so it ends with the connection even when this process stops.
    client.simple_query("SET statement_timeout = '55s'").await?;
    let lock = client
        .simple_query(&format!("SELECT pg_try_advisory_lock({ONTOLOGY_COMPACTION_ADVISORY_LOCK})::text"))
        .await?;
    let mut receipt = HotColdCompactionReceipt::default();
    if first_cell(&lock).as_deref() != Some("true") {
        receipt.skipped = true;
        let _ = client.terminate().await;
        return Ok(receipt);
    }

    let scopes = client.simple_query_within(&build_list_scopes_sql("azure_telemetry_series"), STEP_TIMEOUT).await?;
    receipt.hot_cap_trim_run = true;
    // One batch per subscription in turn: a very large subscription cannot use up the time of the others.
    let mut waiting: VecDeque<(String, String)> = VecDeque::new();
    for scope in column(&scopes) {
        match client.simple_query_within(&build_hot_due_until_sql(&scope, policy), STEP_TIMEOUT).await {
            Ok(due) => waiting.extend(first_cell(&due).map(|due| (scope, due))),
            Err(err) => {
                receipt.hot_cap_trim_run = false;
                note_failure(&mut receipt, "hot_due", err)?;
            }
        }
    }
    while let Some((scope, due)) = waiting.pop_front() {
        if Instant::now() >= deadline {
            receipt.more_due = true;
            break;
        }
        match client.simple_query_within(&build_rollup_hot_to_warm_sql(&scope, &due), STEP_TIMEOUT).await {
            Ok(result) => {
                let moved = first_cell(&result).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
                if moved > 0 {
                    receipt.hot_to_warm_batches_run += 1;
                    receipt.hot_rows_moved += moved;
                }
                // A smaller batch was the last one of this subscription.
                if moved >= HOT_BATCH_ROWS {
                    waiting.push_back((scope, due));
                    tokio::time::sleep(BATCH_PAUSE).await;
                }
            }
            Err(err) => {
                receipt.hot_cap_trim_run = false;
                note_failure(&mut receipt, "hot_to_warm", err)?;
            }
        }
    }

    receipt.warm_to_cold_run = true;
    let scopes = client
        .simple_query_within(&build_list_scopes_sql("azure_telemetry_rollup_hourly"), STEP_TIMEOUT)
        .await?;
    let mut waiting: VecDeque<String> = column(&scopes).collect();
    while let Some(scope) = waiting.pop_front() {
        if Instant::now() >= deadline {
            receipt.more_due = true;
            break;
        }
        let sql = build_archive_warm_to_cold_sql(&scope, policy.warm_retention_days, policy.cold_retention_days);
        match client.simple_query_within(&sql, STEP_TIMEOUT).await {
            // The statement adds one manifest row per archived day, and none when nothing is due.
            Ok(result) if !result.command_tag.ends_with(" 0") => {
                waiting.push_back(scope);
                tokio::time::sleep(BATCH_PAUSE).await;
            }
            Ok(_) => {}
            Err(err) => {
                receipt.warm_to_cold_run = false;
                note_failure(&mut receipt, "warm_to_cold", err)?;
            }
        }
    }

    for (tag, sql) in [
        (
            "bitemp_to_cold",
            build_archive_closed_bitemporal_to_cold_sql(policy.closed_topology_hot_days, policy.cold_retention_days),
        ),
        (
            "gaps_to_cold",
            build_archive_resolved_gaps_to_cold_sql(policy.closed_topology_hot_days, policy.cold_retention_days),
        ),
        ("cold_expire", String::from(build_expire_cold_archives_sql())),
    ] {
        let result = client.simple_query_within(&sql, STEP_TIMEOUT).await;
        match tag {
            "bitemp_to_cold" => receipt.bitemporal_to_cold_run = result.is_ok(),
            "cold_expire" => receipt.cold_expired_run = result.is_ok(),
            _ => {}
        }
        if let Err(err) = result {
            note_failure(&mut receipt, tag, err)?;
        }
    }
    let _ = client.terminate().await;
    Ok(receipt)
}

/// Keeps going after a refused statement, but not after a broken connection.
fn note_failure(receipt: &mut HotColdCompactionReceipt, step: &str, err: String) -> Result<(), String> {
    if !err.starts_with("postgres query error:") {
        return Err(format!("{step}: {err}"));
    }
    if receipt.failures.len() < 10 {
        receipt.failures.push(format!("{step}: {err}"));
    }
    Ok(())
}

fn first_cell(result: &PgQueryResult) -> Option<String> {
    result.rows.first()?.first()?.clone()
}

fn column(result: &PgQueryResult) -> impl Iterator<Item = String> + '_ {
    result.rows.iter().filter_map(|row| row.first().cloned().flatten())
}

impl TemporalCausalStorePort for PgTemporalCausalAdapter {
    fn build_topology_as_of_query(
        &self,
        subscription_id: &str,
        as_of_iso: &str,
        effective_iso: &str,
    ) -> Result<String, &'static str> {
        build_bitemporal_topology_as_of_sql(subscription_id, as_of_iso, effective_iso)
    }

    fn build_telemetry_window_query(
        &self,
        resource_id: &str,
        concept: &str,
        from_iso: &str,
        cutoff_iso: &str,
        limit: usize,
    ) -> Result<String, &'static str> {
        build_azure_telemetry_window_sql(resource_id, concept, from_iso, cutoff_iso, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_temporal_causal_sql_enforces_as_of_and_rejects_injection(
    ) -> Result<(), &'static str> {
        let topo = build_bitemporal_topology_as_of_sql(
            "sub-prod-01",
            "2026-10-01T10:15:00Z",
            "2026-10-01T10:10:00Z",
        )?;
        assert!(topo.contains("recorded_at <= '2026-10-01T10:15:00Z'::timestamptz"));
        assert!(topo.contains("valid_from <= '2026-10-01T10:10:00Z'::timestamptz"));

        // Effective > as_of rejected
        assert!(build_bitemporal_topology_as_of_sql(
            "sub-prod-01",
            "2026-10-01T10:00:00Z",
            "2026-10-01T10:30:00Z",
        )
        .is_err());

        // Telemetry query strictly bounds both valid_at and ingested_at <= cutoff
        let tel = build_azure_telemetry_window_sql(
            "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-1",
            "http_5xx_or_zero",
            "2026-10-01T09:00:00Z",
            "2026-10-01T10:00:00Z",
            500,
        )?;
        assert!(tel.contains("ingested_at <= '2026-10-01T10:00:00Z'::timestamptz"));
        assert!(tel.contains("LIMIT 500"));

        // SQL injection in concept rejected
        assert!(build_azure_telemetry_window_sql(
            "res-1",
            "cpu; DROP TABLE azure_telemetry_series;",
            "2026-10-01T09:00:00Z",
            "2026-10-01T10:00:00Z",
            10,
        )
        .is_err());

        let rec = CausalEdgeEvidenceRecord {
            subscription_id: String::from("sub-prod-01"),
            cause_concept: String::from("nsg_rule_change"),
            relation_type: String::from("causes"),
            effect_concept: String::from("connection_failures"),
            evidence_grade: String::from("temporal_granger_supported"),
            optimal_lag_seconds: 60,
            granger_r2_gain: 0.4821,
            confounder_controlled: true,
            counterfactual_verified: false,
            evidence_cutoff_iso: String::from("2026-10-01T10:15:00Z"),
            graph_digest: String::from("sha256:0123456789abcdef"),
        };
        let up = build_upsert_causal_edge_evidence_sql(&rec)?;
        assert!(up.contains("INSERT INTO causal_edge_evidence"));
        assert!(up.contains(
            "ON CONFLICT (subscription_id, cause_concept, relation_type, effect_concept)"
        ));

        let ins = build_insert_azure_telemetry_point_sql(&TelemetrySeriesInsertRecord {
            subscription_id: String::from("sub-prod-01"),
            resource_id: String::from("scope-1/vm-1"),
            resource_type: String::from("compute.vm"),
            metric_or_change_concept: String::from("cpu_utilization_pct"),
            valid_at_iso: String::from("2026-11-28T10:00:00Z"),
            value: 72.5,
            status_tag: String::from("ok"),
            change_digest: None,
        })?;
        assert!(ins.contains("INSERT INTO azure_telemetry_series"));
        assert!(ins.contains("UPDATE azure_telemetry_series") && ins.ends_with("ON CONFLICT DO NOTHING"));

        let tiered = build_tiered_telemetry_window_sql(
            "scope-1/vm-1",
            "cpu_utilization_pct",
            "2026-10-01T00:00:00Z",
            "2026-11-28T10:00:00Z",
            7,
            1000,
        )?;
        assert!(tiered.contains("azure_telemetry_rollup_hourly"));
        assert!(tiered.contains("azure_telemetry_series"));
        assert!(build_rollup_hot_to_warm_sql("s", "2026-12-01").contains("azure_telemetry_rollup_hourly"));
        assert!(build_hot_due_until_sql("s", HotColdCompactionConfig::default()).contains("OFFSET 250000"));
        assert!(build_archive_warm_to_cold_sql("s", 90, 365).contains("ontology_cold_archive_manifest"));
        assert!(build_expire_cold_archives_sql().contains("legal_hold = FALSE"));

        let cal_sql = build_upsert_hot_calibration_state_sql(&HotCalibrationStateRecord {
            domain_slug: String::from("forseti-opa-verdict"),
            rolling_brier_ema: 0.145,
            last_calibration_drift: 0.08,
            total_settlements: 12,
            total_hot_vetoes: 1,
            zero_gain_streak: 0,
            blind_repeat_streak: 0,
        })?;
        assert!(cal_sql.contains("INSERT INTO hot_domain_calibration_state"));
        assert!(
            build_fetch_hot_calibration_state_sql("forseti-opa-verdict")?
                .contains("FROM hot_domain_calibration_state")
        );
        assert!(
            build_insert_hot_forecast_ticket_sql(&HotForecastTicketRecord {
                ticket_id: 42,
                domain_slug: String::from("assurance-twin"),
                target_scope: String::from("scope-abc/vm-01"),
                action_type_id: String::from("scale.out"),
                pre_registered_s1_conf: 0.82,
                predicted_rel_gain: 0.25,
                predicted_outcome: 0.31,
                conformal_lower: 0.21,
                conformal_upper: 0.41,
                registered_unix_ms: 1_700_000_000_000,
                ttl_ms: 1_800_000,
            })?
            .contains("INSERT INTO hot_forecast_ticket")
        );
        assert!(
            build_settle_hot_forecast_ticket_sql(42, "settled", 0.33, 0.04)?
                .contains("WHERE ticket_id = 42 AND settlement_status = 'open'")
        );
        assert!(build_fetch_latest_telemetry_by_resources_sql(
            &[String::from("scope-1/vm-1")],
            60,
            64,
        )?
        .contains("FROM azure_telemetry_series"));
        Ok(())
    }
}
