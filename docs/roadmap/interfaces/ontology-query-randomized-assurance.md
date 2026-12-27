---
title: Ontology Query Randomized Assurance
---
# Ontology Query Randomized Assurance

This document keeps the results of three test runs from August 2026. Each run asked 100 random questions about the
ontology, half in English and half in Korean.

> **Current state (checked 2026-12-27):** These results belong to the Python version, which is gone. They say nothing
> about the Rust chat of today. No Rust program can repeat the run, and nothing has repeated it since. The complete
> report, with its 30 review rounds, is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-query-randomized-assurance.md).

## The recorded results

| Run | What it measured | Result |
|-----|------------------|--------|
| [2026-08-11](../../baselines/ontology-query-randomized-assurance-2026-08-11.json) | The first chat, where a model answered from the screen text | The operation was understood in 100 of 100 questions. 20 of 100 answers were good enough |
| [2026-08-18](../../baselines/ontology-query-randomized-assurance-2026-08-18.json) | The chat with verified queries | Passed the gate of that time |
| [2026-08-20](../../baselines/ontology-query-randomized-assurance-2026-08-20.json) | The same chat at the release candidate | 22 of 22 fixed questions and 100 of 100 random questions passed |

In the last run, 73 questions got an answer with complete evidence. The other 27 ended in a draft of an action, a
question back to the operator, a hold because evidence was missing, or "not supported".

The files hold digests and counts. They hold no question text of an operator, no token, and no real identifier.

## What the runs taught

- **Understanding isn't answering.** The first run understood every question and still failed in 80 of 100. The model
  had no access to the data. Better wording rules would only have hidden that.
- **Score two things separately:** was the question understood, and was the answer backed by records.
- **Count every question.** An answer that never came is a failure, not a gap in the list.
- **A random sample needs a recorded seed.** Otherwise nobody can repeat it.

## What a new run needs

1. A Rust program that asks the questions through `POST /api/v1/chat/stream`, like a signed-in operator.
2. New questions for the present release. The files in
   [`eval/golden-dataset`](../../../eval/golden-dataset/README.md) can be a start.
3. A comparison with the expected meaning and records. A second model alone isn't enough.
4. A stop on the first unsupported statement about the installation and on the first change without a person.
5. A result file with the release, the seed, the models, and every question that failed.

See [Continuous Semantic Assurance](continuous-semantic-assurance.md) for the wider plan.

## Related documents

| To learn about | Read |
|----------------|------|
| Structural query coverage and work packages | [Ontology Query Coverage Implementation Plan](ontology-query-coverage-implementation-plan.md) |
| Whole-turn semantic planning | [Hierarchical Conversation Planning](hierarchical-conversation-planning.md) |
| Operator and Core runtime separation | [Operator Console Runtime Model](operator-console-runtime-model.md) |
| Conversation quality governance | [Conversation Assurance](../decisioning/conversation-assurance.md) |
