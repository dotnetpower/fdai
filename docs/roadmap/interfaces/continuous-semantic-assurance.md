---
title: Continuous Semantic Assurance
---
# Continuous Semantic Assurance

This document describes how FDAI should keep checking that it understands operator questions correctly, in English and
in Korean.

> **Current state (checked 2026-12-28):** **Partly built.** One command asks 75 questions from
> [`eval/chat-quality`](../../../eval/chat-quality/cases.v1.json) and grades the answers. A person starts it. No CI
> workflow and no schedule does. Nothing reads the larger [`eval/golden-dataset`](../../../eval/golden-dataset/README.md).
> Its Python generators, its live runner, and the scheduled campaigns were removed. The earlier design, with its receipt format, is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/continuous-semantic-assurance.md).

## Design at a glance

A full loop would have four steps: take the questions of the present release, ask them, compare each answer with the
expected meaning and records, and give every failure to the part that caused it. The command below does all four for a
small set of questions.

## Assurance inputs

| Input | What is there | Who reads it |
|-------|---------------|--------------|
| [Chat quality cases](../../../eval/chat-quality/cases.v1.json) | 75 questions, 4 of them in English and 26 to agents named with `@`, with the query that reads each expected value | `fdai-leaderboard-kit chat-quality` |
| Golden dataset | 35 expectations, each written as 8 questions in English and 8 in Korean, 560 questions in total | Nobody |
| [Question bank](../../../eval/golden-dataset/question-bank) | 600 questions and 500 candidates | Nobody |
| [Corpus manifest](../../../eval/golden-dataset/corpus-manifest.json) | Counts and digests that the Python builder wrote | Nobody. Nothing can write it again |
| Answers from real chats | Stored in the chat history | `/api/v1/chat/benchmark` in the Console |

The counts in the manifest belong to an old release. Don't use them as a measurement of the present one.

## Measure the chat

The command needs a running Console and the address of its database in `FDAI_DATABASE_URL`. It reads the database and
writes nothing to it. The Console stores the questions as conversations whose id starts with `eval-quality-`.

```bash
cargo run -p fdai-leaderboard-kit -- chat-quality --ask --release <name> --run .fdai/chat-quality/run.json
```

- **Expected values:** each one comes from a query of its own when the run starts, so the case file holds no real name
  and stays right when the environment changes. The same queries run again at the end. A value that changed in between,
  or that isn't there, makes its cases "not measured".
- **Grading:** fixed code compares the saved run with the case file. No model takes part. The same command without
  `--ask` grades the saved run again and gives the same result.
- **Test of the checks:** every case holds one right answer and at least one wrong answer. A unit test grades them, so a
  check that lets a wrong answer pass is found without a model.
- **Limits:** the cases look for expected names, numbers, and words. They don't judge every sentence of an answer. A
  model can answer the same question differently the next time, so compare the counts of several runs.

- **Model use:** one run takes about 600,000 tokens. The Operator service stops at 2 million an hour, so more than
  three runs in an hour end as "not measured".

The report shows no question, answer, or resource name. The run file does, so keep it out of Git.

For every question the Console also stores the time to the first text, the time of each step, whether the answer was
written again, the models, and a version of each prompt. The version is a digest of the prompt text without the lists of
the installation. `measured_quality` in the reply of the chat session endpoint sums them up for the last 24 hours.

### Measure the number review

[Review cases](../../../eval/number-review/cases.v1.json) hold invented records, one right answer, and wrong answers
whose wrong numbers are marked. The command needs a running Operator service and no database:

```bash
cargo run -p fdai-leaderboard-kit -- number-review --run .fdai/chat-quality/review.json --url http://127.0.0.1:8010
```

It reports how many wrong numbers the
[number review](operator-console-runtime-model.md#the-number-review) found, and how many right numbers it took for
wrong. Without `--url` it judges the saved readings again.

## What checks answers today

- **During a chat turn:** fixed code compares the claims of the answer with the records that were read. A failed
  answer is repaired once. If it fails again, chat shows the records instead. See
  [Hierarchical Conversation Planning](hierarchical-conversation-planning.md).
- **Afterward:** the Console endpoint `/api/v1/chat/benchmark` rates answers that chat already gave. It doesn't ask
  new questions.

Neither check shows that a release understands a question at least as well as the release before it. Two runs of the
command above do, for the questions that it holds.

## Execution profiles

These profiles are the target. None is built. A person has to start the command above.

| Profile | When | What it must do |
|---------|------|-----------------|
| Change-focused | A change touches the question path | Run the cases near the change and a few from every other area |
| Release | Before a release | Run the whole corpus against the exact release, in both languages |
| Scheduled | Regularly | Run a sample chosen by a recorded seed, and don't reuse old results for a new release |
| After an incident | A wrong answer was found | Add the question to the corpus before the fix is accepted |

## What a run must record

- The release, the corpus version, the model, and the seed. Chat sends no seed to the model, so the report shows it as
  empty.
- For every question: the understood meaning, the records that were read, and the result.
- Three separate results: correct, wrong, and not measured. A question that wasn't asked never counts as correct. When
  no model answered, for example because it was busy, the question is not measured.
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
