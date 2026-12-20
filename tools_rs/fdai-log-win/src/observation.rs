use serde::{Deserialize, Serialize};

use crate::integrity::EvidenceSufficiency;
use crate::model::{BreachVerdict, OnPremAnalysisReport};
use crate::time_util::{parse_flexible_timestamp_ms, unix_ms_to_iso_utc};

#[derive(Deserialize, Serialize)]
enum ObservationSchema {
    #[serde(rename = "fdai.log_win_observation.v1")]
    V1,
}

#[derive(Deserialize, Serialize)]
enum Confirmation {
    #[serde(rename = "not_independently_verified")]
    NotIndependentlyVerified,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FindingCounts {
    critical: u64,
    high: u64,
    medium: u64,
    low: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    schema: ObservationSchema,
    generated_at_utc: String,
    analysis_round: u32,
    assessment: BreachVerdict,
    confirmation: Confirmation,
    evidence_sufficiency: EvidenceSufficiency,
    security_review: bool,
    collection_review: bool,
    finding_counts: FindingCounts,
}

impl Observation {
    pub(super) fn from_report(report: &OnPremAnalysisReport) -> Self {
        Self {
            schema: ObservationSchema::V1,
            generated_at_utc: report.generated_at_utc.clone(),
            analysis_round: report.analysis_round,
            assessment: report.verdict,
            confirmation: Confirmation::NotIndependentlyVerified,
            evidence_sufficiency: report.evidence_integrity.level,
            security_review: needs_security_review(report.verdict),
            collection_review: report.evidence_integrity.level != EvidenceSufficiency::Sufficient,
            finding_counts: FindingCounts {
                critical: report.critical_count,
                high: report.high_count,
                medium: report.medium_count,
                low: report.low_count,
            },
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if !parse_flexible_timestamp_ms(&self.generated_at_utc)
            .is_some_and(|ts| unix_ms_to_iso_utc(ts) == self.generated_at_utc)
        {
            return Err(String::from(
                "observation requires a canonical UTC timestamp",
            ));
        }
        if self.security_review != needs_security_review(self.assessment)
            || self.collection_review
                != (self.evidence_sufficiency != EvidenceSufficiency::Sufficient)
        {
            return Err(String::from(
                "observation review flags disagree with the assessment",
            ));
        }
        Ok(())
    }
}

fn needs_security_review(verdict: BreachVerdict) -> bool {
    matches!(
        verdict,
        BreachVerdict::LikelyCompromised
            | BreachVerdict::HighRiskIndicators
            | BreachVerdict::SuspiciousActivity
    )
}
