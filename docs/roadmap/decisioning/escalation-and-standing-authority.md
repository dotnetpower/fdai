---
title: Escalation and Standing Authority (the supervised OODA loop)
---
# Escalation and Standing Authority (the supervised OODA loop)

This document describes what should happen when a risky change waits for a person and nobody answers: first ask more
people, step by step, and in rare cases use an approval that people gave in advance.

> **Current state (checked 2026-12-27):** this is a target design. Today an unanswered question simply expires and
> nothing changes. No Rust code asks a second group, reads the files in `rule-catalog/escalation-ladders/`, or accepts
> a standing authorization. The earlier Python models and their tests are in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/escalation-and-standing-authority.md).

## What happens today

- Var asks people for a decision and sets a deadline. The default is 72 hours. The setting `approval_expiry_min` can
  shorten it to one hour. A smaller value doesn't count.
- The person who asked for a change cannot approve it. A restart is the only exception: an owner can turn on
  `own_restart_approval` in the operations policy, and an approver can then approve a restart that they asked for. It is
  off by default. The audit log records which owner turned it on or off and when, and which approvals came from the
  person who asked.
- After the deadline Var records the decision `expired`. The change doesn't run. Silence never counts as an approval.
- The question appears in the Console. Only the Console accepts the answer
  ([Channels and Notifications](../interfaces/channels-and-notifications.md)).
- When the agents need help, Bragi sends an alert to the configured channels and records it as a handoff
  (`object.handoff-escalation`). This is a message to everybody on the channel, not a second step in a chain of people.

## Standing authorization today

- The isolated executor refuses every request that names a standing authorization, with the error
  `standing_authorization_not_supported`.
- Core can check an example envelope in a simulation (`threat_coverage_gateway.rs`). The result starts nothing.

The rest of this document is the design.

## OODA as the supervision frame

![OODA as the supervision frame. The main stages are approval still pending?, forecast ETA now? / (lead time recomputed), inaction blast radius?, recompute urgency / = f(impact, ETA, rung age), which ladder rung / should hold this now?, standing authorization / matches + envelope holds / + deadline passed?, escalate to next rung, trip standing action / -> re-enter typed pipeline, terminal no-op / (ladder exhausted), audit (Saga).](../../diagrams/generated/fdai-escalation-and-standing-authority-01.en.svg)

While a question waits, the situation can get worse. The design looks at each waiting question again and again: is the
person still silent, is the predicted problem closer, did the effect grow? Then it asks the next group or ends the
question.

## The escalation ladder

A ladder is an ordered list of groups that may decide. It isn't the same as a second channel: a second channel helps
when a message can't be delivered, the ladder helps when it was delivered and nobody acted.

- Each step names a group, a time to answer, and the kind of message. Some channels only inform people and can't decide.
- The ladder depends on the environment, the kind of finding, and the size of the effect.
- All steps together must fit into one deadline. After it, the question ends without a change.
- A person who asked for the change still can't approve it on a later step.

`rule-catalog/escalation-ladders/` contains example ladders and their schemas. No program loads them.

## Time-decaying urgency

When FDAI predicts a problem, the time to answer can shrink as the problem comes closer. The design never makes the
time longer, keeps a lower limit so that people can still answer, and ignores a prediction that isn't sure enough.
`urgency.default.yaml` holds example values. Nothing reads it.

## Standing authorization (pre-authorized conditional execution)

An owner of a service could approve in advance: "if this condition holds, and nobody answers in time, this small change
may run". The rules of the design are:

- It covers only actions that can be undone, with a tested way back, on a resource group or less. It never covers
  deletion, a whole subscription, or a chaos test.
- Two different people approve it, one of them an Owner. The requester and the executor can't be among them. The planned
  [single-operator profile](operator-governance-profiles.md) is the only exception.
- It has an end date and is tied to exact versions of the policy, the action type, and the target. A change of any of
  them ends it.
- It counts only after all people were really asked and the deadline passed.
- All seven safeguards apply ([Seven Autonomous-Action Safeguards](../../../.github/instructions/architecture.instructions.md#seven-autonomous-action-safeguards)).
- A step that buys time, for example adding capacity, is better than a risky repair.

An open problem of the design: Azure can't check inside its own transaction whether an authorization is still valid.
A person could withdraw it at the moment when Azure accepts the change.

## The re-decide path (no bypass)

![The re-decide path (no bypass). The main stages are escalation supervisor / (ladder deadline + SA match), risk-gate / re-evaluates, Var / standing Approval, Thor / executes approved HIL action, delivery / remediation-PR / direct-api, audit (Saga) / reason: standing-authority sa-...id, terminal no-op / + A2 alert.](../../diagrams/generated/fdai-escalation-and-standing-authority-02.en.svg)

The authorization doesn't start the change. It goes back to Forseti as a new decision. Forseti checks that it still
fits, Var records it as the approval, and Thor executes. When anything doesn't fit, nothing happens. The audit names
the authorization.

## Agent mapping (no new agents)

The design needs no new agent: Heimdall and Huginn look again, Odin orders the priorities, Forseti decides, Var asks,
Thor executes, Vidar can undo, and Saga records.

## Terminal states

| End | When | Today |
|-----|------|-------|
| Approved | people approve in time | built |
| Rejected | a person refuses | built |
| Expired | nobody answers in time | built; no change |
| Executed with a standing authorization | nobody answers, and a valid authorization fits | not built |

## Rollout (shadow-first)

First record only which group would have been asked and when. Then compare this with real cases of silence. A standing
authorization starts in shadow mode too, and an Owner turns it on separately. The number of changes outside their
envelope must stay zero.

## Open questions

- Should the groups come from Microsoft Entra ID or from an on-call schedule?
- Which curve should shorten the time to answer? Test it with past predictions first.

## Next steps

| To learn about | Read |
|----------------|------|
| How an action is classified | [risk-classification.md](risk-classification.md) |
| Predictions | [observability-and-detection.md § 3](../rules-and-detection/observability-and-detection.md#3-predictive--forecasting) |
| Channels for messages | [channels-and-notifications.md](../interfaces/channels-and-notifications.md) |
| Who decides and who executes | [agent-pantheon.md](../agents/agent-pantheon.md) |

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/escalation-and-standing-authority.md) |
