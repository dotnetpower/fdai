---
title: Operational Readiness Review (dev-to-ops handoff gate)
---
# Operational Readiness Review (dev-to-ops handoff gate)

Before a development team hands a resource group or a workload over to an operations team, FDAI can check what is
still open there. This document describes this review.

> **Current state (checked 2026-12-27):** a review exists, but no gate. Forseti reads the open findings and the gaps
> of the scope and tells people the result. It never stops a handover and proposes no repair. The larger Python version,
> with a checklist of controls, a deployment check, a stored report, and proposals, is gone. Its design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/operations/operational-readiness.md).

## Why a distinct gate

Each single change can follow the rules while the scope as a whole still has problems: an identity with too many
rights, a disk without a backup, or missing logs. The review looks at everything that is there at the moment of the
handover, not at one change.

## Where it sits in the loop

```text
tag lifecycle-stage=handoff, or a change of kind ownership_transfer
  -> Huginn publishes the event
  -> Forseti reads open findings, rights, and backups of the scope
  -> verdict of kind handover_review: clear, needs_review, or blocked
  -> Bragi tells people the result
```

The code is `services_rs/core-control-plane/src/agent_runtime/agents/{huginn,forseti,people}.rs`.

## Trigger

- Put the tag `lifecycle-stage` with the value `handoff` on a resource or on its resource group. Huginn finds it after
  the next inventory update. Each tag asks once. Remove the tag and set it again to ask again.
- A change event whose kind ends in `ownership_transfer` starts the same review.

The event names the scope. It doesn't carry a submitter or a target environment. **Not built:** a button in the Console
and a label on a pull request.

## Review dimensions

| Forseti looks at | Effect on the result |
|------------------|----------------------|
| Open findings with the severity `critical` or `high` in the scope | blocks |
| Workload identities with full control | blocks |
| Groups of another organization with full control | blocks |
| Other open findings | needs a review |
| People with full control outside a group | needs a review |
| Disks without a backup | needs a review |
| Storage accounts that delete data at once | needs a review |
| Roles whose rights aren't known | needs a review |
| Heimdall doesn't report that detection works | needs a review |

The other rules of the catalog count through their open findings.
**Not built:** the checklist of best practices, stored evidence of drills, and the check of a planned deployment as a
part of this review.

## ReadinessReport

The result is a verdict event. It has the number of open and severe findings, whether detection works, the list of
gaps, and a sentence that explains it. **Not built:** a separate report with evidence and a repair for each finding.

### Decision semantics

| Result | Meaning |
|--------|---------|
| `clear` | no open finding, no gap, and detection works |
| `needs_review` | something is open, but nothing in the table above blocks |
| `blocked` | at least one severe finding or one blocking gap |

`blocked` is advice. FDAI doesn't stop a team that hands the scope over anyway.

### Shadow-first

The review only reads, so it needs no shadow mode. A real gate would have to prove first that it seldom blocks without
a reason.

## Action bridging

The review itself proposes nothing. The open findings that it counts follow the usual way: each of them can get its own
verdict, and a change needs the approval of a person ([risk-classification.md](../decisioning/risk-classification.md)).

### Proposal contract

**Not built.** In the design, the review also proposes repairs, only for findings with a known repair, always in shadow
mode, and never approved by the person who asked for the handover.

## Environment promotion

**Not built.** The design is stricter when a scope moves to production. The order of the stages is in
[environment promotion](../decisioning/risk-classification.md#environment-promotion-handoff-target). The Rust review
treats every environment the same.

## Module placement

The review is a function of Forseti (`review_handover`) and needs no service of its own. It uses the findings and the
resource graph in PostgreSQL. Two tests cover it:
`a_handover_is_reviewed_with_the_open_findings_of_its_scope` and
`a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups`.

## Safety posture

- The review reads only. It has no way to change a resource.
- When Heimdall hasn't reported that detection works, the result is never `clear`.
- The verdict and the message are events, so the audit chain keeps them.

## Next steps

| To learn about | Read |
|----------------|------|
| The review as an agent workflow | [operational readiness handoff](../agents/agent-workflows.md#11-operational-readiness-handoff) |
| Checks before one deployment | [deployment-preflight.md](../deployment/deployment-preflight.md) |
| Simulation on the resource graph | [assurance-twin.md](assurance-twin.md) |

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/operations/operational-readiness.md) |
