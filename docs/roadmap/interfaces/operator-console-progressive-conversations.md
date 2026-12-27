---
title: Operator Console Progressive Conversations
---
# Operator Console Progressive Conversations

This document covers how an answer appears step by step, and how it is corrected before it is final.

> **Current state (checked 2026-12-27):** The Rust Console shows the steps of an answer, streams the text,
> and replaces it when the check against the evidence fails. It does this with one evidence plan and one
> answer. Parallel branches, confirmed segments, investigation waves, turn budgets, context receipts, and
> a shared format for Slack and Teams aren't built. Much of the old text described `console/`, an older
> web client that the Rust services don't serve. It is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-progressive-conversations.md).

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Steps and text while an answer is made | implemented | `console_rs/src/domains/chat/part2_chat_stream.rs`; `console_rs/assets/js/chat-engine/02-trajectory-and-telemetry.js`; `console_rs/assets/js/chat-engine/04-ag-ui-and-stream.js` | |
| One rewrite and a safe replacement text | implemented | `crates/core/fdai-domain-core/src/conversation_grounding/`; `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | |
| Charts from the records that were read | implemented | `console_rs/src/domains/chat/planned_surfaces.rs` | |
| Saved conversations and restoring them | implemented | `console_rs/src/repos/chat/part2_format_iso_utc_to_kst.rs` | |
| Slack answers | implemented | `services_rs/operator-service/src/slack_bidirectional_gateway.rs`; `services_rs/operator-service/src/slack_channel_formatter.rs` | One progress message that the answer replaces. |
| Teams answers | not-started | `services_rs/operator-service/src/slack_channel_formatter.rs` | Only a text layout exists. |
| Branches, confirmed segments, waves, budgets, and receipts | not-started | none | `console/src/deck/` can read some of these fields, but no server sends them. |
| Progress metrics | not-started | none | |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/operator-console-progressive-conversations.md).

### Remaining work

- [ ] Decide whether the work progress design below is still wanted now that one plan reads all records.
- [ ] Decide what happens to the old client in `console/`.
- [ ] Check streaming, closing the page, and restoring a conversation on a deployed Console.

## Command Deck workspace lifecycle

The Rust Console has a chat page and a chat panel at the side that can be widened to the full window. The
conversation belongs to the signed-in person, so opening another page or closing the panel doesn't end it.
A question that is being answered is finished and saved even when the page closes.

A page can hand its selected record to the chat. The record is a hint about the subject; the server reads
the facts itself. See [View snapshot](operator-console-view-snapshot.md).

## Semantic terminal presentation plan

The final reply carries the text, the model, the source, the usage, and the result of the check. The text
comes first; tables and charts follow. An answer that needs no records, such as a greeting or a product
question from the built-in knowledge, is marked as such and doesn't claim evidence.

### Receipt-bound answer authority

The server decides how far an answer may be trusted. The model can't. The reply says whether the claim
check passed, passed after a rewrite, or was replaced by a fixed text. Nothing that the browser sends can
raise that result.

**Not built.** A receipt for each source, with its own authority, and a rule for two sources that disagree.

## Multi-source answer presentation

**Design.** When an answer uses several sources, each keeps its own completeness and limits. An incomplete
source never becomes a verified zero. An answer that can't be given says what is missing and what can be
read next.

Today the evidence plan reads each source separately and names the ones that found nothing or failed
(`console_rs/src/domains/chat/planned_evidence.rs`).

## Deterministic cross-channel presentation design

Fixed code, not the model, chooses the chart. The Console draws a line for measured values over time and a
timeline for changes, at most four in one answer (`console_rs/src/domains/chat/planned_surfaces.rs`). A
person can turn charts off.

### Decision table

**Design.** The table keeps the rules for further chart types. Only the first and second rows are built.

| Evidence | Block | Needed for it | Otherwise |
|----------|-------|---------------|-----------|
| Ordered values of one metric | Line | One unit and ordered times | Table |
| Events or changes | Timeline | Ordered times | Table or list |
| A few key values | Summary | Exact values | List |
| Two to twelve comparable values | Bars | One unit, nothing cut off | Table |
| Part of a whole | Coverage | A known total | Table with a note |
| Before and after | Comparison | The same unit | Table |
| A limit or a missing source | Note | The exact reason | Text |

### Ontology-grounded visualization selection

**Design.** The ontology would say what a value means, such as a measurement over time or a part of a
whole, and fixed code would choose the chart from that. The model could never name a chart. A connection
between two values would never be shown as a cause.

### Version and failure contract

When a chart can't be drawn, the page shows the text without it. A versioned format that Slack and Teams
could share isn't built.

## Branch contract

**Not built.** The design starts several independent reads at the same time and gives each a name, a
state, and an end. One failed branch doesn't remove the others, and results that disagree are both kept.
Today one plan reads its records, and the page shows them as one step.

## Confirmed revisions

Text that is being written isn't final. When the check fails, the stream sends `restart`, and the text
stays dimmed until the new one starts to replace it. Only the last text is saved.

**Not built.** Parts of an answer that are confirmed one after another, with a number for each.

## Channel reduction

- **Console:** steps first, then the text, then tables and charts. Details stay folded.
- **Slack:** one message in the thread shows that the work started. The answer replaces it. When Slack
  refuses the edit, the answer is a new message.
- **Teams:** not built.

## Cancellation, bounds, and replay

- At most 32 answers run at the same time in one Console process. The next request gets `429`.
- A request body may have 64 KiB. The evidence for the model may have 20,000 characters.
- Each model call has its own time limit; see
  [Session and model](operator-console-runtime-model.md).
- Closing the page doesn't cancel the answer.
- A saved conversation is shown again without a new model call.

## Work progress contract

The stream sends one `trajectory` step for each part of the work: understanding the question, reading
records, checking rules and audit, preparing the evidence, and writing. A step carries its time and a short
detail. No step carries secrets or the hidden reasoning of the model.

**Not built.** The following ideas belong to a longer investigation with several rounds of reading:

- a plan with the number of rounds and reads, fixed before the first read;
- a budget for model calls, tokens, and time that the page can show;
- receipts for the personal settings that shaped an answer;
- a new, separate request to continue when a limit ended the work;
- a label on each step that separates reading, simulating, and drafting.

Whatever is built, a finding stays separate from a proposed change, and no step gives permission to act.

### Live model-call progress

The Console shows the plan call and the writing step while they run, with the model name and time. The
Operator service returns the list of model calls with the final reply, including a rewrite.

**Not built.** A live message for every single model call, and the `FDAI_SEMANTIC_MODEL_CALL_PROGRESS`
setting.

## Metrics

Each question record keeps the times of its steps
(`console_rs/src/domains/chat/turn_record.rs`). Totals for branches, corrections, and stream gaps aren't
collected.

## Related docs

| To learn about | Read |
|----------------|------|
| Evidence authority, replay, and stream recovery | [Console evidence and resilience](console-evidence-and-resilience.md) |
| Cross-screen evidence authority | [Operator Console view snapshot](operator-console-view-snapshot.md) |
| Conversation module ownership | [Operator Console module map](operator-console-module-map.md) |
