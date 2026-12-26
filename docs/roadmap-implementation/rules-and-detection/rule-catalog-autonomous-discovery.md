# Autonomous Rule Discovery implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Current discovery publication permission | implemented | Current change; `core/readiness/discovery_activation.py`; `runtime/discovery_activation.py`; Norns and shared proposal-budget paths; 167 focused passes; budget helper branch-inclusive coverage 92.68%; seven-source strict mypy and Ruff | Future/expired prerequisites, unleased report replay, Settings ABA, replaced startup evidence and elapsed leases cannot authorize new publication. Every post-await send rechecks the bound ceiling; held candidates remain pending. No live cycle, pass-rate measurement or catalog activation is claimed. |
| Candidate grounding and poisoning guard | implemented | `services/core-control-plane/src/fdai/agents/_framework/candidate_guard.py`; `services/core-control-plane/tests/agents/test_candidate_guard.py` | Mimir quarantines ungrounded, malformed, or flooding candidates without granting promotion authority. |
| Norns consensus | implemented | `services/core-control-plane/src/fdai/agents/_framework/norns_consensus.py`; `services/core-control-plane/tests/agents/test_norns_consensus.py` | All three deterministic perspectives must agree before Norns publishes an inert candidate. |
| Candidate review and catalog compilation | implemented | `services/core-control-plane/src/fdai/core/operational_learning/catalog.py`; `review.py`; `services/core-control-plane/tests/agents/test_mimir_catalog_review.py` | Review packages and bounded publication state are implemented; activation still requires the ordinary catalog-as-code path. |
| Override and operational-signal intake | implemented | `services/core-control-plane/src/fdai/core/operational_learning/override_signals.py`; `discovery_contracts.py`; focused override-signal, cycle, and Norns learner tests | Audited override use emits a normalized signal only after configurable distinct-scope, dwell, and shadow-hit thresholds clear. No unsupported `object.override` topic is created. |
| Per-candidate shadow-dwell evidence and threshold gate | implemented | `services/core-control-plane/src/fdai/core/operational_learning/shadow_dwell.py`; `services/core-control-plane/tests/core/operational_learning/test_shadow_dwell.py`; `services/core-control-plane/tests/agents/test_discovery_shadow_{dwell,review}.py` | Norns retains each shadow observation once, Var records a distinct human review, Saga stamps the reviewed audit entry, and Mimir still refuses insufficient, inconsistent, target-mismatched, or escaped evidence. |
| Long-horizon discovery cycle | implemented | `services/core-control-plane/src/fdai/core/operational_learning/discovery_cycle.py`; `services/core-control-plane/tests/core/operational_learning/test_discovery_cycle.py` | The interval-bucket scheduler persists observe, hypothesize, verify, and integrate stages with stable identities, timeout and volume bounds, revision fencing, terminal replay, and bounded retention. Deployment-supplied sources and models remain configuration, not embedded provider values. |
| Mixed-model cross-check | implemented | `services/core-control-plane/src/fdai/core/operational_learning/discovery_contracts.py`; `discovery_cycle.py`; focused cycle tests | Construction requires distinct model identities and families. Every candidate is digest-bound to independent re-approval, and disagreement or digest substitution stays held for human review. |
| Loop throughput metrics | implemented | `DiscoveryCycleMetrics`; focused cycle persistence tests | Each completed cycle stores an audited no-authority projection for candidates per cycle, gate pass rate, override-trigger rate, and retirement rate. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-19 | implemented | Hardened currentness from activation reduction through actual Norns publication. Added bounded UTC/monotonic runtime permission, post-persistence Settings revision/startup-source revalidation and final proposal-entry checks with truthful boolean results and budget release. | Current change; 17 genuine failing currentness/withdrawal probes before repair; corrected real Pattern/cohort pipeline regression; 167 integrated focused tests passed; branch-inclusive proposal-budget coverage 92.68%; seven-source strict mypy and Ruff. Two critique rounds below each cover at least ten concrete controls. | Actual composed cycle source/model bindings, independent evidence, completed-cycle metrics and governed operational receipts remain open. H01 source counts and all Partial parent packages are unchanged. |
| 2026-08-14 | in-progress | Adopted the implementation ledger without reconstructing earlier provenance. | `current change`; current source and focused tests listed in the scope table. | Complete the scheduled loop, shadow evidence, override intake, and mixed-model gate. |
| 2026-08-15 | in-progress | Implemented per-candidate shadow-dwell retention and the fail-closed threshold gate, and split the former combined scheduler/dwell row. | `current change`; `services/core-control-plane/src/fdai/core/operational_learning/shadow_dwell.py`; `uv run pytest -q --no-cov services/core-control-plane/tests/core/operational_learning services/core-control-plane/tests/agents` passed (1214 tests). | Scheduler, mixed-model cross-check, loop metrics, and an audit-entry producer for operator review outcomes. |
| 2026-08-29 | implemented | Added the replayable bounded discovery cycle, independent-family candidate re-approval, override-aware audited throughput metrics, and the Var-Saga-Norns human shadow-review closure without adding catalog or execution authority. | `current change`; discovery cycle, persistence, shadow dwell, Var, and Saga paths; `uv run pytest -q --no-cov services/core-control-plane/tests/core/operational_learning services/core-control-plane/tests/agents/test_discovery_shadow_dwell.py services/core-control-plane/tests/agents/test_discovery_shadow_review.py services/core-control-plane/tests/agents/test_wave2_governance.py services/core-control-plane/tests/agents/test_wave3_pipeline.py services/core-control-plane/tests/agents/test_quorum.py services/core-control-plane/tests/agents/test_framework_layout.py services/core-control-plane/tests/agents/test_pantheon_doc_parity.py` passed 309 tests. | Retain a governed deployed cycle and live review cohort before raising any area to `validated`. |
| 2026-08-29 | implemented | Hardening round 1 closed a nested authority-field injection path in model-produced candidate payloads. The inert-candidate contract now searches every nested mapping and sequence before integration. | `current change`; `discovery_contracts.py`; `test_discovery_cycle.py`; focused tests passed 8 cases with Ruff and strict mypy. | Continue the bounded hardening campaign; governed deployment evidence remains separate. |
| 2026-08-29 | implemented | Hardening round 2 prevented a losing scheduler replica from reporting an in-flight cycle as a completed replay. Concurrent claim losers now receive an explicit in-progress failure. | `current change`; `discovery_cycle.py`; `test_discovery_cycle.py`; focused tests passed 9 cases with Ruff and strict mypy. | Continue the bounded hardening campaign; governed deployment evidence remains separate. |
| 2026-08-29 | implemented | Hardening round 3 made persisted candidate decisions revalidate their SHA-256 identity during replay, so corrupted state cannot enter a review report under an arbitrary lookup key. | `current change`; `discovery_persistence.py`; `test_discovery_cycle.py`; focused tests passed 9 cases with Ruff and strict mypy. | Continue the bounded hardening campaign; governed deployment evidence remains separate. |
| 2026-08-29 | implemented | Hardening round 4 prevented target-cardinality churn from evicting the only retained policy-escape evidence. When every retained target has escaped, new-target intake now fails closed instead of forgetting an escape. | `current change`; `shadow_dwell.py`; `test_shadow_dwell.py`; focused dwell and review tests passed 60 cases with Ruff and strict mypy. | Continue the bounded hardening campaign; governed deployment evidence remains separate. |
| 2026-08-29 | implemented | Added thresholded override-audit intake and completed the cross-document hardening campaign at round 16. The source requires three distinct scopes, 14 observed days, and 100 shadow hits by default, preserves incomplete input, and emits only inert override signals. Final governance and collection reviews found no remaining issue above Low. | `current change`; `override_signals.py`; focused discovery and governance tests. | Governed live evidence remains separate from repository implementation. |
| 2026-08-29 | implemented | Added the replayable bounded cycle, independent-family candidate re-approval, override-aware audited metrics, and distinct human shadow-review closure. | `current change`; discovery cycle, persistence, shadow dwell, Var, and Saga paths; `uv run pytest -q --no-cov services/core-control-plane/tests/core/operational_learning services/core-control-plane/tests/agents/test_discovery_shadow_dwell.py services/core-control-plane/tests/agents/test_discovery_shadow_review.py services/core-control-plane/tests/agents/test_wave2_governance.py services/core-control-plane/tests/agents/test_wave3_pipeline.py services/core-control-plane/tests/agents/test_quorum.py services/core-control-plane/tests/agents/test_framework_layout.py services/core-control-plane/tests/agents/test_pantheon_doc_parity.py` passed 309 tests. | Retain a governed deployed cycle and live review cohort before claiming `validated`. |
| 2026-08-29 | implemented | Hardening round 1 rejected authority-bearing keys at any nesting depth in model-produced candidate payloads. | `current change`; `discovery_contracts.py`; `test_discovery_cycle.py`; 8 focused tests, Ruff, and strict mypy passed. | Continue the hardening campaign; deployed evidence remains separate. |
| 2026-08-29 | implemented | Hardening round 2 rejected in-flight cycle records at the concurrent claim boundary instead of misreporting them as terminal replay. | `current change`; `discovery_cycle.py`; `test_discovery_cycle.py`; 9 focused tests, Ruff, and strict mypy passed. | Continue the hardening campaign; deployed evidence remains separate. |
| 2026-08-29 | implemented | Hardening round 3 revalidated persisted candidate digests at the replay boundary. | `current change`; `discovery_persistence.py`; `test_discovery_cycle.py`; 9 focused tests, Ruff, and strict mypy passed. | Continue the hardening campaign; deployed evidence remains separate. |
| 2026-08-29 | implemented | Hardening round 4 preserved policy-escape evidence across target-capacity pressure and failed closed when no clean eviction candidate remained. | `current change`; `shadow_dwell.py`; `test_shadow_dwell.py`; 60 focused dwell and review tests, Ruff, and strict mypy passed. | Continue the hardening campaign; deployed evidence remains separate. |
| 2026-08-29 | implemented | Added thresholded override-audit intake and closed the cross-document hardening campaign at round 16 with no remaining issue above Low. | `current change`; `override_signals.py`; focused discovery and governance checks. | Governed live evidence remains separate. |
| 2026-09-29 | implemented | Moved the authoritative ledger out of the design owner with `migrate-roadmap-implementation-ledgers.py --merge-existing`, which kept every owner and prior ledger history row, and removed the duplicated remaining-work item that the merge carried from the prior ledger. No implementation or runtime state changed. | `current change`; this ledger, `docs/roadmap/rules-and-detection/rule-catalog-autonomous-discovery.md` and its Korean pair; `check-roadmap-implementation-tracking.py`, translation, and doc-link checks. | None for this bounded scope. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [ ] Retain one complete governed runtime cycle with exact source window/provenance, distinct
  author/reviewer model bindings, terminal cycle identity, candidate digests and authoritative
  pass/rejection denominator before claiming discovery activation or H01 cycle metrics in an installation.

