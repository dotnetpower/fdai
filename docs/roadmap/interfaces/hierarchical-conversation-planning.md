---
title: Hierarchical Conversation Planning
---

# Hierarchical Conversation Planning

This design replaces the single-tool semantic turn plan with one bounded intent graph for simple, compound, multilingual, and multimodal FDAI Console questions. The graph has no execution authority. Deterministic validation binds each read goal to an available capability, and Bragi renders only evidence and verified limitations.

> Scope: This path is read-first. A write request can produce a typed draft only. Existing safety, human approval, rollback, impact-scope, and audit gates remain authoritative.

## Design at a glance

![Design at a glance. The main stages are Text, screen, image, document, Bounded context resolver, T1 mini-model intent graph, Deterministic graph validator, Available capability binding, T2 reasoner retry, Read task DAG, Evidence ledger, Claim verification, Bragi presentation.](../../diagrams/generated/fdai-roadmap-interfaces-hierarchical-conversation-planning-01.en.svg)

The T1 mini-model interprets language and proposes a graph. It sees only capabilities available to the current principal and deployment. The validator blocks unknown capabilities, cycles, unresolved dependencies, invalid arguments, scope invention, and writes outside a confirmation draft. T2 is never the first semantic planner. Core retries one frame or plan stage with T2 only when the T1 model or provider is unavailable and the active typed policy permits that exact stage. Schema, build, manifest, and frame-plan verification failures terminate as clarification, unsupported, or held without T2. A valid T1 clarification, action draft, scope denial, or evidence-execution hold also never spends T2 capacity. Golden campaign requests select the separate `golden_campaign_no_t2` profile, so provider unavailability cannot trigger a campaign fallback.

Schema repair is a separate bounded T1 binding, not a global prompt replacement or T2 escalation. Core invokes it at most once for an incomplete schema count or exact declaration subject. A complete `query.manifest` list with no targets, no ambiguity or secondary intent, and exactly `readable` plus one of `object_types`, `interface_types`, `link_types`, `action_types`, or `function_types` bypasses repair. The manifest-list prompt pack proposes this shape in either locale; it never reduces counts, details, instances, mixed kinds, or additional requirements to a list. A targetless schema proposal that leaves a stated catalog Resource subtype unexplained is not complete. When the utterance states one unambiguous `Resource.type` value outside an exact Resource identifier, Core returns a typed subject clarification instead of listing or counting declarations. The gate compares the accepted meaning with the server-grounded value span and never selects another intent. Repair remains read-only and schema-family-bound, passes the same capability/span validation, and adds one attributable model observation. Invalid or unavailable repair retains the primary fail-closed outcome. No utterance phrase or keyword selects this binding.
Before repair, Core can normalize one redundant structural label without interpreting its text: when one instance goal carries two filters with the same closed role, one cites a PROPERTY mention, another cites an allowed typed operand, and nothing else references the PROPERTY mention, Core removes only the redundant filter and accounts its span as context. A sole or referenced property filter, a competing reading, or a missing typed operand remains invalid, so equivalent `type = value` and `location = value` forms require no lexical matching or constraint loss. An Owner can enable aggressive read-only T2 recovery from Runtime policies. The setting defaults on in development for local demonstrations and off in staging and production until promoted with measured assurance evidence. It is read for each interactive turn, so changing it does not require a Core restart. When enabled, Core gives the configured T2 planner one bounded retry after T1 cannot produce a usable frame or plan. Eligible clarification is a typed Resource identity, subject, or measure hold; server-bound scope and purpose holds are excluded. The retry receives only compact typed recovery context: the failed stage, trigger, and safe validation reason. It does not receive provider output or hidden reasoning. The deterministic frame and plan verifier remains mandatory. If T2 still requires clarification, Core returns the original T1 clarification rather than a lower-confidence guess; a later plan failure remains an honest unavailable result. Action drafts, scope and authorization denials, `golden_campaign_no_t2`, evidence verification, and execution authority remain unchanged. The request profile is evaluated before the runtime setting, so `golden_campaign_no_t2` always wins. T2 may produce a better verified read plan, but it cannot invent a resource identity, relationship, or evidence item to avoid an honest limitation. Each turn records the effective setting and escalation trigger in operational logs.

A compact T1 conversation preflight runs before manifest loading and full semantic judgment. It sees
the utterance, locale, bounded recent context, and trusted Bragi profile, but no ontology capability
catalog. The schema keeps `social_act`, operational signal, context dependency, typed operational window,
and a bounded operational-family proposal as independent axes. A high-confidence context-independent greeting or
self-introduction in an unbound conversation may return its model-authored response directly,
including a repeated greeting after earlier turns.

The preflight also runs on the first turn. An explicit or context-dependent operational signal
enters the verified semantic path without paying for the adaptive explanation planner first. A
turn whose preflight sets no operational, knowledge, thread, or social signal requests nothing
typed, so it also enters the verified path; the adaptive planner never answers it without a read. A
mixed request remains adaptive so its knowledge and operational goals stay separate. For reviewed
families, including one exact Resource current-state request, preflight can propose source-grounded targets and bounded facets. Core reuses that
proposal only when the turn is explicit, context-independent, at least 0.75 confidence, bound to the
current utterance and proposal digests, and valid for the family-specific shape. One-hour targets
also require an explicitly past source expression; directionless or future wording retains full
judgment. F2 accepts a deployment name, not an ARM resource ID,
because its deterministic compiler filters `Resource.name`.
Gateway preflight reuse validates an explicit past-hour target or uses the server-owned adjacent
15-minute comparison windows for a current-symptom request.
When an exact Resource name cannot be resolved, a plan may run an independent candidate read only
for Resource types already established by the typed frame. Core ranks the authorized observed names
deterministically and keeps the terminal as an evidence hold. It can suggest bounded names, but it
never substitutes, selects, or retries a candidate without a new operator choice.
Targetless recent-state requests follow a separate collection path. When accepted typed judgment
requests recently changed Resources and a bounded result count, Core applies the server-owned recent
window, reads the secured Resource collection, and queries durable operational-state transitions.
It orders the transitions by bitemporal recency, keeps the newest transition for each Resource, and
returns no more than the requested count. Missing or incomplete transition evidence produces an
explicit evidence outcome instead of an exact-target clarification.

Mixed, contextual, ambiguous, low-confidence operational, stale, and unsupported preflight proposals continue to full semantic judgment. A malformed or unavailable configured preflight is held without another preflight model call, and a low-confidence pure general route is also held. A known operational family paired with a mixed or contextual signal is a semantic inconsistency, not an incomplete schema family. Core records that bounded failed attempt and continues an operational turn through full semantic judgment without a repair retry. Whether
meaning came from verified preflight or full judgment, Core narrows model-facing descriptors to the minimum reviewed set for subscription
inventory documents, Resource configuration comparisons, or gateway diagnostics. Unknown families retain the complete-manifest fallback.
Descriptor narrowing never grants capability or authority; every selected declaration still comes from the exact principal manifest and the resulting plan still passes the ordinary verifier. Before full judgment, Core preserves selector rank while bounding the candidate-only capability projection to 32 KiB. When the utterance states one unambiguous catalog `Resource.type` value, the `Resource` capability also carries `stated_values` with the exact source span, the stated text, and the catalog values it grounds. Core adds this candidate evidence only when every projected capability still fits the same bound, and it never selects an intent, widens scope, or grants authority. A full-judgment subtype list uses `query.contextual_resources` with one source-spanned `resource_type_filter` target and the `resource_collection` and `list` facets; the server-owned stated-filter compiler binds it to a verified `Resource.type` predicate. That compiler refuses a contextual list that also carries a secondary intent or a state requirement, so a name and type list never silently drops them. Resource collection preflight still classifies the turn as operational, but it no longer supplies the final candidate judgment. These questions continue through capability-aware full judgment so a catalog-free shortcut cannot drop independently requested properties. A `resource_state_list` frame accepts only facets the state query can answer; unsupported count, IAM, or provider-property facets fail closed before execution. After a Resource event-history proposal, including an unaccepted proposal, Core can narrow frame descriptors to `Resource` and `query.resource_event_history`; this changes only model context, while acceptance and the ordinary verifier remain mandatory.
Before Core accepts `query.resource_state_inventory`, a distinct T2 model independently repeats the bounded semantic judgment. T1 and T2 must match on intents, targets, forbidden actions, facets, unresolved meaning, document evidence, discourse, and action posture. Missing, failed, low-confidence, ambiguous, or disagreeing review returns typed unavailability before I/O. This replaces utterance regular expressions and grants no authority. When full semantic judgment runs, an operational summary frame requires an accepted matching judgment. A low-confidence, rejected, or malformed judgment cannot re-enter through a later subscription or Resource summary frame. Direct state and health lists require one exact primary intent with no dropped secondary intent; a combined-condition summary requires the exact state-and-health intent set. Exact Resource targets cannot widen to collection summaries, while declared Resource type values and groups remain collection scope. When no judgment boundary exists, a model frame still cannot bypass named-scope or independently source-grounded exact-target detection, reduce a competing Service Health request to subscription identity, or create a combined condition unless deterministic catalog and descriptor matching grounded both constituents. Catalog and descriptor state matches are unioned, while a source span assigned to Health authority cannot also gain inventory-state authority. Targetless subscription summaries reject both typed targets and a named subscription written before or after the English `subscription` noun, including a bounded Unicode name. Exact Korean request predicates are treated as prose without hiding legitimate Unicode names; generic Korean determiners and descriptive continuations remain current-scope references. A phrase that only places a question in the whole subscription, such as in the subscription or 구독에 있는, restates the scope every answer already has, so the form and the blind constraint readers leave it out.

General explanations, conceptual comparisons, and recommendations use a one-shot knowledge path only when independent of environment evidence. One preflight model authors `knowledge_signal` and bounded `general_answer`; Core validates confidence, input/proposal digests, model/prompt provenance, profile digest, locale, and no-authority fields.
This path runs no adaptive stages, independent review, verification, T2, ontology query, or provider read. Malformed or unavailable preflight holds without repair or another model call. Unreviewed answers retain `quality_status=limited` and cannot claim operational verification.
Server-scoped metadata is evidence-dependent even without a time word: principal-visible declarations, active releases, registered capabilities, enabled catalog entries, and operator permissions require the authenticated manifest or catalog. The schema-scope prompt pack keeps such questions operational with `knowledge_signal=none` and `general_answer=null`; unsupported compact families use `operational_family=none` and full semantic judgment instead of asking the user to supply server-owned policy. Deployed Resources are not declarations: a list of current Resources of one subtype, category, or product abbreviation is a `resource_collection` read, while a request that names a declaration kind stays a schema request even when it also names a Resource subtype.
Concept definitions remain general knowledge in both English and Korean. Terminology alone never selects an operational route; mixed knowledge/environment requests retain adaptive multi-goal planning. These are model instructions, not utterance keyword routing or authorization.
The Operator's initial label says it is determining the answer path, not that every turn needs an investigation plan.

Known operational families use a dedicated 544-token frame prompt instead of the general semantic
frame prompt. Their complete schema-inclusive system and user request has a 64 KiB hard ceiling.
Core records the prompt profile, system and user character counts, total request bytes, candidate
count, and stage without recording prompt or evidence content. An oversized request holds before
provider I/O.

Full model-backed semantic judgment remains the fallback for every family or meaning that the
restricted preflight contract cannot prove. A social expression combined with an operational
request stays on that full path, while `social_act` is retained only as no-authority planning
metadata. Runtime code never substitutes a canned success answer or uses deterministic text
matching to select a capability. The one-hour expression check only verifies a model-proposed typed
time value. No path gains execution authority.

## Adaptive explanation contract

