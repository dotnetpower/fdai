---
title: Policy Abstraction and Control Objectives
---
# Policy Abstraction and Control Objectives

This document defines the semantic layer between FDAI's operating ontology and its concrete Rules
and OPA/Rego policies. It introduces provider-neutral `ControlObjective` and
`RuleObjectiveBinding` records so operators can find and explain reusable control intent without
turning ontology, search, or generated groupings into evaluation authority.

> **Authority boundary:** `Rule`, `Assignment`, `PolicyArtifact`, OPA evaluation, `Verdict`, and
> `ActionType` keep their existing responsibilities. A control objective or binding can narrow a
> candidate set, but it cannot evaluate evidence, set effect or enforcement, approve, or execute.
>
> **Scale boundary:** The semantic index may cover the full active and discovery corpora. The
> operating graph remains a bounded read model and does not ingest every collected Rule.

> **Status (2026-12-27):** Design only. The reviewed records are in
> [`rule-catalog/control-objectives/`](../../../rule-catalog/control-objectives) and
> [`rule-catalog/rule-objective-bindings/`](../../../rule-catalog/rule-objective-bindings), but no Rust code reads them.
> Rust loads the rules themselves and evaluates their Rego policies.

## Design at a glance

The abstraction represents a stable operational invariant, not another executable policy. One
objective can be realized by several version-pinned Rules whose provider, resource shape,
evidence, parameters, or implementation differ.

![Design at a glance. The main stages are Natural-language request, Typed operational intent, Applicable ControlObjectives, Verified RuleObjectiveBindings, Active Rules and Assignments, PolicyArtifact, OPA or deterministic evaluator, Verdict, Governed ActionType path.](../../diagrams/generated/fdai-roadmap-rules-and-detection-policy-abstraction-and-control-objectives-01.en.svg)

The flow preserves three boundaries:

- **Meaning:** The ontology and `ControlObjective` describe the invariant and applicable semantic
  context.
- **Governance:** `RuleObjectiveBinding`, `Rule`, and `Assignment` select an exact active control,
  scope, parameters, effect, and enforcement mode.
- **Decision:** The existing deterministic evaluator produces the decision. Search and semantic
  grouping remain candidate-only.

## Repository baseline

A deterministic inventory on 2026-08-13 found 8,549 unique Rule records. The count separates
authored executable policy from collected discovery material. Reproduce it by loading YAML under
`rule-catalog/catalog` and `rule-catalog/collected`, selecting mappings with `id` and
`check_logic`, then grouping `check_logic.kind` and `source`; the implementation history records
the exact result used by this design.

| Corpus fact | Count | Interpretation |
|-------------|------:|----------------|
| Total Rules | 8,549 | Unique records under curated and collected catalog roots |
| Authored Rego Rules | 62 | Rules with a current `.rego` implementation |
| Expression Rules | 8,487 | Collected normalized expressions, not 8,487 Rego modules |
| Azure Policy records | 3,628 | Discovery records from Azure built-ins |
| kube-bench records | 4,859 | Discovery records from benchmark controls |

The existing model already provides important boundaries:

| Existing artifact | Responsibility | Required treatment |
|-------------------|----------------|--------------------|
| `Rule` | One concrete, testable operational control | Preserve as the evaluation and finding identity |
| `PolicyArtifact` | Deterministic implementation metadata | Preserve; don't replace with a semantic concept |
| `implemented_by_policy` | Rule-to-policy implementation relation | Reuse for exact policy resolution |
| `Assignment` and `RuleSet` | Scope, parameters, effect, and enforcement | Keep governance outside the objective |
| Semantic manifests and surfaces | Candidate-only search meaning | Extend with typed objective references after promotion |
| Active and discovery corpora | Operational vs. inert catalog material | Keep isolated through search, projection, and evaluation |

The missing contract is a stable family identity plus a proof-carrying relation from that family to
an exact Rule version. Creating another generic `Policy` object would duplicate the existing Rule,
governance, and implementation artifacts.

