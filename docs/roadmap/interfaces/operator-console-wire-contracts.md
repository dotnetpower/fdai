---
title: Operator Console - Data and Wire Contracts
---

# Operator Console - Data and Wire Contracts

This document lists the requests and responses that connect the browser, the Console server, the Operator service, and
Core. The section numbers continue the [Operator Console](operator-console.md) design.

## 13. Data + wire contracts

> **Current state (checked 2026-12-27):** This is a short list of the contracts that Rust code serves. The code is the
> source of truth, and no schema file describes these messages. The earlier text defined many more contracts for the
> Python version: semantic requests, receipts, workbench projections, and work-progress events. They are gone, and their
> field lists are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-wire-contracts.md).

| Part | Who calls it | Prefix |
|------|--------------|--------|
| Console server | The browser | `/api/v1/` |
| Operator service | The Console server | `/chat/`, `/kpi`, `/audit`, `/iam`, `/hil-queue`, and others |
| Core | The Console server | `/internal/`, `/ontology/`, `/api/v1/ingress/` |

Rules for all of them:

- The browser talks only to the Console server, and each request needs a signed-in user.
- A request that changes something checks the role again on the server. A hidden button isn't a protection.
- A route that isn't built answers with status 503 and the reason `not_implemented`. A route without data in the
  database answers `store_unavailable`. The list is in [`console_routes.rs`](../../../crates/adapters/fdai-http-runtime/src/console_routes.rs).
- An empty list and a failed read look different. A failed read names its reason.

### 13.1 Audit entry - `console.turn` action_kind

**Not built.** Chat turns are stored in the chat history of the Console. No Rust code writes an audit entry named
`console.turn`. Decisions and changes do reach the audit log.

### 13.2 CLI REPL wire contract

**Not built.** There is no chat in a terminal. `fdaictl` has commands, not a conversation.

### 13.3 Operator API approval callback

> **Current Rust runtime (2026-12-27):** People approve in FDAI Console only. Slack and Teams record no
> decision. A signed click on an approval button in Slack gets the answer "decide in the Console".

The Console sends a decision to `POST /api/v1/operations/hil-queue/decision`:

| Field | Rule |
|-------|------|
| `approval_id` | The request that is decided |
| `decision` | `approve` or `reject` |
| `reason` | 5 to 2,000 characters |
| `idempotency_key` | Optional |

The server takes the person from the sign-in, never from the body. It refuses the person who asked for the change, and it
refuses a second decision for the same request. The Console only records the decision. Core reads it, checks it again, and
only the isolated executor changes Azure. The code is
[`part2_operations_incident_interven.rs`](../../../console_rs/src/domains/operations/part2_operations_incident_interven.rs).

### 13.6 Semantic action draft and typed confirmation