- [x] Complete the bounded implementation scope: persist the four-stage cycle with replayable
  identities, retain one human-reviewed shadow sample without duplication, bind override signals and
  independent-family disagreement to review, and publish audited throughput metrics. Focused
  evidence is in `services/core-control-plane/tests/core/operational_learning/test_discovery_cycle.py`
  and `services/core-control-plane/tests/agents/test_discovery_shadow_review.py`.

#### October 19 publication-currentness critique

Round 1 reproduced 17 failing probes: five future prerequisites, four stale/backdated runtime
reads, report-only replay, persistence delay, budget withdrawal, mid-batch withdrawal,
post-admission withdrawal, Settings disable/ABA and startup-source withdrawal.
An initial Pattern probe used a minimal candidate without a paired Pattern; it was rejected as
insufficient evidence and replaced with the real Huginn/Muninn/Norns/Mimir/Saga fixture path.

| Round | Concrete concern | Disposition |
|---|---|---|
| 1 | Future shadow observation | Outside-window evidence stays disabled under the existing stale reason. |
| 1 | Future collector receipt | Cannot establish current collector eligibility. |
| 1 | Future independent cross-check | Cannot establish current model evidence. |
| 1 | Future verifier result | Cannot establish a completed current check. |
| 1 | Future smoke result | Cannot establish a current completed smoke. |
| 1 | Cached permission after expiry | Original UTC expiry bounds publication; recollection does not renew old proof. |
| 1 | Cached permission beyond the refresh interval | Assessment is leased, not a permanent Boolean. |
| 1 | Backdated process clock | A clock before the assessment cannot use it. |
| 1 | Late persistence completion | Time spent awaiting storage consumes the same bounded lease. |
| 1 | Restored report without lease | A report alone grants no current publication permission. |
| 1 | Settings disable or disable-and-reenable | Durable revision readback detects both and leaves the gate closed. |
| 1 | Startup evidence replacement | Current source identity must remain the assessed report. |
| 1 | Withdrawal during proposal budget reservation | The last publish boundary rechecks permission and releases unused budget. |
| 1 | Withdrawal between queued candidates | Later candidates remain pending rather than inheriting batch-entry permission. |
| 1 | Withdrawal during source admission | No later send can use the earlier positive callback. |
| 2 | Earliest cross-check expiry | One earlier prerequisite closes the lease at its exact boundary. |
| 2 | Earliest verifier expiry | Same exact-boundary check. |
| 2 | Earliest smoke expiry | Both audit and Kafka round-trip cases are covered. |
| 2 | Wall-clock rollback inside the UTC lease | Independent monotonic elapsed time prevents extension. |
| 2 | Invalid refresh interval | Non-finite and non-positive intervals are rejected. |
| 2 | Failed Settings readback | Explicit unavailable error leaves no permission. |
| 2 | Cancelled readback | Cancellation propagates without opening the gate. |
| 2 | Expected Settings conflict/outage | Scheduled bounded refresh may recover; programmer errors still propagate. |
| 2 | Rate-budget loss on a held send | A real capacity-one limiter permits retry without advancing its clock. |
| 2 | Transport loss after reservation | Returns false, retains the candidate and releases the reservation. |
| 2 | Reservation-release failure | Propagates an explicit error rather than reporting publication. |
| 2 | Pattern accepted before candidate permission closes | Candidate stays pending; retry does not duplicate the accepted Pattern. |
| 2 | Production binding supposedly absent | Rejected after tracing the unconditional existing startup binding; no speculative fallback added. |
| 2 | Framework growth beyond 800 lines | Shared reservation completion lives in the existing budget helper; the structural gate remains enforced. |

No confirmed defect above Low remained in this changed currentness scope after these checks.
Missing source contracts, owner decisions and operational evidence remain open implementation or
qualification work; they are not relabeled Low defects or counted as operational improvement.
