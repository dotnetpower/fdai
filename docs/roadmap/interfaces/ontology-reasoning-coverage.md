---
title: Ontology Reasoning Coverage
---
# Ontology Reasoning Coverage

This document says what "FDAI can answer every ontology question" would mean, how to measure it, and how to compare the
answers with Azure SRE Agent.

> **Current state (checked 2026-12-27):** **Not built.** No Rust code measures coverage, writes a coverage receipt, or
> decides from a measured accuracy whether to answer. The checks and the 68-question test set were Python and are gone.
> The design stays as a goal. Its limit register, budgets, and reader plan are in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-reasoning-coverage.md).

FDAI never claims that every question gets a complete, correct answer. The goal is that every answer is backed by
records, and that every gap is stated.

## Why answers come from the ontology

A model can write a good text from what it remembers, but then nothing proves a number, a name, or a cause. FDAI uses
the model to understand the question and to write the answer. The facts come from records of the installation.

## Design at a glance

| Goal | Meaning | Measured today |
|------|---------|----------------|
| Every type is accounted for | For each object type, link type, and function: supported, left out for a stated reason, or missing | No |
| Every kind of question is accounted for | It compiles, or FDAI says why it can't | No |
| No unsupported claim | Every statement in an answer has a record | Checked during each chat turn, not counted over time |
| Right understanding | How often FDAI answers another question than the one that was asked | No |
| As good as Azure SRE Agent | Side-by-side comparison | By hand, last on 2026-12-29 |

## Owner directives

The Owner set four rules on 2026-09-28. They still apply through the
[conversation grounding instruction](../../../.github/instructions/conversation-grounding.instructions.md):

1. The model writes the answers from records. Code has no fixed answers for operational questions.
2. No word list or regular expression decides what a question means.
3. A limit never drops something silently.
4. Answers must be at least as useful as those of Azure SRE Agent.

The Rust chat doesn't follow rule 2 completely: without a plan, the older evidence path uses fixed word rules.

## Measured baseline

There is no measurement of the Rust version. The last numbers are from 2026-09-28 and belong to Python code and an older
catalog, so don't compare them with today.

## Known limits today

- A plan has at most 4 lookups and 12 names per lookup.
- One list in an answer shows 40 entries at a time, together with the total number.
- Measurements, changes, and closed links are kept for a limited time, so questions about the far past have no answer.
- An object type without a collector has no records.
- Only English and Korean are tested by people.

## Coverage dimensions

A coverage check would ask these questions for each type in the catalog:

| Question | Example of a gap |
|----------|------------------|
| Is it described for the model? | The model never sees the type |
| Does it have reviewed names in both languages? | No Korean name |
| Is the direction of a link reviewed? | "Uses" and "is used by" can be confused |
| Does something write records for it? | The type exists only in the catalog |
| Is it known how fresh and complete the records are? | An empty list could mean "none" or "not read" |
| Can the Console show it? | A result kind without a view |

Leaving a type out needs a reason and an end date.

### Question taxonomy closure

The [question bank](../../../eval/golden-dataset/question-bank/README.md) holds questions of these kinds: assessment,
list, ranked list, graph, comparison, timeline, history, and forecast. The goal is that each question belongs to one kind
that FDAI can answer or declines with a reason. No program reads the bank today.

## Calibrated admission

The design lets FDAI answer directly only for kinds of question with a measured high accuracy. For the others, it repeats
how it understood the question and asks for a confirmation. Rust measures no accuracy and has no such step. The plan can
ask one clarifying question when it can't tell what is meant.

## Domain guidance packs

The files in [`rule-catalog/prompts/packs`](../../../rule-catalog/prompts/packs/) explain common patterns of Azure
questions to a model. The Python version sent them with each call. The Rust version doesn't read them. Its instructions
are in the code of the evidence plan.

## Assurance and SRE Agent parity

### Evaluation cohort

A test set needs questions of every kind in both languages, questions without an answer, and conversations with several
turns. People agree on the right meaning first. A locked part is used only for the final measurement.

### SRE Agent parity

The [parity skill](../../../.github/skills/sre-agent-parity/SKILL.md) describes how to ask both products the same question
and compare them. The [comparison ledger](../../internals/sre-agent-comparison-ledger.md) holds the past runs. They
compared the Python version until `RUN-0039`. `RUN-0040` of 2026-12-29 is the first with the Rust chat.

The goal for the Rust chat is that at least 80% of realistic questions of an SRE team get an answer that an engineer can
act on at once. An answer that is only partly useful doesn't count. A reviewer who doesn't know which version wrote an
answer decides, against facts read directly from Azure.

## Closure program

1. Count what is described, collected, and shown for each type in the catalog.
2. Bring back a small question test that runs against the Rust chat.
3. Fix the gaps that real questions show most often.
4. Compare with Azure SRE Agent again.

Steps 3 and 4 have started. The question set of step 4 isn't in the repository, because its answers name real resources.

## Decisions requiring approval

- Whether these goals still fit the simpler Rust chat, or need new ones.
- Which accuracy is high enough to answer without a confirmation.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/ontology-reasoning-coverage.md) |
| Logical form, compiler, and answer composition | [Ontology Reasoning Compiler](ontology-reasoning-compiler.md) |
| Binding conversation rules | [Conversation grounding instruction](../../../.github/instructions/conversation-grounding.instructions.md) |
| SRE Agent comparison procedure | [SRE Agent parity skill](../../../.github/skills/sre-agent-parity/SKILL.md) |
| Matched SRE Agent runs and the seed catalog | [Comparison ledger](../../internals/sre-agent-comparison-ledger.md) |
| Current structural coverage contract | [Hierarchical Conversation Planning](hierarchical-conversation-planning.md) |
| Finite question universe and campaigns | [Continuous Question Space](continuous-question-space.md) |
| ObjectSet bounds and typed functions | [FDAI Ontology Safety Infrastructure](../architecture/operating-ontology-platform.md) |
| Agent ownership | [Agent Pantheon](../agents/agent-pantheon.md) |
