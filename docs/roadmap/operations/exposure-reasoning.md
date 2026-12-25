---
title: Exposure Reasoning
---

# Exposure Reasoning

This document designs how FDAI would reason about potentially unsafe endpoint compositions that
have no CVE. The design joins typed resource facts, identity controls, product admission, API
authentication, and backend evidence, then records the premises and refutations behind each
conclusion.

> **Status: design only. Nothing in this document is implemented.** No collector, evaluator,
> mechanism catalog, probe, model adapter, or command exists in this repository. An earlier local
> Python prototype was never merged, and the product is now Rust. Every component below is planned,
> and P0 is the next step. See the
> [implementation ledger](../../roadmap-implementation/operations/exposure-reasoning.md).

> **Scope:** The design is shadow-only. It grants no execution, approval, or rule-promotion
> authority, and nothing is promoted or deployed automatically. It differs from
> [AI-automated offensive exposure defense](ai-offensive-exposure-defense.md), which models attacker
> speed and login-attack economics and maps them to detection and containment; this document asks
> whether one evidenced configuration path violates a reviewed security invariant.

## Design at a glance

The planned assessment follows a directed path:

```text
Secured ObjectSet from the ontology instance store
  endpoint --portal_exposes_api_product--> product --api_product_includes_api--> API --routes_to--> backend
  typed facts + source/time/completeness metadata
  -> bounded T0 predicates and path-specific refutations
  -> holds | refuted | unknown
  -> inert report signals and review candidates
```

- **T0 (deterministic rules):** a bounded typed predicate interpreter, not generated Rego, so
  candidate expressions stay non-executable and independently testable.
- **T1 (structural similarity):** suggests reviewed mechanisms.
- **T2 (grounded model reasoning):** proposes inert predicates. Only the deterministic verifier may
  accept a candidate for later review.

The design detects violations of modeled invariants, not every unknown vulnerability. Configured
exposure, demonstrated reachability, and exploitation are different claims.

Example: observed facts show a public portal, a password provider, and a published product that
approves subscriptions automatically -> T0 finds no refutation on that path -> `holds` -> inert
report signal for review -> no action.

## Implementation plan

No phase has started. Each exit condition is something to demonstrate, not a result already held.

| Phase | Planned component | Exit condition |
|-------|-------------------|----------------|
| P0 | Frozen E1-E6 competency cases and API Management path corpus | Existing `Resource` objects answer the questions, or a failed case justifies a new declaration. |
| P1 | Configured endpoint extraction and bounded API Management child reads | Custom domains, unavailable sources, pagination scope, and ETag drift are tested. |
| P2 | Five data-defined mechanisms and bounded T0 path evaluation | Positive, refuted, unknown, stale, conflicting, partial, cyclic, and budget cases pass. |
| P3 | Explicit opt-in HTTPS HEAD observation with DNS pinning and audit | A mock transport confirms HEAD, Host/SNI, no credentials, denial, and cancellation. |
| P4 | T1 structural candidate ranking | Suggestions create no findings and declare no safety. |
| P5 | Two-model residual proposal lane and minimized Azure adapter | Digest, citation, disagreement, disabled-path, and no-retry provider tests pass. |

Completing these phases would not be live validation or activation. Both remain separate.

## P0 corpus

P0 freezes the questions and expected answers before any declaration or evaluator is written.

### Competency questions

| Id | Question |
|----|----------|
| E1 | Which configured entry points belong to the selected Resource? |
| E2 | Which declared UI setting contradicts observed API behavior? |
| E3 | Which endpoint/product/API/backend path permits credential acquisition? |
| E4 | Which required fact or relationship is unknown, partial, conflicting, or stale? |
| E5 | Which reviewed mechanisms have a matching structural fingerprint? |
| E6 | Which premises, refutations, and evidence references explain this conclusion? |

### API Management path facts

The path cases evaluate the `INV-CRED` mechanism on the path
`endpoint -> product -> API -> backend`.