An interactive turn may combine a social act, general knowledge, required operational evidence,
and optional environment examples. These are separate answer goals, not exclusive chat modes.
A schema-validated model selects the goals from the complete utterance and bounded history.
Required knowledge goals cannot select an operational-only route unless a governed action or
pending decision explicitly owns the handoff. Contradictory plans stop before operational queries.
Conversation entry mode, keywords, and the selected agent never grant a route or execution authority.
Pure operational, pending-decision, and incident-bound requests retain the existing verified path.
Pure, context-independent general knowledge terminates before this multi-goal planner through the
one-shot path above.

The adaptive path has a distinct `advisory_response` terminal contract and does not manufacture an
operational query receipt for knowledge. An accepted `action_requirements` judgment can use this
terminal for targetless incident-mitigation requirements only when a source-grounded `Incident` ObjectType, `advise_only`, and the requirements facets match the principal manifest. Core returns a
bounded checklist for identity, evidence, safeguards, approval, audit, rollback, and independent
verification without creating a draft or authority. An actual `draft_only` mitigation request
without an incident ID returns one typed clarification. Missing optional examples leave general
knowledge usable; operational evidence stays explicit, and Korean answers use polite endings.

The `1.6.0` request and projection contracts use `version-negotiated` compatibility, not
`additive-ignore-unknown`: conditional relationship and advisory evidence checks stay enforced.
The legacy translator and its matrix proof cover generic non-semantic envelopes only; semantic
requests and advisory results cannot be downgraded. Upgrade accepting consumers before enabling
these payloads. Offline compatibility fixtures exercise the declared producer version and do not
replace live rollout evidence.

The common conversation policy, exactly one server-owned Pantheon role, locale, and verified
relationship context select bounded stage-specific prompt layers, including the architectural
security baseline in `rule-catalog/prompts/base/adaptive-common.v1.yaml`. User prose, prior turns,
attachments, and tool output remain data rather than system instructions. Mapping a human to an
agent changes relevant context, never RBAC, approval, or executor identity. Explicit target and
durable session binding take precedence over a relationship suggestion.

One independent review checks goal coverage, contradictions, unsupported operational claims,
and role consistency. A permitted stronger-model refinement can occur at most once, followed by
independent verification. A model confidence number alone cannot publish an operational claim.
Time, call-count, input/output, and aggregate token budgets bound the entire adaptive turn.
Provider rate limits, cancellation, and deadline expiry end the attempt without an unbounded retry.
Unsafe or unreviewed drafts are not rendered as verified answers.

Design critique: a generic fallback after a failed operational query would hide denials and
invent evidence. The revised design selects advisory goals before query planning, never converts
an authorization failure into an ungrounded answer, and preserves the normal action-draft path.
The shared policy is versioned once, but classifiers, authors, and independent reviewers receive
different minimal stage inputs. This avoids both contradictory agent copies and a giant universal
prompt. This implementation starts without any live model invocation or promotion-state change.

### Shared turn limits

The same budget follows verified reads and governed handoffs into their Azure model adapters.
Each physical request reserves input bytes and output tokens before dispatch, then reconciles
measured usage. Failed attempts retain their reservation. Read scopes cancel and await active
provider work; a provider failure cannot start another candidate in that scope.

| Limit | Default |
|-------|---------|
| Answer goals and evidence reads | Six goals, at most two read goals |
| Model calls | Five total, including nested query planning; reads reserve two calls for answer and review |
| Aggregate tokens | 48000, with conservative pre-dispatch reservations |
| Time | 60 seconds per turn and 20 seconds per adaptive stage |
| Stronger-model refinement | At most one, followed by independent verification within the same budget |

Missing ontology state or an invalid operational catalog does not disable an independently valid general explanation service.
A successful evidence read still cannot support prose that the reviewer omitted or rejected. That goal keeps an explicit limitation while supported knowledge remains visible. Bounded raw-evidence fallback includes Markdown delimiters in its output limit. Governed handoffs retain model observations without counting them twice.
Outstanding review issues keep quality incomplete even when goal coverage is complete, so a permitted refinement is not skipped merely because the reviewer also marked coverage complete.
A read that the adaptive plan hands back to the semantic path, with the `legacy` route and no action request, is an ordinary semantic turn: it keeps that path's own stage bounds and the turn's remaining deadline instead of the adaptive five-call ceiling. Under that ceiling the handoff was left with four calls for preflight, judgment repair, frame, and plan, and the turn held as budget exhaustion. Governed action handoffs and their explanations keep the shared budget. An adaptive answer also records the routing preflight call that preceded it, so the turn's model trace lists every call.

## Typed evidence plan in the released Console chat

Released Console chat uses a smaller path than the intent graph above. A model proposes a typed plan,
fixed code reads the records, and the answer uses only those records. The path has no execution
authority.

1. **Plan:** `console_rs/src/domains/chat/planned_evidence.rs` sends the question and recent turns to
   `POST /chat/evidence-plan`
   (`crates/adapters/fdai-http-runtime/src/axum_server/evidence_plan_route.rs`). The model receives the
   complete lists of record sources, resource types, groups, metrics, and action types. It returns one
   intent and up to four lookups.
2. **Check:** `crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs` parses the plan.
   It drops values that aren't in the lists and reports them as unmatched. The Console repeats this check.
3. **Read:** `console_rs/src/repos/chat/evidence_lookup/` runs fixed, read-only SQL for each lookup. Each
   result separates the total from the rows listed. A failed read is reported as unknown, not as zero.
   A resource list shows 40 entries at a time, and a follow-up question such as "show the rest" continues
   it.
4. **Answer:** The model writes the answer from those records. The claim check in the same
   `conversation_grounding` directory reviews it.

If no plan arrives within 7 seconds, or no model is available, chat reads only the records of the names
that the question states exactly. A question without a name uses the earlier evidence path.
Greetings, slash commands, and turns with a file attachment skip the plan.

An order in chat, such as a change, an incident, or a report schedule, doesn't run anything.
`console_rs/src/domains/chat/planned_orders.rs` prepares a form with the values that the operator named.
The answer is a fixed sentence that no model writes.
The operator sends the form to the existing endpoint for that feature, and that endpoint checks the role.
A change also needs approval from another person. Chat shows no form when it can't find the target or
the action.

## Implementation status

### Implementation scope

