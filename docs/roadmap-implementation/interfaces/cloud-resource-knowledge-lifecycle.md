# Cloud Resource Knowledge Lifecycle implementation ledger

This ledger tracks local implementation of the reviewed public-resource documentation lifecycle. The
[design owner](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md) defines source dates,
periodic refresh, offline security review, admitted generations, and dated answers. The
[operator runbook](../../runbooks/cloud-resource-knowledge.md) separates software operation from
production prerequisites.

> **Snapshot:** [Issue #975](https://github.com/dotnetpower/fdai/issues/975) is complete for its
> software scope. [PR #976](https://github.com/dotnetpower/fdai/pull/976) merged reviewed head
> `109190429696d83790e3acafbf38fc38ff9600d4` as `c8b34034e4953c2ace27a7ace1c4baf6de417484` after
> [exact-head CI](https://github.com/dotnetpower/fdai/actions/runs/34846556314) succeeded.
> [Issue #995](https://github.com/dotnetpower/fdai/issues/995) tracks the blocked operational
> qualification. Source integration is complete; production and deployment are not.
> An `implemented` row describes only its bounded software slice and supplied focused evidence.
> No row claims production trust, live source enrollment, automatic prior-version restoration, or
> a successful operating-system-enforced air-gap rollout. Local containment and readback are not
> full Vidar restoration authority or production effect receipts.

> **Normalized-only follow-up:** The current change adds v2 package emission without original
> bodies, while preserving v1 reading and rollback lineage. This is a bounded source change, not
> operational qualification. The real collection pilot and remaining extraction-quality findings
> are recorded in [Issue #995](https://github.com/dotnetpower/fdai/issues/995#issuecomment-5667579564).

## Local evidence boundary

The separately scoped [structured RAG extension](cloud-resource-knowledge-structured-rag.md)
records the delivered v3 software, bilingual query contracts, sixteen critique rounds and Issue
#1061's retained-source preparation. It retains explicit source-quality holds and does not close
this ledger's operating prerequisites.

The original implementation session supplied the following final results. Later follow-up evidence
is recorded in its own history row; it is not added to this original owning batch.

| Run | Supplied result | Evidence boundary |
|-----|-----------------|-------------------|
| Final owning pytest batch | 560 passed, 1 skipped in 5.50s across 29 selected files | Includes the composed local flow and all six task-owned loopback PostgreSQL cases. The sole skip is the pre-existing search database fixture described below. |
| Final Python static checks | Ruff lint and format pass for all 63 task-owned Python files; strict mypy passes for all 45 task-owned source Python files | Task-owned scope only, not repository-wide validation. |
| Frontend after view extraction | 38 Vitest tests passed; both TypeScript configurations passed | [Cloud knowledge model](../../../console/src/routes/cloud-knowledge.model.test.ts), [knowledge sources](../../../console/src/routes/knowledge-sources.test.ts), and [document client](../../../console/src/ingestion-api.documents.test.ts); [application configuration](../../../console/tsconfig.json) and [test configuration](../../../console/tsconfig.tests.json). |
| Browser after view extraction and rollback control | 2 Playwright cases passed in 4.6s | [Browser cases](../../../console/tests/e2e/cloud-knowledge.spec.ts) use mocked API responses: exact inspected/imported bytes, review-only requests, one confirmed rollback submission that does not mark its candidate active, no overflow at 1440/993/390 widths, and unavailable-policy controls. No server or deployment authority is proved by these mocks. |
| Existing focused service migration inventory | 63 passed, 4 deselected; reused | [Migration inventory](../../../_archive/python/tests/integration/services/test_service_migration_inventory.py), part of the prior 99-test run. Ownership inputs are unchanged; this is not another current acceptance batch. |

The 29-file selection covers source/package/document-lifecycle contracts; API collection, scheduler,
intake, offline, search, preview, download, service behavior and composition; worker extraction,
activation, composed offline flow, parser parity, artifact/index lifecycle, adapter readiness and
protection reconciliation; Core cloud reference, governed reader/queries/knowledge evidence/RCA,
semantic cloud reference, governed-document planning/runtime and agent chain; and PostgreSQL integration.

The original batch's sole skip was [the pre-existing search fixture](../../../_archive/python/services/document-ingestion-api/tests/test_document_search.py):
neither `FDAI_VALIDATION_DATABASE_URL` nor `FDAI_DATABASE_URL` was selected. The separate task-owned
[loopback PostgreSQL file](../../../_archive/python/tests/integration/services/test_cloud_knowledge_postgres.py)
did run: six cases within the 560 passes cover leases, release high-water/replay, and activation
parametrized over clean rows, body tamper, provenance tamper, and changes after readback. They also
exercise unavailable pending/failed generations, lexical retrieval, and exact applicability filtering.

The prior 95-test semantic pass is subset evidence, not additional passes. The owning session reports
only a non-semantic long-f-string wrap after the final Python batch; result reuse applies. The
frontend and browser results above are current after view extraction and rollback-control work.

The [composed offline flow](../../../_archive/python/services/document-processing-worker/tests/test_cloud_knowledge_offline_flow.py)
uses real signed intake, pantheon events, Var self-approval rejection and independent-review logic,
worker/extraction, and the authorized Core reader and dated renderer. Its in-process memory stores,
stage claims, reviewer membership, scanner transport, search/access fixtures, and readback digest are
synthetic. Socket/DNS denial is a test guard, not OS air-gap enforcement. The separate PostgreSQL
cases prove database mechanics; combining their counts with the composed flow does not produce one
real deployed drill, service-role/broker receipt, live-source result, or production trust ceremony.
The CI repair supplies full lifecycle records in that search fixture and executes it against a
separate loopback database; orphaned, inactive, unavailable, or non-ready chunks remain excluded.
EN/KO rendering has [separate Core regression evidence](../../../_archive/python/services/core-control-plane/tests/core/knowledge/test_cloud_reference.py)
within the same batch; the composed flow currently asserts the English answer.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Lifecycle design and bounded v1 decisions | not-applicable | [Design owner](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md) and [runbook](../../runbooks/cloud-resource-knowledge.md) | Reviewed design now has local implementation slices below; design agreement is not operational evidence. |
| Policy-backed requester application | implemented | #2217; `cloud_knowledge_application.py`; API application store/routes; Var persisted-authority reader; worker final-visibility fence; focused tests below | Explicit v2/v3 API application uses independently reviewed immutable policy, exact nonce/content/audience/processing and current source gates. Manual remains the default. Actual policy, source rights and operational promotion evidence remain outside this local software result. |
| K1: Source/release contracts and fake-clock freshness policy | implemented | [Source contracts](../../../crates/contracts/fdai-contracts/src/migrated/cloud_knowledge.rs), [release contracts](../../../crates/contracts/fdai-contracts/src/migrated/cloud_knowledge_release.rs), and [contract tests](../../../_archive/python/packages/service-contracts/tests/test_cloud_knowledge.py); final owning batch | Closed revision/check/release records separate source dates from package/import dates. Cases cover exact 7/30-day and 30/90-day thresholds, same-body/strong-304 binding, non-renewal, unknown time, and typed applicability. |
| K2: Bounded source collection and durable checkpoints | implemented | [Collector](../../../services_rs/document-ingestion-api/src/migrated/cloud_knowledge/collector.rs), [scheduler](../../../services_rs/document-ingestion-api/src/migrated/cloud_knowledge/scheduler.rs), [checkpoint store](../../../services_rs/document-ingestion-api/src/migrated/cloud_knowledge/store.rs), [collection](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_collection.py) and [scheduler tests](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_scheduler.py); final batch including PostgreSQL | Due selection, conditional/full fetch, unchanged reuse, bounded failures, append-only checks, and lease/revision fencing have local evidence. Changed content stays a candidate; failure or a withdrawal candidate does not silently delete the active source. |
| K2: Approved live-source enrollment | not-started | [Disabled Azure templates](../../../services_rs/document-ingestion-api/src/migrated/cloud_knowledge/azure_templates.rs) and [connected collection design](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#connected-collection) | APIM, VNet, NSG, and Private DNS templates are not source rights, an enrolled corpus, or measured coverage. |
| K3: Canonical signed JSON package and offline inspect/assemble | implemented | [Ed25519 codec](../../../crates/contracts/fdai-contracts/src/migrated/cloud_knowledge_package.rs), [offline CLI](../../../services_rs/document-ingestion-api/src/), and [package tests](../../../_archive/python/packages/service-contracts/tests/test_cloud_knowledge_package.py); final owning batch | Complete, data-only canonical JSON is capped at 16 MiB with purpose-bound signatures and independent trust. CLI inspection/assembly consumes a detached signature, never a private key, and grants no import, approval, or activation authority. General archives and embedding payloads are outside v1. |
| K3: Normalized-only v2 emission and legacy compatibility | implemented | [Text release contracts](../../../crates/contracts/fdai-contracts/src/migrated/cloud_knowledge_release.rs), [v2 and legacy regressions](../../../_archive/python/packages/service-contracts/tests/test_cloud_knowledge_text_package.py), [intake](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_intake.py), [offline CLI](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_offline.py), and [worker extraction](../../../_archive/python/services/document-processing-worker/tests/test_cloud_knowledge_extraction.py) | New export, signing, assembly, collected staging and rollback exclude original bodies. Collector checkpoints remain unchanged; exact v1 signatures/digests stay readable. Receivers hash included normalized bytes, not absent originals. Current scope, rights, source dates, approval and activation gates remain required. |
| K3: Production trust, security inputs, and transfer authorization | not-started | [Runbook prerequisites](../../runbooks/cloud-resource-knowledge.md#prerequisites) and [offline trust ceremony](../../runbooks/offline-trust-ceremony.md) | Independent production roots/revocation evidence, legal rights, current internal scanner signature data, reviewer identities, and deployment configuration remain external prerequisites. A valid package signature is not internal approval. |
| K4: Governed admission, independent approval, and bounded extraction | implemented | [Worker](../../../services_rs/document-processing-worker/src/migrated/processing.rs), [section extractor](../../../services_rs/document-processing-worker/src/migrated/adapters/cloud_knowledge.rs), [agent-chain tests](../../../_archive/python/services/core-control-plane/tests/agents/test_document_ingestion_agent_chain.py), and [extraction tests](../../../_archive/python/services/document-processing-worker/tests/test_cloud_knowledge_extraction.py); final owning batch | Signed `cloud_reference` releases still require Huginn, Heimdall, Forseti, Saga, independent Var approval, and Muninn. Extraction holds a complete section plus context above 8 KiB rather than slicing table headers, exceptions, or footnotes. |
| K4: Fenced activation, independent readback, and crash containment | implemented | [Activation orchestration](../../../services_rs/document-processing-worker/src/migrated/cloud_activation.rs), [read-only verifier](../../../services_rs/document-processing-worker/src/migrated/adapters/cloud_index_verification.rs), [metadata transaction](../../../services_rs/document-processing-worker/src/migrated/adapters/postgres.rs), [worker regressions](../../../_archive/python/services/document-processing-worker/tests/test_cloud_activation.py), and [PostgreSQL cases](../../../_archive/python/tests/integration/services/test_cloud_knowledge_postgres.py); final owning batch | A `KNOWLEDGE_ACTIVATION` effect journal precedes the first compare-and-swap (CAS): `READY`, `active=true`, `available=false`, chunks `verifying`. A separate `READ ONLY`, `REPEATABLE READ` connection compares every persisted row's exact text, null vector, provenance, and active metadata with sealed-source reread. The final CAS rechecks the observed digest before visibility and terminal `document.ready` audit. Readback failures contain the candidate as unavailable and append `document.failed`; revision conflicts cannot overwrite newer state. Crashed pending work resumes from the journal, never reauthorizing a prior version. |
| K4: Manual higher-sequence rollback request and control | implemented | [Rollback intake](../../../services_rs/document-ingestion-api/src/migrated/cloud_knowledge/service.rs), [intake tests](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_intake.py), [extracted Console control](../../../console/src/routes/cloud-knowledge.views.tsx), and [current browser cases](../../../console/tests/e2e/cloud-knowledge.spec.ts) | An Owner confirms a new review request for an eligible retained version. Higher sequence, original source dates/expiry, withdrawal/revocation gates, and independent Var approval remain required. One submitted request is neither active content nor a verified rollback effect. |
| K4: Automatic prior-version restoration | deferred | [Accepted v1 boundary](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#implemented-v1-boundary) and [recovery requirements](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#internal-review-and-activation) | Automatic unavailable-state containment is implemented; prior-generation reactivation needs separate Vidar-owned authority and evidence. Neither containment nor manual intake claims the full restoration workflow. |
| K5: Source dates and inspect-confirm-import UI | implemented | [Knowledge panel](../../../console/src/routes/cloud-knowledge.tsx), [source views](../../../console/src/routes/cloud-knowledge.views.tsx), [package intake](../../../console/src/routes/cloud-knowledge-package.tsx), [model tests](../../../console/src/routes/cloud-knowledge.model.test.ts), and [browser checks](../../../console/tests/e2e/cloud-knowledge.spec.ts) | Bilingual source ranges, weakest freshness, outcomes, setup prerequisites, accessible source/package views, local-only file selection, exact inspected-byte confirmation, and review-only requests are explicit. Read-only inspection/export failures remain retryable; an uncertain mutating request requires authoritative reload. Import acknowledgement never grants activation or execution authority. |
| K5: Dated lexical retrieval and source-check rendering | implemented | [Governed reader](../../../crates/core/fdai-domain-core/src/migrated/knowledge/governed_document_reader.rs), [check overlay](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_cloud_knowledge_read.rs), [date rendering](../../../crates/core/fdai-domain-core/src/migrated/knowledge/cloud_reference.rs), and [Core tests](../../../_archive/python/services/core-control-plane/tests/core/knowledge/test_cloud_reference.py); final owning batch | Per-source collection/check dates and freshness survive EN/KO rendering and redaction. Same-body checks preserve historical identity; pending updates do not renew old content. Unqualified documents are labeled dated reference, not current operational evidence. |
| K5: Model-judged exact targets through planning and SQL | implemented | [Typed target bridge](../../../crates/core/fdai-domain-core/src/migrated/conversation/semantic_cloud_reference.rs), [existing planner](../../../crates/core/fdai-domain-core/src/migrated/conversation/semantic_governed_document_planning.rs), [query function](../../../crates/core/fdai-domain-core/src/migrated/ontology_platform/governed_document_queries.rs), [SQL prefilter](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_governed_document_read.rs), and [semantic tests](../../../_archive/python/services/core-control-plane/tests/conversation/test_semantic_cloud_reference.py); final batch including Core/PostgreSQL | Existing model-judged current-turn spans for provider, resource type, generation, SKU, API version, region, and deployment mode become canonical frame constraints, then plan arguments and SQL filters before ranking, with Core rechecks. No keyword routing or alias guesses. `cloud_as_of` requires fresh matching applicability; missing conditions hold operational guidance. `cloud_current` terminates with a new-observation requirement, without fetching. No live model was used for this evidence. |
| K6: Composed local control flow | implemented | [Signed-package-to-answer test](../../../_archive/python/services/document-processing-worker/tests/test_cloud_knowledge_offline_flow.py) and [EN/KO Core rendering tests](../../../_archive/python/services/core-control-plane/tests/core/knowledge/test_cloud_reference.py); included in 560 passes | Signed intake, actual pantheon review logic, worker/extractor, controlled readback, and the real authorized Core reader/dated renderer are composed locally. The synthetic and language-specific boundaries above apply; this is not a production acceptance drill. |
| K6: Authorized connected and OS-air-gap production drills | not-started | [Acceptance matrix](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#acceptance-matrix) and [runbook evidence requirements](../../runbooks/cloud-resource-knowledge.md#verification-and-evidence) | Actual trust, source rights/enrollment, scanner data, reviewers, mounted policies, service roles, broker delivery, independent operational effects, and bounded coverage/quality receipts remain external prerequisites and evidence. |
| Optional expansion beyond accepted v1 | deferred | [Accepted v1 boundary](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#implemented-v1-boundary) and [delivery plan](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#dependency-ordered-delivery-plan) | Non-Azure adapters, deltas, mirror-specific upstream proof, embeddings, broader applicability aliases, and automatic content activation need separate decisions and evidence. Mirror time is not upstream freshness; no model download or automatic activation fallback is introduced. |

Existing rule/table/function code-update constraints and fixed agent roles are unchanged. These
software slices introduce no new agent or managed-resource executor authority.

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-01 | implemented | Hardened `semantic_cloud_reference.py`, `cloud_applicability.py`, and `cloud_reference.py` (`G033`, `G036`, `G037`) to normalize cloud guidance facets, reject whitespace-only applicability selector values, and enforce boolean `korean` rendering flags. | `current change`; focused `tests/core/knowledge` and `test_adaptive_prompt.py` passed. | Existing source/runtime operational prerequisites below remain open. |
| 2026-10-18 | implemented | A fifth direct twelve-concern review reproduced a compatibility defect in the new asynchronous policy guard integration: the existing synchronous guard seam returned None and was incorrectly awaited. Restored its declared synchronous contract alongside awaited asynchronous guards without changing denial propagation or missing-provider holds. | `current change`; #2217; `test_legacy_synchronous_cloud_guard_remains_a_valid_provider_seam` first failed with TypeError; synchronous success/denial regressions now pass; complete bounded selection (672 passed), Ruff, strict processing-source mypy, derived-source and behavior-seed checks passed. | Existing source/runtime operational prerequisites below remain open. Auto-merge was paused during repair; the corrected immutable head requires its own exact-head checks. |
| 2026-10-18 | implemented | Added API-owned administrative policy input and independent review, immutable exact requester application, Var's read-only authority verification through the separately configured document DSN, Saga-attributed prior-policy audit, Muninn indexing, and worker pre-effect plus transaction-fenced final readback checks for v2/v3. Recovered incomplete worker source and corrected timezone bounds, broad exception suppression, Core state-DSN substitution, migration/writer registration, and runtime composition before validation. | `current change`; #2217; closed contracts/API/agent/worker paths; focused cloud-reference, compatibility, layout/runtime and migration/ownership batch (670 passed); actual isolated PostgreSQL cohort (24 passed, four inapplicable manual-lane skips); 20-source strict mypy and changed-path Ruff passed. | Bind real prior policy, human authority, read grants, service/broker identities and source/trust/security inputs; retain independent operational promotion and corpus/answer receipts. Local fixtures do not supply these. |
| 2026-09-17 | implemented | Completed the Knowledge overview interaction for cloud-reference status and offline package intake. The Console now separates source and package work, explains deployment-owned setup, permits local file preparation without upload, and keeps read-only inspection failures retryable without weakening uncertain-write reload fencing. | `current change`; task-owned Console model, views, styles, bilingual catalogs, and browser regression; 43 focused unit checks, strict TypeScript, and 3 desktop/mobile Playwright scenarios passed. | Production source rights, signing trust, reviewer identities, service policy mounts, and the authorized connected/restricted-network evidence in Issue #995 remain separate prerequisites. |
| 2026-09-15 | not-started | Recorded the requester-initiated application target under prior independent content policy, rather than requiring a new approving person for every eligible reference update. Distinguished it from the still-enforced manual lane and deferred uploader identity until actual authenticated intake. | `current change`; bilingual lifecycle, structured retrieval, ingestion ownership and runbook guidance. Design critique covered self-granting authority, A3-E confusion, policy races, premature success and hidden holds; no runtime behavior or approval was changed. | Implement a versioned bounded authorization contract, server-owned requester entitlement, Var/Saga verification and worker/CAS revocation fences. Prove denial, duplicate/restart, complete source dates, readback and independent promotion before enabling requester application. |
| 2026-09-15 | implemented | Extended durable retained-source upgrades with exact origin, reviewed metadata and normalizer identity. Same-body checks cannot reuse stale title/rights; processing-only work never renews source checks. | `current change`; [Issue #1061](https://github.com/dotnetpower/fdai/issues/1061), [collection regressions](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_collection.py), and the [392-case follow-up evidence](cloud-resource-knowledge-structured-rag.md#retained-source-follow-up-evidence). | Protected follow-up delivery and Issue #995 operational requirements remain separate. Local OS-isolated preparation is not production import or answer qualification. |
| 2026-09-15 | implemented | Removed original bodies from new package emission with a separate normalized-only v2 record. Exact v1 reading, original-hash checking, signed canonical identity and retained rollback remain compatible; new rollback candidates are v2 with the old manifest digest and unchanged evidence. | `current change`; the 11-file focused selection passed 270 cases initially, then its single composed-flow assertion was updated for v2 and passed separately. Five-source strict mypy and task-owned Ruff passed. The retained four-source pilot was projected offline: review JSON decreased from 327648 to 49655 bytes (84.85%); text, evidence and dates were unchanged, with no new network call, signature, import or activation. | Retain exact protected delivery evidence. Original-body hashes at a v2 receiver are signed assertions, not rehashed bytes. Real-page extraction quality and the independent production prerequisites in Issue #995 remain open; no compression/delta or operational-readiness claim. |
| 2026-09-14 | not-started | Recorded the collection-date-aware knowledge lifecycle proposal, critique/revision, 7/30-day profiles, security-reviewed offline delivery, and K1-K6 sequence. | `current change`; bilingual design owner, roadmap navigation, design route, and this ledger. Scoped translation, quality, punctuation, readable-Hangul, roadmap tracking/size, route, and 313 local-link checks passed. No runtime implementation history or runtime test result is inferred. | Agree source/security policies and implement K1-K6 with their focused and composed evidence before claiming support. |
| 2026-09-14 | in-progress | Added local K1-K5 software slices: source/release contracts, bounded collection/checkpoints, signed JSON and offline CLI, the existing independent approval/index path, atomic visibility, manual rollback requests, and dated lexical/UI surfaces. This supersedes the proposal-only scope without changing its history. | `current change` (uncommitted); source/test paths in the scope table and the separate owning-session results above: 464 passed with 1 pre-existing database-environment skip, 38 frontend tests plus TypeScript check, 2 browser tests before rollback UI, and 3 actual loopback PostgreSQL tests after the fixture correction. These are not a final combined acceptance result. | Reconcile current applicability and rollback evidence; finish automatic Vidar recovery, independent effect verification, and typed natural-language planning. Establish external production prerequisites and retain K6 composed/live/air-gap receipts under separate authorization. |
| 2026-09-14 | implemented | Completed bounded K4 verified activation/containment and rollback controls, K5 exact typed planning/filtering and dated surfaces, and K6 composed local control flow. Complete-section extraction holds oversized context instead of slicing it. This supersedes the prior pending software evidence, not its history or external gaps. | `current change` (uncommitted); task-owned source/test paths above. Final 29-file pytest batch: 560 passed, 1 pre-existing search-database skip in 5.50s, including six real loopback PostgreSQL cases and the synthetic composed flow; prior 95 semantic passes are a subset. Ruff lint/format: all 63 Python files; strict mypy: all 45 source files. Frontend after extraction: 38 Vitest tests and both TypeScript configurations passed. Current rollback-inclusive Playwright: 2 passed in 4.6s. Existing migration inventory: 63 passed, 4 deselected, reused with unchanged inputs. The only later source edit is a non-semantic f-string wrap; evidence reuse applies. | Production rights/enrollment, trust/revocation, reviewers/scanner/policy mounting, release evidence, and authorized connected/OS-air-gap drills remain open. Synthetic control flow and separate database mechanics are not one deployed receipt. Automatic prior-version restoration and optional expansion remain deferred; no full Vidar restoration or live-model claim. |
| 2026-09-14 | implemented | Repaired PR #976 attempt-1 integration failures without relaxing evidence or secret controls: scalar applicability selectors replace a literal object input; service tests and the existing direct aiohttp import are registered; the search fixture now creates active lifecycle rows and excludes high-ranked inactive/unavailable/non-ready content; semantic coverage was regenerated. The exact public Python type-name scanner false positive has a value-only exception, with no path exemption. | `current change`; CI run `34839970865`, attempt 1, head `91fb575f2`; 114 focused repair tests passed in 56.96s, including the formerly skipped real PostgreSQL search and generated-source parity. Three-source strict mypy, seven-file Ruff, 33 focused frontend cases, and pinned gitleaks commit-range/control checks passed. | Publish the corrected local commit and retain its exact protected CI/merge result. Production prerequisites and deferred scope remain unchanged. |
| 2026-09-14 | implemented | Integrated attachment handoff `42dd0da64` without widening exact document context. The reader preserves upstream current-version and conversation authorization, intersects exact versions with cloud applicability before ranking, and holds if the combined capability is absent. | `current change`; 168 focused merged-path checks passed in 19.69s, including real PostgreSQL exact-version/generation rejection, source dates, original CI regressions, and generated-source parity. Five-source strict mypy, six-file Ruff, and both TypeScript configurations passed. | Publish this reviewed local integration and require exact-head protected CI/merge. No attachment or cloud execution authority changed. |
| 2026-09-14 | implemented | Reconciled final protected source delivery and linked operational follow-up without rewriting pre-merge history. The first failed CI attempt was repaired locally; the final head passed required checks and merged. | [Issue #975 final receipt](https://github.com/dotnetpower/fdai/issues/975#issuecomment-5664458094); [PR #976](https://github.com/dotnetpower/fdai/pull/976); head `109190429696d83790e3acafbf38fc38ff9600d4`, merge `c8b34034e4953c2ace27a7ace1c4baf6de417484`, CI `34846556314` attempt 1 success. Remote-main ancestry and identical reviewed/merged trees were verified. | [Issue #995](https://github.com/dotnetpower/fdai/issues/995) owns approved source/trust prerequisites and connected/restricted-network evidence. [Issue #994](https://github.com/dotnetpower/fdai/issues/994) separately tracks unfinished inline vision under #303; neither is closed by this delivery. |
| 2026-10-01 | implemented | Kept the document query on every semantic judgment minor from 1.2.0: schema 1.3.0 typed slots and 1.4.0 carried forms no longer reject a document query, and the missing-query hold applies to each of those versions. | `current change`; `packages/service-contracts/src/fdai_service_contracts/semantic_judgment.py`; `services/core-control-plane/src/fdai/core/conversation/semantic_governed_document_planning.py`; `test_every_minor_from_1_2_keeps_the_document_query` | None for this change. |

#### K03 critique and hardening

Five direct rounds reviewed twelve concerns each. The initial source checkpoint was recovered
before delivery rather than treating an unavailable worker or passing unit slice as completion.
The final bounded review has no confirmed unresolved above-Low source defect; it does not
authenticate a real deployment's policy, reviewers, corpus or promotion.

| Concern | Final source evidence and correction |
|---------|--------------------------------------|
| Human authorization | Authenticated policy author/reviewer are recorded independently; neither author nor eligible requester can approve |
| Exact identity | Immutable nonce binds actual requester, upload/document/version, manifest/index input, registry, audience and processing |
| Source eligibility | v2/v3 only; legacy-original, withdrawal/rollback and sensitive/non-reference cases remain excluded |
| Time and expiry | Timezone-aware bounded policy and request times; no future/expired authority or retry renewal |
| Fixed agent ownership | Huginn/Heimdall/Forseti/Var/Saga/Muninn keep existing topics; no Thor action or direct agent calls |
| Runtime source selection | Corrected the Core state-DSN substitution; existing separately configured document DSN supplies read-only authority |
| Typed failures | Removed a broad exception catch; expected source failure is explicitly rejected/audited and cancellation propagates |
| Durable replay | PostgreSQL reserves one exact request per upload; differing requester, policy or lane cannot replace it |
| Final visibility | Actual shared policy lock serializes revoke with the final CAS; authority and independently observed index digest are rechecked |
| Single-writer schema | Registered all three new API-owned tables and migration metadata; Core/worker consume read-only inputs |
| Compatibility | Default manual, old v1/v2 reading, source dates, structured excerpts, no-model indexing and held outcomes remain tested; legacy synchronous guards and new asynchronous guards both preserve denial |
| Delivery evidence | Final 672 focused passes, 24 real loopback PostgreSQL passes with four inapplicable manual cases, 20-source strict typing and generated-contract checks |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

Rounds 1-2 established exact policy/nonce and time/error/source-selection boundaries. Round 3
repaired missing migration/writer registration and exercised real revocation/visibility locking.
Round 4 checked actual runtime binding and generated artifacts. Round 5 reproduced and repaired
the legacy synchronous callback contract regression before completing the final 672-test batch. Local
synthetic prior-authority inputs are labeled as tests, never retained as operational approvals.

### Remaining work

- [ ] **Requester application:** Implement the [policy-backed target](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#requester-initiated-application-target) for eligible public reference generations without per-document manual approval. Retain exact requester/policy/content/collection binding, denial for self-granted/missing/expired/revoked policy, request-time and final-visibility checks, fixed-agent ownership, current source/security gates, seven safeguards and independent readback. Runtime remains manual until focused tests and independent promotion evidence exist.
  The local explicit API path is implemented under #2217 with focused and real loopback database
  evidence above; ordinary import/stage stays manual. Keep this parent item open until the actual
  independent operational policy and promotion evidence exists.
- [x] **Normalized-only package transport:** New v2 excludes original fields and bodies. Focused
  contract, CLI, intake, legacy rollback and worker tests above cover version matching, exact v1
  canonical identity, normalized tamper rejection and unchanged source evidence. This does not
  claim compressed/delta transport or repair the pilot's normalization/context limitations.
- [ ] **Real-page extraction quality:** Resolve or explicitly hold hidden UI, lost link/heading
  context and cross-section table caveats before operational use; retain regressions and real-source
  evidence for the findings in [Issue #995](https://github.com/dotnetpower/fdai/issues/995#issuecomment-5667579564).
- [x] **PR #976 repair evidence:** [CI `34846556314`](https://github.com/dotnetpower/fdai/actions/runs/34846556314)
  passed for final head `109190429696d83790e3acafbf38fc38ff9600d4`, and the protected merge is
  recorded above. Service ownership, direct `aiohttp` classification, semantic source coverage,
  scalar applicability and real-DB fixture corrections are included.
  The secret-scan exception matches only the public `Ed25519PrivateKey` identifier, with no file
  exemption; the pinned scanner still detects a synthetic secret-shaped control.
- [x] **Current local evidence:** Recorded the final owning Python, static, frontend, browser, and
  reusable migration results in [the evidence boundary](#local-evidence-boundary), including the
  exact pre-existing skip and six executed PostgreSQL cases. Both prior history rows remain unchanged;
  no SHA is invented.
- [x] **K4 activation and containment:** [Real worker orchestration tests](../../../_archive/python/services/document-processing-worker/tests/test_cloud_activation.py)
  cover guard revocation, stale scanner data, pending restart, terminal replay, missing verifier,
  and revision conflict. [PostgreSQL cases](../../../_archive/python/tests/integration/services/test_cloud_knowledge_postgres.py)
  separately prove exact persisted readback, body/provenance tamper rejection, post-readback-change
  fencing, and unavailable failures. These are local software results, not automatic restoration.
- [x] **K4 manual rollback control:** [Intake regressions](../../../_archive/python/services/document-ingestion-api/tests/test_cloud_knowledge_intake.py)
  and [current browser cases](../../../console/tests/e2e/cloud-knowledge.spec.ts) cover the higher-sequence,
  date-preserving review request and one-shot confirmation without claiming activation or approval.
- [x] **K5 planning and dated surfaces:** [Semantic tests](../../../_archive/python/services/core-control-plane/tests/conversation/test_semantic_cloud_reference.py),
  [Core date tests](../../../_archive/python/services/core-control-plane/tests/core/knowledge/test_cloud_reference.py),
  PostgreSQL applicability cases, and current frontend evidence support exact targets, held current
  guidance, EN/KO dates/redaction, and unavailable controls without keyword routing or live fetching.
- [x] **K6 composed local flow:** The [signed-package-to-answer regression](../../../_archive/python/services/document-processing-worker/tests/test_cloud_knowledge_offline_flow.py)
  passed within the final batch. It composes review, extraction, controlled readback, and authorized
  dated English rendering under socket/DNS denial; its synthetic boundary remains explicit above.
- [ ] **K1/K3 production prerequisites:** Retain approved source storage/transfer rights, registry
  and purpose-bound signing-root/revocation evidence, actual independent reviewers, current scanner
  signature data, and read-only service-owned policy mounts with protected parent directories per
  the [runbook](../../runbooks/cloud-resource-knowledge.md#prerequisites) and [Issue #995](https://github.com/dotnetpower/fdai/issues/995).
  Missing/expired inputs hold use; test keys, fabricated approvals, and package-supplied trust are not substitutes.
- [ ] **K2 enrollment:** Approve the bounded APIM/VNet/NSG/DNS inventory before enabling sources.
  Retain authorized [collection outcomes](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#connected-collection)
  for its declared coverage denominator, including due/restart behavior, changed/unchanged bodies,
  partial failures, and withdrawal candidates without inferred deletion; tracked by [Issue #995](https://github.com/dotnetpower/fdai/issues/995).
- [ ] **Deferred K4 restoration:** Before expanding beyond containment, approve separate
  [Vidar-owned restoration authority](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#internal-review-and-activation)
  and retain tested higher-sequence recovery, current trust/access/approval gates, no revoked-content
  resurrection, restart/duplicate convergence, two-phase audit, and independent restored-effect evidence.
- [ ] **K6 authorized operational drills:** Retain one connected-source campaign and one internally
  reviewed OS-egress-denied package-to-answer drill against the [acceptance matrix](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#acceptance-matrix) under [Issue #995](https://github.com/dotnetpower/fdai/issues/995).
  Use actual approved trust, rights, reviewers, scanner data, service identities/roles, broker, and
  mounted policies. Record bounded coverage/quality and failures, zero external DNS/HTTP/model calls
  for the restricted drill, stored-citation access, revocation/rollback cases, and independent effects.
  Neither the memory composition nor its separate PostgreSQL evidence closes this item.
- [ ] **Runtime release and deployment evidence:** Source integration and exact-head CI are complete
  above. Select an eligible immutable runtime release containing this implementation, then retain
  separately authorized deployment and operational receipts under [Issue #995](https://github.com/dotnetpower/fdai/issues/995).
  The r4 application-kit evidence reconciled in [PR #992](https://github.com/dotnetpower/fdai/pull/992)
  predates this implementation and cannot certify cloud-reference support.
- [ ] **Deferred expansion:** Keep non-Azure adapters, deltas, mirror-specific upstream proof,
  embeddings, broader applicability aliases, and automatic content activation outside the
  [accepted v1 claim](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md#implemented-v1-boundary)
  until separate scope, rights, security, promotion, and acceptance evidence are approved.
  The bounded requester target above now has a design and separate open implementation work;
  broader unattended activation remains deferred.

## Related docs

| To learn about | Read |
|----------------|------|
| Source dates, refresh, admission, and answer requirements | [Design owner](../../roadmap/interfaces/cloud-resource-knowledge-lifecycle.md) |
| Configuration, inspection/import, and manual recovery procedure | [Operator runbook](../../runbooks/cloud-resource-knowledge.md) |
| Existing independent approval, audit, and indexing owners | [Document ingestion agent ownership](../../roadmap/interfaces/document-ingestion-agent-ownership.md) |