| Path node | Fact | Value in the positive case | Value that refutes the path |
|-----------|------|----------------------------|-----------------------------|
| endpoint | `public_access` | `true` | `false` |
| endpoint | `basic_enabled` | `true` | `false` |
| product | `published` | `true` | `false` |
| product | `subscription_required` | `true` | `false` |
| product | `approval_required` | `false` | `true` |
| API | `caller_auth_required` | `false` | `true` |
| backend | `caller_auth_required` | `false` | `true` |

### API Management path cases

| Case | Expected | Given |
|------|----------|-------|
| Positive | `holds` | The snapshot and path are complete, every relationship is independently verified for the current inventory generation, and every fact is observed with its positive-case value. |
| Refuted | `refuted` | The snapshot and path are complete and at least one fact is observed with its refuting value. |
| Unknown | `unknown` | The snapshot or path is incomplete, or nothing observed refutes the path and a required fact or relationship is missing, partial, conflicting, or stale. |

The corpus must also hold these boundaries:

- **Backend credentials:** a gateway-to-backend managed identity or service credential does not
  authenticate the original caller, so it does not refute the path.
- **Generic authentication:** a generic `strong_auth` fact cannot refute a credential-acquisition
  path. Policy text alone does not prove effective inherited authentication.
- **Approval configuration:** a missing or malformed value stays `unknown`, never "not permissive".
- **Reachability:** the gateway public-network flag does not establish portal privacy.
- **Lane:** a desired policy, execution intent, or derived claim cannot stand in for an observed
  fact.
- **Path scope:** `refuted` covers this mechanism and path only. It is not an all-clear.

## Capability-composition reasoning

The next question after P0-P5 is: can an actor compose evidenced capabilities into an effect that
violates an approved constraint? The search space is open-ended across resources, policies,
identities, and time. A finite scenario catalog cannot enumerate it or prove the absence of unknown
weaknesses. The design therefore composes reviewed semantics instead of only matching named cases,
with deterministic verification unchanged.

### Semantic kernel

| Concept | Required meaning |
|---------|------------------|
| Initial capability | What the actor can actually control or perform, on which target and scope. A hypothetical initial compromise stays an explicit assumption. |
| Conditional transition | The conjunction of capabilities, resource state, and controls needed to obtain a further capability or effect. A resource dependency alone is not delegation. |
| Trust boundary | Issuer, subject, audience, tenant, environment, and management/data-plane conditions accepted at each hop. |
| Time | Overlapping validity intervals, compatible source generations, revocation semantics, and documented propagation delays. |
| Constraint | A versioned approved requirement from the desired lane, not an expectation inferred from observed configuration. |
| Proof | Premises, source receipts, derivation steps, scoped refutations, missing observations, and model/release identity. |

Use existing canonical types and evidence lanes only where their semantics fit. `Principal` has
purpose-bound fields; `AccessGrant` represents an applied governed grant, not every provider role
assignment. Pre-incident hypotheses do not fabricate an Incident, denied-action `SecurityEvent`, or
incident-bound `CausalHypothesis`. A failed competency case must justify any new declaration.
Analysis uses private proof structures and reviewed query contracts, not a second authority graph.

### Bounded reasoning

Search forward from evidenced actor capabilities and backward from protected effects. Join only
type-, scope-, policy-, and time-compatible transitions. Source-specific evaluators keep their own
allow, deny, condition, inheritance, and token semantics; one service's authorization rules cannot
stand in for another's. A possible capability is not evidence that it was used.

For example, control of a development input, promotion of that artifact into a production workload,
and that workload's access to protected data may compose into an unintended path with no matching
scenario id. Each transition still needs evidence of actor control, approval boundaries, actual
identity use, and effective permission. Shared identity or topology alone does not prove the path.

- **Closed semantics:** reviewed semantics compile into a bounded typed intermediate
  representation. Unregistered links, arbitrary code, free variables, and unsupported negation are
  rejected. Missing service semantics produce a model gap, not an invented transition. Agreement
  between models is neither independent verification nor permission to activate an extension.
- **Proofs:** each conclusion records a directed acyclic graph of supporting derivations. Missing,
  partial, stale, or conflicting evidence stays `unknown` with reasons. A refutation cuts only the
  evidenced path.
