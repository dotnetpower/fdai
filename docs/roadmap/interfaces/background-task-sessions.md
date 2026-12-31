---
title: Durable Background Task Sessions
---

# Durable Background Task Sessions

This design defines durable, detached read-only investigations started from an operator
conversation. It covers task and attempt state, leases, progress, cancellation, restart behavior,
conversation handoff, user delivery boundaries, and operator visibility.

> **Scope:** Background tasks do not execute cloud changes. Mutation requests continue through the
> typed control loop, safety checks, human approval, Thor execution, rollback, and Saga audit.
> Direct and streamed read investigations use a separate Core-owned run ledger and append-only
> progress store. They share the planner and read provider but do not reuse this detached attempt
> state machine.

> **Current state (checked 2026-12-31):** A simple version runs in the Console. A Contributor starts an
> investigation on the **Background work** screen, the Console answers it with the chat in the background,
> and the answer stays in the list. The durable version on this page isn't built: a restart of the Console
> ends a running investigation, and the Operator has no routes for it. The rest of this page is a design. It
> uses the present tense, but it doesn't describe running code except where
> [What runs today](#what-runs-today) says so.

## What runs today

- `POST /api/v1/operations/background-tasks` takes a resource and a question and answers `202`. It needs the
  Contributor role. It refuses a request to change something, and a fourth active investigation of one person.
- The Console carries out two investigations at a time. Each one asks the chat with the rights of the person
  who started it, within the chat's own limits. It waits at most 5 minutes for a place and runs at most
  10 minutes.
- The record is one entry in `state_kv` with the state, the reason, and the answer. Start, end, and
  cancellation each leave a change record without the text of the question.
- `POST /api/v1/operations/background-tasks/{id}/cancel` is open to the person who asked and to an Owner.
  Only the person who asked sees the investigation in the list. An Owner also sees investigations that name
  nobody.
- An investigation of a Console that stopped shows as failed after 16 minutes. Nothing starts it again.
- The question and the answer are also a chat conversation, so the person can ask more there.

## Design at a glance

A Contributor creates a bounded task record and receives `202` without waiting for execution. A
coordinator claims the queued attempt with a lease, runs the isolated typed read service, and stores
the terminal result together with a pending completion in one transaction. A separately leased
completion outbox appends the provenance-labeled conversation turn and enqueues the immutable reply
through the durable conversation delivery ledger.

![Design at a glance. The main stages are Operator conversation, Durable queued task, CAS lease claim, Read-only executor, Coalesced progress, Atomic terminal result and pending completion, Leased completion outbox, Idempotent conversation turn, Durable reply ledger.](../../diagrams/generated/fdai-roadmap-interfaces-background-task-sessions-01.en.svg)

## Contracts and state

`BackgroundTask` stores the owner principal, origin conversation and channel, read-only kind,
bounded prompt, context digest, capability profile, budgets, correlation ID, idempotency key,
creation time, and retention deadline. The only initial profile is `background.read-only`.
New tasks also record Heimdall as the accountable agent for the read investigation. The mechanical
`background-task-coordinator` remains a separate execution worker, and legacy records keep a null
agent attribution instead of receiving an inferred owner.

`BackgroundTaskAttempt` separates execution history from the task definition. Its state is:

```text
queued -> claimed -> running -> succeeded | failed | cancelled | timed_out | unknown
```

Queued attempts have no lease or result. Claimed and running attempts have a lease and no result.
Terminal attempts have an immutable result and no lease. Constructor and database constraints
apply the same rule.

Each terminal attempt has one completion outbox row with this state machine:

```text
pending -> sending -> delivered
                   -> failed -> sending
                   -> abandoned
```

Only `sending` carries a lease. A claim increments the delivery attempt count, which is bounded at
eight. `delivered` and `abandoned` are terminal completion states.

## Claims, leases, and restart behavior

PostgreSQL claims one queued row with `FOR UPDATE SKIP LOCKED`. Start, renew, and completion require
the expected revision, lease token, nonexpired lease, and allowed prior state in one conditional
update. Two coordinators cannot own the same attempt.

The coordinator renews its lease while the executor is active. An expired claimed or running
attempt becomes `unknown(process_lost)` through a bounded reconciliation query. It is not returned
to queued and is not automatically retried. A future retry creates a linked attempt only for an
explicitly retryable task kind or an operator-confirmed action.

## Execution and isolation

The target executor runs the typed read-investigation service with:

- A server-owned scope, exact resource resolution, and the seven registered read tools.
- No narrator backend, parent screen state, transcript, hidden reasoning, mutable memory, event bus,
  Thor, or executor identity.
- A normalized evidence result and bounded semantic progress instead of raw provider output.

The coordinator bounds concurrency, wall time, token, cost, tool-call, progress, and lease usage.
Timeout, cancellation, and executor error each produce a distinct terminal reason.
Daily cost windows use the store's UTC clock rather than a task-provided timestamp. When quota is
enabled, a creation timestamp more than 300 seconds from server time is rejected before insertion,
so a caller cannot select another quota day by backdating or future-dating a task.

## Progress and backpressure

Progress is structured as kind, bounded message, timestamp, usage, and a durable append-order key.
The reporter emits at most one event per configured interval and coalesces newer updates within that
interval. The store applies a per-task event cap, monotonic per-task sequence, and monotonic global
append order. A separate transactional projection outbox leases unpublished snapshot and progress
rows instead of advancing a replay cursor, so commit reordering across concurrent transactions
cannot skip work. It never stores arbitrary command logs in the conversation record.

The target Operator API lets authenticated operators read progress through GET or a server-sent
events (SSE) stream. Terminal snapshots carry an explicit progress watermark, so the stream emits
stored progress, bounded heartbeats while running or waiting for prior progress, and one terminal
event only after the projected progress watermark is satisfied. Cross-owner tasks use the same 404
response as missing tasks.

## Commands and authorization

The independent Operator Service always builds these routes from its frozen conversation-family
manifest. Each route authorizes the caller and delegates to an injected projection reader, proposal
outbox, or event stream; a missing dependency fails closed with `503`. A versioned
`background-task-projection` `1.0.0` transport claims Core-owned snapshot and progress records from
the durable projection outbox populated in the same transactions as task, progress, and completion
writes, then materializes them into Operator-owned `operator_background_task_projection` and
`operator_background_task_progress` tables. Operator routes read only those tables and no longer
query Core `background_task_*` tables directly.

The target background-task materializers enforce these operation-specific contracts:

- `POST /background-tasks` requires the Contributor `start-read-investigation` capability and returns
  immediately.
- `GET /background-tasks` and `GET /background-tasks/{task_id}` are owner-scoped.
- `GET /background-tasks/{task_id}/progress` and `/progress/stream` are owner-scoped.
- `POST /background-tasks/{task_id}/cancel` requires the owner or an FDAI Owner.

Create and cancel are audited through the existing hash-chained state-store audit boundary. Request
bodies and budgets are bounded. Idempotency is scoped by owner and key.

The Console exposes the typed create form and owner-scoped cancellation command only in Live mode.
It preserves one idempotency key across a failed retry, labels acceptance as queued rather than
completed, and keeps Sample mode read-only. The Operator conversation boundary validates creation
with `ReadInvestigationProposalBody` before appending the durable proposal.

The cross-process read-investigation cancellation command addresses the canonical task identity.
Core routes it to either the interactive run ledger or this detached task store and preserves one
writer for the selected state machine. Closing an Operator SSE response is not a cancellation
command. It detaches only the delivery subscriber, while an active durable run or task continues.

## Completion outbox and retries

The terminal attempt update and `pending` completion insertion commit in one PostgreSQL transaction.
The coordinator claims due `pending` or `failed` completions with `FOR UPDATE SKIP LOCKED`, changes
the row to `sending`, and requires the lease token for the final compare-and-set update. The sink
publish timeout is bounded by the completion lease.

A sink failure changes only the completion row. It never rewrites the result or reruns task
execution. Retry uses bounded exponential backoff, and the coordinator schedules its nearest due
completion retry in process. It does not wait for an external wake signal or a newly created task.
After eight attempts, or when the next retry reaches retention, the completion becomes `abandoned`.
When no sink is configured, reconciliation also closes a still-pending completion as
`abandoned(retention_expired)` at retention. The terminal transition records one bounded delivery
attempt for schema parity and allows the existing purge to remove the task without rerunning it.

If a process loses a `sending` lease, reconciliation changes the row to due `failed`, or to
`abandoned` when the attempt or retention bound is exhausted. A later coordinator can claim the
reconciled row without replaying the investigation.

## Completion ordering and replay

The completion audit, history turn, and outbound-enqueue audit sequence is designed to be safe to
replay. The terminal projection transport stores the completion-time progress watermark separately
from the mutable task snapshot, and its claim query blocks a terminal snapshot until every
unpublished progress row up to that watermark is acknowledged. Replay can therefore surface
terminal state without starving snapshots and without allowing clients to close before prior
progress is visible. The target sink writes `background-task.completed` and
`background-task.delivery-enqueued` audit events through durable state markers that commit the
marker and audit entry atomically. A deterministic marker per attempt and action keeps those audit
events single-write across sink retries.

The conversation turn keeps deterministic turn and idempotency IDs, a
`[Background task result: ...]` label, correlation metadata, and `trusted=false`. The outbound
submit reuses the stable attempt origin, so the durable reply ledger also deduplicates replay.
Provider delivery remains a separate claim/lease/ack concern and does not claim exactly-once
delivery from external chat providers.

## Operations and retention

List and detail projections expose status, budget, lease expiry, usage, progress, duration inputs,
and terminal reason. The response contract also supports a request summary of up to 500 characters,
a result summary of up to 2,000 characters, up to 16 evidence references, truncation flags, nullable
accountable-agent attribution, and the separate execution-worker label. The versioned transport now
populates those bounded fields in `operator_background_task_projection`, while
`operator_background_task_progress` retains bounded per-task progress history. Operator reads only
its own projection tables, omits broad context, and does not expose another principal's task count.
The Operator retention worker deletes expired projection rows and expired orphaned progress records
after the contract deadline.
Retention purge selects a row only when the task attempt is terminal, the task retention deadline
has elapsed, and completion is `delivered` or `abandoned`. Deleting the attempt cascades its
progress and completion outbox rows. A pending, sending, or retryable failed completion therefore
keeps the task history available for recovery.

The coordinator drains active work for a bounded shutdown interval. Remaining work is cancelled in
process and becomes `unknown` when its lease expires after process loss.

A request-created attempt starts behind a creation-audit claim fence. The task store does not make
that attempt claimable until an idempotent StateStore marker and its audit entry are committed and
the service records the marker on the attempt. Redelivery reuses the same marker and only repairs
the claim fence. An audit or marker failure therefore leaves durable work unclaimable instead of
allowing an unaudited provider read.

## Verification

No Rust test covers this design, because no Rust code implements it. An implementation needs tests
for contract bounds, denial of a mutation profile, concurrent claims, stale revision and lease
rejection, cancellation by the owner and by an administrator, progress order and caps, timeout,
shutdown, process loss, the atomic terminal-plus-outbox commit, bounded delivery retries, the
retention purge, and replay-safe conversation handoff. The PostgreSQL behavior needs a real
database.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Database tables | in-progress | `migrations/alembic/0042_20260720_0040_background_task.sql`; `migrations/alembic/0053_20260722_0051_background_task_completion.sql`; `migrations/services/0142_branches__operator-service__versions__20260829_operator_background_task_projection_transport.sql` | The migrations create the task, progress, completion, and projection tables. No Rust code writes any of them. |
| Investigations that the Console runs | implemented | `console_rs/src/domains/chat/investigations.rs`; `console_rs/src/repos/operations/investigations.rs` | See [What runs today](#what-runs-today). Checked with PostgreSQL and in a browser without an AI model, not on a deployed installation. |
| Durable store, coordinator, executor, completion delivery | not-started | none | Not built in the Rust version. |
| Operator API routes | not-started | `crates/adapters/fdai-http-runtime/src/console_routes.rs` | `GET /background-tasks` answers `503` with the reason `not_implemented`. No create, cancel, or progress route records anything. |
| Console page | in-progress | `console_rs/src/repos/operations/background_tasks.rs`; `console_rs/templates/operations/panels/background-tasks.html` | The page starts, follows, and cancels investigations, and shows agent discussions and older inventory runs. It doesn't read `operator_background_task_projection`, because nothing writes it. |
| Topics and settings | in-progress | `infra/services/operator-service/modules/operator-service/main.tf` | Terraform still sets the read-investigation topic names on the services. No Rust service reads them. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/background-task-sessions.md).

### Remaining work

- [ ] Build the read-only executor. It also needs the tools in
  [Azure Read Investigations](azure-read-investigations.md), which aren't built either.
- [ ] Build the store, coordinator, reconciliation, quotas, cancellation, and retention purge.
- [ ] Build the Operator routes and the projection transport, with owner-scoped reads.
- [x] Run an investigation from the Console form and keep its answer in the list and as a conversation.
- [ ] Delete old investigations after a set time.
- [ ] Prove restart, process loss, retry, and retention behavior on a deployed installation.

## Related docs

| To learn about | Read |
|----------------|------|
| Isolated investigation workers | [Bounded Task Workers](../agents/bounded-task-workers.md) |
| Operator conversation boundaries | [Operator Console](operator-console.md) |
| User delivery durability | [Durable Conversation Delivery](durable-conversation-delivery.md) |
| Runtime parity | [Runtime Parity](../deployment/dev-and-deploy-parity.md) |
