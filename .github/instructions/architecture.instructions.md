---
description: "Use when changing the control loop, agents, contracts, ontology, rules, policies, risk decisions, or autonomous action behavior."
applyTo: "crates/**,services_rs/**,services/core-control-plane/src/fdai/core/**,services/core-control-plane/src/fdai/agents/**,services/core-control-plane/src/fdai/shared/contracts/**,services/core-control-plane/src/fdai/shared/ontology/**,packages/service-contracts/**,rule-catalog/**,policies/**"
---

# Architecture

This control-plane contract complements [App Shape](app-shape.instructions.md), [Coding Conventions](coding-conventions.instructions.md), and the [roadmap](../../docs/roadmap/README.md).
The [FDAI Constitution](../../docs/roadmap/architecture/fdai-constitution.md) is higher authority.
Coverage, latency, and cost are measured targets, not guarantees; no multiplier is stated without
baseline and treatment on the same scenario set ([metrics](../../docs/roadmap/architecture/goals-and-metrics.md)).

> **Related on-demand skills** (load when the task fits the description):
> [`.github/skills/coding-hardening/SKILL.md`](../skills/coding-hardening/SKILL.md)
> for the critique -> harden -> verify loop on safety-core modules;
> [`.github/skills/agent-pantheon-edit/SKILL.md`](../skills/agent-pantheon-edit/SKILL.md)
> for the safe-edit checklist under `services/core-control-plane/src/fdai/agents/**` (also auto-loaded via
> [agent-pantheon.instructions.md](agent-pantheon.instructions.md)). Subsystem
> index (source -> tests -> docs) lives at
> [`docs/roadmap/architecture/code-map.md`](../../docs/roadmap/architecture/code-map.md).

## Design Principles

1. **Deterministic-first** - resolve every repeatable decision with rules, policies, and
   checklists. Reach for an LLM only after T0 and T1 cannot resolve the case.
2. **Confidence tiering** - route by a computed confidence so expensive inference stays a
   small minority of events (target ~5-10%; see Trust Routing).
3. **Risk-gated autonomy** - low-risk actions auto-execute; high-impact actions require current HIL approval or valid bounded standing human authorization. Silence never grants authority.
4. **Agent-driven event choreography** - independently runnable agents react to typed events, fan out work in parallel, and scale to zero when idle; no direct agent call chains.
5. **Policy, state, and audit as code** - policy-as-code (OPA/Rego), tracked state, and a full
   append-only audit log for every autonomous action.
6. **Living rules** - the rule catalog is continuously **collected, updated, and
   discovered**: automated agents scan upstream sources for new/changed controls, keep
   existing rules current, and propose novel candidates from operational signals
   (incidents, HIL patterns, shadow outcomes, override events). Every candidate - no matter
   how it was generated - MUST cite `provenance` and MUST pass the same quality gate
   (schema, mixed-model cross-check, verifier, regression, shadow) before it can enter the
   catalog. Candidates without grounded provenance are rejected.
7. **Human override on top** - humans retain a final control surface above the automated
   gate. An operator MAY narrow, downgrade, or disable an accepted rule via a scoped,
   policy-as-code override (see Human Override). Overrides never edit rule text and never
   suppress the audit record of the underlying finding; they are themselves audited and
   feed back into the discovery loop.
8. **Fail toward safety** - any failure, low confidence, or budget/rate overflow degrades to
   HIL, never to an ungated auto-action.

An explicitly configured **full-authority development profile** is a separate authority axis for a
dedicated test scope. Inside its exact tenant, subscription, and optional resource-group binding, a
sole authenticated Owner may approve every registered ActionType category, including Azure
mutation, destructive or irreversible work, Chaos, and promotion, demotion, or rollback. The risk
classification remains audited but does not categorically deny an action by category. Scope,
identity, target, and audit validation still fail closed.

An explicitly selected **single-operator production profile** lets the one named operator of an
installation satisfy every approval, reviewer, and quorum requirement there with an effective quorum
of one. Risk classes, A4 denial, per-execution approval for irreversible work, and Var/Thor
separation remain ([operator governance](../../docs/roadmap/decisioning/operator-governance-profiles.md)).

Constitutional objective precedence filters policy, safety, security, identity, data-integrity, recovery, and service-objective violations before Odin scores eligible soft-objective tradeoffs.