- **Separate claims:** capability, reachability, reproduced behavior, observed impact, and verified
  mitigation stay distinct. Results pin the query scope, cutoff, source generations, logic and
  ontology releases, assumptions, explored boundary, and `execution_authority=false`.
- **Refutation coverage:** refuting an existential rule requires coverage of its whole in-scope
  typed entity domain, not only the relationship rows that happened to be observed. Missing
  eligible bindings, or an unbounded literal existential, cannot certify a refutation. One concrete
  supported witness still suffices for `holds`.
- **Bounds:** states, transitions, depth, time, and observations are bounded. Merging equivalent
  states preserves decision-relevant capability, policy, and time distinctions. An abstraction that
  can introduce spurious paths needs a concrete counterexample check before a supported finding.
- **Faithful retention:** a proof keeps its actual evidence, premises, validity interval, source
  generations, and assumptions. Distinct blocked paths keep their own rule and premise identities,
  and proof reuse cannot fabricate evidence for another refutation.
- **Budget limits:** pruning and early stopping are recorded in the explored boundary. Complete
  admitted evidence with a supported monotone root may keep `holds` under unrelated search limits.
  Incomplete or unsupported inputs cannot, and budget-limited refutations stay `unknown`.
- **No safety claim:** "no path found" means no supported path in the explored model, never that
  the environment is safe. Invalidate proofs when premises change, and reconcile periodically.

### Competency-led delivery plan

No step has started.

| Step | Planned deliverable | Exit condition |
|------|---------------------|----------------|
| S1 | Capability and transition contracts | Cases cover conjunctive permissions, delegation versus topology, issuer/audience/tenant boundaries, overlapping time, revocation, and conflicting evidence; each has supported, refuted, and unknown outcomes. New declarations answer demonstrated model gaps only. |
| S2 | Typed composition and proof engine | Unseen combinations yield replayable proofs or scoped refutations without case-id lookup; unsupported semantics, spurious abstract paths, cycles, and exhausted budgets cannot become findings or safety claims. |
| S3 | Source binding and incremental invalidation | Each premise binds an authorized source generation; changed or revoked evidence invalidates dependent proofs, and missed-event reconciliation agrees with a full recomputation. |
| S4 | Independent novelty and counterexample evaluation | Held-out relationship compositions, cause families, and time boundaries publish proof validity, precision and recall, held and truncated fractions, sample sizes, and cost against frozen independent expectations. |
| S5 | Scoped operational qualification | An evidence-only check requires externally admitted reproduction, independent effect, mitigation readback, legitimate behavior, shadow, and promotion and recall receipts for one program, release, revision, scope, and approval. Synthetic evidence is lab-only. |

S1 needs no minimum corpus size. Cases distinguish competing interpretations rather than fill
per-service quotas, and one held-out cause is never split into training and evaluation by renaming
resources. Freeze risk-based thresholds before evaluation, keep failures, negative controls, and
observation gaps separate, and never count scenario rows as reasoning coverage.

### Capability evaluation contracts

- **Exact releases:** a capability program binds typed predicates and range-restricted conjunctive
  rules to exact ontology and logic releases. Derived predicates cannot be supplied as observed
  evidence, and literal values use exact equality, not natural-language classification.
- **Source-owned facts:** unary facts carry source scope and generation. Binary facts come only
  from independently verified canonical links. An ARM role or network dependency does not imply
  effective access.
- **Time:** a proof ends at the original freshness deadline or an earlier explicit expiry.
  Narrowing an interval never restarts freshness, and expiry boundaries are exclusive.
- **Admission:** evaluation reads only an admitted object set and a grounded goal. Without an
  injected program the result is explicitly unavailable, never a default or a safety claim.
- **Provenance limits:** source metadata allows at most 32 evidence references and 4096 UTF-8 bytes;
  enriched evidence allows 128 and 16384. Over-budget input is rejected, never truncated.
- **Cache:** keys cover program, snapshot, goal, cutoff, and budget. Retention is bounded (4 MiB
  serialized by default), and source, evidence, or scope changes invalidate affected entries.