There is no separate draft contract and no confirmation route. When an operator asks chat for a change, the answer carries
a filled form. The operator sends the form to the normal endpoint of that feature, which checks the role and the values. See
[Hierarchical Conversation Planning](hierarchical-conversation-planning.md#typed-evidence-plan-in-the-released-console-chat).

### 13.7 Python VM task workbench

| Request | What it does |
|---------|--------------|
| `GET /api/v1/agents/controls/python-tasks` | Lists the stored tasks |
| `POST /api/v1/agents/controls/python-tasks` | Stores a task. Only an Owner can do this |
| `POST /api/v1/agents/controls/python-schedule` | Plans a stored task for a virtual machine. Only an Owner can do this |

Nothing here runs a task. When the time comes, the agents judge the run, a person approves it, and only the executor starts
it. FDAI doesn't write a task from a text, and there is no shadow plan of the files.

### 13.8 Grounded code in chat replies

Chat shows a code block as text with a copy button. FDAI never runs code from an answer. The server doesn't check the
syntax of a block, and an answer has no separate list of code artifacts.

### 13.9 Ontology registry projection

The Console reads the ontology under `/api/v1/governance/ontology/`: the type graph, the instances with their states, and
the lineage. These are reads from PostgreSQL. The definitions come from the files in `rule-catalog/`, which Core loads at
start. There is no snapshot that pins one release for a whole page.

### 13.10 Ontology workbench projection envelopes

**Not built.** The detail, dependents, evidence-health, and release-comparison envelopes were Python. The Console has pages
for types and instances with their own responses.

### 13.11 Chat stream events

`POST /api/v1/chat/stream` answers with server-sent events. The browser must ignore an event that it doesn't know.

| Event | Content |
|-------|---------|
| `status` | A short line about the present step |
| `trajectory` | One finished step, such as a lookup |
| `delta` | The next part of the answer |
| `restart` | The text so far failed a check. Throw it away |
| `meta`, `insight`, `constitutional` | Details about the turn |
| `done` | The final answer with its records and checks |
| `error` | The turn failed |

There is no `work_progress` event.

### 13.12 Sign-in proof on requests

The Console passes the token of the user to the Operator service and to Core, and each service checks it. No message carries
a separate receipt of the sign-in.

### 13.13 License state

The Console reads the license state from `GET /v1/licensing/notice`. No other response of the Operator service carries it.

### 13.14 Rule finding summary

`GET /api/v1/governance/rules/findings-summary` counts the violated resources for each rule from the stored evaluations.

| Field | Meaning |
|-------|---------|
| `measurement_status` | `measured`, or a reason why there is no measurement |
| `evaluated` | False when no evaluation is stored |
| `counts` | Violated resources for each rule |
| `evaluated_events`, `compliant_events`, `abstain_events` | How the evaluations ended |
| `total_rules`, `mandatory_rules`, `active_rules` | How many rules exist |

A zero is meaningful only when `evaluated` is true.

### 13.15 Framework controls

The Console evaluates the controls of a framework, such as the Microsoft cloud security benchmark, from the rules that are
linked to them. A control without a linked rule or without data isn't shown as satisfied. See
[WARA Assessment](../rules-and-detection/wara-assessment.md).

### 13.16 Global kill-switch request

`POST /api/v1/agents/controls/kill-switch` needs an Owner. The body has `stopped`, true or false, and an optional
`reason` of at most 1,000 characters. The Console adds the signed-in person and calls Core at `POST /internal/agents/kill-switch`. Core stores the
state and publishes an event for the audit log. The answer returns the stored state, and
`GET /api/v1/agents/controls` reads it back.

`POST /api/v1/agents/controls/action-mode` also needs an Owner. The body has `action_type`, `mode` as `shadow` or `enforce`,
and an optional `reason`. Without enough evidence, `enforce` is refused with `not_enough_shadow_evidence`. With
`override: true` it is accepted and marked; see
[Attributed operator override promotion](../decisioning/operator-governance-profiles.md#attributed-operator-override-promotion).
In the answer of `GET /api/v1/agents/controls`, `returned` holds `cause`, `resource_ref`, and `run_id` of the change after
which FDAI returned the action to shadow mode.

The `reason` is also optional for a budget, an objective, a drafted rule, a learned rule, and a stored Python task. Only a
Python schedule that is set or started needs 10 to 200 characters, because every run that it requests carries this reason.

### 13.17 Operating rules

| Request | Answer |
|---------|--------|
| `GET /api/v1/governance/rules/index` | Every rule that can be switched, its state, and what it found. `subscription` limits the result to one subscription |
| `GET /api/v1/governance/rules/reference` | The catalog rules that FDAI doesn't evaluate. They have no switch |
| `PATCH /api/v1/governance/rules/{rule_id}/activation` | Turns a rule on or off. The body has `enabled`, true or false |
| `GET /api/v1/governance/rules/changes` | Who turned a rule on or off and when. `rule_id` limits the result to one rule |

The index names at most `named_per_rule` resources for each rule. `violated` is the full number. A finding of Azure Policy or
Defender without a matching rule is in `findings`.

A person of the allowed role can turn off any rule, also one of critical severity. The change and its record are saved in one
transaction, so a change without a record can't exist.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/operator-console-wire-contracts.md) |
