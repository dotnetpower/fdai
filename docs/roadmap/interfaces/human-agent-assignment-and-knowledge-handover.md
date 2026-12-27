---
title: Human-Agent Assignment and Knowledge Transfer
---
# Human-Agent Assignment and Knowledge Transfer

This page is the design for finding a person, giving them FDAI access, connecting them to agents,
making sure that somebody can always approve, and collecting what they know without overwhelming them.
Identity, ownership, approval, conversation, and documents each keep their own authority.

> **Safety boundary:** Connecting a person to an agent never grants an FDAI role. One workflow may ask
> for both, but access and ownership are validated, approved, applied, and audited separately.

> **Current state (checked 2026-12-27):** Not built in the Rust version. The Console saves people,
> access requests, decisions, and steward assignments as audited records, and those records don't change
> anybody's sign-in role. There is no assignment case, no change of an Entra group, no handover goal, no
> invitation, and no compilation of handover documents. The
> [implementation plan](human-agent-assignment-implementation-plan.md#current-baseline-and-gaps) lists
> what exists for each area. Everything below is a design unless a sentence says otherwise.

The removed Python implementation is described in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/human-agent-assignment-and-knowledge-handover.md). Its review rounds and test counts
don't apply to the present code.

## Design at a glance

Authority and operational oversight stay apart. The identity settings own the person, the FDAI role,
and access requests. Agent oversight owns the map of people, the handover, the approval routes, and the
mapping reviews. An Owner shows primary and backup coverage and submits one case, which coordinates
three steps:

1. A reviewed ownership change updates the map.
2. After it merges, Thor adds the person to an allowed Entra role group.
3. After both are confirmed, the mapped agents may start a short knowledge handover through Bragi, and
   uploaded files enter the normal document ingestion.

![Design at a glance. The main stages are Owner searches Entra, Assignment case, Validate identity, role, coverage, and separation, Independent human review, Ownership draft PR, Reviewed merge, Allowlisted IAM group mutation, Convergence check, Bounded handover invitation, Governed documents and answers, Chunk, index, ontology candidates, and audit.](../../diagrams/generated/fdai-roadmap-interfaces-human-agent-assignment-and-knowledge-handover-01.en.svg)

## Current owners read model and Console

