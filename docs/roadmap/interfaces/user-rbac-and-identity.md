---
title: User RBAC and Entra Identity
---
# User RBAC and Entra Identity

How **human users** authenticate, are authorized, and are audited when the enterprise-identity add-on is selected for the Console, ChatOps, or catalog-as-code repository. The headless observation-first default creates no Entra app, FDAI role group, Graph permission, or human approval dependency. This file is authoritative for the optional human identity model; non-human identities remain governed by [security-and-identity.md](../architecture/security-and-identity.md) and [deploy-and-onboard.md](../deployment/deploy-and-onboard.md). Reader-authorized self-health may expose typed `model_provider_scope` evidence with independently pinned model-role registration, separate from the unchanged global snapshot. A sub-adapter observation cannot make aggregate adapter health Healthy. Such provider observations grant no human role, approval, quorum, executor identity, or operational acceptance; physical wheel/import checks establish packaging only.

Native comparison-window rates are Reader-visible process telemetry, not policy-administrator
assignment, standing authority, approval or promotion evidence. Unknown or fake producer state
cannot supply a human permission or clear an execution safeguard.

It resolves the P0 blocker "final identity mapping (external IdP ↔ Entra ↔ Managed Identity)" from [security-and-identity.md#open-decisions](../architecture/security-and-identity.md#open-decisions) for the *human* side; the executor-side mapping stays as declared there.

> RBAC (this file) answers *what a human may operate*. A separate, independently resolved axis, [agent-stewardship-and-handover.md](agent-stewardship-and-handover.md),
> answers *who owns each of the 15 agents* now that FDAI runs the work (accountability + escalation + handover). A person is typically in both; being a steward grants no RBAC capability by itself. A separately reviewed [human report line](human-report-lines-and-approval-routing.md) can nominate the nearest manager, but that person must still satisfy current RBAC and ActionType policy. Authenticated Settings catalog reads use a separate bounded model-configuration reader; discovering a deployed model grants no model-selection, provisioning, assignment, or execution authority.
> Local and deployed conversation assembly use the `iam_composition` module to bind optional read-only relationship adapters from existing ownership, directory, and assignment ports while preserving injected resolvers. Construction performs no reads or writes. A proof binds the authenticated human, fixed target agent, source revision, and at most five minutes; Core rechecks identity and time before using an identity-free prompt profile. Missing, stale, ambiguous, or mismatched evidence remains unknown and never changes RBAC, approval, or executor identity. The same facade re-exports the original `AssignmentNoticeBridge` and `build_assignment_notice_bridge` objects alongside `HilDecisionOutboxBridge`, without wrappers. This groups assignment and HIL transport imports only; decision authentication and authorization, Core-only assignment-case writes, and executor identity remain unchanged.

> Customer-agnostic: all group names, app registration names, and GUIDs below are **placeholders**; a fork supplies the real values via config
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## Implementation status
### Implementation scope
| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Verified conversation relationship context | implemented | `adaptive_relationship.py`; `dialogue_relationship.py`; focused SDK, Operator, Core, and prompt tests | Default local and deployed composition use the same server-only principal/target/expiry admission. The relationship informs a fixed-role response but grants no permission. |
| Human and workload identity separation for activity observation | implemented | `fdai_operator_service/activity_projection.py`; `test_activity_projection.py`; the authenticated observation contract in this document | Durable current-state activity carries only a hashed correlation reference, while the Reader bearer gate and the relay workload credential remain separate and no activity row gains executor authority. |
| Break-Glass activation request boundary | implemented | `services/operator-service/src/fdai_operator_service/families/iam/break_glass.py`; `capabilities.py`; `services/operator-service/tests/test_operator_break_glass_activation.py` | `POST /system/break-glass/activation` requires the BreakGlass-only `activate-break-glass` capability, a non-empty incident id and reason, and a future offset-aware expiry inside a bounded maximum. It records an audit-only projection and grants no HIL approval or executor identity. The durable activation store, TTL enforcement, and sign-in alerting remain deployment work. |
| Global kill-switch request identity | implemented | `fdai_service_contracts.kill_switch`; `families/iam/governance.py`; `agents/_framework/var_kill_switch.py`; focused service-contract, Operator IAM, Var, runtime, and Pantheon layout tests | Owner and BreakGlass requests require fresh human authentication, a signed exact request receipt, stable idempotency, and Var-owned replay validation before the Core state and audit transaction. HTTP `202` is publication acceptance, not effect verification. A retained deployment cycle and independent state readback remain open. |
| Human approval callback identity | implemented | `families/iam/hil_callback.py`; `hil_callback_authority.py`; `hil_decision_outbox.py`; `postgres_iam.py`; focused callback, persistence, Kafka, workflow, and canary tests | Teams requires an API-audience OBO token issued to the configured bot, exact provider-to-Entra mapping, and the separately configured group-connected team and channel. Slack uses a separate browser handoff. Callback decisions recover proposal-first persistence and publish through the durable Operator outbox. BreakGlass never contributes Human approval authority. |
| Slack signed actor handoff | implemented | `families/iam/slack_handoff.py`; `slack_adapter.py`; `test_slack_hil_interactivity.py`; focused Operator/Console and synthetic desktop checks | Action-bound Slack buttons carry only approval identity. A signed click mints a five-minute digest-only, one-use handoff. Decision requires a signed Entra API-token `auth_time` after the click, current mapping and park, current role, and no-self-approval. Missing claims fail closed. Live Slack/Entra and real PostgreSQL nonce-race evidence remain open. |
| Optional tenant-local Entra bootstrap declarations | implemented | `packages/deployment-cli/src/fdai_deployment_cli/entra_bootstrap.py`; `scripts/deployment/azure/genesis_entra.py`; focused bootstrap and repository-configuration tests (`50 passed`) | Only the explicit enterprise-identity add-on creates and reads back the API, SPA, approval-bot, service principals, five role groups, roles, scope bindings, the raw `policy-admin` App Role, and the `auth_time` optional access-token claim request. The default skips this stage. After #1541 merges, #335 closes as `not_planned`/superseded without claiming any enterprise criteria completed. |
| Local Browser Entra session resilience | implemented | `console/src/auth-session.ts`; `console/src/auth.ts`; `console/src/console-data-mode.ts`; focused Console auth and data-mode tests and typecheck | MSAL Browser v4 uses encrypted `localStorage` only on loopback origins and keeps deployed origins on `sessionStorage`. The account returned by a redirect becomes MSAL's active account; a reload restores that exact cached identity by stable account ids rather than array order. One cached account remains a fallback, while multiple cached accounts without an active selection require the account picker. Sign-out clears the active selection before redirect. One coalesced refresh runs at startup, every 30 minutes, and after focus, visibility, or network recovery. |
| Notification integration configuration and diagnostics | implemented | `teams_workflow_binding.py`; `teams_workflow_diagnostics.py`; `families/iam/{capabilities,settings,manifest}.py`; focused binding, diagnostic, and IAM-family tests | Owner can save and test the Teams endpoint. Contributor, Approver, and Owner receive only secret-free binding version and time metadata through a no-store response; the endpoint value never returns to the browser. When no binding store is deployed, the ordinary metadata read returns `visible: true`, `configured: false`, and `storage_available: false` instead of an HTTP failure; secret reveal and writes remain unavailable. Reader and BreakGlass receive `visible: false`. Slack remains a transient test. Every Teams save, test, and metadata-read audit record omits the URL. |
| Per-user Cost Governance access | implemented | `CostAccessGrant`; `CostDisclosureCeiling`; Cost Governance Operator routes and focused tests | The reader selects the latest matching principal, purpose, and scope grant before applying time checks and the deployment disclosure ceiling. The server applies `hidden`, `aggregate`, `masked`, or `detailed` disclosure before serialization; the grant cannot enable the package or promote an action. |
| IAM administration diagnostics and request projection | implemented | `entra_directory.py`; `families/iam/iam_routes.py`; `postgres_iam.py`; `console/src/routes/settings-iam*`; `console/tests/e2e/settings-{iam,overlay,production-controls}.spec.ts`; focused Operator, Console, and Browser tests | The Console distinguishes FDAI Owner from tenant administration, renders the primary verified projection before Owner-only Graph reads finish, and projects durable request and review proposals without claiming that approval changed membership. A successful roster read is coalesced and cached for 30 seconds only within the authenticated API client; roles, capabilities, failures, and shared HTTP storage are not cached. |
| Independently reviewed revocation intent | implemented | [Revocation intent](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/revocation_intent.rs); [recorded execution checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint) | Request/result `1.1.0` pin original and replacement revisions. Fresh removal review, an original CAS hold, independent IAM removal, and a review-only old-duty PR remain separate effects. Core has no mutation fallback; the isolated path still requires current approval, safeguards, and independent promotion. |
| Core and Operator handover authorization and budget | implemented | [Acceptance](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/iam/handover_acceptance.rs); [session budget](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/iam/handover_session_budget.rs); [Core binding](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/core_handover.rs); [recorded Core evidence](../../internals/handover-lifecycle-hardening-20260914.md#core-source-and-retrieval-critique-checkpoint) | Six slots, independent review, durable subject-wide limits, and current Core goal/reviewer/admission/retrieval bindings are implemented. Reader backups require current observed role-group membership matching exact document ACL; private metadata, duty labels, or an App Role alone never supply missing group proof. |
| Scoped ownership review and H10 UI | implemented | [Scoped runtime](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/scoped_duties.rs); [Console workspace](../../../console/src/routes/scoped-duty-workspace.tsx); [recorded H10 UI evidence](../../internals/handover-lifecycle-hardening-20260914.md#h10-console-implementation-and-focused-critique-evidence): 95 unit tests and 6 Playwright scenarios | Owner-only user/group/schedule duties, exact scope, UTC windows, static fallback, review, merge observation, and supersession are connected. HTTP 202 remains awaiting Core. Desktop/mobile, account-reset, and contrast evidence is synthetic actual-route evidence, not complete WCAG/rubric or live certification. |
| Isolated human-access dispatch and inverse | implemented | [Runtime binding](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_runtime.rs); [isolated executor](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/isolated-executor/src/migrated/human_access.rs); [recorded execution evidence](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint): 132 owning tests and a separate overlapping 21-test actual SQL/fixed-agent selection | Original Action/material/HIL, unchanged approved revision, exact preparation, current approval policy/kill/health, dedicated identity, seven safeguards, and operation-independent membership lock gate Thor. Independent Heimdall evidence and shared closure precede effects. Vidar's fresh approved inverse retains original ownership, current demand, and target generation; no old approval or role authority is copied. |
| Restricted source observation and readiness reads | implemented | [Core admission reader](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_handover_admission.rs); [readiness model](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/readiness.rs); recorded actual SQL and focused evidence above | Restricted source/ACL/search functions grant no raw document-table `SELECT`. Readiness now has empty `source_gaps` but retains external blockers, ten-minute expiry, `shadow`, and `operationally_ready=false`. No live deployment, mutation authority, or whole-task validation is implied. |
### Implementation history
| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-10 | implemented | Made an absent Teams Workflow binding store a successful secret-free configuration read instead of a `503`. The endpoint explicitly reports unconfigured and unavailable storage, while reveal and write paths remain fail-closed. | `current change`; `families/iam/settings.py`; focused Operator IAM-family test. | A real Teams Workflow store and provider binding still require deployment-owned configuration. |
| 2026-11-03 | implemented | Kept Settings management controls and supplemental reads bound to server-owned capabilities; separated request references/approval from observed directory roles and membership effects. Model-settings save readback preserves admitted capabilities without changing role grants or authorization defaults. | `current change`; #2893; 85 focused Operator catalog/IAM tests and production IAM failure/retry/filter scenarios passed; Settings inventory records I01-I12. | Actual tenant membership changes and broader identity recertification remain separate; no live identity mutation was performed. |
| 2026-11-02 | implemented | Unified Calm Slate visual hierarchy in `/approvals` (`hil-queue.tsx`, `styles.css`): replaced the `1px` border-background facts grid with shaded Calm Slate fact tiles (`var(--cs-shade)`), replaced duplicate red expired badges and 5 green safeguard `StatusPill`s with quiet `.approval-safeguard-chip` and `.approval-expiry-age` chips, and fixed narrow-screen `.page-header` stacking without changing approval or execution authority. | `current change`; #2865; `console/src/routes/hil-queue.test.ts`, `console/tests/e2e/approvals-sample.spec.ts`; `npm --prefix console run typecheck` and `npm --prefix console run build`. | Live Slack/Entra and real PostgreSQL nonce-race evidence remain tracked below. |
| 2026-11-02 | implemented | Refined the Console `/approvals` (`hil-queue.tsx`, `slack-approval-handoff.tsx`, `i18n/approvals.{en,ko}.json`) UI/UX: added queue refresh, status/sort filter controls, localized ActionType/rollback/blast-radius labels, live TTL countdown badges, 7-safeguard posture strip, Calm Slate 1px-gap facts grid with `CopyButton`, step-chip reporting-line consent display, and structured Slack handoff header/form layout without changing approval or execution authority. | `current change`; `console/src/routes/hil-queue.test.ts`, `console/src/routes/report-lines.test.tsx`, `console/tests/e2e/approvals-sample.spec.ts`, `console/tests/e2e/report-lines.spec.ts`; `npm --prefix console run typecheck` and `npm --prefix console run build`. | Live Slack/Entra and real PostgreSQL nonce-race evidence remain tracked below. |
| 2026-10-20 | implemented | Preserved independent access-request review while making the additional reviewer note optional. The Console now disables self-review controls before submission and explains that another Owner must decide the request. | `current change`; #2311; focused Console, Operator IAM, and Core access-request tests. | Provider membership apply and independent effect verification remain outside the browser review boundary. |
| 2026-10-20 | implemented | Persisted the redirect-selected MSAL account as the active account and restored it by stable account ids. Multiple cached accounts without an active selection now require explicit selection instead of silently using the first account, and sign-out clears the selection before redirect. | `current change`; #2309; reproduced `moonchoi` to `admin` identity drift on full navigation; focused auth/session/account-menu tests and Console typecheck. | Retain one post-merge account-switch, full-navigation, and IAM principal/role readback with two cached accounts. |
| 2026-10-15 | implemented | Replaced the inert kill-switch proposal with a fresh-authenticated, signed Operator-to-Var command path. Var revalidates the exact actor, Owner or BreakGlass role, authentication time, request digest, producer, correlation, and replay fence before the existing revision-safe state and audit transaction. | `current change`; `fdai_service_contracts.kill_switch`; Operator IAM governance and composition; Var handler and runtime subscription; focused contract tests passed 2, Operator IAM tests passed 60, and Var/runtime/layout tests passed 96. | Deploy the exact revision, retain engage and disengage state readbacks plus no-execute evidence, and expose the authorized unified read surface. |
| 2026-09-29 | implemented | Refused every approval of a parked category-only denial except the development Owner's attested self-approval at the Console route, the Slack and Teams callback service, and the decision transaction, while any other authorized approver may still reject it. | `current change`; `families/iam/hil_callback_decision.py`, `families/iam/hil_development_approval.py`, `postgres_hil_decision.py`, and `projection_logic.py`; `services/operator-service/tests/test_hil_development_owner_only.py` passed. | Retain one live Owner run under [#1623](https://github.com/dotnetpower/fdai/issues/1623). |
| 2026-09-29 | implemented | Let the requesting development Owner reject a parked category-only denial at the Console route, the Slack and Teams callback service, and the decision transaction; a rejection grants nothing, and approvals keep every existing rule. | `current change`; `families/iam/hil_callback_decision.py`, `postgres_hil_decision.py`; `services/operator-service/tests/test_hil_development_owner_only.py` passed. | Retain one live Owner run under [#1623](https://github.com/dotnetpower/fdai/issues/1623). |
| 2026-09-27 | not-applicable | Corrected the recorded evidence date for the bounded Entra operation row below: the implementation and evidence occurred on 2026-09-27, while the original append-only row retained an incorrect session date. | PR #1492 and its exact-head CI/merge evidence. | The original row remains unchanged for append-only history; this correction changes no implementation state. |
| 2026-11-03 | implemented | Bound the standalone app/role mutation to an `aw-approvers` human and a separately authenticated exact managed-identity executor. Target-profile v2 selects a private mode-0700 Azure context, and claim plus receipt records preserve both principal digests without tenant identifiers. | `current change`; deployment CLI and Genesis identity-profile and operation tests; Ruff and strict package mypy. | Retain the approved controls, profile-bound executor context, provider consent, least-privilege denial probe, and secret-free live receipt under issue #335. |
| 2026-09-26 | implemented | Added the missing approval-bot registration and exact delegated API-scope binding to both protected Entra bootstrap paths, preserving unrelated permissions and private tenant references. | `current change`; deployment CLI and Genesis Entra bootstrap sources; focused bootstrap and repository-configuration tests (`50 passed`). | Retain the approved Conditional Access and Access Review profile, provider consent, least-privilege denial probe, and secret-free live receipt under issue #335. |
| 2026-09-26 | implemented | Connected outbound Slack A1 buttons to the signed, server-origin browser handoff without giving the browser actor, role, hash, or authority. | `current change`; `slack_adapter.py`, `test_slack_hil_interactivity.py`, and focused Operator/Console checks. | Retain a real Slack click, current mapping, signed post-click `auth_time`, PostgreSQL nonce race, and author confirmation for #943. |
| 2026-09-26 | in-progress | Added a signed Slack interaction and one-use actor/action handoff to the existing decision service; browser claims cannot select actor or authority. | `current change`; `slack_handoff.py`, `hil-queue.tsx`, focused IAM and Console checks. | Configure and prove signed Entra `auth_time` in the API token, retain authenticated browser and Slack click receipts, and confirm channel delivery before closing #943 criterion 3. |
| 2026-09-17 | implemented | Preserved the MSAL callback hash while restoring a persisted Sample preference, preventing route hydration from erasing the authorization code before token exchange. | `current change`; `console/src/app.tsx`; `console/src/console-data-mode.ts`; focused Vitest passed 3 cases; an actual loopback Browser login retained Sample mode and populated the account and token cache. | Retain a governed Browser receipt across a webview recreation or overnight suspension before claiming operational validation. |
| 2026-09-17 | implemented | Decoupled the primary Identity and access render from slower Owner-only roster and request reads, and added a 30-second authenticated-client memory cache that coalesces successful roster reads and evicts failures. | `current change`; `console/src/routes/settings-iam.tsx`; `console/src/api-iam-client.ts`; focused cache and delayed-response checks. | Live latency measurement with a shared authenticated Browser session remains separate; authorization and role decisions remain uncached. |
| 2026-09-15 | implemented | Aligned IAM tabs, directory search, role requests, and review controls with shared Console typography, primary and secondary roles, 44 px mobile targets, and visible keyboard focus without changing identity, capability, review, or executor contracts. | `current change`; issue #1085; `console/src/routes/settings-iam*`; `console/src/styles.css`; focused unit and browser checks included in the 96-unit and 35-Playwright Settings results. | No implementation work remains for the bounded IAM presentation change; deployed identity and effect evidence remain separate. |
| 2026-09-15 | implemented | Reconciled #946's completed protected delivery and hardened the existing handover UI without changing identity, role, review or executor contracts. Checklist operations now match each server-advertised capability; private client/goal state and late replies are fenced. | [PR #1014](https://github.com/dotnetpower/fdai/pull/1014): head `8c1d9977c`, squash `953a17de4`, exact-head CI `34925881557` and post-merge CI `34926168342` passed. `current change`; [#1017 UI record](../../internals/handover-ui-evidence-20260915.md): 28 distinct synthetic browser scenarios, 127 unit checks and TypeScript pass, ten focused plus ten final critiques. | Real screen-reader evidence remains `needs-human`; no final UI score. #458 retains current identity, source, provider, recovery, deployment and independent promotion evidence. |
| 2026-09-14 | implemented | Added current role-group-backed Reader review, strict document admission, exact Operator SQL role checks, and first/prior review revalidation. Corrected target-lock, isolated Executor binding, and IAM-effect ingress classification to unfinished source work. | `current change`; `test_handover_reviewer_groups.py`, `test_entra_directory.py`, and acceptance selection: 35 passed; real SQL lifecycle/reviewer selection: 48 passed. | Retain live group/ACL evidence separately. H10, alternate Core bindings, semantic compilation, urgency, and execution source wiring remain open; no IAM effect or promotion was enabled. |
| 2026-09-06 | implemented | Bound optional dialogue relationships to current ownership and directory evidence without exposing principal identifiers in system prompts or changing human/executor authority. | `current change`; relationship and prompt checks included in 653 passing focused Python checks. | Retain separately authorized live directory and model evidence. |
| 2026-09-01 | implemented | Repaired the Identity and access request contract, added explicit FDAI Owner and directory diagnostics, bound a read-only Graph directory for local and deployed credentials, and replaced misleading add-user copy with the actual request-review-apply-verify boundary. | `current change`; `entra_directory.py`; `postgres_iam.py`; `settings-iam*.tsx`; focused Operator, Console, catalog, and Playwright checks. | Retain a deployed Graph-read receipt and complete the separately promoted assignment-to-IAM apply workflow before claiming automatic membership changes. |
| 2026-09-01 | implemented | Added encrypted local and Key Vault-backed Teams Workflows endpoint persistence, plus an audited `view-integration-secrets` capability for Contributor, Approver, and Owner. Reader and BreakGlass receive no binding metadata. | `current change`; `teams_workflow_binding.py`; `teams_workflow_diagnostics.py`; `families/iam/{capabilities,settings,manifest}.py`; 53 focused Operator tests passed; Terraform validation passed. | Retain a deployed runtime receipt before claiming the Key Vault reveal path is validated. |
| 2026-08-28 | implemented | Corrected the frozen IAM-family manifest order to match the route factory after the Slack diagnostic route was added, restoring fail-closed Operator API startup without weakening route parity. | `current change`; `families/iam/manifest.py`; focused IAM-family manifest test passed. | No additional route-order work remains; deployed provider receipts remain separate. |
| 2026-08-29 | implemented | Added purpose- and scope-bound per-user Cost Governance access with server-side non-escalating disclosure. | `current change`; service contract, Operator route, migration, disclosure property, and no-query tests. | Retain an access-review and unauthorized-disclosure-free live campaign receipt. |
| 2026-08-28 | implemented | Added Owner-scoped one-time Teams Workflows and Slack incoming-webhook diagnostics with strict endpoint validation, idempotent request ids, bounded provider calls, and secret-free durable audit metadata. | `current change`; `settings.py`; `teams_workflow_diagnostics.py`; `slack_webhook_diagnostics.py`; focused diagnostic tests. | Retain deployed provider receipts separately before claiming operational validation. |
| 2026-08-13 | implemented | Adopted the implementation ledger without reconstructing earlier provenance and recorded the bounded identity carried by durable current-state activity. | Current source plus `test_activity_projection.py`; the focused persistence and projection suites passed. | Add the separately designed production Break-Glass activation boundary. |
| 2026-08-15 | implemented | Added the `POST /system/break-glass/activation` request boundary with a BreakGlass-only capability, incident id, reason, bounded future expiry, and an audit-only projection. | `current change`; `services/operator-service/src/fdai_operator_service/families/iam/break_glass.py`; `pytest services/operator-service/tests` (308 passed, 1 skipped). | Bind a durable activation store, TTL enforcement, and sign-in alerting in a deployment. |
| 2026-08-21 | implemented | Added a loopback-only durable MSAL cache and one lifecycle-owned proactive refresh loop without changing deployed token storage or API verification. | `current change`; `console/src/auth-session.ts`; `console/src/auth.ts`; `console/src/app.tsx`; focused auth tests passed 10 cases and Console typecheck passed. An unretained loopback Browser check restored a second tab with no MSAL `sessionStorage` entry and observed one successful startup refresh. | Retain a governed Browser receipt across a webview recreation or overnight suspension before claiming runtime validation. |
| 2026-08-31 | implemented | Replaced callback-supplied identity and roles with server-verified Entra authority for Teams and mapped Slack A1 decisions. Callback context, expiry, justification, no-self-approval, duplicate handling, first-timestamp audit idempotency, proposal-first recovery, and durable Kafka publication now fail closed. Teams audience comes from a separate group-connected team and channel rather than an RBAC group id. | `current change`; focused Operator IAM, PostgreSQL, Kafka, composition, workflow approval, and local canary checks. | Retain one governed deployed Teams OBO and broker-acceptance receipt without storing a token or tenant value. |
| 2026-09-14 | implemented | Hardened the bounded removal-intent, Operator goal acceptance/session, restricted source-read, and Owner-only readiness boundaries without enabling IAM execution. | `current change`; sources above; the main implementation session reported 451 passing focused task tests including actual SQL, plus 41 Console unit tests and an isolated four-width document-route scenario with keyboard disclosure, 200% text, and forced colors. | Alternate Core current admission/reviewer bindings, Reader-backup group ACL, and other named source gaps remain open; external provider, identity, GitHub App, IAM effect, lock, drill, Teams, document, deployment, and cohort evidence remains separate. |
| 2026-09-15 | implemented | Superseded the earlier missing Core admission/reviewer/retrieval, H10 UI, and isolated execution/target-lock/effect-ingress claims. Core constructs no mutation identity; fixed owners now bind original material and HIL, exact preparation, isolated dispatch, independent effect closure, and a fresh approved inverse that leaves the case degraded/supersedable. Readiness source gaps are empty, not operationally ready. | `current change`; sources above and [latest internal checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint): 132 execution tests and a separate 21-test actual loopback SQL/fixed-agent selection, overlapping rather than additive. Recorded H10 evidence is 95 unit tests and 6 actual-route/component Playwright scenarios; provider HTTP and Owner observations were synthetic. | New ActionTypes remain shadow-default and local authority cutover is prohibited. Live identity, Graph, GitHub, Teams, drills, cohorts, promotion, complete UI rubric/WCAG evidence, final integrated critiques, static/docs reconciliation, and delivery remain open; #458 is not completed. |
| 2026-09-15 | implemented | Completed 12 distinct final integrated critique rounds after remaining source implementation; no unresolved confirmed Medium/High source finding. | `current change`; [FI-01 through FI-12](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation), including 145 goal/revocation/replacement/Operator/Reader/catalog and 92 actual-SQL/fixed-agent/migration checks; overlapping, not summed. | Translation SHA refresh, canonical generation, local hooks, publication/CI, complete UI/assistive evidence, and live operational criteria remain pending. #458 stays open; no authority or promotion changes. |
| 2026-09-15 | implemented | Grouped assignment transport imports with the existing HIL bridge in the IAM composition facade, preserving the original class and factory objects without wrappers. | `current change`; [IAM facade](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/iam_composition.rs); [identity regression](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/tests/test_operator_service_full_composition.py); the main implementation session reported 98 Operator composition/full-composition passes, 1 unchanged optional PDF-extra skip, and 39 distinct composition imports. No checks were run for this documentation edit. | Decision authentication and authorization, Core-only case writes, roles, durable transport, and executor identity are unchanged. Translation SHA refresh and canonical generation remain pending for this edit; no live IAM, deployment, or promotion evidence is added. |
| 2026-10-08 | implemented | Required the Contributor or Owner role for `POST /code-security/scan-requests` at the Operator route and again in the scan worker; registrations and requests stay readable by every read role and grant no approval or execution authority. | `current change`; `families/operations/manifest.py`, `delivery/code_security_scan_requests.py`; `test_operator_operations_family.py` and `tests/delivery/test_code_security_scan_requests.py` passed. | None for this role contract; deployment of the worker is tracked in the [Code Security Scanning ledger](../../roadmap-implementation/operations/code-security-scanning.md). |
| 2026-10-08 | implemented | Required the Owner role for code-security repository registration changes at the Operator route and again in the worker. | `current change`; `families/operations/manifest.py`, `delivery/code_security_repository_changes.py`; `test_operator_operations_family.py` and `tests/delivery/test_code_security_scan_requests.py` passed. | None for this role contract. |

An exact HIL decision replay must preserve both the decision and the normalized approver identity. Reusing the same idempotency key from another approver is a conflict even when the decision matches.

### Remaining work
- [x] The production Break-Glass activation endpoint exists, requires an incident id, a reason, and a bounded future expiry, records the activation audit evidence, and grants no runtime HIL approval or executor identity, proven by `services/operator-service/tests/test_operator_break_glass_activation.py`.
- [ ] Bind a durable activation store, TTL enforcement, and sign-in alerting in a deployment, and retain one governed activation receipt.
- [ ] Retain one governed loopback Browser receipt across a webview recreation or overnight suspension without exposing cached authentication artifacts. A Conditional Access or MFA challenge remains an interactive authentication boundary.
- [x] Bind current Core goals, reviewer eligibility, admission, and standalone retrieval; the [Core checkpoint](../../internals/handover-lifecycle-hardening-20260914.md#core-source-and-retrieval-critique-checkpoint) records source and actual SQL evidence.
- [ ] Retain governed Reader-backup group ACL, current deployment identity, Graph/GitHub/Teams, inverse drills, document lifecycle, and independent promotion/cohort evidence under [#458](https://github.com/dotnetpower/fdai/issues/458) and its dependencies.
- [x] Complete #946 EN/KO review, generation, normal hooks and [PR #1014](https://github.com/dotnetpower/fdai/pull/1014) delivery; exact-head CI `34925881557` and post-merge CI `34926168342` passed.
- [x] Record all 50 rubric IDs and local keyboard, long/expanded, error/pending, operation and client/goal-isolation evidence in the [#1017 UI record](../../internals/handover-ui-evidence-20260915.md); source delivery is tracked by #1017 separately from #1014.
- [ ] Retain real EN/KO assistive-technology announcements with a declared browser/screen-reader pair before a full WCAG/UI-score claim; the rubric is `needs-human` and the [operational criteria](human-agent-assignment-implementation-plan.md#definition-of-complete) remain open.

## 1. Design Principles Recalled

Three safety principles govern this design; every choice below preserves them:

1. **No self-approval** - the requester of a governance change (PR author, HIL trigger)
   MUST NOT be the approver. Enforced by CI + GitHub CODEOWNERS, not by role separation.
2. **Approval ≠ execution** - humans author, review, and approve; only the executor Managed Identity executes.
3. **Console is non-privileged** - it may submit bounded requests but never receives executor
  identity or mutates resources. Draft catalog changes use GitHub App PRs
  ([console-operations.md](console-operations.md)).

The Operator Service serializes roles only after token verification and server-owned App Role resolution; browser payloads cannot widen them. Core rechecks principal-scoped purpose before reads, and broker command identity never grants executor authority.
Contracts accept only four ordinary roles and pinned topics, readiness requires the configured bridge workers, and transactional storage and replay bind every projection to its request, principal, and result digest. Assignment requests use an insert-only Operator receipt and the same fixed-agent review/seal chain locally and when deployed. Core-only case writes and exact command receipts prevent a displayed Operator approval from becoming assignment or IAM authority; independent Owner review excludes both requester and subject.

Settings uses authenticated server-projected management capabilities for supplemental reads and controls. Request references and approval are not verified directory membership or proof that a grant/revoke took effect.
Unavailable roster/request reads remain explicit rather than becoming authoritative empty lists. Model-settings save readback preserves the same admitted capabilities as GET; it grants no new role.

## 2. Role Model (4 tiers + Break-Glass)

Modeled on Azure RBAC (Reader / Contributor / Owner). Four everyday roles plus one
segregated break-glass group. Roles are **coarse-grained on purpose** - differentiation
comes from CI checks, CODEOWNERS paths, and app-level justification, not from adding
more roles.

| # | Role | Entra Security Group | Analog | May do |
|---|------|----------------------|--------|--------|
| 1 | **Reader** | `fdai-readers` | Azure Reader | View console: KPI dashboard, audit log, shadow results, HIL queue, and use Reader-floor conversational tools |
| 2 | **Contributor** | `fdai-contributors` | Azure Contributor | All of Reader + author draft PRs and start bounded background read investigations |
| 3 | **Approver** | `fdai-approvers` | (Reviewer) | All of Reader + review/approve governance PRs + approve runtime HIL requests + approve enforce promotions / exemptions / overrides (quorum applies to high-risk - see §5) |
| 4 | **Owner** | `fdai-owners` | Azure Owner | All of Approver + trigger kill-switch + manage runtime settings, environment model-binding drafts, and Entra group membership + apply infra IaC |
| - | **Break-Glass** | `fdai-break-glass` | (separate emergency account) | Console view, kill-switch, and emergency access-grant capabilities only. It has no runtime HIL approval capability and isn't an Owner superset. |

**Rules that keep the model safe without adding tiers**

- A user MAY belong to multiple groups (e.g. both Contributor and Approver), but the
  **no-self-approval** CI check still blocks them from approving their own PR. The check
  compares Entra OIDs on PR author trailer and reviewer, not group membership.
- **Break-Glass is NOT nested inside Owner**. It is a separately managed group; an Owner
  account is not authorized for break-glass actions unless also in `fdai-break-glass`. This
  bounds blast radius even if an Owner account is compromised.
- **Activation preserves verified entitlement**. Token resolution preserves the existing `BreakGlass` role for its global kill-switch and emergency-access capabilities. The Human approval capability map excludes `BreakGlass`, so this callback path cannot turn emergency entitlement into approval authority.
- **Current activation boundary.** `RoleResolver.activate_break_glass` is a pure activation
  primitive that validates an incident id and future expiry. `POST /system/break-glass/activation`
  is the request boundary in front of it: it requires the BreakGlass-only `activate-break-glass`
  capability, an incident id, a reason, and a bounded future expiry, and records an audit-only
  projection. It does not elevate the calling principal, so a BreakGlass token claim still grants
  no HIL approval eligibility. The persistent activation store and TTL-enforcement composition
  remain deployment work.
- **PIM is optional**. Upstream does not require it. A fork with Entra ID P2 MAY layer PIM
  on top of `fdai-approvers` / `fdai-owners` for just-in-time activation, but the default
  model works on P1.

## 3. Persona → Action Matrix

| Action | Reader | Contributor | Approver | Owner | Break-Glass |
|--------|:------:|:-----------:|:--------:|:-----:|:-----------:|
| View console | ✓ | ✓ | ✓ | ✓ | ✓ |
| Start an interactive read-only conversation | ✓ | ✓ | ✓ | ✓ | |
| Start bounded background read investigation | | ✓ | ✓ | ✓ | |
| Author rule / rule-set draft PR | | ✓ | ✓ | ✓ | |
| Author assignment / exemption / override draft PR | | ✓ | ✓ | ✓ | |
| Review + approve standard governance PR | | | ✓ | ✓ | |
| Approve `audit → deny / remediate` promotion (quorum) | | | ✓ | ✓ | |
| Approve exemption (time-boxed) | | | ✓ | ✓ | |
| Approve override (may be long-lived) | | | ✓ | ✓ | |
| Approve runtime HIL request | | | ✓ | ✓ | |
| Approve runtime HIL request (emergency) | | | | | |
| Trigger global kill-switch | | | | ✓ | ✓ |
| Grant emergency scoped access | | | | | ✓ |
| Manage bounded runtime settings | | | | ✓ | |
| Save or assess an environment T1/T2 binding draft | | | | ✓ | |
| Request a protected model-binding plan | | | | ✓ | |
| Manage `fdai-*` group membership | | | | ✓ | |
| Apply infra IaC (deployer) | | | | ✓ | |
| Hold the executor Managed Identity | (never) - the MI is non-human |||||

An interactive `chat.stream` turn is a Reader operation, not a bounded background read investigation. It may durably record the question and answer for replay, but it can invoke only tools at the caller's existing RBAC floor. It cannot submit a mutation proposal, start a background investigation, approve, or execute, and it never raises the principal's role. All other proposal and POST stream operations retain their documented role floor.

The production API exposes `POST /system/kill-switch` only when fresh authentication, signed
request receipts, and Event Bus publication are wired. Owner and externally activated Break-Glass
roles pass its capability check, but the current production auth composition has no BreakGlass
activation path, so Owner is the emergency caller reachable through normal token resolution.
Reader, Contributor, and Approver cannot call it. The request supplies `Idempotency-Key`,
`engaged`, and `reason`; it returns HTTP `202` after typed publication. Var then verifies the
signed request and atomically records the revisioned Core state with its audit entry. The endpoint
is not a console button, uses no executor identity, and its `202` response is not effect proof.

The deterministic-verifier rate shares the existing Reader-role `GET /operations/runtime-state`
projection. It exposes only a bounded aggregate, source identity and observation time, not candidate
or principal content. Health collection cannot raise a role or confer approval/execution authority.

The `manage-model-bindings` capability is also Owner-only. It permits revisioned policy drafts and
authority-free assessment or protected-plan requests, including the document OCR provider policy.
It does not grant Terraform apply, provider mutation, model invocation, approval, or executor
authority. Reader, Contributor, Approver, and BreakGlass roles cannot save the OCR policy or request
its plan. BreakGlass is not an Owner superset and does not inherit this capability.

Code-security review and remediation-pack views (`GET /code-security/reviews` and
`GET /code-security/packs`, plus `/repositories` and `/scan-requests`) are read-only for every read
role. Requesting a scan of a registered repository (`POST /code-security/scan-requests`) needs the
Contributor or Owner role; the scan worker rechecks that role and grants no approval or execution
authority. Registering, enabling, or disabling a repository (`POST /code-security/repositories`
or the `repo-register` CLI) needs the Owner role, and the worker rechecks it. A false-positive adjudication needs
an adjudicator other than the claimant unless the single-operator profile is explicitly selected,
and it is recorded with its approval reference.

## 4. Entra ID Artifacts

### 4.1 Target App Registrations

Three registrations, each with its own audience and permission surface. Splitting them
prevents an SPA-issued token from carrying backend management scopes.

> The protected tenant bootstrap creates the three generic registrations, service principals, five role groups, and API role assignments while tenant values, Conditional Access, Access Reviews, provider consent, Teams installation, and live token evidence remain private provider-hosted deployment inputs and steps.

| App Registration | Type | Audience | Notes |
|------------------|------|----------|-------|
| `fdai-console-spa` | SPA (PKCE, no secret) | requests `fdai-api` scopes | Console sign-in only |
| `fdai-api` | Web API | `api://<guid>` | Called by console + ChatOps backend; declares **App Roles** (§4.4) and validates the `roles` claim on every request |
| `fdai-approval-bot` | Bot (Azure Bot channel registration) | Teams SSO on-behalf-of `fdai-api` | Adaptive Card HIL approvals |

Redirect URIs, tenantId, and clientId are **fork-provided** and injected via config.

### 4.2 Security Groups (slots)

Upstream defines the slots; a fork supplies the Entra `objectId` values. Startup config
validation fails fast when a required slot is missing (deny-by-default).

```yaml
# shared/config schema (upstream slot definition)
rbac:
  entra:
    tenant_id: <fork-provided>
    groups:
      readers:       <objectId>   # required
      contributors:  <objectId>   # required
      approvers:     <objectId>   # required
      owners:        <objectId>   # required
      break_glass:   <objectId>   # required (may be an empty group but must exist)
```

Group naming (`fdai-readers` etc.) is a recommended convention; only the objectId is
consumed at runtime, so existing tenants using legacy `aw-*` group names remain compatible.

### 4.3 Conditional Access

CA is available on Entra ID P1 (no P2 required). Recommended policies per group:

| Target group | Requirement |
|--------------|-------------|
| `fdai-approvers`, `fdai-owners` | **Phishing-resistant MFA** (FIDO2 / Windows Hello for Business / cert-based); text/phone OTP is **denied** |
| `fdai-owners` | Additionally require **compliant device** or hybrid Entra-joined |
| `fdai-break-glass` | Named-location restriction, dedicated hardware token, and continuous sign-in alert |
| All `fdai-*` groups | Block legacy authentication protocols |

### 4.4 App Roles (token surface)

The API prefers **App Roles** as its canonical token surface. App Roles are declared on the
`fdai-api` app registration and assigned to the `fdai-*` groups in the Enterprise Applications
view; a signed-in user's access token then carries a `roles` claim (for example,
`"roles": ["Approver"]`). For migration compatibility, `RoleResolver` falls back to configured
objectId mappings when `roles` is empty and inline `groups` are available. That fallback isn't
possible for group-overage tokens, which require an FDAI App Role.

| App Role value | Assigned to (Entra security group) |
|----------------|------------------------------------|
| `Reader` | `fdai-readers` |
| `Contributor` | `fdai-contributors` |
| `Approver` | `fdai-approvers` |
| `Owner` | `fdai-owners` |
| `BreakGlass` | `fdai-break-glass` |

Why App Roles over raw group claims:

- **Portable across tenants.** App Role values are constants defined in code; group
  `objectId`s differ per tenant. A fork changes group assignments, not code.
- **No groups-overage failure.** A user in >200 groups omits the `groups` claim from their
  token by default, while the `roles` claim is unaffected. If an overage token has no FDAI
  App Role, the API fails closed with an actionable configuration error instead of treating
  the principal as silently unassigned.
- **App-scoped least privilege.** App Roles apply only to `fdai-api`; they cannot
  be reused elsewhere to widen a compromised token's blast radius.

Group memberships remain the **administration surface** (Owners add/remove members via the
Entra Portal); App Roles are the **token surface** the API sees.

The `policy-admin` App Role, used by the `policy-administration` add-on, sits outside this
hierarchy. It never maps to an ordinary role, read gate, approver, or executor. Only the
policy-revision request route checks it, together with fresh authentication. The route
publishes a typed request and stays disabled until the add-on is selected. The bootstrap doesn't
define this App Role or the `auth_time` optional claim yet; see
[Operator Governance Profiles](../decisioning/operator-governance-profiles.md).

## 5. Governance Action Enforcement (CI + CODEOWNERS)

Coarse roles are made safe by **quorum + justification + author≠approver** checks at the
PR and API layer (a runtime approval takes only an optional reason; its checks bind identity):

> **Implementation status**: Runtime capability checks, `RoleEnforcer.no_self_approval`, and
> risk-gate quorum are implemented. CI now joins exact-head GitHub PR, commit, review, and Check Run
> facts to an Entra principal bundle emitted by a configured trusted verifier App. Missing trusted
> attestation fails closed. Quorum 2 and proposer, co-author, and committer separation cover enforce
> promotions, exemptions, overrides, and A1 routing. Deploying that App, recording the human OID
> trailer at draft creation, and the complete `@fdai-approvers` CODEOWNERS layout remain open.

### 5.1 Target CODEOWNERS (single approver group, path-based reviewer count)

```
# CODEOWNERS
rule-catalog/rules/**              @fdai-approvers
rule-catalog/assignments/**        @fdai-approvers
rule-catalog/exemptions/**         @fdai-approvers
rule-catalog/overrides/**          @fdai-approvers
```

Every governance PR requires at least one `@fdai-approvers` reviewer. CI raises that
requirement based on **diff content**:

| Diff pattern (CI-detected) | Required approvals from `@fdai-approvers` |
|----------------------------|-----------------------------------------|
| Rule text or rule-set change | **1** |
| Assignment parameter change (no effect promotion) | **1** |
| Assignment `effect` promotion `audit → deny / remediate` | **2 (quorum)** |
| Exemption create / renew | **2 (quorum)** |
| Override create / modify | **2 (quorum)** |
| A1 primary / fallback route change | **2 (quorum)** |

Quorum-2 is the shadow→enforce promotion gate ([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md))
made concrete without introducing an "elevated approver" group.

### 5.2 Target CI Checks (upstream-provided, fork-configured)

- **Author-is-not-approver**: parse PR author's Entra OID trailer (§6) and every reviewer's
  Entra OID; fail if any reviewer's OID equals the author's OID.
- **Author-role-check**: PR author's token (captured when the draft PR was created) MUST
  carry a `roles` claim containing `Contributor` or a superset role (`Approver`, `Owner`).
  The role is stamped into the PR trailer at draft-creation time so CI does not re-query
  Entra at review time.
- **Justification-present**: for high-risk diffs (quorum-2 rows above), the PR description
  MUST contain a `Justification:` block ≥ N characters (`N` is configured).
- **Signed-commit / signed-trailer**: reviewer approvals are bound to the specific PR head
  commit; a force-push after approval invalidates and re-requests review.

### 5.3 App-Level Justification (runtime human approval)

The callback requires `justification` and rejects a missing or blank value with `400`. It derives
roles from the verified API token, never from callback JSON. Teams requires a token whose API
audience was validated and whose authorized client is the configured approval bot. Slack requires
browser Entra reauthentication and a non-empty provider-user-to-Entra-OID mapping.
The five Entra group ids remain role assignments only. Teams callback audience is instead `teams:<team-id>:<channel-id>` from the configured group-connected approval destination. Teams configuration is all-or-none; Slack can operate independently with `slack:<workspace-id>`.

```jsonc
POST /hil/{approval_id}/decision
{"decision":"approve","justification":"verified rollback plan","channel":"teams","provider_actor_id":"<provider-user-id>","audience":"teams:<configured-team-id>:<configured-channel-id>","correlation_id":"<original-correlation-id>","idempotency_key":"<original-idempotency-key>","action_hash":"<original-action-hash>"}
```

## 6. Target Identity Flow: Console → Draft PR → Audit

The target flow preserves the console's non-privileged boundary by delegating repository writes to
a **GitHub App** and carrying the user's Entra OID through no-self-approval and audit correlation. The
current `GitOpsPrAdapter` publishes executor-generated remediation draft PRs, but the console
draft-governance endpoint, Entra OID trailer, and human OID-to-GitHub-login mapping store aren't
implemented.

![6. Target Identity Flow: Console → Draft PR → Audit. The main stages are Sign in (MSAL, PKCE), Draft change (JSON) + access_token, Validate token, extract roles claim, schema-check, CI-dryrun, createPR(branch, patch, meta{entra_oid, upn, role, ts, sig}), Signed commit (author=github-app, / trailer: Entra-Author-OID: ), append(actor=entra_oid, action=draft-pr-create, / pr_url, correlation_id).](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-01.en.svg)

- The SPA never holds a GitHub PAT. Write access to the catalog belongs only to the
  GitHub App.
- The commit's git author is the GitHub App; the human user's Entra OID travels in a
  commit trailer (`Entra-Author-OID: <guid>`) and in the PR body. CI parses that trailer.
- The user's Entra OID ↔ GitHub login mapping is stored by the fork behind the
  `shared/providers/` interface. Missing mapping → the API rejects the draft with `403`.

## 7. ChatOps Human Approval Flow

> **Current Rust runtime (2026-12-27):** People approve in FDAI Console only. Slack and Teams record no
> decision. A signed click on an approval button in Slack gets the answer "decide in the Console", and
> the Teams and Slack callback routes below are not implemented. The rest of this section is the design target.

This is the identity view of the HIL approval hop. The **channel abstraction** behind it -
categories, trust tiers, per-vendor rules, and fallback policy - lives in
[channels-and-notifications.md](channels-and-notifications.md).

> **Current boundary**: Teams conversation ingress verifies a Bot Framework JWT and same-tenant
> principal binding. The HMAC-bound callback then verifies the API-audience Teams SSO OBO token,
> configured bot client, mapped Entra actor, team-and-channel audience, and current App Roles.
> Slack buttons carry only approval id; a signed click returns a server-origin browser handoff.
> Current mapping and signed post-click Entra API-token `auth_time` gate its one-use decision.

![7. ChatOps Human Approval Flow. The main stages are HIL request (action_hash, idempotency_key, ttl), Adaptive Card (Teams SSO), approve / reject + justification, POST /approvals (SSO on-behalf-of), Verify approver OID ∈ aw-approvers, / action_hash matches pending, / approver OID ≠ action originator OID, decision + audit entry (correlation_id), (approved) execute.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-02.en.svg)

- The current callback binds its HMAC to the timestamp, URL `approval_id`, and body. The registry resolves that identifier against a pending item and checks the original `correlation_id`, `idempotency_key`, and action hash before a safe-to-retry terminal decision. The signed timestamp is the stable `decided_at`, and an exact retry preserves the first prepared/completed audit times. Operator persists the decision outbox before publication and marks delivery only after broker acceptance; a publication failure returns retryable `503`.
- No-self-approval compares the server-authenticated Entra OID with the pending item's submitter OID, and the Human approval capability check excludes BreakGlass. The full-authority development profile is the only same-human exception, and a parked category-only denial admits no approval except its Owner's own, although any authorized approver, including that Owner, may reject it; [Risk Classification](../decisioning/risk-classification.md#full-authority-development-profile) owns its admission, audit, and fallback rules.

## 8. Audit Correlation

The target governance flow leaves the same `correlation_id` in four systems so a single decision
is reconstructable end-to-end. The Operator callback now writes sanitized prepared and completed
records for accepted, rejected, expired, and invalid attempts with the original correlation,
hashed actor reference, authority basis, and outcome. Retained cross-system production evidence
across Entra sign-in, GitHub PR, and Core audit remains deployment work.

| Source | What it records |
|--------|-----------------|
| Entra sign-in log | who signed in, MFA method, device, location |
| `fdai-api` action log | which API call, with `justification`, `entra_oid`, `correlation_id` |
| GitHub PR events | PR author trailer, reviewer approvals, CI check results |
| `core/audit` | final decision, tier, executor / approver identity, idempotency key |

Correlation ID is generated by `fdai-api` on the first user-initiated action of a
flow and propagated to GitHub (PR body), Adaptive Cards, and the core audit writer.

## 9. Fork vs Upstream Split

The table below is the target ownership split. The current upstream includes roles and
capabilities, the Entra verifier and resolver, RBAC group slots, IAM request/directory contracts,
the callback authority path, governance PR CI, and a remediation PR adapter. App registration
manifest templates and a human OID-to-GitHub-login mapping provider aren't implemented yet.

| Item | Upstream (this repo) | Fork |
|------|----------------------|------|
| App registration manifest templates (scopes, redirect URI schema) | ✓ | tenantId, clientId values |
| Entra security group **slots** in config schema | ✓ | objectId values for each slot |
| Conditional Access policy **requirements** (as documentation) | ✓ | tenant-side policy creation |
| CODEOWNERS template | ✓ | GitHub team name mapping |
| `entra-oid ↔ github-login` mapping **interface** (`shared/providers/`) | ✓ | actual mapping data |
| Justification field + CI diff-risk classifier | ✓ | tune `N` (min length), path patterns |
| Break-glass alerting channel | ✓ (interface) | actual channel binding |

## 10. Sign-In Flow Reference

Concrete protocol details behind the flows in §6 and §7. All timing values are
recommendations; a fork tunes them via Conditional Access.

### 10.1 Console (SPA) - OIDC + Authorization Code with PKCE

- **Library**: MSAL.js v4 (`@azure/msal-browser`). No Implicit Flow.
- **Tenant**: single-tenant per fork (`accountsInHomeTenantOnly`); guest access is via
  Entra B2B invitation (§10.5).
- **Redirect**: the console has no anonymous surface. On load, if MSAL has no valid
  session, it redirects to `/authorize` immediately.
- **Token store**: deployed origins keep access, id, and refresh artifacts in `sessionStorage`.
  Standard loopback origins use MSAL v4 encrypted `localStorage` so a tab or VS Code webview
  recreation can recover the account cache. The encryption key remains session-bound, and closing
  the browser can still require sign-in unless Entra Keep Me Signed In applies. Other origins
  cannot select the durable policy. The account selected by a completed redirect becomes MSAL's
  active account and survives reload by stable account ids. With multiple cached accounts and no
  active selection, the Console asks the operator to choose instead of using cache order.
- **Session renewal**: one App-lifecycle owner coalesces token acquisition at startup, every 30
  minutes, and after focus, visibility, or network recovery. `acquireTokenSilent` remains the token
  API. When Entra reports that interaction is required, the Console starts one redirect with the
  current account hint. Token persistence never bypasses Conditional Access, MFA, revocation, or
  the non-sliding SPA refresh-token lifetime.
- **Silent token timeout**: the console waits up to 10 seconds by default for
  `acquireTokenSilent`. If acquisition stalls, it shows an authentication error with a
  retry action instead of leaving the current panel loading indefinitely. A fork can set
  `VITE_AUTH_TOKEN_TIMEOUT_MS` to a positive integer when its identity policy needs a
  different bound.
- **Expired API session**: a `401` from the configured read or ingestion API closes the current
  data surface and switches to the full-screen sign-in recovery view. This applies to standard
  reads, authenticated bridge-owned chat health, chat, workflows, commands, and SSE streams,
  including `GET /live/stream`, `GET /agents/stream`, and durable `GET /agents/activity`, which use the same Reader bearer gate while their shared Kafka relay owns a separate server-side workload credential. Durable current-state activity retains only a hashed correlation for replay identity and no operator question or resource identity. Identity-provider requests and `403` access decisions don't trigger this transition. One shared fetch observer supports overlapping owners,
  idempotent cleanup, and reinstallation after another owner replaces the global fetch function;
  cleanup never overwrites that replacement.
- **Sign-out**: `/logout?post_logout_redirect_uri=...` clears both console session and the
  Entra session for the tenant.

> **Local development**: When the local login chooser exposes the dev bypass, the console
> first calls a core read endpoint without a token. It stores the session-scoped bypass only
> after that probe succeeds. A `401` or `403` keeps the chooser open and directs the operator
> to Entra sign-in, so an auth-enforcing local API cannot be entered as a broken anonymous
> session.

![10.1 Console (SPA) - OIDC + Authorization Code with PKCE. The main stages are navigate https://console./, /authorize (client_id=spa, scope=api:///access + openid, / response_type=code, PKCE), sign-in prompt, credentials, Conditional Access evaluate / (approvers/owners → phishing-resistant MFA), MFA challenge (if triggered), FIDO2 / WHfB response, /callback?code=..., /token (code + PKCE verifier), id_token + access_token(aud=fdai-api client ID) + refresh_token, GET /me + Authorization: Bearer, verify signature (JWKS), aud, iss, exp; / extract oid, upn, roles.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-03.en.svg)

### 10.2 API Token Validation

The API validates every request as follows (deny by default):

1. **Signature** via Entra JWKS (`https://login.microsoftonline.com/<tenant>/discovery/v2.0/keys`).
2. **Audience** equals the `fdai-api` application (client) ID. FDAI registers `fdai-api` with
   `requestedAccessTokenVersion: 2`, and Entra v2 access tokens carry the client ID as `aud`, not
   the `api://<fdai-api-guid>` App ID URI used in the requested scope.
3. **Issuer** equals the fork's tenant issuer URL.
4. **Not expired** (`exp`) and **not-before valid** (`nbf`).
5. **Role resolution** - prefer `roles` App Roles. If that claim is empty and inline `groups` are
  available, fall back to configured objectId mappings. Fail closed when an overage token has no
  App Role. If no known role resolves, protected endpoints return `403`. There is **no
  auto-provisioning** to `fdai-readers`.
6. **Stable identity** is `oid` (Entra user objectId). `upn`/email are informational only;
   audit and no-self-approval use `oid`.

Steps 1-4 are implemented upstream by the generic
[`EntraJwtVerifier`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/auth.rs) (PyJWT +
`PyJWKClient`); steps 5-6 by [`RoleResolver`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/rbac/resolver.rs). The
verifier is customer-agnostic - a fork supplies only values, via env:

| Env var | Required | Default | Purpose |
|---------|:--------:|---------|---------|
| `FDAI_ENTRA_TENANT_ID` | yes | - | The fork's single tenant; derives issuer + JWKS URI. |
| `FDAI_API_AUDIENCE` | yes | - | The `fdai-api` application (client) ID; token `aud` MUST equal it. It is not the App ID URI or the scope string. |
| `FDAI_ENTRA_ISSUER` | no | `https://login.microsoftonline.com/<tenant>/v2.0` | Override for a v1-token app (`https://sts.windows.net/<tenant>/`). |
| `FDAI_ENTRA_JWKS_URI` | no | tenant's `.../discovery/v2.0/keys` | Override for sovereign / air-gapped clouds. |

The JWKS is fetched lazily and cached in-process; per-request validation is local RSA
crypto, so the sync `ClaimsVerifier` contract holds without blocking the event loop.

### 10.3 First Sign-In (unassigned users)

A user with valid Entra credentials but no `fdai-*` group membership can reach the console
but MUST NOT gain any capability:

- Entra authentication succeeds, `roles` claim is empty.
- API returns `403` with a one-screen message: contact an Owner to be added to a group.
- Role-protected endpoints return `403`, while role-optional `GET /iam/self` provides the
  self-service projection for the Access Required screen. A dedicated `sign-in-denied` audit
  event isn't implemented yet.
- Settings > Identity and access preserves the verified token and current route when its initial
  projection fails. Retry repeats only the authorized reads and never grants a capability.

### 10.4 ChatOps (Teams) Sign-In

The target contract for Teams SSO OBO approval is:

- The Adaptive Card "Approve"/"Reject" click reaches the bot with a Teams SSO token.
- The bot performs the **On-Behalf-Of (OBO)** flow to exchange the Teams token for an
  `fdai-api` audience token.
- API validation (§10.2) is identical; the `roles` claim MUST contain `Approver` or
  `Owner`. A first-time Teams user with no assignment gets the same `403` message.

### 10.5 Guest (Entra B2B) Users

External collaborators are onboarded via **Entra B2B invitation**, producing a guest
`oid` in the fork tenant. Recommended fork policy:

- Guests MAY be added to `fdai-readers` and - with justification - `fdai-contributors`.
- Guests shouldn't be added to `fdai-approvers`, `fdai-owners`, or `fdai-break-glass`. The repository
  doesn't currently ship a bootstrap membership check for this human-role policy, so a fork must
  enforce it in its Entra administration process.
- Conditional Access policies apply uniformly to guests and members.

### 10.6 Programmatic Access (local dev, CI)

Human users never hold PATs or long-lived secrets:

- **Azure-backed local console**: `FDAI_OPERATOR_API_LOCAL_ENTRA=1` is the canonical
  interactive development mode. The browser signs in through Entra, and the API
  verifies the JWT signature, issuer, audience, lifetime, and App Roles exactly as
  production does. The server's Azure CLI session supplies short-lived tokens only to
  Azure adapters such as Microsoft Graph, Azure Resource Graph, and local Azure OpenAI narration; it
  never replaces the browser principal. Event Hubs token refreshes are pinned to the prepared runtime tenant
  and subscription rather than the mutable Azure CLI default account. A principal with no App Role sees the
  access-request page, and a missing bearer token fails closed. The full-stack preparation
  idempotently synchronizes both fixed loopback origins into the configured SPA registration;
  a tenant mismatch or insufficient Graph permission stops startup instead of leaving a broken
  post-sign-in redirect.
- **CLI principal alternative**: Use `console: start full stack (Azure CLI debug, Contributor)` or
  pass `--auth-mode azure-cli` to `start-console-web.sh`. The launcher projects the current CLI user
  with a fixed `Contributor` ceiling and sets paired confirmation values at the browser and API
  boundaries. Don't persist those implementation flags in `console/.env.local`. This diagnostic
  mode cannot open approval details that require `Approver` or `Owner`. An explicitly requested read-only conversation-assurance series reuses this active login without another sign-in prompt; it cannot select another account or raise the Contributor ceiling.
- **Synthetic fixtures**: anonymous authorization, static users, seed audit records,
  and scenario replay are available only through `app(test_fixtures=True)` under
  pytest. They aren't an interactive development data source.
- **Direct API client**: request a token scoped to a dedicated `fdai-api-dev` audience
  against a development tenant. The standard signature, audience, issuer, expiry, and
  App-Role checks in section 10.2 still apply.
- **CI**: workload identity federation (OIDC), already required by
  [deployment.md](../deployment/deployment.md). GitHub Actions and Azure DevOps both support it.
- **PATs aren't supported**. Secret scanning in CI blocks accidental commits
  ([coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)).

### 10.7 Break-Glass Sign-In

- Break-glass is a **dedicated account** (not a human's personal account), stored with a
  hardware FIDO2 key in physical custody.
- Alerting on every sign-in and writing an elevated audit record are deployment operations
  requirements. The production API exposes `POST /system/break-glass/activation`, which records the
  activation request; the persistent activation store and alerting composition remain deployment
  work and the endpoint fails closed when no store is configured.
- A verified `BreakGlass` entitlement must be activated separately through
  `RoleResolver.activate_break_glass`. Active BreakGlass alone carries kill-switch and emergency
  access-grant capabilities; the capability model doesn't require simultaneous `Owner` and
  `BreakGlass` roles.
- Break-glass credential rotation and drill cadence are declared in
  [security-and-identity.md](../architecture/security-and-identity.md).

## 11. Console Settings and Access Requests

The Settings activity-bar group gives operators seven stable routes without widening the
console's cloud permissions:

| Route | Purpose |
|-------|---------|
| `/settings/general` | Browser-local display, language, motion, and answer-verification preferences. |
| `/settings/models` | Resolved T1/T2 models, lifecycle and latency evidence, the signed-in user's T1 narrator preference, and a distinct-publisher T2 catalog draft builder that never changes runtime state. Interactive local materializes this view from the prepared resolved-model artifact without copying tenant identifiers, endpoints, or credentials. |
| `/settings/runtime-policies` | Sanitized environment, durable override, and effective values for allowlisted runtime policy. Interactive local materializes diagnostics and configured integration state from the validated prepared environment without inferring readiness; Readers inspect and Owners update through revision and audit checks. |
| `/settings/memory` | Durable operator guidance when a provider is registered; otherwise an explicit unavailable state. |
| `/settings/iam` | Signed-in principal, App Roles, effective capabilities, referenced users, and access requests with shared desktop and touch presentation. |
| `/settings/integrations` | Read-only identity, delivery, and operator-channel connection status. |
| `/settings/diagnostics` | Operator API endpoint and authentication-session diagnostics. |

`/settings` remains a compatibility alias for `/settings/general`. Settings is a bottom
navigation group, so selecting it opens the same Explorer pattern used by the operator
domains instead of leaving the previous domain menu visible.

### 11.0 Edition parity

Identity and access is a shared foundation, not an edition feature. Every built-in edition
(`lite-observe-alert`, `standard-sre`, `full-enterprise`) and every role template includes
`settings-iam` with the same screens, routes, role rules, separation of duties, and audit. An edition
never reduces it to a read-only or partial form.

| Question | Rule |
|----------|------|
| Why Lite needs it | The sign-in gate accepts a Reader request from an unassigned user in every edition. Without IAM, no Owner could review that request in the product. |
| What Lite still excludes | Governed execution, the runtime HIL queue, runtime policy administration, and their workloads. IAM changes FDAI role, steward, and request records; it never enables an ActionType or an executor. |
| Custom Stencils | A custom Stencil can leave `settings-iam` out as an explicit choice. The self-service Reader request stays available, and access review then happens outside that Console. |
| Free Lite notice | Adding `settings-iam` keeps an installation inside the Lite allowlist, so it adds no Trial or watermark. |

### 11.1 IAM projection

IAM reads separate verified identity, observed roles, and proposals; tenant or subscription administration never implies FDAI Owner.

| Surface | Current authorization and evidence |
|---------|------------------------------------|
| `GET /iam` | Verified principal, five fixed roles, capability union, Owner authority, directory availability, and request/mutation boundaries. |
| `GET /iam/access-requests` and Users tab | Request identities are Owner-only; Reader, Contributor, and Approver receive `403`. Locked tabs remain visible and open an immediate Access denied surface. Users combine the signed-in principal and visible request subjects. |
| `GET /iam/self` | Assigned users derive access from verified App Roles, independently of request storage. Unassigned users see only their own request and gain no access if its projection is unavailable. |
| `GET /iam/directory/users?q=...` | Owner search can prefill a request. The API stamps the configured provider and uses `get_by_subject_id` to recheck exact subject, username, and active state; client provider labels never choose a backend. |
| `GET /iam/directory/roster` | Discovers the enterprise-app service principal, maps App Role ids, expands transitive group members, and merges direct/group roles by stable subject id. People/Groups filters grant no authority; routine role requests target active people only. |
| `GET /iam/assignments` | Joins observed directory roles, the reviewed map, cases, and handover availability. Missing evidence stays `null` or `not_connected`; no route receives a Graph writer. |

The Console renders the verified `GET /iam` projection before Owner-only roster and request reads finish. Tabs that depend on those reads retain a skeleton. The authenticated API client coalesces overlapping roster reads and keeps only a successful result in memory for 30 seconds; it never stores that result in shared HTTP or browser storage and never caches role or capability decisions.
`HumanIdentityDirectory` returns provider, stable subject id, username, display name, user type, and active state. Entra is the implemented adapter; Microsoft Graph `/users` and membership reads use
`User.Read.All` and `GroupMember.Read.All`. AWS IAM Identity Center and Google Cloud Identity remain
future adapters behind the same cloud-provider-neutral Protocol. Local Graph reads use server-side
Azure CLI credentials; deployments use the Operator Managed Identity. Both discover actual tenant
roles and memberships without browser credentials or a synthetic fallback; fixtures remain pytest-only.

Agent oversight > Mapping reviews (`/agent-oversight/mapping-reviews`) owns the Owner-only workspace; Identity and access links there. `POST /iam/assignment-cases` remains exact-person role/duty/goal/reason intent with CAS submit/review.
H10's separate six ownership-only routes and editor now support current user/group/schedule duties, exact scope, UTC windows, static person fallback, independent review, merge observation, and explicit supersession. Future-only declarations stay draft; no group or schedule receives aggregate IAM authority.

A new `revocation` pins original and replacement revisions in request/result `1.1.0` and needs fresh independent removal review, not grant approval. Creation/submission recheck the exact person; only removal permits an inactive target. Core holds the original by CAS and follows `approved -> iam_applying -> iam_revoked -> ownership_pr_open -> revoked`. Independent IAM removal precedes the review-only old-duty PR; exact signed merge closes it without a grant. Browser roles or accepted intent prove no effect.

Core binds a read-only planner and never constructs mutation identity. Thor's separately typed execution path uses only the isolated dedicated Managed Identity and four exact allowlisted routine role groups; BreakGlass, arbitrary, dynamic, and role-assignable groups are rejected.
Matching grant merges retain idempotent apply intent; legacy IAM notices stay shadow-only. Current original Action/HIL, source, safeguards, independent effects, and fresh inverse rules below are required. All new ActionTypes remain shadow-default, local authority cutover is prohibited, and [#458](https://github.com/dotnetpower/fdai/issues/458) remains open.

### 11.2 Governed request flow

A Contributor or higher role can submit `POST /iam/access-requests` with these fields:

| Field | Rule |
|-------|------|
| `idempotency_key` | Required. Reuse with the same intent returns the existing request; reuse with different intent returns `409`. |
| `identity_provider` | Informational client value. The API stamps the configured adapter name. |
| `target_subject_id` | Stable account subject from that provider. Legacy `target_oid` input remains accepted during migration. |
| `target_username` | Human-readable name or UPN for review. Authorization never relies on this value. |
| `operation` | `grant`, `revoke`, or `set`. `set` expresses the per-row role dropdown change. |
| `role` | `Reader`, `Contributor`, `Approver`, or `Owner`. Routine `BreakGlass` requests are blocked. |
| `justification` | 20-2000 characters. Stored with the request proposal and later Core audit transition. |

The verified token supplies requester and capabilities. Operator stores a durable retry-safe
`pending` proposal; submission neither approves nor changes membership. Separate review proposals
reject self-review and overlay, never rewrite, intent. Direct `request_id` lookup keeps older cases
reviewable after pagination. Core publication and hash-chained `iam.access-requested` /
`iam.access-reviewed` audit remain separate. The additional reviewer note is optional; requester,
reviewer, decision, timestamp, target, and the original request justification remain recorded.
After the required ChatOps or governance approval,
an Owner applies the allowlisted change through tenant identity administration. This manual path
grants no Graph membership credential to the browser, Operator API, or general executor identity.

### 11.3 First sign-in without a role

A user without an FDAI App Role sees Access Required, not the operator shell. Role-optional
`GET /iam/self` supplies the verified account, Reader-only self-service request, optional message,
pending request id/status, check-again, and sign-out. `POST /iam/access-requests/self` derives the
target from the token and permits only `grant Reader` to that subject, regardless of browser edits.

An Owner sees requester, provider subject, role, and audit correlation in Identity and access and
may record `approve` or `reject` with an optional reviewer note. Self-approval is blocked and its
controls identify that another Owner must review; the separate decision carries
`iam.access-reviewed` audit and never approves a runtime action. ChatOps and Approvals retain that
authority. `approved` still needs provider membership before a new token carries the role; approval
and assignment principals remain separate. Future automation may consume, not rewrite, that projection.

### 11.4 Ownership handover authorization and readiness

These current-source boundaries preserve RBAC, ownership, evidence review, and execution as separate authorities.

| Boundary | Rule |
|----------|------|
| Checklist and history | Shared checklist `1.0.0` has six explicit slots. Each needs admitted evidence or its own reasoned exemption. Unslotted legacy documents prove no completeness; incomplete legacy accepted/review-ready records project as `blocked` without rewriting history. |
| Review | Independent Owner plus distinct current backup is the high-impact default. First and prior reviewers' current roles, duties, and document access are rechecked. Reader backups need currently observed role-group membership matching exact document ACL; direct App Roles or duty labels prove no group membership, and missing/partial proof holds. |
| Current source | Core and Operator now bind current goals, `GoalEvidenceAdmission`, reviewer eligibility, and source-before-content retrieval to actual consumers. Exact subject, goal/source revision, document version/digest, ACL, collection, and original chunk provenance are checked; missing or stale prerequisites still hold. |
| Durable budget | Subject-wide: one active session, three unique turn identities, five non-sliding minutes, two actual sessions per ISO week. Exact retries keep their deadline but recheck ownership, identity, busy state, and stale/accepted goal holds. |
| Reuse | Same-person/scope/current-ownership-revision evidence may be reused across current agents after a source recheck. Reviews are never copied. |
| SQL boundary | Service-role-restricted source, reviewer-ACL, and search functions check current uploader, exact version/digest, governed availability, index, and retention without raw document/chunk `SELECT` grants. Local SQL evidence is not deployed directory or cohort certification. |
| Original human-access approval | Full original Action plus case/source, role-map, and promotion material is retained before Var parks the existing HIL slots. Current independent Owner quorum and principal-to-ActionType policy are required; preparation CAS advances `r -> r+1` without changing approved `expected_revision=r`, Action bytes, or the original approval window. |
| Isolated dispatch | Thor alone uses the dedicated isolated identity and current exact source/allowlist. Kill/health, approval policy, promotion, and all seven safeguards are rechecked before publication and under the operation-independent subject/group membership lock. One durable intent precedes mutation and acknowledgement follows; unknown attempts never automatically retry. |
| Effect and inverse | Independent Heimdall evidence, Forseti judgment, Saga seal, and shared release closure precede Core effect recording. Vidar proposes/finishes and Thor dispatches a fresh separately approved inverse only for an original owned mutation with current demand and the same target generation. Pre-existing or unacknowledged changes are not invertible. The case stays degraded/supersedable; no old approval, duty, goal, or role authority is restored. |
| Readiness evidence | Bounded reconciliation reports sampled/total/invalid counts, partial state, alerts, empty `source_gaps`, and retained external blockers. Mean effect-receipt interval uses only two-effect cases; no qualifying cases yields `null`. Source-review completion is supported by the separate final critique record, not an empty gap list. |
| Readiness authority | Owner-only `GET /handover/readiness` expires in ten minutes; future or malformed reports are unavailable. Always `shadow` and `operationally_ready=false`; no alert dispatch, provider check, recovery write, or promotion. |

The [implementation plan](human-agent-assignment-implementation-plan.md#current-change-evidence-and-remaining-scope) and [final record](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation) document source completion and 12 distinct final integrated rounds with no unresolved confirmed Medium/High source finding. Translation refresh, canonical generation, hooks, publication/CI, and full UI/assistive/live evidence remain separate and open; no local result certifies production or enables authority cutover.

## 12. Open Decisions

- [ ] Whether the API stores the `entra_oid ↔ github_login` mapping in the same
      PostgreSQL as audit (single store) or in a separate fork-owned identity store.
- [ ] The exact `Justification` minimum length per diff-risk tier (currently config-only).
- [ ] Whether Owner may also be a Break-Glass member (default: **no**; enforce via CI in
      fork bootstrap).
- [ ] The rotation cadence for `fdai-owners` and `fdai-break-glass` membership (manual access
      review vs P2 Entra Access Reviews).
- [ ] Whether the console's "draft change" UI ships in P1 (Change domain only) or P3 (all
      three verticals) - depends on
      [rule-governance.md](../rules-and-detection/rule-governance.md#open-decisions) authoring-UI decision.
- [ ] Whether guest users MAY be assigned `Contributor` at all, or must stay `Reader`-only
      (§10.5 default allows Contributor with justification).
- [ ] Console session max-lifetime value (Conditional Access setting); default
      recommendation: 8 hours idle, 24 hours absolute.
