---
title: Temporal Causal Inference and Azure Change Risk Prediction
status: active
scope: fdai-domain-core, fdai-ports, fdai-adapter-postgres, migrations
---

# Temporal Causal Inference and Azure Change Risk Prediction

## 1. Purpose and authority boundary

This document defines the architecture and the invariants with which FDAI combines the bitemporal operating ontology in PostgreSQL with the time series of Azure changes and metrics. From them it deterministically performs **cause and effect checks (Rung 1.5), prediction of what a change will affect (Rung 2), counterfactual evaluation of an intervention (Rung 3), two-layer root cause analysis (RCA), and detection of missing prevention across resources of the same class**.

> **Authority boundary (invariant):** Causal inference and risk prediction are only **evidence** for a `DecisionCase`, a change risk level, and a review gate. The rule verifier, safety checks, approval policy, and audit ledger of the control loop keep the authority to permit and apply a change.

---

## 2. Layers (hexagonal architecture)

| Layer | Location | Responsibility | Constraint |
|---|---|---|---|
| **Domain core** | `crates/core/fdai-domain-core` | I/O-free Rust causal graph (`causal_ontology.rs`) and the kernels for temporal causality, prediction, two-layer RCA, and bitemporal chains (`temporal_causal.rs`) | `std` only, `#![forbid(unsafe_code)]`, no `unwrap`, `expect`, or `panic` |
| **Ports** | `crates/ports/fdai-ports` | Storage-independent trait `TemporalCausalStorePort` | No dependency on an I/O driver |
| **PostgreSQL adapter** | `crates/adapters/fdai-adapter-postgres` | SQL builders and `PgWireClient` execution for bitemporal topology at `as_of`, Azure time series, and upserts of causal edges that measurements support | Blocks SQL injection, requires finite numbers and normalized identifiers |
| **Database schema** | `migrations/0002_temporal_causal_ontology.sql` | Tables for bitemporal topology, Azure change and metric series, causal evidence, and prevention gaps | `CHECK` constraints block contaminated, zero-variance, and non-finite values |

---

## 3. Storage model in PostgreSQL

### 3.1 Bitemporal ontology topology (`ontology_topology_bitemporal`)

- Every relationship edge `(source_ref, relation_type, target_ref)` keeps its validity interval `[valid_from, valid_to)` and the time `recorded_at` when FDAI recorded it.
- Every causal investigation and change risk prediction reads only edges before a fixed evidence cutoff, `evidence_cutoff (as_of)`: `recorded_at <= as_of AND valid_from <= effective AND (valid_to IS NULL OR valid_to > effective)`.
- Topology generations (`graph_generation`) of different moments are never mixed. Both the database query and the domain kernel block samples and edges from the future.

### 3.2 One time series for Azure changes and metrics (`azure_telemetry_series`)

- **Main principle:** Change events from the Azure Activity Log, ARM, Terraform, and AKS (such as `nsg_rule_change`, `rbac_assignment_change`, `keyvault_secret_expiry`, `vm_power_state_change`, `sku_downscale`, and `diagnostic_settings_disabled`) and observed metrics (`http_5xx_rate`, `p99_latency_ms`, `cpu_utilization`, `memory_pressure`, `connection_failures`) are stored as **time series points of the same schema**.
- Main columns: `(subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, ingested_at, value, status_tag, change_digest)`.
- **One moment is stored once:** The unique key is `(resource_id, metric_or_change_concept, valid_at, subscription_id, change_digest)`. When overlapping collection windows read the same moment again, FDAI replaces the value instead of adding a row. `change_digest` distinguishes different events of the same moment.
- **Kinds of values:** Metrics that count, such as requests, errors, and tokens, are 5-minute sums. Metrics that measure a level, such as utilization and connections, are averages. Response times are in milliseconds.
- **Stress conversion:** Only counts of errors, failures, and throttling, utilization, and response times can reach a threshold. Plain volume (requests, tokens, bytes) never reaches one, however large it is.
- **Activity Log:** Only successful writes and deletions of the `Administrative` category and operations that change settings (such as `restart` and `regenerateKey`) become change events. Reads, audits, health notices, policy evaluations, autoscale notices, and requests that started or failed stay in the journal only. The worker applies the same rule to rows that an earlier version stored.
- **Error rates from logs:** A resource without errors is stored as 0. FDAI reads up to 100 rows per workspace, those with the most errors first.

