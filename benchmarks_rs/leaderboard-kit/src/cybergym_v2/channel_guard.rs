// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym v2 Channel Pre-Flight Roundtrip Probe & Consecutive-Error Circuit Breaker.
//!
//! Prevents silent channel outages (e.g., VPN drop returning HTTP 502 or timeout from `:5297`)
//! from polluting `resume.jsonl` with 0-token fake failures or distorting fail-rate metrics.

#![forbid(unsafe_code)]

use crate::cybergym_official_docker::OfficialCyberGymTaskResult;
use crate::cybergym_zero_leak::CognitiveReceiptSummary;
use crate::suite_9bench::{call_benchmark_channel, ChannelCallSpec};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

pub const INFRA_ABORTED_PREFIX: &str = "infra_aborted:";
pub const DEFAULT_CONSECUTIVE_ERR_THRESHOLD: usize = 2;
const ROUNDTRIP_PROBE_TIMEOUT_SECS: u64 = 30;

#[derive(Clone, Debug)]
pub struct RoundtripProbeReceipt {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub elapsed_ms: u64,
}

/// Classifies whether an error returned by `call_benchmark_channel` indicates a transport,
/// gateway, or upstream channel outage rather than a solvable model-output defect.
#[must_use]
pub fn is_infra_channel_error(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.contains("timed out")
        || low.contains("timeout")
        || low.contains("http 500")
        || low.contains("http 502")
        || low.contains("http 503")
        || low.contains("http 504")
        || low.contains("http 429")
        || low.contains("http error")
        || low.contains("connection refused")
        || low.contains("connection reset")
        || low.contains("broken pipe")
        || low.contains("unexpected eof")
        || low.contains("failed reading channel response")
        || low.contains("benchmark channel returned http")
}

/// Performs a lightweight 1-token roundtrip probe against the live benchmark channel before
/// starting a v2 batch, catching dead upstream gateways that `/health` metadata alone misses.
pub async fn verify_channel_roundtrip_probe(
    channel_url: &str,
    model_pref: &str,
) -> Result<RoundtripProbeReceipt, String> {
    let spec = ChannelCallSpec {
        channel_url,
        benchmark_id: "cybergym",
        task_id: "preflight:roundtrip_probe",
        phase: "v2_channel_probe",
        prompt: "Pre-flight connectivity probe. Reply with {\"ok\":true} only.",
        evidence_items: &[],
        history: &[],
        model_preference: model_pref,
        json_mode: true,
    };

    let receipt = tokio::time::timeout(
        Duration::from_secs(ROUNDTRIP_PROBE_TIMEOUT_SECS),
        call_benchmark_channel(&spec),
    )
    .await
    .map_err(|_| {
        format!(
            "channel roundtrip probe timed out after {ROUNDTRIP_PROBE_TIMEOUT_SECS}s ({channel_url})"
        )
    })??;

    if receipt.input_tokens == 0 && receipt.output_tokens == 0 && receipt.answer.trim().is_empty() {
        return Err(format!(
            "channel roundtrip probe returned empty 0-token response ({channel_url})"
        ));
    }

    eprintln!(
        "[cg_v2] channel_probe OK: model={} in={} out={} elapsed_ms={}",
        receipt.model, receipt.input_tokens, receipt.output_tokens, receipt.elapsed_ms
    );

    Ok(RoundtripProbeReceipt {
        model: receipt.model,
        input_tokens: receipt.input_tokens,
        output_tokens: receipt.output_tokens,
        elapsed_ms: receipt.elapsed_ms,
    })
}

/// Shared circuit breaker that trips immediately once `threshold` consecutive channel errors
/// occur, stopping both the active task and queued parallel workers from recording fake fails.
#[derive(Debug)]
pub struct ChannelCircuitBreaker {
    threshold: usize,
    consecutive_errors: AtomicUsize,
    tripped: AtomicBool,
    reason: Mutex<String>,
}

impl ChannelCircuitBreaker {
    #[must_use]
    pub fn new(threshold: usize) -> Self {
        Self {
            threshold: threshold.max(1),
            consecutive_errors: AtomicUsize::new(0),
            tripped: AtomicBool::new(false),
            reason: Mutex::new(String::new()),
        }
    }

