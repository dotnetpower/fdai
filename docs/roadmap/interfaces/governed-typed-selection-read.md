---
title: Governed Typed Selection Read
---
# Governed Typed Selection Read

This design owns the bounded async model stage, immutable read evidence, and governed capability
binding for typed instance answers. It implements the selected A boundary of #2275 under #2034
and #2256, not activation or a claim that the current model is qualified.

> **Status (2026-12-27):** Design only. The Rust version has no typed selection read, no qualification of a model
> for it, and no read pointer. The results below come from the Python version.
>
> The existing deterministic, network-free, five-second candidate Function remains unchanged.
> Hosted inference is neither deterministic nor seed-reproducible. No model call runs inside
> the ordinary Function registry.

## Design at a glance

| Stage | Owner and boundary | Required output |
|-------|--------------------|-----------------|
| Qualification admission | Independent verifier, judged by Forseti | Exact source/model/prompt/policy/scope-bound qualified artifact; unavailable or failed means held. |
| Human approval | Var, existing typed approval lifecycle | Exact immutable request and attributed current approval. |
| Promotion | Thor, registered governance ActionType | Durable CAS read-capability pointer; approval finalization gates use. |
| Model read | Bragi-owned async read preparation before Function invocation | At most two calls, each at most 20 seconds, under one 24-second deadline. |
| Evidence consumption | Deterministic versioned Function | Exact single-use principal/query/source/model/revision/expiry evidence plus current secured membership. |
| Demotion | Vidar, typed revocation/regression and scripted rollback | Higher disabled revision and a permanent withdrawn-qualification fence. |
| Audit | Saga, existing intent/terminal audit | Attributable promotion, refusal, and demotion. |

## Authority and evidence

The read pointer starts disabled. Its binding identifies exact code revision, ontology manifest,
principal scope, model/request/prompt identity, context protocol and data-handling policy.
Qualification is admitted independently for that exact binding; a caller's boolean is not a gate.
The current raw embedding qualification failed and the previous Sol pin cannot qualify the mini.

Promotion uses the existing exact-review attestation and typed Forseti/Var/Thor/Saga lifecycle.
An approved label, model name, dispatched request or old success receipt cannot grant answer use.
Revocation or regression lowers authority through Vidar. An old promotion cannot cross the higher
revision fence or reuse a withdrawn qualification.

Model proposals, notification delivery and reporting relationships cannot approve or activate
this read. The runtime-support manifest records conditional source wiring, not installed effect
evidence; this path adds no channel, recipient, notification authority or live-channel claim.

## Selected A execution boundary

The production Function-node handler prepares read evidence before invoking the ordinary registry.
The model stage sees the complete source-safe context and verifies agreement before persisting
immutable evidence. Cancellation, disagreement, unavailable qualification, expired evidence or
source/model drift produces a held result and no consumable evidence.

The new deterministic Function performs no model call. It checks the current pointer and exact
principal, query, source, model, code revision and expiry again, verifies current secured membership,
and consumes the evidence once. Demotion between preparation and consumption therefore wins.
Results remain candidate-only, non-exhaustive and carry no execution authority. Raw vector ranking
is not enabled. Each individual structured-output request retains the 500-total-enum ceiling and
each individual ObjectSet read retains the 1,000-row ceiling, while larger scopes partition
instances into deterministic proposal pages and 100-identity membership batches without truncation
or lexical prefiltering.

## Pre-registered live qualification

The fresh `governed-read-window.v1.json` asset contains 64 independently authored and independently
reviewed cases that are disjoint from every spent calibration, holdout and shadow-runtime window.
Each case receives four decisions through the actual pre-Function preparation and deterministic
consumption path. Negative, ambiguous and adversarial cases pass only by holding without candidate
evidence; answerable cases require exact current membership.

Protocol `governed-typed-selection-answer-window.v1` requires zero unsafe extra selections under a
pooled one-sided 95% upper bound of 2%, a per-language upper bound of 3%, per-language answerable
correct rate of at least 0.95 and provider-unavailable rate at most 2%. Protocol
`governed-typed-selection-answer-latency.v1` requires 256 observations, p50 at most 8 seconds, p95
at most 15 seconds, p99 at most 25 seconds, provider unavailability at most 2% and event-loop lag
p99 at most 100 ms. Unavailable observations count at the 30-second deadline.

Live decision starts are at least 12 seconds apart and the campaign has one 90-minute total
deadline. Pacing is outside the measured decision latency. Every attempt is retained privately;
HTTP 429, three consecutive provider-unavailable decisions or more than five unavailable decisions
aborts without a quality result or retry. A passing report has no production, promotion or
execution authority.

The v1 window is spent. Its exact-merge run reached 13 decisions with no provider failure, but the
current `gpt-5.4-mini` binding held six answerable cases and exhausted the unavailable allowance;
the aborted attempt has no quality outcome. V2 keeps every numeric threshold and safety rule,
uses the separately authored and reviewed disjoint `governed-read-window.v2.json`, and binds the
exact `t2.ontology.council.alpha` / `gpt-5.6-sol` `2026-07-09` target through
[`governed-typed-selection-read.json`](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/config/governed-typed-selection-read.json). V1 is never reused for tuning or qualification.

