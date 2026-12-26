# Startup and Lifecycle implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Migrated implementation notes

> **Implementation status**: The current reference Terraform deploys one `core` container with
> `min_replicas = 1` and no KEDA scaling rule. Protected deployment runs the model resolver and a
> proposal-only weekly lifecycle reconciler. The collector job has a configurable deployment
> schedule, and discovery activation is a fail-closed runtime decision. The Human approval callback
> bootstrap is implemented with deterministic local evidence; governed deployment evidence remains
> separate.

> **Implementation status**: The headless runtime now assembles one deterministic
> `StartupReadinessReport` before it starts the Pantheon or event consumers. The standard probe
> inventory covers loaded config/catalog/policy, secret injection, workload identity, state,
> audit, kill-switch, Kafka round trip, embeddings, and every bound T2 cross-check candidate.
> Forks register enabled optional destinations through the same injected probe seam.

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Startup readiness orchestration | implemented | [`runtime/readiness.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/readiness.rs), [`core/readiness/coordinator.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/readiness/coordinator.rs), and focused readiness tests | The runtime evaluates ordered phases, persists sanitized reports, and gates processing on the resulting decision. |
| T2 cross-check startup proof reuse | validated | [`delivery/startup_model_probe.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/startup_model_probe.rs), [`t2_startup_proof_evidence.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/azure/t2_startup_proof_evidence.py), focused startup-proof tests, and protected run `34716676916` | The exact deployed process sampled its one candidate twice and reused that proof 17 times with zero additional T2 invocations. The schema-valid, self-digested receipt retains token and cost totals without prompts, deployment names, endpoints, tenant values, or customer data. The overall readiness decision remained `degraded` and the receipt grants no execution authority. |
| Collector scheduling and governed discovery activation (no root-stack runner) | in-progress | [`rule_watcher_job.tf`](../../../infra/modules/compute/container-apps/rule_watcher_job.tf), [`rule_collector_job_cli.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/rule_collector_job_cli.rs), [`core/readiness/discovery_activation.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/readiness/discovery_activation.rs), [`runtime/discovery_activation.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/discovery_activation.rs), and focused collector, activation, Norns, runtime, and infrastructure tests | The configurable Job uses the non-effect inventory identity and records only validated provenance receipts. Runtime composition closes Norns publication until policy and every current prerequisite pass. |
| Human approval bootstrap | implemented | `fdai_operator_service/families/iam/hil_callback*.py`, `families/iam/hil_teams_callback.py`, `families/iam/hil_decision_outbox.py`; `scripts/operations/run-hil-bootstrap-canary.py`; focused Operator callback, Teams receiver, outbox replay, PostgreSQL, Kafka, workflow, governance, and canary tests | Teams and Slack use independent complete destinations. A Teams `Action.Execute` click returns through an Operator Bot activity receiver that authenticates the Bot service token and a delegated OBO actor token; the signed HMAC route serves internal relays only. Signed time anchors decisions, exact retries preserve first audit timestamps, workflow slots carry bounded context, and a lease-fenced worker redrives a failed publication so delivery is marked only after broker acceptance. |
| Bootstrap and lifecycle automation | in-progress | [`llm_resolver_cli.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/llm_resolver_cli.rs), `.github/workflows/deploy-dev.yml`, `.github/workflows/model-lifecycle-reconcile.yml`, and focused lifecycle tests | Protected model resolution, proposal-only reconciliation, collector scheduling, governed discovery activation, and the local Human approval bootstrap are implemented. Governed runtime receipts remain separate. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-12 | validated | Retained governed deployed-runtime evidence for process-local T2 startup-proof reuse. One candidate used two initial samples, reached 17 reuses with fresh first and latest expiry observations, and emitted zero additional invocations after sampling. The overall readiness decision remained `degraded`, and the receipt grants no execution authority. | Source `e6b1628d39b66d2f375a817116e079a64919529a`; required CI `34715732135`; supply chain `34716025192`; protected plan/apply `34716244950`/`34716402920`; evidence workflow `34716676916`; artifact `t2-startup-proof-evidence-e6b1628d39b66d2f375a817116e079a64919529a`; evidence digest `sha256:2b0810f6d8327f342b2d83ea22aefdb8c75fc912f77ff856807ced5a1f3697aa`. | Record the final focused and documentation validation in issue #90, then close only that issue's completed scope. Other lifecycle runtime receipts remain independently open below. |
| 2026-09-12 | implemented | Required distinct first and latest reuse expiry observations, bounded each PostgreSQL evidence query, and reverified the same healthy Core revision, source, image, and replica after capture before retaining the receipt. | `current change`; focused startup probe, evidence builder, protected workflow, CI contract, Ruff, and strict mypy checks. | Publish the hardened revision, run the protected live evidence workflow, and retain its schema-valid receipt before closing issue #90. |
| 2026-09-12 | implemented | Added process-bound identity and timing to successful T2 startup proofs, plus a protected read-only workflow that joins current readiness with durable invocation and cost meters. | `current change`; `t2-startup-proof-evidence.yml`, its closed JSON Schema, and focused startup probe, evidence builder, workflow, Ruff, and strict mypy checks. | Run the workflow against a fresh pinned Core revision, retain its sanitized receipt, and record final repository validation before closing issue #90. |
| 2026-08-13 | implemented | Reused each successful T2 cross-check startup proof for later process-local readiness refreshes instead of resampling every five minutes. Failed and concurrent attempts remain retry-safe. | Current change in `startup_model_probe.py` and `test_startup_probe.py`; focused startup probe tests: `18 passed`. | Capture governed deployed-runtime metering evidence and complete the broader lifecycle workflows below. |
| 2026-08-19 | implemented | Ran deterministic live model resolution before protected Terraform planning, sealed its exact manifests and digests through apply, and added a weekly provider-failure-abstaining draft-PR reconciler. | `current change`; focused lifecycle, protected-plan verifier, Operator narrator, Terraform, and CI security contracts. | Retain a governed reconciler run and complete the independent collector and Human approval workflows. |
| 2026-08-19 | implemented | Scheduled the verified collector through a configurable Container Apps Job and bound a default-off discovery activation reducer to Norns' inert candidate publication boundary. Missing, stale, failed, duplicate, or unavailable evidence closes the gate with sanitized reason codes; policy disablement never changes the catalog. | `current change`; focused readiness activation, collector Job/CLI, runtime settings, collection/watcher, Norns, bootstrap, and infrastructure checks. | Retain governed collector and activation-transition receipts; complete the independent Human approval workflow. |
| 2026-08-31 | implemented | Completed the local Human approval callback with stable decision time, idempotent audit phases, proposal-first recovery, bounded workflow context, durable Kafka publication, and independent Teams/Slack destinations without a provider call. | `current change`; focused callback, PostgreSQL, Kafka, composition, workflow, and deployment checks (`456 passed`, one optional PDF skip); governance authority checks (`31 passed`); the local canary reported Slack approval, Teams rejection, timeout fail-closed, tampered-card refusal, eight audit records before teardown, two broker publications, zero retained records, and zero live calls. | Retain governed deployed Teams, broker-acceptance, and trusted governance-App receipts before runtime validation. |
| 2026-08-31 | implemented | Made the human approval loop complete without operator intervention. `hil_teams_callback.py` accepts a Teams `invoke` activity, verifies the Bot Framework service token with the existing channel-edge verifier, binds the configured tenant, team, and channel, and requires a delegated OBO actor token before the shared decision service runs. `HilDecisionOutboxBridge` runs a lease-fenced replay worker inside the Operator application lifecycle and readiness probe, so a broker failure or a crash after the durable write is redriven and delivery is marked only after broker acceptance. | `current change`; focused Operator IAM, Teams receiver, outbox replay, PostgreSQL, composition, and canary checks. | Retain governed deployed Teams and broker-acceptance receipts; the local canary reports `local_dry_run_no_network` and is not a live proof. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [x] Complete the deterministic local Human approval bootstrap with focused callback, authority,
   timeout, duplicate, audit, governance, and canary checks.
- [x] Compose the Teams Bot activity receiver and the lease-fenced decision outbox replay
   worker so a card click and a failed broker publication both complete autonomously.
- [ ] Retain governed deployed Teams and trusted governance-App receipts on a pinned revision.
- [x] Run the protected `t2-startup-proof-evidence.yml` workflow against a fresh pinned Core
   revision. Run `34716676916` retained a schema-valid, self-digested receipt for source
   `e6b1628d39b66d2f375a817116e079a64919529a`: one candidate used two initial samples, reached
   17 process-local reuses, and recorded zero additional T2 calls after sampling.
