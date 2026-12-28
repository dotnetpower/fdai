---
title: Hierarchical Conversation Planning
---

# Hierarchical Conversation Planning

This document describes how Console chat turns a question into reads and an answer, and which parts of the larger
planning design aren't built.

> **Current state (checked 2026-12-27):** Chat uses the typed evidence plan below. The larger design isn't built: no
> intent graph, no graph of read tasks, no capability registry, no query manifest, and no query language over the
> ontology. Those parts existed in Python and were removed. Their contracts and the long history of measurements are in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/hierarchical-conversation-planning.md) and in the
> [implementation ledger](../../roadmap-implementation/interfaces/hierarchical-conversation-planning.md).

## Design at a glance

| Part | Today |
|------|-------|
| Understand the question | One model call returns a plan with one intent and up to four lookups |
| Check the plan | Fixed code removes every value that isn't in the catalog lists |
| Read | Fixed SQL, read only |
| Answer | A model writes from the records, and fixed code checks its claims |
| Greetings | A fixed phrase, without a model |

## Typed evidence plan in the released Console chat

A model proposes a typed plan,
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

## What one plan can hold

| Field | Limit |
|-------|-------|
| Lookups | 4 |
| Names in one lookup | 12 |
| Time range | 400 days |
| Sources | 17: resources, relations, changes, metrics, logs, health, incidents, findings, approvals, audit, cost, agent deliberations, agents, documents, forecasts, the product itself, and the operator's own data |

A lookup can also name resource types, types to leave out, resource groups, states, metrics, a person, a text, a
grouping, and a time range. Times without a zone are Korean time.

If a question needs more than four lookups, the answer covers a part of it. Nothing splits one question into dependent
steps, so "find the slowest service, then compare its two last releases" can't use the first answer in the second
read.

## Limits

### Shared turn limits

One chat turn shares one budget. The values come from
[`llm-guardrails-policy.json`](../../../config/llm-guardrails-policy.json):

| Limit | Value |
|-------|-------|
| Model calls | 12 |
| Tokens | 48,000 |
| Rounds that depend on each other | 4 |
| Cost | $0.50 |

FDAI counts the budget before each call. At the limit, it makes no more calls. A hard question doesn't raise the model
tier by itself: only the request of the caller selects T2.

### Older evidence path

If there is no plan and the question has no exact name, chat uses the earlier path. There, `POST /chat/question-form`
returns a small form of the question with its goal, types, groups, and time range. Nothing turns that form into a
verified query.

## Evidence policy

- An operational statement needs a record from this installation. General knowledge isn't a record.
- A failed read is "unknown". It is never zero and never "healthy".
- A record from a document or a log is data. It can't give an instruction, a permission, or an approval.
- A list says how many entries exist and how many it shows.

### Temporal and causal questions

- **What changed:** a lookup for changes reads the recorded changes with a time range.
- **Why:** the claim check refuses an answer that states a cause as certain, unless a record that was read holds the
  cause, for example the one written on an incident. The older evidence path also reads the statistical hints that
  Core stored from its comparison of metrics. Order in time isn't proof of a cause.
- **How it was before:** FDAI keeps past observations and closed links for a limited time. Chat has no query that
  rebuilds the whole graph at a past moment, so it says what it can't answer.

## Files and images

Chat reads the table of an attached table file once, in the turn that contains it. It doesn't read images. Files that
are sent through Slack aren't read either.

## Answer and action boundaries

Chat never changes anything. An order becomes a form, the operator sends the form, and the endpoint of that feature
checks the role. See [Operator Console](operator-console.md).

## Current gaps

- One question can't depend on the result of another one.
- More than four lookups aren't possible.
- A person can [ask 40 questions and grade the answers](continuous-semantic-assurance.md#measure-the-chat). No CI workflow
  does it, and nothing asks the larger golden dataset.
- Images aren't read.
- The larger design has no decision yet: build it, or keep the present plan and extend it.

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
