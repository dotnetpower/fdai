---
title: Risk Classification (automatic execution vs human approval vs denial)
---
# Risk Classification (automatic execution vs human approval vs denial)

The risk table `rule-catalog/risk-classification.yaml` says for each proposed change whether it is `auto`, `hil` (a
person decides), or `deny`. This document describes the table: its form, its first rules, who owns it, and how it
changes.

> Every value below (cost limit, tag key, resource group name) is a **default** of this repository. A fork can change
> it ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

> **Current state (checked 2026-12-27):** partly built. Forseti reads the table for every verdict, through
> `crates/core/fdai-agents/src/risk.rs`. The first matching rule can deny a change, ask for a person, or ask for more
> people. It never makes a verdict less strict, and a person still approves every real change. A table with a mistake
> decides nothing: then two people decide. The verdict stores the matched rule, the table version, and the facts.
>
> **Not built:** the combined gate with a six-axis ceiling, the check of the table at each commit, the list of changes
> that may run alone in production, and the full-authority development profile. Their design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/risk-classification.md).
>
> Three facts of the table never match in Forseti. `graph_stale` and `policy_violation` are handled later: Thor waits
> with a change while the resource graph is stale, and a change that its adapter refuses never starts.
> `verifier_confidence` never matches, because a proposal of a model always needs a person.

## Where the Table Lives