## Semantic model

### ControlObjective

`ControlObjective` is a versioned, provider-neutral invariant such as "a node pool remains
available after one zone fails." It should contain:

- a stable id, version, title, and bounded description;
- operating domain and protected outcome references;
- applicable ontology type and property references;
- a normalized predicate family that describes intent without an active threshold;
- provenance, lifecycle state, supersession, and content digest;
- localization and semantic-surface references used for search and explanation.

It does not contain an OPA package, provider field path, assignment scope, active parameter value,
effect, enforcement mode, risk decision, or action authority. Those values change independently
and remain in their existing contracts.

### RuleObjectiveBinding

`RuleObjectiveBinding` is an immutable catalog record connecting one objective version to one
exact Rule version. It should contain:

- objective and Rule version references plus their content digests;
- relationship kind, initially `realizes` or `partially_realizes`;
- applicability delta for provider, resource subtype, evidence shape, and environment constraints;
- declared variant dimensions such as threshold, unit, aggregation window, or exception model;
- normalized implementation and evidence signatures;
- an optional equivalence receipt and explicit non-equivalence reasons;
- provenance, reviewer, lifecycle state, and content digest.

The binding is first-class because the current LinkType shape cannot carry version pins,
applicability deltas, and proof receipts safely. The ontology may project the record and its links
for bounded queries, while Git catalog-as-code remains authoritative.

### Relationship rules

- One objective may have many bindings and many Rules.
- One Rule may realize several objectives only when each binding has independent applicability and
  evidence.
- Sharing an objective does not imply that two Rules are implementation-equivalent.
- A binding to a discovery Rule remains discovery-only and cannot enter OPA evaluation.
- Retirement of a Rule closes its binding for new resolution without deleting historical replay.
- Objective replacement creates a new version and explicit supersession; it never rewrites prior
  decisions.

A binding inherits the corpus of its referenced Rule. A discovery binding is indexed and returned
only when discovery scope was explicitly requested. A binding has no independent corpus-promotion
switch; promoting or retiring the referenced Rule through existing governance changes where the
binding may appear.

## Applicability and resolution

Objective-aware resolution uses existing authorities in this order:

1. Resolve the operator request into typed intent and exact ontology identities.
2. Search the requested corpus for objectives whose reviewed type, property, and outcome
  constraints match, then use digest-valid bindings to produce Rule candidates only.
3. Independently apply existing Rule lifecycle and Assignment governance to determine which exact
  Rules are active and eligible for evaluation at the requested scope.
4. Resolve Assignment parameters, effect, and enforcement without accepting values from the
  objective or binding.
5. Resolve `PolicyArtifact` through `implemented_by_policy` for each governance-eligible Rule.
6. Evaluate current schema-valid evidence through OPA or the registered deterministic evaluator.
7. Return a decision or hold for clarification. Only the normal governed action path may act.

Missing objectives do not block exact Rule-id evaluation. Missing or stale bindings disable the
objective-aware shortcut and fall back to exact or lexical Rule retrieval with explicit degraded
state. A discovery result never falls through into active evaluation.

## Equivalence and refinement

Embeddings and model-generated summaries may propose families, but they do not prove equivalence.
The refinement pipeline is:

```text
deterministic source parsing
  -> normalized candidate signatures
  -> candidate family proposal
  -> applicability and counterexample analysis
  -> independent equivalence validation
  -> reviewed objective and binding promotion
```

An `EquivalenceValidationReceipt` should pin the compared Rule versions, normalized predicate or
OPA AST digests, required evidence, parameter domains, counterexample set, validator version,
evaluator version, result, failures, and reviewer. It distinguishes:

- **same objective:** both Rules protect the same invariant;
- **same applicability:** both accept the same target and evidence domain;
- **same behavior:** both return the same canonical OPA decision for every case in the frozen
  corpus. This is finite-corpus evidence, not universal semantic equivalence;
