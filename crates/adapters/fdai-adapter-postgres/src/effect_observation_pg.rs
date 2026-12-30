// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust PostgreSQL Writer & Reader for Constitution Principle 8 (`independent_effect_observation`).
//!
//! Enforces every invariant of `0053_branches__core-control-plane__versions__20260913_core_effect_observation.sql`
//! fail-closed before touching PostgreSQL:
//! - Strict 64-hex `sha256:` digests for evidence identity, receipt, prior receipt, and safeguard bundle.
//! - Strict 3-party identity separation (`observer_instance_id`, `executor_instance_id`, `source_instance_id`
//!   must be pairwise distinct case-insensitively).
//! - Strict hash-chain start rule (`sequence == 1` iff `prior_receipt_digest.is_none()`).
//! - Exact agreement between `outcome`, `disposition`, and `effect_verified`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::{pg_quote_literal, PgConnectionConfig, PgWireClient};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndependentEffectOutcome {
    Verified,
    Failed,
    Missing,
    Stale,
    Conflicting,
    Censored,
    Unavailable,
}

impl IndependentEffectOutcome {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "verified" => Some(Self::Verified),
            "failed" => Some(Self::Failed),
            "missing" => Some(Self::Missing),
            "stale" => Some(Self::Stale),
            "conflicting" => Some(Self::Conflicting),
            "censored" => Some(Self::Censored),
            "unavailable" => Some(Self::Unavailable),
            _ => None,
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Failed => "failed",
            Self::Missing => "missing",
            Self::Stale => "stale",
            Self::Conflicting => "conflicting",
            Self::Censored => "censored",
            Self::Unavailable => "unavailable",
        }
    }

    #[must_use]
    pub const fn disposition(self) -> &'static str {
        match self {
            Self::Verified => "effect_verified",
            Self::Failed => "recovery_required",
            Self::Missing
            | Self::Stale
            | Self::Conflicting
            | Self::Censored
            | Self::Unavailable => "unknown_hold",
        }
    }

    #[must_use]
    pub const fn effect_verified(self) -> bool {
        matches!(self, Self::Verified)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndependentEffectObservationRecord {
    pub evidence_identity_digest: String,
    pub sequence: i32,
    pub observation_id: String,
    pub receipt_digest: String,
    pub prior_receipt_digest: Option<String>,
    pub safeguard_bundle_digest: String,
    pub outcome: IndependentEffectOutcome,
    pub observer_instance_id: String,
    pub executor_instance_id: String,
    pub source_instance_id: String,
    pub receipt_json: String,
}

fn is_sha256_prefixed_64hex(raw: &str) -> bool {
    let Some(hex) = raw.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_valid_instance_id(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty() && t.len() <= 512 && !t.bytes().any(|b| b < 0x20 || b == 0x7f)
}

/// Validates all constitutional and PostgreSQL CHECK invariants fail-closed.
pub fn validate_independent_effect_observation(
    rec: &IndependentEffectObservationRecord,
) -> Result<(), &'static str> {
    if !is_sha256_prefixed_64hex(&rec.evidence_identity_digest) {
        return Err("evidence_identity_digest must match ^sha256:[0-9a-f]{64}$");
    }
    if rec.sequence <= 0 {
        return Err("sequence must be > 0");
    }
    if !is_valid_instance_id(&rec.observation_id) {
        return Err("observation_id must be 1..=512 non-control characters");
    }
    if !is_sha256_prefixed_64hex(&rec.receipt_digest) {
        return Err("receipt_digest must match ^sha256:[0-9a-f]{64}$");
    }
    match (rec.sequence == 1, rec.prior_receipt_digest.as_deref()) {
        (true, None) => {}
        (true, Some(_)) => return Err("sequence=1 must have null prior_receipt_digest"),
        (false, None) => return Err("sequence>1 requires prior_receipt_digest"),
        (false, Some(prev)) => {
            if !is_sha256_prefixed_64hex(prev) {
                return Err("prior_receipt_digest must match ^sha256:[0-9a-f]{64}$");
            }
        }
    }
    if !is_sha256_prefixed_64hex(&rec.safeguard_bundle_digest) {
        return Err("safeguard_bundle_digest must match ^sha256:[0-9a-f]{64}$");
    }
    if !is_valid_instance_id(&rec.observer_instance_id)
        || !is_valid_instance_id(&rec.executor_instance_id)
        || !is_valid_instance_id(&rec.source_instance_id)
    {
        return Err("observer, executor, and source instance IDs must be 1..=512 chars");
    }
    let obs = rec.observer_instance_id.trim().to_ascii_lowercase();
    let exe = rec.executor_instance_id.trim().to_ascii_lowercase();
    let src = rec.source_instance_id.trim().to_ascii_lowercase();
    if obs == exe || obs == src || exe == src {
        return Err("observer, executor, and source instance IDs must be pairwise distinct");
    }
    let trimmed_json = rec.receipt_json.trim();
    if !(trimmed_json.starts_with('{') && trimmed_json.ends_with('}'))
        || trimmed_json.len() > 65_536
    {
        return Err("receipt_json must be a JSON object <= 64 KiB");
    }
    Ok(())
}

/// Builds an injection-safe `INSERT INTO independent_effect_observation` statement.
pub fn build_insert_independent_effect_observation_sql(
    rec: &IndependentEffectObservationRecord,
) -> Result<String, &'static str> {
    validate_independent_effect_observation(rec)?;
    let eid = pg_quote_literal(&rec.evidence_identity_digest);
    let obs_id = pg_quote_literal(rec.observation_id.trim());
    let rcpt_dig = pg_quote_literal(&rec.receipt_digest);
    let prior_sql = match rec.prior_receipt_digest.as_deref() {
        Some(p) => pg_quote_literal(p),
        None => String::from("NULL"),
    };
    let sg_dig = pg_quote_literal(&rec.safeguard_bundle_digest);
    let outcome = pg_quote_literal(rec.outcome.slug());
    let disp = pg_quote_literal(rec.outcome.disposition());
    let verified = if rec.outcome.effect_verified() { "TRUE" } else { "FALSE" };
    let observer = pg_quote_literal(rec.observer_instance_id.trim());
    let executor = pg_quote_literal(rec.executor_instance_id.trim());
    let source = pg_quote_literal(rec.source_instance_id.trim());
    let receipt = pg_quote_literal(rec.receipt_json.trim());
    let sequence: i32 = rec.sequence;
    Ok(format!(
        "INSERT INTO independent_effect_observation (\
            evidence_identity_digest, sequence, observation_id, receipt_digest, \
            prior_receipt_digest, safeguard_bundle_digest, outcome, disposition, \
            effect_verified, observer_instance_id, executor_instance_id, \
            source_instance_id, receipt\
        ) VALUES (\
            {eid}, {sequence}, {obs_id}, {rcpt_dig}, {prior_sql}, {sg_dig}, {outcome}, \
            {disp}, {verified}, {observer}, {executor}, {source}, {receipt}::jsonb\
        )"
    ))
}

