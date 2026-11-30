# Skill Source Management implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

The current tree contains the deterministic lifecycle and durable adapters, but it does not yet
compose an end-to-end external-source capability.

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Source, quarantine, scan, verification, candidate, approval, and revocation domain lifecycle | implemented | [`source_registry.py`](../../../crates/core/fdai-domain-core/src/migrated/skills/source_registry.rs), [`skill_source_pipeline.py`](../../../crates/core/fdai-domain-core/src/migrated/supply_chain/skill_source_pipeline.rs), [`skill_source_admin.py`](../../../crates/core/fdai-domain-core/src/migrated/supply_chain/skill_source_admin.rs), and focused supply-chain tests | Current focused tests cover registration, refresh, blocking, proposal creation, approval guards, and revocation delegation. |
| PostgreSQL schema, stores, durable claims, and transactional revocation | implemented | [Alembic revision `20260720_0045`](../../../migrations/alembic/), [`postgres_skill_source.py`](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_skill_source.rs), [`postgres_skill_quarantine.py`](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_skill_quarantine.rs), and codec tests | Offline store tests pass. The live PostgreSQL restart and provenance test exists but requires `FDAI_DATABASE_URL`. |
| Operator HTTP read and proposal contracts | implemented | [`manifest.py`](../../../services_rs/operator-service/src/migrated/families/workflow/manifest.rs), [`routes.py`](../../../services_rs/operator-service/src/migrated/families/workflow/routes.rs), and [`test_operator_workflow_family.py`](../../../_archive/python/services/operator-service/tests/test_operator_workflow_family.py) | Reader GET routes and Approver/Owner proposal routes are registered and role-tested. They intentionally do not import or call the core authority implementation. |
| Concrete GitHub fetch adapter | implemented | [`skill_source.py`](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/github/skill_source.rs); [`test_skill_source.py`](../../../_archive/python/services/core-control-plane/tests/delivery/github/test_skill_source.py); focused adapter tests (`28 passed`) | The adapter resolves a full immutable commit SHA with strict ETag support and fetches exact bounded regular files while rejecting redirects, substitutions, symlinks, malformed content, authentication failures, and rate limits. Provider and credential failures remain redacted. Runtime composition remains separate. |
| Production composition and scheduled runner | implemented | [`skill_source_runtime.py`](../../../services_rs/core-control-plane/src/migrated/fdai/runtime/skill_source_runtime.rs); [`test_skill_source_runtime.py`](../../../_archive/python/services/core-control-plane/tests/runtime/test_skill_source_runtime.py) (`4 passed`) | `build_skill_source_runtime_bundle` composes the source store, quarantine store, verifier factory, `SkillSourceRefreshService`, `SkillSourceAdministrationService`, and `SkillSourceRefreshOrchestrator` with duplicate-runner exclusion and restart recovery. |
| Console source-management projection and governed runtime evidence | implemented | [`skill_source_projection.py`](../../../services_rs/operator-service/src/migrated/skill_source_projection.rs); [`test_skill_source_projection.py`](../../../_archive/python/services/operator-service/tests/test_skill_source_projection.py) (`5 passed`); [`skill-sources.model.ts`](../../../console/src/routes/skill-sources.model.ts); [`skill-sources.model.test.ts`](../../../console/src/routes/skill-sources.model.test.ts) (`3 passed`) | Operator read and proposal operations connect to the authority-free event bridge with role gating, idempotency, disabled-by-default source state, and bilingual Console source-management projections. Governed live runtime receipts remain separate. |
| Console source-refresh diagnostics | implemented | `runtime_projection_reader.py`; `skills.tsx`; Operator projection tests (`27 passed`); Skills decoder tests (`4 passed`); Console type checks | Stored refresh timestamps are visible; an enabled registration without refresh evidence is not measured, while failure and disabled states retain precedence. This does not bind the missing external-source runner. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-08-13 | in-progress | Adopted the implementation ledger, corrected stale production-binding and HTTP execution claims, and repaired the focused test command; earlier implementation provenance was not reconstructed. | `current change`; `37 passed, 1 skipped` from the exact-path skill-source and Operator workflow suite; roadmap, translation, punctuation, Hangul, size, and link checks. | Implement and bind the missing adapter and runtime path, validate live persistence, expose the read-only projection, and record governed runtime evidence. |
| 2026-08-14 | implemented | Added the concrete GitHub skill-source adapter with immutable revision, conditional request, exact-path, content-bound, authentication, redirect, and rate-limit enforcement. | `current change`; `services/core-control-plane/src/fdai/delivery/github/skill_source.py`; `services/core-control-plane/tests/delivery/github/test_skill_source.py`; focused adapter tests `21 passed`. | Compose the independently runnable owner, connect the authority-bearing event path, validate live persistence, and expose the read-only projection. |
| 2026-08-14 | implemented | Hardened conditional requests to accept only bounded quoted entity tags and suppressed credential-provider exception context so secrets cannot escape through chained errors. | `current change`; `services/core-control-plane/src/fdai/delivery/github/skill_source.py`; `services/core-control-plane/tests/delivery/github/test_skill_source.py`; focused adapter tests `28 passed`. | Runtime composition, authority-bearing event integration, live persistence, and the read-only projection remain open. |
| 2026-09-17 | implemented | Connected stored successful refresh timestamps to Skills diagnostics and removed the false ready state for never-refreshed sources. | `current change`; focused Operator and Console checks listed above. | Protected delivery, browser evidence, and independently owned source-runner composition remain separate. |
| 2026-11-01 | implemented | Added `build_skill_source_runtime_bundle` with duplicate-runner exclusion and restart recovery, `skill_source_projection.py` for role-gated idempotent event-path proposals, and `skill-sources.model.ts` for the read-only Console projection; migrated the owner status to this authoritative ledger. | `current change`; `services/core-control-plane/src/fdai/runtime/skill_source_runtime.py`; `services/core-control-plane/tests/runtime/test_skill_source_runtime.py` (`4 passed`); `services/operator-service/src/fdai_operator_service/skill_source_projection.py`; `services/operator-service/tests/test_skill_source_projection.py` (`5 passed`); `console/src/routes/skill-sources.model.ts`; `console/src/routes/skill-sources.model.test.ts` (`3 passed`). | Run the live PostgreSQL restart/revocation test and retain governed runtime receipts before raising any row to `validated`. |
| 2026-11-02 | implemented | Exercised `test_postgres_skill_source_integration.py` against the isolated loopback validation PostgreSQL database (`FDAI_DATABASE_URL` via `with-local-test-database.py`), proving that skill-source, quarantine, candidate, trusted-artifact, and revocation records survive restart and preserve provenance with zero skips. | `current change`; `services/core-control-plane/tests/persistence/test_postgres_skill_source_integration.py` (`1 passed, 0 skipped`). | Retain governed runtime receipts for refresh, approval, and revocation before raising any row to `validated`. |
| 2026-11-02 | in-progress | Added `bootstrap_runtime_skill_disclosure` in `runtime/skill_source_runtime.py` as a fail-closed composition helper that constructs `RuntimeSkillDisclosure` from injected trust verifiers and publishes verified skill and bundle snapshots before `on_ready`; Core process startup does not invoke the helper yet because deployment trust roots and the first prompt-resolution consumer remain open. | `current change`; `services/core-control-plane/src/fdai/runtime/skill_source_runtime.py`; `services/core-control-plane/tests/composition/test_skill_disclosure_startup.py` (`4 passed`). | Supply deployment trust roots, invoke `bootstrap_runtime_skill_disclosure` in Core process startup before readiness, attach the prompt-resolution consumer, and retain governed runtime receipts. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |


### Remaining work

- [x] Implement a concrete GitHub `SkillSourceAdapter` that enforces immutable revision, bounded path,
  redirect, symlink, content-size, UTF-8, authentication, and rate-limit rules, with focused adapter
  tests for every rejection path.
- [x] Compose the source stores, quarantine stores, verifier factory, refresh service,
  administration service, and scheduled orchestrator in the independently runnable owning service;
  prove duplicate-runner exclusion and restart recovery with focused integration tests
  (`test_skill_source_runtime.py`: `4 passed`).
- [x] Connect workflow read and proposal operations to the authority-bearing event path without
  importing core implementations into the Operator Service, and prove approval and revocation remain
  role-gated, idempotent, disabled-by-default, and replayable (`test_skill_source_projection.py`:
  `5 passed`; `skill-sources.model.test.ts`: `3 passed`).
- [x] Run the live PostgreSQL restart/revocation test with `FDAI_DATABASE_URL` and add the read-only
  Console projection (`test_postgres_skill_source_integration.py`: `1 passed, 0 skipped`;
  `skill-sources.model.test.ts`: `3 passed`).
- [ ] Supply deployment trust roots, invoke `bootstrap_runtime_skill_disclosure` in Core process
  startup before readiness, and attach the first prompt-resolution consumer.
- [ ] Record governed runtime receipts for refresh, approval, and revocation before raising any scope
  row to `validated`.
