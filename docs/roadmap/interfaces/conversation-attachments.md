---
title: Conversation Attachments
---
# Conversation Attachments

This document covers files that somebody attaches to a conversation in the Console, Slack, or Teams. It
says what works today and keeps the design for attachments that become governed documents.

> **Current state (checked 2026-12-27):** The Console chat can analyze a table file for one question.
> The governed handoff in the rest of this document isn't built in the Rust version: Slack and Teams
> files, `document_refs` in a chat turn, inline images, and ownership handover from an attachment. The
> removed Python implementation is described in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/conversation-attachments.md).

## Design at a glance

The design sends every file through the same document steps, whatever channel it came from. Only an exact
document version may be cited in a conversation.

![Design at a glance. The main stages are Slack opaque file id, Server-authenticated fetcher, Teams opaque attachment id, Web upload session, Ingestion gateway, Malware and protection checks, Text, Office, or optional OCR extraction, Immutable document version and index, Authorized doc citation, Conversation evidence, Ownership draft and governance PR.](../../diagrams/generated/fdai-roadmap-interfaces-conversation-attachments-01.en.svg)

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Table analysis in the Console chat | implemented | `console_rs/src/domains/chat/chat_attachment_analyzer.rs`; `console_rs/src/domains/chat/chat_attachment_easm.rs`; `console_rs/src/domains/chat/chat_attachment_m365.rs` | `.csv`, `.xlsx`, `.json`, and `.jsonl` files. Nothing is kept. |
| Text recognition in documents | implemented | `crates/adapters/fdai-http-runtime/src/hybrid_ocr.rs`; `services_rs/document-processing-worker/` | Used for uploaded documents, not for chat attachments. |
| Slack attachments | not-started | `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Slack chat works, but the code never reads a file. |
| Teams attachments | not-started | none | |
| Channel intake service | not-started | `services_rs/document-ingestion-api/src/migrated/channel_attachment_http.rs` | The file is a stub that no service uses. Terraform still accepts its settings. |
| Document references in a chat turn | not-started | none | |
| Images in a chat turn | not-started | none | |
| Handover from an attachment | not-started | none | See [Stewardship operations](agent-stewardship-operations.md). |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/conversation-attachments.md).

### Remaining work

- [ ] Decide whether chat attachments should become governed documents, or stay a one-time analysis.
- [ ] Until then, tell people in Slack and Teams that a file wasn't read.
- [ ] Remove the Terraform inputs of the channel intake if it isn't built.

## Purpose and authorization

### Default evidence

In the Console chat, `POST /api/v1/chat/analyze-attachment` checks that the request comes from the same
site and applies the person's question limit. It reads the file in memory, returns a summary, and drops
the bytes. The summary holds no e-mail addresses, IP addresses, or raw cells. The file never becomes
evidence that a later question or an agent can use.

**Design.** A governed attachment is ordinary evidence by default. Text that only mentions a handover
doesn't change its purpose.

### Ownership handover

**Design.** A handover needs an exact command, such as `/handover`, at the start of the message, and the
Contributor role. The role is checked before the file is downloaded. Uploading a file never makes the
person an owner; another person reviews the change first.

## Versioned service handoff

**Not built.** This section keeps the decisions for a future version.

### Initial design

The first idea was that the Operator service calls the public upload routes and names the person in
request headers.

### Design critique

That idea was refused. The upload service would see the workload as the person who uploads. A caller could
also claim roles, a collection, or a retention time that it doesn't have.

### Revised design

- An internal route accepts the file from one known workload identity with one App Role.
- The request names the person, but the document service looks up that person's roles itself.
- The document service, not the caller, decides the collection, access, and retention.
- The caller streams the bytes and computes their hash. The document service checks size and hash again.
- A repeat with the same id returns the earlier result. The same id with other content is refused.
- A citation is returned only for a version that passed all checks and is searchable.
- One refused or missing file means that the answer waits. It never widens into a search of the whole
  collection.

## Slack download contract

**Design.** A download address inside a Slack message isn't trusted. The service asks the fixed Slack API
for the file by its id, checks that the same id comes back, accepts only an allowed private host, refuses
redirects, and stops at a size limit. The bot token is sent only to that host and never logged.

## Teams download contract

**Design.** The addresses in a Teams message aren't trusted either. The service finds the download
location itself, requires an allowed host and token audience, uses its workload identity, and applies the
same size limit.

## Web chat contract

The Console sends a file to the analysis route above, not inside the question. The chat stream has no
field for documents or images.

**Design.** A person first uploads a document, waits until it is ready, and then sends up to eight exact
document versions with the question. A version that the person may not read gets the same answer as one
that doesn't exist. An image for a model needs its own storage with an owner, a size check, and an
expiry date.

## Image OCR

Uploaded documents can be read with local text recognition, or with Azure Document Intelligence when
`FDAI_AZURE_DOC_INTEL_ENDPOINT` is set. The chat doesn't use either for an attached image. Recognized text
is evidence, never an instruction.

## Production composition

Nothing of the channel intake runs in a deployment. The Terraform inputs whose names start with
`channel_attachment` have no Rust program behind them, so leave them off.

## Failure behavior

| Case in the Console chat | What happens |
|--------------------------|--------------|
| Request from another site | `403` |
| Empty file, or one above 160 MiB | Refused with a reason |
| Compressed workbook that grows too large | Refused |
| Too many questions, when the limit is enforced | `429` |

For the governed handoff the design rule is: any doubt about identity, host, size, hash, or safety checks
means no download, or no citation.

## Verification

The tests beside `console_rs/src/domains/chat/chat_attachment_analyzer.rs` cover the table analysis. They
weren't run for this correction. There are no tests for the governed handoff.

## Related docs

| To learn about | Read |
|----------------|------|
| Document safety and storage | [document-ingestion.md](document-ingestion.md) |
| Conversational channel authority | [operator-console.md](operator-console.md) |
| Ownership draft and merge lifecycle | [agent-stewardship-operations.md](agent-stewardship-operations.md) |
| Organization-chart import and reporting approval routes | [Human report lines and approval routing](human-report-lines-and-approval-routing.md) |
| Durable channel delivery | [durable-conversation-delivery.md](durable-conversation-delivery.md) |
