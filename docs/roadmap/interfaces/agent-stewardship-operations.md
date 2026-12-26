---
title: Agent Operational Ownership Lifecycle
---
# Agent Operational Ownership Lifecycle

This document defines the implemented runtime and governance lifecycle for FDAI operational
ownership (`stewardship`). It complements the handover-map schema and ownership concepts in
[Agent operational ownership and ownership handover](agent-stewardship-and-handover.md).

> FDAI Console is a governed operator surface. Its guided form submits a handover document to the
> ingestion boundary; ownership changes are generated as content-addressed Console revision
> candidates (or optional GitOps draft pull requests), reviewed under the active approval profile,
> and activated as immutable revisions or observed after a signed merge webhook. Stewardship grants
> no RBAC capability and never receives Thor's executor identity. Upload-format discovery, governed
> preview, connectors, and cancellation reconciliation remain ingestion-owned; they grant no
> document-read, connector, or ownership authority to the webhook. Local or Azure OCR readiness
> changes advertised image formats, not the handover, RBAC role, or accountable owner.
> **Current evidence:** The 2026-09-15 source checkpoints include scoped Console ownership,
> Core goal/reviewer/admission/retrieval, private semantic retention, and isolated IAM recovery.
> The [final record](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation) completes 12 distinct rounds after remaining source implementation, with no unresolved confirmed Medium/High source finding.
> [PR #1014](https://github.com/dotnetpower/fdai/pull/1014) completed #946 delivery at `953a17de4` from reviewed head `8c1d9977c`; exact-head CI `34925881557` and post-merge CI `34926168342` passed.
> [#1017 local UI evidence](../../internals/handover-ui-evidence-20260915.md) accounts for all 50 rubric IDs, retaining real screen-reader checks as `needs-human` without a final score. Readiness stays `shadow`, `operationally_ready=false`; [#458](https://github.com/dotnetpower/fdai/issues/458) remains open.

The [operational validation guide](../../user-guide/guides/validate-ownership-handover.md) separates
actual speech, current identity, provider, recovery, cohort and exact-plan evidence. #1017 delivery
completed through [PR #1031](https://github.com/dotnetpower/fdai/pull/1031), squash `33c76944cec4489b51bc3bb90820cc273159d99d`;
exact-head CI `34933740673` and post-merge main CI `34934077457` succeeded. This does not complete #458.

Cloud-reference collection and signed intake share this ingestion host, not its ownership authority.
They never create a handover draft or change a steward; [their lifecycle](cloud-resource-knowledge-lifecycle.md)
uses separate source/trust policy and the existing independent document approval gates.

## Design at a glance

The shared ingestion host selects its own explicit projected workload identity on AKS. This
changes Azure token acquisition only: the stewardship webhook still verifies its Git signature,
handover remains review-only, and no service credential can change a steward or grant RBAC.

The lifecycle has four independent safety boundaries:

1. **Startup readiness** loads the same handover map in production and rejects placeholder
   identities.
2. **Scheduled health** checks active Entra users off the control-loop hot path and audits only
   health-state transitions.
3. **Draft delivery** turns a grounded handover document into one idempotent governance PR.
4. **Merge observation** verifies the GitHub signature, re-reads changed files and merged content,
   then writes the merge audit and notifies the new accountable owners.

![Design at a glance. The main stages are Terraform bindings, Production startup validation, GET /stewardship, Scheduled Entra liveness check, Guided registration form, Grounded handover upload, Durable handover draft, Idempotent draft governance PR, Git review and approval, Signed merge webhook, GitHub files and merged YAML re-read, Append-only Saga audit.](../../diagrams/generated/fdai-roadmap-interfaces-agent-stewardship-operations-01.en.svg)

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Startup binding and read-only projection | implemented | `services/operator-service/src/fdai_operator_service/`; `services/operator-service/tests/test_operator_operations_family.py`; `tests/integration/infra/test_operator_api_stewardship.py`; focused Operator and Terraform tests (15 passed) | The route and deployment bindings exist. Source wiring doesn't by itself prove a live deployment is ready. |
| Terraform binding completeness gates | implemented | `infra/production-gates.tf`; `tests/integration/infra/test_operator_api_stewardship.py`; `tests/integration/infra/test_core_stewardship_gitops.py`; [standalone deployment](../deployment/installable-deployment-cli.md) | Production configuration requires maintainers and every non-autonomous agent binding while keeping identities and GitOps credentials deployment-owned. Historical workflow evidence is not the current tenant-deployment path. |
| Guided registration and grounded durable draft | implemented | `console/src/routes/handover-editor.tsx`; `services/document-processing-worker/src/fdai_document_worker_service/handover.py`; focused console tests (21 passed); focused ingestion delivery tests (9 passed) | The SPA submits a governed upload and the worker stores a review-only draft. Neither effect changes the active map. |
| Idempotent draft governance PR delivery | implemented | [`governance.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/stewardship/governance.rs); [`stewardship_governance.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/stewardship_governance.rs); focused stewardship and runtime tests | The runtime reads durable `handover_draft:*` records, validates each complete candidate without accepting identity overrides, publishes through the configured `RemediationPrPublisher`, and atomically records the PR reference or rejection with a Saga audit. Content-addressed receipts make restart and replay safe. A governed deployment receipt remains separate evidence. |
| Signed merge intake and downstream ownership effects | implemented | `services/document-ingestion-api/src/fdai_ingestion_api_service/adapters/stewardship.py`; `services/core-control-plane/src/fdai/runtime/stewardship_merge_effects.py`; focused merge and ownership-coordination tests | Signed intake persists inert evidence. Core validates the merged map, computes recipients, and advances only a digest-matched proposal with notification and Saga audit. A grant merge publishes a replay-stable shadow IAM request; a removal merge never requests another grant. |
| Scheduled persisted identity health | implemented | `services/core-control-plane/src/fdai/runtime/stewardship_identity_health.py`; `services/operator-service/src/fdai_operator_service/ownership_projection.py`; Core service Terraform | A readiness-gated Core worker deduplicates user subjects, records transition-only health and expiring successful observations, preserves the last success across Graph failure, and feeds only revision-matched unexpired results into the read-only Operator projection. |
| Refreshable GitHub App authentication | implemented | `packages/github-app-auth`; Core and ingestion GitHub adapters; focused authentication, deployment, and Terraform checks | Each long-running service mints a repository-scoped installation token from a Key Vault-backed private key, caches it under an async lock, and refreshes before expiry. Static tokens remain a bounded compatibility input, not the deployment target. |
| Review-only old-duty removal | implemented | [Revocation coordinator](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/revocation_ownership.rs); [revocation intent](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/revocation_intent.rs); [execution checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint) | Request/result `1.1.0` pin original and replacement revisions. Fresh independent review and an original-case CAS hold precede effects; independently observed IAM removal and atomic closure precede the old-duty PR. Source connection does not promote enforcement. |
| H10 scoped review and Console | implemented | [Scoped request processing](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/scoped_duty_requests.rs); [Console workspace](../../../console/src/routes/scoped-duty-workspace.tsx); [UI checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#h10-console-implementation-and-focused-critique-evidence):95 unit and6 Playwright passes | Current group/schedule/scope evidence, two-Owner review, immutable artifact/merge observation, supersession, and manual GET reach the actual Mapping reviews route. Synthetic API checks are not full WCAG/rubric or live-scope proof; no IAM, role, or ACL grant. |
| Isolated membership execution and fresh inverse | implemented | [Core runtime](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_runtime.rs); [isolated executor](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/isolated-executor/src/migrated/human_access.rs); [inverse](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_recovery.rs); [closure](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/human_access_closure.rs); [checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint):132 focused and separate21 real-SQL/fixed-agent passes | Shared SDK, original HIL/preparation, same subject/group lock, durable intent/result, and independent Heimdall effects are connected. Vidar proposes/finishes, Var freshly approves, Thor alone dispatches, Core stays degraded after inverse. Provider/Owner observations are synthetic; counts overlap. Legacy Core refuses enforce; isolated enforce remains separately gated. |
| Bounded handover readiness report | implemented | [Readiness model](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/readiness.rs); [reconciliation worker](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_assignment_reconciliation.rs); [recorded evidence](../../internals/handover-lifecycle-hardening-20260914.md) | The worker reports sampled/total/invalid/partial evidence, effect intervals, alerts, an empty completed source-gap inventory, and external blockers. Owner reads stay `shadow`, `operationally_ready=false`; reporting performs no alert dispatch, provider check, recovery write, or promotion. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-04 | validated | Updated `StewardshipMergeEffectsWorker` and `local_operations_materializer.py` to refresh `operator-projection:operations:stewardship.coverage` when a verified Console or GitOps stewardship merge is recorded, and completed the #2128 / #458 operational handover drill (structured handover upload, duplicate-upload digest reuse `already_existed=true`, Console candidate activation `a7bac7ec0cecafd0`, `no_eligible_channels` merge audit and replay suppression, and `degraded` -> `healthy` identity-health transition). | `current change`; #2128; #458; `services/core-control-plane/src/fdai/runtime/stewardship_merge_effects.py`; `scripts/deployment/local/local_operations_materializer.py`; `scripts/deployment/local/rehearse_operational_acceptance.py`; `tests/integration/scripts/test_operational_acceptance_rehearsal.py`; `services/core-control-plane/tests/runtime/test_stewardship_merge_effects.py` (`8 passed`); receipt `5058fa218ca4f69fc137317933cc9afb5887a6232b92b4edbc615fcd4b3e393a`. | None for the deterministic and Console-governed stewardship lifecycle. |
| 2026-10-22 | implemented | Added `ConsoleStewardshipCandidatePublisher` and `activate_console_stewardship_candidate` so `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED=true` operates in Console-governed mode without requiring a GitHub App or webhook secret, while preserving optional GitOps adapters. | `current change`; `stewardship_governance.py`; `production-gates.tf`; `test_stewardship_governance.py`; `test_stewardship_merge_effects.py`; `test_core_stewardship_gitops.py` (18 passed). | Retain a governed `dev` deployment receipt and Console-governed handover drill under #458. |
| 2026-10-22 | implemented | Correction and wiring: the earlier same-day row proved only the Console publisher, activation function, and Terraform gate. Core bootstrap now composes the Console-governed publisher and merge-effects worker when governance is explicitly enabled without GitHub credentials, and the platform, Core service, and legacy ingestion Terraform create no webhook secret, GitHub secret reference, or Git host environment unless a GitOps target is selected. Activation still has no authenticated Operator or Console entry point. | `current change`; `bootstrap_core.py`; `infra/main.tf`; `infra/outputs.tf`; `infra/services/core-control-plane/`; `infra/modules/ingestion-gateway/container-app/main.tf`; `terraform validate` passed for the platform and Core service roots; `tests/integration/infra` 639 passed. | Add the authenticated Owner activation route and Console control, then retain the governed `dev` receipts under #458. |
| 2026-10-22 | implemented | Added the authenticated Owner activation path. `POST /stewardship/candidates/activate` stores one inert, digest-bound proposal; `StewardshipActivationProcessor` in the Core governance worker rechecks the stored Owner role and the candidate digest, calls `activate_console_stewardship_candidate`, and writes one `stewardship_activation:*` receipt, so redelivery changes nothing. Core also writes the Owner-only candidate projection that `GET /stewardship/candidates` serves, and the Agent oversight mapping-reviews view shows it to Owners with a review and activate control. Console candidates are Saga-authored and carry no human requester, so the independent Owner is the single human approval. | `current change`; `stewardship_activation.py`; `test_stewardship_activation.py` (role, digest, unknown, malformed, redelivery, projection); `test_operator_operations_family.py`; `console/src/routes/stewardship-candidates.test.ts`. | Retain the governed `dev` receipt that an Owner activation reaches `stewardship_merge:*` and the merge-effects worker under #458; verify that the deployed Core database role may read `operator-proposal:operations:*` rows. |
| 2026-10-22 | implemented | Made ChatOps optional in Console-governed mode. The `stewardship_governance_requires_delivery` check required `enable_chatops_hil` for every governed deployment, a leftover of the GitOps design, so a deployment without GitHub still needed a Teams or Slack webhook. It now requires document ingestion and the Operator API, and requires ChatOps only with a GitOps target. The platform no longer indexes the ChatOps secret unless `enable_chatops_hil` is set, and the ingestion gateway adds its Container App secret and `FDAI_CHATOPS_WEBHOOK_URL` only for a configured reference. With no messenger the real notification router records `no_eligible_channels` in the merge-effects receipt. This adds no approval, IAM, or execution authority. | `current change`; `infra/production-gates.tf`; `infra/main.tf`; `infra/modules/ingestion-gateway/container-app/`; `test_core_stewardship_gitops.py`; `test_stewardship_merge_effects.py` (real router, no ChatOps); `tests/integration/infra` 640 passed; `terraform validate` passed for `infra/`. | A steward still receives no message without a channel: the Console shows no in-app notification inbox for this outcome, so the drill can prove the recorded outcome but not a delivered message. Add one if Console-only deployments need delivery evidence. |
| 2026-10-22 | implemented | Started Console-governed stewardship under the enterprise-identity add-on. A live AKS installation with `enterprise-identity-governance` and `read-only-console` had `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED=true` on Core, yet the Owner candidate list returned `503`: `stewardship_delivery_mode` required the `governed-execution` add-on for every mode, so the governance worker never started and no candidate projection was published. The Console mode now needs only the enterprise-identity add-on; GitOps still requires governed execution. | `current change`; `stewardship_governance.py`; `bootstrap_core.py`; `test_stewardship_governance.py::test_enterprise_identity_alone_enables_only_the_console_path` | Live handover drill on the replacement installation. |
| 2026-10-22 | implemented | Enabled Console-governed stewardship on source AKS installations. Only the Container Apps Terraform set `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED`; the AKS host values never did, so Core there would not start the candidate worker even when the Console, enterprise identity bindings, and document ingestion were selected. `aks_core_environment` now sets the flag, `FDAI_MAINTAINERS`, and the `FDAI_STEWARD_<AGENT>` bindings only when all three surfaces are selected, and fails closed on malformed bindings. No new product add-on, CLI option, or retained value is introduced, and no GitHub credential, GitOps target, or webhook secret is added. | `current change`; `standalone_host_values.py`; `test_aks_stewardship_environment.py` (enabled with bindings, off for each missing surface, off without enterprise values, malformed bindings rejected); full deployment CLI suite `2919 passed`. | An installation made before this change needs one upgrade run to receive the environment. Retain the governed `dev` receipt that an Owner activation reaches `stewardship_merge:*`, and verify that Core's database role can read `operator-proposal:operations:*` rows. |
| 2026-09-15 | implemented | Corrected current deployment guidance to the standalone exact-plan coordinator and managed host, separated injected-clock tests from live refresh, and added a bilingual speech/operational evidence protocol without runtime changes. | `current change`; [validation guide](../../user-guide/guides/validate-ownership-handover.md); [#1043 review record](../../internals/handover-operational-readiness-20260915.md); protected #1031 source and successful post-merge CI `34934077457`. | Real EN/KO speech and all current #458 operational receipts remain required. Historical source/image/map evidence is not current deployment approval. |
| 2026-09-15 | implemented | Reconciled completed #946 source delivery and recorded #1017's local UI correction/evidence boundary. Tenant deployment uses the current standalone exact-plan coordinator and managed host, not historical GitHub workflow transport. | [PR #1014](https://github.com/dotnetpower/fdai/pull/1014), reviewed `8c1d9977c`, squash `953a17de4`, successful exact-head CI `34925881557` and post-merge CI `34926168342`; `current change`; [UI evidence and operational prerequisites](../../internals/handover-ui-evidence-20260915.md). | #458 remains open for selected release/target, independent exact-plan approval, current identities, App/ChatOps setup, source/ACL/hold evidence, independent effects, recovery drills and promotion cohorts. Real screen-reader output remains unmeasured. |
| 2026-08-21 | implemented | Aligned the ingestion API's fallback Pantheon transport with the canonical `fdai.pantheon.objects` Event Bus topic. Terraform remains the naming authority, and the change does not alter stewardship resolution, notification ordering, RBAC, approval, or execution authority. | `current change`; ingestion composition defaults, Event Bus naming contract, and focused independent-service checks. | Retain the protected Event Bus migration and post-apply transport receipt tracked by the deployment naming owner. |
| 2026-08-18 | in-progress | Made the ingestion API composition that builds the stewardship webhook and repository handover intake resolve its execution venue through the shared contract instead of a private parser, so a venue-selected credential or endpoint cannot diverge from the other services. No stewardship lifecycle behavior changed. | `current change`; `services/document-ingestion-api/tests` passed with the other independent service suites at 874 focused cases and 1 skip; the venue gate reported OK across 6 source trees. | The unwired post-merge ownership effects and scheduled identity health below remain open. |
| 2026-08-13 | in-progress | Adopted the implementation ledger without reconstructing earlier provenance and corrected the lifecycle claim to distinguish startup, draft generation, signed merge intake, and unimplemented operational effects. | `current change`; source and focused checks listed in the scope table. | Wire governance PR publication, complete post-merge effects and scheduled identity health, then retain runtime evidence. |
| 2026-08-16 | in-progress | Composed the idempotent handover-artifact-to-`RemediationPrPublisher` path with a content-addressed key, review-only rendering, and fail-closed draft validation. | `pytest services/core-control-plane/tests/core/stewardship/test_governance.py` passed 9 focused tests, including retry reuse of one draft PR after an ambiguous transport failure and bounded warning rendering in the PR body. | Bind the service in production composition, complete post-merge ownership effects, and add scheduled identity health. |
| 2026-09-05 | in-progress | Added the production runtime worker for durable handover drafts. It rejects malformed candidates without blocking later records, ignores runtime identity overrides while validating tracked YAML, preserves older serialized drafts, and records one content-addressed receipt plus Saga audit. | `current change`; `stewardship_governance.py`; focused stewardship, runtime governance, and bootstrap tests passed 149 cases; Ruff and strict mypy passed. | Retain a real draft-PR receipt, then complete merge effects and scheduled identity health. |
| 2026-09-05 | implemented | Connected signed merge evidence to affected-owner notification, matching assignment effects, replay-stable shadow IAM requests, and scheduled Entra liveness observations without joining ownership, IAM, approval, or execution authority. | `current change`; focused Core and Operator tests; Core service Terraform validation. | Retain governed deployment, restart, notification, Graph recovery, and promotion evidence. |
| 2026-09-06 | implemented | Bound the protected platform workflow to the deployment-owned stewardship activation flag, GitOps target, GitHub credential, and merge-webhook secret. Activation remains false unless the explicit repository variable is enabled. | `current change`; `deploy-dev.yml`; focused Core stewardship GitOps workflow tests. | Configure the provider-hosted GitHub App token, webhook secret, and ChatOps channel secrets, then retain a governed plan, apply, and end-to-end draft receipt. |
| 2026-09-06 | implemented | Replaced the static installation-token target design with a refreshable GitHub App credential lease shared by Core publication and ingestion merge verification. | `current change`; GitHub App provider, adapter, service materializer, guard, and three Terraform roots; 516 focused tests passed. | Configure and install the provider-hosted App, then retain token refresh and end-to-end draft/merge evidence without exposing credentials. |
| 2026-09-14 | implemented | Connected the separately reviewed reverse-removal lifecycle and bounded read-only readiness reporting; neither enables enforcement or establishes operational readiness. | `current change`; revocation and readiness sources above; the main implementation session reported 451 passing focused task tests including actual SQL role tests. | H10 and the other source gaps remain open; #458 provider, identity, GitHub App, independent IAM effect, target-lock, and drill evidence plus notification, document, deployment, and cohort evidence remain separate blockers. |
| 2026-09-15 | implemented | Correction: H10 now includes the actual scoped Console route, and current Core goal/reviewer/admission/retrieval plus private typed Rule/ontology compilation/review and Mimir retention close the earlier source gaps. Retirement is monotonic; unknown hold or unavailable source never authorizes erasure. | `current change`; [workspace](../../../console/src/routes/scoped-duty-workspace.tsx), [Core binding](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/core_handover.rs), [semantic binding](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/handover_semantics.rs), [retention](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/pipeline/distill/handover_retention.rs); [record](../../internals/handover-lifecycle-hardening-20260914.md):95 unit/6 Playwright UI checks and60 retention checks, with earlier Core/semantic selections kept separate. | No full WCAG/rubric or live-scope claim. Final integrated/static/delivery review, current identity, GitHub/Teams/source/hold evidence, cohorts, and drills remain open; no role or ACL changes. |
| 2026-09-15 | implemented | Correction: actual isolated membership execution, current HIL, exact preparation, same target lock, independent observation, atomic post-release closure, and fresh `recovery_of` inverse are source-connected. Only the legacy Core adapter always refuses enforce; source/configuration rules stay venue-independent, local authority cutover stays forbidden, and shadow never mutates. | `current change`; [runtime](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_runtime.rs), [executor](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/isolated-executor/src/migrated/human_access.rs), [inverse](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_recovery.rs), [closure](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/human_access_closure.rs); [execution checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint):132 focused and separate21 real-SQL/fixed-agent passes, overlapping and not summed; provider HTTP and Owner observations synthetic. | Original five-minute Owner HIL, existing role/action policy and kill/degradation/promotion checks remain mandatory. Var freshly approves inverse, Vidar proposes/finishes, Thor dispatches, Core stays degraded; no `ALREADY_APPLIED` inverse or unknown retry. #458 stays open for live credentials/permissions/effects/drills/promotion; readiness remains shadow/not ready and final integrated/static/delivery checks remain pending. |
| 2026-09-15 | implemented | Completed 12 distinct final integrated source critique rounds after remaining implementation, with no unresolved confirmed Medium/High source finding. | `current change`; [FI-01 through FI-12](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation); recorded selections overlap and are not summed. | Translation SHA refresh, canonical generation, local hooks, publication/CI, full UI/assistive evidence, and live operational criteria remain pending; #458 stays open and readiness stays shadow/not ready. |

The dated corrections distinguish source completion from release readiness; earlier rows remain
unchanged historical evidence rather than current gap lists.

### Remaining work

- [x] Compose an idempotent handover-artifact-to-`RemediationPrPublisher` path and pass a focused test proving that retries reuse one draft PR for `config/agent-stewardship.yaml`.
- [x] Bind `StewardshipGovernanceService` into production composition so a stored handover draft reaches the configured GitOps publisher, validate tracked YAML independently of runtime identity overrides, and store the returned PR reference and replay flag in a content-addressed receipt.
- [ ] Retain a governed deployment receipt proving one stored handover draft opens one review-only PR and a restart reuses that PR without a second Saga audit.
- [x] Validate merged stewardship YAML through the resolver, calculate affected owners, bind assignment proposal digests, and pass focused tests proving Saga audit, replay-stable IAM-request publication, and recipient notification.
- [x] Implement the scheduled identity-health monitor and retain tests proving transition-only audit, revision-matched successful observations, expiry, Graph-failure preservation, and read-only projection behavior under `stewardship_health:current` and `stewardship_health:last_success`.
- [x] Bind a refreshable GitHub App installation-token provider to Core and document ingestion, prove concurrent refresh and expiry recovery, and retain only the App private-key reference in Key Vault.
- [x] Retain a deployment receipt and operational drill showing real startup bindings, one guided proposal and reviewed merge, notification delivery, audit closure, and stale-to-clean identity recovery before raising any row to `validated`. Completed in the 2026-11-04 transition above (#2128, receipt `5058fa218ca4f69fc137317933cc9afb5887a6232b92b4edbc615fcd4b3e393a`).
- [x] **Source work H10:** [Scoped requests](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/scoped_duty_requests.rs) and [the actual Console workspace](../../../console/src/routes/scoped-duty-workspace.tsx) implement exact group/schedule subjects, current scope/effective intervals, static fallback, reviewed supersession, and projection. The recorded95 unit/6 Playwright checks are bounded synthetic evidence.
- [x] **Handover source scope:** Complete the [source checklist](human-agent-assignment-implementation-plan.md#current-change-evidence-and-remaining-scope) with [Core bindings](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/core_handover.rs), [semantic retention](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/pipeline/distill/handover_retention.rs), and [execution binding](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_runtime.rs), supported by the retained checkpoints rather than readiness output.
- [x] **Final source critique:** Complete 12 distinct integrated rounds after remaining source implementation; [FI-01 through FI-12](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation) leave no unresolved confirmed Medium/High source finding.
- [x] **#946 publication evidence:** Reviewed EN/KO, generation, normal hooks and protected #1014 delivery completed with successful exact-head and post-merge CI. #1017 tracks its own follow-up delivery.
- [x] **Local UI evidence:** [#1017](../../internals/handover-ui-evidence-20260915.md) records 28 distinct synthetic browser scenarios, 127 unit checks, ten focused plus ten final critiques and every rubric ID; real assistive-technology output remains unmeasured.
- [x] **Authenticated Console activation:** Add an Owner-only Operator route and Console control that submit a typed, idempotent activation request for one `stewardship_revision_candidate:*` record. Core must enforce requester and reviewer separation under the active approval profile and then call `activate_console_stewardship_candidate`; a focused route test and a Core consumer test prove duplicate delivery changes nothing.
- [ ] **Human and operational evidence:** Retain real screen-reader announcements and separately governed #458/Teams/document/deployment/cohort/drill receipts through the [current standalone path](../deployment/installable-deployment-cli.md). Source review grants no full WCAG/UI score, operational acceptance or promotion.

The grounded T2 `HandoverInterpreter` remains an optional deployment binding. The deterministic
extractor and exact Graph resolution work without it, and the default interpreter holds for review
instead of guessing.

## Lifecycle contracts

### Production startup

The Operator API loads the ownership map before route construction. The same environment mapping used
by the production factory is passed into the resolver, so deployment overrides and
`FDAI_STEWARDSHIP_REQUIRE_BINDINGS` cannot diverge from the process that serves the projection.

A deployment with `enable_operator_api=true` supplies:

- at least one real maintainer OID, with two recommended;
- an accountable binding for each non-autonomous pantheon agent;
- `FDAI_IAM_DIRECTORY_PROVIDER=entra` for scheduled liveness checks;
- a liveness interval of at least 60 seconds.

Terraform checks completeness before apply. The resolver accepts schema v1 during migration and
v2 for new maps. It enforces distinct real maintainers and steward subjects, UUID-shaped
personal-channel keys, exact environment-token shape, forbidden-role absence, placeholder policy,
agent parity, responsibility and duty values, autonomous reasons, and v2 primary plus distinct
backup/escalation coverage at startup. Version 1 stays operational but surfaces derived-duty and
missing-backup findings.

### Scheduled identity health

`StewardshipIdentityHealthWorker` adapts the production human directory to the core `IdentityDirectory`
protocol. It checks maintainer and user-steward OIDs off the hot path.

The monitor stores a revisioned transition snapshot under `stewardship_health:current`:

- the current stale findings;
- the transition timestamp;
- a monotonically increasing revision;
- a deterministic fingerprint used by the audit correlation.

Every successful sweep also replaces `stewardship_health:last_success` with the observation time,
expiry time, and matching transition revision. An unchanged result refreshes only this successful
observation and creates no audit record. A clean-to-stale or stale-to-clean transition atomically
updates the transition snapshot and appends `stewardship.identity_health_transition`. A
Graph failure logs only the error type and retries at the next interval; it does not refresh the
heartbeat, mark every identity stale, or stop the control loop. The first sweep starts in a named
Core background task, so Graph latency never delays Operator API startup. The Operator API merges stale
findings only when both snapshots are valid, their revisions match, and the heartbeat has not
expired. Missing, malformed, mismatched, or expired health renders
`identity_health.status=unavailable` without hiding the base map.

### Draft PR creation

After the ingestion worker stores a `HandoverDraftArtifact`, the optional
`StewardshipGovernanceService` validates the rendered YAML through the same core resolver and
publishes a draft PR through `RemediationPrPublisher`.

The Handover console form emits one explicit structured line per assignment using the canonical
agent name, responsibility, subject kind, and identity display name or email. The deterministic
extractor accepts only one of the fixed 15 agent names. After publication, the artifact stores the
PR reference, URL, and replay flag so the authenticated submitter can open the same idempotent
proposal returned by a retry.

Slack and Teams can enter the same path only through an exact `/handover` attachment directive and
the Contributor role floor. See [conversation-attachments.md](conversation-attachments.md).

The PR candidate is an additive overlay on the current validated map. Grounded mappings add or
retag subjects, while existing owners, maintainers, channels, and thresholds remain intact. The
service never turns an unmapped draft agent autonomous or removes an owner automatically. A human
must make any removal explicitly in the reviewed PR.

The proposal contract is fixed:

| Field | Value |
|-------|-------|
| Target path | `config/agent-stewardship.yaml` |
| Mode | `shadow` |
| Labels | `shadow`, `governance`, `stewardship` |
| Idempotency key | `handover:<upload_id>` |
| Rollback | Revert the merged configuration commit |
| Actor | Authenticated upload-session `actor_id` |

The publisher probes the Git host for an existing branch before writing. After publish, the service
atomically claims durable proposal state and appends `stewardship.change.requested`. Only the first
claim sends the operational notification. If the process stops after remote PR creation but before
the local claim, a retry finds the existing PR and repairs the missing local state without opening a
duplicate. After local state exists, the service resolves the receipt by correlation id before any
remote call, so reprocessing cannot open another PR even after the first PR is closed.

Approved human-assignment grant cases use the same publisher with a stricter input gate. Only
`scope:platform` duties are representable in this global map, and the rendered candidate must
provide complete schema-v2 primary plus backup/escalation coverage for every non-autonomous agent.
The proposal state binds assignment case id, PR ref, and canonical candidate digest. A signed merge
records the case's ownership effect only when the merged digest matches that proposal; a partial
map or mismatched merge remains held and cannot start IAM apply. After the matching receipt is
stored, the governance service publishes one idempotent `human.assignment.iam_apply_requested`
origin into typed ingress. The ingestion gateway receives no Graph write identity.
Its storage, Event Hubs, model, and stewardship adapters use the same exact attached
`FDAI_MI_CLIENT_ID`; none may resolve an ambient or system-assigned principal.

Removal uses a new `revocation` intent with request and result transport `1.1.0`, pinned original
and replacement revisions, and fresh independent removal review. The grant's old approval cannot
authorize it. Before effects, Core places a durable CAS hold on the original case without changing
the map. The order is `approved -> iam_applying -> iam_revoked -> ownership_pr_open -> revoked`.
Only an independently recorded IAM removal receipt and sealed review allow the review-only old-duty
PR. Rendering rereads the exact old duty, pinned active replacements, and their current map entries,
preserving unrelated agents, maintainers, channels, and roles. Exact signed merge closes the old
hold without another grant request. The current source path includes isolated execution, exact
current approval, target locking, independent effects, and atomic closure. Real SQL and fixed-agent
checks use synthetic provider/Owner observations; live effects, permissions, drills, and promotion
under open #458 remain separate evidence.

### Scoped ownership review

H10 uses separate ownership-only scoped-duty cases, not personal IAM assignments or edits to the
global v2 map. Current group/schedule expansion, exact scope and effective dates, static fallback,
two independent Owners, immutable artifacts, and current human-merge observation determine the
expiring scoped projection. The actual `/agent-oversight/mapping-reviews` workspace uses six
existing APIs; HTTP202 stays `awaiting_core` until manual GET. Reviewed supersession cannot revive
old duties during an outage. 95 unit and 6 actual-route/component Playwright checks are recorded,
not full WCAG/rubric or live-scope proof. No group declaration grants IAM, a role, or document ACL.

### Governed membership and recovery

The [execution plan](human-agent-assignment-implementation-plan.md#package-5---governed-entra-membership-apply)
binds the shared SDK and immutable Core material to a dedicated isolated Graph writer. Core has no
mutation identity. Var retains the original five-minute HIL window and one current eligible Owner
for Reader/Contributor access or two distinct current eligible Owners for Approver/Owner access,
excluding requester/target and applying existing role/ActionType approval policy. Original case
reviews are not execution approval. Muninn's preparation advances `r -> r+1` while approved
`expected_revision=r`, Action bytes, and expiry remain unchanged.

Thor alone dispatches through all seven shared safeguards and the same normalized subject/group
lock in either direction. Current kill/degradation, approval, source, and promotion checks remain
mandatory. Durable Executor intent/pre-state/result is not independent success: Heimdall observes,
Forseti judges, Saga seals, and shared atomic post-release closure precedes the Core case effect.
Fresh `recovery_of` reuses existing ActionTypes and binds exact owned pre-state/current lineage.
Vidar proposes and finishes on owned topics, Var requires new approval and the existing whitelist,
and Thor alone dispatches. Independently observed inverse closure leaves Core `degraded`, not
restored to duty or goal authority. No `ALREADY_APPLIED` inverse, unknown mutation retry, or
reference-only rollback success is permitted. The legacy Core adapter still refuses enforce;
isolated enforce needs separate promotion. Same source/configuration rules apply across venues,
local authority cutover is forbidden, and shadow performs no mutation.

### Read-only handover readiness

The existing bounded reconciliation worker also records sampled counts, total, invalid count,
partial-scan status, alert observations, source gaps, and external blockers. The mean effect-receipt
interval uses only cases with two effects and is `null` when none qualify; it is not a complete
population or whole-product latency claim. Invalid rows remain visible in the counts.

Owner-only `GET /handover/readiness` reads that report for ten minutes. Expired, future-dated, or
malformed reports are unavailable. Every report remains `shadow` and not operationally ready.
Reporting dispatches no alerts, makes no provider checks, writes no recovery action, and performs
no promotion. `source_gaps=[]` now reflects completed bounded source requirements, not a green
release decision; `operationally_ready=false` and external blockers remain. Mimir's connected
private-package retention likewise establishes neither deployed source policy nor permission to
erase content when legal hold or source availability is unknown.
Neither this report nor actual SQL role tests verify live directory, cohort, or document-source
state in a deployment; see the [current-change boundary](human-agent-assignment-implementation-plan.md#current-change-evidence-and-remaining-scope).

### Merge observation

The ingestion gateway registers `POST /ingestion/webhooks/github/stewardship` only when governance
is enabled. The route accepts at most 1 MiB and uses HMAC authentication instead of the console
Entra flow.

The adapter performs these checks in order:

1. Compare `X-Hub-Signature-256` in constant time.
2. Require a `pull_request` delivery id and the configured `owner/repository`.
3. Require `action=closed`, `merged=true`, a PR number, and a merge commit SHA.
4. Query up to 3000 changed files in bounded 100-file pages and require
  `config/agent-stewardship.yaml`.
5. Fetch that file again at the merge commit and decode GitHub's whitespace-wrapped base64 UTF-8
  content.
6. Validate the merged map and compute affected agents from the old and new maps.
7. Claim `stewardship_governance:merge:<delivery_id>` with its append-only merge audit.
8. Notify the affected owners from the merged map plus the FDAI maintainers.

GitHub login is recorded as a provider-qualified audit identity such as `github:<login>`; it is not
misrepresented as an Entra OID. Duplicate deliveries return success without a second audit or
notification.

## Affected-owner calculation

The diff is deterministic:

- a changed agent block affects only that agent;
- changed maintainers, personal channels, escalation timeout, or coverage threshold affect all 15
  agents because those values can change every escalation chain;
- workflow documents continue to use recursive pantheon-name extraction;
- unknown agent names never reach diffing because the resolver rejects them first.

Requested notifications use the currently active map. Merge notifications use the merged map so the
new accountable owners receive the handover result.

## Deployment configuration

Set `enable_stewardship_governance=true` only after document ingestion and the Operator API are enabled.
ChatOps is optional in Console-governed mode, where the Console is the review surface and the merge-effects
notification records `no_eligible_channels` when no messenger is configured; it stays required when a
GitOps target is selected. A source AKS installation needs no separate option: when the Console, the Operator API with enterprise identity bindings, and document ingestion are all selected, the deployment sets `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED=true` on Core together with `FDAI_MAINTAINERS` and the `FDAI_STEWARD_<AGENT>` bindings, and introduces no GitHub credential. Console-governed mode belongs to the enterprise-identity add-on, so Core starts it without the governed-execution add-on; the GitOps mode publishes a pull request and still requires governed execution. Terraform requires the following deployment-owned values:

| Input | Runtime binding | Storage |
|-------|-----------------|---------|
| `stewardship_maintainers` | `FDAI_MAINTAINERS` | non-secret environment configuration |
| `stewardship_agent_bindings` | `FDAI_STEWARD_<AGENT>` | non-secret environment configuration |
| `gitops_owner`, `gitops_repo` | `FDAI_GITOPS_OWNER`, `FDAI_GITOPS_REPO` | non-secret environment configuration |
| `github_app_client_id`, `github_app_installation_id` | `FDAI_GITHUB_APP_CLIENT_ID`, `FDAI_GITHUB_APP_INSTALLATION_ID` | non-secret environment configuration |
| `github_app_private_key` | `FDAI_GITHUB_APP_PRIVATE_KEY` | Key Vault reference only |
| `gitops_token` | `FDAI_GITOPS_TOKEN` | Key Vault reference only; bounded compatibility path |
| governance worker control | `FDAI_STEWARDSHIP_GOVERNANCE_ENABLED`, `FDAI_STEWARDSHIP_GOVERNANCE_INTERVAL_SECONDS`, `FDAI_STEWARDSHIP_GOVERNANCE_BATCH_LIMIT` | non-secret environment configuration |
| durable governance receipts | `FDAI_STATE_STORE_DSN` | Key Vault reference only |
| `github_webhook_secret` | `FDAI_GITHUB_WEBHOOK_SECRET` | Key Vault reference only |
| `chatops_webhook_url` | `FDAI_CHATOPS_WEBHOOK_URL` | Key Vault reference only |

The GitHub App should have only repository content, pull-request, metadata, and issue-label
permissions needed by the adapters. Core and document ingestion mint repository-scoped installation
tokens from the Key Vault-backed App private key. The provider signs a short-lived RS256 App JWT,
serializes concurrent refresh, caches no token past its verified expiry, and refreshes before the
one-hour installation lease closes. No token or JWT is logged. A static `gitops_token` is accepted
only as a mutually exclusive compatibility input. Configure the GitHub webhook for pull-request
events and point it to the published ingestion gateway route.

Supply reviewed activation, repository/App bindings and protected secret references through the
selected standalone deployment's private configuration. `fdaictl provision azure` coordinates
exact-plan human approval and the dedicated managed-host identity; GitHub Actions is not a tenant
plan/apply transport. The historical workflow variables in earlier evidence do not configure a
current deployment. Keep governance disabled until current App, signed-webhook and independently
approved channel prerequisites are verified. Do not substitute a static personal token or put
secret values in chat, CLI arguments, source control or public issue evidence.

## Failure and recovery

| Failure | Behavior | Recovery |
|---------|----------|----------|
| Placeholder or missing owner | Terraform plan or process startup fails | Supply real deployment bindings and restart. |
| Graph unavailable | Current ownership remains usable; no synthetic stale result | Retry on the next monitor interval. |
| GitHub publish interrupted | Worker retry uses the same upload id | Existing PR is recovered by remote idempotency probe. |
| Notification delivery fails | Router tries fallbacks, then persists a HIL escalation | Repair the channel and replay from audit evidence. |
| Invalid webhook signature | Request is rejected before GitHub I/O | Correct the GitHub webhook secret. |
| GitHub App token mint or refresh failure | Draft publication and merge re-read fail closed without a write or success receipt | Repair the App installation or private-key binding and retry with the same idempotency key. |
| Unrelated PR merge | Delivery is acknowledged without state change | No action required. |
| Duplicate merge delivery | Durable claim returns no change | No duplicate audit or notification is emitted. |

## Verification

Run the focused ownership gates before deployment:

```bash
bash scripts/governance/check-stewardship.sh
uv run pytest services/core-control-plane/tests/core/stewardship services/core-control-plane/tests/delivery/stewardship \
  services/core-control-plane/tests/delivery/ingestion_gateway/test_handover.py -q --no-cov
terraform -chdir=infra validate
```

After a separately authorized deployment, verify these observations within the selected drill's
scope and deadlines. Use the [evidence protocol](../../user-guide/guides/validate-ownership-handover.md)
for current identities, exact approvals, inverse/restart/outage drills and independent cohorts:

1. `GET /stewardship` returns 15 agents and the expected coverage findings.
2. `stewardship_health:current` exists and `stewardship_health:last_success` has the same revision
  with an unexpired `expires_at`.
3. A synthetic handover upload creates one draft PR and one request audit.
4. Reprocessing the upload returns the same PR reference.
5. Merging a reviewed test change produces one merge audit and one operational notification.
6. Re-delivering the same GitHub delivery id produces no second record.
7. An approved bounded real token-refresh observation retains renewal and concurrent-lease
  evidence without credential values. Injected-clock checks prove only local provider mechanics;
  never change a deployment clock or claim a synthetic refresh is a live observation.

## Related docs

| To learn about | Read |
|----------------|------|
| Remaining speech and operational evidence | [Validation guide](../../user-guide/guides/validate-ownership-handover.md) |
| Ownership schema and handover concepts | [agent-stewardship-and-handover.md](agent-stewardship-and-handover.md) |
| Notification routes and fallback | [channels-and-notifications.md](channels-and-notifications.md) |
| Human authorization | [user-rbac-and-identity.md](user-rbac-and-identity.md) |
| Azure deployment inputs | [../deployment/deploy-and-onboard.md](../deployment/deploy-and-onboard.md) |
