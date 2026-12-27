---
title: Ontology Reasoning Promotion Program
---
# Ontology Reasoning Promotion Program

This document describes how a new way to answer questions should prove itself before operators depend on it.

> **Current state (checked 2026-12-27):** **Not built, and nothing to promote.** The program was written for a question
> compiler in Python that ran beside the real answers. The compiler, its shadow records, its extra model readers, and its
> tests are gone. Rust chat changed to a new design in one step, without a shadow period. The original contracts and the
> measured bars are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-reasoning-promotion-program.md).

## Design at a glance

| Step | Idea | Today |
|------|------|-------|
| P0 | One safe view of the evidence for every model | Part of the present chat, see below |
| P1 | Run the new way beside the old one and record both | Not built |
| P2 | Several models agree on the direction of a relation | Not built |
| P3 | Check every claim of the answer | A smaller check exists |
| Validation | Ask a fixed set of questions again and again | Not built |
| P5 | Switch one kind of question at a time, with a way back | Not built |
| P6 | Decide how to find secrets in the text of an operator | Fixed patterns, the same choice as before |

## P0 Model evidence view

The answering model gets the rows that the fixed lookups returned, not a connection to the database. Keys that must not
leave the inventory are removed from resource settings, and text that looks like a secret is replaced. There is no
separate typed view with its own digest.

## P1 Production shadow wiring

**Not built.** The idea stays useful: a new planner runs on the same questions, its results are recorded, and the operator
sees only the old answer. The record must hold no question text and must never change the answer.

## P2 Direction readers

**Not built.** The Rust graph lookup doesn't let a model choose a direction. Fixed code decides for each link type which
side stops working when the other side fails.

## P3 Verified answer authoring

The model writes the answer, and fixed code checks it against the records: numbers, names, and a cause that is stated as
certain. A failed answer is repaired once. If it fails again, chat shows the records. A second model doesn't review whether
each claim follows from its record.

## Validation program

**Not built.** A program needs a fixed set of questions with agreed answers, several repeats, both languages, and long
conversations next to new ones. It needs a stop when the provider answers with status 429 or 503. A run that asks real
models costs money, so an Owner must ask for it.

## P5 Promotion and removal

One kind of question changes at a time. It changes only when the new way made no unsafe or unsupported answer, was at least
as good in both languages, and wasn't slower. The old way stays until the new one has been stable for one release.

## P6 Secret detection decision

The decision of 2026-10-01 accepted fixed patterns as an extra protection, and the Rust chat works that way. Before a
question reaches a model, [`redact_sensitive_text`](../../../console_rs/src/domains/chat/part3_resourcefamilyspec.rs)
replaces private keys, known token formats, passwords in connection strings, and values after names such as `password`.
Patterns can't find every secret, so operators must not type secrets into chat. The main protection is that the model
runs in the installation's own Azure account.

## Remaining-work map

| Work | Where |
|------|-------|
| Result handles and follow-up questions | [Result Handles](ontology-reasoning-result-handles.md) |
| Missing kinds of question | [Coverage Expansion](ontology-reasoning-coverage-expansion.md) |
| A question test for the Rust chat | [Continuous Semantic Assurance](continuous-semantic-assurance.md) |
| Coverage goals and the comparison with Azure SRE Agent | [Ontology Reasoning Coverage](ontology-reasoning-coverage.md) |

## Decisions requiring approval

- Whether the fixed patterns for secrets are enough.
- Whether the next large change of chat needs a shadow period.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/ontology-reasoning-promotion-program.md) |
| The compiler, its checks, and the delivery rounds | [Ontology Reasoning Compiler](ontology-reasoning-compiler.md) |
| Handles and continuations | [Result Handles and Continuations](ontology-reasoning-result-handles.md) |
| Compiler coverage and current-path work | [Coverage Expansion](ontology-reasoning-coverage-expansion.md) |
| Coverage lanes and the parity bar | [Ontology Reasoning Coverage](ontology-reasoning-coverage.md) |
