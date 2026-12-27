# Operator Console - View Snapshot Contract implementation ledger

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
| ViewSnapshot contract and deterministic screen answering | implemented | `console/src/deck/context.tsx`; `console/src/deck/answerer.ts`; `console/src/deck/answerer.test.ts`; `console/src/routes/view-contract.test.ts` | Focused Console tests cover bounded facts and records, route contracts, unsupported fields, and deterministic fallback. |
| Answer planning and qualification | implemented | `services/core-control-plane/src/fdai/core/conversation/answer_plan.py`; `answer_planning.py`; `answer_planning_qualification.py`; `scripts/evaluation/answer-planning-qualification.py`; focused conversation and CLI tests | Bounded plans, shadow records, strict measured-batch ingestion, and readiness-only receipts exist without activation authority. The CLI cannot generate measurements or activate planning. |
| Shadow contributor collection | in-progress | Answer-planning source and terminal metadata paths; [`test_answer_planning_conflicts.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/conversation/test_answer_planning_conflicts.py) | Phase C shadow records exist, and retained Phase E conflict cases prove that contradictory contributors preserve both evidence sets, never pick a winner, cannot change the primary agent, and carry no authority field. Phase D selective activation remains unpromoted. |
| Live observation presentation | implemented | Console Live models, routes, and focused tests; [Live observation contract](../../roadmap/interfaces/operator-console-view-snapshot.md#1343-live-observation-contract) | Queue and Flow presentation, source and mode handling, replay dedupe, freeze, retention, and drill-down behavior are implemented in the browser. |
| Governed cross-screen runtime receipt | in-progress | Console live E2E harness and route tests | Focused tests prove contracts, but this owner document retains no current authenticated receipt binding snapshot hydration, observed work, terminal verification, and navigation. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-08-14 | in-progress | Adopted the implementation ledger; earlier provenance was not reconstructed. | `current change`; ViewSnapshot, planning, Live, and focused test evidence listed in the scope table. | Retain governed cross-screen and shadow-qualification evidence before promotion. |
| 2026-08-14 | implemented | Added a deterministic CLI that validates one externally measured, sealed bilingual planning batch and emits a byte-stable, no-authority qualification receipt. | `current change`; `answer-planning-qualification.py`; focused CLI tests passed 5 cases. | Supply the real 100-case EN/KO batch and retain its separate review before selective activation. |
| 2026-08-16 | in-progress | Added retained Phase E conflict cases and the explicit authority-free shadow record key contract. | `pytest services/core-control-plane/tests/core/conversation/` passed 111 focused tests, including six new conflict cases covering preserved evidence sets, no confidence winner, unchanged primary agent, authority-free record keys, cross-domain conflict, and plan-bounded sections. | Complete Phase D selective activation review and retain the governed cross-screen receipt. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-08-28 | implemented | Closed two Console-side gaps against the section 13.4 `ViewSnapshot` boundary. `backend-context.ts` spread the whole `ViewSnapshot`, including `contextIdentity`'s principal, scope digest, and release digest fields, into the narrator `view_context`; it now forwards only the opaque `selectionToken` and other non-identity view fields through a `narratorViewFields` helper. Separately, `ontology-instances.tsx`'s exact-screen selection identity built `resourceIds` from every fetched resource, including hidden `authorization.role-assignment` resources the same screen already excludes from rendering; the identity builder moved to `ontology-instances.model.ts` as `ontologyInstanceContextIdentity` and now filters through the existing `isOntologyInstancePresentationResource` guard before mapping ids. | `current change`; `console/src/deck/backend-context.test.ts` (`22 passed`) and `console/src/routes/ontology-instances.model.test.ts` (`30 passed`); `npm run typecheck` clean. | Retain governed cross-screen and shadow-qualification evidence before promotion; no authority or contract-shape change. |
| 2026-08-28 | implemented | Corrected the selection-token boundary in the authoritative issuer. The Operator projection now uses the shared unselectable-resource type set before computing the selection digest and issuing the opaque token, so resolving the token cannot restore a hidden `authorization.role-assignment` id that the browser filtered locally. | `current change`; focused Operator inventory-instance projection checks (`8 passed`); Ruff and strict mypy. | Retain governed cross-screen evidence before promotion; no live service was queried. |
| 2026-12-27 | in-progress | Rewrote the owner document from the Rust code. The Console sends only the selected record with a question and checks the answer against PostgreSQL evidence; the screen snapshot, answer plan, planning round, and the queue and tiles of the Live page aren't built. | `current change`; source reading of the files named in the owner document; no test was run | The items in the owner document. |

### Remaining work

- [ ] Retain one authenticated cross-screen receipt that binds the visible snapshot digest, server evidence, branch lifecycle, terminal verification, stale transition, and route navigation.
- [ ] Supply and run a real sealed 100-case bilingual answer-planning batch through
  `scripts/evaluation/answer-planning-qualification.py --require-ready`, retain its immutable
  receipt with zero unsupported-claim and authority escapes, and complete a separate selective
  activation review.
- [x] Add and retain Phase E conflict cases proving that contradictory contributors preserve both evidence sets and cannot change the primary verified answer or grant authority.
- [ ] Retain Live reconnect, replay, freeze, stuck-budget, source-mixing, terminal replacement, and keyboard-contained drill-down evidence from the standard full stack.
