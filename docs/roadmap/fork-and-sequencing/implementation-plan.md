---
title: Implementation Compatibility Record (2026-07-06 Standard Set)
---

# Implementation Compatibility Record (2026-07-06 Standard Set)

This document explains the identifiers R1 to R7 and M1.2 of a proposal from 2026-07-06, because older documents still
cite them. It isn't a plan. Present behavior belongs to the linked documents.

> **Current state (checked 2026-12-27):** The table below compares the proposals with the Rust code. The names of the
> Python classes are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/fork-and-sequencing/implementation-plan.md).

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Proposals R1, R2, R3, R4, R6, and R7 | not-applicable | [Reconciliation](#current-implementation-reconciliation) | They were never adopted as written. |
| M1.2 starter probes | not-applicable | [`rule-catalog/probes/`](../../../rule-catalog/probes/) | The four files exist. No Rust code reads them, and no test checks them. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-08-19 | implemented | Adopted the implementation ledger without reconstructing earlier provenance, classified the rejected standard-set proposals as historical compatibility identifiers, and retained the tested M1.2 probe set. | `current change`; current owner documents and the focused catalog parity test listed above. | No implementation is owned by this historical record; active work remains in the linked owner documents. |
| 2026-12-27 | not-applicable | Compared the identifiers with the Rust code. The parity test for the probes was Python and is gone. | `current change`; source reading; no test was run | Decide whether the four probe files are still needed. |

### Remaining work

- [ ] Decide whether the four probe files are still needed.

## Current implementation reconciliation

| Decision | In the Rust version | Read |
|----------|---------------------|------|
| R1 | Not adopted. One table decides: the first rule that matches wins, and a fact that nobody knows matches nothing. The environment is one of the facts. | [Risk Classification](../decisioning/risk-classification.md) |
| R2 | Not adopted. The chat has no tool that writes. It prepares forms. | [Operator Console](../interfaces/operator-console.md) |
| R3 | Not adopted as a design. One adapter for Azure OpenAI models exists, in `crates/adapters/fdai-adapter-cloud/src/lib.rs`. | [Prompt Composition](../decisioning/prompt-composition.md) |
| R4 | Not built. | [Assurance Twin](../operations/assurance-twin.md), [Deployment Preflight](../deployment/deployment-preflight.md) |
| R6 | Not adopted. The table `operator_memory` is separate from the audit log. The Console only reads it. | [Prompt Composition](../decisioning/prompt-composition.md#operator-memory-pipeline) |
| R7 | Not adopted. The catalog uses `direct_api`, `pr_native`, and `tool_call`. The catalog check still accepts `pr_manual`, but no action type uses it. | [Execution Model](../decisioning/execution-model.md) |

## Historical standard set identifiers

### 2.1 R1 - Axes D and G derive from Axis A

R1 wanted to work out the reach and the environment of a change from one main axis.

### 2.2 R2 - ConsoleTool projects the ActionType catalog

R2 wanted a write tool in the chat for every action type.

### 2.3 R3 - Unified LlmBinding

R3 wanted one adapter shape for every role of a model.

### 2.4 R4 - Shared projection primitive

R4 wanted one way to try out a change for both the Assurance Twin and Deployment Preflight.

### 2.5 R6 - Operator memory as an audit materialized view

R6 wanted to work out what operators taught FDAI from the audit log.

### 2.6 R7 - Manual merge as a flag

R7 wanted a flag on `pr_native` instead of the separate path `pr_manual`.

## Historical Wave M1 compatibility

### M1.2 Starter probes

The catalog contains exactly these four probes:

- `vm_traffic_last_5m`
- `storage_access_log`
- `lb_backend_health`
- `blast_radius_classifier`

## Related docs

| To learn about | Read |
|----------------|------|
| Current authority calculation | [Execution Model](../decisioning/execution-model.md) and [Risk Classification](../decisioning/risk-classification.md) |
| Current operator tool boundary | [Operator Console](../interfaces/operator-console.md) |
| Current model composition | [Prompt Composition](../decisioning/prompt-composition.md) |
| Current projection consumers | [Assurance Twin](../operations/assurance-twin.md) and [Deployment Preflight](../deployment/deployment-preflight.md) |
| Current action schema and execution paths | [Action Ontology](../decisioning/action-ontology.md) |