- **Evaluation:** expected outcomes are admitted independently and frozen. Wrong definite answers,
  including definite answers to unknown expectations, have their own threshold. Renamed identical
  inputs are not independent samples.
- **Verification:** every external verifier returns a real Boolean. Expired, unadmitted, reused,
  mismatched, or non-independent receipts are rejected, and provider failures stay explicit.
- **Authority:** even complete operational evidence carries `execution_authority=false`. The
  approving human and the executor remain separate identities.

Known cases stay as regression evidence, not executable truth or a quota to author before
implementation. New service semantics require source review and independent observations before a
verifier can use them. A finite model, proof search, benchmark score, or model agreement never
establishes completeness, zero-day discovery, or live exploitability.

## Ontology and evidence contract

The design reuses `Resource` objects for independently identified observed facets and the declared
`routes_to` LinkType for API-to-backend forwarding. It plans two directed LinkTypes,
`portal_exposes_api_product` and `api_product_includes_api`, because portal presentation and product
membership are neither ownership nor network forwarding. Both are many-to-many. No ObjectType is
planned unless a P0 case shows that one is needed.

- **No inferred edges:** no reverse link is inferred, and a missing relationship is never replaced
  by a name match, URL match, or preassembled path. Diagnosis never rewrites provider topology.
- **Verified links:** each accepted edge needs independently verified observation metadata bound to
  the current inventory generation. A source observation never verifies itself.
- **Explicit gaps:** a missing or stale annotation stays a gap. A role from a desired or execution
  lane is not an observed role.
- **Fact metadata:** facts carry lane, authority, source revision, effective and recorded time,
  cutoff, freshness ceiling, completeness, synthetic status, conflicts, and evidence references.
  Coerced booleans and incompatible lane authorities are rejected. A provider-reported UI setting
  is an observed fact, not an approved desired policy.

### Runtime binding

Diagnosis is planned as a read-only, source-derived function over an issued object set from the
ontology instance store. It would invoke no planning model. Heimdall and Bragi would call it for
observation and presentation, and neither would receive execution rights. A named principal needs a
principal scope digest and authentication references before any graph read. Substituted or unissued
data is rejected, and stale receipts, partial or redacted scopes, and unavailable relationships are
held. Collection alone never writes the store or manufactures link verification.

## Bounded inference

The planned mechanism catalog contains Boolean predicates over explicit node kinds and reviewed
fact keys. It has no script, arbitrary property access, tool call, or execution expression.

| Mechanism | Premises | Refutation scope |
|-----------|----------|------------------|
| `INV-INTENT` | Signup UI disabled and signup API independently observed active | Only the registration behavior; product approval does not refute it. |
| `INV-CRED` | Configured public access, Basic provider, published subscription-required product with automatic approval | This product/API/backend path; caller authentication must be observed through `caller_auth_required`. |
| `INV-ORIGIN` | Public entry point, state-changing behavior, missing tenant binding explicitly observed | This origin-binding violation only. |
| `INV-MGMT` | Public management or SCM entry point with weak authentication explicitly observed | This management authentication boundary only. |
| `INV-DEFAULT` | Public portal and a permissive built-in product configuration | This product configuration only. |

All premises must be true and every refutation false before `holds`. Missing evidence is `unknown`.
An observed false premise or true refutation yields `refuted` for that mechanism and path. Traversal
is limited to 128 visited path states and depth eight. Cycles, depth limits, unmodeled endpoints,
and exhausted budgets are reported, never silently truncated. Each conclusion cites its path edges
and its premise and refutation facts.

### Impact is separate from certainty

| Supported result | Potential impact |
|------------------|------------------|
| Credential path with sensitive or unknown backend data class | `critical-potential` |
| Credential path with independently classified public-only data | `medium-potential` |
| Public weakly authenticated management plane | `high-potential` |
| Other supported invariant violation | `medium-potential` |
| Refuted mechanism or path | `not-demonstrated`, not proof of overall safety |
| Unresolved evidence | `unknown` |

An unknown data class can raise the potential impact but never the evidence grade.
`configuration-inferred` never means exploitation or an independently confirmed vulnerability.

