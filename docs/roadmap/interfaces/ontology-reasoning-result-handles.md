---
title: Ontology Reasoning Result Handles and Continuations
---
# Ontology Reasoning Result Handles and Continuations

This document designs how the rows that an answer showed can be used again in the next question, and how a
long list can continue across several answers.

> **Status (checked 2026-12-27):** This is a design. **It isn't built in the Rust version.** No Rust code has
> a result handle, a sealed store for one, or a continuation reference. The local implementation of H2 to H6
> that the earlier text mentioned was Python and was removed; see
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-reasoning-result-handles.md). Remaining work is in the
> [implementation ledger](../../roadmap-implementation/interfaces/ontology-reasoning-result-handles.md).

## Design at a glance

A result handle is a record on the server of the exact rows that an answer showed, in the order shown. A
follow-up such as "the second one" then means a real row and not a guess from words. A continuation is the
stored state of a list that one answer cut. Both only read. FDAI reads every row again and checks the access
again before it uses it.

| Package | Delivers | Depends on |
|---------|----------|------------|
| H1 Contracts | Versioned records | None |
| H2 Handle store | Encrypted storage of the rows, and an opaque reference in the conversation | H1 and a threat review |
| H3 Property follow-ups | A question for one property of a named resource | H1 |
| H4 Ordinal follow-ups | "The second one", "those", and "its state" | H2 and H3 |
| H5 Change continuation | Every change in a long list, across answers | H1 |
| H6 Successive relation plans | All relations of a resource, in parts | H1 and the H5 rules |

## What exists today

- The model that plans a question reads the earlier messages of the conversation. It names the resources it
  thinks are meant, and code checks these names against the inventory. Nothing binds "the second one" to a row.
- A plan can say how many entries of a list earlier answers already showed, and the next read starts after
  them (`crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs`). The list is read again, so
  entries can move between two answers.
- A shortened list says how many entries it shows and how many there are.
- Terraform still creates a key named `fdai-result-handle-material` and gives Core read access to it
  (`infra/main.tf`). No Rust service uses the key.

The rest of this document is the design.

## H1 Contracts

| Record | Content | Who sees it |
|--------|---------|-------------|
| `ResultHandleRef` | A random reference, a key version, and start and end times | The conversation keeps it |
| `ResultHandle` | Installation, person, conversation, purpose, catalog version, the ordered rows, sort order, page, and the few cells that were shown | Only the service that stores it; never a model |
| `EvidenceManifest` | The records that the answer cited and whether they were complete | Same service |
| `PushdownRequest` | A count or a typed path that the database works out | Service to database; never free query text |
| `QueryContinuation` | The fields in [H5](#h5-change-continuation) and [H6](#h6-successive-relation-plans) | Same service; the client holds a reference |

A record lives longer than one release. A reader accepts its own and the previous minor version. Anything else
is refused with a typed error, never read in part.

## H2 Handle store

1. After the answer is complete, the service writes the handle, encrypted, and gets a reference.
2. The conversation keeps the reference. It holds no row and no scope.
3. The service loads a handle only when the installation, person, conversation, purpose, and catalog version all
   match. It then reads the rows again.
4. Only the newest handle counts, unless the question names an older answer.

A threat review has to pass first:

| Threat | Control |
|--------|---------|
| A handle of another person, conversation, or installation | Every field is checked on load |
| Access changed since the answer | Every row is read again with a new access check |
| A guessed or changed reference | The reference is random and has no meaning |
| An expired handle or a deleted conversation | The handle is deleted with the conversation or refused |
| Stored values | Only cells that were shown, kept as long as the conversation |
| A leaked key | Key versions; the old key only decrypts until its handles expire |

**Done when:** a test set of follow-ups binds correctly in at least 85% of cases, and no test binds a row of
another conversation.

## H3 Property follow-ups

A question such as "what is the SKU of storage account X" asks for one property.

- The property is chosen from a reviewed list for that type of resource. A model can't name a raw provider field.
- The answer gives the value, its source, and how old it is.
- A property that isn't on the list, or that the person may not read, gets a clear reason.
- Passwords, keys, and connection strings are always hidden.

**Done when:** the answer has the exact value, and an unlisted property is refused with its reason.

## H4 Ordinal follow-ups

"The second one" binds to the second row of the newest handle. The row is read again, and a property from H3 or
the state can then be answered. Words alone never bind a row.

**Done when:** "what is the SKU of the second one" returns the exact value.

## H5 Change continuation

The read selects the newest change of each resource up to one fixed cutoff, and orders the result by time and
then by name. The next page starts after the last row of that order. It searches only in the result, so an
older change of the same resource can't come back:

```text
WHERE effective_at < :last_effective_at
   OR (effective_at = :last_effective_at AND subject_ref > :last_subject_ref)
```

- The number of remaining rows comes from the same cutoff. Only the last page says that the list is complete.
- A reference works once. Two requests at the same time can't both use it.
- Each page checks access again. Any mismatch or an expired reference is refused, and never answered from other
  rows.

**Done when:** a day with more than 20 changes is listed completely across several answers.

## H6 Successive relation plans

A resource with very many relations doesn't fit in one read. The read is split into ordered parts. The first part
fixes the resource and the version of the inventory. Each answer says how many parts remain. When the inventory
changes in between, the list ends as incomplete.

**Done when:** every related resource appears with the kind of its relation.

## Safety and authority

- Everything here only reads. A handle gives no right to approve, change, or read more.
- Logs hold digests and counts, never names or values.
- A reference that can't be bound leads to one clear question back.

## Decisions requiring approval

1. Core stores the rows, and the conversation keeps only the reference (proposed).
2. Handles are kept as long as the conversation (proposed).
3. A continuation expires after 15 minutes (proposed).
4. Only reviewed properties can be asked for (proposed).
5. Whether this is still wanted in the Rust chat, where the Console and not Core reads the records. Until then,
   decide whether the unused key stays in Terraform.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/ontology-reasoning-result-handles.md) |
| The binding core and the delivery rounds | [Ontology Reasoning Compiler](ontology-reasoning-compiler.md) |
| Compiler coverage and current-path work | [Coverage Expansion](ontology-reasoning-coverage-expansion.md) |
| Production shadow, verified answers, and promotion | [Promotion Program](ontology-reasoning-promotion-program.md) |
| Coverage lanes and the parity bar | [Ontology Reasoning Coverage](ontology-reasoning-coverage.md) |