## Agent-Driven Runtime (MUST)
- Every stage has one accountable pantheon agent; gateways, schedulers, adapters, and workers are mechanical relays, not hidden decision makers.
- Agents MUST be independently schedulable and concurrent: authority-bearing work uses typed pub/sub only, with no direct workflow calls/RPC/imports or shared mutable workflow state. Read-only conversational deliberation is presentation over bounded owned projections, never a state or authority channel. Slow, failed, or backpressured subscribers MUST NOT block unrelated work.
- Explicit owners join correlated branches under deadlines/quorum/arbitration; ordering is causal/per-resource only. Bragi read-only introspection MUST NOT join, decide, approve, or execute.
- Delivery is at-least-once with idempotency, per-subscriber retry/backpressure, dead-letter, replay, and local/deployed parity. Tests prove overlap, isolation, ownership, duplicate/reorder safety, and restart/replay.

## Document Ingestion Is Agent-Owned (MUST)
Uploaded documents (drop zone, ChatOps, email-in, connector) enter the same agent-driven control loop as any event - Huginn ingress, Heimdall/Forseti admissibility, Var HIL, Muninn index, Saga audit, Norns/Mimir catalog growth, Bragi citation - not a standalone gateway side effect; the gateway is a mechanical relay without executor rights, and a stage that mutates ingestion state without an owning agent and a Saga audit entry is a defect. See [document-ingestion-agent-ownership.md](../../docs/roadmap/interfaces/document-ingestion-agent-ownership.md).

## Trust Routing (3-Tier)

Latency values are order-of-magnitude budgets, not SLAs. Coverage targets are approximate and
partition one event stream, so they must sum to ~100%; T0+T1 together target the ~85-90%
deterministic/lightweight share cited in
[goals-and-metrics.md](../../docs/roadmap/architecture/goals-and-metrics.md).

| Tier | Handles | Model use | Latency budget | Coverage target |
|------|---------|-----------|----------------|-----------------|
| **T0 deterministic** | policy eval, checklists, what-if (dry-run predicted effect), config drift, anomaly-threshold checks | none | ms-s | 70-80% |
| **T1 lightweight** | embedding similarity to past incidents, reuse of learned actions, root-cause correlation to prior resolved incidents, small-model classification of routine cases | embedding + small/cheap LLM | ~s | 15-20% |
| **T2 reasoning** | novel or ambiguous cases only, grounded root-cause reasoning | frontier LLMs (2+ distinct) | s-tens of s | 5-10% |

### Routing and Tier Boundaries

The trust router computes a per-event confidence and selects the lowest sufficient tier:

- **→ T0** when the normalized event maps to a rule/policy with a deterministic verdict.
- **→ T1** when no exact rule matches but similarity to a prior resolved incident clears a
  configured score threshold and a learned action exists.
- **→ T2** only when T0 and T1 abstain (no rule match; similarity below threshold; ambiguous).

Confidence inputs (rule match, similarity score, historical success rate) and their thresholds
are **configuration**, not hard-coded. Module names for these stages
(`event-ingest`, `trust-router`, `tiers/*`, `quality-gate`, `risk-gate`, `executor`, `audit`)
are fixed by [project-structure.md](../../docs/roadmap/architecture/project-structure.md).

### Natural-language intent routing (MUST)

- Conversational intent MUST come from the schema-validated model-backed semantic judgment
  boundary. Runtime code MUST NOT select an intent, route, capability, or direct response from
  keyword lists, phrase tables, regular expressions, token matching, or hard-coded utterances.
- Deterministic code MAY validate and dispatch a canonical typed intent after semantic judgment.
  It MUST NOT reinterpret the operator's natural language to manufacture that intent.
- Model unavailability, malformed output, ambiguity, or insufficient confidence MUST produce the
  typed clarification, unavailable, or held outcome. It MUST NOT fall back to lexical routing.
- Gate checks MAY compare exact identifiers, enum values, source spans, and machine-contract fields.
  Those checks validate a proposed meaning; they do not infer meaning from prose.

## Control Loop

The diagram below is the **canonical** control-loop diagram. Docs that need to
refer to it MUST link back here (or use their own domain-specific mermaid that
does not restate the shape) rather than re-drawing this ASCII block.

