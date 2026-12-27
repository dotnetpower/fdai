---
title: Human Report Lines and Approval Routing
---
# Human Report Lines and Approval Routing

This document describes how FDAI could use the reporting lines of a company to ask the right person for an approval.

> **Current state (checked 2026-12-27):** **Not built.** FDAI has no reporting graph, no import of an organization
> chart, no confirmation of a reporting line, and no routing of an approval to a manager. The route
> `GET /hil/report-line-contact-requests` always answers with status 503 and `not_implemented`. The Python version was
> removed. Its data model, settings, and API are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/human-report-lines-and-approval-routing.md).

## How approvals work today

- A change that needs a person waits in the approval queue of the Console.
- Everybody with a role that may approve can see the request and decide. FDAI doesn't choose one person.
- The person who asked can't approve the request.
- A decision that a person makes in Slack isn't recorded. Slack only tells people about the request.

See [Risk Classification](../decisioning/risk-classification.md) for which changes need a person.

## Design at a glance

The rest of this document is the design. It has five steps:

1. An operator uploads an organization chart.
2. FDAI proposes reporting lines and finds both people in Microsoft Entra ID.
3. One of the two people confirms the line, and an Owner approves it.
4. When a change needs an approval by reporting line, FDAI asks the requester whether it may contact the manager.
5. FDAI goes up from the requester to the nearest manager whose role may approve the change.

## Independent authority axes

These facts stay separate. One never proves another:

| Fact | Question | What it doesn't give |
|------|----------|----------------------|
| Agent steward | Who is responsible for an agent? | The right to approve |
| Reporting line | Who reports to whom? | A role in FDAI |
| Role and action policy | Who may approve this change? | A reporting line |
| Consent to contact | May FDAI write to this person? | An approval |
| Decision | Did the person approve this exact change? | An approval of any other change |

## Design decisions

- **One line at a time.** Each line has its own evidence, state, and decision.
- **Two people activate a line.** One end of the line confirms it, and an Owner approves it.
- **A conflict stops.** If the chart and the directory disagree, the line stays unused. Neither source wins by itself.
- **The nearest manager who may approve.** A manager without the role is skipped.
- **No route, no change.** If nobody on the line may approve, the change doesn't run.
- **One main manager.** Project leads and mentors don't count.

## Life of a reporting line

A line is proposed, confirmed, approved, and later replaced or withdrawn. A line expires after a set time and needs a
new confirmation. The graph refuses a circle, a second main manager, and a chain that is too long.

## Consent

The requester sees who FDAI wants to contact and why. FDAI contacts nobody without consent. Consent covers one request
and one route. A refusal leaves the request in the normal queue.

## Privacy

- Store directory ids and the state of the line. Don't store the uploaded chart longer than needed.
- Never write names or addresses to the audit log. Use ids.
- Show a line only to the people on it and to Owners.
- Delete the lines of a person who left, and keep the audit record of past decisions.

## Before anyone builds this

- Decide whether a company needs it. The present queue works without a reporting graph.
- Decide how it fits the single-operator approval profile, where one named person may approve alone.
- Until it is built, remove the request for contact lines from the approval page of the Console. That page still asks
  for them and always gets status 503.

## Related docs

| To learn about | Read |
|----------------|------|
| Implementation status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/human-report-lines-and-approval-routing.md) |
| Human access and operational assignment | [Human-agent assignment and knowledge transfer](human-agent-assignment-and-knowledge-handover.md) |
| Agent accountability | [Agent operational ownership and ownership handover](agent-stewardship-and-handover.md) |
| Human roles and identity | [User RBAC and Entra identity](user-rbac-and-identity.md) |
| Approval timeout and escalation | [Escalation and standing authority](../decisioning/escalation-and-standing-authority.md) |
| Governed attachment intake | [Conversation attachments](conversation-attachments.md) |