#[must_use]
pub fn build_fetch_recent_effect_observations_sql(limit: usize) -> String {
    let lim = limit.clamp(1, 200);
    format!(
        "SELECT evidence_identity_digest, sequence, observation_id, receipt_digest, \
                outcome, disposition, effect_verified, observer_instance_id, \
                executor_instance_id, source_instance_id, recorded_at::text \
         FROM independent_effect_observation \
         ORDER BY recorded_at DESC LIMIT {lim}"
    )
}

/// Inserts a validated independent effect observation record into PostgreSQL.
pub async fn record_independent_effect_observation(
    cfg: &PgConnectionConfig,
    rec: &IndependentEffectObservationRecord,
) -> Result<(), String> {
    let sql = build_insert_independent_effect_observation_sql(rec).map_err(String::from)?;
    PgWireClient::query_once(cfg, &sql).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record() -> IndependentEffectObservationRecord {
        let dig = format!("sha256:{}", "a".repeat(64));
        let rcpt = format!("sha256:{}", "b".repeat(64));
        let sg = format!("sha256:{}", "c".repeat(64));
        IndependentEffectObservationRecord {
            evidence_identity_digest: dig,
            sequence: 1,
            observation_id: String::from("obs-sub-01-chg-42"),
            receipt_digest: rcpt,
            prior_receipt_digest: None,
            safeguard_bundle_digest: sg,
            outcome: IndependentEffectOutcome::Verified,
            observer_instance_id: String::from("heimdall-verifier-01"),
            executor_instance_id: String::from("thor-executor-01"),
            source_instance_id: String::from("azure-arm-resource-graph"),
            receipt_json: String::from("{\"status\":\"verified\",\"latency_ms\":42}"),
        }
    }

    #[test]
    fn enforces_three_party_identity_separation_and_hash_chain() {
        let good = sample_record();
        let sql = build_insert_independent_effect_observation_sql(&good).expect("valid sql");
        assert!(sql.contains("INSERT INTO independent_effect_observation"));
        assert!(sql.contains("'effect_verified'"));
        assert!(sql.contains("TRUE"));

        // Self-verification (observer == executor) MUST fail closed
        let mut self_verif = sample_record();
        self_verif.observer_instance_id = String::from("THOR-EXECUTOR-01");
        assert!(validate_independent_effect_observation(&self_verif).is_err());

        // Sequence > 1 without prior_receipt_digest MUST fail closed
        let mut broken_chain = sample_record();
        broken_chain.sequence = 2;
        broken_chain.prior_receipt_digest = None;
        assert!(validate_independent_effect_observation(&broken_chain).is_err());

        // Sequence == 2 with valid prior_receipt_digest succeeds
        broken_chain.prior_receipt_digest = Some(format!("sha256:{}", "d".repeat(64)));
        assert!(validate_independent_effect_observation(&broken_chain).is_ok());

        // Failed outcome maps to recovery_required and effect_verified=FALSE
        let mut failed = sample_record();
        failed.outcome = IndependentEffectOutcome::Failed;
        let fail_sql = build_insert_independent_effect_observation_sql(&failed).expect("failed sql");
        assert!(fail_sql.contains("'recovery_required'"));
        assert!(fail_sql.contains("FALSE"));
    }
}