- **same normalized implementation:** behavior matches and normalized OPA AST digests are equal.
  This does not claim byte-identical source or equivalence outside the frozen corpus.

Only the first relation is required to share a `ControlObjective`. Automated promotion based only
on vector distance, names, categories, imported profile membership, or shared Rego imports is not
supported.

The mechanical validator snapshots and verifies exact policy bytes before parsing or evaluation. It
pins exact Rule versions, policy and normalized AST digests, the canonical corpus, the owned validator source set,
and the OPA executable bytes and version. A run accepts at most 256 cases, 1 MB per input, 8 MB per
corpus, 1 MB per policy, 8 MB per AST, and 1 MB per OPA response. Each child process is limited to
60 seconds and the complete comparison to 300 seconds. Output is bounded while it is received.
Timeout, output overflow, malformed or undefined output, pin drift, and tool failure all produce a
sanitized `inconclusive` result without retaining inputs, decisions, paths, provider errors, or
stderr. Mechanical evidence never creates a reviewed receipt or changes lifecycle or authority.

### P1 validator hardening record

| Round | Finding closed |
|-------|----------------|
| 1 | Pinned exact Rule versions and canonical corpus identity instead of comparing names or objectives. |
| 2 | Snapshotted verified policy bytes to prevent path replacement between digest and evaluation. |
| 3 | Rejected non-finite, non-positive, and over-limit process timeouts. |
| 4 | Pinned OPA version output and executable content instead of trusting a command name. |
| 5 | Added one monotonic total deadline across identity, parsing, and all case evaluations. |
| 6 | Replaced free-form failures with stable categories and bounded Rule and case context. |
| 7 | Narrowed the implementation claim to normalized AST equality after complete behavior parity. |
| 8 | Removed fallback evaluator identities so conclusive evidence always pins the resolved tool. |
| 9 | Preserved the resolved evaluator pin when later policy or evaluation work becomes inconclusive. |
| 10 | Bounded stdout while reading, discarded stderr, and proved timeout and overflow termination. |
| 11 | Executed an exact-byte OPA snapshot after identity hashing and proved configured timeout propagation into evaluation. |
| 12 | Bound the validator pin to a canonical manifest of every directly owned source module in the decision path. |
| 13 | Preserved exact JSON decimal semantics in OPA decisions and rechecked the total deadline before returning conclusive evidence. |

After round 13, no known Medium-or-higher validator finding remains. The residual Low risk is local
tool or file-system failure, which fails closed as `inconclusive` and grants no authority.

### Promotion gate

Mimir is the single accountable agent for objective and binding lifecycle transitions. Heimdall
produces independent validation receipts, but those receipts cannot promote an artifact. A Mimir
promotion record should require:

- schema, cross-reference, content-digest, provenance, and corpus validation;
- an independent equivalence receipt when equivalence is claimed;
- frozen counterexample and OPA regression results for every affected authored Rule;
- active/discovery isolation and authority-invariant checks;
- a reviewed catalog pull request and a rollback target.

The promotion record pins all evidence and emits a typed transition for Saga audit. Failure keeps
the candidate inert. Promotion changes search and explanation eligibility only; it never changes
Assignment effect, enforcement, risk, approval, or execution authority.

## Storage and scale

The current 8,537-record corpus should not become one operating-graph release.

- **Semantic index:** Store all discovery records and all active Rules in separate complete
  generations. Every result retains its corpus and generation identity.
- **Operating graph:** Project reviewed objectives plus active bindings needed by assigned Rules,
  current questions, or declared competency packs. Preserve the existing 1,000-object bound.
- **Generation identity:** Use row count, a canonical digest root, and bounded chunk manifests for
  corpus-scale generations. Keep inline ordered digests only for small compatibility generations;
  the current 256-digest ceiling cannot represent the full corpus.
- **Replay:** Pin objective, binding, Rule, Assignment, policy, ontology release, and generation
  digests on every objective-aware resolution receipt.

