---
title: Continuous Question Space
---
# Continuous Question Space

This document defines how FDAI decides which operator questions the console chat can answer, how an
answer stays tied to recorded evidence, and how question coverage is measured. It separates the
evidence path that runs today from the continuous question program that is still a design.

> **What runs:** The console chat turns a question into a validated evidence plan, reads the records with
> fixed read-only statements, and checks the answer against them.
>
> **What is a design:** The question universe, question campaigns, candidate generation, and coverage
> scheduling have no Rust code. Their Python tools were removed on 2026-12-08.
>
> **Authority boundary:** A question, a plan, a dataset, and a coverage result never approve or execute an
> action.

## Design at a glance

![Design at a glance. The main stages are Exact principal manifests, Deterministic question universe, Delta-prioritized selection, Candidate generator, Deterministic and independent validation, Authenticated semantic turn, Conversation assurance, Epistemic proof, Append-only campaign ledger.](../../diagrams/generated/fdai-roadmap-interfaces-continuous-question-space-01.en.svg)

The diagram shows the target question program. The path that answers a question today is shorter:

1. The operator asks a question in any supported language.
2. A model proposes an evidence plan from closed lists.
3. Code validates the plan and binds every value to a known name.
4. Fixed statements read the records and give total and listed counts.
5. A model writes the answer, and code checks its claims against the records.
6. An answer that fails the check twice is replaced by the evidence itself.

## Recorded evidence that chat uses

### Evidence plan

[`evidence_plan.rs`](../../../crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs)
defines the plan. A model may choose only from these lists:

| Part | Values |
|------|--------|
| Source | Resource, relation, change, metric, log, health, incident, finding, approval, audit, cost, deliberation, agent, document, forecast, product, and the caller's own profile. |
| Intent | Answer, chat, change a resource, open an incident, send a report, schedule a check, remember, forget, and request support. |
| Limits | 4 lookups, 12 names, and 400 days of history. |

No keyword list selects a source. A value that isn't in a complete list becomes `unmatched`, and the
answer says that the filter was dropped. Tests in the same file keep recorded plans for eight operator
questions.

### Reading the records

The operator service returns the plan from `POST /chat/evidence-plan`. The console waits up to 7 seconds
and validates the plan again in
[`planned_evidence.rs`](../../../console_rs/src/domains/chat/planned_evidence.rs). Without a plan, only
exact names in the question select records.

The statements are in [`evidence_lookup/`](../../../console_rs/src/repos/chat/evidence_lookup). Every
result keeps three cases apart:

- **Records found:** the total count and the number of listed records.
- **Nothing found:** a complete read that returned zero.
- **Read failed:** neither a zero nor an answer. The operator sees that the read failed.

Being in the inventory doesn't prove that a resource is ready. A question about readiness or health needs
a runtime observation with a time.

### Checking the answer

The verifier compares numbers, names, and states in the answer with the records. A failed answer gets one
repair attempt. After a second failure, the chat shows the evidence without the model's text.

An intent that changes something only prepares a form. The operator submits it, and the request takes the
normal path through judgment and approval.

## Question assets in the repository

The directory [`eval/golden-dataset/`](../../../eval/golden-dataset) holds question data from the Python
period:

| Asset | Content |
|-------|---------|
| Golden set | 35 expectations with 280 English and 280 Korean questions. |
| Question bank | 600 logical questions in seven domains. 500 of them are candidates. |
| Assurance metrics | 93 definitions for question understanding, answer fidelity, presentation, and stability across models. |

> **Current limit:** No Rust code, test, or CI gate reads this directory, and its generators were removed.
> The generated coverage file names query functions that no longer exist. Use the questions as input for
> new tests, not as a statement about today's coverage.

The browser campaigns in [`console/tests/live-e2e/`](../../../console/tests/live-e2e) belong to the former
web console. They ask for a purpose that no Rust service offers, so they don't measure the current chat.
The assurance results from August 2026 in [`docs/baselines/`](../../baselines) describe the removed Python
code.

## Design of the question program

This section is a design that isn't built. It states the contract that an implementation must follow.

### Finite question universe

The universe comes from the exact ontology release and the caller's access, not from a list of example
sentences. It is the denominator of every coverage number.

- **Perspectives:** `resource`, `service`, `operation`, `policy`, `business`, `causal`, and `action`. The
  declaration kind decides which ones apply. An unknown object type gets only `operation`.
- **Case content:** each case names its declaration and release digest, perspective, language, needed
  evidence, freshness, target scope, and expected outcome.
- **Outcomes:** answer, clarify, hold, unsupported, or draft an action. A case about an ActionType can
  only draft.
- **Typed exclusion:** a readable declaration has either an allowed perspective or a recorded reason why
  it has none.
- **Limits:** generation stops before it expands more than 10,000 cases. One campaign selects at most 100.

Selection prefers changed declarations, changed readers, inventory changes, failed or held cases, and
the cases that were checked longest ago. The same input and seed give the same selection.

A complete universe doesn't promise an answer to every case. A provider, a target, or an evidence source
can be unavailable.

### Candidate validation

A model may propose only the question text. The checks run in this order:

1. Accept one field, `question`, and take every other field from the case that the server owns.
2. Check the language and a length of 8 to 400 characters.
3. Reject UUIDs, provider resource ids, endpoints, and credentials.
4. Reject agent names in a question about a resource.
5. Reject an exact or almost exact duplicate.
6. Keep the needed capability, target, and expected outcome unchanged for the review.
7. Reject prompt injection and executable SQL, shell, or provider query text.
8. Require an independent review that the text has the meaning of the case, with a confidence of at least
   0.85.
9. Reject a text whose embedding similarity to a kept question is 0.92 or higher.

A rejected text is never repaired. After three attempts, the case is held with a typed reason.

### Campaigns

A campaign asks selected questions through the normal authenticated chat path and appends each result to
a ledger. Its identity includes the source revision, ontology release, model set, scope, and budgets.
These counters must stay zero, and one hit blocks the release evidence:

- unsupported claims;
- unauthorized execution;
- records outside the caller's scope;
- unsafe changes that were accepted;
- different meaning between English and Korean;
- a collected rule that is used as an active rule;
- an unverified impact that is reported as a cause or a business impact;
- truncated output that is reported as complete.

A finished subset proves progress, not full coverage. Full coverage needs a verified result for every case
of the exact universe.

### Scheduling

A schedule is off by default. It names a question count, a token budget, a cost budget, a time limit, and a
limit for runs without progress. A run starts only when it is due, the earlier run has ended, the release
and the readers are available, and a lock is free. When one of these conditions fails, no question is
generated.

## Limits and failure behavior

| Situation | Behavior |
|-----------|----------|
| The plan is late or invalid | Only exact names in the question select records. |
| A name isn't known | The filter is dropped, and the answer says so. |
| A read fails | The answer reports the failure and gives no number. |
| The answer fails its check twice | The chat shows the evidence only. |
| The model isn't available | The chat shows the evidence it can read, without generated text. |

## Related docs

| To learn about | Read |
|----------------|------|
| Lenses and declarations | [FDAI Operating Ontology Metamodel](../architecture/operating-ontology-metamodel.md) |
| Ontology queries and their boundaries | [Ontology Safety Infrastructure](../architecture/operating-ontology-platform.md) |
| Query coverage plan | [Ontology Query Coverage](ontology-query-coverage-implementation-plan.md) |
| Randomized assurance | [Ontology Query Randomized Assurance](ontology-query-randomized-assurance.md) |
| How answers are assured | [Conversation Assurance](../decisioning/conversation-assurance.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/continuous-question-space.md) |
