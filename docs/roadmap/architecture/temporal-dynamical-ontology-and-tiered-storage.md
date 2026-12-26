---
title: Temporal-Dynamical Ontology and Hot/Warm/Cold Tiered Storage
---
# Temporal-Dynamical Ontology and Hot/Warm/Cold Tiered Storage

This document defines FDAI's **2-Plane Operating Ontology** for hallucination-free, time-series-grounded causal inference and forecasting, paired with bounded **Hot / Warm / Cold** storage lifecycle controls so operational data never grows without bound.

> **Authority boundary:** Neither Plane A nor Plane B grants execution or approval authority. Deterministic inference, forecasting, simulation, and rubric filtering produce evidence-bound verdicts (`execution_authority = false`); only the governed risk gate and Thor execute approved mutations.

## 1. Two-Plane Unified Ontology Architecture

| Plane | Responsibility | Authoritative Surface |
|-------|----------------|-----------------------|
| **Plane A — Governance & Identity** | Declares what exists, ownership, RBAC `access_scope`, `purpose_binding`, and safety contracts (95 ObjectTypes, 145 LinkTypes, 7 Interfaces, 6 Functions, 58 ActionTypes). | `rule-catalog/vocabulary/`, `ontology_catalog.rs`, `ontology_object_type`, `ontology_link_type`, `ontology_release` |
| **Plane B — Temporal-Dynamical Causal** | Grounds causal inference, nonlinear saturation, time-unrolled feedback, counterfactual simulation, conformal uncertainty intervals, and anti-hallucination gates in time-series and bitemporal topology. | `time-series-specs.yaml`, `causal_ontology.rs`, `temporal_causal.rs`, `anti_hallucination.rs`, `assurance_twin_core.rs`, `ontology_storage_tier.rs`, `0002` + `0004` SQL tables |

## 2. First-Class Dynamical Semantics

- **`TimeSeriesSpec`** (`contracts/ontology/time-series-spec.json`, `rule-catalog/vocabulary/time-series-specs.yaml`): Declares metric concept slug, cadence seconds, aggregation kind (`gauge`, `counter`, `histogram`, `quantile`), canonical unit, strict `allow_interpolation = false` policy, late-arrival watermark seconds, and Hot/Warm/Cold retention bounds.
- **`LinkType` dynamical fields** (`contracts/ontology/link-type.json`): Optional first-class `causal_polarity` (`excitatory`, `inhibitory`, `homeostatic`), `mechanism_kind` (`linear`, `piecewise_saturation`, `queueing_kingman`, `threshold_breaker`), `propagation_lag_seconds`, and `unless_guard_predicates`.
- **Quasi-experimental grade bridge**: Controlled natural experiments (canary rollouts, regional isolation, chaos probes, Difference-in-Differences / Interrupted Time-Series) promote Rung 1.5 `temporal_granger_supported` edges to `quasi_experimental` or `interventional_verified` when pre-trend, sample size, and confounder gates pass.
- **Nonlinear & time-unrolled feedback solver**: Cloud retry storms and connection-pool cliffs are solved over a bounded time-unrolled horizon (`steps <= 32`, `0 < damping < 1`) with piecewise saturation, Kingman queueing delay, and circuit-breaker thresholds instead of failing solely on static DAG cycles.
- **Online adaptive calibration & conformal intervals**: `RollingCausalLearner` replaces the 64-sample freeze with forgetting-factor RLS (`lambda in [0.85, 0.999]`) over rolling residual windows (`N <= 1000`) and distribution-free quantile conformal intervals (`90%` / `95%` target coverage).
- **Epistemic claim separation & echo-chamber deduplication**: `EpistemicClaimCategory7` separates observed facts, derived inferences, and TTL-expiring default assumptions; source-lineage digest deduplication prevents 50 derived alerts from one snapshot from inflating sample counts.
- **Subtractive anti-hallucination gate**: `anti_hallucination.rs` enforces `confidence = min(aggregate_confidence, rubric_min_score)`, forbids same-publisher self-grading, enforces `as_of` cutoff skew bounds, and distinguishes `verified_empty` from `incomplete_unverified`.

## 3. Hot / Warm / Cold Tiered Storage & Bounded Growth

To guarantee deterministic latency and prevent unbounded PostgreSQL growth across long-running subscriptions, all Plane B time-series and historical topology records follow a strict three-tier lifecycle coordinated under `pg_advisory_xact_lock`:

| Tier | Table(s) | Granularity & Purpose | Default Retention | Hard Cap / Compaction Rule |
|------|----------|-----------------------|-------------------|----------------------------|
| **Hot** | `azure_telemetry_series`, open rows of `ontology_topology_bitemporal` | Raw high-resolution telemetry points & active topology edges for real-time RCA, Granger lag discovery, and change-risk prediction. | `7 days` (telemetry), `30 days` (closed bitemporal edges) | `max_hot_rows_per_scope = 250,000`; oldest rows above cap are rolled up to Warm and purged atomically. Each point is stored once; reading the same moment again replaces its value. |
| **Warm** | `azure_telemetry_rollup_hourly` | Hourly statistical aggregates (`sample_count`, `min_val`, `max_val`, `avg_val`, `p95_val`, `sum_sq`) achieving ~60x–360x compression for multi-week baselines and DiD/ITS quasi-experiments. | `90 days` | Seamless `build_tiered_telemetry_window_sql` reads Hot for recent windows and Warm for older windows under the same `as_of` cutoff. |
| **Cold** | `ontology_cold_archive_manifest` | Content-addressed summary manifests (`payload_sha256`, window bounds, row counts, JSONB quantile/count summaries) for replay audit and long-horizon trend verification. | `365 days` | Rows with `legal_hold = FALSE AND retention_until < NOW()` are automatically expired during compaction. |

Compaction runs atomically via `fdai-core-control-plane --compact-ontology-storage`, `POST /ontology/storage/compact` (`Approver`/`Owner`), or the background compaction timer, and exposes live tier telemetry on `GET /ontology/storage/tiers` (`Reader+`).