Active and discovery generations use independent activation and rollback pointers. Activation of
one corpus never changes the other.

## Example: multi-zone node pools

The existing
[`kubernetes-node-pool.multi-zone` Rule](../../../rule-catalog/catalog/kubernetes-node-pool.multi-zone.yaml)
and its
[`node_pool_multi_zone.rego` policy](../../../policies/kubernetes/node_pool_multi_zone.rego)
provide a concrete migration example.

1. `ControlObjective reliability.node-pool.zone-failure-tolerance@1` states that a node pool
   remains available after one zone fails.
2. A binding pins that objective to the exact Rule version and declares Kubernetes node-pool,
   availability-zone evidence, and minimum-zone-count as variant dimensions.
3. An Assignment supplies the active scope, threshold, effect, and enforcement mode.
4. `implemented_by_policy` resolves the exact Rego artifact.
5. OPA evaluates the current zone list. Fewer than two zones returns the existing
   `single_zone_node_pool` denial.

The objective improves retrieval and explanation, but the Rule, Assignment, and Rego package still
determine the result. The objective and partial binding now ship as inert candidate records. They
grant no search, evaluation, promotion, or execution authority.

## Agent ownership

The fixed 15-agent pantheon is sufficient. No indexer or policy-abstraction agent is added.

| Stage | Accountable agent | Boundary |
|-------|-------------------|----------|
| Objective, binding, Rule, and policy lifecycle | Mimir | Reviews and promotes catalog artifacts; does not evaluate runtime evidence |
| Candidate family discovery | Norns | Produces inert candidates only |
| Equivalence and retrieval validation | Heimdall | Produces independent receipts; cannot promote |
| Bounded semantic context | Muninn | Materializes pinned read projections |
| Transition and resolution audit | Saga | Appends lifecycle and decision evidence |
| Natural-language presentation | Bragi | Translates and explains; never judges |
| Deterministic runtime decision | Forseti | Uses the resolved exact Rule and evidence; never executes |

Authority-bearing transitions remain typed event-bus messages. Mechanical builders and index
publishers run as Mimir-owned capabilities, not hidden decision makers.

## Operational requirements

| Concern | Required behavior |
|---------|-------------------|
| Failure and degradation | Missing, stale, or invalid objectives, bindings, receipts, or semantic generations fall back to exact and lexical Rule retrieval. They never broaden the candidate set or start evaluation. |
| Corpus mismatch | An active query rejects discovery bindings. A discovery query remains read-only and cannot resolve an evaluation target. |
| Build and rollback | A failed full generation leaves the prior pointer active. Rollback accepts only a retained, corpus-compatible, independently validated generation. |
| Graph limits | Projection stops before the configured object ceiling and reports truncation. An incomplete graph cannot prove that no objective or Rule exists. |
| Policy availability | If the exact evaluator or policy digest is unavailable, the request is held without a decision or action proposal. |
| Security | Source text is untrusted data. Parsers, enrichment, and search receive no executor identity; logs and receipts omit raw operator text, secrets, and provider errors. |
| Observability | Metrics report corpus, generation, objective candidates, binding candidates, ambiguity, stale rejection, fallback, validation holds, build latency, query latency, and rollback without recording query content. |
| Performance | Objective expansion, binding fan-out, result count, graph objects, chunks, and request time use configured hard bounds. Baseline and treatment latency, CPU, and storage are measured on the same current 8,537-record revision before promotion; this design claims no unmeasured SLA. |
## Delivery plan

