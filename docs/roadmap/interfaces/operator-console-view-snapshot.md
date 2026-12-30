---
title: Operator Console - View Snapshot Contract
---

# Operator Console - View Snapshot Contract

> This page belongs to [operator-console.md](operator-console.md), section 13.4.

> **Current state (checked 2026-12-27):** The Rust Console doesn't send a picture of the screen with a
> question. It sends the place where the question was asked and the record that the person selected, and
> then reads the facts from PostgreSQL itself. The screen snapshot, the answer plan, and the planning
> round belonged to the old Console in `console/` and to removed Python code. The old text is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-view-snapshot.md).

### 13.4 View snapshot - self-describing screen contract (web deck)

The old Console in `console/` still contains `ViewSnapshot` (`console/src/deck/context.tsx`): the
purpose, terms, facts, and visible rows of a page. It would post them to the server with each question. The
Operator service in Rust has no code that reads them.

The Rust Console sends these fields with `POST /api/v1/chat/stream`:

| Field | Meaning |
|-------|---------|
| `context` | A short label for where the question comes from. |
| `selected_node` | The selected resource, or `active-scope`. |
| `focus_context` | The kind, id, and title of the record that a page passed to the chat. |

These values say what the question is about. They aren't evidence.

#### 13.4.1 Cross-screen operational evidence

The server never takes facts from the browser. It reads incidents, findings, costs, resources, approvals,
and audit records from PostgreSQL with fixed statements, whatever page is open. A record that isn't found
is reported as missing. The steps are in
[Session and model](operator-console-runtime-model.md).

#### 13.4.2 Progressive answer verification

The text appears while the model writes it. After that, the Operator service checks names, numbers, and
claims against the evidence, without a second model
(`crates/core/fdai-domain-core/src/conversation_grounding/`). A name that lost its last word is completed first
when exactly one known name goes on like it, so that it causes no rewrite:

1. The answer passes.
2. An answer that is an inference or a forecast gets a sentence that says so.
3. Any other failed check asks the model for one rewrite. The first text stays dimmed until the
   new one starts to replace it.
4. If the rewrite fails too, a fixed text built from the evidence replaces the answer.

The reply carries the result of the check, such as `v_claim_passed`, `v_claim_retried_passed`, or
`fail_closed_verified_evidence`, and the reason. Only the final text is saved.

#### 13.4.2.1 Deterministic AnswerPlan

**Not built.** There is no plan that fixes the sections, length, and format of an answer. The model's
evidence plan decides only which records are read.

#### 13.4.2.2 Shadow Answer Planning Round

**Not built.** Other agents don't add notes to an answer in the background, and there is no tool that
judges such notes.

#### 13.4.3 Live observation contract

The Console has a **Live** page under Operations. `GET /api/v1/operations/live/stream` sends a new state
every three seconds (`console_rs/src/domains/operations/part1_panel_ids.rs`): when the last event was seen,
events in the last hour and day, the state of each source, the newest audit records, open incidents, and
waiting approvals. When neither the Operator service nor the database answers, the page says
`not-measured` with a reason. The number of open streams has a limit, and one stream ends after 180
updates.

**Not built.** A work queue ordered by urgency, tiles for the steps of one case, a mark for stuck work
based on a time limit, and freezing the view.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Selected record with a question | implemented | `console_rs/assets/js/chat-engine/05-tail.js`; `console_rs/src/domains/chat/part1_answerverificationmetrics.rs` | |
| Check of the answer against evidence | implemented | `crates/core/fdai-domain-core/src/conversation_grounding/`; `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | |
| Live page | implemented | `console_rs/src/domains/operations/part1_panel_ids.rs`; `console_rs/assets/js/fdai-console-live.js` | |
| Screen snapshot | not-started | `console/src/deck/context.tsx` | Only the old Console has it, and no server reads it. |
| Answer plan and planning round | not-started | none | |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/operator-console-view-snapshot.md).

### Remaining work

- [ ] Decide whether a question should also carry the visible rows of the page.
- [ ] Decide whether the Live page needs a queue ordered by urgency.