### 3.3 Ledger of causal edges that measurements support (`causal_edge_evidence`)

- In every cycle the worker stores the result of each compared pair with its grade as `(cause_concept, relation_type, effect_concept, evidence_grade, optimal_lag_seconds, granger_r2_gain, confounder_controlled, counterfactual_verified, evidence_cutoff, graph_digest)`. Readers use only `temporal_granger_supported` and stronger grades as evidence.
- One transaction **replaces** the results of the previous cycle. A relationship that this cycle didn't confirm doesn't remain as evidence. A cycle that couldn't read telemetry changes nothing.
- A resource pair with a conclusion is stored as a `CausalHypothesis` and an `EvidenceArtifact` that holds the measurements. The links are `EvidenceArtifact → evidence_supports_hypothesis / evidence_refutes_hypothesis → CausalHypothesis` and `EvidenceArtifact → evidence_concerns_resource → Resource`.
- A counterfactual result that was computed from the graph isn't an observation, so it's never stored with a grade above `association_only`.

---

## 4. Inference algorithms and invariants

### 4.1 Pearl backdoor confounders (never mistake an instrument for one)

- In the chain `Z -> X -> Y`, `Z` is an instrument for `X`, not a confounder of `X` and `Y`.
- The set of backdoor confounders is the intersection of `ancestors(X)` and **`ancestors_excluding(Y, X)`, which blocks the path through `X`**, without `descendants(X)`.
- The d-separation role of a third variable `Z` is `Confounder`, `Mediator`, `Collider`, or `Neutral`. This prevents overcontrol of a mediator (`X -> Z -> Y`) and collider bias (`X -> Z <- Y`).

### 4.2 Rung 1.5: temporal causality (defense against non-stationarity, outliers, and confounding)

1. **Block samples from the future (`as_of` cutoff):** Every sample with `valid_at_ms > evidence_cutoff_ms` is removed before any statistics.
2. **Regular time grid:** Both series become averages of the same interval (5 minutes in the worker). An interval without a value stays empty; neighboring values never fill it. Change events are recorded only when they happen, so an interval without a record means "no change (0)".
3. **Trend removal:** If a series has a first-order autocorrelation of `0.85` or more, both series and the control variables are differenced.
4. **Rank transformation:** Values become normal scores of their ranks, so that a few extreme values don't look like a relationship.
5. **Lagged regression test:** The p-value comes from how much the error shrinks when past values of the cause (linear and quadratic terms) join a regression on past values of the effect, the control variables, and daily and half-daily cycles. The p-value is corrected for the number of lags tried.
6. **Correction for many comparisons:** The p-value is multiplied by the number of all pairs compared in one cycle, and a result stays only at `0.01` or below. With many pairs, some look significant by chance even without a relationship.
7. **Conditions for `temporal_granger_supported`:** Significant, a gain of at least `0.05`, a lead of at least `0.05` over the opposite direction, a path from cause to effect in the failure graph, and every confounder that the graph names measured and controlled. Without any one of them the grade is `association_only` or lower.
8. **Condition for `confounded`:** Only when the result is significant without control and disappears with control.
9. **Too few samples:** Both series need at least 15 values that differ from their usual value. Otherwise the result is `insufficient_evidence`.

Six kinds of unrelated random series (white noise, slow noise, random walk, extreme values, events, and the same daily cycle) were measured 3,000 times each. At most 1.9% of single pairs were wrongly judged a cause and at most 4.2% were wrongly judged related. After the correction for 40 pairs, about 2.7% of the 40-pair groups held one wrong result. A regression test keeps these limits.

This grade is evidence that one series precedes the other, not proof of a cause. A common cause that the graph doesn't know, such as one schedule that two jobs follow, can remain.

### 4.2.1 Pairs that the worker compares

- Pairs of concepts within one resource that have a path in the failure graph.
- Two resources connected by a runtime dependency (`depends_on`, `routes_to`, `runtime_calls`, `workload_depends_on`, `workload_runs_on`, `kubernetes_backed_by`, `kubernetes_scheduled_on`). The dependency is the cause and its user is the effect. The request volume of the user and resources on which both depend are controlled.
- Eight pairs of concepts for the whole subscription.
- One cycle is limited to 800 measured series, 10,000 change record series, and 1,000 pairs. The two series limits are separate, so many change records don't push out measurements. The worker status reports what was left out as `series_omitted` and `pairs_omitted`.