```text
event bus
  -> event-ingest (normalize + deduplicate + correlate)
  -> trust-router (confidence -> tier)
  -> T0 | T1 | (T2 -> quality-gate)
  -> risk-gate
       -> auto  -> executor -> delivery -> audit
       -> HIL   -> approval -> executor -> delivery -> audit   (reject/timeout -> no-op -> audit)
       -> abstain/deny -> no-op -> audit
```

T2 output is never routed straight to the risk gate; it must clear the quality gate first.
Every terminal path - including reject, HIL timeout, abstain, and deny - writes an audit entry.

### Detection Signals (correlation, anomaly, prediction, RCA)

Detection feeds the same loop, not a separate autonomy surface: `event-ingest` correlates incidents (deterministic keys, then T1 similarity); anomaly/forecast findings enter the trust router; RCA is a tier output (T0 direct, T1 prior-incident correlation, T2 grounded reasoning). Detection is deterministic-first, shadow-first, and never auto-acts; the risk gate governs its finding. Every prediction MUST carry immutable detector/version, target, breach predicate, feature cutoff, horizon, and uncertainty, then close against an actual outcome after horizon plus telemetry grace. Unobserved/intervened episodes are unscorable/censored, and action efficacy uses a separate ledger so prevention cannot manufacture a false positive. Full design:
[observability-and-detection.md](../../docs/roadmap/rules-and-detection/observability-and-detection.md).

### Idempotency, Ordering, and Replay

- **Idempotency**: each event carries a stable key; processing is idempotent so at-least-once
  delivery and retries cannot double-apply an action.
- **Ordering**: events that mutate the same resource are serialized on a per-resource key;
  concurrent actions on one resource are mutually excluded.
- **Replay**: the append-only audit log is the source of truth and supports deterministic
  replay for debugging and post-incident review; replay is judge-only (never re-executes).

## LLM Quality Gate (required for T2)

T2 inputs (event payloads, tool output) are **untrusted** and may carry prompt injection; the
verifier and policy re-check are the authority, not model text (see the threat model in
[security-and-identity.md](../../docs/roadmap/architecture/security-and-identity.md)).

- **Mixed-model cross-check**: run two or more distinct models (ideally different vendors or
  families) on the same judgment. A single model is never sufficient. A regulated installation MAY
  select two distinct same-publisher models when residency or endpoint rules prevent a
  mixed-publisher pair ([model capability](../../docs/roadmap/architecture/model-capability-lifecycle.md)). On agreement, proceed;
  on disagreement, **escalate to HIL** (do not auto-resolve).
- **Verifier**: re-validate every generated action against deterministic rules (policy-as-code
  and what-if) before it can execute.
- **Grounding (RAG)**: force citation of the rules/policies that justify the judgment;
  **abstain** (route to HIL, take no auto-action) when the answer is unsupported.
- **Threshold gate**: schema, policy, what-if, and security-scan checks must all pass and
  confidence must clear a configured threshold; otherwise route to HIL.
- Generation is done by the LLM; **execution eligibility is granted by deterministic
  verification**, never by the model alone.

Definitions: *escalate* = route to a human for approval; *abstain/hold* = take no autonomous
action and hand off to HIL.

## Rule Catalog

Rules use the normalized CSP-neutral schema and remain catalog-as-code. Conflict precedence is
severity, then configured source priority; unresolved ties route to HIL. Every collected, revised,
or discovered candidate carries provenance and stays inert until schema, verifier, regression, and
shadow promotion gates pass. Overrides never mutate catalog entries. Full governance lives in
[rule-governance.md](../../docs/roadmap/rules-and-detection/rule-governance.md).

## Action Ontology and Console Vocabulary

The action ontology and the conversational operator surface add these terms to the shared
domain vocabulary. Reuse them verbatim in code, docs, and identifiers.

- **ActionType categories** (top-level bucket on every ontology entry):
  - `remediation` - rule-fired, config-drift-style change.
  - `ops` - operator-requested runtime action (restart, scale, flush).
  - `governance` - ontology / catalog / exemption / promotion change.
  - `tool` - invoke a registered function (generate a document, send a notification,
    open a ticket) via the `tool_call` execution path; no substrate mutation.
  New categories require a doc PR that also updates this list.
- **Trigger axis**: `rule_violation`, `operator_request`, `both` - who initiates an action.
- **Execution paths**: `pr_native`, `direct_api`, `pr_manual`, `tool_call` - how the executor
  applies it. `tool_call` invokes a registered function behind the `ToolExecutor` provider
  (the ontology-native counterpart of an LLM calling a tool; the same seam an MCP adapter
  attaches to), never a substrate mutation.
