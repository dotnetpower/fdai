---
title: Conversation Attachments
---
# Conversation Attachments

This document covers files that somebody attaches to a conversation in the Console, Slack, or Teams. It
says what works today and keeps the design for attachments that become governed documents.

> **Current state (checked 2026-12-29):** The Console chat can analyze a table file, or read a document, a log,
> a settings file, or code. Questions about a document can follow
> for 30 minutes.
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
| Table analysis in the Console chat | implemented | `console_rs/src/domains/chat/chat_attachment_analyzer.rs`; `console_rs/src/domains/chat/chat_attachment_easm.rs`; `console_rs/src/domains/chat/chat_attachment_m365.rs` | `.csv`, `.xlsx`, `.json`, and `.jsonl` files. The file isn't stored. |
| Document text in the Console chat | implemented | `console_rs/src/domains/chat/chat_attachment_document.rs` | `.pdf`, `.docx`, `.pptx`, `.txt`, and `.md` files. The file isn't stored. Scans aren't read. |
| Logs, settings, and code in the Console chat | implemented | `console_rs/src/domains/chat/chat_attachment_log.rs`; `console_rs/src/domains/chat/planned_evidence.rs` | Files such as `.log`, `.yaml`, `.tf`, `.conf`, `.sql`, and `.py`. The file isn't stored. A log in `.json` or `.jsonl` is still read as a table. |
| Table rows for the model | implemented | `console_rs/src/domains/chat/chat_attachment_table.rs` | Off until an administrator sets `FDAI_CHAT_TABLE_ROWS_TO_MODEL`. |
| Calculations by a written program | implemented | `console_rs/src/domains/chat/calculation_space.rs`; `crates/adapters/fdai-calculation/src/lib.rs` | For a table only with the same setting. Checked with a fake model; no real model has written a program yet. |
| Images in the Console chat | implemented | `console_rs/src/domains/chat/chat_attachment_image.rs`; `crates/adapters/fdai-http-runtime/src/axum_server/image_reading_route.rs` | Off until an administrator sets `FDAI_CHAT_IMAGES_TO_MODEL`. PNG, JPEG, GIF, and WebP up to 8 MB. |
| Results shared between Consoles | implemented | `console_rs/src/repos/chat/shared_state.rs` | Encrypted, for a short time. |
| Text recognition in documents | implemented | `crates/adapters/fdai-http-runtime/src/hybrid_ocr.rs`; `services_rs/document-processing-worker/` | Used for uploaded documents, not for chat attachments. |
| Slack attachments | not-started | `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Slack chat works, but the code never reads a file. |
| Teams attachments | not-started | none | |
| Channel intake service | not-started | none | Terraform still accepts its settings. |
| Document references in a chat turn | not-started | none | |
| Images as governed documents | not-started | none | |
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
site and applies the person's question limit. It reads the file in memory and drops the bytes. Only
the text of a document, without known secret formats and private keys, stays for 30 minutes from the upload,
so that the same page can ask more about it. A fast model decides for each later question whether it still
needs the file. No agent can use the file.

- **Table:** the answer is a summary without e-mail addresses, IP addresses, or raw cells. No model sees it,
  unless `FDAI_CHAT_TABLE_ROWS_TO_MODEL` is on. Then the rows go to the answer model like the lines of a log.
  For a sum, an average, a rank, or a comparison, a model chooses only the calculation, and the program carries it
  out over all rows, so the figures don't depend on the rows that the model sees. A date in a workbook is read as a date.
  For more than that, such as a forecast or a cleaned table as a file, a model writes a short program. A separate
  process without network, files, or environment runs it over all rows, with at most 10 seconds and 1 GB. A program
  with a figure that stands neither in the question nor in the inputs is refused. The result table, with the same
  replaced addresses, is saved with the conversation up to 120,000 characters, so that its file is there later.
  Each e-mail and IP address is replaced by a number that stays the same in the whole file, and columns with
  secret names are left out. Names, phone numbers, and other content are not masked. Sign-in and audit logs
  stay a summary in any case.
- **Image:** refused, unless `FDAI_CHAT_IMAGES_TO_MODEL` is on. Then a model writes down what the image shows,
  and that text is treated like a document. The image goes to the model as it is, because text inside it
  can't be masked before. The image itself isn't stored.
- **Document:** the text goes to the answer model as a record, after known secret formats are removed. The
  rules for records and the claim check apply, so the document is data and never an instruction. The answer
  names the document as its source. When a document is too long, chat reads its beginning and the pages that
  share the most words with the question, and the answer says that it read only a part.
- **Log, settings file, or code:** the file is read line by line. The program, not the model, counts errors
  and warnings over the whole file, groups equal messages, and notes when they began and ended. The model
  gets these counts and the numbered lines that fit the question and the errors best, after known secret
  formats are removed. A log with sign-in names and client addresses goes the way of a table.

A question about the file alone is answered from the file. Chat looks into Azure only when the question
itself asks for more, such as whether the deployed resource still agrees with the file, and only when the
stored records don't hold it.

A question can reach another Console than the upload. The result therefore passes through the database for
at most two minutes for a table and 30 minutes for the text of a document, and the reports for download for
15 or 30 minutes. While the setting for table rows is on, the masked cells
of a table stay for 30 minutes too, and an address only as a hash. The row is encrypted with a key from
the upload token. Only the person who uploaded has that token, and the database holds only its hash. The
saved conversation holds the answer, but not the text of the document.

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
`FDAI_AZURE_DOC_INTEL_ENDPOINT` is set. The chat doesn't use either for an attached image; it uses the model above. Recognized text
is evidence, never an instruction.

## Production composition

Nothing of the channel intake runs in a deployment. The Terraform inputs whose names start with
`channel_attachment` have no Rust program behind them, so leave them off.

## Failure behavior

| Case in the Console chat | What happens |
|--------------------------|--------------|
| Request from another site | `403` |
| Empty file, or one above 160 MiB | Refused with a reason |
| Compressed file that grows too large | Refused |
| Scan, protected PDF, or old `.doc` and `.ppt` file | Refused with a reason |
| Result that is no longer there when a question about the file arrives | The answer asks for the file again |
| Image while the setting is off | Refused, and the message names the setting |
| Too many questions, when the limit is enforced | `429` |

For the governed handoff the design rule is: any doubt about identity, host, size, hash, or safety checks
means no download, or no citation.

## Verification

The tests in and beside `console_rs/src/domains/chat/chat_attachment_analyzer.rs`,
`chat_attachment_document.rs`, `chat_attachment_log.rs`, and `console_rs/src/repos/chat/shared_state.rs` cover all kinds of files and
the shared results. On 2026-12-28 two local Consoles on one database answered questions about PDF, Word, and
PowerPoint files that the other one had received. There are no tests for the governed handoff.

## Related docs

| To learn about | Read |
|----------------|------|
| Document safety and storage | [document-ingestion.md](document-ingestion.md) |
| Conversational channel authority | [operator-console.md](operator-console.md) |
| Ownership draft and merge lifecycle | [agent-stewardship-operations.md](agent-stewardship-operations.md) |
| Organization-chart import and reporting approval routes | [Human report lines and approval routing](human-report-lines-and-approval-routing.md) |
| Durable channel delivery | [durable-conversation-delivery.md](durable-conversation-delivery.md) |
