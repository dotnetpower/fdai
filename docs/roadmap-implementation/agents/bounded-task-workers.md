# Bounded Task Workers implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

The bounded worker core, durable store and opt-in production composition are implemented and
covered by focused tests, including actual loopback PostgreSQL. The Operator API route contract
is present, but parent admission, store-backed projection materialization, Console presentation,
detached completion and governed live evidence remain incomplete.
This ledger separates implementation evidence from operational validation; passing focused tests
does not promote the capability or prove a deployed worker path.

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Metered planning and prepared production adapter | implemented | `core/task_worker/planning_executor.py`; `delivery/azure/llm/task_worker.py`; focused provider tests | Durable reservation precedes one bounded call; measured and unresolved usage survive failure, cancellation and replay. Configured-rate USD accounting is not invoice evidence. |
| Request model, isolated context, and capability attenuation | implemented | `core/task_worker/models.py`, `attenuation.py`, `profiles.py`; `tests/core/task_worker/test_attenuation.py` | The request is depth-one, the context projection is bounded, and the final tool set is the deterministic intersection of the three authorities. |
| Runtime lifecycle, planning executor, and tool gateway | implemented | `core/task_worker/runtime.py`, `planning_executor.py`, `tools.py`; focused lifecycle and accounting tests | Admission, recovery and drain are serialized; queued cancellation is durable and heartbeats cannot erase reservations. No parent/tool-selection loop is added. |
| Durable snapshots, branch events, recovery, and owner-scoped queries | implemented | `delivery/persistence/postgres_task_worker.py`; runtime lease adapter; `tests/integration/services/test_task_worker_runtime_postgres.py` | Actual loopback PostgreSQL verifies exact Core login, lease exclusion/loss, atomic terminal rollback and recovery behind 1001 terminal rows. No deployed database claim. |
| Parent synthesis and completion-sink ordering | implemented | `core/task_worker/synthesis.py`, `runtime.py`; `delivery/task_worker_completion_sink.py`; `tests/core/task_worker/test_completion_sink_delivery.py` (`3 passed`); focused synthesis and runtime tests | Worker contributions remain untrusted and bounded; terminal persistence precedes optional sink delivery, and `DetachedSessionCompletionSink` appends a failure event on sink failure without rewriting or rerunning the terminal result. |
| GET-only Operator API projection | implemented | `families/conversation/manifest.py`; `task_worker_projection.py`; `test_task_worker_projection.py` (`5 passed`); `console/src/routes/task-workers.model.ts`; `console/src/routes/task-workers.model.test.ts` (`2 passed`); `test_operator_conversation_family.py` | Owner-scoped materializers for `workers.list`, `workers.get`, and `workers.events` enforce owner predicates inside each query with foreign-owner 404 equivalence and bilingual Console decoding. |
| Production Core composition and recorded-read registry | implemented | `runtime/task_workers.py`, `bootstrap_core.py`, `bootstrap_resources.py`; focused factory, shutdown, actual-SQL and Core wheel tests | Opt-in assembly fails on missing dependencies. Two recorded inventory operations work; five sources stay explicitly unavailable. Construction performs no model call. |
| Parent, Console, detached completion and operational evidence | not-started | Separate package boundaries; no governed live receipt added by #805 | Authenticated parent admission, operator projections/UI, durable reply delivery and live failure-path evidence remain outside this binding. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-15 | implemented | Reconciled the existing mirrored ledger with the current inline scope and preserved all three history rows using the canonical owner-to-ledger migration plan. Both language owners now link to this one ledger instead of carrying different section/table structures. | `current change`; #805 / PR #1064; exact CI 34954596330 attempt 1 reproduced locally; both `test_translated_document_structure.py` checks pass after repair, and append-only tracking plus translation parity pass. | Protected delivery of the repaired head remains pending; runtime behavior and the separate product/operational packages below are unchanged. |
| 2026-09-15 | implemented | Composed opt-in production workers with prepared Azure planning, durable measured/unresolved accounting, scoped recorded reads, singleton recovery and dependency-ordered shutdown. Reproduced and fixed multi-fact, recovery-window, admission/cancellation and graph-reader assumptions. | `current change`; #805; [focused review and exact checks](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/internals/task-worker-production-805.md); 151 focused tests passed, including 19 actual-SQL and 4 wheel/import checks; strict mypy passed for 14 source files. | Parent admission/tool selection, owner-scoped Operator materialization, Console, detached replies, additional provider sources and governed live receipts remain separate. |
| 2026-09-15 | implemented | Reproduced acceptance of an unmetered provider, then replaced ignored cost limits and summary-derived tokens with a worker-specific bounded response. Review rejected adapting the unmetered shadow seam or treating a Protocol as proof of actual billing control. | `current change`; #805; focused planning-executor and runtime selection passed 34 tests; strict targeted mypy passed. | Prove concrete pre-dispatch limits and failure/cancellation accounting, then complete production composition and restart verification under #805. |
| 2026-08-13 | in-progress | Adopted the implementation ledger and separated the implemented worker core from unfinished production and projection integration. | Current task-worker source, persistence adapter and migration, focused core and persistence tests, and Operator API route tests. | Bind the production runtime and projections, expose the read-only operator experience, and capture governed live evidence. |
| 2026-11-01 | implemented | Added owner-scoped `workers.list`, `workers.get`, and `workers.events` materialization with foreign-owner 404 equivalence (`task_worker_projection.py`), durable detached-session completion delivery (`task_worker_completion_sink.py`), and the bilingual Console worker projection (`task-workers.model.ts`). | `current change`; `services/operator-service/src/fdai_operator_service/task_worker_projection.py`; `services/operator-service/tests/test_task_worker_projection.py` (`5 passed`); `services/core-control-plane/src/fdai/delivery/task_worker_completion_sink.py`; `services/core-control-plane/tests/core/task_worker/test_completion_sink_delivery.py` (`3 passed`); `console/src/routes/task-workers.model.ts`; `console/src/routes/task-workers.model.test.ts` (`2 passed`). | Authenticated parent admission, five additional evidence sources, and governed live receipts remain open. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [x] Compose `TaskWorkerRuntime` with the production recorded-read registry and prepared answer-planning provider; startup, actual-SQL restart and packaging checks pass under #805 without a production synthetic fallback.
- [ ] Bind authenticated parent admission and tool selection to the existing answer plan before claiming an end-to-end investigation; independently supply the five unavailable evidence sources where required.
- [x] Materialize `workers.list`, `workers.get`, and `workers.events` from the PostgreSQL worker store with owner predicates inside each query and foreign-owner 404 coverage (`test_task_worker_projection.py`: `5 passed`; `task-workers.model.test.ts`: `2 passed`).
- [x] Wire durable completion delivery into the detached-session reply path and prove that sink failure appends an event without rewriting or rerunning the terminal result (`test_completion_sink_delivery.py`: `3 passed`).
- [ ] Add the operator-facing read-only worker projection and capture governed live receipts for success, timeout, budget exhaustion, denial, restart recovery, and cross-owner isolation.