- **FDAI Console** terms:
  - `operator-api` - the non-privileged HTTP backend shared by FDAI Console and operator clients.
    It serves projections and accepts governed requests, but never judges or executes a
    managed-resource action and never receives Thor's executor identity. The optional
    `policy-administration` add-on lets `policy-admin` operators submit immutable approval and
    admission policy revisions inside constitutional and Release bounds.
  - `operator-console` - the legacy contract token for the conversational pull direction (CLI / Teams / Slack / web); display it as FDAI Console conversations, not as a second product.
  - `Approvals` - the human-facing L2/L3 label for queued `hil` verdicts and the
    `/hil-queue` surface. It improves operator comprehension without renaming the
    canonical machine verdict, route, schema, type, event, or audit value.
  - `narrator` - the console LLM tier; a **translator** (natural language <-> tool calls),
    never a judge. Distinct from the T2 quality-gate reasoner.
  - `operator-conversation` - one bounded, RBAC-scoped, audited multi-turn exchange.
  - `console-tool` - one exposed pipeline-stage view the narrator may call, tagged with a
    `side_effect_class` (`read` / `simulate` / `approve` / `execute` / `breakglass`).

The unified risk decision combines the authoritative `risk-classification` first-match table
with a never-raising six-axis ActionType ceiling (see the risk-gate references in the roadmap);
neither raises autonomy above the other.

## Agent Pantheon

The pantheon is exactly 15 named agents. `PANTHEON_SPECS` in
`services/core-control-plane/src/fdai/agents/_framework/pantheon.py` is the machine source of truth. Changes under
`services/core-control-plane/src/fdai/agents/` MUST load [agent-pantheon.instructions.md](agent-pantheon.instructions.md)
and the [agent-pantheon-edit skill](../skills/agent-pantheon-edit/SKILL.md).

The control-loop boundaries are fixed: Forseti judges, Thor alone executes, Var approves, Saga
audits, Vidar rolls back, and Bragi only translates. Typed and conversational ports share only the
correlation trace. Role bindings are distribution-locked and runtime configuration cannot repoint
them.

## Seven Autonomous-Action Safeguards

Every autonomous state-changing action MUST have all seven safeguards: **stop-condition**, tested **rollback**, **blast-radius limit**, successful **what-if/dry-run**, held **logical-target lock**, stable
**idempotency key**, and **append-only audit intent plus terminal closure**. Missing one blocks shipment. Independent
effect verification is additionally required before reporting success.

New capabilities ship in **shadow mode** (judge-and-log only, no execution). Promotion to
enforce is explicit, per-action, and gated on measured accuracy plus zero policy-violation
escapes in shadow; regressions demote back to shadow automatically
([security-and-identity.md](../../docs/roadmap/architecture/security-and-identity.md)). An
authorized installation operator MAY record an attributed override promotion before the gate
passes; it stays marked, never counts as promotion evidence elsewhere, and yields to regression
demotion and vendor capability recall.

The full-authority development profile may promote, demote, or roll back a capability immediately
inside its dedicated test scope under the sole Owner's current approval. That transition is
recorded as development-only and unvalidated, cannot count as production promotion evidence, and
does not alter the default profile or any production registry.

## Human Override

Overrides are separate, audited policy artifacts. They may disable, lower severity, or relax a
declared parameter only at resource-group-equivalent scope or narrower. They never edit a rule,
suppress its finding, stop shadow evaluation, or bypass grounding and approval. Organization-wide
disablement is retirement, not override. See
[rule-governance.md](../../docs/roadmap/rules-and-detection/rule-governance.md).

The full-authority development profile is not a human override. Its scope may be an entire dedicated
test subscription because the profile binds that subscription as the sandbox boundary; it confers
no authority over any other subscription, tenant, or production registry.

## Observability

- Emit per-tier metrics (coverage share, latency, auto-resolution rate), the mixed-model
  disagreement rate, verifier pass/fail rate, and rollback rate; these feed the KPIs in
  [goals-and-metrics.md](../../docs/roadmap/architecture/goals-and-metrics.md).
- Trace each event end-to-end (event → tier → gate decision → action) with the correlating
  audit reference, so any autonomous action is reconstructable.
