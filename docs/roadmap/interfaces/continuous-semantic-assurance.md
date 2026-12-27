---
title: Continuous Semantic Assurance
---
# Continuous Semantic Assurance

This document describes how FDAI should keep checking that it understands operator questions correctly, in English and
in Korean.

> **Current state (checked 2026-12-27):** **Not built.** No Rust program, test, or CI workflow runs the question corpus
> or reads its files. The Python generators, the live runner, and the scheduled campaigns were removed. What exists is
> the data in [`eval/golden-dataset`](../../../eval/golden-dataset/README.md) and one check of the answers that chat
> has already given. The earlier design, with its receipt format, is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/continuous-semantic-assurance.md).

## Design at a glance

A full loop would have four steps: take the questions of the present release, ask them, compare each answer with the
expected meaning and records, and give every failure to the part that caused it. None of these steps runs today.

## Assurance inputs

| Input | What is there | Who reads it |
|-------|---------------|--------------|
| Golden dataset | 35 expectations, each written as 8 questions in English and 8 in Korean, 560 questions in total | Nobody |
| [Question bank](../../../eval/golden-dataset/question-bank) | 600 questions and 500 candidates | Nobody |
| [Corpus manifest](../../../eval/golden-dataset/corpus-manifest.json) | Counts and digests that the Python builder wrote | Nobody. Nothing can write it again |
| Answers from real chats | Stored in the chat history | `/api/v1/chat/benchmark` in the Console |

The counts in the manifest belong to an old release. Don't use them as a measurement of the present one.

## What checks answers today

- **During a chat turn:** fixed code compares the claims of the answer with the records that were read. A failed
  answer is repaired once. If it fails again, chat shows the records instead. See
  [Hierarchical Conversation Planning](hierarchical-conversation-planning.md).
- **Afterward:** the Console endpoint `/api/v1/chat/benchmark` rates answers that chat already gave. It doesn't ask
  new questions.

Neither check shows that a release understands a question at least as well as the release before it.

## Execution profiles

These profiles are the target. None is built.

| Profile | When | What it must do |
|---------|------|-----------------|
| Change-focused | A change touches the question path | Run the cases near the change and a few from every other area |
| Release | Before a release | Run the whole corpus against the exact release, in both languages |
| Scheduled | Regularly | Run a sample chosen by a recorded seed, and don't reuse old results for a new release |
| After an incident | A wrong answer was found | Add the question to the corpus before the fix is accepted |

## What a run must record

- The release, the corpus version, the model, and the seed.
- For every question: the understood meaning, the records that were read, and the result.
- Three separate results: correct, wrong, and not measured. A question that wasn't asked never counts as correct.
- No secrets, no subscription ids, and no full customer text.

## Failure ownership

A failure belongs to the part that caused it, not to the wording of one question:

| Failure | Owner |
|---------|-------|
| The question was understood wrongly | The planner prompt and its catalog lists |
| The meaning was right and the records were wrong | The evidence reader |
| The records were right and the answer was wrong | The answer prompt and the claim check |
| The data was missing | The collector of that data |

## Related docs

| To learn about | Read |
|----------------|------|
| Question derivation and corpus identity | [Continuous Question Space](continuous-question-space.md) |
| Historical randomized baselines | [Ontology Query Randomized Assurance](ontology-query-randomized-assurance.md) |
| Whole-turn semantic planning | [Hierarchical Conversation Planning](hierarchical-conversation-planning.md) |
| Operational graph competency | [Continuous Operational Instance Graph](../architecture/continuous-operational-instance-graph.md) |
| Delivery state and remaining work | [Continuous Semantic Assurance implementation ledger](../../roadmap-implementation/interfaces/continuous-semantic-assurance.md) |