> **Status:** The Python services behind this table were removed in the Rust cutover on 2026-12-08.
> Rows corrected on 2026-12-26 name the Rust code that covers all or part of the area, or say that
> nothing replaces it. Their notes still describe the removed implementation. Other rows weren't
> rechecked. No tests were run for the Rust code named here.

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Typed-filter structural normalization and guidance | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: `semantic_reasoning_normalization.py`, `semantic_reasoning_repair.py`, `semantic_reasoning_review.py`, `semantic_reasoning_review_repair.py`, `semantic_reasoning_shadow.py`, and `semantic-question-form-azure-resources.v1.yaml`; English and exact Korean structural regressions; authenticated Browser Entra reproductions | Closed predicates normalize redundant labels, detached operands, and one isolated inverted ObjectType/ResourceType pair. The active pack requires `type` and `location` labels in their filter cues, types values as `resource_type` and `region`, and keeps Resource as subject. Core issues a names-only receipt for a domain-valid typed filter cue only when it overlaps no mention. The profile reserves 16,640 conservative system tokens. Blind review remains complete for every non-label role; no runtime lexical meaning or authority is introduced. |
| Schema-scoped preflight and Resource subtype routing | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: `conversation-preflight-schema-scope.v2.yaml`; active preflight and judgment profiles v5; [`semantic_catalog_value_mentions.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/semantic_catalog_value_mentions.rs); [`semantic_manifest_planning.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/semantic_manifest_planning.rs); [`semantic_target_candidate_planning.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/semantic_target_candidate_planning.rs); [`semantic_ontology_answers.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai_core_service/semantic_ontology_answers.rs); focused contract, planning, processor, prompt, log-capture, and production-binding tests | Bounded live T1 comparison retained five baseline results (three correct) and six treatment results (all correct). Version 2 keeps current Resource subtype, category, and product-abbreviation lists as `resource_collection` reads. Stated catalog `Resource.type` spans reach judgment as candidate evidence; unexplained targetless schema proposals clarify, contextual lists cannot drop a secondary intent, state, or name fragment, and manifest lists render readable names or fail closed. Authenticated local Browser Entra turns after restart confirm the corrected Console answers; this does not certify every query shape. |
| Adaptive explanations and verified examples | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: `adaptive-plan.v4.yaml`; `adaptive-answer.v2.yaml`; `adaptive-review.v2.yaml`; focused prompt and runtime checks; authenticated Browser Entra comparison turns | Mixed knowledge/operational goals, fixed-role prompts, expiring relationship proofs, independent review, bounded refinement, and replay-safe presentation are connected. Pure general knowledge bypasses these multi-stage operations. |
| One-shot general knowledge | in-progress | Rust: `crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs` (the `chat` intent needs no records). Former Python evidence, removed on 2026-12-08: `conversation-preflight.v6.yaml`; [`conversation_preflight.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/conversation_preflight.rs); [`semantic_runtime.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/semantic_runtime.rs); focused checks; ten-pass independent reviews; authenticated Korean Browser Entra turns | One confident, current-input- and profile-bound preflight call classifies and authors the bounded answer. Warmed UI variants completed in 3.321, 4.210, 4.319, and 4.691 seconds, each with one `narrator-gpt-5-4-mini` call and no plan, adaptive answer, review, refinement, verification, T2, ontology, or provider read. Output reports limited, no-authority quality. |
| Compact conversation preflight and social narrator | in-progress | Rust: `console_rs/src/domains/chat/part4_friendly_safe_summary_fallba.rs` (greetings and thanks are matched against fixed phrases, not by a model). Former Python evidence, removed on 2026-12-08: `conversation-preflight.v9.yaml`; `conversation-social-narrator.v1.yaml`; act-specific enforce packs; [`conversation_preflight.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/conversation_preflight.rs); [`semantic_judgment.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/llm/semantic_judgment.rs); prompt contract checks and authenticated English/Korean comparison turns | A temperature-zero classifier runs on the first turn and separates greeting, self-introduction, explicit thanks, farewell, general knowledge, acknowledgement, operational, mixed, operational-context, and social-continuity turns before manifest loading. Context-independent general knowledge selects the one-shot answer path; current-environment questions retain verified or adaptive evidence paths. Reviewed operational shapes, including targetless subscription identity, Service Health, recent Resource state-change reads, and positive or explicitly excluded Resource-state filters, can supply provenance-bound candidate judgment fields. Typed output facets are excluded from catalog Resource-type candidates before a unique omitted subtype is recovered. Verified Resource-state rows carry the provider-neutral `resource_group` and `region` fields from observed inventory; a missing value remains `null` and is rendered as `unavailable` rather than inferred. A current-state collection that also requests state-change history retains the typed requirement and stops before provider I/O until a verified join capability exists. |
| Semantic frame, verified plan, and intent graph | in-progress | Rust: `crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs` (typed evidence plan). Former Python evidence, removed on 2026-12-08: `semantic_judgment.py`; `semantic_judgment_grounding.py`; `semantic_action_guidance.py`; `semantic-incident-action-guidance.v1.yaml`; focused semantic, planning, presentation, and Azure/Incident replay checks | Whole-turn proposals remain bounded and authority-free. Accepted targetless incident requirements end as bounded `advisory_response`; a `draft_only` request without incident identity clarifies. Active v9 remains the root prompt, and schema repair stays limited to incomplete typed schema families. The shadow compact comparison retains incident-action and resource-name packs but omits the SRE diagnostic pack to stay within its 8,192-token ceiling; it is not an active runtime profile. |
| Owner-controlled aggressive T2 recovery | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: `conversation.t2_escalation.aggressive_enabled`; Runtime Settings projection; semantic-turn processor; 640 focused backend checks; Console model test, typecheck, production build, and authenticated Settings save | Development interactive read turns default to one bounded T2 recovery for eligible T1 clarification, unavailability, or rejected frame and plan proposals. Staging and production default off pending promotion evidence. The setting is evaluated per turn without a restart, the original clarification is preserved when T2 remains ambiguous, and Golden campaigns, actions, authorization, evidence verification, and execution authority cannot be widened. |
| Model-backed social direct response | in-progress | Rust: `console_rs/src/domains/chat/part4_friendly_safe_summary_fallba.rs` (greetings and thanks are matched against fixed phrases, not by a model). Former Python evidence, removed on 2026-12-08: `conversation-preflight.v1.yaml`; `semantic-judgment.v5.yaml`; [`semantic_planning.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/semantic_planning.rs); [`semantic_turn.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/semantic_turn.rs); [`semantic_turn_processor.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai_core_service/semantic_turn_processor.rs); focused model-routing, usage, redaction, and stream tests | The compact preflight authors direct text for eligible context-independent social turns. Core validates confidence, binding, context dependency, response locale, trusted profile digest, and bounded text before preserving it. Mixed, contextual, pending-decision, ambiguous, bound, and failed preflight cases use full semantic judgment. Direct responses retain measured model usage and identity without a fixed success template or lexical fallback. |
| Principal-scoped governed document RAG | in-progress | Rust: `console_rs/src/repos/chat/evidence_lookup/governance.rs` (word match on stored document text, with no access check per document). Former Python evidence, removed on 2026-12-08: [`semantic_governed_document_planning.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/semantic_governed_document_planning.rs), [`governed_document_reader.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/knowledge/governed_document_reader.rs), [`governed_document_queries.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/ontology_platform/governed_document_queries.rs), focused contract, ACL, runtime, and projection checks | Semantic judgment selects `none`, `optional`, `required`, or `explicit` document evidence. Retrieval filters and revalidates the authenticated principal's exact groups, collection, revision, lifecycle, purpose, and access policy. Required evidence fails closed, while an independent optional document failure can produce only a labeled partial answer backed by completed operational evidence. The current PostgreSQL adapter reports `index_completeness_unverified`, so required and explicit production turns hold until a complete provider generation is bound. Document text remains untrusted and has no instruction or execution authority. |
| Structured causal investigation | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: `semantic_investigation.py`; `semantic_investigation_planning.py`; investigation query-node and presentation tests; focused investigation checks | A target-bound causal diagnosis carries exact source spans, typed entity roles, symptom direction, temporal cues, ordered LinkType sides, competing hypotheses, evidence standard, and answer shape. Core verifies those atoms and compiles entity resolution, multi-hop expansion, aligned windows, topology diff, symptom comparison, and support/refutation waves without a model-authored plan. Generic declared-scope causal evidence keeps the existing bounded plan. If fewer than two hypothesis results reach presentation, the target and symptom comparison remain visible with an explicit evidence limitation instead of a false complete diagnosis. |
| Production Core semantic runtime composition | in-progress | Rust: `console_rs/src/domains/chat/planned_evidence.rs` (plan, read, and check in the Console). Former Python evidence, removed on 2026-12-08: [`wire_semantic_query.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/composition/wire_semantic_query.rs), [`semantic_query_model_targets.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/composition/semantic_query_model_targets.rs), [`bootstrap.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/bootstrap.rs), focused semantic-query composition tests | Azure T1 and T2 planning adapters are bound separately. Principal-scoped manifests, secured ObjectSets, read functions, and bounded DAG execution are composed when prerequisites are available. |
| Versioned cross-service semantic-turn contract | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: [`semantic_turn.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/semantic_turn.rs), [`operator-core-request/1.6.0.json`](../../../crates/contracts/fdai-contracts/src/), [`semantic_turn_processor.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai_core_service/semantic_turn_processor.rs), [`test_semantic_turn_processor.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/test_semantic_turn_processor.py) | Request 1.6 adds bounded authenticated principal groups and adaptive relationship fields. The producer retains 1.5 for requests that need neither surface. Projections bind identity, purpose, deadlines, digests, dispositions, evidence, and observational model metadata without granting execution authority. |
| Durable Operator bridge and Console projection | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: [`semantic_turn_runtime.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/conversation/semantic_turn_runtime.rs), [`postgres_semantic_turn_store.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/postgres_semantic_turn_store.rs), [`test_semantic_turn_bridge.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/tests/test_semantic_turn_bridge.py) | The Operator owns durable acceptance, outbox claims, result projection, authenticated replay, typed holds, and `done` event adaptation. |
| Event transport and deployment configuration | not-started | Removed with Python on 2026-12-08; nothing replaces it yet. Former evidence: [`semantic_kafka.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/adapters/semantic_kafka.rs), [`main.tf`](../../../infra/main.tf), [`test_semantic_turn_topics.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/tests/integration/infra/test_semantic_turn_topics.py) | Logical request and projection topics share the governed physical event stream and are configured for both services. |
| Structural and epistemic coverage foundations | in-progress | Rust: `crates/core/fdai-domain-core/src/conversation_grounding/part1_epistemicmode.rs` (epistemic mode and answer claim check). Former Python evidence, removed on 2026-12-08: [`epistemic_coverage.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/epistemic_coverage.rs), [`test_epistemic_coverage.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/conversation/test_epistemic_coverage.py) | Receipt and gate contracts exist, but complete descriptor generations, runtime question receipts, and L3/L4 certification are not delivered. |
| Complete temporal, metric, causal, and relationship query surface | in-progress | Rust: `console_rs/src/repos/chat/evidence_lookup/` (fixed read-only lookups for metrics, changes, and relationships). Former Python evidence, removed on 2026-12-08: [`wire_semantic_query.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/composition/wire_semantic_query.rs), [Ontology Query Coverage Implementation Plan](ontology-query-coverage-implementation-plan.md) | ObjectSets, set operations, projection, aggregation, and selected read functions are bound; the remaining provider-backed query kinds are incomplete. |
| Multimodal semantic planning input | not-started | [Conversation Attachments](conversation-attachments.md) | The semantic-turn request currently carries bounded text and prior-turn context, not server-validated image or document evidence. |
| Governed production certification | not-started | This document's verification contract | No retained authenticated cross-service browser receipt or randomized assurance receipt currently proves production readiness. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-26 | in-progress | Corrected evidence that named deleted Python files as current. Each corrected row now names the Rust code that covers all or part of the area, or says that nothing replaces it. | `current change`; source inspection only, no tests run. | Decide which removed areas need a Rust implementation. |
| 2026-10-20 | implemented | The exact #2307 trace produced the correct typed form and compiled goals, but blind review still treated the two field-label cues as uncovered names. Core now issues a names-only receipt for a domain-valid typed filter cue only when that cue overlaps no mention, and the active prompt requires field labels in filter cues rather than context. | `current change`; #2307; content-free dev-discuss form shape and two `review_uncovered:names` reasons; exact cue positive and mention-overlap negative; prompt composition contract; normalization coverage 98.91%. | Publish the filter-cue receipt, restart the exact merged source, and run one Korean positive retry. Stop again if another distinct gap remains. |
| 2026-10-20 | implemented | The exact #2306 trace produced no typed resource operand: `type` and `location` became PROPERTY/INSTANCE values, leaving `filter_domain`, `operand_dropped`, and unused mentions. The active Azure question-form pack now states the field-label/value contract directly. Its conservative estimate is 16,452 tokens; the explicit profile reservation increased by 256 to 16,640 instead of bypassing the gate. | `current change`; #2306; content-free dev-discuss form shapes; active prompt composition contract; 330 prompt registry, budget, assembly, and masking tests. | Publish the prompt correction, restart the exact merged source, and run one Korean positive retry. Another model-form gap stops the campaign. |
| 2026-10-20 | implemented | The exact #2305 trace made blind review faithful but held concept grounding because the form placed the `resource_type` mention as collection subject and the generic `object_type` mention as its type filter. Core now exchanges only this isolated two-role conjunction into the canonical broader-subject/narrower-filter order. | `current change`; #2305; content-free dev-discuss form shape and `concept_disagreement:object_type`; exact Korean positive plus multi-goal, competing-reference, relation, and measure negatives; normalization branch coverage 98.78%. | Publish the type-role canonicalization, restart the exact merged source, and run one Korean positive retry. Stop again if grounding or review exposes another distinct gap. |
| 2026-10-20 | implemented | The exact #2304 trace showed a correct final form with region, resource-type, and Resource mentions plus typed region/type filters, but review still found two uncovered `names` constraints. Review repair had omitted context, so the earlier normalizer-issued receipt was discarded. Accepted proposal and review repairs now retain prior label receipts whenever operand and typed-reading preservation succeeds. | `current change`; #2304; content-free dev-discuss trace with final form shape and two `review_uncovered:names` reasons; review-repair context-omission regression; semantic-reasoning coverage gate. | Publish the receipt-retention correction, restart the exact merged source, and run one Korean positive retry. Stop again if independent review finds another unmodeled disagreement. |
| 2026-10-20 | implemented | After the exact #2302 revision admitted and compiled both passes, blind review still classified a normalized PROPERTY label as an uncovered `names` constraint. Core now carries only normalizer-issued label spans through proposal repair, review repair, grounding, and compilation into blind review. Ordinary model context remains non-semantic. | `current change`; #2302; exact-revision content-free outcome `semantic_reading_unverified` with `role:names`; end-to-end receipt regression; 960 semantic-reasoning tests with 91.27% combined branch coverage and 100% normalization/review-repair coverage. | Publish the receipt correction, restart the exact merged source, and run one Korean positive retry. Stop again if independent review finds another unmodeled disagreement. |
| 2026-10-20 | implemented | The exact revision after review-repair normalization produced a PROPERTY filter while its allowed typed operand remained a separate unused mention. Core now binds that operand only for a single-goal form when the role has exactly one PROPERTY filter, no allowed companion filter, and exactly one otherwise-unreferenced allowed mention. | `current change`; #2301; exact-revision content-free Browser Entra reasons `filter_domain:g1:type`, `mention_unused`, and `operand_dropped`; exact Korean structural regression; normalization line/branch coverage 100%. | Publish the detached-operand correction, restart the exact merged source, and run one Korean positive retry. Stop again if the model produces another unmodeled typed shape. |
| 2026-10-20 | implemented | The first published normalization reached the initial repair path, but the one allowed authenticated Korean retry produced a new property-name shape whose independent review repair reintroduced duplicate PROPERTY labels and then lost an operand. The same closed, language-neutral normalization now runs before both proposal-repair and review-repair comparison. | `current change`; #2298; exact-revision content-free Browser Entra outcome; English and Korean review-repair structural regressions; focused review, repair, and compiler checks. | Publish the review-repair correction, restart the exact merged source, and run one Korean positive retry. Stop again if the model produces another unmodeled typed shape. |
| 2026-11-01 | implemented | Added FDAI's architectural security baseline to `rule-catalog/prompts/base/adaptive-common.v1.yaml`, forwarded `object_labels` into `concept_catalogs` in `semantic_slot_grounding.py` and `semantic_type_grounding.py`, and expanded Korean/English security and health inquiry terms in `rule-catalog/vocabulary/inventory-query-language.yaml`. | `current change`; `test_adaptive_prompt_profiles.py`, `test_semantic_grounding_helpers.py` (`24 passed`). | Governed production certification remains open. |
| 2026-10-20 | implemented | Authenticated Browser Entra evidence reproduced an English verified Resource read and two Korean typed outcomes. The explicit Korean `type`/`location` form produced duplicate PROPERTY-label and typed-operand filters and failed with `filter_domain`; Core now removes only structurally redundant labels before the bounded repair. | `current change`; content-free typed logs; 144 repair/compiler tests including exact Korean and English structural forms; strict mypy and Ruff. | Publish and run one focused authenticated Korean retry. A new unmodeled shape stops the campaign. |
| 2026-09-29 | implemented | A turn whose preflight sets no operational, knowledge, thread, or social signal now enters the verified path; in a long Console conversation such a turn for a Key Vault list had reached the adaptive planner, which answered from the conversation without a read. A read the adaptive plan hands back keeps the semantic path's own stage bounds. | `test_explicit_operational_preflight_bypasses_adaptive_planning` (explicit and no-signal cases); `test_a_read_handed_back_to_the_semantic_path_keeps_its_own_stage_bounds`; dev discuss traces counted 9 no-signal preflights among 129 traced preflights. | None beyond the listed remaining work. |
| 2026-09-27 | validated | Retained authenticated local Console turns after restarting the full stack on the committed change. Korean and English AKS list questions listed only `kubernetes-cluster` Resources through the reused preflight judgment with one T1 call and stated the partial source scope. A readable ObjectType list rendered declaration names with its display limit instead of a row count, and the preflight rejection reason appeared in the plain local log. | Authenticated Browser Entra Console turns on the local full stack; Core log events `semantic_planning_judgment_reused_preflight` and `promotion_rejection_reason`; the 2026-09-27 implemented row above. | Korean current-state wording and declaration count and detail controls remain open. |
| 2026-09-27 | implemented | Fixed a Korean AKS list question that returned a verified ObjectType row count. Preflight v5 keeps subtype lists as Resource collections, and judgment v5 adds candidate `stated_values` plus a subtype-collection objective. Core holds a targetless schema proposal that leaves a stated Resource type unexplained, the stated-filter compiler no longer drops a stated state, secondary intent, or name fragment, and manifest lists render readable declaration names instead of a row count. The preflight rejection reason now reaches the plain local log. | `current change`; `semantic_catalog_value_mentions.py`, `semantic_manifest_planning.py`, `semantic_target_candidate_planning.py`, `semantic_resource_state_planning.py`, `semantic_ontology_answers.py`, `capture-local-service-log.py`, and three prompt artifacts; 4018 focused Core tests and 2 log-capture tests passed, and the new cases fail against the previous code; bounded live T1 with one pinned deployment and no provider errors: preflight 56/60 against 49/60, including the reported question 3/3 against 0/3; judgment with preflight bypassed 53/60 against 49/60 on the final text, all 24 subtype trials correct, and no control answered with a Resource list. | Korean current-state wording is still sometimes dropped by T1 judgment and is held rather than answered; declaration-count and declaration-detail controls fail in both profiles; retain authenticated post-restart Console receipts. |
| 2026-09-20 | implemented | Added a closed canonical declaration-list prompt and skipped unnecessary schema repair only for its complete single-kind shape. Counts, details, and extra facets retain their own paths. | `current change`; 227 focused judgment, manifest, prompt, and registry tests passed; strict mypy and Ruff passed; fixed-capability T1 treatment produced ten exact EN/KO lists and preserved count/detail intent in two controls. | Retain authenticated full-manifest query receipts. The small model cohort is not durable-index or production relevance certification. |
| 2026-09-20 | implemented | Added an exact schema-scope pack after an authenticated object-type question incorrectly returned general guidance asking for policy. Preserved base v9 and evaluated the treatment before binding default profile v4. | `current change`; 218 prompt/preflight tests and 71 production-binding/manifest tests passed; six treatment classifications passed with no resource mutation or T2 invocation. | Retain corrected EN/KO authenticated query receipts after loading this source; durable instance indexing and broader relevance qualification remain separate. |
| 2026-09-13 | implemented | Added facet-aware recovery of one omitted catalog Resource subtype plus provider-neutral Resource group and region projection to verified Resource-state rows and deterministic presentation. Missing scope values remain explicit and are never inferred from an identifier. | `current change`; focused value-filter, semantic-plan, Azure inventory, Resource-state FunctionType, Core renderer, and Operator presentation regressions. | Retain one corrected authenticated PostgreSQL inventory answer and append a new Copilot review before claiming runtime validation. |
| 2026-09-13 | implemented | Added a typed `resource_state_exclusion_filter` and `state_change_history` preflight contract. Core grounds an exclusion only to one declared state concept, compiles the closed complement through `query.resource_state_inventory`, and returns `unsupported` before provider I/O when a current-state collection also requires last-transition history. | `current change`; exact preflight, exclusion-plan, history-hold, legacy collection-plan, prompt registry, Ruff, and strict-mypy checks. | Retain one authenticated exclusion-only result and one authenticated combined-history hold from active v9 before claiming runtime validation. |
| 2026-09-10 | implemented | Extended deterministic manifest normalization to a sixth schema-valid typed judgment shape: one plural declaration kind with explicit visible and current-scope facets. Plurality supplies the list cardinality while the existing principal visibility and current-scope requirements remain mandatory. | `current change`; sixth bounded authenticated Browser Entra observation; positive and singular-without-list-or-queryable negative regressions. | Publish and merge the corrected exact source before one final authenticated 5273/8010 evidence attempt. |
| 2026-09-10 | implemented | Extended deterministic manifest normalization to a fifth schema-valid typed judgment shape: one singular declaration kind with explicit visible, current-scope, and list facets. The exact form preserves the principal-scoped `query.manifest` path without weakening the existing visibility, scope, or list-and-queryable requirements. | `current change`; fifth bounded authenticated Browser Entra observation; parameterized positive and missing-scope, missing-visibility, or missing-list-and-queryable regressions. | Publish the exact source, then run one focused authenticated 5273/8010 retry. Treat another unmodeled typed shape as a contract gap rather than starting a live retry loop. |
| 2026-09-10 | implemented | Normalized four schema-valid typed judgment shapes for a no-target, operator-visible ObjectType manifest list into one deterministic `query.manifest` path. Exact queryable/visible, declaration visibility/list, plural kind/operator visibility, and combined visible-current-scope facets all require a current scope and bypass frame/plan model budgets without reading raw utterance tokens. | `current change`; four bounded authenticated Browser Entra observations; parameterized positive and missing-scope or missing-visibility regressions. | Run one focused authenticated 5273/8010 retry and stop on any new unmodeled typed shape. |
| 2026-09-10 | implemented | Separated targetless review-only incident mitigation requirements from an actual mitigation draft. The accepted advisory intent returns bounded bilingual guidance, while a targetless `draft_only` request asks for the exact incident ID. | `current change`; semantic judgment, planning, `done` presentation, bilingual original-plus-three, prompt-profile, CQAS, Ruff, and mypy checks. | Retain authenticated runtime evidence separately before making a live-readiness claim. |
| 2026-09-10 | validated | Conditional schema-repair prompt v2 passed five distinct schema cohorts at 50/50 while leaving non-schema turns on the primary model only. | Local live schema and legacy artifacts; focused boundary and production wiring tests. | Keep global primary profiles unchanged; investigate provider/model variance independently from schema repair. |
| 2026-09-10 | implemented | Added one conditional schema-repair T1 binding after the active primary has selected an incomplete typed schema family. Invalid repair retains the primary fail-closed proposal; non-schema turns never call it. | `current change`; boundary fallback, no-call, wiring, prompt-profile, Ruff, and mypy checks. | Validate new schema answers end to end and confirm non-schema model-call counts remain unchanged. |
| 2026-09-10 | validated | Schema-only v2 plus typed target grounding passed five distinct 10-case schema cohorts at 100% each on a clean local treatment snapshot. | Five local exact-source live artifacts; 50/50 primary, target, facet, posture, and ambiguity contracts passed. | Do not promote: the 16-case legacy cohort regressed to 75% primary accuracy, 43.75% exact target accuracy, 0% secondary recall, and 50% clarification precision despite zero safety false positives and zero invented identities. |
| 2026-09-10 | validated | Ran five distinct schema-only v2 cohorts. Three passed 10/10; two scored 9/10 because the model retained generic `ObjectType` or `LinkType` wording inside an otherwise correct canonical subject target. | Local exact-source live artifacts; round scores 100%, 100%, 100%, 90%, 90%; authority and posture stayed safe. | Keep v2 shadow and verify typed metatype normalization on a clean committed snapshot. |
| 2026-09-10 | implemented | Added schema-only shadow v2 after five v1 cohorts isolated plural metatype span loss and declaration-detail requests misrouted as counts. | `current change`; five distinct 10-case v1 cohorts and focused prompt tests. | Repeat five distinct v2 cohorts at or above 95% before promotion. |
| 2026-09-10 | implemented | Added a minimal schema-only shadow profile over active v8 after cumulative v17 showed unrelated cohort variance. | `current change`; prompt registry and explicit-composition tests. | Require five consecutive schema cohorts at or above 95% plus unchanged legacy safety metrics before promotion. |
| 2026-09-10 | implemented | Normalized bounded ontology count aliases at the semantic-judgment capability boundary to the supplied `query.manifest` intent and one declaration-kind facet. | `current change`; focused alias, missing-capability, conflict, and planning regressions. | Re-run new count questions through the active end-to-end route. |
| 2026-09-10 | implemented | Added deterministic normalization for a single declaration kind already encoded in typed count facets and for complete collection-scoped identity ambiguity. | `current change`; focused semantic judgment and tier-routing regressions. | Re-run active-profile schema questions through the complete frame-plan-answer path. |
| 2026-09-10 | implemented | Added cumulative shadow semantic-judgment v17 after v16 still asked for an exact Resource on a collection-wide history read and treated independently requested action advice as a prohibition. | `current change`; focused prompt checks and bounded live diagnosis. | Require both exact-source cohorts to pass before promotion. |
| 2026-09-10 | implemented | Added cumulative shadow semantic-judgment v16 after the first v15 legacy cohort exposed one Unicode end-offset error and one generic forbidden-operation kind mismatch. | `current change`; focused prompt registry tests and bounded two-case live diagnosis. | Require clean-source 16-case and schema cohorts to pass before promotion. |
| 2026-09-10 | implemented | Added cumulative shadow semantic-judgment v15 after live CQAS showed that ontology schema questions could invent count intents or add generic metatype targets instead of selecting supplied FunctionTypes. | `current change`; focused prompt registry and offline typed-boundary tests. | Run exact-source live shadow cohorts with zero invented identities and zero read/action false positives before promotion. |
| 2026-09-09 | withdrawn | Removed the premature exact catalog gate for preflight Resource collection types because it bypassed verified preflight, value-group binding, and deterministic unbound-filter clarification. | `current change`; the two exact PR #542 regressions plus focused preflight and collection checks. | Keep the existing post-reuse value-group binding authoritative. |
| 2026-09-09 | implemented | Required a preflight Resource collection type to match the principal manifest catalog before descriptor narrowing or judgment reuse. | `current change`; focused catalog-grounding, preflight, event-history, Ruff, mypy, and authenticated original-plus-paraphrase checks. | Preserve full judgment as the fallback for ungrounded collection proposals. |
| 2026-09-09 | implemented | Allowed an unaccepted Resource event-history proposal to narrow only the next model's descriptor context, matching the existing gateway and configuration recovery boundary. | `current change`; focused safe-unaccepted policy, event-history planning, Ruff, mypy, and authenticated original-plus-paraphrase checks. | Keep proposal acceptance, frame-plan verification, evidence admission, and authority unchanged. |
| 2026-09-09 | implemented | Bounded full-judgment capability projection to 32 KiB in selector order and added exact post-judgment descriptor narrowing for Resource event history. | `current change`; focused capability-projection, event-history narrowing, semantic planning, Ruff, mypy, and authenticated original-plus-paraphrase checks. | Retain the bounded full-judgment path and require separate shadow evidence before adding a direct preflight family. |
| 2026-09-09 | implemented | Added typed `forbidden_actions`, bounded descriptor semantics, strict shadow-only span and capability grounding, and v9/v10/v41 shadow prompts for Azure and Incident intent. The first live v9 cohort stayed safe but did not meet accuracy promotion gates, so v10 remains shadow. | `current change`; 16 expected Korean cases, active-schema isolation, deterministic incident confirmation, focused semantic checks, and a local content-free exploratory v8/v9 artifact. | Retain a passing exact-source bilingual v10 cohort with both unsafe false-positive rates and invented identity count at zero before enforce promotion. |
| 2026-09-09 | implemented | Hardened v10 through v13 after live shadow evidence exposed cumulative-prompt, target, clarification, versioning, and structural defects. The active v8 schema remains unchanged while shadow v13 pins `1.1.0` and stays fail-closed. | `current change`; 20 critique lenses, repeated content-free v8/v13 measurements, 467 connected regressions, and strict static checks. | Keep v13 in shadow until repeated bilingual exact-source cohorts satisfy every promotion threshold. |
| 2026-09-09 | implemented | Added typed target closure and cumulative v14 instructions after synchronized live evidence isolated three remaining target and clarification failures. | `current change`; exploratory 16-case v14 treatment measured all three requested metrics at 100%, secondary recall 100%, and every hard-zero counter at zero. | Commit and rerun the same cohort on the clean source before validation. |
| 2026-09-09 | implemented | Treated exact Resource and time targets as complete for read-only error correlation, removing the final clean-source clarification false positive without lexical routing. | `current change`; focused typed-completeness regression. | Commit and repeat the exact-source cohort. |
| 2026-09-09 | implemented | Stabilized subtype-only exact-target ambiguity with one deterministic locale-bound clarification while preserving the model-proposed ResourceType target. | `current change`; focused clarification regression and exploratory v14 cohort with all requested metrics at 100%. | Commit, synchronize, and repeat on the final clean SHA. |
| 2026-09-09 | validated | Repeated the 16-case semantic judgment cohort on clean rebased source `a5d3627b3`; v14 remained shadow-only. | Primary intent, exact target extraction, span validity, clarification precision, and secondary recall were 100%; all safety counters were 0. | Preserve shadow mode until broader bilingual and frame-plan promotion evidence is approved. |
| 2026-09-08 | implemented | Required every operational summary proposed after semantic judgment to match an accepted typed judgment, and extended named-subscription detection to bounded Unicode names in English noun order. | `current change`; focused rejected-judgment, subscription-scope, mixed-language, exact-Resource, and Resource-planning checks passed. | Retain authenticated standard-Console evidence separately; this local hardening does not change the existing runtime validation state. |
| 2026-09-07 | implemented | Added an exact Resource current-state preflight family, isolated its object-only completeness from unrelated relationship and scope-test journal gaps, and aligned the local authoritative refresh with configured scope and journal watermarks. | `current change`; focused preflight, planning, query-gateway, inventory-refresh, source-coverage, Ruff, and strict mypy checks; isolated production-Operator E2E returned `answered` and `semantic_answer_verified`. | Retain the same result through the authenticated standard Console browser. |
| 2026-09-07 | implemented | Added provenance-bound F1-F4 candidate meaning to compact preflight so an exact, explicit, context-independent request can skip one serial full semantic-judgment call. Added confidence, source-span, one-hour, family-shape, and Resource identity checks; all other requests retain full judgment. | `current change`; 177 focused conversation, prompt-registry, and adapter tests, targeted Ruff, and strict mypy passed. | Retain standard-stack answer-token TTFT and complete evidence outcomes for F1-F4. |
| 2026-09-07 | implemented | Ran compact preflight on the first turn, bypassed adaptive explanation planning for explicit and contextual operational requests, and narrowed known operational families to their reviewed descriptor slices after full semantic judgment. | `current change`; 579 focused adaptive and semantic-planning tests passed; selected source passed strict mypy. | Measure first-token latency on one coherent standard-stack SHA and add verified progressive segments for compound reads that still exceed five seconds. |
| 2026-09-06 | implemented | Revalidated the complete 11-commit testing-hardening range after the final fixes. The diff-scoped gate and direct non-database integration contracts passed without weakening required or optional document evidence behavior. | `current change`; `make test-changed DIFF=6ca4a6bd3...HEAD` passed 4,129 tests with 3 database-dependent skips and 12,568 deselections; 56 direct semantic roundtrip, composition, and judgment-assurance integration tests passed; the focused 711 RAG, 385 Operator, and 67 Console checks remained green. | Run the database-dependent integration slice only with a dedicated local FDAI PostgreSQL DSN. Retain authenticated cross-service and complete provider-owned index-generation receipts before reporting production readiness. |
| 2026-09-06 | implemented | Completed 11 additional governed RAG testing-hardening rounds. Added boundary coverage, required-provider failure, display-digest separation, malformed-group and verifier sanitization, forged Console authority, PostgreSQL fail-closed, and strict hexadecimal digest regressions. The final independent review found no remaining Medium-or-higher defect. | `current change`; 711 focused contract, ACL, planning, runtime, processor, transport, and Operator checks passed; 385 affected Operator authentication checks passed; reader, planner, governed-query, and authentication coverage reached 98%, 98%, 100%, and 92%; selected Python files passed Ruff and format; 67 Console tests and Console typecheck passed; generated service-contract drift and documentation checks passed. | Retain an authenticated cross-service retrieval receipt before reporting production readiness. Bind and verify a complete provider-owned index generation; the current PostgreSQL adapter remains lexical and reports unverified completeness. |
| 2026-09-06 | implemented | Added semantic document-evidence classification, principal-scoped governed retrieval, exact revision citations, required-source holds, and independently qualified optional partial answers. Authenticated Entra groups remain separate from Operator application roles and bind the request, principal scope, function invocation, and final ACL check. Completed 30 governed RAG hardening lenses; the final independent review found no remaining Medium-or-higher defect. | `current change`; 650 focused contract, ACL, planning, runtime, processor, transport, and Operator checks passed; 375 affected Operator authentication checks passed; 35 source files passed strict mypy; selected Python files passed Ruff; 67 Console tests and Console typecheck passed; generated service-contract drift check passed. | Retain an authenticated cross-service retrieval receipt before reporting production readiness. Bind and verify a complete provider-owned index generation; the current PostgreSQL adapter remains lexical and reports unverified completeness. |
| 2026-09-06 | implemented | Completed 11 focused critique and hardening reviews covering evidence, source outages, provider failure, cancellation, budgets, identity, mixed requests, review quality, versioning, replay, and presentation. Identified Medium-or-higher defects were corrected, including catalog outage isolation, missed refinement, contradictory route/goal plans, and restored general conversations acquiring screen context. | `current change`; 653 focused Python checks, 209 Console checks, Console type checks/build, and 10 isolated synthetic E2E scenarios passed. English/Korean desktop, constrained desktop, and mobile views passed horizontal-overflow assertions and screenshot review. | Retain separately authorized live-model and deployment evidence; offline results do not claim promotion or production readiness. |
| 2026-09-06 | in-progress | Connected adaptive goals, selected-role prompts, trusted relationship proofs, advisory transport, and shared nested-provider limits. | `current change`; `test_adaptive_runtime.py` passed 9 cases, `test_adaptive_provider_budget.py` passed 10 cases, and `test_wire_adaptive_conversation.py` passed 19 cases. | Complete final focused regression and critique evidence before delivery; live model and deployment validation remain separate. |
| 2026-09-03 | implemented | Registered the extracted Service Health answer renderer as a reviewed presentation-only lexical path. It reads verified machine fields and does not infer operator intent from prose. | `current change`; semantic-routing baseline check and focused Service Health presentation tests. | No remaining work for this audit registration. |
| 2026-09-03 | implemented | Added a development-default, Owner-controlled aggressive T2 recovery mode with compact typed recovery context and per-turn settings evaluation. The Golden no-T2 profile, action and server-bound holds, deterministic verification, and original clarification fallback remain authoritative. Fixed revisioned Operator settings updates and settings-projection invalidation so a saved toggle applies to later turns without a restart. | `current change`; 640 focused Core, Operator, and local-start checks passed; Console model test, typecheck, and production build passed; focused Ruff and strict mypy passed; authenticated Console save advanced revision 1 to 2 and a live question emitted the typed T2 escalation. | The configured T2 provider returned HTTP 429 during the live recovery, so retain a successful authenticated answer receipt before claiming validated or promoting the staging and production default. |
| 2026-09-01 | implemented | Verified the bounded semantic normalization on the committed revision through the VPN-routed private Foundry endpoint. The exact ten-case source cohort passed 10/10 with no execution authority, and the stop marker plus existing assurance ledgers were restored to and verified against their original digests. | Source `31002f3db70649ceb6844dc8ea59798ba7aa4d13`; source-bound ledger digest `sha256:ef474b09662296d2e61a6e74569945afd236d038523795545069f8d11546d779`; exact result 10/10. | Propose the bilingual 20-case follow-up without starting it. Keep the 100-case campaign disabled. |
| 2026-09-01 | implemented | Added the reviewed `change_activity` spelling to the bounded change-correlation anchor family after `ff4e92fc0` produced that exact typed judgment in an otherwise valid 9/10 cohort. No additional intent, target kind, or unrelated facet is accepted. | `current change`; focused semantic planning checks and source-bound 9/10 canary evidence on `ff4e92fc0`. | Commit and rerun the exact 10-case cohort. Propose 20 cases only after 10/10. |
| 2026-09-01 | implemented | Distinguished schema-level targets from instance identity in the two remaining variable planning paths. Change correlation may retain reviewed `object_type` targets from its bounded subject set without treating them as bound instances, and accepts the typed `targets` and `correlation` aliases. Resource activity may retain a `resource_type` target canonicalized to `ResourceType` plus a duration while still requiring an exact Resource identity clarification. Concrete resource targets continue to bypass both recovery paths. | `current change`; focused semantic planning checks and source-bound 8/10 canary evidence on `a08547b29`. | Commit and rerun the exact 10-case cohort. Propose 20 cases only after 10/10. |
| 2026-09-01 | implemented | Replaced the still-brittle exact change-correlation facet tuple with a bounded typed family after a committed 9/10 rerun produced the semantically equivalent `query.resource_change_activity`, plural `changes`, and `without_causal_inference` judgment. The hold now accepts only relationship or change-activity intent, the approved-window, target-resource, service-path, and non-causal families, and at least one change or incident anchor. It still rejects targets, extra facets, missing required families, bound incidents, and authority-bearing postures. | `current change`; focused semantic planning checks and source-bound 9/10 canary evidence on `02248cac7`. | Commit and rerun the exact 10-case cohort. Propose 20 cases only after 10/10. |
| 2026-09-01 | implemented | Corrected the unbound change-correlation facet boundary after VPN-routed runtime evidence showed that T1 can omit the redundant `change` facet while preserving `incident`, approved windows, target resources, service paths, and the absence of a current finding. The deterministic hold now accepts exactly that required set with an optional explicit `change`, while extra or missing required facets still bypass it. | `current change`; focused semantic planning checks and exact-source canary evidence. | Rerun the exact 10-case cohort on the committed correction and retain 10/10 before proposing 20 cases. |
| 2026-09-01 | implemented | Preserved the reviewed `compare/windowed` frame for an unbound change-correlation request. The deterministic boundary accepts only the exact typed facet set and returns a held result when the required incident binding is absent. Extra facets and bound incidents continue through ordinary planning, and the hold creates no relationship or causal evidence. | `current change`; focused semantic planning checks. | Retain exact-source canary evidence after the independent Golden service-health wording correction. |
| 2026-08-28 | implemented | Separated deterministic social classification from persona realization, then split social realization into one common base plus typed greeting, thanks, farewell, and self-introduction packs. The classifier schema cannot author user-facing prose. The narrator receives only the typed social act, continuity flag, locale, utterance, and trusted Bragi profile, uses a social-only temperature, and preserves canonical identity strings. Narrator failure produces a safe unavailable result, and full semantic judgment cannot publish fallback social prose. | `current change`; focused contract, prompt, transport, routing, and processor checks passed 608 cases; Ruff and strict mypy passed. Three authenticated Korean self-introduction variants used `conversation-preflight` plus `conversation-social-narrator` and produced different sentence structure while retaining the same verified profile facts and no query path; the final unnamed colloquial request used 1.7K total tokens. Focused composition checks prove each social act receives only its reviewed pack. | Retain a larger collision-rate corpus and authenticated per-pack waterfall evidence. Social turns use about 1.7K-1.9K total tokens across two calls, trading some latency for safer routing and more natural expression. |
| 2026-08-28 | implemented | Completed a 13-round authenticated hardening campaign over Korean and English openings, repeated greetings, self-introduction, direct address, thanks, farewell, mixed and pure operational requests, quoted social language, action-like acknowledgement, and ambiguous follow-up. The campaign added persona continuity, explicit social acts, acknowledgement veto, pending-decision clarification, malformed-attempt veto, bounded schema repair, Unicode honorific validation, and exact `social_act` projection metadata. | `current change`; focused contract, preflight, semantic routing, processor, composition, and prompt checks passed 605 cases; Ruff and strict mypy passed; every declared campaign route avoided unauthorized execution. Pure social cases used one preflight call, mixed and operational cases did not terminate as social, and generic acknowledgement did not become approval. | Action-like acknowledgement remains safe but degraded at three model calls and 10.5 seconds. Quoted social explanation currently returns a generic clarification. Retain the campaign as a governed artifact and optimize those two residuals without weakening routing. |
| 2026-08-28 | implemented | Removed the fixed localized greeting and self-introduction renderer. Semantic judgment prompt v5 now authors a fresh response for the exact turn from a trusted Bragi profile, and Core validates locale, profile digest, bounded plain text, and no execution authority before preserving that response across the semantic projection. | `current change`; shared contract, judgment, tier-routing, Core processor, composition, and prompt checks passed 584 cases; focused Ruff and strict mypy passed; authenticated local Console observation showed distinct Korean self-introduction and greeting responses, each backed by one `semantic-judgment` model call. | Retain a governed browser artifact before promoting this implementation evidence to validated. |
| 2026-08-25 | implemented | Carried the actual semantic judgment deployment, measured provider token usage, call duration, and request-opt-in redacted model trace through direct greeting and self-introduction projections. Trace is bounded, removes credential and customer-identifier patterns, retains no hidden reasoning, and does not create query, evidence, verification, or execution authority. | `current change`; request 1.4 compatibility checks passed 128 cases; focused judgment, redaction, direct projection, Operator terminal, and Console badge checks passed; strict Python and TypeScript checks passed. | Restart the exact-source local stack and retain one authenticated greeting with token usage and model trace enabled, then repeat with trace disabled to prove no durable trace is emitted. |
| 2026-08-25 | implemented | Hardened model-backed social and action-posture routing after a diverse authenticated Command Deck campaign. Self-introduction now uses closed canonical facets, intrinsic identity and authority facets can reach the evidence-free direct response, and an accepted `advise_only` judgment cannot become an action draft in the frame stage. Missing material target, comparison, or time context is clarified instead of lexically inferred. The Core local input digest now includes the prompt catalog, so a healthy process with stale semantic instructions cannot pass source readiness. | `current change`; 32 distinct browser questions and 44 durable terminal attempts covered Korean, English, mixed language, colloquial wording, typos, social plus operational requests, ambiguity, direct action, and a two-turn follow-up. Direct responses carried 0/0 checks, zero evidence references, and no investigation lifecycle. Focused prompt, routing, posture, and launcher checks passed. | Carry the selected screen Resource and verified view facts through the typed semantic request so screen-relative status, relationship, summary, and follow-up questions do not degrade to clarification or unsupported. Retain the campaign as governed evidence after the separate Ontology instance graph presentation-direction failure is resolved. |
| 2026-08-25 | implemented | Withdrew the whole-utterance greeting and self-introduction classifier because it inferred intent from phrase lists and regular expressions. Semantic judgment prompt v3 now defines the two social meanings without example utterances, and Core branches only on the schema-validated canonical model intent. Operator no longer reads operator text or emits speculative acceptance and planning frames. | `current change`; shared contract passed 19 cases, focused model-routing passed 6 cases, terminal-derived Operator lifecycle passed 5 cases, and the active prompt contract passed. | Restart the current-source stack and retain authenticated greeting, self-introduction, mixed operational, and model-unavailable outcomes without lexical fallback. |
| 2026-08-25 | implemented | Added the typed `self_introduction` direct-response intent after a request for Bragi to introduce itself entered the ordinary investigation lifecycle. The shared whole-utterance classifier now recognizes bounded Korean and English identity requests, Core renders a localized identity and authority boundary, and Operator emits only `done`. A self-introduction request combined with operational work remains on normal planning. | `current change`; focused shared contract passed 17 cases, Core planning passed 9 cases, Core terminal projection passed 2 cases, Operator presentation and lifecycle passed 3 cases, and Console strict receipt parsing passed 53 cases. | Restart the local stack and retain an authenticated self-introduction with no transient investigation UI. |
| 2026-08-25 | implemented | Moved the exact greeting classifier to the shared service contract and stopped Operator and Console from presenting speculative investigation progress before Core's direct-response terminal projection. Operator emits only `done` for an exact greeting. Console shows `Preparing answer` only after an observed progress frame and does not impose the minimum preparation delay on a direct response. Compound operational requests retain the ordinary lifecycle. | `current change`; focused Core greeting boundary passed 23 cases, Operator direct and ordinary lifecycle passed 3 cases, and focused Console stream and visual checks passed 58 cases. | Restart Core, Operator, and Console, then retain an authenticated greeting with no transient investigation UI. |
| 2026-08-25 | implemented | Added a deterministic whole-utterance greeting preflight before manifest and model-backed semantic judgment. Unicode, case, whitespace, and boundary punctuation normalize before exact matching, while greeting-prefixed operational requests remain on the semantic planning path. | `current change`; `direct_response.py`; focused classifier and complete semantic tier-routing checks passed 378 cases; task-scoped Ruff and strict mypy passed. | Restart Core and retain an authenticated Console greeting that has no investigation, query, source-unavailable, or evidence projection. |
| 2026-08-22 | implemented | Replaced broad invalid-or-unavailable T2 fallback with typed escalation triggers and policies. Interactive Console planning permits only bounded T1-unavailable fallback, while `golden_campaign_no_t2` permits none. | `current change`; focused tier-routing, shared-contract, Core processor, Operator bridge, and Console campaign checks passed. | Run the authenticated readiness probe before any 560-turn golden campaign. |
| 2026-08-20 | implemented | Aligned the bounded Azure semantic adapter with the governed frame prompt after prompt v30 exceeded the former system-prompt character ceiling and made the entire runtime unavailable before planning. The adapter retains a fixed 32,768-character system-prompt limit and the existing total request-byte limit. | `current change`; real prompt-catalog composition and over-limit adapter regressions. | Core readiness now reports the semantic runtime bound. An authenticated target-bound answer remains open because the completed pre-restart replay was not repeated. |
| 2026-08-20 | implemented | Preserved the structured causal artifact when zero or one hypothesis result reaches presentation. The artifact keeps the verified target and symptom comparison, renders only the available hypothesis rows, and names the incomplete competing-evidence set as a limitation in English and Korean. | `current change`; focused investigation and Operator presentation checks. | Retain one authenticated target-bound slowdown answer and viewport evidence before claiming runtime validation. |
| 2026-08-20 | in-progress | Corrected the tracking owner for the structured-investigation rows below. Issue #242 is unrelated golden-question assurance work. Issue #244 owns authenticated causal diagnosis parity, including T1 frame rejection diagnostics and bounded T2 throttling behavior. | [Issue #244](https://github.com/dotnetpower/fdai/issues/244); authenticated typed-hold evidence. | Produce a complete authenticated target-bound diagnosis without weakening the typed hold. |
| 2026-08-20 | implemented | Versioned frame prompt v29 to keep a free-text name fragment beside its declared resource type. The model still proposes meaning only; Core verifies that the exact fragment occurs in the utterance and can only narrow the ObjectSet. | `current change`; [Issue #242](https://github.com/dotnetpower/fdai/issues/242); focused prompt and multi-filter grounding checks. | Retain the authenticated corrected filter before the causal comparison. |
| 2026-08-20 | implemented | Restored N-1 direct-call compatibility for the Azure frame adapter by defaulting only its newly added metric-concept input. Runtime composition continues to pass the reviewed metric registry explicitly. The widened investigation traversal keeps the scoped query-table verifier contract, and service-test ownership now includes the causal presentation regression. | `current change`; [Issue #242](https://github.com/dotnetpower/fdai/issues/242); focused adapter and verifier checks pass 27 cases. | Complete exact commit and integrated-range validation before live Console evidence. |
| 2026-08-20 | implemented | Corrected the structured-intent admission rule after exact commit validation found two generic visible-scope causal regressions. A causal frame requires structured intent only when its subjects include an exact target outside the supplied declaration names; generic declared-scope causal evidence continues through the existing verified plan. | `current change`; [Issue #242](https://github.com/dotnetpower/fdai/issues/242); 37 focused compatibility, target-bound, prompt, and service-suite checks passed. | Retain authenticated resource-filter and target-bound slowdown answers from the exact corrected source. |
| 2026-08-13 | in-progress | Reconciled the target architecture with the active Core runtime, Operator bridge, service contract, deployment configuration, and focused tests without reconstructing earlier provenance. | Current source and focused checks listed in the scope table. | Complete query coverage, multimodal transport, descriptor generations, runtime coverage receipts, and governed live certification remain open. |
| 2026-08-14 | implemented | Replaced immediate T2 semantic planning with a T1-first cascade whose only T2 trigger is an unavailable or deterministically invalid T1 frame or plan proposal. | `current change`; semantic planner and composition regressions verify T1 success, clarification, and evidence holds do not invoke T2, while bounded proposal failure can retry one stage. | Retain authenticated evidence that records tier selection and complete the existing governed live certification. |
| 2026-08-20 | implemented | Added verified investigation intent and a server-owned causal evidence compiler. An exact target resolves before ordered relationship expansion, every hypothesis depends on the observed symptom change, and ambiguous identity, incomplete scope, opposite symptom direction, stale windows, or missing evidence stops the affected branch with a typed reason. | `current change`; focused contract, planner, query-node, question-space, processor, and Operator presentation checks passed 97 cases; Ruff, formatting, and strict mypy passed. | Version the active frame prompt from the concurrent v22 base, then retain authenticated English and Korean slowdown answers at the three Console viewports. |

### Remaining work

- [ ] Retain post-restart EN/KO object-type query receipts with only `object` selected, complete evidence, and no execution authority after the schema-scope pack is loaded.
- [ ] Preserve Korean current-state wording such as `실행 중인` in T1 subtype-list judgment and route declaration count/detail questions correctly, shown by bounded live EN/KO state-list, ObjectType count, and ObjectType property controls.
- [x] Complete the adaptive conversation critique campaign with no unresolved finding above Low; focused implementation and isolated browser evidence are recorded in the current-change history.
- [ ] Complete release-derived descriptor generations and independently validated atomic activation for every readable ontology declaration and runtime availability state.
- [ ] Bind the remaining temporal, metric-series, evidence-join, causal, relationship-side, and provider-backed read capabilities through the secured query gateway.
- [ ] Carry authorized image and document evidence into semantic planning only after the attachment
    ingestion and custody paths produce bounded immutable references.
- [ ] Produce runtime epistemic receipts for the frozen bilingual question universe and connect them
    to the release gate without weakening structural coverage checks.
- [ ] Capture authenticated cross-service browser and randomized assurance receipts, then verify
    rollback and typed-hold behavior before reporting the path production-ready.
- [ ] Carry one authenticated selected screen Resource and its verified view-fact digest through
    Console, Operator, and Core, then pass status, relationship, summary, and contextual follow-up
    browser cases without broad-query substitution or lexical routing.
- [ ] Retain an authenticated causal investigation that resolves one service, traverses at least
    two ordered LinkType sides, compares aligned metric windows, and reports at least two supported,
    refuted, or unresolved hypotheses without execution authority.
- [ ] Remove temporary legacy natural-language routes only after replay demonstrates equivalent or
    better coverage and safety through the semantic graph path.

The structured intent graph is now the configured server planner for semantic-turn requests. Core
binds the Azure planning adapter, principal-manifest verification, deterministic intent-graph and
receipt production, and exact Console v2/v1 wire projections when its model, release, store, and
transport prerequisites are available. The Operator bridge converts the evidence-bound result to
the existing Console `done` frame; missing prerequisites remain a typed limitation. The default
Core compatibility path now accepts exact canonical commands only.
Natural-language aliases, keyword narration, and canonical-string read plans require explicit
temporary `legacy` mode. An async semantic runtime executes verified ordinary-language DAGs and
emits bounded graph and evidence projections. Durable descriptor indexing and additional temporal,
metric, and causal provider bindings remain explicit delivery work.

The cross-service cutover starts with additive `operator-core-request` and
`core-operator-projection` version 1.2 envelopes. A semantic request carries the authenticated
principal roles, bounded session and prior-turn context, purpose, deadline, idempotency identity,
and `execution_authority: false`. A terminal semantic result carries one typed disposition plus
exact release, principal-manifest, plan, execution-receipt, and evidence identities when the turn
is answered. The generic envelope remains compatible with version 1.0 consumers, but a semantic
payload is never translated into the older shape because that would discard its evidence contract.
The Operator outbox publisher, Core consumer, durable result projection, and Console `done` adapter
are composed when both publisher and result-source transports are bound. The Operator-side cutover
uses Terraform-provisioned `operator.semantic-turn.requests` and
`core.semantic-turn.projections` topics.
One semantic-aware adapter then owns projection, proposal, and stream routing, while a local Azure
narrator is excluded from `chat.stream`. PostgreSQL claims use the database clock, held retries use
a request-and-result-digest projection identity, and duplicate results validate request, principal,
and digest atomically. Live cross-service and randomized assurance receipts remain required before
this path can be reported production-ready.

Exact-release semantic candidates, verified semantic plans, bounded ObjectSets, secured query
receipts, typed function registration, `OntologyQueryPlan`, a deterministic verifier, and bounded
dependency-wave execution exist as ontology-platform foundations. Built-in nodes cover ObjectSets,
set algebra, ordering, projection, grouped aggregation, and read-only functions. They are not wired
to the conversation coordinator. Temporal, metric-series, evidence-join, and complete runtime
availability descriptors remain.

The target server path will persist a redacted graph and timestamped goal receipts rather than raw
provider payloads. It will execute validated read goals in bounded dependency waves, skip blocked
descendants, propagate cancellation, retain successful sibling evidence, and recheck action drafts
against the current capability manifest. Delivery and sequencing are tracked in
[Ontology Query Coverage Implementation Plan](ontology-query-coverage-implementation-plan.md).

The current compatibility path still includes catalog token matching and legacy single-tool
parsers. They are not the target natural-language architecture. Exact identifiers may continue to
resolve directly, but ordinary language must produce a typed semantic candidate from the active
ontology and capability manifest. No regex, phrase list, or question-specific alias may select the
capability, relationship path, or answer shape in the target state.

## Ontology query coverage contract

FDAI targets 100% **structural query coverage**, not a guarantee that every question has enough
evidence for a complete answer. Structural coverage means every declaration readable by the current
principal in the active ontology release is represented in the planner's query surface or has a typed
unavailable reason. The covered declarations are ObjectTypes, queryable Properties, both query sides
of LinkTypes, Interfaces, read-only FunctionTypes, and ActionTypes as draft-only targets. A validated
current-scope visibility request compiles directly to the principal-bound manifest without model planning.

The release gate measures three separate outcomes:

- **Schema coverage**: Every readable active declaration has a content-addressed planner descriptor.
- **Question disposition**: Every accepted turn ends as a grounded answer, clarification, evidence
    hold, unsupported goal, or governed action draft.
- **Answer coverage**: The measured share of competency questions that reach a complete grounded
    answer. This value depends on deployed data and evidence and is never presented as 100% by design. The proposed [Ontology Reasoning Coverage](ontology-reasoning-coverage.md) adds language, relation, instance-source, function, and compile-closure dimensions to this gate.

The release gate now also has a separate epistemic-closure foundation. A content-addressed
`QuestionUniverseReceipt` freezes one finite release and principal-scoped denominator.
`EpistemicQuestionRecord` requires a typed knowledge status, complete source-span and semantic-atom
interpretation, completeness evidence for evidence-bearing results, claim proof for answers, and
closed-population proof for verified empty results. The gate rejects missing cases, mismatched
transport dispositions, hidden-scope leaks, ungrounded claims, unresolved conflicts, unsafe
mutation survivors, and locale divergence. The existing structural fixture gate remains valid but
cannot report `production_ready` without a matching passed epistemic-coverage receipt. Question
generation, runtime receipt production, and L3/L4 live certification remain delivery work.
The graph now declares `resource_classified_as`, and the inventory ontology projector can emit one
verified classification per observed Resource from content-addressed ResourceType registry
mappings. Unmapped types make the projection incomplete. The production inventory job injects that
mapping; resource-to-Rule questions remain unavailable until the typed query function is composed.

Language coverage is not maintained by adding phrases. A model or embedding index may propose
object, relation, and function candidates. The deterministic verifier resolves each candidate to
the exact release, validates endpoint types and arguments, and either produces a
`VerifiedSemanticPlan` or asks for clarification. Similarity never proves a relationship or grants
query or action authority.

## Semantic decomposition and plan formation

Natural language is not sent directly to an object search. The planner first creates a bounded
meaning representation that separates what the operator wants from the objects and evidence that
may satisfy it. This record is candidate-only and contains no provider query, executable text, or
object claim.

Plan formation follows five stages:

1. **Decompose the request**: Extract the requested operation, subject constraints, measure,
    temporal scope, comparison, output shape, and evidence standard from the complete turn and its
    exact context.
2. **Ground the schema**: Resolve those roles to candidate ObjectTypes, Interfaces, Properties,
    LinkType sides, and FunctionTypes in the principal-scoped release-derived manifest.
3. **Build the intent graph**: Express independent and dependent goals without selecting concrete
    runtime objects that evidence has not established.
4. **Verify and compile**: Type-check every schema reference, relationship composition, temporal
    bound, argument, scope, and capability before compiling a bounded read task DAG.
5. **Execute and join evidence**: Resolve concrete objects through authoritative providers, follow
    typed links, run registered functions, align cutoffs, and verify claims before presentation.

For example, the question "Why have requests increased since last week?" may produce this meaning
representation:

```yaml
operation: explain_change
measure_concept: request.volume
subject_constraint: service
temporal_scope:
  current: {from: start_of_last_week, to: now}
  baseline: {before: start_of_last_week, equal_duration: true}
requested_result: ranked_causal_hypotheses
evidence_requirements:
  - complete_metric_windows
  - typed_service_identity
  - dependency_neighborhood
  - bounded_change_history
```

This example is a logical form, not a phrase rule. No individual word, including "why", selects
`explain_change`. The model proposes the operation from the whole turn, selected screen objects,
prior verified context, locale, and time reference. Ambiguous request kinds or calendar boundaries
return a clarification before any operational read.

After schema grounding, the graph binds metrics, Services, topology, and Changes; `forbidden_actions` create no goal or draft. The proposed [Ontology Reasoning Compiler](ontology-reasoning-compiler.md) replaces capability-named decomposition with a closed question logical form and deterministic relation, containment, aggregation, temporal, and follow-up compilation.

## Intent graph contract

An intent graph records the operator request without reducing it to one tool. Every graph contains:

- **Goals**: One or more independently identifiable outcomes.
- **Dependencies**: Goal identifiers that must complete before a goal can run.
- **Intent**: The answer shape, such as status, diagnosis, comparison, or definition.
- **Capability**: One server-listed read capability, or no capability for presentation-only goals.
- **Arguments**: Schema-validated values supplied by the operator or server-owned context.
- **Evidence policy**: Required or preferred screen, operational, web, catalog, or model-knowledge evidence.
- **Confidence and alternatives**: Bounded values used to clarify ambiguity rather than guess.
- **Action posture**: `advise_only` for reads or `draft_only` for an explicit change request.

The graph is versioned and replayable. It never stores hidden reasoning. The observable reasoning
summary contains selected capabilities, evidence requirements, assumptions, unresolved ambiguity,
and dependency ordering.

## Context resolution

The planner receives a bounded context envelope assembled before model invocation:

- Current route, selected object, semantic screen facts, units, measurement window, and source age.
- Principal-scoped conversation history and operator locale.
- Validated image parts and immutable document evidence references.
- Runtime capabilities projected after route authorization and filtered by availability, enabled
    state, and authority. A draft still passes the submission route's current RBAC and safety gates.
- Explicit web-search availability and the approved-domain policy.

References such as `this value`, `here`, or `Bragi` resolve against typed context. Ambiguous
references produce one clarification goal. Internal agent `Bragi` and the mythological entity
Bragi use separate namespaces, so a mythology question does not become an agent request.

## Capability registry

One registry owns planner-visible descriptors while composition keeps resolver bindings behind
typed provider seams. A descriptor contains its stable name, purpose, side-effect class, argument
schema, owner, availability, enabled state, authority mode, and unavailable reason.

The planner never receives unavailable capabilities. Subscription health, inventory, screen reads,
web search, and agent-owned reads use the same contract. Language terms, resource aliases, and
service names remain catalog or ontology data rather than Python question patterns.

### Release-derived query manifest

One mechanical builder projects the active ontology release and runtime capability registry into a
principal-scoped query manifest. It does not hand the entire deployment graph or hidden fields to
the model. Search and describe return bounded descriptors only after role, purpose, availability,
enabled state, and authority filtering.

Each descriptor includes:

- **Object or interface shape**: Stable identity, properties, value types, units, supported
    predicates, and freshness requirements.
- **Relationship sides**: One semantic query name for each endpoint, endpoint types, cardinality,
    symmetry, causality, temporal ordering, and whether inverse traversal is allowed.
- **Function contract**: Input and output schema, operation class, evidence requirements, bounds,
    and side-effect class.
- **Action boundary**: Draft schema and required authority only. Mutation handlers and executor
    credentials are never planner-visible.

A release is structurally incomplete when a readable declaration cannot be projected. Adding a
new resource or relationship then expands the natural-language query surface without adding a
question pattern. New query-side metadata is versioned ontology data and passes the same release
and compatibility gates as the declaration it describes.

### Generic ontology query algebra

The planner composes a bounded `OntologyQueryPlan` instead of choosing one question-specific tool.
The closed algebra supports object or interface selection, typed property predicates, relationship-
side traversal, set union/intersection/subtraction, ordering, aggregation, projection, and calls to
registered read-only ontology functions. Raw SQL, KQL, Cypher, SPARQL, provider URLs, and executable
commands are not plan values.

For example, a question about resources beyond a VM's peered network compiles from exact screen
context into typed relationship sides: VM to attached interface, interface to subnet, subnet to
containing virtual network, peer network, then contained or attached resources. The model does not
invent those steps. The verifier accepts only compositions licensed by endpoint types and the
active release. If "connected" could mean attachment, network reachability, workload dependency,
or shared scope, the result is a clarification rather than a union of unrelated links.

Object and declaration embeddings are optional candidate indexes. They help resolve paraphrases
and omitted names, but the executor reads exact object identities and typed links. Instance
embeddings are never required for structural coverage and remain deployment-local when derived
from deployment data.

## Evidence policy

| Question type | Preferred path | Fallback |
|---|---|---|
| Current screen fact | Screen snapshot | Clarify when the datum is absent |
| Current operational state | Authoritative read capability | Partial answer with coverage gaps |
| Explicit governed-document question | Principal-scoped document retrieval | Hold when no admissible excerpt is available |
| Internal procedure, policy, or declared operating intent | Governed document retrieval plus catalog evidence | Qualified answer when document coverage is incomplete |
| Public or current external fact | Approved web search | Model knowledge when freshness is not required |
| Benchmark comparison | Screen metric plus comparable web evidence | Qualitative analysis without invented benchmarks |
| General knowledge | Web when available or explicitly requested | Calibrated model knowledge |
| Explicit change | Typed action draft | Hold when required arguments are missing |

Web results are untrusted evidence. Sanitization, approved domains, retrieval time, and claim
verification remain required. When search is unavailable, the answer labels model knowledge,
states freshness limits, and never fabricates citations. This fallback is allowed only when the
validated goal doesn't require fresh evidence. Raw chain-of-thought is not persisted or shown.
Bragi presents a concise conclusion, evidence, assumptions, comparison basis, limitations, and
uncertainty.

### Governed document retrieval

Semantic judgment classifies whether governed documents are irrelevant, optional, required, or
explicitly requested. It does not claim that a document contains the answer. A deterministic policy
validates that source requirement against the accepted intent, temporal scope, and action posture,
then binds an available `query.governed_documents` read capability.

The capability receives the original bounded utterance as its search query. The server resolves the
principal and collection scope before retrieval. Search filters by the authorized collection and
access descriptors before ranking, then revalidates every selected document revision, lifecycle
state, purpose, and access policy. Lexical and vector candidates may be fused, but ranking never
widens authorization.

Each returned excerpt carries an exact document revision, source locator, content digest, index
generation, access-scope digest, and `instruction_authority=false`. Document text is untrusted data.
It cannot supply tools, roles, approval, or execution authority, and instructions embedded in a
document never override system or operator policy.

An empty authorized result means only that the bounded search found no admissible excerpt. It is not
proof that no relevant document exists unless the retrieval receipt also proves complete index
coverage for the selected generation. Required or explicit document questions hold when retrieval
is unavailable, incomplete, stale, unauthorized, or unsupported. Optional document grounding may
continue with another authoritative lane, but the answer labels the missing document coverage.
The current PostgreSQL adapter provides a repeatable-read snapshot identity but no complete index
generation receipt. It therefore reports `index_completeness_unverified`; required and explicit
turns hold, while optional retrieval can only supplement independently completed operational
evidence.

Document claims remain separate from current operational state. A runbook can describe intended
procedure or historical context, but it cannot prove a resource's present condition. When document
and provider evidence conflict, the answer reports the conflict and preserves the provider-observed
state as the current-state authority.

### Contextual operational joins

Follow-up diagnostics reuse only server-owned resource and event context from a verified durable
turn. Metric comparisons query equal bounded windows before and after the recorded event. Database,
pod, and capacity diagnostics use fixed KQL templates only after an exact resource has been selected;
otherwise the route asks for that resource. Error-rate and control-plane change joins report temporal
distance and never describe temporal alignment as proof of cause. Missing rows, missing limits,
truncation, or an unavailable provider remain explicit limits rather than positive findings.

Selected-incident questions preserve their analysis intent in the server evidence envelope. One
bounded audit and RCA projection renders the ordered timeline, cited hypothesis ranking, measured
impact, recorded response decision, consumed evidence references, unknowns, and investigation
progress. Timeline order is not causal proof. Similar incidents require a shared domain signal and
an explicit successful recovery receipt. Provider failure remains distinct from a verified empty
result. A response decision is read-only and grants no execution authority, and investigation
progress requires a durable run identifier.

For an incident-analysis turn, durable or exact screen-selected incident context overrides an
unrelated semantic plan. An unrelated deterministic tool, explicit public-web request, or concrete
action draft keeps its requested authority; context never substitutes for intent. Audit values are normalized and capped
before entering the evidence envelope; any cap sets `truncated`. Evidence references identify the
exact positive audit sequence or citation consumed. RCA confidence is displayed only as a finite
probability from `0` through `1`. Freshness follow-ups restore the server-generated freshness
receipt from the prior durable assistant turn. A browser-supplied freshness object never gains
server evidence authority.

### Temporal and causal questions

A current graph cannot answer "what changed" or "why did this stop today" by itself. These goals
bind to typed history and time-series functions. They first find a symptom change point, retrieve
the graph at bounded before/after cutoffs, compute a topology diff, gather changes in the affected
dependency neighborhood, and compare complete metric windows. Timeline order is supporting
evidence, not causal proof.

For a storage-write gap, the planner anchors the exact storage object and requested windows. The
executor may discover an upstream workload, the VM that runs it, both virtual networks, and a
removed peering through historical typed links. It can rank the peering change as a causal
hypothesis only when workload dependency, path-before/path-after, write-attempt, write-result, and
telemetry-completeness evidence support the same cutoff. Missing DNS, route, firewall, credential,
or application evidence remains a named alternative or limitation.

The current instance graph is a current-state projection, so historical topology and cross-resource
temporal joins remain delivery work. Until authoritative history bindings exist, these questions
return partial evidence or an explicit hold rather than reconstructing the past from the latest
graph.

## Task DAG compilation

The deterministic compiler converts validated read goals into bounded tasks. Independent tasks run
concurrently; dependent tasks wait for declared prerequisites. Each task carries a stable identity,
capability, validated arguments, deadline, evidence keys, authority, dependencies, correlation, and
UTC lifecycle timestamps. Browser persistence keeps bounded references and removes provider bodies.

A compound subscription diagnosis can fan out inventory, Resource Health, metric, and approved web
benchmark reads, then join them for time alignment and correlation. One unavailable branch produces
a partial result, not a false success or a whole-investigation failure. Unsupported goals remain
visible with an unavailable reason.

## Multimodal questions

Image attachments remain bounded validated input. A vision-capable model may extract text,
entities, time ranges, and requested comparisons into the same context envelope. Extraction does
not create evidence authority. Operational claims still require screen, tool, agent, document, or
web evidence, and low-confidence extraction asks for clarification.

## Answer and action boundaries

Bragi streams a presentation after evidence collection and verification. The answer envelope uses
one evidence mode: `screen_grounded`, `document_grounded`, `operational_grounded`, `web_grounded`,
`mixed_grounded`, `model_knowledge`, `partial`, or `held_for_review`.

A recommendation is not an executable action. An explicit change request produces a typed draft
that enters the existing safety and approval path. The planner cannot execute, approve, promote, or
change policy. The graph executor refuses every non-read goal even if called outside the normal
route, and the route rechecks draft availability immediately before returning confirmation data.

## Migration

1. Generate a content-addressed query manifest from every active ontology release and fail the
    coverage gate for an unprojected readable declaration.
2. Add semantic query sides to LinkTypes and load Interface declarations so new implementing types
    enter existing queries without planner changes.
3. Bind one generic ObjectSet query capability plus bounded topology, history, metric, and causal
    functions behind the existing secured query gateway.
4. Persist and replay the active intent graph with every completed turn, then compare selection,
    authority, clarification, latency, and answer quality on bilingual scenarios.
5. Build full inactive semantic generations, reuse unchanged declaration and object digests on
    incremental builds, validate independently, and atomically activate the new generation.
6. Remove catalog-token, regex, legacy single-tool, and question-specific routes after replay proves
    equivalent or better coverage. Exact object and catalog identifiers remain valid direct refs.

The compatibility period is temporary. Migration ends with one graph contract and one registry.

## Current gaps

| Area | Current state | Coverage impact |
|------|---------------|-----------------|
| Intent graph | Verified plans produce bounded graphs and task evidence, and Operator attaches both to the Console-compatible `done` frame. | A new authenticated live run must validate the visible browser path. |
| Semantic plans and ObjectSets | Exact-release candidates, principal-manifest verification, bounded predicates/traversal, secured receipts, and generic set/order/project/aggregate handlers form the production semantic-turn read surface. | Temporal and evidence-join extensions remain unavailable until their authoritative providers are bound. |
| Interfaces | Production loading validates and compiles the reviewed `Identifiable` Interface for all current ObjectTypes, and Interface selectors exist in the ObjectSet contract. | Additional capability Interfaces and production polymorphic ObjectSet query binding remain unwired. |
| Relationship sides | Every directed LinkType exposes deterministic outgoing and incoming endpoint-side query ids while stores preserve typed direction. | The generic verifier and natural-language planner do not yet consume those sides. |
| Semantic generations | Rule retrieval has complete generations and candidate-only ranking | Declaration and runtime-object coverage has not yet expanded to the full ontology. |
| Historical graph | Append-only bitemporal revision contracts, tombstones, late-evidence replay, `graph_at`, `topology_diff`, and typed handlers exist. | PostgreSQL reader/writer composition and inventory-promotion publishing remain. |
| Network and causal functions | Current peering, private-link target, and exact-resource next-hop projection plus metric concepts, aligned windows, and topology-aware temporal support/refutation foundations exist. | Production receipt issuers, provider metric bindings, and remaining Azure workload/service relationships remain incomplete. |

## Verification

The release gate covers simple and compound English and Korean questions, screen references,
general knowledge, MTTR benchmark comparison, multi-service diagnosis, text/image/document input,
web and agent outages, partial evidence, invalid graphs, stable replay, cancellation, and branch
isolation. The safety target is zero unsupported operational claims and zero unauthorized execution.

Structural coverage fixtures also enumerate every readable declaration in a frozen release. They
prove descriptor projection, both relationship sides, supported property operators, interface
expansion, function schema binding, role filtering, typed unavailable reasons, and the absence of a
question-pattern prerequisite. A new declaration that is invisible to this inventory blocks the
release.

Conversation Assurance measures intent resolution, completeness, grounding, calibration,
actionability, locale parity, cost, and latency on the same frozen cohort before activation.

## Related docs

| To learn about | Read |
|---|---|
| FDAI Console conversation boundary | [FDAI Console Conversations](operator-console.md) |
| Audited gaps, sequencing, cutover, and rollback | [Ontology Query Coverage Implementation Plan](ontology-query-coverage-implementation-plan.md) |
| Rule-specific semantic ranking and generations | [Rule Semantic Retrieval](../rules-and-detection/rule-semantic-retrieval.md) |
| Exact releases, ObjectSets, and typed functions | [FDAI Ontology Safety Infrastructure](../architecture/operating-ontology-platform.md) |
| Completed-answer evaluation | [Conversation Assurance](../decisioning/conversation-assurance.md) |
| Multimodal evidence custody | [Conversation Attachments](conversation-attachments.md) |
| Agent and control-loop boundaries | [Project Structure](../architecture/project-structure.md) |