| Phase | Implementation scope | Focused exit evidence |
|-------|----------------------|-----------------------|
| P0 - contracts | Add schema models, vocabulary declarations, strict loaders, invariants, and fixtures. | Schema and catalog tests reject unknown refs, digest drift, invalid lifecycle, and authority fields. |
| P1 - backfill and proof | Build normalized signatures, equivalence receipts, review workflow, and bindings for authored Rego Rules first. | Migration report is count-balanced; OPA fixtures and Rule identities are unchanged. |
| P2 - scalable generations | Extend generation identity to count/root/chunk manifests and add objective/binding search documents without merging corpora. | Full current 8,537-record load, atomic activation, stale rejection, and rollback tests pass. |
| P3 - runtime composition | Extend catalog projection, objective-aware retrieval filters, resolution receipts, function registration, composition, and query planning. | Read-only search degrades explicitly; evaluation cannot start without exact active Rule and current evidence. |
| P4 - rollout | Run held-out retrieval and equivalence suites, shadow comparison, regression gates, governed promotion, and rollback drills. | Configured cohort thresholds pass, authority escapes remain zero, and prior generation rollback is replay-stable. |

P0 and P1 should use existing catalog and ontology contracts rather than creating a parallel store.
P2 and P3 should extend the existing semantic generation and typed function paths rather than add a
second search service. P4 promotes only reviewed artifacts and never promotes from embeddings.
Keep the tests next to the code that they check, as the other Rust crates do. Record the exact command and
result of each phase in the ledger when the phase changes state.

## Migration and compatibility

- Existing Rule ids, versions, PolicyArtifact identities, Assignments, and OPA decision paths stay
  unchanged.
- Objective and binding fields are additive. Exact-id and lexical search continue when the new
  artifacts are absent.
- Backfill starts with the 50 current authored Rego Rules. Collected expression records remain discovery
  material until provenance, normalized semantics, and review are sufficient.
- A migration report records bound, intentionally unbound, ambiguous, and rejected Rules. Totals
  must equal the input corpus count.
- Historical receipts without objective refs remain valid and explicitly legacy. They are not
  assigned a reconstructed objective after the fact.
- Rollback restores the prior objective, binding, and semantic-index generation pointers without
  changing the active Rule or policy catalog.

## Validation and acceptance

Implementation should include:

- schema, loader, digest, lifecycle, and cross-reference unit tests;
- property tests proving objective context and retrieval scores never raise authority;
- normalized AST and expression counterexample tests for equivalence receipts;
- catalog-projection tests for identity collisions and the 1,000-object ceiling;
- full-corpus tests for 8,537 current records, active/discovery isolation, chunk completeness, activation,
  stale generation rejection, and rollback;
- held-out English and Korean retrieval cohorts with no-match and ambiguous questions;
- OPA regression fixtures proving objective resolution does not change allow or deny behavior;
- replay tests that pin every objective, binding, Rule, Assignment, policy, and evidence digest.

The design is accepted for implementation when all open ledger items have reviewable evidence,
the new abstraction introduces no evaluation or execution authority, every active objective path
terminates in an exact existing Rule, and removing the objective layer leaves exact Rule evaluation
behavior unchanged.

## Non-goals

- Replacing `Rule`, `PolicyArtifact`, Assignment, RuleSet, exemption, or promotion contracts.
- Projecting the full discovery corpus into the bounded operating graph.
- Treating ontology, search rank, embeddings, or model output as a policy decision.
- Automatically declaring equivalence or promoting an objective from semantic similarity.
- Adding a sixteenth agent, a second policy engine, or a second semantic-index service.
- Compiling collected expressions into Rego without provenance, review, and regression evidence.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/policy-abstraction-and-control-objectives.md) |
| Rule search, semantic surfaces, and generations | [Rule Semantic Retrieval](rule-semantic-retrieval.md) |
| Assignment, effect, enforcement, and exemptions | [Rule Governance](rule-governance.md) |
| Catalog sources and normalized Rule shapes | [Rule Catalog Collection](rule-catalog-collection.md) |
| Shared operational meaning and objective semantics | [FDAI Operating Ontology](../architecture/operating-ontology.md) |
| Bounded graph and typed function infrastructure | [FDAI Ontology Safety Infrastructure](../architecture/operating-ontology-platform.md) |
| Fixed agent responsibilities | [Agent Pantheon](../agents/agent-pantheon.md) |