- **File**: `rule-catalog/risk-classification.yaml`. It is compiled into the Core program, so a change needs a new
  release. `.github/CODEOWNERS` names the GitHub team `fdai-owners` for it. Whether GitHub really asks for two reviewers
  depends on the branch protection of the repository
  ([user-rbac-and-identity.md § 5.1](../interfaces/user-rbac-and-identity.md#51-target-codeowners-single-approver-group-path-based-reviewer-count)).
- **Policy owner**: the group of Owners (`owner_group: aw-owners`), because the table decides about every action.
- **Order**: the first match wins. Rules go from the strictest (`deny`) to `auto`, and a change that matches no rule
  falls through to **`default: hil`**.

## Relationship to the Execution-Model Six-Axis Ceiling

**Not built.** The design in [execution-model.md](execution-model.md) puts more limits on top of this table: by tier,
action type, blast radius, role, and environment. They could only make the result stricter. Today Forseti applies
other checks after or beside the table, for example whether FDAI can see the resource well enough, what happened after
earlier changes, and how sure the rule usually is. They can't undo the answer of the table. There is one exception: in
shadow mode, where nothing changes, FDAI stops asking about a rule that people always approved.

Standing authorization, an approval that people give in advance, isn't built either
([Escalation and Standing Authority](escalation-and-standing-authority.md)). Without an answer, nothing changes.

### Full-authority development profile

**Not built.** The design let one Owner approve everything inside one dedicated test subscription. No program
reads such a profile or the variable `FDAI_FULL_AUTHORITY_DEVELOPMENT_PROFILE_JSON`. A narrower plan for installations with a single operator is in
[Operator Governance Profiles](operator-governance-profiles.md).

## Classification Dimensions

The table asks about facts of a change. A rule that names an unknown fact makes the whole table unusable.

| Fact | Type | Where it comes from in Rust |
|------|------|------------------------------|
| `destructive` | bool | the action type deletes, drops, purges, or detaches |
| `irreversible` | bool | `irreversible` of the action type; counts as `true` when the entry doesn't say |
| `reversible` | bool | not irreversible, and the action type has a way back that FDAI can use |
| `blast_radius` | `resource`, `resource_group`, or `subscription` | the fixed value of the action type. If the action type wants it computed from the graph, the fact stays unknown |
| `environment` | `prod` or `non-prod` | see [environment detection](#environment-detection) |
| `data_plane_touched` | bool | the action type declares `DataPlaneMutating` |
| `cost_impact_monthly` | USD per month | how much more the resource costs after the change; 0 for an action type that doesn't raise costs; otherwise unknown |
| `allowlist_prod_auto` | bool | always `false`; no place exists where a person could grant it |
| `graph_stale`, `policy_violation`, `verifier_confidence` | | never known in Forseti; see the note at the top |

An unknown fact matches no rule. When it is needed for `auto`, the change falls through to `default: hil`.

## Initial Rule Table (upstream default)

```yaml
# rule-catalog/risk-classification.yaml (upstream default; fork MAY tune thresholds)
version: 1.0.0
owner_group: aw-owners
rules:
  # ── DENY (never execute) ──
  - id: deny-policy-violation
    if: { policy_violation: true }
    decision: deny
    reason: "policy-as-code verifier rejected the action"
  - id: deny-subscription-blast
    if: { blast_radius: subscription }
    decision: deny
    reason: "no autonomous change spans a full subscription"
  - id: deny-graph-stale
    if: { graph_stale: true }
    decision: deny
    reason: "inventory graph is stale; refuse to act on a possibly-ghost resource"

  # ── HIL (human approval required) ──
  - id: hil-restart
    if: { restart: true }
    decision: hil
    quorum: 1
    reason: "a restart cannot be undone, but it changes no data and no setting, so one approver decides"
  - id: hil-irreversible
    if: { irreversible: true }
    decision: hil
    reason: "any other irreversible mutation requires an approver quorum >= 2"
    quorum: 2
  - id: hil-destructive
    if: { destructive: true }
    decision: hil
    reason: "delete/drop/purge/detach always requires an approver"
  - id: hil-prod
    if: { environment: prod, allowlist_prod_auto: false }
    decision: hil
    reason: "prod defaults to HIL unless the rule is on the prod-auto allowlist"
  - id: hil-data-plane
    if: { data_plane_touched: true }
    decision: hil
    reason: "data-plane mutations always require an approver"
  - id: hil-cost
    if: { cost_impact_monthly: '>= 100' }
    decision: hil
    reason: "cost impact above the auto threshold"
  - id: hil-resource-group-blast
    if: { blast_radius: resource_group }
    decision: hil
    reason: "RG-wide changes require an approver"
  - id: hil-low-confidence
    if: { verifier_confidence: '< 0.85' }
    decision: hil
    reason: "T2 quality-gate confidence below auto threshold"

  # ── AUTO (execute without approval) ──
  - id: auto-low-risk
    if:
      all:
        - reversible: true
        - blast_radius: resource
        - cost_impact_monthly: '< 100'
        - data_plane_touched: false
    decision: auto
    reason: "reversible, resource-scoped, low cost, control-plane only"

  # ── FAIL-CLOSE ──
  - id: default-hil
    default: hil
    reason: "no matching rule - fail toward safety"
```

**Rule ordering (MUST)**: `deny` rules come first, then `hil`, then `auto`, then the
`default: hil` catch-all. First-match wins so the strictest applicable rule dominates.
The loader checks this order. It doesn't look for a rule that a broader rule before it hides.

## Environment Detection

FDAI has one way to decide what production is. Forseti reads the tag of the **resource group**:

- The key is `fdai:env`. If it is missing or empty, `environment` and then `Environment` count.
- `non-prod`, `nonprod`, `dev`, `test`, `staging`, and `qa` mean `non-prod`. Upper and lower case don't matter.
- **Every other value, a missing tag, and a resource outside a group mean `prod`.** An unknown environment is treated
  as the riskiest one.

Give each resource group the tag. An Azure Policy that refuses groups without it helps, but FDAI doesn't create one.

## Environment Promotion (handoff target)

The design orders the stages `dev < test < staging < qa < prod` and makes a handover stricter when its target is
production. **Not built:** the handover review of Forseti doesn't read a target stage
([operational-readiness.md](../operations/operational-readiness.md)). It treats every severe finding as blocking,
whatever the environment is.

## Cost Impact Threshold

- A change that raises the cost by **$100 a month** or more needs a person.
- The number is a careful first choice for small changes. It stands in the table and changes through a pull request.
- When nobody can estimate the cost, the fact is unknown and the change needs a person too.

## Allowlist for Prod-Auto

**Not built.** The table has a condition for it, but the fact is always `false`, so every change in production needs a
person. Candidates in the design were adding a missing tag, releasing an unused public IP address, and removing a
network rule that allows every source.

## Change Process

A change of the table is a pull request:

- Each change needs a new `version` and a reason. Two people should review it.
- A change that makes the table **less strict** (more `auto`, a higher cost limit, a removed `deny`) should have an Owner
  among the reviewers. A stricter table needs only the usual review.
- The verdict keeps the version of the table, so you can see later which table decided.

These are rules for people. GitHub enforces only what the branch protection asks for.

### What the commit gate proves

**Not built.** The Python check that compared the old and the new table at each commit is gone. Rust checks the table
only when Core loads it: a version, unique rule ids, a reason for each rule, known facts, a usable quorum, the order of
decisions, and one default at the end that isn't `auto`. A table that fails decides nothing. Nothing checks whether the
version went up or whether a change made the table less strict.

## Audit

The verdict of Forseti stores the matched rule, its decision, the number of people it needs, the table version, and
all facts that were known. A fact that is missing there was unknown. It also stores a digest of the table and of the
code that judged. So a person can repeat the decision later. FDAI has no program that repeats old verdicts.

## Open Decisions

- Should the time of day count, for example working hours? Decide after shadow results show a need.
- Should a fork be allowed to make the defaults less strict? The recommendation is: stricter is free, less strict needs
  an Owner.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/risk-classification.md) |
