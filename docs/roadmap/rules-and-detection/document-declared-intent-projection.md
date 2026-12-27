---
title: Approved Document Intent Projection
---
# Approved Document Intent Projection

This design covers how a fact that an approved document declares, such as the criticality of a business service, could
enter the ontology.

> **Current state (checked 2026-12-27):** This is a design. **It isn't built in the Rust version.** No Rust code
> reads a declared intent, asks for its approval, or stores it. The tables of the earlier version stay in the
> database, and nothing uses them. The removed Python version, with its event stages and tables, is described in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/rules-and-detection/document-declared-intent-projection.md).
>
> **Authority boundary:** What a document declares isn't a measurement and not a permission.

## Design at a glance

| Step | Agent |
|------|-------|
| Notice that a document is ready | Huginn, Muninn |
| Propose the change and check it independently | Norns, Mimir |
| Judge whether it may be asked for | Forseti |
| Show the exact difference to a person and record the decision | Var |
| Store the change | Muninn |
| Read it back and compare it with the approved difference | Heimdall |
| Undo it when it differs, or when the document is withdrawn | Vidar |
| Decide about a conflict | Odin |
| Record every step | Saga |

## Admissible source and approval

- The first version accepts only a small JSON block that names a `BusinessService`: its id, name, criticality, start,
  end, and source. Free text is never read as a declaration.
- The document has to be current, readable for the person, and approved for this purpose.
- A second person approves the exact difference. The person who uploaded the document or asked for the change can't.
- The approval to store a document never counts as this approval.

## Atomic persistence, replay, and recovery

- The document version, the approval, and the target are checked in one transaction. Any difference stops the write.
- The same message a second time changes nothing.
- An undo restores the earlier value as a new revision. A value that somebody else changed stays, and Odin decides.
- An undo never gives back access to a withdrawn document.

## Current authorized queries and remaining integration

Declared facts would live apart from observed resources. Each read checks again whether the person may read the
document. A list that is incomplete or too large is refused, never cut without a word.

In the Rust version, an uploaded document can be searched as text. It never changes the ontology of resources.

## Related docs

| To learn about | Read |
|----------------|------|
| Shared Core profile and durable safety bindings, distinct from document approval | [Operator governance profiles](../decisioning/operator-governance-profiles.md) |
| Broader proposal lifecycle | [Document ontology distillation](document-ontology-distillation.md) |
| Existing source ownership | [Document ingestion agent ownership](../interfaces/document-ingestion-agent-ownership.md) |
| Evidence and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/document-declared-intent-projection.md) |