**What exists:** `/agents/handover` in the Console shows the agents, the saved assignments, and gaps in
coverage, and saves a new steward. See
[Console agent oversight surface](agent-stewardship-and-handover.md#9-console-agent-oversight-surface).

**Not built:** one server-side record that joins the reviewed map, the directory, and open cases. When
it is built, the browser must show what the server joined and never join the sources itself. A missing
binding, an unchecked identity, or a missing backup stays visible, and when one source can't be read
only that part is marked as unavailable.

## Decisions and boundaries

- **One workflow, separate authorities:** `AssignmentCase` coordinates RBAC and ownership but
  doesn't collapse them into one permission model.
- **Group membership is the IAM write surface:** Routine registration adds or removes a person
  from one configured FDAI role group. It doesn't accept arbitrary group ids or direct role ids.
- **Ownership first, access last for grants:** A new user receives console access only after the
  reviewed ownership change merges. A failed IAM write leaves the user without new access and
  routes work to the already-required backup.
- **Explicit operational reporting:** The approval chain is an FDAI duty graph. A governed
  organization chart or Entra manager can propose a separate
  [human report line](human-report-lines-and-approval-routing.md), but one endpoint must confirm
  the edge and an independent Owner must review it. The relationship still grants no approval
  authority.
- **Timers determine non-response:** Presence, calendar, and out-of-office signals are advisory.
  Delivered, acknowledged, and decided timestamps are the authoritative escalation inputs.
- **Typed-event collaboration:** Agents don't call each other or share mutable interview state.
  Bragi is the only conversational renderer.
- **Knowledge is advisory first:** Answers and documents don't become authoritative policy or
  ontology facts without review and promotion.


## Administrator experience

### Agent oversight workspace

The workspace is dense and starts from the agent, not from a wizard or a list of people. Identity and
role details are read-only there.

| Region | Contents |
|--------|----------|
| Overview | Provider availability, authority mode, number of maintainers, backup coverage, overload, and freshness of the sources. |
| Human dependencies | Ownership per agent and scope, exact people, groups or schedules, effective dates, and validation. |
| Knowledge handover | Goal templates per agent, required evidence, access and source references, age, fatigue budget, and invitations. |
| Approval routes | Action type and scope, eligible roles, quorum, separation from the requester, delivery state, and time limits. |
| Mapping reviews | The case revision, the difference from today, independent reviewers, the ownership change, access convergence, rollback, and audit. |

The browser never receives Graph credentials. A search result shows the stable id, active state, member
or guest, current roles, and current mappings. A name or user name helps recognition but is no
identifier.

### Coordinated assignment review

1. **Identity:** Find exactly one active person, group, or schedule. Ambiguous text can't be submitted.
2. **Scope:** Bind ownership to an agent plus service, environment, and target scope.
3. **Ownership:** Give accountable people a primary, backup, or escalation duty. Informed people have
   no duty.
4. **Approval coverage:** Check role eligibility, quorum, and the separation of requester, target,
   reviewer, and executor for each action type.
5. **Handover goals:** Start from the agent's goal template and attach documents, links, or a reason
   why an item doesn't apply.
6. **Review:** Block the submission on coverage gaps, and show the effects, reviewers, rollback, source
   age, and remaining warnings.

A private draft may change. A submission creates one `AssignmentCase` that doesn't change; a later
change of intent creates a new case that replaces it.

**Ownership only, for one scope.** A group or an on-call schedule can own a scope without a personal
access assignment. Such a declaration needs two current Owners as reviewers, none of whom is the
requester, a target, or a fallback person. It also needs a fixed fallback person and an end date. The
reviewed declaration is stored as one file in the private deployment repository and counts only after
the merged content was read back. Overlapping cases, changed files, and unavailable sources are held.
Expanding a group never creates personal grants, and today's schedule proves nothing about tomorrow.
A library for checking such duties exists in
`crates/core/fdai-domain-core/src/scoped_duty_planning.rs`; nothing calls it.

## Assignment and duty model

### Composite assignment case

`AssignmentCase` is coordination state, not a new authorization source.

| Field | Purpose |
|-------|---------|
| `case_id` and `idempotency_key` | Retry and audit correlation. |
| `subject_ref` | Provider plus immutable Entra object id. |
| `requested_role` | Desired FDAI App Role and configured group slot. |
| `duty_bindings` | Agent, duty slot, scope, and effective dates. |
| `approval_routes` | Ordered eligible subjects or schedule references. |
| `handover_goal_refs` | Versioned goal templates selected for the person. |
| `requester`, `reviewers`, and `justification` | Separation of duties and attribution. |
| `effect_receipts` | Ownership PR and IAM provider receipts. |

Grant states are `draft -> pending_review -> approved -> ownership_pr_open -> ownership_merged ->
iam_applying -> active`. A separately reviewed `revocation` intent pins the original and replacement
revisions and follows `approved -> iam_applying -> iam_revoked -> ownership_pr_open -> revoked`.
`rejected`, `degraded`, and `superseded` remain terminal or held outcomes. Core goal mutation needs
an active, unheld assignment; current ownership and evidence checks still apply. Held or removed
assignments preserve permitted prior evidence, not mutation or acceptance authority.

### Minimum coverage

Every non-autonomous agent and governed scope needs:

- **Primary:** at least one `primary` accountable owner.
- **Backup:** at least one different `backup` owner or one explicit `escalation` target.
- **Approval eligibility:** at least two different active people with the required role for actions that
  need approval in that scope.
- **Platform fallback:** the maintainers are the last escalation, but they don't count as the backup of
  a domain unless somebody assigned them that duty.

Coverage counts different people. A primary and a backup that turn out to be the same person don't
prove it, and neither does a group that wasn't expanded. One person may own several agents, but the
overload stays visible.

### Operational reporting graph

Use an explicit, acyclic duty graph:

```text
HumanPrincipal -> occupies -> AgentDuty(primary|backup|escalation)
AgentDuty -> covers -> Agent + scope
AgentDuty -> escalates_to -> AgentDuty or schedule
AgentDuty -> requires_role -> FDAI App Role
```

The graph is deployment state and never enters the upstream catalog with real tenant values. It
has a configured maximum depth, no self-loop, effective dates, and one static fallback even when a
schedule adapter supplies the current on-call person.

## Governed IAM provisioning

Changing somebody's access belongs to one isolated writer. Core, the Operator service, the browser, and
document ingestion never hold a Graph credential that can write.

1. **Material:** After the ownership change merges, Forseti binds the action to the exact case, person,
   allowed role group, and digest of the target. A removal needs its own review and replacement coverage.
2. **Human approval:** Reader or Contributor access needs one eligible Owner; Approver or Owner access
   needs two different ones. The requester and the target never count. The approval covers exactly this
   action and expires after five minutes. Reviewing the case isn't approving the execution.
3. **Dispatch:** Only Thor sends the action, with all seven safeguards. A lock on the person and group
   stops two changes at the same time. The writer stores the state before and its intent, then makes one
   change.
4. **Effect:** An accepted provider call isn't success. Heimdall reads the membership independently and
   Forseti judges it before Saga records the result. The person may need to sign in again before a new
   role appears in the token.

The writer has its own identity and an unchangeable list of four FDAI role groups. It can't create
groups, grant BreakGlass, or touch dynamic or role-assignable groups. Microsoft Graph needs
`GroupMember.ReadWrite.All` for this and `User.Read.All` to look up people. Those permissions cover the
whole directory; the list in the code doesn't narrow them.

**Recovery is a new approval.** An inverse change refers to the exact original change that this system
made and to the state before it. It needs new approvals and its own observation. The case stays
`degraded`: recovery gives back no duty, goal, or approval. A change that was already in place, an
unknown owner, or a dispatch without an answer allows neither an inverse nor an automatic retry.

A removal takes access away first and opens the ownership change afterwards. Other active grants of the
same person keep their membership.

## Approval non-response and escalation

Channel fallback and human escalation remain separate. Channel fallback retries delivery to the
same rung. The approval supervisor advances to another authorized person after non-response.

Each pending approval stores `delivered_at`, `ack_deadline`, `decision_deadline`, the overall
deadline, current rung, attempted subjects, action hash, minimum role, requester, target, impact,
urgency, and schedule resolution receipt.

The default progression is primary -> backup -> escalation duty -> maintainer. A declared
unavailable or delegate response advances immediately. A rejection is terminal and doesn't mean
"ask someone else until approved." The next rung receives the unchanged action hash and remaining
deadline. The first valid decision wins through a compare-and-set claim; late decisions are audited
and ignored.

If all rungs expire, the action ends as an audited no-op. Standing authorization, when separately
configured, may re-enter the normal risk gate, but absence never creates automatic authority.

**What exists:** Var asks people in the Console and closes a question that nobody answers in time. It
doesn't pass the question to another person.

## Proactive knowledge transfer

### Session trigger

After an `active` assignment's user signs in, Huginn emits a content-free session-start event. The
handover lifecycle loads incomplete goals. Mapped agents publish their knowledge gaps, Odin
deduplicates and prioritizes them, and Bragi offers one invitation: "Muninn has two unanswered
runbook questions for your ownership area. Spend up to five minutes now, upload a document, or
remind me later."

The mapped agent owns the question and acceptance criteria. Bragi only translates and renders it.
Declining or snoozing never blocks console access and never marks a goal complete.

### Knowledge transfer goals

A `HandoverGoal` is a versioned checklist. The default template covers:

- operational scope and what is excluded;
- decision triggers, thresholds, SLOs, and maintenance windows;
- runbooks, rollback procedures, and verification steps;
- dependencies, contacts, primary and backup escalation routes;
- known failure modes, exceptions, and open risks;
- authoritative documents, their owners, review dates, and retention.

Each of the six slots needs an admitted document or its own reasoned `not_applicable`. The states are
`not_started`, `in_progress`, `blocked`, `ready_for_review`, `accepted`, and `stale`.

Acceptance needs an independent Owner and, by default, a different current backup, both bound to the
exact checklist. An unknown impact doesn't lower the requirement. Evidence of the same person, scope,
and ownership revision may be reused for another agent after the source was checked again; a review is
never copied. Reading a document requires the reader's own access to it, and a missing or old source,
reviewer, or access check holds the goal.

### Fatigue budget

- At most one proactive invitation per sign-in and one active handover session per person.
- At most three turns within a fixed five-minute session.
- A 24-hour snooze and at most two sessions per ISO week.
- No invitation while the person handles an incident or an approval.
- Ask the highest-risk open question first, and reuse accepted facts across agents.
- Always offer `Upload document`, `Answer now`, and `Remind me later`.

When the budget is used up, critical gaps stay visible as work for somebody, not as more pop-ups. The
server counts turns and sessions for the whole person, so a new tab, a retry, or a restart doesn't give
more time.

## Knowledge processing and agent collaboration

Answers, links, and files enter document ingestion first, which owns admission, protection, chunking,
and access. A conversation never writes into a vector index or the ontology. After that, agents work
through typed events: Huginn -> Forseti -> Saga -> Muninn -> Saga -> Norns -> Mimir -> Saga.

| Owner | Responsibility in this design |
|-------|-------------------------------|
| Huginn | Turns the notice into one event without document text. |
| Forseti | Checks the exact source and sends conflicting versions for clarification. |
| Saga | Records each result. |
| Muninn | Stores a snapshot, not a rule or an ontology fact. |
| Norns | Turns reviewed documents into private rule and ontology candidates. |
| Mimir | Reads the source again, reviews the candidates, and removes them when the source is withdrawn or expires. |

Each agent reads the source itself. Messages carry references and digests, never document text. A
withdrawal is final for that source revision. When two versions disagree, a person decides. Legal hold
keeps the bytes but closes access; deleting content needs positive evidence that no hold applies. The
packages activate no rule, grant no access, and promote nothing.

## Security, privacy, and failure behavior

- Directory search, roster read, role mutation, manager lookup, calendar, and presence use separate
  provider capabilities. Manager, calendar, and presence access is optional.
- Raw document text, names, usernames, object ids, tokens, and provider responses don't enter logs
  or general event topics. Audit stores stable references and digests.
- A directory outage blocks new assignment submission or IAM apply but doesn't erase ownership. A
  schedule outage uses the required static backup.
- If ownership merged but IAM is uncertain or failed, hold the case and preserve backup coverage.
  Reconcile the retained attempt without repeating a possibly applied mutation; a separately
  approved inverse is available only for proven owned change.
- A handover conversation can't raise autonomy, modify IAM, approve its own evidence, or promote a
  rule or ontology candidate.
- Every mutation retains all seven safeguards and independent effect verification. Recovery
  restores only the exact approved membership pre-state, never duty, approval, document ACL,
  or promotion authority.

## Delivery plan and exit criteria

The [implementation plan](human-agent-assignment-implementation-plan.md) defines the order, the tests,
the Azure permissions, the rollout evidence, and the stop conditions. Its
[remaining scope](human-agent-assignment-implementation-plan.md#current-change-evidence-and-remaining-scope)
is every package. The capability starts in observation mode; a kill switch can only lower authority,
and a readiness report never approves anything.

The criteria for a first release are all open:

- [ ] An Owner can find an exact active Entra person and see current roles and mappings.
- [ ] Every active mapping has one primary and one different backup or escalation target.
- [ ] A reviewed case brings the ownership change and the group membership together.
- [ ] Nobody approves their own access, and elevated roles need a quorum.
- [ ] An unanswered approval moves on to the next person and ends as an audited no-op.
- [ ] A mapped person gets no more than the handover budget and can snooze or upload.
- [ ] Every accepted goal cites admitted evidence, and every chunk keeps its source and access.
- [ ] Agents work together only through typed, retryable, audited events with little content.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/human-agent-assignment-and-knowledge-handover.md) |
| Dependency-ordered implementation and rollout | [Human-agent assignment implementation plan](human-agent-assignment-implementation-plan.md) |
| FDAI roles, directory search, and current access requests | [User RBAC and Entra identity](user-rbac-and-identity.md) |
| Ownership map and accountable owners | [Agent operational ownership and ownership handover](agent-stewardship-and-handover.md) |
| Human reporting relationships and approval routing | [Human report lines and approval routing](human-report-lines-and-approval-routing.md) |
| Human non-response and standing authorization | [Escalation and standing authority](../decisioning/escalation-and-standing-authority.md) |
| Agent-owned document admission and indexing | [Document ingestion agent ownership](document-ingestion-agent-ownership.md) |
| Console and ChatOps security boundaries | [Operator console](operator-console.md) |
