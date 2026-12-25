---
title: Reviewable Automation Blueprints
---
# Reviewable Automation Blueprints

Automation blueprints turn repeated successful operator work into inert schedule suggestions. A
candidate is evidence-backed, disabled, shadow-only, and reviewable. It cannot create a scheduled
task until an authorized operator accepts and explicitly materializes it.

> **Scope:** Version 1 suggests scheduler tasks only. It doesn't auto-activate schedules, infer a
> broader scope, or let a scheduled run or review conversation suggest another schedule.

## Design at a glance

The deterministic aggregator groups completed-turn evidence by normalized intent, principal,
resource scope, and schedule class. A group qualifies only when it reaches the recurrence
threshold, authority fields stay identical, every outcome succeeds, and scheduler history contains
no unresolved failure for the same key.

The candidate stores evidence fingerprints instead of source text and carries the narrow scope,
schedule expression and IANA timezone, canonical bounded event payload, event type, delivery
intent, tools, default-deny isolation, estimated cost, confidence, proposer, and expiry. Optional
off-path drafting can change bounded display text only.
## Evidence and recurrence

`AutomationBlueprintEvidence` records identity, schedule expression and timezone, canonical event
payload, event type, resource scope, delivery, tools, isolation, outcome, cost, occurrence time,
and source. Only `operator_turn` evidence counts. `scheduled_run` and `blueprint_review` records
never count, and a scheduled failure vetoes its key.

The default threshold is three unique fingerprints. Mixed scopes form separate groups. Candidate
IDs bind the dedup key and frozen evidence set, so order does not matter and genuinely new evidence
can create a later candidate after rejection or expiry.

## Inert contract

Every candidate starts with `state=draft`, `enabled=false`, `shadow_only=true`, no mutation tools,
the narrowest observed scope, default-deny isolation, and a 30-day expiry. Policy bounds expiry to
1 hour through 90 days. Control characters, unsafe IDs, duplicate tools, negative cost, naive
timestamps, and authority drift fail before aggregation.
Invalid IANA timezones, non-object or non-canonical JSON, payloads over 16384 characters, and
payload attempts to set the system-owned blueprint, delivery, or shadow fields also fail closed.

## Review and materialization

```text
draft -> accepted -> materialized
  |          |
  +-> rejected
  +-> expired <-+
```

Review requires an authorized principal, a reason, and a reviewer distinct from the proposer.
The Operator accept, reject, and materialize routes persist no-authority proposals with
server-recorded reviewer roles; the Core automation-blueprint binding re-authorizes them before
changing the durable candidate. Reject and expiry are terminal. Same-evidence re-submission
returns the terminal record; a new candidate requires a strict fingerprint superset.

Materialization calls `CreateScheduledTaskCommand` with the reviewing principal. It never writes
the scheduler store directly. A stable task ID makes retry idempotent and conflicting content
fails. The command receives the reviewed timezone and payload exactly; system-owned envelope fields
are added after payload validation and cannot be overridden. Audit events retain the schedule
expression, timezone, and payload SHA-256 without copying the payload. The resulting task emits
shadow-only events into the existing trust and risk path.

Creation replay compares declared intent, not mutable `last_run` progress or an explicit versus
implicit effective schedule kind. It returns the retained record without resetting progress.
Changed creator, pause state, cadence, target, cron, timezone or isolation still conflicts.
Both upstream stores expose atomic ID collisions as `ScheduleAlreadyExistsError`, a `ValueError`
subtype; only that named collision can be reconciled after a concurrent insert. Other backend
errors propagate. Generated-ID collisions never reuse another creation.

The command detaches its payload through the shared canonical JSON normalizer before persistence.
Unsupported values and non-finite numbers fail without a write, and an explicitly empty task ID
cannot silently become a random one. Replay uses shared JSON-value equality: equivalent numeric
storage forms and key order match, but booleans never match numbers. These mechanics register no
daily stabilization jobs and change no review, role, mode or execution authority.

The shared schedule model accepts only finite, positive numeric intervals. Booleans, non-finite
values and integers that cannot be represented by the scheduler's numeric clock fail before
persistence. Compatibility create/update tools retain their 60-second minimum and return
structured errors without replacing an existing task. Valid numeric strings retain their
existing conversion. Invalid legacy definitions require authorized repair or cancellation;
the guard never invents a replacement interval.

A configuration review campaign uses the same path. Three exact, cited runs submit a disabled,
shadow-only candidate with zero mutation tools and one fingerprint per run. A separate Approver or
Owner must accept it before the reviewing principal can materialize the strict weekly task. Drift
evidence never writes the scheduler store directly. The materialized task preserves the approved
campaign ID, baseline version and digest, scope, run IDs, cron expression, and IANA timezone.

## Text drafting

`AutomationBlueprintTextDrafter` returns only `name` and `prompt` under a 2000-character budget.
Typed output rejects control characters and empty or oversized text. Scope, tools, schedule,
isolation, delivery, autonomy, and risk remain deterministic fields.

## Durability, expiry, and retention

Migration `20260720_0043` creates `automation_blueprint_candidate` with an active-dedup partial
unique index. PostgreSQL stores authority fields, fingerprints, state, review reason, task ID, and
realized usage count. Operator service migration
`operator_automation_blueprint_intent_20261019` adds the reviewed schedule timezone and canonical
event payload with bounded object checks; existing candidates retain `UTC` and an empty payload.
The one-shot tick binding reads completed operator-turn evidence from the
durable semantic result projection only when an explicit blueprint-evidence payload is present, so
missing deployment-owned inputs fail closed instead of manufacturing suggestions. State changes use
compare-and-swap. Deployments run the tick through the opt-in Container Apps Job set by
`automation_blueprint_cron_expression`; the root Terraform stack currently has no runner for that
Job, so the variable accepts only an empty value. The Job design reuses the scheduler identity and the
state-store DSN secret, and runs one pass per fire without execution authority.

Expiry changes state but does not delete evidence. Terminal rows remain for audit and suppression.
They contain hashes and bounded metadata, not source conversations. Source turns follow separate
conversation retention; deployments can archive terminal rows after preserving aggregate metrics.

## Review surfaces and metrics

`GET /automation-blueprints` returns read-only cards for evidence, cost, scope, tools, isolation,
confidence, expiry, and state. It has no review or materialize controls. A separate ChatOps route
factory exposes accept/reject and materialize behind an injected principal authorizer.

Metrics report proposed, accepted, rejected, expired, materialized, candidate precision,
acceptance rate, rejection reasons, and actual realized usage. Usage increments only after a
materialized candidate's scheduled occurrence is observed.

## Failure behavior

- Below-threshold, mixed-scope, unstable, unresolved, or authority-drift groups produce nothing.
- Scheduled runs and review conversations cannot recurse into suggestions.
- Unauthorized or self-review attempts fail before state change.
- No candidate creates a task before accepted review and explicit materialization.
- Duplicate materialization returns the existing candidate and task.

## Verification

Coverage includes recurrence, dedup, scope, outcome stability, scheduler veto, recursion,
injection, suppression/new evidence, authorization, no-self-review, expiry, text bounds,
idempotent materialization, exact timezone and payload pinning, reserved-field denial, PostgreSQL
codec/CAS, review APIs, console decoding, and metrics.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/automation-blueprints.md) |
| Scheduler execution and isolation | [Process Automation](process-automation.md) |
| Console and ChatOps boundary | [Operator Console](../interfaces/operator-console.md) |
| Post-turn proposal eligibility | [Post-turn Improvement Review](post-turn-improvement-review.md) |
