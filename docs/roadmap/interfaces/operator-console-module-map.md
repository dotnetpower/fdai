---
title: Operator Console Module Map and Boundaries
---
# Operator Console Module Map and Boundaries

This document maps Operator Console modules, routes, channels, providers, and source ownership boundaries.

## Executable baseline

[`operator-console-module-inventory.json`](operator-console-module-inventory.json) records current Operator API responsibilities, route families, candidate destinations, and import status. It is descriptive rather than a file-count target, and an executable completeness gate requires every module directory and route module to remain classified. Candidate destinations remain package hints. [Service Graduation and Data Ownership](../architecture/service-graduation-and-ownership.md) is the gate for a new process, identity, transport, or data owner.
The service-owned IAM manifest pins methods, paths, names, and envelopes. Console `Set` membership preserves exact-effect and no-authority checks without lexical exceptions. Current people, source/ACL evidence, revisions, independent review and session budgets remain server-owned. Core goal/reviewer/admission/retrieval bindings are connected; Owner-only readiness has empty `source_gaps` but retains external blockers, ten-minute expiry, `shadow` and `operationally_ready=false`. Operator records original human decisions without giving the browser, Operator or Core a mutation identity. [PR #1014](https://github.com/dotnetpower/fdai/pull/1014) delivered reviewed head `8c1d9977c` as `953a17de4`; exact-head CI `34925881557` and post-merge CI `34926168342` succeeded, completing #946. Earlier failures remain in the [append-only ledger](../../roadmap-implementation/interfaces/operator-console-module-map.md), not current delivery blockers.
The actual `/agent-oversight/mapping-reviews` route hosts `ScopedDutyWorkspace` with separate model, API, localized copy and styles. Its six existing ownership-only operations preserve exact subjects/scopes, UTC windows, fallback, supersession and manual GET after HTTP 202. Uncertain retries retain identity; account changes fence late replies. The document checklist renders each server-advertised operation independently and clears client/goal-private state on changes. Both regions recover lost request focus without stealing deliberate navigation, expose field corrections, and retain shared loading/error primitives. The [#1017 local review](../../internals/handover-ui-evidence-20260915.md) records 28 distinct synthetic browser scenarios, 127 unit checks, ten focused and ten final critiques, and all 50 rubric IDs. Real screen-reader evidence remains `needs-human`; no final score, WCAG/live certification, new API, polling, persistence or provider writer is claimed.
Repository catalogs are materialized into revisioned Operator projections, while `runtime_projection_reader.py` and `conversation_assurance_reader.py` read only the durable tables granted to the Operator role. Conversation assurance detail joins a stored assessment to semantic request and result records only when principal, conversation, and turn identities all match. Browser replay retains that authoritative assessment identity, hydrates an older cached answer once when the identity is missing, and uses the same detector for initial restoration and explicit retry. List refresh accepts only the latest in-flight response. A valid content-addressed link can read principal-scoped detail beyond the bounded list, while a missing detail stays unavailable and refreshes both list and detail generations. Multiplexed non-request Kafka publications add their logical-topic marker before one bounded encode; schema-validated semantic requests retain their producer-codec boundary. A Sample outcome exposes its Live-evidence separation as an accessible note and keeps that note within desktop and mobile content bounds. These readers return measured records or explicit empty evidence states and never infer execution eligibility.
The WARA read model preserves exact evaluator identity and structured manual-evidence requirements. Console explains the required producer, scope, freshness ceiling, and owner without exposing an evidence writer or remediation control.
Its detail-only [illustrated guidance](../rules-and-detection/wara-illustrated-guidance.md) comes from
the installed public shared package and is checked against the selected control's source pins.
Description, configuration comparison and original diagrams remain distinct from runtime evidence.
Lists retain their pagination bounds; diagram nodes cannot become ontology instances or observed
dependencies, and missing guidance cannot become a satisfied result.
The Ontology Instances projection keeps observed `runtime_calls` separate from generic direct relationships in the Inspector, dense legend, and current-screen evidence context. It preserves the stored source-to-target direction and cannot infer a call when the runtime source is unavailable. Grounded source controls include primary and secondary evidence-posture labels in accessible names. The Live ARG count reads the active immutable inventory snapshot without waiting for ontology generation alignment; per-resource state pages retain that strict alignment. Bounded transcript storage finds the longest retained suffix with logarithmic full-array encodes. The Console panel registry keeps every route module behind a lazy import. Named route exports use one typed adapter, routes that share a module reuse one loader, and Incident queued/applied status reuses existing timeline catalog entries. The main catalog also defines dedicated intervention-applied copy without changing the audit timeline's authority. The production entry-bundle check verifies the required lazy boundaries, enforces raw and gzip limits, and when `FDAI_STENCIL_ENABLED_PANELS` or runtime `__FDAI_STENCIL_FEATURE_FLAGS__` is set (`stencil-panels.ts`, `runtime-config.ts`, `stencil_feature_flags.py`), prunes excluded route chunks, blocks deactivated Console menus, Settings tabs, dashboard background fetches, and `/agents/stream` SSE connections, and enforces URL-normalized fail-closed `403` Operator API route gating while retaining locked safety-core panels (`dashboard`, `audit`, `settings-general`) and `/iam/self` bootstrap.
The `/gpu-monitoring` operations route is another lazy, read-only consumer of `/live/stream`. It
accepts only bounded `gpu_observation` detail records, keeps exact source and GPU identities
separate, and renders missing, stale, future-skewed, or conflicting evidence explicitly. The sample
view reproduces the measured development evidence but is not connected to the retained VM. The
route displays EventBus, notification, ActionType, rollback, and independent-effect receipts; it
cannot approve or execute those actions.

The `assurance_twin.posture`, `assurance_twin.reviews`, and `assurance_twin.review_detail` operations extend `runtime_projection_reader.py` the same way: they read the existing `state_kv` rows an Assurance Twin recorder already wrote and render the stored verdict, severity, and freshness verbatim through the existing operations family manifest, never recomputing them. They also fail closed: a row is rendered as a result only when its recorded evidence digest verifies, it carries no durable conflict marker, and its freshness is `fresh`. Stale, unavailable, unknown, malformed, digest-mismatched, and conflict-tombstoned rows become explicit gap entries, so an empty result never reads as a clear estate. Safety-relevant flags are read strictly: a missing or non-boolean `blocks_action` is malformed evidence, never a default.
The posture and review lists also select each durable `state_kv` key and require its suffix to match the body's opaque `scope` or `review_key` byte for byte. Duplicate claimed identities are withheld even when their evidence digests match. The Console renders every usable posture scope and uses distinct
copy for a genuinely empty ledger and for rows withheld by an evidence gap. At narrow widths, opaque provenance and withheld identity values wrap inside the primary content, table overflow stays inside its scroll
container, and mobile back and review-detail links provide 44-pixel touch targets.
`assurance_twin.review_detail` is `GET /assurance-twin/review?review_key=`, not a path segment, because a review key is opaque twin identity that may contain `/`: it travels as an exact query value and is compared byte for byte, never trimmed, normalised, or lowercased. The Console mirrors this with `/assurance-twin?review=`. These rows have no shipped writer today. The recorder stays unbound until a trusted producer computes twin findings ([assurance-twin.md](../../roadmap-implementation/operations/assurance-twin.md#implementation-status)), so the panel currently renders an explicit unavailable state.
## Dependency-direction gate

`check-operator-api-boundaries.py` parses imports without loading application code. It enforces
the cleaned core-to-delivery, runtime-to-Operator API, ingestion-to-Operator API, shared
delivery-to-application, application-to-provider-adapter, and route-to-provider-adapter
directions. Existing route-to-core policy imports and opposite-direction
Operator API service imports remain report-only debt, so unrelated work isn't blocked while the
later migration issues reduce them.

The gate also measures unique internal imports for the production factory, development factory,
and runtime bootstrap. A composition root at or above the reviewed limit needs an exact path,
maximum import count, and preceding justification comment in
`.check-operator-api-boundaries.allowlist`. Exceeding that reviewed maximum requires a new review.
Missing justification, an unreviewed high-fanout root, or a stale exception fails the check.
Report-only rules use `.check-operator-api-boundaries.debt` as aggregate non-growth budgets: debt
may shrink without updating the file, but an increase fails CI. Use one or more
`--path <repository-relative-path>` arguments for a narrow package or touched-file check; stale
detection is limited to the same selected scope, while CI and pre-push always run the full scan.

Fix an enforced finding by moving the dependency to a neutral contract or provider seam and
binding its implementation at a reviewed composition root. Don't add an allowlist entry for a
reverse service import. Report-only findings are migration inventory and become enforceable only
after their owning package is cleaned.

`check-boundary-docstrings.py` checks exact reviewed package modules for non-empty Responsibility,
Boundary, Authority and state, Dependencies, and Deployment sections. Scopes start in report mode
and move to enforcement only after review. Justified exclusions fail when missing, out of scope,
or no longer needed. This structural AST check does not prove semantic truth.

## First reversible family migration

Issue 70 selects the five `routes/audit*.py` modules as the first migration family. The executable
inventory already classifies them as one read-projection family. Each module has one or two direct
Python consumers outside the family, one to three internal FDAI imports, and one or two changes in
the measured 90-day window. The family is read-only and owns no approval, execution, CORS, or
lifespan behavior, so it has a smaller behavioral surface than chat, workflow, or investigation.

The implementation owner moves to `fdai.delivery.operator_api.projections.audit`, with filenames
and public symbols unchanged. App-side audit query use and production panel composition import the
new package facade; development composition reaches the same facade through the shared production
panel builder. Every former `routes.audit_*` module remains an explicit per-module compatibility
shim. Method, path, route name, authorization, response payload, provenance, and database ownership
stay unchanged.

Rollback keeps both import surfaces stable. Restore the implementation files under `routes/`,
change each new `projections.audit` module into a forwarding shim to its restored route module,
and leave composition imports on the package facade. This reverses physical ownership without an
API or wire rollback and avoids a broad wildcard facade.

## Conversation turn application boundary

Issue 71 introduces `fdai.delivery.operator_api.application.conversation_turn` as the process-local
application-service boundary shared by JSON and SSE chat routes. After authentication and bounded
transport parsing, each route creates an immutable `ConversationTurnInput` and starts one typed
lifecycle. Existing evidence, planning, narration, verification, history, busy-input, progress,
and cancellation implementations remain in-process and finish through that lifecycle. No network
hop or separately deployed service is introduced.

The input contains only server-derived principal, conversation, request, correlation, prompt,
locale, target-agent, evidence-reference, history-count, and transport-mode values. It has no
provider scope, credential, approval, role, executor identity, or mutable context field. The
immutable result records terminal status, verified answer, verification summary, evidence refs,
presentation artifact, delegation metadata, and explicit failure detail. Its frozen wire snapshot
round-trips to the existing JSON payload or SSE terminal frame without adding fields.

The service is non-authoritative and stateless between calls. It cannot approve, execute, promote,
select provider scope, or receive Thor's identity. HTTP status mapping, SSE sequence/revision,
headers, route names, authorization, and cancellation transport remain route-owned. Bragi remains
the presentation translator, and authority-bearing agent work continues through typed pub/sub.

## Conversation intent graph projection boundary

The shared ontology-query SDK owns exact-plan `IntentGraph` and `IntentGraphEvidence` records.
Explicit projection functions remove internal frame and plan digests, parse canonical goal
arguments, and emit only the bounded Console v2 graph and v1 evidence shapes. The Console parser
accepts terminal cancellation at both graph and goal-receipt levels, preserving
`request_cancelled` instead of dropping a valid terminal update. Projection rejects more than
eight goals, invalid display goal ids, deep or oversized arguments, excess dependencies, and more
than twelve evidence references. It copies no provider body and grants no execution authority.

Core produces these records from a principal-manifest-verified query plan. Operator adapts the
durable semantic projection to the existing `done` frame, and production SSE carries the graph,
evidence, verification counters, and deterministic answer without changing the Console parser.

The independent Operator/Core bridge now has additive version 1.2 wire shapes for a semantic turn
and its terminal projection. The Operator remains responsible for authentication, durable outbox
acceptance, principal-scoped replay, and SSE sequencing. Core remains responsible for selecting the
exact release and principal manifest, executing the verified plan, and producing evidence receipts.
The contract does not permit direct service imports or semantic downgrade to an older peer.

The Core semantic runtime now composes planning, dependency-wave execution, and these projections
as one async server result. Every accepted turn terminates as answer, clarification, hold,
unsupported, action draft, or cancellation. The synchronous compatibility coordinator defaults to
exact canonical commands and does not apply natural-language regex, keyword narration, or
canonical-string read planning unless an explicit temporary caller selects `legacy` mode.

The independent Operator package owns its concrete Event Hubs Kafka adapter under `adapters/`.
Production composition builds one adapter for both ports only after the bootstrap, request topic,
and projection topic pass all-or-none validation. The producer is idempotent and the consumer uses
manual commit: a valid mapping is committed only after the semantic bridge processes it, while
malformed or oversized JSON is written to the sibling DLQ and then committed. The adapter owns its
managed-identity credential and closes it with the application lifecycle. Explicit injected
publisher/source pairs remain the test and downstream override seam. Semantic Kafka and the
dev-only local narrator are mutually exclusive. The same process boundary owns `GET /chat/health`:
it projects bridge worker readiness directly and never requires a durable conversation projection.

## Conversation claims application boundary

The SD-01 claims slice owns deterministic answer-claim verification under
`fdai.delivery.operator_api.application.conversation.claims`. Extraction, evidence collection,
matching, manifest construction, and frozen-corpus evaluation run in-process and keep request-local
state only. Route adapters continue to own authentication, HTTP status mapping, JSON envelopes,
SSE sequencing, cancellation, and terminal rendering.

The owned terminal verifier imports the explicit claims package facade. Repository-wide consumers
of the former `routes.chat_claim*` modules were internal implementation or test imports and moved
in the same slice, so no claim compatibility shim remains. Rollback restores the implementation
modules and facade under `routes/`, then redirects the claims package facade to that restored
owner without changing the JSON or SSE wire contracts.

## Conversation verification application boundary

The SD-01 verification slice owns terminal answer verification under
`fdai.delivery.operator_api.application.conversation.verification`. The package contains the
canonical result, text-integrity checks, deterministic claim and evidence coordination, bounded
incident and agent-activity rendering, and tool/operational verification handlers. It is
request-local and keeps HTTP status mapping, JSON envelopes, SSE sequencing, authentication,
cancellation, and terminal frame assembly in routes.

Internal route and test consumers import the explicit package facade. The capability catalog names
that owned package directly, so no verification compatibility module remains under `routes/`.
Rollback restores the moved modules under `routes/` and redirects the package facade without
changing JSON, SSE, authentication, or conversation-history behavior.

## Conversation presentation projection boundary

The SD-01 presentation slice owns value-free layout selection and verified evidence artifact
compilation under `fdai.delivery.operator_api.projections.conversation.presentation`. The package
contains the presentation contract, shape profiles, bounded planner, and deterministic inventory
and subscription-health artifact compilers. It is read-only and request-local.

JSON and SSE routes import the explicit presentation facade and continue to own authentication,
HTTP status mapping, JSON envelopes, SSE sequence and revision, cancellation, terminal assembly,
and conversation history. The former `routes.chat_presentation*` modules were internal import
paths, so no compatibility shim remains. The move preserves the exact canonical text fallback,
artifact schema, localized labels, evidence references, byte bounds, and planner degradation.
Rollback restores the route implementation modules and redirects the presentation facade without
changing either wire contract.

## Conversation inventory application and projection boundaries

The SD-01 inventory slice owns typed queries, deterministic compilation, follow-up scope,
catalog-backed language and resource semantics, ontology functions, semantic retrieval, and
provider-read coordination under
`fdai.delivery.operator_api.application.conversation.capabilities.inventory`. The capability is
read-only and request-local. It does not own HTTP, SSE, authentication, cancellation, history, or
inventory writes.

Sanitization, current and activity result projection, scheduled-shutdown projection, and
deterministic answer rendering live under
`fdai.delivery.operator_api.projections.conversation.inventory`. Routes and terminal verification
import the explicit application or projection facade according to responsibility. Every former
`routes.chat_inventory*` consumer was internal implementation or test code, so no compatibility
shim remains. JSON, SSE sequence and revision, authorization, provider scope, and conversation
history behavior stay unchanged.

Rollback restores the inventory implementation modules under `routes/` and redirects the two
inventory package facades to those restored owners. It does not change either wire contract or the
authoritative inventory providers.

## Conversation backend application and adapter boundaries

The SD-01 backend slice owns provider-neutral contracts and request-local latency routing under
`fdai.delivery.operator_api.application.conversation.backend`. The application package selects
among injected backends, preserves bounded failover and multimodal dispatch, and exposes only
credential-free endpoint metadata. It does not import Azure or OpenAI implementations.

Concrete Azure workload-identity and OpenAI-compatible HTTP implementations, shared response
validation, metering transport, resolved-model loading, and startup construction live under
`fdai.delivery.operator_api.adapters.conversation`. JSON and SSE routes continue to own
authentication, HTTP status mapping, sequence and revision, cancellation, terminal delivery, and
conversation history. All repository consumers of the former `routes.chat_backend_*` modules were
internal implementation or test imports, so no compatibility shim remains.

Rollback restores the five backend modules under `routes/`, then redirects the application and
adapter facades to those restored owners without changing auth, provider scope, JSON, or SSE.

## Conversation evidence application boundary

The SD-01 evidence slice owns read-only operational evidence resolution, provenance projection,
bounded branch lifecycle, and authority-preserving result merge under
`fdai.delivery.operator_api.application.conversation.evidence`. Operational lookup continues to
read the authorized server read model and retains the exact `matched`, `summary`, `ambiguous`,
`none`, and `unavailable` outcomes. Missing, conflicting, or unselected evidence remains explicit
instead of falling through to an unsupported answer.

Independent branches still complete concurrently and return in canonical specification order. The
merge keeps the established tool, operational, agent, and public-web authority precedence, while
JSON and SSE routes continue to own authentication, request parsing, HTTP status mapping, frame
sequence and revision, cancellation, terminal assembly, and conversation history. All old
`routes.chat_evidence*` consumers were internal source or test imports and moved in this slice, so
no compatibility shim remains. Rollback restores the five route implementations and redirects the
evidence facade without changing JSON, SSE, authentication, evidence authority, or history.

## Conversation progress metric projection boundary

The SD-01 streaming metric slice owns pure queue-accepted progress reduction under
`fdai.delivery.operator_api.projections.conversation.stream_metrics`. It records only aggregate
first-progress latency, terminal branch outcome and duration, and output truncation. It retains no
prompt, answer, branch id, channel id, principal id, or resource identifier.

The SSE route continues to own frame sequencing, queue admission, cancellation, and transport
delivery. The former `routes.chat_stream_metrics` module had no external compatibility consumer, so
no shim remains. Rollback restores the reducer under `routes/` and changes the stream route import
without changing metric names, SSE frames, or cancellation behavior.

## Conversation terminal projection boundary

The SD-01 terminal slice owns pure verification-frame assembly, terminal payload compilation,
measured LLM usage rendering, durable inventory result context, and source-failure replay context
under `fdai.delivery.operator_api.projections.conversation.terminal`. The package also owns the
bounded public intent-graph and conversation-policy summaries used in terminal responses. It is
read-only and request-local.

JSON and SSE routes continue to own authentication, request parsing, HTTP status mapping, frame
sequence and revision, cancellation, terminal delivery, and conversation history. All repository
consumers of the four former route modules moved to the explicit terminal facade, and the package
imports no `fdai.delivery.operator_api.routes` module, so no compatibility shim remains. Rollback
restores the four route implementations and redirects the terminal facade without changing either
wire contract.

## Conversation post-generation application boundary

The SD-01 post-generation slice owns streamed turn completion under
`fdai.delivery.operator_api.application.conversation.post_generation`. After answer generation,
the package coordinates bounded quality review, deterministic verification, terminal payload
validation, principal-scoped assistant-turn persistence, and off-path post-turn review in the
established order. It delegates pure payload compilation to `projections.conversation.terminal`
and writes durable history only through an injected persister.

The SSE route retains authorization, request parsing, heartbeat framing, connection and busy-input
cancellation, request sequence and revision, trajectory projection, and final transport delivery.
The package imports no `fdai.delivery.operator_api.routes` module. The former
`routes.chat_stream_post_generation` path was internal, so no compatibility shim remains. Rollback
restores that route module and changes the stream-route import without changing frame order, JSON
or SSE terminal payloads, verification, history, or post-turn review behavior.

## Conversation request preparation application boundary

The SD-01 request-preparation slice owns content-policy validation and replay, user preferences,
document-reference resolution, complete-history assembly, verified prior context, resource and
freshness context, follow-up scope, answer planning, and target-agent derivation under
`fdai.delivery.operator_api.application.conversation.request_preparation`. The package accepts one
server-authenticated, byte-bounded JSON object and returns a typed prepared request or replay
outcome. It is process-local, non-authoritative, and imports no `operator_api.routes` module.

`routes/chat_stream_request.py` retains `authorize(request)`, Content-Length preflight, raw body
reading, byte limits, JSON-object parsing, Starlette `HTTPException` mapping, and the SSE adapter
call. JSON chat retains its established transport sequence while importing the same preparation
contracts and helpers. The former route-owned history module moved in full; document, replay,
resource-context, and identity helpers split from their mixed route modules. Every consumer was an
internal source or test import, so no compatibility shim remains.

Document resolver failures become one fixed unavailable detail at the application boundary for
both JSON and SSE. Exception chaining preserves internal diagnostics, but provider URLs, tokens,
and error text never cross the HTTP boundary.

Rollback restores the history and preparation helpers under `routes/`, restores
`chat_stream_setup.py`, and redirects JSON and SSE imports without changing authentication, status
codes, body bounds, content-policy replay, history, document access, answer plans, or either wire
contract.

## Conversation lifecycle application boundary

The SD-01 lifecycle slice moves shadow answer-planning task coordination to
`application.conversation.planning`, Korean narrator review to
`application.conversation.post_generation.quality`, input content-policy recovery to
`application.conversation.request_preparation.content_policy`, and request-local steer and active
narrator interruption coordination to `application.conversation.busy_input`. These modules keep
only bounded process-local state and import no `operator_api.routes` module.

`BusyInputCoordinator` remains the core authority for active-turn registration and arbitration.
The application helper only consumes its safe-boundary and cancel-event contracts; it does not
connect conversation cancellation to Thor, an ActionType, or managed-resource state. JSON and SSE
routes retain authentication, HTTP and SSE status mapping, frame sequence and revision, connection
cancellation, history transport, and final delivery.

Every former route-module consumer was internal source or test code, so no compatibility shim
remains. Rollback restores the four route implementations and redirects those internal imports
without changing planning bounds, quality verification, policy recovery, steering, interruption,
JSON, or SSE behavior.

## Conversation terminal support projection boundary

The SD-01 terminal support slice owns bounded trajectory-detail replay, deterministic current-screen
T0 answers, opt-in redacted model-call traces, and verified resource-follow-up response context under
`fdai.delivery.operator_api.projections.conversation`. These projections are read-only and
request-local. They import no `operator_api.routes` module and perform no durable write or model or
provider call.

Request resource parsing and follow-up contextualization remain in
`application.conversation.request_preparation.resource_context`. Azure and OpenAI-compatible
adapters record already-issued model requests and responses through the tracing projection, while
the provider calls remain adapter-owned. JSON and SSE routes retain authentication, body parsing,
status mapping, frame sequence and revision, cancellation, terminal delivery, and conversation
history. Every former route consumer was internal, so no compatibility shim remains. Rollback
restores the four route implementations and redirects internal consumers without changing either
wire contract.

## Conversation persistence and document evidence boundaries

The SD-01 persistence slice owns principal-scoped transcript writes, content-free policy receipts,
replay metadata, and the conversation-image lifecycle under
`fdai.delivery.operator_api.persistence.conversation`. Its explicit facade preserves stable
operator and assistant idempotency keys, ordered turn allocation, and bounded ontology projection.
An assistant projection timeout or failure remains a logged degradation after the durable answer
write. It does not change the stored answer or terminal response.

Validated images keep the established pending create, exact-attempt compensation, and durable
finalization sequence. Turn metadata contains only image id, display name, and validated media
type. Image bytes remain in the principal and conversation-scoped image repository. Pure governed
document context and verification merging live in
`projections.conversation.document_evidence`, which preserves exact citation values and stable
first-occurrence order when duplicate refs are removed.

JSON and SSE routes retain authentication, request parsing, HTTP status mapping, frame sequence and
revision, cancellation, and transport delivery. Every former route-module consumer was internal
source or test code, so no compatibility shim remains. Rollback restores the three implementations
under `routes/` and redirects internal imports without changing transcript identity, image expiry,
document refs, JSON, or SSE behavior.

## Conversation capability application boundary

The SD-01 capability slice owns bounded Pantheon delegation, runtime-skill disclosure,
configuration-baseline reads, public-web evidence resolution, request-time capability visibility,
and strict topology intent under `fdai.delivery.operator_api.application.conversation`. Agent
delegation remains a read-only adapter over the existing runtime and bridge contract. It disables
action proposals and handoff materialization and does not move Pantheon judgment, approval,
execution, recovery, or audit authority into the Operator API.

The provider-neutral web-search resolver owns deterministic and semantic intent precedence,
sanitization, bounded timeouts, availability, progress, and fail-closed provider errors under
`application.conversation.capabilities.web_search`. Azure candidate construction and environment
loading live in `adapters.conversation.web_search`; caller text never supplies provider scope,
allowed domains, endpoint, deployment, or credentials. Configuration drift keeps the exact
server-pinned document route ahead of action-context phrases, and topology intent continues to
require exact server-owned selectors.

JSON and SSE routes retain authentication, request parsing, HTTP status mapping, frame sequence and
revision, cancellation, terminal delivery, and conversation history. All consumers of the six
former route modules were internal source or test imports, so no compatibility shim remains.
Rollback restores those implementations under `routes/` and redirects internal imports without
changing authority classification, provider scope, intent precedence, or either wire contract.

## Final conversation route closure

Commit `e141ab07e` established a six-file structural inventory and moved compiled user-policy,
assurance-policy, and one-shot response completion behind explicit application owners. Pure
terminal summaries and payload values remain under `projections.conversation.terminal`, and
conversation application, projection, and persistence packages import no route module.

JSON and streamed turn lifecycles now live under
`application/conversation/turn_execution`. Its typed services coordinate request preparation,
planning, evidence, generation and stream collection, busy input, verification, response
completion, persistence, metering, and user-context projection without importing Starlette,
provider adapters, or route modules. `chat.py` retains authentication, bounded JSON parsing,
application error-to-status mapping, `JSONResponse` delivery, route binding, and reviewed
compatibility imports.

`chat_stream.py` now retains only authentication and bounded request transport delegation,
pre-stream application error-to-status mapping, `StreamingResponse` construction, SSE encoding,
heartbeat bytes, sequence and revision fields, and connection-close cancellation through async
iterator teardown. The application event owns the canonical answer `revision`; the route adds a
separate monotonic `seq` for wire-frame order and preserves the revision unchanged.
`chat_registration.py` owns registration, `chat_stream_protocol.py` owns the
SSE protocol, and `chat_stream_request.py` owns request transport. The chat family is structurally
transport-only while preserving SSE frame order, replay, interruption, cancellation, history, and
terminal payloads.

## Change lineage projection boundary

The SD-06 Operator projection owns bounded summary and detail views over canonical immutable
Change lineage under `fdai.delivery.operator_api.projections.change_lineage`. It is read-only and
request-local, preserves candidate-only learning and zero execution or promotion authority, and
performs no provider I/O or persistence.

## Immutable app composition

Issue 72 keeps `OperatorApiConfig(**kwargs)` as the bounded compatibility constructor and projects
it through `split()` before any route registration. `OperatorApiValues` contains only inert,
environment-derived values. `OperatorApiRuntimeBindings` groups process-local dependencies into
stream, projection, lifecycle, read-view, conversation, governed-route, and fixed-HTTP records.
Each registration function receives only its capability record rather than the legacy aggregate.

All records are frozen. Mapping inputs are copied into read-only views, and intentionally shared
providers must reference the same object across their consumers. `OperatorApiComposition.validate()`
checks those shared references and required cross-group pairs before a route is appended or a
lifecycle callback starts. The records contain neither raw provider credentials nor Thor's
executor identity. Production and interactive local composition continue to build the same legacy
constructor and enter the same split and validation boundary, so no synthetic production fallback
or venue-specific route model is introduced.

Route methods, paths, names, registration order, authorization, CORS, response payloads, and
availability defaults remain unchanged. Rollback moves the immutable record definitions and
validation back into `app/config.py`, removes `app/composition.py`, and leaves the legacy
constructor, `split()` mapping, public `main` facade, and registration signatures intact. This
reverses physical ownership without a wire or caller migration.

| Package | Current responsibility | Migration rule |
|---------|------------------------|----------------|
| Root | Public facades and foundational contracts | Preserve until a classified replacement exists. |
| `adapters/` | Concrete Operator API provider implementations outside HTTP routes, including the independently owned shared Kafka observation consumer | Keep provider I/O behind application contracts and commit stage/runtime records only after validation and Live/Agent fan-out. |
| `adapters/conversation/` | Azure and OpenAI-compatible narrator transports plus web-search startup construction | Import through explicit modules; keep credentials, endpoints, deployment selection, and transport outside application and routes. |
| `app/` | Shared ASGI assembly, middleware, registration, and lifespan | Retain as the HTTP composition boundary. |
| `application/` | Typed process-local, non-authoritative application coordination | Retain until service-graduation evidence justifies a process boundary. |
| `application/conversation/` | Process-local conversation planning, server policy resolution, one-shot JSON execution, response completion, capability visibility, strict intent classification, busy-input steering and interruption, and capabilities outside HTTP transport | Retain in-process until service-graduation evidence exists; keep HTTP and SSE transport responsibilities in routes. |
| `application/conversation/turn_execution/` | Typed, Starlette-free JSON and streamed turn request preparation, planning, evidence, generation, verification, persistence, metering, and completion coordination | Import through its explicit facade; keep authentication, body parsing, status mapping, JSON/SSE encoding, heartbeat, sequence, revision, and response delivery in routes. |
| `application/conversation/capabilities/` | Typed process-local agent delegation, runtime-skill, configuration-drift, web-search, and read-model capabilities grouped by domain | Retain as the non-authoritative capability owner; use injected read-only runtime and provider contracts. |
| `application/conversation/capabilities/inventory/` | Typed inventory queries, deterministic compilation, semantic grounding, and provider-read coordination | Import through its explicit package facade; keep JSON, SSE, authentication, and history in routes. |
| `application/conversation/backend/` | Provider-neutral backend contracts and request-local latency routing | Import through its explicit facade; keep provider implementations in adapters. |
| `application/conversation/claims/` | Deterministic answer-claim extraction and bounded evidence verification | Import through its explicit package facade; keep JSON, SSE, and authentication in routes. |
| `application/conversation/verification/` | Deterministic terminal answer verification and bounded evidence rendering | Import through its explicit package facade; keep wire behavior and authentication in routes. |
| `application/conversation/evidence/` | Operational evidence resolution, provenance, branch lifecycle, and authority-preserving merge | Import through its explicit package facade; keep JSON, SSE, authentication, cancellation, and history in routes. |
| `application/conversation/post_generation/` | Quality review, verification, history persistence coordination, terminal payload validation, and post-turn review | Import through its explicit package facade; keep authorization, request parsing, heartbeat framing, sequencing, cancellation, and SSE delivery in routes. |
| `application/conversation/request_preparation/` | Content policy and replay, preferences, document refs, history, prior context, resource and freshness context, follow-up scope, answer plans, and target-agent derivation | Import through its explicit package facade; keep authorization, bounded body parsing, HTTP mapping, SSE sequencing, and transport delivery in routes. |
| `families/cost_governance/` | Authenticated availability, aggregate analytics, disclosure, and exact-revision enablement routes for the optional Cost Governance workspace | Keep raw provider data and action authority outside the family. Only an Owner may write the enablement preference; activation never promotes or executes an action. |
| `dev/` | Interactive local and test-only provider composition | Keep unavailable to production imports. |
| `dev/fixtures/` | Synthetic pytest-only fixtures | Keep outside production composition. |
| `persistence/` | Operator API read-model and conversation-state persistence implementations | Retain behind owned store contracts. |
| `persistence/conversation/` | Principal-scoped transcript, policy-receipt, replay-metadata, and conversation-image lifecycle persistence | Import through the explicit facade and keep HTTP, SSE, authentication, status mapping, and transport in routes. |
| `projections/` | Read-only projection ownership outside HTTP routes | Retain as the owner of migrated families. |
| `projections/audit/` | Audit query and autonomy/FinOps measurement projections | The independent Operator Service owns its equivalent PostgreSQL read model, including bounded `GET /kpi/llm-cost`; keep pricing, executor authority, and Core implementation imports outside that service. |
| `projections/change_lineage/` | Bounded canonical Change-lineage summary and detail views | Import through its explicit facade; keep HTTP, provider I/O, persistence, execution, and promotion outside the package. |
| `projections/conversation/` | Request-local conversation read projections, including screen data, exact document evidence, model traces, trajectory detail, resource response context, and queue-accepted progress metric reduction | Retain in-process until service-graduation evidence exists. |
| `projections/conversation/presentation/` | Value-free layout selection and verified evidence artifact compilation | Import through its explicit facade; keep JSON and SSE behavior in routes. |
| `projections/conversation/inventory/` | Inventory evidence sanitization, result projection, and deterministic rendering | Import through its explicit facade; keep query compilation and provider coordination in the application package. |
| `projections/conversation/terminal/` | Terminal payload, LLM usage, resource-result, and source-failure projections | Import through its explicit facade; keep JSON, SSE, authentication, cancellation, and history in routes. |
| `production/` | Production provider construction and bindings | Reduce fanout incrementally without changing wire behavior. |
| `routes/` | HTTP and SSE transport, route registration, domain request adapters, and classified compatibility facades | Retain as the transport and reviewed facade boundary; conversation lifecycle orchestration stays behind the typed application facade. |
| `streaming/` | Read-only bounded SSE fan-out and fail-closed stage/runtime projection for `/live/stream` and `/agents/stream` | Keep authentication and HTTP response ownership in routes; never infer runtime readiness from keepalives. |

The independent Operator Service exposes authenticated `GET /agents/activity` as the durable, bounded replay source for inventory scans, ontology projection, and current-state reads.
A bounded latency profile preserves only the hashed `read-correlation:<digest>` for a current-state read and stores neither the raw operator question nor resource identity; its latency audit entry remains correlation-free.
The Console loads this projection before applying newer `/agents/stream` frames. Durable and live current-state activity use the same activity id, while durable projection ignores legacy samples without `correlation_ref`.
Both paths validate the same no-authority contract, reject malformed rows or authority-bearing frames, and keep `execution_authority=false`.

`fdai.delivery.operator_api.main` is the public app facade. `read_model` remains a public delivery
contract until a reviewed replacement exists. `fdai.delivery.auth` owns framework-neutral bearer
and Entra verification; `operator_api.auth` and `operator_api.entra_verifier` are compatibility
facades only.
The `main` facade's `busy_input_runtime` re-export is a transitional public seam rather than a new
runtime ownership claim.
`routes.panels` and `routes.reporting` remain transitional public extension seams because current
fork and reporting guidance imports them directly. Other individual `routes.*` modules are
internal implementation paths. A migration uses a per-module forwarding shim only when a
classified compatibility need exists. Runtime-owned agent-state records and event-bus publication
live in `fdai.delivery.agent_activity`, so the headless runtime imports no Operator API streaming
implementation. Provisioning's `streaming.provision_stream` compatibility remains classified
separately. Issue 71 closes the chat wire debts recorded by the baseline. Version 1 semantic frames
require the server-owned request id and integer sequence, known HTTP failures retain a bounded
status and reason, and the producer rejects frames above the browser's 256 KiB limit.

PostgreSQL and Alembic remain the shared migration authority during these moves. A module or route
migration does not create a second schema owner; service-owned schemas and migration lanes require
a separately reviewed boundary.

The workflow route family also owns the Reader-gated `GET /context-selection-comparisons` panel.
It reads bounded context-selection shadow comparisons from the existing tracked-state prefix,
projects only presentation fields, and always declares `read_only` with `mutation_controls: false`.
An empty result is authoritative; a malformed durable record fails closed. Owning design:
[Context Selection Policy](../decisioning/context-selection-policy.md).

Workflow Builder keeps its editable step model, pure draft projection, defensive session decoder, structural validator,
typed visualization, and Preact editor in sibling `workflow-builder.*` modules. Action choices come from the reviewed
ActionType palette, and gate references come from the reviewed Workflow catalog. Control fields follow the server-owned
Workflow contract and are accepted only after the existing validation route checks them. The browser neither publishes
nor executes a saved private draft. The catalog route owns text, category, and step-kind presentation filters plus
selected-node ActionType and control-step inspection; these controls do not rewrite catalog data or grant action authority.

The Operations projection reader owns principal-scoped Process list and journal reads. The Process
transition, approval, and retry projection modules combine the exact Process revision, event journal,
requester, roles, pinned Workflow catalog entry, and durable Var approval state into
presentation-safe requirements and requestable transitions. The workflow family adapter repeats
the same pure precheck under the Process row lock before it writes an inert proposal. None of these
modules consumes the proposal, changes Process state, approves, or executes.

## Core and delivery map

- [`services/core-control-plane/src/fdai/core/conversation/`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation)
  - `coordinator.py` owns the Layer 2 `ConversationCoordinator` orchestration.
  - `tool_arguments.py` owns pure canonical-verb argument parsing and grants no tool authority.
  - `read_plan.py` owns bounded-plan validation, serial read execution, result aggregation, and
    identity-scoped high-signal conflict detection.
  - `contextual_translation.py` owns scalar argument provenance over current and prior turn text.
  - `grounded_answer_validation.py` owns conservative canonical-ID, numeric, timestamp, freshness,
    and exact-reference checks over narration and immutable tool authority.
  - `tools.py` defines `SystemConsoleTool` and implementations that delegate to Layer 1 modules.
  - `narrator.py` defines synchronous intent, contextual, proposal-only read-plan,
    zero-execution clarification, and presentation-only grounded-answer protocols.
  - `session.py` provides the disposable core/CLI `ConversationSession` projection. The
    principal-scoped `ConversationHistoryStore` owns production transcripts.
- [`cli/`](../../../cli): see the [CLI guide](../../../cli/README.md) for presentation and authentication contracts. `src/operator-api-session.ts` owns loopback bootstrap and memory-only opaque bearers; it neither resolves Azure identity nor accepts caller-supplied tokens.
  - `src/repl.ts` owns IME-safe `POST /chat`; `src/cockpit.ts` publishes self-describing live SSE screen snapshots to the same coordinator. `src/cockpit-state.ts` reduces structured `StageFrame` tiers and audit outcomes for display only, without reading operator questions, selecting intent, or granting authority. Its exact semantic-scan baseline entry covers that reviewed machine-record responsibility; unreviewed natural-language judgment paths remain blocked.
  - `src/terminal-capabilities.ts` checks TTY geometry, color, and reduced motion; noninteractive, dumb, or undersized terminals use deterministic plain text.
- [`services/core-control-plane/src/fdai/core/conversation/channel_gateway.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/channel_gateway.rs)
  authenticates senders, claims message idempotency keys, calls the coordinator, and persists the
  complete response before provider send when durable delivery is configured.
- [`services/operator-service/src/fdai_operator_service//`](../../../services_rs/operator-service/src/)
  - `teams.py` normalizes Bot Framework activities after bearer-token verification and uses an
    injected reply publisher. It never trusts a payload-supplied reply URL.
  - `slack.py` verifies timestamped signatures, rejects replayed or bot-authored events, normalizes
    messages, and uses an injected reply publisher.
  - Slack, Teams, and web attachment contracts converge through
    [conversation attachments](conversation-attachments.md). A dedicated WebSocket adapter remains
    optional.
- [`current_time.py`](../../../services_rs/operator-service/src/)
  resolves current-time questions from an injected aware clock and principal IANA timezone.

## Operator API route ownership

- `application/conversation/backend/` owns the provider-neutral backend contract, prompt-policy
  error, bounded latency routing, failover, and multimodal dispatch. It does not own provider I/O,
  HTTP, SSE, authentication, or durable state.
- `adapters/conversation/` owns Azure workload-identity and OpenAI-compatible provider calls,
  response validation, metering transport, resolved-model loading, and backend construction. It
  does not own route authorization, JSON or SSE delivery, or conversation history.
- `application/conversation/claims/` owns deterministic claim extraction, evidence matching, and
  evidence manifests. It does not own HTTP, SSE, authentication, or durable state.
- `application/conversation/verification/` owns terminal answer integrity, deterministic evidence
  verification, and bounded verification prose. It does not own HTTP, SSE, authentication,
  cancellation, or durable state.
- `application/conversation/capabilities/inventory/` owns typed inventory queries, compilation,
  semantic grounding, and provider-read coordination. It does not own HTTP, SSE, authentication,
  history, rendering, or inventory writes.
- `application/conversation/evidence/` owns read-only operational evidence resolution, provenance,
  canonical branch ordering, and authority-preserving merge. It does not own HTTP, SSE,
  authentication, cancellation, history, or durable state.
- `application/conversation/post_generation/` owns ordered quality review, verification, terminal
  validation, history persistence coordination, and post-turn review. It does not own HTTP,
  authentication, request parsing, heartbeat framing, SSE sequencing, connection cancellation, or
  transport delivery.
- `application/conversation/request_preparation/` owns content-policy validation and replay,
  preferences, document refs, history assembly, verified prior context, resource and freshness
  context, follow-up scope, answer planning, and target-agent derivation. It does not own Request,
  HTTP status mapping, authorization, SSE sequencing, cancellation, or transport delivery.
- `application/conversation/planning.py` owns bounded shadow planning task start, metadata, and
  drain. `application/conversation/busy_input.py` owns safe-boundary steering and active narrator
  interruption only. Neither owns connection cancellation, core busy-input authority, action
  state, or durable state.
- `application/conversation/capabilities/` owns action, prior-context, current-time, source,
  readiness, knowledge, metering, log, network, subscription-health, T2 recovery, behavior, and
  read-model helpers. `application/conversation/` owns turn and intent-graph planning, prompt
  assembly, public-web intent, and vision validation. Neither package imports `routes`.
- `projections/conversation/presentation/` owns value-free presentation plans, verified evidence
  artifact compilation, bounds, and localized labels. It does not own HTTP, SSE, authentication,
  cancellation, terminal delivery, or durable state.
- `projections/conversation/inventory/` owns inventory evidence sanitization, result projection,
  and deterministic rendering. It does not own provider selection, query compilation, HTTP, SSE,
  authentication, history, or durable state.
- `projections/conversation/terminal/` owns terminal verification-frame and payload assembly,
  measured LLM usage rendering, durable result context, and bounded public terminal summaries. It
  does not own HTTP, SSE sequencing, authentication, cancellation, history, or durable state.
- `projections/conversation/stream_metrics.py` owns queue-accepted aggregate progress reduction.
  It does not own frame sequencing, queue admission, cancellation, transport, or durable state.
- `projections/conversation/` owns incident-dossier and RCA rendering, including the additive typed
  cause domain that old or unsupported audit values project as `unknown`. It also owns bounded
  execution-output projection, provider-receipt projection, tool-progress reduction, current-screen
  T0 rendering, redacted model traces, trajectory-detail replay, and resource-follow-up response
  projection. These moved internal helpers have no compatibility shims and no action authority.
- `routes/chat_stream_request.py` owns authorization, Content-Length and raw-body bounds, JSON-object
  parsing, application-error to HTTP mapping, and the SSE preparation adapter.
- `application/conversation/turn_execution/` owns one-shot JSON request preparation, planning,
  evidence, generation, verification, persistence, metering, and terminal completion through typed
  dependencies and results. It imports no Starlette, route, or provider-adapter module.
- The five-file `chat*.py` structural inventory contains `chat.py`, `chat_registration.py`,
  `chat_stream.py`, `chat_stream_protocol.py`, and `chat_stream_request.py`. `chat.py` owns only
  JSON HTTP transport and compatibility binding. `chat_stream.py` owns only SSE transport and maps
  application revisions into transport-sequenced frames. The other three files remain
  registration, SSE protocol, and request-transport owners respectively.
- `application/conversation/capabilities/knowledge_context.py` reads exact prior-turn runbooks,
  source freshness, consented memory,
  and materialized learning without writing state.
- `application/conversation/vision_prompt.py` projects validated images.
- `routes/` retains JSON and SSE envelopes, authentication, HTTP and SSE status mapping, frame
  sequencing, connection cancellation, route registration, and HTTP handlers for graph,
  data-source, and readiness projections.
- `read_investigation_responder.py` renders registered Heimdall read intents from typed evidence.
  Missing evidence produces an explicit unavailable answer. `read_investigation_catalog.py` blocks
  startup when catalog IDs, ownership, or plan bindings drift.
- `routes/rule_catalog.py` exposes a read-only active/discovery Rule reference projection. It uses
  semantic ranking only from a catalog-matched active generation and otherwise returns lexical
  results with an explicit degraded state. Reader-gated `POST /rules/search` invokes the exact
  `catalog.search_rules` ontology function and returns retrieval plus function receipts without
  evaluation or execution authority. Generation publishing remains outside API startup.

English and Korean presentation literals use NFC UTF-8. Escaped Hangul is accepted only for exact,
rationale-bearing code-point behavior. This representation does not change machine values,
evidence authority, locale selection, or typed-pipeline decisions.

Scheduler Runs, Automation Blueprints, Scheduled Continuations,
[governed trajectory datasets](governed-trajectory-datasets.md), and
[execution backend status](execution-backends.md) expose read-only metadata. These views contain no
enable, submit, retry, cancel, cleanup, execute, or approval controls. They omit credentials and
Thor's identity and keep commands outside the SPA.

[`tools/chat.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/tools/chat.py) is the headless JSONL development harness for the core
coordinator, not a second policy implementation.

## Settings, components, and account identity presentation boundary

The Console settings routes and static design mocks share Calm Slate control tokens and presentation primitives. Desktop forms use a compact 34 px standard height and 28 px action height, touch layouts use 44 px targets, and Settings keeps browser-local preferences, account preferences, deployment policy, evidence, and authority visually distinct without changing persistence or authorization.
`console/src/routes/dashboard-v2.tsx` and `dashboard-v2.css` own the Resource dashboard's compact returned-scope presentation. Provenance and snapshot time remain visible, every count remains a filtered native link, and the low-height desktop strip reflows at narrow widths without changing recorded data, authorization, or execution authority.
`console/src/components/account-menu.tsx` owns signed-in account presentation, displays the MSAL name and username, reads FDAI roles only from the server-verified `GET /iam/self` projection, and links to IAM. `console/src/auth.ts` opens the Entra account picker without a login hint for same-tenant selection, then returns through normal token acquisition and IAM authorization. The component does not switch directories, grant capabilities, or receive provider credentials.
In the Rust Console, `console_rs/assets/js/shell/01b-account-menu.js` owns the same header surface and reads only `GET /api/v1/auth/self`; [Console Account Menu](console-account-menu.md) defines its identity fields, sign-out behavior, and optional profile photo and organization name.
`console_rs/assets/js/shell/01c-first-discovery.js` owns the screen for the first resource discovery and reads only `GET /api/v1/settings/first-discovery` and its `subscription` route; [Console First Discovery](console-first-discovery.md) defines when it opens and what Core measures.
`console/src/browser-notifications.ts`, `console/src/components/browser-notification-control.tsx`, and the scope-fenced `console/public/notification-sw.js` own the client-local notification module; [Console Web Notifications](console-web-notifications.md) defines its complete selection, capability, delivery, acknowledgement, recovery, and authority contract. Approval alerts open the live approval queue and denial or failure alerts open correlated Audit. Every delivery-ledger mutation uses one origin-wide short-lived Web Lock, and a re-enabled control derives its visible delivery state from the retained ledger.
Visible-heading components use `title` only for rendered heading content. Native HTML `title` bubbles remain limited to accessibility-compatible elements, and all other contextual help uses the shared Tooltip component.
The static component gallery reads contracts from `mocks/ui/assets/component-registry.json` and presents each specimen before its owner, source, states, usage guidance, responsive behavior, accessibility contract, and product references. A missing or invalid registry blocks documented status instead of inferring canonical status. The gallery remains synthetic presentation evidence and grants no Console, Operator API, or executor authority. [Command Deck Conversation Layer](command-deck-conversation-layer.md) owns the portable conversation roles, their reference study, and its replay and navigation behavior.

## Boundary invariant
`core/conversation/` imports protocols only. Azure SDK, HTTP, Bot Framework, and provider calls live
under `delivery/`. Conversation presentation never becomes execution authority.
The `/rules` catalog, `/code-security` review panel, and framework drawers (`rule-catalog-*`,
`best-practice-controls-*`, `caf-controls.tsx`, `mcsb-controls-*`, `wara-controls.tsx`,
`msrc-csaf-controls.tsx`, `code-security.tsx`) publish `SECURITY_AND_RULES_GLOSSARY`,
`console_security_posture`, selected guidance summaries, diagram flows, and verification/caution
steps to `usePublishViewContext` and render shared `IllustratedGuidanceContent` with
permalink/ID/brief copy actions without granting assessment, approval, or execution authority.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/operator-console-module-map.md) |
| Console framing, settings, operations, RBAC, and safety | [Operator Console](operator-console.md) and [Console Operations](console-operations.md) |
| Runtime model and DI seams | [Operator Console runtime model](operator-console-runtime-model.md) |
| Durable channel delivery | [Durable conversation delivery](durable-conversation-delivery.md) |