## Azure collection

Planned endpoint extraction covers API Management, Web Apps, Storage accounts, Cosmos DB, AKS, and
Cognitive Services, reading reviewed fields only. Unsupported types and malformed addresses remain
coverage gaps. An address does not prove that a listener is reachable from the internet.

The planned API Management collector reads exact composition-supplied resources in one
subscription: service properties with an ETag reread fence, signup UI settings, identity providers,
products, API definitions, and bounded product-to-API membership.

- **Read-only:** every request is a single-attempt GET with byte, page, and time ceilings.
  Pagination cannot change the management host or the requested collection.
- **No secrets:** no subscription-key, named-value secret, or `listSecrets` operation is requested.
  Only normalized facts are retained. A backend address becomes an opaque identity and is not
  contacted.
- **Strict identity:** child ids, names, types, and ancestry must match the requested collection.
  Duplicates and changed pagination versions fail explicitly.
- **Generation:** the source generation covers scope, nodes, relationships, and gaps, so a
  membership or backend change invalidates it. A wrong-audience or expired token is rejected before
  any read.

Limits that remain even when collection exists:

- The gateway public-network flag does not establish portal, SCM, or management-plane privacy.
- A Basic provider does not prove that signup succeeded. Signup API behavior remains unknown.
- A main-resource ETag fence does not prove an atomic snapshot of every child collection.
- A SKU label alone establishes neither safety nor susceptibility.

## Authorized listener observations

The planned probe is disabled by default. It accepts only an attributed, unexpired grant bound to
the exact snapshot digest and endpoint identities, allows at most 16 distinct attempts per probe
instance, and reserves each attempt before dispatch to prevent duplicates. It sends an HTTPS HEAD
request for the root path only:

- Resolve only the approved hostname; reject non-global, mixed, excessive, or changing DNS answers.
- Connect to the selected address while preserving Host and TLS server-name verification.
- Disable environment proxies, credentials, cookies, redirects, and body retention.
- Bound resolution time, request time, and response headers.
- Audit intent before dispatch and the terminal outcome afterward, including denial or cancellation.

A response proves only that a listener answered. It cannot upgrade the path or prove that a control
can be bypassed. The design excludes state-changing probe requests and automatic upgrade to a
confirmed finding, because unknown server behavior cannot be assumed harmless.

## T1 and T2 candidates

T1 would rank structural overlap of known subject and fact keys with reviewed mechanisms. It ignores
provider names and lexical similarity, and its suggestions are not findings.

T2 will be disabled by default and run only when T0 stays unresolved. It requires two distinct model
families and a reviewed prompt. Calls are sequential, deadline-bound, and never retried
automatically. Only node kind and plane, Boolean facts, hashed node identities, and opaque citations
may be sent; resource ids and hostnames are not. Oversized or truncated answers, tool attempts,
unsupported citations, snapshot drift, and model disagreement are rejected, and the deterministic
interpreter checks the predicate against the frozen evidence.

An accepted result is an inert candidate, not a promoted rule or a confirmed defect. Review and the
authoritative promotion registry remain separate.

## Integration and ownership

Huginn would own collection, Heimdall observation, Forseti review, Norns learning, Mimir rule
stewardship, and Saga audit. The components are mechanical helpers with no authority: no new agent,
no direct inter-agent call, and no replacement authority channel. Findings and coverage gaps would
reach operators as report signals. Live validation, live model use, and any
state-changing test require separate authorization and the applicable safeguards.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery state and remaining work | [Implementation ledger](../../roadmap-implementation/operations/exposure-reasoning.md) |
| Attacker speed and login-attack defense | [AI-automated offensive exposure defense](ai-offensive-exposure-defense.md) |
| Canonical objects and state lanes | [Operating Ontology](../architecture/operating-ontology.md) |
| Declaration boundaries | [Operating Ontology Metamodel](../architecture/operating-ontology-metamodel.md) |
| Support and refutation | [Operational Hypothesis Loop](../rules-and-detection/operational-hypothesis-loop.md) |
| Report projection | [Reporting subsystem](../interfaces/reporting-subsystem.md) |