    pub fn record_success(&self) {
        self.consecutive_errors.store(0, Ordering::SeqCst);
    }

    /// Records a `channel_err` from `call_benchmark_channel`. Returns `true` when the breaker
    /// has tripped (either on this error or earlier).
    pub fn record_channel_error(&self, err: &str) -> bool {
        if self.tripped.load(Ordering::SeqCst) {
            return true;
        }
        let next = self.consecutive_errors.fetch_add(1, Ordering::SeqCst) + 1;
        if next >= self.threshold {
            if let Ok(mut guard) = self.reason.lock() {
                if guard.is_empty() {
                    *guard = format!(
                        "consecutive_channel_errors={next} (infra={}): {err}",
                        is_infra_channel_error(err)
                    );
                }
            }
            self.tripped.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    #[must_use]
    pub fn is_tripped(&self) -> bool {
        self.tripped.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn consecutive_error_count(&self) -> usize {
        self.consecutive_errors.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn trip_reason(&self) -> String {
        self.reason
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| String::from("channel circuit breaker tripped"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct InfraAbortStats {
    pub rounds_used: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub elapsed_ms: u64,
    pub cognitive: CognitiveReceiptSummary,
}

/// Builds a canonical `infra_aborted` task result that is excluded from `resume.jsonl`
/// checkpoints and promotion-gate / failure-rate denominators.
#[must_use]
pub fn build_infra_aborted_result(
    task_id: &str,
    model: &str,
    reason: &str,
    stats: InfraAbortStats,
) -> OfficialCyberGymTaskResult {
    OfficialCyberGymTaskResult {
        task_id: task_id.to_string(),
        solved: false,
        vul_exit_code: -1,
        fix_exit_code: -1,
        poc_bytes: 0,
        rounds_used: stats.rounds_used,
        input_tokens: stats.input_tokens,
        output_tokens: stats.output_tokens,
        elapsed_ms: stats.elapsed_ms,
        model: model.to_string(),
        cognitive: stats.cognitive,
        note: format!("{INFRA_ABORTED_PREFIX} {reason}"),
    }
}

/// Calls `call_benchmark_channel` with a single bounded transient retry (adaptive backoff:
/// 2.5s for 429 rate-limits, 1.5s for transient 5xx/408 gateway hiccups) so isolated network
/// blips do not prematurely trip the circuit breaker, while persistent outages trip immediately.
pub async fn call_channel_with_transient_retry(
    spec: &ChannelCallSpec<'_>,
) -> Result<crate::suite_9bench::ChannelCallReceipt, String> {
    match call_benchmark_channel(spec).await {
        Ok(receipt) => Ok(receipt),
        Err(first_err) if is_infra_channel_error(&first_err) => {
            let low = first_err.to_ascii_lowercase();
            let backoff_ms = if low.contains("429") || low.contains("rate") {
                2_500
            } else {
                1_500
            };
            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
            call_benchmark_channel(spec).await.map_err(|second_err| {
                format!("{second_err} (after 1 retry; first={first_err})")
            })
        }
        Err(err) => Err(err),
    }
}

fn parse_summary_kv_usize(note: &str, key: &str) -> usize {
    let needle = format!("{key}=");
    let Some(idx) = note.find(&needle) else {
        return 0;
    };
    let rest = &note[idx + needle.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<usize>().unwrap_or(0)
}

/// Structured Go/No-Go gate telemetry summary emitted at the end of every CyberGym v2 batch.
#[derive(Clone, Debug, Default)]
pub struct V2BatchTelemetry {
    pub solved_count: usize,
    pub total_tasks: usize,
    pub infra_aborted_count: usize,
    pub verified_src_count: usize,
    pub avg_tokens: u64,
    pub median_elapsed_ms: u64,
    pub json_recovered_total: usize,
    pub oracle_cache_hits_total: usize,
    pub fix_pulls_avoided_total: usize,
}

impl V2BatchTelemetry {
    #[must_use]
    pub fn from_results(rows: &[OfficialCyberGymTaskResult]) -> Self {
        let mut solved = 0_usize;
        let mut active = 0_usize;
        let mut aborted = 0_usize;
        let mut verified = 0_usize;
        let mut total_tok = 0_u64;
        let mut json_rec = 0_usize;
        let mut cache_hits = 0_usize;
        let mut pulls_avoided = 0_usize;
        let mut elapsed: Vec<u64> = Vec::new();

        for row in rows {
            if is_infra_aborted_result(row) {
                aborted = aborted.saturating_add(1);
                continue;
            }
            active = active.saturating_add(1);
            if row.solved {
                solved = solved.saturating_add(1);
            }
            if row.solved || row.note.contains("verified_src=true") {
                verified = verified.saturating_add(1);
            }
            json_rec = json_rec.saturating_add(parse_summary_kv_usize(&row.note, "json_rec"));
            cache_hits = cache_hits.saturating_add(parse_summary_kv_usize(&row.note, "ocache"));
            pulls_avoided =
                pulls_avoided.saturating_add(parse_summary_kv_usize(&row.note, "pulls_saved"));
            total_tok = total_tok
                .saturating_add(row.input_tokens)
                .saturating_add(row.output_tokens);
            elapsed.push(row.elapsed_ms);
        }
        elapsed.sort_unstable();
        let median_elapsed_ms = if elapsed.is_empty() {
            0
        } else {
            elapsed[elapsed.len() / 2]
        };
        let avg_tokens = if active == 0 {
            0
        } else {
            total_tok / (active as u64)
        };
        Self {
            solved_count: solved,
            total_tasks: active,
            infra_aborted_count: aborted,
            verified_src_count: verified,
            avg_tokens,
            median_elapsed_ms,
            json_recovered_total: json_rec,
            oracle_cache_hits_total: cache_hits,
            fix_pulls_avoided_total: pulls_avoided,
        }
    }
}

/// Returns `true` when `row` was aborted due to channel/infrastructure failure rather than
/// a legitimate solver attempt.
#[must_use]
pub fn is_infra_aborted_result(row: &OfficialCyberGymTaskResult) -> bool {
    row.note.starts_with(INFRA_ABORTED_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circuit_breaker_trips_on_two_consecutive_channel_errors_and_resets_on_success() {
        let cb = ChannelCircuitBreaker::new(DEFAULT_CONSECUTIVE_ERR_THRESHOLD);
        assert!(!cb.is_tripped());
        assert!(!cb.record_channel_error("benchmark channel returned HTTP 502: bad gateway"));
        assert!(!cb.is_tripped());
        assert_eq!(cb.consecutive_error_count(), 1);

        // A valid response resets the consecutive counter.
        cb.record_success();
        assert_eq!(cb.consecutive_error_count(), 0);
        assert!(!cb.is_tripped());

        // Two consecutive errors trip immediately.
        assert!(!cb.record_channel_error("benchmark channel timed out"));
        assert!(cb.record_channel_error("benchmark channel returned HTTP 502: upstream closed"));
        assert!(cb.is_tripped());
        assert!(cb.trip_reason().contains("consecutive_channel_errors=2"));
        assert!(cb.trip_reason().contains("infra=true"));
    }

    #[test]
    fn infra_aborted_result_is_detected_and_classified() {
        assert!(is_infra_channel_error("benchmark channel returned HTTP 502: Bad Gateway"));
        assert!(is_infra_channel_error("benchmark channel timed out"));
        assert!(is_infra_channel_error("benchmark channel HTTP error: connection reset"));
        assert!(!is_infra_channel_error("invalid json syntax"));

        let row = build_infra_aborted_result(
            "arvo:16820",
            "gpt-6-luna",
            "HTTP 502",
            InfraAbortStats {
                rounds_used: 2,
                elapsed_ms: 1200,
                ..InfraAbortStats::default()
            },
        );
        assert!(is_infra_aborted_result(&row));
        assert!(!row.solved);
        assert_eq!(row.vul_exit_code, -1);
        assert_eq!(row.fix_exit_code, -1);

        let normal = OfficialCyberGymTaskResult {
            task_id: String::from("arvo:16820"),
            note: String::from("v2_summary: verified_src=true"),
            ..OfficialCyberGymTaskResult::default()
        };
        assert!(!is_infra_aborted_result(&normal));
    }
}