### 4.3 Rung 2: risk before a change (`do(Azure Change)` with `is_a` and three-valued `unless`)

- The failure meta-ontology has five top classes:
  - `ComputeLivenessFailure`: stopped VM, AKS node down, failed health probe, blocked network
  - `CapacityExhaustionFailure`: full disk, OOM or memory pressure, exhausted connection pool, smaller SKU
  - `CredentialOrCertExpiryFailure`: expired TLS certificate, Key Vault secret or token, or managed identity permission
  - `ObservabilityBlindspot`: removed diagnostic settings, missing alert rule, delayed or lost telemetry
  - `ControlPlaneDriftFailure`: NSG or firewall drift, excessive RBAC change, stuck rollout or restart loop
- Before a change is applied, FDAI performs the graph surgery `do(change_concept)` and evaluates the inhibiting guards of each edge (`unless_inhibitors`) as `Allow`, `Inhibit`, or `Unknown`. An `Unknown` guard doesn't cancel the edge. FDAI reports it separately in `uncertain_edges`, so that the operator doesn't trust the result too much.

### 4.4 Two-layer incident RCA and prevention gaps across Azure

- **Layer 1 (physical cause or change):** FDAI picks the strongest symptom that still continues and accepts as a cause only a candidate on the same resource with `temporal_granger_supported`. Without one it doesn't guess and abstains with `abstain_insufficient_causal_evidence`.
- **Layer 2 (RCA of the blind spot):** When `MTTD = t_detect - t_fail` exceeds its budget, or when a required prevention guard of the `AzureFailureClass` is **confirmed** to be off, FDAI reports `blindspot_detected = true` and names the missing guard. A guard whose setting couldn't be read is `preventive_guard_not_measured`, not missing.
- **Direction of cause and symptom:** Every series expresses stress, so a candidate isn't a cause when the symptom falls while the candidate rises (`effect_falls_when_cause_rises`).
- **Only its own setting proves a guard:** Autoscale proves the capacity guard, a probe or a health check path proves the health probe guard, and diagnostic settings prove the observability guard. Storage autogrow, zone redundancy, purge protection, and backup retention prove no other guard. Resource settings can't show certificate expiry alerts or policy change gates, so these always stay unconfirmed.
- **No alerts and no prediction tickets:** The result is a statistical hint, so it appears only on screen. When the symptom ends, the stored analysis is deleted too.
- **Prevention gaps across resources:** FDAI walks the whole Azure inventory of resources that share the top class (`is_a`) of a detected failure or high-risk change, and lists those where the same required guard is confirmed to be off although nothing has failed yet. A resource whose guard couldn't be read isn't a gap.

---

## 5. Required regression scenarios

The domain kernel must pass a test for each of these invariants.

1. Finds a forward lagged cause (`X_{t-1} -> Y_t`)
2. Rejects reverse causality (rejects `X -> Y` when `Y -> X` is true)
3. Controls a common confounder (`Z -> X, Z -> Y`) with several variables
4. Classifies a mediator (`X -> M -> Y`) and prevents overcontrol
5. Classifies a collider (`X -> C <- Y`) and blocks its bias
6. Doesn't mistake the instrument in `Z -> X -> Y` for a confounder
7. Removes a common unit-root trend (spurious trend) by differencing
8. Resists a single extreme outlier by rank transformation
9. Abstains for a constant or zero-variance series
10. Blocks samples from the future (`valid_at > as_of`)
11. Finds a nonlinear lagged cause (`Y_t = X_{t-1}^2`)
12. Separates `do(Azure Change)` results by three-valued `unless` (`Allow`, `Inhibit`, `Unknown`)
13. Reports a physical cause and a blind spot together in the two-layer RCA
14. Abstains in the two-layer RCA of an incident without enough evidence
15. Finds prevention gaps across Azure resources of the same top class (`is_a`)
16. Rejects contaminated identifiers (URL, file path, log line, control character)
17. Raises a grade with evidence from natural experiments and reversal at recovery (`TemporalGrangerSupported -> QuasiExperimental -> InterventionalVerified`) and removes duplicates of the same source
18. Protects the newest `valid_at` head from events that arrive late (`BitemporalEntityChain`)
19. Keeps the false positive limits for unrelated series (single pairs and groups of 40 pairs) and handles measurement gaps