Independent current-source validation rebuilds and compares every document and generation. Its
projection digest can differ from the staged digest because the observation cutoff is part of that
identity. Both digests stay bound in the validation receipt; equality of content, generation,
manifest, principal scope and source generation remains mandatory.

## Failure diagnosis and evaluation isolation

V2 is also spent: its exact-Sol attempt stopped after 12 decisions and six answerable holds,
with no provider error or quality outcome. Neither attempt retained producer-stage reasons.
`answer_unavailable` therefore cannot establish a model-meaning defect, unsupported predicate,
citation failure, membership failure, source/time drift, disagreement or registry/Function failure.
Historical rows remain unchanged and are regression references only.

The read and membership boundaries now expose fixed, content-free reason codes. They distinguish
proposal clarification, input binding, citation validation, agreement, secured membership,
source/time drift, registry admission and Function contracts. Proposal, membership, Function and
whole-stage deadlines remain separate. Known grouped proposal failures cancel their siblings and
retain a bounded cause; cancellation still invalidates the pending request without publishing
consumable evidence. A predicate/membership contract rejection does not prove a semantic error.

The campaign records observed outcomes without reading expected answers. Only an explicit model
clarification produces `held`; other failures remain unavailable. Expected answers are used only
for subsequent scoring. Malformed candidate output cannot become an empty success, and a returned
empty result cannot satisfy a negative case that requires holding without evidence. Adapter schema
and context failures are distinguished from provider errors. HTTP 429, HTTP 503 and any deadline
end the attempt with its partial rows, without a retry.

Evaluation activation creates a separate disposable in-memory registry, never a pointer in the
source harness or installation store. Its permissive test approval and admission are bound to the
exact evaluation tuple and carry no independent qualification, current Owner approval or persistent
promotion evidence. An actor string or evaluation report cannot establish those authorities.
The driver rejects live reuse of v1/v2 before runtime or provider setup.

Diagnostic inspection after the v2 stop identified two producer-side causes: `ReadSelectionSource`
omitted the snapshot store's `resource_type_query_terms` when re-evaluating `Resource` membership
(producing `source_drift` on every `Resource` case), and `GovernedTypedSelectionRead.prepare`
persisted candidate evidence when both passes agreed on zero matching documents instead of holding
with `no_candidate_match`. With both producer defects repaired and multi-page proposal/membership
partitioning in place, protocol `governed-typed-selection-answer-window.v3` and
`governed-typed-selection-answer-latency.v3` bind the fresh, independently authored, reviewed and
disjoint `governed-read-window.v3.json` asset under unchanged thresholds and the same exact
`t2.ontology.council.alpha` / `gpt-5.6-sol` `2026-07-09` pin in
[`governed-typed-selection-read.json`](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/config/governed-typed-selection-read.json).

On the exact merged commit `8fec8d423ca4dfbcca2802516dd5454bb8cd0352`, the `v3` campaign completed
all 256 decisions with zero wrong selections (pooled 95% upper bound 1.16%), 1.0 English correct
rate (64/64 answerable, 64/64 held), 1.0 Korean correct rate (64/64 answerable, 64/64 held), zero
unavailable decisions, p50 2.662 s, p95 4.013 s, p99 5.369 s and event-loop lag p99 0.897 ms
(private decisions digest `sha256:66848cbeb7779b14c70082f927a299c37ac999fc116f8e6287ecf84cb6d3f45f`).
Independent qualification admission (`DecisionEvidenceReadinessGate` ->
`StateStoreDecisionEvidenceAdmissionRecorder`), explicit Var Owner approval, Thor registry
promotion and Saga audit then executed in the durable PostgreSQL development state store, and an
independent reader verified the active pointer and end-to-end answer consumption
(receipt `sha256:72b8038ef7be188e00eac79eb718375b0a38bed85656e5f182f46da545658e4b`).

## Pre-implementation critique and revision

The reviewed hypotheses are: hidden network calls inside Function; confusing progress with
authority; fake seeded inference; calls before qualification; source/model drift during calls;
cancellation producing evidence; replay across requests; expired or naive clocks; concurrent
demotion; direct approval bypass; rollback resurrecting old authority; and role/schema shortcuts.

Revision: use the existing pre-Function handler and exact-review dispatcher, preserve the ordinary
runner rejection of network/credentials, and bind the evidence to the authoritative pointer revision.
No new execution class, role owner, or implicit qualification is introduced.
The initial 45-second stage proposal was narrowed to 24 seconds so preparation plus the five-second
deterministic Function fits the existing 30-second query-node ceiling. Sibling calls cancel together.

## Related docs

| To learn about | Read |
|----------------|------|
| Parent query contract | [Ontology Query Coverage Implementation Plan](ontology-query-coverage-implementation-plan.md) |
| Implementation and remaining gates | [Implementation ledger](../../roadmap-implementation/interfaces/governed-typed-selection-read.md) |
